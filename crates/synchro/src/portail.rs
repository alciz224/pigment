//! Les routes des portails parent et élève, au cloud (D-037) : une frontière mince, toute
//! règle est dans `coeur::portail`. La personne se reconnaît par son jeton de session
//! (`Authorization: Bearer …`), sauf pour créer son compte, retrouver son mot de passe et
//! se connecter.
//!
//! Les codes à envoyer (SMS, e-mail) passent par un [`Expediteur`] : simulé en attendant
//! l'envoi réel de P5. Une réponse ne contient jamais le code, et une destination n'y
//! paraît que masquée.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use axum::routing::{delete, get, post};
use axum::{Json, Router};

use crate::extraction::{Json as Lu, Path, Query};
use coeur::Erreur;
use coeur::dessin::{Dessin, dessiner};
use coeur::messages::boites::{self, BoiteDeReception};
use coeur::portail::accueil::{self, AccueilPortail};
use coeur::portail::comptes::{self, CanalCode, CodeEmis, CodeLiaison, DemandeInscription};
use coeur::portail::courrier;
use coeur::portail::demandes::{
    self, DemandeEnvoyee, DemandeRetiree, DemandesDuParent, NouvelleDemande,
};
use coeur::portail::dossier::{self, DossierEleve, PagePortail};
use coeur::portail::ecrire::{self, EcranEcrire};
use coeur::portail::lecture::{
    self, AssiduitePortail, BulletinsPortail, FinancesPortail, InscriptionVisible, NotesPortail,
};
use coeur::portail::session::{self, SessionPortail};
use domaine::id::{
    DemandeCodeId, DemandePortailId, DestinataireMessageId, InscriptionId, UtilisateurId,
};
use domaine::portail::Reseau;
use sqlx::PgPool;
use time::format_description::well_known::Iso8601;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::http::{ErreurHttp, Resultat};

/// Qui envoie les codes de vérification. P5 y branchera les vrais fournisseurs.
pub type Expediteur = Arc<dyn Fn(&CodeEmis) + Send + Sync>;

/// En attendant un vrai fournisseur (D-040) : personne n'envoie les codes, et le portail le dit
/// (D-114, point 11). `PORTAIL_CODES_JOURNAL=1` les écrit dans le journal du serveur, pour les
/// essais sur un poste de développement **seulement**.
pub fn expediteur_du_journal() -> Option<Expediteur> {
    if !std::env::var("PORTAIL_CODES_JOURNAL").is_ok_and(|v| v == "1") {
        return None;
    }
    Some(Arc::new(|c: &CodeEmis| {
        tracing::info!(destination = %c.destination, code = %c.code, "code (envoi simulé)");
    }))
}

/// Le fournisseur des messages tant qu'aucun vrai n'est branché (D-040) : il journalise
/// l'envoi, destination masquée, et le dit remis.
pub fn fournisseur_simule() -> coeur::messages::envois::Fournisseur {
    use coeur::messages::envois::{EnvoiPret, Remise};
    Arc::new(|e: EnvoiPret| {
        Box::pin(async move {
            tracing::info!(
                canal = %e.canal,
                destination = %masquer(&e.adresse),
                unites = e.unites,
                "message (envoi simulé)"
            );
            Remise::Remis {
                reference: None,
                unites: None,
            }
        })
    })
}

/// **[AMÉLIORATION]** `+224 6•• •• •• 01`, `a•••@example.org` : on sait où chercher le code
/// sans apprendre le contact d'un autre (mot de passe oublié).
pub fn masquer(destination: &str) -> String {
    if let Some((nom, domaine)) = destination.split_once('@') {
        let premier: String = nom.chars().take(1).collect();
        return format!("{premier}•••@{domaine}");
    }
    let chiffres: Vec<char> = destination.chars().filter(char::is_ascii_digit).collect();
    if chiffres.len() < 5 {
        return "•••".to_owned();
    }
    let fin: String = chiffres[chiffres.len() - 2..].iter().collect();
    format!("+224 {}•• •• •• {fin}", chiffres[3])
}

