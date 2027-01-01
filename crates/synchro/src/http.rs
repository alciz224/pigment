//! Les routes de synchronisation du cloud (D-025, point 2) : une frontière mince. Toute
//! règle est dans `liaison`, `emission`, `reception`, `fichier` et `restauration`.
//!
//! Qui appelle : un serveur d'école, reconnu par son jeton (`Authorization: Bearer …`).
//! Seul `POST /sync/fichier` s'en passe : le fichier porte sa propre signature.
//!
//! [`routeur_ecole`] : les routes des appareils au serveur d'école (Y3, D-026), avec le
//! jeton de session de la personne et l'heure de l'appareil (`X-Heure-Appareil`, RFC 3339).

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::extraction::{Json as Lu, Query};
use coeur::{Erreur, Famille};
use domaine::id::EcoleId;
use sqlx::PgPool;
use uuid::Uuid;

use crate::fichier::{self, Fichier};
use crate::liaison::{self, Jeton, Liaison};
use crate::restauration::{self, Curseur, PageRestauration};
use crate::{
    Depot, Paquet, Partenaire, Sens, appliquer, dernier_recu, preparer_paquet, preparer_paquet_pour,
};
use crate::{appareil, application, geste, tirage};

/// Taille de lot par défaut et plafond.
pub const LIMITE_PAR_DEFAUT: i64 = 500;
pub const LIMITE_MAX: i64 = 2000;

/// Une erreur du cœur, en réponse HTTP : `{code, message}`, sans détail technique.
pub struct ErreurHttp(pub Erreur);

impl From<Erreur> for ErreurHttp {
    fn from(e: Erreur) -> Self {
        ErreurHttp(e)
    }
}

/// Le corps d'une réponse d'erreur.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CorpsErreur {
    pub code: String,
    pub message: String,
}

