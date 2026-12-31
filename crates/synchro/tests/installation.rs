//! La première installation depuis l'application (D-117) : l'école, son directeur et le poste du
//! serveur d'un coup ; depuis le serveur seulement ; et sans impasse si un code est perdu.

#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use std::net::SocketAddr;

use coeur::base::Serveur;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;

use commun::{MOT_DE_PASSE, compter, installer, migrer};

fn heure() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .expect("heure")
}

struct Essai {
    adresse: String,
    client: reqwest::Client,
}

impl Essai {
    /// Le serveur comme `serveur-ecole` le lance ; `d_ailleurs` : comme si l'appel venait du Wi-Fi.
    async fn demarrer(pool: &PgPool, d_ailleurs: bool) -> Self {
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
        let mut routes = synchro::http::routeur_ecole(pool.clone())
            .merge(synchro::bureau::routeur_bureau(pool.clone()));
        if d_ailleurs {
            routes = routes.layer(axum::middleware::from_fn(
                |mut r: axum::extract::Request, suite: axum::middleware::Next| async move {
                    let a: SocketAddr = "192.168.1.23:50000".parse().expect("adresse");
                    r.extensions_mut().insert(axum::extract::ConnectInfo(a));
                    suite.run(r).await
                },
            ));
        }
        let service = routes.into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(ecoute, service).await.expect("serveur") });
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        Essai {
            adresse,
            client: reqwest::Client::new(),
        }
    }

    async fn appel(&self, chemin: &str, corps: Value) -> (u16, Value) {
        let r = self
            .client
            .post(format!("{}{chemin}", self.adresse))
            .header("X-Heure-Appareil", heure())
            .json(&corps)
            .send()
            .await
            .expect("envoi");
        (r.status().as_u16(), r.json().await.expect("json"))
    }

    async fn installation(&self) -> Value {
        let (s, e) = self.appel("/bureau/installation", json!({})).await;
        assert_eq!(s, 200, "{e}");
        e
    }

    async fn entrer(&self, cle: &str, identifiant: &str, mot_de_passe: &str) -> (u16, Value) {
        let corps = json!({"cle": cle, "identifiant": identifiant, "mot_de_passe": mot_de_passe});
        self.appel("/appareil/session", corps).await
    }
}

fn demande() -> Value {
    json!({
        "nom_ecole": " Groupe scolaire Kaloum ", "statut_juridique": "prive",
        "type_enseignement": "general", "cycles": ["PRIMAIRE", "COLLEGE"],
        "directeur_nom": "Bah", "directeur_prenom": "Mamadou",
        "directeur_identifiant": "622 00 01 11", "directeur_mot_de_passe": MOT_DE_PASSE,
    })
}

