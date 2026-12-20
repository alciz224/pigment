//! Serveur d'école : pilote les opérations d'une seule école, hors ligne.
//!
//! Phase 4 : démarrage, migrations et route de santé seulement. Les routes métier
//! arrivent avec les services (phase 6) ; une route ne contient jamais de règle ni de SQL.

use axum::{Router, routing::get};
use coeur::base::{self, Serveur};
use coeur::referentiels;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    if let Err(message) = demarrer().await {
        tracing::error!("{message}");
        std::process::exit(1);
    }
}

async fn demarrer() -> Result<(), String> {
    let url = std::env::var("DATABASE_URL")
        .map_err(|_| "Variable DATABASE_URL absente : adresse de la base PostgreSQL.".to_owned())?;
    let adresse = std::env::var("ADRESSE_ECOUTE").unwrap_or_else(|_| "127.0.0.1:8080".to_owned());

    let pool = base::ouvrir(&url, Serveur::Ecole)
        .await
        .map_err(|e| format!("Base de données : {}", e.message_utilisateur()))?;
    tracing::info!("base à jour");
    // Première installation seulement ; ensuite la synchronisation apporte les versions du cloud.
    let mut cx = pool
        .acquire()
        .await
        .map_err(|e| format!("Base de données : {e}"))?;
    referentiels::charger_si_vide(&mut cx)
        .await
        .map_err(|e| format!("Référentiels : {}", e.message_utilisateur()))?;
    drop(cx);

    let routes = Router::new().route("/sante", get(|| async { "ok" }));
    let ecoute = tokio::net::TcpListener::bind(&adresse)
        .await
        .map_err(|e| format!("Impossible d'écouter sur {adresse} : {e}"))?;
    tracing::info!(%adresse, "serveur démarré");
    axum::serve(ecoute, routes)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| format!("Serveur : {e}"))
}
