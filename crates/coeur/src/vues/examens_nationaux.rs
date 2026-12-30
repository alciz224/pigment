//! « Résultats des examens nationaux » (B46, D-106). L'examen n'est pas de l'école (D107) : elle
//! attend la liste officielle, coche les admis, et chacun passe au niveau suivant (D111, D-048).
//! Le relevé (moyenne, mention, notes) se recopie ensuite, si l'école le veut.

use std::collections::BTreeMap;

use domaine::annee::Centiemes;
use domaine::enums::{DecisionFinAnnee, Sexe};
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId, ReleveExamenNationalId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration};
use uuid::Uuid;

use super::classes::Renvoi;
use super::conduite::ClasseChoix;
use super::fin_annee::SerieChoix;
use super::impayes::{AnneeChoix, annees};
use super::jauge::part;
use super::liste::PAR_PAGE;
use super::moyennes::{moyenne_fr, pluriel};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::examens::nationaux::{
    self, ContenuReleve, DECIDER, DemandeReleves, LigneReleve, SAISIR, Signalement,
};
use crate::scolarite::reinscription::{annees_ouvertes, precedente};

/// Une classe entière tient sur une page : on coche en suivant la liste officielle.
const PAR_CLASSE: usize = 200;

/// Les résultats tombent autour de la fin de l'année : son écran s'ouvre alors de lui-même.
pub(crate) const SAISON: Duration = Duration::days(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeNationaux {
    #[default]
    Tous,
    SansResultat,
    /// Sur la liste des admis, mais sa décision ne suit pas encore.
    ACompleter,
    Admis,
    NonAdmis,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VueNationaux {
    /// Vide : l'année dont on attend les résultats.
    pub annee: Option<AnneeScolaireId>,
    /// « CEE » ; vide : le premier examen où il reste à faire.
    pub examen: Option<String>,
    pub classe: Option<ClasseId>,
    pub groupe: Option<GroupeNationaux>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OngletExamen {
    pub onglet: String,
    pub libelle: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteNationaux {
    pub groupe: GroupeNationaux,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Une autre année où des élèves attendent encore.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AutreAnnee {
    pub annee: AnneeScolaireId,
    pub phrase: String,
    pub bouton: &'static str,
}

/// Un geste sur un élève, et ce qu'il fait.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GesteNational {
    pub bouton: &'static str,
    pub question: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneNational {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « CM2 A · n° CEE-0412 ».
    pub detail: String,
    /// « Admise », « Attend son résultat », « Série à choisir ».
    pub etat: &'static str,
    pub ton: &'static str,
    /// « 7,50 sur 10 · Bien ».
    pub resultat: Option<String>,
    pub signal: Option<String>,
    /// Peut se cocher : son résultat, ou la suite de son résultat, attend.
    pub cochable: bool,
    /// « Corriger le relevé », « Recopier son relevé ».
    pub releve: &'static str,
    pub retirer: Option<GesteNational>,
    pub remettre: Option<GesteNational>,
    /// Ce qui se règle ailleurs : la décision de fin d'année, la réinscription.
    pub renvoi: Option<Renvoi>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranNationaux {
    pub titre: &'static str,
    pub resume: String,
    pub annees: Vec<AnneeChoix>,
    pub annee: Option<AnneeScolaireId>,
    pub onglets: Vec<OngletExamen>,
    pub examen: Option<String>,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    pub toutes: &'static str,
    pub nature: String,
    pub suite: Option<Renvoi>,
    pub ailleurs: Vec<AutreAnnee>,
    pub cartes: Vec<CarteNationaux>,
    pub lignes: Vec<LigneNational>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    pub bloque: Option<&'static str>,
    /// « Admis au CEE… », le geste des élèves cochés.
    pub admettre: String,
    /// « Non admis… » : une décision, à qui peut la prendre.
    pub refuser: Option<&'static str>,
    pub peut_imprimer: bool,
    pub fait: Option<String>,
    /// Ce qui n'a pas pu être fait, un élève par ligne.
    pub a_regarder: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DateDesResultats {
    pub proposee: Date,
    pub min: Date,
    pub max: Date,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SerieDemandee {
    pub etiquette: String,
    pub aide: &'static str,
    pub obligatoire: bool,
    pub choix: Vec<SerieChoix>,
}

/// Ce que fera le geste, dit avant.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ApercuNationaux {
    pub titre: String,
    pub a_savoir: Vec<String>,
    pub date: DateDesResultats,
    pub serie: Option<SerieDemandee>,
    pub bouton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GesteCoches {
    pub annee: AnneeScolaireId,
    pub examen: String,
    pub choix: Vec<InscriptionId>,
    /// Vrai : sur la liste officielle ; faux : pas sur la liste.
    pub admis: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct EpreuveDuReleve {
    pub epreuve: String,
    pub matiere: Option<String>,
    pub note: String,
    pub note_sur: String,
    pub coefficient: String,
}

/// Le relevé d'un élève, à recopier ou à corriger.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheReleve {
    pub inscription: InscriptionId,
    pub titre: String,
    /// « CEE 2026-2027 · CM2 A ».
    pub sous_titre: String,
    pub releve: Option<ReleveExamenNationalId>,
    pub version: Option<i64>,
    /// Un relevé nouveau : enregistrer fait l'admission.
    pub effet: Option<String>,
    pub date: Option<DateDesResultats>,
    pub serie: Option<SerieDemandee>,
    pub moyenne: String,
    pub moyenne_sur: String,
    pub mention: String,
    pub numero_candidat: String,
    pub centre: String,
    pub reference_releve: String,
    pub notes: Vec<EpreuveDuReleve>,
    /// Les mentions et les centres déjà écrits, proposés pendant la saisie.
    pub mentions: Vec<String>,
    pub centres: Vec<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvoiReleve {
    pub inscription: InscriptionId,
    /// Vide : un relevé nouveau.
    pub releve: Option<ReleveExamenNationalId>,
    pub version: Option<i64>,
    pub date: Option<Date>,
    pub serie: Option<String>,
    pub contenu: ContenuReleve,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneAdmis {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub classe: String,
    pub mention: Option<String>,
}

/// La liste des admis, à afficher dans l'école.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ListeAdmis {
    pub ecole: String,
    pub annee: String,
    pub titre: String,
    pub sous_titre: String,
    /// Une mention est connue : la colonne sert.
    pub mentions: bool,
    pub lignes: Vec<LigneAdmis>,
    pub bilan: String,
}

// --- Lectures communes ------------------------------------------------------------------------

struct Examen {
    code: String,
    niveau: Uuid,
    niveau_libelle: String,
    cycle: String,
    suivant: Option<String>,
    series: Vec<SerieChoix>,
}

/// Les examens nationaux (CEE, BEPC, BAC), dans l'ordre des cycles.
async fn examens(cx: &mut PgConnection) -> Result<Vec<Examen>, Erreur> {
    let mut v: Vec<Examen> = Vec::new();
    for r in sqlx::query!(
        r#"SELECT x.code, v.id AS niveau, v.libelle, y.libelle AS cycle,
                  n.libelle AS "suivant?", s.code AS "serie?", s.libelle AS "serie_libelle?"
             FROM examen_national x
             JOIN niveau v ON v.id = x.niveau_id
             JOIN cycle y ON y.id = v.cycle_id
             LEFT JOIN niveau n ON n.id = outil_niveau_suivant(v.id)
             LEFT JOIN niveau_serie ns ON ns.niveau_id = n.id AND ns.deleted_at IS NULL
             LEFT JOIN serie s ON s.id = ns.serie_id AND s.deleted_at IS NULL
            WHERE x.actif AND x.deleted_at IS NULL
            ORDER BY y.ordre, v.ordre, x.code, s.libelle"#
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if v.last().is_none_or(|x| x.code != r.code) {
            v.push(Examen {
                code: r.code,
                niveau: r.niveau,
                niveau_libelle: r.libelle,
                cycle: r.cycle,
                suivant: r.suivant,
                series: Vec::new(),
            });
        }
        if let (Some(x), Some(code), Some(libelle)) = (v.last_mut(), r.serie, r.serie_libelle) {
            x.series.push(SerieChoix { code, libelle });
        }
    }
    Ok(v)
}

/// Où en est un élève d'une classe d'examen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Etat {
    Admis,
    /// Admis par une décision de l'école : son nom n'est pas coché sur la liste officielle.
    AdmisParEcole,
    /// Relevé enregistré : la série du niveau suivant manque.
    SerieAChoisir,
    /// Relevé enregistré : la décision de fin d'année n'est pas prise.
    DecisionAPrendre,
    /// Relevé enregistré, mais déjà réinscrit comme redoublant.
    DejaReinscrit,
    /// Relevé enregistré, la décision dit encore autre chose.
    DecisionContraire,
    Attend,
    SansDecision,
    NonAdmis,
}

impl Etat {
    fn groupe(self) -> GroupeNationaux {
        match self {
            Etat::Admis | Etat::AdmisParEcole => GroupeNationaux::Admis,
            Etat::SerieAChoisir
            | Etat::DecisionAPrendre
            | Etat::DejaReinscrit
            | Etat::DecisionContraire => GroupeNationaux::ACompleter,
            Etat::Attend | Etat::SansDecision => GroupeNationaux::SansResultat,
            Etat::NonAdmis => GroupeNationaux::NonAdmis,
        }
    }

    /// Un geste d'ensemble peut encore changer quelque chose pour lui.
    fn cochable(self) -> bool {
        matches!(
            self,
            Etat::Attend
                | Etat::SansDecision
                | Etat::SerieAChoisir
                | Etat::DecisionContraire
                | Etat::AdmisParEcole
        )
    }
}

struct Eleve {
    inscription: Uuid,
    eleve: Uuid,
    nom: String,
    cle: String,
    fille: bool,
    classe: Option<Uuid>,
    classe_nom: Option<String>,
    niveau: Uuid,
    etat: Etat,
    date_decision: Option<Date>,
    releve: Option<(Uuid, i64)>,
    moyenne: Option<Centiemes>,
    moyenne_sur: Option<Centiemes>,
    mention: Option<String>,
    numero: Option<String>,
    /// Le niveau où il est déjà réinscrit une année suivante.
    reinscrit: Option<String>,
}

/// Les élèves des classes d'examen d'une année, par nom : l'ordre des listes officielles.
async fn eleves(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    examens: &[Examen],
) -> Result<Vec<Eleve>, Erreur> {
    let niveaux: Vec<Uuid> = examens.iter().map(|x| x.niveau).collect();
    sqlx::query!(
        r#"SELECT i.id, i.eleve_id, e.nom, e.prenom, e.sexe, i.suffixe_homonyme, i.niveau_id,
                  m.matricule AS "matricule?", c.id AS "classe?", c.nom AS "classe_nom?",
                  d.decision AS "decision?", d.date_decision AS "date_decision?",
                  r.id AS "releve?", r.version AS "version?", (r.moyenne * 100)::int8 AS moyenne,
                  (r.moyenne_sur * 100)::int8 AS moyenne_sur, r.mention, r.numero_candidat,
                  s.libelle AS "reinscrit?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
             JOIN examen_national x ON x.niveau_id = i.niveau_id AND x.actif AND x.deleted_at IS NULL
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN releve_examen_national r ON r.inscription_id = i.id
                                               AND r.examen_national_id = x.id
                                               AND r.deleted_at IS NULL
             LEFT JOIN LATERAL (
                 SELECT n.libelle FROM inscription j
                   JOIN annee_scolaire b ON b.id = j.annee_scolaire_id
                   JOIN niveau n ON n.id = j.niveau_id
                  WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                    AND j.deleted_at IS NULL AND b.date_debut > a.date_debut
                  ORDER BY b.date_debut, j.date_entree LIMIT 1) s ON true
            WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.niveau_id = ANY($3)
              AND i.statut = 'inscrit' AND i.deleted_at IS NULL
            ORDER BY e.nom_recherche, e.prenom, i.id"#,
        annee.0,
        ctx.ecole_id.0,
        &niveaux
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let decision = l
            .decision
            .map(|d| d.parse::<DecisionFinAnnee>())
            .transpose()?;
        let a_des_series = examens
            .iter()
            .any(|x| x.niveau == l.niveau_id && !x.series.is_empty());
        let etat = match (l.releve.is_some(), decision) {
            (true, Some(DecisionFinAnnee::Admis)) => Etat::Admis,
            (false, Some(DecisionFinAnnee::Admis)) => Etat::AdmisParEcole,
            (true, None) => Etat::DecisionAPrendre,
            (true, Some(DecisionFinAnnee::Redouble)) if l.reinscrit.is_some() => {
                Etat::DejaReinscrit
            }
            (true, Some(_)) if a_des_series => Etat::SerieAChoisir,
            (true, Some(_)) => Etat::DecisionContraire,
            (false, None) => Etat::SansDecision,
            (false, Some(DecisionFinAnnee::EnAttenteExamen)) => Etat::Attend,
            (false, Some(DecisionFinAnnee::Redouble)) => Etat::NonAdmis,
        };
        let cle = cle_de_comparaison(&format!(
            "{} {} {} {} {}",
            l.nom,
            l.prenom,
            l.nom,
            l.matricule.as_deref().unwrap_or_default(),
            l.numero_candidat.as_deref().unwrap_or_default()
        ));
        Ok(Eleve {
            inscription: l.id,
            eleve: l.eleve_id,
            nom: nom_affiche(&l.nom, &l.prenom, l.suffixe_homonyme),
            cle,
            fille: l.sexe == Sexe::Feminin.as_str(),
            classe: l.classe,
            classe_nom: l.classe_nom,
            niveau: l.niveau_id,
            etat,
            date_decision: l.date_decision,
            releve: l.releve.zip(l.version),
            moyenne: l.moyenne.map(Centiemes::depuis_centiemes),
            moyenne_sur: l.moyenne_sur.map(Centiemes::depuis_centiemes),
            mention: l.mention,
            numero: l.numero_candidat,
            reinscrit: l.reinscrit,
        })
    })
    .collect()
}

struct AnneeLue {
    debut: Date,
    fin: Date,
    code: String,
    /// Les élèves dont la décision attend encore l'examen.
    attendent: i64,
}

async fn annees_lues(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<BTreeMap<Uuid, AnneeLue>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT s.id, s.date_debut, s.date_fin, a.code,
                  (SELECT count(*) FROM decision_fin_annee d
                     JOIN inscription i ON i.id = d.inscription_id AND i.statut = 'inscrit'
                                       AND i.deleted_at IS NULL
                    WHERE d.annee_scolaire_id = s.id AND d.decision = 'en_attente_examen'
                      AND d.deleted_at IS NULL) AS "attendent!"
             FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
            WHERE s.ecole_id = $1 AND s.deleted_at IS NULL"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.id,
            AnneeLue {
                debut: r.date_debut,
                fin: r.date_fin,
                code: r.code,
                attendent: r.attendent,
            },
        )
    })
    .collect())
}

/// « 7,50 sur 10 · Bien ».
pub(crate) fn resultat_fr(
    moyenne: Option<Centiemes>,
    sur: Option<Centiemes>,
    mention: Option<&str>,
) -> Option<String> {
    let note = moyenne.map(|m| match sur {
        Some(s) => format!("{} sur {}", moyenne_fr(m), sans_zeros(s)),
        None => moyenne_fr(m),
    });
    let v: Vec<String> = note.into_iter().chain(mention.map(str::to_owned)).collect();
    (!v.is_empty()).then(|| v.join(" · "))
}

/// « 20 », « 12,50 ».
fn sans_zeros(v: Centiemes) -> String {
    let c = v.en_centiemes();
    if c % 100 == 0 {
        (c / 100).to_string()
    } else {
        moyenne_fr(v)
    }
}

fn accord<'a>(fille: bool, elle: &'a str, il: &'a str) -> &'a str {
    if fille { elle } else { il }
}

fn ligne(x: &Examen, e: &Eleve, decide: bool) -> LigneNational {
    let f = e.fille;
    let (etat, ton) = match e.etat {
        Etat::Admis | Etat::AdmisParEcole => (accord(f, "Admise", "Admis"), "bon"),
        Etat::SerieAChoisir => ("Série à choisir", "attention"),
        Etat::DecisionAPrendre => ("Décision à prendre", "attention"),
        Etat::DejaReinscrit | Etat::DecisionContraire => ("À compléter", "attention"),
        Etat::Attend | Etat::SansDecision => ("Attend son résultat", "neutre"),
        Etat::NonAdmis => (
            accord(f, "Non admise, redouble", "Non admis, redouble"),
            "info",
        ),
    };
    let decisions = |phrase: String| Renvoi {
        phrase,
        ecran: "notes.fin_d_annee",
        bouton: "Décisions de fin d'année",
    };
    let il = accord(f, "elle", "il");
    let (signal, renvoi) = match e.etat {
        Etat::DecisionAPrendre => (
            Some(format!(
                "{} : la décision de fin d'année reste à confirmer",
                accord(f, "Sur la liste des admises", "Sur la liste des admis")
            )),
            Some(decisions(
                "Son résultat est gardé. « Admis » sera proposé dans les décisions de fin d'année."
                    .into(),
            )),
        ),
        Etat::DejaReinscrit => (
            Some(format!(
                "Déjà {} en {} comme {}",
                accord(f, "réinscrite", "réinscrit"),
                e.reinscrit.as_deref().unwrap_or_default(),
                accord(f, "redoublante", "redoublant")
            )),
            Some(Renvoi {
                phrase: format!(
                    "Annuler sa réinscription, puis cocher son nom ici : {il} passera en {}.",
                    x.suivant.as_deref().unwrap_or("classe supérieure")
                ),
                ecran: "eleves.reinscrire",
                bouton: "Réinscriptions",
            }),
        ),
        Etat::DecisionContraire => (
            Some(format!(
                "{} : sa décision de fin d'année ne le dit pas encore",
                accord(f, "Sur la liste des admises", "Sur la liste des admis")
            )),
            None,
        ),
        Etat::AdmisParEcole => (
            Some("Décision de l'école : pas encore sur la liste officielle".to_owned()),
            None,
        ),
        _ => (None, None),
    };
    // Déjà réinscrit : défaire son résultat contredirait sa nouvelle inscription (D-048 point 5).
    let libre = e.reinscrit.is_none();
    let mut detail = e
        .classe_nom
        .clone()
        .unwrap_or_else(|| "Sans classe".to_owned());
    if let Some(n) = &e.numero {
        detail.push_str(&format!(" · n° {n}"));
    }
    if let (Etat::Admis | Etat::AdmisParEcole, Some(n)) = (e.etat, &e.reinscrit) {
        detail.push_str(&format!(
            " · déjà {} en {n}",
            accord(f, "réinscrite", "réinscrit")
        ));
    }
    LigneNational {
        inscription: InscriptionId(e.inscription),
        eleve: EleveId(e.eleve),
        nom_affiche: e.nom.clone(),
        detail,
        etat,
        ton,
        resultat: resultat_fr(e.moyenne, e.moyenne_sur, e.mention.as_deref()),
        signal,
        cochable: e.etat.cochable(),
        releve: match (&e.releve, e.moyenne.is_some() || e.mention.is_some()) {
            (Some(_), true) => "Corriger le relevé",
            (Some(_), false) => "Compléter son relevé",
            (None, _) => "Recopier son relevé",
        },
        retirer: (e.releve.is_some() && (libre || e.etat == Etat::DejaReinscrit)).then(|| {
            GesteNational {
                bouton: "Retirer le résultat",
                question: format!("Retirer le résultat de {} ?", e.nom),
                detail: match e.etat {
                    Etat::Admis => format!(
                        "{} attendra de nouveau son résultat, comme avant.",
                        accord(f, "Elle", "Il")
                    ),
                    _ => "Son nom ne sera plus sur la liste des admis.".into(),
                },
            }
        }),
        remettre: (decide && libre && matches!(e.etat, Etat::NonAdmis | Etat::AdmisParEcole)).then(
            || GesteNational {
                bouton: "Remettre en attente",
                question: format!("Remettre {} en attente ?", e.nom),
                detail: format!(
                    "{} attendra de nouveau son résultat.",
                    accord(f, "Elle", "Il")
                ),
            },
        ),
        renvoi,
    }
}

// --- L'écran ----------------------------------------------------------------------------------

/// L'écran entier. `examen_national.saisir`.
pub async fn ecran(
    pool: &PgPool,
    ctx: &Contexte,
    d: &VueNationaux,
    le: Date,
) -> Result<EcranNationaux, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    droits.exiger(SAISIR)?;
    let decide = droits.exiger(DECIDER).is_ok();
    let texte = cle_de_comparaison(d.texte.as_deref().unwrap_or_default());
    let mut groupe = d.groupe.unwrap_or_default();
    let mut e = EcranNationaux {
        titre: "Résultats des examens nationaux",
        resume: String::new(),
        annees: Vec::new(),
        annee: None,
        onglets: Vec::new(),
        examen: None,
        classes: Vec::new(),
        classe: None,
        toutes: "Toutes les classes",
        nature: String::new(),
        suite: None,
        ailleurs: Vec::new(),
        cartes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: false,
        bloque: None,
        admettre: String::new(),
        refuser: decide.then_some("Non admis…"),
        peut_imprimer: false,
        fait: None,
        a_regarder: Vec::new(),
    };
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?.map(|t| t.0);
    let lues = annees_lues(&mut cx, ctx).await?;
    // Une année qui n'a pas commencé n'a pas de résultats.
    let liste: Vec<(AnneeScolaireId, String)> = annees(&mut cx, ctx, travail)
        .await?
        .into_iter()
        .filter(|(a, _, _)| lues.get(&a.0).is_some_and(|l| l.debut <= le))
        .map(|(a, libelle, _)| (a, libelle))
        .collect();
    let attend = |a: &AnneeScolaireId| lues.get(&a.0).map_or(0, |l| l.attendent);
    let connue = |a: AnneeScolaireId| liste.iter().any(|(x, _)| *x == a);
    let Some(annee) = d
        .annee
        .filter(|a| connue(*a))
        .or_else(|| {
            travail.filter(|a| {
                connue(*a)
                    && lues
                        .get(&a.0)
                        .is_some_and(|l| le >= l.fin.saturating_sub(SAISON))
            })
        })
        .or_else(|| liste.iter().map(|(a, _)| *a).find(|a| attend(a) > 0))
        .or_else(|| travail.filter(|a| connue(*a)))
        .or_else(|| liste.first().map(|(a, _)| *a))
    else {
        e.bloque = Some("L'année scolaire n'a pas encore commencé.");
        return Ok(e);
    };
    e.annee = Some(annee);
    for (a, libelle) in &liste {
        e.annees.push(AnneeChoix {
            annee: *a,
            libelle: libelle.clone(),
            choisie: *a == annee,
        });
        let n = attend(a);
        if *a != annee && n > 0 {
            e.ailleurs.push(AutreAnnee {
                annee: *a,
                phrase: format!(
                    "{libelle} : {} encore le résultat d'un examen.",
                    pluriel(n as usize, "élève attend", "élèves attendent")
                ),
                bouton: "Voir",
            });
        }
    }
    let tous_les_examens = examens(&mut cx).await?;
    let tous = eleves(&mut cx, ctx, annee, &tous_les_examens).await?;
    let presents: Vec<(&Examen, usize, usize)> = tous_les_examens
        .iter()
        .filter_map(|x| {
            let siens = tous.iter().filter(|e| e.niveau == x.niveau);
            let reste = siens
                .clone()
                .filter(|e| {
                    matches!(
                        e.etat.groupe(),
                        GroupeNationaux::SansResultat | GroupeNationaux::ACompleter
                    )
                })
                .count();
            let n = siens.count();
            (n > 0).then_some((x, n, reste))
        })
        .collect();
    let Some((x, _, _)) = d
        .examen
        .as_deref()
        .and_then(|c| presents.iter().find(|(x, _, _)| x.code == c))
        .or_else(|| presents.iter().find(|(_, _, reste)| *reste > 0))
        .or(presents.first())
        .copied()
    else {
        e.bloque = Some("Aucun élève en classe d'examen cette année.");
        return Ok(e);
    };
    e.examen = Some(x.code.clone());
    e.admettre = format!("Admis au {}…", x.code);
    if presents.len() > 1 {
        e.onglets = presents
            .iter()
            .map(|(y, _, reste)| OngletExamen {
                onglet: y.code.clone(),
                libelle: format!("{} · {}", y.code, y.niveau_libelle),
                detail: if *reste > 0 {
                    format!("{reste} sans résultat")
                } else {
                    "Terminé".into()
                },
                ton: if *reste > 0 { "attention" } else { "bon" },
                actif: y.code == x.code,
            })
            .collect();
    }
    let siens: Vec<&Eleve> = tous.iter().filter(|e| e.niveau == x.niveau).collect();
    let cadre = format!("{} · {}", x.cycle, x.niveau_libelle);
    let mut classes: BTreeMap<(String, Uuid), usize> = BTreeMap::new();
    for s in &siens {
        if let (Some(id), Some(nom)) = (s.classe, &s.classe_nom) {
            *classes.entry((nom.clone(), id)).or_default() +=
                usize::from(s.etat.groupe() == GroupeNationaux::SansResultat);
        }
    }
    if classes.len() > 1 {
        e.classes = classes
            .iter()
            .map(|((nom, id), reste)| ClasseChoix {
                classe: ClasseId(*id),
                libelle: match reste {
                    0 => nom.clone(),
                    n => format!("{nom} · {n} sans résultat"),
                },
                groupe: cadre.clone(),
            })
            .collect();
        e.classe = d
            .classe
            .filter(|c| classes.keys().any(|(_, id)| *id == c.0));
    }
    let du_cadre: Vec<&Eleve> = siens
        .iter()
        .copied()
        .filter(|s| e.classe.is_none_or(|c| s.classe == Some(c.0)))
        .collect();
    let combien = |g: GroupeNationaux| du_cadre.iter().filter(|s| s.etat.groupe() == g).count();
    let (total, sans, completer, admis, non_admis) = (
        du_cadre.len(),
        combien(GroupeNationaux::SansResultat),
        combien(GroupeNationaux::ACompleter),
        combien(GroupeNationaux::Admis),
        combien(GroupeNationaux::NonAdmis),
    );
    // Une carte vidée disparaît : on revient à tous les élèves.
    if groupe == GroupeNationaux::ACompleter && completer == 0 {
        groupe = GroupeNationaux::Tous;
    }
    e.resume = format!(
        "{} · {cadre} · {}",
        x.code,
        pluriel(siens.len(), "élève", "élèves")
    );
    e.peut_imprimer = siens.iter().any(|s| s.releve.is_some());
    let carte = |g, titre, n: usize, detail: String, ton| CarteNationaux {
        groupe: g,
        titre,
        nombre: nombre(n as i64),
        detail,
        ton,
        actif: groupe == g,
    };
    e.cartes.push(carte(
        GroupeNationaux::Tous,
        "Élèves",
        total,
        "en classe d'examen".into(),
        "neutre",
    ));
    e.cartes.push(carte(
        GroupeNationaux::SansResultat,
        "Sans résultat",
        sans,
        if sans > 0 {
            "à cocher sur la liste"
        } else {
            "tous connus"
        }
        .into(),
        if sans > 0 { "attention" } else { "neutre" },
    ));
    if completer > 0 {
        e.cartes.push(carte(
            GroupeNationaux::ACompleter,
            "À compléter",
            completer,
            "sur la liste des admis".into(),
            "attention",
        ));
    }
    e.cartes.push(carte(
        GroupeNationaux::Admis,
        "Admis",
        admis,
        if admis > 0 {
            format!("{} % des élèves", part(admis as i64, total as i64))
        } else {
            x.suivant
                .clone()
                .map_or_else(|| "fin de la scolarité".into(), |n| format!("en {n}"))
        },
        "bon",
    ));
    e.cartes.push(carte(
        GroupeNationaux::NonAdmis,
        "Non admis",
        non_admis,
        format!("restent en {}", x.niveau_libelle),
        "neutre",
    ));

    e.nature = if sans == total {
        "Quand la liste officielle arrive, cochez les élèves admis. La moyenne, la mention et les \
         notes sont facultatives : elles s'ajoutent quand vous voulez."
            .into()
    } else if sans > 0 && decide {
        format!(
            "{} : cochez ceux qui sont sur la liste officielle, puis ceux qui n'y sont pas.",
            pluriel(sans, "élève sans résultat", "élèves sans résultat")
        )
    } else if sans > 0 {
        format!(
            "{} : cochez ceux qui sont sur la liste officielle. La direction décide pour les \
             autres.",
            pluriel(sans, "élève sans résultat", "élèves sans résultat")
        )
    } else {
        "Tous les résultats sont connus.".into()
    };
    let a_decider = du_cadre
        .iter()
        .filter(|s| s.etat == Etat::DecisionAPrendre)
        .count();
    if a_decider > 0 {
        e.suite = Some(Renvoi {
            phrase: format!(
                "{} encore sa décision de fin d'année : « admis » y est proposé.",
                pluriel(a_decider, "élève admis attend", "élèves admis attendent")
            )
            .replace(
                "attendent encore sa décision",
                "attendent encore leur décision",
            ),
            ecran: "notes.fin_d_annee",
            bouton: "Décisions de fin d'année",
        });
    } else if sans == 0 && completer == 0 && droits.exiger("eleve.gerer").is_ok() {
        for suivante in annees_ouvertes(&mut cx, ctx).await? {
            if precedente(&mut cx, ctx, suivante.id).await? == Some(annee.0) {
                e.suite = Some(Renvoi {
                    phrase: format!("La suite : réinscrire en {}.", suivante.libelle),
                    ecran: "eleves.reinscrire",
                    bouton: "Réinscriptions",
                });
            }
        }
    }

    e.filtre = groupe != GroupeNationaux::Tous || !texte.is_empty() || e.classe.is_some();
    let choisis: Vec<&Eleve> = du_cadre
        .iter()
        .copied()
        .filter(|s| {
            (groupe == GroupeNationaux::Tous || s.etat.groupe() == groupe)
                && (texte.is_empty() || s.cle.contains(&texte))
        })
        .collect();
    let par_page = if e.classe.is_some() {
        PAR_CLASSE
    } else {
        PAR_PAGE
    };
    e.pages = choisis.len().div_ceil(par_page).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = if choisis.len() == total {
        pluriel(total, "élève", "élèves")
    } else {
        format!(
            "{} sur {}",
            nombre(choisis.len() as i64),
            pluriel(total, "élève", "élèves")
        )
    };
    if choisis.is_empty() {
        e.vide = Some(if !texte.is_empty() {
            "Aucun élève à ce nom ou à ce numéro."
        } else {
            match groupe {
                GroupeNationaux::SansResultat => "Tous les élèves ont leur résultat.",
                GroupeNationaux::Admis => "Aucun élève admis pour l'instant.",
                GroupeNationaux::NonAdmis => "Aucun élève non admis.",
                _ => "Aucun élève ici.",
            }
        });
    }
    e.lignes = choisis
        .into_iter()
        .skip((e.page - 1) * par_page)
        .take(par_page)
        .map(|s| ligne(x, s, decide))
        .collect();
    Ok(e)
}

// --- Les élèves cochés ------------------------------------------------------------------------

/// Ce que le geste lit avant d'écrire.
struct Lu {
    examen: Examen,
    eleves: Vec<Eleve>,
    date: DateDesResultats,
    annee: String,
}

/// La date des résultats : celle déjà donnée pour cet examen, sinon aujourd'hui.
fn date_des_resultats(eleves: &[Eleve], debut: Date, le: Date) -> DateDesResultats {
    DateDesResultats {
        proposee: eleves
            .iter()
            .filter(|e| e.releve.is_some() && e.etat == Etat::Admis)
            .filter_map(|e| e.date_decision)
            .max()
            .unwrap_or(le)
            .clamp(debut, le.max(debut)),
        min: debut,
        max: le.max(debut),
    }
}

async fn lire(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    examen: &str,
    le: Date,
) -> Result<Lu, Erreur> {
    let a = annees_lues(&mut *cx, ctx)
        .await?
        .remove(&annee.0)
        .ok_or(Erreur::Introuvable {
            entite: "année scolaire",
        })?;
    let x = examens(&mut *cx)
        .await?
        .into_iter()
        .find(|x| x.code == examen)
        .ok_or(Erreur::Introuvable { entite: "examen" })?;
    let eleves = eleves(&mut *cx, ctx, annee, std::slice::from_ref(&x)).await?;
    Ok(Lu {
        date: date_des_resultats(&eleves, a.debut, le),
        examen: x,
        eleves,
        annee: a.code,
    })
}

fn choisis<'a>(l: &'a Lu, g: &GesteCoches) -> Result<Vec<&'a Eleve>, Erreur> {
    let v: Vec<&Eleve> = l
        .eleves
        .iter()
        .filter(|e| {
            g.choix.contains(&InscriptionId(e.inscription))
                && if g.admis {
                    e.etat.cochable()
                } else {
                    e.etat == Etat::Attend
                }
        })
        .collect();
    if v.is_empty() {
        return Err(Erreur::metier(
            "RIEN_A_FAIRE",
            if g.admis {
                "Ces élèves ont déjà leur résultat."
            } else {
                "Aucun de ces élèves n'attend un résultat d'examen. Sans décision de fin d'année, \
                 elle se prend d'abord dans « Décisions de fin d'année »."
            },
        ));
    }
    Ok(v)
}

