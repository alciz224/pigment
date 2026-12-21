//! Assiduité, sous-étape A1 : réglages, jours sans cours, appel (SERVICES.md « Tranche T4 »).

mod commun;

use coeur::Famille;
use coeur::annee::lecture::annees;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{BilanAppel, DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::lecture::{appel_du_jour, classes_sans_appel, journees_a_confirmer};
use coeur::assiduite::{
    DemandeJourSansCours, ReglagesAssiduite, declarer_jour_sans_cours, regler_assiduite,
    retirer_jour_sans_cours,
};
use coeur::contexte::Contexte;
use commun::notes::{Monde, code, preparer};
use commun::{compter, executer, membre, refus};
use domaine::enums::{DemiJournee, ModeAppel, MomentAppel, MotifJourSansCours, TypeAbsence};
use domaine::id::{AttributionId, ClasseId, InscriptionId};
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime};

/// Lundi 2 novembre 2026, 8 h, à l'heure du téléphone.
const LUNDI: OffsetDateTime = datetime!(2026-11-02 08:00 UTC);

fn a_8h(minute: u8) -> Quand {
    Quand::Appareil {
        fait_le: LUNDI.replace_minute(minute).expect("minute"),
        ecart_secondes: Some(12),
    }
}

fn absent(i: InscriptionId) -> LigneAppel {
    ligne(i, TypeAbsence::Absence, None)
}

fn ligne(i: InscriptionId, genre: TypeAbsence, minutes: Option<i16>) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre,
        minutes_retard: minutes,
        heure_depart: None,
        commentaire: None,
    }
}

fn appel(classe: ClasseId, demi: DemiJournee, manquants: Vec<LigneAppel>) -> DemandeAppel {
    DemandeAppel {
        classe,
        demi_journee: demi,
        attribution: None,
        moment: None,
        manquants,
    }
}

fn journee(classe: ClasseId, moment: MomentAppel, manquants: &[InscriptionId]) -> DemandeAppel {
    DemandeAppel {
        classe,
        demi_journee: DemiJournee::Journee,
        attribution: None,
        moment: Some(moment),
        manquants: manquants.iter().map(|i| absent(*i)).collect(),
    }
}

fn cours(classe: ClasseId, a: AttributionId, manquants: &[InscriptionId]) -> DemandeAppel {
    DemandeAppel {
        classe,
        demi_journee: DemiJournee::Matin,
        attribution: Some(a),
        moment: None,
        manquants: manquants.iter().map(|i| absent(*i)).collect(),
    }
}

async fn faire(pool: &PgPool, ctx: &Contexte, q: Quand, d: &DemandeAppel) -> BilanAppel {
    faire_l_appel(pool, ctx, q, d).await.expect("appel")
}

/// Les élèves signalés (type par inscription), lignes vivantes, ce jour-là.
async fn signales(pool: &PgPool, jour: Date) -> Vec<(InscriptionId, String, bool)> {
    sqlx::query_as::<_, (uuid::Uuid, String, bool)>(
        "SELECT inscription_id, type, journee_confirmee FROM absence
          WHERE date = $1 AND deleted_at IS NULL ORDER BY inscription_id",
    )
    .bind(jour)
    .fetch_all(pool)
    .await
    .expect("absences")
    .into_iter()
    .map(|(i, t, c)| (InscriptionId(i), t, c))
    .collect()
}

async fn version_annee(pool: &PgPool, m: &Monde) -> i64 {
    annees(pool, &m.ctx)
        .await
        .expect("années")
        .into_iter()
        .find(|a| a.id == m.annee)
        .expect("année")
        .version
}

async fn regler(pool: &PgPool, m: &Monde, mode: ModeAppel) -> Result<i64, coeur::Erreur> {
    let v = version_annee(pool, m).await;
    regler_assiduite(
        pool,
        &m.ctx,
        m.annee,
        v,
        &ReglagesAssiduite {
            mode_appel: mode,
            delai_justification_jours: 5,
            seuil_alerte_absences: Some(6),
            afficher_absences_bulletin: false,
            transmettre_absences_transfert: true,
        },
    )
    .await
}

