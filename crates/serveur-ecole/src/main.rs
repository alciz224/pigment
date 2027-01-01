//! Serveur d'école : pilote les opérations d'une seule école, hors ligne.
//!
//! Sans argument : sert la route de santé. Commandes de synchronisation (T3, D-025) :
//!   serveur-ecole synchroniser                    → monter puis descendre, par Internet
//!   serveur-ecole exporter-fichier <chemin>       → fichier pour le cloud (clé USB)
//!   serveur-ecole importer-fichier <chemin>       → fichier rapporté du cloud
//!   serveur-ecole restaurer <adresse> <clé>       → machine neuve : retrouver l'école
//! Mise en route du bureau (D-041) :
//!   serveur-ecole installer <fichier.json>        → première installation (école, directeur)
//!   serveur-ecole inscrire-poste <identifiant> <code> <nom>
//!                                                 → inscrit un poste du bureau ; le mot de
//!                                                   passe est lu sur l'entrée standard
//! Une route ou une commande ne contient jamais de règle ni de SQL.

use axum::{Router, routing::get};
use coeur::base::{self, Serveur};
use coeur::exploitation::Configuration;
use coeur::referentiels;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    // D-053 : `--config <fichier>` (Windows : la tâche planifiée ne charge pas d'environnement).
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let config = match Configuration::depuis_arguments(&mut arguments) {
        Ok(c) => c,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let filtre = config
        .valeur("RUST_LOG")
        .and_then(|f| EnvFilter::try_new(f).ok())
        .unwrap_or_else(|| EnvFilter::new("info"));
    // JOURNAL_FICHIER : le journal du serveur dans un fichier (un service n'a pas d'écran).
    match config.valeur("JOURNAL_FICHIER") {
        Some(chemin) => match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&chemin)
        {
            Ok(f) => tracing_subscriber::fmt()
                .with_env_filter(filtre)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(f))
                .init(),
            Err(e) => {
                eprintln!("Journal {chemin} : {e}");
                std::process::exit(2);
            }
        },
        None => tracing_subscriber::fmt().with_env_filter(filtre).init(),
    }

    if let Err(message) = demarrer(&config, arguments).await {
        tracing::error!("{message}");
        eprintln!("{message}");
        std::process::exit(1);
    }
}

async fn demarrer(config: &Configuration, arguments: Vec<String>) -> Result<(), String> {
    let url = config.valeur("DATABASE_URL").ok_or_else(|| {
        "Variable DATABASE_URL absente : adresse de la base PostgreSQL.".to_owned()
    })?;
    let adresse = config
        .valeur("ADRESSE_ECOUTE")
        .unwrap_or_else(|| "127.0.0.1:8080".to_owned());

    let pool = base::ouvrir(&url, Serveur::Ecole)
        .await
        .map_err(|e| format!("Base de données : {}", e.message_utilisateur()))?;
    tracing::info!("base à jour");
    coeur::exploitation::verifier_droit_replique(&pool)
        .await
        .map_err(|e| e.message_utilisateur())?;
    // Première installation seulement ; ensuite la synchronisation apporte les versions du cloud.
    let mut cx = pool
        .acquire()
        .await
        .map_err(|e| format!("Base de données : {e}"))?;
    // Une restauration part d'une base vierge : pas de référentiels chargés d'avance.
    if arguments.first().map(String::as_str) != Some("restaurer") {
        referentiels::charger_si_vide(&mut cx)
            .await
            .map_err(|e| format!("Référentiels : {}", e.message_utilisateur()))?;
    }
    drop(cx);
    if !arguments.is_empty() {
        return commande(&pool, &arguments).await;
    }

    // Les appareils de l'école : session, tirage selon le rôle, gestes (Y3, D-026) ; les
    // postes du bureau : les services du cœur (D-041).
    // D-053 : le ménage de ce qui a expiré, chaque heure.
    let menage = pool.clone();
    tokio::spawn(async move {
        let mut heure = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            heure.tick().await;
            let maintenant = sqlx::types::time::OffsetDateTime::now_utc();
            match coeur::exploitation::menage(&menage, Serveur::Ecole, maintenant).await {
                Ok(m) if m.total() > 0 => tracing::info!(?m, "ménage"),
                Ok(_) => {}
                Err(e) => tracing::warn!(erreur = %e, "ménage"),
            }
        }
    });
    // D-096 : l'échange avec le cloud, tout seul, dès que l'école est reliée.
    tokio::spawn(synchro::passe::boucle(
        pool.clone(),
        synchro::passe::cadence(config.valeur("SYNCHRO_MINUTES").as_deref()),
        synchro::passe::reprise(),
    ));
    // D-120 : l'application des enseignants, posée par l'installateur. Sans elle, l'école marche.
    if let Some(d) = config.valeur("TELEPHONE_DOSSIER") {
        synchro::application::noter_dossier(d.into());
        match synchro::application::ici() {
            Some(a) => tracing::info!(numero = a.numero, "application des téléphones"),
            None => tracing::warn!("application des téléphones : aucune dans le dossier annoncé"),
        }
    }
    let routes = Router::new()
        .route("/sante", get(|| async { "ok" }))
        .merge(synchro::http::routeur_ecole(pool.clone()))
        .merge(synchro::bureau::routeur_bureau(pool.clone()));
    // Route inconnue, méthode non permise : refus en français, comme les autres.
    let routes = synchro::extraction::completer(routes);
    let ecoute = tokio::net::TcpListener::bind(&adresse)
        .await
        .map_err(|e| format!("Impossible d'écouter sur {adresse} : {e}"))?;
    if let Ok(a) = ecoute.local_addr() {
        synchro::postes::noter_ecoute(a);
    }
    tracing::info!(%adresse, "serveur démarré");
    // L'adresse de qui appelle : la première installation ne se fait que d'ici (D-117).
    let service = routes.into_make_service_with_connect_info::<std::net::SocketAddr>();
    axum::serve(ecoute, service)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| format!("Serveur : {e}"))
}