#[derive(Clone)]
struct Etat {
    pool: PgPool,
    expediteur: Option<Expediteur>,
}

impl Etat {
    /// Sans fournisseur, aucun code ne partirait : on refuse avant d'en créer un, et on dit où aller.
    fn expediteur(&self) -> Result<&Expediteur, ErreurHttp> {
        Ok(self.expediteur.as_ref().ok_or_else(|| {
            Erreur::metier(
                "CODES_NON_ENVOYES",
                "Le portail n'envoie pas encore de codes par SMS. Demander un code au secrétariat de l'école.",
            )
        })?)
    }
}

/// D'où vient la demande (D-118). Le cloud n'est joint que par son relais HTTPS, sur la même
/// machine : lui seul dit la vraie adresse, et c'est la **dernière** de `X-Forwarded-For` (les
/// premières, l'appelant les écrit lui-même). À quelqu'un qui arrive sans le relais, on ne croit que
/// l'adresse de sa connexion. Sans relais bien réglé, tout le monde compte pour un seul réseau : la
/// dépense reste bornée.
struct DOu(Option<Reseau>);

impl<S: Send + Sync> FromRequestParts<S> for DOu {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let Some(ConnectInfo(appelant)) = parts.extensions.get::<ConnectInfo<SocketAddr>>() else {
            return Ok(DOu(None));
        };
        let appelant = appelant.ip().to_canonical();
        let dite = parts
            .headers
            .get_all("x-forwarded-for")
            .iter()
            .next_back()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok());
        Ok(DOu(Some(Reseau::de(match dite {
            Some(a) if appelant.is_loopback() => a,
            _ => appelant,
        }))))
    }
}

/// Les routes des portails. Sans `expediteur`, aucun code ne part (D-114, point 11).
pub fn routeur_portail(pool: PgPool, expediteur: Option<Expediteur>) -> Router {
    Router::new()
        .route("/portail/ouverture", get(ouverture))
        .route("/portail/compte", post(demander_compte))
        .route("/portail/compte/confirmation", post(confirmer_compte))
        .route("/portail/compte/activation", post(activer_compte))
        .route("/portail/mot-de-passe/code", post(code_mot_de_passe))
        .route("/portail/mot-de-passe", post(changer_mot_de_passe))
        .route(
            "/portail/session",
            post(ouvrir_session).delete(fermer_session),
        )
        .route("/portail/code-liaison", get(code_de_liaison))
        .route("/portail/accueil", get(accueil_du_portail))
        .route("/portail/enfants", get(enfants))
        .route("/portail/page/{page}", get(page_du_courrier))
        .route("/portail/ecrire", get(ecrire_a_l_ecole))
        .route(
            "/portail/inscriptions/{id}/dossier",
            get(dossier_d_un_eleve),
        )
        .route(
            "/portail/inscriptions/{id}/page/{page}",
            get(page_du_dossier),
        )
        .route("/portail/inscriptions/{id}/notes", get(notes))
        .route("/portail/inscriptions/{id}/bulletins", get(bulletins))
        .route("/portail/inscriptions/{id}/examens", get(examens))
        .route(
            "/portail/inscriptions/{id}/emploi_du_temps",
            get(emploi_du_temps),
        )
        .route("/portail/inscriptions/{id}/assiduite", get(assiduite))
        .route("/portail/inscriptions/{id}/finances", get(finances))
        .route("/portail/inscriptions/{id}/discipline", get(discipline))
        .route(
            "/portail/inscriptions/{id}/demandes",
            get(demandes_envoyees),
        )
        .route("/portail/demandes", post(envoyer_demande))
        .route("/portail/demandes/{id}", delete(retirer_demande))
        .route("/portail/messages", get(boite))
        .route("/portail/messages/{id}/lu", post(lire_message))
        // T20 : le navigateur d'un poste partagé ne garde aucune réponse sur son disque.
        .layer(axum::middleware::map_response(ne_rien_garder))
        .with_state(Etat { pool, expediteur })
}

