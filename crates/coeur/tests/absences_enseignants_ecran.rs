//! Phase 10, B24 (D-083) : « Absences des enseignants », pour la direction et pour l'enseignant,
//! et les cours qu'elles laissent à régler (D55, D105).

mod commun;

use coeur::accueil::aujourdhui;
use coeur::assiduite::{DemandeJourSansCours, declarer_jour_sans_cours};
use coeur::contexte::Contexte;
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::vues::absences_enseignants::{
    DemandeAbsences, EcranAbsences, GroupeAbsence, MomentAbsence, Signaler, Trancher,
    ecran_absences, retirer, signaler, trancher,
};
use coeur::vues::changements::{DemandeChangements, ecran_changements};
use commun::edt::publiee;
use commun::notes::{Monde, code, enseignant, preparer};
use commun::{compter, membre};
use domaine::enums::{MotifJourSansCours, TypeAbsenceEnseignant};
use domaine::id::EnseignantId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const JEUDI: Date = date!(2026 - 11 - 05);
/// La semaine publiée a ses trois cours le lundi matin.
const LUNDI: Date = date!(2026 - 11 - 09);

fn absent(qui: EnseignantId, du: Date, au: Option<Date>) -> Signaler {
    Signaler {
        enseignant: qui,
        genre: TypeAbsenceEnseignant::Absence,
        du,
        au,
        moment: MomentAbsence::Journee,
        minutes: None,
        motif: None,
        commentaire: None,
    }
}

async fn voir(pool: &PgPool, ctx: &Contexte, g: Option<GroupeAbsence>, le: Date) -> EcranAbsences {
    let d = DemandeAbsences {
        groupe: g,
        ..Default::default()
    };
    ecran_absences(pool, ctx, &d, le).await.expect("écran")
}

async fn noter(pool: &PgPool, m: &Monde, d: &Signaler, le: Date) -> EcranAbsences {
    signaler(pool, &m.ctx, &DemandeAbsences::default(), d, le)
        .await
        .expect("signaler")
}

/// Le nombre de la carte « Cours sans enseignant », ou rien.
async fn carte(pool: &PgPool, ctx: &Contexte, le: Date) -> Option<i64> {
    aujourdhui(pool, ctx, le)
        .await
        .expect("aujourd'hui")
        .cartes
        .into_iter()
        .find(|c| c.code == "edt_absents")
        .map(|c| c.nombre)
}

async fn changer(pool: &PgPool, m: &Monde, seance: domaine::id::SeanceId, c: Changement) {
    modifier_seance(
        pool,
        &m.ctx,
        &DemandeModification {
            seance,
            date: LUNDI,
            changement: c,
            motif: "Enseignant absent".into(),
            absence: None,
        },
    )
    .await
    .expect("changer");
}

