//! « Réinscriptions » (B30, D-089) : les élèves de l'an dernier, au niveau que leur décision
//! donne (D34) ; l'école coche ceux dont la famille revient. La classe vient ensuite, à la
//! répartition (D96). Une dette peut bloquer (D143) ; elle se règle ou se déroge.

use std::collections::BTreeMap;

use domaine::enums::{DecisionFinAnnee, Sexe, StatutInscription};
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::bulletins::Suite;
use super::conduite::ClasseChoix;
use super::fin_annee::SerieChoix;
use super::impayes::AnneeChoix;
use super::liste::PAR_PAGE;
use super::moyennes::pluriel;
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::examens::nationaux::SAISIR;
use crate::finances::impayes::{Blocage, reinscriptions_bloquees};
use crate::scolarite::reinscription::{
    AnneeOuverte, ChoixReinscription, annees_ouvertes, annuler_reinscription, precedente,
    reinscrire_choix,
};

/// Une classe entière tient sur une page : « Tout cocher » la prend toute.
const PAR_CLASSE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeReinscription {
    #[default]
    Tous,
    AReinscrire,
    Reinscrits,
    /// Une dette d'une année passée bloque (D143).
    Bloques,
    /// Sans décision, ou en attente de l'examen.
    PasEncore,
    /// Fin de la scolarité, ou un cycle que l'école n'a pas.
    Quittent,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueReinscription {
    /// L'année où l'on réinscrit.
    pub annee: Option<AnneeScolaireId>,
    /// La classe de l'an dernier ; vide : toute l'école.
    pub classe: Option<ClasseId>,
    pub groupe: Option<GroupeReinscription>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteReinscription {
    pub groupe: GroupeReinscription,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneReinscription {
    /// L'inscription de l'an dernier (jamais montrée).
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « CM1 A · 2026-0001 ».
    pub detail: String,
    /// « Passe en CM2 », « Réinscrite en CM2 », « Doit 200 000 GNF ».
    pub etat: String,
    pub ton: &'static str,
    /// Ce qu'il faut savoir ou faire, une phrase par ligne.
    pub signaux: Vec<String>,
    pub cochable: bool,
    /// Ce que l'on renvoie en cochant.
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub series: Vec<SerieChoix>,
    /// Où se règle l'argent : la dette de l'ancienne année, ou les frais de la nouvelle.
    pub encaisser: Option<InscriptionId>,
    pub bloque: bool,
    /// La nouvelle inscription, si on peut encore l'annuler.
    pub annulable: Option<InscriptionId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranReinscription {
    pub titre: String,
    pub resume: String,
    pub annees: Vec<AnneeChoix>,
    pub annee: Option<AnneeScolaireId>,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    /// « Toutes les classes de 2026-2027 ».
    pub toutes: String,
    pub nature: String,
    /// Des élèves attendent une décision : où la prendre.
    pub decisions: Option<Conseil>,
    pub cartes: Vec<CarteReinscription>,
    pub lignes: Vec<LigneReinscription>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub bloque: Option<String>,
    pub ouvrir_annee: Option<Suite>,
    pub fait: Option<String>,
    /// Les élèves qui n'ont pas pu l'être, avec la raison, et les avertissements.
    pub refus: Vec<String>,
    pub repartir: Option<Suite>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Conseil {
    pub phrase: String,
    pub suite: Suite,
}

/// La date d'arrivée, demandée seulement quand l'année a commencé.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Arrivee {
    pub date: Date,
    pub debut: Date,
    pub fin: Date,
    pub aide: &'static str,
}

/// Ce que le geste fera, dit avant.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ApercuReinscription {
    pub titre: String,
    pub a_savoir: Vec<String>,
    pub arrivee: Option<Arrivee>,
    pub bouton: String,
}

// --- Lecture ----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Etat {
    AReinscrire,
    Reinscrit,
    Bloque(Blocage),
    SansDecision,
    AttendExamen,
    FinDeScolarite,
    SansCycle,
}

impl Etat {
    fn groupe(&self) -> GroupeReinscription {
        match self {
            Etat::AReinscrire => GroupeReinscription::AReinscrire,
            Etat::Reinscrit => GroupeReinscription::Reinscrits,
            Etat::Bloque(_) => GroupeReinscription::Bloques,
            Etat::SansDecision | Etat::AttendExamen => GroupeReinscription::PasEncore,
            Etat::FinDeScolarite | Etat::SansCycle => GroupeReinscription::Quittent,
        }
    }
}

struct Nouvelle {
    id: Uuid,
    inscrit: bool,
    niveau: String,
    niveau_libelle: String,
    classe: Option<String>,
    sortie: Option<Date>,
}

struct Eleve {
    inscription: Uuid,
    eleve: Uuid,
    nom: String,
    cle: String,
    fille: bool,
    matricule: Option<String>,
    classe: Option<Uuid>,
    classe_nom: Option<String>,
    decision: Option<DecisionFinAnnee>,
    niveau: Option<String>,
    niveau_libelle: String,
    serie: Option<String>,
    nouvelle: Option<Nouvelle>,
    etat: Etat,
}

impl Eleve {
    /// La décision a changé depuis la réinscription, ou l'école a choisi un autre niveau.
    fn desaccord(&self) -> bool {
        self.etat == Etat::Reinscrit
            && self
                .nouvelle
                .as_ref()
                .is_some_and(|n| match (self.decision, &self.niveau) {
                    (Some(DecisionFinAnnee::EnAttenteExamen), _) => true,
                    (Some(_), Some(voulu)) => *voulu != n.niveau,
                    _ => false,
                })
    }
}

/// Les élèves inscrits à la fin de l'année d'avant, avec ce qu'ils deviennent.
async fn eleves(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    avant: Uuid,
) -> Result<Vec<Eleve>, Erreur> {
    let mut v = Vec::new();
    let mut attendus = Vec::new();
    for r in sqlx::query!(
        r#"SELECT i.id, i.eleve_id, e.nom, e.prenom, e.sexe, e.nom_recherche, i.suffixe_homonyme,
                  m.matricule AS "matricule?", i.classe_id, c.nom AS "classe?",
                  d.decision AS "decision?", n.code AS "niveau?", n.libelle AS "niveau_libelle?",
                  s.code AS "serie?",
                  EXISTS (SELECT 1 FROM ecole_cycle ec
                           WHERE ec.ecole_id = i.ecole_id AND ec.cycle_id = n.cycle_id
                             AND ec.deleted_at IS NULL) AS "propose!",
                  x.id AS "x_id?", x.statut AS "x_statut?", x.date_sortie AS "x_sortie?",
                  x.code AS "x_niveau?", x.libelle AS "x_libelle?", x.classe AS "x_classe?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN niveau ni ON ni.id = i.niveau_id
             JOIN cycle y ON y.id = ni.cycle_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
             LEFT JOIN serie s ON s.id = d.serie_suivante_id
             LEFT JOIN (
                 SELECT DISTINCT ON (j.eleve_id) j.eleve_id, j.id, j.statut, j.date_sortie,
                        nj.code, nj.libelle, cj.nom AS classe
                   FROM inscription j JOIN niveau nj ON nj.id = j.niveau_id
                   LEFT JOIN classe cj ON cj.id = j.classe_id
                  WHERE j.annee_scolaire_id = $3 AND j.ecole_id = $1 AND j.deleted_at IS NULL
                  ORDER BY j.eleve_id, (j.statut = 'inscrit') DESC, j.date_entree DESC
             ) x ON x.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY y.ordre, ni.ordre, c.nom, e.nom_recherche, e.prenom, i.id"#,
        ctx.ecole_id.0,
        avant,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let decision: Option<DecisionFinAnnee> = r.decision.map(|d| d.parse()).transpose()?;
        let nouvelle = match (r.x_id, r.x_niveau, r.x_libelle) {
            (Some(id), Some(niveau), Some(niveau_libelle)) => Some(Nouvelle {
                id,
                inscrit: r.x_statut.as_deref() == Some(StatutInscription::Inscrit.as_str()),
                niveau,
                niveau_libelle,
                classe: r.x_classe,
                sortie: r.x_sortie,
            }),
            _ => None,
        };
        let etat = if nouvelle.as_ref().is_some_and(|n| n.inscrit) {
            Etat::Reinscrit
        } else {
            match (decision, &r.niveau) {
                (None, _) => Etat::SansDecision,
                (Some(DecisionFinAnnee::EnAttenteExamen), _) => Etat::AttendExamen,
                (Some(_), None) => Etat::FinDeScolarite,
                (Some(_), Some(_)) if !r.propose => Etat::SansCycle,
                _ => Etat::AReinscrire,
            }
        };
        if etat == Etat::AReinscrire {
            attendus.push(r.eleve_id);
        }
        v.push(Eleve {
            inscription: r.id,
            eleve: r.eleve_id,
            nom: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            cle: format!(
                "{} {}",
                cle_de_comparaison(&format!("{} {} {}", r.nom, r.prenom, r.nom)),
                cle_de_comparaison(r.matricule.as_deref().unwrap_or_default())
            ),
            fille: r.sexe == Sexe::Feminin.as_str(),
            matricule: r.matricule,
            classe: r.classe_id,
            classe_nom: r.classe,
            decision,
            niveau: r.niveau,
            niveau_libelle: r.niveau_libelle.unwrap_or_default(),
            serie: r.serie,
            nouvelle,
            etat,
        });
    }
    // La même condition que le refus d'`inscrire` (D143).
    let bloques = reinscriptions_bloquees(cx, ctx, &attendus, annee.0).await?;
    for e in &mut v {
        if e.etat == Etat::AReinscrire
            && let Some(b) = bloques.get(&e.eleve)
        {
            e.etat = Etat::Bloque(*b);
        }
    }
    Ok(v)
}

/// Les séries de chaque niveau qui en a, par le code du niveau.
async fn series(cx: &mut PgConnection) -> Result<BTreeMap<String, Vec<SerieChoix>>, Erreur> {
    let mut v: BTreeMap<String, Vec<SerieChoix>> = BTreeMap::new();
    for r in sqlx::query!(
        "SELECT n.code AS niveau, s.code, s.libelle
           FROM niveau_serie ns JOIN niveau n ON n.id = ns.niveau_id JOIN serie s ON s.id = ns.serie_id
          WHERE ns.deleted_at IS NULL AND s.actif AND s.deleted_at IS NULL
          ORDER BY n.code, s.libelle"
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.entry(r.niveau).or_default().push(SerieChoix {
            code: r.code,
            libelle: r.libelle,
        });
    }
    Ok(v)
}

fn verbe(redouble: bool, niveau: &str) -> String {
    if redouble {
        format!("Redouble en {niveau}")
    } else {
        format!("Passe en {niveau}")
    }
}

fn ligne(e: &Eleve, series: &BTreeMap<String, Vec<SerieChoix>>) -> LigneReinscription {
    let accord = |m: &str| format!("{m}{}", if e.fille { "e" } else { "" });
    let suite = verbe(
        e.decision == Some(DecisionFinAnnee::Redouble),
        &e.niveau_libelle,
    );
    let mut signaux = Vec::new();
    let (etat, ton) = match &e.etat {
        Etat::AReinscrire => (suite, "neutre"),
        Etat::Reinscrit => {
            let n = e.nouvelle.as_ref().expect("réinscrit");
            let mut t = format!("{} en {}", accord("Réinscrit"), n.niveau_libelle);
            if let Some(c) = &n.classe {
                t = format!("{} · {c}", accord("Réinscrit"));
            }
            (t, "bon")
        }
        Etat::Bloque(b) => {
            signaux.push(format!(
                "{suite} une fois la dette réglée, ou avec une dérogation dans Impayés."
            ));
            (format!("Doit {}", gnf(b.restant)), "alerte")
        }
        Etat::SansDecision => ("Sans décision".into(), "attention"),
        Etat::AttendExamen => ("Attend l'examen".into(), "info"),
        Etat::FinDeScolarite => ("Fin de la scolarité".into(), "neutre"),
        Etat::SansCycle => {
            signaux.push(format!(
                "{} en {}, que l'école n'a pas.",
                accord("Admis"),
                e.niveau_libelle
            ));
            ("Change d'école".into(), "neutre")
        }
    };
    let cochable = e.etat == Etat::AReinscrire;
    if cochable && let Some(n) = e.nouvelle.as_ref().filter(|n| !n.inscrit) {
        signaux.push(match n.sortie {
            Some(d) => format!(
                "Déjà {}, puis {} le {}.",
                accord("réinscrit"),
                accord("parti"),
                date_fr(d)
            ),
            None => format!("Déjà {}, puis {}.", accord("réinscrit"), accord("parti")),
        });
    }
    if e.desaccord() {
        signaux.push(if e.decision == Some(DecisionFinAnnee::EnAttenteExamen) {
            "Attend encore le résultat de son examen.".into()
        } else {
            format!(
                "Sa décision dit : {}. Annuler cette réinscription pour la refaire.",
                suite_minuscule(e)
            )
        });
    }
    let series = if cochable {
        e.niveau
            .as_ref()
            .and_then(|n| series.get(n))
            .cloned()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let nouvelle = e
        .nouvelle
        .as_ref()
        .filter(|n| n.inscrit)
        .map(|n| InscriptionId(n.id));
    LigneReinscription {
        inscription: InscriptionId(e.inscription),
        eleve: EleveId(e.eleve),
        nom_affiche: e.nom.clone(),
        detail: [
            Some(e.classe_nom.clone().unwrap_or_else(|| "Sans classe".into())),
            e.matricule.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · "),
        etat,
        ton,
        signaux,
        cochable,
        niveau: e.niveau.clone().filter(|_| cochable),
        serie: e.serie.clone().filter(|_| cochable),
        series,
        encaisser: match &e.etat {
            Etat::Bloque(b) => Some(InscriptionId(b.inscription)),
            _ => nouvelle,
        },
        bloque: matches!(e.etat, Etat::Bloque(_)),
        annulable: nouvelle,
    }
}

fn suite_minuscule(e: &Eleve) -> String {
    let t = verbe(
        e.decision == Some(DecisionFinAnnee::Redouble),
        &e.niveau_libelle,
    );
    let mut c = t.chars();
    c.next()
        .map(|p| p.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

fn choisie(annees: &[AnneeOuverte], voulue: Option<AnneeScolaireId>) -> Option<&AnneeOuverte> {
    voulue
        .and_then(|a| annees.iter().find(|x| x.id == a))
        .or(annees.first())
}

/// L'écran des réinscriptions. `eleve.gerer`.
pub async fn ecran_reinscription(
    pool: &PgPool,
    ctx: &Contexte,
    d: &VueReinscription,
) -> Result<EcranReinscription, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    droits.exiger("eleve.gerer")?;
    let peut_repartir = droits.exiger("repartition.gerer").is_ok();
    let texte = cle_de_comparaison(d.texte.as_deref().unwrap_or_default());
    let mut groupe = d.groupe.unwrap_or_default();
    let mut e = EcranReinscription {
        titre: "Réinscriptions".into(),
        resume: String::new(),
        annees: Vec::new(),
        annee: None,
        classes: Vec::new(),
        classe: None,
        toutes: String::new(),
        nature: String::new(),
        decisions: None,
        cartes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: false,
        bloque: None,
        ouvrir_annee: None,
        fait: None,
        refus: Vec::new(),
        repartir: None,
    };
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?.map(|t| t.0);
    let annees = annees_ouvertes(&mut cx, ctx).await?;
    let Some(annee) = choisie(&annees, d.annee) else {
        e.bloque = Some(
            if travail.is_some() {
                "Pas encore d'année suivante : l'ouvrir pour réinscrire les élèves. L'année en \
                 cours continue pendant ce temps."
            } else {
                "Ouvrir l'année scolaire pour réinscrire les élèves."
            }
            .into(),
        );
        e.ouvrir_annee = Some(Suite {
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        });
        return Ok(e);
    };
    e.titre = format!("Réinscriptions · {}", annee.libelle);
    e.annee = Some(annee.id);
    e.annees = annees
        .iter()
        .map(|a| AnneeChoix {
            annee: a.id,
            libelle: a.libelle.clone(),
            choisie: a.id == annee.id,
        })
        .collect();
    let avant = precedente(&mut cx, ctx, annee.id)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "année précédente",
        })?;
    let avant_libelle = sqlx::query_scalar!(
        "SELECT a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $1",
        avant
    )
    .fetch_one(&mut *cx)
    .await?;
    e.toutes = format!("Toutes les classes de {avant_libelle}");
    let tous = eleves(&mut cx, ctx, annee.id, avant).await?;
    let series = series(&mut cx).await?;
    // Les classes de l'an dernier, et ce qu'il y reste à réinscrire.
    let mut restants: BTreeMap<Uuid, usize> = BTreeMap::new();
    for x in &tous {
        if let Some(c) = x.classe {
            *restants.entry(c).or_default() += usize::from(x.etat == Etat::AReinscrire);
        }
    }
    e.classes = sqlx::query!(
        r#"SELECT c.id, c.nom, y.libelle || ' · ' || v.libelle AS "groupe!"
             FROM classe c JOIN cycle y ON y.id = c.cycle_id JOIN niveau v ON v.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY y.ordre, v.ordre, c.nom, c.id"#,
        ctx.ecole_id.0,
        avant
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .filter_map(|c| {
        restants.get(&c.id).map(|n| ClasseChoix {
            classe: ClasseId(c.id),
            libelle: match n {
                0 => c.nom,
                n => format!("{} · {n} à réinscrire", c.nom),
            },
            groupe: c.groupe,
        })
    })
    .collect();
    e.classe = d
        .classe
        .filter(|c| e.classes.iter().any(|x| x.classe == *c));
    let faits = tous.iter().filter(|x| x.etat == Etat::Reinscrit).count();
    e.resume = format!(
        "{} sur {}",
        pluriel(faits, "élève réinscrit", "élèves réinscrits"),
        nombre(tous.len() as i64)
    );
    if tous.is_empty() {
        e.vide = Some(format!("Aucun élève inscrit en {avant_libelle}."));
        return Ok(e);
    }
    let du_cadre: Vec<&Eleve> = tous
        .iter()
        .filter(|x| e.classe.is_none_or(|c| x.classe == Some(c.0)))
        .collect();
    let combien = |g: GroupeReinscription| {
        du_cadre
            .iter()
            .filter(|x| g == GroupeReinscription::Tous || x.etat.groupe() == g)
            .count()
    };
    // Une carte vidée disparaît : on revient à tous les élèves.
    let toujours = |g| {
        matches!(
            g,
            GroupeReinscription::Tous
                | GroupeReinscription::AReinscrire
                | GroupeReinscription::Reinscrits
        )
    };
    if !toujours(groupe) && combien(groupe) == 0 {
        groupe = GroupeReinscription::Tous;
    }
    for (g, titre, detail, ton) in [
        (
            GroupeReinscription::Tous,
            "Élèves",
            format!("en {avant_libelle}").as_str(),
            "neutre",
        ),
        (
            GroupeReinscription::AReinscrire,
            "À réinscrire",
            "à cocher",
            "attention",
        ),
        (
            GroupeReinscription::Reinscrits,
            "Réinscrits",
            "c'est fait",
            "bon",
        ),
        (
            GroupeReinscription::Bloques,
            "Bloqués",
            "une dette à régler",
            "alerte",
        ),
        (
            GroupeReinscription::PasEncore,
            "Pas encore",
            "on attend encore",
            "neutre",
        ),
        (
            GroupeReinscription::Quittent,
            "Quittent",
            "fin de cycle",
            "neutre",
        ),
    ] {
        let n = combien(g);
        if n == 0 && !toujours(g) {
            continue;
        }
        e.cartes.push(CarteReinscription {
            groupe: g,
            titre,
            nombre: nombre(n as i64),
            detail: detail.to_owned(),
            ton: if n == 0 { "neutre" } else { ton },
            actif: g == groupe,
        });
    }
    let reste = combien(GroupeReinscription::AReinscrire);
    if reste > 0 {
        e.nature = "Cochez les élèves dont la famille revient. La classe se choisit ensuite, à la \
                    répartition."
            .into();
    }
    let (sans, attendent) = (
        du_cadre
            .iter()
            .filter(|x| x.etat == Etat::SansDecision)
            .count(),
        du_cadre
            .iter()
            .filter(|x| x.etat == Etat::AttendExamen)
            .count(),
    );
    if sans + attendent > 0 {
        let mut phrases = Vec::new();
        if sans > 0 {
            phrases.push(format!(
                "{} de fin d'année.",
                pluriel(
                    sans,
                    "élève attend encore sa décision",
                    "élèves attendent encore leur décision"
                )
            ));
        }
        if attendent > 0 {
            phrases.push(format!(
                "{} le résultat de l'examen.",
                pluriel(attendent, "élève attend", "élèves attendent")
            ));
        }
        e.decisions = Some(Conseil {
            phrase: phrases.join(" "),
            // Seul l'examen manque : son résultat se recopie, il ne se décide pas (D-106).
            suite: if sans == 0 && droits.exiger(SAISIR).is_ok() {
                Suite {
                    ecran: "notes.examens_nationaux",
                    bouton: "Résultats d'examens",
                }
            } else {
                Suite {
                    ecran: "notes.fin_d_annee",
                    bouton: "Décider",
                }
            },
        });
    }
    e.filtre = groupe != GroupeReinscription::Tous || !texte.is_empty() || e.classe.is_some();
    let choisis: Vec<&Eleve> = du_cadre
        .iter()
        .copied()
        .filter(|x| {
            (groupe == GroupeReinscription::Tous || x.etat.groupe() == groupe)
                && (texte.is_empty() || x.cle.contains(&texte))
        })
        .collect();
    let par_page = if e.classe.is_some() {
        PAR_CLASSE
    } else {
        PAR_PAGE
    };
    e.pages = choisis.len().div_ceil(par_page).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = if choisis.len() == du_cadre.len() {
        pluriel(choisis.len(), "élève", "élèves")
    } else {
        format!(
            "{} sur {}",
            nombre(choisis.len() as i64),
            pluriel(du_cadre.len(), "élève", "élèves")
        )
    };
    if choisis.is_empty() {
        e.vide = Some(
            if !texte.is_empty() {
                "Aucun élève à ce nom dans cette liste."
            } else if groupe == GroupeReinscription::AReinscrire {
                "Plus personne à réinscrire ici."
            } else if groupe == GroupeReinscription::Reinscrits {
                "Personne n'est encore réinscrit."
            } else {
                "Aucun élève ici."
            }
            .into(),
        );
    }
    e.lignes = choisis
        .into_iter()
        .skip((e.page - 1) * par_page)
        .take(par_page)
        .map(|x| ligne(x, &series))
        .collect();
    // La répartition travaille sur l'année de travail : pas avant la clôture de l'ancienne.
    if peut_repartir && travail == Some(annee.id) {
        e.repartir = Some(Suite {
            ecran: "eleves.classes",
            bouton: "Répartir dans les classes",
        });
    }
    Ok(e)
}

// --- Agir -------------------------------------------------------------------------------------

/// L'année de la demande, si elle accepte encore des réinscriptions.
async fn cible(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<AnneeOuverte, Erreur> {
    annees_ouvertes(cx, ctx)
        .await?
        .into_iter()
        .find(|a| a.id == annee)
        .ok_or_else(|| {
            Erreur::metier(
                "ANNEE_FERMEE",
                "Cette année n'accepte plus de réinscription.",
            )
        })
}

/// Ce que feront ces réinscriptions, avant de les faire. `eleve.gerer`.
pub async fn apercu(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    choix: &[ChoixReinscription],
    le: Date,
) -> Result<ApercuReinscription, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("eleve.gerer")?;
    let a = cible(&mut cx, ctx, annee).await?;
    let avant = precedente(&mut cx, ctx, annee)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "année précédente",
        })?;
    let tous = eleves(&mut cx, ctx, annee, avant).await?;
    let series = series(&mut cx).await?;
    let par_id: BTreeMap<Uuid, &Eleve> = tous.iter().map(|e| (e.inscription, e)).collect();
    // Par niveau d'arrivée, dans l'ordre des élèves : (libellé, redouble) → combien.
    let mut suites: Vec<(String, bool, usize)> = Vec::new();
    let (mut prets, mut changes) = (0, 0);
    for c in choix {
        let Some(e) = par_id
            .get(&c.inscription.0)
            .filter(|e| e.etat == Etat::AReinscrire && c.niveau.as_ref() == e.niveau.as_ref())
        else {
            changes += 1;
            continue;
        };
        if e.niveau.as_ref().is_some_and(|n| series.contains_key(n))
            && c.serie.is_none()
            && e.serie.is_none()
        {
            return Err(Erreur::validation(
                "SERIE_REQUISE",
                format!("{} : choisir d'abord sa série.", e.nom),
            ));
        }
        prets += 1;
        let redouble = e.decision == Some(DecisionFinAnnee::Redouble);
        match suites
            .iter_mut()
            .find(|(n, r, _)| *n == e.niveau_libelle && *r == redouble)
        {
            Some(s) => s.2 += 1,
            None => suites.push((e.niveau_libelle.clone(), redouble, 1)),
        }
    }
    if prets == 0 {
        return Err(Erreur::metier(
            "RIEN_A_REINSCRIRE",
            "Aucun de ces élèves ne peut être réinscrit maintenant : la liste a changé.",
        ));
    }
    let mut a_savoir: Vec<String> = suites
        .into_iter()
        .map(|(niveau, redouble, n)| {
            if redouble {
                format!(
                    "{} en {niveau}.",
                    pluriel(n, "élève redouble", "élèves redoublent")
                )
            } else {
                format!(
                    "{} en {niveau}.",
                    pluriel(n, "élève passe", "élèves passent")
                )
            }
        })
        .collect();
    a_savoir.push("Le matricule et les tuteurs sont repris.".into());
    let frais = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM tarif t JOIN type_frais y ON y.id = t.type_frais_id
                           WHERE t.ecole_id = $1 AND t.annee_scolaire_id = $2 AND t.deleted_at IS NULL
                             AND y.actif AND y.obligatoire AND y.deleted_at IS NULL) AS "x!""#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    a_savoir.push(if frais {
        "Les frais obligatoires de l'année s'ajoutent tout de suite : la famille peut déjà payer."
            .into()
    } else {
        format!(
            "Aucun tarif obligatoire n'est fixé pour {} : les frais seront à ajouter ensuite.",
            a.libelle
        )
    });
    a_savoir.push(
        if annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .is_some_and(|t| t.0 == annee)
        {
            "La classe se choisit ensuite, à la répartition.".into()
        } else {
            "La classe se choisira à la répartition, quand l'année en cours sera clôturée.".into()
        },
    );
    if changes > 0 {
        a_savoir.push(format!(
            "{} : pas dans ce geste.",
            pluriel(
                changes,
                "élève coché ne peut plus l'être",
                "élèves cochés ne peuvent plus l'être"
            )
        ));
    }
    Ok(ApercuReinscription {
        titre: format!(
            "Réinscrire {} en {} ?",
            pluriel(prets, "élève", "élèves"),
            a.libelle
        ),
        a_savoir,
        arrivee: (le > a.debut).then(|| Arrivee {
            date: le.clamp(a.debut, a.fin),
            debut: a.debut,
            fin: a.fin,
            aide: "L'année a commencé : les échéances déjà passées à cette date ne sont pas \
                   comptées.",
        }),
        bouton: format!("Réinscrire {}", pluriel(prets, "élève", "élèves")),
    })
}