fn serie_demandee(x: &Examen, obligatoire: bool, plusieurs: bool) -> Option<SerieDemandee> {
    let suivant = x.suivant.as_deref()?;
    (!x.series.is_empty()).then(|| SerieDemandee {
        etiquette: format!("Série en {suivant}"),
        aide: match (obligatoire, plusieurs) {
            (true, true) => "La même pour tous les élèves cochés.",
            (true, false) => "Elle le fait passer au niveau suivant.",
            (false, true) => {
                "La même pour tous les élèves cochés. Sans elle, leur résultat est gardé et la \
                 série se choisit plus tard."
            }
            (false, false) => "Sans elle, son résultat est gardé et la série se choisit plus tard.",
        },
        obligatoire,
        choix: x.series.clone(),
    })
}

/// Ce que fera le geste sur les élèves cochés, avant de le faire.
pub async fn apercu(
    pool: &PgPool,
    ctx: &Contexte,
    g: &GesteCoches,
    le: Date,
) -> Result<ApercuNationaux, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    droits.exiger(SAISIR)?;
    if !g.admis {
        droits.exiger(DECIDER)?;
    }
    let l = lire(&mut cx, ctx, g.annee, &g.examen, le).await?;
    let x = &l.examen;
    let v = choisis(&l, g)?;
    let mut a_savoir = Vec::new();
    // Une coche posée avant qu'un autre poste ne finisse le travail.
    let ecartes = g.choix.len().saturating_sub(v.len());
    if !g.admis {
        a_savoir.push(format!(
            "{} en {}.",
            pluriel(v.len(), "élève redouble", "élèves redoublent"),
            x.niveau_libelle
        ));
        a_savoir.push(
            "Retrouvé plus tard sur une liste officielle, un élève pourra encore devenir admis."
                .into(),
        );
        if ecartes > 0 {
            a_savoir.push(format!(
                "{} pas dans ce geste : seuls ceux qui attendent l'examen le sont.",
                pluriel(ecartes, "élève coché n'est", "élèves cochés ne sont")
            ));
        }
        return Ok(ApercuNationaux {
            titre: format!("Pas sur la liste des admis au {} ?", x.code),
            a_savoir,
            date: l.date.clone(),
            serie: None,
            bouton: format!("Enregistrer {}", pluriel(v.len(), "élève", "élèves")),
        });
    }
    let sans_decision = v.iter().filter(|e| e.etat == Etat::SansDecision).count();
    let deja_admis = v.iter().filter(|e| e.etat == Etat::AdmisParEcole).count();
    let passent = v.len() - sans_decision - deja_admis;
    if passent > 0 {
        a_savoir.push(match &x.suivant {
            Some(n) => format!(
                "{} en {n}.",
                pluriel(passent, "élève passe", "élèves passent")
            ),
            None => format!(
                "{} sa scolarité dans l'école.",
                pluriel(passent, "élève termine", "élèves terminent")
            )
            .replace("terminent sa", "terminent leur"),
        });
    }
    if deja_admis > 0 {
        a_savoir.push(format!(
            "{} par l'école : le résultat officiel s'ajoute, rien d'autre ne change.",
            pluriel(deja_admis, "élève est déjà admis", "élèves sont déjà admis")
        ));
    }
    if sans_decision > 0 {
        a_savoir.push(if sans_decision > 1 {
            format!(
                "{sans_decision} élèves n'ont pas encore leur décision de fin d'année : leur \
                 résultat est gardé, et « admis » y sera proposé."
            )
        } else {
            "1 élève n'a pas encore sa décision de fin d'année : son résultat est gardé, et \
             « admis » y sera proposé."
                .into()
        });
    }
    if sans_decision > 0 && !x.series.is_empty() {
        a_savoir.push("La série se choisira avec cette décision.".into());
    }
    a_savoir.push("La famille qui a le portail y voit le résultat.".into());
    if ecartes > 0 {
        a_savoir.push(format!(
            "{} déjà son résultat : rien ne change.",
            pluriel(ecartes, "élève coché a", "élèves cochés ont")
        ));
    }
    let deja_sur_la_liste = v
        .iter()
        .all(|e| e.releve.is_some() || e.etat == Etat::AdmisParEcole);
    Ok(ApercuNationaux {
        titre: format!(
            "{} au {} ?",
            pluriel(v.len(), "élève admis", "élèves admis"),
            x.code
        ),
        a_savoir,
        date: l.date.clone(),
        serie: if passent > 0 {
            serie_demandee(x, deja_sur_la_liste, v.len() > 1)
        } else {
            None
        },
        bouton: format!("Enregistrer {}", pluriel(v.len(), "admis", "admis")),
    })
}

