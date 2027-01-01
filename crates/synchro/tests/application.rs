//! D-120 : l'application des enseignants donnée par le serveur de l'école. Un seul essai par le
//! réseau : le dossier et l'adresse se disent une fois pour tout le programme.

#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use commun::notes;
use sqlx::PgPool;
use synchro::postes::{Genre, inscrire};

#[sqlx::test(migrations = false)]
async fn l_ecole_donne_l_application(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_ecole(pool.clone());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    synchro::postes::noter_ecoute("192.168.1.10:8080".parse().expect("adresse"));
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::new();
    let lire = async |chemin: &str, range: Option<(&str, &str)>| {
        let mut d = client.get(format!("{adresse}{chemin}"));
        if let Some((range, si)) = range {
            d = d.header("Range", range).header("If-Range", si);
        }
        d.send().await.expect("envoi")
    };
    let telephone = async |nom: &str| {
        inscrire(&pool, &m.ctx, Genre::Telephone, nom)
            .await
            .expect("inscrire")
            .remise
            .expect("remise")
    };

    // Sans application posée : la page le dit, l'écran aussi, et l'image reste (téléphones déjà prêts).
    let r = lire("/telephone", None).await;
    assert_eq!(r.status(), 200);
    assert!(
        r.text()
            .await
            .expect("page")
            .contains("n'est pas encore sur le serveur")
    );
    let r = lire("/telephone/pigment.apk", None).await;
    assert_eq!(r.status(), 404);
    let r = telephone("Téléphone de M. Barry").await;
    assert!(r.etapes.is_empty() && r.secours.is_none() && r.dessin.is_some());
    assert!(r.phrase.contains("pas encore sur ce serveur"));

    // Posée : plus grande qu'un morceau lu, pour que la suite compte.
    let d = std::env::temp_dir().join(format!("pigment-donne-{}", std::process::id()));
    std::fs::create_dir_all(&d).expect("dossier");
    let octets: Vec<u8> = (0..300_001u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(d.join("pigment-telephone-7.apk"), &octets).expect("fichier");
    synchro::application::noter_dossier(d.clone());

    let r = lire("/telephone", None).await;
    let politique = r.headers()["content-security-policy"]
        .to_str()
        .expect("texte")
        .to_owned();
    assert!(politique.starts_with("default-src 'none'"));
    let page = r.text().await.expect("page");
    assert!(page.contains("Télécharger (1 Mo)"), "{page}");
    let r = telephone("Téléphone de Mme Sylla").await;
    assert_eq!(r.etapes.len(), 2);
    assert!(r.secours.is_some_and(|s| s.contains("données mobiles")));
    // Un poste n'a pas d'application de téléphone à installer.
    let r = inscrire(&pool, &m.ctx, Genre::Poste, "Caisse")
        .await
        .expect("inscrire")
        .remise
        .expect("remise");
    assert!(r.etapes.is_empty() && r.secours.is_none() && r.dessin.is_none());

    let r = lire("/telephone/pigment.apk", None).await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        r.headers()["content-type"],
        "application/vnd.android.package-archive"
    );
    assert_eq!(r.headers()["content-length"], "300001");
    let sceau = r.headers()["etag"].to_str().expect("sceau").to_owned();
    assert_eq!(sceau, "\"7-300001\"");
    assert!(r.bytes().await.expect("octets") == octets);

    // Coupé au milieu : la suite seulement. Le fichier a changé : tout.
    let r = lire("/telephone/pigment.apk", Some(("bytes=200000-", &sceau))).await;
    assert_eq!(r.status(), 206);
    assert_eq!(r.headers()["content-range"], "bytes 200000-300000/300001");
    assert!(r.bytes().await.expect("octets") == octets[200_000..]);
    std::fs::write(d.join("pigment-telephone-8.apk"), "nouvelle").expect("fichier");
    let r = lire("/telephone/pigment.apk", Some(("bytes=2-", &sceau))).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.text().await.expect("texte"), "nouvelle");

    // L'école le dit au téléphone qui a l'ancienne ; un numéro illisible ne ferme rien (T12).
    for (numero, dit) in [("7", true), ("8", false), ("9", false), ("x%20y", false)] {
        let v: serde_json::Value = lire(&format!("/appareil/ecole?application={numero}"), None)
            .await
            .json()
            .await
            .expect("école");
        assert!(v["nom"].is_string(), "{v}");
        assert_eq!(v["mise_a_jour"]["numero"] == 8, dit, "{numero} : {v}");
    }
    let v: serde_json::Value = lire("/appareil/ecole", None)
        .await
        .json()
        .await
        .expect("école");
    assert!(v.get("mise_a_jour").is_none(), "{v}");
    std::fs::remove_dir_all(&d).expect("ménage");
}
