//! Appareils de l'école (SERVICES.md, tranche 6b ; D89, D148, D173, référence `appareils.py`).
//! Un appareil doit être enregistré avant de travailler : c'est ce qui permet de couper une
//! tablette perdue sans toucher au reste de l'école.

use domaine::enums::TypeAppareil;
use domaine::id::AppareilId;
use domaine::valeurs::{CodeAppareil, Texte};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::droits;
use crate::Erreur;
use crate::contexte::Contexte;
use crate::rejouer;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeAppareil {
    /// Reconnaissable par l'école (ex. « Tablette M. Camara »).
    pub nom: String,
    /// Court (ex. `T03`) : il entre dans les numéros de reçus et ne se réutilise jamais.
    pub code: String,
    pub type_appareil: TypeAppareil,
}

/// Le code déjà pris (même par un appareil révoqué), le nom d'un appareil actif et le second
/// serveur actif sont refusés par la base, sans course possible entre deux postes.
pub async fn enregistrer_appareil(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeAppareil,
) -> Result<AppareilId, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let id = enregistrer_appareil_dans(&mut tx, ctx, d).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// [`enregistrer_appareil`] dans une transaction ouverte, pour qu'un appelant y ajoute ce qui
/// doit naître avec l'appareil (Y3 : sa clé).
pub async fn enregistrer_appareil_dans(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeAppareil,
) -> Result<AppareilId, Erreur> {
    let nom = Texte::nouveau("nom de l'appareil", &d.nom)?;
    let code = CodeAppareil::nouveau(&d.code)?;
    {
        let tx = &mut *cx;
        droits::de(tx, ctx).await?.exiger("appareil.gerer")?;
        let id = AppareilId::nouveau();
        sqlx::query!(
            "INSERT INTO appareil (id, ecole_id, nom, code, type, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            id.0,
            ctx.ecole_id.0,
            nom.as_str(),
            code.as_str(),
            d.type_appareil.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        Ok(id)
    }
}

/// Coupe un appareil perdu ou volé, sans effacer ce qu'il a déjà envoyé. Le seul serveur
/// actif ne se révoque pas : l'école s'arrêterait.
pub async fn revoquer_appareil(pool: &PgPool, ctx: &Contexte, code: &str) -> Result<(), Erreur> {
    let code = CodeAppareil::nouveau(code)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("appareil.gerer")?;
        // Tous les appareils actifs de l'école sont verrouillés : deux révocations simultanées
        // des deux derniers serveurs ne peuvent pas passer chacune de son côté.
        let actifs: Vec<(Uuid, String, String)> = sqlx::query!("SELECT id, code, type FROM appareil WHERE ecole_id = $1 AND actif AND deleted_at IS NULL ORDER BY id FOR UPDATE", ctx.ecole_id.0).map(|r| (r.id, r.code, r.r#type))
        .fetch_all(&mut *tx)
        .await?;
        let Some((id, _, genre)) = actifs.iter().find(|(_, c, _)| c == code.as_str()) else {
            let existe: bool = sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM appareil WHERE ecole_id = $1 AND code = $2) AS \"existe!\"", ctx.ecole_id.0, code.as_str())
                .fetch_one(&mut *tx)
                .await?;
            return Err(if existe {
                Erreur::metier("APPAREIL_DEJA_REVOQUE", format!("L'appareil {} est déjà révoqué.", code.as_str()))
            } else {
                Erreur::Introuvable { entite: "appareil" }
            });
        };
        let serveur = TypeAppareil::ServeurEcole.as_str();
        if genre == serveur && actifs.iter().filter(|(_, _, t)| t == serveur).count() == 1 {
            return Err(Erreur::metier(
                "SERVEUR_SEUL",
                "C'est le serveur de l'école : le révoquer arrêterait tout. En cas de remplacement, enregistrer d'abord la nouvelle machine.",
            ));
        }
        sqlx::query!("UPDATE appareil SET actif = false, modifie_par = $2, appareil_id = $3 WHERE id = $1", id, ctx.utilisateur_id.0, ctx.appareil_id.0)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