/// Réinscrit les élèves cochés, puis rend l'écran relu avec le bilan. `eleve.gerer`.
pub async fn confirmer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueReinscription,
    annee: AnneeScolaireId,
    choix: &[ChoixReinscription],
    arrivee: Option<Date>,
) -> Result<EcranReinscription, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("eleve.gerer")?;
    let a = cible(&mut cx, ctx, annee).await?;
    let ids: Vec<Uuid> = choix.iter().map(|c| c.inscription.0).collect();
    let noms: BTreeMap<Uuid, String> = sqlx::query!(
        "SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme
           FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE i.id = ANY($1) AND i.ecole_id = $2",
        &ids,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme)))
    .collect();
    drop(cx);
    let bilan = reinscrire_choix(pool, ctx, annee, choix, arrivee).await?;
    let nom = |i: &InscriptionId| noms.get(&i.0).map_or("Un élève", String::as_str);
    let mut e = relire(pool, ctx, vue, annee).await?;
    let n = bilan.reinscrits.len();
    e.fait = (n > 0).then(|| match bilan.reinscrits.as_slice() {
        [(ancienne, _)] => format!("Réinscription faite : {}.", nom(ancienne)),
        _ => format!("{} élèves réinscrits en {}.", nombre(n as i64), a.libelle),
    });
    e.refus = bilan
        .refus
        .iter()
        .map(|r| format!("{} : {}", nom(&r.inscription), r.message))
        .chain(bilan.reinscrits.iter().flat_map(|(ancienne, i)| {
            i.avertissements
                .iter()
                .map(|x| format!("{} : {}", nom(ancienne), x.message))
        }))
        .collect();
    Ok(e)
}

/// Annule une réinscription, puis rend l'écran relu. `eleve.gerer`.
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueReinscription,
    annee: AnneeScolaireId,
    inscription: InscriptionId,
) -> Result<EcranReinscription, Erreur> {
    annuler_reinscription(pool, ctx, inscription).await?;
    let mut e = relire(pool, ctx, vue, annee).await?;
    e.fait = Some("Réinscription annulée : ses frais de l'année sont retirés.".into());
    Ok(e)
}

async fn relire(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueReinscription,
    annee: AnneeScolaireId,
) -> Result<EcranReinscription, Erreur> {
    let vue = VueReinscription {
        annee: Some(annee),
        ..vue.clone()
    };
    ecran_reinscription(pool, ctx, &vue).await
}