fn date_passee(date: Date, le: Date) -> Result<(), Erreur> {
    if date > le {
        return Err(Erreur::validation(
            "DATE_INVALIDE",
            format!(
                "Les résultats portent une date passée : au plus tard le {}.",
                date_fr(le)
            ),
        ));
    }
    Ok(())
}

/// Ce qui reste à faire après l'enregistrement, en une phrase par raison.
fn a_completer(signaux: &[Signalement]) -> String {
    let combien = |code: &str| signaux.iter().filter(|s| s.code == code).count();
    let mut t = String::new();
    for (code, un, plusieurs) in [
        (
            "SERIE_A_CHOISIR",
            "Sa série reste à choisir",
            "série reste à choisir",
        ),
        (
            "DECISION_A_PRENDRE",
            "Sa décision de fin d'année reste à prendre",
            "décision de fin d'année reste à prendre",
        ),
        (
            "DEJA_REINSCRIT",
            "Sa réinscription est à revoir",
            "réinscription est à revoir",
        ),
    ] {
        match combien(code) {
            0 => {}
            1 if signaux.len() == 1 => t.push_str(&format!(" {un}.")),
            n => t.push_str(&format!(
                " Pour {}, la {plusieurs}.",
                pluriel(n, "élève", "élèves")
            )),
        }
    }
    t
}

