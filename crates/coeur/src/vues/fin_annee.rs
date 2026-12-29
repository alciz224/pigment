//! « Décisions de fin d'année » (B29, D-088) : la moyenne de l'année, ce que le moteur propose
//! (admis, redouble, attente de l'examen) et ce que l'école décide (D34). Rien ne s'écrit
//! d'office : on confirme les propositions que l'on a vues, ou l'on choisit élève par élève.

use std::collections::BTreeMap;

use domaine::annee::Centiemes;
use domaine::enums::{DecisionFinAnnee, Sexe, StatutAnnee};
use domaine::evaluation::tout_pres_de_la_moyenne;
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::bulletins::Suite;
use super::conduite::ClasseChoix;
use super::impayes::{AnneeChoix, annees};
use super::moyennes::{moyenne_fr, pluriel, rang_fr};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::contexte::Contexte;
use crate::evaluation::decisions::{
    DecisionsDeClasse, DemandeDecisions, EleveADecider, LigneDecision, decider, preparer_decisions,
};
use crate::examens::nationaux::SAISIR;

use DecisionFinAnnee::{Admis, EnAttenteExamen, Redouble};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeDecisions {
    #[default]
    Tous,
    ADecider,
    Admis,
    Redoublent,
    EnAttente,
    /// La moyenne a changé après une réouverture et la décision ne va plus de soi (D46).
    ARevoir,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueDecisions {
    pub annee: Option<AnneeScolaireId>,
    pub classe: Option<ClasseId>,
    pub groupe: Option<GroupeDecisions>,
    pub texte: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteDecisions {
    pub groupe: GroupeDecisions,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Une proposition que la personne a sous les yeux ; renvoyée telle quelle quand elle confirme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PropositionVue {
    pub inscription: InscriptionId,
    pub decision: DecisionFinAnnee,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AConfirmer {
    pub appel: String,
    pub a_savoir: Vec<String>,
    pub bouton: String,
    pub vues: Vec<PropositionVue>,
}

/// Une autre classe, ou une autre année, où il reste quelque chose à faire.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Ailleurs {
    pub annee: AnneeScolaireId,
    pub classe: Option<ClasseId>,
    pub phrase: String,
    pub bouton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SerieChoix {
    pub code: String,
    pub libelle: String,
}

/// Un niveau où un élève admis peut aller.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauChoix {
    pub code: String,
    pub libelle: String,
    pub series: Vec<SerieChoix>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DecisionChoix {
    pub decision: DecisionFinAnnee,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MoyenneVue {
    pub libelle: String,
    pub moyenne: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneFinAnnee {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub rang: Option<String>,
    pub moyenne: Option<String>,
    pub periodes: Vec<MoyenneVue>,
    /// « Admise · 7ème Année », « Proposé : redouble », « À décider ».
    pub etat: Option<String>,
    pub ton: &'static str,
    /// Ce qui demande attention, une phrase par ligne.
    pub signaux: Vec<String>,
    /// Pour information : « Redouble déjà cette année ».
    pub infos: Vec<String>,
    pub observation: Option<String>,
    pub a_decider: bool,
    pub modifiable: bool,
    /// Ce que le formulaire montre d'abord : la décision prise, sinon la proposition.
    pub decision: Option<DecisionFinAnnee>,
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub version: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranFinAnnee {
    pub titre: &'static str,
    pub resume: String,
    pub annees: Vec<AnneeChoix>,
    pub annee: Option<AnneeScolaireId>,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    /// Où en est la classe, et ce que l'on peut faire.
    pub nature: String,
    pub suite: Option<Suite>,
    pub ailleurs: Vec<Ailleurs>,
    pub a_confirmer: Option<AConfirmer>,
    /// À dire avant d'enregistrer, quand le choix ne se changera plus.
    pub definitif: Option<&'static str>,
    pub choix: Vec<DecisionChoix>,
    pub niveaux: Vec<NiveauChoix>,
    pub cartes: Vec<CarteDecisions>,
    pub lignes: Vec<LigneFinAnnee>,
    pub compte: String,
    pub vide: Option<String>,
    pub filtre: bool,
    pub bloque: Option<&'static str>,
    pub fait: Option<String>,
}

/// Une classe de l'année et ce qu'il lui reste.
struct Classe {
    id: Uuid,
    nom: String,
    groupe: String,
    eleves: i64,
    sans_decision: i64,
    en_attente: i64,
    /// Les périodes pas encore clôturées de son calendrier.
    ouvertes: Vec<String>,
    rouverte: bool,
}

impl Classe {
    fn prete(&self) -> bool {
        self.ouvertes.is_empty() && !self.rouverte
    }
    /// Ce qui attend l'école maintenant : les décisions, ou les résultats une fois l'année close.
    fn reste(&self, cloturee: bool) -> i64 {
        if cloturee {
            self.en_attente
        } else if self.prete() {
            self.sans_decision
        } else {
            0
        }
    }
}

async fn classes_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<Classe>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT c.id, c.nom, y.libelle || ' · ' || v.libelle AS "groupe!",
                  count(i.id) AS "eleves!",
                  count(i.id) FILTER (WHERE d.id IS NULL) AS "sans!",
                  count(i.id) FILTER (WHERE d.decision = 'en_attente_examen') AS "attente!",
                  ARRAY(SELECT ph.libelle FROM calendrier k
                          JOIN calendrier_periode cp ON cp.calendrier_id = k.id
                                                    AND cp.deleted_at IS NULL AND NOT cp.cloturee
                          JOIN periode ph ON ph.id = cp.periode_id
                         WHERE k.annee_scolaire_id = c.annee_scolaire_id AND k.cycle_id = c.cycle_id
                           AND k.deleted_at IS NULL
                         ORDER BY cp.date_debut) AS "ouvertes!: Vec<String>",
                  EXISTS (SELECT 1 FROM reouverture_periode r
                           WHERE r.classe_id = c.id AND r.fermee_le IS NULL
                             AND r.deleted_at IS NULL) AS "rouverte!"
             FROM classe c
             JOIN cycle y ON y.id = c.cycle_id
             JOIN niveau v ON v.id = c.niveau_id
             LEFT JOIN inscription i ON i.classe_id = c.id AND i.statut = 'inscrit'
                                    AND i.deleted_at IS NULL
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND EXISTS (SELECT 1 FROM calendrier k
                           WHERE k.annee_scolaire_id = c.annee_scolaire_id
                             AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL)
            GROUP BY c.id, y.id, v.id
            ORDER BY y.ordre, v.ordre, c.nom, c.id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Classe {
        id: r.id,
        nom: r.nom,
        groupe: r.groupe,
        eleves: r.eleves,
        sans_decision: r.sans,
        en_attente: r.attente,
        ouvertes: r.ouvertes,
        rouverte: r.rouverte,
    })
    .collect())
}

/// Les niveaux au-dessus de celui de la classe, dans l'ordre, avec leurs séries.
async fn niveaux_au_dessus(
    cx: &mut PgConnection,
    niveau: &str,
) -> Result<Vec<NiveauChoix>, Erreur> {
    let mut v: Vec<NiveauChoix> = Vec::new();
    for r in sqlx::query!(
        r#"SELECT n.code, n.libelle, s.code AS "serie?", s.libelle AS "serie_libelle?"
             FROM niveau x JOIN cycle cx ON cx.id = x.cycle_id
             JOIN niveau n ON n.deleted_at IS NULL AND n.actif
             JOIN cycle cn ON cn.id = n.cycle_id AND cn.deleted_at IS NULL AND cn.actif
             LEFT JOIN niveau_serie ns ON ns.niveau_id = n.id AND ns.deleted_at IS NULL
             LEFT JOIN serie s ON s.id = ns.serie_id AND s.deleted_at IS NULL
            WHERE x.code = $1 AND x.deleted_at IS NULL
              AND (cn.ordre > cx.ordre OR (n.cycle_id = x.cycle_id AND n.ordre > x.ordre))
            ORDER BY cn.ordre, n.ordre, s.libelle"#,
        niveau
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if v.last().is_none_or(|n| n.code != r.code) {
            v.push(NiveauChoix {
                code: r.code,
                libelle: r.libelle,
                series: Vec::new(),
            });
        }
        if let (Some(n), Some(code), Some(libelle)) = (v.last_mut(), r.serie, r.serie_libelle) {
            n.series.push(SerieChoix { code, libelle });
        }
    }
    Ok(v)
}

/// Ce que la décision ne dit pas de l'élève.
struct Fiche {
    eleve: Uuid,
    fille: bool,
    redoublant: bool,
    /// Le niveau où il est déjà réinscrit une année suivante : code et libellé.
    reinscrit: Option<(String, String)>,
}

async fn fiches(cx: &mut PgConnection, classe: ClasseId) -> Result<BTreeMap<Uuid, Fiche>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT i.id, i.eleve_id, el.sexe, i.redoublant, s.code AS "code?", s.libelle AS "libelle?"
             FROM inscription i JOIN eleve el ON el.id = i.eleve_id
             JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
             LEFT JOIN LATERAL (
                 SELECT n.code, n.libelle FROM inscription j
                   JOIN annee_scolaire b ON b.id = j.annee_scolaire_id
                   JOIN niveau n ON n.id = j.niveau_id
                  WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                    AND j.deleted_at IS NULL AND b.date_debut > a.date_debut
                  ORDER BY b.date_debut, j.date_entree LIMIT 1) s ON true
            WHERE i.classe_id = $1 AND i.statut = 'inscrit' AND i.deleted_at IS NULL"#,
        classe.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.id,
            Fiche {
                eleve: r.eleve_id,
                fille: r.sexe == Sexe::Feminin.as_str(),
                redoublant: r.redoublant,
                reinscrit: r.code.zip(r.libelle),
            },
        )
    })
    .collect())
}