fn message(e: coeur::Erreur) -> String {
    e.message_utilisateur()
}

async fn commande(pool: &sqlx::PgPool, arguments: &[String]) -> Result<(), String> {
    use synchro::client::ClientCloud;
    use synchro::fichier;
    let a: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["synchroniser"] => {
            use synchro::passe::{Passe, Resultat, passer};
            match passer(pool).await.map_err(message)? {
                Passe::Faite(Resultat::Reussie) => println!("Synchronisation faite."),
                Passe::Faite(Resultat::SansInternet) => {
                    return Err(
                        "Le cloud n'est pas joignable (Internet ?). Rien n'est perdu.".into(),
                    );
                }
                Passe::Faite(Resultat::Refusee(m)) => return Err(m),
                Passe::Faite(Resultat::Panne) => {
                    return Err("L'échange n'a pas abouti : voir le journal.".into());
                }
                Passe::DejaEnCours => println!("Une synchronisation est déjà en cours."),
                Passe::PasDeLiaison => {
                    return Err("Ce serveur n'est pas relié au cloud.".into());
                }
            }
        }
        ["exporter-fichier", chemin] => {
            let f = fichier::exporter_vers_le_cloud(pool, 500)
                .await
                .map_err(message)?;
            std::fs::write(chemin, f.en_json().map_err(message)?)
                .map_err(|e| format!("{chemin} : {e}"))?;
            println!("Fichier écrit : {chemin}");
        }
        ["importer-fichier", chemin] => {
            let texte = std::fs::read_to_string(chemin).map_err(|e| format!("{chemin} : {e}"))?;
            let f = fichier::Fichier::depuis_json(&texte).map_err(message)?;
            let r = fichier::importer_du_cloud(pool, &f)
                .await
                .map_err(message)?;
            println!(
                "Importé : {} créées, {} remplacées, {} refus.",
                r.creees,
                r.remplacees,
                r.refus.len()
            );
        }
        ["restaurer", adresse, cle] => {
            let client = ClientCloud::nouveau(adresse, cle).map_err(message)?;
            let r = client.restaurer(pool, 500).await.map_err(message)?;
            println!(
                "École restaurée : {} lignes en {} pages, {} refus. Les comptes de l'école peuvent se reconnecter.",
                r.lignes,
                r.pages,
                r.refus.len()
            );
        }
        ["installer", chemin] => {
            let texte = std::fs::read_to_string(chemin).map_err(|e| format!("{chemin} : {e}"))?;
            let d: coeur::etablissement::DemandeInstallation =
                serde_json::from_str(&texte).map_err(|e| format!("{chemin} : {e}"))?;
            let i = coeur::etablissement::installer_ecole(pool, &d)
                .await
                .map_err(message)?;
            match i.code_activation {
                Some(code) => println!(
                    "École installée. Code d'activation du directeur : {code} (à remettre en main propre)."
                ),
                None => println!("École installée. Le directeur peut se connecter."),
            }
        }
        ["inscrire-poste", identifiant, code, nom] => {
            let mut mot_de_passe = String::new();
            std::io::stdin()
                .read_line(&mut mot_de_passe)
                .map_err(|e| format!("Mot de passe : {e}"))?;
            let p = synchro::appareil::inscrire_poste(
                pool,
                identifiant,
                mot_de_passe.trim_end_matches(['\r', '\n']),
                code,
                nom,
            )
            .await
            .map_err(message)?;
            println!(
                "Poste {} inscrit. Sa clé (à saisir une fois sur le poste) : {}",
                p.code, p.cle
            );
        }
        _ => {
            return Err(
                "Commande inconnue. Voir l'en-tête de serveur-ecole/src/main.rs.".to_owned(),
            );
        }
    }
    Ok(())
}