fn jour_sans_cours(debut: Date, fin: Date, libelle: &str) -> DemandeJourSansCours {
    DemandeJourSansCours {
        date_debut: debut,
        date_fin: fin,
        demi_journee: None,
        cycle: None,
        motif: MotifJourSansCours::Ferie,
        libelle: libelle.into(),
    }
}

// --- L'appel par demi-journée ------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn appel_refait_est_l_etat_complet(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let b = faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(
            m.cm2a,
            DemiJournee::Matin,
            vec![absent(bah), ligne(camara, TypeAbsence::Retard, Some(10))],
        ),
    )
    .await;
    assert_eq!(
        (b.date, b.signales, b.retires),
        (date!(2026 - 11 - 02), 2, 0)
    );
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    // Auteur et appareil sur chaque ligne ; une trace d'appel avec l'heure du téléphone.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM absence WHERE signalee_par = '{}' AND modifie_par = '{0}'
                   AND appareil_id = '{}'",
                m.ctx.utilisateur_id.0, m.ctx.appareil_id.0
            )
        )
        .await,
        2
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM appel WHERE fait_le = '2026-11-02 08:00Z' AND signales = 2
               AND ecart_horloge_secondes = 12 AND recu_le > fait_le"
        )
        .await,
        1
    );

    // Refait : Bah était là finalement, Diallo est arrivée en retard.
    let b = faire(
        &pool,
        &m.ctx,
        a_8h(20),
        &appel(
            m.cm2a,
            DemiJournee::Matin,
            vec![
                ligne(camara, TypeAbsence::Retard, Some(15)),
                ligne(diallo, TypeAbsence::Retard, Some(5)),
            ],
        ),
    )
    .await;
    assert_eq!((b.signales, b.retires), (2, 1));
    let vus = signales(&pool, date!(2026 - 11 - 02)).await;
    assert_eq!(vus.len(), 2);
    assert!(vus.iter().all(|(i, t, _)| *i != bah && t == "retard"));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence WHERE minutes_retard = 15"
        )
        .await,
        1
    );
    // Une seule trace, mise à jour (D176), et la ligne de Bah gardée, retirée (pas effacée).
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM appel WHERE signales = 2 AND version = 2"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence WHERE deleted_at IS NOT NULL"
        )
        .await,
        1
    );

    // La lecture du jour.
    let vue = appel_du_jour(&pool, &m.ctx, m.cm2a, date!(2026 - 11 - 02))
        .await
        .expect("lecture");
    assert_eq!(vue.appels.len(), 1);
    assert_eq!(vue.absences.len(), 2);
    assert_eq!(vue.absences[0].nom, "Camara");
}

#[sqlx::test(migrations = false)]
async fn appel_sans_absent_se_trace_et_classes_sans_appel(pool: PgPool) {
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 11 - 02);
    let avant = classes_sans_appel(&pool, &m.ctx, m.annee, lundi)
        .await
        .expect("lecture");
    // CM2 B n'a pas d'élève : rien n'y est attendu.
    assert_eq!(avant.len(), 1);
    assert_eq!(avant[0].classe, m.cm2a);
    assert_eq!(avant[0].manquants.len(), 2);

    let b = faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(b.signales, 0);
    let apres = classes_sans_appel(&pool, &m.ctx, m.annee, lundi)
        .await
        .expect("lecture");
    assert_eq!(apres[0].manquants.len(), 1);
    assert_eq!(apres[0].manquants[0].demi_journee, DemiJournee::ApresMidi);
    // Le dimanche est un jour de repos : rien n'est attendu.
    let dimanche = classes_sans_appel(&pool, &m.ctx, m.annee, date!(2026 - 11 - 08))
        .await
        .expect("lecture");
    assert!(dimanche.is_empty());
}

