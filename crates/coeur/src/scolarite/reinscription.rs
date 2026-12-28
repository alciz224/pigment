//! Réinscription guidée par les décisions de fin d'année (D34, D25 ; SERVICES.md « Sous-étape
//! E3 »). Chaque réinscription passe par `inscrire` (élève connu : même matricule, tutelles
//! reconduites), dans sa propre transaction : une ligne refusée n'empêche pas les autres.

use std::collections::BTreeSet;

use domaine::enums::{Consequence, DecisionFinAnnee, StatutInscription};
use domaine::finances::message_de_blocage;
use domaine::id::{AnneeScolaireId, EleveId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::eleves::{DemandeInscription, EleveAInscrire, Inscrit, inscrire};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::finances::impayes::reinscriptions_bloquees;
use crate::rejouer;

/// Un élève de l'année précédente et ce que sa décision propose.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Reinscription {
    /// L'inscription de l'année précédente.
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub decision: Option<DecisionFinAnnee>,
    /// Niveau et série proposés (codes) : ceux de la décision.
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub redoublant: bool,
    pub deja_reinscrit: bool,
    /// D143 : la dette d'une année précédente bloque sa réinscription (message), si l'école
    /// l'a décidé. Calculé seulement pour qui n'est pas encore réinscrit.
    pub blocage: Option<String>,
}

struct Ligne {
    r: Reinscription,
}

/// L'année d'avant, par ses dates.
pub(crate) async fn precedente(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Option<Uuid>, Erreur> {
    let a = sqlx::query!(
        "SELECT annee_id, date_debut FROM annee_scolaire WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    Ok(sqlx::query_scalar!(
        "SELECT id FROM annee_scolaire WHERE ecole_id = $1 AND date_fin < $2 AND deleted_at IS NULL
          ORDER BY date_fin DESC LIMIT 1",
        ctx.ecole_id.0,
        a.date_debut
    )
    .fetch_optional(&mut *cx)
    .await?)
}

/// Une année ouverte qui en suit une autre : on y réinscrit.
pub(crate) struct AnneeOuverte {
    pub id: AnneeScolaireId,
    pub libelle: String,
    pub debut: Date,
    pub fin: Date,
}

/// Les années où l'on peut réinscrire, la plus récente d'abord : la suivante se prépare
/// pendant que l'actuelle se termine (D90 de la référence).
pub(crate) async fn annees_ouvertes(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<Vec<AnneeOuverte>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT s.id, a.libelle, s.date_debut, s.date_fin
             FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
            WHERE s.ecole_id = $1 AND s.deleted_at IS NULL AND s.statut <> 'cloturee'
              AND EXISTS (SELECT 1 FROM annee_scolaire x
                           WHERE x.ecole_id = s.ecole_id AND x.date_fin < s.date_debut
                             AND x.deleted_at IS NULL)
            ORDER BY s.date_debut DESC"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| AnneeOuverte {
        id: AnneeScolaireId(r.id),
        libelle: r.libelle,
        debut: r.date_debut,
        fin: r.date_fin,
    })
    .collect())
}

async fn lignes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<Ligne>, Erreur> {
    let mut cx = pool.acquire().await?;
    let Some(avant) = precedente(&mut cx, ctx, annee).await? else {
        return Ok(Vec::new());
    };
    let rows = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, el.nom, el.prenom, c.nom AS "classe?", d.decision AS "decision?",
                  n.code AS "niveau?", s.code AS "serie?",
                  EXISTS (SELECT 1 FROM inscription x
                           WHERE x.annee_scolaire_id = $3 AND x.eleve_id = i.eleve_id
                             AND x.statut = 'inscrit' AND x.deleted_at IS NULL) AS "deja!"
             FROM inscription i
             JOIN eleve el ON el.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
             LEFT JOIN serie s ON s.id = d.serie_suivante_id
            WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY c.nom, el.nom_recherche, el.prenom, i.id"#,
        avant,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    rows.into_iter()
        .map(|r| {
            let decision: Option<DecisionFinAnnee> = r.decision.map(|d| d.parse()).transpose()?;
            Ok(Ligne {
                r: Reinscription {
                    inscription: r.id.into(),
                    eleve: r.eleve_id.into(),
                    nom: r.nom,
                    prenom: r.prenom,
                    classe: r.classe,
                    redoublant: decision == Some(DecisionFinAnnee::Redouble),
                    decision,
                    niveau: r.niveau,
                    serie: r.serie,
                    deja_reinscrit: r.deja,
                    blocage: None,
                },
            })
        })
        .collect()
}

