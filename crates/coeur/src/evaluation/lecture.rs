//! Lectures des évaluations : liste, feuille de notes, moyennes provisoires (D29, D33, D44,
//! D45). Les moyennes ne sont jamais stockées : elles se calculent à la demande ; le bulletin
//! (E2) les figera avec le même calcul, [`resultats_de_la_classe`].

use std::collections::BTreeMap;

use domaine::annee::{Centiemes, LigneDeProgramme, programme_de_la_classe};
use domaine::enums::StatutNote;
use domaine::evaluation::{
    MoyenneDeMatiere, NoteACompter, Palier, ResumeDeClasse, arrondir, classer, mention_de,
    moyenne_de_la_matiere, moyenne_generale, resumer_la_classe,
};
use domaine::id::{CalendrierPeriodeId, ClasseId, EvaluationId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::exiger_droit_sur;
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

// --- Évaluations d'une classe ------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct EvaluationVue {
    pub id: EvaluationId,
    pub version: i64,
    pub periode: CalendrierPeriodeId,
    pub matiere: String,
    pub type_evaluation: String,
    pub libelle: String,
    pub date: Date,
    pub note_sur: Centiemes,
    pub compte_dans_moyenne: bool,
    pub auteur: String,
    /// Notes saisies (« non saisie » exclue).
    pub notes_saisies: i64,
}

/// Les évaluations de la classe (d'une période, ou de toute l'année). Avec
/// `evaluation.gerer_siennes` seulement : celles des matières que l'utilisateur enseigne.
pub async fn evaluations(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    periode: Option<CalendrierPeriodeId>,
) -> Result<Vec<EvaluationVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let toutes = d.exiger("evaluation.gerer_toutes").is_ok();
    if !toutes {
        d.exiger("evaluation.gerer_siennes")?;
    }
    Ok(sqlx::query!(
        r#"SELECT e.id, e.version, e.calendrier_periode_id, m.libelle AS matiere,
                  t.code AS type_code, e.libelle, e.date, (e.note_sur * 100)::int8 AS "note_sur!",
                  e.compte_dans_moyenne, n.prenom || ' ' || n.nom AS "auteur!",
                  (SELECT count(*) FROM note x
                    WHERE x.evaluation_id = e.id AND x.deleted_at IS NULL) AS "notes!"
             FROM evaluation e
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id
             JOIN matiere m ON m.id = p.matiere_id
             JOIN type_evaluation t ON t.id = e.type_evaluation_id
             JOIN enseignant n ON n.id = e.enseignant_id
             JOIN enseignant actuel ON actuel.id = a.enseignant_id
            WHERE e.classe_id = $1 AND e.ecole_id = $2 AND e.deleted_at IS NULL
              AND ($3::uuid IS NULL OR e.calendrier_periode_id = $3)
              AND ($4 OR actuel.utilisateur_id = $5)
            ORDER BY e.date, m.libelle, e.id"#,
        classe.0,
        ctx.ecole_id.0,
        periode.map(|p| p.0),
        toutes,
        ctx.utilisateur_id.0
    )
    .map(|r| EvaluationVue {
        id: r.id.into(),
        version: r.version,
        periode: r.calendrier_periode_id.into(),
        matiere: r.matiere,
        type_evaluation: r.type_code,
        libelle: r.libelle,
        date: r.date,
        note_sur: Centiemes::depuis_centiemes(r.note_sur),
        compte_dans_moyenne: r.compte_dans_moyenne,
        auteur: r.auteur,
        notes_saisies: r.notes,
    })
    .fetch_all(&mut *cx)
    .await?)
}

// --- Feuille de notes -----------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct LigneFeuille {
    pub inscription: InscriptionId,
    pub matricule: Option<String>,
    pub nom: String,
    pub prenom: String,
    pub suffixe_homonyme: Option<i16>,
    pub statut: StatutNote,
    pub valeur: Option<Centiemes>,
    /// Version à rendre à la saisie ; vide : pas encore de note.
    pub version: Option<i64>,
}

