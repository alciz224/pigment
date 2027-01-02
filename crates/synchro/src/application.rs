//! L'application des enseignants, donnée par l'école elle-même (D-120 ; T11 de la référence) :
//! une page à ouvrir sur le téléphone, le fichier à installer, et l'annonce d'une version plus
//! récente. Jamais un préalable (T12) : un téléphone en retard fait l'appel et l'envoie.
//!
//! Le fichier est posé par l'installateur dans un dossier à lui, sous un nom qui porte son numéro :
//! `pigment-telephone-<numéro>.apk`. Le plus grand numéro est donné. Le dossier est relu à chaque
//! demande : un fichier remplacé sert aussitôt.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::http::ErreurHttp;

static DOSSIER: OnceLock<PathBuf> = OnceLock::new();

/// Le programme dit où l'installateur a posé l'application.
pub fn noter_dossier(d: PathBuf) {
    let _ = DOSSIER.set(d);
}

/// Le fichier à donner : son numéro grandit à chaque version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    chemin: PathBuf,
    pub numero: u32,
    pub taille: u64,
}

impl Application {
    /// Ce qui distingue ce fichier d'un autre : un téléchargement coupé reprend le même.
    fn sceau(&self) -> String {
        format!("\"{}-{}\"", self.numero, self.taille)
    }

    /// « 38 Mo ».
    fn poids(&self) -> String {
        format!("{} Mo", self.taille.div_ceil(1_000_000))
    }
}

fn numero(nom: &str) -> Option<u32> {
    let n = nom
        .strip_prefix("pigment-telephone-")?
        .strip_suffix(".apk")?;
    if !n.bytes().all(|o| o.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// La plus récente des applications du dossier.
pub fn dans(dossier: &Path) -> Option<Application> {
    std::fs::read_dir(dossier)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let numero = numero(e.file_name().to_str()?)?;
            let m = e.metadata().ok().filter(|m| m.is_file() && m.len() > 0)?;
            Some(Application {
                chemin: e.path(),
                numero,
                taille: m.len(),
            })
        })
        .max_by_key(|a| a.numero)
}

/// Celle que ce serveur donne ; aucune si l'installateur n'en a pas posé.
pub fn ici() -> Option<Application> {
    dans(DOSSIER.get()?)
}

/// Ce que l'école dit à un téléphone qui a une version plus ancienne.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MiseAJour {
    pub numero: u32,
    pub taille: u64,
    pub phrase: String,
}

/// `version` : le numéro que le téléphone donne. Illisible ou absent, rien ne se dit ; plus récent
/// (il vient d'une autre école, D173), il garde le sien.
pub fn mise_a_jour(version: Option<&str>, offerte: Option<&Application>) -> Option<MiseAJour> {
    let a = offerte?;
    (version?.parse::<u32>().ok()? < a.numero).then(|| MiseAJour {
        numero: a.numero,
        taille: a.taille,
        phrase: format!(
            "Une nouvelle version de l'application est prête à l'école ({}). Ce que vous avez saisi reste là.",
            a.poids()
        ),
    })
}

// --- La page ------------------------------------------------------------------------------------

/// Rien ne vient d'ailleurs, aucun script : la page n'est que du texte et un lien.
const POLITIQUE: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; \
                         form-action 'none'; frame-ancestors 'none'";

