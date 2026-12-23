//! Lecture du journal des modifications (D37, ARCHITECTURE.md § 6).
//!
//! Le numéro `seq` est attribué au moment de la validation, sous verrou : l'ordre des
//! numéros est l'ordre des validations. Un lecteur qui demande « tout depuis N » ne peut
//! donc rien sauter. Une ligne encore sans numéro appartient à une transaction en cours
//! et reste invisible aux autres transactions.

use sqlx::PgExecutor;
use uuid::Uuid;

/// Une modification enregistrée dans le journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modification {
    pub seq: i64,
    pub table_nom: String,
    pub ligne_id: Uuid,
    pub version: i64,
}

/// Les modifications validées après le numéro `depuis`, dans l'ordre, au plus `limite`.
/// Une entrée dépassée par une entrée plus récente de la même ligne est sautée : l'état actuel
/// de la ligne part à son dernier numéro, une seule fois (D-053 ; une remise à zéro ne relit
/// plus chaque modification passée).
pub async fn depuis(
    executeur: impl PgExecutor<'_>,
    depuis: i64,
    limite: i64,
) -> Result<Vec<Modification>, crate::Erreur> {
    // `seq` est vide tant que la transaction n'est pas validée ; filtré ici, il est renseigné.
    let lignes = sqlx::query_as!(
        Modification,
        r#"SELECT seq AS "seq!", table_nom, ligne_id, version
             FROM journal_modification j
            WHERE seq > $1
              AND NOT EXISTS (SELECT 1 FROM journal_modification k
                               WHERE k.table_nom = j.table_nom AND k.ligne_id = j.ligne_id
                                 AND k.seq > j.seq)
            ORDER BY seq
            LIMIT $2"#,
        depuis,
        limite
    )
    .fetch_all(executeur)
    .await?;
    Ok(lignes)
}

/// Le plus grand numéro attribué. Zéro pour une base neuve.
pub async fn dernier_numero(executeur: impl PgExecutor<'_>) -> Result<i64, crate::Erreur> {
    let n: Option<i64> = sqlx::query_scalar!("SELECT max(seq) FROM journal_modification")
        .fetch_one(executeur)
        .await?;
    Ok(n.unwrap_or(0))
}
