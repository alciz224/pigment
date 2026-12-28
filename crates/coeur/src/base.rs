//! Connexion et migrations.
//!
//! Chaque serveur n'a que ses tables (D-011) : il applique `migrations/commun`
//! puis son propre dossier. Les migrations sont numérotées par date et heure, donc
//! deux dossiers ne produisent jamais le même numéro.

use sqlx::migrate::{Migration, Migrator};
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};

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
    // Nos requêtes sont courtes : PostgreSQL passait plus de temps à les compiler (« jit »)
    // qu'à les exécuter, 250 ms pour quatre appareils (E-147).
    let options = url.parse::<PgConnectOptions>()?.options([("jit", "off")]);
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect_with(options)
        .await?;
    migrateur(serveur)
        .run(&pool)
        .await
        .map_err(crate::Erreur::technique)?;
    Ok(pool)
}

/// D-055 : une opération de masse (clôture, import, rattrapage, fin d'année) refait le plan de
/// chaque requête, y compris les contrôles de clés étrangères de PostgreSQL. Un plan gardé pour
/// la transaction, fait quand la table venait d'être vide (le premier bulletin d'une clôture),
/// la parcourrait entière à chaque ligne suivante.
pub(crate) async fn operation_de_masse(cx: &mut sqlx::PgConnection) -> Result<(), crate::Erreur> {
    sqlx::query("SET LOCAL plan_cache_mode = force_custom_plan")
        .execute(cx)
        .await?;
    Ok(())
}
