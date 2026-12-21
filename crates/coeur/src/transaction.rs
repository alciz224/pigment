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

/// Exécute `service` (un bloc `async` qui fait une transaction complète) et le rejoue, jusqu'à
/// [`ESSAIS`] fois en tout, tant que l'échec est rejouable. Toute autre erreur est rendue
/// aussitôt. S'écrit `rejouer!(async { … }).await`.
///
/// Une macro plutôt qu'une fonction prenant une fermeture asynchrone : avec une fermeture, le
/// compilateur ne prouve pas que la future du service est `Send` pour toute durée de vie, et
/// Axum refuse alors toute route qui appelle un service (E-060). Le bloc est recopié dans la
/// boucle : chaque essai part d'un bloc neuf.
#[macro_export]
macro_rules! rejouer {
    ($service:expr) => {
        async {
            let mut essai = 1;
            loop {
                let resultat: Result<_, $crate::Erreur> = $service.await;
                match resultat {
                    Err(e) if e.est_rejouable() && essai < $crate::transaction::ESSAIS => {
                        $crate::transaction::noter_rejeu(essai);
                        essai += 1;
                    }
                    resultat => break resultat,
                }
            }
        }
    };
}

#[doc(hidden)]
pub fn noter_rejeu(essai: u32) {
    tracing::warn!(
        essai,
        "transaction rejouée après interblocage ou conflit de sérialisation"
    );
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
