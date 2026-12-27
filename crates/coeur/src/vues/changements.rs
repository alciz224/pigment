//! « Changements du jour » (B20, D-078) : les séances d'une date, celles à décider (enseignant
//! absent, D-050 point 4), et pour chacune annuler, faire remplacer, déplacer ou changer de
//! salle, avec un motif (D105, D-050 points 1 et 2). Le moteur **propose** les remplaçants
//! libres et les moments libres **[AMÉLIORATION]** ; il refuse tout conflit, en clair.

use std::collections::{BTreeMap, BTreeSet};

use domaine::id::{
    AbsenceEnseignantId, ClasseId, CreneauId, EnseignantId, ModificationSeanceId, SalleId, SeanceId,
};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use super::edt::{en_clair, jour_court};
use super::incidents::jour_fr;
use super::liste::{ClasseFiltre, PAR_PAGE};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::contexte::Contexte;
use crate::emploi_du_temps::heure;
use crate::emploi_du_temps::jour::{
    Changement, DemandeModification, EtatSeance, MODIFIER, a_decider, emploi_du_temps_du_jour,
    modifier_seance, retirer_modification,
};
use crate::emploi_du_temps::lecture::Vue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeChangement {
    #[default]
    ADecider,
    Changees,
    Toutes,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeChangements {
    pub date: Option<Date>,
    pub groupe: Option<GroupeChangement>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteChangement {
    pub groupe: GroupeChangement,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneChangement {
    pub seance: SeanceId,
    pub modification: Option<ModificationSeanceId>,
    /// L'absence de l'enseignant, à passer avec le changement.
    pub absence: Option<AbsenceEnseignantId>,
    /// « 08:00 – 09:00 ».
    pub heures: String,
    pub classe: String,
    pub matiere: String,
    pub enseignant: String,
    pub salle: Option<String>,
    /// « Sylla Fanta est absent(e) ce matin : à décider ».
    pub alerte: Option<String>,
    pub etat: Option<String>,
    pub ton: &'static str,
    pub barree: bool,
    pub note: Option<String>,
    pub peut_changer: bool,
    pub peut_retirer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranChangements {
    pub titre: String,
    pub resume: String,
    pub date: Date,
    /// « Lundi 28/12/2026 ».
    pub jour: String,
    pub veille: Date,
    pub lendemain: Date,
    pub aujourd_hui: bool,
    pub cartes: Vec<CarteChangement>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneChangement>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Remplacant {
    pub enseignant: EnseignantId,
    pub nom: String,
    /// « Enseigne aussi Mathématiques · 1 séance ce jour ».
    pub raison: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Moment {
    pub date: Date,
    pub creneau_debut: CreneauId,
    pub creneau_fin: Option<CreneauId>,
    /// « Mardi 29/12 · 09:00 – 10:00 ».
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SalleLibre {
    pub salle: SalleId,
    pub libelle: String,
}

/// Ce que le panneau d'une séance propose.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OptionsSeance {
    /// « Mathématiques · CM2 A · lundi 28/12/2026, 08:00 – 09:00 ».
    pub titre: String,
    /// Libres à cette heure, sans conflit : les plus indiqués d'abord.
    pub remplacants: Vec<Remplacant>,
    /// Les prochains moments où la classe et l'enseignant sont libres (douze au plus).
    pub moments: Vec<Moment>,
    /// Les salles libres à cette heure.
    pub salles: Vec<SalleLibre>,
}

/// Ce que l'écran envoie pour changer une séance.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeChanger {
    pub seance: SeanceId,
    pub date: Date,
    pub changement: Changement,
    pub motif: String,
    #[serde(default)]
    pub absence: Option<AbsenceEnseignantId>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

async fn exiger(pool: &PgPool, ctx: &Contexte) -> Result<(), Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(MODIFIER)?;
    Ok(())
}

/// L'écran des changements d'une date.
pub async fn ecran_changements(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeChangements,
    le: Date,
) -> Result<EcranChangements, Erreur> {
    exiger(pool, ctx).await?;
    let date = d.date.unwrap_or(le);
    let groupe = d.groupe.unwrap_or_default();
    let mut e = EcranChangements {
        titre: "Changements du jour".into(),
        resume: String::new(),
        date,
        jour: {
            let j = jour_fr(date);
            let mut c = j.chars();
            c.next()
                .map(|p| p.to_uppercase().chain(c).collect())
                .unwrap_or(j)
        },
        veille: date - Duration::days(1),
        lendemain: date + Duration::days(1),
        aujourd_hui: date == le,
        cartes: Vec::new(),
        classes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: d.classe.is_some() || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty()),
        fait: None,
        bloque: None,
    };
    let mut cx = pool.acquire().await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(e);
    };
    e.classes = sqlx::query!(
        r#"SELECT c.id, c.nom FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: c.nom,
    })
    .collect();
    drop(cx);
    let absences: BTreeMap<Uuid, AbsenceEnseignantId> = a_decider(pool, ctx, annee, date)
        .await?
        .into_iter()
        .map(|a| (a.seance.seance.0, a.absence))
        .collect();
    let seances = emploi_du_temps_du_jour(pool, ctx, annee, date, Vue::Tout).await?;
    let classe = d
        .classe
        .and_then(|k| e.classes.iter().find(|c| c.classe == k))
        .map(|c| c.libelle.clone());
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    // Un enseignant déclaré indisponible se règle ici comme un absent (D144).
    let mut cx = pool.acquire().await?;
    let indisponibles: BTreeSet<Uuid> = sqlx::query_scalar!(
        r#"SELECT DISTINCT e.seance_id AS "id!" FROM edt_du_jour($1, $2) e
             JOIN indisponibilite_enseignant i ON i.enseignant_id = e.enseignant_id
                  AND i.annee_scolaire_id = $1 AND i.deleted_at IS NULL
                  AND i.jour = extract(isodow FROM $2::date)::smallint
                  AND i.heure_debut < e.heure_fin AND e.heure_debut < i.heure_fin
                  AND $2 BETWEEN coalesce(i.date_debut, '-infinity') AND coalesce(i.date_fin, 'infinity')
            WHERE e.etat NOT IN ('annulation', 'deplacement')"#,
        annee.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect();
    drop(cx);
    let (mut n_decider, mut n_changees, mut n_toutes) = (0i64, 0i64, 0i64);
    let mut choisies = Vec::new();
    for s in seances {
        if classe.as_ref().is_some_and(|k| *k != s.classe) {
            continue;
        }
        if let Some(c) = &cle {
            let ici = cle_de_comparaison(&format!("{} {} {}", s.classe, s.enseignant, s.matiere));
            if !ici.contains(c.as_str()) {
                continue;
            }
        }
        let absence = absences
            .get(&s.seance.0)
            .copied()
            .filter(|_| s.etat.a_lieu());
        let changee = s.etat != EtatSeance::Prevue;
        let indisponible =
            absence.is_none() && s.etat.a_lieu() && indisponibles.contains(&s.seance.0);
        let decider = absence.is_some() || indisponible;
        n_toutes += 1;
        if decider {
            n_decider += 1;
        }
        if changee {
            n_changees += 1;
        }
        let garde = match groupe {
            GroupeChangement::ADecider => decider,
            GroupeChangement::Changees => changee,
            GroupeChangement::Toutes => true,
        };
        if !garde {
            continue;
        }
        let (etat, ton, note) = en_clair(&s);
        choisies.push(LigneChangement {
            seance: s.seance,
            modification: s.modification,
            absence,
            heures: format!("{} – {}", heure(s.heure_debut), heure(s.heure_fin)),
            alerte: decider.then(|| {
                format!(
                    "{} est {} {} : à décider",
                    s.enseignant,
                    if indisponible {
                        "indisponible"
                    } else {
                        "absent(e)"
                    },
                    if s.heure_debut < Time::MIDNIGHT + Duration::hours(12) {
                        "ce matin"
                    } else {
                        "cet après-midi"
                    }
                )
            }),
            classe: s.classe.clone(),
            matiere: s.matiere.clone(),
            enseignant: s.enseignant.clone(),
            salle: s.salle.clone(),
            barree: !s.etat.a_lieu(),
            peut_changer: s.etat == EtatSeance::Prevue,
            peut_retirer: s.modification.is_some(),
            etat,
            ton,
            note,
        });
    }
    let carte = |g, titre, n: i64, detail, ton| CarteChangement {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    e.cartes = vec![
        carte(
            GroupeChangement::ADecider,
            "À décider",
            n_decider,
            "absents, indisponibles",
            if n_decider == 0 { "bon" } else { "alerte" },
        ),
        carte(
            GroupeChangement::Changees,
            "Changées",
            n_changees,
            "annulées, remplacées…",
            "attention",
        ),
        carte(
            GroupeChangement::Toutes,
            "Toutes",
            n_toutes,
            "séances du jour",
            "neutre",
        ),
    ];
    e.resume = match (n_toutes, n_decider) {
        (0, _) => format!("{} · aucune séance", e.jour),
        (_, 0) => format!(
            "{} · {} · rien à décider",
            e.jour,
            pluriel(n_toutes, "séance", "séances")
        ),
        _ => format!(
            "{} · {} à décider",
            e.jour,
            pluriel(n_decider, "séance", "séances")
        ),
    };
    let n = choisies.len();
    e.pages = n.div_ceil(PAR_PAGE).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    let debut = (e.page - 1) * PAR_PAGE;
    e.lignes = choisies.into_iter().skip(debut).take(PAR_PAGE).collect();
    if n > 0 {
        e.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + e.lignes.len(),
            pluriel(n as i64, "séance", "séances")
        );
    } else {
        e.vide = Some(match groupe {
            _ if e.filtre => "Aucune séance ne correspond à ces filtres.".into(),
            _ if n_toutes == 0 => "Aucune séance ce jour-là.".into(),
            GroupeChangement::ADecider => {
                "Rien à décider : aucun enseignant absent ou indisponible sans solution.".into()
            }
            GroupeChangement::Changees => "Aucun changement ce jour-là.".into(),
            GroupeChangement::Toutes => "Aucune séance ce jour-là.".into(),
        });
    }
    Ok(e)
}

struct LaSeance {
    annee: Uuid,
    classe: Uuid,
    enseignant: Uuid,
    matiere: Uuid,
    matiere_libelle: String,
    classe_nom: String,
    debut: Time,
    fin: Time,
}

async fn la_seance(
    cx: &mut PgConnection,
    ctx: &Contexte,
    seance: SeanceId,
) -> Result<LaSeance, Erreur> {
    let s = sqlx::query!(
        r#"SELECT s.annee_scolaire_id, s.classe_id, c.cycle_id, c.nom, s.enseignant_id,
                  g.matiere_id, m.libelle, s.heure_debut, s.heure_fin
             FROM seance s JOIN classe c ON c.id = s.classe_id
             JOIN attribution a ON a.id = s.attribution_id
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
            WHERE s.id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL"#,
        seance.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "séance" })?;
    Ok(LaSeance {
        annee: s.annee_scolaire_id,
        classe: s.classe_id,
        enseignant: s.enseignant_id,
        matiere: s.matiere_id,
        matiere_libelle: s.libelle,
        classe_nom: s.nom,
        debut: s.heure_debut,
        fin: s.heure_fin,
    })
}

/// Une séance qui se tient ce jour-là (pour savoir qui et quoi est pris).
struct Occupe {
    classe: Uuid,
    enseignant: Uuid,
    salle: Option<Uuid>,
    debut: Time,
    fin: Time,
}

async fn occupes(cx: &mut PgConnection, annee: Uuid, date: Date) -> Result<Vec<Occupe>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT classe_id AS "classe!", enseignant_id AS "enseignant!", salle_id,
                  heure_debut AS "debut!", heure_fin AS "fin!"
             FROM edt_du_jour($1, $2) WHERE etat NOT IN ('annulation', 'deplacement')"#,
        annee,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|o| Occupe {
        classe: o.classe,
        enseignant: o.enseignant,
        salle: o.salle_id,
        debut: o.debut,
        fin: o.fin,
    })
    .collect())
}

