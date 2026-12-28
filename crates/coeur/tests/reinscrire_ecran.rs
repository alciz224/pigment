//! B30 (D-089) : l'écran « Réinscriptions ».

mod commun;

use coeur::accueil::aujourdhui;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::finances::caisse::{DemandePaiement, annuler_paiement, encaisser};
use coeur::finances::impayes::{
    DemandeDerogation, DemandePolitique, accorder_derogation, poser_politique,
};
use coeur::finances::{DemandeTarif, poser_tarif};
use coeur::scolarite::reinscription::{
    ChoixReinscription, annuler_reinscription, proposer_reinscriptions,
};
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::vues::caisse::{chercher, encaissement};
use coeur::vues::reinscrire::{
    EcranReinscription, GroupeReinscription, LigneReinscription, VueReinscription, annuler, apercu,
    confirmer, ecran_reinscription,
};
use commun::notes::*;
use commun::{cloturer_d_office, compter, decider_d_office, executer};
use domaine::enums::Consequence;
use domaine::finances::Ligne;
use domaine::id::{AnneeScolaireId, FraisId, InscriptionId};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, OffsetDateTime};

const LE: Date = date!(2027 - 08 - 20);

async fn suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
    ouvrir_annee(
        pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante")
    .id
}

async fn decision(pool: &PgPool, i: InscriptionId, d: &str, niveau: Option<&str>) {
    executer(
        pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = '{d}',
                    niveau_suivant_id = (SELECT id FROM niveau WHERE code = '{}')
              WHERE inscription_id = '{}'",
            niveau.unwrap_or("-"),
            i.0
        ),
    )
    .await;
}

