//! Doublons et fusion, portée école (D91 à D95bis ; SERVICES.md, sous-étape S3).
//!
//! Le logiciel propose, une personne décide (D94). L'école ne réunit que deux fiches qu'elle
//! seule connaît (D92) ; une fiche à matricule national, ou inscrite ailleurs, revient à
//! l'administrateur de la plateforme (D91).

use std::collections::BTreeMap;

use domaine::doublons::{Fiche, Ressemblance, chercher_les_doublons, comparer};
use domaine::enums::{NiveauDoublon, StatutDoublon};
use domaine::id::{DoublonId, EleveId};
use domaine::scolarite::Avertissement;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

pub use super::fusion::{DemandeFusion, Fusion, fusionner_eleves};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;

pub(crate) const PERMISSION: &str = "eleve.fusionner_local";

/// Une paire de fiches à examiner.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PaireAExaminer {
    pub doublon: DoublonId,
    pub eleve_a: EleveId,
    pub eleve_b: EleveId,
    pub niveau: NiveauDoublon,
    pub criteres: Vec<String>,
}

/// Les fiches des élèves connus de l'école (une inscription au moins, toute année) : celles d'un
/// nom, ou celles qui partagent le leur avec une autre fiche. Les autres ne peuvent pas être en
/// double : inutile de relire toute l'école.
async fn fiches_du_meme_nom(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nom_recherche: Option<&str>,
) -> Result<Vec<Fiche>, Erreur> {
    Ok(sqlx::query!(
        "WITH d_ici AS (
             SELECT e.id, e.nom_recherche FROM eleve e
              WHERE e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL
                AND ($2::text IS NULL OR e.nom_recherche = $2)
                AND EXISTS (SELECT 1 FROM inscription i
                             WHERE i.eleve_id = e.id AND i.ecole_id = $1 AND i.deleted_at IS NULL))
         SELECT e.id, e.nom, e.prenom, e.date_naissance, e.lieu_naissance, e.nom_pere, e.nom_mere
           FROM d_ici d JOIN eleve e ON e.id = d.id
          WHERE $2::text IS NOT NULL
             OR d.nom_recherche IN (SELECT nom_recherche FROM d_ici
                                     GROUP BY nom_recherche HAVING count(*) > 1)
          ORDER BY e.id",
        ctx.ecole_id.0,
        nom_recherche
    )
    .map(|r| Fiche {
        eleve: r.id,
        nom: r.nom,
        prenom: r.prenom,
        date_naissance: r.date_naissance,
        lieu_naissance: r.lieu_naissance,
        nom_pere: r.nom_pere,
        nom_mere: r.nom_mere,
        ..Fiche::default()
    })
    .fetch_all(&mut *cx)
    .await?)
}

/// Les paires de fiches qui se ressemblent et que personne n'a tranchées, telles qu'elles sont
/// aujourd'hui. Rien n'est écrit.
pub(crate) async fn paires_a_trancher(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<Vec<(Uuid, Uuid, Ressemblance)>, Erreur> {
    let fiches = fiches_du_meme_nom(cx, ctx, None).await?;
    let ecartees: BTreeMap<(Uuid, Uuid), Vec<String>> = sqlx::query!(
        "SELECT eleve_a_id, eleve_b_id, criteres FROM doublon_potentiel
          WHERE ecole_id = $1 AND statut = 'ecarte' AND deleted_at IS NULL",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let criteres = serde_json::from_value(r.criteres).unwrap_or_default();
        ((r.eleve_a_id, r.eleve_b_id), criteres)
    })
    .collect();
    Ok(chercher_les_doublons(&fiches, &ecartees))
}

