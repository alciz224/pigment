//! B46 (D-106) : l'écran « Résultats des examens nationaux ». L'école coche les admis de la liste
//! officielle, donne la série, dit qui n'y est pas, recopie un relevé, et revient sur chaque geste.

mod commun;

use coeur::accueil::aujourdhui;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::ajouter_cycles;
use coeur::examens::nationaux::{
    ContenuReleve, DemandeReleves, LigneReleve, NoteReleve, declarer_admis, declarer_non_admis,
};
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire};
use coeur::scolarite::reinscription::{annuler_reinscription, reinscrire};
use coeur::vues::examens_nationaux::{
    ApercuNationaux, EcranNationaux, EnvoiReleve, GesteCoches, GroupeNationaux, LigneNational,
    VueNationaux, apercu, confirmer, defaire, ecran, enregistrer, fiche, liste_des_admis,
};
use coeur::vues::fin_annee::{self, VueDecisions, ecran_fin_annee};
use coeur::vues::reinscrire::{VueReinscription, ecran_reinscription};
use coeur::{Erreur, Famille, vues};
use commun::notes::{Monde, code, eleve, preparer, une_annee_notee};
use commun::{cloturer_d_office, compter, decider_d_office, executer, membre};
use domaine::enums::Sexe;
use domaine::id::{AnneeScolaireId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

/// Le jour de la liste officielle, après la fin de l'année.
const LE: Date = date!(2027 - 07 - 25);
const RESULTATS: Date = date!(2027 - 07 - 20);

fn vue(groupe: GroupeNationaux) -> VueNationaux {
    VueNationaux {
        groupe: Some(groupe),
        ..Default::default()
    }
}

async fn voir(pool: &PgPool, ctx: &Contexte, v: &VueNationaux) -> EcranNationaux {
    ecran(pool, ctx, v, LE).await.expect("écran")
}

fn de(e: &EcranNationaux, i: InscriptionId) -> &LigneNational {
    e.lignes
        .iter()
        .find(|l| l.inscription == i)
        .expect("la ligne")
}

fn cartes(e: &EcranNationaux) -> Vec<(&'static str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

fn geste(m: &Monde, examen: &str, choix: &[InscriptionId], admis: bool) -> GesteCoches {
    GesteCoches {
        annee: m.annee,
        examen: examen.into(),
        choix: choix.to_vec(),
        admis,
    }
}

async fn cocher(
    pool: &PgPool,
    ctx: &Contexte,
    g: &GesteCoches,
    serie: Option<&str>,
) -> Result<EcranNationaux, Erreur> {
    let v = VueNationaux::default();
    confirmer(pool, ctx, &v, g, RESULTATS, serie.map(str::to_owned), LE).await
}

async fn prevoir(pool: &PgPool, ctx: &Contexte, g: &GesteCoches) -> ApercuNationaux {
    apercu(pool, ctx, g, LE).await.expect("aperçu")
}

async fn decision(pool: &PgPool, i: InscriptionId) -> (String, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT d.decision, n.code, s.code FROM decision_fin_annee d
           LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
           LEFT JOIN serie s ON s.id = d.serie_suivante_id
          WHERE d.inscription_id = $1 AND d.deleted_at IS NULL",
    )
    .bind(i.0)
    .fetch_one(pool)
    .await
    .expect("décision")
}

fn en(
    decision: &str,
    niveau: Option<&str>,
    serie: Option<&str>,
) -> (String, Option<String>, Option<String>) {
    (
        decision.into(),
        niveau.map(str::to_owned),
        serie.map(str::to_owned),
    )
}

/// Tous les élèves attendent l'examen ; l'année est clôturée.
async fn attendre(pool: &PgPool, m: &Monde) {
    decider_d_office(pool).await;
    executer(
        pool,
        "UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL",
    )
    .await;
    cloturer_d_office(pool, m.annee.0).await;
}

async fn annee_suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
    ajouter_cycles(pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    let a = ouvrir_annee(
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
    .id;
    for cycle in ["PRIMAIRE", "COLLEGE"] {
        ouvrir_calendrier(
            pool,
            &m.ctx,
            a,
            &DemandeCalendrier {
                cycle: cycle.into(),
                type_periode: "TRIMESTRIEL".into(),
                base_notation: Some("20".into()),
                afficher_rang: true,
            },
        )
        .await
        .expect("calendrier");
    }
    a
}

/// Un élève de 10ème Année, sans classe.
async fn collegien(pool: &PgPool, m: &Monde, nom: &str) -> InscriptionId {
    inscrire(
        pool,
        &m.ctx,
        &DemandeInscription {
            annee: m.annee,
            eleve: EleveAInscrire::Nouveau(EtatCivil {
                nom: nom.into(),
                prenom: "Ousmane".into(),
                sexe: Sexe::Masculin,
                date_naissance: Some(date!(2011 - 03 - 02)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            niveau: "10E".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire")
    .inscription
}

/// D107, D111, D34 : cocher les admis, dire qui n'est pas sur la liste, l'année close ; les
/// cartes, les phrases, le retour de chaque geste, la carte « Aujourd'hui » qui tombe à zéro.
#[sqlx::test(migrations = false)]
async fn cocher_la_liste_officielle(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let [bah, camara, diallo] = m.eleves[..] else {
        panic!("trois élèves")
    };
    let sow = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    attendre(&pool, &m).await;

    let e = voir(&pool, ctx, &VueNationaux::default()).await;
    assert_eq!(e.annee, Some(m.annee), "l'année close où l'on attend");
    assert_eq!(e.examen.as_deref(), Some("CEE"));
    assert!(e.onglets.is_empty(), "un seul examen : pas d'onglets");
    assert_eq!(e.resume, "CEE · Primaire · CM2 · 4 élèves");
    assert_eq!(
        cartes(&e),
        [
            ("Élèves", "4"),
            ("Sans résultat", "4"),
            ("Admis", "0"),
            ("Non admis", "0")
        ]
    );
    assert!(e.lignes.iter().all(|l| l.cochable && l.retirer.is_none()));
    assert_eq!(de(&e, bah).etat, "Attend son résultat");
    assert_eq!(e.classes.len(), 2);
    assert_eq!(e.classes[0].libelle, "CM2 A · 3 sans résultat");
    assert!(!e.peut_imprimer && e.refuser.is_some());

    let carte = |a: coeur::accueil::Aujourdhui| {
        a.cartes
            .into_iter()
            .find(|c| c.code == "resultats_examens")
            .map(|c| c.phrase)
    };
    let jour = |le| {
        let (pool, ctx) = (pool.clone(), *ctx);
        async move { carte(aujourdhui(&pool, &ctx, le).await.expect("accueil")) }
    };
    assert_eq!(
        jour(date!(2027 - 06 - 15)).await,
        None,
        "l'année court encore"
    );
    assert_eq!(
        jour(LE).await.as_deref(),
        Some("4 élèves attendent un résultat d'examen national.")
    );

    // Ce qui va se passer, puis le geste.
    let g = geste(&m, "CEE", &[bah, camara], true);
    let a = prevoir(&pool, ctx, &g).await;
    assert_eq!(a.titre, "2 élèves admis au CEE ?");
    assert_eq!(
        a.a_savoir,
        [
            "2 élèves passent en 7ème Année.",
            "La famille qui a le portail y voit le résultat."
        ]
    );
    assert!(a.serie.is_none(), "pas de série au collège");
    assert_eq!(
        (a.date.proposee, a.date.min, a.date.max),
        (LE, date!(2026 - 10 - 01), LE)
    );
    // Une date à venir, ou d'avant l'année : refusée, rien d'écrit.
    let v = VueNationaux::default();
    for jour in [date!(2027 - 07 - 26), date!(2026 - 09 - 30)] {
        assert_eq!(
            code(confirmer(&pool, ctx, &v, &g, jour, None, LE).await),
            "DATE_INVALIDE"
        );
    }
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM releve_examen_national").await,
        0
    );
    let e = cocher(&pool, ctx, &g, None).await.expect("admis");
    assert_eq!(e.fait.as_deref(), Some("2 élèves admis au CEE."));
    assert!(e.a_regarder.is_empty());
    assert_eq!(
        cartes(&e),
        [
            ("Élèves", "4"),
            ("Sans résultat", "2"),
            ("Admis", "2"),
            ("Non admis", "0")
        ]
    );
    assert_eq!(de(&e, bah).etat, "Admise");
    assert!(!de(&e, bah).cochable && de(&e, bah).retirer.is_some());
    assert_eq!(decision(&pool, bah).await, en("admis", Some("7E"), None));
    // La date de la liste se propose pour les suivants.
    assert_eq!(
        prevoir(&pool, ctx, &geste(&m, "CEE", &[diallo], true))
            .await
            .date
            .proposee,
        RESULTATS
    );

    // Un geste resté sur un autre poste : ceux qui ont leur résultat ne bougent pas.
    let a = prevoir(&pool, ctx, &geste(&m, "CEE", &[bah, diallo], true)).await;
    assert_eq!(a.titre, "1 élève admis au CEE ?");
    assert!(
        a.a_savoir
            .contains(&"1 élève coché a déjà son résultat : rien ne change.".to_owned())
    );
    assert_eq!(
        code(cocher(&pool, ctx, &geste(&m, "CEE", &[bah], true), None).await),
        "RIEN_A_FAIRE"
    );

    // Pas sur la liste.
    let g = geste(&m, "CEE", &[diallo, sow], false);
    let a = prevoir(&pool, ctx, &g).await;
    assert_eq!(a.a_savoir[0], "2 élèves redoublent en CM2.");
    let e = cocher(&pool, ctx, &g, None).await.expect("non admis");
    assert_eq!(e.fait.as_deref(), Some("2 élèves redoublent en CM2."));
    assert_eq!(e.nature, "Tous les résultats sont connus.");
    assert_eq!(
        decision(&pool, sow).await,
        en("redouble", Some("CM2"), None)
    );
    assert_eq!(jour(LE).await, None, "tombée à zéro");

    // Le retour : non admis par erreur, puis admis par erreur ; l'année est close.
    let e = defaire(&pool, ctx, &v, sow, LE).await.expect("remettre");
    assert_eq!(
        e.fait.as_deref(),
        Some("SOW Aïssatou attend de nouveau son résultat.")
    );
    let e = defaire(&pool, ctx, &v, bah, LE).await.expect("retirer");
    assert_eq!(de(&e, bah).etat, "Attend son résultat");
    for i in [sow, bah] {
        assert_eq!(
            decision(&pool, i).await,
            en("en_attente_examen", None, None)
        );
    }
    assert_eq!(
        code(defaire(&pool, ctx, &v, bah, LE).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Diallo, sur une liste complémentaire : cocher suffit après l'avoir remis en attente.
    defaire(&pool, ctx, &v, diallo, LE).await.expect("remettre");
    let e = cocher(&pool, ctx, &geste(&m, "CEE", &[diallo], true), None)
        .await
        .expect("liste complémentaire");
    assert_eq!(e.fait.as_deref(), Some("DIALLO Aïssatou : admise au CEE."));

    // Filtres : la carte, la classe, le nom, un état vide.
    let e = voir(&pool, ctx, &vue(GroupeNationaux::Admis)).await;
    assert_eq!((e.compte.as_str(), e.lignes.len()), ("2 sur 4 élèves", 2));
    let e = voir(
        &pool,
        ctx,
        &VueNationaux {
            classe: Some(m.cm2b),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(e.lignes.len(), 1);
    let mut cherche = vue(GroupeNationaux::Tous);
    cherche.texte = Some("aissatou camára".into());
    assert_eq!(
        voir(&pool, ctx, &cherche).await.lignes[0].inscription,
        camara
    );
    let e = voir(&pool, ctx, &vue(GroupeNationaux::NonAdmis)).await;
    assert_eq!(e.vide, Some("Aucun élève non admis."));

    // La liste à afficher dans l'école.
    let l = liste_des_admis(&pool, ctx, m.annee, "CEE", None, LE)
        .await
        .expect("liste");
    assert_eq!(
        l.lignes
            .iter()
            .map(|l| l.nom_affiche.as_str())
            .collect::<Vec<_>>(),
        ["CAMARA Aïssatou", "DIALLO Aïssatou"]
    );
    assert_eq!(
        (l.bilan.as_str(), l.mentions),
        ("2 élèves admis sur 4", false)
    );
    assert_eq!(
        code(liste_des_admis(&pool, ctx, m.annee, "CEE", Some(m.cm2b), LE).await),
        "AUCUN_ADMIS"
    );
}

/// Qui fait quoi : la secrétaire recopie, la direction décide, l'enseignant n'y entre pas.
#[sqlx::test(migrations = false)]
async fn les_droits(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    attendre(&pool, &m).await;
    let v = VueNationaux::default();
    let e = ecran(&pool, &m.prof, &v, LE).await.expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
    let g = geste(&m, "CEE", &[bah], true);
    for refus in [
        apercu(&pool, &m.prof, &g, LE).await.expect_err("aperçu"),
        cocher(&pool, &m.prof, &g, None).await.expect_err("cocher"),
        fiche(&pool, &m.prof, bah, LE).await.expect_err("relevé"),
        defaire(&pool, &m.prof, &v, bah, LE)
            .await
            .expect_err("défaire"),
        liste_des_admis(&pool, &m.prof, m.annee, "CEE", None, LE)
            .await
            .expect_err("liste"),
    ] {
        assert_eq!(refus.famille(), Famille::Interdit);
    }

    let secretaire = membre(&pool, &m.ctx, "622000777", "secretaire").await;
    let e = voir(&pool, &secretaire, &v).await;
    assert!(e.refuser.is_none(), "« non admis » est une décision");
    let non = geste(&m, "CEE", &[bah], false);
    for refus in [
        apercu(&pool, &secretaire, &non, LE)
            .await
            .expect_err("aperçu"),
        cocher(&pool, &secretaire, &non, None)
            .await
            .expect_err("non admis"),
    ] {
        assert_eq!(refus.famille(), Famille::Interdit);
    }
    cocher(&pool, &m.ctx, &non, None).await.expect("direction");
    let e = voir(&pool, &secretaire, &v).await;
    assert!(de(&e, bah).remettre.is_none());
    let refus = defaire(&pool, &secretaire, &v, bah, LE)
        .await
        .expect_err("remettre");
    assert_eq!(refus.famille(), Famille::Interdit);
    // Recopier, corriger son erreur : à la secrétaire.
    let camara = m.eleves[1];
    cocher(&pool, &secretaire, &geste(&m, "CEE", &[camara], true), None)
        .await
        .expect("secrétaire");
    defaire(&pool, &secretaire, &v, camara, LE)
        .await
        .expect("retirer");
}

/// Le relevé arrive avant les décisions : il est gardé, et l'écran des décisions propose
/// « admis », plus jamais « attend l'examen » (E-196).
#[sqlx::test(migrations = false)]
async fn avant_la_decision(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    une_annee_notee(&pool, &m, true).await;
    let a = prevoir(&pool, ctx, &geste(&m, "CEE", &[bah], true)).await;
    assert_eq!(
        a.a_savoir[0],
        "1 élève n'a pas encore sa décision de fin d'année : son résultat est gardé, et « admis » y sera proposé."
    );
    let e = cocher(&pool, ctx, &geste(&m, "CEE", &[bah], true), None)
        .await
        .expect("admis");
    assert_eq!(
        e.fait.as_deref(),
        Some("BAH Aïssatou : admise au CEE. Sa décision de fin d'année reste à prendre.")
    );
    assert_eq!(de(&e, bah).etat, "Décision à prendre");
    assert!(!de(&e, bah).cochable && de(&e, bah).renvoi.is_some());
    assert_eq!(e.suite.as_ref().map(|s| s.ecran), Some("notes.fin_d_annee"));
    assert_eq!(cartes(&e)[2], ("À compléter", "1"));
    // « Non admis » ne se dit pas à la place de la décision.
    assert_eq!(
        code(cocher(&pool, ctx, &geste(&m, "CEE", &[camara], false), None).await),
        "RIEN_A_FAIRE"
    );

    let vd = VueDecisions {
        annee: Some(m.annee),
        classe: Some(m.cm2a),
        ..Default::default()
    };
    let d = ecran_fin_annee(&pool, ctx, &vd).await.expect("décisions");
    let l = |i: InscriptionId| {
        d.lignes
            .iter()
            .find(|l| l.inscription == i)
            .expect("la ligne")
    };
    assert_eq!(
        l(bah).etat.as_deref(),
        Some("Proposition : admise en 7ème Année")
    );
    assert_eq!(l(bah).signaux, ["Sur la liste des admis à l'examen"]);
    assert_eq!(
        l(camara).etat.as_deref(),
        Some("Proposition : attend l'examen")
    );
    let propositions = d.a_confirmer.expect("à confirmer").vues;
    fin_annee::confirmer(&pool, ctx, m.cm2a, &propositions, date!(2027 - 06 - 20))
        .await
        .expect("confirmer");
    assert_eq!(decision(&pool, bah).await, en("admis", Some("7E"), None));
    assert_eq!(
        decision(&pool, camara).await,
        en("en_attente_examen", None, None)
    );
    // Des élèves attendent : « Décisions » mène à la liste officielle.
    let d = ecran_fin_annee(&pool, ctx, &vd).await.expect("décisions");
    assert_eq!(d.suite.map(|s| s.ecran), Some("notes.examens_nationaux"));
    let e = voir(&pool, ctx, &VueNationaux::default()).await;
    assert_eq!(de(&e, bah).etat, "Admise");
}

/// Au BEPC, le niveau suivant a des séries : on la donne pour tous les cochés, ou plus tard, sans
/// rouvrir le relevé (E-198). Deux examens : deux onglets.
#[sqlx::test(migrations = false)]
async fn la_serie_apres_le_bepc(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    ajouter_cycles(&pool, ctx, &["COLLEGE".into(), "LYCEE".into()])
        .await
        .expect("cycles");
    ouvrir_calendrier(
        &pool,
        ctx,
        m.annee,
        &DemandeCalendrier {
            cycle: "COLLEGE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    let keita = collegien(&pool, &m, "Keïta").await;
    let barry = collegien(&pool, &m, "Barry").await;
    let sylla = collegien(&pool, &m, "Sylla").await;
    attendre(&pool, &m).await;

    let bepc = VueNationaux {
        examen: Some("BEPC".into()),
        ..Default::default()
    };
    let e = voir(&pool, ctx, &bepc).await;
    assert_eq!(
        e.onglets
            .iter()
            .map(|o| (o.libelle.as_str(), o.detail.as_str(), o.actif))
            .collect::<Vec<_>>(),
        [
            ("CEE · CM2", "3 sans résultat", false),
            ("BEPC · 10ème Année", "3 sans résultat", true)
        ]
    );
    assert_eq!(de(&e, keita).detail, "Sans classe");

    let g = geste(&m, "BEPC", &[keita, barry], true);
    let a = prevoir(&pool, ctx, &g).await;
    let s = a.serie.expect("série demandée");
    assert_eq!(
        (s.etiquette.as_str(), s.obligatoire),
        ("Série en 11ème Année", false)
    );
    assert!(s.choix.iter().any(|c| c.code == "SM"));
    // Sans série : le résultat est gardé, il reste à compléter.
    let e = cocher(&pool, ctx, &g, None).await.expect("sans série");
    assert_eq!(
        e.fait.as_deref(),
        Some("2 élèves admis au BEPC. Pour 2 élèves, la série reste à choisir.")
    );
    assert_eq!(cartes(&e)[2], ("À compléter", "2"));
    let l = de(&e, keita);
    assert_eq!((l.etat, l.cochable), ("Série à choisir", true));
    assert_eq!(
        decision(&pool, keita).await,
        en("en_attente_examen", None, None)
    );
    // Sur la liste, sa série à choisir : personne ne le déclare non admis entre-temps.
    let b = declarer_non_admis(&pool, ctx, m.annee, "BEPC", &[keita], RESULTATS)
        .await
        .expect("bilan");
    assert!(b.redoublent.is_empty());
    assert_eq!(b.refus[0].code, "RELEVE_EXISTANT");
    // Une série inconnue : dite, élève par élève.
    let e = cocher(&pool, ctx, &geste(&m, "BEPC", &[sylla], true), Some("XX"))
        .await
        .expect("série inconnue");
    assert_eq!(
        e.a_regarder,
        ["SYLLA Ousmane : Cette série n'existe pas pour le niveau suivant."]
    );
    assert_eq!(e.fait.as_deref(), Some("Aucun résultat enregistré."));

    // Plus tard : la série, sans toucher au relevé.
    let g = geste(&m, "BEPC", &[keita], true);
    let s = prevoir(&pool, ctx, &g).await.serie.expect("série");
    assert!(s.obligatoire, "elle fait tout le geste");
    let e = cocher(&pool, ctx, &g, Some("SM")).await.expect("série");
    assert_eq!(de(&e, keita).etat, "Admis");
    assert_eq!(
        decision(&pool, keita).await,
        en("admis", Some("11E"), Some("SM"))
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM releve_examen_national WHERE version = 1"
        )
        .await,
        2
    );
    // Le relevé retiré : la série part avec la décision.
    defaire(&pool, ctx, &bepc, keita, LE)
        .await
        .expect("retirer");
    assert_eq!(
        decision(&pool, keita).await,
        en("en_attente_examen", None, None)
    );
}

/// Deux personnes recopient la même liste en même temps : aucune ne perd sa saisie, chaque élève
/// a un seul relevé.
#[sqlx::test(migrations = false)]
async fn deux_personnes_recopient_la_meme_liste(pool: PgPool) {
    let m = preparer(&pool).await;
    attendre(&pool, &m).await;
    let demande = |inverse: bool| {
        let mut ids = m.eleves.clone();
        if inverse {
            ids.reverse();
        }
        DemandeReleves {
            annee: m.annee,
            examen: "CEE".into(),
            date: RESULTATS,
            lignes: ids
                .into_iter()
                .map(|inscription| LigneReleve {
                    inscription,
                    serie_suivante: None,
                    contenu: ContenuReleve::default(),
                })
                .collect(),
        }
    };
    for tour in 1..=3 {
        let (a, b) = (demande(false), demande(true));
        let (x, y) = tokio::join!(
            declarer_admis(&pool, &m.ctx, &a),
            declarer_admis(&pool, &m.ctx, &b)
        );
        let (x, y) = (x.expect("l'une"), y.expect("l'autre"));
        assert_eq!(x.admis.len() + y.admis.len(), 3, "tour {tour}");
        assert!(x.refus.is_empty() && y.refus.is_empty());
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM releve_examen_national WHERE deleted_at IS NULL"
            )
            .await,
            3
        );
        let v = VueNationaux::default();
        for i in &m.eleves {
            defaire(&pool, &m.ctx, &v, *i, LE).await.expect("retirer");
        }
    }
}

/// Le relevé : ses lignes sont prêtes (le programme, puis le relevé d'avant), une ligne sans note
/// n'est pas gardée, la correction est tracée, et la fiche de l'élève montre son résultat (E-197).
#[sqlx::test(migrations = false)]
async fn recopier_un_releve(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    attendre(&pool, &m).await;
    let v = VueNationaux::default();

    let f = fiche(&pool, ctx, bah, LE).await.expect("relevé");
    assert_eq!(
        (f.titre.as_str(), f.sous_titre.as_str()),
        ("Relevé de BAH Aïssatou", "CEE 2026-2027 · CM2 A")
    );
    assert_eq!(
        f.effet.as_deref(),
        Some("Enregistrer le relevé fait passer BAH Aïssatou en 7ème Année.")
    );
    assert_eq!((f.moyenne.as_str(), f.moyenne_sur.as_str()), ("", "20"));
    assert_eq!(
        f.notes
            .iter()
            .map(|n| (
                n.epreuve.as_str(),
                n.note_sur.as_str(),
                n.coefficient.as_str()
            ))
            .collect::<Vec<_>>(),
        [("Mathématiques", "20", "4"), ("Français", "20", "2")]
    );
    assert!(f.mentions.contains(&"Bien".to_owned()));

    let note = |epreuve: &str, note: &str| NoteReleve {
        epreuve: epreuve.into(),
        matiere: None,
        note: Some(note.into()),
        note_sur: Some("10".into()),
        coefficient: Some("2".into()),
    };
    let contenu = ContenuReleve {
        moyenne: Some("7,5".into()),
        moyenne_sur: Some("10".into()),
        mention: Some("Bien".into()),
        numero_candidat: Some("CEE-0412".into()),
        centre: Some("Kaloum 2".into()),
        reference_releve: None,
        notes: vec![note("Calcul", "8"), note("Dictée", " ")],
    };
    let envoi =
        |f: &coeur::vues::examens_nationaux::FicheReleve, contenu: &ContenuReleve| EnvoiReleve {
            inscription: f.inscription,
            releve: f.releve,
            version: f.version,
            date: None,
            serie: None,
            contenu: contenu.clone(),
        };
    // Une date à venir ne passe pas non plus par ici ; une note hors barème non plus.
    let mut futur = envoi(&f, &contenu);
    futur.date = Some(date!(2027 - 08 - 30));
    assert_eq!(
        code(enregistrer(&pool, ctx, &v, futur, LE).await),
        "DATE_INVALIDE"
    );
    let mut trop = contenu.clone();
    trop.moyenne = Some("12".into());
    assert_eq!(
        code(enregistrer(&pool, ctx, &v, envoi(&f, &trop), LE).await),
        "RELEVE_REFUSE"
    );
    let e = enregistrer(&pool, ctx, &v, envoi(&f, &contenu), LE)
        .await
        .expect("enregistrer");
    let l = de(&e, bah);
    assert_eq!(l.resultat.as_deref(), Some("7,50 sur 10 · Bien"));
    assert_eq!(l.detail, "CM2 A · n° CEE-0412");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM note_examen_national").await,
        1,
        "la ligne sans note n'est pas du relevé"
    );
    // Le numéro de la liste officielle se cherche.
    let mut cherche = vue(GroupeNationaux::Tous);
    cherche.texte = Some("0412".into());
    assert_eq!(voir(&pool, ctx, &cherche).await.lignes.len(), 1);

    // Le suivant reprend les épreuves, le barème et le centre ; sans les notes.
    let f2 = fiche(&pool, ctx, camara, LE).await.expect("le suivant");
    assert_eq!(f2.moyenne_sur, "10");
    assert_eq!(f2.centres, ["Kaloum 2"]);
    assert_eq!(
        f2.notes
            .iter()
            .map(|n| (n.epreuve.as_str(), n.note.as_str(), n.note_sur.as_str()))
            .collect::<Vec<_>>(),
        [("Calcul", "", "10")]
    );

    // Corriger, avec la version lue.
    let f = fiche(&pool, ctx, bah, LE).await.expect("relu");
    assert!(f.effet.is_none() && f.date.is_none());
    assert_eq!((f.moyenne.as_str(), f.notes.len()), ("7,50", 1));
    let mut corrige = contenu.clone();
    corrige.mention = Some("Très bien".into());
    let e = enregistrer(&pool, ctx, &v, envoi(&f, &corrige), LE)
        .await
        .expect("corriger");
    assert_eq!(e.fait.as_deref(), Some("BAH Aïssatou : relevé enregistré."));
    assert_eq!(
        code(enregistrer(&pool, ctx, &v, envoi(&f, &corrige), LE).await),
        "MODIFIEE_ENTRE_TEMPS"
    );

    // Sa fiche montre ce que la liste affiche, sans sa moyenne.
    let eleve = de(&e, bah).eleve;
    let fe = vues::fiche_eleve(&pool, ctx, eleve, LE)
        .await
        .expect("fiche");
    assert_eq!(
        fe.parcours[0].examen.as_deref(),
        Some("Admise au CEE · Très bien")
    );
    let l = liste_des_admis(&pool, ctx, m.annee, "CEE", Some(m.cm2a), LE)
        .await
        .expect("liste");
    assert_eq!(l.sous_titre, "Primaire · CM2 · CM2 A");
    assert_eq!(l.lignes[0].mention.as_deref(), Some("Très bien"));
}

/// Déjà réinscrit : son résultat ne se défait pas ; réinscrit comme redoublant, il se règle sans
/// recopier de nouveau. « Réinscriptions » mène à la liste officielle quand seul l'examen manque.
#[sqlx::test(migrations = false)]
async fn et_la_reinscription(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let [bah, camara, diallo] = m.eleves[..] else {
        panic!("trois élèves")
    };
    attendre(&pool, &m).await;
    let suivante = annee_suivante(&pool, &m).await;
    let vr = VueReinscription {
        annee: Some(suivante),
        ..Default::default()
    };
    let r = ecran_reinscription(&pool, ctx, &vr)
        .await
        .expect("réinscrire");
    let conseil = r.decisions.expect("conseil");
    assert_eq!(conseil.suite.ecran, "notes.examens_nationaux");

    let v = VueNationaux::default();
    // L'année suivante existe : celle où l'on attend s'ouvre quand même.
    let e = voir(&pool, ctx, &v).await;
    assert_eq!(e.annee, Some(m.annee));
    assert_eq!(e.annees.len(), 1, "l'année à venir n'a pas de résultats");
    cocher(&pool, ctx, &geste(&m, "CEE", &[bah], true), None)
        .await
        .expect("admis");
    let e = cocher(
        &pool,
        ctx,
        &geste(&m, "CEE", &[camara, diallo], false),
        None,
    )
    .await
    .expect("non admis");
    assert_eq!(
        e.suite.as_ref().map(|s| s.ecran),
        Some("eleves.reinscrire"),
        "tout est connu : la suite"
    );
    let b = reinscrire(&pool, ctx, suivante, &[bah, camara])
        .await
        .expect("réinscrire");
    assert_eq!(b.reinscrits.len(), 2, "{:?}", b.refus);

    let e = voir(&pool, ctx, &v).await;
    assert!(de(&e, bah).retirer.is_none());
    assert!(de(&e, camara).remettre.is_none() && de(&e, diallo).remettre.is_some());
    assert_eq!(de(&e, bah).detail, "CM2 A · déjà réinscrite en 7ème Année");
    for i in [bah, camara] {
        assert_eq!(code(defaire(&pool, ctx, &v, i, LE).await), "DEJA_REINSCRIT");
    }

    // Camara était bien sur la liste : le relevé se recopie, puis sa réinscription se revoit.
    let f = fiche(&pool, ctx, camara, LE).await.expect("relevé");
    let e = enregistrer(
        &pool,
        ctx,
        &v,
        EnvoiReleve {
            inscription: camara,
            releve: f.releve,
            version: f.version,
            date: None,
            serie: None,
            contenu: ContenuReleve::default(),
        },
        LE,
    )
    .await
    .expect("sur la liste");
    assert_eq!(
        e.fait.as_deref(),
        Some("CAMARA Aïssatou : admise au CEE. Sa réinscription est à revoir.")
    );
    let l = de(&e, camara);
    assert_eq!(l.etat, "À compléter");
    assert_eq!(
        l.renvoi.as_ref().map(|r| r.ecran),
        Some("eleves.reinscrire")
    );
    // Après la rentrée, l'année où l'on attend s'ouvre encore ; plus personne : l'année en cours.
    let rentree = date!(2027 - 10 - 15);
    let e = ecran(&pool, ctx, &v, rentree).await.expect("rentrée");
    assert_eq!(e.annee, Some(suivante), "personne n'attend plus");
    defaire(&pool, ctx, &v, diallo, LE).await.expect("remettre");
    let e = ecran(&pool, ctx, &v, rentree).await.expect("rentrée");
    assert_eq!(e.annee, Some(m.annee));
    let nouvelle = b
        .reinscrits
        .iter()
        .find(|(a, _)| *a == camara)
        .map(|(_, n)| n.inscription)
        .expect("réinscrite");
    annuler_reinscription(&pool, ctx, nouvelle)
        .await
        .expect("annuler");
    let e = voir(&pool, ctx, &v).await;
    assert!(de(&e, camara).cochable, "un clic suffit");
    cocher(&pool, ctx, &geste(&m, "CEE", &[camara], true), None)
        .await
        .expect("admise");
    assert_eq!(decision(&pool, camara).await, en("admis", Some("7E"), None));
}

/// Admis par le conseil de l'école, avant l'examen : son nom n'est pas sur la liste officielle, il
/// n'est pas imprimé avec elle. Le cocher ajoute son résultat, sans toucher à la décision.
#[sqlx::test(migrations = false)]
async fn admis_par_l_ecole_seulement(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    attendre(&pool, &m).await;
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'admis', date_decision = '2027-06-20',
                    niveau_suivant_id = (SELECT id FROM niveau WHERE code = '7E')
              WHERE inscription_id = '{}'",
            bah.0
        ),
    )
    .await;
    let v = VueNationaux::default();
    let e = voir(&pool, ctx, &v).await;
    let l = de(&e, bah);
    assert_eq!((l.etat, l.cochable), ("Admise", true));
    assert!(l.signal.is_some() && l.remettre.is_some());
    assert!(!e.peut_imprimer);
    assert_eq!(
        code(liste_des_admis(&pool, ctx, m.annee, "CEE", None, LE).await),
        "AUCUN_ADMIS"
    );
    // Pas de « non admis » par-dessus une décision prise.
    assert_eq!(
        code(cocher(&pool, ctx, &geste(&m, "CEE", &[bah], false), None).await),
        "RIEN_A_FAIRE"
    );
    let g = geste(&m, "CEE", &[bah, camara], true);
    let a = prevoir(&pool, ctx, &g).await;
    assert_eq!(a.a_savoir[0], "1 élève passe en 7ème Année.");
    assert!(a.a_savoir[1].starts_with("1 élève est déjà admis par l'école"));
    let e = cocher(&pool, ctx, &g, None).await.expect("admis");
    assert_eq!(e.fait.as_deref(), Some("2 élèves admis au CEE."));
    assert!(de(&e, bah).signal.is_none() && e.peut_imprimer);
    let prise: Date = sqlx::query_scalar(
        "SELECT date_decision FROM decision_fin_annee WHERE inscription_id = $1",
    )
    .bind(bah.0)
    .fetch_one(&pool)
    .await
    .expect("date");
    assert_eq!(prise, date!(2027 - 06 - 20), "sa décision n'a pas bougé");
}
