//! La clé de liaison d'une école avec le cloud (T15 de la référence ; D-025, point 1).
//!
//! Une école n'est pas une personne : personne ne tape de mot de passe pour que sa sauvegarde
//! parte. Elle reçoit une fois une clé longue, tirée au sort, que son serveur garde et présente
//! au cloud contre un jeton d'une heure. Le cloud ne garde que des empreintes : un vol de sa
//! base ne donne ni les clés ni les jetons. SHA-256 suffit (secret de 256 bits tiré au sort,
//! qu'aucun dictionnaire ne retrouve) ; la lenteur voulue d'Argon2 n'aurait aucun intérêt.

use coeur::Erreur;
use coeur::acces::droits;
use coeur::contexte::Contexte;
use domaine::id::EcoleId;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// Durée d'un jeton.
pub const DUREE_JETON_SECONDES: i64 = 3600;

#[derive(Debug)]
struct Panne(String);
impl std::fmt::Display for Panne {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Panne {}

/// L'empreinte SHA-256 d'une clé ou d'un jeton, en hexadécimal.
pub fn empreinte(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.trim().as_bytes()))
}

/// 32 octets tirés au sort, en hexadécimal (64 caractères).
pub(crate) fn tirer() -> Result<String, Erreur> {
    let mut octets = [0u8; 32];
    getrandom::fill(&mut octets).map_err(|e| Erreur::technique(Panne(e.to_string())))?;
    Ok(hex::encode(octets))
}

/// Une clé de 64 caractères hexadécimaux (minuscules).
pub(crate) fn cle_bien_formee(cle: &str) -> bool {
    cle.len() == 64
        && cle
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Une liaison créée : la clé n'est montrée qu'ici, une seule fois.
#[derive(Debug, Clone)]
pub struct LiaisonCreee {
    pub liaison: Uuid,
    pub cle: String,
}

/// Une liaison reconnue par son jeton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Liaison {
    pub id: Uuid,
    /// L'école de son premier dépôt ; aucune avant.
    pub ecole: Option<EcoleId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Jeton {
    pub jeton: String,
    pub valable_secondes: i64,
}

/// Au cloud : déclare une école et produit sa clé, à lui remettre.
pub async fn declarer_ecole(pool: &PgPool, nom: &str) -> Result<LiaisonCreee, Erreur> {
    let nom = nom.trim();
    if nom.is_empty() {
        return Err(Erreur::validation(
            "NOM_REQUIS",
            "Indiquer le nom de l'école déclarée.",
        ));
    }
    let cle = tirer()?;
    let liaison = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO liaison_ecole (id, nom_declare, empreinte_cle) VALUES ($1, $2, $3)",
        liaison,
        nom,
        empreinte(&cle)
    )
    .execute(pool)
    .await?;
    Ok(LiaisonCreee { liaison, cle })
}

/// Au cloud : la clé et ses jetons ne servent plus. Une nouvelle clé se déclare ensuite.
pub async fn revoquer_liaison(pool: &PgPool, liaison: Uuid) -> Result<(), Erreur> {
    let n = sqlx::query!(
        "UPDATE liaison_ecole SET actif = false, revoquee_le = now()
          WHERE id = $1 AND actif AND deleted_at IS NULL",
        liaison
    )
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(Erreur::Introuvable {
            entite: "liaison active",
        });
    }
    Ok(())
}

/// Au cloud : une nouvelle clé pour l'école d'une liaison, l'ancienne révoquée, dans la même
/// transaction (la clé a fuité, ou le serveur a été perdu).
pub async fn remplacer_cle(pool: &PgPool, liaison: Uuid) -> Result<LiaisonCreee, Erreur> {
    let mut tx = pool.begin().await?;
    let ancienne = sqlx::query!(
        "UPDATE liaison_ecole SET actif = false, revoquee_le = now()
          WHERE id = $1 AND actif AND deleted_at IS NULL
          RETURNING nom_declare, ecole_id",
        liaison
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "liaison active",
    })?;
    let cle = tirer()?;
    let nouvelle = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO liaison_ecole (id, nom_declare, empreinte_cle, ecole_id) VALUES ($1, $2, $3, $4)",
        nouvelle,
        ancienne.nom_declare,
        empreinte(&cle),
        ancienne.ecole_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(LiaisonCreee {
        liaison: nouvelle,
        cle,
    })
}

/// Au cloud : échange une clé contre un jeton d'une heure.
pub async fn ouvrir_jeton(pool: &PgPool, cle: &str) -> Result<Jeton, Erreur> {
    let liaison = sqlx::query!(
        "SELECT id, actif FROM liaison_ecole WHERE empreinte_cle = $1 AND deleted_at IS NULL",
        empreinte(cle)
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Erreur::metier("CLE_INCONNUE", "Clé de liaison inconnue du cloud."))?;
    if !liaison.actif {
        return Err(Erreur::metier(
            "CLE_REVOQUEE",
            "Cette clé de liaison a été révoquée : en demander une nouvelle à la plateforme.",
        ));
    }
    let jeton = tirer()?;
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "UPDATE liaison_ecole SET derniere_utilisation = now() WHERE id = $1",
        liaison.id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO jeton_liaison (id, liaison_id, empreinte, expire_le)
         VALUES ($1, $2, $3, now() + make_interval(secs => $4))",
        Uuid::now_v7(),
        liaison.id,
        empreinte(&jeton),
        DUREE_JETON_SECONDES as f64
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Jeton {
        jeton,
        valable_secondes: DUREE_JETON_SECONDES,
    })
}