/// Le chemin de tous les jours : l'écran, l'école, le poste, la connexion.
#[sqlx::test(migrations = false)]
async fn l_ecole_se_cree_depuis_l_application(pool: PgPool) {
    migrer(&pool, Serveur::Ecole).await;
    coeur::referentiels::charger_si_vide(&mut *pool.acquire().await.expect("connexion"))
        .await
        .expect("référentiels");
    let b = Essai::demarrer(&pool, false).await;

    let e = b.installation().await;
    assert_eq!(e["etat"], "a_creer");
    assert_eq!(e["statuts"][1]["libelle"], "Privée");
    let cycles: Vec<&str> = e["cycles"]
        .as_array()
        .expect("cycles")
        .iter()
        .map(|c| c["libelle"].as_str().expect("libellé"))
        .collect();
    assert_eq!(cycles.len(), 4, "{cycles:?}");
    assert!(
        e["cycles"][1]["detail"]
            .as_str()
            .is_some_and(|d| d.contains(" à "))
    );

    // Ce qui manque se dit, et rien n'est écrit.
    for (champ, valeur, code) in [
        ("nom_ecole", json!("  "), "CHAMP_OBLIGATOIRE"),
        ("cycles", json!([]), "CYCLE_MANQUANT"),
        ("cycles", json!(["LUNE"]), "CYCLE_INCONNU"),
        (
            "directeur_identifiant",
            json!("62200011"),
            "FORMAT_INVALIDE",
        ),
        (
            "directeur_mot_de_passe",
            json!("court"),
            "MOT_DE_PASSE_TROP_COURT",
        ),
    ] {
        let mut d = demande();
        d[champ] = valeur;
        let (s, r) = b.appel("/bureau/installation/creer", d).await;
        assert_eq!(s, 422, "{champ} : {r}");
        assert_eq!(r["code"], code, "{champ} : {r}");
    }
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole").await, 0);
    assert_eq!(compter(&pool, "SELECT count(*) FROM utilisateur").await, 0);

    let (s, r) = b.appel("/bureau/installation/creer", demande()).await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(r["phrase"], "« Groupe scolaire Kaloum » est créée.");
    assert!(r["remise"].is_null());
    assert!(!r.to_string().contains("ecole_id"), "{r}");
    let cle = r["cle"].as_str().expect("clé");
    let (s, session) = b.entrer(cle, "622000111", MOT_DE_PASSE).await;
    assert_eq!(s, 200, "{session}");
    let poste: (String, String, String) =
        sqlx::query_as("SELECT code, nom, type FROM appareil WHERE type <> 'serveur_ecole'")
            .fetch_one(&pool)
            .await
            .expect("poste");
    assert_eq!(
        poste,
        ("P01".into(), "Poste du serveur".into(), "poste".into())
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole_cycle").await, 2);

    // Une école par serveur, et plus rien à créer.
    let e = b.installation().await;
    assert_eq!(e["etat"], "installe");
    assert_eq!(e["ecole"], "Groupe scolaire Kaloum");
    assert!(e["directeur"].is_null());
    let (s, r) = b.appel("/bureau/installation/creer", demande()).await;
    assert_eq!((s, r["code"].as_str()), (422, Some("DEJA_INSTALLE")));
    assert_eq!(compter(&pool, "SELECT count(*) FROM appareil").await, 2);
}

/// Un technicien installe : le directeur reçoit un code. Perdu avant d'avoir servi, on en refait un ;
/// une fois le mot de passe choisi, plus personne ne peut.
#[sqlx::test(migrations = false)]
async fn le_code_du_directeur(pool: PgPool) {
    migrer(&pool, Serveur::Ecole).await;
    let b = Essai::demarrer(&pool, false).await;
    let mut d = demande();
    d["directeur_mot_de_passe"] = Value::Null;
    let (s, r) = b.appel("/bureau/installation/creer", d).await;
    assert_eq!(s, 200, "{r}");
    let premier = r["remise"]["code"].as_str().expect("code").to_owned();
    assert_eq!(r["remise"]["identifiant"], "622 00 01 11");
    assert_eq!(r["remise"]["nom_affiche"], "BAH Mamadou");

    let e = b.installation().await;
    assert_eq!(e["etat"], "directeur_attendu");
    assert_eq!(e["directeur"]["identifiant"], "622 00 01 11");

    let (s, r) = b
        .appel("/bureau/installation/nouveau_code", json!({}))
        .await;
    assert_eq!(s, 200, "{r}");
    let second = r["code"].as_str().expect("code").to_owned();
    assert_ne!(premier, second);
    let activer = |code: String| json!({"identifiant": "622000111", "code": code, "mot_de_passe": MOT_DE_PASSE});
    let (s, _) = b.appel("/bureau/compte/activer", activer(premier)).await;
    assert_eq!(s, 422, "l'ancien code ne vaut plus");
    let (s, r) = b.appel("/bureau/compte/activer", activer(second)).await;
    assert_eq!(s, 200, "{r}");

    let (s, r) = b
        .appel("/bureau/installation/nouveau_code", json!({}))
        .await;
    assert_eq!((s, r["code"].as_str()), (422, Some("CODE_DEJA_SERVI")));
    assert_eq!(b.installation().await["etat"], "installe");
}

/// L'application réinstallée sur le serveur se relie avec le mot de passe d'une personne qui gère les
/// appareils ; les anciens postes marchent toujours.
#[sqlx::test(migrations = false)]
async fn relier_l_ordinateur_du_serveur(pool: PgPool) {
    let ctx = installer(&pool).await;
    commun::membre(&pool, &ctx, "622000555", "enseignant").await;
    let b = Essai::demarrer(&pool, false).await;
    let relier = async |identifiant: &str, mot_de_passe: &str| {
        let corps = json!({"identifiant": identifiant, "mot_de_passe": mot_de_passe});
        b.appel("/bureau/installation/relier", corps).await
    };
    let (s, un) = relier("622000111", MOT_DE_PASSE).await;
    assert_eq!(s, 200, "{un}");
    let (s, deux) = relier("622 00 01 11", MOT_DE_PASSE).await;
    assert_eq!(s, 200, "{deux}");
    for r in [&un, &deux] {
        let cle = r["cle"].as_str().expect("clé");
        assert_eq!(b.entrer(cle, "622000111", MOT_DE_PASSE).await.0, 200);
    }
    let noms: Vec<(String, String)> =
        sqlx::query_as("SELECT code, nom FROM appareil WHERE type = 'poste' ORDER BY code")
            .fetch_all(&pool)
            .await
            .expect("postes");
    assert_eq!(
        noms,
        [
            ("P01".to_owned(), "Poste du serveur".to_owned()),
            ("P02".to_owned(), "Poste du serveur 2".to_owned())
        ]
    );

    // Un enseignant ne relie pas de poste ; cinq mots de passe faux ferment la porte.
    let (s, r) = relier("622000555", MOT_DE_PASSE).await;
    assert_eq!((s, r["code"].as_str()), (403, Some("INTERDIT")), "{r}");
    for _ in 0..5 {
        assert_eq!(
            relier("622000111", "pas-le-bon").await.1["code"],
            "IDENTIFIANTS_INCORRECTS"
        );
    }
    let (s, r) = relier("622000111", MOT_DE_PASSE).await;
    assert_eq!((s, r["code"].as_str()), (429, Some("TROP_D_ESSAIS")));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM appareil WHERE type = 'poste'").await,
        2
    );
}