/// Une classe lue : ce que le moteur calcule, et les choix possibles.
struct Lecture {
    prep: DecisionsDeClasse,
    niveaux: Vec<NiveauChoix>,
    cloturee: bool,
}

impl Lecture {
    fn decidable(&self) -> bool {
        self.prep.periodes_cloturees && !self.cloturee
    }

    /// Juste sous la barre : le conseil regarde ces élèves un par un.
    fn tout_pres(&self, e: &EleveADecider) -> bool {
        e.proposition == Some(Redouble)
            && e.moyenne_exacte
                .is_some_and(|m| tout_pres_de_la_moyenne(m, self.prep.base_notation))
    }

    /// La série manque : le niveau suivant en a, et la sienne n'y existe pas.
    fn serie_a_choisir(&self, e: &EleveADecider) -> bool {
        e.serie_proposee.is_none() && self.niveaux.first().is_some_and(|n| !n.series.is_empty())
    }

    /// La moyenne ou le rang ont bougé depuis la décision (une réouverture, D46).
    fn perimee(&self, e: &EleveADecider) -> bool {
        self.decidable()
            && e.decision.as_ref().is_some_and(|d| {
                d.moyenne_annuelle != e.moyenne_annuelle || d.rang_annuel != e.rang_annuel
            })
    }

