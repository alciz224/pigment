//! Les routes du bureau (D-041) : le poste du bureau est un appareil inscrit ; la personne se
//! connecte, puis chaque route appelle un service du cœur, qui garde ses propres règles.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use sqlx::PgPool;
use synchro::appareil::{self, inscrire_poste, ouvrir_session};
use time::OffsetDateTime;

use commun::notes::{self, Monde};
use commun::{MOT_DE_PASSE, compter};

const DIRECTEUR: &str = "622000111";
const PROF: &str = "622000555";

fn heure() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .expect("heure")
}

struct Bureau {
    adresse: String,
    client: reqwest::Client,
}

impl Bureau {
    async fn demarrer(pool: &PgPool) -> Self {
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
        let routes = synchro::http::routeur_ecole(pool.clone())
            .merge(synchro::bureau::routeur_bureau(pool.clone()));
        tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        Bureau {
            adresse,
            client: reqwest::Client::new(),
        }
    }

    async fn session(&self, cle: &str, identifiant: &str) -> String {
        let s: appareil::Session = self
            .client
            .post(format!("{}/appareil/session", self.adresse))
            .header("X-Heure-Appareil", heure())
            .json(&serde_json::json!({
                "cle": cle, "identifiant": identifiant, "mot_de_passe": MOT_DE_PASSE
            }))
            .send()
            .await
            .expect("envoi")
            .json()
            .await
            .expect("session");
        s.jeton
    }

    /// `(statut, corps)` d'un appel ; `jeton` absent = sans session.
    async fn appel(
        &self,
        jeton: Option<&str>,
        chemin: &str,
        corps: serde_json::Value,
    ) -> (u16, serde_json::Value) {
        let mut r = self
            .client
            .post(format!("{}{chemin}", self.adresse))
            .header("X-Heure-Appareil", heure())
            .json(&corps);
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let r = r.send().await.expect("envoi");
        let statut = r.status().as_u16();
        let texte = r.text().await.expect("corps");
        (
            statut,
            serde_json::from_str(&texte).unwrap_or(serde_json::Value::String(texte)),
        )
    }
}

async fn poste(pool: &PgPool, code: &str) -> appareil::AppareilInscrit {
    inscrire_poste(
        pool,
        DIRECTEUR,
        MOT_DE_PASSE,
        code,
        &format!("Poste {code}"),
    )
    .await
    .expect("poste")
}

