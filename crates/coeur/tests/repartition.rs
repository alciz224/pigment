//! Tranche T1 scolarité, sous-étape S2 : placer, placer plusieurs, retirer, proposer, effectifs.

mod commun;

use coeur::Erreur;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::classes::{DemandeClasse, creer_classe};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::{DemandeSalle, ajouter_cycles, creer_salle};
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire, quitter};
use coeur::scolarite::lecture::{self, Filtre};
use coeur::scolarite::repartition::{
    DemandeProposition, effectifs, placer, placer_plusieurs, proposer_repartition,
    retirer_de_la_classe,
};
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use commun::{compter, installer, membre};
use domaine::enums::{LienTutelle, Sexe, StatutInscription, TypeSalle};
use domaine::id::{AnneeScolaireId, ClasseId, InscriptionId, SalleId, TuteurId};
use domaine::repartition::{Contrainte, Critere};
use sqlx::PgPool;
use time::macros::date;

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

/// Une école (primaire et lycée), l'année 2026-2027, ses calendriers.
async fn preparer(pool: &PgPool) -> (Contexte, AnneeScolaireId) {
    let ctx = installer(pool).await;
    ajouter_cycles(pool, &ctx, &["LYCEE".into()])
        .await
        .expect("lycée");
    let annee = ouvrir_annee(
        pool,
        &ctx,
        &DemandeAnnee {
            annee: "2026-2027".into(),
            date_debut: date!(2026 - 10 - 01),
            date_fin: date!(2027 - 06 - 30),
        },
    )
    .await
    .expect("année")
    .id;
    for (cycle, decoupage) in [("PRIMAIRE", "TRIMESTRIEL"), ("LYCEE", "SEMESTRIEL")] {
        ouvrir_calendrier(
            pool,
            &ctx,
            annee,
            &DemandeCalendrier {
                cycle: cycle.into(),
                type_periode: decoupage.into(),
                base_notation: None,
                afficher_rang: true,
            },
        )
        .await
        .expect("calendrier");
    }
    (ctx, annee)
}

async fn classe(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    niveau: &str,
    serie: Option<&str>,
    nom: &str,
    salle: Option<SalleId>,
) -> ClasseId {
    creer_classe(
        pool,
        ctx,
        annee,
        &DemandeClasse {
            niveau: niveau.into(),
            serie: serie.map(str::to_owned),
            nom: nom.into(),
            salle,
            titulaire: None,
        },
    )
    .await
    .expect("classe")
}

async fn tuteur(pool: &PgPool, ctx: &Contexte) -> TuteurId {
    creer_tuteur(
        pool,
        ctx,
        &FicheTuteur {
            nom: "Diallo".into(),
            prenom: "Mariama".into(),
            telephone: None,
            profession: None,
        },
    )
    .await
    .expect("tuteur")
}

