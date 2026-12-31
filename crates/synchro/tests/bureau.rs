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
        // La première installation n'a pas de session, mais ne répond qu'au serveur lui-même
        // (D-117, tests/installation.rs) ; ici, l'adresse de l'appelant est inconnue.
        if chemin.starts_with("/bureau/installation") {
            assert_eq!(
                (s, e["code"].as_str()),
                (422, Some("SUR_LE_SERVEUR_SEULEMENT"))
            );
            continue;
        }
        assert_eq!(s, 401, "{chemin} sans session : {e}");
        let (s, e) = b.appel(Some(&jeton), chemin, serde_json::json!({})).await;
        // Sans liaison, il n'y a rien à lancer : la route a répondu.
        if *chemin == "/bureau/synchro/lancer" {
            assert_eq!((s, e["code"].as_str()), (422, Some("PAS_DE_LIAISON")));
            continue;
        }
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

/// Phase 9 (D-056) : chaque route du bureau sert un écran du catalogue (rien d'inatteignable),
/// chaque écran n'appelle que des routes servies et ne cite que des permissions du catalogue
/// national ; le menu reste court ; chaque écran a son contrat dans `docs/ECRANS.md`.
#[test]
fn le_catalogue_des_ecrans_couvre_le_bureau() {
    use std::collections::BTreeSet;
    use synchro::ecrans::{ESPACES, HORS_ECRANS};
    let servies: BTreeSet<&str> = synchro::bureau::CHEMINS.iter().copied().collect();
    let racine = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let permissions: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{racine}referentiels/permissions.json")).expect("lu"),
    )
    .expect("json");
    let connues: BTreeSet<&str> = permissions["permissions"]
        .as_array()
        .expect("liste")
        .iter()
        .filter_map(|p| p["code"].as_str())
        .collect();
    let contrats = std::fs::read_to_string(format!("{racine}docs/ECRANS.md")).expect("lu");

    let mut appelees = BTreeSet::new();
    let mut codes = BTreeSet::new();
    assert!(ESPACES.len() <= 9, "menu trop long");
    for espace in ESPACES {
        assert!(espace.ecrans.len() <= 11, "{} : trop d'écrans", espace.code);
        for ecran in espace.ecrans {
            assert!(codes.insert(ecran.code), "{} en double", ecran.code);
            assert!(
                contrats.contains(&format!("`{}`", ecran.code)),
                "{} sans contrat dans ECRANS.md",
                ecran.code
            );
            for p in ecran.permissions {
                assert!(
                    connues.contains(p),
                    "{} : permission inconnue {p}",
                    ecran.code
                );
            }
            for r in ecran.routes {
                assert!(servies.contains(r), "{} : route non servie {r}", ecran.code);
                appelees.insert(*r);
            }
        }
    }
    let oubliees: Vec<&&str> = servies
        .iter()
        .filter(|r| !appelees.contains(**r) && !HORS_ECRANS.contains(r))
        .collect();
    assert!(oubliees.is_empty(), "routes sans écran : {oubliees:?}");
}

/// Phase 9 (D-056) : le menu dépend de la personne. Le directeur voit tous les espaces ;
/// l'enseignant ni l'argent ni les réglages, mais l'appel et ses notes.
#[sqlx::test(migrations = false)]
async fn chacun_voit_son_menu(pool: PgPool) {
    let _m = notes::preparer(&pool).await;
    let p = poste(&pool, "B01").await;
    let b = Bureau::demarrer(&pool).await;
    let espaces = |menu: &serde_json::Value| -> Vec<String> {
        menu.as_array()
            .expect("liste")
            .iter()
            .map(|e| e["code"].as_str().expect("code").to_owned())
            .collect()
    };
    let ecrans = |menu: &serde_json::Value| -> Vec<String> {
        menu.as_array()
            .expect("liste")
            .iter()
            .flat_map(|e| e["ecrans"].as_array().expect("écrans").clone())
            .map(|e| e["code"].as_str().expect("code").to_owned())
            .collect()
    };

    let jeton = b.session(&p.cle, DIRECTEUR).await;
    let (s, menu) = b
        .appel(Some(&jeton), "/bureau/ecrans", serde_json::json!({}))
        .await;
    assert_eq!(s, 200, "{menu}");
    let tous: Vec<&str> = synchro::ecrans::ESPACES.iter().map(|e| e.code).collect();
    assert_eq!(espaces(&menu), tous);
    // Rien de technique n'en sort : ni identifiant, ni route, ni permission.
    let texte = menu.to_string();
    assert!(
        !texte.contains("/bureau") && !texte.contains("ecole_id"),
        "{texte}"
    );

    let jeton = b.session(&p.cle, PROF).await;
    let (s, menu) = b
        .appel(Some(&jeton), "/bureau/ecrans", serde_json::json!({}))
        .await;
    assert_eq!(s, 200, "{menu}");
    let siens = espaces(&menu);
    assert_eq!(siens.first().map(String::as_str), Some("aujourdhui"));
    for attendu in ["appel", "notes", "messages"] {
        assert!(siens.iter().any(|e| e == attendu), "{attendu} : {siens:?}");
    }
    for interdit in ["argent", "reglages"] {
        assert!(
            !siens.iter().any(|e| e == interdit),
            "{interdit} : {siens:?}"
        );
    }
    let ecrans_prof = ecrans(&menu);
    assert!(ecrans_prof.iter().any(|e| e == "notes.saisir"));
    assert!(
        !ecrans_prof.iter().any(|e| e == "notes.cloturer"),
        "{ecrans_prof:?}"
    );

    // Sans session : rien.
    let (s, _) = b.appel(None, "/bureau/ecrans", serde_json::json!({})).await;
    assert_eq!(s, 401);
}