/// Enregistre le geste sur les élèves cochés. Chaque élève est jugé seul.
pub async fn confirmer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueNationaux,
    g: &GesteCoches,
    date: Date,
    serie: Option<String>,
    le: Date,
) -> Result<EcranNationaux, Erreur> {
    date_passee(date, le)?;
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    let l = lire(&mut cx, ctx, g.annee, &g.examen, le).await?;
    drop(cx);
    let v: Vec<InscriptionId> = choisis(&l, g)?
        .iter()
        .map(|e| InscriptionId(e.inscription))
        .collect();
    let noms: BTreeMap<Uuid, &Eleve> = l.eleves.iter().map(|e| (e.inscription, e)).collect();
    let (fait, refus) = if g.admis {
        let demande = DemandeReleves {
            annee: g.annee,
            examen: g.examen.clone(),
            date,
            lignes: v
                .iter()
                .map(|i| LigneReleve {
                    inscription: *i,
                    serie_suivante: serie.clone(),
                    contenu: ContenuReleve::default(),
                })
                .collect(),
        };
        let b = nationaux::declarer_admis(pool, ctx, &demande).await?;
        let faits = v.len() - b.refus.len();
        let seul = (faits == 1)
            .then(|| {
                b.admis
                    .first()
                    .or(b.a_completer.first().map(|s| &s.inscription))
            })
            .flatten()
            .and_then(|i| noms.get(&i.0));
        let mut t = match (seul, faits) {
            (_, 0) => "Aucun résultat enregistré.".to_owned(),
            (Some(e), _) => format!(
                "{} : {} au {}.",
                e.nom,
                accord(e.fille, "admise", "admis"),
                g.examen
            ),
            (None, n) => format!(
                "{} au {}.",
                pluriel(n, "élève admis", "élèves admis"),
                g.examen
            ),
        };
        t.push_str(&a_completer(&b.a_completer));
        (t, b.refus)
    } else {
        let b = nationaux::declarer_non_admis(pool, ctx, g.annee, &g.examen, &v, date).await?;
        let t = match (b.redoublent.as_slice(), l.examen.niveau_libelle.as_str()) {
            ([], _) => "Aucune décision enregistrée.".to_owned(),
            ([i], n) => format!(
                "{} redouble en {n}.",
                noms.get(&i.0).map_or("1 élève", |e| e.nom.as_str())
            ),
            (v, n) => format!("{} redoublent en {n}.", pluriel(v.len(), "élève", "élèves")),
        };
        (t, b.refus)
    };
    let mut e = revoir(pool, ctx, vue, g.annee, &g.examen, le, fait).await?;
    e.a_regarder = refus
        .into_iter()
        .map(|s| {
            format!(
                "{} : {}",
                noms.get(&s.inscription.0)
                    .map_or("Un élève", |e| e.nom.as_str()),
                s.message
            )
        })
        .collect();
    Ok(e)
}

