//! Le portail web des familles, servi par le cloud lui-même (D-114 ; T21 de la référence) : à la
//! même adresse que les routes `/portail/…`, donc rien à régler et rien à partager entre
//! origines, et rien qui vienne d'un tiers. Aucune règle ici.
//!
//! Les fichiers construits (`portail/dist`) sont lus une fois, au démarrage : seule une adresse
//! connue d'avance répond, on ne se promène donc pas dans les dossiers du serveur.

use std::path::Path;

use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

/// Le navigateur lui-même refuse tout ce qui ne vient pas d'ici : script, image, envoi. Une
/// page d'un autre site ne peut pas non plus montrer le portail dans son cadre.
const POLITIQUE: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
                         img-src 'self' data:; connect-src 'self'; manifest-src 'self'; \
                         base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

struct Fichier {
    adresse: String,
    genre: &'static str,
    octets: Bytes,
    /// Le même, serré d'avance à la construction (`.gz`) : une connexion lente y gagne.
    serre: Option<Bytes>,
}

fn genre(nom: &str) -> Option<&'static str> {
    Some(match nom.rsplit('.').next()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    })
}

fn lire(dossier: &Path, prefixe: &str, vers: &mut Vec<Fichier>) -> Result<(), String> {
    let erreur = |e: std::io::Error| format!("Portail web : {} : {e}", dossier.display());
    for entree in std::fs::read_dir(dossier).map_err(erreur)? {
        let entree = entree.map_err(erreur)?;
        let nom = entree.file_name().to_string_lossy().into_owned();
        let chemin = entree.path();
        // Un lien pourrait mener hors du dossier : on ne le suit pas.
        let quoi = entree.file_type().map_err(erreur)?;
        if quoi.is_dir() {
            lire(&chemin, &format!("{prefixe}/{nom}"), vers)?;
        } else if quoi.is_file()
            && let Some(genre) = genre(&nom)
        {
            let serre = std::fs::read(dossier.join(format!("{nom}.gz"))).ok();
            vers.push(Fichier {
                adresse: format!("{prefixe}/{nom}"),
                genre,
                octets: std::fs::read(&chemin).map_err(erreur)?.into(),
                serre: serre.map(Bytes::from),
            });
        }
    }
    Ok(())
}

fn repondre(f: &Fichier, demande: &HeaderMap) -> Response {
    let serre = f.serre.as_ref().filter(|_| {
        demande
            .get(header::ACCEPT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(',').any(|e| e.trim().starts_with("gzip")))
    });
    let mut r = serre.unwrap_or(&f.octets).clone().into_response();
    let h = r.headers_mut();
    let mut poser = |nom: HeaderName, valeur: &'static str| {
        h.insert(nom, HeaderValue::from_static(valeur));
    };
    poser(header::CONTENT_TYPE, f.genre);
    poser(header::VARY, "accept-encoding");
    // Le nom d'un fichier d'`assets/` change avec son contenu ; la page, elle, se redemande.
    poser(
        header::CACHE_CONTROL,
        if f.adresse.starts_with("/assets/") {
            "public, max-age=31536000, immutable"
        } else if f.genre.starts_with("text/html") {
            "no-store"
        } else {
            "public, max-age=3600"
        },
    );
    poser(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    poser(header::CONTENT_SECURITY_POLICY, POLITIQUE);
    poser(header::X_FRAME_OPTIONS, "DENY");
    poser(header::REFERRER_POLICY, "no-referrer");
    // Le portail d'une famille n'a rien à faire dans un moteur de recherche.
    poser(HeaderName::from_static("x-robots-tag"), "noindex, nofollow");
    if serre.is_some() {
        poser(header::CONTENT_ENCODING, "gzip");
    }
    r
}

/// Les routes du portail construit dans `dossier`. Un dossier annoncé et sans page d'entrée est
/// refusé : le cloud ne démarre pas en laissant croire qu'il sert un portail.
pub fn routeur_site(dossier: &Path) -> Result<Router, String> {
    let mut fichiers = Vec::new();
    lire(dossier, "", &mut fichiers)?;
    if !fichiers.iter().any(|f| f.adresse == "/index.html") {
        return Err(format!(
            "Portail web : pas de page d'entrée (index.html) dans {}.",
            dossier.display()
        ));
    }
    let mut routes = Router::new();
    for f in fichiers {
        let adresse = if f.adresse == "/index.html" {
            "/".to_owned()
        } else {
            f.adresse.clone()
        };
        let f = std::sync::Arc::new(f);
        routes = routes.route(
            &adresse,
            get(move |demande: HeaderMap| {
                let f = f.clone();
                async move { repondre(&f, &demande) }
            }),
        );
    }
    Ok(routes)
}
