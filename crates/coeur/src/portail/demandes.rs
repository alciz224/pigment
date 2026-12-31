//! P3 : les demandes du portail (SERVICES.md « Sous-étape P3 » ; D78, D79 ; D-036).
//!
//! Le parent écrit sa demande **au cloud** ; elle descend à son école, seule à y répondre.
//! La réponse vit dans sa propre table, écrite par l'école seule, et remonte : aucune ligne
//! n'a deux auteurs (D-036). Accepter ne change rien d'autre, sauf si la personne qui traite
//! choisit d'appliquer le changement dans la même action, avec ses propres permissions
//! (**[AMÉLIORATION]**).

use domaine::discipline::{ANNULER, EtatSanction};
use domaine::enums::{Justificatif, StatutAbsence, StatutReponse, TypeDemande};
use domaine::id::{AbsenceId, DemandePortailId, InscriptionId, UtilisateurId};
use domaine::portail::{
    DEMANDES_PAR_JOUR, EtatDemande, etat_demande, hors_delai, verifier_contenu, verifier_decision,
    verifier_explication, verifier_retrait,
};
use domaine::valeurs::Telephone;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::lecture::{Lien, acces, chaine, compte_actif};
use crate::acces::droits;
use crate::assiduite::justification::{
    BilanJustification, DemandeJustification, justifier_dans, motif_par_code,
};
use crate::contexte::Contexte;
use crate::discipline::sanctions::{annuler_dans, sanction_verrouillee};
use crate::{Erreur, rejouer};

pub const ENVOYER: &str = super::lecture::DEMANDER;
pub const TRAITER: &str = "demande_portail.traiter";

/// Ce que le parent demande.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Objet {
    /// Justifier une absence, avec le motif proposé (code national : MALADIE…).
    JustificationAbsence {
        absence: AbsenceId,
        #[serde(default)]
        motif: Option<String>,
    },
    /// Le tuteur propose son nouveau numéro.
    ModificationContact {
        telephone: String,
    },
    RecoursSanction {
        sanction: Uuid,
    },
    Message,
}

