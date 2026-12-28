//! « Jours sans cours » (B33, D-092) : fêtes, vacances et empêchements de l'année, et ce que l'on
//! propose d'y mettre (l'an passé, les fêtes du pays).

use std::collections::HashSet;

use domaine::enums::{DemiJourneeFermee, MotifJourSansCours, StatutAnnee};
use domaine::finances::decaler_d_un_an;
use domaine::id::{AnneeScolaireId, JourSansCoursId};
use domaine::jours::{
    date_mobile, dates_en_lettres, fetes, jours_ouvrables, meme_fete, paques, revient,
};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration};
use uuid::Uuid;

use super::classes::{AnneeChoix, Renvoi};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::{
    DemandeJourSansCours, date_fr, declarer_jour_sans_cours, declarer_jours_sans_cours,
    modifier_jour_sans_cours, retirer_jour_sans_cours,
};
use crate::contexte::Contexte;
use crate::emploi_du_temps::nom_du_jour;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JourLigne {
    pub jour: JourSansCoursId,
    pub version: i64,
    pub libelle: String,
    /// « Du samedi 19 décembre 2026 au dimanche 3 janvier 2027 ».
    pub dates: String,
    /// « Vacances · toute l'école · 13 jours de classe ».
    pub detail: String,
    /// Absences qui ne comptent pas, évaluations et cours prévus ces jours-là.
    pub a_savoir: Vec<String>,
    /// Pour l'icône.
    pub motif: MotifJourSansCours,
    pub date_debut: Date,
    pub date_fin: Date,
    pub demi_journee: Option<DemiJourneeFermee>,
    pub cycle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeJours {
    pub titre: &'static str,
    /// Déjà passés : repliés.
    pub passes: bool,
    pub jours: Vec<JourLigne>,
}

/// Un jour que l'école peut ajouter d'un clic, dates à ajuster.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Proposition {
    pub libelle: String,
    /// « Fête du pays », « Comme en 2025-2026 », « À dater : change chaque année ».
    pub detail: String,
    pub motif: MotifJourSansCours,
    /// Vide : la date n'est pas connue.
    pub date_debut: Option<Date>,
    pub date_fin: Option<Date>,
    pub demi_journee: Option<DemiJourneeFermee>,
    pub cycle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MotifChoix {
    pub motif: MotifJourSansCours,
    pub libelle: &'static str,
    /// Dans le champ du nom, en gris.
    pub exemple: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CycleChoix {
    /// Vide : toute l'école.
    pub cycle: Option<String>,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranJours {
    pub titre: &'static str,
    pub resume: String,
    pub annee: Option<AnneeScolaireId>,
    /// Seulement s'il y en a plusieurs.
    pub annees: Vec<AnneeChoix>,
    pub vide: Option<Renvoi>,
    /// Année clôturée : on lit, on ne change plus.
    pub ferme: Option<&'static str>,
    pub peut_modifier: bool,
    /// « Le dimanche est déjà un jour sans cours, chaque semaine. »
    pub repos: Option<Renvoi>,
    pub groupes: Vec<GroupeJours>,
    /// Rien de déclaré.
    pub rien: Option<&'static str>,
    /// « Pas encore notées : Tabaski, Maouloud et 2 de plus. »
    pub a_ajouter: Option<String>,
    pub propositions: Vec<Proposition>,
    pub motifs: Vec<MotifChoix>,
    /// Seulement si l'école a plusieurs cycles.
    pub cycles: Vec<CycleChoix>,
    pub date_min: Option<Date>,
    pub date_max: Option<Date>,
    /// Aujourd'hui, ramené dans l'année.
    pub date_proposee: Option<Date>,
    pub fait: Option<String>,
    /// Après une action : ce qui reste à faire.
    pub ensuite: Option<Renvoi>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map(|p| p.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

fn motif_fr(m: MotifJourSansCours) -> &'static str {
    use MotifJourSansCours::*;
    match m {
        Ferie => "Fête",
        Vacances => "Vacances",
        Examen => "Examen",
        Evenement => "Événement de l'école",
        EmpechementPolitique => "Ville morte, troubles",
        EmpechementNaturel => "Intempéries",
        Autre => "Autre",
    }
}

const MOTIFS: [(MotifJourSansCours, &str); 7] = [
    (MotifJourSansCours::Ferie, "Tabaski"),
    (MotifJourSansCours::Vacances, "Vacances de Noël"),
    (MotifJourSansCours::Examen, "Épreuves du BEPC"),
    (MotifJourSansCours::Evenement, "Journée pédagogique"),
    (MotifJourSansCours::EmpechementPolitique, "Ville morte"),
    (MotifJourSansCours::EmpechementNaturel, "Inondations"),
    (MotifJourSansCours::Autre, "Coupure d'eau"),
];

struct Lu {
    id: Uuid,
    version: i64,
    debut: Date,
    fin: Date,
    demi: Option<DemiJourneeFermee>,
    cycle: Option<String>,
    cycle_libelle: Option<String>,
    motif: MotifJourSansCours,
    libelle: String,
    absences: i64,
}

impl Lu {
    fn toute_l_ecole(&self) -> bool {
        self.cycle.is_none() && self.demi.is_none()
    }
}

async fn lire_jours(cx: &mut PgConnection, annee: Uuid) -> Result<Vec<Lu>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT j.id, j.version, j.date_debut, j.date_fin, j.demi_journee, j.motif, j.libelle,
                  c.code AS "cycle?", c.libelle AS "cycle_libelle?",
                  (SELECT count(*) FROM absence a JOIN classe k ON k.id = a.classe_id
                    WHERE a.annee_scolaire_id = j.annee_scolaire_id AND a.deleted_at IS NULL
                      AND a.date BETWEEN j.date_debut AND j.date_fin
                      AND jour_sans_cours_couvre(j, k.cycle_id, a.date, a.demi_journee)) AS "absences!"
             FROM jour_sans_cours j LEFT JOIN cycle c ON c.id = j.cycle_id
            WHERE j.annee_scolaire_id = $1 AND j.deleted_at IS NULL
            ORDER BY j.date_debut, j.date_fin, j.id"#,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|l| {
            Ok(Lu {
                id: l.id,
                version: l.version,
                debut: l.date_debut,
                fin: l.date_fin,
                demi: l.demi_journee.as_deref().map(str::parse).transpose()?,
                cycle: l.cycle,
                cycle_libelle: l.cycle_libelle,
                motif: l.motif.parse()?,
                libelle: l.libelle,
                absences: l.absences,
            })
        })
        .collect()
}

/// Les évaluations et les cours déplacés prévus un jour qui n'aura pas cours. Rien n'est
/// supprimé ni refusé : on le dit.
async fn prevus(
    cx: &mut PgConnection,
    annee: Uuid,
    le: Date,
) -> Result<Vec<(Uuid, String)>, Erreur> {
    let evaluations = sqlx::query!(
        r#"SELECT j.id, e.date, m.libelle AS matiere, k.nom AS classe
             FROM jour_sans_cours j
             JOIN evaluation e ON e.annee_scolaire_id = j.annee_scolaire_id AND e.deleted_at IS NULL
                              AND e.date BETWEEN j.date_debut AND j.date_fin
             JOIN classe k ON k.id = e.classe_id
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id
             JOIN matiere m ON m.id = p.matiere_id
            WHERE j.annee_scolaire_id = $1 AND j.deleted_at IS NULL AND e.date >= $2
              AND jour_sans_cours_couvre(j, k.cycle_id, e.date, 'journee')
            ORDER BY e.date, k.nom, m.libelle"#,
        annee,
        le
    )
    .fetch_all(&mut *cx)
    .await?;
    let deplaces = sqlx::query!(
        r#"SELECT j.id, count(*) AS "n!"
             FROM jour_sans_cours j
             JOIN modification_seance x ON x.annee_scolaire_id = j.annee_scolaire_id
                                       AND x.deleted_at IS NULL AND x.type = 'deplacement'
                                       AND x.nouvelle_date BETWEEN j.date_debut AND j.date_fin
             JOIN seance s ON s.id = x.seance_id
             JOIN classe k ON k.id = s.classe_id
            WHERE j.annee_scolaire_id = $1 AND j.deleted_at IS NULL AND x.nouvelle_date >= $2
              AND jour_sans_cours_couvre(j, k.cycle_id, x.nouvelle_date, edt_demi(x.nouvelle_heure_debut))
            GROUP BY j.id"#,
        annee,
        le
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut dit: Vec<(Uuid, String)> = Vec::new();
    let mut vus = HashSet::new();
    for e in &evaluations {
        if !vus.insert(e.id) {
            continue;
        }
        let siennes: Vec<_> = evaluations.iter().filter(|x| x.id == e.id).collect();
        let noms: Vec<String> = siennes
            .iter()
            .take(2)
            .map(|x| format!("{} en {} le {}", x.matiere, x.classe, date_fr(x.date)))
            .collect();
        let reste = siennes.len() - noms.len();
        dit.push((
            e.id,
            format!(
                "{} : {}{}.",
                if siennes.len() > 1 {
                    format!("{} évaluations sont prévues ces jours-là", siennes.len())
                } else {
                    "Une évaluation est prévue".into()
                },
                noms.join(", "),
                match reste {
                    0 => String::new(),
                    n => format!(" et {n} de plus"),
                }
            ),
        ));
    }
    for d in deplaces {
        dit.push((
            d.id,
            if d.n > 1 {
                format!(
                    "{} cours avaient été déplacés ici : ils n'auront pas lieu.",
                    d.n
                )
            } else {
                "Un cours avait été déplacé ici : il n'aura pas lieu.".into()
            },
        ));
    }
    Ok(dit)
}

fn ligne(j: Lu, repos: &[i16], prevus: &[(Uuid, String)]) -> JourLigne {
    let n = jours_ouvrables(j.debut, j.fin, repos).count() as i64;
    let mut detail = vec![motif_fr(j.motif).to_owned()];
    detail.push(match &j.cycle_libelle {
        Some(c) => format!("{c} seulement"),
        None => "toute l'école".into(),
    });
    match j.demi {
        Some(DemiJourneeFermee::Matin) => detail.push("le matin seulement".into()),
        Some(DemiJourneeFermee::ApresMidi) => detail.push("l'après-midi seulement".into()),
        None => {}
    }
    if n == 0 {
        detail.push("déjà un jour de repos".into());
    } else if j.debut != j.fin {
        detail.push(pluriel(n, "jour de classe", "jours de classe"));
    }
    let mut a_savoir = Vec::new();
    if j.absences > 0 {
        a_savoir.push(absences_gardees(j.absences));
    }
    a_savoir.extend(
        prevus
            .iter()
            .filter(|(id, _)| *id == j.id)
            .map(|(_, t)| t.clone()),
    );
    JourLigne {
        jour: j.id.into(),
        version: j.version,
        dates: majuscule(&dates_en_lettres(j.debut, j.fin)),
        detail: detail.join(" · "),
        a_savoir,
        libelle: j.libelle,
        motif: j.motif,
        date_debut: j.debut,
        date_fin: j.fin,
        demi_journee: j.demi,
        cycle: j.cycle,
    }
}

fn absences_gardees(n: i64) -> String {
    if n > 1 {
        format!(
            "{} absences déjà notées : gardées, elles ne comptent pas.",
            nombre(n)
        )
    } else {
        "Une absence déjà notée : gardée, elle ne compte pas.".into()
    }
}

struct Annee {
    id: Uuid,
    code: String,
    debut: Date,
    fin: Date,
    repos: Vec<i16>,
    ouverte: bool,
}

/// Une date de l'an passé, cette année ; Pâques se recalcule, la lune ne se devine pas.
fn cette_annee(libelle: &str, avant: Date) -> Option<Date> {
    if !date_mobile(libelle) {
        return Some(decaler_d_un_an(avant));
    }
    let lundi = |an| paques(an).map(|d| d + Duration::days(1));
    (lundi(avant.year()) == Some(avant)).then(|| lundi(avant.year() + 1))?
}

/// Les fêtes et vacances de l'an passé, puis les fêtes du pays, moins ce qui est déjà déclaré,
/// passé, ou tombe un jour de repos.
fn proposer(a: &Annee, le: Date, la: &[Lu], avant: Vec<Lu>, code_avant: &str) -> Vec<Proposition> {
    let deja = |motif: MotifJourSansCours, libelle: &str, cycle: &Option<String>| {
        la.iter()
            .any(|j| j.motif == motif && j.cycle == *cycle && meme_fete(&j.libelle, libelle))
    };
    let couvert = |du: Date, au: Date, vacances: &[Proposition]| {
        la.iter()
            .any(|j| j.toute_l_ecole() && j.debut <= du && au <= j.fin)
            || vacances.iter().any(|p| {
                p.cycle.is_none()
                    && p.demi_journee.is_none()
                    && p.date_debut.is_some_and(|d| d <= du)
                    && p.date_fin.is_some_and(|f| au <= f)
            })
    };
    let mut p: Vec<Proposition> = Vec::new();
    let (vacances, feries): (Vec<Lu>, Vec<Lu>) = avant
        .into_iter()
        .filter(|j| revient(j.motif))
        .partition(|j| j.motif == MotifJourSansCours::Vacances);
    for j in vacances {
        if deja(j.motif, &j.libelle, &j.cycle) {
            continue;
        }
        let (du, au) = (
            decaler_d_un_an(j.debut).max(a.debut),
            decaler_d_un_an(j.fin).min(a.fin),
        );
        if au < du || au < le || couvert(du, au, &[]) {
            continue;
        }
        p.push(Proposition {
            detail: format!("Comme en {code_avant}, dates à vérifier"),
            libelle: j.libelle,
            motif: j.motif,
            date_debut: Some(du),
            date_fin: Some(au),
            demi_journee: j.demi,
            cycle: j.cycle,
        });
    }
    let n_vacances = p.len();
    let mut ajouter = |libelle: String,
                       detail: String,
                       dates: Option<(Date, Date)>,
                       demi: Option<DemiJourneeFermee>,
                       cycle: Option<String>| {
        if deja(MotifJourSansCours::Ferie, &libelle, &cycle)
            || p.iter().any(|x| {
                x.motif == MotifJourSansCours::Ferie
                    && x.cycle == cycle
                    && meme_fete(&x.libelle, &libelle)
            })
        {
            return;
        }
        if let Some((du, au)) = dates
            && (du < a.debut
                || au > a.fin
                || au < le
                || jours_ouvrables(du, au, &a.repos).next().is_none()
                || couvert(du, au, &p[..n_vacances]))
        {
            return;
        }
        p.push(Proposition {
            libelle,
            detail: if dates.is_some() {
                detail
            } else {
                "Date à choisir : elle change chaque année".into()
            },
            motif: MotifJourSansCours::Ferie,
            date_debut: dates.map(|d| d.0),
            date_fin: dates.map(|d| d.1),
            demi_journee: demi,
            cycle,
        });
    };
    for j in feries {
        let dates = cette_annee(&j.libelle, j.debut).map(|du| (du, du + (j.fin - j.debut)));
        ajouter(
            j.libelle,
            format!("Comme en {code_avant}"),
            dates,
            j.demi,
            j.cycle,
        );
    }
    for (libelle, jour) in fetes(a.debut, a.fin) {
        ajouter(
            libelle.into(),
            "Fête du pays".into(),
            jour.map(|j| (j, j)),
            None,
            None,
        );
    }
    p.sort_by_key(|x| (x.date_debut.is_none(), x.date_debut));
    p
}

fn pas_encore_notees(p: &[Proposition]) -> Option<String> {
    let mut noms: Vec<String> = p.iter().take(3).map(|x| x.libelle.clone()).collect();
    match p.len() - noms.len() {
        0 => {}
        1 => noms.push(p[3].libelle.clone()),
        n => noms.push(format!("{n} de plus")),
    }
    (!noms.is_empty()).then(|| format!("Pas encore noté : {}.", super::classes::enumerer(&noms)))
}

pub async fn ecran_jours(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    le: Date,
) -> Result<EcranJours, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger("jour_sans_cours.gerer")?;
    let peut_repos = d.exiger("annee.gerer").is_ok();
    let annees: Vec<Annee> = sqlx::query!(
        "SELECT s.id, a.code, s.statut, s.date_debut, s.date_fin, s.jours_de_repos
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|a| Annee {
        id: a.id,
        code: a.code,
        debut: a.date_debut,
        fin: a.date_fin,
        repos: a.jours_de_repos,
        ouverte: a.statut != StatutAnnee::Cloturee.as_str(),
    })
    .collect();
    let mut e = EcranJours {
        titre: "Jours sans cours",
        resume: String::new(),
        annee: None,
        annees: Vec::new(),
        vide: None,
        ferme: None,
        peut_modifier: false,
        repos: None,
        groupes: Vec::new(),
        rien: None,
        a_ajouter: None,
        propositions: Vec::new(),
        motifs: Vec::new(),
        cycles: Vec::new(),
        date_min: None,
        date_max: None,
        date_proposee: None,
        fait: None,
        ensuite: None,
    };
    let id = match annee {
        Some(a) => Some(a.0),
        None => annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .map(|a| a.0.0)
            .or(annees.first().map(|a| a.id)),
    };
    let Some(rang) = annees.iter().position(|a| Some(a.id) == id) else {
        if annee.is_some() {
            return Err(Erreur::Introuvable {
                entite: "année scolaire",
            });
        }
        e.resume = "Aucune année ouverte".into();
        e.vide = Some(Renvoi {
            phrase: "Les jours sans cours appartiennent à une année : l'ouvrir d'abord.".into(),
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        });
        return Ok(e);
    };
    let a = &annees[rang];
    e.annee = Some(a.id.into());
    if annees.len() > 1 {
        e.annees = annees
            .iter()
            .map(|a| AnneeChoix {
                annee: a.id.into(),
                libelle: a.code.clone(),
            })
            .collect();
    }
    e.peut_modifier = a.ouverte;
    if !a.ouverte {
        e.ferme = Some("Année clôturée : ses jours sans cours ne changent plus.");
    }
    if !a.repos.is_empty() {
        let noms: Vec<String> = a
            .repos
            .iter()
            .map(|j| format!("le {}", nom_du_jour(*j)))
            .collect();
        e.repos = Some(Renvoi {
            phrase: majuscule(&if noms.len() > 1 {
                format!(
                    "{} sont déjà sans cours, chaque semaine.",
                    super::classes::enumerer(&noms)
                )
            } else {
                format!("{} est déjà sans cours, chaque semaine.", noms[0])
            }),
            ecran: "reglages.annee",
            bouton: if peut_repos && a.ouverte {
                "Changer"
            } else {
                ""
            },
        });
    }

    let jours = lire_jours(&mut cx, a.id).await?;
    let prevus = prevus(&mut cx, a.id, le).await?;
    let fermes: HashSet<Date> = jours
        .iter()
        .filter(|j| j.toute_l_ecole())
        .flat_map(|j| jours_ouvrables(j.debut, j.fin, &a.repos))
        .collect();
    e.resume = format!(
        "{} · {}",
        a.code,
        match fermes.len() {
            0 => "aucun jour de fermeture".into(),
            n => pluriel(
                n as i64,
                "jour de classe en moins",
                "jours de classe en moins"
            ),
        }
    );
    if a.ouverte {
        let avant = match annees.get(rang + 1) {
            Some(v) => (lire_jours(&mut cx, v.id).await?, v.code.as_str()),
            None => (Vec::new(), ""),
        };
        e.propositions = proposer(a, le, &jours, avant.0, avant.1);
        e.a_ajouter = pas_encore_notees(&e.propositions);
        e.motifs = MOTIFS
            .iter()
            .map(|(motif, exemple)| MotifChoix {
                motif: *motif,
                libelle: motif_fr(*motif),
                exemple,
            })
            .collect();
        let cycles = sqlx::query!(
            "SELECT c.code, c.libelle FROM ecole_cycle x JOIN cycle c ON c.id = x.cycle_id
              WHERE x.ecole_id = $1 AND x.deleted_at IS NULL ORDER BY c.ordre",
            ctx.ecole_id.0
        )
        .fetch_all(&mut *cx)
        .await?;
        if cycles.len() > 1 {
            e.cycles = std::iter::once(CycleChoix {
                cycle: None,
                libelle: "Toute l'école".into(),
            })
            .chain(cycles.into_iter().map(|c| CycleChoix {
                cycle: Some(c.code),
                libelle: c.libelle,
            }))
            .collect();
        }
        e.date_min = Some(a.debut);
        e.date_max = Some(a.fin);
        e.date_proposee = Some(le.clamp(a.debut, a.fin));
        if jours.is_empty() {
            e.rien = Some("Aucun jour sans cours pour cette année.");
        }
    } else if jours.is_empty() {
        e.rien = Some("Aucun jour sans cours n'a été déclaré cette année-là.");
    }

    let (mut en_cours, mut a_venir, mut passes) = (Vec::new(), Vec::new(), Vec::new());
    for j in jours {
        let ou = if j.fin < le {
            &mut passes
        } else if j.debut > le {
            &mut a_venir
        } else {
            &mut en_cours
        };
        ou.push(ligne(j, &a.repos, &prevus));
    }
    // Le plus récent d'abord : c'est lui que l'on corrige.
    passes.reverse();
    for (titre, passes, jours) in [
        ("Aujourd'hui", false, en_cours),
        ("À venir", false, a_venir),
        ("Passés", true, passes),
    ] {
        if !jours.is_empty() {
            e.groupes.push(GroupeJours {
                titre,
                passes,
                jours,
            });
        }
    }
    Ok(e)
}

// --- Actions : chacune rend l'écran relu --------------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    le: Date,
    fait: String,
    prevenir: bool,
) -> Result<EcranJours, Erreur> {
    let mut e = ecran_jours(pool, ctx, Some(annee), le).await?;
    e.fait = Some(fait);
    e.ensuite = prevenir.then(|| Renvoi {
        phrase: "Les familles ne sont pas prévenues automatiquement.".into(),
        ecran: "messages.ecrire",
        bouton: "Écrire aux parents",
    });
    Ok(e)
}

