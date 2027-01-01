//! Les routes des portails (D-037) : un parent fait tout son parcours par HTTP, sur un cloud
//! en service sur un port local — compte, connexion, code de liaison, enfants, notes,
//! demandes, mot de passe oublié — et la garde contre l'essai des mots de passe.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use std::sync::{Arc, Mutex};

use coeur::portail::comptes::CodeEmis;
use coeur::portail::rattachement::{DemandeRattachement, FicheCompte, rattacher_compte};
use domaine::id::TuteurId;
use serde_json::{Value, json};
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::liaison;
use uuid::Uuid;

use bases::Cloud;
use commun::compter;
use commun::notes::{self, Monde};

struct Banc {
    m: Monde,
    cloud: Cloud,
    adresse: String,
    codes: Arc<Mutex<Vec<CodeEmis>>>,
    http: reqwest::Client,
}

impl Banc {
    fn url(&self, chemin: &str) -> String {
        format!("{}{chemin}", self.adresse)
    }

    /// Le dernier code « envoyé » par SMS ou e-mail.
    fn dernier_code(&self) -> String {
        self.codes
            .lock()
            .expect("codes")
            .last()
            .expect("un code envoyé")
            .code
            .clone()
    }

    async fn poster(&self, chemin: &str, corps: Value, jeton: Option<&str>) -> (u16, Value) {
        let mut r = self.http.post(self.url(chemin)).json(&corps);
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let r = r.send().await.expect("requête");
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    /// Comme le relais HTTPS du cloud : il ajoute l'adresse de l'appelant à la fin de ce que
    /// celui-ci prétend.
    async fn poster_de(&self, chemin: &str, corps: Value, suite: &str) -> (u16, Value) {
        let r = self
            .http
            .post(self.url(chemin))
            .header("X-Forwarded-For", suite)
            .json(&corps)
            .send()
            .await
            .expect("requête");
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn lire(&self, chemin: &str, jeton: Option<&str>) -> (u16, Value) {
        let mut r = self.http.get(self.url(chemin));
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let r = r.send().await.expect("requête");
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn effacer(&self, chemin: &str, jeton: &str) -> (u16, Value) {
        let r = self
            .http
            .delete(self.url(chemin))
            .bearer_auth(jeton)
            .send()
            .await
            .expect("requête");
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
}

async fn ouvrir(pool: &PgPool) -> Banc {
    // Le fournisseur de chiffrement de rustls, comme le fait `ClientCloud::nouveau`.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let m = notes::preparer(pool).await;
    let cloud = Cloud::ouvrir(pool).await;
    let codes: Arc<Mutex<Vec<CodeEmis>>> = Arc::default();
    let capture = codes.clone();
    let expediteur: synchro::portail::Expediteur = Arc::new(move |c: &CodeEmis| {
        capture.lock().expect("codes").push(c.clone());
    });
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes =
        synchro::extraction::completer(synchro::http::routeur_cloud(cloud.pool.clone()).merge(
            synchro::portail::routeur_portail(cloud.pool.clone(), Some(expediteur)),
        ));
    // Comme `serveur-cloud` : l'adresse de l'appelant arrive avec la demande (D-118).
    let service = routes.into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(ecoute, service).await.expect("serveur") });
    let cle = liaison::declarer_ecole(&cloud.pool, "Groupe scolaire Kaloum")
        .await
        .expect("déclarer");
    liaison::lier_au_cloud(pool, &m.ctx, &adresse, &cle.cle)
        .await
        .expect("lier");
    Banc {
        m,
        cloud,
        adresse,
        codes,
        http: reqwest::Client::new(),
    }
}

async fn sync(pool: &PgPool) {
    let client = ClientCloud::de_la_liaison(pool).await.expect("client");
    let (m, d) = client.synchroniser(pool).await.expect("synchro");
    assert!(m.rapport.refus.is_empty() && d.rapport.refus.is_empty());
}

#[sqlx::test(migrations = false)]
async fn le_parcours_d_un_parent_par_http(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let bah = b.m.eleves[0];

    // Créer son compte : la réponse dit où le code est parti, jamais le code.
    let (s, r) = b
        .poster(
            "/portail/compte",
            json!({"nom": "Bah", "prenom": "Mariama", "identifiant": "622 00 07 01",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(r["destination"], "+224 6•• •• •• 01");
    let code = b.dernier_code();
    assert!(!r.to_string().contains(&code));
    let (s, r) = b
        .poster(
            "/portail/compte/confirmation",
            json!({"demande": r["demande"], "code": "000000", "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    assert_eq!((s, r["code"].as_str()), (422, Some("CODE_INCORRECT")));
    let demande = b.codes.lock().expect("codes")[0].demande.0;
    let (s, session) = b
        .poster(
            "/portail/compte/confirmation",
            json!({"demande": demande, "code": code, "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    assert_eq!(s, 200, "{session}");
    let jeton = session["jeton"].as_str().expect("jeton").to_owned();
    assert_eq!(
        compter(
            &b.cloud.pool,
            &format!("SELECT count(*) FROM session_portail WHERE empreinte = '{jeton}'")
        )
        .await,
        0,
        "le cloud ne garde que l'empreinte du jeton"
    );

    // Sans jeton, ou avec un faux : 401.
    assert_eq!(b.lire("/portail/enfants", None).await.0, 401);
    assert_eq!(b.lire("/portail/enfants", Some("faux")).await.0, 401);
    let (s, vus) = b.lire("/portail/enfants", Some(&jeton)).await;
    assert_eq!((s, vus.as_array().map(Vec::len)), (200, Some(0)));

    // Le code de liaison, montré au bureau ; l'école rattache, la synchronisation confirme.
    let (s, liaison) = b.lire("/portail/code-liaison", Some(&jeton)).await;
    assert_eq!(s, 200);
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("tutelle");
    sync(&pool).await;
    rattacher_compte(
        &pool,
        &b.m.ctx,
        &DemandeRattachement {
            fiche: FicheCompte::Tuteur(TuteurId(t)),
            code: liaison["qr"].as_str().expect("qr").into(),
            identite_verifiee: true,
        },
    )
    .await
    .expect("rattacher");
    let e = notes::evaluation(
        &pool,
        &b.m.ctx,
        b.m.maths,
        "DEVOIR",
        time::macros::date!(2026 - 10 - 15),
    )
    .await;
    notes::noter(&pool, &b.m.ctx, e, &[notes::notee(bah, "15")]).await;
    sync(&pool).await;
    sync(&pool).await;

    let (s, vus) = b.lire("/portail/enfants", Some(&jeton)).await;
    assert_eq!(s, 200);
    assert_eq!(vus[0]["inscription"], json!(bah.0));
    assert!(vus[0]["a_jour_au"].is_string(), "{vus}");
    assert!(vus[0].get("ecole_id").is_none());
    let chemin = format!("/portail/inscriptions/{}", bah.0);
    let (s, n) = b.lire(&format!("{chemin}/notes"), Some(&jeton)).await;
    assert_eq!(s, 200);
    assert_eq!(n["notes"].as_array().map(Vec::len), Some(1));
    let autre = format!("/portail/inscriptions/{}", b.m.eleves[1].0);
    assert_eq!(b.lire(&format!("{autre}/notes"), Some(&jeton)).await.0, 404);
    assert_eq!(
        b.lire(&format!("{chemin}/finances?le=demain"), Some(&jeton))
            .await
            .0,
        422
    );
    for lecture in [
        "bulletins?le=2027-01-10",
        "assiduite",
        "finances",
        "demandes",
    ] {
        let (s, r) = b.lire(&format!("{chemin}/{lecture}"), Some(&jeton)).await;
        assert_eq!(s, 200, "{lecture} : {r}");
    }

    // Le détail écrit par le moteur (D-115) : le dossier, puis chaque page qu'il ouvre.
    let (s, d) = b.lire(&format!("{chemin}/dossier"), Some(&jeton)).await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["nom_affiche"], "Aïssatou BAH");
    let rubriques = d["rubriques"].as_array().expect("rubriques");
    assert!(rubriques.iter().any(|r| r["genre"] == "note"), "{d}");
    for r in rubriques {
        let genre = r["genre"].as_str().expect("genre");
        let (s, p) = b
            .lire(&format!("{chemin}/page/{genre}"), Some(&jeton))
            .await;
        assert_eq!(s, 200, "{genre} : {p}");
        assert_eq!(p["eleve"], "Aïssatou BAH");
        assert!(p.get("ecole_id").is_none());
    }
    let (_, p) = b.lire(&format!("{chemin}/page/note"), Some(&jeton)).await;
    assert_eq!(p["groupes"][0]["lignes"][0]["valeur"], "15");
    for (page, statut, code) in [
        ("secrets", 404, "INTROUVABLE"),
        ("bulletin?choix=%27%3B--", 200, ""),
        ("note?choix=n%20importe", 200, ""),
    ] {
        let (s, r) = b.lire(&format!("{chemin}/page/{page}"), Some(&jeton)).await;
        assert_eq!(s, statut, "{page} : {r}");
        if statut != 200 {
            assert_eq!(r["code"], code);
        }
    }
    // L'enfant d'une autre famille : le même refus qu'un dossier qui n'existe pas (D79).
    for i in [b.m.eleves[1].0, Uuid::now_v7()] {
        for fin in ["dossier", "page/note", "page/frais"] {
            let (s, r) = b
                .lire(&format!("/portail/inscriptions/{i}/{fin}"), Some(&jeton))
                .await;
            assert_eq!((s, r["code"].as_str()), (422, Some("DOSSIER_FERME")));
        }
    }
    assert_eq!(b.lire(&format!("{chemin}/dossier"), None).await.0, 401);

    // Une demande, puis son retrait.
    let (s, d) = b
        .poster(
            "/portail/demandes",
            json!({"inscription": bah.0, "objet": {"type": "message"},
                   "contenu": "Bonjour, pouvez-vous me rappeler ?"}),
            Some(&jeton),
        )
        .await;
    assert_eq!(s, 200, "{d}");
    let id = d["id"].as_str().expect("id").to_owned();
    assert_eq!(
        b.effacer(&format!("/portail/demandes/{id}"), &jeton)
            .await
            .0,
        200
    );
    let (s, r) = b.effacer(&format!("/portail/demandes/{id}"), &jeton).await;
    assert_eq!((s, r["code"].as_str()), (422, Some("DEMANDE_RETIREE")));
    let (_, liste) = b.lire(&format!("{chemin}/demandes"), Some(&jeton)).await;
    assert_eq!(liste["demandes"][0]["etat"], "retiree");

    // Mot de passe oublié : même réponse pour un identifiant inconnu ; le nouveau mot de
    // passe ferme les sessions ouvertes.
    let (s, inconnu) = b
        .poster(
            "/portail/mot-de-passe/code",
            json!({"identifiant": "622999999"}),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let avant = b.codes.lock().expect("codes").len();
    let (s, connu) = b
        .poster(
            "/portail/mot-de-passe/code",
            json!({"identifiant": "622000701"}),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(b.codes.lock().expect("codes").len(), avant + 1);
    let cles = |v: &Value| {
        v.as_object().map(|o| {
            o.iter()
                .filter(|(_, x)| !x.is_null())
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        cles(&inconnu),
        cles(&connu),
        "rien ne trahit l'existence du compte"
    );
    let (s, _) = b
        .poster(
            "/portail/mot-de-passe",
            json!({"demande": connu["demande"], "code": b.dernier_code(),
                   "mot_de_passe": "nouveau-secret"}),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(b.lire("/portail/enfants", Some(&jeton)).await.0, 401);
    let (s, nouvelle) = b
        .poster(
            "/portail/session",
            json!({"identifiant": "622000701", "mot_de_passe": "nouveau-secret"}),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let jeton = nouvelle["jeton"].as_str().expect("jeton").to_owned();
    assert_eq!(b.effacer("/portail/session", &jeton).await.0, 200);
    assert_eq!(b.lire("/portail/enfants", Some(&jeton)).await.0, 401);
    assert_eq!(b.effacer("/portail/session", &jeton).await.0, 401);
    b.cloud.fermer().await;
}

/// 5 mots de passe faux en 15 minutes ferment la porte, même au bon mot de passe ; une
/// connexion réussie remet le compte à zéro ; un identifiant voisin n'est pas touché.
#[sqlx::test(migrations = false)]
async fn la_porte_se_ferme_apres_cinq_essais(pool: PgPool) {
    let b = ouvrir(&pool).await;
    for tel in ["622000801", "622000802"] {
        let (_, r) = b
            .poster(
                "/portail/compte",
                json!({"nom": "Camara", "prenom": "Ibrahima", "identifiant": tel,
                       "mot_de_passe": "motdepasse1"}),
                None,
            )
            .await;
        let (s, _) = b
            .poster(
                "/portail/compte/confirmation",
                json!({"demande": r["demande"], "code": b.dernier_code(), "identifiant": tel,
                       "mot_de_passe": "motdepasse1"}),
                None,
            )
            .await;
        assert_eq!(s, 200);
    }
    let essayer = |id: &'static str, mdp: &'static str| {
        b.poster(
            "/portail/session",
            json!({"identifiant": id, "mot_de_passe": mdp}),
            None,
        )
    };
    // Une réussite d'abord, puis 4 échecs : la porte reste ouverte.
    for _ in 0..4 {
        assert_eq!(essayer("622000801", "mauvais").await.0, 401);
    }
    assert_eq!(
        essayer("+224 622 00 08 01", "motdepasse1").await.0,
        200,
        "écrit autrement"
    );
    for _ in 0..5 {
        let (s, r) = essayer("622000801", "mauvais").await;
        assert_eq!(
            (s, r["code"].as_str()),
            (401, Some("IDENTIFIANTS_INCORRECTS"))
        );
    }
    let (s, r) = essayer("622000801", "motdepasse1").await;
    assert_eq!((s, r["code"].as_str()), (429, Some("TROP_D_ESSAIS")), "{r}");
    assert_eq!(
        essayer("622000802", "motdepasse1").await.0,
        200,
        "le voisin entre"
    );
    // Un identifiant inconnu compte aussi : on n'apprend pas qu'il n'existe pas.
    for _ in 0..5 {
        assert_eq!(essayer("622000899", "x").await.0, 401);
    }
    assert_eq!(essayer("622000899", "x").await.0, 429);
    // La fenêtre passée, la porte se rouvre.
    commun::executer(
        &b.cloud.pool,
        "UPDATE tentative_connexion SET le = le - interval '16 minutes'",
    )
    .await;
    assert_eq!(essayer("622000801", "motdepasse1").await.0, 200);
    b.cloud.fermer().await;
}

/// La boîte de réception d'un parent au cloud : les messages de l'école y arrivent par la
/// synchronisation ; lu au cloud, la lecture descend vers l'école ; annulé à l'école, il
/// quitte la boîte.
#[sqlx::test(migrations = false)]
async fn la_boite_de_reception_du_parent(pool: PgPool) {
    use coeur::messages::ecriture::{
        NouveauMessage, annuler_message, ecrire_message, messages_ecrits,
    };
    use domaine::enums::PublicMessage;

    let b = ouvrir(&pool).await;
    let bah = b.m.eleves[0];
    let (_, r) = b
        .poster(
            "/portail/compte",
            json!({"nom": "Bah", "prenom": "Mariama", "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    let (_, session) = b
        .poster(
            "/portail/compte/confirmation",
            json!({"demande": r["demande"], "code": b.dernier_code(), "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    let jeton = session["jeton"].as_str().expect("jeton").to_owned();
    let (_, liaison) = b.lire("/portail/code-liaison", Some(&jeton)).await;
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("tutelle");
    sync(&pool).await;
    rattacher_compte(
        &pool,
        &b.m.ctx,
        &DemandeRattachement {
            fiche: FicheCompte::Tuteur(TuteurId(t)),
            code: liaison["qr"].as_str().expect("qr").into(),
            identite_verifiee: true,
        },
    )
    .await
    .expect("rattacher");

    let ecrire = |public: PublicMessage, contenu: &'static str| NouveauMessage {
        annee: b.m.annee,
        public,
        inscription: (public == PublicMessage::TuteursEleve).then_some(bah),
        classe: (public == PublicMessage::Classe).then_some(b.m.cm2a),
        niveau: None,
        cycle: None,
        objet: Some("Information".into()),
        contenu: contenu.into(),
        canaux_externes: Vec::new(),
        forme_externe: None,
        contact_principal_seulement: false,
    };
    let individuel = ecrire_message(
        &pool,
        &b.m.ctx,
        &ecrire(
            PublicMessage::TuteursEleve,
            "{prenom_eleve} a oublié son cahier.",
        ),
    )
    .await
    .expect("individuel")
    .id
    .expect("id");
    ecrire_message(
        &pool,
        &b.m.ctx,
        &ecrire(PublicMessage::Classe, "Sortie de la {classe}."),
    )
    .await
    .expect("classe");
    ecrire_message(
        &pool,
        &b.m.ctx,
        &ecrire(PublicMessage::Personnel, "Réunion."),
    )
    .await
    .expect("personnel");
    assert_eq!(b.lire("/portail/messages", None).await.0, 401);
    sync(&pool).await;
    sync(&pool).await;

    let (s, boite) = b.lire("/portail/messages", Some(&jeton)).await;
    assert_eq!(s, 200, "{boite}");
    assert_eq!(boite["non_lus"], 2, "{boite}");
    let messages = boite["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2, "pas le message du personnel");
    let perso = messages
        .iter()
        .find(|m| m["eleve"].is_string())
        .expect("le message individuel");
    assert_eq!(perso["eleve"], "Aïssatou Bah");
    assert_eq!(perso["contenu"], "Aïssatou a oublié son cahier.");
    assert_eq!(perso["ecole"], "Groupe scolaire Kaloum");
    assert!(perso.get("ecole_id").is_none());
    let id = perso["id"].as_str().expect("id").to_owned();
    let (s, _) = b
        .poster(
            &format!("/portail/messages/{id}/lu"),
            json!({}),
            Some(&jeton),
        )
        .await;
    assert_eq!(s, 200);
    let (s, _) = b
        .poster(
            &format!("/portail/messages/{id}/lu"),
            json!({}),
            Some(&jeton),
        )
        .await;
    assert_eq!(s, 200, "deux fois : rien ne change");
    let (s, _) = b
        .poster(
            &format!("/portail/messages/{}/lu", Uuid::now_v7()),
            json!({}),
            Some(&jeton),
        )
        .await;
    assert_eq!(s, 404);
    assert_eq!(
        b.lire("/portail/messages", Some(&jeton)).await.1["non_lus"],
        1
    );

    // La lecture descend vers l'école.
    sync(&pool).await;
    let suivi = messages_ecrits(&pool, &b.m.ctx, b.m.annee)
        .await
        .expect("suivi");
    let lu = suivi.iter().find(|m| m.id == individuel).expect("suivi");
    assert_eq!((lu.destinataires, lu.lus), (1, 1));

    // Annulé à l'école : il quitte la boîte du parent, même lu.
    // Clos à la synchronisation (rien ne partait dehors) : sa version a changé.
    let version: i64 = sqlx::query_scalar("SELECT version FROM message WHERE id = $1")
        .bind(individuel.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_message(&pool, &b.m.ctx, individuel, version)
        .await
        .expect("annuler");
    sync(&pool).await;
    let (_, boite) = b.lire("/portail/messages", Some(&jeton)).await;
    assert_eq!(boite["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(boite["non_lus"], 1);
    b.cloud.fermer().await;
}

/// Méthode, chemin, corps, statut, code, extrait du message.
type Cas = (
    &'static str,
    &'static str,
    Option<&'static str>,
    u16,
    &'static str,
    &'static str,
);

/// Tout refus de lecture d'une demande est en français, avec un code stable (D-053).
#[sqlx::test(migrations = false)]
async fn les_refus_de_lecture_sont_en_francais(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let cas: [Cas; 8] = [
        (
            "POST",
            "/portail/compte",
            Some(r#"{"identifiant":"620123456"}"#),
            422,
            "CORPS_INVALIDE",
            "le champ « nom » manque",
        ),
        (
            "POST",
            "/portail/compte",
            Some(r#"{"nom":"Camara""#),
            422,
            "CORPS_INVALIDE",
            "le texte JSON est incomplet",
        ),
        (
            "POST",
            "/portail/compte",
            Some("bonjour"),
            422,
            "CORPS_INVALIDE",
            "pas du JSON bien formé",
        ),
        (
            "POST",
            "/portail/session",
            Some(r#"{"identifiant":5,"mot_de_passe":"x"}"#),
            422,
            "CORPS_INVALIDE",
            "nombre entier reçu, texte attendu",
        ),
        (
            "GET",
            "/portail/inscriptions/pas-un-uuid/notes",
            None,
            422,
            "ADRESSE_INVALIDE",
            "identifiant qui n'est pas valable",
        ),
        (
            "GET",
            "/sync/modifications?depuis=hier",
            None,
            422,
            "PARAMETRES_INVALIDES",
            "Les paramètres de l'adresse",
        ),
        (
            "GET",
            "/portail/nulle-part",
            None,
            404,
            "ROUTE_INCONNUE",
            "n'existe pas",
        ),
        (
            "GET",
            "/portail/compte",
            None,
            405,
            "METHODE_NON_PERMISE",
            "ne prend pas cette méthode",
        ),
    ];
    for (methode, chemin, corps, statut, code, extrait) in cas {
        let mut r = b
            .http
            .request(methode.parse().expect("méthode"), b.url(chemin));
        if let Some(c) = corps {
            r = r
                .header("content-type", "application/json")
                .body(c.to_owned());
        }
        let r = r.send().await.expect("requête");
        let s = r.status().as_u16();
        let v: Value = r.json().await.expect("réponse JSON");
        assert_eq!(
            (s, v["code"].as_str()),
            (statut, Some(code)),
            "{chemin} : {v}"
        );
        let message = v["message"].as_str().expect("message");
        assert!(message.contains(extrait), "{chemin} : {message}");
        assert!(
            !message.contains("missing") && !message.contains("Failed"),
            "{message}"
        );
    }
    // Sans en-tête Content-Type, le corps se lit quand même (plus souple qu'Axum).
    let r = b
        .http
        .post(b.url("/portail/session"))
        .body(r#"{"identifiant":"620000001","mot_de_passe":"x"}"#)
        .send()
        .await
        .expect("requête");
    let v: Value = r.json().await.expect("réponse");
    assert_eq!(v["code"], "IDENTIFIANTS_INCORRECTS");
    b.cloud.fermer().await;
}

// --- D-114 : le portail web ---------------------------------------------------------------------

/// Un compte ouvert à l'école, son code remis, arrivé au cloud.
async fn compte_remis(b: &Banc, pool: &PgPool) -> (String, String) {
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(b.m.eleves[0].0)
        .fetch_one(pool)
        .await
        .expect("tutelle");
    let c = coeur::portail::rattachement::creer_compte_portail_secours(
        pool,
        &b.m.ctx,
        FicheCompte::Tuteur(TuteurId(t)),
        "Bah",
        "Mariama",
        "kaloum-622000701",
    )
    .await
    .expect("compte");
    sync(pool).await;
    (
        "kaloum-622000701".to_owned(),
        c.code_activation.expect("code"),
    )
}

/// « J'ai un code » : le nom de connexion tapé avec une majuscule et une espace passe quand même,
/// l'accueil répond en phrases, et le navigateur ne garde aucune réponse sur son disque (T20).
#[sqlx::test(migrations = false)]
async fn j_ai_un_code_puis_l_accueil(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let (_, code) = compte_remis(&b, &pool).await;
    let (s, r) = b
        .poster(
            "/portail/compte/activation",
            json!({"identifiant": "Kaloum 622000701 ", "code": code.to_lowercase(),
                   "mot_de_passe": "motdepasse1", "garder": true}),
            None,
        )
        .await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(
        (&r["gardee"], &r["repos_minutes"]),
        (&json!(true), &Value::Null)
    );
    let jeton = r["jeton"].as_str().expect("jeton").to_owned();
    let (s, a) = b.lire("/portail/accueil", Some(&jeton)).await;
    assert_eq!(s, 200, "{a}");
    assert_eq!(a["bonjour"], "Bonjour Mariama");
    assert_eq!(a["phrase"], "Vous suivez 1 enfant.");
    assert_eq!(a["eleves"][0]["classe"], "CM2 A · 2026-2027");
    assert!(
        a["eleves"][0]["fraicheur"]
            .as_str()
            .is_some_and(|f| f.starts_with("À jour : aujourd'hui à ")),
        "{a}"
    );
    // Rien de technique : ni l'école, ni le compte par leur identifiant.
    let texte = a.to_string();
    assert!(!texte.contains(&b.m.ctx.ecole_id.0.to_string()), "{texte}");

    for (chemin, jeton) in [
        ("/portail/accueil", Some(jeton.as_str())),
        ("/portail/enfants", None),
    ] {
        let mut d = b.http.get(b.url(chemin));
        if let Some(j) = jeton {
            d = d.bearer_auth(j);
        }
        let r = d.send().await.expect("requête");
        assert_eq!(
            r.headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store"),
            "{chemin} ({})",
            r.status()
        );
    }
    assert_eq!(b.lire("/portail/accueil", None).await.0, 401);
    // Le même nom, tapé autrement, avec le mot de passe choisi.
    let (s, r) = b
        .poster(
            "/portail/session",
            json!({"identifiant": "KALOUM-622000701", "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    assert_eq!(s, 200, "{r}");
    b.cloud.fermer().await;
}

/// Des codes essayés au hasard ferment la porte comme des mots de passe faux ; changer la casse
/// du nom ne redonne pas d'essais.
#[sqlx::test(migrations = false)]
async fn on_n_essaie_pas_des_codes_au_hasard(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let (nom, code) = compte_remis(&b, &pool).await;
    let essayer = |identifiant: String, code: String| {
        let b = &b;
        async move {
            b.poster(
                "/portail/compte/activation",
                json!({"identifiant": identifiant, "code": code, "mot_de_passe": "motdepasse1"}),
                None,
            )
            .await
        }
    };
    for n in 0..5 {
        let ecrit = if n % 2 == 0 {
            nom.to_uppercase()
        } else {
            nom.clone()
        };
        let (s, r) = essayer(ecrit, format!("AAAAAAA{n}")).await;
        assert_eq!(
            (s, r["code"].as_str()),
            (422, Some("CODE_ACTIVATION_INCORRECT")),
            "{r}"
        );
    }
    let (s, r) = essayer(nom.clone(), code.clone()).await;
    assert_eq!((s, r["code"].as_str()), (429, Some("TROP_D_ESSAIS")), "{r}");
    // La porte se rouvre après un quart d'heure ; le bon code vaut toujours.
    commun::executer(
        &b.cloud.pool,
        "UPDATE tentative_connexion SET le = le - interval '16 minutes'",
    )
    .await;
    let (s, r) = essayer(nom, code).await;
    assert_eq!(s, 200, "{r}");
    b.cloud.fermer().await;
}

/// Sur un poste partagé, une session se ferme après 30 minutes sans rien faire ; chaque lecture
/// repousse la fin. Celle d'un téléphone à soi dure.
#[sqlx::test(migrations = false)]
async fn une_session_de_passage_se_ferme_seule(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let (nom, code) = compte_remis(&b, &pool).await;
    let (_, passage) = b
        .poster(
            "/portail/compte/activation",
            json!({"identifiant": nom, "code": code, "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    assert_eq!(
        (&passage["gardee"], &passage["repos_minutes"]),
        (&json!(false), &json!(30))
    );
    let (_, gardee) = b
        .poster(
            "/portail/session",
            json!({"identifiant": nom, "mot_de_passe": "motdepasse1", "garder": true}),
            None,
        )
        .await;
    let (passage, gardee) = (
        passage["jeton"].as_str().expect("jeton").to_owned(),
        gardee["jeton"].as_str().expect("jeton").to_owned(),
    );
    let vieillir = |minutes: i64| {
        let cloud = b.cloud.pool.clone();
        async move {
            commun::executer(
                &cloud,
                &format!(
                    "UPDATE session_portail SET vue_le = vue_le - interval '{minutes} minutes'"
                ),
            )
            .await;
        }
    };
    for _ in 0..2 {
        vieillir(20).await;
        assert_eq!(b.lire("/portail/accueil", Some(&passage)).await.0, 200);
        assert_eq!(b.lire("/portail/accueil", Some(&gardee)).await.0, 200);
    }
    vieillir(31).await;
    assert_eq!(b.lire("/portail/accueil", Some(&passage)).await.0, 401);
    assert_eq!(b.lire("/portail/accueil", Some(&gardee)).await.0, 200);
    // Jamais plus de 12 heures, même en lisant sans cesse ; 30 jours pour l'autre.
    let durees: Vec<i64> = sqlx::query_scalar(
        "SELECT (extract(epoch FROM expire_le - ouverte_le) / 3600)::int8 FROM session_portail ORDER BY 1",
    )
    .fetch_all(&b.cloud.pool)
    .await
    .expect("durées");
    assert_eq!(durees, [12, 720]);
    b.cloud.fermer().await;
}

/// La phrase d'un code envoyé dit où, sans montrer le numéro ; celle d'un mot de passe oublié est
/// la même que le compte existe ou non. Le code de liaison vient avec son dessin.
#[sqlx::test(migrations = false)]
async fn les_phrases_des_codes(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let creer = |identifiant: &'static str| json!({"nom": "Bah", "prenom": "Mariama", "identifiant": identifiant, "mot_de_passe": "motdepasse1"});
    let (_, r) = b
        .poster("/portail/compte", creer("mariama@example.org"), None)
        .await;
    assert_eq!(
        r["phrase"],
        "Un code à 6 chiffres est parti par e-mail à m•••@example.org. Il marche 30 minutes."
    );
    let (_, r) = b.poster("/portail/compte", creer("622000701"), None).await;
    assert_eq!(
        r["phrase"],
        "Un code à 6 chiffres est parti par SMS au +224 6•• •• •• 01. Il marche 30 minutes."
    );
    let (_, session) = b
        .poster(
            "/portail/compte/confirmation",
            json!({"demande": r["demande"], "code": b.dernier_code(), "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    let oubli = |identifiant: &'static str| json!({ "identifiant": identifiant });
    let (s1, r1) = b
        .poster("/portail/mot-de-passe/code", oubli("622000701"), None)
        .await;
    let (s2, r2) = b
        .poster("/portail/mot-de-passe/code", oubli("622999999"), None)
        .await;
    assert_eq!((s1, &r1["phrase"]), (s2, &r2["phrase"]));
    assert!(
        r1["phrase"]
            .as_str()
            .is_some_and(|p| p.starts_with("Si ce compte a un téléphone"))
    );

    let jeton = session["jeton"].as_str().expect("jeton");
    let (_, c) = b.lire("/portail/code-liaison", Some(jeton)).await;
    assert!(
        c["phrase"]
            .as_str()
            .is_some_and(|p| p.starts_with("Valable jusqu'au ")),
        "{c}"
    );
    assert!(c["dessin"]["cote"].as_u64().is_some_and(|n| n > 20), "{c}");
    assert!(
        c["dessin"]["trace"]
            .as_str()
            .is_some_and(|t| t.starts_with('M')),
        "{c}"
    );
    // Un compte neuf, relié à rien : l'accueil dit quoi faire.
    let (_, a) = b.lire("/portail/accueil", Some(jeton)).await;
    assert_eq!(a["eleves"], json!([]));
    assert_eq!(a["relier"]["titre"], "Relier mon compte à l'école");
    b.cloud.fermer().await;
}

/// D-114, point 11 : tant qu'aucun fournisseur n'est branché, le cloud ne promet pas un code qui
/// ne partirait pas ; rien n'est créé, et le compte de l'école reste la porte.
#[sqlx::test(migrations = false)]
async fn sans_fournisseur_aucun_code_n_est_promis(pool: PgPool) {
    let b = ouvrir(&pool).await;
    assert_eq!(
        b.lire("/portail/ouverture", None).await.1,
        json!({"codes": true})
    );

    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let sans = Banc {
        adresse: format!("http://{}", ecoute.local_addr().expect("adresse")),
        ..b
    };
    let routes = synchro::extraction::completer(synchro::portail::routeur_portail(
        sans.cloud.pool.clone(),
        None,
    ));
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    assert_eq!(
        sans.lire("/portail/ouverture", None).await,
        (200, json!({"codes": false}))
    );
    for (chemin, corps) in [
        (
            "/portail/compte",
            json!({"nom": "Bah", "prenom": "Mariama", "identifiant": "622 00 07 01",
                   "mot_de_passe": "motdepasse1"}),
        ),
        (
            "/portail/mot-de-passe/code",
            json!({"identifiant": "622 00 07 01"}),
        ),
    ] {
        let (s, r) = sans.poster(chemin, corps, None).await;
        assert_eq!(
            (s, r["code"].as_str()),
            (422, Some("CODES_NON_ENVOYES")),
            "{r}"
        );
        assert!(
            r["message"]
                .as_str()
                .is_some_and(|m| m.contains("secrétariat"))
        );
    }
    let demandes = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM code_verification")
        .fetch_one(&sans.cloud.pool)
        .await
        .expect("compter");
    assert_eq!(demandes, 0);
    let (nom, code) = compte_remis(&sans, &pool).await;
    let (s, r) = sans
        .poster(
            "/portail/compte/activation",
            json!({"identifiant": nom, "code": code, "mot_de_passe": "mangue-verte"}),
            None,
        )
        .await;
    assert_eq!(s, 200, "{r}");
    sans.cloud.fermer().await;
}

// --- D-116 : les messages et les demandes -----------------------------------------------------------

/// Écrire à l'école, de bout en bout : le formulaire du moteur renvoyé tel quel arrive à l'école
/// avec la synchronisation, la réponse revient, et le même envoi répété n'arrive qu'une fois.
#[sqlx::test(migrations = false)]
async fn ecrire_a_l_ecole_et_lire_sa_reponse(pool: PgPool) {
    use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
    use coeur::portail::demandes::{Decision, demandes_recues, traiter_demande};
    use domaine::enums::{DemiJournee, TypeAbsence};

    let b = ouvrir(&pool).await;
    let bah = b.m.eleves[0];
    faire_l_appel(
        &pool,
        &b.m.ctx,
        Quand::Appareil {
            fait_le: time::macros::datetime!(2026-11-02 08:00 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: b.m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: bah,
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    let (nom, code) = compte_remis(&b, &pool).await;
    let (_, r) = b
        .poster(
            "/portail/compte/activation",
            json!({"identifiant": nom, "code": code, "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    let jeton = r["jeton"].as_str().expect("jeton").to_owned();
    let ecole = b.m.ctx.ecole_id.0.to_string();
    // Une porte se suit telle quelle : ce que l'écran demande vient mot pour mot du moteur.
    let ouvrir_porte = async |p: &Value| -> (u16, Value) {
        let mot = |k: &str| p[k].as_str().unwrap_or_default().to_owned();
        let chemin = match (mot("ecran").as_str(), p["inscription"].as_str()) {
            ("page", None) => format!("/portail/page/{}?choix={}", mot("page"), mot("choix")),
            ("page", Some(i)) => format!(
                "/portail/inscriptions/{i}/page/{}?choix={}",
                mot("page"),
                mot("choix")
            ),
            (_, i) => format!(
                "/portail/ecrire?objet={}&cible={}{}",
                mot("page"),
                mot("choix"),
                i.map(|i| format!("&inscription={i}")).unwrap_or_default()
            ),
        };
        let (s, r) = b.lire(&chemin, Some(&jeton)).await;
        assert!(!r.to_string().contains(&ecole), "{chemin} : {r}");
        (s, r)
    };

    for chemin in [
        "/portail/ecrire",
        "/portail/page/demandes",
        "/portail/page/messages",
    ] {
        assert_eq!(b.lire(chemin, None).await.0, 401, "{chemin}");
    }
    let (_, a) = b.lire("/portail/accueil", Some(&jeton)).await;
    assert_eq!(a["courrier"][1]["texte"], "Écrire à l'école", "{a}");
    let (s, e) = ouvrir_porte(&a["courrier"][1]["ouvre"]).await;
    assert_eq!(s, 200, "{e}");
    assert_eq!(e["choix"][1]["titre"], "Expliquer une absence", "{e}");
    let (_, e) = ouvrir_porte(&e["choix"][1]["ouvre"]).await;
    let f = &e["formulaire"];
    assert_eq!(f["sujet"], "Absence du lundi 02/11/2026", "{e}");
    let mut envoi = json!({"inscription": f["inscription"], "objet": f["objet"], "cle": f["cle"],
                           "contenu": "Elle avait de la fièvre."});
    envoi["objet"]["motif"] = f["motifs"][0]["code"].clone();
    let (s, r) = b
        .poster("/portail/demandes", envoi.clone(), Some(&jeton))
        .await;
    assert_eq!(
        (s, r["phrase"].as_str()),
        (200, Some("C'est envoyé.")),
        "{r}"
    );
    let (s, encore) = b.poster("/portail/demandes", envoi, Some(&jeton)).await;
    assert_eq!((s, &encore["id"]), (200, &r["id"]));
    let porte = json!({"ecran": "page", "page": "demande", "choix": r["id"]});
    let (_, p) = ouvrir_porte(&porte).await;
    assert!(
        p["phrase"]
            .as_str()
            .is_some_and(|t| t.contains("quand elle se connectera")),
        "{p}"
    );

    // À l'école : une seule demande ; elle justifie l'absence d'un geste.
    sync(&pool).await;
    let recues = demandes_recues(&pool, &b.m.ctx, false)
        .await
        .expect("reçues");
    assert_eq!(recues.len(), 1);
    assert_eq!(recues[0].motif_propose.as_deref(), Some("Maladie"));
    traiter_demande(
        &pool,
        &b.m.ctx,
        recues[0].id,
        &Decision {
            accepter: true,
            reponse: Some("Bon rétablissement.".into()),
            appliquer: true,
            motif: None,
        },
    )
    .await
    .expect("traiter");
    sync(&pool).await;
    let (_, p) = ouvrir_porte(&porte).await;
    assert_eq!(p["phrase"], "Acceptée : l'absence est justifiée.", "{p}");
    assert_eq!(p["groupes"][2]["texte"], "Bon rétablissement.");
    let (_, a) = b.lire("/portail/accueil", Some(&jeton)).await;
    assert_eq!(a["courrier"][1]["texte"], "L'école a répondu", "{a}");

    // Un message, retiré avant que l'école ne le lise : il n'y a plus rien à traiter là-bas.
    let (_, e) = b
        .lire(
            &format!("/portail/ecrire?inscription={}&objet=message", bah.0),
            Some(&jeton),
        )
        .await;
    let f = &e["formulaire"];
    let (_, r) = b
        .poster(
            "/portail/demandes",
            json!({"inscription": f["inscription"], "objet": f["objet"], "cle": f["cle"],
                   "contenu": "Erreur."}),
            Some(&jeton),
        )
        .await;
    let id = r["id"].as_str().expect("id").to_owned();
    let (s, r) = b.effacer(&format!("/portail/demandes/{id}"), &jeton).await;
    assert_eq!((s, r["phrase"].as_str()), (200, Some("C'est fait.")));
    sync(&pool).await;
    assert!(
        demandes_recues(&pool, &b.m.ctx, false)
            .await
            .expect("reçues")
            .is_empty()
    );

    // L'enfant d'une autre, un genre inconnu, une page inconnue : rien d'autre qu'un refus clair.
    for (chemin, statut, code) in [
        (
            format!("/portail/ecrire?inscription={}", b.m.eleves[1].0),
            422,
            "DOSSIER_FERME",
        ),
        ("/portail/ecrire?objet=argent".into(), 404, "INTROUVABLE"),
        ("/portail/page/secrets".into(), 404, "INTROUVABLE"),
        ("/portail/page/demande?choix=x".into(), 404, "INTROUVABLE"),
        (
            format!("/portail/page/message?choix={}", Uuid::now_v7()),
            404,
            "INTROUVABLE",
        ),
    ] {
        let (s, r) = b.lire(&chemin, Some(&jeton)).await;
        assert_eq!(
            (s, r["code"].as_str()),
            (statut, Some(code)),
            "{chemin} : {r}"
        );
    }
    b.cloud.fermer().await;
}

// --- D-118 : un même réseau ne demande pas sans fin ---------------------------------------------

async fn deja_demandes(b: &Banc, n: i64, reseau: &str) {
    commun::executer(
        &b.cloud.pool,
        &format!(
            "INSERT INTO demande_de_code (id, but, identifiant, reseau)
             SELECT gen_random_uuid(), 'creation', '+2246210000' || n, '{reseau}'
               FROM generate_series(10, 9 + {n}) n"
        ),
    )
    .await;
}

fn oubli(n: usize) -> Value {
    json!({ "identifiant": format!("6229990{n:02}") })
}

/// 60 codes par heure et par réseau : le suivant est refusé, même pour un autre compte et même si
/// l'appelant s'invente une adresse ; un autre réseau n'est pas touché, et rien ne part.
#[sqlx::test(migrations = false)]
async fn un_reseau_ne_demande_pas_des_codes_sans_fin(pool: PgPool) {
    let b = ouvrir(&pool).await;
    deja_demandes(&b, 59, "41.77.1.1").await;
    let code = "/portail/mot-de-passe/code";
    let (s, r) = b.poster_de(code, oubli(1), "41.77.1.1").await;
    assert_eq!(s, 200, "le soixantième passe : {r}");
    for suite in ["41.77.1.1", "9.9.9.9, 41.77.1.1", "::ffff:41.77.1.1"] {
        let (s, r) = b.poster_de(code, oubli(2), suite).await;
        assert_eq!(
            (s, r["code"].as_str()),
            (429, Some("TROP_DE_CODES")),
            "{suite} : {r}"
        );
    }
    let creer = json!({"nom": "Bah", "prenom": "Mariama", "identifiant": "622000701",
                       "mot_de_passe": "motdepasse1"});
    let (s, _) = b
        .poster_de("/portail/compte", creer.clone(), "41.77.1.1")
        .await;
    assert_eq!(s, 429, "créer un compte compte avec");
    assert!(b.codes.lock().expect("codes").is_empty(), "aucun SMS parti");
    let (s, _) = b
        .poster_de("/portail/compte", creer, "41.77.1.1, 41.77.1.2")
        .await;
    assert_eq!(s, 200, "le voisin n'est pas touché");
    // L'heure passée, le réseau redemande.
    commun::executer(
        &b.cloud.pool,
        "UPDATE demande_de_code SET le = le - interval '61 minutes'",
    )
    .await;
    assert_eq!(b.poster_de(code, oubli(2), "41.77.1.1").await.0, 200);
    b.cloud.fermer().await;
}

/// Une adresse qui n'est pas celle du relais ne se fait pas passer pour une autre.
#[sqlx::test(migrations = false)]
async fn sans_le_relais_on_ne_croit_que_la_connexion(pool: PgPool) {
    let mut b = ouvrir(&pool).await;
    for (appelant, dit) in [
        ("41.77.1.9:5000", "9.9.9.9"),
        ("127.0.0.1:5000", "pas une adresse"),
        ("[::1]:5000", "2c0f:f248:1:2:aaaa::1"),
    ] {
        let appelant: std::net::SocketAddr = appelant.parse().expect("adresse");
        let routes =
            synchro::portail::routeur_portail(b.cloud.pool.clone(), Some(Arc::new(|_| {}))).layer(
                axum::middleware::from_fn(
                    move |mut r: axum::extract::Request, suite: axum::middleware::Next| async move {
                        r.extensions_mut()
                            .insert(axum::extract::ConnectInfo(appelant));
                        suite.run(r).await
                    },
                ),
            );
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        b.adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
        tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
        let (s, _) = b
            .poster_de("/portail/mot-de-passe/code", oubli(1), dit)
            .await;
        assert_eq!(s, 200);
    }
    let vus: Vec<String> = sqlx::query_scalar("SELECT reseau FROM demande_de_code ORDER BY le, id")
        .fetch_all(&b.cloud.pool)
        .await
        .expect("réseaux");
    assert_eq!(vus, ["41.77.1.9", "127.0.0.1", "2c0f:f248:1:2::/64"]);
    b.cloud.fermer().await;
}

/// D79 : la sixième demande est refusée pareil que le compte existe ou non. Avant D-118, seul un
/// compte vrai finissait par répondre « trop de codes ».
#[sqlx::test(migrations = false)]
async fn demander_un_code_ne_dit_pas_si_le_compte_existe(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let (_, r) = b
        .poster(
            "/portail/compte",
            json!({"nom": "Bah", "prenom": "Mariama", "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    let (s, _) = b
        .poster(
            "/portail/compte/confirmation",
            json!({"demande": r["demande"], "code": b.dernier_code(), "identifiant": "622000701",
                   "mot_de_passe": "motdepasse1"}),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let mut reponses = [Vec::new(), Vec::new()];
    for (i, qui) in ["622000701", "622999999"].into_iter().enumerate() {
        for _ in 0..6 {
            let (s, mut r) = b
                .poster(
                    "/portail/mot-de-passe/code",
                    json!({ "identifiant": qui }),
                    None,
                )
                .await;
            if s == 200 {
                assert!(r["demande"].is_string());
                r["demande"] = Value::Null;
            }
            reponses[i].push((s, r));
        }
    }
    assert_eq!(reponses[0], reponses[1]);
    assert_eq!(reponses[0][4].0, 200);
    assert_eq!(reponses[0][5].0, 429);
    // Un code pour créer le compte, puis quatre : le téléphone n'en reçoit jamais plus de cinq
    // dans l'heure, et la réponse ne le dit pas.
    assert_eq!(b.codes.lock().expect("codes").len(), 5);
    b.cloud.fermer().await;
}

/// Douze demandes en même temps, cinq places : cinq passent, pas six. Plusieurs réseaux de suite :
/// au premier, les connexions à la base s'ouvrent encore et les demandes se suivent d'elles-mêmes.
#[sqlx::test(migrations = false)]
async fn douze_demandes_en_meme_temps(pool: PgPool) {
    let b = Arc::new(ouvrir(&pool).await);
    for reseau in ["41.77.1.1", "41.77.1.2", "41.77.1.3", "41.77.1.4"] {
        deja_demandes(&b, 55, reseau).await;
        let mut demandes = tokio::task::JoinSet::new();
        for n in 0..12 {
            let b = b.clone();
            let qui = json!({ "identifiant": format!("6229{}00{n:02}", &reseau[8..]) });
            demandes.spawn(async move {
                b.poster_de("/portail/mot-de-passe/code", qui, reseau)
                    .await
                    .0
            });
        }
        let mut statuts = demandes.join_all().await;
        statuts.sort_unstable();
        assert_eq!(
            statuts,
            [[200; 5].as_slice(), &[429; 7]].concat(),
            "{reseau}"
        );
    }
    let b = Arc::into_inner(b).expect("plus personne ne s'en sert");
    b.cloud.fermer().await;
}

/// Un nom de connexion qui ressemble à l'adresse d'un autre : les demandes croisées passent toutes,
/// aucune n'attend l'autre sans fin.
#[sqlx::test(migrations = false)]
async fn des_demandes_croisees_ne_se_bloquent_pas(pool: PgPool) {
    let b = Arc::new(ouvrir(&pool).await);
    let mut demandes = tokio::task::JoinSet::new();
    for n in 0..10 {
        let (qui, reseau) = match n % 2 {
            0 => ("41.77.1.1", "41.77.1.2"),
            _ => ("41.77.1.2", "41.77.1.1"),
        };
        let b = b.clone();
        demandes.spawn(async move {
            let qui = json!({ "identifiant": qui });
            b.poster_de("/portail/mot-de-passe/code", qui, reseau)
                .await
                .0
        });
    }
    assert_eq!(demandes.join_all().await, [200; 10]);
    let b = Arc::into_inner(b).expect("plus personne ne s'en sert");
    b.cloud.fermer().await;
}

/// Un robot essaie un mot de passe sur beaucoup de comptes : après 100 échecs, son réseau attend,
/// même avec un bon mot de passe ou un code de l'école ; les autres familles entrent.
#[sqlx::test(migrations = false)]
async fn un_reseau_n_essaie_pas_des_mots_de_passe_sans_fin(pool: PgPool) {
    let b = ouvrir(&pool).await;
    let (identifiant, code) = compte_remis(&b, &pool).await;
    commun::executer(
        &b.cloud.pool,
        "INSERT INTO tentative_connexion (id, identifiant, reseau, reussie)
         SELECT gen_random_uuid(), 'compte' || n, '41.77.1.1', false FROM generate_series(1, 98) n",
    )
    .await;
    let entrer =
        |mdp: &'static str| json!({"identifiant": "kaloum-622000701", "mot_de_passe": mdp});
    let activer = json!({"identifiant": identifiant, "code": code, "mot_de_passe": "motdepasse1"});
    // Le centième échec est encore un échec ordinaire ; un compte pas encore activé compte aussi :
    // un robot chercherait lesquels attendent leur code.
    let inconnu = json!({"identifiant": "622999999", "mot_de_passe": "mauvais"});
    let (s, _) = b.poster_de("/portail/session", inconnu, "41.77.1.1").await;
    assert_eq!(s, 401);
    let (s, r) = b
        .poster_de("/portail/session", entrer("mauvais"), "41.77.1.1")
        .await;
    assert_eq!((s, r["code"].as_str()), (422, Some("COMPTE_NON_ACTIVE")));
    // La famille qui se trompe de bouton six fois peut encore taper son code.
    for _ in 0..6 {
        let (s, _) = b
            .poster_de("/portail/session", entrer("motdepasse1"), "41.77.1.2")
            .await;
        assert_eq!(s, 422);
    }
    let (s, r) = b
        .poster_de("/portail/compte/activation", activer.clone(), "41.77.1.1")
        .await;
    assert_eq!((s, r["code"].as_str()), (429, Some("TROP_D_ESSAIS")), "{r}");
    let (s, r) = b
        .poster_de("/portail/compte/activation", activer, "41.77.1.2")
        .await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(
        b.poster_de("/portail/session", entrer("motdepasse1"), "41.77.1.1")
            .await
            .0,
        429
    );
    assert_eq!(
        b.poster_de("/portail/session", entrer("motdepasse1"), "41.77.1.2")
            .await
            .0,
        200
    );
    b.cloud.fermer().await;
}