fn statut(e: &Erreur) -> StatusCode {
    match e.code() {
        "CLE_INCONNUE"
        | "CLE_REVOQUEE"
        | "JETON_INVALIDE"
        | "CLE_APPAREIL_INCONNUE"
        | "SESSION_EXPIREE"
        | "IDENTIFIANTS_INCORRECTS" => return StatusCode::UNAUTHORIZED,
        "TROP_D_ESSAIS" | "TROP_DE_CODES" | "TROP_DE_DEMANDES" => {
            return StatusCode::TOO_MANY_REQUESTS;
        }
        "AUTRE_ECOLE" | "FICHIER_INCONNU" | "FICHIER_ALTERE" | "APPAREIL_NON_AUTORISE" => {
            return StatusCode::FORBIDDEN;
        }
        _ => {}
    }
    match e.famille() {
        Famille::Validation | Famille::Metier => StatusCode::UNPROCESSABLE_ENTITY,
        Famille::Introuvable => StatusCode::NOT_FOUND,
        Famille::Interdit => StatusCode::FORBIDDEN,
        Famille::Conflit | Famille::Integrite => StatusCode::CONFLICT,
        Famille::Technique => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ErreurHttp {
    fn into_response(self) -> Response {
        let corps = CorpsErreur {
            code: self.0.code().to_owned(),
            message: self.0.message_utilisateur(),
        };
        (statut(&self.0), Json(corps)).into_response()
    }
}

pub(crate) type Resultat<T> = Result<Json<T>, ErreurHttp>;

fn borner(limite: Option<i64>) -> i64 {
    limite.unwrap_or(LIMITE_PAR_DEFAUT).clamp(1, LIMITE_MAX)
}

async fn liaison_de(pool: &PgPool, en_tetes: &HeaderMap) -> Result<Liaison, ErreurHttp> {
    let jeton = en_tetes
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| {
            Erreur::metier(
                "JETON_INVALIDE",
                "Présenter un jeton (en-tête Authorization).",
            )
        })?;
    Ok(liaison::reconnaitre_jeton(pool, jeton).await?)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeJeton {
    pub cle: String,
}

/// Où en est le cloud avec l'école de la clé.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Etat {
    pub ecole: Option<Uuid>,
    pub dernier_recu: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Fenetre {
    pub depuis: i64,
    pub limite: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandePage {
    pub table: Option<String>,
    pub apres: Option<Uuid>,
    pub limite: Option<i64>,
}

/// Les routes de synchronisation du cloud.
pub fn routeur_cloud(pool: PgPool) -> Router {
    Router::new()
        .route("/sync/jeton", post(jeton))
        .route("/sync/etat", get(etat))
        .route("/sync/versement", post(versement))
        .route("/sync/modifications", get(modifications))
        .route("/sync/restauration", get(restauration))
        .route("/sync/fichier", post(depot_fichier))
        .route("/sync/dossier_transfert", post(dossier_transfert))
        // Un lot de 2 000 lignes entières dépasse le plafond par défaut d'Axum (2 Mio).
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(pool)
}

async fn jeton(State(pool): State<PgPool>, Lu(d): Lu<DemandeJeton>) -> Resultat<Jeton> {
    Ok(Json(liaison::ouvrir_jeton(&pool, &d.cle).await?))
}

async fn etat(State(pool): State<PgPool>, en_tetes: HeaderMap) -> Resultat<Etat> {
    let l = liaison_de(&pool, &en_tetes).await?;
    let dernier_recu = match l.ecole {
        Some(e) => dernier_recu(&pool, Partenaire::Ecole(e)).await?,
        None => 0,
    };
    Ok(Json(Etat {
        ecole: l.ecole.map(|e| e.0),
        dernier_recu,
    }))
}

async fn versement(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Lu(paquet): Lu<Paquet>,
) -> Resultat<Depot> {
    let l = liaison_de(&pool, &en_tetes).await?;
    let mut tx = pool.begin().await.map_err(Erreur::from)?;
    let ecole = liaison::rattacher(&mut tx, l, paquet.emetteur).await?;
    tx.commit().await.map_err(Erreur::from)?;
    let partenaire = Partenaire::Ecole(ecole);
    let rapport = appliquer(&pool, partenaire, &paquet).await?;
    Ok(Json(Depot {
        rapport,
        dernier_recu: dernier_recu(&pool, partenaire).await?,
    }))
}

async fn modifications(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Query(f): Query<Fenetre>,
) -> Resultat<Paquet> {
    let l = liaison_de(&pool, &en_tetes).await?;
    let (depuis, limite) = (f.depuis.max(0), borner(f.limite));
    Ok(Json(match l.ecole {
        Some(e) => preparer_paquet_pour(&pool, EcoleId(e.0), depuis, limite).await?,
        None => preparer_paquet(&pool, Uuid::nil(), Sens::Descendant, depuis, limite).await?,
    }))
}

async fn restauration(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Query(d): Query<DemandePage>,
) -> Resultat<PageRestauration> {
    let l = liaison_de(&pool, &en_tetes).await?;
    // Une clé qui n'a encore rien déposé ne reçoit rien.
    let Some(ecole) = l.ecole else {
        return Ok(Json(PageRestauration {
            ecole: None,
            lignes: Vec::new(),
            suite: None,
            dernier_recu: 0,
        }));
    };
    let curseur = d.table.map(|table| Curseur {
        table,
        apres: d.apres.unwrap_or(Uuid::nil()),
    });
    Ok(Json(
        restauration::page_restauration(
            &pool,
            EcoleId(ecole.0),
            curseur.as_ref(),
            borner(d.limite),
        )
        .await?,
    ))
}

async fn depot_fichier(State(pool): State<PgPool>, Lu(f): Lu<Fichier>) -> Resultat<Depot> {
    Ok(Json(fichier::deposer_fichier(&pool, &f).await?))
}

// --- Serveur d'école : les appareils (Y3) -------------------------------------------------

/// L'en-tête qui porte l'heure de l'appareil (D174).
pub const HEURE_APPAREIL: &str = "x-heure-appareil";

pub(crate) fn heure_appareil(en_tetes: &HeaderMap) -> Result<time::OffsetDateTime, ErreurHttp> {
    en_tetes
        .get(HEURE_APPAREIL)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            time::OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339).ok()
        })
        .ok_or_else(|| {
            ErreurHttp(Erreur::validation(
                "HEURE_APPAREIL_MANQUANTE",
                "Donner l'heure de l'appareil (en-tête X-Heure-Appareil, RFC 3339).",
            ))
        })
}

pub(crate) fn jeton_de(en_tetes: &HeaderMap) -> Result<&str, ErreurHttp> {
    en_tetes
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| {
            ErreurHttp(Erreur::metier(
                "SESSION_EXPIREE",
                "Se connecter (en-tête Authorization).",
            ))
        })
}