/// Un élève inscrit ; avec un contact principal si `contact` est donné.
async fn eleve(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    nom: &str,
    sexe: Sexe,
    (niveau, serie): (&str, Option<&str>),
    contact: Option<TuteurId>,
) -> InscriptionId {
    let i = inscrire(
        pool,
        ctx,
        &DemandeInscription {
            annee,
            eleve: EleveAInscrire::Nouveau(EtatCivil {
                nom: nom.into(),
                prenom: "Fanta".into(),
                sexe,
                date_naissance: Some(date!(2015 - 03 - 02)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            niveau: niveau.into(),
            serie: serie.map(str::to_owned),
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire")
    .inscription;
    if let Some(t) = contact {
        rattacher_tuteur(
            pool,
            ctx,
            &DemandeTutelle {
                inscription: i,
                tuteur: t,
                lien: LienTutelle::Mere,
                contact_principal: true,
                acces_portail: None,
            },
        )
        .await
        .expect("contact principal");
    }
    i
}

async fn classe_de(pool: &PgPool, i: InscriptionId) -> Option<uuid::Uuid> {
    sqlx::query_scalar!("SELECT classe_id FROM inscription WHERE id = $1", i.0)
        .fetch_one(pool)
        .await
        .expect("lire")
}

async fn suffixe(pool: &PgPool, i: InscriptionId) -> Option<i16> {
    sqlx::query_scalar!(
        "SELECT suffixe_homonyme FROM inscription WHERE id = $1",
        i.0
    )
    .fetch_one(pool)
    .await
    .expect("lire")
}

// --- Placer ------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn placer_un_eleve(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let b = classe(&pool, &ctx, annee, "CM2", None, "CM2 B", None).await;
    let cm1 = classe(&pool, &ctx, annee, "CM1", None, "CM1 A", None).await;
    let se = classe(&pool, &ctx, annee, "11E", Some("SE"), "11E SE", None).await;
    let sans_contact = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        None,
    )
    .await;
    let x = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let lyceen = eleve(
        &pool,
        &ctx,
        annee,
        "Sow",
        Sexe::Masculin,
        ("11E", Some("SM")),
        Some(t),
    )
    .await;

    assert_eq!(
        code(placer(&pool, &ctx, sans_contact, a).await),
        "CONTACT_PRINCIPAL_MANQUANT"
    );
    assert_eq!(
        code(placer(&pool, &ctx, x, cm1).await),
        "CLASSE_AUTRE_NIVEAU"
    );
    assert_eq!(
        code(placer(&pool, &ctx, lyceen, se).await),
        "CLASSE_AUTRE_SERIE"
    );
    assert_eq!(
        code(placer(&pool, &ctx, x, ClasseId(uuid::Uuid::now_v7())).await),
        "INTROUVABLE"
    );
    assert_eq!(
        code(placer(&pool, &ctx, InscriptionId::nouveau(), a).await),
        "INTROUVABLE"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM inscription WHERE classe_id IS NOT NULL"
        )
        .await,
        0
    );

    assert!(placer(&pool, &ctx, x, a).await.expect("placer").is_empty());
    assert_eq!(classe_de(&pool, x).await, Some(a.0));
    assert_eq!(code(placer(&pool, &ctx, x, a).await), "DEJA_DANS_LA_CLASSE");
    let ligne = sqlx::query!(
        "SELECT reparti_le, modifie_par, appareil_id FROM inscription WHERE id = $1",
        x.0
    )
    .fetch_one(&pool)
    .await
    .expect("lire");
    assert!(ligne.reparti_le.is_some());
    assert_eq!(ligne.modifie_par, Some(ctx.utilisateur_id.0));
    assert_eq!(ligne.appareil_id, Some(ctx.appareil_id.0));

    // Un homonyme arrive : les deux sont numérotés ; le premier déplacé, plus de numéro.
    let y = eleve(
        &pool,
        &ctx,
        annee,
        "BAH",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    placer(&pool, &ctx, y, a).await.expect("homonyme");
    assert_eq!(
        (suffixe(&pool, x).await, suffixe(&pool, y).await),
        (Some(1), Some(2))
    );
    placer(&pool, &ctx, x, b).await.expect("déplacer");
    assert_eq!(classe_de(&pool, x).await, Some(b.0));
    assert_eq!(
        (suffixe(&pool, x).await, suffixe(&pool, y).await),
        (None, None)
    );

    // Parti : ne se place plus.
    quitter(
        &pool,
        &ctx,
        y,
        StatutInscription::Abandon,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("départ");
    assert_eq!(code(placer(&pool, &ctx, y, b).await), "ELEVE_PARTI");
}

#[sqlx::test(migrations = false)]
async fn salle_trop_petite_signalee(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let salle = creer_salle(
        &pool,
        &ctx,
        &DemandeSalle {
            nom: "Salle 1".into(),
            capacite: Some(1),
            type_salle: TypeSalle::Ordinaire,
            partageable: false,
        },
    )
    .await
    .expect("salle");
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", Some(salle)).await;
    let x = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let y = eleve(
        &pool,
        &ctx,
        annee,
        "Sow",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    assert!(placer(&pool, &ctx, x, a).await.expect("x").is_empty());
    let avert = placer(&pool, &ctx, y, a)
        .await
        .expect("y placé malgré la salle");
    assert_eq!(avert.len(), 1);
    assert_eq!(avert[0].code, "SALLE_TROP_PETITE");
    let e = effectifs(&pool, &ctx, annee).await.expect("effectifs");
    assert!(e.classes[0].depassement);
}

#[sqlx::test(migrations = false)]
async fn placer_plusieurs_succes_partiel(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let cm1 = classe(&pool, &ctx, annee, "CM1", None, "CM1 A", None).await;
    let x = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let y = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let z = eleve(
        &pool,
        &ctx,
        annee,
        "Sow",
        Sexe::Feminin,
        ("CM2", None),
        None,
    )
    .await;
    let w = eleve(
        &pool,
        &ctx,
        annee,
        "Camara",
        Sexe::Masculin,
        ("CM2", None),
        Some(t),
    )
    .await;
    // L'ordre de la demande fixe l'ordre des homonymes : y avant x.
    let bilan = placer_plusieurs(&pool, &ctx, &[(y, a), (z, a), (x, a), (y, a), (w, cm1)])
        .await
        .expect("placer");
    assert_eq!(bilan.places, [y, x]);
    let refus: Vec<(InscriptionId, &str)> = bilan
        .refus
        .iter()
        .map(|r| (r.inscription, r.code))
        .collect();
    assert_eq!(
        refus,
        [
            (z, "CONTACT_PRINCIPAL_MANQUANT"),
            (y, "DEMANDE_EN_DOUBLE"),
            (w, "CLASSE_AUTRE_NIVEAU")
        ]
    );
    assert_eq!(
        (suffixe(&pool, y).await, suffixe(&pool, x).await),
        (Some(1), Some(2))
    );
    assert_eq!(classe_de(&pool, z).await, None);
}

#[sqlx::test(migrations = false)]
async fn retirer_de_la_classe_puis_replacer(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let x = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let y = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    assert_eq!(
        code(retirer_de_la_classe(&pool, &ctx, x).await),
        "NON_REPARTI"
    );
    assert_eq!(
        code(retirer_de_la_classe(&pool, &ctx, InscriptionId::nouveau()).await),
        "INTROUVABLE"
    );
    placer_plusieurs(&pool, &ctx, &[(x, a), (y, a)])
        .await
        .expect("placer");
    retirer_de_la_classe(&pool, &ctx, x).await.expect("retirer");
    assert_eq!(classe_de(&pool, x).await, None);
    assert_eq!(
        (suffixe(&pool, x).await, suffixe(&pool, y).await),
        (None, None)
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE id = '{}' AND reparti_le IS NULL",
                x.0
            )
        )
        .await,
        1
    );
    // Revenu, il est le second homonyme (ordre de répartition, D88).
    placer(&pool, &ctx, x, a).await.expect("replacer");
    assert_eq!(
        (suffixe(&pool, y).await, suffixe(&pool, x).await),
        (Some(1), Some(2))
    );
    quitter(
        &pool,
        &ctx,
        y,
        StatutInscription::Exclu,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("départ");
    assert_eq!(
        code(retirer_de_la_classe(&pool, &ctx, y).await),
        "ELEVE_PARTI"
    );
}

// --- Proposer ----------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn proposer_puis_confirmer(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let demande = |criteres: Vec<Critere>, contraintes: Vec<Contrainte>| DemandeProposition {
        annee,
        niveau: "CM2".into(),
        serie: None,
        classes: Vec::new(),
        criteres,
        contraintes,
        effectif_max: None,
    };
    assert_eq!(
        code(proposer_repartition(&pool, &ctx, &demande(vec![], vec![])).await),
        "AUCUNE_CLASSE"
    );
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let b = classe(&pool, &ctx, annee, "CM2", None, "CM2 B", None).await;
    // Par ordre alphabétique : Bah F, Barry F, Camara F, Diallo M, Keita M, Sow M.
    let mut ins = Vec::new();
    for (nom, sexe) in [
        ("Sow", Sexe::Masculin),
        ("Bah", Sexe::Feminin),
        ("Keita", Sexe::Masculin),
        ("Barry", Sexe::Feminin),
        ("Diallo", Sexe::Masculin),
        ("Camara", Sexe::Feminin),
    ] {
        ins.push(eleve(&pool, &ctx, annee, nom, sexe, ("CM2", None), Some(t)).await);
    }
    let sans_contact = eleve(
        &pool,
        &ctx,
        annee,
        "Touré",
        Sexe::Feminin,
        ("CM2", None),
        None,
    )
    .await;
    let lyceen = eleve(
        &pool,
        &ctx,
        annee,
        "Sylla",
        Sexe::Feminin,
        ("11E", Some("SM")),
        Some(t),
    )
    .await;
    let [sow, bah, keita, barry, diallo, camara] = ins[..] else {
        panic!("six élèves")
    };

    // Alphabétique seul : un par ci, un par là.
    let p = proposer_repartition(&pool, &ctx, &demande(vec![], vec![]))
        .await
        .expect("proposer");
    let ou = |i: InscriptionId| {
        p.affectations
            .iter()
            .find(|(x, _)| *x == i)
            .map(|(_, c)| *c)
    };
    assert_eq!(
        [bah, barry, camara, diallo, keita, sow].map(ou),
        [a, b, a, b, a, b].map(Some)
    );
    assert_eq!(p.non_places.len(), 1);
    assert_eq!(
        (p.non_places[0].inscription, p.non_places[0].code),
        (sans_contact, "CONTACT_PRINCIPAL_MANQUANT")
    );
    assert!(ou(lyceen).is_none());
    // Rien n'est écrit par une proposition.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM inscription WHERE classe_id IS NOT NULL"
        )
        .await,
        0
    );

    // Filles-garçons, et Bah imposée en B.
    let p = proposer_repartition(
        &pool,
        &ctx,
        &demande(
            vec![Critere::FillesGarcons],
            vec![Contrainte::Imposer {
                inscription: bah.0,
                classe: b.0,
            }],
        ),
    )
    .await
    .expect("proposer");
    let ou = |i: InscriptionId| {
        p.affectations
            .iter()
            .find(|(x, _)| *x == i)
            .map(|(_, c)| *c)
    };
    assert_eq!(ou(bah), Some(b));
    for c in [a, b] {
        let filles = [bah, barry, camara]
            .into_iter()
            .filter(|&i| ou(i) == Some(c))
            .count();
        let garcons = [diallo, keita, sow]
            .into_iter()
            .filter(|&i| ou(i) == Some(c))
            .count();
        assert!(filles.abs_diff(garcons) <= 1);
    }

    // La direction confirme : tout est placé ; les effectifs suivent.
    let bilan = placer_plusieurs(&pool, &ctx, &p.affectations)
        .await
        .expect("confirmer");
    assert_eq!(bilan.places.len(), 6);
    assert!(bilan.refus.is_empty());
    let e = effectifs(&pool, &ctx, annee).await.expect("effectifs");
    assert_eq!((e.inscrits, e.repartis, e.non_repartis), (8, 6, 2));
    assert_eq!((e.filles, e.garcons), (5, 3));
    assert_eq!(
        e.classes.iter().map(|c| c.effectif).collect::<Vec<_>>(),
        [3, 3]
    );

    // Une nouvelle proposition tient compte des élèves déjà placés ; effectif maximum.
    let tardive = eleve(
        &pool,
        &ctx,
        annee,
        "Bangoura",
        Sexe::Masculin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let p = proposer_repartition(
        &pool,
        &ctx,
        &DemandeProposition {
            effectif_max: Some(3),
            ..demande(vec![], vec![])
        },
    )
    .await
    .expect("proposer");
    assert!(p.affectations.is_empty());
    assert!(
        p.non_places
            .iter()
            .any(|n| n.inscription == tardive && n.code == "PLUS_DE_PLACE")
    );

    // Au lycée, la série est exigée.
    let lycee = DemandeProposition {
        niveau: "11E".into(),
        ..demande(vec![], vec![])
    };
    assert_eq!(
        code(proposer_repartition(&pool, &ctx, &lycee).await),
        "SERIE_REQUISE"
    );
}

#[sqlx::test(migrations = false)]
async fn effectifs_et_departs(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let x = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let y = eleve(
        &pool,
        &ctx,
        annee,
        "Sow",
        Sexe::Masculin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let z = eleve(
        &pool,
        &ctx,
        annee,
        "Keita",
        Sexe::Masculin,
        ("CM2", None),
        Some(t),
    )
    .await;
    placer_plusieurs(&pool, &ctx, &[(x, a), (y, a)])
        .await
        .expect("placer");
    quitter(
        &pool,
        &ctx,
        y,
        StatutInscription::Transfere,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("transfert");
    quitter(
        &pool,
        &ctx,
        z,
        StatutInscription::Abandon,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("abandon");
    let e = effectifs(&pool, &ctx, annee).await.expect("effectifs");
    assert_eq!((e.inscrits, e.repartis, e.non_repartis), (1, 1, 0));
    assert_eq!(e.classes[0].effectif, 1);
    assert_eq!(
        e.departs,
        [
            (StatutInscription::Abandon, 1),
            (StatutInscription::Transfere, 1)
        ]
    );
    let liste = lecture::inscriptions(&pool, &ctx, annee, Filtre::Classe(a))
        .await
        .expect("liste");
    assert_eq!(
        liste.len(),
        2,
        "le parti reste dans l'historique de la classe"
    );
}

#[sqlx::test(migrations = false)]
async fn permissions(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let x = eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Sexe::Feminin,
        ("CM2", None),
        Some(t),
    )
    .await;
    let comptable = membre(&pool, &ctx, "622000222", "comptable").await;
    let censeur = membre(&pool, &ctx, "622000333", "censeur").await;
    assert_eq!(code(placer(&pool, &comptable, x, a).await), "INTERDIT");
    assert_eq!(
        code(retirer_de_la_classe(&pool, &comptable, x).await),
        "INTERDIT"
    );
    assert_eq!(code(effectifs(&pool, &comptable, annee).await), "INTERDIT");
    let d = DemandeProposition {
        annee,
        niveau: "CM2".into(),
        serie: None,
        classes: Vec::new(),
        criteres: Vec::new(),
        contraintes: Vec::new(),
        effectif_max: None,
    };
    assert_eq!(
        code(proposer_repartition(&pool, &comptable, &d).await),
        "INTERDIT"
    );
    // Le censeur répartit (D97).
    proposer_repartition(&pool, &censeur, &d)
        .await
        .expect("proposer");
    placer(&pool, &censeur, x, a).await.expect("censeur");
}

// --- Concurrence -------------------------------------------------------------------------

/// Deux postes placent chacun un homonyme dans la même classe au même moment : la classe
/// verrouillée sérialise les recalculs, les deux sont numérotés.
#[sqlx::test(migrations = false)]
async fn deux_placements_simultanes_d_homonymes(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    for tour in 0..5 {
        let c = classe(
            &pool,
            &ctx,
            annee,
            "CM2",
            None,
            &format!("CM2 {tour}"),
            None,
        )
        .await;
        let x = eleve(
            &pool,
            &ctx,
            annee,
            "Bah",
            Sexe::Feminin,
            ("CM2", None),
            Some(t),
        )
        .await;
        let y = eleve(
            &pool,
            &ctx,
            annee,
            "Bah",
            Sexe::Feminin,
            ("CM2", None),
            Some(t),
        )
        .await;
        let (r1, r2) = tokio::join!(placer(&pool, &ctx, x, c), placer(&pool, &ctx, y, c));
        r1.expect("x");
        r2.expect("y");
        let mut s = [suffixe(&pool, x).await, suffixe(&pool, y).await];
        s.sort();
        assert_eq!(s, [Some(1), Some(2)], "tour {tour}");
    }
}

/// Placer et faire partir le même élève au même moment : jamais un parti qui change de classe.
#[sqlx::test(migrations = false)]
async fn placer_et_quitter_simultanes(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let t = tuteur(&pool, &ctx).await;
    let a = classe(&pool, &ctx, annee, "CM2", None, "CM2 A", None).await;
    let b = classe(&pool, &ctx, annee, "CM2", None, "CM2 B", None).await;
    for _ in 0..5 {
        let x = eleve(
            &pool,
            &ctx,
            annee,
            "Bah",
            Sexe::Feminin,
            ("CM2", None),
            Some(t),
        )
        .await;
        placer(&pool, &ctx, x, a).await.expect("placer en A");
        let (p, q) = tokio::join!(
            placer(&pool, &ctx, x, b),
            quitter(
                &pool,
                &ctx,
                x,
                StatutInscription::Abandon,
                Some(date!(2027 - 01 - 10))
            )
        );
        q.expect("le départ passe toujours");
        let classe = classe_de(&pool, x).await;
        match p {
            Ok(_) => assert_eq!(classe, Some(b.0), "déplacé puis parti"),
            Err(e) => {
                assert!(
                    ["ELEVE_PARTI", "MODIFIEE_ENTRE_TEMPS"].contains(&e.code()),
                    "{e:?}"
                );
                assert_eq!(classe, Some(a.0));
            }
        }
    }
}
