//! Le carnet d'un téléphone (D-119) : tout ce qu'il faut pour faire l'appel **sans réseau**,
//! aujourd'hui et les jours qui suivent, préparé d'avance par le moteur ; et pour saisir les
//! notes de ses cours (`notes`, D-121).
//!
//! Le téléphone n'a aucune règle : il montre les jours, les classes et les moments du carnet,
//! et renvoie l'`envoi` du moment avec les seuls manquants, en geste (D-026, point 4). Mêmes
//! classes et mêmes moments que « Faire l'appel » au bureau (`classes_a_appeler`,
//! `feuille_d_appel`) ; un essai compare les deux.
//!
//! Il ne porte que ce que l'appel et les notes montrent : des noms d'élèves, et leurs notes dans
//! les cours de la personne. Ni tuteur, ni téléphone, ni motif d'absence, ni moyenne.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{ModeAppel, MomentAppel, StatutAbsence, TypeAbsence};
use domaine::id::{AnneeScolaireId, AttributionId, ClasseId, InscriptionId};
use domaine::jours::jour_en_lettres;
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, OffsetDateTime, Time};
use uuid::Uuid;

use super::carnet_notes::{NotesDuCarnet, les_notes};
use super::{
    EnvoiAppel, Etat, MomentDAppel, Notee, choix, fait_dit, moments, nom_affiche, vu_du_moment,
};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::assiduite::appel::LigneAppel;
use crate::contexte::Contexte;

/// Combien de jours le carnet couvre après aujourd'hui **[HYPOTHÈSE]** : deux semaines de
/// congé, puis l'appel du lundi se fait encore sans réseau.
pub const JOURS_D_AVANCE: i64 = 14;