/// Bah admise en 7e, Camara redouble le CM2, Diallo attend l'examen ; l'année suivante ouverte.
async fn preparee(pool: &PgPool) -> (Monde, AnneeScolaireId) {
    let m = preparer(pool).await;
    decider_d_office(pool).await;
    decision(pool, m.eleves[0], "admis", Some("7E")).await;
    decision(pool, m.eleves[2], "en_attente_examen", None).await;
    ajouter_cycles(pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    let a = suivante(pool, &m).await;
    (m, a)
}

async fn voir(pool: &PgPool, m: &Monde) -> EcranReinscription {
    ecran_reinscription(pool, &m.ctx, &VueReinscription::default())
        .await
        .expect("écran")
}

fn de(e: &EcranReinscription, i: InscriptionId) -> &LigneReinscription {
    e.lignes
        .iter()
        .find(|l| l.inscription == i)
        .expect("la ligne")
}

fn coche(l: &LigneReinscription) -> ChoixReinscription {
    ChoixReinscription {
        inscription: l.inscription,
        niveau: l.niveau.clone(),
        serie: l.serie.clone(),
    }
}

fn cartes(e: &EcranReinscription) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

async fn faire(pool: &PgPool, m: &Monde, a: AnneeScolaireId, i: InscriptionId) -> InscriptionId {
    let e = voir(pool, m).await;
    let e = confirmer(
        pool,
        &m.ctx,
        &VueReinscription::default(),
        a,
        &[coche(de(&e, i))],
        None,
    )
    .await
    .expect("réinscrire");
    assert!(e.refus.is_empty(), "{:?}", e.refus);
    de(&e, i).annulable.expect("réinscrit")
}

#[sqlx::test(migrations = false)]
async fn sans_annee_suivante(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = voir(&pool, &m).await;
    assert!(e.bloque.expect("bloqué").contains("année suivante"));
    assert_eq!(e.ouvrir_annee.expect("où").ecran, "reglages.annee");
    assert_eq!(
        code(ecran_reinscription(&pool, &m.prof, &VueReinscription::default()).await),
        "INTERDIT"
    );
}

#[sqlx::test(migrations = false)]
async fn cocher_puis_reinscrire(pool: PgPool) {
    let (m, a) = preparee(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let sow = eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let e = voir(&pool, &m).await;
    assert_eq!(e.titre, "Réinscriptions · 2027-2028");
    assert_eq!(e.resume, "0 élève réinscrit sur 4");
    assert_eq!(
        cartes(&e),
        [
            ("Élèves", "4"),
            ("À réinscrire", "2"),
            ("Réinscrits", "0"),
            ("Pas encore", "2")
        ]
    );
    let etats: Vec<_> = e
        .lignes
        .iter()
        .map(|l| (l.etat.as_str(), l.cochable))
        .collect();
    assert_eq!(
        etats,
        [
            ("Passe en 7ème Année", true),
            ("Redouble en CM2", true),
            ("Attend l'examen", false),
            ("Sans décision", false),
        ]
    );
    let c = e.decisions.as_ref().expect("conseil");
    assert_eq!(
        c.phrase,
        "1 élève attend encore sa décision de fin d'année. 1 élève attend le résultat de l'examen."
    );
    assert_eq!(c.suite.ecran, "notes.fin_d_annee");
    assert_eq!(e.classes[0].libelle, "CM2 A · 2 à réinscrire");
    assert_eq!(e.classes[1].libelle, "CM2 B");
    // L'année de travail est encore l'ancienne : on ne répartit pas la nouvelle.
    assert!(e.repartir.is_none());
    let carte = |x: &coeur::accueil::Aujourdhui| {
        x.cartes
            .iter()
            .find(|c| c.code == "reinscriptions")
            .map(|c| (c.nombre, c.phrase.clone()))
    };
    let x = aujourdhui(&pool, &m.ctx, LE).await.expect("accueil");
    assert_eq!(
        carte(&x),
        Some((2, "2 élèves à réinscrire en 2027-2028.".into()))
    );
    let tard = aujourdhui(&pool, &m.ctx, date!(2027 - 11 - 01)).await;
    assert_eq!(carte(&tard.expect("accueil")), None);

    // Ce que le geste fera ; Sow, sans décision, a été envoyée quand même.
    let mut choix = vec![
        coche(de(&e, bah)),
        coche(de(&e, camara)),
        coche(de(&e, sow)),
    ];
    let p = apercu(&pool, &m.ctx, a, &choix, LE).await.expect("aperçu");
    assert_eq!(p.titre, "Réinscrire 2 élèves en 2027-2028 ?");
    assert_eq!(p.bouton, "Réinscrire 2 élèves");
    assert_eq!(p.a_savoir[0], "1 élève passe en 7ème Année.");
    assert_eq!(p.a_savoir[1], "1 élève redouble en CM2.");
    assert!(p.a_savoir.iter().any(|s| s.starts_with("Aucun tarif")));
    assert!(p.a_savoir.iter().any(|s| s.contains("sera clôturée")));
    assert!(p.a_savoir.last().expect("fin").starts_with("1 élève coché"));
    assert!(p.arrivee.is_none(), "avant la rentrée : le premier jour");
    // La décision de Camara change entre-temps : rien n'est écrit pour elle.
    decision(&pool, camara, "admis", Some("7E")).await;
    choix.truncate(2);
    let e = confirmer(&pool, &m.ctx, &VueReinscription::default(), a, &choix, None)
        .await
        .expect("confirmer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Réinscription faite : BAH Aïssatou.")
    );
    assert_eq!(e.refus.len(), 1);
    assert!(
        e.refus[0].starts_with("CAMARA Aïssatou : Sa décision"),
        "{:?}",
        e.refus
    );
    let l = de(&e, bah);
    assert_eq!(
        (l.etat.as_str(), l.cochable, l.encaisser == l.annulable),
        ("Réinscrite en 7ème Année", false, true)
    );
    assert_eq!(e.resume, "1 élève réinscrit sur 4");
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT count(*) FROM inscription WHERE annee_scolaire_id = '{}' AND date_entree = '2027-10-01'", a.0)
        )
        .await,
        1
    );
    // Plus rien à faire pour elle : l'aperçu le dit.
    assert_eq!(
        code(apercu(&pool, &m.ctx, a, &choix[..1], LE).await),
        "RIEN_A_REINSCRIRE"
    );
    // Filtres, recherche par nom et par matricule.
    let filtre = |groupe, texte: Option<&str>| VueReinscription {
        groupe,
        texte: texte.map(Into::into),
        ..Default::default()
    };
    let f = filtre(Some(GroupeReinscription::PasEncore), None);
    let e = ecran_reinscription(&pool, &m.ctx, &f)
        .await
        .expect("filtre");
    assert_eq!((e.lignes.len(), e.compte.as_str()), (2, "2 sur 4 élèves"));
    let e = ecran_reinscription(&pool, &m.ctx, &filtre(None, Some("diallo")))
        .await
        .expect("nom");
    assert_eq!(e.lignes[0].inscription, diallo);
    let matricule = e.lignes[0].detail.split(" · ").nth(1).expect("matricule");
    let e = ecran_reinscription(&pool, &m.ctx, &filtre(None, Some(matricule)))
        .await
        .expect("matricule");
    assert_eq!((e.lignes.len(), e.lignes[0].inscription), (1, diallo));
    let e = ecran_reinscription(
        &pool,
        &m.ctx,
        &VueReinscription {
            classe: Some(m.cm2b),
            ..Default::default()
        },
    )
    .await
    .expect("classe");
    assert_eq!(cartes(&e)[0], ("Élèves", "1"));
    // Un groupe vide n'a plus de carte : on revient à tous.
    let e = ecran_reinscription(
        &pool,
        &m.ctx,
        &filtre(Some(GroupeReinscription::Bloques), None),
    )
    .await
    .expect("vide");
    assert_eq!(e.lignes.len(), 4);
    // L'ancienne année close, la répartition s'ouvre.
    decider_d_office(&pool).await;
    cloturer_d_office(&pool, m.annee.0).await;
    let e = voir(&pool, &m).await;
    assert_eq!(e.repartir.expect("répartir").ecran, "eleves.classes");
}