/// Les enseignants empêchés (indisponibles ou absents) à ce moment de cette date.
async fn empeches(
    cx: &mut PgConnection,
    annee: Uuid,
    date: Date,
    debut: Time,
    fin: Time,
) -> Result<BTreeSet<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT i.enseignant_id AS "id!" FROM indisponibilite_enseignant i
            WHERE i.annee_scolaire_id = $1 AND i.deleted_at IS NULL
              AND i.jour = extract(isodow FROM $2::date)::smallint
              AND i.heure_debut < $4 AND $3 < i.heure_fin
              AND $2 BETWEEN coalesce(i.date_debut, '-infinity') AND coalesce(i.date_fin, 'infinity')
           UNION
           SELECT x.enseignant_id FROM absence_enseignant x
            WHERE x.annee_scolaire_id = $1 AND x.deleted_at IS NULL AND x.type = 'absence'
              AND x.date = $2 AND x.demi_journee = edt_demi($3)"#,
        annee,
        date,
        debut,
        fin
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect())
}

fn chevauche(o: &Occupe, debut: Time, fin: Time) -> bool {
    o.debut < fin && debut < o.fin
}

/// Ce que le panneau d'une séance propose : remplaçants, moments, salles.
pub async fn options(
    pool: &PgPool,
    ctx: &Contexte,
    seance: SeanceId,
    date: Date,
) -> Result<OptionsSeance, Erreur> {
    exiger(pool, ctx).await?;
    let mut cx = pool.acquire().await?;
    let s = la_seance(&mut cx, ctx, seance).await?;
    let pris = occupes(&mut cx, s.annee, date).await?;
    let empeche = empeches(&mut cx, s.annee, date, s.debut, s.fin).await?;

    // Remplaçants : libres à cette heure ; même matière, puis la classe, puis les autres ;
    // les moins chargés ce jour-là d'abord.
    let enseignants = sqlx::query!(
        r#"SELECT t.id, t.nom || ' ' || t.prenom AS "nom!",
                  EXISTS (SELECT 1 FROM attribution a JOIN programme g ON g.id = a.programme_id
                           WHERE a.enseignant_id = t.id AND g.matiere_id = $2
                             AND a.deleted_at IS NULL) AS "matiere!",
                  EXISTS (SELECT 1 FROM attribution a WHERE a.enseignant_id = t.id
                             AND a.classe_id = $3 AND a.deleted_at IS NULL) AS "classe!"
             FROM enseignant t
            WHERE t.ecole_id = $1 AND t.actif AND t.deleted_at IS NULL AND t.id <> $4
            ORDER BY t.nom, t.prenom, t.id"#,
        ctx.ecole_id.0,
        s.matiere,
        s.classe,
        s.enseignant
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut remplacants: Vec<(u8, i64, Remplacant)> = enseignants
        .into_iter()
        .filter(|t| !empeche.contains(&t.id))
        .filter(|t| {
            !pris
                .iter()
                .any(|o| o.enseignant == t.id && chevauche(o, s.debut, s.fin))
        })
        .map(|t| {
            let charge = pris.iter().filter(|o| o.enseignant == t.id).count() as i64;
            let (rang, pourquoi) = if t.matiere {
                (0, format!("Enseigne aussi {}", s.matiere_libelle))
            } else if t.classe {
                (1, format!("Enseigne déjà en {}", s.classe_nom))
            } else {
                (2, "Libre à cette heure".to_owned())
            };
            let raison = if charge == 0 {
                format!("{pourquoi} · aucune séance ce jour")
            } else {
                format!(
                    "{pourquoi} · {} ce jour",
                    pluriel(charge, "séance", "séances")
                )
            };
            (
                rang,
                charge,
                Remplacant {
                    enseignant: EnseignantId(t.id),
                    nom: t.nom,
                    raison,
                },
            )
        })
        .collect();
    remplacants.sort_by_key(|a| (a.0, a.1));

    // Salles libres à cette heure (une salle partageable l'est toujours).
    let salles = sqlx::query!(
        "SELECT id, nom, partageable FROM salle WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY nom, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .filter(|x| {
        x.partageable
            || !pris
                .iter()
                .any(|o| o.salle == Some(x.id) && o.classe != s.classe && chevauche(o, s.debut, s.fin))
    })
    .map(|x| SalleLibre {
        salle: SalleId(x.id),
        libelle: x.nom,
    })
    .collect();

    // Moments : les créneaux de cours de la grille de la classe (la plus précise, D-080), de même durée (un créneau ou deux qui se suivent), dans les quinze jours
    // qui suivent, où la classe et l'enseignant sont libres ; jamais un jour sans cours.
    let grille = sqlx::query!(
        r#"SELECT k.id, k.jour, k.heure_debut, k.heure_fin
             FROM creneau k
            WHERE k.deleted_at IS NULL AND k.type = 'cours'
              AND k.grille_id = edt_grille_de($1)
            ORDER BY k.jour, k.heure_debut"#,
        s.classe
    )
    .fetch_all(&mut *cx)
    .await?;
    let duree = s.fin - s.debut;
    let mut possibles: Vec<(i16, Uuid, Option<Uuid>, Time, Time)> = Vec::new();
    for (i, k) in grille.iter().enumerate() {
        if k.heure_fin - k.heure_debut == duree {
            possibles.push((k.jour, k.id, None, k.heure_debut, k.heure_fin));
        } else if let Some(n) = grille.get(i + 1)
            && n.jour == k.jour
            && n.heure_debut == k.heure_fin
            && n.heure_fin - k.heure_debut == duree
        {
            possibles.push((k.jour, k.id, Some(n.id), k.heure_debut, n.heure_fin));
        }
    }
    let fin_annee =
        sqlx::query_scalar!("SELECT date_fin FROM annee_scolaire WHERE id = $1", s.annee)
            .fetch_one(&mut *cx)
            .await?;
    let mut moments = Vec::new();
    for i in 0..=15 {
        let j = date + Duration::days(i);
        if j > fin_annee || moments.len() >= 12 {
            break;
        }
        let num = i16::from(j.weekday().number_from_monday());
        let du_jour: Vec<_> = possibles.iter().filter(|p| p.0 == num).collect();
        if du_jour.is_empty() {
            continue;
        }
        let occupe = occupes(&mut cx, s.annee, j).await?;
        for p in du_jour {
            if j == date && p.3 == s.debut {
                continue;
            }
            let ferme = sqlx::query_scalar!(
                r#"SELECT pas_de_cours($1, $2, edt_demi($3)) AS "motif?""#,
                s.classe,
                j,
                p.3
            )
            .fetch_one(&mut *cx)
            .await?;
            if ferme.is_some() {
                continue;
            }
            let libre = !occupe.iter().any(|o| {
                (o.classe == s.classe || o.enseignant == s.enseignant) && chevauche(o, p.3, p.4)
            });
            if !libre
                || empeches(&mut cx, s.annee, j, p.3, p.4)
                    .await?
                    .contains(&s.enseignant)
            {
                continue;
            }
            moments.push(Moment {
                date: j,
                creneau_debut: CreneauId(p.1),
                creneau_fin: p.2.map(CreneauId),
                libelle: format!("{} · {} – {}", jour_court(j), heure(p.3), heure(p.4)),
            });
            if moments.len() >= 12 {
                break;
            }
        }
    }
    Ok(OptionsSeance {
        titre: format!(
            "{} · {} · {}, {} – {}",
            s.matiere_libelle,
            s.classe_nom,
            jour_fr(date),
            heure(s.debut),
            heure(s.fin)
        ),
        remplacants: remplacants.into_iter().map(|r| r.2).collect(),
        moments,
        salles,
    })
}

