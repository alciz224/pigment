//! Phase 8, F1 (D-052) : recherche des tuteurs sans accents, retrait d'un cycle, suppression
//! d'un calendrier.

mod commun;

use coeur::annee::calendrier::{
    DemandeCalendrier, DemandePeriode, ouvrir_calendrier, poser_periode, supprimer_calendrier,
};
use coeur::annee::programme::{DemandeProgramme, poser_programme};
use coeur::etablissement::structure::{ajouter_cycles, retirer_cycle};
use coeur::scolarite::lecture::tuteurs;
use commun::notes::{code, preparer};
use commun::{compter, executer, refus};
use domaine::id::CalendrierId;
use sqlx::PgPool;
use time::macros::date;

#[sqlx::test(migrations = false)]
async fn tuteurs_sans_accents(pool: PgPool) {
    let m = preparer(&pool).await;
    executer(
        &pool,
        "UPDATE tuteur SET nom = 'Baldé', prenom = 'Aïssatou  Fodé' WHERE nom = 'Bah'",
    )
    .await;
    for texte in [
        "aissatou",
        "AÏSSATOU",
        "balde aissatou",
        "Fode",
        "aissatou fode balde",
    ] {
        let t = tuteurs(&pool, &m.ctx, texte).await.expect("recherche");
        assert_eq!(
            t.iter().map(|t| t.nom.as_str()).collect::<Vec<_>>(),
            ["Baldé"],
            "{texte}"
        );
    }
    assert!(
        tuteurs(&pool, &m.ctx, "aissatou bah")
            .await
            .expect("recherche")
            .is_empty()
    );
}

#[sqlx::test(migrations = false)]
async fn retirer_un_cycle(pool: PgPool) {
    let m = preparer(&pool).await;
    // Le primaire organise l'année : il reste.
    assert_eq!(
        code(retirer_cycle(&pool, &m.ctx, "PRIMAIRE").await),
        "CYCLE_UTILISE"
    );
    // La base garde la règle.
    let e = refus(
        &pool,
        "UPDATE ecole_cycle SET deleted_at = now()
          WHERE cycle_id = (SELECT id FROM cycle WHERE code = 'PRIMAIRE')",
    )
    .await;
    assert_eq!(e.code(), "CYCLE_UTILISE");
    // Un cycle proposé mais pas organisé se retire, puis se reprend.
    ajouter_cycles(&pool, &m.ctx, &["LYCEE".into()])
        .await
        .expect("lycée");
    assert!(
        retirer_cycle(&pool, &m.ctx, "LYCEE")
            .await
            .expect("retirer")
    );
    assert!(!retirer_cycle(&pool, &m.ctx, "LYCEE").await.expect("déjà"));
    assert_eq!(
        ajouter_cycles(&pool, &m.ctx, &["LYCEE".into()])
            .await
            .expect("repris"),
        ["LYCEE"]
    );
    assert_eq!(
        code(retirer_cycle(&pool, &m.prof, "LYCEE").await),
        "INTERDIT"
    );
    assert_eq!(
        code(retirer_cycle(&pool, &m.ctx, "UNIVERSITE").await),
        "CYCLE_INCONNU"
    );
    // Un programme suffit à retenir le cycle, même sans calendrier.
    let p = poser_programme(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeProgramme {
            niveau: "TERMINALE".into(),
            serie: None,
            matiere: "MATH".into(),
            coefficient: "4".into(),
            heures_semaine: "5".into(),
            type_salle: None,
        },
    )
    .await
    .expect("programme du lycée");
    assert_eq!(
        code(retirer_cycle(&pool, &m.ctx, "LYCEE").await),
        "CYCLE_UTILISE"
    );
    let _ = p;
    // Une année clôturée garde son histoire sans retenir le cycle.
    let c = ouvrir_calendrier(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeCalendrier {
            cycle: "LYCEE".into(),
            type_periode: "SEMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier du lycée");
    assert_eq!(
        code(retirer_cycle(&pool, &m.ctx, "LYCEE").await),
        "CYCLE_UTILISE"
    );
    let _ = c;
    commun::cloturer_d_office(&pool, m.annee.0).await;
    assert!(
        retirer_cycle(&pool, &m.ctx, "LYCEE")
            .await
            .expect("retirer")
    );
}

async fn version(pool: &PgPool, c: CalendrierId) -> i64 {
    sqlx::query_scalar("SELECT version FROM calendrier WHERE id = $1")
        .bind(c.0)
        .fetch_one(pool)
        .await
        .expect("version")
}

#[sqlx::test(migrations = false)]
async fn supprimer_un_calendrier(pool: PgPool) {
    let m = preparer(&pool).await;
    ajouter_cycles(&pool, &m.ctx, &["LYCEE".into()])
        .await
        .expect("lycée");
    let c = ouvrir_calendrier(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeCalendrier {
            cycle: "LYCEE".into(),
            type_periode: "SEMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    poser_periode(
        &pool,
        &m.ctx,
        c,
        &DemandePeriode {
            periode: "S1".into(),
            date_debut: date!(2026 - 10 - 01),
            date_fin: date!(2027 - 02 - 10),
            poids: None,
        },
    )
    .await
    .expect("S1");
    let v = version(&pool, c).await;
    assert_eq!(
        code(supprimer_calendrier(&pool, &m.ctx, c, v - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(supprimer_calendrier(&pool, &m.prof, c, v).await),
        "INTERDIT"
    );
    supprimer_calendrier(&pool, &m.ctx, c, v)
        .await
        .expect("supprimer");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM calendrier_periode WHERE calendrier_id = '{}' AND deleted_at IS NULL",
                c.0
            )
        )
        .await,
        0
    );
    // Rouvert ensuite, sans conflit d'unicité.
    ouvrir_calendrier(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeCalendrier {
            cycle: "LYCEE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("rouvert");
    // Une classe sans calendrier vivant : refusée par la base.
    executer(
        &pool,
        "UPDATE calendrier SET deleted_at = now()
          WHERE cycle_id = (SELECT id FROM cycle WHERE code = 'LYCEE') AND deleted_at IS NULL",
    )
    .await;
    let e = refus(
        &pool,
        "INSERT INTO classe (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, nom)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, (SELECT id FROM cycle WHERE code = 'LYCEE'),
                (SELECT id FROM niveau WHERE code = 'TERMINALE'), 'Tle Z'
           FROM classe LIMIT 1",
    )
    .await;
    assert_eq!(e.code(), "CALENDRIER_MANQUANT");

    // Le calendrier du primaire porte des classes et des notes.
    let primaire: uuid::Uuid = sqlx::query_scalar(
        "SELECT c.id FROM calendrier c JOIN cycle y ON y.id = c.cycle_id WHERE y.code = 'PRIMAIRE'",
    )
    .fetch_one(&pool)
    .await
    .expect("primaire");
    let primaire = CalendrierId(primaire);
    assert_eq!(
        code(supprimer_calendrier(&pool, &m.ctx, primaire, version(&pool, primaire).await).await),
        "CALENDRIER_UTILISE"
    );
}
