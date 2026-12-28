//! B33 (D-092) : l'écran « Jours sans cours ».

mod commun;

use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::{
    DemandeJourSansCours, declarer_jour_sans_cours, declarer_jours_sans_cours,
    modifier_jour_sans_cours, retirer_jour_sans_cours,
};
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::vues::edt::{DemandeEdt, ecran_edt};
use coeur::vues::jours::{
    EcranJours, JourLigne, ajouter, declarer, ecran_jours, modifier, retirer,
};
use commun::edt::{le_creneau, publiee};
use commun::notes::*;
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::{DemiJournee, DemiJourneeFermee, MotifJourSansCours, TypeAbsence};
use domaine::id::{AnneeScolaireId, JourSansCoursId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LUNDI: Date = date!(2026 - 11 - 02);

fn jour(du: Date, au: Date, libelle: &str) -> DemandeJourSansCours {
    DemandeJourSansCours {
        date_debut: du,
        date_fin: au,
        demi_journee: None,
        cycle: None,
        motif: MotifJourSansCours::Ferie,
        libelle: libelle.into(),
    }
}

fn vacances(du: Date, au: Date, libelle: &str) -> DemandeJourSansCours {
    DemandeJourSansCours {
        motif: MotifJourSansCours::Vacances,
        ..jour(du, au, libelle)
    }
}

async fn voir(pool: &PgPool, m: &Monde, annee: AnneeScolaireId, le: Date) -> EcranJours {
    ecran_jours(pool, &m.ctx, Some(annee), le)
        .await
        .expect("écran")
}

fn ligne<'a>(e: &'a EcranJours, libelle: &str) -> &'a JourLigne {
    e.groupes
        .iter()
        .flat_map(|g| &g.jours)
        .find(|j| j.libelle == libelle)
        .expect("ligne")
}

fn propose(e: &EcranJours, libelle: &str) -> Option<(Option<Date>, Option<Date>, String)> {
    e.propositions
        .iter()
        .find(|p| p.libelle == libelle)
        .map(|p| (p.date_debut, p.date_fin, p.detail.clone()))
}

async fn absent(pool: &PgPool, m: &Monde, le: Date) {
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: le.with_hms(8, 0, 0).expect("heure").assume_utc(),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: m.eleves[0],
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
}

async fn annee_suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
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
    .expect("année")
    .id
}

async fn libelle_du_jour(pool: &PgPool, m: &Monde, le: Date, demi: &str) -> Option<String> {
    sqlx::query_scalar("SELECT pas_de_cours($1, $2, $3)")
        .bind(m.cm2a.0)
        .bind(le)
        .bind(demi)
        .fetch_one(pool)
        .await
        .expect("pas_de_cours")
}

#[sqlx::test(migrations = false)]
async fn une_annee_sans_rien_puis_ses_groupes(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = ecran_jours(&pool, &m.ctx, None, LUNDI)
        .await
        .expect("écran");
    assert_eq!(e.annee, Some(m.annee));
    assert!(e.annees.is_empty() && e.groupes.is_empty() && e.rien.is_some());
    assert_eq!(e.resume, "2026-2027 · aucun jour de fermeture");
    assert_eq!(
        e.repos.as_ref().map(|r| r.phrase.as_str()),
        Some("Le dimanche est déjà sans cours, chaque semaine.")
    );
    assert_eq!(e.date_proposee, Some(LUNDI));
    assert!(e.cycles.is_empty(), "un seul cycle : rien à choisir");

    for d in [
        jour(date!(2026 - 10 - 02), date!(2026 - 10 - 02), "Indépendance"),
        jour(LUNDI, LUNDI, "Ville morte"),
        vacances(date!(2026 - 12 - 19), date!(2027 - 01 - 03), "Noël"),
    ] {
        declarer(&pool, &m.ctx, m.annee, &d, LUNDI)
            .await
            .expect("déclarer");
    }
    let e = voir(&pool, &m, m.annee, LUNDI).await;
    let titres: Vec<_> = e
        .groupes
        .iter()
        .map(|g| (g.titre, g.jours[0].libelle.as_str(), g.passes))
        .collect();
    assert_eq!(
        titres,
        [
            ("Aujourd'hui", "Ville morte", false),
            ("À venir", "Noël", false),
            ("Passés", "Indépendance", true),
        ]
    );
    // 16 jours moins trois dimanches, plus deux jours seuls.
    assert_eq!(e.resume, "2026-2027 · 15 jours de classe en moins");
    let noel = ligne(&e, "Noël");
    assert_eq!(
        noel.dates,
        "Du samedi 19 décembre 2026 au dimanche 3 janvier 2027"
    );
    assert_eq!(noel.detail, "Vacances · toute l'école · 13 jours de classe");
}

