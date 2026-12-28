//! « Voir l'emploi du temps » (B19, D-077) : une semaine **datée** (lundi au dernier jour de
//! cours), pour une classe, un enseignant, une salle ou soi. Chaque jour vient de l'emploi du
//! temps de cette date (D-050 point 3) : la version qui vaut ce jour-là, moins les jours sans
//! cours, avec les changements du jour et les séances déplacées vers ce jour. Le moteur rédige.
//! Un enseignant y voit aussi la semaine type que la direction propose, et donne son avis
//! (D106, D-081) : là où il lit déjà son emploi du temps.

use std::collections::BTreeSet;

use domaine::enums::StatutAvis;
use domaine::id::{ClasseId, EnseignantId, SalleId, VersionEmploiDuTempsId};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use super::publication::{etat_avis, jour_et_date};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::enseignants::ma_fiche;
use crate::emploi_du_temps::jour::{EtatSeance, SeanceDuJour, emploi_du_temps_du_jour};
use crate::emploi_du_temps::lecture::{Regard, Vue, regard, semaine};
use crate::emploi_du_temps::{CONSULTER_SIENNES, heure, nom_du_jour};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Voir {
    Classe,
    Enseignant,
    Salle,
    Moi,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeEdt {
    pub voir: Option<Voir>,
    pub classe: Option<ClasseId>,
    pub enseignant: Option<EnseignantId>,
    pub salle: Option<SalleId>,
    /// Un jour de la semaine voulue ; vide : cette semaine.
    pub semaine: Option<Date>,
    /// Une semaine proposée (en consultation), au lieu d'une semaine datée.
    pub proposition: Option<VersionEmploiDuTempsId>,
}

/// Une semaine type soumise à l'avis des enseignants.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Proposition {
    pub version: VersionEmploiDuTempsId,
    /// « Semaine type n° 2, dès le lundi 09/11/2026 ».
    pub libelle: String,
    /// « À vous de donner votre avis », « 1 avis donné ».
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MonAvis {
    pub texte: String,
    pub etat: &'static str,
    pub ton: &'static str,
    pub reponse: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VoirChoix {
    pub voir: Voir,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix {
    pub id: Uuid,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JourEdt {
    pub date: Date,
    /// « Lundi 02/11 ».
    pub libelle: String,
    pub aujourd_hui: bool,
    /// « Pas de cours : Fête de l'indépendance » ; « Pas de cours le matin : … ».
    pub sans_cours: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CaseSeance {
    pub matiere: String,
    /// Selon le regard : l'enseignant (classe), la classe (enseignant, soi), les deux (salle).
    pub detail: String,
    pub salle: Option<String>,
    /// « Annulée », « Remplacée : … remplace … », « Salle changée », « Déplacée au … »,
    /// « Déplacée ici, prévue le … à … » ; vide : prévue.
    pub etat: Option<String>,
    pub ton: &'static str,
    /// Elle n'a pas lieu à cette heure (annulée, partie ailleurs).
    pub barree: bool,
    /// « Motif : … » ; « Activité : … ».
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RangeeEdt {
    /// « 08:00 – 09:00 ».
    pub heures: String,
    /// Une case par jour, dans l'ordre des jours ; vide : rien à cette heure.
    pub cases: Vec<Vec<CaseSeance>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranEdt {
    pub titre: String,
    /// « Semaine du lundi 02/11/2026 au samedi 07/11/2026 ».
    pub resume: String,
    pub voir: Voir,
    pub choix_voir: Vec<VoirChoix>,
    pub classes: Vec<Choix>,
    pub enseignants: Vec<Choix>,
    pub salles: Vec<Choix>,
    pub classe: Option<ClasseId>,
    pub enseignant: Option<EnseignantId>,
    pub salle: Option<SalleId>,
    pub lundi: Date,
    pub precedente: Date,
    pub suivante: Date,
    pub cette_semaine: bool,
    /// « Emploi du temps en vigueur : Semaine type (depuis le 05/10/2026) ».
    pub version: Option<String>,
    /// « 2 changements cette semaine » ; vide : aucun.
    pub changements: Option<String>,
    pub jours: Vec<JourEdt>,
    pub rangees: Vec<RangeeEdt>,
    /// Les semaines proposées à l'avis de la personne.
    pub propositions: Vec<Proposition>,
    /// Celle qu'on regarde ; vide : la semaine datée.
    pub proposition: Option<VersionEmploiDuTempsId>,
    /// Les avis de la personne sur la semaine regardée, avec leur réponse.
    pub avis: Vec<MonAvis>,
    pub vide: Option<String>,
    pub bloque: Option<String>,
}

fn lundi_de(d: Date) -> Date {
    d - Duration::days(i64::from(d.weekday().number_days_from_monday()))
}

pub(crate) fn majuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|p| p.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

pub(crate) fn jour_court(d: Date) -> String {
    format!(
        "{} {:02}/{:02}",
        majuscule(nom_du_jour(i16::from(d.weekday().number_from_monday()))),
        d.day(),
        u8::from(d.month())
    )
}

fn detail(voir: Voir, classe: &str, enseignant: &str) -> String {
    match voir {
        Voir::Classe => enseignant.to_owned(),
        Voir::Enseignant | Voir::Moi => classe.to_owned(),
        Voir::Salle => format!("{classe} · {enseignant}"),
    }
}

/// Les avis d'un enseignant sur une version, du plus ancien au plus récent.
async fn mes_avis(cx: &mut PgConnection, version: Uuid, moi: Uuid) -> Result<Vec<MonAvis>, Erreur> {
    sqlx::query!(
        "SELECT texte, statut, reponse FROM avis_enseignant
          WHERE version_id = $1 AND enseignant_id = $2 AND deleted_at IS NULL
          ORDER BY created_at, id",
        version,
        moi
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|a| {
        let s: StatutAvis = a.statut.parse()?;
        let (etat, ton) = etat_avis(s);
        Ok(MonAvis {
            texte: a.texte,
            etat,
            ton,
            reponse: a.reponse,
        })
    })
    .collect()
}

fn case(s: &SeanceDuJour, voir: Voir) -> CaseSeance {
    let detail = detail(voir, &s.classe, &s.enseignant);
    let (etat, ton, note) = en_clair(s);
    CaseSeance {
        matiere: s.matiere.clone(),
        detail,
        salle: s.salle.clone(),
        etat,
        ton,
        barree: !s.etat.a_lieu(),
        note,
    }
}

/// L'état d'une séance ce jour-là, en clair, avec son ton, et le motif ou l'activité.
pub(crate) fn en_clair(s: &SeanceDuJour) -> (Option<String>, &'static str, Option<String>) {
    let (etat, ton) = match &s.etat {
        EtatSeance::Prevue => (None, "neutre"),
        EtatSeance::Annulee => (Some("Annulée".to_owned()), "alerte"),
        EtatSeance::Remplacee => (
            Some(match &s.enseignant_remplace {
                Some(p) => format!("Remplacée : {} remplace {p}", s.enseignant),
                None => "Remplacée".to_owned(),
            }),
            "attention",
        ),
        EtatSeance::SalleChangee => (Some("Salle changée".to_owned()), "attention"),
        EtatSeance::DeplaceeAilleurs {
            date, heure_debut, ..
        } => (
            Some(format!(
                "Déplacée au {} à {}",
                jour_court(*date).to_lowercase(),
                heure(*heure_debut)
            )),
            "alerte",
        ),
        EtatSeance::DeplaceeIci {
            depuis,
            heure_prevue,
        } => (
            Some(format!(
                "Déplacée ici, prévue le {} à {}",
                jour_court(*depuis).to_lowercase(),
                heure(*heure_prevue)
            )),
            "bon",
        ),
    };
    let note = match (&s.activite, &s.motif) {
        (Some(a), _) if !a.trim().is_empty() => Some(format!("Activité : {a}")),
        (_, Some(m)) if !m.trim().is_empty() => Some(format!("Motif : {m}")),
        _ => None,
    };
    (etat, ton, note)
}

/// L'écran « Voir l'emploi du temps ».
pub async fn ecran_edt(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeEdt,
    le: Date,
) -> Result<EcranEdt, Erreur> {
    let mut cx = pool.acquire().await?;
    let r = regard(&mut cx, ctx).await?;
    let lundi = lundi_de(d.semaine.unwrap_or(le));
    let mut e = EcranEdt {
        titre: "Emploi du temps".into(),
        resume: String::new(),
        voir: Voir::Classe,
        choix_voir: Vec::new(),
        classes: Vec::new(),
        enseignants: Vec::new(),
        salles: Vec::new(),
        classe: None,
        enseignant: None,
        salle: None,
        lundi,
        precedente: lundi - Duration::days(7),
        suivante: lundi + Duration::days(7),
        cette_semaine: lundi == lundi_de(le),
        version: None,
        changements: None,
        jours: Vec::new(),
        rangees: Vec::new(),
        propositions: Vec::new(),
        proposition: None,
        avis: Vec::new(),
        vide: None,
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(e);
    };
    let moi = ma_fiche(&mut cx, ctx).await?;
    let tout = matches!(r, Regard::Tout);

    // Ce que la personne peut regarder (un enseignant : soi et ses classes, D-049 point 6).
    e.classes = sqlx::query!(
        r#"SELECT c.id, c.nom
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND ($3 OR EXISTS (SELECT 1 FROM attribution a WHERE a.classe_id = c.id
                                  AND a.enseignant_id = $4 AND a.deleted_at IS NULL))
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0,
        tout,
        moi.unwrap_or_default()
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| Choix {
        id: c.id,
        libelle: c.nom,
    })
    .collect();
    if tout {
        e.enseignants = sqlx::query!(
            r#"SELECT id, nom, prenom FROM enseignant
                WHERE ecole_id = $1 AND actif AND deleted_at IS NULL
                ORDER BY nom, prenom, id"#,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|t| Choix {
            id: t.id,
            libelle: format!("{} {}", t.nom, t.prenom),
        })
        .collect();
        e.salles = sqlx::query!(
            "SELECT id, nom FROM salle WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY nom, id",
            ctx.ecole_id.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|s| Choix {
            id: s.id,
            libelle: s.nom,
        })
        .collect();
    }
    let mut choix = Vec::new();
    if moi.is_some() {
        choix.push(VoirChoix {
            voir: Voir::Moi,
            libelle: "Mon emploi du temps",
        });
    }
    choix.push(VoirChoix {
        voir: Voir::Classe,
        libelle: "Une classe",
    });
    if tout {
        choix.push(VoirChoix {
            voir: Voir::Enseignant,
            libelle: "Un enseignant",
        });
        if !e.salles.is_empty() {
            choix.push(VoirChoix {
                voir: Voir::Salle,
                libelle: "Une salle",
            });
        }
    }
    let defaut = if moi.is_some() {
        Voir::Moi
    } else {
        Voir::Classe
    };
    e.voir = d
        .voir
        .filter(|v| choix.iter().any(|c| c.voir == *v))
        .unwrap_or(defaut);
    e.choix_voir = choix;
    let premier = |l: &[Choix], voulu: Option<Uuid>| {
        voulu
            .filter(|v| l.iter().any(|c| c.id == *v))
            .or_else(|| l.first().map(|c| c.id))
    };
    let vue = match e.voir {
        Voir::Moi => Some(Vue::Moi),
        Voir::Classe => {
            e.classe = premier(&e.classes, d.classe.map(|c| c.0)).map(ClasseId);
            e.classe.map(Vue::Classe)
        }
        Voir::Enseignant => {
            e.enseignant = premier(&e.enseignants, d.enseignant.map(|c| c.0)).map(EnseignantId);
            e.enseignant.map(Vue::Enseignant)
        }
        Voir::Salle => {
            e.salle = premier(&e.salles, d.salle.map(|c| c.0)).map(SalleId);
            e.salle.map(Vue::Salle)
        }
    };

    // Les semaines que la direction soumet à son avis (D106).
    let consulte = match moi {
        Some(moi)
            if droits::de(&mut cx, ctx)
                .await?
                .exiger(CONSULTER_SIENNES)
                .is_ok() =>
        {
            Some(moi)
        }
        _ => None,
    };
    let mut debut_propose = lundi;
    if let Some(moi) = consulte {
        for v in sqlx::query!(
            r#"SELECT v.id, v.libelle, v.date_debut,
                      (SELECT count(*) FROM avis_enseignant a WHERE a.version_id = v.id
                          AND a.enseignant_id = $3 AND a.deleted_at IS NULL) AS "avis!"
                 FROM version_emploi_du_temps v
                WHERE v.annee_scolaire_id = $1 AND v.ecole_id = $2 AND v.deleted_at IS NULL
                  AND v.statut = 'en_consultation'
                ORDER BY v.date_debut, v.created_at, v.id"#,
            annee.0,
            ctx.ecole_id.0,
            moi
        )
        .fetch_all(&mut *cx)
        .await?
        {
            if d.proposition.is_some_and(|p| p.0 == v.id) {
                e.proposition = d.proposition;
                debut_propose = v.date_debut;
            }
            e.propositions.push(Proposition {
                version: VersionEmploiDuTempsId(v.id),
                libelle: format!("{}, dès le {}", v.libelle, jour_et_date(v.date_debut)),
                detail: match v.avis {
                    0 => "Rien n'est décidé : la regarder et donner votre avis.".into(),
                    n => format!(
                        "Rien n'est décidé. {n} avis donné{}.",
                        if n > 1 { "s" } else { "" }
                    ),
                },
            });
        }
        if let Some(v) = e.proposition {
            e.avis = mes_avis(&mut cx, v.0, moi).await?;
        }
    }

    // Les jours de cours de l'année (sans les jours de repos, D175), dans l'année.
    let a = sqlx::query!(
        r#"SELECT date_debut, date_fin, jours_de_repos FROM annee_scolaire WHERE id = $1"#,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let repos: BTreeSet<i16> = a.jours_de_repos.into_iter().collect();
    let dates: Vec<Date> = (0..7)
        .map(|i| lundi + Duration::days(i))
        .filter(|j| !repos.contains(&i16::from(j.weekday().number_from_monday())))
        .collect();
    if let (Some(version), Some(vue)) = (e.proposition, vue) {
        drop(cx);
        return semaine_proposee(pool, ctx, version, vue, debut_propose, &dates, e).await;
    }
    let dernier = *dates.last().unwrap_or(&lundi);
    e.resume = format!(
        "Semaine du {} {} au {} {}",
        nom_du_jour(1),
        date_fr(lundi),
        nom_du_jour(i16::from(dernier.weekday().number_from_monday())),
        date_fr(dernier)
    );
    let cycle = match e.classe {
        Some(c) => {
            sqlx::query_scalar!("SELECT cycle_id FROM classe WHERE id = $1", c.0)
                .fetch_optional(&mut *cx)
                .await?
        }
        None => None,
    };
    let fermes = sqlx::query!(
        r#"SELECT date_debut, date_fin, demi_journee, libelle FROM jour_sans_cours
            WHERE annee_scolaire_id = $1 AND deleted_at IS NULL
              AND date_fin >= $2 AND date_debut <= $3
              AND (cycle_id IS NULL OR cycle_id = $4)
            -- La plus précise explique le jour, comme pas_de_cours (D-092).
            ORDER BY date_fin - date_debut, cycle_id IS NULL, date_debut, id"#,
        annee.0,
        lundi,
        dernier,
        cycle
    )
    .fetch_all(&mut *cx)
    .await?;
    let versions = sqlx::query!(
        r#"SELECT v.id, v.libelle, v.date_debut FROM version_emploi_du_temps v
             JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
            WHERE v.annee_scolaire_id = $1 AND v.deleted_at IS NULL
              AND v.statut IN ('publiee', 'remplacee')
              AND v.date_debut <= $3 AND coalesce(v.date_fin, y.date_fin) >= $2
            ORDER BY v.date_debut"#,
        annee.0,
        lundi,
        dernier
    )
    .fetch_all(&mut *cx)
    .await?;
    // La réponse à un avis se lit encore une fois la semaine publiée.
    if let (Some(moi), Voir::Moi) = (consulte, e.voir) {
        for v in &versions {
            e.avis.extend(mes_avis(&mut cx, v.id, moi).await?);
        }
    }
    drop(cx);
    e.version = (!versions.is_empty()).then(|| {
        let l: Vec<String> = versions
            .iter()
            .map(|v| format!("{} (depuis le {})", v.libelle, date_fr(v.date_debut)))
            .collect();
        format!("Emploi du temps en vigueur : {}", l.join(", puis "))
    });

    // Chaque jour : l'emploi du temps de cette date.
    let mut par_jour: Vec<Vec<SeanceDuJour>> = Vec::new();
    for j in &dates {
        // Une journée entière fermée l'emporte sur un matin fermé ; sinon, chaque moitié est dite.
        let du_jour: Vec<_> = fermes
            .iter()
            .filter(|f| (f.date_debut..=f.date_fin).contains(j))
            .collect();
        let moitie = |code: &str| {
            du_jour
                .iter()
                .find(|f| f.demi_journee.as_deref() == Some(code))
                .map(|f| f.libelle.as_str())
        };
        let ferme = match (
            du_jour.iter().find(|f| f.demi_journee.is_none()),
            moitie("matin"),
            moitie("apres_midi"),
        ) {
            (Some(f), _, _) => Some(format!("Pas de cours : {}", f.libelle)),
            (None, Some(m), Some(a)) if m == a => Some(format!("Pas de cours : {m}")),
            (None, Some(m), Some(a)) => {
                Some(format!("Pas de cours : {m} (matin), {a} (après-midi)"))
            }
            (None, Some(m), None) => Some(format!("Pas de cours le matin : {m}")),
            (None, None, Some(a)) => Some(format!("Pas de cours l'après-midi : {a}")),
            (None, None, None) => None,
        };
        let dans_l_annee = (a.date_debut..=a.date_fin).contains(j);
        e.jours.push(JourEdt {
            date: *j,
            libelle: jour_court(*j),
            aujourd_hui: *j == le,
            sans_cours: if !dans_l_annee {
                Some("Hors de l'année scolaire".into())
            } else {
                ferme
            },
        });
        par_jour.push(match vue {
            Some(v) if dans_l_annee => emploi_du_temps_du_jour(pool, ctx, annee, *j, v).await?,
            _ => Vec::new(),
        });
    }
    let changes = par_jour
        .iter()
        .flatten()
        .filter(|s| s.etat != EtatSeance::Prevue)
        .count() as i64;
    e.changements = (changes > 0).then(|| {
        format!(
            "{} {} cette semaine",
            crate::accueil::nombre(changes),
            if changes > 1 {
                "changements"
            } else {
                "changement"
            }
        )
    });
    let mut moments: Vec<(Time, Time)> = par_jour
        .iter()
        .flatten()
        .map(|s| (s.heure_debut, s.heure_fin))
        .collect();
    moments.sort();
    moments.dedup();
    e.rangees = moments
        .into_iter()
        .map(|(debut, fin)| RangeeEdt {
            heures: format!("{} – {}", heure(debut), heure(fin)),
            cases: par_jour
                .iter()
                .map(|j| {
                    j.iter()
                        .filter(|s| s.heure_debut == debut && s.heure_fin == fin)
                        .map(|s| case(s, e.voir))
                        .collect()
                })
                .collect(),
        })
        .collect();
    if e.rangees.is_empty() {
        e.vide = Some(if vue.is_none() {
            match e.voir {
                Voir::Classe if !tout => "Vous n'enseignez dans aucune classe cette année.".into(),
                Voir::Classe => "Aucune classe cette année.".into(),
                Voir::Enseignant => "Aucun enseignant enregistré.".into(),
                _ => "Rien à montrer.".into(),
            }
        } else if versions.is_empty() {
            "Aucun emploi du temps publié pour cette semaine.".into()
        } else {
            "Aucune séance cette semaine.".into()
        });
    }
    Ok(e)
}

/// Une semaine proposée : la semaine type telle qu'elle vaudrait, sans dates.
async fn semaine_proposee(
    pool: &PgPool,
    ctx: &Contexte,
    version: VersionEmploiDuTempsId,
    vue: Vue,
    des: Date,
    dates: &[Date],
    mut e: EcranEdt,
) -> Result<EcranEdt, Erreur> {
    let seances = semaine(pool, ctx, version, vue).await?;
    e.resume = format!("Semaine proposée, dès le {}", jour_et_date(des));
    let numero = |d: &Date| i16::from(d.weekday().number_from_monday());
    e.jours = dates
        .iter()
        .map(|d| JourEdt {
            date: *d,
            libelle: majuscule(nom_du_jour(numero(d))),
            aujourd_hui: false,
            sans_cours: None,
        })
        .collect();
    let mut moments: Vec<(Time, Time)> = seances
        .iter()
        .map(|s| (s.heure_debut, s.heure_fin))
        .collect();
    moments.sort();
    moments.dedup();
    e.rangees = moments
        .into_iter()
        .map(|(debut, fin)| RangeeEdt {
            heures: format!("{} – {}", heure(debut), heure(fin)),
            cases: dates
                .iter()
                .map(|d| {
                    seances
                        .iter()
                        .filter(|s| {
                            s.jour == numero(d) && (s.heure_debut, s.heure_fin) == (debut, fin)
                        })
                        .map(|s| CaseSeance {
                            matiere: s.matiere.clone(),
                            detail: detail(e.voir, &s.classe, &s.enseignant),
                            salle: s.salle.clone(),
                            etat: None,
                            ton: "neutre",
                            barree: false,
                            note: None,
                        })
                        .collect()
                })
                .collect(),
        })
        .collect();
    if e.rangees.is_empty() {
        e.vide = Some("Aucun cours dans cette semaine proposée.".into());
    }
    Ok(e)
}