/// Les minutes de retard proposées au toucher (D-060, point 4).
pub const MINUTES_PROPOSEES: &[i16] = &[5, 10, 15, 30];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Carnet {
    pub ecole: String,
    pub personne: String,
    #[serde(with = "time::serde::rfc3339")]
    pub prepare_le: OffsetDateTime,
    pub minutes_proposees: &'static [i16],
    pub classes: Vec<ClasseDuCarnet>,
    pub jours: Vec<JourDuCarnet>,
    /// Ce compte ne fait pas d'appel : pourquoi, en une phrase.
    pub rien: Option<String>,
    /// De quoi saisir les notes de ses cours ; rien pour qui n'en a aucun à noter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<NotesDuCarnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseDuCarnet {
    pub classe: ClasseId,
    pub nom: String,
    /// Dans l'ordre de la feuille d'appel.
    pub eleves: Vec<EleveDuCarnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveDuCarnet {
    pub inscription: InscriptionId,
    pub nom: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JourDuCarnet {
    pub date: Date,
    /// « lundi 4 janvier 2027 ».
    pub titre: String,
    /// Pourquoi il n'y a pas d'appel ce jour-là, s'il n'y en a aucun.
    pub rien: Option<String>,
    pub groupes: Vec<GroupeDuCarnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeDuCarnet {
    /// « Vos cours du jour », « Vos autres classes » ; rien quand l'école n'a pas d'emploi du
    /// temps publié : une seule liste.
    pub titre: Option<&'static str>,
    pub feuilles: Vec<FeuilleDuCarnet>,
}

/// Une classe (ou un cours, en mode par cours) un jour donné.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleDuCarnet {
    pub classe: ClasseId,
    pub matiere: Option<String>,
    /// « 08:00 à 10:00 », d'après l'emploi du temps publié.
    pub heures: Option<String>,
    pub choix: &'static [Etat],
    /// Dans la liste de la classe, mais pas inscrits ce jour-là.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pas_inscrits: Vec<InscriptionId>,
    /// D122 : exclus temporairement ce jour-là ; leur ligne ne se touche pas.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exclus: Vec<InscriptionId>,
    pub moments: Vec<MomentDuCarnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MomentDuCarnet {
    /// Le même moment porte toujours la même clé : le téléphone y rattache ce qu'il a saisi.
    pub cle: String,
    #[serde(flatten)]
    pub moment: MomentDAppel,
    /// À renvoyer tel quel, avec les seuls manquants ; rien quand c'est fermé.
    pub envoi: Option<EnvoiAppel>,
    /// Ce que l'école a déjà noté ; les autres sont présents.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signales: Vec<Signale>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Signale {
    pub inscription: InscriptionId,
    pub etat: Etat,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes_retard: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commentaire: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a_renvoyer: Option<LigneAppel>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub justifiee: bool,
}

/// Une ligne de la liste du jour, avant ses moments.
struct Cours {
    jour: Date,
    classe: Uuid,
    attribution: Option<Uuid>,
    matiere: Option<String>,
}

struct Inscrit {
    id: InscriptionId,
    entree: Date,
    sortie: Option<Date>,
}

/// Une absence déjà notée dans l'école.
struct Absence {
    inscription: Uuid,
    genre: TypeAbsence,
    minutes_retard: Option<i16>,
    heure_depart: Option<Time>,
    commentaire: Option<String>,
    hors_appel: bool,
    justifiee: bool,
}

/// Un moment : le jour, la classe, la demi-journée, le cours.
type Cle = (Date, Uuid, String, Option<Uuid>);
/// Les appels faits : le moment, puis « debut », « fin » ou rien ; qui, et à quelle heure.
type Faits = BTreeMap<(Cle, String), (String, OffsetDateTime)>;
/// Les heures d'un cours : le jour, la classe, la matière en mode par cours.
type CleDHeures = (Date, Uuid, Option<Uuid>);

/// Le carnet de la personne connectée, du jour `le` aux deux semaines qui suivent : la
/// direction et la vie scolaire (`absence.saisir`) pour toutes les classes, l'enseignant
/// (`absence.saisir_siennes`) pour les siennes et celles où il remplace ce jour-là.
pub async fn carnet(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<Carnet, Erreur> {
    // Une seule image de l'école : un élève qui change de classe pendant la lecture ne paraît
    // ni deux fois, ni aucune.
    let mut tx = pool.begin().await?;
    sqlx::query!("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let c = lire(&mut tx, ctx, le).await?;
    tx.commit().await?;
    Ok(c)
}

async fn lire(cx: &mut PgConnection, ctx: &Contexte, le: Date) -> Result<Carnet, Erreur> {
    let d = droits::de(cx, ctx).await?;
    let partout = d.exiger("absence.saisir").is_ok();
    let siennes = d.exiger("absence.saisir_siennes").is_ok();
    let qui = sqlx::query!(
        r#"SELECT u.prenom || ' ' || u.nom AS "personne!", e.nom AS ecole
             FROM utilisateur u, ecole e WHERE u.id = $1 AND e.id = $2"#,
        ctx.utilisateur_id.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let mut carnet = Carnet {
        ecole: qui.ecole,
        personne: qui.personne,
        prepare_le: OffsetDateTime::now_utc(),
        minutes_proposees: MINUTES_PROPOSEES,
        classes: Vec::new(),
        jours: Vec::new(),
        rien: None,
        notes: les_notes(cx, ctx, &d, le).await?,
    };
    if !partout && !siennes {
        carnet.rien = Some(
            "Votre compte ne fait pas l'appel. Si c'est une erreur, voir la direction.".into(),
        );
        return Ok(carnet);
    }
    let Some((annee, _, _)) = annee_de_travail(cx, ctx.ecole_id).await? else {
        carnet.rien = Some("Aucune année scolaire en cours.".into());
        return Ok(carnet);
    };
    let bornes = sqlx::query!(
        "SELECT date_debut, date_fin FROM annee_scolaire WHERE id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let fin = le + Duration::days(JOURS_D_AVANCE);
    let dans_l_annee: Vec<Date> = (0..=JOURS_D_AVANCE)
        .map(|n| le + Duration::days(n))
        .filter(|j| *j >= bornes.date_debut && *j <= bornes.date_fin)
        .collect();
    let mut modes: BTreeMap<Date, ModeAppel> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT j AS "jour!", mode_appel_du($1, j) AS "mode!" FROM unnest($2::date[]) AS j"#,
        annee.0,
        &dans_l_annee
    )
    .fetch_all(&mut *cx)
    .await?
    {
        modes.insert(r.jour, r.mode.parse()?);
    }
    let cours = les_cours(cx, ctx, annee, &modes, partout).await?;
    let classes: Vec<Uuid> = cours
        .iter()
        .map(|c| c.classe)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let heures = les_heures(cx, ctx, annee, &modes).await?;
    let fermetures = les_fermetures(cx, &classes, &modes).await?;
    let inscrits = les_inscrits(cx, &classes, le, fin, &mut carnet).await?;
    let exclus = les_exclus(cx, &classes, &dans_l_annee).await?;
    let faits = les_appels(cx, &classes, le, fin).await?;
    let absences = les_absences(cx, &classes, le, fin).await?;

    let mut par_jour: BTreeMap<Date, Vec<(Cours, Option<Heures>)>> = BTreeMap::new();
    for c in cours {
        let h = heures.get(&(c.jour, c.classe, c.attribution)).cloned();
        par_jour.entry(c.jour).or_default().push((c, h));
    }
    for n in 0..=JOURS_D_AVANCE {
        let date = le + Duration::days(n);
        let mut jour = JourDuCarnet {
            date,
            titre: jour_en_lettres(date),
            rien: None,
            groupes: Vec::new(),
        };
        if date < bornes.date_debut {
            jour.rien = Some(format!(
                "L'année scolaire commence le {}.",
                jour_en_lettres(bornes.date_debut)
            ));
        } else if date > bornes.date_fin {
            jour.rien = Some("L'année scolaire est finie.".into());
        } else if let Some(du_jour) = par_jour.remove(&date) {
            let mode = modes[&date];
            let feuilles: Vec<(FeuilleDuCarnet, Option<Heures>)> = du_jour
                .into_iter()
                .map(|(c, h)| {
                    let f = feuille(
                        &c,
                        mode,
                        &h,
                        &fermetures,
                        &inscrits,
                        &exclus,
                        &faits,
                        &absences,
                    );
                    (f, h)
                })
                .collect();
            match tout_ferme(&feuilles) {
                Some(raison) => jour.rien = Some(format!("Pas d'appel : {raison}.")),
                None => jour.groupes = grouper(feuilles, partout),
            }
        } else {
            jour.rien = Some(
                if partout {
                    "Aucune classe à appeler ce jour-là."
                } else {
                    "Aucune classe ne vous est confiée pour l'instant : la direction les attribue."
                }
                .into(),
            );
        }
        carnet.jours.push(jour);
    }
    Ok(carnet)
}

/// Les heures d'un cours dans la journée, les suites réunies (8 h–9 h puis 9 h–10 h).
type Heures = Vec<(Time, Time)>;

fn heures_dites(h: &Heures) -> String {
    h.iter()
        .map(|(a, b)| {
            format!(
                "{:02}:{:02} à {:02}:{:02}",
                a.hour(),
                a.minute(),
                b.hour(),
                b.minute()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Quand toutes les classes du jour sont fermées pour la même raison : cette raison.
fn tout_ferme(feuilles: &[(FeuilleDuCarnet, Option<Heures>)]) -> Option<String> {
    let mut raisons = feuilles
        .iter()
        .flat_map(|(f, _)| f.moments.iter().map(|m| m.moment.ferme.as_ref()));
    let premiere = raisons.next()??;
    raisons
        .all(|r| r == Some(premiere))
        .then(|| premiere.clone())
}

/// Les cours du jour d'abord, dans l'ordre des heures ; puis les autres classes, par nom.
fn grouper(feuilles: Vec<(FeuilleDuCarnet, Option<Heures>)>, partout: bool) -> Vec<GroupeDuCarnet> {
    let (mut du_jour, autres): (Vec<_>, Vec<_>) =
        feuilles.into_iter().partition(|(_, h)| h.is_some());
    du_jour.sort_by(|a, b| a.1.cmp(&b.1));
    let sans = |v: Vec<(FeuilleDuCarnet, Option<Heures>)>| v.into_iter().map(|(f, _)| f).collect();
    let seul = du_jour.is_empty() || autres.is_empty();
    let mut groupes = Vec::new();
    if !du_jour.is_empty() {
        groupes.push(GroupeDuCarnet {
            titre: Some("Vos cours du jour"),
            feuilles: sans(du_jour),
        });
    }
    if !autres.is_empty() {
        groupes.push(GroupeDuCarnet {
            titre: match (seul, partout) {
                (true, _) => None,
                (_, true) => Some("Les autres classes"),
                _ => Some("Vos autres classes"),
            },
            feuilles: sans(autres),
        });
    }
    groupes
}

#[allow(clippy::too_many_arguments)]
fn feuille(
    c: &Cours,
    mode: ModeAppel,
    heures: &Option<Heures>,
    fermetures: &BTreeMap<(Date, Uuid, String), String>,
    inscrits: &BTreeMap<Uuid, Vec<Inscrit>>,
    exclus: &BTreeSet<(Date, Uuid)>,
    faits: &Faits,
    absences: &BTreeMap<Cle, Vec<Absence>>,
) -> FeuilleDuCarnet {
    let classe = ClasseId(c.classe);
    let de_la_classe = inscrits.get(&c.classe).map(Vec::as_slice).unwrap_or(&[]);
    let present = |i: &Inscrit| i.entree <= c.jour && i.sortie.is_none_or(|s| s >= c.jour);
    let suivis: BTreeSet<Uuid> = de_la_classe
        .iter()
        .filter(|i| present(i))
        .map(|i| i.id.0)
        .collect();
    let exclu = |i: Uuid| exclus.contains(&(c.jour, i));
    let moments = moments(mode)
        .into_iter()
        .map(|(demi, moment, nom, des, facultatif)| {
            let cle: Cle = (c.jour, c.classe, demi.as_str().to_owned(), c.attribution);
            let lequel = moment.map(|m| m.as_str()).unwrap_or_default();
            let ferme = fermetures
                .get(&(c.jour, c.classe, demi.as_str().to_owned()))
                .cloned();
            let signales = absences
                .get(&cle)
                .map(Vec::as_slice)
                .unwrap_or(&[])
                .iter()
                .filter(|a| suivis.contains(&a.inscription) && !exclu(a.inscription))
                .map(|a| signale(a, moment))
                .collect();
            MomentDuCarnet {
                cle: format!(
                    "{}|{}|{}|{}|{}",
                    c.jour,
                    c.classe,
                    demi.as_str(),
                    lequel,
                    c.attribution.map(|a| a.to_string()).unwrap_or_default()
                ),
                envoi: ferme.is_none().then_some(EnvoiAppel {
                    classe,
                    demi_journee: demi,
                    attribution: c.attribution.map(AttributionId),
                    moment,
                }),
                moment: MomentDAppel {
                    demi_journee: demi,
                    moment,
                    nom,
                    des,
                    facultatif,
                    ferme,
                    fait: faits
                        .get(&(cle, lequel.to_owned()))
                        .map(|(par, le)| fait_dit(par, *le)),
                },
                signales,
            }
        })
        .collect();
    FeuilleDuCarnet {
        classe,
        matiere: c.matiere.clone(),
        heures: heures.as_ref().map(heures_dites),
        choix: choix(mode),
        pas_inscrits: de_la_classe
            .iter()
            .filter(|i| !present(i))
            .map(|i| i.id)
            .collect(),
        exclus: de_la_classe
            .iter()
            .filter(|i| exclu(i.id.0))
            .map(|i| i.id)
            .collect(),
        moments,
    }
}

fn signale(a: &Absence, moment: Option<MomentAppel>) -> Signale {
    let inscription = InscriptionId(a.inscription);
    let (etat, detail, a_renvoyer) = vu_du_moment(
        inscription,
        &Notee {
            genre: a.genre,
            hors_appel: a.hors_appel,
            heure_depart: a.heure_depart,
            commentaire: a.commentaire.as_deref(),
        },
        moment,
    );
    Signale {
        inscription,
        etat,
        minutes_retard: a.minutes_retard,
        commentaire: a.commentaire.clone(),
        detail,
        a_renvoyer,
        justifiee: a.justifiee,
    }
}

// --- Les lectures, toutes les classes et tous les jours à la fois --------------------------------

/// Les classes (ou les cours) de la personne, jour par jour : la règle de `classes_a_appeler`.
async fn les_cours(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    modes: &BTreeMap<Date, ModeAppel>,
    partout: bool,
) -> Result<Vec<Cours>, Erreur> {
    let jours: Vec<Date> = modes.keys().copied().collect();
    let par_cours: Vec<bool> = modes.values().map(|m| *m == ModeAppel::Cours).collect();
    Ok(sqlx::query!(
        r#"SELECT j.jour AS "jour!", c.id AS "classe!", t.id AS "attribution?",
                  ma.libelle AS "matiere?"
             FROM unnest($4::date[], $5::bool[]) AS j (jour, par_cours)
             JOIN classe c ON c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
             LEFT JOIN attribution t ON j.par_cours AND t.classe_id = c.id AND t.deleted_at IS NULL
             LEFT JOIN programme p ON p.id = t.programme_id
             LEFT JOIN matiere ma ON ma.id = p.matiere_id
            WHERE (j.par_cours IS FALSE OR t.id IS NOT NULL)
              AND EXISTS (SELECT 1 FROM inscription i
                           WHERE i.classe_id = c.id AND i.deleted_at IS NULL
                             AND i.date_entree <= j.jour
                             AND (i.date_sortie IS NULL OR i.date_sortie >= j.jour))
              AND ($6 OR EXISTS (
                     SELECT 1 FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                      WHERE a.classe_id = c.id AND a.deleted_at IS NULL AND e.deleted_at IS NULL
                        AND e.utilisateur_id = $3 AND (t.id IS NULL OR a.id = t.id))
                   OR EXISTS (
                     SELECT 1 FROM modification_seance m
                       JOIN seance s ON s.id = m.seance_id
                       JOIN enseignant e ON e.id = m.enseignant_remplacant_id
                      WHERE m.type = 'remplacement' AND m.date = j.jour AND m.deleted_at IS NULL
                        AND e.utilisateur_id = $3 AND e.deleted_at IS NULL
                        AND s.classe_id = c.id AND (t.id IS NULL OR s.attribution_id = t.id)))
            ORDER BY j.jour, c.nom, ma.libelle, t.id"#,
        ctx.ecole_id.0,
        annee.0,
        ctx.utilisateur_id.0,
        &jours,
        &par_cours,
        partout
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Cours {
        jour: r.jour,
        classe: r.classe,
        attribution: r.attribution,
        matiere: r.matiere,
    })
    .collect())
}

/// Les heures des séances de la personne, remplacements et déplacements compris ; rien si
/// l'école n'a pas d'emploi du temps publié.
async fn les_heures(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    modes: &BTreeMap<Date, ModeAppel>,
) -> Result<BTreeMap<CleDHeures, Heures>, Erreur> {
    let jours: Vec<Date> = modes.keys().copied().collect();
    let mut heures: BTreeMap<CleDHeures, Heures> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT j AS "jour!", x.classe_id AS "classe!", x.attribution_id AS "attribution!",
                  x.heure_debut AS "debut!", x.heure_fin AS "fin!"
             FROM unnest($2::date[]) AS j
            CROSS JOIN LATERAL edt_du_jour($1, j) AS x
             JOIN enseignant e ON e.id = x.enseignant_id
            WHERE e.utilisateur_id = $3 AND e.deleted_at IS NULL
              AND x.etat NOT IN ('annulation', 'deplacement')
            ORDER BY j, x.heure_debut, x.heure_fin"#,
        annee.0,
        &jours,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let par_cours = modes[&r.jour] == ModeAppel::Cours;
        let h = heures
            .entry((r.jour, r.classe, par_cours.then_some(r.attribution)))
            .or_default();
        match h.last_mut() {
            Some((_, fin)) if *fin >= r.debut => *fin = (*fin).max(r.fin),
            _ => h.push((r.debut, r.fin)),
        }
    }
    Ok(heures)
}

/// Pourquoi il n'y a pas cours, par jour, classe et demi-journée.
async fn les_fermetures(
    cx: &mut PgConnection,
    classes: &[Uuid],
    modes: &BTreeMap<Date, ModeAppel>,
) -> Result<BTreeMap<(Date, Uuid, String), String>, Erreur> {
    let (mut jours, mut demis) = (Vec::new(), Vec::new());
    for (j, mode) in modes {
        let du_jour: BTreeSet<&str> = moments(*mode).iter().map(|m| m.0.as_str()).collect();
        for d in du_jour {
            jours.push(*j);
            demis.push(d.to_owned());
        }
    }
    Ok(sqlx::query!(
        r#"SELECT j.jour AS "jour!", c AS "classe!", j.demi AS "demi!", f.raison AS "raison!"
             FROM unnest($1::date[], $2::text[]) AS j (jour, demi)
            CROSS JOIN unnest($3::uuid[]) AS c
            CROSS JOIN LATERAL pas_de_cours(c, j.jour, j.demi) AS f (raison)
            WHERE f.raison IS NOT NULL"#,
        &jours,
        &demis,
        classes
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| ((r.jour, r.classe, r.demi), r.raison))
    .collect())
}

/// Les élèves de chaque classe sur toute la période ; leurs noms vont au carnet.
async fn les_inscrits(
    cx: &mut PgConnection,
    classes: &[Uuid],
    du: Date,
    au: Date,
    carnet: &mut Carnet,
) -> Result<BTreeMap<Uuid, Vec<Inscrit>>, Erreur> {
    let mut inscrits: BTreeMap<Uuid, Vec<Inscrit>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT i.id, c.id AS classe, c.nom AS classe_nom, e.nom, e.prenom, i.suffixe_homonyme,
                  i.date_entree, i.date_sortie
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN classe c ON c.id = i.classe_id
            WHERE i.classe_id = ANY($1) AND i.deleted_at IS NULL
              AND i.date_entree <= $3 AND (i.date_sortie IS NULL OR i.date_sortie >= $2)
            ORDER BY c.nom, c.id, e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        classes,
        du,
        au
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if carnet.classes.last().is_none_or(|c| c.classe.0 != r.classe) {
            carnet.classes.push(ClasseDuCarnet {
                classe: ClasseId(r.classe),
                nom: r.classe_nom,
                eleves: Vec::new(),
            });
        }
        if let Some(c) = carnet.classes.last_mut() {
            c.eleves.push(EleveDuCarnet {
                inscription: InscriptionId(r.id),
                nom: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            });
        }
        inscrits.entry(r.classe).or_default().push(Inscrit {
            id: InscriptionId(r.id),
            entree: r.date_entree,
            sortie: r.date_sortie,
        });
    }
    Ok(inscrits)
}

/// D122 : les élèves exclus, jour par jour. On part des sanctions, rares, et la fonction de la
/// base tranche (`exclu_ce_jour_la`).
async fn les_exclus(
    cx: &mut PgConnection,
    classes: &[Uuid],
    jours: &[Date],
) -> Result<BTreeSet<(Date, Uuid)>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT DISTINCT j AS "jour!", i.id AS "inscription!"
             FROM sanction s
             JOIN type_sanction t ON t.id = s.type_sanction_id AND t.nature = 'exclusion_temporaire'
            CROSS JOIN LATERAL inscriptions_de_la_chaine(s.inscription_id) AS x (id)
             JOIN inscription i ON i.id = x.id AND i.classe_id = ANY($1) AND i.deleted_at IS NULL
            CROSS JOIN unnest($2::date[]) AS j
            WHERE s.deleted_at IS NULL AND s.statut = 'prononcee'
              AND j BETWEEN s.date_debut AND s.date_fin AND exclu_ce_jour_la(i.id, j)"#,
        classes,
        jours
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.jour, r.inscription))
    .collect())
}

/// Les appels déjà faits : par qui, à quelle heure.
async fn les_appels(
    cx: &mut PgConnection,
    classes: &[Uuid],
    du: Date,
    au: Date,
) -> Result<Faits, Erreur> {
    let mut faits = Faits::new();
    for r in sqlx::query!(
        r#"SELECT p.date, p.classe_id, p.demi_journee, p.attribution_id, p.moment, p.fait_le,
                  u.prenom || ' ' || u.nom AS "par!"
             FROM appel p JOIN utilisateur u ON u.id = p.fait_par
            WHERE p.classe_id = ANY($1) AND p.date BETWEEN $2 AND $3 AND p.deleted_at IS NULL
            ORDER BY p.fait_le"#,
        classes,
        du,
        au
    )
    .fetch_all(&mut *cx)
    .await?
    {
        faits.insert(
            (
                (r.date, r.classe_id, r.demi_journee, r.attribution_id),
                r.moment.unwrap_or_default(),
            ),
            (r.par, r.fait_le),
        );
    }
    Ok(faits)
}

/// Les absences déjà notées, avec ce que la feuille en montre.
async fn les_absences(
    cx: &mut PgConnection,
    classes: &[Uuid],
    du: Date,
    au: Date,
) -> Result<BTreeMap<Cle, Vec<Absence>>, Erreur> {
    let mut absences: BTreeMap<Cle, Vec<Absence>> = BTreeMap::new();
    for r in sqlx::query!(
        "SELECT date, classe_id, demi_journee, attribution_id, inscription_id, type, statut,
                minutes_retard, heure_depart, commentaire, signale_hors_appel
           FROM absence
          WHERE classe_id = ANY($1) AND date BETWEEN $2 AND $3 AND deleted_at IS NULL
          ORDER BY id",
        classes,
        du,
        au
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let statut: StatutAbsence = r.statut.parse()?;
        absences
            .entry((r.date, r.classe_id, r.demi_journee, r.attribution_id))
            .or_default()
            .push(Absence {
                inscription: r.inscription_id,
                genre: r.r#type.parse()?,
                minutes_retard: r.minutes_retard,
                heure_depart: r.heure_depart,
                commentaire: r.commentaire,
                hors_appel: r.signale_hors_appel,
                justifiee: statut != StatutAbsence::NonJustifiee,
            });
    }
    Ok(absences)
}