impl Objet {
    fn genre(&self) -> TypeDemande {
        match self {
            Objet::JustificationAbsence { .. } => TypeDemande::JustificationAbsence,
            Objet::ModificationContact { .. } => TypeDemande::ModificationContact,
            Objet::RecoursSanction { .. } => TypeDemande::RecoursSanction,
            Objet::Message => TypeDemande::Message,
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct NouvelleDemande {
    pub inscription: InscriptionId,
    pub objet: Objet,
    #[serde(default)]
    pub contenu: String,
    /// **[AMÉLIORATION]** Donnée avec le formulaire : la même demande renvoyée après une
    /// coupure (elle était arrivée, pas la réponse) n'est écrite qu'une fois.
    #[serde(default)]
    pub cle: Option<Uuid>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DemandeEnvoyee {
    pub id: DemandePortailId,
    /// La justification arrive après le délai de l'école : elle reste envoyée, l'école
    /// décide (D51).
    pub hors_delai: bool,
    /// « C'est envoyé. »
    pub phrase: &'static str,
}

impl DemandeEnvoyee {
    fn nouvelle(id: Uuid, hors_delai: bool) -> Self {
        DemandeEnvoyee {
            id: DemandePortailId(id),
            hors_delai,
            phrase: "C'est envoyé.",
        }
    }
}

/// La demande déjà arrivée sous cette clé : la même, ou une autre que la personne a récrite
/// entre-temps — et la première est partie telle quelle.
async fn deja_arrivee(
    cx: &mut PgConnection,
    utilisateur: UtilisateurId,
    d: &NouvelleDemande,
    contenu: &str,
    telephone: Option<&str>,
) -> Result<Option<DemandeEnvoyee>, Erreur> {
    let Some(cle) = d.cle else { return Ok(None) };
    let Some(x) = sqlx::query!(
        r#"SELECT d.auteur_id, d.inscription_id, d.type, d.contenu, d.absence_id, d.sanction_id,
                  d.telephone_propose, d.envoyee_le, d.retiree_le, m.code AS "motif?",
                  a.date AS "date?",
                  y.delai_justification_jours AS delai
             FROM demande_portail d
             JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
             LEFT JOIN motif_absence m ON m.id = d.motif_absence_id
             LEFT JOIN absence a ON a.id = d.absence_id
            WHERE d.id = $1"#,
        cle
    )
    .fetch_optional(&mut *cx)
    .await?
    else {
        return Ok(None);
    };
    let code = |m: &str| m.trim().to_uppercase();
    let meme_objet = match &d.objet {
        Objet::JustificationAbsence { absence, motif } => {
            x.absence_id == Some(absence.0)
                && x.motif == motif.as_deref().map(code).filter(|m| !m.is_empty())
        }
        Objet::RecoursSanction { sanction } => x.sanction_id == Some(*sanction),
        Objet::ModificationContact { .. } => x.telephone_propose.as_deref() == telephone,
        Objet::Message => true,
    };
    if x.auteur_id != utilisateur.0
        || x.retiree_le.is_some()
        || x.inscription_id != d.inscription.0
        || x.r#type != d.objet.genre().as_str()
        || x.contenu != contenu
        || !meme_objet
    {
        return Err(Erreur::metier(
            "DEMANDE_DEJA_PARTIE",
            "Votre demande était déjà partie, avec son premier texte : la voir dans « Mes demandes ».",
        ));
    }
    Ok(Some(DemandeEnvoyee::nouvelle(
        cle,
        x.date
            .is_some_and(|a| hors_delai(a, x.envoyee_le.date(), x.delai)),
    )))
}

fn date_du_jour() -> Date {
    // Conakry est à l'heure UTC.
    OffsetDateTime::now_utc().date()
}

async fn verrou(cx: &mut PgConnection, cle: String) -> Result<(), Erreur> {
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", cle)
        .execute(&mut *cx)
        .await?;
    Ok(())
}

/// Le parent envoie sa demande (au cloud). Il faut une tutelle ouverte au portail, liée à
/// son compte, et la permission `portail.demande_envoyer` du rôle parent dans l'école.
pub async fn envoyer_demande(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    d: &NouvelleDemande,
) -> Result<DemandeEnvoyee, Erreur> {
    let genre = d.objet.genre();
    let contenu = verifier_contenu(genre, &d.contenu)?;
    if let Objet::JustificationAbsence { motif, .. } = &d.objet {
        verifier_explication(motif.as_deref(), &contenu)?;
    }
    let telephone = match &d.objet {
        Objet::ModificationContact { telephone } => Some(Telephone::nouveau(telephone)?),
        _ => None,
    };
    rejouer!(async {
        let mut tx = pool.begin().await?;
        // Les demandes d'un même compte passent une à une : la limite du jour tient.
        verrou(&mut tx, format!("demande:{}", utilisateur.0)).await?;
        let a = acces(&mut tx, utilisateur, d.inscription, ENVOYER).await?;
        if a.lien != Lien::Parent {
            return Err(Erreur::interdit(ENVOYER));
        }
        let numero = telephone.as_ref().map(|t| t.as_str());
        if let Some(deja) = deja_arrivee(&mut tx, utilisateur, d, &contenu, numero).await? {
            return Ok(deja);
        }
        let tuteur = sqlx::query!(
            "SELECT t.tuteur_id, u.telephone FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
              WHERE t.inscription_id = $1 AND t.acces_portail AND t.deleted_at IS NULL
                AND u.utilisateur_id = $2 AND u.deleted_at IS NULL
              ORDER BY t.contact_principal DESC, t.id LIMIT 1",
            d.inscription.0,
            utilisateur.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Erreur::interdit(ENVOYER))?;
        let annee = sqlx::query!(
            "SELECT statut, delai_justification_jours FROM annee_scolaire WHERE id = $1",
            a.annee
        )
        .fetch_one(&mut *tx)
        .await?;
        if annee.statut == "cloturee" {
            return Err(Erreur::metier(
                "ANNEE_CLOTUREE",
                "Cette année scolaire est close : écrire à l'école au sujet de l'année en cours.",
            ));
        }
        let du_jour = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM demande_portail
                WHERE auteur_id = $1 AND envoyee_le > now() - interval '24 hours'
                  AND deleted_at IS NULL"#,
            utilisateur.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if du_jour >= DEMANDES_PAR_JOUR {
            return Err(Erreur::metier(
                "TROP_DE_DEMANDES",
                format!(
                    "Au plus {DEMANDES_PAR_JOUR} demandes par jour : réessayer demain, ou appeler l'école."
                ),
            ));
        }

        let mut absence = None;
        let mut motif = None;
        let mut en_retard = false;
        if let Objet::JustificationAbsence {
            absence: id,
            motif: code,
        } = &d.objet
        {
            motif = motif_par_code(&mut tx, code.as_deref()).await?;
            // Le père et la mère n'expliquent pas la même journée en même temps.
            verrou(&mut tx, format!("demande-absence:{}", a.eleve)).await?;
            let ids = chaine(&mut tx, &a).await?;
            let x = sqlx::query!(
                "SELECT date, type, statut FROM absence
                  WHERE id = $1 AND inscription_id = ANY($2) AND deleted_at IS NULL",
                id.0,
                &ids
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Erreur::Introuvable { entite: "absence" })?;
            if x.statut == StatutAbsence::Justifiee.as_str() {
                return Err(Erreur::metier(
                    "ABSENCE_DEJA_JUSTIFIEE",
                    "Cette absence est déjà justifiée : rien à envoyer.",
                ));
            }
            // D58 : une explication vaut pour toute l'absence du jour, même si l'appel a été
            // refait depuis.
            let ouverte = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                     SELECT 1 FROM demande_portail d
                       JOIN absence o ON o.id = d.absence_id
                       LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id
                                                  AND r.deleted_at IS NULL
                      WHERE d.inscription_id = ANY($1) AND o.date = $2 AND o.type = $3
                        AND d.deleted_at IS NULL AND d.retiree_le IS NULL
                        AND (r.statut IS NULL OR r.statut = 'prise_en_charge')) AS "oui!""#,
                &ids,
                x.date,
                x.r#type
            )
            .fetch_one(&mut *tx)
            .await?;
            if ouverte {
                return Err(Erreur::metier(
                    "DEMANDE_DEJA_ENVOYEE",
                    "Une justification de cette absence attend déjà la réponse de l'école.",
                ));
            }
            absence = Some(id.0);
            en_retard = hors_delai(x.date, date_du_jour(), annee.delai_justification_jours);
        }

        let mut sanction = None;
        if let Objet::RecoursSanction { sanction: id } = &d.objet {
            // Deux recours sur la même sanction ne se croisent pas.
            verrou(&mut tx, format!("demande-sanction:{id}")).await?;
            let ids = chaine(&mut tx, &a).await?;
            // D120 : seule une sanction visible sur le portail, non annulée, se conteste.
            let visible = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM sanction s
                                   WHERE s.id = $1 AND s.inscription_id = ANY($2)
                                     AND s.visible_famille AND s.statut = 'prononcee'
                                     AND s.deleted_at IS NULL) AS "oui!""#,
                id,
                &ids
            )
            .fetch_one(&mut *tx)
            .await?;
            if !visible {
                return Err(Erreur::Introuvable { entite: "sanction" });
            }
            let ouverte = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                     SELECT 1 FROM demande_portail d
                       LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id
                                                  AND r.deleted_at IS NULL
                      WHERE d.sanction_id = $1 AND d.deleted_at IS NULL
                        AND (d.retiree_le IS NULL
                             OR r.statut IN ('acceptee', 'refusee'))) AS "oui!""#,
                id
            )
            .fetch_one(&mut *tx)
            .await?;
            if ouverte {
                return Err(Erreur::metier(
                    "DEMANDE_DEJA_ENVOYEE",
                    "Un recours sur cette sanction a déjà été envoyé : un seul par sanction (le retirer pour le réécrire).",
                ));
            }
            sanction = Some(*id);
        }

