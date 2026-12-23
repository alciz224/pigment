//! Lecture des demandes HTTP, avec des refus en français et un code stable (comme toute
//! erreur du moteur) au lieu des messages anglais d'Axum et de Serde.
//!
//! `Json`, `Path`, `Query` et `Corps` remplacent ceux d'Axum dans les gestionnaires ; les
//! réponses restent `axum::Json`. Codes : `CORPS_INVALIDE` (corps illisible ou incomplet),
//! `CORPS_TROP_GRAND`, `ADRESSE_INVALIDE` (morceau d'adresse), `PARAMETRES_INVALIDES`
//! (après `?`), `ROUTE_INCONNUE`, `METHODE_NON_PERMISE`.

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use coeur::Erreur;
use serde::de::DeserializeOwned;

use crate::http::{CorpsErreur, ErreurHttp};

/// Un message d'erreur de Serde, dit en français. Les noms de
/// champs et les valeurs sont gardés ; la position (ligne, colonne) aussi.
pub fn en_francais(message: &str) -> String {
    let (texte, position) = match message.rfind(" at line ") {
        Some(i) => {
            let reste = &message[i + " at line ".len()..];
            let position = match reste.split_once(" column ") {
                Some((l, c)) => format!(" (ligne {l}, colonne {c})"),
                None => String::new(),
            };
            (&message[..i], position)
        }
        None => (message, String::new()),
    };
    let entre = |t: &str| t.split('`').nth(1).unwrap_or("").to_owned();
    let dit = if let Some(r) = texte.strip_prefix("missing field ") {
        format!("le champ « {} » manque", entre(r))
    } else if let Some(r) = texte.strip_prefix("unknown field ") {
        format!("le champ « {} » est inconnu", entre(r))
    } else if let Some(r) = texte.strip_prefix("duplicate field ") {
        format!("le champ « {} » est donné deux fois", entre(r))
    } else if let Some(r) = texte.strip_prefix("unknown variant ") {
        let possibles: Vec<&str> = r
            .split_once("expected ")
            .map(|(_, p)| p)
            .unwrap_or("")
            .split('`')
            .skip(1)
            .step_by(2)
            .collect();
        if possibles.is_empty() {
            format!("la valeur « {} » n'est pas permise", entre(r))
        } else {
            format!(
                "la valeur « {} » n'est pas permise (possibles : {})",
                entre(r),
                possibles.join(", ")
            )
        }
    } else if let Some(r) = texte.strip_prefix("invalid type: ") {
        let (recu, attendu) = r.split_once(", expected ").unwrap_or((r, ""));
        format!(
            "une valeur n'a pas le bon type ({} reçu, {} attendu)",
            type_en_francais(recu),
            type_en_francais(attendu)
        )
    } else if texte.starts_with("invalid value: ") {
        let attendu = texte
            .split_once(", expected ")
            .map(|(_, a)| a)
            .unwrap_or("");
        format!(
            "une valeur ne convient pas ({} attendu)",
            type_en_francais(attendu)
        )
    } else if texte.starts_with("invalid length") {
        "une liste n'a pas le bon nombre d'éléments".to_owned()
    } else if texte.starts_with("EOF while parsing") {
        "le texte JSON est incomplet".to_owned()
    } else if texte.contains("UUID parsing failed") || texte.contains("invalid character") {
        "un identifiant n'est pas valable".to_owned()
    } else if texte.starts_with("trailing characters") {
        "du texte suit le JSON".to_owned()
    } else if texte.starts_with("expected") || texte.starts_with("key must be") {
        "le texte n'est pas du JSON bien formé".to_owned()
    } else if texte.starts_with("number out of range") {
        "un nombre est trop grand".to_owned()
    } else if texte.starts_with("control character") || texte.starts_with("invalid escape") {
        "un texte contient un caractère non permis".to_owned()
    } else {
        // Un message propre à un type du moteur (déjà en français) passe tel quel.
        texte.to_owned()
    };
    format!("{dit}{position}")
}

fn type_en_francais(t: &str) -> String {
    let t = t.trim();
    if t.starts_with("string") || t == "a string" {
        "texte".to_owned()
    } else if t.starts_with("integer") || entier_rust(t) {
        "nombre entier".to_owned()
    } else if t.starts_with("floating point") || t.starts_with("f64") || t.starts_with("f32") {
        "nombre à virgule".to_owned()
    } else if t.starts_with("boolean") || t == "a boolean" {
        "vrai ou faux".to_owned()
    } else if t == "null" || t == "unit value" {
        "rien (null)".to_owned()
    } else if t.starts_with("sequence") || t.contains("sequence") {
        "liste".to_owned()
    } else if t.starts_with("map") || t.starts_with("struct") {
        "objet".to_owned()
    } else if t.contains("UUID") {
        "identifiant".to_owned()
    } else if t.is_empty() {
        "autre chose".to_owned()
    } else {
        t.trim_start_matches("a ")
            .trim_start_matches("an ")
            .to_owned()
    }
}

