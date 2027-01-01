//! Le contexte d'un appel au cœur (ARCHITECTURE.md § 2, SERVICES.md).
//!
//! Il ne porte que l'identité. L'école vient de la ligne `installation` du serveur, jamais
//! d'une requête : un client ne peut pas écrire chez une autre école. Les droits ne sont pas
//! gardés ici : chaque service les recalcule dans sa transaction (`acces::droits`).

use domaine::id::{AppareilId, EcoleId, UtilisateurId};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contexte {
    pub ecole_id: EcoleId,
    pub utilisateur_id: UtilisateurId,
    pub appareil_id: AppareilId,
    /// Le geste d'appareil en cours de rejeu (T17, D-026) : sa clé est marquée dans la
    /// transaction du service, qui ne s'applique donc jamais deux fois. Vide hors rejeu.
    pub geste: Option<Uuid>,
}

/// L'école et l'appareil serveur de cette installation.
pub async fn installation(cx: &mut PgConnection) -> Result<(EcoleId, AppareilId), Erreur> {
    let ligne: Option<(Uuid, Uuid)> =
        sqlx::query!("SELECT ecole_id, appareil_id FROM installation")
            .map(|r| (r.ecole_id, r.appareil_id))
            .fetch_optional(&mut *cx)
            .await?;
    ligne
        .map(|(e, a)| (EcoleId(e), AppareilId(a)))
        .ok_or_else(|| {
            Erreur::metier(
                "NON_INSTALLE",
                "Ce serveur d'école n'est pas encore installé.",
            )
        })
}

impl Contexte {
    /// Au serveur d'école : vérifie que le compte est actif et que l'appareil appartient à
    /// l'école et n'est pas révoqué (D173).
    pub async fn ouvrir_ecole(
        cx: &mut PgConnection,
        utilisateur_id: UtilisateurId,
        appareil_id: AppareilId,
    ) -> Result<Self, Erreur> {
        let (ecole_id, _) = installation(cx).await?;
        let appareil_actif: Option<bool> = sqlx::query_scalar!(
            "SELECT actif AND deleted_at IS NULL AS \"actif!\" FROM appareil WHERE id = $1 AND ecole_id = $2",
            appareil_id.0,
            ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?;
        if appareil_actif != Some(true) {
            return Err(Erreur::metier(
                "APPAREIL_NON_AUTORISE",
                "L'école ne reconnaît pas cet appareil, ou l'a retiré : le relier de nouveau.",
            ));
        }
        let compte_actif: Option<bool> = sqlx::query_scalar!(
            "SELECT actif FROM utilisateur WHERE id = $1 AND deleted_at IS NULL",
            utilisateur_id.0
        )
        .fetch_optional(&mut *cx)
        .await?;
        match compte_actif {
            None => Err(Erreur::Introuvable { entite: "compte" }),
            Some(false) => Err(Erreur::metier(
                "COMPTE_DESACTIVE",
                "Ce compte a été désactivé. Voir la direction.",
            )),
            Some(true) => Ok(Self {
                ecole_id,
                utilisateur_id,
                appareil_id,
                geste: None,
            }),
        }
    }
}
