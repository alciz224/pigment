//! « Départs et exeats » (B49, D-109) : noter où va l'élève, imprimer l'exeat, emporter le
//! dossier, décider pour ceux qui ne viennent plus, et revenir en arrière.

mod commun;

use coeur::Famille;
use coeur::accueil::aujourdhui;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::justification::{DemandeJustification, justifier};
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, annuler_arret, inscrire};
use coeur::scolarite::transferts::{
    DossierFinAnnee, DossierTransfert, annuler_transfert, exeat_apres_depart,
};
use coeur::vues::departs::{
    DemandeAnnulerDepart, DemandeDeparts, DemandePartir, DossierVoulu, EcranDeparts, FeuilleDepart,
    GroupeDepart, LigneDepart, RaisonDepart, annuler, chercher, dossier, ecran_departs, papier,
    partir, preparer, voir,
};
use commun::notes::{Monde, code, evaluation, notee, noter, ouvrir_la_caisse, preparer as monde};
use commun::{cloturer_d_office, compter, decider_d_office, executer, id, membre, refus};
use domaine::enums::{DemiJournee, Justificatif, StatutAbsence, TypeAbsence};
use domaine::id::{AbsenceId, EleveId, InscriptionId, TransfertId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 11 - 20);

async fn voir_tout(pool: &PgPool, m: &Monde, g: Option<GroupeDepart>) -> EcranDeparts {
    ecran_departs(
        pool,
        &m.ctx,
        &DemandeDeparts {
            groupe: g,
            ..DemandeDeparts::default()
        },
        LE,
    )
    .await
    .expect("écran")
}

fn quitter(i: InscriptionId, raison: RaisonDepart) -> DemandePartir {
    DemandePartir {
        inscription: i,
        raison,
        date: Some(date!(2026 - 11 - 18)),
        motif: Some("Mutation du père".into()),
        destination: Some("École de Kankan".into()),
    }
}

async fn part(pool: &PgPool, m: &Monde, d: &DemandePartir) -> EcranDeparts {
    partir(pool, &m.ctx, &DemandeDeparts::default(), d, LE)
        .await
        .expect("partir")
}

async fn feuille(pool: &PgPool, m: &Monde, i: InscriptionId) -> FeuilleDepart {
    preparer(pool, &m.ctx, i, LE).await.expect("feuille")
}

fn seule(e: &EcranDeparts) -> &LigneDepart {
    assert_eq!(e.lignes.len(), 1, "{:?}", e.lignes);
    &e.lignes[0]
}

fn nombre(e: &EcranDeparts, g: GroupeDepart) -> &str {
    &e.cartes
        .iter()
        .find(|c| c.groupe == g)
        .expect("carte")
        .nombre
}

fn raisons(f: &FeuilleDepart) -> Vec<RaisonDepart> {
    f.raisons.iter().map(|r| r.raison).collect()
}

async fn etat(pool: &PgPool, i: InscriptionId) -> (String, Option<Date>, Option<String>, bool) {
    sqlx::query_as(
        "SELECT statut, date_sortie, motif_sortie, classe_id IS NOT NULL FROM inscription WHERE id = $1",
    )
    .bind(i.0)
    .fetch_one(pool)
    .await
    .expect("inscription")
}

fn annulation(i: InscriptionId, t: Option<TransfertId>, version: i64) -> DemandeAnnulerDepart {
    DemandeAnnulerDepart {
        inscription: i,
        transfert: t,
        version,
        motif: t.map(|_| "La famille reste".into()),
    }
}

async fn appel(pool: &PgPool, m: &Monde, jour: Date, absents: &[InscriptionId]) {
    let b = faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(jour),
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: absents
                .iter()
                .map(|i| LigneAppel {
                    inscription: *i,
                    genre: TypeAbsence::Absence,
                    minutes_retard: None,
                    heure_depart: None,
                    commentaire: None,
                })
                .collect(),
        },
    )
    .await
    .expect("appel");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

async fn eleve_de(pool: &PgPool, i: InscriptionId) -> EleveId {
    EleveId(
        sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("élève"),
    )
}

