//! Le journal des modifications : numérotation à la validation (parade au risque K12)
//! et colonnes communes tenues par la base.

mod commun;

use std::collections::BTreeSet;
use std::time::Duration;

use coeur::base::Serveur;
use coeur::journal;
use sqlx::PgPool;
use uuid::Uuid;

async fn inserer_region(executeur: impl sqlx::PgExecutor<'_>) -> Uuid {
    let id = commun::id();
    sqlx::query("INSERT INTO region (id, code, libelle) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(format!("R{id}"))
        .bind(format!("Région {id}"))
        .execute(executeur)
        .await
        .expect("insertion");
    id
}

async fn seq_de(pool: &PgPool, id: Uuid) -> Option<i64> {
    sqlx::query_scalar("SELECT seq FROM journal_modification WHERE ligne_id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .expect("lecture")
        .flatten()
}

/// La transaction qui écrit la première mais valide la dernière reçoit le plus grand
/// numéro : un lecteur passé entre-temps ne la saute pas.
#[sqlx::test(migrations = false)]
async fn le_numero_suit_l_ordre_des_validations(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;

    let mut lente = pool.begin().await.expect("tx");
    let premiere = inserer_region(&mut *lente).await;

    let mut rapide = pool.begin().await.expect("tx");
    let seconde = inserer_region(&mut *rapide).await;
    rapide.commit().await.expect("validation");

    // Un lecteur passe maintenant : il ne voit que la transaction validée.
    let lues = journal::depuis(&pool, 0, 100).await.expect("journal");
    assert_eq!(
        lues.iter().map(|m| m.ligne_id).collect::<Vec<_>>(),
        vec![seconde]
    );
    let curseur = lues[0].seq;

    lente.commit().await.expect("validation");

    // Après sa validation, la lente porte un numéro plus grand que le curseur du lecteur.
    let seq_lente = seq_de(&pool, premiere).await.expect("numérotée");
    assert!(
        seq_lente > curseur,
        "{seq_lente} devrait dépasser {curseur}"
    );
    let suite = journal::depuis(&pool, curseur, 100).await.expect("journal");
    assert_eq!(
        suite.iter().map(|m| m.ligne_id).collect::<Vec<_>>(),
        vec![premiere]
    );
}

/// Dix écrivains en parallèle, des transactions de durées variables, un lecteur qui
/// avance son curseur pendant ce temps : il doit tout recevoir, sans rien sauter.
#[sqlx::test(migrations = false)]
async fn un_lecteur_ne_saute_aucune_modification(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;

    let mut ecrivains = Vec::new();
    for e in 0..10u64 {
        let pool = pool.clone();
        ecrivains.push(tokio::spawn(async move {
            let mut ecrites = Vec::new();
            for i in 0..15u64 {
                let mut tx = pool.begin().await.expect("tx");
                ecrites.push(inserer_region(&mut *tx).await);
                // Durée variable entre l'écriture et la validation.
                tokio::time::sleep(Duration::from_millis((e * 7 + i * 3) % 20)).await;
                tx.commit().await.expect("validation");
            }
            ecrites
        }));
    }

    let lecteur = {
        let pool = pool.clone();
        tokio::spawn(async move {
            let mut curseur = 0;
            let mut recues = BTreeSet::new();
            let mut tours_sans_rien = 0;
            while tours_sans_rien < 50 {
                let lot = journal::depuis(&pool, curseur, 7).await.expect("journal");
                if lot.is_empty() {
                    tours_sans_rien += 1;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    continue;
                }
                tours_sans_rien = 0;
                for m in lot {
                    assert!(m.seq > curseur);
                    curseur = m.seq;
                    recues.insert(m.ligne_id);
                }
            }
            recues
        })
    };

    let mut attendues = BTreeSet::new();
    for e in ecrivains {
        attendues.extend(e.await.expect("écrivain"));
    }
    let recues = lecteur.await.expect("lecteur");
    assert_eq!(attendues.len(), 150);
    assert_eq!(recues, attendues, "le lecteur a sauté des modifications");
}

#[sqlx::test(migrations = false)]
async fn chaque_ecriture_est_journalisee_avec_sa_version(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let id = inserer_region(&pool).await;
    commun::executer(
        &pool,
        &format!("UPDATE region SET libelle = 'Kindia' WHERE id = '{id}'"),
    )
    .await;

    // Chaque écriture a son entrée…
    let ecrites: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM journal_modification WHERE ligne_id = $1 ORDER BY seq",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .expect("journal");
    assert_eq!(ecrites, vec![1, 2]);
    // … et la lecture ne rend que la dernière : l'état actuel part une fois (D-053).
    let versions: Vec<i64> = journal::depuis(&pool, 0, 10)
        .await
        .expect("journal")
        .into_iter()
        .filter(|m| m.ligne_id == id)
        .map(|m| m.version)
        .collect();
    assert_eq!(versions, vec![2]);
    assert!(journal::dernier_numero(&pool).await.expect("max") >= 2);
}

#[sqlx::test(migrations = false)]
async fn version_et_date_de_modification_tenues_par_la_base(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let id = inserer_region(&pool).await;

    commun::executer(
        &pool,
        &format!("UPDATE region SET libelle = 'Boké' WHERE id = '{id}'"),
    )
    .await;
    let (version, change): (i64, bool) =
        sqlx::query_as("SELECT version, updated_at > created_at FROM region WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("lecture");
    assert_eq!(version, 2);
    assert!(change);

    // Une version plus grande fournie (réception d'une synchronisation) est gardée.
    commun::executer(
        &pool,
        &format!("UPDATE region SET version = 10 WHERE id = '{id}'"),
    )
    .await;
    let version: i64 = sqlx::query_scalar("SELECT version FROM region WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("lecture");
    assert_eq!(version, 10);

    // L'identifiant ne change jamais.
    let e = commun::refus(
        &pool,
        &format!("UPDATE region SET id = gen_random_uuid() WHERE id = '{id}'"),
    )
    .await;
    assert_eq!(e.code(), "INTEGRITE");
}