/// Les élèves de la classe inscrits le jour de l'évaluation, par ordre alphabétique, avec leur
/// note (« non saisie » si aucune).
pub async fn feuille_de_notes(
    pool: &PgPool,
    ctx: &Contexte,
    evaluation: EvaluationId,
) -> Result<Vec<LigneFeuille>, Erreur> {
    let mut cx = pool.acquire().await?;
    let e = sqlx::query!(
        "SELECT a.enseignant_id, e.epreuve_examen_blanc_id
           FROM evaluation e JOIN attribution a ON a.id = e.attribution_id
          WHERE e.id = $1 AND e.ecole_id = $2 AND e.deleted_at IS NULL",
        evaluation.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "evaluation",
    })?;
    match e.epreuve_examen_blanc_id {
        // Une épreuve d'examen blanc : son correcteur la lit aussi (D134).
        Some(epreuve) => {
            crate::examens::blancs::droit_de_feuille(&mut cx, ctx, epreuve, e.enseignant_id)
                .await?;
        }
        None => exiger_droit_sur(&mut cx, ctx, e.enseignant_id).await?,
    }
    let lignes = sqlx::query!(
        r#"SELECT i.id, m.matricule AS "matricule?", el.nom, el.prenom, i.suffixe_homonyme,
                  n.statut AS "statut?", (n.valeur * 100)::int8 AS "valeur?", n.version AS "version?"
             FROM evaluation e
             JOIN inscription i ON i.classe_id = e.classe_id AND i.deleted_at IS NULL
             JOIN eleve el ON el.id = i.eleve_id
             LEFT JOIN matricule_ecole m ON m.eleve_id = el.id AND m.ecole_id = i.ecole_id
                                        AND m.deleted_at IS NULL
             LEFT JOIN note n ON n.evaluation_id = e.id AND n.inscription_id = i.id
                             AND n.deleted_at IS NULL
            WHERE e.id = $1
              AND (n.id IS NOT NULL OR (i.date_entree <= e.date
                                        AND (i.date_sortie IS NULL OR e.date <= i.date_sortie)))
            ORDER BY el.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        evaluation.0
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|r| {
            Ok(LigneFeuille {
                inscription: r.id.into(),
                matricule: r.matricule,
                nom: r.nom,
                prenom: r.prenom,
                suffixe_homonyme: r.suffixe_homonyme,
                statut: r
                    .statut
                    .as_deref()
                    .map_or(Ok(StatutNote::NonSaisie), str::parse)?,
                valeur: r.valeur.map(Centiemes::depuis_centiemes),
                version: r.version,
            })
        })
        .collect()
}

// --- Résultats d'une classe pour une période -----------------------------------------

/// Le résultat d'un élève dans une matière.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ResultatMatiere {
    pub matiere: Uuid,
    pub programme: Uuid,
    pub matiere_libelle: String,
    pub coefficient: Centiemes,
    /// Non arrondie ; vide : non classée.
    #[serde(skip)]
    pub moyenne_exacte: Option<f64>,
    pub moyenne: Option<Centiemes>,
    pub rang: Option<u32>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ResultatEleve {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub suffixe_homonyme: Option<i16>,
    pub matieres: Vec<ResultatMatiere>,
    #[serde(skip)]
    pub moyenne_generale_exacte: Option<f64>,
    pub moyenne_generale: Option<Centiemes>,
    pub rang: Option<u32>,
    pub mention: Option<String>,
    #[serde(skip)]
    pub mention_id: Option<Uuid>,
    /// Évaluations de la classe passées pendant l'inscription de l'élève, sans note.
    pub notes_non_saisies: u32,
    /// D118 : la note de conduite de la période, si l'école l'a activée et qu'elle est saisie.
    pub note_conduite: Option<Centiemes>,
    /// Rang de la conduite, quand elle compte dans la moyenne.
    pub rang_conduite: Option<u32>,
}

/// D118 : la conduite dans le calcul de la classe.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ConduiteDeClasse {
    /// Comptée dans la moyenne avec ce coefficient ; vide : seulement affichée.
    pub coefficient: Option<Centiemes>,
    pub moyenne_classe: Option<Centiemes>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ResultatsDeClasse {
    pub base_notation: Centiemes,
    pub eleves: Vec<ResultatEleve>,
    pub effectif_classe: u32,
    pub moyenne_classe: Option<Centiemes>,
    pub moyenne_max: Option<Centiemes>,
    pub moyenne_min: Option<Centiemes>,
    /// Moyenne de la classe par matière (programme → moyenne).
    pub moyennes_matieres: BTreeMap<Uuid, Option<Centiemes>>,
    /// Vide : note de conduite non activée pour l'année.
    pub conduite: Option<ConduiteDeClasse>,
}