fn neutre(texte: &str) -> String {
    texte
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn page(ecole: &str, offerte: Option<&Application>) -> String {
    let corps = match offerte {
        Some(a) => format!(
            r#"<ol>
<li><strong>Télécharger l'application.</strong>
<a class="bouton" href="/telephone/pigment.apk">Télécharger ({})</a></li>
<li><strong>Ouvrir le fichier téléchargé.</strong>
<span>Android prévient que l'application ne vient pas de son magasin : accepter.</span></li>
<li><strong>Ouvrir Pigment, puis «&nbsp;Scanner l'image&nbsp;».</strong>
<span>C'est la même image, sur l'ordinateur de l'école.</span></li>
</ol>
<p class="doux">Pour les téléphones Android, version 7 et plus. Pas encore pour iPhone.</p>"#,
            a.poids()
        ),
        None => r#"<p class="rien">L'application n'est pas encore sur le serveur de l'école. Le dire à la personne qui a installé Pigment.</p>"#.to_owned(),
    };
    include_str!("application.html")
        .replace("<!--corps-->", &corps)
        .replace("<!--ecole-->", &neutre(ecole))
}

pub(crate) async fn montrer(State(pool): State<PgPool>) -> Response {
    // Avant la création de l'école, la page marche quand même : sans nom.
    let ecole = crate::appareil::ecole_ici(&pool).await;
    let ecole = ecole.map(|e| e.nom).unwrap_or_default();
    let mut r = page(&ecole, ici().as_ref()).into_response();
    let h = r.headers_mut();
    let mut poser = |nom: HeaderName, valeur: &'static str| {
        h.insert(nom, HeaderValue::from_static(valeur));
    };
    poser(header::CONTENT_TYPE, "text/html; charset=utf-8");
    poser(header::CACHE_CONTROL, "no-store");
    poser(header::CONTENT_SECURITY_POLICY, POLITIQUE);
    poser(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    poser(header::REFERRER_POLICY, "no-referrer");
    r
}

// --- Le fichier ----------------------------------------------------------------------------------

/// « bytes=1000- » : la suite d'un téléchargement coupé. Toute autre demande reçoit le fichier entier.
fn reprise(demande: &HeaderMap, a: &Application) -> u64 {
    let lu = |nom| demande.get(nom).and_then(|v| v.to_str().ok());
    // Le fichier a changé entre-temps : on recommence.
    if lu(header::IF_RANGE).is_some_and(|s| s != a.sceau()) {
        return 0;
    }
    lu(header::RANGE)
        .and_then(|v| v.strip_prefix("bytes="))
        .and_then(|v| v.strip_suffix('-'))
        .and_then(|v| v.parse().ok())
        .filter(|&d| d < a.taille)
        .unwrap_or(0)
}

/// Lu au fur et à mesure : soixante téléphones à la fois ne remplissent pas la mémoire du serveur.
async fn servir(a: &Application, demande: &HeaderMap) -> std::io::Result<Response> {
    let depuis = reprise(demande, a);
    let mut f = tokio::fs::File::open(&a.chemin).await?;
    f.seek(SeekFrom::Start(depuis)).await?;
    let reste = a.taille - depuis;
    let morceaux = futures_util::stream::try_unfold((f, reste), |(mut f, reste)| async move {
        if reste == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        let mut m = vec![0; reste.min(64 * 1024) as usize];
        f.read_exact(&mut m).await?;
        let reste = reste - m.len() as u64;
        Ok(Some((axum::body::Bytes::from(m), (f, reste))))
    });
    let mut r = Response::new(Body::from_stream(morceaux));
    let h = r.headers_mut();
    let mut poser = |nom: HeaderName, valeur: String| {
        if let Ok(v) = HeaderValue::from_str(&valeur) {
            h.insert(nom, v);
        }
    };
    poser(
        header::CONTENT_TYPE,
        "application/vnd.android.package-archive".into(),
    );
    poser(
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"pigment.apk\"".into(),
    );
    poser(header::CONTENT_LENGTH, reste.to_string());
    poser(header::ACCEPT_RANGES, "bytes".into());
    poser(header::ETAG, a.sceau());
    poser(header::CACHE_CONTROL, "no-cache".into());
    poser(header::X_CONTENT_TYPE_OPTIONS, "nosniff".into());
    if depuis > 0 {
        poser(
            header::CONTENT_RANGE,
            format!("bytes {depuis}-{}/{}", a.taille - 1, a.taille),
        );
        *r.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    Ok(r)
}

pub(crate) async fn donner(demande: HeaderMap) -> Result<Response, ErreurHttp> {
    let absente = || coeur::Erreur::Introuvable {
        entite: "application",
    };
    let a = ici().ok_or_else(absente)?;
    servir(&a, &demande).await.map_err(|e| {
        tracing::warn!(erreur = %e, "application des téléphones");
        absente().into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offerte(numero: u32, taille: u64) -> Application {
        Application {
            chemin: PathBuf::new(),
            numero,
            taille,
        }
    }

    #[test]
    fn le_plus_grand_numero_est_donne_et_le_reste_ignore() {
        let d = std::env::temp_dir().join(format!("pigment-application-{}", std::process::id()));
        std::fs::create_dir_all(d.join("pigment-telephone-99.apk")).expect("dossier");
        for (nom, octets) in [
            ("pigment-telephone-9.apk", "vieux"),
            ("pigment-telephone-10.apk", "récent"),
            // À moitié copié, d'essai, renommé, vide : rien de tout cela ne se donne.
            ("pigment-telephone-11.apk.nouveau", "x"),
            ("pigment-telephone-essai-12.apk", "x"),
            ("pigment-telephone-13 (1).apk", "x"),
            ("pigment-telephone-+14.apk", "x"),
            ("pigment-telephone-.apk", "x"),
            ("pigment-telephone-99999999999.apk", "x"),
            ("pigment-telephone-15.apk", ""),
        ] {
            std::fs::write(d.join(nom), octets).expect("fichier");
        }
        let a = dans(&d).expect("une application");
        assert_eq!((a.numero, a.taille), (10, 7));
        std::fs::remove_dir_all(&d).expect("ménage");
        assert_eq!(dans(&d), None);
    }

    #[test]
    fn une_version_plus_recente_se_dit_et_elle_seule() {
        let a = offerte(20, 38_200_000);
        let m = mise_a_jour(Some("19"), Some(&a)).expect("à dire");
        assert_eq!((m.numero, m.taille), (20, 38_200_000));
        assert!(m.phrase.contains("(39 Mo)"), "{}", m.phrase);
        for version in [
            Some("20"),
            Some("21"),
            Some("-1"),
            Some("x"),
            Some(""),
            None,
        ] {
            assert_eq!(mise_a_jour(version, Some(&a)), None, "{version:?}");
        }
        assert_eq!(mise_a_jour(Some("19"), None), None);
    }

    #[test]
    fn un_telechargement_coupe_reprend_le_meme_fichier_seulement() {
        let a = offerte(20, 1000);
        let avec = |range: &str, si: Option<&str>| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, range.parse().expect("range"));
            if let Some(s) = si {
                h.insert(header::IF_RANGE, s.parse().expect("sceau"));
            }
            reprise(&h, &a)
        };
        assert_eq!(avec("bytes=400-", None), 400);
        assert_eq!(avec("bytes=400-", Some("\"20-1000\"")), 400);
        assert_eq!(avec("bytes=400-", Some("\"19-1000\"")), 0);
        for autre in ["bytes=1000-", "bytes=-5", "bytes=1-5", "bytes=0-1,4-", "x"] {
            assert_eq!(avec(autre, None), 0, "{autre}");
        }
        assert_eq!(reprise(&HeaderMap::new(), &a), 0);
    }

    #[test]
    fn la_page_dit_quoi_faire_et_n_execute_rien() {
        let p = page("École <b>& Cie</b>", Some(&offerte(20, 1)));
        assert!(p.contains("École &lt;b&gt;&amp; Cie&lt;/b&gt;"));
        assert!(p.contains(r#"href="/telephone/pigment.apk""#));
        assert!(!p.contains("<script") && !p.contains("<!--"));
        let p = page("", None);
        assert!(p.contains("n'est pas encore sur le serveur") && !p.contains(".apk"));
    }

    #[test]
    fn les_couleurs_sont_celles_du_bureau() {
        let theme = include_str!("../../../bureau/src/theme.css");
        let bloc = |css: &str, debut: &str| {
            let i = css.find(debut).expect("bloc") + debut.len();
            css[i..].split('}').next().unwrap_or("").to_owned()
        };
        let couleur = |bloc: &str, nom: &str| {
            let i = bloc.find(&format!("{nom}:")).expect("couleur");
            bloc[i..].split(';').next().unwrap_or("").to_owned()
        };
        let html = include_str!("application.html");
        for (la, ici) in [
            (bloc(theme, ":root, .papier {"), bloc(html, ":root {")),
            (
                bloc(theme, ":root.sombre {"),
                bloc(html, "dark) {\n  :root {"),
            ),
        ] {
            for nom in [
                "--fond",
                "--surface",
                "--texte",
                "--doux",
                "--trait",
                "--primaire",
            ] {
                assert_eq!(couleur(&ici, nom), couleur(&la, nom), "{nom}");
            }
        }
    }
}