/// Le directeur inscrit le poste depuis le serveur, s'y connecte et travaille ; l'écriture
/// porte son nom et celui du poste ; chacun reste dans ses permissions.
#[sqlx::test(migrations = false)]
async fn le_bureau_de_bout_en_bout(pool: PgPool) {
    let m: Monde = notes::preparer(&pool).await;
    let p = poste(&pool, "B01").await;
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM appareil WHERE id = '{}' AND type = 'poste'",
                p.appareil.0
            )
        )
        .await,
        1
    );
    let b = Bureau::demarrer(&pool).await;
    let jeton = b.session(&p.cle, DIRECTEUR).await;

    let (s, moi) = b
        .appel(Some(&jeton), "/bureau/moi", serde_json::json!({}))
        .await;
    assert_eq!(s, 200, "{moi}");
    assert_eq!(moi["identifiant"], format!("+224{DIRECTEUR}"));
    assert!(
        moi["permissions"]
            .as_array()
            .expect("permissions")
            .iter()
            .any(|x| x == "appareil.gerer"),
        "{moi}"
    );

    let (s, classes) = b
        .appel(
            Some(&jeton),
            "/bureau/annee/classes",
            serde_json::json!({"annee": m.annee}),
        )
        .await;
    assert_eq!(s, 200, "{classes}");
    assert_eq!(classes.as_array().expect("classes").len(), 2);
    let (s, inscrits) = b
        .appel(
            Some(&jeton),
            "/bureau/scolarite/inscriptions",
            serde_json::json!({"annee": m.annee, "classe": m.cm2a}),
        )
        .await;
    assert_eq!(s, 200, "{inscrits}");
    assert!(!inscrits.as_array().expect("inscriptions").is_empty());

    // Une écriture : faite par le directeur, sur le poste.
    let salle = serde_json::json!({
        "nom": "Salle 1", "capacite": 40, "type_salle": "ordinaire", "partageable": false
    });
    let (s, id) = b
        .appel(
            Some(&jeton),
            "/bureau/etablissement/creer_salle",
            serde_json::json!({"demande": salle}),
        )
        .await;
    assert_eq!(s, 200, "{id}");
    let id = id.as_str().expect("id").to_owned();
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM salle WHERE id = '{id}' AND modifie_par = '{}'
                   AND appareil_id = '{}'",
                m.ctx.utilisateur_id.0, p.appareil.0
            )
        )
        .await,
        1
    );

    // Un champ mal écrit est refusé, rien n'est écrit.
    let (s, e) = b
        .appel(
            Some(&jeton),
            "/bureau/etablissement/creer_salle",
            serde_json::json!({"demande": salle, "demmande": 1}),
        )
        .await;
    assert_eq!(
        (s, e["code"].as_str()),
        (422, Some("CORPS_INVALIDE")),
        "{e}"
    );
    let (s, e) = b
        .appel(
            Some(&jeton),
            "/bureau/etablissement/creer_salle",
            serde_json::json!({"demande": {"nom": "Salle 2", "capacite": 40,
                "type_salle": "ordinaire", "partageable": false, "etage": 2}}),
        )
        .await;
    assert_eq!(
        (s, e["code"].as_str()),
        (422, Some("CORPS_INVALIDE")),
        "{e}"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM salle").await, 1);

    // La règle du service passe telle quelle : version périmée → 409.
    let (s, e) = b
        .appel(
            Some(&jeton),
            "/bureau/etablissement/modifier_salle",
            serde_json::json!({"salle": id, "version": 7, "demande": salle}),
        )
        .await;
    assert_eq!(
        (s, e["code"].as_str()),
        (409, Some("MODIFIEE_ENTRE_TEMPS")),
        "{e}"
    );

    // Le réglage du silence aller-retour (heures au format JSON du cœur).
    let (s, silence) = b
        .appel(
            Some(&jeton),
            "/bureau/messages/silence",
            serde_json::json!({}),
        )
        .await;
    assert_eq!(s, 200, "{silence}");
    let (s, e) = b
        .appel(
            Some(&jeton),
            "/bureau/messages/regler_silence",
            serde_json::json!({"silence": silence}),
        )
        .await;
    assert_eq!(s, 200, "{e}");

    // Le professeur, sur le même poste : lit ce qu'il peut, n'écrit pas une salle.
    let jeton_prof = b.session(&p.cle, PROF).await;
    let (s, e) = b
        .appel(
            Some(&jeton_prof),
            "/bureau/etablissement/creer_salle",
            serde_json::json!({"demande": salle}),
        )
        .await;
    assert_eq!(s, 403, "{e}");
    assert_eq!(compter(&pool, "SELECT count(*) FROM salle").await, 1);

    // Sans session : 401, avant même de lire le corps.
    let (s, _) = b
        .appel(
            None,
            "/bureau/etablissement/creer_salle",
            serde_json::json!({"x": 1}),
        )
        .await;
    assert_eq!(s, 401);

    // Une session fermée ne sert plus.
    let r = b
        .client
        .delete(format!("{}/appareil/session", b.adresse))
        .bearer_auth(&jeton)
        .send()
        .await
        .expect("envoi");
    assert!(r.status().is_success());
    let (s, _) = b
        .appel(Some(&jeton), "/bureau/moi", serde_json::json!({}))
        .await;
    assert_eq!(s, 401);
}

