//! Un emploi du temps publié pour les tests de M9b : les horaires de l'école (8 h–9 h,
//! 9 h–10 h, récréation, 10 h 15–11 h 15, du lundi au vendredi) et, chaque lundi, maths de
//! CM2 A à 8 h (Sylla), français de CM2 A à 9 h (Touré), maths de CM2 B à 10 h 15 (Sylla).

use coeur::annee::classes::attribuer;
use coeur::emploi_du_temps::seances::{Place, placer_seance};
use coeur::emploi_du_temps::{
    DemandeCreneau, DemandeGrille, DemandeVersion, creer_grille, creer_version, publier_version,
};
use domaine::enums::TypeCreneau;
use domaine::id::{AttributionId, CreneauId, ProgrammeId, SeanceId, VersionEmploiDuTempsId};
use sqlx::PgPool;
use time::macros::{date, time};

use super::compter;
use super::notes::Monde;

pub struct Publiee {
    pub version: VersionEmploiDuTempsId,
    pub maths_a: SeanceId,
    pub francais_a: SeanceId,
    pub maths_b: SeanceId,
    pub attribution_maths_b: AttributionId,
}

pub async fn le_creneau(pool: &PgPool, jour: i16, debut: &str) -> CreneauId {
    CreneauId(
        sqlx::query_scalar(
            "SELECT id FROM creneau WHERE jour = $1 AND heure_debut = $2::time AND deleted_at IS NULL",
        )
        .bind(jour)
        .bind(debut)
        .fetch_one(pool)
        .await
        .expect("créneau"),
    )
}

pub async fn place(pool: &PgPool, jour: i16, debut: &str) -> Place {
    Place {
        jour,
        creneau_debut: le_creneau(pool, jour, debut).await,
        creneau_fin: None,
        salle: None,
    }
}

pub async fn numero(pool: &PgPool, v: VersionEmploiDuTempsId) -> i64 {
    compter(
        pool,
        &format!(
            "SELECT version FROM version_emploi_du_temps WHERE id = '{}'",
            v.0
        ),
    )
    .await
}

pub async fn publiee(pool: &PgPool, m: &Monde) -> Publiee {
    publiee_le(pool, m, 1).await
}

/// Les trois séances un autre jour de la semaine (1 = lundi … 7 = dimanche).
pub async fn publiee_le(pool: &PgPool, m: &Monde, jour: i16) -> Publiee {
    let mut semaine = vec![1, 2, 3, 4, 5];
    if jour > 5 {
        semaine.push(jour);
    }
    let c = |debut, fin, t| DemandeCreneau {
        jours: semaine.to_vec(),
        heure_debut: debut,
        heure_fin: fin,
        type_creneau: t,
        libelle: None,
    };
    creer_grille(
        pool,
        &m.ctx,
        &DemandeGrille {
            annee: m.annee,
            cibles: vec![],
            libelle: "Horaires".into(),
            creneaux: vec![
                c(time!(8:00), time!(9:00), TypeCreneau::Cours),
                c(time!(9:00), time!(10:00), TypeCreneau::Cours),
                c(time!(10:00), time!(10:15), TypeCreneau::Pause),
                c(time!(10:15), time!(11:15), TypeCreneau::Cours),
            ],
        },
    )
    .await
    .expect("grille");
    let version = creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Semaine type".into(),
            date_debut: date!(2026 - 10 - 05),
            copier_de: None,
            motif: None,
        },
    )
    .await
    .expect("version")
    .id;
    let p_maths: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(pool)
            .await
            .expect("programme");
    let attribution_maths_b = attribuer(pool, &m.ctx, m.cm2b, ProgrammeId(p_maths), m.fiche_prof)
        .await
        .expect("maths de CM2 B");
    let mut seances = Vec::new();
    for (a, debut) in [
        (m.maths, "08:00"),
        (m.francais, "09:00"),
        (attribution_maths_b, "10:15"),
    ] {
        let p = placer_seance(pool, &m.ctx, version, a, &place(pool, jour, debut).await)
            .await
            .expect("séance");
        assert!(p.conflits.is_empty());
        seances.push(p.seance);
    }
    publier_version(pool, &m.ctx, version, numero(pool, version).await)
        .await
        .expect("publier");
    Publiee {
        version,
        maths_a: seances[0],
        francais_a: seances[1],
        maths_b: seances[2],
        attribution_maths_b,
    }
}
