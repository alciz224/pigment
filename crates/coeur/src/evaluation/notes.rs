//! Saisie des notes d'une évaluation (D27, D31, D32, D53, D54 ; référence `data/evaluation.py`
//! `saisir`) : on écrit ce qui est bon et on rend les autres lignes avec leur motif.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::StatutNote;
use domaine::evaluation::{inscrit_a_la_date, verifier_note};
use domaine::id::{EvaluationId, InscriptionId};
use sqlx::PgPool;
use uuid::Uuid;

use super::{exiger_droit_sur, periode_ouverte, reouverture_en_cours};
use crate::Erreur;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

/// Une ligne de la feuille de notes.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LigneNote {
    pub inscription: InscriptionId,
    pub statut: StatutNote,
    /// « 12,5 » ; seulement pour « notée ».
    pub valeur: Option<String>,
    /// Version lue sur la feuille ; vide pour une note pas encore saisie.
    pub version: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NoteEnregistree {
    pub inscription: InscriptionId,
    /// Nouvelle version ; vide si la note est effacée (« non saisie »).
    pub version: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusNote {
    pub inscription: InscriptionId,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BilanSaisie {
    pub enregistrees: Vec<NoteEnregistree>,
    pub refus: Vec<RefusNote>,
}

fn refus(inscription: InscriptionId, code: &'static str, message: &str) -> RefusNote {
    RefusNote {
        inscription,
        code,
        message: message.to_owned(),
    }
}

const CHANGEE: &str =
    "Cette note a été modifiée entre-temps par quelqu'un d'autre : rechargez la feuille.";

/// Écrit les notes d'une évaluation. Une ligne fautive n'empêche pas les autres.
/// Les élèves de la saisie qui ont, à la date de l'évaluation, une absence justifiée ou une
/// dispense de sa matière (D53, D54).
pub(crate) struct Appuis {
    pub(crate) justifiees: BTreeSet<Uuid>,
    pub(crate) dispenses: BTreeSet<Uuid>,
}

pub(crate) async fn appuis(
    cx: &mut sqlx::PgConnection,
    evaluation: Uuid,
    inscriptions: &[Uuid],
) -> Result<Appuis, Erreur> {
    let mut a = Appuis {
        justifiees: BTreeSet::new(),
        dispenses: BTreeSet::new(),
    };
    for r in sqlx::query!(
        r#"SELECT i AS "inscription!", absent_justifie_permis(i, e.date) AS "justifiee!",
                  dispense_couvre(i, p.matiere_id, e.date) AS "dispense!"
             FROM UNNEST($2::uuid[]) AS i
             CROSS JOIN evaluation e
             JOIN attribution t ON t.id = e.attribution_id
             JOIN programme p ON p.id = t.programme_id
            WHERE e.id = $1"#,
        evaluation,
        inscriptions
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if r.justifiee {
            a.justifiees.insert(r.inscription);
        }
        if r.dispense {
            a.dispenses.insert(r.inscription);
        }
    }
    Ok(a)
}

pub async fn saisir_notes(
    pool: &PgPool,
    ctx: &Contexte,
    evaluation: EvaluationId,
    lignes: &[LigneNote],
) -> Result<BilanSaisie, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let e = sqlx::query!(
            r#"SELECT e.annee_scolaire_id, e.classe_id, e.calendrier_periode_id, e.date,
                      (e.note_sur * 100)::int8 AS "note_sur!", a.enseignant_id,
                      e.epreuve_examen_blanc_id
                 FROM evaluation e JOIN attribution a ON a.id = e.attribution_id
                WHERE e.id = $1 AND e.ecole_id = $2 AND e.deleted_at IS NULL FOR SHARE OF e"#,
            evaluation.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "evaluation",
        })?;
        match e.epreuve_examen_blanc_id {
            // Une épreuve d'examen blanc : correcteur, et session pas encore publiée (D110).
            Some(epreuve) => {
                let reouverte =
                    reouverture_en_cours(&mut tx, e.calendrier_periode_id, e.classe_id).await?;
                crate::examens::blancs::exiger_droit_de_noter(
                    &mut tx,
                    ctx,
                    epreuve,
                    e.enseignant_id,
                    reouverte,
                )
                .await?;
            }
            None => exiger_droit_sur(&mut tx, ctx, e.enseignant_id).await?,
        }
        annee_ouverte(&mut tx, ctx, e.annee_scolaire_id).await?;
        periode_ouverte(&mut tx, e.calendrier_periode_id, e.classe_id).await?;
        let note_sur = Centiemes::depuis_centiemes(e.note_sur);

        let demandees: Vec<Uuid> = lignes.iter().map(|l| l.inscription.0).collect();
        let inscriptions: BTreeMap<Uuid, _> = sqlx::query!(
            "SELECT id, classe_id, date_entree, date_sortie FROM inscription
              WHERE id = ANY($1) AND ecole_id = $2 AND deleted_at IS NULL
              ORDER BY id FOR SHARE",
            &demandees,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|i| (i.id, i))
        .collect();
        let appuis = appuis(&mut tx, evaluation.0, &demandees).await?;
        let existantes: BTreeMap<Uuid, (Uuid, i64, String)> = sqlx::query!(
            "SELECT id, inscription_id, version, statut FROM note
              WHERE evaluation_id = $1 AND inscription_id = ANY($2) AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            evaluation.0,
            &demandees
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|n| (n.inscription_id, (n.id, n.version, n.statut)))
        .collect();

        let mut bilan = BilanSaisie::default();
        let mut vues = BTreeSet::new();
        for l in lignes {
            let qui = l.inscription;
            if !vues.insert(qui.0) {
                bilan.refus.push(refus(qui, "DEMANDE_EN_DOUBLE", "Cet élève figure deux fois dans la saisie."));
                continue;
            }
            let Some(i) = inscriptions.get(&qui.0) else {
                bilan.refus.push(refus(qui, "INTROUVABLE", "Élève inconnu dans l'école."));
                continue;
            };
            if i.classe_id != Some(e.classe_id) {
                bilan.refus.push(refus(
                    qui,
                    "ELEVE_AUTRE_CLASSE",
                    "Cet élève n'est pas dans la classe qui a passé cette évaluation.",
                ));
                continue;
            }
            if !inscrit_a_la_date(e.date, i.date_entree, i.date_sortie) {
                bilan.refus.push(refus(
                    qui,
                    "NOTE_HORS_INSCRIPTION",
                    "Cet élève n'était pas inscrit le jour de l'évaluation.",
                ));
                continue;
            }
            let valeur = match l.valeur.as_deref().map(|v| Centiemes::lire("note", v)).transpose() {
                Ok(v) => v,
                Err(_) => {
                    bilan.refus.push(refus(
                        qui,
                        "VALEUR_INVALIDE",
                        "La note s'écrit comme 12 ou 12,5 (deux décimales au plus).",
                    ));
                    continue;
                }
            };
            if let Err(r) = verifier_note(l.statut, valeur, note_sur) {
                bilan.refus.push(RefusNote {
                    inscription: qui,
                    code: r.code,
                    message: r.message,
                });
                continue;
            }
            // D53, D54 : « absent justifié » et « dispensé » s'appuient sur l'assiduité (la
            // base le revérifie). Seul un changement de statut se vérifie : un justificatif
            // refusé après coup ne défait pas la note, sa requalification est proposée.
            let statut_avant = existantes.get(&qui.0).map(|(_, _, s)| s.as_str());
            if l.statut == StatutNote::AbsentJustifie
                && statut_avant != Some(StatutNote::AbsentJustifie.as_str())
                && !appuis.justifiees.contains(&qui.0)
            {
                bilan.refus.push(refus(
                    qui,
                    "JUSTIFICATION_INCONNUE",
                    "L'élève n'a pas d'absence justifiée ce jour-là (ni d'exclusion, si l'école l'exclut de la moyenne) : justifier d'abord son absence, ou laisser la note « absent ».",
                ));
                continue;
            }
            if l.statut == StatutNote::Dispense && !appuis.dispenses.contains(&qui.0) {
                bilan.refus.push(refus(
                    qui,
                    "DISPENSE_INCONNUE",
                    "Aucune dispense ne couvre cette matière ce jour-là : l'accorder d'abord.",
                ));
                continue;
            }
            let existante = existantes.get(&qui.0);
            if existante.map(|(_, v, _)| *v) != l.version {
                bilan.refus.push(refus(qui, "MODIFIEE_ENTRE_TEMPS", CHANGEE));
                continue;
            }
            let valeur = valeur.map(Centiemes::en_centiemes);
            let version = match (l.statut, existante) {
                (StatutNote::NonSaisie, None) => None,
                // « Non saisie » efface la note : seule une vraie note reste en base.
                (StatutNote::NonSaisie, Some((id, _, _))) => {
                    sqlx::query!(
                        "UPDATE note SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
                        id,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .execute(&mut *tx)
                    .await?;
                    None
                }
                (_, Some((id, _, _))) => Some(
                    sqlx::query_scalar!(
                        "UPDATE note SET statut = $2, valeur = $3::int8 / 100.0,
                                modifie_par = $4, appareil_id = $5
                          WHERE id = $1 RETURNING version",
                        id,
                        l.statut.as_str(),
                        valeur,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .fetch_one(&mut *tx)
                    .await?,
                ),
                (_, None) => {
                    // Deux postes saisissent la même note : le second attend le premier, puis
                    // n'écrit rien et le dit.
                    let v = sqlx::query_scalar!(
                        "INSERT INTO note (id, ecole_id, annee_scolaire_id, classe_id, evaluation_id,
                                           inscription_id, statut, valeur, modifie_par, appareil_id)
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::int8 / 100.0, $9, $10)
                         ON CONFLICT (evaluation_id, inscription_id) WHERE deleted_at IS NULL DO NOTHING
                         RETURNING version",
                        Uuid::now_v7(),
                        ctx.ecole_id.0,
                        e.annee_scolaire_id,
                        e.classe_id,
                        evaluation.0,
                        qui.0,
                        l.statut.as_str(),
                        valeur,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .fetch_optional(&mut *tx)
                    .await?;
                    match v {
                        Some(v) => Some(v),
                        None => {
                            bilan.refus.push(refus(qui, "MODIFIEE_ENTRE_TEMPS", CHANGEE));
                            continue;
                        }
                    }
                }
            };
            bilan.enregistrees.push(NoteEnregistree {
                inscription: qui,
                version,
            });
        }
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}