/// Chaque route existe, exige une session, et ne tombe jamais en panne technique sur un
/// corps vide : elle répond, ou dit ce qui manque.
#[sqlx::test(migrations = false)]
async fn chaque_route_repond(pool: PgPool) {
    let _m = notes::preparer(&pool).await;
    let p = poste(&pool, "B01").await;
    let b = Bureau::demarrer(&pool).await;
    let jeton = b.session(&p.cle, DIRECTEUR).await;
    assert!(synchro::bureau::CHEMINS.len() > 150);
    for chemin in synchro::bureau::CHEMINS {
        let (s, e) = b.appel(None, chemin, serde_json::json!({})).await;
        if *chemin == "/bureau/compte/activer" {
            assert_eq!((s, e["code"].as_str()), (422, Some("CORPS_INVALIDE")));
            continue;
        }
        assert_eq!(s, 401, "{chemin} sans session : {e}");
        let (s, e) = b.appel(Some(&jeton), chemin, serde_json::json!({})).await;
        assert!(
            s == 200 || (s == 422 && e["code"] == "CORPS_INVALIDE"),
            "{chemin} : {s} {e}"
        );
    }
}

/// **[AMÉLIORATION]** Cinq mots de passe faux bloquent l'identifiant, même avec le bon ensuite ;
/// une connexion réussie remet à zéro ; les autres comptes ne sont pas touchés.
#[sqlx::test(migrations = false)]
async fn cinq_mots_de_passe_faux_bloquent(pool: PgPool) {
    let _m = notes::preparer(&pool).await;
    let p = poste(&pool, "B01").await;
    let maintenant = OffsetDateTime::now_utc();
    let essai = |id: &'static str, mdp: &'static str| {
        let pool = pool.clone();
        let cle = p.cle.clone();
        async move {
            ouvrir_session(&pool, &cle, id, mdp, maintenant)
                .await
                .map(|_| ())
                .map_err(|e| e.code().to_owned())
        }
    };
    for _ in 0..4 {
        assert_eq!(
            essai(PROF, "faux").await,
            Err("IDENTIFIANTS_INCORRECTS".into())
        );
    }
    assert_eq!(essai(PROF, MOT_DE_PASSE).await, Ok(()), "remis à zéro");
    for _ in 0..5 {
        assert_eq!(
            essai(PROF, "faux").await,
            Err("IDENTIFIANTS_INCORRECTS".into())
        );
    }
    assert_eq!(essai(PROF, MOT_DE_PASSE).await, Err("TROP_D_ESSAIS".into()));
    assert_eq!(
        essai(DIRECTEUR, MOT_DE_PASSE).await,
        Ok(()),
        "un autre compte"
    );
    // Le refus HTTP est 429.
    let b = Bureau::demarrer(&pool).await;
    let r = b
        .client
        .post(format!("{}/appareil/session", b.adresse))
        .header("X-Heure-Appareil", heure())
        .json(&serde_json::json!({"cle": p.cle, "identifiant": PROF, "mot_de_passe": MOT_DE_PASSE}))
        .send()
        .await
        .expect("envoi");
    assert_eq!(r.status(), 429);
}

/// La commande `inscrire-poste` : seul qui gère les appareils, avec son vrai mot de passe.
#[sqlx::test(migrations = false)]
async fn inscrire_un_poste(pool: PgPool) {
    let _m = notes::preparer(&pool).await;
    let r = inscrire_poste(&pool, PROF, MOT_DE_PASSE, "B02", "Poste prof").await;
    assert_eq!(r.expect_err("refus").famille(), coeur::Famille::Interdit);
    let r = inscrire_poste(&pool, DIRECTEUR, "faux", "B02", "Poste").await;
    assert_eq!(r.expect_err("refus").code(), "IDENTIFIANTS_INCORRECTS");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM appareil WHERE code = 'B02'").await,
        0
    );
    poste(&pool, "B02").await;
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM appareil WHERE code = 'B02'").await,
        1
    );
}
