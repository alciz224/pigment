//! Phase 10, B19 (D-077) : l'écran « Voir l'emploi du temps » — une semaine datée, avec les
//! changements du jour et les jours sans cours (D-050 point 3) ; ce que voit un enseignant
//! (D-049 point 6).

mod commun;

use coeur::assiduite::{DemandeJourSansCours, declarer_jour_sans_cours};
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::vues::edt::{DemandeEdt, EcranEdt, Voir, ecran_edt};
use commun::edt::publiee;
use commun::membre;
use commun::notes::{code, preparer};
use domaine::enums::MotifJourSansCours;
use domaine::id::{EnseignantId, SeanceId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LUNDI: Date = date!(2026 - 11 - 02);

fn changement(seance: SeanceId, c: Changement) -> DemandeModification {
    DemandeModification {
        seance,
        date: LUNDI,
        changement: c,
        motif: "Réunion pédagogique".into(),
        absence: None,
    }
}

/// (heures, jour, matière, détail, état) de chaque séance montrée.
fn seances(e: &EcranEdt) -> Vec<(String, usize, String, String, Option<String>)> {
    let mut v = Vec::new();
    for r in &e.rangees {
        for (j, cases) in r.cases.iter().enumerate() {
            for c in cases {
                v.push((
                    r.heures.clone(),
                    j,
                    c.matiere.clone(),
                    c.detail.clone(),
                    c.etat.clone(),
                ));
            }
        }
    }
    v
}

#[sqlx::test(migrations = false)]
async fn l_ecran_de_l_emploi_du_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;
    let toure = EnseignantId(
        sqlx::query_scalar("SELECT enseignant_id FROM attribution WHERE id = $1")
            .bind(m.francais.0)
            .fetch_one(&pool)
            .await
            .expect("Touré"),
    );
    let vue = DemandeEdt::default();

    // La direction : une classe, la semaine datée, la version en vigueur.
    let e = ecran_edt(&pool, &m.ctx, &vue, LUNDI).await.expect("écran");
    assert_eq!(e.voir, Voir::Classe);
    assert_eq!(e.classe.map(|c| c.0), Some(m.cm2a.0));
    assert_eq!(e.classes.len(), 2);
    assert_eq!(e.resume, "Semaine du lundi 02/11/2026 au samedi 07/11/2026");
    assert_eq!(
        e.jours.len(),
        6,
        "lundi à samedi : le dimanche est jour de repos"
    );
    assert_eq!(e.jours[0].libelle, "Lundi 02/11");
    assert!(e.jours[0].aujourd_hui && e.cette_semaine);
    assert_eq!(
        e.version.as_deref(),
        Some("Emploi du temps en vigueur : Semaine type (depuis le 05/10/2026)")
    );
    let maths = (
        "08:00 – 09:00".to_owned(),
        0,
        "Mathématiques".to_owned(),
        "Sylla Fanta".to_owned(),
        None,
    );
    assert_eq!(
        seances(&e),
        [
            maths.clone(),
            (
                "09:00 – 10:00".into(),
                0,
                "Français".into(),
                "Touré Fanta".into(),
                None
            ),
        ]
    );
    assert!(e.changements.is_none());

    // Un jour sans cours ; une séance annulée ce lundi-là seulement.
    declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            date_debut: date!(2026 - 11 - 04),
            date_fin: date!(2026 - 11 - 04),
            demi_journee: None,
            cycle: None,
            motif: MotifJourSansCours::Ferie,
            libelle: "Fête".into(),
        },
    )
    .await
    .expect("jour sans cours");
    modifier_seance(
        &pool,
        &m.ctx,
        &changement(p.maths_a, Changement::Annulation),
    )
    .await
    .expect("annuler");
    modifier_seance(
        &pool,
        &m.ctx,
        &changement(
            p.maths_b,
            Changement::Remplacement {
                enseignant: toure,
                activite: None,
            },
        ),
    )
    .await
    .expect("remplacer");
    let e = ecran_edt(&pool, &m.ctx, &vue, LUNDI).await.expect("écran");
    assert_eq!(
        e.jours[2].sans_cours.as_deref(),
        Some("Pas de cours : Fête")
    );
    assert_eq!(e.changements.as_deref(), Some("1 changement cette semaine"));
    let c = &e.rangees[0].cases[0][0];
    assert_eq!(c.etat.as_deref(), Some("Annulée"));
    assert!(c.barree);
    assert_eq!(c.note.as_deref(), Some("Motif : Réunion pédagogique"));

    // La semaine suivante : la séance revient ; on navigue par semaines.
    let e2 = ecran_edt(
        &pool,
        &m.ctx,
        &DemandeEdt {
            semaine: Some(e.suivante),
            ..Default::default()
        },
        LUNDI,
    )
    .await
    .expect("suivante");
    assert!(!e2.cette_semaine);
    assert_eq!(e2.precedente, LUNDI);
    assert_eq!(seances(&e2)[0], maths);

    // Un enseignant choisi ; une salle n'est pas offerte sans salle.
    let t = ecran_edt(
        &pool,
        &m.ctx,
        &DemandeEdt {
            voir: Some(Voir::Enseignant),
            enseignant: Some(toure),
            ..Default::default()
        },
        LUNDI,
    )
    .await
    .expect("Touré");
    assert!(t.choix_voir.iter().all(|c| c.voir != Voir::Salle));
    let vu: Vec<_> = seances(&t)
        .into_iter()
        .map(|s| (s.0, s.2, s.3, s.4))
        .collect();
    assert_eq!(
        vu,
        [
            (
                "09:00 – 10:00".to_owned(),
                "Français".to_owned(),
                "CM2 A".to_owned(),
                None
            ),
            (
                "10:15 – 11:15".into(),
                "Mathématiques".into(),
                "CM2 B".into(),
                Some("Remplacée : Touré Fanta remplace Sylla Fanta".into())
            ),
        ]
    );

    // L'enseignant : son emploi du temps par défaut, ses classes ; pas d'autre enseignant.
    let s = ecran_edt(&pool, &m.prof, &vue, LUNDI).await.expect("prof");
    assert_eq!(s.voir, Voir::Moi);
    assert_eq!(
        s.choix_voir.iter().map(|c| c.voir).collect::<Vec<_>>(),
        [Voir::Moi, Voir::Classe]
    );
    assert!(s.enseignants.is_empty() && s.salles.is_empty());
    assert_eq!(s.classes.len(), 2);
    let detail: Vec<_> = seances(&s).into_iter().map(|x| (x.3, x.4)).collect();
    assert_eq!(detail[0], ("CM2 A".to_owned(), Some("Annulée".to_owned())));
    assert_eq!(detail.len(), 2);
    let s = ecran_edt(
        &pool,
        &m.prof,
        &DemandeEdt {
            voir: Some(Voir::Enseignant),
            enseignant: Some(toure),
            ..Default::default()
        },
        LUNDI,
    )
    .await
    .expect("prof, autre enseignant");
    assert_eq!(
        s.voir,
        Voir::Moi,
        "un enseignant ne regarde pas un collègue"
    );

    // Avant la version : la phrase ; avant l'année : hors de l'année.
    let a = ecran_edt(
        &pool,
        &m.ctx,
        &DemandeEdt {
            semaine: Some(date!(2026 - 09 - 30)),
            ..Default::default()
        },
        LUNDI,
    )
    .await
    .expect("avant");
    assert_eq!(
        a.jours[0].sans_cours.as_deref(),
        Some("Hors de l'année scolaire")
    );
    assert_eq!(
        a.vide.as_deref(),
        Some("Aucun emploi du temps publié pour cette semaine.")
    );
    assert_eq!(
        code(ecran_edt(&pool, &comptable, &vue, LUNDI).await),
        "INTERDIT"
    );
}