        if let Some(numero) = numero {
            if tuteur.telephone.as_deref() == Some(numero) {
                return Err(Erreur::metier(
                    "NUMERO_DEJA_CONNU",
                    "L'école a déjà ce numéro : rien à envoyer.",
                ));
            }
            let ouverte = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                     SELECT 1 FROM demande_portail d
                       LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id
                                                  AND r.deleted_at IS NULL
                      WHERE d.tuteur_id = $1 AND d.telephone_propose = $2
                        AND d.deleted_at IS NULL AND d.retiree_le IS NULL
                        AND (r.statut IS NULL OR r.statut = 'prise_en_charge')) AS "oui!""#,
                tuteur.tuteur_id,
                numero
            )
            .fetch_one(&mut *tx)
            .await?;
            if ouverte {
                return Err(Erreur::metier(
                    "DEMANDE_DEJA_ENVOYEE",
                    "Vous avez déjà envoyé ce numéro : l'école n'a pas encore répondu.",
                ));
            }
        }

        let id = d.cle.unwrap_or_else(Uuid::now_v7);
        sqlx::query!(
            "INSERT INTO demande_portail (id, ecole_id, annee_scolaire_id, inscription_id,
                                          tuteur_id, auteur_id, type, absence_id,
                                          motif_absence_id, telephone_propose, contenu,
                                          sanction_id, envoyee_le, modifie_par)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, now(), $6)",
            id,
            a.ecole.0,
            a.annee,
            a.inscription,
            tuteur.tuteur_id,
            utilisateur.0,
            genre.as_str(),
            absence,
            motif,
            numero,
            contenu,
            sanction
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(DemandeEnvoyee::nouvelle(id, en_retard))
    })
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DemandeRetiree {
    pub phrase: &'static str,
}

