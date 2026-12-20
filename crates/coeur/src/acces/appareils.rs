//! Appareils de l'école (SERVICES.md, tranche 6b ; D89, D148, D173, référence `appareils.py`).
//! Un appareil doit être enregistré avant de travailler : c'est ce qui permet de couper une
//! tablette perdue sans toucher au reste de l'école.

use domaine::enums::TypeAppareil;
use domaine::id::AppareilId;
use domaine::valeurs::{CodeAppareil, Texte};
use sqlx::PgPool;
use uuid::Uuid;

use super::droits;
use crate::Erreur;
use crate::contexte::Contexte;
use crate::transaction::rejouer;

#[derive(Debug, Clone)]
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
    let nom = Texte::nouveau("nom de l'appareil", &d.nom)?;
    let code = CodeAppareil::nouveau(&d.code)?;
    rejouer(async || {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("appareil.gerer")?;
        let id = AppareilId::nouveau();
        sqlx::query(
            "INSERT INTO appareil (id, ecole_id, nom, code, type, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id.0)
        .bind(ctx.ecole_id.0)
        .bind(nom.as_str())
        .bind(code.as_str())
        .bind(d.type_appareil.as_str())
        .bind(ctx.utilisateur_id.0)
        .bind(ctx.appareil_id.0)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Coupe un appareil perdu ou volé, sans effacer ce qu'il a déjà envoyé. Le seul serveur
/// actif ne se révoque pas : l'école s'arrêterait.
pub async fn revoquer_appareil(pool: &PgPool, ctx: &Contexte, code: &str) -> Result<(), Erreur> {
    let code = CodeAppareil::nouveau(code)?;
    rejouer(async || {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("appareil.gerer")?;
        // Tous les appareils actifs de l'école sont verrouillés : deux révocations simultanées
        // des deux derniers serveurs ne peuvent pas passer chacune de son côté.
        let actifs: Vec<(Uuid, String, String)> = sqlx::query_as(
            "SELECT id, code, type FROM appareil WHERE ecole_id = $1 AND actif AND deleted_at IS NULL ORDER BY id FOR UPDATE",
        )
        .bind(ctx.ecole_id.0)
        .fetch_all(&mut *tx)
        .await?;
        let Some((id, _, genre)) = actifs.iter().find(|(_, c, _)| c == code.as_str()) else {
            let existe: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM appareil WHERE ecole_id = $1 AND code = $2)")
                .bind(ctx.ecole_id.0)
                .bind(code.as_str())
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
        sqlx::query("UPDATE appareil SET actif = false, modifie_par = $2, appareil_id = $3 WHERE id = $1")
            .bind(id)
            .bind(ctx.utilisateur_id.0)
            .bind(ctx.appareil_id.0)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
