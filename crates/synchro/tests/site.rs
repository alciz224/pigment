//! Le portail web servi par le cloud (D-114) : ses fichiers et rien d'autre, avec les en-têtes
//! qui tiennent la promesse (rien chez un tiers, rien gardé d'une page, rien dans un cadre).

use std::path::PathBuf;

use synchro::site::routeur_site;

struct Dossier(PathBuf);

impl Dossier {
    fn neuf() -> Dossier {
        let d = std::env::temp_dir().join(format!("pigment-site-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(d.join("dist/assets")).expect("dossier");
        Dossier(d)
    }
    fn poser(&self, nom: &str, contenu: &str) -> &Self {
        std::fs::write(self.0.join(nom), contenu).expect("fichier");
        self
    }
    fn dist(&self) -> PathBuf {
        self.0.join("dist")
    }
}

impl Drop for Dossier {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn servir(routes: axum::Router) -> String {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::extraction::completer(routes);
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    adresse
}

#[tokio::test]
async fn les_fichiers_du_portail_et_rien_d_autre() {
    let d = Dossier::neuf();
    d.poser("secret.html", "hors du portail")
        .poser("dist/index.html", "<!doctype html>accueil")
        .poser("dist/index.html.gz", "serré")
        .poser("dist/assets/index-abc.js", "let a=1")
        .poser("dist/notes.sql", "SELECT 1");
    #[cfg(unix)]
    std::os::unix::fs::symlink(d.0.join("secret.html"), d.dist().join("lien.html")).expect("lien");
    let adresse = servir(routeur_site(&d.dist()).expect("site")).await;
    let http = reqwest::Client::new();
    let lire = |chemin: &str, serre: bool| {
        let mut r = http.get(format!("{adresse}{chemin}"));
        if serre {
            r = r.header("accept-encoding", "br, gzip");
        }
        async move { r.send().await.expect("réponse") }
    };

    let r = lire("/", false).await;
    let e = |r: &reqwest::Response, nom: &str| {
        r.headers()
            .get(nom)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned()
    };
    assert_eq!(r.status(), 200);
    assert_eq!(e(&r, "content-type"), "text/html; charset=utf-8");
    assert_eq!(e(&r, "cache-control"), "no-store");
    assert_eq!(e(&r, "x-frame-options"), "DENY");
    assert_eq!(e(&r, "x-content-type-options"), "nosniff");
    assert_eq!(e(&r, "referrer-policy"), "no-referrer");
    assert!(e(&r, "x-robots-tag").contains("noindex"));
    let politique = e(&r, "content-security-policy");
    for p in [
        "default-src 'none'",
        "script-src 'self'",
        "connect-src 'self'",
        "frame-ancestors 'none'",
    ] {
        assert!(politique.contains(p), "{politique}");
    }
    assert!(
        !politique.contains("unsafe") && !politique.contains("http"),
        "{politique}"
    );
    assert_eq!(e(&r, "content-encoding"), "");
    assert_eq!(r.text().await.expect("texte"), "<!doctype html>accueil");

    let r = lire("/", true).await;
    assert_eq!(e(&r, "content-encoding"), "gzip");
    assert_eq!(e(&r, "content-type"), "text/html; charset=utf-8");
    assert_eq!(r.text().await.expect("texte"), "serré");
    // Sans fichier serré, le fichier ordinaire.
    let r = lire("/assets/index-abc.js", true).await;
    assert_eq!(e(&r, "content-encoding"), "");
    assert!(e(&r, "cache-control").contains("immutable"));
    assert_eq!(r.text().await.expect("texte"), "let a=1");

    // Ni un fichier d'un autre genre, ni un lien, ni le dossier d'au-dessus.
    for chemin in [
        "/notes.sql",
        "/lien.html",
        "/index.html.gz",
        "/assets/",
        "/..%2Fsecret.html",
        "/assets/..%2F..%2F..%2Fsecret.html",
    ] {
        let r = lire(chemin, false).await;
        assert_eq!(r.status(), 404, "{chemin}");
        assert!(
            !r.text().await.expect("texte").contains("hors du portail"),
            "{chemin}"
        );
    }
}

#[test]
fn un_dossier_annonce_et_vide_est_refuse() {
    let d = Dossier::neuf();
    let e = routeur_site(&d.dist()).expect_err("vide");
    assert!(e.contains("index.html"), "{e}");
    let e = routeur_site(&d.0.join("absent")).expect_err("absent");
    assert!(e.contains("Portail web"), "{e}");
}