/// D26 : l'exeat se note, s'imprime, son dossier s'emporte ; annulé avec un motif, l'élève
/// retrouve sa classe et l'exeat reste dans la liste.
#[sqlx::test(migrations = false)]
async fn un_exeat_de_bout_en_bout(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let e = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    noter(&pool, &m.prof, e, &[notee(bah, "14")]).await;
    let v = voir_tout(&pool, &m, None).await;
    assert_eq!(v.resume, "Aucun départ en 2026-2027.");
    assert_eq!(v.vide.as_deref(), Some("Aucun départ en 2026-2027."));

    let trouves = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(trouves.len(), 1, "{trouves:?}");
    assert!(trouves[0].libelle.ends_with("· CM2 A"), "{trouves:?}");
    let f = feuille(&pool, &m, bah).await;
    assert_eq!(raisons(&f), [RaisonDepart::AutreEcole, RaisonDepart::Arret]);
    assert_eq!((f.date, f.date_fixe, f.empeche), (LE, false, None));
    assert!(f.contact.is_some());

    let v = part(&pool, &m, &quitter(bah, RaisonDepart::AutreEcole)).await;
    assert_eq!(v.resume, "1 départ en 2026-2027, dont 1 avec un exeat.");
    let l = seule(&v);
    assert_eq!(l.etat, "Exeat remis");
    assert!(
        l.quand.ends_with("le 18/11/2026 vers École de Kankan"),
        "{}",
        l.quand
    );
    let t = v.ouvrir.expect("fiche").transfert.expect("exeat");
    assert_eq!(l.transfert, Some(t));

    let f = voir(&pool, &m.ctx, bah, Some(t)).await.expect("fiche");
    assert!(f.peut_imprimer && !f.peut_exeat);
    assert!(
        f.dossier[0].starts_with("Le dossier contient sa fiche et 1 note."),
        "{:?}",
        f.dossier
    );
    // Sans liaison avec le cloud, on ne promet pas Internet.
    assert!(f.dossier[1].contains("clé USB"), "{:?}", f.dossier);
    let p = papier(&pool, &m.ctx, t, LE).await.expect("papier");
    assert!(p.code.starts_with("TR-"), "{}", p.code);
    assert_eq!(p.fait_le, "Fait le 20/11/2026");
    let sur = |titre: &str| {
        p.lignes
            .iter()
            .find(|l| l.titre == titre)
            .map(|l| l.texte.as_str())
    };
    assert_eq!(sur("Classe"), Some("CM2 A"));
    assert_eq!(sur("Dernier jour"), Some("18/11/2026"));
    assert_eq!(sur("Nouvelle école"), Some("École de Kankan"));

    let d = dossier(&pool, &m.ctx, &DossierVoulu::Transfert(t))
        .await
        .expect("dossier");
    assert!(
        d.nom.starts_with("Dossier BAH ") && d.nom.ends_with(" 2026-2027.json"),
        "{}",
        d.nom
    );
    let lu: DossierTransfert = serde_json::from_str(&d.contenu).expect("lisible");
    assert_eq!((lu.code, lu.notes.len()), (p.code, 1));
    assert!(!d.contenu.contains("Mariama"), "jamais les tuteurs");

    // Déjà parti : la recherche le dit, et mène à son départ.
    let trouves = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(trouves[0].transfert, Some(t));
    assert!(trouves[0].libelle.contains("le 18/11/2026"), "{trouves:?}");
    let f = feuille(&pool, &m, bah).await;
    assert_eq!(f.transfert, Some(t));
    assert!(f.raisons.is_empty() && f.empeche.is_some(), "{f:?}");

    let a = voir(&pool, &m.ctx, bah, Some(t))
        .await
        .expect("fiche")
        .annulable
        .expect("annulable");
    assert!(a.motif);
    let mut sans = annulation(bah, Some(t), a.version);
    sans.motif = Some("  ".into());
    let vue = DemandeDeparts {
        groupe: Some(GroupeDepart::Exeats),
        ..DemandeDeparts::default()
    };
    assert_eq!(
        code(annuler(&pool, &m.ctx, &vue, &sans, LE).await),
        "MOTIF_REQUIS"
    );
    let v = annuler(
        &pool,
        &m.ctx,
        &vue,
        &annulation(bah, Some(t), a.version),
        LE,
    )
    .await
    .expect("annuler");
    let l = seule(&v);
    assert_eq!(l.etat, "Exeat annulé");
    assert!(l.quand.ends_with(": La famille reste"), "{}", l.quand);
    assert_eq!(nombre(&v, GroupeDepart::Tous), "0");
    assert_eq!(etat(&pool, bah).await, ("inscrit".into(), None, None, true));
    assert_eq!(code(papier(&pool, &m.ctx, t, LE).await), "TRANSFERT_ANNULE");
    let f = voir(&pool, &m.ctx, bah, Some(t)).await.expect("fiche");
    assert!(!f.peut_imprimer && f.annulable.is_none(), "{f:?}");
}