    /// La nouvelle moyenne propose autre chose qu'avant, et autre chose que la décision prise.
    fn a_revoir(&self, e: &EleveADecider) -> bool {
        let Some(d) = e.decision.as_ref().filter(|_| self.perimee(e)) else {
            return false;
        };
        let avant = e.proposer(
            &self.prep,
            d.moyenne_annuelle.map(|m| m.en_centiemes() as f64 / 100.0),
        );
        e.proposition != avant && e.proposition != Some(d.decision)
    }

    /// Ce qui se confirme en un geste : une proposition claire pour qui n'a pas de décision ; la
    /// même décision, avec sa nouvelle moyenne, quand une réouverture n'y change rien.
    fn a_confirmer(&self, e: &EleveADecider) -> Option<DecisionFinAnnee> {
        if !self.decidable() {
            return None;
        }
        match &e.decision {
            Some(d) => (self.perimee(e) && !self.a_revoir(e)).then_some(d.decision),
            None => e
                .proposition
                .filter(|p| !self.tout_pres(e) && !(*p == Admis && self.serie_a_choisir(e))),
        }
    }

    fn dans(&self, e: &EleveADecider, g: GroupeDecisions) -> bool {
        let d = e.decision.as_ref().map(|d| d.decision);
        match g {
            GroupeDecisions::Tous => true,
            GroupeDecisions::ADecider => d.is_none(),
            GroupeDecisions::Admis => d == Some(Admis),
            GroupeDecisions::Redoublent => d == Some(Redouble),
            GroupeDecisions::EnAttente => d == Some(EnAttenteExamen),
            GroupeDecisions::ARevoir => self.a_revoir(e),
        }
    }

    fn libelle_niveau(&self, code: &str) -> String {
        if code == self.prep.niveau.code {
            return self.prep.niveau.libelle.clone();
        }
        self.niveaux
            .iter()
            .find(|n| n.code == code)
            .map_or_else(|| code.to_owned(), |n| n.libelle.clone())
    }
}

/// « Admise en 7ème Année », « redouble », « attend l'examen » : la suite d'un nom.
fn verdict(d: DecisionFinAnnee, niveau: Option<&str>, fille: bool) -> String {
    let admis = if fille { "admise" } else { "admis" };
    match (d, niveau) {
        (Admis, Some(n)) => format!("{admis} en {n}"),
        (Admis, None) => format!("{admis}, fin de la scolarité"),
        (Redouble, _) => "redouble".into(),
        (EnAttenteExamen, _) => "attend l'examen".into(),
    }
}

fn minuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|p| p.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