fn avec_absences(fait: String, n: i64) -> String {
    match n {
        0 => fait,
        n => format!("{fait} {}", absences_gardees(n)),
    }
}

pub async fn declarer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeJourSansCours,
    le: Date,
) -> Result<EcranJours, Erreur> {
    let j = declarer_jour_sans_cours(pool, ctx, annee, d).await?;
    let fait = avec_absences(
        format!("{} : c'est noté.", d.libelle.trim()),
        j.absences_concernees,
    );
    relu(pool, ctx, annee, le, fait, d.date_fin >= le).await
}

/// Les propositions cochées, d'un coup.
pub async fn ajouter(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    demandes: &[DemandeJourSansCours],
    le: Date,
) -> Result<EcranJours, Erreur> {
    let ajoutes = declarer_jours_sans_cours(pool, ctx, annee, demandes).await?;
    let fait = match ajoutes.len() {
        0 => "Ces jours étaient déjà notés.".into(),
        1 => "Une déclaration ajoutée.".into(),
        n => format!("{n} déclarations ajoutées."),
    };
    let absences = ajoutes.iter().map(|j| j.absences_concernees).sum();
    relu(pool, ctx, annee, le, avec_absences(fait, absences), false).await
}

pub async fn modifier(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    jour: JourSansCoursId,
    version: i64,
    d: &DemandeJourSansCours,
    le: Date,
) -> Result<EcranJours, Erreur> {
    let j = modifier_jour_sans_cours(pool, ctx, jour, version, d).await?;
    let fait = avec_absences(
        format!("{} : c'est corrigé.", d.libelle.trim()),
        j.absences_concernees,
    );
    relu(pool, ctx, annee, le, fait, d.date_fin >= le).await
}

pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    jour: JourSansCoursId,
    version: i64,
    le: Date,
) -> Result<EcranJours, Erreur> {
    let n = retirer_jour_sans_cours(pool, ctx, jour, version).await?;
    let fait = match n {
        0 => "Déclaration retirée.".into(),
        1 => "Déclaration retirée : une absence compte de nouveau.".into(),
        n => format!(
            "Déclaration retirée : {} absences comptent de nouveau.",
            nombre(n)
        ),
    };
    relu(pool, ctx, annee, le, fait, false).await
}