#[sqlx::test(migrations = false)]
async fn lignes_refusees_sans_toucher_au_reste(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let ailleurs = commun::notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(camara)]),
    )
    .await;
    let b = faire(
        &pool,
        &m.ctx,
        a_8h(10),
        &appel(
            m.cm2a,
            DemiJournee::Matin,
            vec![
                absent(bah),
                absent(bah),
                absent(ailleurs),
                // Retard sans minutes : refusé, et l'absence déjà notée de Camara reste.
                ligne(camara, TypeAbsence::Retard, None),
                ligne(diallo, TypeAbsence::Absence, Some(5)),
            ],
        ),
    )
    .await;
    let codes: Vec<&str> = b.refus.iter().map(|r| r.code).collect();
    assert_eq!(
        codes,
        [
            "DEMANDE_EN_DOUBLE",
            "ELEVE_AUTRE_CLASSE",
            "MINUTES_RETARD_REQUISES",
            "MINUTES_RETARD_INTERDITES"
        ]
    );
    assert_eq!((b.signales, b.retires), (1, 0));
    let vus = signales(&pool, date!(2026 - 11 - 02)).await;
    assert_eq!(vus.len(), 2, "Bah signalée, Camara gardée : {vus:?}");
}

#[sqlx::test(migrations = false)]
async fn decision_prise_reste_quand_l_appel_est_refait(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(bah)]),
    )
    .await;
    // Justificatif déposé (A2 l'écrira par son service).
    executer(
        &pool,
        "UPDATE absence SET statut = 'en_attente',
                motif_absence_id = (SELECT id FROM motif_absence WHERE code = 'MALADIE')",
    )
    .await;
    let b = faire(
        &pool,
        &m.ctx,
        a_8h(5),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(b.retires, 0);
    assert_eq!(signales(&pool, date!(2026 - 11 - 02)).await.len(), 1);
}

// --- Dates, jours sans cours -------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn pas_d_appel_un_jour_sans_cours(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let j = declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &jour_sans_cours(date!(2026 - 11 - 03), date!(2026 - 11 - 03), "Ville morte"),
    )
    .await
    .expect("déclarer");
    assert_eq!(j.absences_concernees, 0);
    let mardi = Quand::Appareil {
        fait_le: datetime!(2026-11-03 08:00 UTC),
        ecart_secondes: None,
    };
    let e = faire_l_appel(
        &pool,
        &m.ctx,
        mardi,
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(bah)]),
    )
    .await
    .expect_err("refus");
    assert_eq!(e.code(), "PAS_DE_COURS");
    assert!(e.message_utilisateur().contains("03/11/2026 : Ville morte"));
    // Un dimanche, jour de repos (D175).
    let dimanche = Quand::Appareil {
        fait_le: datetime!(2026-11-08 08:00 UTC),
        ecart_secondes: None,
    };
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        dimanche,
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(code(r), "PAS_DE_COURS");
    assert_eq!(compter(&pool, "SELECT count(*) FROM appel").await, 0);

    // Déclaré après coup (D172) : l'absence reste, et la déclaration dit combien.
    faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(bah)]),
    )
    .await;
    let apres = declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            demi_journee: Some(domaine::enums::DemiJourneeFermee::Matin),
            cycle: Some("PRIMAIRE".into()),
            motif: MotifJourSansCours::EmpechementNaturel,
            ..jour_sans_cours(date!(2026 - 11 - 02), date!(2026 - 11 - 02), "Inondations")
        },
    )
    .await
    .expect("déclarer");
    assert_eq!(apres.absences_concernees, 1);
    assert_eq!(signales(&pool, date!(2026 - 11 - 02)).await.len(), 1);
    // L'après-midi n'est pas couvert.
    faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::ApresMidi, vec![]),
    )
    .await;
    // Retiré : l'absence compte de nouveau.
    let revenues = retirer_jour_sans_cours(&pool, &m.ctx, apres.id, apres.version)
        .await
        .expect("retirer");
    assert_eq!(revenues, 1);
    // La base refuse aussi une absence posée directement sur un jour sans cours.
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id, date,
                                  demi_journee, signalee_par)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, classe_id, id, '2026-11-03',
                    'matin', '{}' FROM inscription WHERE id = '{}'",
            m.ctx.utilisateur_id.0, bah.0
        ),
    )
    .await;
    assert_eq!(e.code(), "PAS_DE_COURS");
}