/// P9b (D-057) : chaque carte d'« Aujourd'hui » et chaque étape de la rentrée ouvre un écran
/// que la personne voit dans son menu ; l'enseignant n'a pas l'assistant.
#[sqlx::test(migrations = false)]
async fn chaque_carte_ouvre_un_ecran_du_menu(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let p = poste(&pool, "B01").await;
    let b = Bureau::demarrer(&pool).await;
    let le = serde_json::json!({"le": "2026-12-21"});
    for qui in [DIRECTEUR, PROF] {
        let jeton = b.session(&p.cle, qui).await;
        let (s, menu) = b
            .appel(Some(&jeton), "/bureau/ecrans", serde_json::json!({}))
            .await;
        assert_eq!(s, 200, "{menu}");
        let visibles: Vec<String> = menu
            .as_array()
            .expect("liste")
            .iter()
            .flat_map(|e| e["ecrans"].as_array().expect("écrans").clone())
            .map(|e| e["code"].as_str().expect("code").to_owned())
            .collect();
        let (s, jour) = b
            .appel(Some(&jeton), "/bureau/aujourdhui", le.clone())
            .await;
        assert_eq!(s, 200, "{jour}");
        let cartes = jour["cartes"].as_array().expect("cartes");
        assert!(!cartes.is_empty(), "{jour}");
        for c in cartes {
            let ecran = c["ecran"].as_str().expect("écran");
            assert!(
                visibles.iter().any(|v| v == ecran),
                "{ecran} : {visibles:?}"
            );
        }
        assert!(!jour.to_string().contains("ecole_id"), "{jour}");
    }
    let jeton = b.session(&p.cle, DIRECTEUR).await;
    let (s, r) = b
        .appel(Some(&jeton), "/bureau/rentree", serde_json::json!({}))
        .await;
    assert_eq!(s, 200, "{r}");
    assert!(!r.to_string().contains("ecole_id"), "{r}");
    let tous: Vec<&str> = synchro::ecrans::ESPACES
        .iter()
        .flat_map(|e| e.ecrans.iter().map(|x| x.code))
        .collect();
    for c in r["chapitres"].as_array().expect("chapitres") {
        for etape in c["etapes"].as_array().expect("étapes") {
            let ecran = etape["ecran"].as_str().expect("écran");
            assert!(tous.contains(&ecran), "{ecran}");
        }
    }
    // Ce qu'on peut faire s'ouvre toujours : l'écran est dans le menu de la personne (D-107).
    for (numero, role) in [
        ("622000781", "censeur"),
        ("622000782", "comptable"),
        ("622000783", "secretaire"),
    ] {
        commun::membre(&pool, &m.ctx, numero, role).await;
        let jeton = b.session(&p.cle, numero).await;
        let (_, menu) = b
            .appel(Some(&jeton), "/bureau/ecrans", serde_json::json!({}))
            .await;
        let menu = menu.to_string();
        let (s, r) = b
            .appel(Some(&jeton), "/bureau/rentree", serde_json::json!({}))
            .await;
        assert_eq!(s, 200, "{r}");
        for c in r["chapitres"].as_array().expect("chapitres") {
            for etape in c["etapes"].as_array().expect("étapes") {
                let ecran = etape["ecran"].as_str().expect("écran");
                assert!(
                    etape["ouvrable"] != true || menu.contains(&format!("\"{ecran}\"")),
                    "{role} : {ecran}"
                );
            }
        }
    }
    let jeton = b.session(&p.cle, PROF).await;
    let (s, refus) = b
        .appel(Some(&jeton), "/bureau/rentree", serde_json::json!({}))
        .await;
    assert_eq!(s, 403, "{refus}");
}