pub(crate) async fn session_de(
    pool: &PgPool,
    en_tetes: &HeaderMap,
) -> Result<(coeur::contexte::Contexte, appareil::Horloge), ErreurHttp> {
    let heure = heure_appareil(en_tetes)?;
    Ok(appareil::reconnaitre_session(pool, jeton_de(en_tetes)?, heure).await?)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeSession {
    pub cle: String,
    pub identifiant: String,
    pub mot_de_passe: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeTirage {
    pub depuis: i64,
    pub perimetre: Option<String>,
    pub limite: Option<i64>,
}

/// La réponse d'un appel d'appareil, avec son horloge.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AvecHorloge<T> {
    #[serde(flatten)]
    pub reponse: T,
    pub horloge: appareil::Horloge,
    /// À montrer tel quel quand l'heure de l'appareil est à régler.
    #[serde(default)]
    pub conseil: Option<String>,
}

impl<T> AvecHorloge<T> {
    fn nouveau(reponse: T, horloge: appareil::Horloge) -> Self {
        AvecHorloge {
            reponse,
            horloge,
            conseil: horloge.conseil(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Accuses {
    pub accuses: Vec<geste::Accuse>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeRelier {
    pub code: String,
}

/// Un code court contre la clé de l'appareil (D-097). Sans session : il n'y en a pas encore.
async fn relier_appareil(
    State(pool): State<PgPool>,
    Lu(d): Lu<DemandeRelier>,
) -> Resultat<appareil::AppareilInscrit> {
    Ok(Json(crate::postes::relier(&pool, &d.code).await?))
}

/// Les routes des appareils au serveur d'école.
pub fn routeur_ecole(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/appareil/session",
            post(ouvrir_session).delete(fermer_session),
        )
        .route("/appareil/relier", post(relier_appareil))
        .route("/appareil/ecole", get(ecole_ici))
        .route("/telephone", get(application::montrer))
        .route("/telephone/pigment.apk", get(application::donner))
        .route("/appareil/carnet", get(carnet))
        .route("/appareil/tirage", get(tirage))
        .route("/appareil/gestes", post(gestes))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(pool)
}

async fn ouvrir_session(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Lu(d): Lu<DemandeSession>,
) -> Resultat<appareil::Session> {
    let heure = heure_appareil(&en_tetes)?;
    Ok(Json(
        appareil::ouvrir_session(&pool, &d.cle, &d.identifiant, &d.mot_de_passe, heure).await?,
    ))
}

async fn fermer_session(State(pool): State<PgPool>, en_tetes: HeaderMap) -> Resultat<()> {
    appareil::fermer_session(&pool, jeton_de(&en_tetes)?).await?;
    Ok(Json(()))
}

async fn tirage(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Query(d): Query<DemandeTirage>,
) -> Resultat<AvecHorloge<tirage::Tirage>> {
    let (ctx, horloge) = session_de(&pool, &en_tetes).await?;
    let reponse = tirage::tirer(
        &pool,
        &ctx,
        d.depuis,
        d.perimetre.as_deref(),
        borner(d.limite),
    )
    .await?;
    Ok(Json(AvecHorloge::nouveau(reponse, horloge)))
}

#[derive(Debug, serde::Deserialize)]
struct DemandeEcole {
    /// Le numéro de l'application qui demande. Du texte : illisible, il ne ferme pas l'école (T12).
    application: Option<String>,
}

#[derive(Debug, serde::Serialize)]
struct EcoleEtApplication {
    #[serde(flatten)]
    ecole: appareil::EcoleIci,
    #[serde(skip_serializing_if = "Option::is_none")]
    mise_a_jour: Option<application::MiseAJour>,
}

/// Dit ici, avant toute session : un téléphone trop ancien pour lire la suite se met à jour (D-120).
async fn ecole_ici(
    State(pool): State<PgPool>,
    Query(d): Query<DemandeEcole>,
) -> Resultat<EcoleEtApplication> {
    Ok(Json(EcoleEtApplication {
        ecole: appareil::ecole_ici(&pool).await?,
        mise_a_jour: application::mise_a_jour(
            d.application.as_deref(),
            application::ici().as_ref(),
        ),
    }))
}

/// Tout ce qu'il faut pour faire l'appel sans réseau (D-119).
async fn carnet(State(pool): State<PgPool>, en_tetes: HeaderMap) -> Result<Response, ErreurHttp> {
    let (ctx, horloge) = session_de(&pool, &en_tetes).await?;
    let le = time::OffsetDateTime::now_utc().date();
    let reponse = coeur::vues::carnet::carnet(&pool, &ctx, le).await?;
    Ok(Json(AvecHorloge::nouveau(reponse, horloge)).into_response())
}

async fn gestes(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Lu(gestes): Lu<Vec<geste::Geste>>,
) -> Resultat<AvecHorloge<Accuses>> {
    let (ctx, horloge) = session_de(&pool, &en_tetes).await?;
    let accuses = geste::recevoir_gestes(&pool, &ctx, horloge, &gestes).await?;
    Ok(Json(AvecHorloge::nouveau(Accuses { accuses }, horloge)))
}

/// Ce qu'une école d'accueil demande au cloud : le dossier d'un exeat par son code (TR2a).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeDossier {
    pub code: String,
    /// Le nom de l'élève, comme sur l'exeat : un code seul se devine.
    pub nom: String,
}

async fn dossier_transfert(
    State(pool): State<PgPool>,
    en_tetes: HeaderMap,
    Lu(d): Lu<DemandeDossier>,
) -> Resultat<coeur::scolarite::transferts::DossierTransfert> {
    let l = liaison_de(&pool, &en_tetes).await?;
    // Une clé qui n'a encore rien déposé n'a pas d'école : elle ne lit aucun dossier.
    let ecole = l.ecole.ok_or_else(|| {
        Erreur::metier(
            "ECOLE_PAS_ENCORE_SYNCHRONISEE",
            "Synchroniser l'école une première fois avant de recevoir un élève par son code.",
        )
    })?;
    Ok(Json(
        coeur::scolarite::transferts::dossier_par_code(&pool, ecole, &d.code, &d.nom).await?,
    ))
}