/// Le parent retire sa demande, tant que l'école ne l'a ni acceptée ni refusée.
pub async fn retirer_demande(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    demande: DemandePortailId,
) -> Result<DemandeRetiree, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        compte_actif(&mut tx, utilisateur).await?;
        let d = sqlx::query!(
            r#"SELECT d.retiree_le, r.statut AS "statut?"
                 FROM demande_portail d
                 LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id AND r.deleted_at IS NULL
                WHERE d.id = $1 AND d.auteur_id = $2 AND d.deleted_at IS NULL
                FOR UPDATE OF d"#,
            demande.0,
            utilisateur.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "demande" })?;
        let reponse = d.statut.as_deref().map(str::parse).transpose()?;
        verifier_retrait(etat_demande(reponse, d.retiree_le.is_some()))?;
        sqlx::query!(
            "UPDATE demande_portail SET retiree_le = now(), modifie_par = $2 WHERE id = $1",
            demande.0,
            utilisateur.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(DemandeRetiree {
            phrase: "C'est fait.",
        })
    })
    .await
}

/// Une demande, vue par le parent ou par l'école.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DemandeVue {
    pub id: DemandePortailId,
    pub inscription: InscriptionId,
    pub type_demande: TypeDemande,
    pub etat: EtatDemande,
    pub contenu: String,
    pub envoyee_le: OffsetDateTime,
    /// L'absence visée : sa date, sa demi-journée et son statut d'aujourd'hui.
    pub absence: Option<AbsenceVisee>,
    pub motif_propose: Option<String>,
    pub telephone_propose: Option<String>,
    pub reponse: Option<String>,
    pub traitee_le: Option<OffsetDateTime>,
    pub appliquee: bool,
    /// Vu de l'école seulement : qui demande, et depuis combien de jours.
    pub eleve: String,
    pub tuteur: String,
    pub telephone_actuel: Option<String>,
    pub hors_delai: bool,
    pub en_attente_depuis_jours: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AbsenceVisee {
    pub id: AbsenceId,
    pub date: Date,
    pub demi_journee: String,
    pub statut: StatutAbsence,
}

