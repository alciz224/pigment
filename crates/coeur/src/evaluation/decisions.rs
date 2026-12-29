//! Décisions de fin d'année (D34, D42, D44 ; SERVICES.md « Sous-étape E3 »).
//!
//! La moyenne annuelle est celle des bulletins **valides** de l'élève sur toute sa chaîne
//! d'inscriptions de l'année dans l'école, rapprochés par période nationale et pondérés par le
//! calendrier de sa classe actuelle (D33, D42). Elle est figée sur la décision.
//!
//! Verrous : l'année en partage, puis les périodes du calendrier en partage (une clôture ou une
//! réouverture les prend pour modification, elle attend donc la décision), puis les décisions.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::{DecisionFinAnnee, StatutAnnee};
use domaine::evaluation::{arrondir, classer, moyenne_annuelle, proposer_decision};
use domaine::id::{ClasseId, DecisionId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::scolarite::facultatif;

// --- Lecture et calcul ---------------------------------------------------------------------

/// Un niveau, par son code (ce que manipule l'interface).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauVu {
    pub code: String,
    pub libelle: String,
}

/// La décision déjà prise.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DecisionLue {
    pub id: DecisionId,
    pub decision: DecisionFinAnnee,
    pub moyenne_annuelle: Option<Centiemes>,
    pub rang_annuel: Option<u32>,
    pub niveau_suivant: Option<String>,
    pub serie_suivante: Option<String>,
    pub date_decision: Date,
    pub observation: Option<String>,
    pub version: i64,
}

/// La moyenne générale d'un bulletin.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MoyenneDePeriode {
    pub libelle: String,
    pub moyenne: Option<Centiemes>,
}

/// Un élève de la classe face à sa décision.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EleveADecider {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub suffixe_homonyme: Option<i16>,
    #[serde(skip)]
    pub moyenne_exacte: Option<f64>,
    pub moyenne_annuelle: Option<Centiemes>,
    pub rang_annuel: Option<u32>,
    /// La moyenne de chaque période qui compte, dans l'ordre de l'année.
    pub periodes: Vec<MoyenneDePeriode>,
    /// Proposition (jamais écrite d'office).
    pub proposition: Option<DecisionFinAnnee>,
    /// Série proposée pour le niveau suivant : la sienne si ce niveau la propose.
    pub serie_proposee: Option<String>,
    pub decision: Option<DecisionLue>,
    /// Son relevé d'examen national est enregistré : il est admis (D111).
    pub releve: bool,
}

impl EleveADecider {
    /// Ce que le moteur propose : le relevé prouve l'admission, sinon la règle de D-023.
    pub(crate) fn proposer(
        &self,
        c: &DecisionsDeClasse,
        m: Option<f64>,
    ) -> Option<DecisionFinAnnee> {
        proposition(self.releve, c.niveau_a_examen, false, m, c.base_notation)
    }
}

fn proposition(
    releve: bool,
    niveau_a_examen: bool,
    maternelle: bool,
    moyenne: Option<f64>,
    base: Centiemes,
) -> Option<DecisionFinAnnee> {
    if releve {
        return Some(DecisionFinAnnee::Admis);
    }
    proposer_decision(niveau_a_examen, maternelle, moyenne, base)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DecisionsDeClasse {
    pub classe: ClasseId,
    pub base_notation: Centiemes,
    pub niveau: NiveauVu,
    /// Le niveau d'après ; vide après la terminale.
    pub niveau_suivant: Option<NiveauVu>,
    /// Dernier niveau d'un cycle à examen (CEE, BEPC, BAC).
    pub niveau_a_examen: bool,
    /// Toutes les périodes clôturées et aucune réouverture : les décisions peuvent se prendre.
    pub periodes_cloturees: bool,
    pub eleves: Vec<EleveADecider>,
}

/// Ce que la décision a besoin de savoir de la classe.
struct ClasseLue {
    annee: Uuid,
    niveau: Uuid,
    calendrier: Uuid,
    base: Centiemes,
}

async fn lire_classe(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: ClasseId,
) -> Result<ClasseLue, Erreur> {
    let c = sqlx::query!(
        r#"SELECT c.annee_scolaire_id, c.niveau_id, k.id AS calendrier_id,
                  (k.base_notation * 100)::int8 AS "base!"
             FROM classe c
             JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id AND k.cycle_id = c.cycle_id
                              AND k.deleted_at IS NULL
            WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL"#,
        classe.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "classe" })?;
    Ok(ClasseLue {
        annee: c.annee_scolaire_id,
        niveau: c.niveau_id,
        calendrier: c.calendrier_id,
        base: Centiemes::depuis_centiemes(c.base),
    })
}