#[sqlx::test(migrations = false)]
async fn les_fetes_proposees_sans_doublon_ni_passe(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = voir(&pool, &m, m.annee, LUNDI).await;
    assert!(
        propose(&e, "Fête de l'indépendance").is_none(),
        "déjà passée"
    );
    assert_eq!(
        propose(&e, "Noël").expect("Noël").0,
        Some(date!(2026 - 12 - 25))
    );
    assert_eq!(
        propose(&e, "Lundi de Pâques").expect("Pâques").0,
        Some(date!(2027 - 03 - 29))
    );
    let (sans_date, _, dit) = propose(&e, "Tabaski").expect("Tabaski");
    assert_eq!(sans_date, None);
    assert!(dit.contains("change chaque année"));
    assert_eq!(
        e.a_ajouter.as_deref(),
        Some("Pas encore noté : Noël, Jour de l'an, Lundi de Pâques et 6 de plus.")
    );
    // À dater : à la fin.
    assert!(e.propositions.last().expect("une").date_debut.is_none());

    declarer(
        &pool,
        &m.ctx,
        m.annee,
        &vacances(date!(2026 - 12 - 19), date!(2027 - 01 - 03), "Fin d'année"),
        LUNDI,
    )
    .await
    .expect("vacances");
    let e = declarer(
        &pool,
        &m.ctx,
        m.annee,
        &jour(date!(2027 - 05 - 16), date!(2027 - 05 - 17), "Aïd el-Kébir"),
        LUNDI,
    )
    .await
    .expect("Tabaski");
    assert!(propose(&e, "Noël").is_none(), "déjà pendant les vacances");
    assert!(propose(&e, "Jour de l'an").is_none());
    assert!(propose(&e, "Tabaski").is_none(), "écrite autrement");
    assert!(propose(&e, "Fête du travail").is_some());

    // Une fête qui tombe un jour de repos ne change rien.
    executer(&pool, "UPDATE annee_scolaire SET jours_de_repos = '{6,7}'").await;
    let e = voir(&pool, &m, m.annee, LUNDI).await;
    assert!(propose(&e, "Fête du travail").is_none(), "un samedi");
    assert_eq!(
        e.repos.expect("repos").phrase,
        "Le samedi et le dimanche sont déjà sans cours, chaque semaine."
    );
}

#[sqlx::test(migrations = false)]
async fn l_annee_d_avant_sert_de_modele(pool: PgPool) {
    let m = preparer(&pool).await;
    let empechement = DemandeJourSansCours {
        motif: MotifJourSansCours::EmpechementNaturel,
        ..jour(LUNDI, LUNDI, "Inondations")
    };
    declarer_jours_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &[
            vacances(
                date!(2026 - 12 - 19),
                date!(2027 - 01 - 03),
                "Vacances de Noël",
            ),
            vacances(
                date!(2027 - 06 - 20),
                date!(2027 - 06 - 30),
                "Fin des cours",
            ),
            jour(date!(2027 - 02 - 11), date!(2027 - 02 - 11), "Fondation"),
            jour(date!(2027 - 05 - 17), date!(2027 - 05 - 18), "Tabaski"),
            empechement,
        ],
    )
    .await
    .expect("déclarer");
    let suivante = annee_suivante(&pool, &m).await;
    let e = voir(&pool, &m, suivante, LUNDI).await;
    assert_eq!(e.annees.len(), 2);
    let (du, au, dit) = propose(&e, "Vacances de Noël").expect("vacances");
    assert_eq!(
        (du, au),
        (Some(date!(2027 - 12 - 19)), Some(date!(2028 - 01 - 03)))
    );
    assert_eq!(dit, "Comme en 2026-2027, dates à vérifier");
    assert_eq!(
        propose(&e, "Fondation").expect("fête de l'école").0,
        Some(date!(2028 - 02 - 11))
    );
    // La date de l'an passé d'une fête mobile serait fausse.
    assert_eq!(propose(&e, "Tabaski").expect("Tabaski").0, None);
    assert_eq!(
        e.propositions
            .iter()
            .filter(|p| p.libelle == "Tabaski")
            .count(),
        1
    );
    assert!(
        propose(&e, "Inondations").is_none(),
        "un empêchement ne revient pas"
    );
    assert!(
        propose(&e, "Noël").is_none(),
        "pendant les vacances proposées"
    );

    // Ajoutées, elles ne se proposent plus ; recommencer n'ajoute rien.
    let demandes: Vec<_> = e
        .propositions
        .iter()
        .filter_map(|p| {
            Some(DemandeJourSansCours {
                date_debut: p.date_debut?,
                date_fin: p.date_fin?,
                demi_journee: p.demi_journee,
                cycle: p.cycle.clone(),
                motif: p.motif,
                libelle: p.libelle.clone(),
            })
        })
        .collect();
    let e = ajouter(&pool, &m.ctx, suivante, &demandes, LUNDI)
        .await
        .expect("ajouter");
    assert_eq!(
        e.fait.as_deref(),
        Some(format!("{} déclarations ajoutées.", demandes.len()).as_str())
    );
    assert!(e.propositions.iter().all(|p| p.date_debut.is_none()));
    let e = ajouter(&pool, &m.ctx, suivante, &demandes, LUNDI)
        .await
        .expect("encore");
    assert_eq!(e.fait.as_deref(), Some("Ces jours étaient déjà notés."));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM jour_sans_cours").await,
        5 + demandes.len() as i64
    );
    // L'année d'avant n'a pas changé.
    let avant = voir(&pool, &m, m.annee, LUNDI).await;
    assert_eq!(
        avant.groupes.iter().map(|g| g.jours.len()).sum::<usize>(),
        5
    );
}