/// Lecture commune : `ecole` pour la liste de l'école, `auteur` et `inscription` pour le
/// parent.
async fn lire(
    cx: &mut PgConnection,
    ecole: Option<Uuid>,
    auteur: Option<Uuid>,
    inscription: Option<Uuid>,
    vue_ecole: bool,
) -> Result<Vec<DemandeVue>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT d.id, d.inscription_id, d.type, d.contenu, d.envoyee_le, d.retiree_le,
                  d.telephone_propose, a.id AS "absence?", a.date AS "absence_date?",
                  a.demi_journee AS "demi_journee?", a.statut AS "absence_statut?",
                  m.libelle AS "motif?", r.statut AS "reponse_statut?", r.reponse,
                  r.traitee_le AS "traitee_le?", coalesce(r.appliquee, false) AS "appliquee!",
                  e.prenom || ' ' || e.nom AS "eleve!", u.prenom || ' ' || u.nom AS "tuteur!",
                  u.telephone AS "telephone?", y.delai_justification_jours
             FROM demande_portail d
             JOIN inscription i ON i.id = d.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             JOIN tuteur u ON u.id = d.tuteur_id
             JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
             LEFT JOIN absence a ON a.id = coalesce(absence_visee(d.id), d.absence_id)
             LEFT JOIN motif_absence m ON m.id = d.motif_absence_id
             LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id AND r.deleted_at IS NULL
            WHERE d.deleted_at IS NULL
              AND ($1::uuid IS NULL OR d.ecole_id = $1)
              AND ($2::uuid IS NULL OR d.auteur_id = $2)
              AND ($3::uuid IS NULL OR d.inscription_id = $3)
            ORDER BY d.envoyee_le, d.id"#,
        ecole,
        auteur,
        inscription
    )
    .fetch_all(&mut *cx)
    .await?;
    let maintenant = OffsetDateTime::now_utc();
    lignes
        .into_iter()
        .map(|l| {
            let reponse: Option<StatutReponse> =
                l.reponse_statut.as_deref().map(str::parse).transpose()?;
            let etat = etat_demande(reponse, l.retiree_le.is_some());
            let absence = match (l.absence, l.absence_date, l.demi_journee, l.absence_statut) {
                (Some(id), Some(date), Some(demi), Some(statut)) => Some(AbsenceVisee {
                    id: AbsenceId(id),
                    date,
                    demi_journee: demi,
                    statut: statut.parse()?,
                }),
                _ => None,
            };
            let hors = absence.as_ref().is_some_and(|a| {
                hors_delai(a.date, l.envoyee_le.date(), l.delai_justification_jours)
            });
            let ouverte = matches!(etat, EtatDemande::Envoyee | EtatDemande::PriseEnCharge);
            Ok(DemandeVue {
                id: DemandePortailId(l.id),
                inscription: InscriptionId(l.inscription_id),
                type_demande: l.r#type.parse()?,
                etat,
                contenu: l.contenu,
                envoyee_le: l.envoyee_le,
                absence,
                motif_propose: l.motif,
                telephone_propose: l.telephone_propose,
                reponse: l.reponse,
                traitee_le: l.traitee_le,
                appliquee: l.appliquee,
                eleve: if vue_ecole { l.eleve } else { String::new() },
                tuteur: if vue_ecole { l.tuteur } else { String::new() },
                telephone_actuel: if vue_ecole { l.telephone } else { None },
                hors_delai: hors,
                en_attente_depuis_jours: if ouverte {
                    (maintenant - l.envoyee_le).whole_days()
                } else {
                    0
                },
            })
        })
        .collect()
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DemandesDuParent {
    pub a_jour_au: Option<OffsetDateTime>,
    pub demandes: Vec<DemandeVue>,
}

/// Les demandes que le parent a envoyées pour cet enfant, la plus récente d'abord, avec
/// la date de la dernière synchronisation de l'école (D77).
pub async fn demandes_envoyees(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
) -> Result<DemandesDuParent, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, ENVOYER).await?;
    let mut demandes = lire(
        &mut cx,
        None,
        Some(utilisateur.0),
        Some(inscription.0),
        false,
    )
    .await?;
    demandes.reverse();
    Ok(DemandesDuParent {
        a_jour_au: a.a_jour_au,
        demandes,
    })
}

/// À l'école : les demandes reçues, la plus ancienne d'abord ; `toutes` ajoute celles qui
/// sont traitées ou retirées.
pub async fn demandes_recues(
    pool: &PgPool,
    ctx: &Contexte,
    toutes: bool,
) -> Result<Vec<DemandeVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRAITER)?;
    let mut v = lire(&mut cx, Some(ctx.ecole_id.0), None, None, true).await?;
    if !toutes {
        v.retain(|d| matches!(d.etat, EtatDemande::Envoyee | EtatDemande::PriseEnCharge));
    }
    Ok(v)
}

/// La demande verrouillée à l'école, et son état.
async fn demande_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    demande: DemandePortailId,
) -> Result<Verrouillee, Erreur> {
    let d = sqlx::query!(
        r#"SELECT d.annee_scolaire_id, d.type, d.tuteur_id, d.telephone_propose,
                  m.code AS "motif?", d.retiree_le, r.statut AS "statut?", d.sanction_id,
                  d.contenu, d.envoyee_le
             FROM demande_portail d
             LEFT JOIN motif_absence m ON m.id = d.motif_absence_id
             LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id AND r.deleted_at IS NULL
            WHERE d.id = $1 AND d.ecole_id = $2 AND d.deleted_at IS NULL
            FOR UPDATE OF d"#,
        demande.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "demande" })?;
    let reponse = d.statut.as_deref().map(str::parse).transpose()?;
    Ok(Verrouillee {
        annee: d.annee_scolaire_id,
        genre: d.r#type.parse()?,
        etat: etat_demande(reponse, d.retiree_le.is_some()),
        tuteur: d.tuteur_id,
        telephone: d.telephone_propose,
        motif: d.motif,
        sanction: d.sanction_id,
        contenu: d.contenu,
        envoyee_le: d.envoyee_le.date(),
    })
}