/// Le calendrier est-il entièrement clôturé, sans réouverture pour la classe ? `verrouiller` :
/// prend ses périodes en partage (une clôture ou une réouverture attend alors la décision).
async fn periodes_cloturees(
    cx: &mut PgConnection,
    c: &ClasseLue,
    classe: ClasseId,
    verrouiller: bool,
) -> Result<bool, Erreur> {
    let ouvertes = if verrouiller {
        sqlx::query_scalar!(
            r#"SELECT count(*) FILTER (WHERE NOT cloturee) AS "n!" FROM
                 (SELECT cloturee FROM calendrier_periode
                   WHERE calendrier_id = $1 AND deleted_at IS NULL ORDER BY id FOR SHARE) p"#,
            c.calendrier
        )
        .fetch_one(&mut *cx)
        .await?
    } else {
        sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM calendrier_periode
                WHERE calendrier_id = $1 AND deleted_at IS NULL AND NOT cloturee"#,
            c.calendrier
        )
        .fetch_one(&mut *cx)
        .await?
    };
    let rouvertes = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM reouverture_periode
            WHERE classe_id = $1 AND fermee_le IS NULL AND deleted_at IS NULL"#,
        classe.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(ouvertes == 0 && rouvertes == 0)
}

/// Le niveau de la classe, celui d'après, et ce qui change la proposition.
struct Niveaux {
    actuel: NiveauVu,
    suivant: Option<(Uuid, NiveauVu)>,
    /// Il finit un cycle à examen.
    examen: bool,
    /// La maternelle n'a pas de notes : le passage est proposé **[HYPOTHÈSE]** (D-088).
    maternelle: bool,
}

async fn niveaux(cx: &mut PgConnection, niveau: Uuid) -> Result<Niveaux, Erreur> {
    let n = sqlx::query!(
        r#"SELECT n.code, n.libelle,
                  c.code IN ('PRIMAIRE', 'COLLEGE', 'LYCEE')
                  AND n.ordre = (SELECT max(ordre) FROM niveau x WHERE x.cycle_id = n.cycle_id
                                    AND x.deleted_at IS NULL) AS "examen!",
                  c.code = 'PRESCOLAIRE' AS "maternelle!",
                  s.id AS "suivant_id?", s.code AS "suivant_code?", s.libelle AS "suivant_libelle?"
             FROM niveau n JOIN cycle c ON c.id = n.cycle_id
             LEFT JOIN niveau s ON s.id = outil_niveau_suivant(n.id)
            WHERE n.id = $1"#,
        niveau
    )
    .fetch_one(&mut *cx)
    .await?;
    let suivant = match (n.suivant_id, n.suivant_code, n.suivant_libelle) {
        (Some(id), Some(code), Some(libelle)) => Some((id, NiveauVu { code, libelle })),
        _ => None,
    };
    Ok(Niveaux {
        actuel: NiveauVu {
            code: n.code,
            libelle: n.libelle,
        },
        suivant,
        examen: n.examen,
        maternelle: n.maternelle,
    })
}