async fn revoir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueNationaux,
    annee: AnneeScolaireId,
    examen: &str,
    le: Date,
    fait: String,
) -> Result<EcranNationaux, Erreur> {
    let vue = VueNationaux {
        annee: Some(annee),
        examen: Some(examen.to_owned()),
        ..vue.clone()
    };
    let mut e = ecran(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

// --- Un relevé --------------------------------------------------------------------------------

/// Où est l'élève : son année et son examen.
async fn place(
    cx: &mut PgConnection,
    ctx: &Contexte,
    qui: InscriptionId,
) -> Result<(AnneeScolaireId, String), Erreur> {
    let r = sqlx::query!(
        "SELECT i.annee_scolaire_id, x.code FROM inscription i
           JOIN examen_national x ON x.niveau_id = i.niveau_id AND x.actif AND x.deleted_at IS NULL
          WHERE i.id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL",
        qui.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    Ok((AnneeScolaireId(r.annee_scolaire_id), r.code))
}

fn champ(v: Option<i64>) -> String {
    v.map(|c| sans_zeros(Centiemes::depuis_centiemes(c)))
        .unwrap_or_default()
}

async fn epreuves_du_releve(
    cx: &mut PgConnection,
    releve: Uuid,
) -> Result<Vec<EpreuveDuReleve>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT n.libelle_epreuve, m.code AS "matiere?", (n.note * 100)::int8 AS note,
                  (n.note_sur * 100)::int8 AS note_sur,
                  (n.coefficient * 100)::int8 AS coefficient
             FROM note_examen_national n LEFT JOIN matiere m ON m.id = n.matiere_id
            WHERE n.releve_id = $1 AND n.deleted_at IS NULL ORDER BY n.ordre"#,
        releve
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|n| EpreuveDuReleve {
        epreuve: n.libelle_epreuve,
        matiere: n.matiere,
        note: champ(n.note),
        note_sur: champ(n.note_sur),
        coefficient: champ(n.coefficient),
    })
    .collect())
}

