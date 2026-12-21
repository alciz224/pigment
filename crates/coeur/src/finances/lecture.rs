//! Lectures du paramétrage financier (F1).

use domaine::enums::CategorieFrais;
use domaine::finances::Echeance;
use domaine::id::{AnneeScolaireId, TarifId, TypeFraisId};
use sqlx::{PgConnection, PgPool};

use super::ModeAccepte;
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

/// Lire le paramétrage : qui paramètre, gère les frais, encaisse ou suit les impayés.
pub(super) async fn exiger_lecture(cx: &mut PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    for p in ["finance.parametrer", "frais.gerer", "paiement.encaisser"] {
        if d.exiger(p).is_ok() {
            return Ok(());
        }
    }
    d.exiger("impaye.consulter")
}

pub(super) async fn modes_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<Vec<ModeAccepte>, Erreur> {
    Ok(sqlx::query_as!(
        ModeAccepte,
        "SELECT m.code, m.libelle, m.reference_obligatoire
           FROM ecole_mode_paiement e JOIN mode_paiement m ON m.id = e.mode_paiement_id
          WHERE e.ecole_id = $1 AND e.deleted_at IS NULL
          ORDER BY m.code",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// Les modes de paiement que l'école accepte.
pub async fn modes_acceptes(pool: &PgPool, ctx: &Contexte) -> Result<Vec<ModeAccepte>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecture(&mut cx, ctx).await?;
    modes_de(&mut cx, ctx).await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TypeFraisVue {
    pub id: TypeFraisId,
    pub version: i64,
    pub code: String,
    pub libelle: String,
    pub categorie: CategorieFrais,
    pub obligatoire: bool,
    pub actif: bool,
}

/// Les types de frais de l'école, actifs d'abord, par libellé.
pub async fn types_de_frais(pool: &PgPool, ctx: &Contexte) -> Result<Vec<TypeFraisVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecture(&mut cx, ctx).await?;
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT id, version, code, libelle, categorie, obligatoire, actif FROM type_frais
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY actif DESC, libelle, code",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.push(TypeFraisVue {
            id: TypeFraisId(r.id),
            version: r.version,
            code: r.code,
            libelle: r.libelle,
            categorie: r.categorie.parse()?,
            obligatoire: r.obligatoire,
            actif: r.actif,
        });
    }
    Ok(v)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TarifVue {
    pub id: TarifId,
    pub version: i64,
    pub type_frais: String,
    pub libelle: String,
    pub categorie: CategorieFrais,
    pub obligatoire: bool,
    /// Code du cycle ou du niveau ; aucun des deux : toute l'école.
    pub cycle: Option<String>,
    pub niveau: Option<String>,
    pub montant: i64,
    pub echeances: Vec<Echeance>,
    /// Sans échéancier, dû en une fois en fin d'année : à signaler (D-032 point 1).
    pub sans_echeancier: bool,
}

/// Les tarifs de l'année avec leurs échéanciers ; par type de frais, puis de l'école au
/// niveau.
pub async fn tarifs(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<TarifVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecture(&mut cx, ctx).await?;
    let mut v = Vec::new();
    for r in sqlx::query!(
        r#"SELECT t.id, t.version, f.code, f.libelle, f.categorie, f.obligatoire,
                  c.code AS "cycle?", n.code AS "niveau?", t.montant
             FROM tarif t
             JOIN type_frais f ON f.id = t.type_frais_id
             LEFT JOIN cycle c ON c.id = t.cycle_id
             LEFT JOIN niveau n ON n.id = t.niveau_id
            WHERE t.annee_scolaire_id = $1 AND t.ecole_id = $2 AND t.deleted_at IS NULL
            ORDER BY f.libelle, f.code, (t.niveau_id IS NOT NULL), (t.cycle_id IS NOT NULL),
                     c.ordre, n.ordre, t.id"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let echeances = super::echeances_de(&mut cx, r.id).await?;
        v.push(TarifVue {
            id: TarifId(r.id),
            version: r.version,
            type_frais: r.code,
            libelle: r.libelle,
            categorie: r.categorie.parse()?,
            obligatoire: r.obligatoire,
            cycle: r.cycle,
            niveau: r.niveau,
            montant: r.montant,
            sans_echeancier: echeances.is_empty(),
            echeances,
        });
    }
    Ok(v)
}