fn majuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|p| p.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn ligne(l: &Lecture, e: &EleveADecider, f: &Fiche) -> LigneFinAnnee {
    // Une année clôturée montre ce qui a été figé.
    let (moyenne, rang) = match (&e.decision, l.cloturee) {
        (Some(d), true) => (d.moyenne_annuelle, d.rang_annuel),
        _ => (e.moyenne_annuelle, e.rang_annuel),
    };
    let partage = rang.is_some()
        && l.prep
            .eleves
            .iter()
            .filter(|x| x.rang_annuel == e.rang_annuel)
            .count()
            > 1;
    let suivant = l.prep.niveau_suivant.as_ref();
    let (etat, ton) = match (&e.decision, e.proposition) {
        (Some(d), _) => (
            Some(majuscule(&verdict(
                d.decision,
                d.niveau_suivant
                    .as_deref()
                    .map(|c| l.libelle_niveau(c))
                    .as_deref(),
                f.fille,
            ))),
            match d.decision {
                Admis => "bon",
                Redouble => "attention",
                EnAttenteExamen => "info",
            },
        ),
        (None, _) if !l.decidable() => (None, "neutre"),
        (None, Some(p)) => (
            Some(format!(
                "Proposition : {}",
                verdict(p, suivant.map(|n| n.libelle.as_str()), f.fille)
            )),
            "neutre",
        ),
        (None, None) => (Some("À décider".into()), "neutre"),
    };
    let mut signaux = Vec::new();
    if l.a_revoir(e)
        && let Some(d) = &e.decision
    {
        signaux.push(match (d.moyenne_annuelle, e.moyenne_annuelle) {
            (Some(a), Some(b)) => format!(
                "À revoir : la moyenne est passée de {} à {} depuis la décision",
                moyenne_fr(a),
                moyenne_fr(b)
            ),
            _ => "À revoir : la moyenne a changé depuis la décision".into(),
        });
    }
    if l.decidable() && e.decision.is_none() {
        if l.tout_pres(e) {
            signaux.push("Tout près de la moyenne : à regarder en conseil".into());
        } else if e.proposition.is_none() {
            signaux.push("Aucune moyenne cette année : à décider en conseil".into());
        } else if e.proposition == Some(Admis) && l.serie_a_choisir(e) {
            signaux.push(if e.releve {
                "Sur la liste des admis à l'examen : série à choisir pour la suite".into()
            } else {
                "Série à choisir pour la suite".into()
            });
        } else if e.releve {
            signaux.push("Sur la liste des admis à l'examen".into());
        }
    }
    let mut infos = Vec::new();
    if f.redoublant {
        infos.push("Redouble déjà cette année".to_owned());
    }
    if let Some((code, libelle)) = &f.reinscrit {
        let accord = match &e.decision {
            Some(d) if d.decision == EnAttenteExamen => false,
            Some(d) => d.niveau_suivant.as_deref() == Some(code),
            None => true,
        };
        if accord {
            infos.push(format!("Déjà réinscrit en {libelle}"));
        } else {
            signaux.push(format!(
                "Déjà réinscrit en {libelle} : pas en accord avec la décision, revoir la réinscription"
            ));
        }
    }
    let admis = suivant.map(|n| n.code.clone());
    let (niveau, serie) = match &e.decision {
        Some(d) if d.decision == Admis => (d.niveau_suivant.clone(), d.serie_suivante.clone()),
        _ => (admis, e.serie_proposee.clone()),
    };
    LigneFinAnnee {
        inscription: e.inscription,
        eleve: EleveId(f.eleve),
        nom_affiche: nom_affiche(&e.nom, &e.prenom, e.suffixe_homonyme),
        rang: rang.map(|r| rang_fr(r, partage, f.fille)),
        moyenne: moyenne.map(moyenne_fr),
        periodes: e
            .periodes
            .iter()
            .map(|p| MoyenneVue {
                libelle: p.libelle.clone(),
                moyenne: p.moyenne.map_or_else(|| "—".into(), moyenne_fr),
            })
            .collect(),
        etat,
        ton,
        signaux,
        infos,
        observation: e.decision.as_ref().and_then(|d| d.observation.clone()),
        a_decider: e.decision.is_none() && l.decidable(),
        modifiable: l.decidable()
            || (l.cloturee
                && e.decision
                    .as_ref()
                    .is_some_and(|d| d.decision == EnAttenteExamen)),
        // L'attente ne se choisit plus une fois l'année clôturée : rien n'est coché d'avance.
        decision: e
            .decision
            .as_ref()
            .map(|d| d.decision)
            .or(e.proposition)
            .filter(|d| !(l.cloturee && *d == EnAttenteExamen)),
        niveau,
        serie,
        version: e.decision.as_ref().map(|d| d.version),
    }
}

fn base_fr(base: Centiemes) -> String {
    let moitie = base.en_centiemes() / 2;
    if moitie % 100 == 0 {
        (moitie / 100).to_string()
    } else {
        moyenne_fr(Centiemes::depuis_centiemes(moitie))
    }
}

