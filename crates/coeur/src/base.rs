//! Connexion et migrations.
//!
//! Chaque serveur n'a que ses tables (D-011) : il applique `migrations/commun`
//! puis son propre dossier. Les migrations sont numérotées par date et heure, donc
//! deux dossiers ne produisent jamais le même numéro.

use sqlx::migrate::{Migration, Migrator};
use sqlx::postgres::{PgPool, PgPoolOptions};

static COMMUN: Migrator = sqlx::migrate!("../../migrations/commun");
static ECOLE: Migrator = sqlx::migrate!("../../migrations/ecole");
static CLOUD: Migrator = sqlx::migrate!("../../migrations/cloud");

/// Le serveur pour lequel on prépare une base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Serveur {
    Ecole,
    Cloud,
}

/// Les migrations d'un serveur : le dossier commun, puis le sien, dans l'ordre des numéros.
pub fn migrateur(serveur: Serveur) -> Migrator {
    let propre = match serveur {
        Serveur::Ecole => &ECOLE,
        Serveur::Cloud => &CLOUD,
    };
    let migrations: Vec<Migration> = COMMUN.iter().chain(propre.iter()).cloned().collect();
    Migrator::with_migrations(migrations)
}

/// Ouvre le pool de connexions et met la base à jour (T14 de la référence : les
/// migrations sont jouées au démarrage, l'école n'a rien à lancer à la main).
pub async fn ouvrir(url: &str, serveur: Serveur) -> Result<PgPool, crate::Erreur> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(url)
        .await?;
    migrateur(serveur)
        .run(&pool)
        .await
        .map_err(crate::Erreur::technique)?;
    Ok(pool)
}
