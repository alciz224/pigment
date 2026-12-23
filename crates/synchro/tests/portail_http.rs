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
            synchro::portail::routeur_portail(cloud.pool.clone(), expediteur),
        ));
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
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
}
