//! Classes et attributions (D14, D15, D16, D177 ; référence `creer_classe`,
//! `renommer_classe`, `attribuer`).

use domaine::id::{AnneeScolaireId, AttributionId, ClasseId, EnseignantId, ProgrammeId, SalleId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::calendrier::calendrier_du_cycle;
use super::{annee_ouverte, exiger_cycle_propose, niveau, serie};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::transaction::controler_version;

/// La salle est une salle de l'école.
async fn exiger_salle(
    cx: &mut PgConnection,
    ctx: &Contexte,
    salle: Option<SalleId>,
) -> Result<(), Erreur> {
    let Some(salle) = salle else { return Ok(()) };
    let existe = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM salle WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL) AS "existe!""#,
        salle.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !existe {
        return Err(Erreur::metier(
            "SALLE_INCONNUE",
            "Cette salle n'est pas une salle de l'école.",
        ));
    }
    Ok(())
}

/// L'enseignant est de l'école et en activité. Sa fiche est verrouillée en partage : un
/// retrait simultané attend la fin de l'opération, puis s'applique.
async fn exiger_enseignant_actif(
    cx: &mut PgConnection,
    ctx: &Contexte,
    enseignant: EnseignantId,
    role: &str,
) -> Result<(), Erreur> {
    let actif = sqlx::query_scalar!(
        "SELECT actif FROM enseignant WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
        enseignant.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    match actif {
        Some(true) => Ok(()),
        Some(false) => Err(Erreur::metier(
            "ENSEIGNANT_INACTIF",
            format!("Ce {role} n'est plus en activité dans l'école."),
        )),
        None => Err(Erreur::metier(
            "ENSEIGNANT_INCONNU",
            format!("Ce {role} n'enseigne pas dans cette école."),
        )),
    }
}

// --- Classes --------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeClasse {
    /// Code du niveau, ex. « 8E ».
    pub niveau: String,
    /// Obligatoire si le niveau a des séries, vide sinon (D16).
    pub serie: Option<String>,
    /// Nom en toutes lettres, unique dans l'année (D177) : voir `lecture::nom_propose`.
    pub nom: String,
    pub salle: Option<SalleId>,
    pub titulaire: Option<EnseignantId>,
}

pub async fn creer_classe(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeClasse,
) -> Result<ClasseId, Erreur> {
    let nom = Texte::nouveau("nom de la classe", &d.nom)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let n = niveau(&mut tx, &d.niveau).await?;
        exiger_cycle_propose(&mut tx, ctx, n.cycle_id).await?;
        if !calendrier_du_cycle(&mut tx, annee.0, n.cycle_id).await? {
            return Err(Erreur::metier(
                "CALENDRIER_MANQUANT",
                "Le découpage de l'année manque pour ce cycle : sans périodes, il n'y aurait ni notes ni bulletins pour cette classe.",
            ));
        }
        let serie = serie(&mut tx, n.id, d.serie.as_deref(), true).await?;
        exiger_salle(&mut tx, ctx, d.salle).await?;
        if let Some(t) = d.titulaire {
            exiger_enseignant_actif(&mut tx, ctx, t, "titulaire").await?;
        }
        let id = ClasseId::nouveau();
        sqlx::query!(
            "INSERT INTO classe (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, serie_id, nom,
                                 salle_id, titulaire_id, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            id.0,
            ctx.ecole_id.0,
            annee.0,
            n.cycle_id,
            n.id,
            serie,
            nom.as_str(),
            d.salle.map(|s| s.0),
            d.titulaire.map(|t| t.0),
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
pub struct ModificationClasse {
    pub nom: String,
    pub salle: Option<SalleId>,
    pub titulaire: Option<EnseignantId>,
}

/// Renommer (« 7e A » → « 7ème Année A »), changer de salle ou de titulaire sans recréer la
/// classe : ses élèves, notes et bulletins la suivent. Renvoie la nouvelle version.
pub async fn modifier_classe(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    version: i64,
    m: &ModificationClasse,
) -> Result<i64, Erreur> {
    let nom = Texte::nouveau("nom de la classe", &m.nom)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        exiger_salle(&mut tx, ctx, m.salle).await?;
        if let Some(t) = m.titulaire {
            exiger_enseignant_actif(&mut tx, ctx, t, "titulaire").await?;
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE classe SET nom = $4, salle_id = $5, titulaire_id = $6, modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version",
            classe.0,
            ctx.ecole_id.0,
            version,
            nom.as_str(),
            m.salle.map(|s| s.0),
            m.titulaire.map(|t| t.0),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(
            &mut tx,
            "classe",
            "classe",
            classe.0,
            ctx.ecole_id,
            u64::from(nouvelle.is_some()),
        )
        .await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}

// --- Attributions ---------------------------------------------------------------------

/// Confie une matière de la classe à un enseignant, ou le remplace (une seule attribution par
/// matière et par classe, D15) : l'historique reste, chaque évaluation gardant son auteur.
pub async fn attribuer(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    ligne: ProgrammeId,
    enseignant: EnseignantId,
) -> Result<AttributionId, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let c = sqlx::query!(
            "SELECT annee_scolaire_id, niveau_id, serie_id FROM classe
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        annee_ouverte(&mut tx, ctx, c.annee_scolaire_id).await?;
        // La ligne est verrouillée en partage : un retrait simultané du programme attend.
        let p = sqlx::query!(
            "SELECT annee_scolaire_id, niveau_id, serie_id FROM programme
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
            ligne.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "ligne de programme",
        })?;
        if p.annee_scolaire_id != c.annee_scolaire_id {
            return Err(Erreur::metier(
                "PROGRAMME_AUTRE_ANNEE",
                "Ce programme n'est pas celui de l'année de la classe.",
            ));
        }
        if p.niveau_id != c.niveau_id {
            return Err(Erreur::metier(
                "PROGRAMME_AUTRE_NIVEAU",
                "Ce programme n'est pas celui du niveau de la classe.",
            ));
        }
        if p.serie_id.is_some() && p.serie_id != c.serie_id {
            return Err(Erreur::metier(
                "PROGRAMME_AUTRE_SERIE",
                "Cette ligne de programme est celle d'une autre série.",
            ));
        }
        exiger_enseignant_actif(&mut tx, ctx, enseignant, "enseignant").await?;
        // Remplacement : la ligne existante change d'enseignant ; deux attributions
        // simultanées de la même matière n'en créent qu'une.
        let id: Uuid = sqlx::query_scalar!(
            "INSERT INTO attribution (id, ecole_id, annee_scolaire_id, niveau_id, classe_id, programme_id,
                                      enseignant_id, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (classe_id, programme_id) WHERE deleted_at IS NULL DO UPDATE
                SET enseignant_id = EXCLUDED.enseignant_id, modifie_par = EXCLUDED.modifie_par,
                    appareil_id = EXCLUDED.appareil_id
             RETURNING id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            c.annee_scolaire_id,
            c.niveau_id,
            classe.0,
            ligne.0,
            enseignant.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(AttributionId(id))
    })
    .await
}

/// La matière n'a plus d'enseignant dans la classe (suppression logique, jamais physique).
pub async fn retirer_attribution(
    pool: &PgPool,
    ctx: &Contexte,
    attribution: AttributionId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let n = sqlx::query!(
            "UPDATE attribution SET deleted_at = now(), modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL",
            attribution.0,
            ctx.ecole_id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        controler_version(
            &mut tx,
            "attribution",
            "attribution",
            attribution.0,
            ctx.ecole_id,
            n,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