async fn ne_rien_garder(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn jeton(en_tetes: &HeaderMap) -> Result<&str, ErreurHttp> {
    Ok(en_tetes
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| {
            Erreur::metier(
                "SESSION_EXPIREE",
                "Se connecter d'abord (en-tête Authorization).",
            )
        })?)
}

async fn qui(e: &Etat, en_tetes: &HeaderMap) -> Result<UtilisateurId, ErreurHttp> {
    Ok(session::reconnaitre(&e.pool, jeton(en_tetes)?).await?)
}

/// La date demandée (`?le=2027-01-10`), ou aujourd'hui.
fn date(le: Option<&str>) -> Result<Date, ErreurHttp> {
    match le {
        None => Ok(OffsetDateTime::now_utc().date()),
        Some(t) => Date::parse(t, &Iso8601::DATE).map_err(|_| {
            ErreurHttp(Erreur::validation(
                "DATE_INVALIDE",
                "Une date s'écrit AAAA-MM-JJ.",
            ))
        }),
    }
}

// --- Compte ---------------------------------------------------------------------------------

/// Ce qu'on dit d'un code envoyé : jamais le code.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CodeEnvoye {
    pub demande: Option<Uuid>,
    pub canal: Option<CanalCode>,
    pub destination: Option<String>,
    /// Ce qu'on dit à la personne (D-114).
    pub phrase: String,
}

/// Ce que ce cloud sait faire, dit avant toute connexion.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Ouverture {
    /// Les codes partent vraiment : on peut créer son compte soi-même.
    pub codes: bool,
}

async fn ouverture(State(e): State<Etat>) -> Json<Ouverture> {
    Json(Ouverture {
        codes: e.expediteur.is_some(),
    })
}

fn envoye(expediteur: &Expediteur, c: &CodeEmis) -> CodeEnvoye {
    expediteur(c);
    let destination = masquer(&c.destination);
    CodeEnvoye {
        demande: Some(c.demande.0),
        canal: Some(c.canal),
        phrase: comptes::phrase_du_code(Some((c.canal, &destination))),
        destination: Some(destination),
    }
}

async fn demander_compte(
    State(e): State<Etat>,
    DOu(reseau): DOu,
    Lu(d): Lu<DemandeInscription>,
) -> Resultat<CodeEnvoye> {
    let expediteur = e.expediteur()?;
    let c = comptes::demander_compte(&e.pool, reseau.as_ref(), &d).await?;
    Ok(Json(envoye(expediteur, &c)))
}