/// Le calcul complet d'une classe pour une période, sur les élèves inscrits dans la classe
/// aujourd'hui, ou présents dans la classe le jour `presents_le` (le bulletin : la fin de la
/// période).
/// Les notes sont celles de **toute la chaîne d'inscriptions** de l'année (D33), et celles
/// reçues d'une autre école avec un transfert (D-044), rattachées par matière et par période
/// nationale ; coefficients et poids sont ceux de la classe. Une matière qu'ici n'enseigne
/// pas, ou un type sans pondération ici, ne compte pas **[HYPOTHÈSE]**.
pub(crate) async fn resultats_de_la_classe(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
    presents_le: Option<Date>,
) -> Result<ResultatsDeClasse, Erreur> {
    let c = sqlx::query!(
        r#"SELECT c.annee_scolaire_id, c.niveau_id, c.serie_id, k.id AS calendrier_id,
                  (k.base_notation * 100)::int8 AS "base!", cp.periode_id,
                  y.note_conduite_active, (y.coefficient_conduite * 100)::int8 AS "coefficient_conduite?"
             FROM classe c
             JOIN annee_scolaire y ON y.id = c.annee_scolaire_id
             JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id AND k.cycle_id = c.cycle_id
             JOIN calendrier_periode cp ON cp.calendrier_id = k.id AND cp.id = $3
                                       AND cp.deleted_at IS NULL
            WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL"#,
        classe.0,
        ctx.ecole_id.0,
        periode.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "periode de la classe",
    })?;
    let base = Centiemes::depuis_centiemes(c.base);

    let lignes = sqlx::query!(
        r#"SELECT p.id, p.matiere_id, p.serie_id, m.libelle, (p.coefficient * 100)::int8 AS "coefficient!"
             FROM programme p JOIN matiere m ON m.id = p.matiere_id
            WHERE p.annee_scolaire_id = $1 AND p.niveau_id = $2 AND p.deleted_at IS NULL
            ORDER BY m.code"#,
        c.annee_scolaire_id,
        c.niveau_id
    )
    .fetch_all(&mut *cx)
    .await?;
    let libelles: BTreeMap<Uuid, String> =
        lignes.iter().map(|l| (l.id, l.libelle.clone())).collect();
    let programme = programme_de_la_classe(
        &lignes
            .iter()
            .map(|l| LigneDeProgramme {
                programme_id: l.id,
                matiere_id: l.matiere_id,
                serie_id: l.serie_id,
                coefficient: Centiemes::depuis_centiemes(l.coefficient),
            })
            .collect::<Vec<_>>(),
        c.serie_id,
    );
    let poids: BTreeMap<Uuid, Centiemes> = sqlx::query!(
        r#"SELECT type_evaluation_id, (poids * 100)::int8 AS "poids!" FROM ponderation
            WHERE calendrier_id = $1 AND deleted_at IS NULL"#,
        c.calendrier_id
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|p| (p.type_evaluation_id, Centiemes::depuis_centiemes(p.poids)))
    .collect();
    let mentions = sqlx::query!(
        r#"SELECT id, code, libelle, (seuil_min * 100)::int8 AS "seuil!" FROM mention
            WHERE actif AND deleted_at IS NULL ORDER BY ordre"#
    )
    .fetch_all(&mut *cx)
    .await?;
    let id_mention: BTreeMap<String, Uuid> =
        mentions.iter().map(|m| (m.code.clone(), m.id)).collect();
    let paliers: Vec<Palier> = mentions
        .into_iter()
        .map(|m| Palier {
            code: m.code,
            libelle: m.libelle,
            seuil_min: Centiemes::depuis_centiemes(m.seuil),
        })
        .collect();

    let eleves = sqlx::query!(
        "SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme
           FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE i.classe_id = $1 AND i.deleted_at IS NULL
            AND CASE WHEN $2::date IS NULL THEN i.statut = 'inscrit'
                     ELSE i.date_entree <= $2 AND (i.date_sortie IS NULL OR i.date_sortie >= $2) END
          ORDER BY e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id",
        classe.0,
        presents_le as Option<Date>
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = eleves.iter().map(|e| e.id).collect();

    // D33 : les notes de la chaîne d'inscriptions de l'année, rattachées à l'élève actuel.
    let notes = sqlx::query!(
        r#"WITH RECURSIVE chaine (racine, id) AS (
               SELECT id, id FROM inscription WHERE id = ANY($1)
               UNION ALL
               SELECT c.racine, i.inscription_origine_id
                 FROM chaine c JOIN inscription i ON i.id = c.id
                WHERE i.inscription_origine_id IS NOT NULL
           )
           SELECT c.racine AS "racine!", n.statut AS "statut!", (n.valeur * 100)::int8 AS "valeur?",
                  (e.note_sur * 100)::int8 AS "note_sur!", e.type_evaluation_id AS "type_evaluation_id!",
                  e.compte_dans_moyenne AS "compte_dans_moyenne!", p.matiere_id AS "matiere_id!"
             FROM chaine c
             JOIN note n ON n.inscription_id = c.id AND n.deleted_at IS NULL
             JOIN evaluation e ON e.id = n.evaluation_id AND e.deleted_at IS NULL
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id
            WHERE cp.periode_id = $2
           UNION ALL
           -- D33, D-044 : les notes reçues d'une autre école, rangées par matière et par type
           -- d'évaluation, avec les coefficients et pondérations d'ici.
           SELECT c.racine, r.statut, (r.valeur * 100)::int8, (r.note_sur * 100)::int8,
                  r.type_evaluation_id, r.compte_dans_moyenne, r.matiere_id
             FROM chaine c
             JOIN note_recue r ON r.inscription_id = c.id AND r.deleted_at IS NULL
            WHERE r.periode_id = $2"#,
        &ids,
        c.periode_id
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut par_eleve: BTreeMap<(Uuid, Uuid), Vec<NoteACompter>> = BTreeMap::new();
    for n in notes {
        par_eleve
            .entry((n.racine, n.matiere_id))
            .or_default()
            .push(NoteACompter {
                statut: n.statut.parse()?,
                valeur: n.valeur.map(Centiemes::depuis_centiemes),
                note_sur: Centiemes::depuis_centiemes(n.note_sur),
                type_evaluation: n.type_evaluation_id,
                compte: n.compte_dans_moyenne,
            });
    }
    // D118 : la note de conduite de la période nationale, sur toute la chaîne (la plus
    // récente si l'élève a changé de classe).
    let conduites: BTreeMap<Uuid, Centiemes> = if c.note_conduite_active {
        sqlx::query!(
            r#"WITH RECURSIVE chaine (racine, id) AS (
                   SELECT id, id FROM inscription WHERE id = ANY($1)
                   UNION ALL
                   SELECT c.racine, i.inscription_origine_id
                     FROM chaine c JOIN inscription i ON i.id = c.id
                    WHERE i.inscription_origine_id IS NOT NULL
               )
               SELECT DISTINCT ON (c.racine) c.racine AS "racine!",
                      (n.valeur * 100)::int8 AS "valeur!"
                 FROM chaine c
                 JOIN note_conduite n ON n.inscription_id = c.id AND n.deleted_at IS NULL
                 JOIN calendrier_periode cp ON cp.id = n.calendrier_periode_id
                WHERE cp.periode_id = $2
                ORDER BY c.racine, n.id DESC"#,
            &ids,
            c.periode_id
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|r| (r.racine, Centiemes::depuis_centiemes(r.valeur)))
        .collect()
    } else {
        BTreeMap::new()
    };
    let coefficient_conduite = c
        .coefficient_conduite
        .filter(|_| c.note_conduite_active)
        .map(Centiemes::depuis_centiemes);
    let en_f64 = |v: Centiemes| v.en_centiemes() as f64 / 100.0;

    let manquantes: BTreeMap<Uuid, i64> = sqlx::query!(
        r#"SELECT i.id, count(*) AS "n!"
             FROM inscription i
             JOIN evaluation e ON e.classe_id = i.classe_id AND e.calendrier_periode_id = $2
                              AND e.deleted_at IS NULL
            WHERE i.id = ANY($1) AND e.date >= i.date_entree
              AND (i.date_sortie IS NULL OR e.date <= i.date_sortie)
              -- Un examen blanc publié n'attend plus de note (D-105).
              AND NOT EXISTS (SELECT 1 FROM epreuve_examen_blanc b
                               JOIN session_examen_blanc x ON x.id = b.session_id
                              WHERE b.id = e.epreuve_examen_blanc_id AND x.statut = 'publiee')
              AND NOT EXISTS (SELECT 1 FROM note n WHERE n.evaluation_id = e.id
                                AND n.inscription_id = i.id AND n.deleted_at IS NULL)
            GROUP BY i.id"#,
        &ids,
        periode.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, r.n))
    .collect();

    let mut resultats: Vec<ResultatEleve> = eleves
        .into_iter()
        .map(|e| {
            let matieres: Vec<ResultatMatiere> = programme
                .iter()
                .map(|l| {
                    let m = par_eleve
                        .get(&(e.id, l.matiere_id))
                        .and_then(|notes| moyenne_de_la_matiere(notes, &poids, base));
                    ResultatMatiere {
                        matiere: l.matiere_id,
                        programme: l.programme_id,
                        matiere_libelle: libelles.get(&l.programme_id).cloned().unwrap_or_default(),
                        coefficient: l.coefficient,
                        moyenne_exacte: m,
                        moyenne: m.map(arrondir),
                        rang: None,
                    }
                })
                .collect();
            let note_conduite = conduites.get(&e.id).copied();
            let mut comptees: Vec<MoyenneDeMatiere> = matieres
                .iter()
                .map(|m| MoyenneDeMatiere {
                    matiere: m.matiere,
                    coefficient: m.coefficient,
                    moyenne: m.moyenne_exacte,
                })
                .collect();
            // D118 : comptée, la conduite est une matière de plus ; sans note, elle ne
            // compte pas (jamais 0 d'office) **[HYPOTHÈSE]**.
            if let Some(coefficient) = coefficient_conduite {
                comptees.push(MoyenneDeMatiere {
                    matiere: Uuid::nil(),
                    coefficient,
                    moyenne: note_conduite.map(en_f64),
                });
            }
            let g = moyenne_generale(&comptees);
            ResultatEleve {
                inscription: e.id.into(),
                nom: e.nom,
                prenom: e.prenom,
                suffixe_homonyme: e.suffixe_homonyme,
                matieres,
                moyenne_generale_exacte: g,
                moyenne_generale: g.map(arrondir),
                rang: None,
                mention: mention_de(g, base, &paliers).map(|p| p.libelle.clone()),
                mention_id: mention_de(g, base, &paliers)
                    .and_then(|p| id_mention.get(&p.code).copied()),
                notes_non_saisies: manquantes.get(&e.id).copied().unwrap_or(0) as u32,
                note_conduite,
                rang_conduite: None,
            }
        })
        .collect();

    // D44 : rangs par classe, général et par matière.
    let generaux = classer(
        &resultats
            .iter()
            .map(|r| (r.inscription.0, r.moyenne_generale_exacte))
            .collect::<Vec<_>>(),
    );
    let mut moyennes_matieres = BTreeMap::new();
    for (rang_ligne, l) in programme.iter().enumerate() {
        let valeurs: Vec<(Uuid, Option<f64>)> = resultats
            .iter()
            .map(|r| (r.inscription.0, r.matieres[rang_ligne].moyenne_exacte))
            .collect();
        let rangs = classer(&valeurs);
        for r in &mut resultats {
            r.matieres[rang_ligne].rang = rangs.get(&r.inscription.0).copied().flatten();
        }
        let resume = resumer_la_classe(&valeurs.iter().map(|v| v.1).collect::<Vec<_>>());
        moyennes_matieres.insert(l.programme_id, resume.moyenne_classe.map(arrondir));
    }
    for r in &mut resultats {
        r.rang = generaux.get(&r.inscription.0).copied().flatten();
    }
    let conduite = if c.note_conduite_active {
        let valeurs: Vec<(Uuid, Option<f64>)> = resultats
            .iter()
            .map(|r| (r.inscription.0, r.note_conduite.map(en_f64)))
            .collect();
        if coefficient_conduite.is_some() {
            let rangs = classer(&valeurs);
            for r in &mut resultats {
                r.rang_conduite = rangs.get(&r.inscription.0).copied().flatten();
            }
        }
        Some(ConduiteDeClasse {
            coefficient: coefficient_conduite,
            moyenne_classe: resumer_la_classe(&valeurs.iter().map(|v| v.1).collect::<Vec<_>>())
                .moyenne_classe
                .map(arrondir),
        })
    } else {
        None
    };
    let ResumeDeClasse {
        effectif_classe,
        moyenne_classe,
        moyenne_max,
        moyenne_min,
    } = resumer_la_classe(
        &resultats
            .iter()
            .map(|r| r.moyenne_generale_exacte)
            .collect::<Vec<_>>(),
    );
    Ok(ResultatsDeClasse {
        base_notation: base,
        eleves: resultats,
        effectif_classe,
        moyenne_classe: moyenne_classe.map(arrondir),
        moyenne_max: moyenne_max.map(arrondir),
        moyenne_min: moyenne_min.map(arrondir),
        moyennes_matieres,
        conduite,
    })
}

