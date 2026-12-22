//! Serveur cloud : global, toutes les écoles.
//!
//! Sans argument : sert la route de santé, les routes de synchronisation (T3, D-025) et
//! celles des portails parent et élève (`/portail/…`, D-037).
//! Avec une commande : outil de l'opérateur de la plateforme (T15) :
//!   serveur-cloud declarer-ecole "<nom>"          → clé de liaison, montrée une fois
//!   serveur-cloud remplacer-cle <liaison>         → nouvelle clé, l'ancienne révoquée
//!   serveur-cloud revoquer-liaison <liaison>
//!   serveur-cloud deposer-fichier <chemin>        → fichier apporté d'une école (clé USB)
//!   serveur-cloud exporter-fichier <école> <chemin> → fichier à rapporter à l'école
//! Une route ou une commande ne contient jamais de règle ni de SQL.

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
    let adresse = std::env::var("ADRESSE_ECOUTE").unwrap_or_else(|_| "127.0.0.1:8090".to_owned());

    let pool = base::ouvrir(&url, Serveur::Cloud)
        .await
        .map_err(|e| format!("Base de données : {}", e.message_utilisateur()))?;
    tracing::info!("base à jour");
    // Le cloud écrit les référentiels : il les remet à la version de l'exécutable.
    let mut cx = pool
        .acquire()
        .await
        .map_err(|e| format!("Base de données : {e}"))?;
    referentiels::charger_embarques(&mut cx)
        .await
        .map_err(|e| format!("Référentiels : {}", e.message_utilisateur()))?;
    drop(cx);

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if !arguments.is_empty() {
        return commande(&pool, &arguments).await;
    }

    let routes = Router::new()
        .route("/sante", get(|| async { "ok" }))
        .merge(synchro::portail::routeur_portail(
            pool.clone(),
            synchro::portail::expediteur_simule(),
        ))
        .merge(synchro::http::routeur_cloud(pool));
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

fn identifiant(texte: &str) -> Result<uuid::Uuid, String> {
    texte
        .parse()
        .map_err(|_| format!("Identifiant invalide : {texte}"))
}

fn message(e: coeur::Erreur) -> String {
    e.message_utilisateur()
}

async fn commande(pool: &sqlx::PgPool, arguments: &[String]) -> Result<(), String> {
    use synchro::{fichier, liaison};
    let a: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["declarer-ecole", nom] => {
            let l = liaison::declarer_ecole(pool, nom).await.map_err(message)?;
            println!(
                "Liaison : {}\nClé (à remettre à l'école, montrée une seule fois) : {}",
                l.liaison, l.cle
            );
        }
        ["remplacer-cle", id] => {
            let l = liaison::remplacer_cle(pool, identifiant(id)?)
                .await
                .map_err(message)?;
            println!(
                "Liaison : {}\nNouvelle clé (montrée une seule fois) : {}",
                l.liaison, l.cle
            );
        }
        ["revoquer-liaison", id] => {
            liaison::revoquer_liaison(pool, identifiant(id)?)
                .await
                .map_err(message)?;
            println!("Clé révoquée.");
        }
        ["deposer-fichier", chemin] => {
            let texte = std::fs::read_to_string(chemin).map_err(|e| format!("{chemin} : {e}"))?;
            let f = fichier::Fichier::depuis_json(&texte).map_err(message)?;
            let d = fichier::deposer_fichier(pool, &f).await.map_err(message)?;
            println!(
                "Déposé : {} créées, {} remplacées, {} ignorées, {} refus ; le cloud en est au numéro {}.",
                d.rapport.creees,
                d.rapport.remplacees,
                d.rapport.ignorees,
                d.rapport.refus.len(),
                d.dernier_recu
            );
        }
        ["exporter-fichier", ecole, chemin] => {
            let f = fichier::exporter_vers_l_ecole(
                pool,
                domaine::id::EcoleId(identifiant(ecole)?),
                500,
            )
            .await
            .map_err(message)?;
            std::fs::write(chemin, f.en_json().map_err(message)?)
                .map_err(|e| format!("{chemin} : {e}"))?;
            println!("Fichier écrit : {chemin}");
        }
        _ => {
            return Err(
                "Commande inconnue. Voir l'en-tête de serveur-cloud/src/main.rs.".to_owned(),
            );
        }
    }
    Ok(())
}