#[sqlx::test(migrations = false)]
async fn jours_sans_cours_refuses(pool: PgPool) {
    let m = preparer(&pool).await;
    let r = declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &jour_sans_cours(date!(2026 - 11 - 04), date!(2026 - 11 - 03), "Erreur"),
    )
    .await;
    assert_eq!(code(r), "DATES_INVERSEES");
    let r = declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &jour_sans_cours(date!(2027 - 06 - 30), date!(2027 - 07 - 02), "Vacances"),
    )
    .await;
    assert_eq!(code(r), "JOUR_SANS_COURS_HORS_ANNEE");
    let r = declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            cycle: Some("LYCEE".into()),
            ..jour_sans_cours(date!(2026 - 11 - 04), date!(2026 - 11 - 04), "Bac blanc")
        },
    )
    .await;
    assert_eq!(code(r), "CYCLE_NON_OFFERT");
    let r = declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &jour_sans_cours(date!(2026 - 11 - 04), date!(2026 - 11 - 04), "  "),
    )
    .await;
    assert_eq!(r.expect_err("vide").famille(), Famille::Validation);
    let r = declarer_jour_sans_cours(
        &pool,
        &m.prof,
        m.annee,
        &jour_sans_cours(date!(2026 - 11 - 04), date!(2026 - 11 - 04), "Fête"),
    )
    .await;
    assert_eq!(r.expect_err("droit").famille(), Famille::Interdit);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM jour_sans_cours").await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn dates_de_l_appel(pool: PgPool) {
    let m = preparer(&pool).await;
    let hors = Quand::Appareil {
        fait_le: datetime!(2026-09-14 08:00 UTC),
        ecart_secondes: None,
    };
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        hors,
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(code(r), "HORS_ANNEE");
    let demain = OffsetDateTime::now_utc().date().next_day().expect("demain");
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Rattrapage(demain),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(code(r), "DATE_FUTURE");
    // Rattrapage d'un jour passé, au bureau.
    let b = faire(
        &pool,
        &m.ctx,
        Quand::Rattrapage(date!(2026 - 11 - 02)),
        &appel(m.cm2a, DemiJournee::ApresMidi, vec![absent(m.eleves[0])]),
    )
    .await;
    assert_eq!(b.date, date!(2026 - 11 - 02));
}

#[sqlx::test(migrations = false)]
async fn appel_plus_ancien_arrive_apres(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, _] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    faire(
        &pool,
        &m.ctx,
        a_8h(10),
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(bah)]),
    )
    .await;
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        a_8h(5),
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(camara)]),
    )
    .await;
    assert_eq!(code(r), "APPEL_PLUS_RECENT");
    let vus = signales(&pool, date!(2026 - 11 - 02)).await;
    assert_eq!(vus.len(), 1);
    assert_eq!(vus[0].0, bah);
}

