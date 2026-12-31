//! La coquille de l'application du bureau (D-059). Elle ne contient **aucune règle métier** :
//! elle garde la clé du poste (sur le disque, jamais montrée à l'écran) et le jeton de la
//! session (en mémoire), et transmet chaque appel au serveur de l'école sur le réseau local.
//! Le moteur décide de tout ; ses refus reviennent tels quels, en français.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;

/// Ce que le poste sait de son école : l'adresse du serveur et sa clé d'appareil.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Poste {
    adresse: String,
    cle: String,
}

/// Ce que l'écran a le droit de voir du poste : l'adresse seulement.
#[derive(Debug, Clone, Serialize)]
struct PosteVu {
    adresse: String,
}

/// Un refus, comme le moteur le rend : `{code, message}`, plus le statut HTTP.
#[derive(Debug, Clone, Serialize)]
pub struct Refus {
    code: String,
    message: String,
    statut: u16,
}

impl Refus {
    fn local(code: &str, message: &str) -> Self {
        Refus {
            code: code.into(),
            message: message.into(),
            statut: 0,
        }
    }
}

struct Etat {
    fichier: PathBuf,
    poste: Option<Poste>,
    jeton: Option<String>,
    client: reqwest::Client,
}

type Partage = Mutex<Etat>;

/// Le serveur de l'école, quand c'est cet ordinateur (D-117) ; le port de l'installateur.
const SERVEUR_ICI: &str = "http://127.0.0.1:8080";

impl Etat {
    /// Garde la clé : tout de suite en mémoire, puis sur le disque pour les fois suivantes.
    fn garder(&mut self, poste: Poste) -> Result<(), Refus> {
        let texte =
            serde_json::to_string(&poste).map_err(|_| Refus::local("POSTE", "Clé illisible."))?;
        self.poste = Some(poste);
        self.jeton = None;
        if let Some(dossier) = self.fichier.parent() {
            let _ = std::fs::create_dir_all(dossier);
        }
        std::fs::write(&self.fichier, texte).map_err(|_| {
            Refus::local(
                "POSTE_NON_ENREGISTRE",
                "Impossible d'enregistrer la clé sur ce poste.",
            )
        })
    }
}

/// L'adresse désigne cet ordinateur.
fn est_ici(adresse: &str) -> bool {
    let sans = adresse
        .trim_start_matches("http://")
        .trim_start_matches("https://");
    ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .any(|h| sans == *h || sans.strip_prefix(h).is_some_and(|r| r.starts_with(':')))
}

fn heure() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// « 192.168.1.10:8080 » → « http://192.168.1.10:8080 », sans barre finale.
fn adresse_normale(adresse: &str) -> Result<String, Refus> {
    let a = adresse.trim().trim_end_matches('/');
    if a.is_empty() {
        return Err(Refus::local(
            "ADRESSE_VIDE",
            "Donner l'adresse du serveur de l'école.",
        ));
    }
    let a = if a.starts_with("http://") || a.starts_with("https://") {
        a.to_owned()
    } else {
        format!("http://{a}")
    };
    if a.contains(char::is_whitespace) {
        return Err(Refus::local(
            "ADRESSE_INVALIDE",
            "Cette adresse ne convient pas (exemple : 192.168.1.10:8080).",
        ));
    }
    Ok(a)
}

async fn reponse(r: Result<reqwest::Response, reqwest::Error>) -> Result<Value, Refus> {
    let r = r.map_err(|_| {
        Refus::local(
            "SERVEUR_INJOIGNABLE",
            "Le serveur de l'école ne répond pas. Vérifier qu'il est allumé et que ce poste est sur le réseau de l'école.",
        )
    })?;
    let statut = r.status().as_u16();
    let corps: Value = r.json().await.unwrap_or(Value::Null);
    if (200..300).contains(&statut) {
        return Ok(corps);
    }
    let texte = |c: &str| corps.get(c).and_then(Value::as_str).map(str::to_owned);
    Err(Refus {
        code: texte("code").unwrap_or_else(|| "REFUS".into()),
        message: texte("message").unwrap_or_else(|| "Le serveur a refusé la demande.".into()),
        statut,
    })
}

#[tauri::command]
async fn poste(etat: State<'_, Partage>) -> Result<Option<PosteVu>, Refus> {
    Ok(etat.lock().await.poste.as_ref().map(|p| PosteVu {
        adresse: p.adresse.clone(),
    }))
}

