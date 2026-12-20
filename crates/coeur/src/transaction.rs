//! Outils communs aux services : rejeu automatique et verrou optimiste (ARCHITECTURE.md § 3.2).

use domaine::id::EcoleId;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;

/// Nombre d'essais d'un service quand PostgreSQL demande de rejouer la transaction.
pub const ESSAIS: u32 = 3;

impl Erreur {
    /// Vrai si l'erreur vient d'un interblocage ou d'un échec de sérialisation (`40P01`,
    /// `40001`) : la transaction, annulée par PostgreSQL, peut être rejouée telle quelle.
    pub fn est_rejouable(&self) -> bool {
        match self {
            Erreur::Technique { source, .. } => source
                .downcast_ref::<sqlx::Error>()
                .is_some_and(crate::erreur::est_rejouable),
            _ => false,
        }
    }
}

/// Exécute `service` (une transaction complète) et le rejoue, jusqu'à [`ESSAIS`] fois en tout,
/// tant que l'échec est rejouable. Toute autre erreur est rendue aussitôt.
pub async fn rejouer<T>(mut service: impl AsyncFnMut() -> Result<T, Erreur>) -> Result<T, Erreur> {
    let mut essai = 1;
    loop {
        match service().await {
            Err(e) if e.est_rejouable() && essai < ESSAIS => {
                tracing::warn!(
                    essai,
                    "transaction rejouée après interblocage ou conflit de sérialisation"
                );
                essai += 1;
            }
            resultat => return resultat,
        }
    }
}

/// Après un `UPDATE … WHERE id = … AND ecole_id = … AND version = …` : aucune ligne touchée
/// veut dire soit que la fiche n'existe pas dans l'école, soit qu'elle a changé depuis sa lecture.
/// `table` est une constante du code appelant, jamais une donnée reçue.
pub(crate) async fn controler_version(
    cx: &mut PgConnection,
    table: &'static str,
    entite: &'static str,
    id: Uuid,
    ecole: EcoleId,
    lignes_modifiees: u64,
) -> Result<(), Erreur> {
    if lignes_modifiees == 1 {
        return Ok(());
    }
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL)"
    );
    let existe: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(ecole.0)
        .fetch_one(&mut *cx)
        .await?;
    Err(if existe {
        Erreur::modifiee_entre_temps()
    } else {
        Erreur::Introuvable { entite }
    })
}
