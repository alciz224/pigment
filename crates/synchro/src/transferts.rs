//! Recevoir un élève par le code de son exeat (T7 TR2a, D-044 point 5, D-046) : le serveur
//! d'école demande le dossier au cloud, puis le reçoit comme un dossier remis en main. Sans
//! connexion, le dossier remis par la famille (fichier ou clé USB) reste la voie hors ligne.

use coeur::Erreur;
use coeur::contexte::Contexte;
use coeur::scolarite::transferts::{self, DemandeReception, DossierTransfert, Recu};
use coeur::vues::arrivees::{self, DemandeArrivees, EcranArrivees, FeuilleArrivee};
use domaine::id::{AnneeScolaireId, TransfertRecuId};
use sqlx::PgPool;
use time::Date;

use crate::client::ClientCloud;
use crate::passe::sans_internet;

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

// --- L'écran « Recevoir un élève transféré » (B50, D-110) -------------------------------------

/// Le dossier d'un exeat au cloud ; sans Internet, ce que l'école peut faire quand même.
async fn demander(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
    nom: &str,
    hors_ligne: &'static str,
) -> Result<DossierTransfert, Erreur> {
    transferts::exiger_transferts(pool, ctx).await?;
    if code.trim().is_empty() || nom.trim().is_empty() {
        return Err(Erreur::validation(
            "CODE_ET_NOM",
            "Écrire le code de l'exeat et le nom de l'élève.",
        ));
    }
    let client = ClientCloud::de_la_liaison(pool).await?;
    client.dossier_de_transfert(code, nom).await.map_err(|e| {
        if sans_internet(&e) {
            Erreur::metier("PAS_D_INTERNET", hors_ligne)
        } else {
            e
        }
    })
}

/// Ce que l'école voit avant d'enregistrer, par le code et le nom de l'exeat.
pub async fn preparer_par_code(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
    nom: &str,
    le: Date,
) -> Result<FeuilleArrivee, Erreur> {
    let dossier = demander(
        pool,
        ctx,
        code,
        nom,
        "Pas d'Internet. Prendre le fichier du dossier, ou inscrire l'élève maintenant : son dossier le rejoindra plus tard, avec ce même code.",
    )
    .await?;
    let texte = serde_json::to_string(&dossier).map_err(Erreur::technique)?;
    arrivees::preparer(pool, ctx, &texte, None, le).await
}

/// Le dossier reçu diffère de celui de l'ancienne école : il est repris chez elle.
pub async fn reprendre_dossier(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeArrivees,
    recu: TransfertRecuId,
) -> Result<EcranArrivees, Erreur> {
    let (code, nom) = arrivees::exeat_de(pool, ctx, recu).await?;
    let dossier = demander(
        pool,
        ctx,
        &code,
        &nom,
        "Pas d'Internet : reprendre le dossier plus tard.",
    )
    .await?;
    let nouveau = transferts::remplacer_dossier(pool, ctx, recu, &dossier).await?;
    arrivees::repris(pool, ctx, vue, nouveau).await
}