/// Un arrêt se note avec son motif, s'annule (l'élève retrouve tout), ou devient un exeat quand
/// la famille le demande plus tard, daté du départ.
#[sqlx::test(migrations = false)]
async fn un_arret_se_reprend_ou_devient_un_exeat(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let e = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    noter(&pool, &m.prof, e, &[notee(bah, "14")]).await;
    let v = part(&pool, &m, &quitter(bah, RaisonDepart::Arret)).await;
    assert!(v.ouvrir.is_none());
    let l = seule(&v);
    assert_eq!(l.etat, "A arrêté l'école");
    assert!(l.quand.ends_with(": Mutation du père"), "{}", l.quand);
    assert_eq!(
        etat(&pool, bah).await,
        (
            "abandon".into(),
            Some(date!(2026 - 11 - 18)),
            Some("Mutation du père".into()),
            true
        )
    );
    let f = voir(&pool, &m.ctx, bah, None).await.expect("fiche");
    assert!(f.peut_exeat && !f.peut_imprimer);
    let a = f.annulable.expect("annulable");
    assert!(!a.motif);
    assert_eq!(
        code(annuler_arret(&pool, &m.ctx, bah, a.version - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let vue = DemandeDeparts::default();
    annuler(&pool, &m.ctx, &vue, &annulation(bah, None, a.version), LE)
        .await
        .expect("retour");
    assert_eq!(etat(&pool, bah).await, ("inscrit".into(), None, None, true));
    assert_eq!(
        code(annuler_arret(&pool, &m.ctx, bah, a.version + 1).await),
        "ELEVE_DEJA_INSCRIT"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM note").await, 1);

    // Il arrête de nouveau ; la famille revient chercher l'exeat.
    part(&pool, &m, &quitter(bah, RaisonDepart::Arret)).await;
    let f = feuille(&pool, &m, bah).await;
    assert_eq!(raisons(&f), [RaisonDepart::AutreEcole]);
    assert!(f.raisons[0].titre.ends_with("demande son exeat"));
    assert_eq!(
        (f.date, f.date_fixe, f.motif.as_str()),
        (date!(2026 - 11 - 18), true, "Mutation du père")
    );
    let v = part(
        &pool,
        &m,
        &DemandePartir {
            date: None,
            ..quitter(bah, RaisonDepart::AutreEcole)
        },
    )
    .await;
    assert_eq!(nombre(&v, GroupeDepart::Arrets), "0");
    assert_eq!(nombre(&v, GroupeDepart::Exeats), "1");
    assert_eq!(
        etat(&pool, bah).await,
        ("transfere".into(), Some(date!(2026 - 11 - 18)), None, true)
    );
    assert_eq!(
        code(exeat_apres_depart(&pool, &m.ctx, bah, None, None).await),
        "EXEAT_DEJA_EMIS"
    );
    assert_eq!(
        code(annuler_arret(&pool, &m.ctx, bah, 1).await),
        "EXEAT_EMIS"
    );
    // Un élève inscrit n'a pas d'exeat « après son départ ».
    assert_eq!(
        code(exeat_apres_depart(&pool, &m.ctx, m.eleves[1], None, None).await),
        "ELEVE_DEJA_INSCRIT"
    );
}

/// Un élève exclu demande son exeat : il l'a, et reste exclu ; l'annuler ne le ramène pas.
#[sqlx::test(migrations = false)]
async fn un_exclu_a_son_exeat(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET statut = 'exclu', date_sortie = '2026-11-10' WHERE id = '{}'",
            bah.0
        ),
    )
    .await;
    let v = voir_tout(&pool, &m, None).await;
    assert_eq!(seule(&v).etat, "Exclusion");
    let f = voir(&pool, &m.ctx, bah, None).await.expect("fiche");
    assert!(f.peut_exeat && f.annulable.is_none(), "{f:?}");
    assert_eq!(
        code(annuler_arret(&pool, &m.ctx, bah, 1).await),
        "ELEVE_EXCLU"
    );
    let v = part(&pool, &m, &quitter(bah, RaisonDepart::AutreEcole)).await;
    let t = v.ouvrir.expect("fiche").transfert.expect("exeat");
    let l = seule(&v);
    assert_eq!(l.etat, "Exeat remis");
    assert!(l.quand.starts_with("Exclu"), "{}", l.quand);
    let (statut, sortie, ..) = etat(&pool, bah).await;
    assert_eq!(
        (statut.as_str(), sortie),
        ("exclu", Some(date!(2026 - 11 - 10)))
    );
    let d = dossier(&pool, &m.ctx, &DossierVoulu::Transfert(t))
        .await
        .expect("dossier");
    assert!(!d.contenu.to_lowercase().contains("exclu"), "{}", d.contenu);
    // Tant que l'exeat est émis, l'exclusion ne se défait pas toute seule.
    assert_eq!(
        refus(
            &pool,
            &format!(
                "UPDATE inscription SET statut = 'inscrit', date_sortie = NULL WHERE id = '{}'",
                bah.0
            )
        )
        .await
        .code(),
        "EXEAT_EMIS"
    );
    let a = voir(&pool, &m.ctx, bah, Some(t))
        .await
        .expect("fiche")
        .annulable
        .expect("annulable");
    assert!(a.phrase.contains("reste exclu"), "{}", a.phrase);
    annuler_transfert(&pool, &m.ctx, t, a.version, "Erreur")
        .await
        .expect("annuler");
    assert_eq!(etat(&pool, bah).await.0, "exclu");
}

/// D156 : ceux qui ne viennent plus passent d'abord, avec le dernier jour vu et le contact ;
/// après une décision, on reste sur la liste.
#[sqlx::test(migrations = false)]
async fn decider_pour_ceux_qui_ne_viennent_plus(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    executer(&pool, "UPDATE annee_scolaire SET delai_abandon_jours = 2").await;
    appel(&pool, &m, date!(2026 - 11 - 02), &[camara]).await;
    for jour in [
        date!(2026 - 11 - 03),
        date!(2026 - 11 - 04),
        date!(2026 - 11 - 05),
    ] {
        appel(&pool, &m, jour, &[bah, camara]).await;
    }
    let v = voir_tout(&pool, &m, None).await;
    assert_eq!(nombre(&v, GroupeDepart::ADecider), "2");
    assert_eq!(v.lignes.len(), 2, "d'abord ceux à décider");
    // Le plus longtemps absent d'abord, jamais vu depuis son entrée.
    assert_eq!(v.lignes[0].inscription, camara);
    assert!(v.lignes[0].quand.starts_with("Jamais présente"));
    let f = feuille(&pool, &m, camara).await;
    assert_eq!(f.date, date!(2026 - 10 - 01), "le jour de son entrée");
    assert_eq!(v.lignes[1].etat, "3 jours d'absence");
    assert!(
        v.lignes[1].quand.ends_with("le 02/11/2026"),
        "{}",
        v.lignes[1].quand
    );
    let a = aujourdhui(&pool, &m.ctx, LE).await.expect("aujourd'hui");
    let carte = a
        .cartes
        .iter()
        .find(|c| c.code == "partis_sans_exeat")
        .expect("carte");
    assert_eq!((carte.nombre, carte.ecran), (2, "eleves.depart"));

    let f = feuille(&pool, &m, bah).await;
    assert_eq!(f.date, date!(2026 - 11 - 02), "son dernier jour ici");
    assert!(f.aide_date.is_some());
    assert!(
        f.signaux[0].starts_with("3 jours d'absence de suite"),
        "{:?}",
        f.signaux
    );
    assert!(
        f.signaux.iter().any(|s| s.starts_with("Reste à payer")),
        "{:?}",
        f.signaux
    );
    // Des absences justifiées se voient : malade n'est pas parti.
    let (absence, version): (uuid::Uuid, i64) = sqlx::query_as(
        "SELECT id, version FROM absence WHERE inscription_id = $1 AND date = '2026-11-05'",
    )
    .bind(bah.0)
    .fetch_one(&pool)
    .await
    .expect("absence");
    justifier(
        &pool,
        &m.ctx,
        AbsenceId(absence),
        version,
        &DemandeJustification {
            statut: StatutAbsence::Justifiee,
            motif: Some("MALADIE".into()),
            justificatif: Some(Justificatif::MotTuteur),
            commentaire: None,
        },
    )
    .await
    .expect("justifier");
    let vue = DemandeDeparts {
        groupe: Some(GroupeDepart::ADecider),
        ..DemandeDeparts::default()
    };
    let v = partir(
        &pool,
        &m.ctx,
        &vue,
        &quitter(camara, RaisonDepart::Arret),
        LE,
    )
    .await
    .expect("décider");
    let l = seule(&v);
    assert!(l.a_noter && l.quand.ends_with("absences justifiées"));
    // Vu de nouveau : plus rien à décider, et la carte s'éteint.
    appel(&pool, &m, date!(2026 - 11 - 06), &[]).await;
    let v = ecran_departs(&pool, &m.ctx, &vue, LE).await.expect("écran");
    assert_eq!(
        v.vide.as_deref(),
        Some("Personne n'est absent depuis plus de 2 jours d'appel.")
    );
    let a = aujourdhui(&pool, &m.ctx, LE).await.expect("aujourd'hui");
    assert!(a.cartes.iter().all(|c| c.code != "partis_sans_exeat"));
}

/// Daté de son dernier jour de présence, un départ n'emporte pas les absences marquées depuis ;
/// daté d'avance, l'élève reste sur la feuille d'appel jusque-là.
#[sqlx::test(migrations = false)]
async fn le_dernier_jour_fait_foi(pool: PgPool) {
    let m = monde(&pool).await;
    executer(
        &pool,
        "UPDATE annee_scolaire SET transmettre_absences_transfert = true",
    )
    .await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    appel(&pool, &m, date!(2026 - 11 - 02), &[bah]).await;
    appel(&pool, &m, date!(2026 - 11 - 03), &[]).await;
    appel(&pool, &m, date!(2026 - 11 - 04), &[bah]).await;
    let e = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    let absent = commun::notes::statut(bah, domaine::enums::StatutNote::Absent);
    noter(&pool, &m.prof, e, &[absent]).await;
    let mut d = quitter(bah, RaisonDepart::AutreEcole);
    d.date = Some(date!(2026 - 11 - 03));
    let v = part(&pool, &m, &d).await;
    let t = v.ouvrir.and_then(|o| o.transfert).expect("exeat");
    let d = dossier(&pool, &m.ctx, &DossierVoulu::Transfert(t))
        .await
        .expect("dossier");
    let lu: DossierTransfert = serde_json::from_str(&d.contenu).expect("lisible");
    let jours: Vec<Date> = lu
        .absences
        .expect("absences")
        .iter()
        .map(|a| a.date)
        .collect();
    assert_eq!(jours, [date!(2026 - 11 - 02)]);
    assert!(lu.notes.is_empty(), "{:?}", lu.notes);

    let mut d = quitter(camara, RaisonDepart::Arret);
    d.date = Some(date!(2026 - 11 - 27));
    let v = part(&pool, &m, &d).await;
    assert!(
        seule(&v).quand.starts_with("Part le 27/11/2026"),
        "{}",
        seule(&v).quand
    );
    for (jour, la) in [(LE, true), (date!(2026 - 11 - 30), false)] {
        let f = coeur::vues::feuille_d_appel(&pool, &m.ctx, m.cm2a, jour, None, None, None)
            .await
            .expect("feuille");
        assert_eq!(
            f.lignes.iter().any(|l| l.inscription == camara),
            la,
            "{jour}"
        );
    }
}

/// D-046 : reçu ailleurs, l'exeat ne s'annule plus ; reçu malgré une annulation, on le dit.
#[sqlx::test(migrations = false)]
async fn ce_que_l_autre_ecole_en_a_fait(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let t = part(&pool, &m, &quitter(bah, RaisonDepart::AutreEcole))
        .await
        .ouvrir
        .and_then(|o| o.transfert)
        .expect("exeat");
    let u = part(&pool, &m, &quitter(camara, RaisonDepart::AutreEcole))
        .await
        .ouvrir
        .and_then(|o| o.transfert)
        .expect("exeat");
    annuler_transfert(&pool, &m.ctx, u, 1, "Erreur")
        .await
        .expect("annuler");
    for (x, malgre) in [(t, false), (u, true)] {
        executer(
            &pool,
            &format!(
                "INSERT INTO accuse_transfert (id, ecole_id, annee_scolaire_id, transfert_id, recu_le,
                                               malgre_annulation)
                 SELECT '{}', ecole_id, annee_scolaire_id, id, '2026-11-19', {malgre}
                   FROM transfert WHERE id = '{}'",
                id(),
                x.0
            ),
        )
        .await;
    }
    let v = voir_tout(&pool, &m, Some(GroupeDepart::Exeats)).await;
    let l = |t| v.lignes.iter().find(|l| l.transfert == Some(t)).expect("l");
    assert!(l(t).etat.ends_with("le 19/11/2026"), "{}", l(t).etat);
    assert_eq!(l(u).ton, "alerte");
    assert_eq!(nombre(&v, GroupeDepart::Tous), "1", "Camara est ici");
    let f = voir(&pool, &m.ctx, bah, Some(t)).await.expect("fiche");
    assert!(f.annulable.is_none() && f.peut_imprimer);
    assert_eq!(f.dossier.len(), 1);
    let f = voir(&pool, &m.ctx, camara, Some(u)).await.expect("fiche");
    assert!(f.alerte.is_some_and(|a| a.contains("s'entendre")));
}

/// Un changement de classe n'est pas un départ (D21), un élève réinscrit n'est plus parti, et
/// l'exeat d'un élève revenu reste dans les exeats.
#[sqlx::test(migrations = false)]
async fn seuls_les_vrais_departs(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let e = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    noter(&pool, &m.prof, e, &[notee(bah, "14")]).await;
    let c = changer_de_classe(&pool, &m.ctx, bah, m.cm2b, date!(2026 - 11 - 10))
        .await
        .expect("changer");
    assert!(c.nouvelle_inscription);
    assert!(voir_tout(&pool, &m, None).await.vide.is_some());
    // Son départ se compte une fois, dans sa dernière classe.
    let v = part(&pool, &m, &quitter(c.inscription, RaisonDepart::Arret)).await;
    assert!(seule(&v).detail.starts_with("CM2 B"));

    for (i, raison) in [
        (camara, RaisonDepart::Arret),
        (diallo, RaisonDepart::AutreEcole),
    ] {
        part(&pool, &m, &quitter(i, raison)).await;
        inscrire(
            &pool,
            &m.ctx,
            &DemandeInscription {
                annee: m.annee,
                eleve: EleveAInscrire::Connu(eleve_de(&pool, i).await),
                niveau: "CM2".into(),
                serie: None,
                date_entree: Some(LE),
                redoublant: false,
            },
        )
        .await
        .expect("retour");
    }
    let v = voir_tout(&pool, &m, None).await;
    assert_eq!(seule(&v).inscription, c.inscription);
    assert_eq!(nombre(&v, GroupeDepart::Arrets), "1");
    let v = voir_tout(&pool, &m, Some(GroupeDepart::Exeats)).await;
    assert!(seule(&v).etat.starts_with("Revenu"));
    let f = voir(&pool, &m.ctx, diallo, seule(&v).transfert)
        .await
        .expect("fiche");
    assert!(f.annulable.is_none(), "il est déjà revenu : {f:?}");
    let f = voir(&pool, &m.ctx, camara, None).await.expect("fiche");
    assert!(f.annulable.is_none() && !f.peut_exeat, "{f:?}");
}

/// D-046 point 5 : entre deux années, le dossier de fin d'année se fait d'ici, sans rien noter.
#[sqlx::test(migrations = false)]
async fn changer_d_ecole_entre_deux_annees(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    decider_d_office(&pool).await;
    for (i, d) in [(bah, "admis"), (camara, "redouble")] {
        let suivant = if d == "admis" { "7E" } else { "CM2" };
        executer(
            &pool,
            &format!(
                "UPDATE decision_fin_annee SET decision = '{d}',
                        niveau_suivant_id = (SELECT id FROM niveau WHERE code = '{suivant}')
                  WHERE inscription_id = '{}'",
                i.0
            ),
        )
        .await;
    }
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL
              WHERE inscription_id = '{}'",
            diallo.0
        ),
    )
    .await;
    // Avant la clôture : partir maintenant, ou l'an prochain.
    let f = feuille(&pool, &m, bah).await;
    assert_eq!(
        raisons(&f),
        [
            RaisonDepart::AutreEcole,
            RaisonDepart::Arret,
            RaisonDepart::AnneeProchaine
        ]
    );
    cloturer_d_office(&pool, m.annee.0).await;
    let f = feuille(&pool, &m, bah).await;
    assert_eq!(raisons(&f), [RaisonDepart::AnneeProchaine]);
    assert!(f.raisons[0].detail.starts_with("Admis"), "{:?}", f.raisons);
    assert_eq!(
        code(
            partir(
                &pool,
                &m.ctx,
                &DemandeDeparts::default(),
                &quitter(bah, RaisonDepart::AnneeProchaine),
                LE
            )
            .await
        ),
        "RIEN_A_NOTER"
    );
    let d = dossier(&pool, &m.ctx, &DossierVoulu::FinAnnee(bah))
        .await
        .expect("dossier");
    let lu: DossierFinAnnee = serde_json::from_str(&d.contenu).expect("lisible");
    assert_eq!(lu.niveau_suivant.as_deref(), Some("7E"));
    assert!(
        feuille(&pool, &m, diallo)
            .await
            .empeche
            .is_some_and(|e| e.contains("examen"))
    );

    // L'année suivante : trouvé tant qu'il n'est pas réinscrit ; réinscrit, c'est là-bas.
    let suivante = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année")
    .id;
    let t = chercher(&pool, &m.ctx, "camara").await.expect("chercher");
    assert_eq!(t[0].inscription, camara);
    assert!(t[0].libelle.contains("2026-2027, pas réinscrit"), "{t:?}");
    let nouvelle = inscrire(
        &pool,
        &m.ctx,
        &DemandeInscription {
            annee: suivante,
            eleve: EleveAInscrire::Connu(eleve_de(&pool, camara).await),
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: true,
        },
    )
    .await
    .expect("réinscrire")
    .inscription;
    let t = chercher(&pool, &m.ctx, "camara").await.expect("chercher");
    assert_eq!((t.len(), t[0].inscription), (1, nouvelle));
    assert!(
        feuille(&pool, &m, camara)
            .await
            .empeche
            .is_some_and(|e| e.contains("2027-2028"))
    );
    // Réinscrit d'avance, puis il part cette année-là : son départ se note, pas avant l'entrée.
    let f = feuille(&pool, &m, nouvelle).await;
    assert_eq!(f.date, date!(2027 - 10 - 01));
    let mut d = quitter(nouvelle, RaisonDepart::Arret);
    d.date = Some(date!(2027 - 11 - 18));
    part(&pool, &m, &d).await;
    let t = chercher(&pool, &m.ctx, "camara").await.expect("chercher");
    assert_eq!((t.len(), t[0].inscription, t[0].parti), (1, nouvelle, true));
    assert!(
        feuille(&pool, &m, camara)
            .await
            .empeche
            .is_some_and(|e| e.contains("était ici"))
    );
}

