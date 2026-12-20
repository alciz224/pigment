//! Outils partagés par les tests d'intégration : base migrée et données minimales.
#![allow(dead_code)]

use coeur::base::{Serveur, migrateur};
use sqlx::PgPool;
use uuid::Uuid;

pub fn id() -> Uuid {
    Uuid::now_v7()
}

pub async fn migrer(pool: &PgPool, serveur: Serveur) {
    migrateur(serveur).run(pool).await.expect("migrations");
}

/// Exécute une instruction et renvoie l'erreur traduite par le cœur.
pub async fn refus(pool: &PgPool, sql: &str) -> coeur::Erreur {
    match sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
    {
        Ok(_) => panic!("l'instruction aurait dû être refusée : {sql}"),
        Err(e) => coeur::Erreur::from(e),
    }
}

pub async fn executer(pool: &PgPool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql} : {e}"));
}

pub async fn ecole(pool: &PgPool) -> Uuid {
    let e = id();
    executer(
        pool,
        &format!("INSERT INTO ecole (id, nom, statut_juridique, type_enseignement) VALUES ('{e}', 'École {e}', 'prive', 'general')"),
    )
    .await;
    e
}

pub async fn role(pool: &PgPool, code: &str, portee: &str, mode_acces: &str) -> Uuid {
    let r = id();
    executer(
        pool,
        &format!(
            "INSERT INTO role (id, code, libelle, portee, portail, mode_acces)
             VALUES ('{r}', '{code}', '{code}', '{portee}', 'administration', '{mode_acces}')"
        ),
    )
    .await;
    r
}

pub async fn permission(pool: &PgPool, code: &str, verrouillee: bool) -> Uuid {
    let p = id();
    executer(
        pool,
        &format!(
            "INSERT INTO permission (id, code, libelle, module, portee, verrouillee)
             VALUES ('{p}', '{code}', '{code}', 'test', 'ecole', {verrouillee})"
        ),
    )
    .await;
    p
}

pub async fn utilisateur(pool: &PgPool) -> Uuid {
    let u = id();
    executer(
        pool,
        &format!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, mot_de_passe_hash)
             VALUES ('{u}', 'Camara', 'Aïssatou', 'u{u}', 'hash')"
        ),
    )
    .await;
    u
}