/// Les élèves inscrits en fin d'année précédente dans l'école, avec leur décision.
pub async fn proposer_reinscriptions(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<Reinscription>, Erreur> {
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
    tx.commit().await?;
    let mut v: Vec<Reinscription> = lignes(pool, ctx, annee)
        .await?
        .into_iter()
        .map(|l| l.r)
        .collect();
    let mut cx = pool.acquire().await?;
    let attendus: Vec<Uuid> = v
        .iter()
        .filter(|r| !r.deja_reinscrit)
        .map(|r| r.eleve.0)
        .collect();
    let bloques = reinscriptions_bloquees(&mut cx, ctx, &attendus, annee.0).await?;
    for r in &mut v {
        r.blocage = bloques
            .get(&r.eleve.0)
            .map(|b| message_de_blocage(Consequence::BloquerReinscription, b.restant));
    }
    Ok(v)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusReinscription {
    pub inscription: InscriptionId,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BilanReinscription {
    /// (inscription précédente, nouvelle inscription)
    pub reinscrits: Vec<(InscriptionId, Inscrit)>,
    pub refus: Vec<RefusReinscription>,
}

fn refus(inscription: InscriptionId, code: &str, message: &str) -> RefusReinscription {
    RefusReinscription {
        inscription,
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

/// Réinscrit dans `annee` les élèves des inscriptions précédentes données, au niveau de leur
/// décision. **Succès partiel.**
pub async fn reinscrire(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    precedentes: &[InscriptionId],
) -> Result<BilanReinscription, Erreur> {
    let choix: Vec<ChoixReinscription> = precedentes
        .iter()
        .map(|p| ChoixReinscription {
            inscription: *p,
            niveau: None,
            serie: None,
        })
        .collect();
    reinscrire_choix(pool, ctx, annee, &choix, None).await
}

/// Un élève à réinscrire, tel que la personne l'a vu.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChoixReinscription {
    /// L'inscription de l'année précédente.
    pub inscription: InscriptionId,
    /// Le niveau vu : si la décision a changé depuis, rien n'est écrit.
    pub niveau: Option<String>,
    /// La série choisie ; vide, celle de la décision.
    pub serie: Option<String>,
}

/// [`reinscrire`], avec le niveau vu, la série choisie et la date d'arrivée.
pub async fn reinscrire_choix(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    choix: &[ChoixReinscription],
    date_entree: Option<Date>,
) -> Result<BilanReinscription, Erreur> {
    let mut tx = pool.begin().await?;
    crate::base::operation_de_masse(&mut tx).await?;
    droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
    tx.commit().await?;
    let toutes = lignes(pool, ctx, annee).await?;
    let mut bilan = BilanReinscription::default();
    let mut vues = BTreeSet::new();
    for c in choix {
        let p = &c.inscription;
        if !vues.insert(p.0) {
            bilan.refus.push(refus(
                *p,
                "DEMANDE_EN_DOUBLE",
                "Cet élève figure deux fois dans la demande.",
            ));
            continue;
        }
        let Some(l) = toutes.iter().find(|l| l.r.inscription == *p) else {
            bilan.refus.push(refus(
                *p,
                "INTROUVABLE",
                "Cet élève n'était pas inscrit dans l'école en fin d'année précédente.",
            ));
            continue;
        };
        let niveau = match (l.r.decision, &l.r.niveau) {
            (None, _) => {
                bilan.refus.push(refus(
                    *p,
                    "SANS_DECISION",
                    "Cet élève n'a pas de décision de fin d'année.",
                ));
                continue;
            }
            (Some(DecisionFinAnnee::EnAttenteExamen), _) => {
                bilan.refus.push(refus(
                    *p,
                    "EN_ATTENTE_EXAMEN",
                    "Cet élève attend le résultat de son examen : trancher sa décision d'abord.",
                ));
                continue;
            }
            (Some(_), None) => {
                bilan.refus.push(refus(
                    *p,
                    "FIN_DE_SCOLARITE",
                    "Cet élève a fini sa scolarité dans l'école.",
                ));
                continue;
            }
            (Some(_), Some(n)) => n.clone(),
        };
        if c.niveau.as_ref().is_some_and(|vu| *vu != niveau) {
            bilan.refus.push(refus(
                *p,
                "DECISION_CHANGEE",
                "Sa décision de fin d'année a changé entre-temps : à regarder de nouveau.",
            ));
            continue;
        }
        let demande = DemandeInscription {
            annee,
            eleve: EleveAInscrire::Connu(l.r.eleve),
            niveau,
            serie: c.serie.clone().or_else(|| l.r.serie.clone()),
            date_entree,
            redoublant: l.r.redoublant,
        };
        match inscrire(pool, ctx, &demande).await {
            Ok(i) => bilan.reinscrits.push((*p, i)),
            Err(e @ (Erreur::Technique { .. } | Erreur::Interdit { .. })) => return Err(e),
            Err(e) => bilan
                .refus
                .push(refus(*p, e.code(), &e.message_utilisateur())),
        }
    }
    Ok(bilan)
}

/// Annule une réinscription faite par erreur (l'élève ne revient pas, mauvais niveau) : elle
/// disparaît avec ses frais, comme si elle n'avait pas été faite ; tout reste au journal
/// (D-089). Refusé dès qu'un paiement ou un fait de l'année s'y rattache : c'est alors un
/// départ. `eleve.gerer`.
pub async fn annuler_reinscription(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let i = super::inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        crate::annee::annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        if i.statut != StatutInscription::Inscrit {
            return Err(Erreur::metier(
                "ELEVE_PARTI",
                "Cet élève est déjà parti : sa réinscription ne s'annule plus.",
            ));
        }
        // Les frais verrouillés dans l'ordre de la caisse : un encaissement attend, ou passe avant.
        let frais = sqlx::query_scalar!(
            "SELECT id FROM frais_du WHERE inscription_id = $1 AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            inscription.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let r = sqlx::query!(
            r#"SELECT EXISTS (SELECT 1 FROM inscription a, inscription b
                               WHERE b.id = $1 AND a.eleve_id = b.eleve_id AND a.ecole_id = b.ecole_id
                                 AND a.annee_scolaire_id <> b.annee_scolaire_id
                                 AND a.deleted_at IS NULL) AS "ancien!",
                      EXISTS (SELECT 1 FROM paiement_ligne l JOIN paiement p ON p.id = l.paiement_id
                               WHERE l.frais_du_id = ANY($2) AND p.statut = 'valide'
                                 AND l.deleted_at IS NULL) AS "paye!",
                      (EXISTS (SELECT 1 FROM inscription x
                                WHERE (x.inscription_origine_id = $1
                                       OR (x.id = $1 AND x.inscription_origine_id IS NOT NULL))
                                  AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM note x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM absence x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM bulletin x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM distinction x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM decision_fin_annee x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM dispense x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM demande_portail x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM implication x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM sanction x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM conseil_discipline x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM note_conduite x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM transfert x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM transfert_recu x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM resultat_examen_blanc x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                       OR EXISTS (SELECT 1 FROM releve_examen_national x WHERE x.inscription_id = $1 AND x.deleted_at IS NULL)
                      ) AS "vecu!""#,
            inscription.0,
            &frais
        )
        .fetch_one(&mut *tx)
        .await?;
        if !r.ancien {
            return Err(Erreur::metier(
                "PAS_UNE_REINSCRIPTION",
                "Cet élève n'était pas dans l'école avant : ce n'est pas une réinscription.",
            ));
        }
        if r.paye {
            return Err(Erreur::metier(
                "REINSCRIPTION_PAYEE",
                "Des frais de cette année sont déjà payés : annuler d'abord le reçu à la caisse.",
            ));
        }
        if r.vecu {
            return Err(Erreur::metier(
                "REINSCRIPTION_COMMENCEE",
                "L'élève a déjà des notes, des absences ou un dossier cette année : c'est un départ, pas une erreur d'inscription.",
            ));
        }
        sqlx::query!(
            "UPDATE echeance_eleve SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE deleted_at IS NULL AND frais_du_id IN
                    (SELECT id FROM frais_du WHERE inscription_id = $1)",
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE reduction SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE deleted_at IS NULL AND frais_du_id IN
                    (SELECT id FROM frais_du WHERE inscription_id = $1)",
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE frais_du SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE deleted_at IS NULL AND inscription_id = $1",
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE tutelle SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE deleted_at IS NULL AND inscription_id = $1",
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE inscription SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE deleted_at IS NULL AND id = $1",
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        if let Some(c) = i.classe_id {
            super::recalculer_suffixes(&mut tx, ctx, c).await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}