/// Change une séance pour une date, puis relit l'écran (groupe « changées »).
pub async fn changer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeChangements,
    d: &DemandeChanger,
    le: Date,
) -> Result<EcranChangements, Erreur> {
    modifier_seance(
        pool,
        ctx,
        &DemandeModification {
            seance: d.seance,
            date: d.date,
            changement: d.changement.clone(),
            motif: d.motif.clone(),
            absence: d.absence,
        },
    )
    .await?;
    let fait = match &d.changement {
        Changement::Annulation => {
            "Séance annulée. Les familles sont prévenues selon les règles de l'école."
        }
        Changement::Remplacement { .. } => "Remplaçant noté : il fait aussi l'appel de la classe.",
        Changement::Deplacement { .. } => {
            "Séance déplacée. Les familles sont prévenues selon les règles de l'école."
        }
        Changement::ChangementSalle { .. } => "Salle changée pour ce jour.",
    };
    let mut e = ecran_changements(
        pool,
        ctx,
        &DemandeChangements {
            date: Some(d.date),
            groupe: Some(GroupeChangement::Changees),
            ..vue.clone()
        },
        le,
    )
    .await?;
    e.fait = Some(fait.into());
    Ok(e)
}

/// Retire le changement d'une séance : elle redevient celle de la semaine type.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeChangements,
    modification: ModificationSeanceId,
    le: Date,
) -> Result<EcranChangements, Erreur> {
    retirer_modification(pool, ctx, modification).await?;
    let mut e = ecran_changements(pool, ctx, vue, le).await?;
    e.fait = Some("Changement retiré : la séance redevient celle de l'emploi du temps.".into());
    Ok(e)
}