/// **[AMÉLIORATION]** Le compte confirmé, la personne est connectée d'emblée : un seul
/// écran de moins sur un téléphone modeste.
async fn confirmer_compte(
    State(e): State<Etat>,
    DOu(reseau): DOu,
    Lu(d): Lu<DemandeConfirmation>,
) -> Resultat<SessionPortail> {
    comptes::confirmer_compte(&e.pool, DemandeCodeId(d.demande), &d.code).await?;
    Ok(Json(
        session::ouvrir_session(
            &e.pool,
            reseau.as_ref(),
            &d.identifiant,
            &d.mot_de_passe,
            d.garder,
        )
        .await?,
    ))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeConfirmation {
    pub demande: Uuid,
    pub code: String,
    pub identifiant: String,
    pub mot_de_passe: String,
    /// « C'est mon téléphone : rester connecté » (D-114, point 3) ; non par défaut.
    #[serde(default)]
    pub garder: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeActivation {
    pub identifiant: String,
    pub code: String,
    pub mot_de_passe: String,
    /// « C'est mon téléphone : rester connecté » (D-114, point 3) ; non par défaut.
    #[serde(default)]
    pub garder: bool,
}

/// Le compte créé en secours par l'école s'active avec le code remis en main propre.
async fn activer_compte(
    State(e): State<Etat>,
    DOu(reseau): DOu,
    Lu(d): Lu<DemandeActivation>,
) -> Resultat<SessionPortail> {
    Ok(Json(
        session::activer_et_ouvrir(
            &e.pool,
            reseau.as_ref(),
            &d.identifiant,
            &d.code,
            &d.mot_de_passe,
            d.garder,
        )
        .await?,
    ))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeOubli {
    pub identifiant: String,
    #[serde(default)]
    pub canal: Option<CanalCode>,
}

/// La réponse est la même que l'identifiant existe ou non (D79) : rien n'est trahi.
async fn code_mot_de_passe(
    State(e): State<Etat>,
    DOu(reseau): DOu,
    Lu(d): Lu<DemandeOubli>,
) -> Resultat<CodeEnvoye> {
    let expediteur = e.expediteur()?;
    let demande =
        comptes::demander_code_mot_de_passe(&e.pool, reseau.as_ref(), &d.identifiant, d.canal)
            .await?
            .map(|c| {
                expediteur(&c);
                c.demande.0
            })
            .unwrap_or_else(Uuid::now_v7);
    Ok(Json(CodeEnvoye {
        demande: Some(demande),
        canal: None,
        destination: None,
        phrase: comptes::phrase_du_code(None),
    }))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeNouveauMotDePasse {
    pub demande: Uuid,
    pub code: String,
    pub mot_de_passe: String,
}

async fn changer_mot_de_passe(
    State(e): State<Etat>,
    Lu(d): Lu<DemandeNouveauMotDePasse>,
) -> Resultat<()> {
    comptes::changer_mot_de_passe_par_code(
        &e.pool,
        DemandeCodeId(d.demande),
        &d.code,
        &d.mot_de_passe,
    )
    .await?;
    Ok(Json(()))
}

// --- Session ----------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeConnexion {
    pub identifiant: String,
    pub mot_de_passe: String,
    /// « C'est mon téléphone : rester connecté » (D-114, point 3) ; non par défaut.
    #[serde(default)]
    pub garder: bool,
}

async fn ouvrir_session(
    State(e): State<Etat>,
    DOu(reseau): DOu,
    Lu(d): Lu<DemandeConnexion>,
) -> Resultat<SessionPortail> {
    Ok(Json(
        session::ouvrir_session(
            &e.pool,
            reseau.as_ref(),
            &d.identifiant,
            &d.mot_de_passe,
            d.garder,
        )
        .await?,
    ))
}

async fn fermer_session(State(e): State<Etat>, en_tetes: HeaderMap) -> Resultat<()> {
    session::fermer_session(&e.pool, jeton(&en_tetes)?).await?;
    Ok(Json(()))
}

/// Le code à montrer au secrétariat, et son dessin à scanner.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CodeAMontrer {
    #[serde(flatten)]
    pub code: CodeLiaison,
    pub dessin: Option<Dessin>,
}

async fn code_de_liaison(State(e): State<Etat>, en_tetes: HeaderMap) -> Resultat<CodeAMontrer> {
    let u = qui(&e, &en_tetes).await?;
    let code = comptes::code_de_liaison(&e.pool, u).await?;
    Ok(Json(CodeAMontrer {
        dessin: dessiner(&code.qr),
        code,
    }))
}

// --- Lectures ---------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ALaDate {
    pub le: Option<String>,
}

async fn accueil_du_portail(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
) -> Resultat<AccueilPortail> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        accueil::accueil(&e.pool, u, OffsetDateTime::now_utc()).await?,
    ))
}

async fn enfants(State(e): State<Etat>, en_tetes: HeaderMap) -> Resultat<Vec<InscriptionVisible>> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(lecture::enfants(&e.pool, u).await?))
}

async fn dossier_d_un_eleve(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<DossierEleve> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        dossier::dossier(&e.pool, u, InscriptionId(id), OffsetDateTime::now_utc()).await?,
    ))
}

/// Ce que la page montre : le code d'un choix ou d'une porte, rendu tel que reçu.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AuChoix {
    pub choix: Option<String>,
}

async fn page_du_dossier(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path((id, page)): Path<(Uuid, String)>,
    Query(q): Query<AuChoix>,
) -> Resultat<PagePortail> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        dossier::page(
            &e.pool,
            u,
            InscriptionId(id),
            &page,
            q.choix.as_deref(),
            OffsetDateTime::now_utc(),
        )
        .await?,
    ))
}

