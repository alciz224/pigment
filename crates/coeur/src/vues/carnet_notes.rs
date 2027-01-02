//! Les notes dans le carnet d'un téléphone (D-121) : les cours de la personne, leurs évaluations
//! de période ouverte avec les notes déjà saisies, et de quoi en créer une, **sans réseau**.
//!
//! Le téléphone ne décide rien : il montre les élèves qui étaient dans la classe le jour de
//! l'évaluation (`du`, `au`), propose « absent justifié » et « dispensé » aux seuls jours que le
//! moteur donne, et renvoie les gestes `creer_evaluation` et `saisir_notes` (D-026, point 4).
//! Mêmes cours, mêmes feuilles et mêmes raisons que « Saisir des notes » au bureau
//! (`cours_a_noter`, `notes_du_cours`, `feuille_de_notes`) ; un essai compare les deux.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::StatutNote;
use domaine::id::{AttributionId, ClasseId, EvaluationId, InscriptionId};
use sqlx::PgConnection;
use time::{Date, Duration};
use uuid::Uuid;

use super::carnet::JOURS_D_AVANCE;
use super::{
    PERIODE_CLOSE, TypePropose, le_cours, les_cours_a_noter, libelle_dit, lue_seulement,
    nom_affiche, pluriel,
};
use crate::Erreur;
use crate::acces::droits::Droits;
use crate::contexte::Contexte;
use crate::examens::blancs::{DroitDeFeuille, note_cette_epreuve};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NotesDuCarnet {
    /// « 1 cours sur 2 attend des notes. »
    pub resume: String,
    pub classes: Vec<ClasseNotee>,
    /// Par classe puis matière.
    pub cours: Vec<CoursDuCarnet>,
    /// Les épreuves d'examen blanc qu'on lui a données à corriger (D134).
    pub examens: Vec<EvaluationDuCarnet>,
}