/// `i64`, `u32`… : un type entier de Rust.
fn entier_rust(t: &str) -> bool {
    let mut c = t.chars();
    matches!(c.next(), Some('i' | 'u'))
        && !c.as_str().is_empty()
        && c.as_str().parse::<u32>().is_ok()
}

fn refus(code: &'static str, debut: &str, detail: &str) -> ErreurHttp {
    ErreurHttp(Erreur::validation(
        code,
        format!("{debut} : {}.", en_francais(detail)),
    ))
}

/// Le corps brut ; un corps trop grand est refusé en français.
pub struct Corps(pub Bytes);

impl<S: Send + Sync> FromRequest<S> for Corps {
    type Rejection = ErreurHttp;

    async fn from_request(req: Request, etat: &S) -> Result<Self, Self::Rejection> {
        Bytes::from_request(req, etat)
            .await
            .map(Corps)
            .map_err(|_| {
                ErreurHttp(Erreur::validation(
                    "CORPS_TROP_GRAND",
                    "La demande est trop grande ou n'a pas pu être lue.",
                ))
            })
    }
}

/// Un corps JSON. Plus souple que celui d'Axum : l'en-tête `Content-Type` n'est pas exigé.
pub struct Json<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Json<T> {
    type Rejection = ErreurHttp;

    async fn from_request(req: Request, etat: &S) -> Result<Self, Self::Rejection> {
        let Corps(octets) = Corps::from_request(req, etat).await?;
        serde_json::from_slice(&octets).map(Json).map_err(|e| {
            refus(
                "CORPS_INVALIDE",
                "Le corps de la demande ne convient pas",
                &e.to_string(),
            )
        })
    }
}

/// Les morceaux variables de l'adresse (`/demandes/{id}`).
pub struct Path<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Path<T> {
    type Rejection = ErreurHttp;

    async fn from_request_parts(parts: &mut Parts, etat: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Path::<T>::from_request_parts(parts, etat)
            .await
            .map(|axum::extract::Path(v)| Path(v))
            .map_err(|_| {
                ErreurHttp(Erreur::validation(
                    "ADRESSE_INVALIDE",
                    "L'adresse contient un identifiant qui n'est pas valable.",
                ))
            })
    }
}

/// Les paramètres après `?`.
pub struct Query<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for Query<T> {
    type Rejection = ErreurHttp;

    async fn from_request_parts(parts: &mut Parts, etat: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Query::<T>::from_request_parts(parts, etat)
            .await
            .map(|axum::extract::Query(v)| Query(v))
            .map_err(|e| {
                let texte = e.body_text();
                let detail = texte
                    .strip_prefix("Failed to deserialize query string: ")
                    .unwrap_or(&texte);
                refus(
                    "PARAMETRES_INVALIDES",
                    "Les paramètres de l'adresse ne conviennent pas",
                    detail,
                )
            })
    }
}

/// Une route qui n'existe pas, ou une méthode qu'elle ne prend pas : même forme `{code,
/// message}` que les autres refus.
pub fn completer<S: Clone + Send + Sync + 'static>(routes: axum::Router<S>) -> axum::Router<S> {
    routes
        .fallback(|| async {
            refus_simple(
                StatusCode::NOT_FOUND,
                "ROUTE_INCONNUE",
                "Cette adresse n'existe pas.",
            )
        })
        .method_not_allowed_fallback(|| async {
            refus_simple(
                StatusCode::METHOD_NOT_ALLOWED,
                "METHODE_NON_PERMISE",
                "Cette adresse ne prend pas cette méthode (GET, POST, DELETE…).",
            )
        })
}

fn refus_simple(statut: StatusCode, code: &str, message: &str) -> Response {
    (
        statut,
        axum::Json(CorpsErreur {
            code: code.to_owned(),
            message: message.to_owned(),
        }),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::en_francais;

    #[test]
    fn messages_de_serde_en_francais() {
        let cas = [
            (
                "missing field `nom` at line 1 column 25",
                "le champ « nom » manque (ligne 1, colonne 25)",
            ),
            (
                "unknown field `nmo`, expected `nom` or `prenom`",
                "le champ « nmo » est inconnu",
            ),
            (
                "unknown variant `courriel`, expected `sms` or `email` at line 1 column 9",
                "la valeur « courriel » n'est pas permise (possibles : sms, email) (ligne 1, colonne 9)",
            ),
            (
                "invalid type: integer `5`, expected a string at line 1 column 8",
                "une valeur n'a pas le bon type (nombre entier reçu, texte attendu) (ligne 1, colonne 8)",
            ),
            (
                "EOF while parsing an object at line 1 column 10",
                "le texte JSON est incomplet (ligne 1, colonne 10)",
            ),
            (
                "expected value at line 1 column 1",
                "le texte n'est pas du JSON bien formé (ligne 1, colonne 1)",
            ),
            (
                "Une date s'écrit AAAA-MM-JJ.",
                "Une date s'écrit AAAA-MM-JJ.",
            ),
        ];
        for (anglais, francais) in cas {
            assert_eq!(en_francais(anglais), francais, "{anglais}");
        }
    }
}