/// Le courrier de toute la famille (D-116) : messages reçus, demandes envoyées.
async fn page_du_courrier(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(page): Path<String>,
    Query(q): Query<AuChoix>,
) -> Resultat<PagePortail> {
    let u = qui(&e, &en_tetes).await?;
    let maintenant = OffsetDateTime::now_utc();
    Ok(Json(
        courrier::page(&e.pool, u, &page, q.choix.as_deref(), maintenant).await?,
    ))
}

/// Pour qui, quoi, à propos de quoi : rendus tels que la porte les a donnés.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct QuoiEcrire {
    pub inscription: Option<Uuid>,
    pub objet: Option<String>,
    pub cible: Option<String>,
}

async fn ecrire_a_l_ecole(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Query(q): Query<QuoiEcrire>,
) -> Resultat<EcranEcrire> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        ecrire::ecran(
            &e.pool,
            u,
            q.inscription.map(InscriptionId),
            q.objet.as_deref(),
            q.cible.as_deref(),
            OffsetDateTime::now_utc(),
        )
        .await?,
    ))
}

async fn notes(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<NotesPortail> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(lecture::notes(&e.pool, u, InscriptionId(id)).await?))
}

async fn bulletins(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ALaDate>,
) -> Resultat<BulletinsPortail> {
    let u = qui(&e, &en_tetes).await?;
    let le = date(q.le.as_deref())?;
    Ok(Json(
        lecture::bulletins(&e.pool, u, InscriptionId(id), le).await?,
    ))
}

async fn examens(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<lecture::ExamensPortail> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(lecture::examens(&e.pool, u, InscriptionId(id)).await?))
}

async fn emploi_du_temps(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ALaDate>,
) -> Resultat<lecture::SemainePortail> {
    let u = qui(&e, &en_tetes).await?;
    let le = date(q.le.as_deref())?;
    Ok(Json(
        lecture::emploi_du_temps(&e.pool, u, InscriptionId(id), le).await?,
    ))
}

async fn assiduite(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<AssiduitePortail> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        lecture::assiduite(&e.pool, u, InscriptionId(id)).await?,
    ))
}

async fn discipline(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<lecture::DisciplinePortail> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        lecture::discipline(
            &e.pool,
            u,
            InscriptionId(id),
            OffsetDateTime::now_utc().date(),
        )
        .await?,
    ))
}

async fn finances(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ALaDate>,
) -> Resultat<FinancesPortail> {
    let u = qui(&e, &en_tetes).await?;
    let le = date(q.le.as_deref())?;
    Ok(Json(
        lecture::finances(&e.pool, u, InscriptionId(id), le).await?,
    ))
}

// --- Demandes ---------------------------------------------------------------------------------

async fn demandes_envoyees(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<DemandesDuParent> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        demandes::demandes_envoyees(&e.pool, u, InscriptionId(id)).await?,
    ))
}

async fn envoyer_demande(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Lu(d): Lu<NouvelleDemande>,
) -> Resultat<DemandeEnvoyee> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(demandes::envoyer_demande(&e.pool, u, &d).await?))
}

async fn retirer_demande(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<DemandeRetiree> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(
        demandes::retirer_demande(&e.pool, u, DemandePortailId(id)).await?,
    ))
}

// --- Boîte de réception -------------------------------------------------------------------------

async fn boite(State(e): State<Etat>, en_tetes: HeaderMap) -> Resultat<BoiteDeReception> {
    let u = qui(&e, &en_tetes).await?;
    Ok(Json(boites::boite_portail(&e.pool, u).await?))
}

async fn lire_message(
    State(e): State<Etat>,
    en_tetes: HeaderMap,
    Path(id): Path<Uuid>,
) -> Resultat<()> {
    let u = qui(&e, &en_tetes).await?;
    boites::lire_message_portail(&e.pool, u, DestinataireMessageId(id)).await?;
    Ok(Json(()))
}
