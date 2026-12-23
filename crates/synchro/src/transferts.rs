//! Recevoir un élève par le code de son exeat (T7 TR2a, D-044 point 5, D-046) : le serveur
//! d'école demande le dossier au cloud, puis le reçoit comme un dossier remis en main. Sans
//! connexion, le dossier remis par la famille (fichier ou clé USB) reste la voie hors ligne.

use coeur::Erreur;
use coeur::contexte::Contexte;
use coeur::scolarite::transferts::{self, DemandeReception, Recu};
use domaine::id::AnneeScolaireId;
use sqlx::PgPool;
use time::Date;

use crate::client::ClientCloud;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeParCode {
    pub annee: AnneeScolaireId,
    /// Le code imprimé sur l'exeat.
    pub code: String,
    /// Le nom de l'élève, comme sur l'exeat.
    pub nom: String,
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub date_entree: Option<Date>,
}

/// Reçoit l'élève d'un exeat par son code, avec le client donné.
pub async fn recevoir_par_code_avec(
    pool: &PgPool,
    ctx: &Contexte,
    client: &ClientCloud,
    d: &DemandeParCode,
) -> Result<Recu, Erreur> {
    // Une personne sans la permission n'apprend rien du cloud.
    transferts::exiger_transferts(pool, ctx).await?;
    let dossier = client.dossier_de_transfert(&d.code, &d.nom).await?;
    transferts::recevoir_transfert(
        pool,
        ctx,
        &DemandeReception {
            annee: d.annee,
            dossier,
            niveau: d.niveau.clone(),
            serie: d.serie.clone(),
            date_entree: d.date_entree,
        },
    )
    .await
}

/// Reçoit l'élève d'un exeat par son code, par la liaison de ce serveur.
pub async fn recevoir_par_code(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeParCode,
) -> Result<Recu, Erreur> {
    transferts::exiger_transferts(pool, ctx).await?;
    let client = ClientCloud::de_la_liaison(pool).await?;
    recevoir_par_code_avec(pool, ctx, &client, d).await
}
