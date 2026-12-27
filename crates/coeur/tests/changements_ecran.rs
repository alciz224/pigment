//! Phase 10, B20 (D-078) : l'écran « Changements du jour » — les séances à décider d'un
//! enseignant absent (D-050 point 4), les remplaçants et moments proposés, changer et retirer
//! (D105, D-050 points 1 et 2).

mod commun;

use coeur::assiduite::enseignants::{DemandeAbsenceEnseignant, signaler_absence_enseignant};
use coeur::emploi_du_temps::jour::Changement;
use coeur::vues::changements::{
    DemandeChangements, DemandeChanger, GroupeChangement, changer, ecran_changements, options,
    retirer,
};
use commun::edt::publiee;
use commun::notes::preparer;
use domaine::enums::{DemiJourneeFermee, TypeAbsenceEnseignant};
use domaine::id::{EnseignantId, SeanceId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LUNDI: Date = date!(2026 - 11 - 02);

fn demande(seance: SeanceId, changement: Changement) -> DemandeChanger {
    DemandeChanger {
        seance,
        date: LUNDI,
        changement,
        motif: "Enseignant absent".into(),
        absence: None,
    }
}

#[sqlx::test(migrations = false)]
async fn l_ecran_des_changements_du_jour(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let toure = EnseignantId(
        sqlx::query_scalar("SELECT enseignant_id FROM attribution WHERE id = $1")
            .bind(m.francais.0)
            .fetch_one(&pool)
            .await
            .expect("Touré"),
    );
    let vue = DemandeChangements::default();

    // Rien à décider : la carte par défaut est vide, avec sa phrase.
    let e = ecran_changements(&pool, &m.ctx, &vue, LUNDI)
        .await
        .expect("écran");
    assert_eq!(e.jour, "Lundi 02/11/2026");
    assert!(e.aujourd_hui);
    assert_eq!(e.resume, "Lundi 02/11/2026 · 3 séances · rien à décider");
    assert_eq!(e.cartes[0].nombre, "0");
    assert!(e.cartes[0].actif);
    assert_eq!(e.cartes[2].nombre, "3");
    assert!(e.lignes.is_empty());
    assert_eq!(
        e.vide.as_deref(),
        Some("Rien à décider : aucun enseignant absent ou indisponible sans solution.")
    );
    assert_eq!(e.classes.len(), 2);

    // Sylla absent lundi matin : ses deux séances sont à décider.
    let absence = signaler_absence_enseignant(
        &pool,
        &m.ctx,
        m.fiche_prof,
        &DemandeAbsenceEnseignant {
            date: LUNDI,
            demi_journee: DemiJourneeFermee::Matin,
            genre: TypeAbsenceEnseignant::Absence,
            minutes_retard: None,
            motif: None,
            commentaire: None,
        },
    )
    .await
    .expect("absence");
    let e = ecran_changements(&pool, &m.ctx, &vue, LUNDI)
        .await
        .expect("écran");
    assert_eq!(e.resume, "Lundi 02/11/2026 · 2 séances à décider");
    assert_eq!(e.cartes[0].ton, "alerte");
    assert_eq!(e.lignes.len(), 2);
    let l = &e.lignes[0];
    assert_eq!(l.seance, p.maths_a);
    assert_eq!(l.heures, "08:00 – 09:00");
    assert_eq!(l.classe, "CM2 A");
    assert_eq!(l.matiere, "Mathématiques");
    assert_eq!(
        l.alerte.as_deref(),
        Some("Sylla Fanta est absent(e) ce matin : à décider")
    );
    assert_eq!(l.absence, Some(absence));
    assert!(l.peut_changer && !l.peut_retirer);
    assert_eq!(e.compte, "1 à 2 sur 2 séances");

    // Filtres : la classe, la recherche.
    let e = ecran_changements(
        &pool,
        &m.ctx,
        &DemandeChangements {
            classe: Some(m.cm2b),
            ..vue.clone()
        },
        LUNDI,
    )
    .await
    .expect("CM2 B");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.lignes[0].seance, p.maths_b);
    let e = ecran_changements(
        &pool,
        &m.ctx,
        &DemandeChangements {
            groupe: Some(GroupeChangement::Toutes),
            texte: Some("toure".into()),
            ..vue.clone()
        },
        LUNDI,
    )
    .await
    .expect("recherche");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.lignes[0].matiere, "Français");
    assert!(e.lignes[0].alerte.is_none());

    // Ce que le moteur propose pour les maths de CM2 A.
    let o = options(&pool, &m.ctx, p.maths_a, LUNDI)
        .await
        .expect("options");
    assert_eq!(
        o.titre,
        "Mathématiques · CM2 A · lundi 02/11/2026, 08:00 – 09:00"
    );
    assert_eq!(
        o.remplacants.len(),
        1,
        "Sylla est absent ; Touré est libre à 8 h"
    );
    assert_eq!(o.remplacants[0].enseignant, toure);
    assert_eq!(o.remplacants[0].nom, "Touré Fanta");
    assert_eq!(
        o.remplacants[0].raison,
        "Enseigne déjà en CM2 A · 1 séance ce jour"
    );
    // Lundi : Sylla est absent ; le premier moment libre est mardi 8 h.
    assert_eq!(o.moments[0].libelle, "Mardi 03/11 · 08:00 – 09:00");
    assert_eq!(o.moments[0].date, date!(2026 - 11 - 03));
    assert!(o.moments.len() <= 12);
    assert!(o.moments.iter().all(|x| x.date != LUNDI));
    // Le lundi suivant, Touré est libre à 10 h 15 ; déplacé à 10 h 15, il n'est plus proposé.
    let lundi9 = date!(2026 - 11 - 09);
    let o = options(&pool, &m.ctx, p.maths_b, lundi9)
        .await
        .expect("options");
    assert_eq!(o.remplacants.len(), 1);
    assert_eq!(o.remplacants[0].enseignant, toure);
    changer(
        &pool,
        &m.ctx,
        &vue,
        &DemandeChanger {
            date: lundi9,
            ..demande(
                p.francais_a,
                Changement::Deplacement {
                    nouvelle_date: lundi9,
                    creneau_debut: commun::edt::le_creneau(&pool, 1, "10:15").await,
                    creneau_fin: None,
                    salle: None,
                },
            )
        },
        LUNDI,
    )
    .await
    .expect("déplacement");
    let o = options(&pool, &m.ctx, p.maths_b, lundi9)
        .await
        .expect("options");
    assert!(o.remplacants.is_empty(), "Touré a cours à 10 h 15");

    // Faire remplacer, avec l'absence d'origine.
    let e = changer(
        &pool,
        &m.ctx,
        &vue,
        &DemandeChanger {
            absence: Some(absence),
            ..demande(
                p.maths_a,
                Changement::Remplacement {
                    enseignant: toure,
                    activite: None,
                },
            )
        },
        LUNDI,
    )
    .await
    .expect("remplacement");
    assert_eq!(
        e.fait.as_deref(),
        Some("Remplaçant noté : il fait aussi l'appel de la classe.")
    );
    assert!(e.cartes[1].actif, "on voit les séances changées");
    assert_eq!(e.cartes[0].nombre, "1");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(
        e.lignes[0].etat.as_deref(),
        Some("Remplacée : Touré Fanta remplace Sylla Fanta")
    );
    assert!(e.lignes[0].peut_retirer && !e.lignes[0].peut_changer);

    // Un changement qui crée un conflit est refusé, en clair : CM2 A a déjà cours à 8 h.
    let conflit = changer(
        &pool,
        &m.ctx,
        &vue,
        &demande(
            p.francais_a,
            Changement::Deplacement {
                nouvelle_date: LUNDI,
                creneau_debut: commun::edt::le_creneau(&pool, 1, "08:00").await,
                creneau_fin: None,
                salle: None,
            },
        ),
        LUNDI,
    )
    .await
    .expect_err("conflit");
    assert_eq!(conflit.code(), "CONFLIT_CE_JOUR");
    assert!(conflit.to_string().contains("la classe CM2 A a déjà cours"));

    // Annuler les maths de CM2 B : plus rien à décider.
    let e = changer(
        &pool,
        &m.ctx,
        &vue,
        &demande(p.maths_b, Changement::Annulation),
        LUNDI,
    )
    .await
    .expect("annulation");
    assert_eq!(
        e.fait.as_deref(),
        Some("Séance annulée. Les familles sont prévenues selon les règles de l'école.")
    );
    assert_eq!(e.cartes[0].nombre, "0");
    assert_eq!(e.cartes[0].ton, "bon");
    assert_eq!(e.lignes.len(), 2);
    let annulee = e
        .lignes
        .iter()
        .find(|l| l.seance == p.maths_b)
        .expect("annulée");
    assert_eq!(annulee.etat.as_deref(), Some("Annulée"));
    assert!(annulee.barree);
    assert_eq!(annulee.note.as_deref(), Some("Motif : Enseignant absent"));

    // Retirer l'annulation : la séance redevient à décider.
    let e = retirer(
        &pool,
        &m.ctx,
        &vue,
        annulee.modification.expect("modification"),
        LUNDI,
    )
    .await
    .expect("retirer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Changement retiré : la séance redevient celle de l'emploi du temps.")
    );
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.lignes[0].seance, p.maths_b);

    // Un autre jour ; un jour sans séance.
    let e = ecran_changements(
        &pool,
        &m.ctx,
        &DemandeChangements {
            date: Some(e.lendemain),
            groupe: Some(GroupeChangement::Toutes),
            ..vue.clone()
        },
        LUNDI,
    )
    .await
    .expect("mardi");
    assert!(!e.aujourd_hui);
    assert_eq!(e.vide.as_deref(), Some("Aucune séance ce jour-là."));
    assert_eq!(e.resume, "Mardi 03/11/2026 · aucune séance");

    // Un enseignant ne décide pas des changements.
    let refus = ecran_changements(&pool, &m.prof, &vue, LUNDI)
        .await
        .expect_err("enseignant");
    assert_eq!(refus.code(), "INTERDIT");
    let refus = options(&pool, &m.prof, p.maths_a, LUNDI)
        .await
        .expect_err("enseignant");
    assert_eq!(refus.code(), "INTERDIT");
}