/// Les élèves inscrits dans la classe, leur moyenne et leur rang annuels, leur décision.
async fn calculer(
    cx: &mut PgConnection,
    c: &ClasseLue,
    classe: ClasseId,
    niveaux: &Niveaux,
) -> Result<Vec<EleveADecider>, Erreur> {
    let inscrits = sqlx::query!(
        r#"SELECT i.id, el.nom, el.prenom, i.suffixe_homonyme, s.code AS "serie?",
                  EXISTS (SELECT 1 FROM releve_examen_national r
                           WHERE r.inscription_id = i.id AND r.deleted_at IS NULL) AS "releve!"
             FROM inscription i JOIN eleve el ON el.id = i.eleve_id
             LEFT JOIN serie s ON s.id = i.serie_id
            WHERE i.classe_id = $1 AND i.statut = 'inscrit' AND i.deleted_at IS NULL
            ORDER BY el.nom_recherche, el.prenom, i.id"#,
        classe.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = inscrits.iter().map(|i| i.id).collect();

    // Un bulletin valide par période nationale (le plus récent), sur toute la chaîne.
    let mut detail: BTreeMap<Uuid, Vec<(Date, MoyenneDePeriode)>> = BTreeMap::new();
    let mut periodes: BTreeMap<Uuid, Vec<(Centiemes, Option<f64>)>> = BTreeMap::new();
    for b in sqlx::query!(
        r#"SELECT DISTINCT ON (i.id, bp.periode_id) i.id AS inscription,
                  (cp.poids_moyenne_annuelle * 100)::int8 AS "poids!",
                  b.moyenne_generale::float8 AS moyenne, cp.date_debut, ph.libelle
             FROM inscription i
             JOIN inscription j ON j.eleve_id = i.eleve_id AND j.annee_scolaire_id = i.annee_scolaire_id
                               AND j.deleted_at IS NULL
             JOIN bulletin b ON b.inscription_id = j.id AND b.statut = 'valide' AND b.deleted_at IS NULL
             JOIN calendrier_periode bp ON bp.id = b.calendrier_periode_id
             JOIN calendrier_periode cp ON cp.calendrier_id = $2 AND cp.periode_id = bp.periode_id
                                       AND cp.deleted_at IS NULL
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE i.id = ANY($1)
            ORDER BY i.id, bp.periode_id, b.date_generation DESC"#,
        &ids,
        c.calendrier
    )
    .fetch_all(&mut *cx)
    .await?
    {
        detail.entry(b.inscription).or_default().push((
            b.date_debut,
            MoyenneDePeriode {
                libelle: b.libelle,
                moyenne: b.moyenne.map(arrondir),
            },
        ));
        periodes
            .entry(b.inscription)
            .or_default()
            .push((Centiemes::depuis_centiemes(b.poids), b.moyenne));
    }
    let moyennes: Vec<(Uuid, Option<f64>)> = ids
        .iter()
        .map(|i| (*i, periodes.get(i).and_then(|p| moyenne_annuelle(p))))
        .collect();
    let rangs = classer(&moyennes);

    let mut decisions: BTreeMap<Uuid, DecisionLue> = BTreeMap::new();
    for d in sqlx::query!(
        r#"SELECT d.id, d.inscription_id, d.decision, (d.moyenne_annuelle * 100)::int8 AS moyenne,
                  d.rang_annuel, n.code AS "niveau?", s.code AS "serie?", d.date_decision,
                  d.observation, d.version
             FROM decision_fin_annee d
             LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
             LEFT JOIN serie s ON s.id = d.serie_suivante_id
            WHERE d.inscription_id = ANY($1) AND d.deleted_at IS NULL"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    {
        decisions.insert(
            d.inscription_id,
            DecisionLue {
                id: d.id.into(),
                decision: d.decision.parse()?,
                moyenne_annuelle: d.moyenne.map(Centiemes::depuis_centiemes),
                rang_annuel: d.rang_annuel.map(|r| r as u32),
                niveau_suivant: d.niveau,
                serie_suivante: d.serie,
                date_decision: d.date_decision,
                observation: d.observation,
                version: d.version,
            },
        );
    }

    let series_suivantes: BTreeSet<String> = match niveaux.suivant.as_ref().map(|s| s.0) {
        Some(n) => sqlx::query_scalar!(
            "SELECT s.code FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
              WHERE ns.niveau_id = $1 AND ns.deleted_at IS NULL",
            n
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .collect(),
        None => BTreeSet::new(),
    };

    Ok(inscrits
        .into_iter()
        .zip(moyennes)
        .map(|(i, (_, m))| EleveADecider {
            inscription: i.id.into(),
            nom: i.nom,
            prenom: i.prenom,
            suffixe_homonyme: i.suffixe_homonyme,
            moyenne_exacte: m,
            moyenne_annuelle: m.map(arrondir),
            rang_annuel: rangs.get(&i.id).copied().flatten(),
            periodes: {
                let mut p = detail.remove(&i.id).unwrap_or_default();
                p.sort_by_key(|(debut, _)| *debut);
                p.into_iter().map(|(_, m)| m).collect()
            },
            proposition: proposition(i.releve, niveaux.examen, niveaux.maternelle, m, c.base),
            serie_proposee: i.serie.filter(|s| series_suivantes.contains(s)),
            decision: decisions.remove(&i.id),
            releve: i.releve,
        })
        .collect())
}

/// Les élèves d'une classe, leur moyenne et leur rang annuels, la proposition et la décision.
pub async fn preparer_decisions(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
) -> Result<DecisionsDeClasse, Erreur> {
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger("decision.gerer")?;
    let c = lire_classe(&mut tx, ctx, classe).await?;
    let n = niveaux(&mut tx, c.niveau).await?;
    let fermees = periodes_cloturees(&mut tx, &c, classe, false).await?;
    let eleves = calculer(&mut tx, &c, classe, &n).await?;
    tx.commit().await?;
    Ok(DecisionsDeClasse {
        classe,
        base_notation: c.base,
        niveau: n.actuel,
        niveau_suivant: n.suivant.map(|s| s.1),
        niveau_a_examen: n.examen,
        periodes_cloturees: fermees,
        eleves,
    })
}

// --- Décider -------------------------------------------------------------------------------

/// Une ligne de la feuille des décisions.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct LigneDecision {
    pub inscription: InscriptionId,
    pub decision: DecisionFinAnnee,
    /// Code du niveau suivant ; vide = le niveau proposé (admis) ou le sien (redouble).
    pub niveau_suivant: Option<String>,
    /// Code de la série ; vide = la sienne si le niveau suivant la propose.
    pub serie_suivante: Option<String>,
    pub observation: Option<String>,
    /// Version lue ; vide pour une décision pas encore prise.
    pub version: Option<i64>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeDecisions {
    pub classe: ClasseId,
    pub date: Date,
    pub lignes: Vec<LigneDecision>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DecisionEnregistree {
    pub inscription: InscriptionId,
    pub decision: DecisionId,
    pub version: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusDecision {
    pub inscription: InscriptionId,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BilanDecisions {
    pub enregistrees: Vec<DecisionEnregistree>,
    pub refus: Vec<RefusDecision>,
}

fn refus(inscription: InscriptionId, code: &'static str, message: &str) -> RefusDecision {
    RefusDecision {
        inscription,
        code,
        message: message.to_owned(),
    }
}

const CHANGEE: &str =
    "Cette décision a été modifiée entre-temps par quelqu'un d'autre : rechargez la feuille.";

/// Écrit les décisions d'une classe. Une ligne fautive n'empêche pas les autres.
pub async fn decider(
    pool: &PgPool,
    ctx: &Contexte,
    demande: &DemandeDecisions,
) -> Result<BilanDecisions, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("decision.gerer")?;
        let classe = demande.classe;
        let c = lire_classe(&mut tx, ctx, classe).await?;
        let a = sqlx::query!(
            "SELECT statut, date_debut, date_fin FROM annee_scolaire WHERE id = $1 FOR SHARE",
            c.annee
        )
        .fetch_one(&mut *tx)
        .await?;
        let cloturee = a.statut == StatutAnnee::Cloturee.as_str();
        // D34 : après la clôture, seule l'attente d'examen se tranche ; le calendrier est
        // alors forcément clôturé.
        if !cloturee && !periodes_cloturees(&mut tx, &c, classe, true).await? {
            return Err(Erreur::metier(
                "PERIODES_NON_CLOTUREES",
                "Toutes les périodes doivent être clôturées (et aucune rouverte pour la classe) avant les décisions.",
            ));
        }
        // Après la clôture, le résultat d'examen peut tomber après la fin de l'année.
        if demande.date < a.date_debut || (demande.date > a.date_fin && !cloturee) {
            return Err(Erreur::validation(
                "DATE_INVALIDE",
                "La date de décision doit tomber dans l'année scolaire.",
            ));
        }
        let n = niveaux(&mut tx, c.niveau).await?;
        let suivant_id = n.suivant.as_ref().map(|s| s.0);
        // Les inscriptions de la classe se lisent en partage : un départ ou un changement de
        // classe attend la décision.
        sqlx::query_scalar!(
            "SELECT id FROM inscription WHERE classe_id = $1 AND statut = 'inscrit'
               AND deleted_at IS NULL ORDER BY id FOR SHARE",
            classe.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let eleves: BTreeMap<Uuid, EleveADecider> = calculer(&mut tx, &c, classe, &n)
            .await?
            .into_iter()
            .map(|e| (e.inscription.0, e))
            .collect();
        let ids: Vec<Uuid> = eleves.keys().copied().collect();
        let verrouillees: BTreeMap<Uuid, (Uuid, i64)> = sqlx::query!(
            "SELECT id, inscription_id, version FROM decision_fin_annee
              WHERE inscription_id = ANY($1) AND deleted_at IS NULL ORDER BY id FOR UPDATE",
            &ids
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|d| (d.inscription_id, (d.id, d.version)))
        .collect();
        let serie_actuelle: BTreeMap<Uuid, Option<Uuid>> = sqlx::query!(
            "SELECT id, serie_id FROM inscription WHERE id = ANY($1)",
            &ids
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|i| (i.id, i.serie_id))
        .collect();
        let codes_niveaux: BTreeMap<String, Uuid> =
            sqlx::query!("SELECT id, code FROM niveau WHERE deleted_at IS NULL AND actif")
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|n| (n.code, n.id))
                .collect();
        // (niveau, code de série) → série.
        let series: BTreeMap<(Uuid, String), Uuid> = sqlx::query!(
            "SELECT ns.niveau_id, s.id, s.code FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
              WHERE ns.deleted_at IS NULL AND s.deleted_at IS NULL"
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| ((r.niveau_id, r.code), r.id))
        .collect();
        let a_des_series = |n: Uuid| series.keys().any(|(x, _)| *x == n);

        let mut bilan = BilanDecisions::default();
        let mut vues = BTreeSet::new();
        for l in &demande.lignes {
            let qui = l.inscription;
            if !vues.insert(qui.0) {
                bilan.refus.push(refus(qui, "DEMANDE_EN_DOUBLE", "Cet élève figure deux fois dans la feuille."));
                continue;
            }
            let Some(e) = eleves.get(&qui.0) else {
                bilan.refus.push(refus(qui, "ELEVE_AUTRE_CLASSE", "Cet élève n'est pas inscrit dans cette classe."));
                continue;
            };
            let existante = verrouillees.get(&qui.0);
            if existante.map(|(_, v)| *v) != l.version {
                bilan.refus.push(refus(qui, "MODIFIEE_ENTRE_TEMPS", CHANGEE));
                continue;
            }
            if cloturee
                && !(e.decision.as_ref().map(|d| d.decision) == Some(DecisionFinAnnee::EnAttenteExamen)
                    && l.decision != DecisionFinAnnee::EnAttenteExamen)
            {
                bilan.refus.push(refus(
                    qui,
                    "ANNEE_CLOTUREE",
                    "L'année est clôturée : seule une décision en attente d'examen passe à admis ou redouble.",
                ));
                continue;
            }
            // Le niveau suivant.
            let demande_niveau = match l.niveau_suivant.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                None => None,
                Some(code) => match codes_niveaux.get(code) {
                    Some(n) => Some(*n),
                    None => {
                        bilan.refus.push(refus(qui, "NIVEAU_INCONNU", "Niveau inconnu."));
                        continue;
                    }
                },
            };
            let niveau = match l.decision {
                DecisionFinAnnee::EnAttenteExamen => {
                    if demande_niveau.is_some() {
                        bilan.refus.push(refus(
                            qui,
                            "DECISION_INCOHERENTE",
                            "Une attente d'examen n'indique pas encore de niveau.",
                        ));
                        continue;
                    }
                    None
                }
                DecisionFinAnnee::Redouble => {
                    if demande_niveau.is_some_and(|n| n != c.niveau) {
                        bilan.refus.push(refus(qui, "DECISION_INCOHERENTE", "Un élève qui redouble reste dans son niveau."));
                        continue;
                    }
                    Some(c.niveau)
                }
                DecisionFinAnnee::Admis => match demande_niveau.or(suivant_id) {
                    Some(n) if n == c.niveau => {
                        bilan.refus.push(refus(qui, "DECISION_INCOHERENTE", "Un élève admis change de niveau."));
                        continue;
                    }
                    Some(n) => Some(n),
                    None => None,
                },
            };
            // La série : demandée, sinon la sienne si le niveau la propose.
            let serie = match niveau {
                None => None,
                Some(n) => {
                    let demandee = l.serie_suivante.as_deref().map(str::trim).filter(|s| !s.is_empty());
                    match demandee {
                        Some(code) => match series.get(&(n, code.to_owned())) {
                            Some(s) => Some(*s),
                            None => {
                                bilan.refus.push(refus(qui, "SERIE_INCONNUE", "Cette série n'existe pas pour ce niveau."));
                                continue;
                            }
                        },
                        None => serie_actuelle
                            .get(&qui.0)
                            .copied()
                            .flatten()
                            .filter(|s| series.iter().any(|((x, _), id)| *x == n && id == s)),
                    }
                }
            };
            if let Some(n) = niveau
                && serie.is_none()
                && a_des_series(n)
            {
                bilan.refus.push(refus(qui, "SERIE_REQUISE", "Le niveau suivant a des séries : indiquer la série."));
                continue;
            }
            let observation = facultatif(l.observation.as_deref());
            let ecrite = match existante {
                Some((id, version)) if cloturee => sqlx::query_scalar!(
                    "UPDATE decision_fin_annee
                        SET decision = $3, niveau_suivant_id = $4, serie_suivante_id = $5,
                            date_decision = $6, observation = $7, modifie_par = $8, appareil_id = $9
                      WHERE id = $1 AND version = $2 RETURNING version",
                    id,
                    version,
                    l.decision.as_str(),
                    niveau,
                    serie,
                    demande.date,
                    observation,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .fetch_optional(&mut *tx)
                .await?
                .map(|v| (*id, v)),
                Some((id, version)) => sqlx::query_scalar!(
                    "UPDATE decision_fin_annee
                        SET decision = $3, niveau_suivant_id = $4, serie_suivante_id = $5,
                            date_decision = $6, observation = $7, base_notation = $8::int8 / 100.0,
                            moyenne_annuelle = $9::int8 / 100.0, rang_annuel = $10,
                            modifie_par = $11, appareil_id = $12
                      WHERE id = $1 AND version = $2 RETURNING version",
                    id,
                    version,
                    l.decision.as_str(),
                    niveau,
                    serie,
                    demande.date,
                    observation,
                    c.base.en_centiemes(),
                    e.moyenne_annuelle.map(Centiemes::en_centiemes),
                    e.rang_annuel.map(|r| r as i32),
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .fetch_optional(&mut *tx)
                .await?
                .map(|v| (*id, v)),
                None => {
                    let id = Uuid::now_v7();
                    sqlx::query_scalar!(
                        "INSERT INTO decision_fin_annee
                                (id, ecole_id, annee_scolaire_id, inscription_id, decision, base_notation,
                                 moyenne_annuelle, rang_annuel, niveau_suivant_id, serie_suivante_id,
                                 date_decision, observation, modifie_par, appareil_id)
                         VALUES ($1, $2, $3, $4, $5, $6::int8 / 100.0, $7::int8 / 100.0, $8, $9, $10,
                                 $11, $12, $13, $14)
                         ON CONFLICT (inscription_id) WHERE deleted_at IS NULL DO NOTHING
                         RETURNING version",
                        id,
                        ctx.ecole_id.0,
                        c.annee,
                        qui.0,
                        l.decision.as_str(),
                        c.base.en_centiemes(),
                        e.moyenne_annuelle.map(Centiemes::en_centiemes),
                        e.rang_annuel.map(|r| r as i32),
                        niveau,
                        serie,
                        demande.date,
                        observation,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .fetch_optional(&mut *tx)
                    .await?
                    .map(|v| (id, v))
                }
            };
            match ecrite {
                Some((id, version)) => bilan.enregistrees.push(DecisionEnregistree {
                    inscription: qui,
                    decision: id.into(),
                    version,
                }),
                None => bilan.refus.push(refus(qui, "MODIFIEE_ENTRE_TEMPS", CHANGEE)),
            }
        }
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}
