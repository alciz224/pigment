//! M9c : génération automatique de la semaine type (D106, D-051).

mod commun;

use coeur::annee::classes::attribuer;
use coeur::emploi_du_temps::enseignants::{DemandeIndisponibilite, declarer_indisponibilite};
use coeur::emploi_du_temps::generation::generer_version;
use coeur::emploi_du_temps::lecture::{Vue, semaine};
use coeur::emploi_du_temps::seances::{NatureAlerte, conflits, placer_seance};
use coeur::emploi_du_temps::{
    DemandeCreneau, DemandeGrille, DemandeVersion, creer_grille, creer_version, publier_version,
};
use commun::compter;
use commun::edt::{numero, place};
use commun::notes::{Monde, code, preparer};
use domaine::enums::TypeCreneau;
use domaine::id::{ProgrammeId, VersionEmploiDuTempsId};
use sqlx::PgPool;
use time::macros::{date, time};

/// Trois heures de cours chaque matin, du lundi au vendredi ; maths de CM2 B à Sylla (qui a
/// déjà celles de CM2 A) : 12 heures à placer, dont 8 pour Sylla.
async fn ecole(pool: &PgPool, m: &Monde) {
    let c = |debut, fin, t| DemandeCreneau {
        jours: vec![1, 2, 3, 4, 5],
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
    let p: uuid::Uuid = sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
        .bind(m.maths.0)
        .fetch_one(pool)
        .await
        .expect("programme");
    attribuer(pool, &m.ctx, m.cm2b, ProgrammeId(p), m.fiche_prof)
        .await
        .expect("maths de CM2 B");
}

async fn version(pool: &PgPool, m: &Monde, libelle: &str) -> VersionEmploiDuTempsId {
    creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: libelle.into(),
            date_debut: date!(2026 - 10 - 05),
            copier_de: None,
            motif: None,
        },
    )
    .await
    .expect("version")
    .id
}

#[sqlx::test(migrations = false)]
async fn generer_une_semaine_type(pool: PgPool) {
    let m = preparer(&pool).await;
    ecole(&pool, &m).await;
    let v = version(&pool, &m, "Semaine type").await;
    // Les maths de CM2 A le lundi à 8 h, posées à la main : elles restent.
    let main = placer_seance(&pool, &m.ctx, v, m.maths, &place(&pool, 1, "08:00").await)
        .await
        .expect("à la main")
        .seance;
    // Un enseignant ne génère pas ; un ancien numéro de version est refusé.
    let n = numero(&pool, v).await;
    assert_eq!(
        code(generer_version(&pool, &m.prof, v, n).await),
        "INTERDIT"
    );
    assert_eq!(
        code(generer_version(&pool, &m.ctx, v, n - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let g = generer_version(&pool, &m.ctx, v, n).await.expect("générer");
    assert_eq!((g.retirees, g.gardees, g.placees), (0, 1, 11));
    assert!(g.non_placees.is_empty(), "{:?}", g.non_placees);
    // Sans conflit ; les heures du programme sont faites.
    let a = conflits(&pool, &m.ctx, v).await.expect("analyse");
    assert!(a.bloquants.is_empty(), "{:?}", a.bloquants);
    assert!(
        a.alertes.iter().all(|x| x.nature != NatureAlerte::Heures),
        "{:?}",
        a.alertes
    );
    // La séance à la main est toujours là, la seule verrouillée.
    let vue = semaine(&pool, &m.ctx, v, Vue::Tout).await.expect("semaine");
    let verrouillees: Vec<_> = vue.iter().filter(|s| s.verrouillee).map(|s| s.id).collect();
    assert_eq!(verrouillees, [main]);
    // Les quatre heures de français s'étalent sur quatre jours.
    let mut jours: Vec<i16> = vue
        .iter()
        .filter(|s| s.matiere == "Français")
        .map(|s| s.jour)
        .collect();
    jours.dedup();
    assert_eq!(jours.len(), 4);
    // Regénérer : les séances générées sont refaites, à l'identique.
    let g2 = generer_version(&pool, &m.ctx, v, numero(&pool, v).await)
        .await
        .expect("regénérer");
    assert_eq!((g2.retirees, g2.gardees, g2.placees), (11, 1, 11));
    let vue2 = semaine(&pool, &m.ctx, v, Vue::Tout).await.expect("semaine");
    let forme = |v: &[coeur::emploi_du_temps::lecture::SeanceVue]| {
        v.iter()
            .map(|s| (s.jour, s.heure_debut, s.classe.clone(), s.matiere.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(forme(&vue), forme(&vue2));
    // Les lignes écrites ont leur auteur.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM seance WHERE modifie_par IS NULL OR appareil_id IS NULL"
        )
        .await,
        0
    );
    // Publiée, la version ne se regénère plus.
    let p = publier_version(&pool, &m.ctx, v, numero(&pool, v).await)
        .await
        .expect("publier");
    assert_eq!(
        code(generer_version(&pool, &m.ctx, v, p.version).await),
        "VERSION_FIGEE"
    );
}

#[sqlx::test(migrations = false)]
async fn ce_qui_ne_se_place_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    ecole(&pool, &m).await;
    // Sylla n'est libre que le vendredi : trois créneaux pour huit heures.
    declarer_indisponibilite(
        &pool,
        &m.prof,
        &DemandeIndisponibilite {
            annee: m.annee,
            enseignant: None,
            jours: vec![1, 2, 3, 4],
            heure_debut: time!(7:00),
            heure_fin: time!(13:00),
            date_debut: None,
            date_fin: None,
            commentaire: None,
        },
    )
    .await
    .expect("indisponible");
    let v = version(&pool, &m, "Semaine type").await;
    let g = generer_version(&pool, &m.ctx, v, numero(&pool, v).await)
        .await
        .expect("générer");
    assert_eq!(g.placees, 7);
    let mut libelles: Vec<_> = g.non_placees.iter().map(|n| n.libelle.as_str()).collect();
    libelles.sort();
    assert_eq!(
        libelles,
        [
            "CM2 A — Mathématiques (Sylla Fanta) : 2 h sans créneau libre",
            "CM2 B — Mathématiques (Sylla Fanta) : 3 h sans créneau libre",
        ]
    );
    let a = conflits(&pool, &m.ctx, v).await.expect("analyse");
    assert!(a.bloquants.is_empty(), "{:?}", a.bloquants);
}

#[sqlx::test(migrations = false)]
async fn deux_generations_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    ecole(&pool, &m).await;
    let v = version(&pool, &m, "Semaine type").await;
    for _ in 0..3 {
        let n = numero(&pool, v).await;
        let (a, b) = tokio::join!(
            generer_version(&pool, &m.ctx, v, n),
            generer_version(&pool, &m.ctx, v, n)
        );
        assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
        let (gagnant, perdant) = if a.is_ok() { (a, b) } else { (b, a) };
        assert_eq!(code(perdant), "MODIFIEE_ENTRE_TEMPS");
        assert_eq!(gagnant.expect("gagnant").version, numero(&pool, v).await);
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM seance WHERE deleted_at IS NULL"
            )
            .await,
            12
        );
    }
}