#[sqlx::test(migrations = false)]
async fn une_absence_de_plusieurs_jours_et_ses_cours(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    assert_eq!(
        voir(&pool, &m.ctx, None, JEUDI).await.date_proposee,
        Some(JEUDI)
    );

    // Du samedi au mardi : le dimanche n'est pas un jour de classe, et ne coupe pas la ligne.
    let e = noter(
        &pool,
        &m,
        &absent(
            m.fiche_prof,
            date!(2026 - 11 - 07),
            Some(date!(2026 - 11 - 10)),
        ),
        JEUDI,
    )
    .await;
    assert_eq!(e.fait.as_deref(), Some("Absence notée."));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM absence_enseignant").await,
        6
    );
    assert_eq!(e.lignes.len(), 1, "une absence, une ligne");
    let l = &e.lignes[0];
    assert_eq!(
        l.quand,
        "Du samedi 07/11/2026 au mardi 10/11/2026, toute la journée (3 jours)"
    );
    assert_eq!((l.nom.as_str(), l.etat), ("Sylla Fanta", "Sans motif"));
    assert_eq!(l.absences.len(), 6);
    assert_eq!(l.cours.as_deref(), Some("2 cours à régler"));
    assert_eq!(l.a_regler_le, Some(LUNDI));
    assert_eq!(e.a_savoir_le, Some(LUNDI));
    assert!(
        e.a_savoir
            .as_deref()
            .is_some_and(|t| t.starts_with("2 cours sont sans enseignant"))
    );
    assert!(e.cartes[2].actif, "à venir");

    // Le jour même, et seulement ce jour-là, la direction est prévenue (D105).
    assert_eq!(carte(&pool, &m.ctx, JEUDI).await, None);
    assert_eq!(carte(&pool, &m.ctx, LUNDI).await, Some(2));
    assert_eq!(carte(&pool, &m.prof, LUNDI).await, None);
    assert_eq!(carte(&pool, &m.ctx, date!(2026 - 11 - 02)).await, None);

    // Un cours annulé est réglé ; l'autre reste.
    changer(&pool, &m, p.maths_a, Changement::Annulation).await;
    assert_eq!(carte(&pool, &m.ctx, LUNDI).await, Some(1));
    let e = voir(&pool, &m.ctx, Some(GroupeAbsence::Toutes), JEUDI).await;
    assert_eq!(
        e.lignes[0].cours.as_deref(),
        Some("1 cours à régler · 1 réglé")
    );

    // Notée de nouveau : rien en double.
    let e = noter(&pool, &m, &absent(m.fiche_prof, LUNDI, None), JEUDI).await;
    assert!(e.fait.is_some_and(|f| f.starts_with("C'était déjà noté")));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM absence_enseignant").await,
        6
    );

    // Notée par erreur : retirée en entier, et le cours resté annulé est dit.
    let e = voir(&pool, &m.ctx, Some(GroupeAbsence::Toutes), JEUDI).await;
    let a = e.lignes[0].absences.clone();
    let vieille = vec![(a[0].0, a[0].1), (a[1].0, a[1].1 + 7)];
    let v = DemandeAbsences::default();
    assert_eq!(
        code(retirer(&pool, &m.ctx, &v, &vieille, None, JEUDI).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let reste = "SELECT count(*) FROM absence_enseignant WHERE deleted_at IS NULL";
    assert_eq!(compter(&pool, reste).await, 6, "refusé = rien d'écrit");
    let e = retirer(&pool, &m.ctx, &v, &a, None, JEUDI)
        .await
        .expect("retirer");
    assert_eq!(e.fait.as_deref(), Some("Absence retirée."));
    assert!(
        e.a_savoir
            .is_some_and(|t| t.starts_with("Un cours reste annulé"))
    );
    assert_eq!(e.a_savoir_le, Some(LUNDI));
    assert!(e.lignes.is_empty());
    assert_eq!(compter(&pool, reste).await, 0);
    assert_eq!(carte(&pool, &m.ctx, LUNDI).await, None);
}

#[sqlx::test(migrations = false)]
async fn motif_examine_et_retard(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = DemandeAbsences::default();
    // Un retard : une demi-journée et des minutes.
    let mut r = absent(m.fiche_prof, JEUDI, None);
    r.genre = TypeAbsenceEnseignant::Retard;
    r.minutes = Some(20);
    assert_eq!(
        code(signaler(&pool, &m.ctx, &v, &r, JEUDI).await),
        "MOMENT_REQUIS"
    );
    r.moment = MomentAbsence::Matin;
    let e = noter(&pool, &m, &r, JEUDI).await;
    assert_eq!(e.fait.as_deref(), Some("Retard noté."));
    assert!(e.cartes[0].actif, "aujourd'hui");
    assert_eq!(e.lignes[0].quoi.as_deref(), Some("Retard de 20 minutes"));
    assert_eq!(e.lignes[0].quand, "Jeudi 05/11/2026, le matin");
    assert_eq!((e.lignes[0].cours.clone(), e.a_savoir), (None, None));

    // Un motif donné est à examiner ; la décision vaut pour toute l'absence.
    let mut d = absent(
        m.fiche_prof,
        date!(2026 - 11 - 03),
        Some(date!(2026 - 11 - 04)),
    );
    d.motif = Some("MALADIE".into());
    noter(&pool, &m, &d, JEUDI).await;
    let e = voir(&pool, &m.ctx, Some(GroupeAbsence::AExaminer), JEUDI).await;
    let l = &e.lignes[0];
    assert_eq!(
        (l.etat, l.motif.as_deref()),
        ("Motif à examiner", Some("Maladie"))
    );
    assert!(l.peut_justifier && l.peut_refuser);
    let decision = |absences, accepte| Trancher {
        absences,
        accepte,
        motif: None,
        commentaire: None,
    };
    let e = trancher(
        &pool,
        &m.ctx,
        &v,
        &decision(l.absences.clone(), true),
        JEUDI,
    )
    .await
    .expect("justifier");
    assert_eq!(e.fait.as_deref(), Some("Absence justifiée."));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence_enseignant WHERE statut = 'justifiee'"
        )
        .await,
        4
    );
    // Sans motif, on ne justifie pas ; le texte parle bien de l'enseignant.
    let e = voir(&pool, &m.ctx, Some(GroupeAbsence::Toutes), JEUDI).await;
    assert_eq!(e.lignes.len(), 2, "justifiée et retard ne se mélangent pas");
    let sans = &e.lignes[0];
    assert!(sans.peut_justifier && !sans.peut_refuser);
    let refus = trancher(
        &pool,
        &m.ctx,
        &v,
        &decision(sans.absences.clone(), true),
        JEUDI,
    )
    .await
    .expect_err("motif");
    assert_eq!(refus.code(), "MOTIF_REQUIS");
    assert!(refus.to_string().contains("l'enseignant"), "{refus}");
    // Une décision prise garde son motif quand l'absence est notée de nouveau.
    d.motif = Some("VOYAGE".into());
    noter(&pool, &m, &d, JEUDI).await;
    let e = voir(&pool, &m.ctx, Some(GroupeAbsence::Toutes), JEUDI).await;
    assert_eq!(
        (e.lignes[1].etat, e.lignes[1].motif.as_deref()),
        ("Justifiée", Some("Maladie"))
    );
    // Le bilan d'un seul enseignant.
    let d = DemandeAbsences {
        texte: Some("sylla".into()),
        ..Default::default()
    };
    let e = ecran_absences(&pool, &m.ctx, &d, JEUDI)
        .await
        .expect("recherche");
    assert_eq!(
        e.bilan.as_deref(),
        Some("Cette année : 4 demi-journées d'absence, toutes justifiées · 1 retard.")
    );
}

