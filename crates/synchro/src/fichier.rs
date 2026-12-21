//! Le fichier sur clé USB (D36 ; D-025, point 4) : les mêmes paquets que par le réseau, quand
//! le serveur d'école n'a pas Internet.
//!
//! Le fichier est signé (HMAC-SHA256). La clé de signature est l'**empreinte** de la clé de
//! liaison : le cloud, qui ne garde que l'empreinte, peut vérifier ; seul un accès à la base du
//! cloud permettrait d'en fabriquer un. Le fichier ne contient aucun secret : il peut passer
//! par une machine prêtée.
//!
//! Hors ligne, l'école ne peut pas demander au cloud où il en est : le fichier montant part de
//! ce que le cloud a déjà accusé (`dernier_accuse`). Un recouvrement est ignoré à l'arrivée, un
//! trou refusé. Chaque fichier porte aussi l'accusé de son émetteur (« voici ce que j'ai déjà
//! reçu de toi »), que le destinataire note.

use coeur::Erreur;
use coeur::contexte;
use domaine::id::EcoleId;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sqlx::PgPool;
use uuid::Uuid;

use crate::liaison::{self, empreinte};
use crate::{
    Depot, Paquet, Partenaire, Rapport, Sens, appliquer, dernier_accuse, dernier_recu,
    noter_accuse, preparer_paquet, preparer_paquet_pour,
};

/// Version du format de fichier.
pub const FORMAT: u32 = 1;

/// Un fichier de synchronisation, tel qu'il est écrit sur la clé (JSON).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fichier {
    pub format: u32,
    /// L'école dont il s'agit (l'émettrice dans le sens montant, la destinataire sinon).
    pub ecole_id: Uuid,
    pub sens: Sens,
    /// Le dernier numéro que l'émetteur a déjà reçu du destinataire.
    pub accuse: i64,
    /// Les paquets, en JSON : la signature porte sur ces octets exacts.
    pub contenu: String,
    /// HMAC-SHA256, en hexadécimal.
    pub signature: String,
}

impl Fichier {
    pub fn en_json(&self) -> Result<String, Erreur> {
        serde_json::to_string(self).map_err(Erreur::technique)
    }

    pub fn depuis_json(texte: &str) -> Result<Fichier, Erreur> {
        serde_json::from_str(texte).map_err(|_| {
            Erreur::validation(
                "FICHIER_ILLISIBLE",
                "Ce fichier n'est pas un fichier de synchronisation.",
            )
        })
    }
}

fn signe(
    format: u32,
    ecole_id: Uuid,
    sens: Sens,
    accuse: i64,
    contenu: &str,
    cle: &str,
) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(cle.as_bytes())
        .expect("HMAC : toute clé convient");
    mac.update(format!("pigment-synchro|{format}|{ecole_id}|{sens:?}|{accuse}|").as_bytes());
    mac.update(contenu.as_bytes());
    mac
}

fn sceller(
    ecole_id: Uuid,
    sens: Sens,
    accuse: i64,
    paquets: &[Paquet],
    empreinte_cle: &str,
) -> Result<Fichier, Erreur> {
    let contenu = serde_json::to_string(paquets).map_err(Erreur::technique)?;
    let signature = hex::encode(
        signe(FORMAT, ecole_id, sens, accuse, &contenu, empreinte_cle)
            .finalize()
            .into_bytes(),
    );
    Ok(Fichier {
        format: FORMAT,
        ecole_id,
        sens,
        accuse,
        contenu,
        signature,
    })
}

/// La signature correspond-elle à cette empreinte de clé ? (Comparaison en temps constant.)
fn signe_par(f: &Fichier, empreinte_cle: &str) -> bool {
    let Ok(attendue) = hex::decode(&f.signature) else {
        return false;
    };
    signe(
        f.format,
        f.ecole_id,
        f.sens,
        f.accuse,
        &f.contenu,
        empreinte_cle,
    )
    .verify_slice(&attendue)
    .is_ok()
}

fn ouvrir(f: &Fichier) -> Result<Vec<Paquet>, Erreur> {
    serde_json::from_str(&f.contenu).map_err(|_| altere())
}

fn altere() -> Erreur {
    Erreur::metier(
        "FICHIER_ALTERE",
        "Ce fichier a été modifié ou n'a pas été signé avec la clé de cette école : il est refusé.",
    )
}

fn verifier_format(f: &Fichier, sens: Sens) -> Result<(), Erreur> {
    if f.format != FORMAT {
        return Err(Erreur::metier(
            "FORMAT_INCONNU",
            "Ce fichier vient d'une autre version du logiciel : refaire l'export.",
        ));
    }
    if f.sens != sens {
        return Err(Erreur::metier(
            "PAQUET_D_UN_AUTRE",
            "Ce fichier va dans l'autre sens.",
        ));
    }
    Ok(())
}