/// Part avant la fin de l'année alors qu'il est déjà réinscrit pour la suivante.
#[sqlx::test(migrations = false)]
async fn deja_reinscrit_pour_l_annee_suivante(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let suivante = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année")
    .id;
    inscrire(
        &pool,
        &m.ctx,
        &DemandeInscription {
            annee: suivante,
            eleve: EleveAInscrire::Connu(eleve_de(&pool, bah).await),
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("réinscrire");
    // L'élève trouvé est celui de l'année en cours.
    let t = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!((t.len(), t[0].inscription), (1, bah));
    let f = feuille(&pool, &m, bah).await;
    assert!(
        f.signaux.iter().any(|s| s.contains("2027-2028")),
        "{:?}",
        f.signaux
    );
}

/// Chacun ce que son rôle permet : l'enseignant rien ; un droit sur deux, la moitié.
#[sqlx::test(migrations = false)]
async fn chacun_selon_son_role(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let vue = DemandeDeparts::default();
    let demande = quitter(bah, RaisonDepart::Arret);
    for e in [
        ecran_departs(&pool, &m.prof, &vue, LE).await.err(),
        chercher(&pool, &m.prof, "bah").await.err(),
        preparer(&pool, &m.prof, bah, LE).await.err(),
        voir(&pool, &m.prof, bah, None).await.err(),
        partir(&pool, &m.prof, &vue, &demande, LE).await.err(),
        annuler_arret(&pool, &m.prof, bah, 1).await.err(),
        exeat_apres_depart(&pool, &m.prof, bah, None, None)
            .await
            .err(),
    ] {
        assert_eq!(e.expect("refus").famille(), Famille::Interdit);
    }
    let secretaire = membre(&pool, &m.ctx, "secretaire", "secretaire").await;
    let sans = |permission: &str| {
        format!(
            "UPDATE role_permission SET deleted_at = now() WHERE deleted_at IS NULL
                AND permission_id = (SELECT id FROM permission WHERE code = '{permission}')
                AND role_id = (SELECT id FROM role WHERE code = 'secretaire')"
        )
    };
    executer(&pool, &sans("transfert.gerer")).await;
    let f = preparer(&pool, &secretaire, bah, LE)
        .await
        .expect("feuille");
    assert_eq!(raisons(&f), [RaisonDepart::Arret]);
    let e = partir(
        &pool,
        &secretaire,
        &vue,
        &quitter(bah, RaisonDepart::AutreEcole),
        LE,
    )
    .await
    .expect_err("exeat");
    assert_eq!(e.famille(), Famille::Interdit);
    assert_eq!(etat(&pool, bah).await.0, "inscrit");
}

/// Deux personnes à la fois : un seul départ, un seul exeat.
#[sqlx::test(migrations = false)]
async fn deux_personnes_a_la_fois(pool: PgPool) {
    let m = monde(&pool).await;
    let vue = DemandeDeparts::default();
    for i in &m.eleves {
        let (a, b) = (
            quitter(*i, RaisonDepart::Arret),
            quitter(*i, RaisonDepart::AutreEcole),
        );
        let (x, y) = tokio::join!(
            partir(&pool, &m.ctx, &vue, &a, LE),
            partir(&pool, &m.ctx, &vue, &b, LE)
        );
        assert!(x.is_ok() || y.is_ok());
    }
    let exeats = compter(
        &pool,
        "SELECT count(*) FROM transfert WHERE statut = 'emis'",
    )
    .await;
    let partis = compter(
        &pool,
        "SELECT count(*) FROM inscription WHERE statut = 'transfere'",
    )
    .await;
    assert_eq!(exeats, partis);
    // Deux exeats demandés ensemble pour un élève déjà parti : un seul code.
    executer(
        &pool,
        "UPDATE transfert SET statut = 'annule', motif_annulation = 'x', annule_le = now(),
                annule_par = (SELECT id FROM utilisateur LIMIT 1) WHERE statut = 'emis'",
    )
    .await;
    executer(
        &pool,
        "UPDATE inscription SET statut = 'abandon', date_sortie = '2026-11-18'",
    )
    .await;
    let bah = m.eleves[0];
    let (x, y) = tokio::join!(
        exeat_apres_depart(&pool, &m.ctx, bah, None, None),
        exeat_apres_depart(&pool, &m.ctx, bah, None, None)
    );
    assert_ne!(x.is_ok(), y.is_ok(), "{x:?} {y:?}");
}

/// Année close : on lit, on imprime, on ne change plus rien ; et on trouve encore les élèves.
#[sqlx::test(migrations = false)]
async fn une_annee_close_ne_change_plus(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let t = part(&pool, &m, &quitter(bah, RaisonDepart::AutreEcole))
        .await
        .ouvrir
        .and_then(|o| o.transfert)
        .expect("exeat");
    part(&pool, &m, &quitter(camara, RaisonDepart::Arret)).await;
    decider_d_office(&pool).await;
    cloturer_d_office(&pool, m.annee.0).await;
    let v = voir_tout(&pool, &m, Some(GroupeDepart::ADecider)).await;
    assert_eq!((v.bloque, v.lignes.len()), (None, 2));
    assert!(v.cartes.iter().all(|c| c.groupe != GroupeDepart::ADecider));
    let vus = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!((vus[0].transfert, vus[0].parti), (Some(t), true));
    assert!(papier(&pool, &m.ctx, t, LE).await.is_ok());
    let f = voir(&pool, &m.ctx, bah, Some(t)).await.expect("fiche");
    assert!(f.annulable.is_none() && f.peut_imprimer, "{f:?}");
    let f = voir(&pool, &m.ctx, camara, None).await.expect("fiche");
    assert!(f.annulable.is_none() && !f.peut_exeat, "{f:?}");
    assert_eq!(
        code(annuler_arret(&pool, &m.ctx, camara, 2).await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        code(exeat_apres_depart(&pool, &m.ctx, camara, None, None).await),
        "ANNEE_CLOTUREE"
    );
}
