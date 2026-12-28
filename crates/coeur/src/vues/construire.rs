//! « Construire l'emploi du temps » (B21, D-079, D-080) : les horaires, communs ou partagés par
//! des niveaux et des classes (D98 à D100) ; qui enseigne dans chaque classe, maître et
//! spécialistes (D15) ; puis une version de la semaine type, générée (D-051) et retouchée à la main
//! (D-049 points 2 à 4) ; enfin la montrer aux enseignants, lire leurs avis et la publier
//! (`vues::publication`, D-081).

use std::collections::{BTreeMap, HashMap};

use domaine::enums::{StatutVersionEdt, TypeCreneau};
use domaine::id::{
    AnneeScolaireId, AttributionId, AvisEnseignantId, ClasseId, CreneauId, EnseignantId,
    GrilleHoraireId, ProgrammeId, SalleId, SeanceId, VersionEmploiDuTempsId,
};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use super::edt::majuscule;
use super::publication::{VuePublication, vue_publication};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::annee::classes::{
    DemandeConfier, attribuer, confier_classe, organiser_par_matiere, semaine_depassee,
};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::enseignants::traiter_avis;
use crate::emploi_du_temps::generation::{generer_version, h};
use crate::emploi_du_temps::lecture::cibles_de;
use crate::emploi_du_temps::seances::{
    Analyse, Place, Placement, analyser, deplacer_seance, placer_seance, retirer_seance,
    verrouiller_seance,
};
use crate::emploi_du_temps::{
    CibleGrille, DemandeCreneau, DemandeGrille, DemandeVersion, GERER, SuiteHoraires,
    ajouter_creneaux, changer_cibles, consulter_enseignants, creer_grille, creer_version, heure,
    modifier_version, nom_du_jour, precedente, publier_version, reconduire_grilles,
    retirer_creneaux, retirer_grille, retirer_version,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Etape {
    Horaires,
    Enseignants,
    Semaine,
    Publication,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeConstruire {
    pub etape: Option<Etape>,
    pub grille: Option<GrilleHoraireId>,
    pub version: Option<VersionEmploiDuTempsId>,
    pub classe: Option<ClasseId>,
}

/// Une étape, qui sert aussi d'onglet.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EtapeVue {
    pub etape: Etape,
    pub titre: &'static str,
    pub detail: String,
    pub faite: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Jour {
    pub jour: i16,
    /// « Lundi ».
    pub nom: String,
    /// « Lun ».
    pub court: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixGrille {
    pub grille: GrilleHoraireId,
    /// « Toute l'école », « Petites classes ».
    pub libelle: String,
    pub toute_l_ecole: bool,
    /// Qui le suit : « 1ère Année, 2ème Année », « toutes les autres classes ».
    pub pour: String,
    pub cibles: Vec<CibleGrille>,
}

/// Un cycle, un niveau ou une classe, et l'horaire qu'il suit en propre.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixCible {
    pub cible: CibleGrille,
    pub libelle: String,
    pub suit: Option<GrilleHoraireId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeCibles {
    /// « Cycles », « Niveaux », « Classes ».
    pub titre: &'static str,
    pub choix: Vec<ChoixCible>,
}

/// La journée des horaires montrés, pour en décrire une autre qui n'en diffère que par une
/// récréation ou une heure de début.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JourneeModele {
    pub jours: Vec<i16>,
    pub debut: Time,
    pub duree: i32,
    pub nombre: i32,
    pub pauses: Vec<Pause>,
}

/// Une pause de la journée type : après le combientième cours, et combien de minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pause {
    pub apres: i32,
    pub duree: i32,
}

/// Une heure de la journée, avec les jours où elle existe.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneHoraire {
    pub debut: Time,
    pub fin: Time,
    pub heures: String,
    pub libelle: String,
    pub pause: bool,
    /// Un par jour de cours ; vide : pas ce jour-là.
    pub jours: Vec<Option<CreneauId>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VueHoraires {
    pub grilles: Vec<ChoixGrille>,
    pub grille: Option<GrilleHoraireId>,
    pub lignes: Vec<LigneHoraire>,
    /// L'école n'a pas encore d'horaire commun.
    pub sans_commun: bool,
    pub cibles: Vec<GroupeCibles>,
    pub modele: Option<JourneeModele>,
    /// « Sans horaires : CM2 A, CM2 B ».
    pub manque: Option<String>,
    /// L'année précédente a des horaires, et cette année aucun.
    pub peut_reprendre: bool,
    pub vide: Option<String>,
}

/// Une matière de la classe et qui l'enseigne.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereEnseignee {
    pub matiere: ProgrammeId,
    pub libelle: String,
    /// « 4 h par semaine ».
    pub heures: String,
    pub enseignant: Option<EnseignantId>,
    /// « Maître », « Spécialiste », « Sans enseignant » ; vide : rien à dire.
    pub role: &'static str,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EnseignantAuChoix {
    pub enseignant: EnseignantId,
    /// « Sylla Fanta · maître de CM2 A », « Camara Aly · CM2 A, CM2 B ».
    pub libelle: String,
    /// À lire avant de lui confier cette classe : il est déjà pris ailleurs.
    pub prevenir: Option<String>,
}

