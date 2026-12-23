//! Calendriers et périodes (D11, D12, D40, D42, D158 ; référence `ouvrir_calendrier`,
//! `poser_periode`).

use domaine::annee::{Centiemes, PeriodePosee, peut_poser_periode};
use domaine::id::{AnneeScolaireId, CalendrierId, CalendrierPeriodeId};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::{annee_ouverte, exiger_cycle_propose, inconnu};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;

/// 20 est la base la plus répandue ; c'est ce que propose une école neuve (référence).
pub const BASE_NOTATION_PAR_DEFAUT: Centiemes = Centiemes::entier(20);

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeCalendrier {
    /// Code du cycle, ex. « PRIMAIRE ».
    pub cycle: String,
    /// « TRIMESTRIEL » ou « SEMESTRIEL ».
    pub type_periode: String,
    /// Note maximale de référence (10, 20…). Vide : celle du même cycle l'année précédente,
    /// sinon 20 (D40).
    pub base_notation: Option<String>,
    /// Le rang est toujours calculé ; l'imprimer sur le bulletin se règle par cycle (D158).
    pub afficher_rang: bool,
}

pub async fn ouvrir_calendrier(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeCalendrier,
) -> Result<CalendrierId, Erreur> {
    let base = d
        .base_notation
        .as_deref()
        .map(|b| Centiemes::lire_positif("base de notation", b))
        .transpose()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("calendrier.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let cycle = sqlx::query_scalar!(
            "SELECT id FROM cycle WHERE code = $1 AND actif AND deleted_at IS NULL",
            d.cycle
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("CYCLE_INCONNU", "Cycle", &d.cycle))?;
        exiger_cycle_propose(&mut tx, ctx, cycle).await?;
        let type_periode = sqlx::query_scalar!(
            "SELECT id FROM type_periode WHERE code = $1 AND actif AND deleted_at IS NULL",
            d.type_periode
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("TYPE_PERIODE_INCONNU", "Découpage", &d.type_periode))?;
        let base = match base {
            Some(b) => b,
            None => sqlx::query_scalar!(
                r#"SELECT (c.base_notation * 100)::int8 AS "base!" FROM calendrier c
                     JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                    WHERE c.ecole_id = $1 AND c.cycle_id = $2 AND c.annee_scolaire_id <> $3
                      AND c.deleted_at IS NULL
                    ORDER BY a.date_debut DESC LIMIT 1"#,
                ctx.ecole_id.0,
                cycle,
                annee.0
            )
            .fetch_optional(&mut *tx)
            .await?
            .map_or(BASE_NOTATION_PAR_DEFAUT, Centiemes::depuis_centiemes),
        };
        let id = CalendrierId::nouveau();
        sqlx::query!(
            "INSERT INTO calendrier (id, ecole_id, annee_scolaire_id, cycle_id, type_periode_id,
                                     base_notation, afficher_rang, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6::int8 / 100.0, $7, $8, $9)",
            id.0,
            ctx.ecole_id.0,
            annee.0,
            cycle,
            type_periode,
            base.en_centiemes(),
            d.afficher_rang,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        // D-021 : les poids des types d'évaluation suivent, comme la base de notation.
        crate::evaluation::reconduire_ponderations(&mut tx, ctx, id.0, annee.0, cycle).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandePeriode {
    /// Code de la période, ex. « T1 », « S2 ».
    pub periode: String,
    pub date_debut: Date,
    pub date_fin: Date,
    /// Poids dans la moyenne annuelle (D42). Vide : 1.
    pub poids: Option<String>,
}

/// Pose une période datée. Le calendrier est verrouillé pendant le contrôle de l'ordre des
/// périodes, que la base ne sait pas vérifier sur plusieurs lignes.
pub async fn poser_periode(
    pool: &PgPool,
    ctx: &Contexte,
    calendrier: CalendrierId,
    d: &DemandePeriode,
) -> Result<CalendrierPeriodeId, Erreur> {
    let poids = d
        .poids
        .as_deref()
        .map(|p| Centiemes::lire_positif("poids dans la moyenne annuelle", p))
        .transpose()?
        .unwrap_or(Centiemes::entier(1));
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("calendrier.gerer")?;
        let c = sqlx::query!(
            "SELECT annee_scolaire_id, type_periode_id FROM calendrier
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            calendrier.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "calendrier",
        })?;
        let annee = annee_ouverte(&mut tx, ctx, c.annee_scolaire_id).await?;
        let p = sqlx::query!(
            "SELECT id, type_periode_id, ordre FROM periode WHERE code = $1 AND actif AND deleted_at IS NULL",
            d.periode
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("PERIODE_INCONNUE", "Période", &d.periode))?;
        if p.type_periode_id != c.type_periode_id {
            return Err(Erreur::metier(
                "PERIODE_AUTRE_DECOUPAGE",
                "Cette période n'appartient pas au découpage choisi : pas de semestre dans un calendrier trimestriel.",
            ));
        }
        let existantes: Vec<PeriodePosee> = sqlx::query!(
            "SELECT p.code, p.ordre, cp.date_debut, cp.date_fin
               FROM calendrier_periode cp JOIN periode p ON p.id = cp.periode_id
              WHERE cp.calendrier_id = $1 AND cp.deleted_at IS NULL",
            calendrier.0
        )
        .map(|r| PeriodePosee {
            code: r.code,
            ordre: r.ordre,
            debut: r.date_debut,
            fin: r.date_fin,
        })
        .fetch_all(&mut *tx)
        .await?;
        let nouvelle = PeriodePosee {
            code: d.periode.clone(),
            ordre: p.ordre,
            debut: d.date_debut,
            fin: d.date_fin,
        };
        if existantes.iter().any(|e| e.code == nouvelle.code) {
            return Err(Erreur::metier(
                "PERIODE_DEJA_POSEE",
                "Cette période est déjà posée dans ce calendrier.",
            ));
        }
        peut_poser_periode(&nouvelle, (annee.debut, annee.fin), &existantes)?;
        let id = CalendrierPeriodeId::nouveau();
        sqlx::query!(
            "INSERT INTO calendrier_periode (id, ecole_id, annee_scolaire_id, calendrier_id, periode_id,
                                             type_periode_id, date_debut, date_fin, poids_moyenne_annuelle,
                                             modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::int8 / 100.0, $10, $11)",
            id.0,
            ctx.ecole_id.0,
            c.annee_scolaire_id,
            calendrier.0,
            p.id,
            p.type_periode_id,
            d.date_debut,
            d.date_fin,
            poids.en_centiemes(),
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

/// Utilisé par les classes : un calendrier existe pour ce cycle dans l'année.
pub(crate) async fn calendrier_du_cycle(
    cx: &mut sqlx::PgConnection,
    annee: Uuid,
    cycle: Uuid,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM calendrier
                           WHERE annee_scolaire_id = $1 AND cycle_id = $2 AND deleted_at IS NULL) AS "existe!""#,
        annee,
        cycle
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Supprime un calendrier ouvert par erreur, avec ses périodes et ses pondérations (D-052).
/// Refusé s'il porte des classes, des évaluations ou des bulletins (`CALENDRIER_UTILISE`,
/// gardé par la base) ; année ouverte ; verrou optimiste.
pub async fn supprimer_calendrier(
    pool: &PgPool,
    ctx: &Contexte,
    id: CalendrierId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("calendrier.gerer")?;
        let c = sqlx::query!(
            "SELECT annee_scolaire_id, version FROM calendrier
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "calendrier",
        })?;
        if c.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        annee_ouverte(&mut tx, ctx, c.annee_scolaire_id).await?;
        sqlx::query!(
            "UPDATE calendrier SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        for table in ["calendrier_periode", "ponderation"] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET deleted_at = now(), modifie_par = $2, appareil_id = $3
                  WHERE calendrier_id = $1 AND deleted_at IS NULL"
            )))
            .bind(id.0)
            .bind(ctx.utilisateur_id.0)
            .bind(ctx.appareil_id.0)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}