/// Le relevé d'un élève, tel qu'il est écrit ; nouveau : ses lignes sont prêtes, reprises du
/// dernier relevé de cet examen, sinon du programme. Rien n'est gardé sans une note.
pub async fn fiche(
    pool: &PgPool,
    ctx: &Contexte,
    qui: InscriptionId,
    le: Date,
) -> Result<FicheReleve, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    let (annee, code) = place(&mut cx, ctx, qui).await?;
    let l = lire(&mut cx, ctx, annee, &code, le).await?;
    let e = l
        .eleves
        .iter()
        .find(|e| e.inscription == qui.0)
        .ok_or_else(|| {
            Erreur::metier(
                "ELEVE_PARTI",
                "Cet élève a quitté l'école en cours d'année : son relevé revient à l'école \
                 qu'il a rejointe.",
            )
        })?;
    let mut f = FicheReleve {
        inscription: qui,
        titre: format!("Relevé de {}", e.nom),
        sous_titre: format!(
            "{code} {} · {}",
            l.annee,
            e.classe_nom.as_deref().unwrap_or("Sans classe")
        ),
        releve: e.releve.map(|(r, _)| ReleveExamenNationalId(r)),
        version: e.releve.map(|(_, v)| v),
        effet: None,
        date: None,
        serie: None,
        moyenne: String::new(),
        moyenne_sur: String::new(),
        mention: String::new(),
        numero_candidat: String::new(),
        centre: String::new(),
        reference_releve: String::new(),
        notes: Vec::new(),
        mentions: sqlx::query_scalar!(
            "SELECT libelle FROM mention WHERE actif AND deleted_at IS NULL ORDER BY ordre"
        )
        .fetch_all(&mut *cx)
        .await?,
        centres: sqlx::query_scalar!(
            r#"SELECT DISTINCT centre AS "centre!" FROM releve_examen_national
                WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND centre IS NOT NULL
                  AND deleted_at IS NULL ORDER BY 1"#,
            ctx.ecole_id.0,
            annee.0
        )
        .fetch_all(&mut *cx)
        .await?,
    };
    if let Some((releve, _)) = e.releve {
        let r = sqlx::query!(
            r#"SELECT (moyenne * 100)::int8 AS moyenne, (moyenne_sur * 100)::int8 AS sur, mention,
                      numero_candidat, centre, reference_releve
                 FROM releve_examen_national WHERE id = $1"#,
            releve
        )
        .fetch_one(&mut *cx)
        .await?;
        f.moyenne = champ(r.moyenne);
        f.moyenne_sur = champ(r.sur);
        f.mention = r.mention.unwrap_or_default();
        f.numero_candidat = r.numero_candidat.unwrap_or_default();
        f.centre = r.centre.unwrap_or_default();
        f.reference_releve = r.reference_releve.unwrap_or_default();
        f.notes = epreuves_du_releve(&mut cx, releve).await?;
    } else {
        f.effet = Some(match (&l.examen.suivant, e.etat) {
            (_, Etat::SansDecision) => format!(
                "Enregistrer met {} sur la liste des admis au {code}.",
                e.nom
            ),
            (_, Etat::AdmisParEcole) => format!("{} est déjà admis par l'école.", e.nom)
                .replace("admis par", accord(e.fille, "admise par", "admis par")),
            (Some(n), _) => format!("Enregistrer le relevé fait passer {} en {n}.", e.nom),
            (None, _) => format!("Enregistrer met {} parmi les admis au {code}.", e.nom),
        });
        f.date = Some(l.date.clone());
        if !matches!(e.etat, Etat::SansDecision | Etat::AdmisParEcole) {
            f.serie = serie_demandee(&l.examen, false, false);
        }
    }
    // Les lignes toutes prêtes : seule la note reste à taper.
    if f.notes.is_empty() || f.moyenne_sur.is_empty() {
        let dernier = sqlx::query!(
            r#"SELECT r.id, (r.moyenne_sur * 100)::int8 AS sur FROM releve_examen_national r
                 JOIN examen_national x ON x.id = r.examen_national_id AND x.code = $3
                WHERE r.ecole_id = $1 AND r.annee_scolaire_id = $2 AND r.deleted_at IS NULL
                  AND EXISTS (SELECT 1 FROM note_examen_national n
                               WHERE n.releve_id = r.id AND n.deleted_at IS NULL)
                ORDER BY r.updated_at DESC, r.id DESC LIMIT 1"#,
            ctx.ecole_id.0,
            annee.0,
            code
        )
        .fetch_optional(&mut *cx)
        .await?;
        let base = base_du_niveau(&mut cx, annee, l.examen.niveau).await?;
        if f.moyenne_sur.is_empty() {
            f.moyenne_sur = champ(dernier.as_ref().and_then(|d| d.sur).or(base));
        }
        if f.notes.is_empty() {
            f.notes = match &dernier {
                Some(d) => epreuves_du_releve(&mut cx, d.id)
                    .await?
                    .into_iter()
                    .map(|n| EpreuveDuReleve {
                        note: String::new(),
                        ..n
                    })
                    .collect(),
                None => programme(&mut cx, ctx, annee, qui, base).await?,
            };
        }
    }
    Ok(f)
}

