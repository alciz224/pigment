//! La première installation depuis l'application (D-117) : créer l'école et relier le poste du
//! serveur, sans fichier à écrire ni clé à recopier.
//!
//! Ces routes n'ont pas de session : personne n'en a encore. Elles ne répondent donc qu'à
//! **l'ordinateur du serveur lui-même** ([`Ici`]) : quelqu'un sur le Wi-Fi de l'école ne peut
//! ni créer l'école à la place du directeur, ni relier son ordinateur. L'en-tête
//! `X-Heure-Appareil`, exigé comme ailleurs, empêche aussi une page web ouverte sur ce poste
//! d'appeler ces routes (un en-tête à soi demande au serveur une permission qu'il ne donne pas) ;
//! et le nom demandé est celui de cet ordinateur : un site qui ferait pointer son propre nom vers
//! lui n'y gagne rien.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::routing::post;
use axum::{Json, Router};
use coeur::Erreur;
use coeur::acces::appareils::DemandeAppareil;
use coeur::acces::droits;
use coeur::contexte::Contexte;
use coeur::etablissement::{DemandeInstallation, installer_ecole_dans, preparer_installation};
use coeur::rejouer;
use coeur::vues::premiere::{self, EcranPremiere, RemiseDirecteur};
use domaine::enums::TypeAppareil;
use sqlx::{PgConnection, PgPool};

use crate::appareil::{depuis_le_serveur, inscrire_appareil_dans};
use crate::bureau::lire_corps;
use crate::extraction::Corps;
use crate::http::{ErreurHttp, heure_appareil};
use crate::postes::prochain_code;

/// Le nom du poste relié sur le serveur **[HYPOTHÈSE]** ; il se change à « Postes et téléphones ».
const POSTE_DU_SERVEUR: &str = "Poste du serveur";

/// La clé du poste, que l'application garde sans la montrer, et ce que l'écran dit.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PosteRelie {
    pub cle: String,
    pub phrase: String,
    /// Le directeur n'était pas là : son code, à lui remettre.
    pub remise: Option<RemiseDirecteur>,
}

/// Crée l'école, son premier directeur et le poste du serveur : tout, ou rien.
pub async fn creer(pool: &PgPool, d: &DemandeInstallation) -> Result<PosteRelie, Erreur> {
    premiere::verifier(d)?;
    let prete = preparer_installation(d)?;
    let mut tx = pool.begin().await?;
    let i = installer_ecole_dans(&mut tx, d, prete).await?;
    let cle = poste_du_serveur(&mut tx, &i.contexte()).await?;
    tx.commit().await?;
    tracing::info!(ecole_id = %i.ecole_id, "école installée depuis l'application");
    Ok(PosteRelie {
        cle,
        phrase: format!("{} est créée.", guillemets(&d.nom_ecole)),
        remise: i.code_activation.map(|code| {
            // L'identifiant tel qu'il est gardé, pas tel qu'il a été tapé.
            premiere::remise(
                d.directeur_nom.trim(),
                d.directeur_prenom.trim(),
                &domaine::connexion::Identifiant::nouveau(&d.directeur_identifiant)
                    .map(|i| i.as_str().to_owned())
                    .unwrap_or_default(),
                &code,
            )
        }),
    })
}

fn guillemets(nom: &str) -> String {
    format!("« {} »", nom.trim())
}

/// L'application réinstallée sur le serveur, ou une école restaurée : une personne qui gère les
/// appareils relie ce poste avec son mot de passe (`appareil.gerer`, garde des essais D-041).
pub async fn relier(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
) -> Result<PosteRelie, Erreur> {
    let ctx = depuis_le_serveur(pool, identifiant, mot_de_passe).await?;
    let cle = rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let cle = poste_du_serveur(&mut tx, &ctx).await?;
        tx.commit().await?;
        Ok(cle)
    })
    .await?;
    Ok(PosteRelie {
        cle,
        phrase: "Ce poste est relié à l'école.".to_owned(),
        remise: None,
    })
}

/// Un poste de plus, au prochain numéro (D148) et au premier nom libre.
async fn poste_du_serveur(tx: &mut PgConnection, ctx: &Contexte) -> Result<String, Erreur> {
    let code = prochain_code(&mut *tx, ctx, 'P').await?;
    let pris: Vec<String> = sqlx::query_scalar!(
        "SELECT lower(nom) AS \"nom!\" FROM appareil WHERE ecole_id = $1 AND actif AND deleted_at IS NULL",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *tx)
    .await?;
    let nom = std::iter::once(POSTE_DU_SERVEUR.to_owned())
        .chain((2..).map(|n| format!("{POSTE_DU_SERVEUR} {n}")))
        .find(|n| !pris.contains(&n.to_lowercase()))
        .unwrap_or_default();
    let a = inscrire_appareil_dans(
        &mut *tx,
        ctx,
        &DemandeAppareil {
            nom,
            code,
            type_appareil: TypeAppareil::Poste,
        },
    )
    .await?;
    Ok(a.cle)
}

// --- Les routes --------------------------------------------------------------------------------

/// La demande vient de l'ordinateur du serveur. Sans l'adresse de l'appelant, on refuse.
struct Ici;

impl<S: Send + Sync> FromRequestParts<S> for Ici {
    type Rejection = ErreurHttp;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ErreurHttp> {
        heure_appareil(&parts.headers)?;
        let adresse = parts.extensions.get::<ConnectInfo<SocketAddr>>();
        match adresse {
            Some(ConnectInfo(a)) if a.ip().to_canonical().is_loopback() && nom_d_ici(parts) => {
                Ok(Ici)
            }
            _ => Err(ErreurHttp(Erreur::metier(
                "SUR_LE_SERVEUR_SEULEMENT",
                "Cela se fait sur l'ordinateur du serveur de l'école.",
            ))),
        }
    }
}

fn nom_d_ici(parts: &Parts) -> bool {
    let hote = parts
        .headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    hote.and_then(|h| h.parse::<axum::http::uri::Authority>().ok())
        .is_some_and(|a| matches!(a.host(), "127.0.0.1" | "localhost" | "[::1]"))
}

type Reponse<T> = Result<Json<T>, ErreurHttp>;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/bureau/installation", post(ecran_route))
        .route("/bureau/installation/creer", post(creer_route))
        .route("/bureau/installation/relier", post(relier_route))
        .route("/bureau/installation/nouveau_code", post(code_route))
}

async fn ecran_route(_: Ici, State(pool): State<PgPool>) -> Reponse<EcranPremiere> {
    Ok(Json(premiere::ecran(&pool).await?))
}

async fn creer_route(
    _: Ici,
    State(pool): State<PgPool>,
    Corps(corps): Corps,
) -> Reponse<PosteRelie> {
    let d: DemandeInstallation = lire_corps(&corps)?;
    Ok(Json(creer(&pool, &d).await?))
}

async fn relier_route(
    _: Ici,
    State(pool): State<PgPool>,
    Corps(corps): Corps,
) -> Reponse<PosteRelie> {
    #[derive(serde::Deserialize)]
    struct Demande {
        identifiant: String,
        mot_de_passe: String,
    }
    let d: Demande = lire_corps(&corps)?;
    Ok(Json(relier(&pool, &d.identifiant, &d.mot_de_passe).await?))
}

async fn code_route(_: Ici, State(pool): State<PgPool>) -> Reponse<RemiseDirecteur> {
    Ok(Json(premiere::nouveau_code(&pool).await?))
}