#[sqlx::test(migrations = false)]
async fn chacun_les_siennes_et_les_refus(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = DemandeAbsences::default();
    let barry = enseignant(&pool, &m.ctx, "Barry", None).await;
    noter(&pool, &m, &absent(m.fiche_prof, JEUDI, None), JEUDI).await;
    noter(&pool, &m, &absent(barry, JEUDI, None), JEUDI).await;
    assert_eq!(voir(&pool, &m.ctx, None, JEUDI).await.lignes.len(), 2);

    // L'enseignant : les siennes, sans rien pouvoir changer (D55).
    let e = voir(&pool, &m.prof, Some(GroupeAbsence::AVenir), JEUDI).await;
    assert_eq!(
        (e.titre, e.direction, e.lignes.len()),
        ("Mes absences", false, 1)
    );
    assert!(e.cartes.is_empty() && e.enseignants.is_empty() && e.motifs.is_empty());
    assert!(!e.lignes[0].peut_justifier && e.lignes[0].cours.is_none());
    let a = e.lignes[0].absences.clone();
    assert_eq!(
        code(retirer(&pool, &m.prof, &v, &a, None, JEUDI).await),
        "INTERDIT"
    );
    assert_eq!(
        code(
            signaler(
                &pool,
                &m.prof,
                &v,
                &absent(m.fiche_prof, JEUDI, None),
                JEUDI
            )
            .await
        ),
        "INTERDIT"
    );
    // Un compte d'enseignant sans fiche ; un rôle qui n'a rien à y faire.
    let sans_fiche = membre(&pool, &m.ctx, "622000777", "enseignant").await;
    assert!(voir(&pool, &sans_fiche, None, JEUDI).await.bloque.is_some());
    let caisse = membre(&pool, &m.ctx, "622000888", "comptable").await;
    assert_eq!(
        code(ecran_absences(&pool, &caisse, &v, JEUDI).await),
        "INTERDIT"
    );

    // Dates : un dimanche seul, à l'envers, hors de l'année.
    let dimanche = date!(2026 - 11 - 08);
    let essai = async |d: Signaler| code(signaler(&pool, &m.ctx, &v, &d, JEUDI).await);
    assert_eq!(
        essai(absent(barry, dimanche, None)).await,
        "AUCUN_JOUR_DE_CLASSE"
    );
    assert_eq!(
        essai(absent(barry, LUNDI, Some(JEUDI))).await,
        "DATES_INCOHERENTES"
    );
    assert_eq!(
        essai(absent(barry, LUNDI, Some(date!(2027 - 08 - 20)))).await,
        "HORS_ANNEE"
    );
    // Le dimanche, le jour proposé est le prochain jour de classe.
    assert_eq!(
        voir(&pool, &m.ctx, None, dimanche).await.date_proposee,
        Some(LUNDI)
    );
}