/// Qui lit les moyennes d'une classe : `evaluation.gerer_toutes` ou `periode.cloturer`, toutes ;
/// `evaluation.gerer_siennes`, les classes où l'on enseigne ou dont on est titulaire, comme les
/// bulletins (D-022 point 5, D-085). `Ok(true)` : toutes.
pub(crate) async fn lit_toutes_les_moyennes(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<bool, Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger("evaluation.gerer_toutes").is_ok() || d.exiger("periode.cloturer").is_ok() {
        return Ok(true);
    }
    d.exiger("evaluation.gerer_siennes")
        .map_err(|_| Erreur::interdit("evaluation.gerer_toutes"))?;
    Ok(false)
}

/// Une classe à choisir, avec son cycle et son niveau.
pub(crate) struct ClasseLisible {
    pub id: ClasseId,
    pub nom: String,
    /// « Primaire · CM2 ».
    pub groupe: String,
    /// Vrai : la personne en est titulaire.
    pub titulaire: bool,
}

/// Les classes de l'année dont la personne lit les moyennes, dans l'ordre de l'école.
pub(crate) async fn classes_aux_moyennes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    toutes: bool,
) -> Result<Vec<ClasseLisible>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT c.id, c.nom, y.libelle || ' · ' || v.libelle AS "groupe!",
                  EXISTS (SELECT 1 FROM enseignant n
                           WHERE n.id = c.titulaire_id AND n.utilisateur_id = $4
                             AND n.deleted_at IS NULL) AS "titulaire!"
             FROM classe c
             JOIN cycle y ON y.id = c.cycle_id
             JOIN niveau v ON v.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND ($3 OR EXISTS (
                    SELECT 1 FROM enseignant n
                     WHERE n.utilisateur_id = $4 AND n.ecole_id = $1 AND n.deleted_at IS NULL
                       AND (c.titulaire_id = n.id
                            OR EXISTS (SELECT 1 FROM attribution a
                                        WHERE a.classe_id = c.id AND a.enseignant_id = n.id
                                          AND a.deleted_at IS NULL))))
            ORDER BY y.ordre, v.ordre, c.nom, c.id"#,
        ctx.ecole_id.0,
        annee,
        toutes,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseLisible {
        id: ClasseId(c.id),
        nom: c.nom,
        groupe: c.groupe,
        titulaire: c.titulaire,
    })
    .collect())
}

/// Les moyennes de la classe à ce jour, calculées à la demande, jamais stockées (D29).
pub async fn moyennes_provisoires(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
) -> Result<ResultatsDeClasse, Erreur> {
    let mut cx = pool.acquire().await?;
    if !lit_toutes_les_moyennes(&mut cx, ctx).await? {
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM classe
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        let siennes = classes_aux_moyennes(&mut cx, ctx, annee, false).await?;
        if !siennes.iter().any(|c| c.id == classe) {
            return Err(Erreur::interdit("evaluation.gerer_toutes"));
        }
    }
    resultats_de_la_classe(&mut cx, ctx, classe, periode, None).await
}
