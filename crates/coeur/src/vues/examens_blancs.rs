//! « Examens blancs » (B45, D-105) : préparer une session (niveau, dates, épreuves), la lancer,
//! suivre les notes, publier les résultats (D109, D110, D-047). Les notes se tapent sur la feuille
//! ordinaire : pas de double saisie. Les examens nationaux, eux, ne sont pas de l'école.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::{Evenement, StatutAnnee, StatutSessionExamen};
use domaine::id::{
    AnneeScolaireId, ClasseId, EnseignantId, EpreuveExamenBlancId, EvaluationId, InscriptionId,
    SessionExamenBlancId,
};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, Time};
use uuid::Uuid;

use super::classes::{AnneeChoix, enumerer, pluriel};
use super::conduite::ClasseChoix;
use super::jauge::{Jauge, part};
use super::liste::PAR_PAGE;
use super::moyennes::{moyenne_fr, rang_fr};
use super::nom_affiche;
use super::publication::jour_et_date;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::heure;
use crate::examens::blancs::{
    self, DemandeEpreuve, DemandeSession, GERER, NOTER_SIENNES, attributions_manquantes,
    jours_de_la_session, pondere,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onglet {
    Epreuves,
    Notes,
    Resultats,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VueExamens {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    /// La session ouverte ; vide : la liste.
    pub session: Option<SessionExamenBlancId>,
    /// Vide : l'étape où en est la session.
    pub onglet: Option<Onglet>,
    /// Les résultats d'une classe.
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteSession {
    pub session: SessionExamenBlancId,
    pub version: i64,
    /// « CEE blanc n°1 ».
    pub titre: String,
    /// « Primaire · CM2 », « Lycée · Terminale · Sciences mathématiques ».
    pub pour: String,
    /// « du 02/11/2026 au 06/11/2026 ».
    pub quand: String,
    /// « Trimestre 1 ».
    pub periode: String,
    pub moyennes: &'static str,
    pub etat: &'static str,
    pub ton: &'static str,
    pub statut: StatutSessionExamen,
    /// Les notes saisies, une fois lancée.
    pub jauge: Option<Jauge>,
    /// Ce qui vient ensuite : « 8 épreuves », « 96 élèves classés ».
    pub suite: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeSessions {
    pub titre: &'static str,
    pub sessions: Vec<CarteSession>,
}

/// Un niveau (et sa série) à qui faire passer un examen, avec ce qu'on propose.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PourQui {
    /// « Collège ».
    pub groupe: String,
    pub niveau: String,
    pub serie: Option<String>,
    /// « 10e année · prépare le BEPC ».
    pub libelle: String,
    /// « 3 classes ».
    pub classes: String,
    /// « BEPC blanc n°2 ».
    pub nom_propose: String,
    pub peut_compter: bool,
    /// Pourquoi la session ne peut pas compter dans les moyennes.
    pub pourquoi: Option<String>,
    /// « Dans une seule période : Trimestre 1, du 01/10/2026 au 20/12/2026. »
    pub dates: String,
    pub du: Option<Date>,
    pub au: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheSession {
    pub libelle: String,
    pub niveau: String,
    pub serie: Option<String>,
    pub date_debut: Date,
    pub date_fin: Date,
    pub compte_dans_moyennes: bool,
    /// Le niveau ne change plus dès qu'il y a une épreuve.
    pub niveau_fixe: Option<&'static str>,
}

/// Ce que la fiche d'une épreuve reprend pour la modifier.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheEpreuve {
    pub matiere: String,
    pub coefficient: String,
    pub note_sur: String,
    pub date: Date,
    /// « 08:00 », ou vide.
    pub heure_debut: String,
    pub heure_fin: String,
    pub correcteur: Option<EnseignantId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EpreuveDite {
    pub epreuve: EpreuveExamenBlancId,
    pub version: i64,
    pub matiere: String,
    /// « 08:00 à 10:00 », « Sans horaire ».
    pub heures: String,
    /// « Coefficient 4 · sur 20 ».
    pub detail: String,
    /// « Corrigée par Fanta Sylla », « Corrigée par l'enseignant de chaque classe ».
    pub par: String,
    /// « En même temps que Français ».
    pub signal: Option<String>,
    pub fiche: FicheEpreuve,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JourEpreuves {
    /// « Lundi 02/11/2026 ».
    pub jour: String,
    /// « Jour de repos », « Fête nationale » : signalé, jamais refusé.
    pub ferme: Option<String>,
    pub epreuves: Vec<EpreuveDite>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereAuProgramme {
    pub code: String,
    pub libelle: String,
    pub coefficient: String,
    /// Elle a déjà son épreuve.
    pub posee: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CorrecteurChoix {
    pub enseignant: EnseignantId,
    /// « SYLLA Fanta · Mathématiques, Français ».
    pub libelle: String,
}

/// Un geste, ce qu'il fait et ce qu'il demande.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Geste {
    pub bouton: String,
    pub question: String,
    pub detail: Option<String>,
    /// À regarder avant : des notes manquent, un jour fermé.
    pub attention: Option<String>,
}

/// Ce qui empêche de lancer, et où le régler.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Empechement {
    pub phrase: String,
    pub details: Vec<String>,
    /// Vide : ici même.
    pub ecran: &'static str,
    pub bouton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleDEpreuve {
    pub evaluation: EvaluationId,
    pub classe: String,
    /// « 18 sur 32 ».
    pub compte: String,
    pub complete: bool,
    /// La personne peut l'ouvrir ; `a_noter` : c'est à elle de la remplir.
    pub ouvrable: bool,
    pub a_noter: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EpreuveSuivie {
    pub epreuve: EpreuveExamenBlancId,
    pub matiere: String,
    /// « Lundi 02/11/2026 · 08:00 à 10:00 ».
    pub quand: String,
    pub par: String,
    pub jauge: Jauge,
    pub feuilles: Vec<FeuilleDEpreuve>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseResultats {
    pub classe: String,
    /// « 10,45 ».
    pub moyenne: String,
    /// « 18 élèves sur 32 ont la moyenne ».
    pub jauge: Jauge,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneResultat {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub classe: String,
    /// « 1er », « 2e ex æquo » ; vide : pas classé.
    pub rang: Option<String>,
    pub moyenne: Option<String>,
    pub mention: Option<String>,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ResultatsDeSession {
    /// « Publiés le 20/11/2026 ».
    pub publies: String,
    /// « 10,45 » et « sur 20 ».
    pub moyenne: String,
    pub bareme: String,
    pub reussite: Jauge,
    /// « 2 élèves sans aucune note : pas de moyenne, pas de rang. »
    pub sans_moyenne: Option<String>,
    /// Plus d'une classe : la moyenne de chacune.
    pub par_classe: Vec<ClasseResultats>,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    pub lignes: Vec<LigneResultat>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    /// La liste à afficher se donne à qui organise les examens, année clôturée comprise.
    pub peut_imprimer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OngletVu {
    pub onglet: Onglet,
    pub libelle: &'static str,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SessionOuverte {
    pub carte: CarteSession,
    pub onglets: Vec<OngletVu>,
    pub onglet: Onglet,
    /// De quoi la modifier, tant qu'elle se prépare.
    pub fiche: Option<FicheSession>,
    /// Le barème habituel du cycle, « 20 » : proposé pour une épreuve nouvelle.
    pub bareme: String,
    pub jours: Vec<JourEpreuves>,
    pub matieres: Vec<MatiereAuProgramme>,
    pub correcteurs: Vec<CorrecteurChoix>,
    /// « Ajouter les 7 matières du programme ».
    pub completer: Option<String>,
    pub empechements: Vec<Empechement>,
    pub suivi: Vec<EpreuveSuivie>,
    /// Une classe ouverte après le lancement n'a pas de feuille.
    pub sans_feuille: Option<String>,
    pub resultats: Option<ResultatsDeSession>,
    pub lancer: Option<Geste>,
    pub revenir: Option<Geste>,
    pub publier: Option<Geste>,
    pub rouvrir: Option<Geste>,
    pub retirer: Option<Geste>,
    /// Pourquoi elle ne se corrige pas d'ici, et où aller.
    pub corriger: Option<Empechement>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranExamens {
    pub titre: &'static str,
    pub resume: String,
    pub annee: Option<AnneeScolaireId>,
    pub annees: Vec<AnneeChoix>,
    pub groupes: Vec<GroupeSessions>,
    pub vide: Option<&'static str>,
    pub bloque: Option<&'static str>,
    pub ferme: Option<&'static str>,
    pub peut_gerer: bool,
    /// Les niveaux de l'école cette année, pour créer ou modifier.
    pub pour_qui: Vec<PourQui>,
    /// Pourquoi on ne peut pas créer (« Aucune classe cette année… »).
    pub creation_impossible: Option<Empechement>,
    pub ouverte: Option<SessionOuverte>,
    pub fait: Option<String>,
}

// --- Lectures communes ------------------------------------------------------------------------

/// « le 02/11/2026 », « du 02/11/2026 au 06/11/2026 ».
fn dates(du: Date, au: Date) -> String {
    if du == au {
        format!("le {}", date_fr(du))
    } else {
        format!("du {} au {}", date_fr(du), date_fr(au))
    }
}

fn majuscule(s: &str) -> String {
    super::edt::majuscule(s)
}

/// « 08:00 à 10:00 », « à partir de 08:00 ».
fn heures(debut: Option<Time>, fin: Option<Time>) -> Option<String> {
    match (debut, fin) {
        (Some(d), Some(f)) => Some(format!("{} à {}", heure(d), heure(f))),
        (Some(d), None) => Some(format!("à partir de {}", heure(d))),
        (None, Some(f)) => Some(format!("jusqu'à {}", heure(f))),
        (None, None) => None,
    }
}

fn pour(cycle: &str, niveau: &str, serie: Option<&str>) -> String {
    match serie {
        Some(s) => format!("{cycle} · {niveau} · {s}"),
        None => format!("{cycle} · {niveau}"),
    }
}

fn notes_dites(saisies: i64, attendues: i64) -> Jauge {
    Jauge {
        part: part(saisies, attendues),
        libelle: match (saisies, attendues) {
            (_, 0) => "Aucun élève à noter".to_owned(),
            (s, a) if s >= a => "Toutes les notes sont saisies".to_owned(),
            (s, a) => format!("{} sur {a}", pluriel(s, "note", "notes")),
        },
        ton: if attendues > 0 && saisies >= attendues {
            "bon"
        } else {
            "neutre"
        },
    }
}

struct Lue {
    id: Uuid,
    version: i64,
    libelle: String,
    niveau: String,
    niveau_id: Uuid,
    niveau_libelle: String,
    cycle: String,
    cycle_id: Uuid,
    serie: Option<String>,
    serie_id: Option<Uuid>,
    serie_libelle: Option<String>,
    calendrier: Uuid,
    periode: String,
    base: Centiemes,
    cloturee: bool,
    debut: Date,
    fin: Date,
    compte: bool,
    statut: StatutSessionExamen,
    epreuves: i64,
    classes: i64,
}

async fn lire_sessions(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Vec<Lue>, Erreur> {
    sqlx::query!(
        r#"SELECT s.id, s.version, s.libelle, n.code AS niveau, n.id AS niveau_id,
                  n.libelle AS niveau_libelle, y.libelle AS cycle, y.id AS cycle_id,
                  r.code AS "serie?", r.id AS "serie_id?", r.libelle AS "serie_libelle?",
                  cp.calendrier_id, p.libelle AS periode, cp.cloturee,
                  (k.base_notation * 100)::int8 AS "base!",
                  s.date_debut, s.date_fin, s.compte_dans_moyennes, s.statut,
                  (SELECT count(*) FROM epreuve_examen_blanc e
                    WHERE e.session_id = s.id AND e.deleted_at IS NULL) AS "epreuves!",
                  (SELECT count(*) FROM classe c
                    WHERE c.annee_scolaire_id = s.annee_scolaire_id AND c.niveau_id = s.niveau_id
                      AND c.serie_id IS NOT DISTINCT FROM s.serie_id
                      AND c.deleted_at IS NULL) AS "classes!"
             FROM session_examen_blanc s
             JOIN niveau n ON n.id = s.niveau_id
             JOIN cycle y ON y.id = n.cycle_id
             LEFT JOIN serie r ON r.id = s.serie_id
             JOIN calendrier_periode cp ON cp.id = s.calendrier_periode_id
             JOIN calendrier k ON k.id = cp.calendrier_id
             JOIN periode p ON p.id = cp.periode_id
            WHERE s.annee_scolaire_id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL
            ORDER BY s.date_debut, y.ordre, n.ordre, s.libelle"#,
        annee,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(Lue {
            id: r.id,
            version: r.version,
            libelle: r.libelle,
            niveau: r.niveau,
            niveau_id: r.niveau_id,
            niveau_libelle: r.niveau_libelle,
            cycle: r.cycle,
            cycle_id: r.cycle_id,
            serie: r.serie,
            serie_id: r.serie_id,
            serie_libelle: r.serie_libelle,
            calendrier: r.calendrier_id,
            periode: r.periode,
            base: Centiemes::depuis_centiemes(r.base),
            cloturee: r.cloturee,
            debut: r.date_debut,
            fin: r.date_fin,
            compte: r.compte_dans_moyennes,
            statut: r.statut.parse()?,
            epreuves: r.epreuves,
            classes: r.classes,
        })
    })
    .collect()
}

/// Une feuille de notes d'une session lancée : combien d'élèves, combien de notes.
struct Feuille {
    session: Uuid,
    epreuve: Uuid,
    evaluation: Uuid,
    classe: Uuid,
    classe_nom: String,
    attendues: i64,
    saisies: i64,
    /// Le compte de l'enseignant actuel de la matière dans la classe.
    enseignant: Option<Uuid>,
}

async fn lire_feuilles(cx: &mut PgConnection, sessions: &[Uuid]) -> Result<Vec<Feuille>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT b.session_id, b.id AS epreuve, e.id AS evaluation, c.id AS classe,
                  c.nom AS classe_nom, t.utilisateur_id AS "enseignant?",
                  k.attendues AS "attendues!", k.saisies AS "saisies!"
             FROM epreuve_examen_blanc b
             JOIN evaluation e ON e.epreuve_examen_blanc_id = b.id AND e.deleted_at IS NULL
             JOIN classe c ON c.id = e.classe_id
             JOIN attribution a ON a.id = e.attribution_id
             LEFT JOIN enseignant t ON t.id = a.enseignant_id AND t.deleted_at IS NULL
             CROSS JOIN LATERAL (
                 SELECT count(*) AS attendues, count(n.id) AS saisies
                   FROM inscription i
                   LEFT JOIN note n ON n.evaluation_id = e.id AND n.inscription_id = i.id
                                   AND n.deleted_at IS NULL AND n.statut <> 'non_saisie'
                  WHERE i.classe_id = e.classe_id AND i.deleted_at IS NULL
                    AND i.date_entree <= e.date
                    AND (i.date_sortie IS NULL OR i.date_sortie >= e.date)) k
            WHERE b.session_id = ANY($1) AND b.deleted_at IS NULL
            ORDER BY c.nom, c.id"#,
        sessions
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Feuille {
        session: r.session_id,
        epreuve: r.epreuve,
        evaluation: r.evaluation,
        classe: r.classe,
        classe_nom: r.classe_nom,
        attendues: r.attendues,
        saisies: r.saisies,
        enseignant: r.enseignant,
    })
    .collect())
}

fn somme(feuilles: &[&Feuille]) -> (i64, i64) {
    (
        feuilles.iter().map(|f| f.saisies).sum(),
        feuilles.iter().map(|f| f.attendues).sum(),
    )
}

fn carte(s: &Lue, feuilles: &[&Feuille], classes_publies: i64) -> CarteSession {
    let (saisies, attendues) = somme(feuilles);
    let (etat, ton, jauge, suite) = match s.statut {
        StatutSessionExamen::Preparation => (
            "En préparation",
            "neutre",
            None,
            Some(if s.epreuves == 0 {
                "Pas encore d'épreuve".to_owned()
            } else {
                pluriel(s.epreuves, "épreuve", "épreuves")
            }),
        ),
        StatutSessionExamen::EnCours => (
            if attendues > 0 && saisies >= attendues {
                "Prêt à publier"
            } else {
                "Notes à saisir"
            },
            if attendues > 0 && saisies >= attendues {
                "bon"
            } else {
                "attention"
            },
            Some(notes_dites(saisies, attendues)),
            None,
        ),
        StatutSessionExamen::Publiee => (
            "Publié",
            "bon",
            None,
            Some(pluriel(classes_publies, "élève classé", "élèves classés")),
        ),
    };
    CarteSession {
        session: SessionExamenBlancId(s.id),
        version: s.version,
        titre: s.libelle.clone(),
        pour: pour(&s.cycle, &s.niveau_libelle, s.serie_libelle.as_deref()),
        quand: dates(s.debut, s.fin),
        periode: s.periode.clone(),
        moyennes: if s.compte {
            "Compte dans les moyennes"
        } else {
            "Ne compte pas dans les moyennes"
        },
        etat,
        ton,
        statut: s.statut,
        jauge,
        suite,
    }
}

/// Les niveaux (et séries) qui ont une classe cette année, ceux d'un examen national d'abord dans
/// leur cycle dits comme tels, avec un nom qui n'est pas pris et les périodes ouvertes.
async fn pour_qui(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    pris: &BTreeSet<String>,
) -> Result<Vec<PourQui>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT y.libelle AS cycle, n.code AS niveau, n.libelle AS niveau_libelle,
                  r.code AS "serie?", r.libelle AS "serie_libelle?", x.code AS "examen?",
                  k.id AS "calendrier?", count(*) AS "classes!"
             FROM classe c
             JOIN niveau n ON n.id = c.niveau_id
             JOIN cycle y ON y.id = c.cycle_id
             LEFT JOIN serie r ON r.id = c.serie_id
             LEFT JOIN examen_national x ON x.niveau_id = n.id AND x.actif AND x.deleted_at IS NULL
             LEFT JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id
                                   AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
            WHERE c.annee_scolaire_id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL
            GROUP BY y.id, n.id, r.id, x.id, k.id
            ORDER BY y.ordre, n.ordre, r.libelle"#,
        annee,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let periodes = sqlx::query!(
        r#"SELECT cp.calendrier_id, p.libelle, cp.date_debut, cp.date_fin
             FROM calendrier_periode cp JOIN periode p ON p.id = cp.periode_id
             JOIN calendrier k ON k.id = cp.calendrier_id
            WHERE k.annee_scolaire_id = $1 AND k.deleted_at IS NULL AND cp.deleted_at IS NULL
              AND NOT cp.cloturee
            ORDER BY cp.date_debut"#,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut choix = Vec::with_capacity(lignes.len());
    for l in lignes {
        let compte = match l.calendrier {
            Some(k) => pondere(&mut *cx, k).await?,
            None => false,
        };
        let siennes: Vec<_> = periodes
            .iter()
            .filter(|p| Some(p.calendrier_id) == l.calendrier)
            .collect();
        let quoi = l.examen.as_deref().map_or_else(
            || format!("{} : examen blanc", l.niveau_libelle),
            |x| format!("{x} blanc"),
        );
        let serie = l
            .serie
            .as_deref()
            .map_or_else(String::new, |s| format!(" {s}"));
        let nom_propose = (1..)
            .map(|i| format!("{quoi}{serie} n°{i}"))
            .find(|n| !pris.contains(&n.to_lowercase()))
            .unwrap_or_default();
        let mut libelle = l.niveau_libelle.clone();
        if let Some(s) = &l.serie_libelle {
            libelle.push_str(&format!(" · {s}"));
        }
        if let Some(x) = &l.examen {
            libelle.push_str(&format!(" · classe du {x}"));
        }
        choix.push(PourQui {
            groupe: l.cycle.clone(),
            niveau: l.niveau,
            serie: l.serie,
            libelle,
            classes: pluriel(l.classes, "classe", "classes"),
            nom_propose,
            peut_compter: compte,
            pourquoi: (!compte).then(|| {
                format!(
                    "Le type « Examen blanc » n'a pas encore de poids au {} : le donner dans Année et calendrier.",
                    l.cycle.to_lowercase()
                )
            }),
            dates: match siennes.as_slice() {
                [] => "Aucune période ouverte pour ce niveau.".to_owned(),
                l => format!(
                    "Dans une seule période : {}.",
                    l.iter()
                        .map(|p| format!("{}, {}", p.libelle, dates(p.date_debut, p.date_fin)))
                        .collect::<Vec<_>>()
                        .join(" ; ")
                ),
            },
            du: siennes.first().map(|p| p.date_debut),
            au: siennes.last().map(|p| p.date_fin),
        });
    }
    Ok(choix)
}

// --- L'écran --------------------------------------------------------------------------------

/// L'écran « Examens blancs » au jour `le`. `examen_blanc.gerer`, ou `examen_blanc.noter_siennes`
/// pour lire et ouvrir ses feuilles.
pub async fn ecran_examens(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(NOTER_SIENNES).is_err() {
        d.exiger(GERER)?;
    }
    let gere = d.exiger(GERER).is_ok();
    let note_tout = gere || d.exiger("evaluation.gerer_toutes").is_ok();
    let annees = sqlx::query!(
        "SELECT s.id, a.code, s.statut
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let id = match vue.annee {
        Some(a) => Some(a.0),
        None => annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .map(|a| a.0.0)
            .or(annees.first().map(|a| a.id)),
    };
    let annee = annees.iter().find(|a| Some(a.id) == id);
    if annee.is_none() && vue.annee.is_some() {
        return Err(Erreur::Introuvable {
            entite: "année scolaire",
        });
    }
    let mut e = EcranExamens {
        titre: "Examens blancs",
        resume: String::new(),
        annee: annee.map(|a| a.id.into()),
        annees: if annees.len() > 1 {
            annees
                .iter()
                .map(|a| AnneeChoix {
                    annee: a.id.into(),
                    libelle: a.code.clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        groupes: Vec::new(),
        vide: None,
        bloque: None,
        ferme: None,
        peut_gerer: false,
        pour_qui: Vec::new(),
        creation_impossible: None,
        ouverte: None,
        fait: None,
    };
    let Some(annee) = annee else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    let vivante = annee.statut != StatutAnnee::Cloturee.as_str();
    e.peut_gerer = gere && vivante;
    e.ferme =
        (!vivante).then_some("Année clôturée : ses examens blancs se lisent, sans rien changer.");
    let sessions = lire_sessions(&mut cx, ctx, annee.id).await?;
    let lancees: Vec<Uuid> = sessions
        .iter()
        .filter(|s| {
            s.statut == StatutSessionExamen::EnCours || Some(s.id) == vue.session.map(|v| v.0)
        })
        .map(|s| s.id)
        .collect();
    let feuilles = lire_feuilles(&mut cx, &lancees).await?;
    let classes_publies: BTreeMap<Uuid, i64> = sqlx::query!(
        r#"SELECT r.session_id, count(r.rang) AS "n!" FROM resultat_examen_blanc r
            WHERE r.annee_scolaire_id = $1 AND r.ecole_id = $2 AND r.statut = 'valide'
              AND r.deleted_at IS NULL GROUP BY r.session_id"#,
        annee.id,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.session_id, r.n))
    .collect();
    let siennes =
        |s: &Lue| -> Vec<&Feuille> { feuilles.iter().filter(|f| f.session == s.id).collect() };
    let faite = |s: &Lue| {
        carte(
            s,
            &siennes(s),
            classes_publies.get(&s.id).copied().unwrap_or(0),
        )
    };
    e.groupes = [
        ("Notes en cours", StatutSessionExamen::EnCours),
        ("En préparation", StatutSessionExamen::Preparation),
        ("Publiés", StatutSessionExamen::Publiee),
    ]
    .into_iter()
    .map(|(titre, statut)| GroupeSessions {
        titre,
        sessions: sessions
            .iter()
            .filter(|s| s.statut == statut)
            .map(faite)
            .collect(),
    })
    .filter(|g| !g.sessions.is_empty())
    .collect();
    let combien = |statut| sessions.iter().filter(|s| s.statut == statut).count() as i64;
    let code = annee.code.clone();
    let mut dit: Vec<String> = Vec::new();
    for (n, un, plusieurs) in [
        (
            combien(StatutSessionExamen::EnCours),
            "examen à noter",
            "examens à noter",
        ),
        (
            combien(StatutSessionExamen::Preparation),
            "en préparation",
            "en préparation",
        ),
        (combien(StatutSessionExamen::Publiee), "publié", "publiés"),
    ] {
        if n > 0 {
            dit.push(pluriel(n, un, plusieurs));
        }
    }
    e.resume = if dit.is_empty() {
        code
    } else {
        format!("{code} · {}", enumerer(&dit))
    };
    if sessions.is_empty() {
        e.vide = Some(if gere {
            "Aucun examen blanc cette année. Créer le premier : l'école choisit le niveau et les dates, les épreuves se proposent toutes seules."
        } else {
            "Aucun examen blanc cette année."
        });
    }
    if e.peut_gerer {
        let pris: BTreeSet<String> = sessions
            .iter()
            .map(|s| s.libelle.trim().to_lowercase())
            .collect();
        e.pour_qui = pour_qui(&mut cx, ctx, annee.id, &pris).await?;
        if e.pour_qui.is_empty() {
            e.creation_impossible = Some(Empechement {
                phrase:
                    "Aucune classe n'est ouverte cette année : un examen blanc se fait par niveau."
                        .into(),
                details: Vec::new(),
                ecran: "reglages.classes",
                bouton: "Ouvrir les classes",
            });
        } else if e.pour_qui.iter().all(|p| p.du.is_none()) {
            e.creation_impossible = Some(Empechement {
                phrase: "Aucune période n'est ouverte cette année : un examen blanc se place dans une période.".into(),
                details: Vec::new(),
                ecran: "reglages.annee",
                bouton: "Année et calendrier",
            });
        }
    }
    if let Some(voulue) = vue.session {
        let s = sessions
            .iter()
            .find(|s| s.id == voulue.0)
            .ok_or(Erreur::Introuvable {
                entite: "session d'examen blanc",
            })?;
        let qui = Lecteur {
            gere: e.peut_gerer,
            organise: gere,
            note_tout,
            sienne: d.exiger("evaluation.gerer_siennes").is_ok(),
            corrige: d.exiger(NOTER_SIENNES).is_ok(),
        };
        let f = siennes(s);
        e.ouverte = Some(ouvrir(&mut cx, ctx, annee.id, s, faite(s), &f, vue, &qui, le).await?);
    }
    Ok(e)
}

/// Ce que la personne qui lit peut faire.
struct Lecteur {
    /// Organiser, dans une année ouverte.
    gere: bool,
    /// Organiser, quelle que soit l'année.
    organise: bool,
    note_tout: bool,
    /// Noter les évaluations de ses cours.
    sienne: bool,
    /// Corriger les épreuves qu'on lui donne.
    corrige: bool,
}

struct EpreuveLue {
    id: Uuid,
    version: i64,
    code: String,
    matiere: String,
    coefficient: Centiemes,
    note_sur: Centiemes,
    date: Date,
    debut: Option<Time>,
    fin: Option<Time>,
    correcteur: Option<Uuid>,
    correcteur_nom: Option<String>,
    correcteur_compte: Option<Uuid>,
}

impl EpreuveLue {
    fn par(&self) -> String {
        match &self.correcteur_nom {
            Some(n) => format!("Corrigée par {n}"),
            None => "Corrigée par l'enseignant de chaque classe".to_owned(),
        }
    }

    fn en_meme_temps(&self, autre: &EpreuveLue) -> bool {
        self.id != autre.id
            && self.date == autre.date
            && matches!(
                (self.debut, self.fin, autre.debut, autre.fin),
                (Some(a), Some(b), Some(c), Some(d)) if a < d && c < b
            )
    }
}

#[allow(clippy::too_many_arguments)]
async fn ouvrir(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    s: &Lue,
    carte: CarteSession,
    feuilles: &[&Feuille],
    vue: &VueExamens,
    qui: &Lecteur,
    le: Date,
) -> Result<SessionOuverte, Erreur> {
    let epreuves: Vec<EpreuveLue> = sqlx::query!(
        r#"SELECT e.id, e.version, m.code, m.libelle, (e.coefficient * 100)::int8 AS "coefficient!",
                  (e.note_sur * 100)::int8 AS "note_sur!", e.date, e.heure_debut, e.heure_fin,
                  e.correcteur_id, t.prenom || ' ' || t.nom AS correcteur, t.utilisateur_id AS "compte?"
             FROM epreuve_examen_blanc e
             JOIN matiere m ON m.id = e.matiere_id
             LEFT JOIN enseignant t ON t.id = e.correcteur_id
            WHERE e.session_id = $1 AND e.deleted_at IS NULL
            ORDER BY e.date, e.heure_debut NULLS LAST, e.coefficient DESC, m.libelle"#,
        s.id
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| EpreuveLue {
        id: r.id,
        version: r.version,
        code: r.code,
        matiere: r.libelle,
        coefficient: Centiemes::depuis_centiemes(r.coefficient),
        note_sur: Centiemes::depuis_centiemes(r.note_sur),
        date: r.date,
        debut: r.heure_debut,
        fin: r.heure_fin,
        correcteur: r.correcteur_id,
        correcteur_nom: r.correcteur,
        correcteur_compte: r.compte,
    })
    .collect();
    let en_preparation = s.statut == StatutSessionExamen::Preparation;
    let onglet = match (vue.onglet, s.statut) {
        (_, StatutSessionExamen::Preparation) => Onglet::Epreuves,
        (Some(Onglet::Resultats) | None, StatutSessionExamen::EnCours) => Onglet::Notes,
        (None, StatutSessionExamen::Publiee) => Onglet::Resultats,
        (Some(o), _) => o,
    };
    let mut o = SessionOuverte {
        onglets: Vec::new(),
        onglet,
        fiche: (qui.gere && en_preparation).then(|| FicheSession {
            libelle: s.libelle.clone(),
            niveau: s.niveau.clone(),
            serie: s.serie.clone(),
            date_debut: s.debut,
            date_fin: s.fin,
            compte_dans_moyennes: s.compte,
            niveau_fixe: (!epreuves.is_empty())
                .then_some("Les épreuves suivent son programme : les retirer pour en changer."),
        }),
        bareme: s.base.to_string(),
        jours: jours(&mut *cx, annee, s, &epreuves).await?,
        matieres: Vec::new(),
        correcteurs: Vec::new(),
        completer: None,
        empechements: Vec::new(),
        suivi: if en_preparation {
            Vec::new()
        } else {
            suivi(ctx, &epreuves, feuilles, qui)
        },
        sans_feuille: None,
        resultats: None,
        lancer: None,
        revenir: None,
        publier: None,
        rouvrir: None,
        retirer: None,
        corriger: None,
        carte,
    };
    let (saisies, attendues) = somme(feuilles);
    if en_preparation && qui.gere {
        preparer(&mut *cx, ctx, annee, s, &epreuves, &mut o).await?;
    }
    if !en_preparation {
        let muettes = sqlx::query_scalar!(
            "SELECT c.nom FROM classe c
              WHERE c.annee_scolaire_id = $1 AND c.niveau_id = $2
                AND c.serie_id IS NOT DISTINCT FROM $3 AND c.deleted_at IS NULL
                AND c.id <> ALL($4) ORDER BY c.nom",
            annee,
            s.niveau_id,
            s.serie_id,
            &feuilles.iter().map(|f| f.classe).collect::<Vec<_>>()
        )
        .fetch_all(&mut *cx)
        .await?;
        o.sans_feuille = (!muettes.is_empty()).then(|| {
            format!(
                "{} : pas de feuille de notes, la classe a été ouverte après le lancement.",
                enumerer(&muettes)
            )
        });
        o.onglets = vec![
            OngletVu {
                onglet: Onglet::Notes,
                libelle: "Notes",
                detail: if attendues > 0 && saisies >= attendues {
                    "toutes saisies".into()
                } else {
                    format!("{saisies} sur {attendues}")
                },
                ton: if saisies >= attendues {
                    "bon"
                } else {
                    "attention"
                },
                actif: onglet == Onglet::Notes,
            },
            OngletVu {
                onglet: Onglet::Epreuves,
                libelle: "Épreuves",
                detail: pluriel(s.epreuves, "épreuve", "épreuves"),
                ton: "neutre",
                actif: onglet == Onglet::Epreuves,
            },
        ];
    }
    match s.statut {
        StatutSessionExamen::EnCours if qui.gere => {
            o.publier = (saisies > 0).then(|| publier_dit(s, saisies, attendues, &epreuves, le));
            if let Some(g) = &mut o.publier {
                g.detail = Some(familles(&mut *cx, annee).await?.into());
            }
            o.revenir = (saisies == 0 && !s.cloturee).then(|| Geste {
                bouton: "Revenir en préparation".into(),
                question: format!("Remettre « {} » en préparation ?", s.libelle),
                detail: Some(
                    "Les feuilles de notes, encore vides, se retirent. On les retrouve en relançant."
                        .into(),
                ),
                attention: None,
            });
        }
        StatutSessionExamen::Publiee => {
            let mut r = resultats(&mut *cx, ctx, s, vue).await?;
            r.peut_imprimer &= qui.organise;
            o.onglets.insert(
                0,
                OngletVu {
                    onglet: Onglet::Resultats,
                    libelle: "Résultats",
                    detail: o.carte.suite.clone().unwrap_or_default(),
                    ton: "bon",
                    actif: onglet == Onglet::Resultats,
                },
            );
            o.resultats = Some(r);
            if qui.gere && s.cloturee {
                o.corriger = Some(Empechement {
                    phrase: format!(
                        "{} est clôturé. Pour corriger une note, rouvrir la période pour la classe : les résultats se referont tout seuls.",
                        s.periode
                    ),
                    details: Vec::new(),
                    ecran: "notes.cloturer",
                    bouton: "Rouvrir la période",
                });
            } else if qui.gere {
                o.rouvrir = Some(Geste {
                    bouton: "Rouvrir pour corriger".into(),
                    question: format!("Rouvrir « {} » pour corriger des notes ?", s.libelle),
                    detail: Some(
                        "Les familles ne voient plus les résultats jusqu'à la nouvelle publication. Les anciens résultats sont gardés."
                            .into(),
                    ),
                    attention: None,
                });
            }
        }
        _ => {}
    }
    Ok(o)
}

/// Ce que les familles sauront à la publication (D-047, D-048).
async fn familles(cx: &mut PgConnection, annee: Uuid) -> Result<&'static str, Erreur> {
    let previent = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM regle_notification
                           WHERE annee_scolaire_id = $1 AND evenement = $2 AND actif
                             AND deleted_at IS NULL) AS "oui!""#,
        annee,
        Evenement::ResultatExamenBlanc.as_str()
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(if previent {
        "Les familles verront la moyenne, le rang et la mention sur leur portail, et un message part."
    } else {
        "Les familles verront la moyenne, le rang et la mention sur leur portail."
    })
}

fn publier_dit(s: &Lue, saisies: i64, attendues: i64, epreuves: &[EpreuveLue], le: Date) -> Geste {
    let manque = attendues - saisies;
    let mut attention = Vec::new();
    let a_venir = epreuves.iter().filter(|e| e.date > le).count() as i64;
    if a_venir > 0 {
        attention.push(format!(
            "{} pas encore eu lieu.",
            pluriel(a_venir, "épreuve n'a", "épreuves n'ont")
        ));
    }
    if manque > 0 {
        attention.push(format!(
            "{} : une épreuve sans note ne compte pas dans la moyenne de l'élève.",
            pluriel(manque, "note manque encore", "notes manquent encore")
        ));
    }
    Geste {
        bouton: if attention.is_empty() {
            "Publier les résultats".into()
        } else {
            "Publier quand même".into()
        },
        question: format!("Publier les résultats de « {} » ?", s.libelle),
        detail: None,
        attention: (!attention.is_empty()).then(|| attention.join(" ")),
    }
}

/// Les épreuves par jour, avec ce qui étonne : un jour fermé, deux épreuves en même temps.
async fn jours(
    cx: &mut PgConnection,
    annee: Uuid,
    s: &Lue,
    epreuves: &[EpreuveLue],
) -> Result<Vec<JourEpreuves>, Erreur> {
    let fermes: BTreeMap<Date, Option<String>> =
        jours_de_la_session(cx, annee, s.cycle_id, s.debut, s.fin)
            .await?
            .into_iter()
            .collect();
    let mut jours: Vec<(Date, JourEpreuves)> = Vec::new();
    for e in epreuves {
        let avec: Vec<String> = epreuves
            .iter()
            .filter(|a| e.en_meme_temps(a))
            .map(|a| a.matiere.clone())
            .collect();
        let dite = EpreuveDite {
            epreuve: EpreuveExamenBlancId(e.id),
            version: e.version,
            matiere: e.matiere.clone(),
            heures: heures(e.debut, e.fin).unwrap_or_else(|| "Sans horaire".to_owned()),
            detail: format!("Coefficient {} · sur {}", e.coefficient, e.note_sur),
            par: e.par(),
            signal: (!avec.is_empty()).then(|| format!("En même temps que {}", enumerer(&avec))),
            fiche: FicheEpreuve {
                matiere: e.code.clone(),
                coefficient: e.coefficient.to_string(),
                note_sur: e.note_sur.to_string(),
                date: e.date,
                heure_debut: e.debut.map(heure).unwrap_or_default(),
                heure_fin: e.fin.map(heure).unwrap_or_default(),
                correcteur: e.correcteur.map(EnseignantId),
            },
        };
        match jours.last_mut() {
            Some((d, j)) if *d == e.date => j.epreuves.push(dite),
            _ => jours.push((
                e.date,
                JourEpreuves {
                    jour: majuscule(&jour_et_date(e.date)),
                    ferme: fermes.get(&e.date).cloned().flatten(),
                    epreuves: vec![dite],
                },
            )),
        }
    }
    Ok(jours.into_iter().map(|(_, j)| j).collect())
}

/// Ce qu'il faut pour préparer : matières, correcteurs, et ce qui empêche de lancer (les mêmes
/// conditions que `lancer_session`).
async fn preparer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    s: &Lue,
    epreuves: &[EpreuveLue],
    o: &mut SessionOuverte,
) -> Result<(), Erreur> {
    let posees: BTreeSet<&str> = epreuves.iter().map(|e| e.code.as_str()).collect();
    o.matieres = sqlx::query!(
        r#"SELECT x.code AS "code!", x.libelle AS "libelle!", x.coefficient AS "coefficient!" FROM (
               SELECT DISTINCT ON (m.id) m.code, m.libelle, (g.coefficient * 100)::int8 AS coefficient
                 FROM programme g JOIN matiere m ON m.id = g.matiere_id AND m.deleted_at IS NULL
                WHERE g.annee_scolaire_id = $1 AND g.niveau_id = $2 AND g.deleted_at IS NULL
                  AND (g.serie_id IS NULL OR g.serie_id IS NOT DISTINCT FROM $3)
                ORDER BY m.id, g.serie_id NULLS LAST) x
            ORDER BY x.libelle"#,
        annee,
        s.niveau_id,
        s.serie_id
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| MatiereAuProgramme {
        posee: posees.contains(r.code.as_str()),
        code: r.code,
        libelle: r.libelle,
        coefficient: Centiemes::depuis_centiemes(r.coefficient).to_string(),
    })
    .collect();
    o.correcteurs = sqlx::query!(
        r#"SELECT t.id, t.nom, t.prenom,
                  (SELECT string_agg(DISTINCT m.libelle, ', ' ORDER BY m.libelle)
                     FROM attribution a JOIN programme g ON g.id = a.programme_id
                     JOIN matiere m ON m.id = g.matiere_id
                    WHERE a.enseignant_id = t.id AND a.annee_scolaire_id = $2
                      AND a.deleted_at IS NULL) AS matieres
             FROM enseignant t
            WHERE t.ecole_id = $1 AND t.deleted_at IS NULL AND t.actif
            ORDER BY t.nom, t.prenom, t.id"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let nom = nom_affiche(&r.nom, &r.prenom, None);
        CorrecteurChoix {
            enseignant: EnseignantId(r.id),
            libelle: match r.matieres {
                Some(m) => format!("{nom} · {m}"),
                None => nom,
            },
        }
    })
    .collect();
    let reste = o.matieres.iter().filter(|m| !m.posee).count() as i64;
    o.completer = match (reste, posees.is_empty()) {
        (0, _) => None,
        (_, true) => Some("Mettre toutes les matières du programme".into()),
        (1, false) => Some("Ajouter la matière qui manque".into()),
        (n, false) => Some(format!("Ajouter les {n} matières qui manquent")),
    };
    let mut empeche = |phrase: String, details: Vec<String>, ecran, bouton| {
        o.empechements.push(Empechement {
            phrase,
            details,
            ecran,
            bouton,
        });
    };
    if o.matieres.is_empty() {
        empeche(
            format!(
                "{} n'a pas encore de matières cette année.",
                s.niveau_libelle
            ),
            Vec::new(),
            "reglages.classes",
            "Classes et matières",
        );
    } else if epreuves.is_empty() {
        empeche("Ajouter au moins une épreuve.".into(), Vec::new(), "", "");
    }
    if s.cloturee {
        empeche(
            format!(
                "{} est clôturé : changer les dates pour une période ouverte.",
                s.periode
            ),
            Vec::new(),
            "",
            "",
        );
    }
    if s.classes == 0 {
        empeche(
            format!("Aucune classe de {} cette année.", s.niveau_libelle),
            Vec::new(),
            "reglages.classes",
            "Ouvrir les classes",
        );
    }
    if s.compte && !pondere(&mut *cx, s.calendrier).await? {
        empeche(
            "Le type « Examen blanc » n'a plus de poids : lui en donner un, ou ne pas compter cet examen dans les moyennes.".into(),
            Vec::new(),
            "reglages.annee",
            "Année et calendrier",
        );
    }
    let mut manques: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (classe, matiere) in attributions_manquantes(&mut *cx, s.id).await? {
        manques.entry(matiere).or_default().push(classe);
    }
    if !manques.is_empty() {
        empeche(
            "Il manque un enseignant pour noter :".into(),
            manques
                .into_iter()
                .map(|(m, c)| format!("{m} en {}", enumerer(&c)))
                .collect(),
            "edt.construire",
            "Dire qui enseigne",
        );
    }
    if o.empechements.is_empty() {
        let fermes: Vec<&str> = o
            .jours
            .iter()
            .filter(|j| j.ferme.is_some())
            .map(|j| j.jour.as_str())
            .collect();
        o.lancer = Some(Geste {
            bouton: "Lancer l'examen".into(),
            question: format!("Lancer « {} » ?", s.libelle),
            detail: Some(format!(
                "{} pour {}. Les épreuves et les dates ne changeront plus ; on peut revenir en arrière tant qu'aucune note n'est saisie.",
                pluriel(
                    s.epreuves * s.classes,
                    "feuille de notes s'ouvre",
                    "feuilles de notes s'ouvrent"
                ),
                pluriel(s.classes, "classe", "classes")
            )),
            attention: (!fermes.is_empty()).then(|| {
                format!(
                    "Une épreuve tombe un jour sans cours : {}.",
                    fermes.join(", ")
                )
            }),
        });
    }
    o.retirer = Some(Geste {
        bouton: "Retirer l'examen".into(),
        question: format!("Retirer « {} » ?", s.libelle),
        detail: Some(if s.epreuves > 0 {
            format!(
                "{} avec lui.",
                pluriel(s.epreuves, "épreuve part", "épreuves partent")
            )
        } else {
            "Il n'a encore aucune épreuve.".into()
        }),
        attention: None,
    });
    Ok(())
}

/// Où en est chaque épreuve, classe par classe, et ce que la personne peut ouvrir (les mêmes
/// droits que `droit_de_feuille`).
fn suivi(
    ctx: &Contexte,
    epreuves: &[EpreuveLue],
    feuilles: &[&Feuille],
    qui: &Lecteur,
) -> Vec<EpreuveSuivie> {
    epreuves
        .iter()
        .map(|e| {
            let siennes: Vec<&Feuille> = feuilles
                .iter()
                .copied()
                .filter(|f| f.epreuve == e.id)
                .collect();
            let (saisies, attendues) = somme(&siennes);
            let mut quand = majuscule(&jour_et_date(e.date));
            if let Some(h) = heures(e.debut, e.fin) {
                quand.push_str(&format!(" · {h}"));
            }
            EpreuveSuivie {
                epreuve: EpreuveExamenBlancId(e.id),
                matiere: e.matiere.clone(),
                quand,
                par: e.par(),
                jauge: notes_dites(saisies, attendues),
                feuilles: siennes
                    .iter()
                    .map(|f| {
                        let correcteur =
                            qui.corrige && e.correcteur_compte == Some(ctx.utilisateur_id.0);
                        let sa_classe = qui.sienne && f.enseignant == Some(ctx.utilisateur_id.0);
                        FeuilleDEpreuve {
                            evaluation: EvaluationId(f.evaluation),
                            classe: f.classe_nom.clone(),
                            compte: match f.attendues {
                                0 => "aucun élève".to_owned(),
                                n => format!("{} sur {n}", f.saisies),
                            },
                            complete: f.attendues > 0 && f.saisies >= f.attendues,
                            ouvrable: f.attendues > 0 && (qui.note_tout || correcteur || sa_classe),
                            a_noter: f.attendues > 0
                                && (correcteur || (sa_classe && e.correcteur.is_none())),
                        }
                    })
                    .collect(),
            }
        })
        .collect()
}

// --- Résultats ------------------------------------------------------------------------------

struct ResultatLu {
    inscription: Uuid,
    nom: String,
    cle: String,
    fille: bool,
    classe: Option<Uuid>,
    classe_nom: String,
    moyenne: Option<Centiemes>,
    rang: Option<u32>,
    mention: Option<String>,
}

/// Les résultats valides, du premier au dernier ; les non classés à la fin, par nom.
async fn lire_resultats(
    cx: &mut PgConnection,
    ctx: &Contexte,
    session: Uuid,
) -> Result<(Vec<ResultatLu>, Centiemes, Option<Date>), Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT r.inscription_id, e.nom, e.prenom, i.suffixe_homonyme, e.sexe, x.matricule AS "matricule?",
                  c.id AS "classe?", c.nom AS "classe_nom?", (r.moyenne * 100)::int8 AS moyenne,
                  (r.base_notation * 100)::int8 AS "base!", r.rang, m.libelle AS "mention?",
                  r.date_generation::date AS "le!"
             FROM resultat_examen_blanc r
             JOIN inscription i ON i.id = r.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN matricule_ecole x ON x.eleve_id = e.id AND x.ecole_id = r.ecole_id
                                        AND x.deleted_at IS NULL
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN mention m ON m.id = r.mention_id
            WHERE r.session_id = $1 AND r.ecole_id = $2 AND r.deleted_at IS NULL
              AND r.statut = 'valide'
            ORDER BY r.rang NULLS LAST, e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        session,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let base = lignes.first().map_or(Centiemes::entier(20), |r| {
        Centiemes::depuis_centiemes(r.base)
    });
    let le = lignes.iter().map(|r| r.le).max();
    let lus = lignes
        .into_iter()
        .map(|r| {
            let nom = nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme);
            ResultatLu {
                inscription: r.inscription_id,
                cle: cle_de_comparaison(&format!(
                    "{nom} {} {}",
                    r.prenom,
                    r.matricule.as_deref().unwrap_or_default()
                )),
                nom,
                fille: r.sexe == "F",
                classe: r.classe,
                classe_nom: r.classe_nom.unwrap_or_default(),
                moyenne: r.moyenne.map(Centiemes::depuis_centiemes),
                rang: r.rang.and_then(|n| u32::try_from(n).ok()),
                mention: r.mention,
            }
        })
        .collect();
    Ok((lus, base, le))
}

/// La moyenne d'un groupe, et combien l'atteignent.
fn bilan(eleves: &[&ResultatLu], base: Centiemes) -> Option<(String, Jauge)> {
    let notes: Vec<i64> = eleves
        .iter()
        .filter_map(|r| r.moyenne.map(Centiemes::en_centiemes))
        .collect();
    let n = notes.len() as i64;
    if n == 0 {
        return None;
    }
    let moyenne = (notes.iter().sum::<i64>() * 2 + n) / (2 * n);
    let ont = notes
        .iter()
        .filter(|m| **m * 2 >= base.en_centiemes())
        .count() as i64;
    Some((
        moyenne_fr(Centiemes::depuis_centiemes(moyenne)),
        Jauge {
            part: part(ont, n),
            libelle: format!(
                "{} sur {n} {} la moyenne",
                pluriel(ont, "élève", "élèves"),
                if ont > 1 { "ont" } else { "a" }
            ),
            ton: if ont * 2 >= n { "bon" } else { "attention" },
        },
    ))
}

fn rangs_dits(lus: &[ResultatLu]) -> BTreeMap<Uuid, String> {
    let mut partages: BTreeMap<u32, usize> = BTreeMap::new();
    for r in lus.iter().filter_map(|r| r.rang) {
        *partages.entry(r).or_default() += 1;
    }
    lus.iter()
        .filter_map(|r| {
            let n = r.rang?;
            Some((
                r.inscription,
                rang_fr(n, partages.get(&n).is_some_and(|p| *p > 1), r.fille),
            ))
        })
        .collect()
}

async fn resultats(
    cx: &mut PgConnection,
    ctx: &Contexte,
    s: &Lue,
    vue: &VueExamens,
) -> Result<ResultatsDeSession, Erreur> {
    let (lus, base, le) = lire_resultats(cx, ctx, s.id).await?;
    let rangs = rangs_dits(&lus);
    let groupe = pour(&s.cycle, &s.niveau_libelle, s.serie_libelle.as_deref());
    let mut classes: BTreeMap<(String, Uuid), Vec<&ResultatLu>> = BTreeMap::new();
    for r in &lus {
        if let Some(c) = r.classe {
            classes
                .entry((r.classe_nom.clone(), c))
                .or_default()
                .push(r);
        }
    }
    let classe = vue.classe.filter(|c| classes.keys().any(|k| k.1 == c.0));
    let mots: Vec<String> = vue
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let choisis: Vec<&ResultatLu> = lus
        .iter()
        .filter(|r| {
            classe.is_none_or(|c| r.classe == Some(c.0))
                && mots.iter().all(|m| r.cle.contains(m.as_str()))
        })
        .collect();
    let tous: Vec<&ResultatLu> = lus.iter().collect();
    let (moyenne, reussite) = bilan(&tous, base).unwrap_or_else(|| {
        (
            "—".into(),
            Jauge {
                part: 0,
                libelle: "Aucun élève classé".into(),
                ton: "neutre",
            },
        )
    });
    let sans = lus.iter().filter(|r| r.moyenne.is_none()).count() as i64;
    let n = choisis.len();
    let pages = n.div_ceil(PAR_PAGE).max(1);
    let page = vue.page.unwrap_or(1).clamp(1, pages);
    Ok(ResultatsDeSession {
        publies: le.map_or_else(
            || "Publiés".into(),
            |d| format!("Publiés le {}", date_fr(d)),
        ),
        moyenne,
        bareme: format!("sur {base}"),
        reussite,
        sans_moyenne: (sans > 0).then(|| {
            format!(
                "{} sans aucune note : pas de moyenne, pas de rang.",
                pluriel(sans, "élève", "élèves")
            )
        }),
        par_classe: if classes.len() > 1 {
            classes
                .iter()
                .filter_map(|((nom, _), l)| {
                    bilan(l, base).map(|(moyenne, jauge)| ClasseResultats {
                        classe: nom.clone(),
                        moyenne,
                        jauge,
                    })
                })
                .collect()
        } else {
            Vec::new()
        },
        classes: if classes.len() > 1 {
            classes
                .keys()
                .map(|(nom, id)| ClasseChoix {
                    classe: ClasseId(*id),
                    libelle: nom.clone(),
                    groupe: groupe.clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        classe,
        vide: choisis.is_empty().then_some(if lus.is_empty() {
            "Aucun élève dans les classes de cet examen."
        } else {
            "Aucun élève ne correspond."
        }),
        lignes: choisis
            .into_iter()
            .skip((page - 1) * PAR_PAGE)
            .take(PAR_PAGE)
            .map(|r| LigneResultat {
                inscription: InscriptionId(r.inscription),
                nom_affiche: r.nom.clone(),
                classe: r.classe_nom.clone(),
                rang: rangs.get(&r.inscription).cloned(),
                moyenne: r.moyenne.map(moyenne_fr),
                mention: r.mention.clone(),
                ton: match r.moyenne {
                    Some(m) if m.en_centiemes() * 2 >= base.en_centiemes() => "bon",
                    Some(_) => "attention",
                    None => "neutre",
                },
            })
            .collect(),
        compte: pluriel(n as i64, "élève", "élèves"),
        page,
        pages,
        filtre: classe.is_some() || !mots.is_empty(),
        peut_imprimer: tous.iter().any(|r| r.rang.is_some()),
    })
}

// --- La liste à afficher ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ListeAAfficher {
    pub ecole: String,
    /// « Année scolaire 2026-2027 ».
    pub annee: String,
    pub titre: String,
    /// « Primaire · CM2 · CM2 A · du 02/11/2026 au 06/11/2026 ».
    pub sous_titre: String,
    pub bareme: String,
    pub lignes: Vec<LigneResultat>,
    /// « 32 élèves classés · moyenne 10,45 ».
    pub bilan: String,
}

/// La liste des résultats publiés, à imprimer et afficher à l'école **[AMÉLIORATION]** : par
/// mérite, toute la session ou une seule classe (le rang reste celui de la session).
pub async fn liste_a_afficher(
    pool: &PgPool,
    ctx: &Contexte,
    session: SessionExamenBlancId,
    classe: Option<ClasseId>,
) -> Result<ListeAAfficher, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(GERER)?;
    let entete = sqlx::query!(
        r#"SELECT o.nom AS ecole, a.code AS annee, s.annee_scolaire_id
             FROM session_examen_blanc s
             JOIN ecole o ON o.id = s.ecole_id
             JOIN annee_scolaire y ON y.id = s.annee_scolaire_id
             JOIN annee a ON a.id = y.annee_id
            WHERE s.id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL"#,
        session.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "session d'examen blanc",
    })?;
    let sessions = lire_sessions(&mut cx, ctx, entete.annee_scolaire_id).await?;
    let s = sessions
        .iter()
        .find(|s| s.id == session.0)
        .ok_or(Erreur::Introuvable {
            entite: "session d'examen blanc",
        })?;
    if s.statut != StatutSessionExamen::Publiee {
        return Err(Erreur::metier(
            "SESSION_PAS_PUBLIEE",
            "Les résultats s'affichent une fois publiés.",
        ));
    }
    let (lus, base, _) = lire_resultats(&mut cx, ctx, s.id).await?;
    let rangs = rangs_dits(&lus);
    let choisis: Vec<&ResultatLu> = lus
        .iter()
        .filter(|r| r.rang.is_some() && classe.is_none_or(|c| r.classe == Some(c.0)))
        .collect();
    let groupe = pour(&s.cycle, &s.niveau_libelle, s.serie_libelle.as_deref());
    let seule = classe.and_then(|_| choisis.first().map(|r| r.classe_nom.clone()));
    Ok(ListeAAfficher {
        ecole: entete.ecole,
        annee: format!("Année scolaire {}", entete.annee),
        titre: format!("{} : résultats", s.libelle),
        sous_titre: match seule {
            Some(c) => format!("{groupe} · {c} · {}", dates(s.debut, s.fin)),
            None => format!("{groupe} · {}", dates(s.debut, s.fin)),
        },
        bareme: format!("sur {base}"),
        bilan: match bilan(&choisis, base) {
            Some((moyenne, reussite)) => format!(
                "{} · moyenne {moyenne} sur {base} · {}",
                pluriel(choisis.len() as i64, "élève classé", "élèves classés"),
                reussite.libelle
            ),
            None => "Aucun élève classé".into(),
        },
        lignes: choisis
            .into_iter()
            .map(|r| LigneResultat {
                inscription: InscriptionId(r.inscription),
                nom_affiche: r.nom.clone(),
                classe: r.classe_nom.clone(),
                rang: rangs.get(&r.inscription).cloned(),
                moyenne: r.moyenne.map(moyenne_fr),
                mention: r.mention.clone(),
                ton: "neutre",
            })
            .collect(),
    })
}

// --- Gestes : le service, puis l'écran relu ------------------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: Option<SessionExamenBlancId>,
    le: Date,
    fait: String,
) -> Result<EcranExamens, Erreur> {
    let vue = VueExamens {
        annee: vue.annee,
        session,
        ..VueExamens::default()
    };
    let mut e = ecran_examens(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

/// Crée un examen, avec toutes les matières du programme si on le demande.
pub async fn creer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    demande: &DemandeSession,
    programme: bool,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    let (id, n) = blancs::creer_session_prete(pool, ctx, demande, programme).await?;
    let nom = demande.libelle.trim();
    let fait = if n > 0 {
        format!(
            "« {nom} » est créé avec {} : vérifier les jours et les heures, puis lancer.",
            pluriel(n as i64, "épreuve", "épreuves")
        )
    } else {
        format!("« {nom} » est créé. Ajouter ses épreuves, puis lancer.")
    };
    relu(pool, ctx, vue, Some(id), le, fait).await
}

pub async fn modifier(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: SessionExamenBlancId,
    version: i64,
    demande: &DemandeSession,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    let m = blancs::modifier_session(pool, ctx, session, version, demande).await?;
    let fait = match m.deplacees {
        0 => format!("« {} » est modifié.", demande.libelle.trim()),
        n => format!(
            "« {} » est modifié. {} les nouvelles dates : vérifier leur jour.",
            demande.libelle.trim(),
            pluriel(n as i64, "épreuve a suivi", "épreuves ont suivi")
        ),
    };
    relu(pool, ctx, vue, Some(session), le, fait).await
}

pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: SessionExamenBlancId,
    version: i64,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    blancs::retirer_session(pool, ctx, session, version).await?;
    relu(pool, ctx, vue, None, le, "Examen retiré.".into()).await
}

/// L'épreuve à modifier.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpreuveVisee {
    pub epreuve: EpreuveExamenBlancId,
    pub version: i64,
}

/// Ajoute une épreuve, ou en modifie une.
pub async fn enregistrer_epreuve(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: SessionExamenBlancId,
    visee: Option<EpreuveVisee>,
    demande: &DemandeEpreuve,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    let fait = match visee {
        Some(v) => {
            blancs::modifier_epreuve(pool, ctx, v.epreuve, v.version, demande).await?;
            "Épreuve modifiée."
        }
        None => {
            blancs::ajouter_epreuve(pool, ctx, session, demande).await?;
            "Épreuve ajoutée."
        }
    };
    relu(pool, ctx, vue, Some(session), le, fait.into()).await
}

pub async fn completer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: SessionExamenBlancId,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    let n = blancs::ajouter_programme(pool, ctx, session).await?;
    let fait = match n {
        0 => "Toutes les matières du programme ont déjà leur épreuve.".into(),
        n => format!(
            "{} : vérifier les jours et les heures.",
            pluriel(n as i64, "épreuve ajoutée", "épreuves ajoutées")
        ),
    };
    relu(pool, ctx, vue, Some(session), le, fait).await
}

pub async fn retirer_epreuve(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: SessionExamenBlancId,
    epreuve: EpreuveExamenBlancId,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    blancs::retirer_epreuve(pool, ctx, epreuve).await?;
    relu(pool, ctx, vue, Some(session), le, "Épreuve retirée.".into()).await
}

/// Une étape de la session : la lancer, défaire le lancement, publier, rouvrir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Etape {
    Lancer,
    Revenir,
    Publier,
    Rouvrir,
}

pub async fn avancer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueExamens,
    session: SessionExamenBlancId,
    version: i64,
    etape: Etape,
    le: Date,
) -> Result<EcranExamens, Erreur> {
    let fait = match etape {
        Etape::Lancer => {
            let l = blancs::lancer_session(pool, ctx, session, version).await?;
            format!(
                "Examen lancé : {} pour {}.",
                pluriel(
                    l.evaluations as i64,
                    "feuille de notes ouverte",
                    "feuilles de notes ouvertes"
                ),
                pluriel(l.classes as i64, "classe", "classes")
            )
        }
        Etape::Revenir => {
            blancs::annuler_lancement(pool, ctx, session, version).await?;
            "L'examen est revenu en préparation.".into()
        }
        Etape::Publier => {
            let p = blancs::publier_session(pool, ctx, session, version).await?;
            format!(
                "Résultats publiés pour {}.",
                pluriel(p.resultats as i64, "élève", "élèves")
            )
        }
        Etape::Rouvrir => {
            blancs::rouvrir_session(pool, ctx, session, version).await?;
            "Examen rouvert : corriger les notes, puis publier de nouveau.".into()
        }
    };
    relu(pool, ctx, vue, Some(session), le, fait).await
}