#[sqlx::test(migrations = false)]
async fn quittent_l_ecole_et_serie(pool: PgPool) {
    let m = preparer(&pool).await;
    decider_d_office(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    decision(&pool, bah, "admis", Some("7E")).await;
    // La base n'accepte l'absence de suite qu'au dernier niveau : on fait comme si.
    executer(&pool, "ALTER TABLE decision_fin_annee DISABLE TRIGGER USER").await;
    decision(&pool, camara, "admis", None).await;
    executer(&pool, "ALTER TABLE decision_fin_annee ENABLE TRIGGER USER").await;
    let a = suivante(&pool, &m).await;
    let e = voir(&pool, &m).await;
    // Pas de collège dans l'école.
    let l = de(&e, bah);
    assert_eq!((l.etat.as_str(), l.cochable), ("Change d'école", false));
    assert_eq!(l.signaux, ["Admise en 7ème Année, que l'école n'a pas."]);
    assert_eq!(de(&e, camara).etat, "Fin de la scolarité");
    assert!(cartes(&e).contains(&("Quittent", "2")));
    let x = aujourdhui(&pool, &m.ctx, LE).await.expect("accueil");
    let n = x.cartes.iter().find(|c| c.code == "reinscriptions");
    assert_eq!(n.expect("carte").nombre, 1, "Diallo seulement");
    // Un niveau à séries : on la choisit ici.
    executer(
        &pool,
        "INSERT INTO niveau_serie (id, niveau_id, serie_id)
         SELECT gen_random_uuid(), n.id, s.id FROM niveau n, serie s WHERE n.code = 'CM2'",
    )
    .await;
    let e = voir(&pool, &m).await;
    let l = de(&e, diallo);
    assert!(l.series.len() > 1 && l.serie.is_none());
    let mut c = coche(l);
    assert_eq!(
        code(apercu(&pool, &m.ctx, a, std::slice::from_ref(&c), LE).await),
        "SERIE_REQUISE"
    );
    c.serie = Some(l.series[1].code.clone());
    let choix = [c];
    apercu(&pool, &m.ctx, a, &choix, LE).await.expect("aperçu");
    let e = confirmer(&pool, &m.ctx, &VueReinscription::default(), a, &choix, None)
        .await
        .expect("confirmer");
    assert!(e.fait.is_some(), "{:?}", e.refus);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription i JOIN serie s ON s.id = i.serie_id
                  WHERE i.annee_scolaire_id = '{}' AND s.code = '{}'",
                a.0,
                choix[0].serie.as_deref().expect("série")
            )
        )
        .await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn une_dette_bloque(pool: PgPool) {
    let (m, a) = preparee(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let [bah, camara] = [m.eleves[0], m.eleves[1]];
    assert!(
        de(&voir(&pool, &m).await, bah).cochable,
        "sans règle, rien ne bloque"
    );
    poser_politique(
        &pool,
        &m.ctx,
        &DemandePolitique {
            annee: m.annee,
            consequence: Consequence::BloquerReinscription,
            type_frais: None,
            jours_apres_echeance: 0,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    let e = voir(&pool, &m).await;
    let l = de(&e, bah);
    assert_eq!(l.etat, "Doit 600\u{a0}000\u{a0}GNF");
    assert!(l.bloque && !l.cochable);
    // On règle l'ancienne année, pas la nouvelle.
    assert_eq!(l.encaisser, Some(bah));
    assert!(cartes(&e).contains(&("Bloqués", "2")));
    accorder_derogation(
        &pool,
        &m.ctx,
        &DemandeDerogation {
            inscription: camara,
            consequence: Consequence::BloquerReinscription,
            motif: "Promesse".into(),
            date_fin: None,
        },
    )
    .await
    .expect("dérogation");
    let e = voir(&pool, &m).await;
    assert!(de(&e, camara).cochable && de(&e, bah).bloque);
    // La même condition que la proposition et que le refus.
    let p = proposer_reinscriptions(&pool, &m.ctx, a).await.expect("p");
    assert!(p[0].blocage.is_some() && p[1].blocage.is_none());
}

async fn frais_de(pool: &PgPool, i: InscriptionId) -> FraisId {
    FraisId(
        sqlx::query_scalar(
            "SELECT id FROM frais_du WHERE inscription_id = $1 AND deleted_at IS NULL",
        )
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("frais"),
    )
}

fn paiement(annee: AnneeScolaireId, frais: FraisId, date: Date) -> DemandePaiement {
    DemandePaiement {
        annee,
        mode: "ESPECES".into(),
        montant: 50_000,
        payeur: "Mariama Bah".into(),
        tuteur: None,
        reference: None,
        date: Some(date),
        lignes: vec![Ligne {
            frais,
            montant: 50_000,
        }],
    }
}

#[sqlx::test(migrations = false)]
async fn annuler_une_reinscription(pool: PgPool) {
    let (m, a) = preparee(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    poser_tarif(
        &pool,
        &m.ctx,
        &DemandeTarif {
            annee: a,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 700_000,
        },
    )
    .await
    .expect("tarif");
    let bah = m.eleves[0];
    let compte_de = |table: &str, i: InscriptionId| {
        format!(
            "SELECT count(*) FROM {table} WHERE inscription_id = '{}' AND deleted_at IS NULL",
            i.0
        )
    };
    let vue = VueReinscription::default();
    let premiere = faire(&pool, &m, a, bah).await;
    assert_eq!(compter(&pool, &compte_de("frais_du", premiere)).await, 1);
    assert_eq!(compter(&pool, &compte_de("tutelle", premiere)).await, 1);
    // La décision change après coup : signalé, à refaire.
    decision(&pool, bah, "redouble", Some("CM2")).await;
    let e = voir(&pool, &m).await;
    assert_eq!(
        de(&e, bah).signaux,
        ["Sa décision dit : redouble en CM2. Annuler cette réinscription pour la refaire."]
    );
    assert_eq!(
        code(annuler(&pool, &m.prof, &vue, a, premiere).await),
        "INTERDIT"
    );
    let e = annuler(&pool, &m.ctx, &vue, a, premiere)
        .await
        .expect("annuler");
    assert!(e.fait.expect("fait").starts_with("Réinscription annulée"));
    assert_eq!(compter(&pool, &compte_de("frais_du", premiere)).await, 0);
    assert_eq!(compter(&pool, &compte_de("tutelle", premiere)).await, 0);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM echeance_eleve x JOIN frais_du f ON f.id = x.frais_du_id
              WHERE f.deleted_at IS NOT NULL AND x.deleted_at IS NULL"
        )
        .await,
        0
    );
    // Refaite au bon niveau : ses frais reviennent.
    let seconde = faire(&pool, &m, a, bah).await;
    assert_ne!(premiere, seconde);
    assert_eq!(compter(&pool, &compte_de("frais_du", seconde)).await, 1);
    // Payée (l'année est ouverte aujourd'hui) : on ne l'annule plus.
    let jour = OffsetDateTime::now_utc().date();
    let f = frais_de(&pool, seconde).await;
    let recu = encaisser(&pool, &m.ctx, &paiement(a, f, jour))
        .await
        .expect("payé avant la rentrée");
    assert_eq!(
        code(annuler_reinscription(&pool, &m.ctx, seconde).await),
        "REINSCRIPTION_PAYEE"
    );
    // La base aussi refuse de retirer un frais payé.
    assert_eq!(
        commun::refus(
            &pool,
            &format!(
                "UPDATE frais_du SET deleted_at = now() WHERE id = '{}'",
                f.0
            )
        )
        .await
        .code(),
        "FRAIS_PAYE"
    );
    let v: i64 = sqlx::query_scalar("SELECT version FROM paiement WHERE id = $1")
        .bind(recu.id.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_paiement(&pool, &m.ctx, recu.id, v, "Erreur")
        .await
        .expect("reçu annulé");
    // Un fait de l'année s'y rattache : c'est un départ.
    ouvrir_calendrier(
        &pool,
        &m.ctx,
        a,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    let c = classe(&pool, &m.ctx, a, "CM2 X").await;
    let b = placer_plusieurs(&pool, &m.ctx, &[(seconde, c)]).await;
    assert!(b.expect("placer").refus.is_empty());
    executer(
        &pool,
        &format!(
            "INSERT INTO absence (id, ecole_id, annee_scolaire_id, inscription_id, classe_id, date,
                                  demi_journee, type, signalee_par)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, classe_id, '2027-10-04', 'matin',
                    'absence', modifie_par
               FROM inscription WHERE id = '{}'",
            seconde.0
        ),
    )
    .await;
    assert_eq!(
        code(annuler_reinscription(&pool, &m.ctx, seconde).await),
        "REINSCRIPTION_COMMENCEE"
    );
    executer(&pool, "UPDATE absence SET deleted_at = now()").await;
    annuler_reinscription(&pool, &m.ctx, seconde)
        .await
        .expect("annulée");
    assert_eq!(
        code(annuler_reinscription(&pool, &m.ctx, bah).await),
        "PAS_UNE_REINSCRIPTION"
    );
}

#[sqlx::test(migrations = false)]
async fn a_deux_postes(pool: PgPool) {
    let (m, a) = preparee(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    poser_tarif(
        &pool,
        &m.ctx,
        &DemandeTarif {
            annee: a,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 700_000,
        },
    )
    .await
    .expect("tarif");
    let bah = m.eleves[0];
    let jour = OffsetDateTime::now_utc().date();
    let vue = VueReinscription::default();
    for tour in 0..4 {
        let e = voir(&pool, &m).await;
        let choix = [coche(de(&e, bah))];
        let (x, y) = tokio::join!(
            confirmer(&pool, &m.ctx, &vue, a, &choix, None),
            confirmer(&pool, &m.ctx, &vue, a, &choix, None)
        );
        let faits = [x.expect("x"), y.expect("y")]
            .iter()
            .filter(|e| e.fait.is_some())
            .count();
        assert_eq!(faits, 1, "tour {tour}");
        let i = de(&voir(&pool, &m).await, bah).annulable.expect("faite");
        // Payer et annuler en même temps : l'un des deux seulement.
        let p = paiement(a, frais_de(&pool, i).await, jour);
        let (paye, annulee) = tokio::join!(
            encaisser(&pool, &m.ctx, &p),
            annuler_reinscription(&pool, &m.ctx, i)
        );
        assert!(paye.is_ok() != annulee.is_ok(), "{paye:?} {annulee:?}");
        if let Ok(r) = paye {
            annuler_paiement(&pool, &m.ctx, r.id, 1, "Essai")
                .await
                .expect("reçu annulé");
            annuler_reinscription(&pool, &m.ctx, i)
                .await
                .expect("annulée");
        }
    }
}

#[sqlx::test(migrations = false)]
async fn apres_la_rentree(pool: PgPool) {
    let (m, a) = preparee(&pool).await;
    decider_d_office(&pool).await;
    cloturer_d_office(&pool, m.annee.0).await;
    let bah = m.eleves[0];
    let e = voir(&pool, &m).await;
    let choix = [coche(de(&e, bah))];
    let le = date!(2027 - 11 - 12);
    let p = apercu(&pool, &m.ctx, a, &choix, le).await.expect("aperçu");
    assert_eq!(p.arrivee.expect("date").date, le);
    assert!(p.a_savoir.iter().any(|s| s.ends_with("à la répartition.")));
    let e = confirmer(
        &pool,
        &m.ctx,
        &VueReinscription::default(),
        a,
        &choix,
        Some(le),
    )
    .await
    .expect("confirmer");
    let i = de(&e, bah).annulable.expect("faite");
    let d: Date = sqlx::query_scalar("SELECT date_entree FROM inscription WHERE id = $1")
        .bind(i.0)
        .fetch_one(&pool)
        .await
        .expect("date");
    assert_eq!(d, le);
    // Partie ensuite : on peut la réinscrire si elle revient, et l'écran le raconte.
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET statut = 'abandon', date_sortie = '2027-12-01' WHERE id = '{}'",
            i.0
        ),
    )
    .await;
    let e = voir(&pool, &m).await;
    let l = de(&e, bah);
    assert!(l.cochable && l.annulable.is_none());
    assert_eq!(l.signaux, ["Déjà réinscrite, puis partie le 01/12/2027."]);
    let p = proposer_reinscriptions(&pool, &m.ctx, a).await.expect("p");
    assert!(p.iter().all(|r| !r.deja_reinscrit), "partie : à réinscrire");
    // Elle revient en janvier.
    let retour = [coche(l)];
    let vue = VueReinscription::default();
    let e = confirmer(&pool, &m.ctx, &vue, a, &retour, Some(date!(2028 - 01 - 10)))
        .await
        .expect("retour");
    assert!(
        e.refus.is_empty() && de(&e, bah).annulable.is_some(),
        "{:?}",
        e.refus
    );
    assert_eq!(
        code(annuler_reinscription(&pool, &m.ctx, i).await),
        "ELEVE_PARTI"
    );
}

/// Réinscrit avant la clôture : la recherche garde la classe actuelle, et la caisse mène d'une
/// année à l'autre ; un frère ajouté au reçu est pris dans l'année du reçu.
#[sqlx::test(migrations = false)]
async fn la_caisse_entre_deux_inscriptions(pool: PgPool) {
    let (m, a) = preparee(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    poser_tarif(
        &pool,
        &m.ctx,
        &DemandeTarif {
            annee: a,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 700_000,
        },
    )
    .await
    .expect("tarif");
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let bah2 = faire(&pool, &m, a, bah).await;
    let camara2 = faire(&pool, &m, a, camara).await;
    let t = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(
        (t[0].inscription, t[0].detail.as_str()),
        (bah, "CM2 A · 2026-2027")
    );
    let ouvrir = async |i: &[InscriptionId]| {
        encaissement(
            &pool,
            &m.ctx,
            i,
            None,
            None,
            OffsetDateTime::now_utc().date(),
        )
        .await
    };
    let e = ouvrir(&[bah]).await.expect("compte");
    assert_eq!(e.titre, "BAH Aïssatou · CM2 A");
    let autre = &e.eleves[0].autres_annees[0];
    assert_eq!(autre.inscription, bah2);
    assert_eq!(
        autre.phrase,
        "Pour 2027-2028, il reste 700\u{a0}000\u{a0}GNF à payer."
    );
    let e = ouvrir(&[bah2]).await.expect("compte");
    assert_eq!(e.titre, "BAH Aïssatou · 2027-2028");
    assert_eq!(e.eleves[0].autres_annees[0].inscription, bah);
    // Camara, trouvée dans l'année en cours, rejoint le reçu de l'année suivante.
    let e = ouvrir(&[bah2, camara, bah]).await.expect("compte");
    let i: Vec<_> = e.eleves.iter().map(|x| x.inscription).collect();
    assert_eq!(i, [bah2, camara2]);
    // Diallo n'y est pas inscrite : un reçu ne règle qu'une année.
    assert_eq!(code(ouvrir(&[bah2, diallo]).await), "RECU_UNE_ANNEE");
}