/// Complément de `inscrire` : un nouvel élève qui ressemble à un élève de l'école. Avertit
/// seulement ; c'est l'école qui juge.
pub(crate) async fn avertir_si_doublon(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nouveau: &Fiche,
    nom_recherche: &str,
) -> Result<Option<Avertissement>, Erreur> {
    let mut proches = Vec::new();
    for f in fiches_du_meme_nom(cx, ctx, Some(nom_recherche)).await? {
        if f.eleve != nouveau.eleve && comparer(nouveau, &f).is_some() {
            proches.push(f.eleve);
        }
    }
    if proches.is_empty() {
        return Ok(None);
    }
    let matricules = sqlx::query_scalar!(
        "SELECT matricule FROM matricule_ecole
          WHERE ecole_id = $1 AND eleve_id = ANY($2) AND deleted_at IS NULL ORDER BY matricule",
        ctx.ecole_id.0,
        &proches
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(Some(Avertissement {
        code: "DOUBLON_POSSIBLE",
        message: format!(
            "Cet élève ressemble à un élève déjà connu de l'école (matricule {}) : vérifier qu'il ne s'agit pas du même enfant.",
            matricules.join(", ")
        ),
    }))
}

// --- Rechercher -----------------------------------------------------------------------

/// Compare les élèves de l'école, écrit les paires nouvelles et rend les paires à examiner, les
/// quasi certaines d'abord. Une paire fusionnée ne revient jamais ; une paire écartée, seulement
/// si l'état civil a changé et qu'un élément de plus concorde. Une paire à examiner qui ne se
/// ressemble plus (fiche corrigée, inscription annulée) est retirée.
pub async fn rechercher_doublons(
    pool: &PgPool,
    ctx: &Contexte,
) -> Result<Vec<PaireAExaminer>, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PERMISSION)?;
        let trouvees = paires_a_trancher(&mut tx, ctx).await?;
        let (a, b): (Vec<Uuid>, Vec<Uuid>) = trouvees.iter().map(|(a, b, _)| (*a, *b)).unzip();
        sqlx::query!(
            "UPDATE doublon_potentiel d SET deleted_at = now(), modifie_par = $4, appareil_id = $5
              WHERE d.ecole_id = $1 AND d.statut = 'a_examiner' AND d.deleted_at IS NULL
                AND NOT EXISTS (SELECT 1 FROM unnest($2::uuid[], $3::uuid[]) AS t (a, b)
                                 WHERE t.a = d.eleve_a_id AND t.b = d.eleve_b_id)",
            ctx.ecole_id.0,
            &a,
            &b,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let mut paires = Vec::with_capacity(trouvees.len());
        for (a, b, r) in trouvees {
            let criteres = serde_json::json!(r.criteres);
            // Deux recherches simultanées : l'index unique fait attendre la seconde, qui met à
            // jour la ligne de la première au lieu d'en écrire une autre. Une paire écartée
            // n'arrive ici que si un élément de plus concorde : elle est de nouveau à examiner.
            let ligne = sqlx::query!(
                "INSERT INTO doublon_potentiel (id, eleve_a_id, eleve_b_id, niveau, criteres, portee,
                                                ecole_id, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, 'ecole', $6, $7, $8)
                 ON CONFLICT (eleve_a_id, eleve_b_id, ecole_id) WHERE deleted_at IS NULL
                   DO UPDATE SET niveau = EXCLUDED.niveau, criteres = EXCLUDED.criteres,
                                 statut = 'a_examiner', examine_par = NULL, examine_le = NULL,
                                 modifie_par = EXCLUDED.modifie_par,
                                 appareil_id = EXCLUDED.appareil_id
                   WHERE doublon_potentiel.statut <> 'fusionne'
                     AND (doublon_potentiel.niveau, doublon_potentiel.criteres)
                         IS DISTINCT FROM (EXCLUDED.niveau, EXCLUDED.criteres)
                 RETURNING id",
                Uuid::now_v7(),
                a,
                b,
                r.niveau.as_str(),
                criteres,
                ctx.ecole_id.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .fetch_optional(&mut *tx)
            .await?;
            let id = match ligne {
                Some(l) => l.id,
                // Rien d'écrit : la paire existe, inchangée (ou tranchée entre-temps par une
                // autre personne : elle sort de la liste).
                None => {
                    match sqlx::query_scalar!(
                        "SELECT id FROM doublon_potentiel
                          WHERE eleve_a_id = $1 AND eleve_b_id = $2 AND ecole_id = $3
                            AND statut = 'a_examiner' AND deleted_at IS NULL",
                        a,
                        b,
                        ctx.ecole_id.0
                    )
                    .fetch_optional(&mut *tx)
                    .await?
                    {
                        Some(id) => id,
                        None => continue,
                    }
                }
            };
            paires.push(PaireAExaminer {
                doublon: DoublonId(id),
                eleve_a: EleveId(a),
                eleve_b: EleveId(b),
                niveau: r.niveau,
                criteres: r.criteres.iter().map(|c| (*c).to_owned()).collect(),
            });
        }
        tx.commit().await?;
        paires.sort_by_key(|p| (p.niveau != NiveauDoublon::QuasiCertain, p.eleve_a.0, p.eleve_b.0));
        Ok(paires)
    })
    .await
}

// --- Écarter --------------------------------------------------------------------------

/// Deux enfants différents : la paire ne sera plus proposée.
pub async fn ecarter_doublon(
    pool: &PgPool,
    ctx: &Contexte,
    doublon: DoublonId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PERMISSION)?;
        let statut = statut_verrouille(&mut tx, ctx, doublon).await?;
        exiger_a_examiner(statut)?;
        sqlx::query!(
            "UPDATE doublon_potentiel SET statut = 'ecarte', examine_par = $2, examine_le = now(),
                    modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            doublon.0,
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

pub(super) async fn statut_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    doublon: DoublonId,
) -> Result<StatutDoublon, Erreur> {
    let s = sqlx::query_scalar!(
        "SELECT statut FROM doublon_potentiel
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        doublon.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "doublon" })?;
    Ok(s.parse()?)
}

pub(super) fn exiger_a_examiner(s: StatutDoublon) -> Result<(), Erreur> {
    if s != StatutDoublon::AExaminer {
        return Err(Erreur::metier(
            "DOUBLON_DEJA_TRANCHE",
            "Cette paire a déjà été tranchée (fusionnée ou écartée).",
        ));
    }
    Ok(())
}
