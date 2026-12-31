//! « Moyennes de la classe » (B26, D-085) : les moyennes d'une classe pour une période, et ce
//! qui manque encore. Tant que la période est ouverte, elles se calculent à la demande (D29) ;
//! une fois clôturée, on lit les bulletins figés, sans rien recalculer (D43).

use std::collections::BTreeMap;

use domaine::annee::Centiemes;
use domaine::id::{AttributionId, CalendrierPeriodeId, ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::conduite::{ClasseChoix, PeriodeChoix};
use super::jauge::part;
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::evaluation::bulletins::charger;
use crate::evaluation::lecture::{
    classes_aux_moyennes, lit_toutes_les_moyennes, resultats_de_la_classe,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeMoyennes {
    #[default]
    Tous,
    /// La moitié de la base ou plus.
    Atteinte,
    EnDessous,
    /// Il manque au moins une note.
    ACompleter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrdreMoyennes {
    #[default]
    Rang,
    Nom,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeMoyennes {
    pub classe: Option<ClasseId>,
    pub periode: Option<CalendrierPeriodeId>,
    pub groupe: Option<GroupeMoyennes>,
    pub ordre: Option<OrdreMoyennes>,
    pub texte: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteMoyennes {
    pub groupe: GroupeMoyennes,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Les repères de la classe, prêts à montrer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Reperes {
    pub moyenne: String,
    pub plus_haute: String,
    pub plus_basse: String,
    /// « sur 20 ».
    pub bareme: String,
}

/// Une matière de la classe : sa moyenne, et ce qui lui manque.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereDeClasse {
    pub libelle: String,
    /// « Coefficient 4 », « Hors de la moyenne ».
    pub coefficient: String,
    pub moyenne: Option<String>,
    /// La moyenne sur le barème, de 0 à 100, pour la dessiner.
    pub part: Option<u8>,
    /// « 3 notes manquent : Devoir du 02/11/2026 » ; vide : rien à signaler.
    pub etat: Option<String>,
    pub ton: &'static str,
    /// Le cours où saisir ce qui manque, si la personne le peut.
    pub saisir: Option<AttributionId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereDeLEleve {
    pub libelle: String,
    pub coefficient: String,
    pub moyenne: Option<String>,
    pub rang: Option<String>,
    /// « Classe : 11,20 ».
    pub classe: Option<String>,
    pub manque: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneMoyenne {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « 1er », « 1re », « 2e ex æquo » ; vide : sans moyenne, donc pas classé (D44).
    pub rang: Option<String>,
    pub moyenne: Option<String>,
    pub mention: Option<String>,
    pub ton: &'static str,
    /// « 2 notes manquent ».
    pub manque: Option<String>,
    pub matieres: Vec<MatiereDeLEleve>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranMoyennes {
    pub titre: &'static str,
    pub resume: String,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    pub periodes: Vec<PeriodeChoix>,
    pub periode: Option<CalendrierPeriodeId>,
    /// Vrai : les moyennes des bulletins, qui ne bougent plus.
    pub definitives: bool,
    /// « Moyennes provisoires : elles changent à chaque note. »
    pub nature: String,
    pub reperes: Option<Reperes>,
    pub matieres: Vec<MatiereDeClasse>,
    pub cartes: Vec<CarteMoyennes>,
    pub ordre: OrdreMoyennes,
    pub lignes: Vec<LigneMoyenne>,
    pub compte: String,
    pub vide: Option<String>,
    pub filtre: bool,
    pub bloque: Option<&'static str>,
}

pub(super) fn pluriel(n: usize, un: &str, plusieurs: &str) -> String {
    format!(
        "{} {}",
        nombre(n as i64),
        if n > 1 { plusieurs } else { un }
    )
}

/// « 11,00 », « 10,67 » : une moyenne garde ses deux décimales, les colonnes s'alignent.
pub(crate) fn moyenne_fr(v: Centiemes) -> String {
    let c = v.en_centiemes();
    format!("{},{:02}", c / 100, c % 100)
}

/// D44 : le rang, et s'il est partagé.
pub(crate) fn rang_fr(rang: u32, partage: bool, fille: bool) -> String {
    let r = match (rang, fille) {
        (1, true) => "1re".to_owned(),
        (1, false) => "1er".to_owned(),
        (n, _) => format!("{n}e"),
    };
    if partage { format!("{r} ex æquo") } else { r }
}

/// La même forme pour le calcul du jour et pour le bulletin figé.
struct Matiere {
    /// Vide : la conduite.
    programme: Option<Uuid>,
    libelle: String,
    /// Vide : montrée, hors de la moyenne.
    coefficient: Option<Centiemes>,
    moyenne: Option<Centiemes>,
    rang: Option<u32>,
    moyenne_classe: Option<Centiemes>,
}

struct Eleve {
    inscription: Uuid,
    nom: String,
    moyenne: Option<Centiemes>,
    rang: Option<u32>,
    mention: Option<String>,
    matieres: Vec<Matiere>,
}

struct Resultats {
    base: Centiemes,
    /// Moyenne de la classe, la plus haute, la plus basse.
    reperes: Option<(Centiemes, Centiemes, Centiemes)>,
    /// Les matières de la classe (rang et moyenne d'élève vides).
    matieres: Vec<Matiere>,
    eleves: Vec<Eleve>,
}

/// Une note attendue : la date est passée, l'élève était là, rien n'est saisi (D-061 point 1).
struct Manquante {
    inscription: Uuid,
    programme: Uuid,
    evaluation: Uuid,
    /// Vrai : une évaluation de cette classe ; faux : de l'ancienne classe de l'élève.
    ici: bool,
    titre: String,
}

/// Le calcul du jour. La période finie, les élèves sont ceux du futur bulletin : présents le
/// dernier jour (D-022 point 2) **[AMÉLIORATION]**.
async fn provisoires(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
    fin: Date,
    le: Date,
) -> Result<Resultats, Erreur> {
    let r = resultats_de_la_classe(cx, ctx, classe, periode, (le > fin).then_some(fin)).await?;
    let lignes = sqlx::query!(
        r#"SELECT p.id, p.matiere_id, m.libelle, (p.coefficient * 100)::int8 AS "coefficient!",
                  p.serie_id
             FROM classe c
             JOIN programme p ON p.annee_scolaire_id = c.annee_scolaire_id
                             AND p.niveau_id = c.niveau_id AND p.deleted_at IS NULL
             JOIN matiere m ON m.id = p.matiere_id
            WHERE c.id = $1 ORDER BY m.libelle"#,
        classe.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let conduite = |moyenne, rang| {
        r.conduite.as_ref().map(|k| Matiere {
            programme: None,
            libelle: "Conduite".into(),
            coefficient: k.coefficient,
            moyenne,
            rang,
            moyenne_classe: k.moyenne_classe,
        })
    };
    // Les matières de la classe : celles que le calcul a retenues (le programme de sa série).
    let mut matieres: Vec<Matiere> = lignes
        .into_iter()
        .filter(|l| r.moyennes_matieres.contains_key(&l.id))
        .map(|l| Matiere {
            programme: Some(l.id),
            libelle: l.libelle,
            coefficient: Some(Centiemes::depuis_centiemes(l.coefficient)),
            moyenne: None,
            rang: None,
            moyenne_classe: r.moyennes_matieres.get(&l.id).copied().flatten(),
        })
        .collect();
    matieres.extend(conduite(None, None));
    let eleves = r
        .eleves
        .iter()
        .map(|e| {
            let mut siennes: Vec<Matiere> = e
                .matieres
                .iter()
                .map(|m| Matiere {
                    programme: Some(m.programme),
                    libelle: m.matiere_libelle.clone(),
                    coefficient: Some(m.coefficient),
                    moyenne: m.moyenne,
                    rang: m.rang,
                    moyenne_classe: r.moyennes_matieres.get(&m.programme).copied().flatten(),
                })
                .collect();
            siennes.sort_by(|a, b| a.libelle.cmp(&b.libelle));
            siennes.extend(conduite(e.note_conduite, e.rang_conduite));
            Eleve {
                inscription: e.inscription.0,
                nom: nom_affiche(&e.nom, &e.prenom, e.suffixe_homonyme),
                moyenne: e.moyenne_generale,
                rang: e.rang,
                mention: e.mention.clone(),
                matieres: siennes,
            }
        })
        .collect();
    Ok(Resultats {
        base: r.base_notation,
        reperes: r
            .moyenne_classe
            .zip(r.moyenne_max)
            .zip(r.moyenne_min)
            .map(|((m, h), b)| (m, h, b)),
        matieres,
        eleves,
    })
}

/// Les bulletins figés de la classe (D43) : rien n'est recalculé.
async fn figes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
) -> Result<Option<Resultats>, Erreur> {
    let bulletins = charger(cx, ctx.ecole_id, None, Some((classe.0, periode.0))).await?;
    let Some(premier) = bulletins.first() else {
        return Ok(None);
    };
    let base = premier.base_notation;
    let reperes = premier
        .moyenne_classe
        .zip(premier.moyenne_max)
        .zip(premier.moyenne_min)
        .map(|((m, h), b)| (m, h, b));
    let mut matieres: BTreeMap<(bool, String), Matiere> = BTreeMap::new();
    let mut eleves = Vec::with_capacity(bulletins.len());
    for b in bulletins {
        let comptee = b.lignes.iter().any(|l| l.conduite);
        let mut siennes = Vec::with_capacity(b.lignes.len() + 1);
        for l in b.lignes {
            matieres
                .entry((l.conduite, l.matiere.clone()))
                .or_insert_with(|| Matiere {
                    programme: None,
                    libelle: l.matiere.clone(),
                    coefficient: l.coefficient,
                    moyenne: None,
                    rang: None,
                    moyenne_classe: l.moyenne_classe,
                });
            siennes.push((
                l.conduite,
                Matiere {
                    programme: None,
                    libelle: l.matiere,
                    coefficient: l.coefficient,
                    moyenne: l.moyenne,
                    rang: l.rang.map(|r| r as u32),
                    moyenne_classe: l.moyenne_classe,
                },
            ));
        }
        // La conduite affichée hors de la moyenne n'a pas de ligne : sa note est sur le bulletin.
        if !comptee && b.note_conduite.is_some() {
            siennes.push((
                true,
                Matiere {
                    programme: None,
                    libelle: "Conduite".into(),
                    coefficient: None,
                    moyenne: b.note_conduite,
                    rang: None,
                    moyenne_classe: None,
                },
            ));
        }
        siennes.sort_by(|a, b| (a.0, &a.1.libelle).cmp(&(b.0, &b.1.libelle)));
        eleves.push(Eleve {
            inscription: b.inscription.0,
            nom: nom_affiche(&b.nom, &b.prenom, b.suffixe_homonyme),
            moyenne: b.moyenne_generale,
            rang: b.rang.map(|r| r as u32),
            mention: b.mention,
            matieres: siennes.into_iter().map(|m| m.1).collect(),
        });
    }
    Ok(Some(Resultats {
        base,
        reperes,
        matieres: matieres.into_values().collect(),
        eleves,
    }))
}

/// Les notes attendues des élèves montrés, chaîne d'inscriptions comprise (D33) : une note
/// oubliée dans l'ancienne classe reste due (E-125). S'y ajoutent, pour les matières, les élèves
/// passés de cette classe à une autre ; un départ définitif n'attend plus de bulletin.
async fn notes_attendues(
    cx: &mut PgConnection,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
    inscriptions: &[Uuid],
    le: Date,
) -> Result<Vec<Manquante>, Erreur> {
    Ok(sqlx::query!(
        r#"WITH RECURSIVE chaine (racine, id) AS (
               SELECT id, id FROM inscription WHERE id = ANY($1)
               UNION ALL
               SELECT c.racine, i.inscription_origine_id
                 FROM chaine c JOIN inscription i ON i.id = c.id
                WHERE i.inscription_origine_id IS NOT NULL
           ), suivies (racine, id) AS (
               SELECT racine, id FROM chaine
               UNION ALL
               SELECT i.id, i.id FROM inscription i
                WHERE i.classe_id = $4 AND i.deleted_at IS NULL
                  AND NOT EXISTS (SELECT 1 FROM chaine c WHERE c.id = i.id)
                  AND EXISTS (SELECT 1 FROM inscription s
                               WHERE s.inscription_origine_id = i.id AND s.deleted_at IS NULL)
           )
           SELECT s.racine AS "racine!", a.programme_id, e.id AS evaluation, e.date,
                  t.libelle AS genre, e.classe_id, k.nom AS classe_nom
             FROM calendrier_periode voulue
             CROSS JOIN suivies s
             JOIN inscription i ON i.id = s.id
             JOIN classe k ON k.id = i.classe_id
             JOIN evaluation e ON e.classe_id = i.classe_id
                              AND e.deleted_at IS NULL AND e.date <= $3
                              AND e.date >= i.date_entree
                              AND (i.date_sortie IS NULL OR e.date <= i.date_sortie)
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
                                       AND cp.periode_id = voulue.periode_id
             JOIN attribution a ON a.id = e.attribution_id
             JOIN type_evaluation t ON t.id = e.type_evaluation_id
            WHERE voulue.id = $2
              AND (e.classe_id = $4 OR NOT outil_periode_fermee(cp.id, e.classe_id))
              -- Un examen blanc publié n'attend plus de note (D-105).
              AND NOT EXISTS (SELECT 1 FROM epreuve_examen_blanc b
                               JOIN session_examen_blanc x ON x.id = b.session_id
                              WHERE b.id = e.epreuve_examen_blanc_id AND x.statut = 'publiee')
              AND NOT EXISTS (SELECT 1 FROM note n
                               WHERE n.evaluation_id = e.id AND n.inscription_id = i.id
                                 AND n.deleted_at IS NULL AND n.statut <> 'non_saisie')
            ORDER BY e.date, e.id"#,
        inscriptions,
        periode.0,
        le,
        classe.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let ici = r.classe_id == classe.0;
        let mut titre = format!("{} du {}", r.genre, date_fr(r.date));
        if !ici {
            titre.push_str(&format!(" ({})", r.classe_nom));
        }
        Manquante {
            inscription: r.racine,
            programme: r.programme_id,
            evaluation: r.evaluation,
            ici,
            titre,
        }
    })
    .collect())
}

/// « 3 notes manquent : Devoir du 02/11/2026, Composition du 10/12/2026 ».
fn manque_en_detail(manquantes: &[&Manquante]) -> Option<String> {
    if manquantes.is_empty() {
        return None;
    }
    let mut titres: Vec<(Uuid, &str)> = Vec::new();
    for m in manquantes {
        if !titres.iter().any(|t| t.0 == m.evaluation) {
            titres.push((m.evaluation, &m.titre));
        }
    }
    let autres = titres.len().saturating_sub(2);
    let mut noms = titres
        .iter()
        .take(2)
        .map(|t| t.1)
        .collect::<Vec<_>>()
        .join(", ");
    if autres > 0 {
        noms.push_str(&format!(" et {}", pluriel(autres, "autre", "autres")));
    }
    Some(format!(
        "{} : {noms}",
        pluriel(manquantes.len(), "note manque", "notes manquent")
    ))
}

fn coefficient_fr(c: Option<Centiemes>) -> String {
    match c {
        Some(c) => format!("Coefficient {c}"),
        None => "Hors de la moyenne".into(),
    }
}

/// L'écran : une classe, une période.
pub async fn ecran_moyennes(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeMoyennes,
    le: Date,
) -> Result<EcranMoyennes, Erreur> {
    let mut cx = pool.acquire().await?;
    let toutes = lit_toutes_les_moyennes(&mut cx, ctx).await?;
    let droits = droits::de(&mut cx, ctx).await?;
    let note_toutes = droits.exiger("evaluation.gerer_toutes").is_ok();
    let note_siennes = droits.exiger("evaluation.gerer_siennes").is_ok();
    let groupe = d.groupe.unwrap_or_default();
    let ordre = d.ordre.unwrap_or_default();
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let mut e = EcranMoyennes {
        titre: "Moyennes de la classe",
        resume: String::new(),
        classes: Vec::new(),
        classe: None,
        periodes: Vec::new(),
        periode: None,
        definitives: false,
        nature: String::new(),
        reperes: None,
        matieres: Vec::new(),
        cartes: Vec::new(),
        ordre,
        lignes: Vec::new(),
        compte: String::new(),
        vide: None,
        filtre: groupe != GroupeMoyennes::Tous || cle.is_some(),
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    e.classes = classes_aux_moyennes(&mut cx, ctx, annee.0, toutes)
        .await?
        .into_iter()
        .map(|c| ClasseChoix {
            classe: c.id,
            libelle: c.nom,
            groupe: c.groupe,
        })
        .collect();
    let Some(classe) = d
        .classe
        .and_then(|k| e.classes.iter().find(|c| c.classe == k))
        .or(e.classes.first())
        .cloned()
    else {
        e.bloque = Some(if toutes {
            "Aucune classe cette année."
        } else {
            "Vous n'enseignez dans aucune classe cette année."
        });
        return Ok(e);
    };
    e.classe = Some(classe.classe);

    let periodes = sqlx::query!(
        r#"SELECT cp.id, ph.libelle, cp.date_debut, cp.date_fin,
                  outil_periode_fermee(cp.id, c.id) AS "fermee!"
             FROM classe c
             JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id
                              AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
             JOIN calendrier_periode cp ON cp.calendrier_id = k.id AND cp.deleted_at IS NULL
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE c.id = $1
            ORDER BY cp.date_debut"#,
        classe.classe.0
    )
    .fetch_all(&mut *cx)
    .await?;
    // La période demandée ; sinon la dernière commencée (en vacances, celle qui vient de finir).
    let Some(choisie) = d
        .periode
        .and_then(|p| periodes.iter().find(|r| r.id == p.0))
        .or_else(|| periodes.iter().rev().find(|r| r.date_debut <= le))
        .or(periodes.first())
    else {
        e.vide = Some("Le calendrier de cette classe n'a pas encore de période.".into());
        return Ok(e);
    };
    e.periodes = periodes
        .iter()
        .map(|r| PeriodeChoix {
            periode: CalendrierPeriodeId(r.id),
            libelle: format!(
                "{} · du {} au {}{}",
                r.libelle,
                date_fr(r.date_debut),
                date_fr(r.date_fin),
                if r.fermee {
                    " · clôturée"
                } else if (r.date_debut..=r.date_fin).contains(&le) {
                    " · en cours"
                } else {
                    ""
                }
            ),
        })
        .collect();
    let periode = CalendrierPeriodeId(choisie.id);
    e.periode = Some(periode);
    e.definitives = choisie.fermee;

    let r = if choisie.fermee {
        e.nature = "Période clôturée : ce sont les moyennes des bulletins.".into();
        figes(&mut cx, ctx, classe.classe, periode).await?
    } else {
        e.nature =
            "Moyennes provisoires : elles changent à chaque note, jusqu'à la clôture.".into();
        Some(provisoires(&mut cx, ctx, classe.classe, periode, choisie.date_fin, le).await?)
    };
    let debut = format!("{} · {}", classe.libelle, choisie.libelle);
    let Some(r) = r else {
        e.resume = debut;
        e.vide = Some("Aucun bulletin pour cette classe à cette période.".into());
        return Ok(e);
    };
    e.resume = match r.reperes {
        Some((m, _, _)) => format!(
            "{debut} · moyenne de la classe {} sur {}",
            moyenne_fr(m),
            r.base
        ),
        None => format!("{debut} · aucune moyenne pour l'instant"),
    };
    e.reperes = r.reperes.map(|(m, h, b)| Reperes {
        moyenne: moyenne_fr(m),
        plus_haute: moyenne_fr(h),
        plus_basse: moyenne_fr(b),
        bareme: format!("sur {}", r.base),
    });

    let ids: Vec<Uuid> = r.eleves.iter().map(|x| x.inscription).collect();
    let attendues = if choisie.fermee {
        Vec::new()
    } else {
        notes_attendues(&mut cx, classe.classe, periode, &ids, le).await?
    };
    let infos: BTreeMap<Uuid, (Uuid, String, bool, Option<String>)> = sqlx::query!(
        r#"SELECT i.id, l.id AS eleve, l.nom_recherche, l.sexe, m.matricule AS "matricule?"
             FROM inscription i JOIN eleve l ON l.id = i.eleve_id
             LEFT JOIN matricule_ecole m ON m.eleve_id = l.id AND m.ecole_id = i.ecole_id
                                        AND m.deleted_at IS NULL
            WHERE i.id = ANY($1)"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, (r.eleve, r.nom_recherche, r.sexe == "F", r.matricule)))
    .collect();
    // Qui enseigne chaque matière, et si elle a déjà une évaluation, et une qui compte.
    let cours: BTreeMap<Uuid, (Uuid, bool, Option<bool>)> = sqlx::query!(
        r#"SELECT a.programme_id, a.id,
                  coalesce(n.utilisateur_id = $4, false) AS "sien!",
                  (SELECT bool_or(e.compte_dans_moyenne) FROM evaluation e
                    WHERE e.attribution_id = a.id AND e.calendrier_periode_id = $2
                      AND e.date <= $3 AND e.deleted_at IS NULL) AS "compte?"
             FROM attribution a LEFT JOIN enseignant n ON n.id = a.enseignant_id
            WHERE a.classe_id = $1 AND a.deleted_at IS NULL"#,
        classe.classe.0,
        periode.0,
        le,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.programme_id, (r.id, r.sien, r.compte)))
    .collect();
    drop(cx);

    e.matieres = r
        .matieres
        .iter()
        .map(|m| {
            let mut vue = MatiereDeClasse {
                libelle: m.libelle.clone(),
                coefficient: coefficient_fr(m.coefficient),
                moyenne: m.moyenne_classe.map(moyenne_fr),
                part: m
                    .moyenne_classe
                    .map(|x| part(x.en_centiemes(), r.base.en_centiemes())),
                etat: None,
                ton: "neutre",
                saisir: None,
            };
            let Some(p) = m.programme else { return vue };
            let siennes: Vec<&Manquante> = attendues
                .iter()
                .filter(|x| x.ici && x.programme == p)
                .collect();
            vue.etat = match cours.get(&p) {
                None => Some("Aucun enseignant désigné".into()),
                Some(_) if !siennes.is_empty() => manque_en_detail(&siennes),
                Some((_, _, None)) if m.moyenne_classe.is_none() => {
                    Some("Pas encore d'évaluation".into())
                }
                Some((_, _, Some(false))) if m.moyenne_classe.is_none() => {
                    Some("Aucune évaluation ne compte encore dans la moyenne".into())
                }
                Some(_) => None,
            };
            if vue.etat.is_some() {
                vue.ton = "attention";
                vue.saisir = cours
                    .get(&p)
                    .filter(|c| note_toutes || (note_siennes && c.1))
                    .map(|c| AttributionId(c.0));
            }
            vue
        })
        .collect();

    let moitie = |m: Centiemes| m.en_centiemes() * 2 >= r.base.en_centiemes();
    let dans = |x: &Eleve, g: GroupeMoyennes| match g {
        GroupeMoyennes::Tous => true,
        GroupeMoyennes::Atteinte => x.moyenne.is_some_and(moitie),
        GroupeMoyennes::EnDessous => x.moyenne.is_some_and(|m| !moitie(m)),
        GroupeMoyennes::ACompleter => attendues.iter().any(|m| m.inscription == x.inscription),
    };
    let compte = |g| r.eleves.iter().filter(|x| dans(x, g)).count();
    let classes = r.eleves.iter().filter(|x| x.moyenne.is_some()).count();
    let seuil = Centiemes::depuis_centiemes(r.base.en_centiemes() / 2);
    let carte = |groupe_carte, titre, detail, ton| CarteMoyennes {
        groupe: groupe_carte,
        titre,
        nombre: nombre(compte(groupe_carte) as i64),
        detail,
        ton,
        actif: groupe == groupe_carte,
    };
    e.cartes = vec![
        carte(
            GroupeMoyennes::Tous,
            "Élèves",
            match r.eleves.len() - classes {
                0 => "tous classés".into(),
                n => format!("dont {n} sans moyenne"),
            },
            "neutre",
        ),
        carte(
            GroupeMoyennes::Atteinte,
            "Moyenne atteinte",
            format!("{seuil} ou plus"),
            "bon",
        ),
        carte(
            GroupeMoyennes::EnDessous,
            "Sous la moyenne",
            format!("moins de {seuil}"),
            "neutre",
        ),
    ];
    if !e.definitives {
        let n = compte(GroupeMoyennes::ACompleter);
        e.cartes.push(carte(
            GroupeMoyennes::ACompleter,
            "Notes manquantes",
            "élèves à compléter".into(),
            if n == 0 { "bon" } else { "attention" },
        ));
    }

    // Un rang partagé se dit : « 2e ex æquo ».
    let mut partages: BTreeMap<u32, usize> = BTreeMap::new();
    let mut partages_matiere: BTreeMap<(String, u32), usize> = BTreeMap::new();
    for x in &r.eleves {
        if let Some(n) = x.rang {
            *partages.entry(n).or_default() += 1;
        }
        for m in &x.matieres {
            if let Some(n) = m.rang {
                *partages_matiere.entry((m.libelle.clone(), n)).or_default() += 1;
            }
        }
    }
    let brut = d.texte.as_deref().map(str::trim).unwrap_or("");
    let mut choisis: Vec<&Eleve> = r
        .eleves
        .iter()
        .filter(|x| {
            dans(x, groupe)
                && cle.as_ref().is_none_or(|c| {
                    infos.get(&x.inscription).is_some_and(|i| {
                        i.1.contains(c.as_str())
                            || i.3.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(brut))
                    })
                })
        })
        .collect();
    // Le calcul et les bulletins viennent par nom ; le tri par rang garde cet ordre à égalité.
    if ordre == OrdreMoyennes::Rang {
        choisis.sort_by_key(|x| x.rang.unwrap_or(u32::MAX));
    }
    e.lignes = choisis
        .into_iter()
        .map(|x| {
            let info = infos.get(&x.inscription);
            let fille = info.is_some_and(|i| i.2);
            let siennes: Vec<&Manquante> = attendues
                .iter()
                .filter(|m| m.inscription == x.inscription)
                .collect();
            LigneMoyenne {
                inscription: InscriptionId(x.inscription),
                eleve: EleveId(info.map_or(Uuid::nil(), |i| i.0)),
                nom_affiche: x.nom.clone(),
                rang: x
                    .rang
                    .map(|n| rang_fr(n, partages.get(&n).is_some_and(|p| *p > 1), fille)),
                moyenne: x.moyenne.map(moyenne_fr),
                mention: x.mention.clone(),
                ton: match x.moyenne {
                    Some(m) if moitie(m) => "bon",
                    Some(_) => "attention",
                    None => "neutre",
                },
                manque: (!siennes.is_empty())
                    .then(|| pluriel(siennes.len(), "note manque", "notes manquent")),
                matieres: x
                    .matieres
                    .iter()
                    .map(|m| MatiereDeLEleve {
                        libelle: m.libelle.clone(),
                        coefficient: coefficient_fr(m.coefficient),
                        moyenne: m.moyenne.map(moyenne_fr),
                        rang: m.rang.map(|n| {
                            let partage = partages_matiere
                                .get(&(m.libelle.clone(), n))
                                .is_some_and(|p| *p > 1);
                            rang_fr(n, partage, fille)
                        }),
                        classe: m
                            .moyenne_classe
                            .map(|c| format!("Classe : {}", moyenne_fr(c))),
                        manque: m.programme.and_then(|p| {
                            let l: Vec<&Manquante> = siennes
                                .iter()
                                .copied()
                                .filter(|s| s.programme == p)
                                .collect();
                            manque_en_detail(&l)
                        }),
                    })
                    .collect(),
            }
        })
        .collect();
    if e.lignes.is_empty() {
        e.vide = Some(
            match groupe {
                _ if r.eleves.is_empty() => "Aucun élève dans cette classe.",
                _ if cle.is_some() => "Aucun élève ne correspond à cette recherche.",
                GroupeMoyennes::ACompleter => "Toutes les notes attendues sont saisies.",
                GroupeMoyennes::EnDessous => "Aucun élève sous la moyenne.",
                GroupeMoyennes::Atteinte => "Aucun élève n'a encore atteint la moyenne.",
                GroupeMoyennes::Tous => "Aucun élève dans cette classe.",
            }
            .into(),
        );
    } else {
        e.compte = pluriel(e.lignes.len(), "élève", "élèves");
    }
    Ok(e)
}
