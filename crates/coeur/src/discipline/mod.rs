//! Discipline (T7 D1 ; référence section 16, D112 à D117, D120, D122 ; D-042).
//!
//! - [`mod@self`] : types de faute et de sanction de l'école (`discipline.parametrer`).
//! - [`incidents`] : signaler un fait, ses élèves impliqués, le classer.
//! - [`sanctions`] : conseil de discipline, prononcer, informer le tuteur, annuler.
//! - [`lecture`] : registre de l'école, dossier d'un élève, sanctions à suivre.
//!
//! Aucune sanction n'est automatique (D112) : l'application signale, une personne décide.

pub mod conduite;
pub mod incidents;
pub mod lecture;
pub mod sanctions;
pub mod seuils;

use domaine::discipline::{PARAMETRER, fautes_proposees, sanctions_proposees};
use domaine::enums::{CategorieFaute, GraviteFaute, NatureSanction};
use domaine::finances::code_de_frais;
use domaine::id::{TypeFauteId, TypeSanctionId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::acces::droits;
use crate::contexte::Contexte;
use crate::{Erreur, rejouer};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeTypeFaute {
    pub code: String,
    pub libelle: String,
    pub categorie: CategorieFaute,
    pub gravite: GraviteFaute,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeTypeSanction {
    pub code: String,
    pub libelle: String,
    pub nature: NatureSanction,
    /// Jours de cours au plus, pour une exclusion temporaire.
    #[serde(default)]
    pub duree_max_jours: Option<i16>,
    /// Absent : selon la nature (un avertissement oral reste à l'école, D120).
    #[serde(default)]
    pub visible_portail: Option<bool>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TypeFauteVue {
    pub id: TypeFauteId,
    pub code: String,
    pub libelle: String,
    pub categorie: CategorieFaute,
    pub gravite: GraviteFaute,
    pub actif: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TypeSanctionVue {
    pub id: TypeSanctionId,
    pub code: String,
    pub libelle: String,
    pub nature: NatureSanction,
    pub niveau: domaine::discipline::Niveau,
    pub duree_max_jours: Option<i16>,
    pub visible_portail: bool,
    pub actif: bool,
}

fn code(c: &str) -> Result<String, Erreur> {
    code_de_frais(c).map_err(|_| {
        Erreur::validation(
            "FORMAT_INVALIDE",
            "Le code : lettres sans accent, chiffres ou « _ », 20 au plus (ex. BAGARRE).",
        )
    })
}

async fn ecrire_faute(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeTypeFaute,
) -> Result<TypeFauteId, Erreur> {
    let code = code(&d.code)?;
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    let id = sqlx::query_scalar!(
        "INSERT INTO type_faute (id, ecole_id, code, libelle, categorie, gravite, modifie_par,
                                 appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (ecole_id, code) WHERE deleted_at IS NULL
           DO UPDATE SET libelle = EXCLUDED.libelle, categorie = EXCLUDED.categorie,
                         gravite = EXCLUDED.gravite, actif = true,
                         modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
         RETURNING id",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        code,
        libelle.as_str(),
        d.categorie.as_str(),
        d.gravite.as_str(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(TypeFauteId(id))
}

async fn ecrire_sanction(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeTypeSanction,
) -> Result<TypeSanctionId, Erreur> {
    let code = code(&d.code)?;
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    let visible = d
        .visible_portail
        .unwrap_or_else(|| d.nature.visible_par_defaut());
    let id = sqlx::query_scalar!(
        "INSERT INTO type_sanction (id, ecole_id, code, libelle, nature, duree_max_jours,
                                    visible_portail, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (ecole_id, code) WHERE deleted_at IS NULL
           DO UPDATE SET libelle = EXCLUDED.libelle, nature = EXCLUDED.nature,
                         duree_max_jours = EXCLUDED.duree_max_jours,
                         visible_portail = EXCLUDED.visible_portail, actif = true,
                         modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
         RETURNING id",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        code,
        libelle.as_str(),
        d.nature.as_str(),
        d.duree_max_jours,
        visible,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(TypeSanctionId(id))
}

/// Déclare un type de faute (D113) ; redéclarer un code corrige la fiche et la réactive.
pub async fn declarer_type_faute(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTypeFaute,
) -> Result<TypeFauteId, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let id = ecrire_faute(&mut tx, ctx, d).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Déclare un type de sanction (D115). **Une nature déjà employée ne change pas** : les
/// sanctions prononcées gardent leur niveau (`NATURE_EMPLOYEE`).
pub async fn declarer_type_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTypeSanction,
) -> Result<TypeSanctionId, Erreur> {
    let c = code(&d.code)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let employee = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM type_sanction t JOIN sanction s ON s.type_sanction_id = t.id
                               WHERE t.ecole_id = $1 AND t.code = $2 AND t.nature <> $3
                                 AND t.deleted_at IS NULL) AS "oui!""#,
            ctx.ecole_id.0,
            c,
            d.nature.as_str()
        )
        .fetch_one(&mut *tx)
        .await?;
        if employee {
            return Err(Erreur::metier(
                "NATURE_EMPLOYEE",
                "Des sanctions de ce type sont déjà prononcées : sa nature ne change plus. Créer un autre type.",
            ));
        }
        let id = ecrire_sanction(&mut tx, ctx, d).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Désactive un type de faute ou de sanction : ce qui a été noté avec lui reste.
pub async fn retirer_type(
    pool: &PgPool,
    ctx: &Contexte,
    sanction: bool,
    code_type: &str,
) -> Result<(), Erreur> {
    let c = code(code_type)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let n = if sanction {
            sqlx::query!(
                "UPDATE type_sanction SET actif = false, modifie_par = $3, appareil_id = $4
                  WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
                ctx.ecole_id.0,
                c,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?
        } else {
            sqlx::query!(
                "UPDATE type_faute SET actif = false, modifie_par = $3, appareil_id = $4
                  WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
                ctx.ecole_id.0,
                c,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?
        }
        .rows_affected();
        if n == 0 {
            return Err(Erreur::Introuvable { entite: "type" });
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// **[AMÉLIORATION]** Prend d'un coup les types proposés que l'école n'a pas encore (aucun
/// de ses types n'est touché). Rend le nombre de types ajoutés.
pub async fn adopter_types_proposes(pool: &PgPool, ctx: &Contexte) -> Result<u64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let mut n = 0;
        for (code, libelle, categorie, gravite) in fautes_proposees() {
            n += sqlx::query!(
                "INSERT INTO type_faute (id, ecole_id, code, libelle, categorie, gravite,
                                         modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT (ecole_id, code) WHERE deleted_at IS NULL DO NOTHING",
                Uuid::now_v7(),
                ctx.ecole_id.0,
                code,
                libelle,
                categorie.as_str(),
                gravite.as_str(),
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        for (code, libelle, nature, duree) in sanctions_proposees() {
            n += sqlx::query!(
                "INSERT INTO type_sanction (id, ecole_id, code, libelle, nature, duree_max_jours,
                                            visible_portail, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                 ON CONFLICT (ecole_id, code) WHERE deleted_at IS NULL DO NOTHING",
                Uuid::now_v7(),
                ctx.ecole_id.0,
                code,
                libelle,
                nature.as_str(),
                duree,
                nature.visible_par_defaut(),
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        tx.commit().await?;
        Ok(n)
    })
    .await
}

/// Les types de l'école, lisibles par qui signale, sanctionne, consulte ou paramètre.
pub async fn types_de_faute(pool: &PgPool, ctx: &Contexte) -> Result<Vec<TypeFauteVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    lecture::exiger_un_droit(&mut cx, ctx).await?;
    sqlx::query!(
        "SELECT id, code, libelle, categorie, gravite, actif FROM type_faute
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY actif DESC, libelle, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(TypeFauteVue {
            id: TypeFauteId(r.id),
            code: r.code,
            libelle: r.libelle,
            categorie: r.categorie.parse()?,
            gravite: r.gravite.parse()?,
            actif: r.actif,
        })
    })
    .collect()
}

pub async fn types_de_sanction(
    pool: &PgPool,
    ctx: &Contexte,
) -> Result<Vec<TypeSanctionVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    lecture::exiger_un_droit(&mut cx, ctx).await?;
    sqlx::query!(
        "SELECT id, code, libelle, nature, duree_max_jours, visible_portail, actif
           FROM type_sanction
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY actif DESC, libelle, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let nature: NatureSanction = r.nature.parse()?;
        Ok(TypeSanctionVue {
            id: TypeSanctionId(r.id),
            code: r.code,
            libelle: r.libelle,
            nature,
            niveau: nature.niveau(),
            duree_max_jours: r.duree_max_jours,
            visible_portail: r.visible_portail,
            actif: r.actif,
        })
    })
    .collect()
}