// --- Réglages et modes -------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn mode_fige_et_reglages_reconduits(pool: PgPool) {
    let m = preparer(&pool).await;
    regler(&pool, &m, ModeAppel::Cours).await.expect("régler");
    // Mode par cours : une demi-journée sans cours ne se fait plus.
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(code(r), "MODE_APPEL_AUTRE");
    let b = faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &cours(m.cm2a, m.maths, &[m.eleves[0]]),
    )
    .await;
    assert_eq!(b.signales, 1);
    // Une absence existe : le mode ne change plus (D58), même via la base.
    assert_eq!(
        code(regler(&pool, &m, ModeAppel::DemiJournee).await),
        "MODE_APPEL_FIGE"
    );
    let e = refus(
        &pool,
        "UPDATE annee_scolaire SET mode_appel = 'demi_journee'",
    )
    .await;
    assert_eq!(e.code(), "MODE_APPEL_FIGE");
    // Le reste se règle encore.
    regler(&pool, &m, ModeAppel::Cours)
        .await
        .expect("même mode");
    // Version périmée.
    let r = regler_assiduite(
        &pool,
        &m.ctx,
        m.annee,
        1,
        &ReglagesAssiduite {
            mode_appel: ModeAppel::Cours,
            delai_justification_jours: 7,
            seuil_alerte_absences: None,
            afficher_absences_bulletin: true,
            transmettre_absences_transfert: true,
        },
    )
    .await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");

    // Reconduits à l'année suivante.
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
    .expect("année suivante")
    .id;
    let r: (String, i16, Option<i16>, bool) = sqlx::query_as(
        "SELECT mode_appel, delai_justification_jours, seuil_alerte_absences,
                afficher_absences_bulletin FROM annee_scolaire WHERE id = $1",
    )
    .bind(suivante.0)
    .fetch_one(&pool)
    .await
    .expect("réglages");
    assert_eq!(r, ("cours".into(), 5, Some(6), false));
}

#[sqlx::test(migrations = false)]
async fn mode_debut_et_fin_de_journee(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    regler(&pool, &m, ModeAppel::DebutFinJournee)
        .await
        .expect("régler");
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(code(r), "MODE_APPEL_AUTRE");
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        a_8h(0),
        &journee(m.cm2a, MomentAppel::Fin, &[bah]),
    )
    .await;
    assert_eq!(code(r), "APPEL_DU_DEBUT_MANQUANT");

    // Début : Bah et Camara manquent ; lignes provisoires.
    faire(
        &pool,
        &m.ctx,
        a_8h(0),
        &journee(m.cm2a, MomentAppel::Debut, &[bah, camara]),
    )
    .await;
    let lundi = date!(2026 - 11 - 02);
    assert!(
        signales(&pool, lundi)
            .await
            .iter()
            .all(|(_, t, c)| t == "absence" && !c)
    );
    let a_confirmer = journees_a_confirmer(&pool, &m.ctx, m.annee, date!(2026 - 11 - 03))
        .await
        .expect("lecture");
    assert_eq!(a_confirmer.len(), 1);
    assert_eq!(a_confirmer[0].absences, 2);

    // Fin : Bah toujours absente, Camara revenue, Diallo partie.
    let fin = Quand::Appareil {
        fait_le: datetime!(2026-11-02 16:30 UTC),
        ecart_secondes: None,
    };
    let b = faire(
        &pool,
        &m.ctx,
        fin,
        &journee(m.cm2a, MomentAppel::Fin, &[bah, diallo]),
    )
    .await;
    assert_eq!(b.signales, 3);
    let attendu = |t: &[(InscriptionId, &str)]| {
        let mut v: Vec<(InscriptionId, String, bool)> =
            t.iter().map(|(i, s)| (*i, s.to_string(), true)).collect();
        v.sort_by_key(|x| x.0.0);
        v
    };
    assert_eq!(
        signales(&pool, lundi).await,
        attendu(&[
            (bah, "absence"),
            (camara, "retard"),
            (diallo, "depart_anticipe")
        ])
    );
    assert!(
        journees_a_confirmer(&pool, &m.ctx, m.annee, date!(2026 - 11 - 03))
            .await
            .expect("lecture")
            .is_empty()
    );

    // Fin refaite : Camara manque aussi à la fin (absente au début : la journée entière),
    // Diallo était là.
    let fin2 = Quand::Appareil {
        fait_le: datetime!(2026-11-02 16:40 UTC),
        ecart_secondes: None,
    };
    let b = faire(
        &pool,
        &m.ctx,
        fin2,
        &journee(m.cm2a, MomentAppel::Fin, &[bah, camara]),
    )
    .await;
    assert_eq!((b.signales, b.retires), (2, 1));
    assert_eq!(
        signales(&pool, lundi).await,
        attendu(&[(bah, "absence"), (camara, "absence")])
    );
    // Le début ne se refait plus après la fin.
    let r = faire_l_appel(
        &pool,
        &m.ctx,
        a_8h(30),
        &journee(m.cm2a, MomentAppel::Debut, &[]),
    )
    .await;
    assert_eq!(code(r), "APPEL_DE_FIN_FAIT");
    // On n'y coche que des absents ; la ligne refusée de Bah garde son absence.
    let mut d = journee(m.cm2a, MomentAppel::Fin, &[camara]);
    d.manquants.push(ligne(bah, TypeAbsence::Retard, Some(5)));
    let b = faire(&pool, &m.ctx, fin2, &d).await;
    assert_eq!(b.refus[0].code, "TYPE_DEDUIT");
    assert_eq!((b.signales, b.retires), (1, 0));
    assert_eq!(
        signales(&pool, lundi).await,
        attendu(&[(bah, "absence"), (camara, "absence")])
    );
}