/// P9c (D-058) : le comptable voit « Trouver », « Fiche » et « Encaisser » dans son menu ; il
/// peut donc chercher l'élève, ouvrir sa fiche et lire son compte (la recherche lui était
/// refusée avant). L'enseignant ouvre la feuille d'appel de sa classe.
#[sqlx::test(migrations = false)]
async fn le_comptable_trouve_l_eleve_a_encaisser(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    commun::membre(&pool, &m.ctx, "622000777", "comptable").await;
    let p = poste(&pool, "B01").await;
    let b = Bureau::demarrer(&pool).await;
    let jeton = b.session(&p.cle, "622000777").await;
    let (s, menu) = b
        .appel(Some(&jeton), "/bureau/ecrans", serde_json::json!({}))
        .await;
    assert_eq!(s, 200, "{menu}");
    let texte = menu.to_string();
    for ecran in ["eleves.trouver", "eleves.fiche", "argent.encaisser"] {
        assert!(texte.contains(&format!("\"{ecran}\"")), "{ecran} : {texte}");
    }
    let (s, trouves) = b
        .appel(
            Some(&jeton),
            "/bureau/scolarite/rechercher_eleves",
            serde_json::json!({"texte": "camara"}),
        )
        .await;
    assert_eq!(s, 200, "{trouves}");
    let t = &trouves[0];
    assert_eq!(t["classe"], "CM2 A", "{t}");
    let (s, fiche) = b
        .appel(
            Some(&jeton),
            "/bureau/fiche_eleve",
            serde_json::json!({"eleve": t["eleve"], "le": "2026-11-02"}),
        )
        .await;
    assert_eq!(s, 200, "{fiche}");
    assert_eq!(fiche["nom_affiche"], "CAMARA Aïssatou");
    assert_eq!(fiche["peut_modifier"], false);
    let (s, compte) = b
        .appel(
            Some(&jeton),
            "/bureau/finances/compte",
            serde_json::json!({"inscription": fiche["inscription"]}),
        )
        .await;
    assert_eq!(s, 200, "{compte}");

    let jeton = b.session(&p.cle, PROF).await;
    let (s, feuille) = b
        .appel(
            Some(&jeton),
            "/bureau/feuille_d_appel",
            serde_json::json!({"classe": m.cm2a, "date": "2026-11-02"}),
        )
        .await;
    assert_eq!(s, 200, "{feuille}");
    assert_eq!(feuille["lignes"].as_array().map(Vec::len), Some(3));
    assert_eq!(feuille["lignes"][0]["etat"], "present");
    assert!(!feuille.to_string().contains("ecole_id"));
}

/// E-146 : la clé de l'école refusée par le cloud est un refus ordinaire ; la personne reste
/// connectée, et rien n'est gardé.
#[sqlx::test(migrations = false)]
async fn une_cle_refusee_ne_deconnecte_personne(pool: PgPool) {
    notes::preparer(&pool).await;
    let p = poste(&pool, "B01").await;
    let b = Bureau::demarrer(&pool).await;
    let jeton = b.session(&p.cle, DIRECTEUR).await;
    let cloud = bases::Cloud::ouvrir(&pool).await;
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_cloud(cloud.pool.clone());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    let (s, r) = b
        .appel(
            Some(&jeton),
            "/bureau/synchro/relier",
            serde_json::json!({"adresse": adresse, "cle": "a".repeat(64)}),
        )
        .await;
    assert_eq!((s, r["code"].as_str()), (422, Some("CLE_INCONNUE")), "{r}");
    let (s, e) = b
        .appel(Some(&jeton), "/bureau/synchro", serde_json::json!({}))
        .await;
    assert_eq!((s, e["relie"].as_bool()), (200, Some(false)), "{e}");
    // Sans session, c'est toujours « reconnectez-vous ».
    let (s, _) = b
        .appel(None, "/bureau/synchro", serde_json::json!({}))
        .await;
    assert_eq!(s, 401);
    cloud.fermer().await;
}
