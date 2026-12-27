//! « Absences des enseignants » (B24, D-083) : signaler une absence (un ou plusieurs jours) ou
//! un retard, examiner le motif, voir les cours qui restent à régler (D55, D105). L'enseignant
//! ouvre le même écran et n'y voit que les siennes, sans rien pouvoir changer.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use domaine::enums::{DemiJourneeFermee, StatutAbsence, TypeAbsenceEnseignant};
use domaine::id::EnseignantId;
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use super::construire::pluriel;
use super::edt::majuscule;
use super::liste::PAR_PAGE;
use super::publication::jour_et_date;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::enseignants::{
    AbsenceEnseignantVue, AbsenceVersion, CoursDeLAbsence, DemandeAbsenceEnseignant,
    DemandePeriodeAbsence, GERER, absences_des_enseignants, cours_des_absences,
    demi_journees_ouvertes, retirer_absences_enseignant, signaler_absence_enseignant,
    signaler_periode_enseignant, trancher_absences_enseignant,
};
use crate::contexte::Contexte;
use crate::emploi_du_temps::enseignants::ma_fiche;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeAbsence {
    AujourdHui,
    AExaminer,
    AVenir,
    Toutes,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeAbsences {
    /// Vide : aujourd'hui s'il y en a, sinon les motifs à examiner, sinon toutes.
    pub groupe: Option<GroupeAbsence>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentAbsence {
    Journee,
    Matin,
    ApresMidi,
}

/// Ce que le formulaire envoie. Un retard : une seule demi-journée et ses minutes.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Signaler {
    pub enseignant: EnseignantId,
    #[serde(rename = "type")]
    pub genre: TypeAbsenceEnseignant,
    pub du: Date,
    /// Vide : un seul jour.
    #[serde(default)]
    pub au: Option<Date>,
    pub moment: MomentAbsence,
    #[serde(default)]
    pub minutes: Option<i16>,
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Trancher {
    pub absences: Vec<AbsenceVersion>,
    pub accepte: bool,
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteAbsence {
    pub groupe: GroupeAbsence,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix<T> {
    pub valeur: T,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneAbsence {
    /// Les demi-journées de la ligne et leur version (jamais montrées).
    pub absences: Vec<AbsenceVersion>,
    pub nom: String,
    /// « Retard de 20 minutes » ; vide pour une absence.
    pub quoi: Option<String>,
    /// « Du lundi 09/11/2026 au mercredi 11/11/2026, toute la journée ».
    pub quand: String,
    /// Le premier et le dernier jour, pour n'en retirer que la fin.
    pub du: Date,
    pub au: Date,
    pub etat: &'static str,
    pub ton: &'static str,
    pub motif: Option<String>,
    pub motif_code: Option<String>,
    pub commentaire: Option<String>,
    /// « 2 cours à régler », « 2 cours réglés ».
    pub cours: Option<String>,
    /// Le premier jour à régler, à ouvrir dans « Changements du jour ».
    pub a_regler_le: Option<Date>,
    pub peut_justifier: bool,
    pub peut_refuser: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranAbsences {
    pub titre: &'static str,
    pub resume: String,
    /// La direction gère toutes les absences ; un enseignant lit les siennes.
    pub direction: bool,
    pub cartes: Vec<CarteAbsence>,
    pub enseignants: Vec<Choix<EnseignantId>>,
    pub motifs: Vec<Choix<String>>,
    pub moments: Vec<Choix<MomentAbsence>>,
    /// Le jour proposé par le formulaire : aujourd'hui, sinon le prochain jour de classe.
    pub date_proposee: Option<Date>,
    /// Quand il n'y a qu'un enseignant à l'écran : ce qu'il a manqué jusqu'ici.
    pub bilan: Option<String>,
    pub lignes: Vec<LigneAbsence>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub a_savoir: Option<String>,
    pub a_savoir_le: Option<Date>,
    pub bloque: Option<&'static str>,
}

fn etat_en_clair(s: StatutAbsence) -> (&'static str, &'static str) {
    match s {
        StatutAbsence::NonJustifiee => ("Sans motif", "alerte"),
        StatutAbsence::EnAttente => ("Motif à examiner", "attention"),
        StatutAbsence::Justifiee => ("Justifiée", "bon"),
        StatutAbsence::Refusee => ("Motif refusé", "alerte"),
    }
}

/// Une absence telle qu'on la raconte : des jours qui se suivent, au même moment.
struct Suite {
    enseignant: EnseignantId,
    nom: String,
    genre: TypeAbsenceEnseignant,
    minutes: Option<i16>,
    statut: StatutAbsence,
    motif: Option<String>,
    commentaire: Option<String>,
    du: Date,
    au: Date,
    jours: usize,
    /// (matin, après-midi).
    moment: (bool, bool),
    absences: Vec<AbsenceVersion>,
}

impl Suite {
    fn pareille(&self, x: &Suite) -> bool {
        self.enseignant == x.enseignant
            && self.genre == TypeAbsenceEnseignant::Absence
            && x.genre == TypeAbsenceEnseignant::Absence
            && self.statut == x.statut
            && self.motif == x.motif
            && self.commentaire == x.commentaire
    }

    fn quand(&self) -> String {
        let moment = match self.moment {
            (true, true) => "toute la journée",
            (true, false) => "le matin",
            _ => "l'après-midi",
        };
        if self.du == self.au {
            format!("{}, {moment}", majuscule(&jour_et_date(self.du)))
        } else {
            format!(
                "Du {} au {}, {moment} ({} jours)",
                jour_et_date(self.du),
                jour_et_date(self.au),
                self.jours
            )
        }
    }
}

/// Les demi-journées d'un même enseignant réunies en absences : d'abord la journée, puis les
/// jours de classe qui se suivent (un dimanche ou un férié entre deux ne coupe rien).
fn en_suites(mut vues: Vec<AbsenceEnseignantVue>, ouvertes: &BTreeSet<(Date, bool)>) -> Vec<Suite> {
    let apres_midi = |a: &AbsenceEnseignantVue| a.demi_journee == DemiJourneeFermee::ApresMidi;
    vues.sort_by_key(|a| (a.enseignant.0, a.date, apres_midi(a)));
    let mut jours: Vec<Suite> = Vec::new();
    for a in vues {
        let soir = apres_midi(&a);
        let s = Suite {
            enseignant: a.enseignant,
            nom: format!("{} {}", a.nom, a.prenom),
            genre: a.genre,
            minutes: a.minutes_retard,
            statut: a.statut,
            motif: a.motif,
            commentaire: a.commentaire,
            du: a.date,
            au: a.date,
            jours: 1,
            moment: (!soir, soir),
            absences: vec![(a.id, a.version)],
        };
        match jours.last_mut() {
            Some(p) if p.au == s.du && p.pareille(&s) => {
                p.moment.1 = true;
                p.absences.extend(s.absences);
            }
            _ => jours.push(s),
        }
    }
    let ferme_entre = |a: Date, b: Date| {
        ouvertes
            .range((a + Duration::days(1), false)..(b, false))
            .next()
            .is_none()
    };
    let mut suites: Vec<Suite> = Vec::new();
    for s in jours {
        match suites.last_mut() {
            Some(p)
                if p.au < s.du
                    && p.moment == s.moment
                    && p.pareille(&s)
                    && ferme_entre(p.au, s.du) =>
            {
                p.au = s.au;
                p.jours += 1;
                p.absences.extend(s.absences);
            }
            _ => suites.push(s),
        }
    }
    suites
}

/// « 3 demi-journées d'absence, dont 1 sans justification · 1 retard », jusqu'au jour `le`.
fn bilan(vues: &[AbsenceEnseignantVue], le: Date) -> Option<String> {
    let passees = || vues.iter().filter(|a| a.date <= le);
    let absences = || passees().filter(|a| a.genre == TypeAbsenceEnseignant::Absence);
    let (n, retards) = (absences().count(), passees().count() - absences().count());
    let sans = absences()
        .filter(|a| a.statut != StatutAbsence::Justifiee)
        .count();
    let mut morceaux = Vec::new();
    if n > 0 {
        let tout = pluriel(n, "demi-journée d'absence", "demi-journées d'absence");
        morceaux.push(match sans {
            0 => format!("{tout}, toutes justifiées"),
            s if s == n => format!("{tout}, sans justification"),
            s => format!("{tout}, dont {} sans justification", nombre(s as i64)),
        });
    }
    if retards > 0 {
        morceaux.push(pluriel(retards, "retard", "retards"));
    }
    (!morceaux.is_empty()).then(|| format!("Cette année : {}.", morceaux.join(" · ")))
}

pub async fn ecran_absences(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeAbsences,
    le: Date,
) -> Result<EcranAbsences, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    let direction = droits.exiger(GERER).is_ok();
    if !direction {
        // D55 : l'enseignant voit toujours les siennes.
        droits.exiger("absence.saisir_siennes")?;
    }
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| direction && !c.is_empty());
    let mut e = EcranAbsences {
        titre: if direction {
            "Absences des enseignants"
        } else {
            "Mes absences"
        },
        resume: String::new(),
        direction,
        cartes: Vec::new(),
        enseignants: Vec::new(),
        motifs: Vec::new(),
        moments: [
            (MomentAbsence::Journee, "Toute la journée"),
            (MomentAbsence::Matin, "Le matin"),
            (MomentAbsence::ApresMidi, "L'après-midi"),
        ]
        .map(|(valeur, l)| Choix {
            valeur,
            libelle: l.into(),
        })
        .into(),
        date_proposee: None,
        bilan: None,
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: cle.is_some(),
        fait: None,
        a_savoir: None,
        a_savoir_le: None,
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    if !direction && ma_fiche(&mut cx, ctx).await?.is_none() {
        e.bloque = Some(
            "Ce compte n'est pas relié à une fiche d'enseignant : demander à la direction de le faire.",
        );
        return Ok(e);
    }
    let y = sqlx::query!(
        "SELECT date_debut, date_fin FROM annee_scolaire WHERE id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let ouvertes = demi_journees_ouvertes(&mut cx, annee.0, y.date_debut, y.date_fin).await?;
    let mut libelles: HashMap<String, String> = HashMap::new();
    for m in sqlx::query!(
        "SELECT code, libelle, actif AND deleted_at IS NULL AS \"en_service!\" FROM motif_absence
          ORDER BY code = 'AUTRE', libelle"
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if direction && m.en_service {
            e.motifs.push(Choix {
                valeur: m.code.clone(),
                libelle: m.libelle.clone(),
            });
        }
        libelles.insert(m.code, m.libelle);
    }
    if direction {
        e.date_proposee = ouvertes
            .range((le, false)..)
            .next()
            .or(ouvertes.last())
            .map(|(j, _)| *j);
        e.enseignants = sqlx::query!(
            r#"SELECT id, nom || ' ' || prenom AS "nom!" FROM enseignant
                WHERE ecole_id = $1 AND deleted_at IS NULL AND actif
                ORDER BY nom, prenom, id"#,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|t| Choix {
            valeur: EnseignantId(t.id),
            libelle: t.nom,
        })
        .collect();
    }
    drop(cx);

    let mut vues = absences_des_enseignants(pool, ctx, annee, None).await?;
    if let Some(c) = &cle {
        vues.retain(|a| cle_de_comparaison(&format!("{} {}", a.nom, a.prenom)).contains(c));
    }
    let qui: BTreeSet<Uuid> = vues.iter().map(|a| a.enseignant.0).collect();
    if qui.len() == 1 && (!direction || cle.is_some()) {
        e.bilan = bilan(&vues, le);
    }
    let dans = |s: &Suite, g: GroupeAbsence| match g {
        GroupeAbsence::AujourdHui => s.du <= le && le <= s.au,
        GroupeAbsence::AExaminer => s.statut == StatutAbsence::EnAttente,
        GroupeAbsence::AVenir => s.du > le,
        GroupeAbsence::Toutes => true,
    };
    let suites = en_suites(vues, &ouvertes);
    let combien = |g| suites.iter().filter(|s| dans(s, g)).count();
    let (jour, examiner, venir, toutes) = (
        combien(GroupeAbsence::AujourdHui),
        combien(GroupeAbsence::AExaminer),
        combien(GroupeAbsence::AVenir),
        suites.len(),
    );
    let groupe = match d.groupe {
        _ if !direction => GroupeAbsence::Toutes,
        Some(g) => g,
        None if jour > 0 => GroupeAbsence::AujourdHui,
        None if examiner > 0 => GroupeAbsence::AExaminer,
        None => GroupeAbsence::Toutes,
    };
    if direction {
        let carte = |g, titre, n: usize, detail, ton| CarteAbsence {
            groupe: g,
            titre,
            nombre: nombre(n as i64),
            detail,
            ton,
            actif: g == groupe,
        };
        e.cartes = vec![
            carte(
                GroupeAbsence::AujourdHui,
                "Aujourd'hui",
                jour,
                "absences et retards",
                if jour == 0 { "bon" } else { "alerte" },
            ),
            carte(
                GroupeAbsence::AExaminer,
                "À examiner",
                examiner,
                "un motif est donné",
                if examiner == 0 { "bon" } else { "attention" },
            ),
            carte(
                GroupeAbsence::AVenir,
                "À venir",
                venir,
                "déjà annoncées",
                "neutre",
            ),
            carte(
                GroupeAbsence::Toutes,
                "Toutes",
                toutes,
                "depuis la rentrée",
                "neutre",
            ),
        ];
    }
    e.resume = if !direction {
        "Ce que la direction a noté".into()
    } else if jour == 0 {
        format!("{} · personne aujourd'hui", majuscule(&jour_et_date(le)))
    } else {
        format!(
            "{} · {}",
            majuscule(&jour_et_date(le)),
            pluriel(jour, "absence ou retard", "absences ou retards")
        )
    };

    let mut choisies: Vec<Suite> = suites.into_iter().filter(|s| dans(s, groupe)).collect();
    if groupe == GroupeAbsence::AVenir {
        choisies.sort_by(|a, b| a.du.cmp(&b.du).then_with(|| a.nom.cmp(&b.nom)));
    } else {
        choisies.sort_by(|a, b| b.du.cmp(&a.du).then_with(|| a.nom.cmp(&b.nom)));
    }
    let n = choisies.len();
    e.pages = n.div_ceil(PAR_PAGE).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    let debut = (e.page - 1) * PAR_PAGE;
    let page: Vec<Suite> = choisies.into_iter().skip(debut).take(PAR_PAGE).collect();

    // Les cours de chaque absence de la page, aujourd'hui et après.
    let mut cours: BTreeMap<Uuid, CoursDeLAbsence> = BTreeMap::new();
    if direction {
        let ids: Vec<Uuid> = page
            .iter()
            .filter(|s| s.au >= le)
            .flat_map(|s| s.absences.iter().map(|a| a.0.0))
            .collect();
        if !ids.is_empty() {
            let mut cx = pool.acquire().await?;
            for c in cours_des_absences(&mut cx, annee.0, &ids, le).await? {
                cours.insert(c.absence, c);
            }
        }
    }
    for s in page {
        let siens: Vec<&CoursDeLAbsence> = s
            .absences
            .iter()
            .filter_map(|a| cours.get(&a.0.0))
            .collect();
        let decider: i64 = siens.iter().map(|c| c.a_decider).sum();
        let regles: i64 = siens.iter().map(|c| c.regles).sum();
        let (etat, ton) = etat_en_clair(s.statut);
        e.lignes.push(LigneAbsence {
            quoi: s
                .minutes
                .map(|m| format!("Retard de {}", pluriel(m as usize, "minute", "minutes"))),
            du: s.du,
            au: s.au,
            quand: s.quand(),
            etat,
            ton,
            cours: match (decider, regles) {
                (0, 0) => (direction && s.genre == TypeAbsenceEnseignant::Absence && s.au >= le)
                    .then(|| "Aucun cours prévu à ces heures".into()),
                (0, r) => Some(pluriel(r as usize, "cours réglé", "cours réglés")),
                (x, 0) => Some(pluriel(x as usize, "cours à régler", "cours à régler")),
                (x, r) => Some(format!(
                    "{} · {}",
                    pluriel(x as usize, "cours à régler", "cours à régler"),
                    pluriel(r as usize, "réglé", "réglés")
                )),
            },
            a_regler_le: siens
                .iter()
                .filter(|c| c.a_decider > 0)
                .map(|c| c.date)
                .min(),
            peut_justifier: direction && s.statut != StatutAbsence::Justifiee,
            peut_refuser: direction
                && matches!(
                    s.statut,
                    StatutAbsence::EnAttente | StatutAbsence::Justifiee
                ),
            motif: s.motif.as_ref().and_then(|m| libelles.get(m).cloned()),
            motif_code: s.motif,
            commentaire: s.commentaire,
            absences: s.absences,
            nom: s.nom,
        });
    }
    if n == 0 {
        e.vide = Some(match groupe {
            _ if e.filtre => "Aucune absence ne correspond à cette recherche.",
            _ if !direction => "Aucune absence notée cette année.",
            GroupeAbsence::AujourdHui => "Aucun enseignant absent aujourd'hui.",
            GroupeAbsence::AExaminer => "Aucun motif à examiner.",
            GroupeAbsence::AVenir => "Aucune absence annoncée.",
            GroupeAbsence::Toutes => "Aucune absence notée cette année.",
        });
    } else {
        e.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + e.lignes.len(),
            pluriel(n, "ligne", "lignes")
        );
    }
    Ok(e)
}

/// Note l'absence ou le retard, puis relit l'écran et dit les cours à régler.
pub async fn signaler(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeAbsences,
    d: &Signaler,
    le: Date,
) -> Result<EcranAbsences, Erreur> {
    let demis = match d.moment {
        MomentAbsence::Journee => vec![DemiJourneeFermee::Matin, DemiJourneeFermee::ApresMidi],
        MomentAbsence::Matin => vec![DemiJourneeFermee::Matin],
        MomentAbsence::ApresMidi => vec![DemiJourneeFermee::ApresMidi],
    };
    let (ids, deja) = if d.genre == TypeAbsenceEnseignant::Retard {
        let [demi_journee] = demis[..] else {
            return Err(Erreur::validation(
                "MOMENT_REQUIS",
                "Un retard est le matin ou l'après-midi.",
            ));
        };
        let id = signaler_absence_enseignant(
            pool,
            ctx,
            d.enseignant,
            &DemandeAbsenceEnseignant {
                date: d.du,
                demi_journee,
                genre: d.genre,
                minutes_retard: d.minutes,
                motif: d.motif.clone(),
                commentaire: d.commentaire.clone(),
            },
        )
        .await?;
        (vec![id], false)
    } else {
        let fait = signaler_periode_enseignant(
            pool,
            ctx,
            d.enseignant,
            &DemandePeriodeAbsence {
                du: d.du,
                au: d.au.unwrap_or(d.du),
                demi_journees: demis,
                motif: d.motif.clone(),
                commentaire: d.commentaire.clone(),
            },
        )
        .await?;
        let deja = fait.nouvelles == 0;
        (fait.ids, deja)
    };
    // Montrer ce qui vient d'être noté, quel que soit le groupe ouvert.
    let vue = DemandeAbsences {
        groupe: Some(if d.du > le {
            GroupeAbsence::AVenir
        } else if d.au.unwrap_or(d.du) >= le {
            GroupeAbsence::AujourdHui
        } else {
            GroupeAbsence::Toutes
        }),
        ..vue.clone()
    };
    let mut e = ecran_absences(pool, ctx, &vue, le).await?;
    e.fait = Some(
        if deja {
            "C'était déjà noté : la fiche est mise à jour."
        } else if d.genre == TypeAbsenceEnseignant::Retard {
            "Retard noté."
        } else {
            "Absence notée."
        }
        .into(),
    );
    let mut cx = pool.acquire().await?;
    if let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? {
        let ids: Vec<Uuid> = ids.iter().map(|i| i.0).collect();
        let a_regler: Vec<CoursDeLAbsence> = cours_des_absences(&mut cx, annee.0, &ids, le)
            .await?
            .into_iter()
            .filter(|c| c.a_decider > 0)
            .collect();
        let n: i64 = a_regler.iter().map(|c| c.a_decider).sum();
        if n > 0 {
            e.a_savoir = Some(if n == 1 {
                "Un cours est sans enseignant : l'annuler, le déplacer ou le faire remplacer."
                    .into()
            } else {
                format!(
                    "{} cours sont sans enseignant : les annuler, les déplacer ou les faire remplacer.",
                    nombre(n)
                )
            });
            e.a_savoir_le = a_regler.iter().map(|c| c.date).min();
        }
    }
    Ok(e)
}

/// Accepte ou refuse le motif, pour toute l'absence, puis relit l'écran.
pub async fn trancher(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeAbsences,
    d: &Trancher,
    le: Date,
) -> Result<EcranAbsences, Erreur> {
    let statut = if d.accepte {
        StatutAbsence::Justifiee
    } else {
        StatutAbsence::Refusee
    };
    trancher_absences_enseignant(
        pool,
        ctx,
        &d.absences,
        statut,
        d.motif.as_deref(),
        d.commentaire.clone(),
    )
    .await?;
    let mut e = ecran_absences(pool, ctx, vue, le).await?;
    e.fait = Some(
        if d.accepte {
            "Absence justifiée."
        } else {
            "Motif refusé."
        }
        .into(),
    );
    Ok(e)
}

/// Retire une absence notée par erreur, ou seulement sa fin (`des` : l'enseignant est revenu ce
/// jour-là), puis relit l'écran ; dit les cours restés changés.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeAbsences,
    absences: &[AbsenceVersion],
    des: Option<Date>,
    le: Date,
) -> Result<EcranAbsences, Erreur> {
    let mut cx = pool.acquire().await?;
    let toutes: Vec<Uuid> = absences.iter().map(|a| a.0.0).collect();
    let avant: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM absence_enseignant WHERE id = ANY($1) AND ecole_id = $2 AND date < $3",
        &toutes,
        ctx.ecole_id.0,
        des
    )
    .fetch_all(&mut *cx)
    .await?;
    let absences: Vec<AbsenceVersion> = absences
        .iter()
        .copied()
        .filter(|a| !avant.contains(&a.0.0))
        .collect();
    if absences.is_empty() {
        return Err(Erreur::validation(
            "RIEN_A_RETIRER",
            "Cette absence est déjà finie à cette date.",
        ));
    }
    let ids: Vec<Uuid> = absences.iter().map(|a| a.0.0).collect();
    let restent: Vec<CoursDeLAbsence> = match annee_de_travail(&mut cx, ctx.ecole_id).await? {
        Some((annee, _, _)) => cours_des_absences(&mut cx, annee.0, &ids, le)
            .await?
            .into_iter()
            .filter(|c| c.regles > 0)
            .collect(),
        None => Vec::new(),
    };
    drop(cx);
    retirer_absences_enseignant(pool, ctx, &absences).await?;
    let mut e = ecran_absences(pool, ctx, vue, le).await?;
    e.fait = Some(if avant.is_empty() {
        "Absence retirée.".into()
    } else {
        "Absence raccourcie.".into()
    });
    let n: i64 = restent.iter().map(|c| c.regles).sum();
    if n > 0 {
        e.a_savoir = Some(format!(
            "{} : si l'enseignant fait cours, retirer ce qui a été décidé.",
            if n == 1 {
                "Un cours reste annulé, déplacé ou remplacé".to_owned()
            } else {
                format!("{} cours restent annulés, déplacés ou remplacés", nombre(n))
            }
        ));
        e.a_savoir_le = restent.iter().map(|c| c.date).min();
    }
    Ok(e)
}
