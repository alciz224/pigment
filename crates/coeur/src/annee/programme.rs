//! Programme : matières, coefficients, heures, par niveau et par année (D13, D154, D164 ;
//! référence `server/data/programme.py`).

use domaine::annee::Centiemes;
use domaine::enums::TypeSalle;
use domaine::id::{AnneeScolaireId, ProgrammeId};
use sqlx::PgPool;

use super::{annee_ouverte, exiger_cycle_propose, inconnu, niveau, serie};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::transaction::controler_version;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeProgramme {
    /// Code du niveau, ex. « 11E ».
    pub niveau: String,
    /// Code de la série ; vide : la ligne vaut pour toutes les séries du niveau (D13).
    pub serie: Option<String>,
    /// Code de la matière du catalogue national (D164).
    pub matiere: String,
    pub coefficient: String,
    pub heures_semaine: String,
    /// Type de salle exigé par la matière, pour l'emploi du temps.
    pub type_salle: Option<TypeSalle>,
}

fn nombres(coefficient: &str, heures: &str) -> Result<(Centiemes, Centiemes), Erreur> {
    // Un coefficient nul ferait disparaître la matière de la moyenne sans que personne ne
    // le voie (référence).
    Ok((
        Centiemes::lire_positif("coefficient", coefficient)?,
        Centiemes::lire("heures par semaine", heures)?,
    ))
}

/// Pose une matière au programme d'un niveau. Une matière déjà posée pour ce niveau et cette
/// série : `MATIERE_DEJA_AU_PROGRAMME` (BD), on modifie la ligne existante.
pub async fn poser_programme(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeProgramme,
) -> Result<ProgrammeId, Erreur> {
    let (coefficient, heures) = nombres(&d.coefficient, &d.heures_semaine)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("programme.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let n = niveau(&mut tx, &d.niveau).await?;
        exiger_cycle_propose(&mut tx, ctx, n.cycle_id).await?;
        let serie = serie(&mut tx, n.id, d.serie.as_deref(), false).await?;
        let matiere = sqlx::query_scalar!(
            "SELECT id FROM matiere WHERE code = $1 AND actif AND deleted_at IS NULL",
            d.matiere
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("MATIERE_INCONNUE", "Matière", &d.matiere))?;
        let id = ProgrammeId::nouveau();
        sqlx::query!(
            "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, serie_id, matiere_id,
                                    coefficient, heures_semaine, type_salle, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8::int8 / 100.0, $9::int8 / 100.0, $10, $11, $12)",
            id.0,
            ctx.ecole_id.0,
            annee.0,
            n.cycle_id,
            n.id,
            serie,
            matiere,
            coefficient.en_centiemes(),
            heures.en_centiemes(),
            d.type_salle.map(TypeSalle::as_str),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ModificationProgramme {
    pub coefficient: String,
    pub heures_semaine: String,
    pub type_salle: Option<TypeSalle>,
}

/// Un coefficient se corrige ; les bulletins déjà figés ne bougent pas. Renvoie la nouvelle
/// version.
pub async fn modifier_programme(
    pool: &PgPool,
    ctx: &Contexte,
    ligne: ProgrammeId,
    version: i64,
    m: &ModificationProgramme,
) -> Result<i64, Erreur> {
    let (coefficient, heures) = nombres(&m.coefficient, &m.heures_semaine)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("programme.gerer")?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE programme
                SET coefficient = $4::int8 / 100.0, heures_semaine = $5::int8 / 100.0, type_salle = $6,
                    modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version",
            ligne.0,
            ctx.ecole_id.0,
            version,
            coefficient.en_centiemes(),
            heures.en_centiemes(),
            m.type_salle.map(TypeSalle::as_str),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(
            &mut tx,
            "programme",
            "ligne de programme",
            ligne.0,
            ctx.ecole_id,
            u64::from(nouvelle.is_some()),
        )
        .await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}

/// Retire une matière du programme si personne ne l'enseigne : sinon ses notes perdraient
/// leur coefficient (référence `retirer_une_ligne`). La ligne est verrouillée ; une
/// attribution simultanée attend, puis voit la ligne retirée.
pub async fn retirer_programme(
    pool: &PgPool,
    ctx: &Contexte,
    ligne: ProgrammeId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("programme.gerer")?;
        let lue = sqlx::query_scalar!(
            "SELECT version FROM programme WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            ligne.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "ligne de programme",
        })?;
        if lue != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        let attribuee = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM attribution WHERE programme_id = $1 AND deleted_at IS NULL) AS "existe!""#,
            ligne.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if attribuee {
            return Err(Erreur::metier(
                "MATIERE_ATTRIBUEE",
                "Cette matière est confiée à un enseignant dans au moins une classe : retirer d'abord l'attribution.",
            ));
        }
        sqlx::query!(
            "UPDATE programme SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
            ligne.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
