//! Serveur cloud : global, toutes les écoles.
//!
//! Sans argument : sert la route de santé, les routes de synchronisation (T3, D-025) et
//! celles des portails parent et élève (`/portail/…`, D-037). `PORTAIL_DOSSIER` : le portail
//! web construit (`portail/dist`), servi à la racine de la même adresse (D-114).
//! Avec une commande : outil de l'opérateur de la plateforme (T15) :
//!   serveur-cloud declarer-ecole "<nom>"          → clé de liaison, montrée une fois
//!   serveur-cloud remplacer-cle <liaison>         → nouvelle clé, l'ancienne révoquée
//!   serveur-cloud revoquer-liaison <liaison>
//!   serveur-cloud crediter <école> <sms|whatsapp|email> <unités> [montant GNF] [référence]
//!                                                 → achat (avec montant) ou ajustement
//!   serveur-cloud deposer-fichier <chemin>        → fichier apporté d'une école (clé USB)
//!   serveur-cloud exporter-fichier <école> <chemin> → fichier à rapporter à l'école
//!   serveur-cloud conflits [école]                → conflits de synchronisation en attente
//!   serveur-cloud trancher-conflit <id> <recue|ici> → prendre la copie de l'école, ou garder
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
        .unwrap_or_else(|| "127.0.0.1:8090".to_owned());

    let pool = base::ouvrir(&url, Serveur::Cloud)
        .await
        .map_err(|e| format!("Base de données : {}", e.message_utilisateur()))?;
    tracing::info!("base à jour");
    coeur::exploitation::verifier_droit_replique(&pool)
        .await
        .map_err(|e| e.message_utilisateur())?;
    // Le cloud écrit les référentiels : il les remet à la version de l'exécutable.
    let mut cx = pool
        .acquire()
        .await
        .map_err(|e| format!("Base de données : {e}"))?;
    referentiels::charger_embarques(&mut cx)
        .await
        .map_err(|e| format!("Référentiels : {}", e.message_utilisateur()))?;
    drop(cx);

    if !arguments.is_empty() {
        return commande(&pool, &arguments).await;
    }

    // D-040 : l'expédition dehors tourne chaque minute (fin du silence de nuit, repli,
    // crédit racheté) ; elle ne contient aucune règle ici.
    let expedition = pool.clone();
    tokio::spawn(async move {
        let fournisseur = synchro::portail::fournisseur_simule();
        let mut minute = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            minute.tick().await;
            let maintenant = sqlx::types::time::OffsetDateTime::now_utc();
            match coeur::messages::envois::expedier(&expedition, &fournisseur, maintenant).await {
                Ok(r) if r.envoyes + r.echecs + r.sans_credit > 0 => {
                    tracing::info!(?r, "expédition des messages");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(erreur = %e, "expédition des messages"),
            }
            // D-046 : le contrôle des dossiers reçus et les accusés pour l'origine.
            match coeur::scolarite::transferts::controler_transferts(&expedition).await {
                Ok(r) if r.controles > 0 => tracing::info!(?r, "contrôle des transferts"),
                Ok(_) => {}
                Err(e) => tracing::warn!(erreur = %e, "contrôle des transferts"),
            }
        }
    });
    // D-053 : le ménage de ce qui a expiré, chaque heure.
    let menage = pool.clone();
    tokio::spawn(async move {
        let mut heure = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            heure.tick().await;
            let maintenant = sqlx::types::time::OffsetDateTime::now_utc();
            match coeur::exploitation::menage(&menage, Serveur::Cloud, maintenant).await {
                Ok(m) if m.total() > 0 => tracing::info!(?m, "ménage"),
                Ok(_) => {}
                Err(e) => tracing::warn!(erreur = %e, "ménage"),
            }
        }
    });
    // D-114 : sans fournisseur de SMS, le portail envoie les familles vers le secrétariat.
    let codes = synchro::portail::expediteur_du_journal();
    if codes.is_none() {
        tracing::warn!("aucun fournisseur de SMS : le portail n'envoie pas de codes");
    }
    let routes = Router::new()
        .route("/sante", get(|| async { "ok" }))
        .merge(synchro::portail::routeur_portail(pool.clone(), codes))
        .merge(synchro::http::routeur_cloud(pool));
    let routes = match config.valeur("PORTAIL_DOSSIER") {
        Some(dossier) => {
            let site = synchro::site::routeur_site(std::path::Path::new(&dossier))?;
            tracing::info!(%dossier, "portail web servi");
            routes.merge(site)
        }
        None => {
            tracing::warn!("PORTAIL_DOSSIER absent : le portail web n'est pas servi");
            routes
        }
    };
    // Route inconnue, méthode non permise : refus en français, comme les autres.
    let routes = synchro::extraction::completer(routes);
    let ecoute = tokio::net::TcpListener::bind(&adresse)
        .await
        .map_err(|e| format!("Impossible d'écouter sur {adresse} : {e}"))?;
    tracing::info!(%adresse, "serveur démarré");
    // D-118 : l'adresse de l'appelant, pour limiter les demandes d'un même réseau.
    let service = routes.into_make_service_with_connect_info::<std::net::SocketAddr>();
    axum::serve(ecoute, service)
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
        ["crediter", ecole, canal, unites, reste @ ..] => {
            use domaine::enums::{CanalExterne, TypeMouvement};
            let canal: CanalExterne = canal
                .parse()
                .map_err(|_| format!("Canal inconnu : {canal}"))?;
            let unites: i32 = unites
                .parse()
                .map_err(|_| format!("Nombre d'unités invalide : {unites}"))?;
            let montant = match reste.first() {
                Some(m) => Some(
                    m.parse::<i64>()
                        .map_err(|_| format!("Montant invalide : {m}"))?,
                ),
                None => None,
            };
            let genre = if unites > 0 && montant.is_some() {
                TypeMouvement::Achat
            } else {
                TypeMouvement::Ajustement
            };
            coeur::messages::envois::crediter(
                pool,
                domaine::id::EcoleId(identifiant(ecole)?),
                canal,
                genre,
                unites,
                montant,
                reste.get(1).copied(),
            )
            .await
            .map_err(message)?;
            println!("Crédit noté : {unites} {canal} ({genre}).");
        }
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
        ["conflits", reste @ ..] => {
            let ecole = reste.first().map(|e| identifiant(e)).transpose()?;
            let liste = synchro::conflits::conflits_en_attente(pool, ecole)
                .await
                .map_err(message)?;
            for c in &liste {
                println!(
                    "{} · {} {} · {} · {}",
                    c.id,
                    c.table,
                    c.ligne,
                    c.motif,
                    c.message.as_deref().unwrap_or("")
                );
                for d in &c.differences {
                    println!("    {} : ici {} / reçue {}", d.colonne, d.ici, d.recue);
                }
            }
            println!("{} conflit(s) en attente.", liste.len());
        }
        ["trancher-conflit", id, choix] => {
            let choix = match *choix {
                "recue" => synchro::conflits::ChoixSync::PrendreRecue,
                "ici" => synchro::conflits::ChoixSync::GarderIci,
                _ => return Err("Choix : recue ou ici.".to_owned()),
            };
            synchro::conflits::trancher(pool, identifiant(id)?, choix, None)
                .await
                .map_err(message)?;
            println!("Conflit tranché.");
        }
        _ => {
            return Err(
                "Commande inconnue. Voir l'en-tête de serveur-cloud/src/main.rs.".to_owned(),
            );
        }
    }
    Ok(())
}