/// La base des notes du cycle, au calendrier de l'année.
async fn base_du_niveau(
    cx: &mut PgConnection,
    annee: AnneeScolaireId,
    niveau: Uuid,
) -> Result<Option<i64>, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT (k.base_notation * 100)::int8 AS "base!" FROM calendrier k
             JOIN niveau v ON v.cycle_id = k.cycle_id
            WHERE k.annee_scolaire_id = $1 AND v.id = $2 AND k.deleted_at IS NULL"#,
        annee.0,
        niveau
    )
    .fetch_optional(&mut *cx)
    .await?)
}

/// Les matières du programme de l'élève, avec leurs coefficients.
async fn programme(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    qui: InscriptionId,
    base: Option<i64>,
) -> Result<Vec<EpreuveDuReleve>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT m.code, m.libelle, (p.coefficient * 100)::int8 AS "coefficient!"
             FROM inscription i
             JOIN programme p ON p.ecole_id = i.ecole_id AND p.annee_scolaire_id = i.annee_scolaire_id
                             AND p.niveau_id = i.niveau_id AND p.deleted_at IS NULL
                             AND (p.serie_id IS NULL OR p.serie_id = i.serie_id)
             JOIN matiere m ON m.id = p.matiere_id
            WHERE i.id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
            ORDER BY p.coefficient DESC, m.libelle"#,
        qui.0,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|m| EpreuveDuReleve {
        epreuve: m.libelle,
        matiere: Some(m.code),
        note: String::new(),
        note_sur: champ(base),
        coefficient: champ(Some(m.coefficient)),
    })
    .collect())
}