#[sqlx::test(migrations = false)]
async fn plusieurs_d_un_coup_tous_ou_aucun(pool: PgPool) {
    let m = preparer(&pool).await;
    let r = ajouter(
        &pool,
        &m.ctx,
        m.annee,
        &[
            jour(date!(2027 - 05 - 25), date!(2027 - 05 - 25), "Afrique"),
            jour(date!(2027 - 08 - 15), date!(2027 - 08 - 15), "Assomption"),
        ],
        LUNDI,
    )
    .await;
    assert_eq!(code(r), "JOUR_SANS_COURS_HORS_ANNEE");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM jour_sans_cours").await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn la_meme_declaration_n_est_pas_doublee(pool: PgPool) {
    let m = preparer(&pool).await;
    for n in 0..4 {
        let j = LUNDI + time::Duration::days(n);
        let (a, b) = (jour(j, j, "Tabaski"), jour(j, j, " tabaski"));
        let (x, y) = tokio::join!(
            declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &a),
            declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &b)
        );
        let refus = if x.is_ok() { y } else { x };
        assert_eq!(code(refus), "JOUR_DEJA_DECLARE");
        assert_eq!(
            compter(&pool, "SELECT count(*) FROM jour_sans_cours").await,
            n + 1
        );
    }
    // Un chevauchement, un autre moment ou un autre nom passent.
    let matin = DemandeJourSansCours {
        demi_journee: Some(DemiJourneeFermee::Matin),
        ..jour(LUNDI, LUNDI, "Tabaski")
    };
    let m1 = declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &matin)
        .await
        .expect("matin");
    // Corriger sans rien changer passe ; corriger en doublon, non.
    let m2 = modifier_jour_sans_cours(&pool, &m.ctx, m1.id, m1.version, &matin)
        .await
        .expect("inchangé");
    let r = modifier_jour_sans_cours(
        &pool,
        &m.ctx,
        m1.id,
        m2.version,
        &jour(LUNDI, LUNDI, "TABASKI"),
    )
    .await;
    assert_eq!(code(r), "JOUR_DEJA_DECLARE");
    // Retirée, elle peut revenir.
    let e = voir(&pool, &m, m.annee, LUNDI).await;
    for j in e.groupes.iter().flat_map(|g| &g.jours) {
        retirer_jour_sans_cours(&pool, &m.ctx, j.jour, j.version)
            .await
            .expect("retirer");
    }
    declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &jour(LUNDI, LUNDI, "Tabaski"))
        .await
        .expect("de nouveau");
}

#[sqlx::test(migrations = false)]
async fn la_plus_precise_explique_le_jour(pool: PgPool) {
    let m = preparer(&pool).await;
    let j3 = date!(2026 - 11 - 03);
    declarer_jours_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &[
            vacances(LUNDI, date!(2026 - 11 - 07), "Congés"),
            jour(j3, j3, "Inondations"),
            DemandeJourSansCours {
                demi_journee: Some(DemiJourneeFermee::Matin),
                ..jour(j3, j3, "Ville morte")
            },
        ],
    )
    .await
    .expect("déclarer");
    for (le, demi, attendu) in [
        (LUNDI, "matin", "Congés"),
        (j3, "matin", "Ville morte"),
        (j3, "apres_midi", "Inondations"),
        (j3, "journee", "Inondations"),
    ] {
        assert_eq!(
            libelle_du_jour(&pool, &m, le, demi).await.as_deref(),
            Some(attendu)
        );
    }
    // L'emploi du temps dit la journée entière, pas seulement le matin.
    let e = ecran_edt(&pool, &m.ctx, &DemandeEdt::default(), LUNDI)
        .await
        .expect("semaine");
    assert_eq!(
        e.jours[1].sans_cours.as_deref(),
        Some("Pas de cours : Inondations")
    );
    assert_eq!(
        e.jours[2].sans_cours.as_deref(),
        Some("Pas de cours : Congés")
    );
}