/// Le geste « tout confirmer » : ce qu'il fera, dit avant.
fn a_confirmer(l: &Lecture) -> Option<AConfirmer> {
    let mut vues = Vec::new();
    let (mut admis, mut redoublent, mut attendent, mut gardees) = (0, 0, 0, 0);
    for e in &l.prep.eleves {
        let Some(d) = l.a_confirmer(e) else { continue };
        vues.push(PropositionVue {
            inscription: e.inscription,
            decision: d,
        });
        match (&e.decision, d) {
            (Some(_), _) => gardees += 1,
            (None, Admis) => admis += 1,
            (None, Redouble) => redoublent += 1,
            (None, EnAttenteExamen) => attendent += 1,
        }
    }
    if vues.is_empty() {
        return None;
    }
    let nouvelles = vues.len() - gardees;
    let mut a_savoir = Vec::new();
    if admis > 0 {
        let ou = l
            .prep
            .niveau_suivant
            .as_ref()
            .map_or_else(|| "à la suite".into(), |n| format!("en {}", n.libelle));
        a_savoir.push(format!(
            "{} {ou}.",
            pluriel(admis, "élève passe", "élèves passent")
        ));
    }
    if redoublent > 0 {
        a_savoir.push(format!(
            "{} : moins de {} de moyenne sur l'année.",
            pluriel(redoublent, "élève redouble", "élèves redoublent"),
            base_fr(l.prep.base_notation)
        ));
    }
    if attendent > 0 {
        a_savoir.push(format!(
            "{} le résultat de l'examen.",
            pluriel(attendent, "élève attend", "élèves attendent")
        ));
    }
    if gardees > 0 {
        a_savoir.push(format!(
            "{} : seuls la moyenne et le rang de l'année sont mis à jour.",
            pluriel(
                gardees,
                "décision déjà prise ne change pas",
                "décisions déjà prises ne changent pas"
            )
        ));
    }
    let restent = l
        .prep
        .eleves
        .iter()
        .filter(|e| (e.decision.is_none() || l.a_revoir(e)) && l.a_confirmer(e).is_none())
        .count();
    if restent > 0 {
        a_savoir.push(format!(
            "{} à regarder un par un, {} pas dans ce geste.",
            pluriel(restent, "élève reste", "élèves restent"),
            if restent > 1 {
                "ils ne sont"
            } else {
                "il n'est"
            }
        ));
    }
    a_savoir.push("Une décision se change encore, jusqu'à la clôture de l'année.".into());
    let (appel, bouton) = if nouvelles > 0 {
        (
            if nouvelles > 1 {
                format!("Confirmer les {nouvelles} propositions")
            } else {
                "Confirmer la proposition".into()
            },
            format!(
                "Enregistrer {}",
                pluriel(nouvelles, "décision", "décisions")
            ),
        )
    } else {
        (
            "Mettre à jour les moyennes".into(),
            "Mettre à jour".to_owned(),
        )
    };
    Some(AConfirmer {
        appel,
        a_savoir,
        bouton,
        vues,
    })
}