fn rempli(t: &Option<String>) -> bool {
    t.as_deref().is_some_and(|t| !t.trim().is_empty())
}

/// Enregistre un relevé : nouveau, il fait l'admission ; déjà là, il est corrigé.
pub async fn enregistrer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueNationaux,
    envoi: EnvoiReleve,
    le: Date,
) -> Result<EcranNationaux, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    let (annee, code) = place(&mut cx, ctx, envoi.inscription).await?;
    let l = lire(&mut cx, ctx, annee, &code, le).await?;
    drop(cx);
    let e = l
        .eleves
        .iter()
        .find(|e| e.inscription == envoi.inscription.0)
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
    // Les lignes toutes prêtes que l'on n'a pas remplies ne sont pas du relevé.
    let mut contenu = envoi.contenu;
    contenu.notes.retain(|n| rempli(&n.note));
    if !rempli(&contenu.moyenne) {
        contenu.moyenne_sur = None;
    }
    let fait = match (envoi.releve, envoi.version) {
        (Some(r), Some(v)) => {
            nationaux::corriger_releve(pool, ctx, r, v, &contenu).await?;
            format!("{} : relevé enregistré.", e.nom)
        }
        _ => {
            let date = envoi.date.unwrap_or(l.date.proposee);
            date_passee(date, le)?;
            let demande = DemandeReleves {
                annee,
                examen: code.clone(),
                date,
                lignes: vec![LigneReleve {
                    inscription: envoi.inscription,
                    serie_suivante: envoi.serie,
                    contenu,
                }],
            };
            let b = nationaux::enregistrer_releves(pool, ctx, &demande).await?;
            if let Some(r) = b.refus.first() {
                return Err(Erreur::metier("RELEVE_REFUSE", r.message.clone()));
            }
            format!(
                "{} : {} au {code}.{}",
                e.nom,
                accord(e.fille, "admise", "admis"),
                a_completer(&b.a_completer)
            )
        }
    };
    revoir(pool, ctx, vue, annee, &code, le, fait).await
}

/// Retire le résultat d'un élève, ou le remet en attente : le retour des deux gestes.
pub async fn defaire(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueNationaux,
    qui: InscriptionId,
    le: Date,
) -> Result<EcranNationaux, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    let (annee, code) = place(&mut cx, ctx, qui).await?;
    let l = lire(&mut cx, ctx, annee, &code, le).await?;
    drop(cx);
    let e = l
        .eleves
        .iter()
        .find(|e| e.inscription == qui.0)
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
    let attend = match e.releve {
        Some((r, v)) => {
            nationaux::retirer_releve(pool, ctx, ReleveExamenNationalId(r), v)
                .await?
                .decision_remise_en_attente
        }
        None => {
            nationaux::remettre_en_attente(pool, ctx, qui).await?;
            true
        }
    };
    let fait = if attend {
        format!("{} attend de nouveau son résultat.", e.nom)
    } else {
        format!("{} : résultat retiré.", e.nom)
    };
    revoir(pool, ctx, vue, annee, &code, le, fait).await
}

// --- La liste à afficher ----------------------------------------------------------------------

/// Les admis d'un examen, par ordre alphabétique : toute l'école ou une classe.
pub async fn liste_des_admis(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    examen: &str,
    classe: Option<ClasseId>,
    le: Date,
) -> Result<ListeAdmis, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    let l = lire(&mut cx, ctx, annee, examen, le).await?;
    let ecole = sqlx::query_scalar!("SELECT nom FROM ecole WHERE id = $1", ctx.ecole_id.0)
        .fetch_one(&mut *cx)
        .await?;
    let siens: Vec<&Eleve> = l
        .eleves
        .iter()
        .filter(|e| classe.is_none_or(|c| e.classe == Some(c.0)))
        .collect();
    let lignes: Vec<LigneAdmis> = siens
        .iter()
        .filter(|e| e.releve.is_some())
        .map(|e| LigneAdmis {
            inscription: InscriptionId(e.inscription),
            nom_affiche: e.nom.clone(),
            classe: e
                .classe_nom
                .clone()
                .unwrap_or_else(|| "Sans classe".to_owned()),
            mention: e.mention.clone(),
        })
        .collect();
    if lignes.is_empty() {
        return Err(Erreur::metier(
            "AUCUN_ADMIS",
            "Aucun élève admis pour l'instant.",
        ));
    }
    let seule = classe.and_then(|_| lignes.first().map(|l| l.classe.clone()));
    Ok(ListeAdmis {
        ecole,
        annee: format!("Année scolaire {}", l.annee),
        titre: format!("Élèves admis au {}", l.examen.code),
        sous_titre: [
            Some(format!("{} · {}", l.examen.cycle, l.examen.niveau_libelle)),
            seule,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · "),
        mentions: lignes.iter().any(|l| l.mention.is_some()),
        bilan: format!(
            "{} sur {}",
            pluriel(lignes.len(), "élève admis", "élèves admis"),
            siens.len()
        ),
        lignes,
    })
}