/// Au cloud : la liaison d'un jeton encore valable, d'une clé encore en service.
pub async fn reconnaitre_jeton(pool: &PgPool, jeton: &str) -> Result<Liaison, Erreur> {
    let l = sqlx::query!(
        "SELECT l.id, l.ecole_id FROM jeton_liaison j JOIN liaison_ecole l ON l.id = j.liaison_id
          WHERE j.empreinte = $1 AND j.expire_le > now() AND l.actif AND l.deleted_at IS NULL",
        empreinte(jeton)
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| {
        Erreur::metier(
            "JETON_INVALIDE",
            "Jeton inconnu ou expiré, ou clé révoquée : présenter la clé à nouveau.",
        )
    })?;
    Ok(Liaison {
        id: l.id,
        ecole: l.ecole_id.map(EcoleId),
    })
}

/// Au cloud : fixe l'école de la liaison au premier dépôt, puis s'y tient. C'est ce qui
/// empêche une clé de déposer les données d'une autre école.
pub async fn rattacher(
    cx: &mut PgConnection,
    liaison: Liaison,
    ecole: Uuid,
) -> Result<EcoleId, Erreur> {
    match liaison.ecole {
        Some(e) if e.0 == ecole => Ok(e),
        Some(_) => Err(autre_ecole()),
        None => {
            // Une autre requête a pu rattacher entre-temps : on relit sous verrou.
            let deja = sqlx::query_scalar!(
                "SELECT ecole_id FROM liaison_ecole WHERE id = $1 FOR UPDATE",
                liaison.id
            )
            .fetch_one(&mut *cx)
            .await?;
            match deja {
                Some(e) if e == ecole => Ok(EcoleId(e)),
                Some(_) => Err(autre_ecole()),
                None => {
                    sqlx::query!(
                        "UPDATE liaison_ecole SET ecole_id = $2 WHERE id = $1",
                        liaison.id,
                        ecole
                    )
                    .execute(&mut *cx)
                    .await?;
                    Ok(EcoleId(ecole))
                }
            }
        }
    }
}

fn autre_ecole() -> Erreur {
    Erreur::metier(
        "AUTRE_ECOLE",
        "Cette clé appartient à une autre école : le dépôt est refusé.",
    )
}

/// À l'école : enregistre l'adresse du cloud et la clé remise par la plateforme. Remplace la
/// liaison précédente.
pub async fn lier_au_cloud(
    pool: &PgPool,
    ctx: &Contexte,
    adresse: &str,
    cle: &str,
) -> Result<(), Erreur> {
    let (adresse, cle) = valider(adresse, cle)?;
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger("appareil.gerer")?;
    enregistrer_liaison(&mut tx, &adresse, &cle, Some(ctx.utilisateur_id.0)).await?;
    tx.commit().await?;
    Ok(())
}

/// L'adresse et la clé, nettoyées, ou ce qui ne va pas.
pub(crate) fn valider(adresse: &str, cle: &str) -> Result<(String, String), Erreur> {
    let adresse = adresse.trim().trim_end_matches('/');
    let cle = cle.trim().to_ascii_lowercase();
    if !(adresse.starts_with("http://") || adresse.starts_with("https://")) || adresse.contains(' ')
    {
        return Err(Erreur::validation(
            "ADRESSE_INVALIDE",
            "L'adresse du cloud commence par http:// ou https://.",
        ));
    }
    if !cle_bien_formee(&cle) {
        return Err(Erreur::validation(
            "CLE_MAL_FORMEE",
            "La clé de liaison compte 64 caractères (chiffres et lettres a à f).",
        ));
    }
    Ok((adresse.to_owned(), cle))
}

pub(crate) async fn enregistrer_liaison(
    cx: &mut PgConnection,
    adresse: &str,
    cle: &str,
    par: Option<Uuid>,
) -> Result<(), Erreur> {
    sqlx::query!(
        "INSERT INTO liaison_cloud (id, adresse, cle, liee_par) VALUES (1, $1, $2, $3)
         ON CONFLICT (id) DO UPDATE SET adresse = EXCLUDED.adresse, cle = EXCLUDED.cle,
                                        liee_le = now(), liee_par = EXCLUDED.liee_par",
        adresse,
        cle,
        par
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// À l'école : l'adresse et la clé enregistrées.
pub(crate) async fn liaison_locale(pool: &PgPool) -> Result<(String, String), Erreur> {
    sqlx::query!("SELECT adresse, cle FROM liaison_cloud")
        .map(|r| (r.adresse, r.cle))
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| {
            Erreur::metier(
                "PAS_DE_LIAISON",
                "Ce serveur n'est pas lié au cloud : enregistrer d'abord la clé remise par la plateforme.",
            )
        })
}