/// La longue clé donnée par la commande d'installation, plutôt qu'un code court.
fn est_une_cle(texte: &str) -> bool {
    texte.len() == 64 && texte.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Une seule fois par poste : l'adresse du serveur et le code donné à l'écran « Postes et
/// téléphones », échangé aussitôt contre la clé du poste (D-097). La clé de l'installation se
/// garde telle quelle.
#[tauri::command]
async fn configurer_poste(
    etat: State<'_, Partage>,
    adresse: String,
    code: String,
) -> Result<(), Refus> {
    let adresse = adresse_normale(&adresse)?;
    let mut cle = code.trim().to_lowercase();
    if cle.is_empty() {
        return Err(Refus::local(
            "CODE_VIDE",
            "Donner le code du poste (écran « Postes et téléphones »).",
        ));
    }
    if !est_une_cle(&cle) {
        let client = etat.lock().await.client.clone();
        let r = reponse(
            client
                .post(format!("{adresse}/appareil/relier"))
                .json(&serde_json::json!({ "code": code }))
                .send()
                .await,
        )
        .await?;
        cle = r
            .get("cle")
            .and_then(Value::as_str)
            .ok_or_else(|| Refus::local("POSTE", "Réponse inattendue du serveur."))?
            .to_owned();
    }
    etat.lock().await.garder(Poste { adresse, cle })
}

/// Un appel aux routes de la première installation : cet ordinateur seulement (D-117).
async fn installer_ici(
    client: &reqwest::Client,
    chemin: &str,
    corps: &Value,
) -> Result<Value, Refus> {
    reponse(
        client
            .post(format!("{SERVEUR_ICI}/bureau/installation{chemin}"))
            .header("X-Heure-Appareil", heure())
            .json(corps)
            .send()
            .await,
    )
    .await
}

/// Où en est l'école sur cet ordinateur ; rien si le serveur est ailleurs, ou pas encore prêt.
#[tauri::command]
async fn installation(etat: State<'_, Partage>) -> Result<Option<Value>, Refus> {
    let client = {
        let e = etat.lock().await;
        if e.poste.as_ref().is_some_and(|p| !est_ici(&p.adresse)) {
            return Ok(None);
        }
        e.client.clone()
    };
    let rien = serde_json::json!({});
    let essai = installer_ici(&client, "", &rien);
    // Un serveur qui traîne ne retient pas l'ouverture de l'application.
    Ok(
        match tokio::time::timeout(std::time::Duration::from_secs(5), essai).await {
            Ok(Ok(v)) => Some(v),
            _ => None,
        },
    )
}

/// La clé du nouveau poste sort de la réponse : l'écran ne la voit pas.
async fn garder_la_cle(etat: &Partage, mut r: Value) -> Result<(Value, Result<(), Refus>), Refus> {
    let cle = r
        .as_object_mut()
        .and_then(|o| o.remove("cle"))
        .and_then(|c| c.as_str().map(str::to_owned))
        .ok_or_else(|| Refus::local("POSTE", "Réponse inattendue du serveur."))?;
    let garde = etat.lock().await.garder(Poste {
        adresse: SERVEUR_ICI.to_owned(),
        cle,
    });
    Ok((r, garde))
}

/// Crée l'école sur cet ordinateur et y relie ce poste (D-117). La clé pas écrite sur le disque
/// ne fait pas échouer : l'école existe, et ce poste se reliera de nouveau par un mot de passe.
#[tauri::command]
async fn creer_ecole(etat: State<'_, Partage>, demande: Value) -> Result<Value, Refus> {
    let client = etat.lock().await.client.clone();
    let r = installer_ici(&client, "/creer", &demande).await?;
    Ok(garder_la_cle(&etat, r).await?.0)
}

/// Relie ce poste, qui est le serveur, avec le mot de passe d'une personne qui gère les postes.
#[tauri::command]
async fn relier_ici(
    etat: State<'_, Partage>,
    identifiant: String,
    mot_de_passe: String,
) -> Result<(), Refus> {
    let client = etat.lock().await.client.clone();
    let demande = serde_json::json!({
        "identifiant": identifiant.trim(),
        "mot_de_passe": mot_de_passe,
    });
    let r = installer_ici(&client, "/relier", &demande).await?;
    garder_la_cle(&etat, r).await?.1
}

/// Un autre code pour le premier directeur, tant que personne n'est jamais entré.
#[tauri::command]
async fn nouveau_code(etat: State<'_, Partage>) -> Result<Value, Refus> {
    let client = etat.lock().await.client.clone();
    installer_ici(&client, "/nouveau_code", &serde_json::json!({})).await
}

#[tauri::command]
async fn connecter(
    etat: State<'_, Partage>,
    identifiant: String,
    mot_de_passe: String,
) -> Result<(), Refus> {
    let (client, poste) = {
        let e = etat.lock().await;
        let p = e.poste.clone().ok_or_else(|| {
            Refus::local(
                "POSTE_NON_CONFIGURE",
                "Ce poste n'est pas encore relié à l'école.",
            )
        })?;
        (e.client.clone(), p)
    };
    let corps = serde_json::json!({
        "cle": poste.cle,
        "identifiant": identifiant.trim(),
        "mot_de_passe": mot_de_passe,
    });
    let r = reponse(
        client
            .post(format!("{}/appareil/session", poste.adresse))
            .header("X-Heure-Appareil", heure())
            .json(&corps)
            .send()
            .await,
    )
    .await?;
    let jeton = r
        .get("jeton")
        .and_then(Value::as_str)
        .ok_or_else(|| Refus::local("SESSION", "Réponse inattendue du serveur."))?;
    etat.lock().await.jeton = Some(jeton.to_owned());
    Ok(())
}

/// Se faire un mot de passe avec le code remis par l'école : la seule route sans session.
const SANS_SESSION: &str = "/bureau/compte/activer";

/// Un appel au moteur : `POST /bureau/...`, avec le jeton et l'heure du poste. Rien d'autre
/// ne passe : l'écran ne peut joindre que les routes du bureau de son école.
#[tauri::command]
async fn appeler(etat: State<'_, Partage>, chemin: String, corps: Value) -> Result<Value, Refus> {
    if !chemin.starts_with("/bureau/") || chemin.contains("..") {
        return Err(Refus::local("CHEMIN_INTERDIT", "Route inconnue."));
    }
    let (client, adresse, jeton) = {
        let e = etat.lock().await;
        let adresse = e
            .poste
            .as_ref()
            .map(|p| p.adresse.clone())
            // Le premier mot de passe du directeur se choisit aussi avant que ce poste soit relié.
            .unwrap_or_else(|| SERVEUR_ICI.to_owned());
        (e.client.clone(), adresse, e.jeton.clone())
    };
    let mut demande = client
        .post(format!("{adresse}{chemin}"))
        .header("X-Heure-Appareil", heure());
    if chemin != SANS_SESSION {
        let jeton = jeton.ok_or_else(|| Refus {
            code: "SESSION_FINIE".into(),
            message: "Votre session a pris fin.".into(),
            statut: 401,
        })?;
        demande = demande.bearer_auth(&jeton);
    }
    let r = reponse(demande.json(&corps).send().await).await;
    if matches!(&r, Err(refus) if refus.statut == 401) {
        etat.lock().await.jeton = None;
    }
    r
}

#[tauri::command]
async fn deconnecter(etat: State<'_, Partage>) -> Result<(), Refus> {
    let (client, adresse, jeton) = {
        let mut e = etat.lock().await;
        let adresse = e
            .poste
            .as_ref()
            .map(|p| p.adresse.clone())
            .unwrap_or_default();
        (e.client.clone(), adresse, e.jeton.take())
    };
    if let Some(j) = jeton {
        // Le serveur oublie la session ; s'il ne répond pas, elle expirera seule.
        let _ = client
            .delete(format!("{adresse}/appareil/session"))
            .bearer_auth(j)
            .send()
            .await;
    }
    Ok(())
}

/// Le nom proposé, réduit à un nom : jamais un chemin.
fn nom_seul(nom: &str) -> &str {
    nom.rsplit(['/', '\\']).next().unwrap_or_default().trim()
}

/// Tout est sur le disque avant de répondre : la clé USB peut être retirée aussitôt.
fn ecrire(chemin: &Path, contenu: &str) -> std::io::Result<()> {
    let mut f = std::fs::File::create(chemin)?;
    f.write_all(contenu.as_bytes())?;
    f.sync_all()
}

/// Un fichier préparé par le moteur, enregistré là où la personne le choisit (une clé USB) ;
/// le nom donné, ou rien si elle a fermé la fenêtre (D-109).
#[tauri::command]
async fn enregistrer_fichier(
    fenetre: tauri::WebviewWindow,
    nom: String,
    contenu: String,
) -> Result<Option<String>, Refus> {
    let (envoi, choix) = tokio::sync::oneshot::channel();
    fenetre
        .dialog()
        .file()
        .set_parent(&fenetre)
        .set_title("Enregistrer le dossier")
        .set_file_name(nom_seul(&nom))
        .add_filter("Dossier d'élève", &["json"])
        .save_file(move |c| {
            let _ = envoi.send(c);
        });
    let Some(chemin) = choix.await.ok().flatten() else {
        return Ok(None);
    };
    let rate = || {
        Refus::local(
            "FICHIER_NON_ENREGISTRE",
            "Le fichier n'a pas pu être enregistré à cet endroit. Vérifier la clé USB, ou en choisir un autre.",
        )
    };
    let chemin = chemin.into_path().map_err(|_| rate())?;
    ecrire(&chemin, &contenu).map_err(|_| rate())?;
    Ok(chemin.file_name().map(|n| n.to_string_lossy().into_owned()))
}

pub fn lancer() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dossier = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| PathBuf::from("."));
            let fichier = dossier.join("poste.json");
            let poste = std::fs::read_to_string(&fichier)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok());
            let client = reqwest::Client::builder()
                // Le serveur est sur le réseau de l'école : jamais par un relais d'Internet réglé
                // dans Windows, qui ne le connaît pas.
                .no_proxy()
                // Un serveur éteint se voit vite ; un long travail (clôturer une période, tous
                // les bulletins d'une grosse école) a le temps de finir (E-126).
                .connect_timeout(std::time::Duration::from_secs(10))
                .timeout(std::time::Duration::from_secs(300))
                .build()?;
            app.manage(Mutex::new(Etat {
                fichier,
                poste,
                jeton: None,
                client,
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            poste,
            configurer_poste,
            installation,
            creer_ecole,
            relier_ici,
            nouveau_code,
            connecter,
            appeler,
            enregistrer_fichier,
            deconnecter
        ])
        .run(tauri::generate_context!())
        .expect("lancement de l'application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_adresse_se_complete() {
        assert_eq!(
            adresse_normale("192.168.1.10:8080/").unwrap(),
            "http://192.168.1.10:8080"
        );
        assert_eq!(
            adresse_normale(" https://ecole.local ").unwrap(),
            "https://ecole.local"
        );
        assert!(adresse_normale("").is_err());
        assert!(adresse_normale("192.168 .1.10").is_err());
    }

    #[test]
    fn cet_ordinateur_ou_un_autre() {
        assert!(est_ici(SERVEUR_ICI));
        assert!(est_ici("http://localhost:8080"));
        assert!(est_ici("http://127.0.0.1"));
        assert!(!est_ici("http://192.168.1.10:8080"));
        assert!(!est_ici("http://localhost.ecole.gn:8080"));
        assert!(!est_ici("http://127.0.0.15:8080"));
    }

    #[test]
    fn un_code_court_n_est_pas_une_cle() {
        assert!(est_une_cle(&"0a".repeat(32)));
        assert!(!est_une_cle("abcd efgh"));
        assert!(!est_une_cle(&"zz".repeat(32)));
    }

    #[test]
    fn le_fichier_garde_son_nom_et_son_contenu() {
        assert_eq!(
            nom_seul("Dossier BAH 2026-2027.json"),
            "Dossier BAH 2026-2027.json"
        );
        assert_eq!(nom_seul("..\\..\\C:/x/BAH.json"), "BAH.json");
        let dossier = std::env::temp_dir().join(format!("pigment-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).unwrap();
        let chemin = dossier.join("Dossier Aïssatou.json");
        ecrire(&chemin, "ancien, plus long").unwrap();
        ecrire(&chemin, "{\"é\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&chemin).unwrap(), "{\"é\":1}");
        assert!(ecrire(&dossier.join("absent/x.json"), "x").is_err());
        std::fs::remove_dir_all(&dossier).unwrap();
    }
}