/// L'écran entier. Sans classe demandée : la première où il reste quelque chose à décider.
pub async fn ecran_fin_annee(
    pool: &PgPool,
    ctx: &Contexte,
    d: &VueDecisions,
) -> Result<EcranFinAnnee, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    droits.exiger("decision.gerer")?;
    let texte = cle_de_comparaison(d.texte.as_deref().unwrap_or_default());
    let mut groupe = d.groupe.unwrap_or_default();
    let mut e = EcranFinAnnee {
        titre: "Décisions de fin d'année",
        resume: String::new(),
        annees: Vec::new(),
        annee: None,
        classes: Vec::new(),
        classe: None,
        nature: String::new(),
        suite: None,
        ailleurs: Vec::new(),
        a_confirmer: None,
        definitif: None,
        choix: Vec::new(),
        niveaux: Vec::new(),
        cartes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        vide: None,
        filtre: false,
        bloque: None,
        fait: None,
    };
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?.map(|t| t.0);
    let liste = annees(&mut cx, ctx, travail).await?;
    let Some(annee) = d
        .annee
        .filter(|a| liste.iter().any(|(x, _, _)| x == a))
        .or(travail)
        .or(liste.first().map(|(x, _, _)| *x))
    else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    e.annee = Some(annee);
    // Le résultat d'un examen tombe souvent après la clôture : l'année d'avant reste à portée.
    let attentes: BTreeMap<Uuid, i64> = sqlx::query!(
        r#"SELECT d.annee_scolaire_id AS annee, count(*) AS "n!"
             FROM decision_fin_annee d
             JOIN annee_scolaire a ON a.id = d.annee_scolaire_id AND a.statut = 'cloturee'
             JOIN inscription i ON i.id = d.inscription_id AND i.statut = 'inscrit'
                               AND i.deleted_at IS NULL
            WHERE d.ecole_id = $1 AND d.decision = 'en_attente_examen' AND d.deleted_at IS NULL
            GROUP BY 1"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.annee, r.n))
    .collect();
    for (a, libelle, _) in &liste {
        e.annees.push(AnneeChoix {
            annee: *a,
            libelle: libelle.clone(),
            choisie: *a == annee,
        });
        if *a != annee
            && let Some(n) = attentes.get(&a.0)
        {
            e.ailleurs.push(Ailleurs {
                annee: *a,
                classe: None,
                phrase: format!(
                    "{libelle} : {} encore le résultat d'un examen.",
                    pluriel(*n as usize, "élève attend", "élèves attendent")
                ),
                bouton: "Voir".into(),
            });
        }
    }
    let statut = sqlx::query_scalar!("SELECT statut FROM annee_scolaire WHERE id = $1", annee.0)
        .fetch_one(&mut *cx)
        .await?;
    let cloturee = statut == StatutAnnee::Cloturee.as_str();
    let classes = classes_de(&mut cx, ctx, annee).await?;
    e.classes = classes
        .iter()
        .map(|c| ClasseChoix {
            classe: ClasseId(c.id),
            libelle: match c.reste(cloturee) {
                0 => c.nom.clone(),
                n if cloturee => format!("{} · {n} en attente", c.nom),
                n => format!("{} · {n} à décider", c.nom),
            },
            groupe: c.groupe.clone(),
        })
        .collect();
    let Some(classe) = d
        .classe
        .and_then(|v| classes.iter().find(|c| c.id == v.0))
        .or_else(|| classes.iter().find(|c| c.reste(cloturee) > 0))
        .or_else(|| classes.iter().find(|c| c.eleves > 0))
        .or(classes.first())
    else {
        e.bloque = Some("Aucune classe pour cette année.");
        return Ok(e);
    };
    let id = ClasseId(classe.id);
    e.classe = Some(id);
    let fiches = fiches(&mut cx, id).await?;
    let sans_classe = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM inscription
            WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'inscrit'
              AND classe_id IS NULL AND deleted_at IS NULL"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    drop(cx);
    let prep = preparer_decisions(pool, ctx, id).await?;
    let mut cx = pool.acquire().await?;
    let niveaux = niveaux_au_dessus(&mut cx, &prep.niveau.code).await?;
    drop(cx);
    let l = Lecture {
        prep,
        niveaux,
        cloturee,
    };
    let combien = |g| l.prep.eleves.iter().filter(|x| l.dans(x, g)).count();
    let (total, reste, attente, revoir) = (
        l.prep.eleves.len(),
        combien(GroupeDecisions::ADecider),
        combien(GroupeDecisions::EnAttente),
        combien(GroupeDecisions::ARevoir),
    );
    // Un filtre dont la carte n'est plus là (« À revoir » vidé) montre toute la classe.
    if groupe == GroupeDecisions::ARevoir && revoir == 0 {
        groupe = GroupeDecisions::Tous;
    }
    e.filtre = groupe != GroupeDecisions::Tous || !texte.is_empty();
    e.resume = format!("{} · {}", classe.nom, pluriel(total, "élève", "élèves"));
    if total == 0 {
        e.vide = Some("Aucun élève dans cette classe.".into());
    } else if cloturee {
        e.nature = if attente > 0 {
            "Année clôturée : seuls les élèves qui attendaient l'examen se décident encore.".into()
        } else {
            "Année clôturée : les décisions ne changent plus.".into()
        };
    } else if !l.prep.periodes_cloturees {
        e.nature = if classe.ouvertes.is_empty() {
            "Classe rouverte pour une correction : les décisions reprendront quand la réouverture \
             sera terminée."
                .into()
        } else {
            format!(
                "Les décisions se prennent quand toutes les périodes sont clôturées. Reste : {}. \
                 En attendant, la moyenne est celle des périodes déjà clôturées.",
                classe.ouvertes.join(", ")
            )
        };
        if ["periode.cloturer", "reouverture.fermer"]
            .iter()
            .any(|p| droits.exiger(p).is_ok())
        {
            e.suite = Some(Suite {
                ecran: "notes.cloturer",
                bouton: "Clôturer la période",
            });
        }
    } else if reste > 0 {
        e.nature = "Rien n'est écrit d'office : confirmez les propositions, ou ouvrez un élève \
                    pour choisir."
            .into();
    } else {
        e.nature = "Toute la classe est décidée. Ouvrez un élève pour changer sa décision.".into();
    }
    if cloturee && attente > 0 {
        e.definitif = Some(
            "L'année est clôturée : pour revenir sur ce choix, passer par « Résultats des examens \
             nationaux ».",
        );
    }
    // La liste officielle se recopie en une fois, toutes classes ensemble.
    if attente > 0 && e.suite.is_none() && droits.exiger(SAISIR).is_ok() {
        e.suite = Some(Suite {
            ecran: "notes.examens_nationaux",
            bouton: "Résultats d'examens",
        });
    }
    if l.decidable() && reste == 0 && total > 0 {
        let ailleurs: Vec<&Classe> = classes
            .iter()
            .filter(|c| c.id != classe.id && c.sans_decision > 0)
            .collect();
        if let Some(c) = ailleurs.iter().find(|c| c.prete()) {
            let n: i64 = ailleurs.iter().map(|c| c.sans_decision).sum();
            e.ailleurs.push(Ailleurs {
                annee,
                classe: Some(ClasseId(c.id)),
                phrase: format!(
                    "Dans l'école, {} encore une décision ({}).",
                    pluriel(n as usize, "élève attend", "élèves attendent"),
                    pluriel(ailleurs.len(), "classe", "classes")
                ),
                bouton: format!("Ouvrir {}", c.nom),
            });
        } else if ailleurs.is_empty() {
            e.nature = if sans_classe > 0 {
                format!(
                    "Toutes les classes sont décidées. {} encore sans classe : il faut les \
                     répartir avant de clôturer l'année.",
                    pluriel(sans_classe as usize, "élève est", "élèves sont")
                )
            } else {
                "Toutes les décisions de l'école sont prises : l'année peut se clôturer.".into()
            };
        }
    }
    e.a_confirmer = a_confirmer(&l);
    if total > 0 && (l.prep.periodes_cloturees || reste < total) {
        let carte = |g, titre, detail: String, ton| CarteDecisions {
            groupe: g,
            titre,
            nombre: nombre(combien(g) as i64),
            detail,
            ton,
            actif: groupe == g,
        };
        e.cartes.push(carte(
            GroupeDecisions::Tous,
            "Élèves",
            "toute la classe".into(),
            "neutre",
        ));
        if !cloturee {
            e.cartes.push(carte(
                GroupeDecisions::ADecider,
                "À décider",
                "sans décision".into(),
                if reste > 0 { "attention" } else { "neutre" },
            ));
        }
        if revoir > 0 {
            e.cartes.push(carte(
                GroupeDecisions::ARevoir,
                "À revoir",
                "la moyenne a changé".into(),
                "alerte",
            ));
        }
        e.cartes.push(carte(
            GroupeDecisions::Admis,
            "Admis",
            l.prep
                .niveau_suivant
                .as_ref()
                .map_or_else(|| "fin de la scolarité".into(), |n| n.libelle.clone()),
            "bon",
        ));
        e.cartes.push(carte(
            GroupeDecisions::Redoublent,
            "Redoublent",
            format!("restent en {}", l.prep.niveau.libelle),
            "neutre",
        ));
        if l.prep.niveau_a_examen || attente > 0 {
            e.cartes.push(carte(
                GroupeDecisions::EnAttente,
                "En attente",
                "résultat d'examen".into(),
                "neutre",
            ));
        }
    }
    e.choix = vec![
        DecisionChoix {
            decision: Admis,
            libelle: "Admis".into(),
        },
        DecisionChoix {
            decision: Redouble,
            libelle: "Redouble".into(),
        },
    ];
    if l.prep.niveau_a_examen && !cloturee {
        e.choix.push(DecisionChoix {
            decision: EnAttenteExamen,
            libelle: "Attend l'examen".into(),
        });
    }
    let mut choisis: Vec<&EleveADecider> = l
        .prep
        .eleves
        .iter()
        .filter(|x| {
            l.dans(x, groupe)
                && (texte.is_empty()
                    || cle_de_comparaison(&format!("{} {} {}", x.nom, x.prenom, x.nom))
                        .contains(&texte))
        })
        .collect();
    // Les meilleurs d'abord ; sans moyenne à la fin, dans l'ordre des noms.
    choisis.sort_by_key(|x| x.rang_annuel.unwrap_or(u32::MAX));
    e.lignes = choisis
        .into_iter()
        .filter_map(|x| fiches.get(&x.inscription.0).map(|f| ligne(&l, x, f)))
        .collect();
    e.compte = if e.filtre {
        format!(
            "{} sur {}",
            e.lignes.len(),
            pluriel(total, "élève", "élèves")
        )
    } else {
        pluriel(total, "élève", "élèves")
    };
    if e.lignes.is_empty() && total > 0 {
        e.vide = Some(
            if !texte.is_empty() {
                "Aucun élève à ce nom."
            } else if groupe == GroupeDecisions::ADecider {
                "Tous les élèves ont leur décision."
            } else {
                "Aucun élève ici."
            }
            .into(),
        );
    }
    e.niveaux = l.niveaux;
    Ok(e)
}

