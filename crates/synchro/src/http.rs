//! Les routes de synchronisation du cloud (D-025, point 2) : une frontière mince. Toute
//! règle est dans `liaison`, `emission`, `reception`, `fichier` et `restauration`.
//!
//! Qui appelle : un serveur d'école, reconnu par son jeton (`Authorization: Bearer …`).
//! Seul `POST /sync/fichier` s'en passe : le fichier porte sa propre signature.

use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use coeur::{Erreur, Famille};
use domaine::id::EcoleId;
use sqlx::PgPool;
use uuid::Uuid;

use crate::fichier::{self, Fichier};
use crate::liaison::{self, Jeton, Liaison};
use crate::restauration::{self, Curseur, PageRestauration};
use crate::{Depot, Paquet, Partenaire, Sens, appliquer, dernier_recu, preparer_paquet};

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
        "CLE_INCONNUE" | "CLE_REVOQUEE" | "JETON_INVALIDE" => return StatusCode::UNAUTHORIZED,
        "AUTRE_ECOLE" | "FICHIER_INCONNU" | "FICHIER_ALTERE" => return StatusCode::FORBIDDEN,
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

type Resultat<T> = Result<Json<T>, ErreurHttp>;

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
        // Un lot de 2 000 lignes entières dépasse le plafond par défaut d'Axum (2 Mio).
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(pool)
}

async fn jeton(State(pool): State<PgPool>, Json(d): Json<DemandeJeton>) -> Resultat<Jeton> {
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
    Json(paquet): Json<Paquet>,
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
    liaison_de(&pool, &en_tetes).await?;
    Ok(Json(
        preparer_paquet(
            &pool,
            Uuid::nil(),
            Sens::Descendant,
            f.depuis.max(0),
            borner(f.limite),
        )
        .await?,
    ))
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

async fn depot_fichier(State(pool): State<PgPool>, Json(f): Json<Fichier>) -> Resultat<Depot> {
    Ok(Json(fichier::deposer_fichier(&pool, &f).await?))
}