struct Verrouillee {
    annee: Uuid,
    genre: TypeDemande,
    etat: EtatDemande,
    tuteur: Uuid,
    telephone: Option<String>,
    motif: Option<String>,
    sanction: Option<Uuid>,
    contenu: String,
    envoyee_le: Date,
}

/// Ce qu'il reste à justifier derrière une demande.
enum AJustifier {
    Absence(AbsenceId),
    Deja,
    /// L'appel a été corrigé : plus d'absence ce jour-là.
    Plus,
}

async fn absence_a_justifier(
    cx: &mut PgConnection,
    ctx: &Contexte,
    demande: DemandePortailId,
) -> Result<AJustifier, Erreur> {
    let visee = sqlx::query_scalar!("SELECT absence_visee($1)", demande.0)
        .fetch_one(&mut *cx)
        .await?;
    let Some(id) = visee else {
        return Ok(AJustifier::Plus);
    };
    // Retirée entre les deux lectures : relire.
    let statut = sqlx::query_scalar!(
        "SELECT statut FROM absence
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        id,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(Erreur::modifiee_entre_temps)?;
    Ok(if statut == StatutAbsence::Justifiee.as_str() {
        AJustifier::Deja
    } else {
        AJustifier::Absence(AbsenceId(id))
    })
}

async fn repondre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    demande: DemandePortailId,
    annee: Uuid,
    statut: StatutReponse,
    reponse: Option<&str>,
    appliquee: bool,
) -> Result<(), Erreur> {
    sqlx::query!(
        "INSERT INTO reponse_demande (id, ecole_id, annee_scolaire_id, demande_portail_id,
                                      statut, reponse, appliquee, traitee_par, modifie_par,
                                      appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9)
         ON CONFLICT (demande_portail_id) WHERE deleted_at IS NULL
         DO UPDATE SET statut = EXCLUDED.statut, reponse = EXCLUDED.reponse,
                       appliquee = EXCLUDED.appliquee, traitee_par = EXCLUDED.traitee_par,
                       traitee_le = now(), modifie_par = EXCLUDED.modifie_par,
                       appareil_id = EXCLUDED.appareil_id",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        annee,
        demande.0,
        statut.as_str(),
        reponse,
        appliquee,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// **[AMÉLIORATION]** L'école dit au parent qu'elle a vu sa demande (« prise en charge »)
/// avant d'y répondre. Sans effet si elle l'est déjà.
pub async fn prendre_en_charge(
    pool: &PgPool,
    ctx: &Contexte,
    demande: DemandePortailId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRAITER)?;
        let d = demande_verrouillee(&mut tx, ctx, demande).await?;
        match d.etat {
            EtatDemande::PriseEnCharge => return Ok(()),
            EtatDemande::Envoyee => {}
            autre => verifier_decision(d.genre, autre, true, None, false)?,
        }
        repondre(
            &mut tx,
            ctx,
            demande,
            d.annee,
            StatutReponse::PriseEnCharge,
            None,
            false,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Decision {
    pub accepter: bool,
    #[serde(default)]
    pub reponse: Option<String>,
    /// Appliquer le changement dans la même action (justification, téléphone).
    #[serde(default)]
    pub appliquer: bool,
    /// Le motif d'absence retenu (code national), quand le parent n'en a pas proposé ou s'est
    /// trompé ; vide : le sien.
    #[serde(default)]
    pub motif: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Traitement {
    pub statut: StatutReponse,
    pub appliquee: bool,
    /// Le changement demandé était déjà en place : rien n'a été réécrit.
    pub deja_fait: bool,
    /// L'appel a été corrigé : il n'y a plus d'absence à justifier ce jour-là.
    pub sans_objet: bool,
    /// Quand l'absence a été justifiée : les notes du jour à requalifier (D53).
    pub justification: Option<BilanJustification>,
}

/// L'école accepte ou refuse (motif obligatoire), et applique au besoin.
pub async fn traiter_demande(
    pool: &PgPool,
    ctx: &Contexte,
    demande: DemandePortailId,
    decision: &Decision,
) -> Result<Traitement, Erreur> {
    let reponse = decision
        .reponse
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let droits = droits::de(&mut tx, ctx).await?;
        droits.exiger(TRAITER)?;
        let d = demande_verrouillee(&mut tx, ctx, demande).await?;
        // D117 : un recours accepté annule la sanction ; il est tranché par qui peut annuler.
        let appliquer = if d.genre == TypeDemande::RecoursSanction {
            droits.exiger(ANNULER)?;
            decision.accepter
        } else {
            decision.appliquer
        };
        verifier_decision(d.genre, d.etat, decision.accepter, reponse, appliquer)?;
        if let Some(r) = reponse {
            verifier_contenu(TypeDemande::Message, r)?;
        }
        let mut justification = None;
        let (mut deja_fait, mut sans_objet) = (false, false);
        if appliquer {
            match d.genre {
                TypeDemande::JustificationAbsence => {
                    match absence_a_justifier(&mut tx, ctx, demande).await? {
                        AJustifier::Plus => sans_objet = true,
                        AJustifier::Deja => deja_fait = true,
                        AJustifier::Absence(absence) => {
                            let motif = decision
                                .motif
                                .as_deref()
                                .map(str::trim)
                                .filter(|m| !m.is_empty())
                                .map(str::to_owned)
                                .or_else(|| d.motif.clone());
                            justification = Some(
                                justifier_dans(
                                    &mut tx,
                                    ctx,
                                    &droits,
                                    absence,
                                    None,
                                    Some(d.envoyee_le),
                                    &DemandeJustification {
                                        statut: StatutAbsence::Justifiee,
                                        motif,
                                        justificatif: Some(Justificatif::MotTuteur),
                                        commentaire: Some(
                                            "Justifiée depuis le portail du parent.".into(),
                                        ),
                                    },
                                )
                                .await?,
                            );
                        }
                    }
                }
                TypeDemande::ModificationContact => {
                    let actuel = sqlx::query_scalar!(
                        "SELECT telephone FROM tuteur
                          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
                        d.tuteur,
                        ctx.ecole_id.0
                    )
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(Erreur::Introuvable { entite: "tuteur" })?;
                    if actuel == d.telephone {
                        deja_fait = true;
                    } else {
                        droits.exiger("eleve.gerer")?;
                        // Un WhatsApp noté au même ancien numéro suit : il ne répond plus.
                        sqlx::query!(
                            "UPDATE tuteur
                                SET telephone = $3,
                                    whatsapp = CASE WHEN whatsapp = telephone THEN $3 ELSE whatsapp END,
                                    modifie_par = $4, appareil_id = $5
                              WHERE id = $1 AND ecole_id = $2",
                            d.tuteur,
                            ctx.ecole_id.0,
                            d.telephone,
                            ctx.utilisateur_id.0,
                            ctx.appareil_id.0
                        )
                        .execute(&mut *tx)
                        .await?;
                    }
                }
                TypeDemande::RecoursSanction => {
                    let id = d
                        .sanction
                        .ok_or(Erreur::Introuvable { entite: "sanction" })?;
                    let s = sanction_verrouillee(&mut tx, ctx, id).await?;
                    if s.etat == EtatSanction::Annulee {
                        deja_fait = true;
                    } else {
                        let motif = format!(
                            "Recours accepté : {}",
                            reponse.unwrap_or(d.contenu.as_str())
                        );
                        annuler_dans(&mut tx, ctx, &s, id, &motif, true).await?;
                    }
                }
                TypeDemande::Message => {}
            }
        }
        let appliquee = appliquer && !sans_objet;
        let statut = if decision.accepter {
            StatutReponse::Acceptee
        } else {
            StatutReponse::Refusee
        };
        repondre(&mut tx, ctx, demande, d.annee, statut, reponse, appliquee).await?;
        tx.commit().await?;
        Ok(Traitement {
            statut,
            appliquee,
            deja_fait,
            sans_objet,
            justification,
        })
    })
    .await
}