#[sqlx::test(migrations = false)]
async fn matin_et_apres_midi_fermes_pour_deux_raisons(pool: PgPool) {
    let m = preparer(&pool).await;
    let moitie = |demi, libelle: &str| DemandeJourSansCours {
        demi_journee: Some(demi),
        ..jour(LUNDI, LUNDI, libelle)
    };
    declarer_jours_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &[
            moitie(DemiJourneeFermee::Matin, "Ville morte"),
            moitie(DemiJourneeFermee::ApresMidi, "Pluies"),
        ],
    )
    .await
    .expect("déclarer");
    let e = ecran_edt(&pool, &m.ctx, &DemandeEdt::default(), LUNDI)
        .await
        .expect("semaine");
    assert_eq!(
        e.jours[0].sans_cours.as_deref(),
        Some("Pas de cours : Ville morte (matin), Pluies (après-midi)")
    );
}

#[sqlx::test(migrations = false)]
async fn declare_apres_coup_et_retire_sous_un_autre(pool: PgPool) {
    let m = preparer(&pool).await;
    absent(&pool, &m, LUNDI).await;
    let e = declarer(&pool, &m.ctx, m.annee, &jour(LUNDI, LUNDI, "Pluies"), LUNDI)
        .await
        .expect("déclarer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Pluies : c'est noté. Une absence déjà notée : gardée, elle ne compte pas.")
    );
    assert_eq!(
        e.ensuite.as_ref().expect("prévenir").ecran,
        "messages.ecrire"
    );
    assert_eq!(ligne(&e, "Pluies").a_savoir.len(), 1);
    let e = declarer(
        &pool,
        &m.ctx,
        m.annee,
        &vacances(LUNDI, date!(2026 - 11 - 07), "Congés"),
        date!(2026 - 12 - 01),
    )
    .await
    .expect("déclarer");
    assert!(e.ensuite.is_none(), "c'est passé : personne à prévenir");
    // Les congés couvrent encore ce lundi : l'absence ne revient pas.
    let p = ligne(&e, "Pluies");
    let e = retirer(&pool, &m.ctx, m.annee, p.jour, p.version, LUNDI)
        .await
        .expect("retirer");
    assert_eq!(e.fait.as_deref(), Some("Déclaration retirée."));
    let c = ligne(&e, "Congés");
    let e = retirer(&pool, &m.ctx, m.annee, c.jour, c.version, LUNDI)
        .await
        .expect("retirer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Déclaration retirée : une absence compte de nouveau.")
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence WHERE deleted_at IS NULL"
        )
        .await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM jour_sans_cours").await,
        2
    );
}

#[sqlx::test(migrations = false)]
async fn ce_qui_etait_prevu_ce_jour_la_se_dit(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let mardi = date!(2026 - 11 - 03);
    evaluation(&pool, &m.ctx, m.maths, "DEVOIR", mardi).await;
    modifier_seance(
        &pool,
        &m.ctx,
        &DemandeModification {
            seance: p.maths_b,
            date: LUNDI,
            changement: Changement::Deplacement {
                nouvelle_date: mardi,
                creneau_debut: le_creneau(&pool, 2, "08:00").await,
                creneau_fin: None,
                salle: None,
            },
            motif: "Réunion".into(),
            absence: None,
        },
    )
    .await
    .expect("déplacer");
    let e = declarer(&pool, &m.ctx, m.annee, &jour(mardi, mardi, "Fête"), LUNDI)
        .await
        .expect("déclarer");
    assert_eq!(
        ligne(&e, "Fête").a_savoir,
        [
            "Une évaluation est prévue : Mathématiques en CM2 A le 03/11/2026.",
            "Un cours avait été déplacé ici : il n'aura pas lieu.",
        ]
    );
    // Passé, il n'y a plus rien à faire.
    let e = voir(&pool, &m, m.annee, date!(2026 - 11 - 04)).await;
    assert!(ligne(&e, "Fête").a_savoir.is_empty());
}