/// Une classe où la personne note, avec tous ceux qui y sont passés pendant ces périodes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseNotee {
    pub classe: ClasseId,
    pub nom: String,
    /// Dans l'ordre de la feuille de notes.
    pub eleves: Vec<EleveNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveNote {
    pub inscription: InscriptionId,
    pub nom: String,
    /// Dans la classe de ce jour…
    pub du: Date,
    /// … à celui-ci ; rien : il y est toujours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub au: Option<Date>,
    /// Les jours où « absent justifié » est permis (D53, D122).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub justifie: Vec<Date>,
    /// Les matières et les jours où « dispensé » est permis (D54).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dispenses: Vec<DispenseDuCarnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DispenseDuCarnet {
    pub matiere: Uuid,
    pub du: Date,
    pub au: Date,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CoursDuCarnet {
    pub attribution: AttributionId,
    pub classe: ClasseId,
    pub matiere: Uuid,
    /// « Mathématiques ».
    pub nom: String,
    /// « 2 évaluations attendent leurs notes » ou « À jour ».
    pub phrase: String,
    pub a_jour: bool,
    /// La plus récente en haut.
    pub evaluations: Vec<EvaluationDuCarnet>,
    /// Ce que le téléphone n'a pas : « Période clôturée (1er trimestre) : … ».
    pub closes: Option<String>,
    /// Pour une nouvelle évaluation, le premier est proposé (D-061).
    pub types: Vec<TypePropose>,
    /// Les périodes où une évaluation peut encore se créer, dans l'ordre.
    pub periodes: Vec<PeriodeDuCarnet>,
    /// « 20 ».
    pub note_sur: String,
    pub creation_impossible: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PeriodeDuCarnet {
    pub libelle: String,
    pub du: Date,
    pub au: Date,
    /// « du 01/10/2026 au 20/12/2026 ».
    pub dates: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EvaluationDuCarnet {
    pub evaluation: EvaluationId,
    pub classe: ClasseId,
    pub matiere: Uuid,
    /// « CM2 A · Mathématiques ».
    pub titre: String,
    /// « Devoir », « Composition ».
    pub type_evaluation: String,
    /// « 1er trimestre ».
    pub periode: String,
    pub date: Date,
    /// Le libellé donné, s'il dit autre chose que le type ; le nom de la session, pour un
    /// examen blanc.
    pub libelle: Option<String>,
    /// « 20 ».
    pub note_sur: String,
    pub compte_dans_moyenne: bool,
    /// « 18 notes sur 32 ».
    pub compte: String,
    pub complete: bool,
    /// Pourquoi elle se lit seulement.
    pub fermee: Option<String>,
    /// Les notes déjà saisies ; les autres élèves n'en ont pas encore.
    pub notes: Vec<NoteDuCarnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NoteDuCarnet {
    pub inscription: InscriptionId,
    pub statut: StatutNote,
    /// « 14,5 », pour une note notée.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valeur: Option<String>,
    /// À rendre avec la saisie.
    pub version: i64,
}

/// Rien pour qui ne note pas, ni pour la direction qui n'enseigne pas : elle saisit au bureau les
/// notes des autres **[HYPOTHÈSE]**.
pub(super) async fn les_notes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &Droits,
    le: Date,
) -> Result<Option<NotesDuCarnet>, Erreur> {
    let toutes = d.exiger("evaluation.gerer_toutes").is_ok();
    if !toutes && d.exiger("evaluation.gerer_siennes").is_err() {
        return Ok(None);
    }
    let du_jour = les_cours_a_noter(cx, ctx, le, false).await?;
    if du_jour.lignes.is_empty() && du_jour.examens.is_empty() {
        return Ok((!toutes).then(|| NotesDuCarnet {
            resume: "Aucun cours à noter ne vous est confié pour l'instant : la direction les \
                     attribue."
                .into(),
            classes: Vec::new(),
            cours: Vec::new(),
            examens: Vec::new(),
        }));
    }
    let mut classes: BTreeSet<Uuid> = BTreeSet::new();
    let mut demandees: Vec<Uuid> = du_jour.examens.iter().map(|x| x.evaluation.0).collect();
    // Le premier jour dont ces feuilles peuvent parler.
    let mut depuis = le;
    let mut lus = Vec::with_capacity(du_jour.lignes.len());
    for l in du_jour.lignes {
        let c = le_cours(cx, ctx, l.attribution, le).await?;
        classes.insert(l.classe.0);
        // Les évaluations d'une période close restent au bureau : le moins possible sur un
        // téléphone (E-221). Le cours le dit.
        let (ouvertes, closes): (Vec<_>, Vec<_>) = c
            .evaluations
            .iter()
            .partition(|e| e.fermee != Some(PERIODE_CLOSE));
        demandees.extend(ouvertes.iter().map(|e| e.evaluation.0));
        let mut closes: Vec<String> = closes.iter().map(|e| e.periode.clone()).collect();
        closes.dedup();
        closes.reverse();
        let periodes: Vec<PeriodeDuCarnet> = c
            .periodes
            .into_iter()
            .filter(|p| p.ouverte)
            .map(|p| PeriodeDuCarnet {
                libelle: p.libelle,
                du: p.du,
                au: p.au,
                dates: p.dates,
            })
            .collect();
        depuis = periodes.iter().map(|p| p.du).fold(depuis, Date::min);
        lus.push(CoursDuCarnet {
            attribution: l.attribution,
            classe: l.classe,
            matiere: c.matiere,
            nom: l.matiere,
            phrase: l.phrase,
            a_jour: l.notes_a_saisir == 0,
            evaluations: Vec::new(),
            closes: closes_dites(&closes),
            creation_impossible: c.creation_impossible.or_else(|| {
                periodes.is_empty().then(|| {
                    "Toutes les périodes sont clôturées : plus aucune évaluation ne s'ajoute."
                        .to_owned()
                })
            }),
            types: c.types,
            periodes,
            note_sur: c.note_sur_proposee,
        });
    }
    let mut par_cours: BTreeMap<Uuid, Vec<EvaluationDuCarnet>> = BTreeMap::new();
    let mut examens = Vec::new();
    let a_corriger: BTreeSet<Uuid> = du_jour.examens.iter().map(|x| x.evaluation.0).collect();
    for (attribution, e) in les_evaluations(cx, ctx, d, &demandees).await? {
        classes.insert(e.classe.0);
        depuis = depuis.min(e.date);
        if a_corriger.contains(&e.evaluation.0) {
            examens.push(e.clone());
        }
        par_cours.entry(attribution).or_default().push(e);
    }
    examens.reverse(); // la plus ancienne d'abord, comme au bureau
    for c in &mut lus {
        c.evaluations = par_cours.remove(&c.attribution.0).unwrap_or_default();
    }
    let classes: Vec<Uuid> = classes.into_iter().collect();
    Ok(Some(NotesDuCarnet {
        resume: du_jour.resume,
        classes: les_eleves(cx, &classes, depuis, le + Duration::days(JOURS_D_AVANCE)).await?,
        cours: lus,
        examens,
    }))
}

/// « Période clôturée (1er trimestre) : ses évaluations se lisent au bureau. »
fn closes_dites(periodes: &[String]) -> Option<String> {
    let (dernier, avant) = periodes.split_last()?;
    Some(if avant.is_empty() {
        format!("Période clôturée ({dernier}) : ses évaluations se lisent au bureau.")
    } else {
        format!(
            "Périodes clôturées ({} et {dernier}) : leurs évaluations se lisent au bureau.",
            avant.join(", ")
        )
    })
}

/// Les évaluations demandées, la plus récente en haut, chacune avec le cours où elle est.
async fn les_evaluations(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &Droits,
    demandees: &[Uuid],
) -> Result<Vec<(Uuid, EvaluationDuCarnet)>, Erreur> {
    let mut notes: BTreeMap<Uuid, Vec<NoteDuCarnet>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT evaluation_id, inscription_id, statut, (valeur * 100)::int8 AS "valeur?", version
             FROM note WHERE evaluation_id = ANY($1) AND deleted_at IS NULL
            ORDER BY evaluation_id, inscription_id"#,
        demandees
    )
    .fetch_all(&mut *cx)
    .await?
    {
        notes
            .entry(r.evaluation_id)
            .or_default()
            .push(NoteDuCarnet {
                inscription: InscriptionId(r.inscription_id),
                statut: r.statut.parse()?,
                valeur: r.valeur.map(|v| Centiemes::depuis_centiemes(v).to_string()),
                version: r.version,
            });
    }
    let mut lues = Vec::new();
    for r in sqlx::query!(
        r#"SELECT e.id, e.attribution_id, e.classe_id, e.date, e.libelle, e.compte_dans_moyenne,
                  (e.note_sur * 100)::int8 AS "note_sur!", te.libelle AS type_libelle,
                  c.nom AS classe, m.id AS matiere, m.libelle AS matiere_nom,
                  ph.libelle AS periode, cp.cloturee,
                  EXISTS (SELECT 1 FROM reouverture_periode r
                           WHERE r.calendrier_periode_id = cp.id AND r.classe_id = e.classe_id
                             AND r.fermee_le IS NULL AND r.deleted_at IS NULL) AS "rouverte!",
                  (en.utilisateur_id = $2 AND en.deleted_at IS NULL) IS TRUE AS "son_cours!",
                  x.statut AS "session?", co.prenom || ' ' || co.nom AS "correcteur?",
                  (co.utilisateur_id = $2 AND co.deleted_at IS NULL) IS TRUE AS "corrige!",
                  (SELECT count(*) FROM inscription i
                    WHERE i.classe_id = e.classe_id AND i.deleted_at IS NULL
                      AND i.date_entree <= e.date
                      AND (i.date_sortie IS NULL OR i.date_sortie >= e.date)) AS "eleves!"
             FROM evaluation e
             JOIN type_evaluation te ON te.id = e.type_evaluation_id
             JOIN classe c ON c.id = e.classe_id
             JOIN attribution t ON t.id = e.attribution_id
             JOIN enseignant en ON en.id = t.enseignant_id
             JOIN programme p ON p.id = t.programme_id
             JOIN matiere m ON m.id = p.matiere_id
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
             JOIN periode ph ON ph.id = cp.periode_id
             LEFT JOIN epreuve_examen_blanc b ON b.id = e.epreuve_examen_blanc_id
             LEFT JOIN session_examen_blanc x ON x.id = b.session_id
             LEFT JOIN enseignant co ON co.id = b.correcteur_id
            WHERE e.id = ANY($1) AND e.deleted_at IS NULL
            ORDER BY e.date DESC, e.id DESC"#,
        demandees,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let epreuve = match &r.session {
            None => None,
            Some(s) => {
                let note = note_cette_epreuve(d, r.corrige);
                if !note && !r.son_cours {
                    continue; // correcteur sans le droit de noter : rien à y voir
                }
                Some(DroitDeFeuille {
                    statut: s.parse()?,
                    peut_noter: note || r.correcteur.is_none(),
                    correcteur: r.correcteur,
                })
            }
        };
        let notes = notes.remove(&r.id).unwrap_or_default();
        let saisies = notes
            .iter()
            .filter(|n| n.statut != StatutNote::NonSaisie)
            .count();
        lues.push((
            r.attribution_id,
            EvaluationDuCarnet {
                evaluation: EvaluationId(r.id),
                classe: ClasseId(r.classe_id),
                matiere: r.matiere,
                titre: format!("{} · {}", r.classe, r.matiere_nom),
                libelle: libelle_dit(&r.libelle, &r.type_libelle),
                type_evaluation: r.type_libelle,
                periode: r.periode,
                date: r.date,
                note_sur: Centiemes::depuis_centiemes(r.note_sur).to_string(),
                compte_dans_moyenne: r.compte_dans_moyenne,
                compte: match r.eleves {
                    0 => "aucun élève".to_owned(),
                    n => format!("{} sur {n}", pluriel(saisies, "note", "notes")),
                },
                complete: saisies as i64 >= r.eleves,
                fermee: lue_seulement(r.cloturee && !r.rouverte, r.rouverte, epreuve.as_ref()),
                notes,
            },
        ));
    }
    Ok(lues)
}

/// Les élèves de ces classes depuis ce jour, même partis : une évaluation d'avant leur départ se
/// note encore.
async fn les_eleves(
    cx: &mut PgConnection,
    classes: &[Uuid],
    depuis: Date,
    jusqu_a: Date,
) -> Result<Vec<ClasseNotee>, Erreur> {
    let mut justifies: BTreeMap<Uuid, Vec<Date>> = BTreeMap::new();
    // On part des absences justifiées et des exclusions, rares ; la règle de la base tranche
    // (`absent_justifie_permis`).
    for r in sqlx::query!(
        r#"SELECT DISTINCT i.id, x.jour AS "jour!"
             FROM inscription i
            CROSS JOIN LATERAL inscriptions_de_la_chaine(i.id) AS c (id)
            CROSS JOIN LATERAL (
                  SELECT a.date AS jour FROM absence a
                   WHERE a.inscription_id = c.id AND a.statut = 'justifiee'
                     AND a.date >= $2 AND a.deleted_at IS NULL
                  UNION
                  SELECT g::date FROM sanction s
                    JOIN type_sanction t ON t.id = s.type_sanction_id
                                        AND t.nature = 'exclusion_temporaire'
                   CROSS JOIN generate_series(greatest(s.date_debut, $2)::timestamp,
                                              least(s.date_fin, $3)::timestamp, '1 day') AS g
                   WHERE s.inscription_id = c.id AND s.statut = 'prononcee'
                     AND s.deleted_at IS NULL) AS x
            WHERE i.classe_id = ANY($1) AND i.deleted_at IS NULL
              AND absent_justifie_permis(i.id, x.jour)
            ORDER BY i.id, x.jour"#,
        classes,
        depuis,
        jusqu_a
    )
    .fetch_all(&mut *cx)
    .await?
    {
        justifies.entry(r.id).or_default().push(r.jour);
    }
    let mut dispenses: BTreeMap<Uuid, Vec<DispenseDuCarnet>> = BTreeMap::new();
    for r in sqlx::query!(
        "SELECT i.id, d.matiere_id, d.date_debut, d.date_fin
           FROM inscription i
          CROSS JOIN LATERAL inscriptions_de_la_chaine(i.id) AS c (id)
           JOIN dispense d ON d.inscription_id = c.id AND d.deleted_at IS NULL
                          AND d.date_fin >= $2
          WHERE i.classe_id = ANY($1) AND i.deleted_at IS NULL
          ORDER BY i.id, d.date_debut, d.id",
        classes,
        depuis
    )
    .fetch_all(&mut *cx)
    .await?
    {
        dispenses.entry(r.id).or_default().push(DispenseDuCarnet {
            matiere: r.matiere_id,
            du: r.date_debut,
            au: r.date_fin,
        });
    }
    let mut lues: Vec<ClasseNotee> = Vec::new();
    for r in sqlx::query!(
        r#"SELECT i.id, c.id AS classe, c.nom AS classe_nom, e.nom, e.prenom, i.suffixe_homonyme,
                  i.date_entree, i.date_sortie
             FROM classe c
             JOIN inscription i ON i.classe_id = c.id AND i.deleted_at IS NULL
             JOIN eleve e ON e.id = i.eleve_id
            WHERE c.id = ANY($1) AND (i.date_sortie IS NULL OR i.date_sortie >= $2)
            ORDER BY c.nom, c.id, e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        classes,
        depuis
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if lues.last().is_none_or(|c| c.classe.0 != r.classe) {
            lues.push(ClasseNotee {
                classe: ClasseId(r.classe),
                nom: r.classe_nom,
                eleves: Vec::new(),
            });
        }
        if let Some(c) = lues.last_mut() {
            c.eleves.push(EleveNote {
                inscription: InscriptionId(r.id),
                nom: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
                du: r.date_entree,
                au: r.date_sortie,
                justifie: justifies.remove(&r.id).unwrap_or_default(),
                dispenses: dispenses.remove(&r.id).unwrap_or_default(),
            });
        }
    }
    Ok(lues)
}