/// Tous les lots à partir de `depuis`.
async fn lots(
    pool: &PgPool,
    emetteur: Uuid,
    sens: Sens,
    mut depuis: i64,
    limite: i64,
    pour: Option<EcoleId>,
) -> Result<Vec<Paquet>, Erreur> {
    let mut paquets = Vec::new();
    loop {
        let p = match pour {
            Some(e) => preparer_paquet_pour(pool, e, depuis, limite).await?,
            None => preparer_paquet(pool, emetteur, sens, depuis, limite).await?,
        };
        if p.vide() {
            return Ok(paquets);
        }
        depuis = p.jusqu_a;
        paquets.push(p);
    }
}

/// À l'école : tout ce que le cloud n'a pas encore accusé, dans un fichier signé.
pub async fn exporter_vers_le_cloud(pool: &PgPool, limite: i64) -> Result<Fichier, Erreur> {
    let (_, cle) = liaison::liaison_locale(pool).await?;
    let (ecole, _) = contexte::installation(&mut *pool.acquire().await?).await?;
    let depuis = dernier_accuse(pool, Partenaire::Cloud).await?;
    let paquets = lots(pool, ecole.0, Sens::Montant, depuis, limite, None).await?;
    let accuse = dernier_recu(pool, Partenaire::Cloud).await?;
    sceller(ecole.0, Sens::Montant, accuse, &paquets, &empreinte(&cle))
}

/// À l'école : un fichier rapporté du cloud (référentiels, et l'accusé de ce qu'il a reçu).
pub async fn importer_du_cloud(pool: &PgPool, f: &Fichier) -> Result<Rapport, Erreur> {
    verifier_format(f, Sens::Descendant)?;
    let (_, cle) = liaison::liaison_locale(pool).await?;
    let (ecole, _) = contexte::installation(&mut *pool.acquire().await?).await?;
    if f.ecole_id != ecole.0 {
        return Err(Erreur::metier(
            "AUTRE_ECOLE",
            "Ce fichier a été préparé pour une autre école.",
        ));
    }
    if !signe_par(f, &empreinte(&cle)) {
        return Err(altere());
    }
    let mut rapport = Rapport::default();
    for p in ouvrir(f)? {
        rapport.cumuler(appliquer(pool, Partenaire::Cloud, &p).await?);
    }
    noter_accuse(pool, Partenaire::Cloud, f.accuse).await?;
    Ok(rapport)
}

/// Au cloud : un fichier apporté d'une école. La clé qui le signe dit de quelle école il est ;
/// une clé pas encore rattachée l'est à cette école.
pub async fn deposer_fichier(pool: &PgPool, f: &Fichier) -> Result<Depot, Erreur> {
    verifier_format(f, Sens::Montant)?;
    let candidates = sqlx::query!(
        "SELECT id, ecole_id, empreinte_cle FROM liaison_ecole
          WHERE actif AND deleted_at IS NULL AND (ecole_id = $1 OR ecole_id IS NULL)
          ORDER BY ecole_id NULLS LAST, created_at",
        f.ecole_id
    )
    .fetch_all(pool)
    .await?;
    let liaison = candidates
        .into_iter()
        .find(|c| signe_par(f, &c.empreinte_cle))
        .ok_or_else(|| {
            Erreur::metier(
                "FICHIER_INCONNU",
                "Aucune clé en service ne signe ce fichier : il a été modifié, ou sa clé a été révoquée.",
            )
        })?;
    let mut tx = pool.begin().await?;
    let ecole = liaison::rattacher(
        &mut tx,
        liaison::Liaison {
            id: liaison.id,
            ecole: liaison.ecole_id.map(EcoleId),
        },
        f.ecole_id,
    )
    .await?;
    tx.commit().await?;
    let partenaire = Partenaire::Ecole(ecole);
    let mut rapport = Rapport::default();
    for p in ouvrir(f)? {
        rapport.cumuler(appliquer(pool, partenaire, &p).await?);
    }
    noter_accuse(pool, partenaire, f.accuse).await?;
    Ok(Depot {
        rapport,
        dernier_recu: dernier_recu(pool, partenaire).await?,
    })
}

/// Au cloud : le fichier à rapporter à une école (référentiels depuis ce qu'elle a accusé,
/// et l'accusé de ce que le cloud a reçu d'elle).
pub async fn exporter_vers_l_ecole(
    pool: &PgPool,
    ecole: EcoleId,
    limite: i64,
) -> Result<Fichier, Erreur> {
    let cle = sqlx::query_scalar!(
        "SELECT empreinte_cle FROM liaison_ecole
          WHERE ecole_id = $1 AND actif AND deleted_at IS NULL",
        ecole.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "liaison active de l'école",
    })?;
    let partenaire = Partenaire::Ecole(ecole);
    let depuis = dernier_accuse(pool, partenaire).await?;
    let paquets = lots(
        pool,
        Uuid::nil(),
        Sens::Descendant,
        depuis,
        limite,
        Some(ecole),
    )
    .await?;
    let accuse = dernier_recu(pool, partenaire).await?;
    sceller(ecole.0, Sens::Descendant, accuse, &paquets, &cle)
}