/// Qui enseigne dans chaque classe : un maître et des spécialistes, ou un enseignant par
/// matière (D-080).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct VueEnseignants {
    /// Il faut pouvoir gérer les classes.
    pub modifiable: bool,
    pub classes: Vec<ChoixClasse>,
    pub classe: Option<ClasseId>,
    /// À renvoyer avec « confier » (changée entre-temps : refusé).
    pub numero: i64,
    pub maitre: Option<EnseignantId>,
    /// « Maître : Sylla Fanta », « Un enseignant par matière ».
    pub organisation: String,
    /// Ce que « confier la classe » va faire.
    pub avant_confier: String,
    pub matieres: Vec<MatiereEnseignee>,
    pub enseignants: Vec<EnseignantAuChoix>,
    /// « 3 matières sans enseignant » ; toutes classes.
    pub manque: Option<String>,
    pub vide: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixVersion {
    pub version: VersionEmploiDuTempsId,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixClasse {
    pub classe: ClasseId,
    /// « CM2 A · 2 h sur 8 h ».
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Duree {
    pub creneau_fin: CreneauId,
    /// « 1 h (jusqu'à 09:00) ».
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SeancePlacee {
    pub seance: SeanceId,
    pub matiere: String,
    pub enseignant: String,
    pub salle: Option<String>,
    /// La salle choisie pour cette séance ; vide : celle de la classe.
    pub salle_choisie: Option<SalleId>,
    /// « Lundi 08:00 – 09:00 ».
    pub quand: String,
    pub fixee: bool,
    /// La suite d'une séance commencée plus haut.
    pub suite: bool,
    pub conflits: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CaseSemaine {
    /// Le créneau de cours, s'il existe ce jour-là.
    pub creneau: Option<CreneauId>,
    /// « Lundi 08:00 – 09:00 ».
    pub quand: String,
    /// Créneau de cours sans séance.
    pub libre: bool,
    /// Les durées possibles à partir d'ici, sans passer sur une pause ni une autre séance.
    pub durees: Vec<Duree>,
    pub seances: Vec<SeancePlacee>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RangeeSemaine {
    pub heures: String,
    /// « Récréation » : la rangée entière est une pause.
    pub pause: Option<String>,
    pub cases: Vec<CaseSemaine>,
}

/// Une matière de la classe, avec ce qui reste à placer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereAPlacer {
    pub attribution: AttributionId,
    pub matiere: String,
    pub enseignant: String,
    /// Dans une classe confiée à un maître : un autre enseignant, à placer d'abord.
    pub specialiste: bool,
    /// « 2 h sur 4 h ».
    pub avancement: String,
    /// « reste 2 h », « complet », « 1 h de trop ».
    pub reste: String,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SalleChoix {
    pub salle: SalleId,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VueSemaine {
    pub versions: Vec<ChoixVersion>,
    pub version: Option<VersionEmploiDuTempsId>,
    /// À renvoyer avec « générer » et « supprimer » (changée entre-temps : refusé).
    pub numero: i64,
    pub statut: String,
    pub ton: &'static str,
    pub modifiable: bool,
    /// Pourquoi elle ne se modifie pas.
    pub figee: Option<String>,
    /// Ce que la génération va faire, à confirmer.
    pub avant_generer: String,
    pub classes: Vec<ChoixClasse>,
    pub classe: Option<ClasseId>,
    /// Les horaires que suit la classe, s'ils ne sont pas ceux de l'école.
    pub horaire: Option<String>,
    pub rangees: Vec<RangeeSemaine>,
    pub matieres: Vec<MatiereAPlacer>,
    pub salles: Vec<SalleChoix>,
    /// Tous les conflits de la version, toutes classes.
    pub conflits: Vec<String>,
    /// « 2 conflits à régler avant de publier », « Aucun conflit ».
    pub etat_conflits: String,
    /// Toutes les classes ont leurs heures, sans conflit.
    pub complete: bool,
    /// Remarques sans blocage sur la classe (type de salle, places).
    pub remarques: Vec<String>,
    /// La version en vigueur, dont on peut partir.
    pub depart: Option<ChoixVersion>,
    pub nom_propose: String,
    pub date_proposee: Date,
    pub vide: Option<String>,
    /// Pour l'étape « Publication », sans refaire l'analyse.
    #[serde(skip)]
    pub(super) analyse: Analyse,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranConstruire {
    pub titre: String,
    pub resume: String,
    pub etapes: Vec<EtapeVue>,
    pub etape: Etape,
    pub jours: Vec<Jour>,
    pub horaires: VueHoraires,
    pub enseignants: VueEnseignants,
    pub semaine: VueSemaine,
    /// Vide tant qu'il n'y a pas de semaine type.
    pub publication: Option<VuePublication>,
    pub fait: Option<String>,
    /// Ce qui reste à régler après l'action.
    pub a_regler: Vec<String>,
    pub bloque: Option<String>,
}

/// Une journée régulière : tous ses créneaux d'un coup **[AMÉLIORATION]**.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JourneeType {
    pub jours: Vec<i16>,
    pub debut: Time,
    /// La durée d'un cours, en minutes.
    pub duree: i32,
    /// Le nombre de cours dans la journée.
    pub nombre: i32,
    /// Récréations et pause de midi ; vide : aucune.
    #[serde(default)]
    pub pauses: Vec<Pause>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionConstruire {
    CreerHoraires {
        /// Qui les suit ; vide : toute l'école.
        #[serde(default)]
        cibles: Vec<CibleGrille>,
        /// Vide : le nom de ceux qui les suivent.
        #[serde(default)]
        libelle: String,
        journee: JourneeType,
    },
    /// La liste entière de ceux qui suivent ces horaires.
    ChangerCibles {
        grille: GrilleHoraireId,
        cibles: Vec<CibleGrille>,
    },
    RetirerHoraires {
        grille: GrilleHoraireId,
    },
    ReprendreHoraires,
    AjouterHeure {
        grille: GrilleHoraireId,
        heure: DemandeCreneau,
    },
    RetirerHeures {
        creneaux: Vec<CreneauId>,
    },
    /// Confier la classe à un maître : tout, sauf les matières déjà données à d'autres.
    Confier {
        classe: ClasseId,
        numero: i64,
        maitre: EnseignantId,
        #[serde(default)]
        malgre_autre_classe: bool,
    },
    ParMatiere {
        classe: ClasseId,
        numero: i64,
    },
    Attribuer {
        classe: ClasseId,
        matiere: ProgrammeId,
        enseignant: EnseignantId,
    },
    CreerVersion {
        libelle: String,
        date_debut: Date,
        #[serde(default)]
        depart: Option<VersionEmploiDuTempsId>,
        #[serde(default)]
        motif: Option<String>,
    },
    /// Le nom et le premier jour d'une semaine en préparation.
    ModifierVersion {
        version: VersionEmploiDuTempsId,
        numero: i64,
        libelle: String,
        date_debut: Date,
    },
    /// La montrer aux enseignants, ou la reprendre en brouillon.
    Consulter {
        version: VersionEmploiDuTempsId,
        numero: i64,
        montrer: bool,
    },
    TraiterAvis {
        avis: AvisEnseignantId,
        retenu: bool,
        #[serde(default)]
        reponse: Option<String>,
    },
    Publier {
        version: VersionEmploiDuTempsId,
        numero: i64,
    },
    SupprimerVersion {
        version: VersionEmploiDuTempsId,
        numero: i64,
    },
    Generer {
        version: VersionEmploiDuTempsId,
        numero: i64,
    },
    Placer {
        version: VersionEmploiDuTempsId,
        attribution: AttributionId,
        creneau: CreneauId,
        creneau_fin: CreneauId,
        #[serde(default)]
        salle: Option<SalleId>,
    },
    /// Vers un autre créneau, avec la même durée et la même salle.
    Deplacer {
        seance: SeanceId,
        creneau: CreneauId,
    },
    ChangerSalle {
        seance: SeanceId,
        salle: Option<SalleId>,
    },
    Fixer {
        seance: SeanceId,
        fixee: bool,
    },
    RetirerSeance {
        seance: SeanceId,
    },
}

fn minutes(t: Time) -> i32 {
    i32::from(t.hour()) * 60 + i32::from(t.minute())
}

pub(super) fn pluriel(n: usize, un: &str, plusieurs: &str) -> String {
    format!(
        "{} {}",
        nombre(n as i64),
        if n > 1 { plusieurs } else { un }
    )
}

fn plage(debut: Time, fin: Time) -> String {
    format!("{} – {}", heure(debut), heure(fin))
}

fn quand(jour: i16, debut: Time, fin: Time) -> String {
    format!("{} {}", majuscule(nom_du_jour(jour)), plage(debut, fin))
}

/// Les créneaux d'une journée régulière.
pub fn creneaux_de_la_journee(j: &JourneeType) -> Result<Vec<DemandeCreneau>, Erreur> {
    let refus = |m: &'static str| Err(Erreur::validation("JOURNEE_INCOHERENTE", m));
    if !(5..=240).contains(&j.duree) {
        return refus("Un cours dure de 5 minutes à 4 heures.");
    }
    if !(1..=20).contains(&j.nombre) {
        return refus("Une journée compte de 1 à 20 cours.");
    }
    // Une pause avant le premier cours ou après le dernier ne sert à rien : ignorée.
    let mut pauses: BTreeMap<i32, i32> = BTreeMap::new();
    for p in j.pauses.iter().filter(|p| (1..j.nombre).contains(&p.apres)) {
        if !(5..=240).contains(&p.duree) {
            return refus("Une pause dure de 5 minutes à 4 heures.");
        }
        if pauses.insert(p.apres, p.duree).is_some() {
            return refus("Deux pauses au même moment : n'en garder qu'une, plus longue.");
        }
    }
    let mut t = minutes(j.debut);
    let mut v = Vec::new();
    let mut ajouter = |t: &mut i32, duree: i32, type_creneau| -> Result<(), Erreur> {
        let fin = *t + duree;
        let (Some(a), Some(b)) = (a_l_heure(*t), a_l_heure(fin)) else {
            return Err(Erreur::validation(
                "JOURNEE_INCOHERENTE",
                "La journée finit après minuit : moins de cours, ou des cours plus courts.",
            ));
        };
        v.push(DemandeCreneau {
            jours: j.jours.clone(),
            heure_debut: a,
            heure_fin: b,
            type_creneau,
            libelle: (type_creneau == TypeCreneau::Pause && midi(*t, duree))
                .then(|| "Pause de midi".to_owned()),
        });
        *t = fin;
        Ok(())
    };
    for i in 1..=j.nombre {
        ajouter(&mut t, j.duree, TypeCreneau::Cours)?;
        if let Some(&duree) = pauses.get(&i) {
            ajouter(&mut t, duree, TypeCreneau::Pause)?;
        }
    }
    Ok(v)
}

/// Une longue pause au milieu du jour n'est pas une récréation **[HYPOTHÈSE]**.
fn midi(debut: i32, duree: i32) -> bool {
    duree >= 45 && (11 * 60..=14 * 60).contains(&debut)
}

fn a_l_heure(m: i32) -> Option<Time> {
    let (h, m) = (u8::try_from(m / 60).ok()?, u8::try_from(m % 60).ok()?);
    Time::from_hms(h, m, 0).ok()
}

struct Creneau {
    id: Uuid,
    jour: i16,
    debut: Time,
    fin: Time,
    pause: bool,
    libelle: Option<String>,
}

async fn creneaux(cx: &mut PgConnection, grille: Uuid) -> Result<Vec<Creneau>, Erreur> {
    Ok(sqlx::query!(
        "SELECT id, jour, heure_debut, heure_fin, type AS genre, libelle FROM creneau
          WHERE grille_id = $1 AND deleted_at IS NULL ORDER BY heure_debut, heure_fin, jour",
        grille
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| Creneau {
        id: c.id,
        jour: c.jour,
        debut: c.heure_debut,
        fin: c.heure_fin,
        pause: c.genre == TypeCreneau::Pause.as_str(),
        libelle: c.libelle,
    })
    .collect())
}

/// L'écran, à l'étape demandée (les horaires d'abord, tant qu'il n'y en a pas).
pub async fn ecran_construire(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeConstruire,
    le: Date,
) -> Result<EcranConstruire, Erreur> {
    let mut cx = pool.acquire().await?;
    let d_acces = droits::de(&mut cx, ctx).await?;
    d_acces.exiger(GERER)?;
    let mut e = EcranConstruire {
        titre: "Construire l'emploi du temps".into(),
        resume: String::new(),
        etapes: Vec::new(),
        etape: Etape::Horaires,
        jours: Vec::new(),
        horaires: VueHoraires {
            grilles: Vec::new(),
            grille: None,
            lignes: Vec::new(),
            sans_commun: true,
            cibles: Vec::new(),
            modele: None,
            manque: None,
            peut_reprendre: false,
            vide: None,
        },
        enseignants: VueEnseignants {
            modifiable: d_acces.exiger("classe.gerer").is_ok(),
            ..Default::default()
        },
        semaine: VueSemaine {
            versions: Vec::new(),
            version: None,
            numero: 0,
            statut: String::new(),
            ton: "neutre",
            modifiable: false,
            figee: None,
            avant_generer: String::new(),
            classes: Vec::new(),
            classe: None,
            horaire: None,
            rangees: Vec::new(),
            matieres: Vec::new(),
            salles: Vec::new(),
            conflits: Vec::new(),
            etat_conflits: String::new(),
            complete: false,
            remarques: Vec::new(),
            depart: None,
            nom_propose: String::new(),
            date_proposee: le,
            vide: None,
            analyse: Analyse::default(),
        },
        publication: None,
        fait: None,
        a_regler: Vec::new(),
        bloque: None,
    };
    let Some((annee, annee_libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(e);
    };
    let a = sqlx::query!(
        "SELECT date_debut, date_fin, jours_de_repos FROM annee_scolaire WHERE id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    e.jours = (1..=7)
        .filter(|j| !a.jours_de_repos.contains(j))
        .map(|jour| {
            let nom = majuscule(nom_du_jour(jour));
            Jour {
                jour,
                court: nom.chars().take(3).collect(),
                nom,
            }
        })
        .collect();
    let jours: Vec<i16> = e.jours.iter().map(|j| j.jour).collect();
    e.horaires = vue_horaires(&mut cx, ctx, annee, d.grille, &jours).await?;
    vue_enseignants(&mut cx, ctx, annee, d.classe, &mut e.enseignants).await?;
    // Lundi prochain, dans l'année ; après le début de la semaine publiée, s'il est à venir.
    let depuis = precedente(&mut cx, annee.0)
        .await?
        .map_or(le, |p| le.max(p.date_debut));
    let dans = 7 - i64::from(depuis.weekday().number_days_from_monday());
    let date = (depuis + Duration::days(dans)).clamp(a.date_debut, a.date_fin);
    e.semaine = vue_semaine(&mut cx, ctx, annee, d, &jours, le, date).await?;
    if let Some(v) = e.semaine.version {
        let manque = e.enseignants.manque.clone();
        e.publication =
            Some(vue_publication(&mut cx, annee, v, &e.semaine.analyse, manque, le).await?);
    }

    let sans_horaires = e.horaires.grilles.is_empty();
    e.etape = d.etape.unwrap_or(if sans_horaires {
        Etape::Horaires
    } else {
        Etape::Semaine
    });
    let choisie = e
        .semaine
        .versions
        .iter()
        .find(|v| Some(v.version) == e.semaine.version)
        .map(|v| {
            v.libelle
                .split(" · dès le ")
                .next()
                .unwrap_or_default()
                .to_owned()
        });
    e.resume = match (&choisie, sans_horaires) {
        (_, true) => format!("Année {annee_libelle} · fixer d'abord les horaires"),
        (None, _) => format!("Année {annee_libelle} · aucune semaine type encore"),
        (Some(_), _) => format!("Année {annee_libelle} · {}", e.semaine.etat_conflits),
    };
    e.etapes = vec![
        EtapeVue {
            etape: Etape::Horaires,
            titre: "Horaires",
            detail: if sans_horaires {
                "Les heures de cours et les pauses".into()
            } else {
                e.horaires
                    .grilles
                    .iter()
                    .map(|g| g.libelle.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            faite: !sans_horaires && e.horaires.manque.is_none(),
            active: e.etape == Etape::Horaires,
        },
        EtapeVue {
            etape: Etape::Enseignants,
            titre: "Enseignants",
            detail: match (&e.enseignants.manque, e.enseignants.classes.is_empty()) {
                (_, true) => "Qui enseigne dans chaque classe".into(),
                (Some(m), _) => m.clone(),
                (None, _) => "Chaque matière a son enseignant".into(),
            },
            faite: !e.enseignants.classes.is_empty() && e.enseignants.manque.is_none(),
            active: e.etape == Etape::Enseignants,
        },
        EtapeVue {
            etape: Etape::Semaine,
            titre: "Semaine type",
            detail: choisie.unwrap_or_else(|| "Placer les cours de chaque classe".into()),
            faite: e.semaine.complete,
            active: e.etape == Etape::Semaine,
        },
        EtapeVue {
            etape: Etape::Publication,
            titre: "Publication",
            detail: e
                .publication
                .as_ref()
                .map(|p| p.resume.clone())
                .unwrap_or_else(|| "Montrer, écouter, publier".into()),
            faite: e.publication.as_ref().is_some_and(|p| !p.modifiable),
            active: e.etape == Etape::Publication,
        },
    ];
    Ok(e)
}

async fn vue_horaires(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    demandee: Option<GrilleHoraireId>,
    jours: &[i16],
) -> Result<VueHoraires, Erreur> {
    let lues = sqlx::query!(
        "SELECT id, toute_l_ecole, libelle FROM grille_horaire
          WHERE annee_scolaire_id = $1 AND ecole_id = $2 AND deleted_at IS NULL
          ORDER BY toute_l_ecole DESC, created_at, id",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let seule = lues.len() == 1;
    let mut grilles = Vec::with_capacity(lues.len());
    for g in lues {
        let siennes = cibles_de(cx, g.id).await?;
        let noms: Vec<&str> = siennes.iter().map(|(_, n)| n.as_str()).collect();
        grilles.push(ChoixGrille {
            grille: GrilleHoraireId(g.id),
            pour: match (g.toute_l_ecole, seule, noms.is_empty()) {
                (true, true, _) => "toutes les classes".into(),
                (true, false, _) => "toutes les autres classes".into(),
                (false, _, true) => "personne ne les suit".into(),
                (false, _, false) => noms.join(", "),
            },
            libelle: if g.toute_l_ecole {
                "Toute l'école".into()
            } else {
                g.libelle
            },
            toute_l_ecole: g.toute_l_ecole,
            cibles: siennes.into_iter().map(|(c, _)| c).collect(),
        });
    }
    let suit = |c: &CibleGrille| {
        grilles
            .iter()
            .find(|g| g.cibles.contains(c))
            .map(|g| g.grille)
    };
    let choix = |cible: CibleGrille, libelle: String| ChoixCible {
        suit: suit(&cible),
        cible,
        libelle,
    };
    let cycles = sqlx::query!(
        "SELECT c.code, c.libelle FROM ecole_cycle ec JOIN cycle c ON c.id = ec.cycle_id
          WHERE ec.ecole_id = $1 AND ec.deleted_at IS NULL ORDER BY c.ordre",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let classes = sqlx::query!(
        r#"SELECT c.id, c.nom, n.code AS niveau, n.libelle AS niveau_nom,
                  edt_grille_de(c.id) IS NULL AS "sans!"
             FROM classe c JOIN cycle cy ON cy.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut niveaux: Vec<(String, String)> = classes
        .iter()
        .map(|c| (c.niveau.clone(), c.niveau_nom.clone()))
        .collect();
    niveaux.dedup();
    let cibles = [
        GroupeCibles {
            titre: "Cycles",
            choix: cycles
                .into_iter()
                .map(|c| choix(CibleGrille::Cycle { code: c.code }, c.libelle))
                .collect(),
        },
        GroupeCibles {
            titre: "Niveaux",
            choix: niveaux
                .into_iter()
                .map(|(code, nom)| choix(CibleGrille::Niveau { code }, nom))
                .collect(),
        },
        GroupeCibles {
            titre: "Classes",
            choix: classes
                .iter()
                .map(|c| {
                    choix(
                        CibleGrille::Classe {
                            classe: ClasseId(c.id),
                        },
                        c.nom.clone(),
                    )
                })
                .collect(),
        },
    ]
    .into_iter()
    .filter(|g| !g.choix.is_empty())
    .collect();
    let sans: Vec<&str> = classes
        .iter()
        .filter(|c| c.sans)
        .map(|c| c.nom.as_str())
        .collect();
    let grille = demandee
        .filter(|g| grilles.iter().any(|x| x.grille == *g))
        .or(grilles.first().map(|g| g.grille));
    let mut lignes: BTreeMap<(Time, Time, bool, String), Vec<Option<CreneauId>>> = BTreeMap::new();
    let mut modele = None;
    if let Some(g) = grille {
        let lus = creneaux(cx, g.0).await?;
        modele = journee_modele(&lus);
        for c in lus {
            let libelle = c
                .libelle
                .unwrap_or_else(|| if c.pause { "Récréation" } else { "Cours" }.into());
            let ligne = lignes
                .entry((c.debut, c.fin, c.pause, libelle))
                .or_insert_with(|| vec![None; jours.len()]);
            if let Some(i) = jours.iter().position(|j| *j == c.jour) {
                ligne[i] = Some(CreneauId(c.id));
            }
        }
    }
    let peut_reprendre = grilles.is_empty()
        && sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM grille_horaire g
                               WHERE g.deleted_at IS NULL AND g.annee_scolaire_id = (
                                   SELECT y.id FROM annee_scolaire y WHERE y.ecole_id = $1
                                      AND y.deleted_at IS NULL
                                      AND y.date_fin < (SELECT date_debut FROM annee_scolaire WHERE id = $2)
                                    ORDER BY y.date_fin DESC LIMIT 1)) AS "oui!""#,
            ctx.ecole_id.0,
            annee.0
        )
        .fetch_one(&mut *cx)
        .await?;
    Ok(VueHoraires {
        vide: if grille.is_none() {
            Some("Pas encore d'horaires : décrire une journée, les autres jours suivent.".into())
        } else if lignes.is_empty() {
            Some("Aucune heure dans ces horaires : en ajouter une.".into())
        } else {
            None
        },
        manque: (!grilles.is_empty() && !sans.is_empty())
            .then(|| format!("Sans horaires : {}", enumerer(&sans))),
        lignes: lignes
            .into_iter()
            .map(|((debut, fin, pause, libelle), jours)| LigneHoraire {
                debut,
                fin,
                heures: plage(debut, fin),
                libelle,
                pause,
                jours,
            })
            .collect(),
        sans_commun: !grilles.iter().any(|g| g.toute_l_ecole),
        cibles,
        modele,
        grilles,
        grille,
        peut_reprendre,
    })
}

/// « CM2 A, CM2 B, CM1 A et 4 autres ».
pub(super) fn enumerer(noms: &[&str]) -> String {
    if noms.len() <= 4 {
        return noms.join(", ");
    }
    format!("{} et {} autres", noms[..3].join(", "), noms.len() - 3)
}

/// La journée la plus tôt dans la semaine, résumée : sa première heure, la durée du premier
/// cours, le nombre de cours et ses pauses.
fn journee_modele(creneaux: &[Creneau]) -> Option<JourneeModele> {
    let jour = creneaux.iter().filter(|c| !c.pause).map(|c| c.jour).min()?;
    // Déjà rangés par heure.
    let du_jour: Vec<&Creneau> = creneaux.iter().filter(|c| c.jour == jour).collect();
    let cours: Vec<&&Creneau> = du_jour.iter().filter(|c| !c.pause).collect();
    let premier = cours.first()?;
    // Après le combientième cours ; deux pauses à la suite n'en font qu'une.
    let mut pauses: BTreeMap<i32, i32> = BTreeMap::new();
    for p in du_jour.iter().filter(|c| c.pause) {
        let apres = cours.iter().filter(|c| c.fin <= p.debut).count() as i32;
        if (1..cours.len() as i32).contains(&apres) {
            *pauses.entry(apres).or_default() += minutes(p.fin) - minutes(p.debut);
        }
    }
    let mut jours: Vec<i16> = creneaux
        .iter()
        .filter(|c| !c.pause && c.debut == premier.debut)
        .map(|c| c.jour)
        .collect();
    jours.sort_unstable();
    Some(JourneeModele {
        jours,
        debut: premier.debut,
        duree: minutes(premier.fin) - minutes(premier.debut),
        nombre: cours.len() as i32,
        pauses: pauses
            .into_iter()
            .map(|(apres, duree)| Pause { apres, duree })
            .collect(),
    })
}

async fn vue_enseignants(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    demandee: Option<ClasseId>,
    v: &mut VueEnseignants,
) -> Result<(), Erreur> {
    let classes = sqlx::query!(
        r#"SELECT c.id, c.nom, c.version, c.titulaire_id, c.maitre_unique,
                  t.nom || ' ' || t.prenom AS "titulaire?"
             FROM classe c JOIN cycle cy ON cy.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
             LEFT JOIN enseignant t ON t.id = c.titulaire_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    // Le programme de chaque classe : la ligne de sa série l'emporte (D154).
    let cours = sqlx::query!(
        r#"SELECT x.classe_id AS "classe!", x.programme_id AS "programme!", x.matiere AS "matiere!",
                  x.minutes AS "minutes!", a.enseignant_id AS "enseignant?",
                  coalesce(t.actif, false) AS "la!"
             FROM (SELECT DISTINCT ON (c.id, p.matiere_id) c.id AS classe_id, p.id AS programme_id,
                          m.libelle AS matiere, round(p.heures_semaine * 60)::int4 AS minutes
                     FROM classe c
                     JOIN programme p ON p.annee_scolaire_id = c.annee_scolaire_id
                                     AND p.niveau_id = c.niveau_id AND p.deleted_at IS NULL
                                     AND (p.serie_id IS NULL OR p.serie_id = c.serie_id)
                     JOIN matiere m ON m.id = p.matiere_id
                    WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
                    ORDER BY c.id, p.matiere_id, p.serie_id NULLS LAST) x
             LEFT JOIN attribution a ON a.classe_id = x.classe_id
                                    AND a.programme_id = x.programme_id AND a.deleted_at IS NULL
             LEFT JOIN enseignant t ON t.id = a.enseignant_id
            ORDER BY x.matiere, x.programme_id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let sans = |classe: Option<Uuid>| {
        cours
            .iter()
            .filter(|x| !x.la && classe.is_none_or(|c| x.classe == c))
            .count()
    };
    let sans_enseignant = |n| pluriel(n, "matière sans enseignant", "matières sans enseignant");
    v.manque = Some(sans(None)).filter(|n| *n > 0).map(sans_enseignant);
    v.classes = classes
        .iter()
        .map(|c| ChoixClasse {
            classe: ClasseId(c.id),
            libelle: match (sans(Some(c.id)), c.titulaire.as_deref(), c.maitre_unique) {
                (0, Some(t), true) => format!("{} · maître {t}", c.nom),
                (0, ..) => format!("{} · un enseignant par matière", c.nom),
                (n, ..) => format!("{} · {}", c.nom, sans_enseignant(n)),
            },
        })
        .collect();
    let Some(c) = demandee
        .and_then(|k| classes.iter().find(|c| c.id == k.0))
        .or(classes.first())
    else {
        v.vide = Some("Aucune classe cette année : les ouvrir d'abord.".into());
        return Ok(());
    };
    v.classe = Some(ClasseId(c.id));
    v.numero = c.version;
    let maitre = c.titulaire_id.filter(|_| c.maitre_unique);
    v.maitre = maitre.map(EnseignantId);
    v.organisation = match c.titulaire.as_deref().filter(|_| c.maitre_unique) {
        Some(t) => format!("Maître : {t}"),
        None => "Un enseignant par matière".into(),
    };
    let siens: Vec<_> = cours.iter().filter(|x| x.classe == c.id).collect();
    let laissees = siens
        .iter()
        .filter(|x| x.la && (maitre.is_none() || x.enseignant != maitre))
        .count();
    v.avant_confier = match laissees {
        0 => "Le maître enseignera toutes les matières de la classe.".into(),
        n => format!(
            "Le maître enseignera toute la classe, sauf {} à un autre enseignant.",
            pluriel(n, "matière déjà donnée", "matières déjà données")
        ),
    };
    v.matieres = siens
        .iter()
        .map(|x| {
            let (role, ton) = match x.enseignant {
                None => ("Sans enseignant", "attention"),
                Some(_) if !x.la => ("A quitté l'école", "attention"),
                Some(_) if maitre.is_none() => ("", "neutre"),
                e if e == maitre => ("Maître", "bon"),
                Some(_) => ("Spécialiste", "info"),
            };
            MatiereEnseignee {
                matiere: ProgrammeId(x.programme),
                libelle: x.matiere.clone(),
                heures: if x.minutes > 0 {
                    format!("{} par semaine", h(x.minutes))
                } else {
                    "heures non fixées".into()
                },
                enseignant: x.enseignant.map(EnseignantId),
                role,
                ton,
            }
        })
        .collect();
    if v.matieres.is_empty() {
        v.vide = Some("Aucune matière au programme de cette classe : le fixer d'abord.".into());
    }
    // Toutes les attributions, même d'une matière sortie du programme : c'est ce que regarde
    // `confier_classe` avant de demander de confirmer.
    let attributions = sqlx::query!(
        "SELECT classe_id, enseignant_id FROM attribution
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL",
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    // Ceux en activité, et ceux qui sont partis tant que la classe les nomme encore.
    v.enseignants = sqlx::query!(
        r#"SELECT t.id, t.nom || ' ' || t.prenom AS "nom!", t.actif FROM enseignant t
            WHERE t.ecole_id = $1 AND t.deleted_at IS NULL
              AND (t.actif OR t.id = $3
                   OR EXISTS (SELECT 1 FROM attribution a WHERE a.classe_id = $2
                                 AND a.enseignant_id = t.id AND a.deleted_at IS NULL))
            ORDER BY t.nom, t.prenom, t.id"#,
        ctx.ecole_id.0,
        c.id,
        maitre
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|t| {
        let maitre_de: Vec<&str> = classes
            .iter()
            .filter(|k| k.maitre_unique && k.titulaire_id == Some(t.id))
            .map(|k| k.nom.as_str())
            .collect();
        let enseigne: Vec<_> = classes
            .iter()
            .filter(|k| {
                (k.maitre_unique && k.titulaire_id == Some(t.id))
                    || attributions
                        .iter()
                        .any(|x| x.classe_id == k.id && x.enseignant_id == t.id)
            })
            .collect();
        let noms: Vec<&str> = enseigne.iter().map(|k| k.nom.as_str()).collect();
        let ailleurs: Vec<&str> = enseigne
            .iter()
            .filter(|k| k.id != c.id)
            .map(|k| k.nom.as_str())
            .collect();
        EnseignantAuChoix {
            enseignant: EnseignantId(t.id),
            libelle: if !t.actif {
                format!("{} · a quitté l'école", t.nom)
            } else if !maitre_de.is_empty() {
                format!("{} · maître de {}", t.nom, enumerer(&maitre_de))
            } else if !noms.is_empty() {
                format!("{} · {}", t.nom, enumerer(&noms))
            } else {
                t.nom.clone()
            },
            prevenir: (!ailleurs.is_empty()).then(|| {
                format!(
                    "{} a déjà des cours en {}. Un maître n'a d'habitude qu'une classe.",
                    t.nom,
                    enumerer(&ailleurs)
                )
            }),
        }
    })
    .collect();
    Ok(())
}

/// Ce qu'un changement d'horaires a fait des séances déjà placées.
fn suite_en_clair(s: &SuiteHoraires) -> Vec<String> {
    let mut v = Vec::new();
    if s.deplacees > 0 {
        v.push(format!(
            "{} aux nouvelles heures : le premier cours reste le premier cours.",
            pluriel(
                s.deplacees as usize,
                "séance du brouillon passe",
                "séances du brouillon passent"
            )
        ));
    }
    if s.sans_place > 0 {
        v.push(format!(
            "{} d'heure équivalente : à déplacer dans la semaine type.",
            pluriel(
                s.sans_place as usize,
                "séance du brouillon n'a pas",
                "séances du brouillon n'ont pas"
            )
        ));
    }
    if s.publiees > 0 {
        v.push(
            "La semaine publiée garde ses anciennes heures : en créer une nouvelle à partir d'elle, ses séances suivront.".into(),
        );
    }
    v
}

/// Dire que la semaine publiée ne montre plus les bons enseignants.
fn semaine_a_refaire(oui: bool) -> Vec<String> {
    if oui {
        vec!["La semaine publiée montre encore l'ancien enseignant : en créer une nouvelle à partir d'elle.".into()]
    } else {
        Vec::new()
    }
}

pub(super) fn statut_en_clair(s: StatutVersionEdt) -> (&'static str, &'static str) {
    match s {
        StatutVersionEdt::Brouillon => ("Brouillon", "attention"),
        StatutVersionEdt::EnConsultation => ("En consultation", "attention"),
        StatutVersionEdt::Publiee => ("Publiée", "bon"),
        StatutVersionEdt::Remplacee => ("Remplacée", "neutre"),
    }
}

async fn vue_semaine(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeConstruire,
    jours: &[i16],
    le: Date,
    date_proposee: Date,
) -> Result<VueSemaine, Erreur> {
    struct V {
        id: Uuid,
        numero: i64,
        libelle: String,
        date_debut: Date,
        date_fin: Option<Date>,
        statut: StatutVersionEdt,
        fixees: i64,
        autres: i64,
    }
    let mut versions = Vec::new();
    for v in sqlx::query!(
        r#"SELECT v.id, v.version, v.libelle, v.date_debut, v.date_fin, v.statut,
                  count(s.id) FILTER (WHERE s.verrouillee) AS "fixees!",
                  count(s.id) FILTER (WHERE NOT s.verrouillee) AS "autres!"
             FROM version_emploi_du_temps v
             LEFT JOIN seance s ON s.version_id = v.id AND s.deleted_at IS NULL
            WHERE v.annee_scolaire_id = $1 AND v.ecole_id = $2 AND v.deleted_at IS NULL
            GROUP BY v.id ORDER BY v.date_debut DESC, v.created_at DESC, v.id"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        versions.push(V {
            id: v.id,
            numero: v.version,
            libelle: v.libelle,
            date_debut: v.date_debut,
            date_fin: v.date_fin,
            statut: v.statut.parse()?,
            fixees: v.fixees,
            autres: v.autres,
        });
    }
    let choix = |v: &V| ChoixVersion {
        version: VersionEmploiDuTempsId(v.id),
        libelle: match v
            .date_fin
            .filter(|_| v.statut == StatutVersionEdt::Remplacee)
        {
            // Remplacée par une semaine à venir, elle vaut encore.
            Some(f) if f >= le => format!("{} · en vigueur jusqu'au {}", v.libelle, date_fr(f)),
            Some(f) => format!(
                "{} · du {} au {}",
                v.libelle,
                date_fr(v.date_debut),
                date_fr(f)
            ),
            None => format!(
                "{} · {} · dès le {}",
                v.libelle,
                statut_en_clair(v.statut).0.to_lowercase(),
                date_fr(v.date_debut)
            ),
        },
    };
    let modifiable = |v: &V| {
        matches!(
            v.statut,
            StatutVersionEdt::Brouillon | StatutVersionEdt::EnConsultation
        )
    };
    // Celle demandée, sinon celle en préparation, sinon la publiée la plus récente.
    let v = d
        .version
        .and_then(|x| versions.iter().find(|v| v.id == x.0))
        .or(versions.iter().find(|v| modifiable(v)))
        .or(versions.first());
    let mut s = VueSemaine {
        versions: versions.iter().map(choix).collect(),
        version: v.map(|v| VersionEmploiDuTempsId(v.id)),
        numero: v.map(|v| v.numero).unwrap_or_default(),
        statut: v
            .map(|v| statut_en_clair(v.statut).0.into())
            .unwrap_or_default(),
        ton: v.map(|v| statut_en_clair(v.statut).1).unwrap_or("neutre"),
        modifiable: v.is_some_and(modifiable),
        figee: v.filter(|v| !modifiable(v)).map(|v| match v.date_fin {
            Some(f) => format!("Cette semaine s'arrête le {} : une autre la remplace. Elle ne change plus.", date_fr(f)),
            None => "Cette semaine est publiée : elle ne change plus. Pour la modifier, en créer une nouvelle à partir d'elle.".into(),
        }),
        avant_generer: v
            .map(|v| {
                let gardees = match v.fixees {
                    0 => "Aucune séance n'est fixée".to_owned(),
                    n => format!("{} en place", pluriel(n as usize, "séance fixée reste", "séances fixées restent")),
                };
                let refaites = match v.autres {
                    0 => String::new(),
                    n => format!(" ; {} de nouveau", pluriel(n as usize, "autre sera placée", "autres seront placées")),
                };
                format!("Le système place les heures du programme de toutes les classes. {gardees}{refaites}.")
            })
            .unwrap_or_default(),
        classes: Vec::new(),
        classe: None,
        horaire: None,
        rangees: Vec::new(),
        matieres: Vec::new(),
        salles: Vec::new(),
        conflits: Vec::new(),
        etat_conflits: String::new(),
        complete: false,
        remarques: Vec::new(),
        depart: versions
            .iter()
            .find(|v| v.statut == StatutVersionEdt::Publiee)
            .map(choix),
        nom_propose: match versions.len() {
            0 => "Semaine type".into(),
            n => format!("Semaine type n° {}", n + 1),
        },
        date_proposee,
        vide: None,
        analyse: Analyse::default(),
    };
    let Some(v) = v else {
        s.vide = Some("Pas encore de semaine type : en créer une, puis placer les cours.".into());
        return Ok(s);
    };

    // Les heures placées et prévues, attribution par attribution.
    let heures = sqlx::query!(
        r#"SELECT a.id, a.classe_id, m.libelle AS matiere, t.nom || ' ' || t.prenom AS "enseignant!",
                  (k.maitre_unique AND k.titulaire_id <> a.enseignant_id) AS "specialiste!",
                  round(g.heures_semaine * 60)::int4 AS "prevues!",
                  coalesce((SELECT sum(extract(epoch FROM s.heure_fin - s.heure_debut)) / 60
                              FROM seance s WHERE s.version_id = $1 AND s.attribution_id = a.id
                               AND s.deleted_at IS NULL), 0)::int4 AS "placees!"
             FROM attribution a
             JOIN classe k ON k.id = a.classe_id
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             JOIN enseignant t ON t.id = a.enseignant_id
            WHERE a.annee_scolaire_id = $2 AND a.ecole_id = $3 AND a.deleted_at IS NULL
            ORDER BY 5 DESC, m.libelle, t.nom, a.id"#,
        v.id,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut par_classe: HashMap<Uuid, (i32, i32)> = HashMap::new();
    for l in &heures {
        let x = par_classe.entry(l.classe_id).or_default();
        x.0 += l.placees;
        x.1 += l.prevues;
    }
    let classes = sqlx::query!(
        r#"SELECT c.id, c.nom, edt_grille_de(c.id) AS grille,
                  (SELECT g.libelle FROM grille_horaire g
                    WHERE g.id = edt_grille_de(c.id) AND NOT g.toute_l_ecole) AS "horaire?"
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    s.classes = classes
        .iter()
        .map(|c| {
            let (placees, prevues) = par_classe.get(&c.id).copied().unwrap_or_default();
            ChoixClasse {
                classe: ClasseId(c.id),
                libelle: if prevues == 0 && placees == 0 {
                    format!("{} · aucun cours attribué", c.nom)
                } else {
                    format!("{} · {} sur {}", c.nom, h(placees), h(prevues))
                },
            }
        })
        .collect();
    let analyse = analyser(cx, v.id).await?;
    s.conflits = analyse
        .bloquants
        .iter()
        .map(|c| majuscule(&c.libelle))
        .collect();
    s.etat_conflits = match s.conflits.len() {
        0 => "aucun conflit".into(),
        n => format!(
            "{} avant de publier",
            pluriel(n, "conflit à régler", "conflits à régler")
        ),
    };
    s.analyse = analyse.clone();
    s.complete = s.conflits.is_empty()
        && !heures.is_empty()
        && heures.iter().all(|l| l.placees == l.prevues);
    let Some(c) = d
        .classe
        .and_then(|k| classes.iter().find(|c| c.id == k.0))
        .or(classes.first())
    else {
        s.vide = Some("Aucune classe cette année : les ouvrir d'abord.".into());
        return Ok(s);
    };
    s.classe = Some(ClasseId(c.id));
    s.horaire = c.horaire.clone();
    let mut siennes = Vec::new();
    for l in heures.iter().filter(|l| l.classe_id == c.id) {
        siennes.push(l.id);
        let ecart = l.prevues - l.placees;
        let (reste, ton) = match ecart {
            0 => ("complet".to_owned(), "bon"),
            e if e > 0 => (format!("reste {}", h(e)), "attention"),
            e => (format!("{} de trop", h(-e)), "alerte"),
        };
        s.matieres.push(MatiereAPlacer {
            attribution: AttributionId(l.id),
            matiere: l.matiere.clone(),
            enseignant: l.enseignant.clone(),
            specialiste: l.specialiste,
            avancement: format!("{} sur {}", h(l.placees), h(l.prevues)),
            reste,
            ton,
        });
    }
    s.remarques = analyse
        .alertes
        .iter()
        .filter(|a| a.seance.is_some() && siennes.contains(&a.attribution.0))
        .map(|a| a.libelle.clone())
        .collect();
    s.remarques.dedup();
    s.salles = sqlx::query!(
        "SELECT id, nom FROM salle WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY nom, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|x| SalleChoix {
        salle: SalleId(x.id),
        libelle: x.nom,
    })
    .collect();

    let seances = sqlx::query!(
        r#"SELECT s.id, s.jour, s.heure_debut, s.heure_fin, m.libelle AS matiere,
                  t.nom || ' ' || t.prenom AS "enseignant!", x.nom AS "salle?", s.salle_id,
                  s.verrouillee
             FROM seance s
             JOIN classe c ON c.id = s.classe_id
             JOIN attribution a ON a.id = s.attribution_id
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             JOIN enseignant t ON t.id = s.enseignant_id
             LEFT JOIN salle x ON x.id = coalesce(s.salle_id, c.salle_id)
            WHERE s.version_id = $1 AND s.classe_id = $2 AND s.deleted_at IS NULL
            ORDER BY s.jour, s.heure_debut, s.id"#,
        v.id,
        c.id
    )
    .fetch_all(&mut *cx)
    .await?;
    let grille = match c.grille {
        Some(g) => creneaux(cx, g).await?,
        None => Vec::new(),
    };
    // Une rangée par horaire de la grille ; et celles des séances restées hors de la grille
    // (d'anciens horaires).
    let mut plages: Vec<(Time, Time)> = grille.iter().map(|k| (k.debut, k.fin)).collect();
    for x in &seances {
        let couverte = grille
            .iter()
            .any(|k| k.jour == x.jour && k.debut < x.heure_fin && x.heure_debut < k.fin);
        if !couverte {
            plages.push((x.heure_debut, x.heure_fin));
        }
    }
    plages.sort();
    plages.dedup();
    let occupe = |k: &Creneau| {
        seances
            .iter()
            .any(|x| x.jour == k.jour && x.heure_debut < k.fin && k.debut < x.heure_fin)
    };
    for (debut, fin) in plages {
        let ici: Vec<&Creneau> = grille
            .iter()
            .filter(|k| (k.debut, k.fin) == (debut, fin))
            .collect();
        let pause = ici
            .iter()
            .find(|k| k.pause)
            .filter(|_| ici.iter().all(|k| k.pause))
            .map(|k| k.libelle.clone().unwrap_or_else(|| "Récréation".into()));
        let cases = jours
            .iter()
            .map(|&jour| {
                let k = ici.iter().find(|k| k.jour == jour && !k.pause);
                let libre = k.is_some_and(|k| !occupe(k));
                CaseSemaine {
                    creneau: k.map(|k| CreneauId(k.id)),
                    quand: quand(jour, debut, fin),
                    libre,
                    durees: match k {
                        Some(k) if libre => durees(&grille, k, &occupe),
                        _ => Vec::new(),
                    },
                    seances: seances
                        .iter()
                        .filter(|x| {
                            x.jour == jour
                                && x.heure_debut < fin
                                && debut < x.heure_fin
                                // Une rangée d'un autre jour ne montre pas la séance deux fois.
                                && (k.is_some() || (x.heure_debut, x.heure_fin) == (debut, fin))
                        })
                        .map(|x| SeancePlacee {
                            seance: SeanceId(x.id),
                            matiere: x.matiere.clone(),
                            enseignant: x.enseignant.clone(),
                            salle: x.salle.clone(),
                            salle_choisie: x.salle_id.map(SalleId),
                            quand: quand(x.jour, x.heure_debut, x.heure_fin),
                            fixee: x.verrouillee,
                            suite: x.heure_debut < debut,
                            conflits: analyse
                                .bloquants
                                .iter()
                                .filter(|c| c.seances.contains(&SeanceId(x.id)))
                                .map(|c| majuscule(&c.libelle))
                                .collect(),
                        })
                        .collect(),
                }
            })
            .collect();
        s.rangees.push(RangeeSemaine {
            heures: plage(debut, fin),
            pause,
            cases,
        });
    }
    if s.rangees.is_empty() {
        s.vide = Some("Fixer d'abord les horaires de cette classe.".into());
    } else if s.matieres.is_empty() {
        s.vide =
            Some("Dire d'abord qui enseigne dans cette classe : étape « Enseignants ».".into());
    }
    Ok(s)
}

/// Du créneau `k` jusqu'à chacun des suivants, tant qu'il n'y a ni pause ni séance entre eux.
fn durees(grille: &[Creneau], k: &Creneau, occupe: &impl Fn(&Creneau) -> bool) -> Vec<Duree> {
    // `grille` est rangée par heure.
    grille
        .iter()
        .filter(|x| x.jour == k.jour && x.debut >= k.debut)
        .take_while(|x| !x.pause && !occupe(x))
        .take(4)
        .map(|x| Duree {
            creneau_fin: CreneauId(x.id),
            libelle: format!(
                "{} (jusqu'à {})",
                h(minutes(x.fin) - minutes(k.debut)),
                heure(x.fin)
            ),
        })
        .collect()
}

/// Le jour et la grille d'un créneau de l'école.
async fn jour_du_creneau(
    cx: &mut PgConnection,
    ctx: &Contexte,
    creneau: CreneauId,
) -> Result<(i16, Uuid), Erreur> {
    let k = sqlx::query!(
        "SELECT jour, grille_id FROM creneau WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        creneau.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "créneau" })?;
    Ok((k.jour, k.grille_id))
}

struct SeanceLue {
    jour: i16,
    debut: Uuid,
    fin: Uuid,
    /// Le nombre de créneaux qu'elle occupe.
    longueur: usize,
    salle: Option<Uuid>,
}

async fn la_seance(
    cx: &mut PgConnection,
    ctx: &Contexte,
    seance: SeanceId,
) -> Result<SeanceLue, Erreur> {
    let s = sqlx::query!(
        r#"SELECT s.jour, s.creneau_debut_id, s.creneau_fin_id, s.salle_id,
                  (SELECT count(*) FROM creneau k JOIN creneau d ON d.id = s.creneau_debut_id
                    WHERE k.grille_id = d.grille_id AND k.jour = s.jour AND k.deleted_at IS NULL
                      AND k.heure_debut >= s.heure_debut AND k.heure_fin <= s.heure_fin) AS "longueur!"
             FROM seance s WHERE s.id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL"#,
        seance.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "séance" })?;
    Ok(SeanceLue {
        jour: s.jour,
        debut: s.creneau_debut_id,
        fin: s.creneau_fin_id,
        longueur: (s.longueur as usize).max(1),
        salle: s.salle_id,
    })
}

fn apres_placement(p: Placement, fait: &str) -> (String, Vec<String>) {
    (
        fait.into(),
        p.conflits.iter().map(|c| majuscule(&c.libelle)).collect(),
    )
}

/// Fait une action, puis relit l'écran.
pub async fn agir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeConstruire,
    action: &ActionConstruire,
    le: Date,
) -> Result<EcranConstruire, Erreur> {
    use ActionConstruire as A;
    let mut vue = vue.clone();
    let annee = {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx).await?.exiger(GERER)?;
        annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .map(|a| a.0)
            .ok_or(Erreur::Introuvable {
                entite: "année scolaire",
            })?
    };
    vue.etape = Some(match action {
        A::CreerHoraires { .. }
        | A::ChangerCibles { .. }
        | A::RetirerHoraires { .. }
        | A::ReprendreHoraires
        | A::AjouterHeure { .. }
        | A::RetirerHeures { .. } => Etape::Horaires,
        A::Confier { .. } | A::ParMatiere { .. } | A::Attribuer { .. } => Etape::Enseignants,
        A::ModifierVersion { .. }
        | A::Consulter { .. }
        | A::TraiterAvis { .. }
        | A::Publier { .. } => Etape::Publication,
        _ => Etape::Semaine,
    });
    let (fait, a_regler) = match action {
        A::CreerHoraires {
            cibles,
            libelle,
            journee,
        } => {
            let creneaux = creneaux_de_la_journee(journee)?;
            let libelle = match libelle.trim() {
                "" if cibles.is_empty() => "Horaires de l'école".to_owned(),
                "" => {
                    let mut cx = pool.acquire().await?;
                    let v = vue_horaires(&mut cx, ctx, annee, None, &[]).await?;
                    let noms: Vec<&str> = v
                        .cibles
                        .iter()
                        .flat_map(|g| &g.choix)
                        .filter(|c| cibles.contains(&c.cible))
                        .map(|c| c.libelle.as_str())
                        .collect();
                    if noms.is_empty() {
                        "Autres horaires".into()
                    } else {
                        enumerer(&noms)
                    }
                }
                l => l.to_owned(),
            };
            let g = creer_grille(
                pool,
                ctx,
                &DemandeGrille {
                    annee,
                    cibles: cibles.clone(),
                    libelle,
                    creneaux,
                },
            )
            .await?;
            vue.grille = Some(g.id);
            ("Horaires créés.".into(), suite_en_clair(&g.suite))
        }
        A::ChangerCibles { grille, cibles } => {
            let s = changer_cibles(pool, ctx, *grille, cibles).await?;
            vue.grille = Some(*grille);
            (
                if cibles.is_empty() {
                    "C'est noté : personne ne suit plus ces horaires.".into()
                } else {
                    "C'est noté : ces classes suivent ces horaires.".into()
                },
                suite_en_clair(&s),
            )
        }
        A::RetirerHoraires { grille } => {
            let s = retirer_grille(pool, ctx, *grille).await?;
            vue.grille = None;
            (
                "Horaires retirés : leurs classes suivent ceux de leur niveau, de leur cycle ou de l'école.".into(),
                suite_en_clair(&s),
            )
        }
        A::Confier {
            classe,
            numero,
            maitre,
            malgre_autre_classe,
        } => {
            let c = confier_classe(
                pool,
                ctx,
                &DemandeConfier {
                    classe: *classe,
                    version: *numero,
                    maitre: *maitre,
                    malgre_autre_classe: *malgre_autre_classe,
                },
            )
            .await?;
            vue.classe = Some(*classe);
            let mut fait = format!(
                "Classe confiée : {}",
                pluriel(c.confiees, "matière au maître", "matières au maître")
            );
            if c.gardees > 0 {
                fait.push_str(&format!(
                    ", {}",
                    pluriel(c.gardees, "à un spécialiste", "à des spécialistes")
                ));
            }
            fait.push('.');
            (fait, semaine_a_refaire(c.semaine_a_refaire))
        }
        A::ParMatiere { classe, numero } => {
            organiser_par_matiere(pool, ctx, *classe, *numero).await?;
            vue.classe = Some(*classe);
            (
                "Un enseignant par matière : les changer une à une.".into(),
                Vec::new(),
            )
        }
        A::Attribuer {
            classe,
            matiere,
            enseignant,
        } => {
            attribuer(pool, ctx, *classe, *matiere, *enseignant).await?;
            vue.classe = Some(*classe);
            let depassee = semaine_depassee(&mut *pool.acquire().await?, *classe).await?;
            ("Enseignant changé.".into(), semaine_a_refaire(depassee))
        }
        A::ReprendreHoraires => {
            reconduire_grilles(pool, ctx, annee).await?;
            // Une classe pas encore ouverte cette année ne peut pas les suivre : le dire.
            let mut cx = pool.acquire().await?;
            let orphelins = vue_horaires(&mut cx, ctx, annee, None, &[])
                .await?
                .grilles
                .into_iter()
                .filter(|g| !g.toute_l_ecole && g.cibles.is_empty())
                .map(|g| {
                    format!(
                        "Personne ne suit encore « {} » : choisir ses classes, une fois ouvertes.",
                        g.libelle
                    )
                })
                .collect();
            ("Horaires de l'an dernier repris.".into(), orphelins)
        }
        A::AjouterHeure { grille, heure } => {
            ajouter_creneaux(pool, ctx, *grille, std::slice::from_ref(heure)).await?;
            ("Heure ajoutée.".into(), Vec::new())
        }
        A::RetirerHeures { creneaux } => {
            retirer_creneaux(pool, ctx, creneaux).await?;
            ("Heure retirée.".into(), Vec::new())
        }
        A::CreerVersion {
            libelle,
            date_debut,
            depart,
            motif,
        } => {
            let n = creer_version(
                pool,
                ctx,
                &DemandeVersion {
                    annee,
                    libelle: libelle.clone(),
                    date_debut: *date_debut,
                    copier_de: *depart,
                    motif: motif.clone(),
                },
            )
            .await?;
            vue.version = Some(n.id);
            let fait = match n.seances_copiees {
                0 => "Brouillon créé : les enseignants ne le voient pas.".to_owned(),
                k => format!(
                    "Brouillon créé avec {} : les enseignants ne le voient pas.",
                    pluriel(k as usize, "séance reprise", "séances reprises")
                ),
            };
            let ecartees = [
                (n.seances_ecartees, "le cours n'est plus attribué"),
                (
                    n.seances_sans_horaire,
                    "pas d'heure équivalente dans les nouveaux horaires de la classe",
                ),
            ]
            .into_iter()
            .filter(|(k, _)| *k > 0)
            .map(|(k, pourquoi)| {
                format!(
                    "{} : {pourquoi}.",
                    pluriel(k as usize, "séance non reprise", "séances non reprises")
                )
            })
            .collect();
            (fait, ecartees)
        }
        A::ModifierVersion {
            version,
            numero,
            libelle,
            date_debut,
        } => {
            modifier_version(pool, ctx, *version, *numero, libelle, *date_debut).await?;
            vue.version = Some(*version);
            ("C'est noté.".into(), Vec::new())
        }
        A::Consulter {
            version,
            numero,
            montrer,
        } => {
            consulter_enseignants(pool, ctx, *version, *numero, *montrer).await?;
            vue.version = Some(*version);
            let fait = if *montrer {
                "C'est fait : les enseignants voient cette semaine et peuvent donner leur avis."
            } else {
                "Reprise en brouillon : les enseignants ne la voient plus."
            };
            (fait.into(), Vec::new())
        }
        A::TraiterAvis {
            avis,
            retenu,
            reponse,
        } => {
            traiter_avis(pool, ctx, *avis, *retenu, reponse.as_deref()).await?;
            ("Réponse notée : l'enseignant la verra.".into(), Vec::new())
        }
        A::Publier { version, numero } => {
            let p = publier_version(pool, ctx, *version, *numero).await?;
            vue.version = Some(*version);
            (
                "Semaine publiée : elle ne change plus.".into(),
                match p.changements_retires {
                    0 => Vec::new(),
                    n => vec![format!(
                        "{} après cette date : à refaire au besoin dans « Changements du jour ».",
                        pluriel(
                            n as usize,
                            "changement du jour ne vaut plus",
                            "changements du jour ne valent plus"
                        )
                    )],
                },
            )
        }
        A::SupprimerVersion { version, numero } => {
            retirer_version(pool, ctx, *version, *numero).await?;
            vue.version = None;
            ("Semaine type supprimée.".into(), Vec::new())
        }
        A::Generer { version, numero } => {
            let g = generer_version(pool, ctx, *version, *numero).await?;
            let total = g.non_placees.len();
            let mut reste: Vec<String> = g
                .non_placees
                .into_iter()
                .take(8)
                .map(|n| n.libelle)
                .collect();
            if total > 8 {
                reste.push(format!("Et {}.", pluriel(total - 8, "autre", "autres")));
            }
            (
                format!(
                    "{}.",
                    pluriel(g.placees, "séance placée", "séances placées")
                ),
                reste,
            )
        }
        A::Placer {
            version,
            attribution,
            creneau,
            creneau_fin,
            salle,
        } => {
            let (jour, _) = jour_du_creneau(&mut *pool.acquire().await?, ctx, *creneau).await?;
            let p = placer_seance(
                pool,
                ctx,
                *version,
                *attribution,
                &Place {
                    jour,
                    creneau_debut: *creneau,
                    creneau_fin: Some(*creneau_fin),
                    salle: *salle,
                },
            )
            .await?;
            apres_placement(p, "Séance placée et fixée.")
        }
        A::Deplacer { seance, creneau } => {
            let place = {
                let mut cx = pool.acquire().await?;
                let s = la_seance(&mut cx, ctx, *seance).await?;
                let (jour, grille) = jour_du_creneau(&mut cx, ctx, *creneau).await?;
                let suite: Vec<Creneau> = creneaux(&mut cx, grille)
                    .await?
                    .into_iter()
                    .filter(|k| k.jour == jour)
                    .skip_while(|k| k.id != creneau.0)
                    .take_while(|k| !k.pause)
                    .take(s.longueur)
                    .collect();
                let fin = suite
                    .last()
                    .filter(|_| suite.len() == s.longueur)
                    .ok_or_else(|| {
                        Erreur::metier(
                            "PAS_ASSEZ_DE_PLACE",
                            "Pas assez d'heures à la suite à cet endroit pour toute la séance.",
                        )
                    })?;
                Place {
                    jour,
                    creneau_debut: *creneau,
                    creneau_fin: Some(CreneauId(fin.id)),
                    salle: s.salle.map(SalleId),
                }
            };
            let p = deplacer_seance(pool, ctx, *seance, &place).await?;
            apres_placement(p, "Séance déplacée et fixée.")
        }
        A::ChangerSalle { seance, salle } => {
            let s = la_seance(&mut *pool.acquire().await?, ctx, *seance).await?;
            let p = deplacer_seance(
                pool,
                ctx,
                *seance,
                &Place {
                    jour: s.jour,
                    creneau_debut: CreneauId(s.debut),
                    creneau_fin: Some(CreneauId(s.fin)),
                    salle: *salle,
                },
            )
            .await?;
            apres_placement(p, "Salle changée.")
        }
        A::Fixer { seance, fixee } => {
            verrouiller_seance(pool, ctx, *seance, *fixee).await?;
            (
                if *fixee {
                    "Séance fixée : la génération n'y touchera pas."
                } else {
                    "Séance libérée : la génération pourra la déplacer."
                }
                .into(),
                Vec::new(),
            )
        }
        A::RetirerSeance { seance } => {
            retirer_seance(pool, ctx, *seance).await?;
            ("Séance retirée.".into(), Vec::new())
        }
    };
    let mut e = ecran_construire(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    e.a_regler = a_regler;
    Ok(e)
}