// --- Droits ------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn qui_fait_l_appel(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    // L'enseignant fait l'appel de sa classe…
    faire(
        &pool,
        &m.prof,
        a_8h(0),
        &appel(m.cm2a, DemiJournee::Matin, vec![absent(bah)]),
    )
    .await;
    // … pas celui d'une autre, ni un rattrapage.
    let r = faire_l_appel(
        &pool,
        &m.prof,
        a_8h(0),
        &appel(m.cm2b, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(code(r), "PAS_SA_CLASSE");
    let r = faire_l_appel(
        &pool,
        &m.prof,
        Quand::Rattrapage(date!(2026 - 11 - 03)),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await;
    assert_eq!(r.expect_err("rattrapage").famille(), Famille::Interdit);
    // Le surveillant fait l'appel partout.
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    faire(
        &pool,
        &surveillant,
        a_8h(0),
        &appel(m.cm2b, DemiJournee::Matin, vec![]),
    )
    .await;
    classes_sans_appel(&pool, &surveillant, m.annee, date!(2026 - 11 - 02))
        .await
        .expect("le surveillant suit les appels");
    let r = classes_sans_appel(&pool, &m.prof, m.annee, date!(2026 - 11 - 02)).await;
    assert_eq!(r.expect_err("droit").famille(), Famille::Interdit);
    let r = appel_du_jour(&pool, &m.prof, m.cm2b, date!(2026 - 11 - 02)).await;
    assert_eq!(r.expect_err("droit").famille(), Famille::Interdit);
    appel_du_jour(&pool, &m.prof, m.cm2a, date!(2026 - 11 - 02))
        .await
        .expect("sa classe");
    // En mode par cours : seulement son cours.
    executer(&pool, "UPDATE absence SET deleted_at = now()").await;
    regler(&pool, &m, ModeAppel::Cours).await.expect("régler");
    faire(&pool, &m.prof, a_8h(0), &cours(m.cm2a, m.maths, &[bah])).await;
    let r = faire_l_appel(&pool, &m.prof, a_8h(0), &cours(m.cm2a, m.francais, &[bah])).await;
    assert_eq!(code(r), "PAS_SON_COURS");
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    let r = faire_l_appel(&pool, &secretaire, a_8h(0), &cours(m.cm2a, m.maths, &[])).await;
    assert_eq!(r.expect_err("droit").famille(), Famille::Interdit);
}

// --- Ce que la base garde ----------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn la_base_garde_les_absences(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    regler(&pool, &m, ModeAppel::Cours).await.expect("régler");
    faire(&pool, &m.ctx, a_8h(0), &cours(m.cm2a, m.maths, &[bah])).await;
    let inserer = |demi: &str, attribution: &str, extra: &str| {
        format!(
            "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id, date,
                                  demi_journee, attribution_id, signalee_par, type, minutes_retard)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, classe_id, id, '2026-11-04',
                    '{demi}', {attribution}, '{}', {extra} FROM inscription WHERE id = '{}'",
            m.ctx.utilisateur_id.0, bah.0
        )
    };
    let maths = format!("'{}'", m.maths.0);
    // Mode par cours : une absence sans cours est refusée.
    let e = refus(&pool, &inserer("matin", "NULL", "'absence', NULL")).await;
    assert_eq!(e.code(), "MODE_APPEL_AUTRE");
    let e = refus(&pool, &inserer("matin", &maths, "'retard', NULL")).await;
    assert_eq!(e.code(), "MINUTES_RETARD_REQUISES");
    let e = refus(&pool, &inserer("matin", &maths, "'absence', 5")).await;
    assert_eq!(e.code(), "MINUTES_RETARD_INTERDITES");
    // Un élève signalé deux fois pour le même cours.
    let e = refus(
        &pool,
        &inserer("matin", &maths, "'absence', NULL").replace("2026-11-04", "2026-11-02"),
    )
    .await;
    assert_eq!(e.code(), "ABSENCE_EN_DOUBLE");
    // Une inscription qui a des absences de cours ne change plus de classe (D97) et ne se
    // supprime pas.
    let e = refus(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = '{}' WHERE id = '{}'",
            m.cm2b.0, bah.0
        ),
    )
    .await;
    assert_eq!(e.code(), "INSCRIPTION_ABSENCE_COURS");
    let e = refus(
        &pool,
        &format!(
            "UPDATE inscription SET deleted_at = now() WHERE id = '{}'",
            bah.0
        ),
    )
    .await;
    assert_eq!(e.code(), "INSCRIPTION_AVEC_ABSENCES");
    // Un cours appelé ne se retire pas.
    let e = refus(
        &pool,
        &format!(
            "UPDATE attribution SET deleted_at = now() WHERE id = '{}'",
            m.maths.0
        ),
    )
    .await;
    assert_eq!(e.code(), "ATTRIBUTION_APPELEE");
    // Une justification incomplète.
    let e = refus(&pool, "UPDATE absence SET statut = 'en_attente'").await;
    assert_eq!(e.code(), "MOTIF_REQUIS");
}

