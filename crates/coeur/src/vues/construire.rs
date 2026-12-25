//! « Construire l'emploi du temps », étape 1 (B21, D-079) : les horaires (D98 à D100, D-049
//! point 1), puis une version de la semaine type, générée (D-051) et retouchée à la main
//! (D-049 points 2 à 4). La consultation des enseignants et la publication : étape 2.

use std::collections::{BTreeMap, HashMap};

use domaine::enums::{StatutVersionEdt, TypeCreneau};
use domaine::id::{
    AnneeScolaireId, AttributionId, ClasseId, CreneauId, GrilleHoraireId, SalleId, SeanceId,
    VersionEmploiDuTempsId,
};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use super::edt::majuscule;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::generation::{generer_version, h};
use crate::emploi_du_temps::seances::{
    Place, Placement, analyser, deplacer_seance, placer_seance, retirer_seance, verrouiller_seance,
};
use crate::emploi_du_temps::{
    DemandeCreneau, DemandeGrille, DemandeVersion, GERER, ajouter_creneaux, creer_grille,
    creer_version, heure, nom_du_jour, reconduire_grilles, retirer_creneaux, retirer_version,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Etape {
    Horaires,
    Semaine,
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
    /// « Toute l'école », « Primaire ».
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CycleSansGrille {
    /// Vide : toute l'école.
    pub cycle: String,
    pub libelle: String,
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
    pub a_creer: Vec<CycleSansGrille>,
    /// L'année précédente a des horaires, et cette année aucun.
    pub peut_reprendre: bool,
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
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranConstruire {
    pub titre: String,
    pub resume: String,
    pub etapes: Vec<EtapeVue>,
    pub etape: Etape,
    pub jours: Vec<Jour>,
    pub horaires: VueHoraires,
    pub semaine: VueSemaine,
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
    /// La pause vient après ce cours ; 0 : pas de pause.
    pub pause_apres: i32,
    pub duree_pause: i32,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionConstruire {
    CreerHoraires {
        cycle: String,
        journee: JourneeType,
    },
    ReprendreHoraires,
    AjouterHeure {
        grille: GrilleHoraireId,
        heure: DemandeCreneau,
    },
    RetirerHeures {
        creneaux: Vec<CreneauId>,
    },
    CreerVersion {
        libelle: String,
        date_debut: Date,
        #[serde(default)]
        depart: Option<VersionEmploiDuTempsId>,
        #[serde(default)]
        motif: Option<String>,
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

fn pluriel(n: usize, un: &str, plusieurs: &str) -> String {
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
    let pause = j.pause_apres > 0 && j.pause_apres < j.nombre;
    if pause && !(5..=240).contains(&j.duree_pause) {
        return refus("Une pause dure de 5 minutes à 4 heures.");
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
            libelle: None,
        });
        *t = fin;
        Ok(())
    };
    for i in 1..=j.nombre {
        ajouter(&mut t, j.duree, TypeCreneau::Cours)?;
        if pause && i == j.pause_apres {
            ajouter(&mut t, j.duree_pause, TypeCreneau::Pause)?;
        }
    }
    Ok(v)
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
    droits::de(&mut cx, ctx).await?.exiger(GERER)?;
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
            a_creer: Vec::new(),
            peut_reprendre: false,
            vide: None,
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
        },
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
    // Lundi prochain, dans l'année.
    let dans = 7 - i64::from(le.weekday().number_days_from_monday());
    let date = (le + Duration::days(dans)).clamp(a.date_debut, a.date_fin);
    e.semaine = vue_semaine(&mut cx, ctx, annee, d, &jours, date).await?;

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
            faite: !sans_horaires,
            active: e.etape == Etape::Horaires,
        },
        EtapeVue {
            etape: Etape::Semaine,
            titre: "Semaine type",
            detail: choisie.unwrap_or_else(|| "Placer les cours de chaque classe".into()),
            faite: e.semaine.complete,
            active: e.etape == Etape::Semaine,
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
    let grilles = sqlx::query!(
        r#"SELECT g.id, c.libelle AS "cycle?" FROM grille_horaire g
             LEFT JOIN cycle c ON c.id = g.cycle_id
            WHERE g.annee_scolaire_id = $1 AND g.ecole_id = $2 AND g.deleted_at IS NULL
            ORDER BY c.ordre NULLS FIRST"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ecole = grilles.iter().any(|g| g.cycle.is_none());
    let grilles: Vec<ChoixGrille> = grilles
        .into_iter()
        .map(|g| ChoixGrille {
            grille: GrilleHoraireId(g.id),
            libelle: g.cycle.unwrap_or_else(|| "Toute l'école".into()),
        })
        .collect();
    let mut a_creer = Vec::new();
    if !ecole {
        a_creer.push(CycleSansGrille {
            cycle: String::new(),
            libelle: "Toute l'école".into(),
        });
    }
    a_creer.extend(
        sqlx::query!(
            "SELECT c.code, c.libelle FROM ecole_cycle ec JOIN cycle c ON c.id = ec.cycle_id
              WHERE ec.ecole_id = $1 AND ec.deleted_at IS NULL
                AND NOT EXISTS (SELECT 1 FROM grille_horaire g WHERE g.annee_scolaire_id = $2
                                   AND g.cycle_id = c.id AND g.deleted_at IS NULL)
              ORDER BY c.ordre",
            ctx.ecole_id.0,
            annee.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|c| CycleSansGrille {
            cycle: c.code,
            libelle: c.libelle,
        }),
    );
    let grille = demandee
        .filter(|g| grilles.iter().any(|x| x.grille == *g))
        .or(grilles.first().map(|g| g.grille));
    let mut lignes: BTreeMap<(Time, Time, bool, String), Vec<Option<CreneauId>>> = BTreeMap::new();
    if let Some(g) = grille {
        for c in creneaux(cx, g.0).await? {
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
        grilles,
        grille,
        a_creer,
        peut_reprendre,
    })
}

fn statut_en_clair(s: StatutVersionEdt) -> (&'static str, &'static str) {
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
    date_proposee: Date,
) -> Result<VueSemaine, Erreur> {
    struct V {
        id: Uuid,
        numero: i64,
        libelle: String,
        date_debut: Date,
        statut: StatutVersionEdt,
        fixees: i64,
        autres: i64,
    }
    let mut versions = Vec::new();
    for v in sqlx::query!(
        r#"SELECT v.id, v.version, v.libelle, v.date_debut, v.statut,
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
            statut: v.statut.parse()?,
            fixees: v.fixees,
            autres: v.autres,
        });
    }
    let choix = |v: &V| ChoixVersion {
        version: VersionEmploiDuTempsId(v.id),
        libelle: format!(
            "{} · {} · dès le {}",
            v.libelle,
            statut_en_clair(v.statut).0.to_lowercase(),
            date_fr(v.date_debut)
        ),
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
        figee: v.filter(|v| !modifiable(v)).map(|_| {
            "Cette semaine est publiée : elle ne change plus. Pour la modifier, en créer une nouvelle à partir d'elle.".into()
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
    };
    let Some(v) = v else {
        s.vide = Some("Pas encore de semaine type : en créer une, puis placer les cours.".into());
        return Ok(s);
    };

    // Les heures placées et prévues, attribution par attribution.
    let heures = sqlx::query!(
        r#"SELECT a.id, a.classe_id, m.libelle AS matiere, t.nom || ' ' || t.prenom AS "enseignant!",
                  round(g.heures_semaine * 60)::int4 AS "prevues!",
                  coalesce((SELECT sum(extract(epoch FROM s.heure_fin - s.heure_debut)) / 60
                              FROM seance s WHERE s.version_id = $1 AND s.attribution_id = a.id
                               AND s.deleted_at IS NULL), 0)::int4 AS "placees!"
             FROM attribution a
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             JOIN enseignant t ON t.id = a.enseignant_id
            WHERE a.annee_scolaire_id = $2 AND a.ecole_id = $3 AND a.deleted_at IS NULL
            ORDER BY m.libelle, t.nom, a.id"#,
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
        r#"SELECT c.id, c.nom, edt_grille_de(c.id) AS grille FROM classe c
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
        s.vide = Some("Attribuer d'abord les cours de cette classe à des enseignants.".into());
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
        | A::ReprendreHoraires
        | A::AjouterHeure { .. }
        | A::RetirerHeures { .. } => Etape::Horaires,
        _ => Etape::Semaine,
    });
    let (fait, a_regler) = match action {
        A::CreerHoraires { cycle, journee } => {
            let creneaux = creneaux_de_la_journee(journee)?;
            let cycle = Some(cycle.trim().to_owned()).filter(|c| !c.is_empty());
            let id = creer_grille(
                pool,
                ctx,
                &DemandeGrille {
                    annee,
                    cycle: cycle.clone(),
                    libelle: "Horaires".into(),
                    creneaux,
                },
            )
            .await?;
            vue.grille = Some(id);
            // Une grille de cycle prend le pas sur celle de l'école (D98) : les séances déjà
            // placées de ce cycle restent aux anciens horaires.
            let anciennes = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM seance s
                     JOIN version_emploi_du_temps v ON v.id = s.version_id AND v.deleted_at IS NULL
                     JOIN creneau k ON k.id = s.creneau_debut_id
                    WHERE s.annee_scolaire_id = $1 AND s.deleted_at IS NULL
                      AND v.statut <> 'remplacee'
                      AND edt_grille_de(s.classe_id) = $2 AND k.grille_id <> $2"#,
                annee.0,
                id.0
            )
            .fetch_one(pool)
            .await?;
            let suite = if anciennes > 0 {
                vec![format!(
                    "{} aux anciens horaires : créer une semaine type vide pour passer aux nouveaux.",
                    pluriel(
                        anciennes as usize,
                        "séance déjà placée reste",
                        "séances déjà placées restent"
                    )
                )]
            } else {
                Vec::new()
            };
            ("Horaires créés.".into(), suite)
        }
        A::ReprendreHoraires => {
            reconduire_grilles(pool, ctx, annee).await?;
            ("Horaires de l'an dernier repris.".into(), Vec::new())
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
            let ecartees = match n.seances_ecartees {
                0 => Vec::new(),
                k => vec![format!(
                    "{} : le cours n'est plus attribué.",
                    pluriel(k as usize, "séance non reprise", "séances non reprises")
                )],
            };
            (fait, ecartees)
        }
        A::SupprimerVersion { version, numero } => {
            retirer_version(pool, ctx, *version, *numero).await?;
            vue.version = None;
            ("Brouillon supprimé.".into(), Vec::new())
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