#[sqlx::test(migrations = false)]
async fn un_cycle_un_moment_puis_corriger(pool: PgPool) {
    let m = preparer(&pool).await;
    ajouter_cycles(&pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("cycle");
    let demande = DemandeJourSansCours {
        cycle: Some("COLLEGE".into()),
        demi_journee: Some(DemiJourneeFermee::Matin),
        motif: MotifJourSansCours::Examen,
        ..jour(LUNDI, LUNDI, "Brevet blanc")
    };
    let e = declarer(&pool, &m.ctx, m.annee, &demande, LUNDI)
        .await
        .expect("déclarer");
    assert_eq!(e.cycles.len(), 3);
    assert_eq!(e.cycles[0].cycle, None);
    let j = ligne(&e, "Brevet blanc").clone();
    assert_eq!(j.detail, "Examen · Collège seulement · le matin seulement");
    assert_eq!(e.resume, "2026-2027 · aucun jour de fermeture");
    assert_eq!(libelle_du_jour(&pool, &m, LUNDI, "matin").await, None);

    let r = modifier(
        &pool,
        &m.ctx,
        m.annee,
        j.jour,
        j.version + 1,
        &demande,
        LUNDI,
    )
    .await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
    let r = retirer(&pool, &m.ctx, m.annee, j.jour, j.version + 1, LUNDI).await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
    let e = modifier(
        &pool,
        &m.ctx,
        m.annee,
        j.jour,
        j.version,
        &jour(LUNDI, LUNDI, "Examen blanc"),
        LUNDI,
    )
    .await
    .expect("corriger");
    assert_eq!(e.fait.as_deref(), Some("Examen blanc : c'est corrigé."));
    assert_eq!(
        libelle_du_jour(&pool, &m, LUNDI, "matin").await.as_deref(),
        Some("Examen blanc")
    );
}

#[sqlx::test(migrations = false)]
async fn qui_peut_et_annee_close(pool: PgPool) {
    let m = preparer(&pool).await;
    let r = ecran_jours(&pool, &m.prof, None, LUNDI).await;
    assert_eq!(code(r), "INTERDIT");
    let r = ajouter(
        &pool,
        &m.prof,
        m.annee,
        &[jour(LUNDI, LUNDI, "Fête")],
        LUNDI,
    )
    .await;
    assert_eq!(code(r), "INTERDIT");
    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let e = ecran_jours(&pool, &censeur, None, LUNDI)
        .await
        .expect("censeur");
    assert!(e.peut_modifier);

    let j = declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &jour(LUNDI, LUNDI, "Fête"))
        .await
        .expect("déclarer");
    cloturer_d_office(&pool, m.annee.0).await;
    let e = voir(&pool, &m, m.annee, LUNDI).await;
    assert!(!e.peut_modifier && e.ferme.is_some());
    assert!(e.propositions.is_empty() && e.motifs.is_empty());
    assert_eq!(ligne(&e, "Fête").jour, j.id);
    for r in [
        ajouter(
            &pool,
            &m.ctx,
            m.annee,
            &[jour(LUNDI, LUNDI, "Autre")],
            LUNDI,
        )
        .await,
        retirer(&pool, &m.ctx, m.annee, j.id, j.version, LUNDI).await,
    ] {
        assert_eq!(code(r), "ANNEE_CLOTUREE");
    }
    let r = ecran_jours(&pool, &m.ctx, Some(AnneeScolaireId::nouveau()), LUNDI).await;
    assert_eq!(code(r), "INTROUVABLE");
    let r = retirer(&pool, &m.ctx, m.annee, JourSansCoursId::nouveau(), 1, LUNDI).await;
    assert_eq!(code(r), "INTROUVABLE");
}

/// Un appel en train de s'écrire quand on déclare le jour : la déclaration l'attend et compte ses
/// absences.
#[sqlx::test(migrations = false)]
async fn un_appel_en_cours_d_ecriture_est_attendu(pool: PgPool) {
    let m = preparer(&pool).await;
    let mut appel = pool.begin().await.expect("transaction");
    sqlx::query(
        "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id, date,
                              demi_journee, signalee_par)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, classe_id, id, $1, 'matin', $2
           FROM inscription WHERE id = $3",
    )
    .bind(LUNDI)
    .bind(m.ctx.utilisateur_id.0)
    .bind(m.eleves[0].0)
    .execute(&mut *appel)
    .await
    .expect("absence");
    let fete = jour(LUNDI, LUNDI, "Fête");
    let (declare, _) = tokio::join!(
        declarer_jour_sans_cours(&pool, &m.ctx, m.annee, &fete),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            appel.commit().await.expect("valider");
        }
    );
    assert_eq!(declare.expect("déclarer").absences_concernees, 1);
}
