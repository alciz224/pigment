//! « Indisponibilités » (B23, D-082) : dire quand on ne peut pas enseigner (D103, D-049
//! point 5), pour soi ou, à la direction, pour tous. Une indisponibilité déclarée après la
//! publication ne change pas la semaine : les cours gênés sont montrés à la direction, date
//! par date, jusqu'à ce qu'ils soient réglés (D144).

use std::collections::BTreeMap;

use domaine::id::{EnseignantId, IndisponibiliteId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::macros::time;
use time::{Date, Time};
use uuid::Uuid;

use super::construire::pluriel;
use super::edt::majuscule;
use super::liste::PAR_PAGE;
use super::publication::jour_et_date;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::enseignants::{
    CoursGene, DECLARER_SIENNES, DemandeIndisponibilite, GERER_DISPONIBILITES, cours_genes,
    declarer_indisponibilite, indisponibilites, ma_fiche, retirer_indisponibilite,
};
use crate::emploi_du_temps::{heure, nom_du_jour};

/// La demi-journée du projet (`edt_demi`) : le matin finit à midi.
const MIDI: Time = time!(12:00);
const MINUIT: Time = time!(0:00);
const SOIR: Time = time!(23:59);
/// À partir de tant de fois, mieux vaut une nouvelle semaine que des changements du jour.
const SOUVENT: i64 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeIndisponibilite {
    ARegler,
    EnCours,
    Terminees,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeIndisponibilites {
    /// Vide : celles à régler s'il y en a, sinon celles en cours.
    pub groupe: Option<GroupeIndisponibilite>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentDuJour {
    Journee,
    Matin,
    ApresMidi,
    Heures,
}

/// Ce que l'écran envoie.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Declarer {
    /// Vide : soi-même.
    #[serde(default)]
    pub enseignant: Option<EnseignantId>,
    pub jours: Vec<i16>,
    pub moment: MomentDuJour,
    #[serde(default)]
    pub heure_debut: Option<Time>,
    #[serde(default)]
    pub heure_fin: Option<Time>,
    #[serde(default)]
    pub date_debut: Option<Date>,
    #[serde(default)]
    pub date_fin: Option<Date>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteIndisponibilite {
    pub groupe: GroupeIndisponibilite,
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
pub struct LigneIndisponibilite {
    pub id: IndisponibiliteId,
    /// « Lundi ».
    pub jour: String,
    /// « le matin », « 08:00 – 10:00 ».
    pub heures: String,
    /// « Toute l'année », « Jusqu'au 21/12/2026 ».
    pub periode: String,
    pub commentaire: Option<String>,
    /// « Mathématiques · CM2 A, 08:00 – 09:00 : dès le lundi 09/11/2026, 23 fois ».
    pub genes: Vec<String>,
    /// La première date à régler, à ouvrir dans « Changements du jour ».
    pub a_regler_le: Option<Date>,
    pub conseil: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BlocEnseignant {
    pub nom: String,
    pub lignes: Vec<LigneIndisponibilite>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranIndisponibilites {
    pub titre: &'static str,
    pub resume: String,
    /// La direction voit tout le monde ; un enseignant, les siennes.
    pub direction: bool,
    pub cartes: Vec<CarteIndisponibilite>,
    pub enseignants: Vec<Choix<EnseignantId>>,
    pub jours: Vec<Choix<i16>>,
    pub moments: Vec<Choix<MomentDuJour>>,
    pub blocs: Vec<BlocEnseignant>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub a_savoir: Option<String>,
    pub bloque: Option<&'static str>,
}

fn en_heures(debut: Time, fin: Time) -> String {
    let soir = fin >= SOIR;
    if debut == MINUIT && soir {
        "toute la journée".into()
    } else if debut == MINUIT && fin == MIDI {
        "le matin".into()
    } else if debut == MIDI && soir {
        "l'après-midi".into()
    } else {
        format!("{} – {}", heure(debut), heure(fin))
    }
}

fn en_periode(debut: Option<Date>, fin: Option<Date>) -> String {
    match (debut, fin) {
        (None, None) => "Toute l'année".into(),
        (Some(d), Some(f)) if d == f => format!("Le {} seulement", date_fr(d)),
        (Some(d), Some(f)) => format!("Du {} au {}", date_fr(d), date_fr(f)),
        (Some(d), None) => format!("Dès le {}", date_fr(d)),
        (None, Some(f)) => format!("Jusqu'au {}", date_fr(f)),
    }
}

fn en_gene(g: &CoursGene) -> String {
    let ou = format!(
        "{} · {}, {} – {}",
        g.matiere,
        g.classe,
        heure(g.debut),
        heure(g.fin)
    );
    if g.fois > 1 {
        format!(
            "{ou} : {} fois dès le {}",
            nombre(g.fois),
            jour_et_date(g.date)
        )
    } else {
        format!("{ou} : le {}", jour_et_date(g.date))
    }
}

fn les_jours(jours: &[i16]) -> String {
    let noms: Vec<&str> = jours.iter().map(|&j| nom_du_jour(j)).collect();
    match noms.split_last() {
        Some((d, [])) => (*d).to_owned(),
        Some((d, l)) => format!("{} et {d}", l.join(", ")),
        None => String::new(),
    }
}

pub async fn ecran_indisponibilites(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeIndisponibilites,
    le: Date,
) -> Result<EcranIndisponibilites, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    let direction = droits.exiger(GERER_DISPONIBILITES).is_ok();
    if !direction {
        droits.exiger(DECLARER_SIENNES)?;
    }
    let moi = ma_fiche(&mut cx, ctx).await?;
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| direction && !c.is_empty());
    let mut e = EcranIndisponibilites {
        titre: "Indisponibilités",
        resume: String::new(),
        direction,
        cartes: Vec::new(),
        enseignants: Vec::new(),
        jours: Vec::new(),
        moments: [
            (MomentDuJour::Journee, "Toute la journée"),
            (MomentDuJour::Matin, "Le matin"),
            (MomentDuJour::ApresMidi, "L'après-midi"),
            (MomentDuJour::Heures, "À certaines heures"),
        ]
        .map(|(valeur, l)| Choix {
            valeur,
            libelle: l.into(),
        })
        .into(),
        blocs: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: cle.is_some(),
        fait: None,
        a_savoir: None,
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    if !direction && moi.is_none() {
        e.bloque = Some(
            "Ce compte n'est pas relié à une fiche d'enseignant : demander à la direction de le faire.",
        );
        return Ok(e);
    }
    let repos = sqlx::query_scalar!(
        "SELECT jours_de_repos FROM annee_scolaire WHERE id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    e.jours = (1..=7)
        .filter(|j| !repos.contains(j))
        .map(|j| Choix {
            valeur: j,
            libelle: majuscule(nom_du_jour(j)),
        })
        .collect();
    if direction {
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
    let seul = if direction { None } else { moi };
    let mut genes: BTreeMap<Uuid, Vec<CoursGene>> = BTreeMap::new();
    for g in cours_genes(&mut cx, annee.0, seul, le).await? {
        genes.entry(g.indisponibilite).or_default().push(g);
    }
    drop(cx);

    let toutes: Vec<_> = indisponibilites(pool, ctx, annee)
        .await?
        .into_iter()
        .filter(|i| seul.is_none_or(|s| s == i.enseignant.0))
        .filter(|i| {
            cle.as_ref()
                .is_none_or(|c| cle_de_comparaison(&i.nom).contains(c.as_str()))
        })
        .collect();
    let groupe_de = |i: &crate::emploi_du_temps::enseignants::IndisponibiliteVue| {
        if i.date_fin.is_some_and(|f| f < le) {
            GroupeIndisponibilite::Terminees
        } else if genes.contains_key(&i.id.0) {
            GroupeIndisponibilite::ARegler
        } else {
            GroupeIndisponibilite::EnCours
        }
    };
    let (mut regler, mut cours, mut finies) = (0usize, 0usize, 0usize);
    for i in &toutes {
        match groupe_de(i) {
            GroupeIndisponibilite::ARegler => {
                regler += 1;
                cours += 1;
            }
            GroupeIndisponibilite::EnCours => cours += 1,
            GroupeIndisponibilite::Terminees => finies += 1,
        }
    }
    let groupe = match d.groupe {
        Some(g) if direction => g,
        None if direction && regler > 0 => GroupeIndisponibilite::ARegler,
        _ => GroupeIndisponibilite::EnCours,
    };
    if direction {
        let carte = |g, titre, n: usize, detail, ton| CarteIndisponibilite {
            groupe: g,
            titre,
            nombre: nombre(n as i64),
            detail,
            ton,
            actif: g == groupe,
        };
        e.cartes = vec![
            carte(
                GroupeIndisponibilite::ARegler,
                "À régler",
                regler,
                "un cours est prévu à ces heures",
                if regler == 0 { "bon" } else { "alerte" },
            ),
            carte(
                GroupeIndisponibilite::EnCours,
                "En cours",
                cours,
                "et à venir",
                "neutre",
            ),
            carte(
                GroupeIndisponibilite::Terminees,
                "Terminées",
                finies,
                "dates passées",
                "neutre",
            ),
        ];
    }
    e.resume = match (direction, cours, regler) {
        (_, 0, _) if cle.is_none() => "Aucune indisponibilité notée".into(),
        (true, _, 0) => format!(
            "{} · rien à régler",
            pluriel(cours, "indisponibilité", "indisponibilités")
        ),
        (true, _, _) => format!(
            "{} · {} à régler",
            pluriel(cours, "indisponibilité", "indisponibilités"),
            nombre(regler as i64)
        ),
        (false, _, _) => "Les heures où vous ne pouvez pas enseigner ici".into(),
    };

    // Un bloc par enseignant (l'ordre des noms vient de la lecture).
    let mut blocs: Vec<(EnseignantId, BlocEnseignant)> = Vec::new();
    for i in toutes {
        let g = groupe_de(&i);
        let garde = match groupe {
            GroupeIndisponibilite::EnCours => g != GroupeIndisponibilite::Terminees,
            x => g == x,
        };
        if !garde {
            continue;
        }
        let de_lui = genes.get(&i.id.0).cloned().unwrap_or_default();
        let ligne = LigneIndisponibilite {
            id: i.id,
            jour: majuscule(nom_du_jour(i.jour)),
            heures: en_heures(i.heure_debut, i.heure_fin),
            periode: en_periode(i.date_debut, i.date_fin),
            commentaire: i.commentaire,
            a_regler_le: de_lui.first().map(|g| g.date).filter(|_| direction),
            conseil: (direction && de_lui.iter().any(|g| g.fois >= SOUVENT)).then_some(
                "Cela revient souvent : mieux vaut publier une nouvelle semaine depuis « Construire l'emploi du temps ».",
            ),
            genes: de_lui.iter().map(en_gene).collect(),
        };
        match blocs.last_mut() {
            Some((t, b)) if *t == i.enseignant => b.lignes.push(ligne),
            _ => blocs.push((
                i.enseignant,
                BlocEnseignant {
                    nom: i.nom,
                    lignes: vec![ligne],
                },
            )),
        }
    }
    let n = blocs.len();
    e.pages = n.div_ceil(PAR_PAGE).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    let debut = (e.page - 1) * PAR_PAGE;
    e.blocs = blocs
        .into_iter()
        .skip(debut)
        .take(PAR_PAGE)
        .map(|(_, b)| b)
        .collect();
    if n == 0 {
        e.vide = Some(match groupe {
            _ if e.filtre => "Aucun enseignant ne correspond à cette recherche.",
            _ if !direction => "Rien de noté : la direction peut vous donner cours à toute heure.",
            GroupeIndisponibilite::ARegler => {
                "Rien à régler : aucun cours ne tombe sur une indisponibilité."
            }
            GroupeIndisponibilite::EnCours => {
                "Rien de noté : les enseignants peuvent avoir cours à toute heure."
            }
            GroupeIndisponibilite::Terminees => "Aucune indisponibilité terminée.",
        });
    } else if direction {
        e.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + e.blocs.len(),
            pluriel(n, "enseignant", "enseignants")
        );
    }
    Ok(e)
}

/// Note une indisponibilité, puis relit l'écran ; dit les cours publiés qu'elle gêne.
pub async fn declarer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeIndisponibilites,
    d: &Declarer,
    le: Date,
) -> Result<EcranIndisponibilites, Erreur> {
    let (heure_debut, heure_fin) = match d.moment {
        MomentDuJour::Journee => (MINUIT, SOIR),
        MomentDuJour::Matin => (MINUIT, MIDI),
        MomentDuJour::ApresMidi => (MIDI, SOIR),
        MomentDuJour::Heures => d.heure_debut.zip(d.heure_fin).ok_or_else(|| {
            Erreur::validation(
                "HEURES_REQUISES",
                "Donner l'heure de début et l'heure de fin.",
            )
        })?,
    };
    let mut cx = pool.acquire().await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Err(Erreur::Introuvable {
            entite: "année scolaire",
        });
    };
    drop(cx);
    let fait = declarer_indisponibilite(
        pool,
        ctx,
        &DemandeIndisponibilite {
            annee,
            enseignant: d.enseignant,
            jours: d.jours.clone(),
            heure_debut,
            heure_fin,
            date_debut: d.date_debut,
            date_fin: d.date_fin,
            commentaire: d.commentaire.clone(),
        },
    )
    .await?;
    let mut cx = pool.acquire().await?;
    let n = cours_genes(&mut cx, annee.0, None, le)
        .await?
        .iter()
        .filter(|g| fait.ids.iter().any(|i| i.0 == g.indisponibilite))
        .count();
    drop(cx);
    // Montrer ce qui vient d'être noté, même si l'écran était sur un autre groupe.
    let vue = DemandeIndisponibilites {
        groupe: Some(GroupeIndisponibilite::EnCours),
        ..vue.clone()
    };
    let mut e = ecran_indisponibilites(pool, ctx, &vue, le).await?;
    e.fait = Some(match (fait.ids.is_empty(), fait.deja.is_empty()) {
        (true, _) => "C'était déjà noté : rien n'a changé.".into(),
        (false, true) => "C'est noté.".into(),
        (false, false) => format!("C'est noté. Déjà noté avant : {}.", les_jours(&fait.deja)),
    });
    if n > 0 {
        let cours = if n > 1 {
            format!("{} cours de l'emploi du temps tombent", nombre(n as i64))
        } else {
            "Un cours de l'emploi du temps tombe".to_owned()
        };
        e.a_savoir = Some(if e.direction {
            format!("{cours} à ces heures : à régler.")
        } else {
            format!(
                "{cours} à ces heures. Rien ne change tout de suite : la direction le voit et s'en occupe."
            )
        });
    }
    Ok(e)
}

/// Retire une indisponibilité (tracé), puis relit l'écran.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeIndisponibilites,
    id: IndisponibiliteId,
    le: Date,
) -> Result<EcranIndisponibilites, Erreur> {
    retirer_indisponibilite(pool, ctx, id).await?;
    let mut e = ecran_indisponibilites(pool, ctx, vue, le).await?;
    e.fait = Some("Indisponibilité retirée.".into());
    Ok(e)
}
