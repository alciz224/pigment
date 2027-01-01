//! Synchronisation école ↔ cloud (tranche T3 ; D37, D38, D39 ; D-024).
//!
//! Deux opérations, et le transport n'y joue aucun rôle (réseau : [`http`] et [`client`] ;
//! clé USB : [`fichier`]) :
//! - [`preparer_paquet`] : « tout ce qui a changé chez moi depuis le numéro N », lu dans le
//!   journal (numéro donné à la validation, K12), parents d'abord ;
//! - [`appliquer`] : recopier chez soi un paquet reçu, ligne par ligne, en traçant ce qui ne
//!   passe pas (`conflit_sync`).
//!
//! [`synchroniser`] enchaîne les deux d'une base à l'autre, lot après lot. La clé de liaison
//! ([`liaison`], T15) dit au cloud quelle école parle ; [`restauration`] rend une école à une
//! machine neuve.

pub mod appareil;
pub mod application;
pub mod bureau;
mod catalogue;
pub mod client;
pub mod conflits;
pub mod ecrans;
mod emission;
pub mod extraction;
pub mod fichier;
pub mod geste;
pub mod http;
pub mod installation;
pub mod liaison;
pub mod passe;
pub mod portail;
pub mod postes;
mod reception;
pub mod restauration;
pub mod site;
pub mod tirage;
pub mod transferts;

use domaine::id::EcoleId;
use uuid::Uuid;

pub use emission::{preparer_paquet, preparer_paquet_pour};
pub use reception::{Rapport, Refus, appliquer, dernier_accuse, dernier_recu, noter_accuse};

/// Sens de circulation (D39) : l'école monte ses données, le cloud descend les référentiels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sens {
    Montant,
    Descendant,
    /// Vers un appareil de l'école (Y3, D-026) : tout ce qui n'est pas local, filtré ensuite
    /// selon le rôle de la personne. Aucun paquet de ce sens n'est jamais appliqué.
    Appareil,
}

/// Qui a envoyé le paquet, tel que le récepteur l'a authentifié (Y2 : liaison).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partenaire {
    /// Une école, vue du cloud.
    Ecole(EcoleId),
    /// Le cloud, vu d'une école.
    Cloud,
}

impl Partenaire {
    /// L'identifiant du partenaire dans `etat_synchro` et `conflit_sync` : son école, ou
    /// l'identifiant nul pour le cloud.
    pub fn id(self) -> Uuid {
        match self {
            Partenaire::Ecole(e) => e.0,
            Partenaire::Cloud => Uuid::nil(),
        }
    }

    /// Le sens des paquets qu'il envoie.
    pub fn sens(self) -> Sens {
        match self {
            Partenaire::Ecole(_) => Sens::Montant,
            Partenaire::Cloud => Sens::Descendant,
        }
    }
}

/// Une ligne entière, telle que l'émetteur l'a (D37 : la version voyage, pas le numéro).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Ligne {
    pub table: String,
    pub id: Uuid,
    pub version: i64,
    /// Toutes les colonnes, en JSON (`to_jsonb` de la ligne).
    pub colonnes: serde_json::Value,
}

/// Un lot : les modifications de l'émetteur numérotées de `depuis` (exclu) à `jusqu_a`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Paquet {
    /// L'école émettrice, ou l'identifiant nul pour le cloud.
    pub emetteur: Uuid,
    pub sens: Sens,
    pub depuis: i64,
    pub jusqu_a: i64,
    pub lignes: Vec<Ligne>,
}

impl Paquet {
    /// Plus rien à envoyer : la synchronisation est à jour.
    pub fn vide(&self) -> bool {
        self.jusqu_a == self.depuis
    }
}

/// La réponse du cloud à un dépôt : ce qui est passé, et où il en est maintenant.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Depot {
    pub rapport: Rapport,
    pub dernier_recu: i64,
}

/// Bilan d'une synchronisation complète.
#[derive(Debug, Clone, Default)]
pub struct Bilan {
    pub lots: u32,
    pub rapport: Rapport,
}

/// Envoie de `source` à `cible` tout ce qui reste, par lots de `limite` modifications,
/// en reprenant là où la cible en est (son `etat_synchro`) : un envoi coupé repart de là.
pub async fn synchroniser(
    source: &sqlx::PgPool,
    emetteur: Partenaire,
    cible: &sqlx::PgPool,
    limite: i64,
) -> Result<Bilan, coeur::Erreur> {
    let mut bilan = Bilan::default();
    loop {
        let depuis = dernier_recu(cible, emetteur).await?;
        let paquet =
            preparer_paquet(source, emetteur.id(), emetteur.sens(), depuis, limite).await?;
        if paquet.vide() {
            return Ok(bilan);
        }
        let r = appliquer(cible, emetteur, &paquet).await?;
        bilan.lots += 1;
        bilan.rapport.cumuler(r);
    }
}