/// La date de la décision : aujourd'hui, ramené dans l'année tant qu'elle n'est pas clôturée
/// (on décide souvent quelques jours après sa fin).
async fn date_de_decision(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    le: Date,
) -> Result<Date, Erreur> {
    let a = sqlx::query!(
        "SELECT a.date_debut, a.date_fin, a.statut FROM classe c
           JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
          WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL",
        classe.0,
        ctx.ecole_id.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable { entite: "classe" })?;
    Ok(if a.statut == StatutAnnee::Cloturee.as_str() {
        le.max(a.date_debut)
    } else {
        le.clamp(a.date_debut, a.date_fin)
    })
}

/// Enregistre les propositions que la personne a vues. Celles qui ont changé depuis ne sont pas
/// écrites : l'écran relu les montre.
pub async fn confirmer(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    vues: &[PropositionVue],
    le: Date,
) -> Result<EcranFinAnnee, Erreur> {
    let date = date_de_decision(pool, ctx, classe, le).await?;
    let prep = preparer_decisions(pool, ctx, classe).await?;
    let mut cx = pool.acquire().await?;
    let niveaux = niveaux_au_dessus(&mut cx, &prep.niveau.code).await?;
    drop(cx);
    // Une année clôturée n'a rien à confirmer : `decider` le refuse ligne par ligne.
    let l = Lecture {
        prep,
        niveaux,
        cloturee: false,
    };
    let eleves: BTreeMap<Uuid, &EleveADecider> =
        l.prep.eleves.iter().map(|e| (e.inscription.0, e)).collect();
    let mut lignes = Vec::with_capacity(vues.len());
    for v in vues {
        let Some(e) = eleves.get(&v.inscription.0) else {
            continue;
        };
        if l.a_confirmer(e) != Some(v.decision) {
            continue;
        }
        let prise = e.decision.as_ref();
        lignes.push(LigneDecision {
            inscription: v.inscription,
            decision: v.decision,
            niveau_suivant: prise.and_then(|d| d.niveau_suivant.clone()),
            serie_suivante: prise.and_then(|d| d.serie_suivante.clone()),
            observation: prise.and_then(|d| d.observation.clone()),
            version: prise.map(|d| d.version),
        });
    }
    let nouvelles = lignes.iter().filter(|x| x.version.is_none()).count();
    let demande = DemandeDecisions {
        classe,
        date,
        lignes,
    };
    let bilan = decider(pool, ctx, &demande).await?;
    let faites = bilan.enregistrees.len();
    let ecartees = vues.len() - faites;
    let mut fait = match faites {
        0 => "Aucune décision enregistrée.".to_owned(),
        n if nouvelles == 0 => format!(
            "{} : les décisions n'ont pas changé.",
            pluriel(n, "moyenne mise à jour", "moyennes mises à jour")
        ),
        n => format!(
            "{}.",
            pluriel(n, "décision enregistrée", "décisions enregistrées")
        ),
    };
    if ecartees > 0 {
        fait.push_str(&format!(
            " {} entre-temps : à regarder de nouveau.",
            pluriel(ecartees, "élève a changé", "élèves ont changé")
        ));
    }
    revoir(pool, ctx, classe, None, fait).await
}