/// Revenu plus tôt que prévu : seule la fin est retirée.
#[sqlx::test(migrations = false)]
async fn revenu_plus_tot(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = DemandeAbsences::default();
    let vendredi = date!(2026 - 11 - 13);
    let e = noter(
        &pool,
        &m,
        &absent(m.fiche_prof, LUNDI, Some(vendredi)),
        JEUDI,
    )
    .await;
    let a = e.lignes[0].absences.clone();
    assert_eq!(
        (e.lignes[0].du, e.lignes[0].au, a.len()),
        (LUNDI, vendredi, 10)
    );
    let apres = Some(date!(2026 - 11 - 14));
    assert_eq!(
        code(retirer(&pool, &m.ctx, &v, &a, apres, JEUDI).await),
        "RIEN_A_RETIRER"
    );
    let mercredi = Some(date!(2026 - 11 - 11));
    let e = retirer(&pool, &m.ctx, &v, &a, mercredi, JEUDI)
        .await
        .expect("raccourcir");
    assert_eq!(e.fait.as_deref(), Some("Absence raccourcie."));
    assert_eq!(
        e.lignes[0].quand,
        "Du lundi 09/11/2026 au mardi 10/11/2026, toute la journée (2 jours)"
    );
}

/// Un jour férié au milieu : rien n'y est noté et l'absence reste d'une pièce ; un jour fermé
/// pour un seul cycle compte, l'enseignant peut avoir d'autres classes.
#[sqlx::test(migrations = false)]
async fn un_jour_ferie_ne_se_note_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    let jour = |j, cycle: Option<&str>| DemandeJourSansCours {
        date_debut: j,
        date_fin: j,
        demi_journee: None,
        cycle: cycle.map(str::to_owned),
        motif: MotifJourSansCours::Ferie,
        libelle: "Fête".into(),
    };
    for d in [
        jour(date!(2026 - 11 - 11), None),
        jour(date!(2026 - 11 - 12), Some("PRIMAIRE")),
    ] {
        declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &d)
            .await
            .expect("férié");
    }
    let d = absent(m.fiche_prof, LUNDI, Some(date!(2026 - 11 - 13)));
    let e = noter(&pool, &m, &d, JEUDI).await;
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(
        e.lignes[0].quand,
        "Du lundi 09/11/2026 au vendredi 13/11/2026, toute la journée (4 jours)"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM absence_enseignant").await,
        8
    );
}

/// Un remplaçant absent à son tour laisse le cours sans personne : il redevient « à décider ».
#[sqlx::test(migrations = false)]
async fn le_remplacant_absent_est_signale(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let barry = enseignant(&pool, &m.ctx, "Barry", None).await;
    noter(&pool, &m, &absent(m.fiche_prof, LUNDI, None), JEUDI).await;
    for s in [p.maths_a, p.maths_b] {
        changer(
            &pool,
            &m,
            s,
            Changement::Remplacement {
                enseignant: barry,
                activite: None,
            },
        )
        .await;
    }
    assert_eq!(carte(&pool, &m.ctx, LUNDI).await, None);
    let lundi = DemandeChangements {
        date: Some(LUNDI),
        ..Default::default()
    };
    let c = ecran_changements(&pool, &m.ctx, &lundi, JEUDI)
        .await
        .expect("changements");
    assert_eq!(c.cartes[0].nombre, "0", "remplacés : plus rien à décider");
    let e = noter(&pool, &m, &absent(barry, LUNDI, None), JEUDI).await;
    assert!(e.a_savoir.is_some_and(|t| t.starts_with("2 cours sont")));
    assert_eq!(carte(&pool, &m.ctx, LUNDI).await, Some(2));
    let c = ecran_changements(
        &pool,
        &m.ctx,
        &DemandeChangements {
            date: Some(LUNDI),
            ..Default::default()
        },
        JEUDI,
    )
    .await
    .expect("changements");
    assert_eq!(c.lignes.len(), 2);
    assert!(
        c.lignes[0]
            .alerte
            .as_deref()
            .is_some_and(|a| a.starts_with("Barry"))
    );
    assert!(c.lignes[0].peut_retirer);
}

/// Deux envois à la fois de la même absence : une seule ligne par demi-journée.
#[sqlx::test(migrations = false)]
async fn deux_envois_a_la_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = DemandeAbsences::default();
    for i in 0..5 {
        let du = LUNDI + time::Duration::days(7 * i);
        let d = absent(m.fiche_prof, du, Some(du + time::Duration::days(4)));
        let (a, b) = tokio::join!(
            signaler(&pool, &m.ctx, &v, &d, JEUDI),
            signaler(&pool, &m.ctx, &v, &d, JEUDI)
        );
        a.expect("premier");
        b.expect("second");
        assert_eq!(
            compter(&pool, "SELECT count(*) FROM absence_enseignant").await,
            10 * (i + 1)
        );
    }
}