/// Depuis le Wi-Fi de l'école, ou sans l'en-tête que seule l'application envoie : rien, avant comme après.
#[sqlx::test(migrations = false)]
async fn seulement_depuis_le_serveur(pool: PgPool) {
    migrer(&pool, Serveur::Ecole).await;
    let loin = Essai::demarrer(&pool, true).await;
    for (chemin, corps) in [
        ("/bureau/installation", json!({})),
        ("/bureau/installation/creer", demande()),
        ("/bureau/installation/nouveau_code", json!({})),
        (
            "/bureau/installation/relier",
            json!({"identifiant": "622000111", "mot_de_passe": MOT_DE_PASSE}),
        ),
    ] {
        let (s, r) = loin.appel(chemin, corps).await;
        assert_eq!(
            (s, r["code"].as_str()),
            (422, Some("SUR_LE_SERVEUR_SEULEMENT")),
            "{chemin} : {r}"
        );
    }
    let ici = Essai::demarrer(&pool, false).await;
    let r = ici
        .client
        .post(format!("{}/bureau/installation/creer", ici.adresse))
        .header("Content-Type", "text/plain")
        .body(demande().to_string())
        .send()
        .await
        .expect("envoi");
    assert_eq!(r.status().as_u16(), 422);
    // Un site web dont le nom pointerait vers cet ordinateur.
    let r = ici
        .client
        .post(format!("{}/bureau/installation/creer", ici.adresse))
        .header("X-Heure-Appareil", heure())
        .header("Host", "un-site.example:8080")
        .json(&demande())
        .send()
        .await
        .expect("envoi");
    let r: Value = r.json().await.expect("json");
    assert_eq!(r["code"], "SUR_LE_SERVEUR_SEULEMENT");
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole").await, 0);
}

/// Deux personnes créent l'école au même moment : une école, un poste, une réponse claire.
#[sqlx::test(migrations = false)]
async fn deux_creations_a_la_fois(pool: PgPool) {
    migrer(&pool, Serveur::Ecole).await;
    let b = Essai::demarrer(&pool, false).await;
    let (un, deux) = tokio::join!(
        b.appel("/bureau/installation/creer", demande()),
        b.appel("/bureau/installation/creer", demande())
    );
    let mut statuts = [un.0, deux.0];
    statuts.sort_unstable();
    assert_eq!(statuts, [200, 422], "{un:?} {deux:?}");
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole").await, 1);
    assert_eq!(compter(&pool, "SELECT count(*) FROM appareil").await, 2);
    assert_eq!(compter(&pool, "SELECT count(*) FROM utilisateur").await, 1);
}

/// Le poste ne s'écrit pas : l'école non plus. On recommence, et tout passe.
#[sqlx::test(migrations = false)]
async fn tout_ou_rien(pool: PgPool) {
    migrer(&pool, Serveur::Ecole).await;
    for sql in [
        "CREATE FUNCTION panne() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'panne'; END $$",
        "CREATE TRIGGER panne BEFORE INSERT ON cle_appareil FOR EACH ROW EXECUTE FUNCTION panne()",
    ] {
        sqlx::query(sql).execute(&pool).await.expect("panne");
    }
    let b = Essai::demarrer(&pool, false).await;
    let (s, r) = b.appel("/bureau/installation/creer", demande()).await;
    assert_eq!((s, r["code"].as_str()), (409, Some("INTEGRITE")), "{r}");
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole").await, 0);
    assert_eq!(b.installation().await["etat"], "a_creer");
    sqlx::query("DROP TRIGGER panne ON cle_appareil")
        .execute(&pool)
        .await
        .expect("réparé");
    let (s, r) = b.appel("/bureau/installation/creer", demande()).await;
    assert_eq!(s, 200, "{r}");
}

/// Le directeur retrouve son papier et entre pendant qu'on lui refait un code : son mot de passe gagne.
#[sqlx::test(migrations = false)]
async fn le_mot_de_passe_choisi_gagne(pool: PgPool) {
    migrer(&pool, Serveur::Ecole).await;
    let b = Essai::demarrer(&pool, false).await;
    let mut d = demande();
    d["directeur_mot_de_passe"] = Value::Null;
    let (s, r) = b.appel("/bureau/installation/creer", d).await;
    assert_eq!(s, 200, "{r}");
    let mut tx = pool.begin().await.expect("transaction");
    sqlx::query("UPDATE utilisateur SET mot_de_passe_hash = 'choisi', code_activation_hash = NULL")
        .execute(&mut *tx)
        .await
        .expect("mot de passe");
    let (r, ()) = tokio::join!(
        b.appel("/bureau/installation/nouveau_code", json!({})),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            tx.commit().await.expect("commit");
        }
    );
    assert_eq!((r.0, r.1["code"].as_str()), (422, Some("CODE_DEJA_SERVI")));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM utilisateur WHERE code_activation_hash IS NOT NULL"
        )
        .await,
        0
    );
}