/// Décide d'un élève. La vue reste celle où l'on travaille.
pub async fn choisir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueDecisions,
    classe: ClasseId,
    envoi: LigneDecision,
    le: Date,
) -> Result<EcranFinAnnee, Erreur> {
    let date = date_de_decision(pool, ctx, classe, le).await?;
    let qui = envoi.inscription;
    let demande = DemandeDecisions {
        classe,
        date,
        lignes: vec![envoi],
    };
    let bilan = decider(pool, ctx, &demande).await?;
    if let Some(r) = bilan.refus.into_iter().next() {
        return Err(Erreur::metier(r.code, r.message));
    }
    let tout = revoir(pool, ctx, classe, None, String::new()).await?;
    let fait = tout
        .lignes
        .iter()
        .find(|l| l.inscription == qui)
        .map(|l| {
            format!(
                "{} : {}.",
                l.nom_affiche,
                minuscule(l.etat.as_deref().unwrap_or_default())
            )
        })
        .unwrap_or_default();
    revoir(pool, ctx, classe, Some(vue), fait).await
}

async fn revoir(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    vue: Option<&VueDecisions>,
    fait: String,
) -> Result<EcranFinAnnee, Erreur> {
    let annee = sqlx::query_scalar!(
        "SELECT annee_scolaire_id FROM classe WHERE id = $1 AND ecole_id = $2",
        classe.0,
        ctx.ecole_id.0
    )
    .fetch_one(pool)
    .await?;
    let vue = VueDecisions {
        annee: Some(AnneeScolaireId(annee)),
        classe: Some(classe),
        groupe: vue.and_then(|v| v.groupe),
        texte: vue.and_then(|v| v.texte.clone()),
    };
    let mut e = ecran_fin_annee(pool, ctx, &vue).await?;
    e.fait = Some(fait);
    Ok(e)
}