// --- Concurrence -------------------------------------------------------------------------

/// Deux téléphones font le même appel en même temps : un seul l'emporte, en entier ; jamais
/// de mélange des deux listes ni de seconde trace.
#[sqlx::test(migrations = false)]
async fn deux_appels_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    for tour in 0..6u8 {
        let un = appel(
            m.cm2a,
            DemiJournee::Matin,
            vec![absent(bah), absent(camara)],
        );
        let deux = appel(m.cm2a, DemiJournee::Matin, vec![absent(diallo)]);
        // Même heure d'appareil : aucun n'est « plus ancien ».
        let q = a_8h(30 + tour);
        let (a, b) = if tour % 2 == 0 {
            tokio::join!(faire_l_appel(&pool, &m.ctx, q, &un), async {
                tokio::time::sleep(std::time::Duration::from_millis(u64::from(tour))).await;
                faire_l_appel(&pool, &surveillant, q, &deux).await
            })
        } else {
            let (b, a) = tokio::join!(faire_l_appel(&pool, &surveillant, q, &deux), async {
                tokio::time::sleep(std::time::Duration::from_millis(u64::from(tour))).await;
                faire_l_appel(&pool, &m.ctx, q, &un).await
            });
            (a, b)
        };
        a.expect("premier");
        b.expect("second");
        let vus: Vec<InscriptionId> = signales(&pool, date!(2026 - 11 - 02))
            .await
            .into_iter()
            .map(|v| v.0)
            .collect();
        let mut l1 = vec![bah, camara];
        l1.sort_by_key(|i| i.0);
        assert!(
            vus == l1 || vus == vec![diallo],
            "tour {tour} : mélange {vus:?}"
        );
        let n = compter(&pool, "SELECT count(*) FROM appel").await;
        assert_eq!(n, 1, "tour {tour}");
        let trace = compter(
            &pool,
            "SELECT signales::bigint FROM appel WHERE deleted_at IS NULL",
        )
        .await;
        assert_eq!(trace as usize, vus.len(), "tour {tour} : trace fausse");
    }
}
