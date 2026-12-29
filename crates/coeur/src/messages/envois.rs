//! L'envoi dehors : SMS, WhatsApp, e-mail (section 17 ; D130, D131, D136 ; D-040).
//!
//! **Au cloud seulement** pour l'expédition et le crédit : l'école écrit ses messages et
//! fige leurs destinataires ; le cloud ouvre une ligne d'envoi par canal essayé, parle au
//! fournisseur, débite le crédit. Ces lignes descendent vers l'école, qui les lit et clôt
//! ses messages (`clore_les_messages`) : aucune ligne n'est écrite des deux côtés (D39).
//!
//! - **Un canal à la fois** : le préféré d'abord, le suivant après un échec, dans la même
//!   passe (une famille dont le WhatsApp ne répond pas reçoit son SMS tout de suite).
//! - **Rien ne part dans la plage de silence de l'école**, vérifiée au moment du départ :
//!   un message écrit à 15 h et monté à 23 h attend le matin. **[AMÉLIORATION]**
//! - **Crédit épuisé** (mode plateforme) : l'envoi attend un achat ; la boîte de réception
//!   a déjà servi. Le crédit se compte sur toute la passe, jamais en négatif.
//! - **Annulé ou périmé** avant de partir : abandonné.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use domaine::enums::{CanalExterne, FormeExterne, ModeCanal, StatutEnvoi, TypeMouvement};
use domaine::id::{EcoleId, MessageId};
use domaine::messages::{
    CREDIT_BAS, Joignable, TENTATIVES_PERMISES, adresse_d_envoi, plus_rien_a_attendre,
    prochain_canal, texte_du_canal, unites_d_envoi,
};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::ecriture::SIENNES;
use super::reglages::{CONSULTER, PARAMETRER, silence_de};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

/// Ce que le cloud remet au fournisseur.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvoiPret {
    pub id: Uuid,
    pub ecole: EcoleId,
    pub canal: CanalExterne,
    pub adresse: String,
    /// Le nom affiché à la réception (SMS), s'il est réglé.
    pub expediteur: Option<String>,
    /// L'objet d'un e-mail.
    pub objet: Option<String>,
    pub texte: String,
    pub unites: i32,
}

/// La réponse du fournisseur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remise {
    /// Accepté ; le fournisseur dit parfois combien il facture.
    Remis {
        reference: Option<String>,
        unites: Option<i32>,
    },
    /// Panne passagère (réseau, surcharge) : réessayé à la passe suivante.
    Panne(String),
    /// Refus définitif (numéro invalide, adresse inconnue) : le canal suivant s'ouvre.
    Refus(String),
}

/// Le code qui parle vraiment au fournisseur ; les tests et le simulateur en donnent un.
pub type Fournisseur =
    Arc<dyn Fn(EnvoiPret) -> Pin<Box<dyn Future<Output = Remise> + Send>> + Send + Sync>;

/// Ce qu'une passe d'expédition a fait.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Expedition {
    pub ouverts: usize,
    pub envoyes: usize,
    pub echecs: usize,
    pub pannes: usize,
    pub sans_credit: usize,
    pub abandonnes: u64,
    pub unites: i64,
}

/// Expédie, école par école, ce qui peut partir maintenant. Une école déjà en cours
/// d'expédition (autre passe) est laissée à celle-ci.
pub async fn expedier(
    pool: &PgPool,
    fournisseur: &Fournisseur,
    maintenant: OffsetDateTime,
) -> Result<Expedition, Erreur> {
    let ecoles = sqlx::query_scalar!(
        r#"SELECT DISTINCT m.ecole_id AS "ecole!" FROM message m
            WHERE m.statut = 'en_file' AND m.deleted_at IS NULL AND cardinality(m.canaux_externes) > 0
           UNION
           SELECT DISTINCT ecole_id FROM envoi_message WHERE statut = 'en_attente' AND deleted_at IS NULL"#
    )
    .fetch_all(pool)
    .await?;
    let mut total = Expedition::default();
    for ecole in ecoles {
        let mut cx = pool.acquire().await?;
        let cle = format!("expedition:{ecole}");
        let pris = sqlx::query_scalar!(
            r#"SELECT pg_try_advisory_lock(hashtextextended($1, 0)) AS "pris!""#,
            cle
        )
        .fetch_one(&mut *cx)
        .await?;
        if !pris {
            continue;
        }
        let r = expedier_l_ecole(&mut cx, fournisseur, EcoleId(ecole), maintenant).await;
        sqlx::query_scalar!(
            r#"SELECT pg_advisory_unlock(hashtextextended($1, 0)) AS "libere!""#,
            cle
        )
        .fetch_one(&mut *cx)
        .await?;
        let r = r?;
        total.ouverts += r.ouverts;
        total.envoyes += r.envoyes;
        total.echecs += r.echecs;
        total.pannes += r.pannes;
        total.sans_credit += r.sans_credit;
        total.abandonnes += r.abandonnes;
        total.unites += r.unites;
    }
    Ok(total)
}

struct Canaux {
    allumes: Vec<CanalExterne>,
    modes: BTreeMap<String, (ModeCanal, Option<String>)>,
}

async fn canaux(cx: &mut PgConnection, ecole: EcoleId) -> Result<Canaux, Erreur> {
    let lignes = sqlx::query!(
        "SELECT canal, mode, nom_expediteur, actif FROM configuration_canal
          WHERE ecole_id = $1 AND deleted_at IS NULL",
        ecole.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut c = Canaux {
        allumes: Vec::new(),
        modes: BTreeMap::new(),
    };
    for l in lignes {
        if l.actif {
            c.allumes.push(l.canal.parse()?);
        }
        c.modes.insert(l.canal, (l.mode.parse()?, l.nom_expediteur));
    }
    Ok(c)
}

/// Le tuteur tel que le cloud le voit maintenant (consentement retiré, canal changé : respecté).
fn joignable(
    telephone: Option<String>,
    whatsapp: Option<String>,
    email: Option<String>,
    prefere: &str,
    consentement: bool,
    refuse: bool,
) -> Result<Joignable, Erreur> {
    Ok(Joignable {
        telephone,
        whatsapp,
        email,
        canal_prefere: Some(prefere.parse()?),
        consentement_whatsapp: consentement,
        refuse_messages_automatiques: refuse,
    })
}

fn etats(
    canaux: &[String],
    statuts: &[String],
) -> Result<Vec<(CanalExterne, StatutEnvoi)>, Erreur> {
    canaux
        .iter()
        .zip(statuts)
        .map(|(c, s)| Ok((c.parse()?, s.parse()?)))
        .collect()
}

/// Abandonne ce qui ne partira plus : message annulé, retiré ou périmé.
async fn abandonner(
    cx: &mut PgConnection,
    ecole: EcoleId,
    maintenant: OffsetDateTime,
) -> Result<u64, Erreur> {
    Ok(sqlx::query!(
        "UPDATE envoi_message e
            SET statut = 'abandonne', horodatage = $2,
                erreur = CASE WHEN m.statut = 'annule' OR m.deleted_at IS NOT NULL
                              THEN 'Message annulé par l''école avant son départ.'
                              ELSE 'Message périmé : il n''informerait plus.' END
           FROM destinataire_message d, message m, annee_scolaire y
          WHERE e.ecole_id = $1 AND e.statut = 'en_attente' AND e.deleted_at IS NULL
            AND d.id = e.destinataire_message_id AND m.id = d.message_id
            AND y.id = m.annee_scolaire_id AND y.statut <> 'cloturee'
            AND (m.statut = 'annule' OR m.deleted_at IS NOT NULL OR d.deleted_at IS NOT NULL
                 OR m.perime_le <= $2)",
        ecole.0,
        maintenant
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}

/// Un canal éteint n'emporte plus rien (D-100, point 10) : ce qui l'attendait échoue ici, et le
/// canal suivant s'ouvre s'il y en a un. Sans cela, le message partirait quand même, payé.
async fn fermer_les_eteints(
    cx: &mut PgConnection,
    ecole: EcoleId,
    allumes: &[CanalExterne],
    maintenant: OffsetDateTime,
) -> Result<(), Erreur> {
    let allumes: Vec<String> = allumes.iter().map(|c| c.as_str().to_owned()).collect();
    sqlx::query!(
        "UPDATE envoi_message e
            SET statut = 'echec', horodatage = $3, erreur = 'Canal éteint par l''école.'
           FROM annee_scolaire y
          WHERE e.ecole_id = $1 AND e.statut = 'en_attente' AND e.deleted_at IS NULL
            AND NOT e.canal = ANY($2)
            AND y.id = e.annee_scolaire_id AND y.statut <> 'cloturee'",
        ecole.0,
        &allumes,
        maintenant
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Ouvre le prochain canal de chaque destinataire qui n'a rien en route.
async fn ouvrir(
    cx: &mut PgConnection,
    ecole: EcoleId,
    c: &Canaux,
    maintenant: OffsetDateTime,
) -> Result<usize, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT d.id, d.ecole_id, d.annee_scolaire_id, d.adresse, m.canaux_externes,
                  m.origine, u.telephone, u.whatsapp, u.email, u.canal_prefere,
                  u.consentement_whatsapp, u.refuse_messages_automatiques,
                  coalesce(array_agg(e.canal) FILTER (WHERE e.id IS NOT NULL), '{}') AS "canaux!",
                  coalesce(array_agg(e.statut) FILTER (WHERE e.id IS NOT NULL), '{}') AS "statuts!"
             FROM destinataire_message d
             JOIN message m ON m.id = d.message_id
             JOIN annee_scolaire y ON y.id = m.annee_scolaire_id
             JOIN tuteur u ON u.id = d.tuteur_id AND u.deleted_at IS NULL
             LEFT JOIN envoi_message e ON e.destinataire_message_id = d.id AND e.deleted_at IS NULL
            WHERE d.ecole_id = $1 AND d.deleted_at IS NULL AND m.deleted_at IS NULL
              AND m.statut = 'en_file' AND cardinality(m.canaux_externes) > 0
              AND (m.perime_le IS NULL OR m.perime_le > $2) AND y.statut <> 'cloturee'
              AND NOT EXISTS (SELECT 1 FROM envoi_message v
                               WHERE v.destinataire_message_id = d.id AND v.deleted_at IS NULL
                                 AND v.statut NOT IN ('echec', 'abandonne'))
              AND NOT EXISTS (SELECT 1 FROM envoi_message v
                               WHERE v.destinataire_message_id = d.id AND v.deleted_at IS NULL
                                 AND v.statut = 'abandonne')
            GROUP BY d.id, m.id, u.id
            ORDER BY m.created_at, d.id"#,
        ecole.0,
        maintenant
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut ouverts = 0;
    for l in lignes {
        let j = joignable(
            l.telephone,
            l.whatsapp,
            l.email,
            &l.canal_prefere,
            l.consentement_whatsapp,
            l.refuse_messages_automatiques,
        )?;
        let demandes: Vec<CanalExterne> = l
            .canaux_externes
            .iter()
            .map(|x| x.parse())
            .collect::<Result<Vec<CanalExterne>, _>>()?
            .into_iter()
            .filter(|x| c.allumes.contains(x))
            .collect();
        let ordre = j.canaux(&demandes, l.origine == "automatique");
        let etats = etats(&l.canaux, &l.statuts)?;
        let Some(canal) = prochain_canal(&ordre, &etats) else {
            continue;
        };
        let Some(adresse) = adresse_d_envoi(
            canal,
            ordre.first().copied(),
            l.adresse.as_deref(),
            j.adresse(canal),
        ) else {
            continue;
        };
        let n = sqlx::query!(
            "INSERT INTO envoi_message (id, ecole_id, annee_scolaire_id, destinataire_message_id,
                                        canal, adresse, horodatage)
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
            Uuid::now_v7(),
            l.ecole_id,
            l.annee_scolaire_id,
            l.id,
            canal.as_str(),
            adresse,
            maintenant
        )
        .execute(&mut *cx)
        .await?
        .rows_affected();
        ouverts += usize::try_from(n).unwrap_or(0);
    }
    Ok(ouverts)
}

async fn soldes_de(cx: &mut PgConnection, ecole: EcoleId) -> Result<BTreeMap<String, i64>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT canal, coalesce(sum(unites), 0)::int8 AS "solde!" FROM mouvement_credit
            WHERE ecole_id = $1 AND deleted_at IS NULL GROUP BY canal"#,
        ecole.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| (l.canal, l.solde))
    .collect())
}

async fn expedier_l_ecole(
    cx: &mut PgConnection,
    fournisseur: &Fournisseur,
    ecole: EcoleId,
    maintenant: OffsetDateTime,
) -> Result<Expedition, Erreur> {
    let mut r = Expedition {
        abandonnes: abandonner(cx, ecole, maintenant).await?,
        ..Expedition::default()
    };
    let c = canaux(cx, ecole).await?;
    fermer_les_eteints(cx, ecole, &c.allumes, maintenant).await?;
    let silence = silence_de(cx, ecole.0).await?;
    let mut soldes = soldes_de(cx, ecole).await?;
    let mut vus: BTreeSet<Uuid> = BTreeSet::new();
    let mut sans_credit: BTreeSet<Uuid> = BTreeSet::new();
    // Un tour par canal au plus : après trois échecs, il n'y a plus rien à essayer.
    for _ in 0..3 {
        r.ouverts += ouvrir(cx, ecole, &c, maintenant).await?;
        if silence.contient(maintenant.time()) {
            break;
        }
        let prets = sqlx::query!(
            r#"SELECT e.id, e.canal, e.adresse, e.tentatives, m.contenu, m.objet,
                      m.forme_externe, m.textes_externes ->> e.canal AS "propre?"
                 FROM envoi_message e
                 JOIN destinataire_message d ON d.id = e.destinataire_message_id
                 JOIN message m ON m.id = d.message_id
                WHERE e.ecole_id = $1 AND e.statut = 'en_attente' AND e.deleted_at IS NULL
                  AND m.statut = 'en_file' AND m.deleted_at IS NULL
                  AND (m.programme_pour IS NULL OR m.programme_pour <= $2)
                ORDER BY m.created_at, e.id LIMIT 500"#,
            ecole.0,
            maintenant
        )
        .fetch_all(&mut *cx)
        .await?;
        let mut tombes = 0;
        for p in prets {
            if !vus.insert(p.id) {
                continue;
            }
            let canal: CanalExterne = p.canal.parse()?;
            let forme: FormeExterne = p.forme_externe.parse()?;
            let texte = texte_du_canal(p.propre.as_deref(), &p.contenu, forme, canal);
            let unites = unites_d_envoi(canal, &texte);
            let (mode, expediteur) = c
                .modes
                .get(&p.canal)
                .cloned()
                .unwrap_or((ModeCanal::Plateforme, None));
            let plateforme = mode == ModeCanal::Plateforme;
            let solde = soldes.entry(p.canal.clone()).or_insert(0);
            if plateforme && *solde < i64::from(unites) {
                sans_credit.insert(p.id);
                continue;
            }
            let remise = fournisseur(EnvoiPret {
                id: p.id,
                ecole,
                canal,
                adresse: p.adresse,
                expediteur,
                objet: (canal == CanalExterne::Email).then_some(p.objet).flatten(),
                texte,
                unites,
            })
            .await;
            match remise {
                Remise::Remis {
                    reference,
                    unites: facturees,
                } => {
                    let unites = facturees.filter(|u| *u > 0).unwrap_or(unites);
                    let mut tx = sqlx::Connection::begin(&mut *cx).await?;
                    let n = sqlx::query!(
                        "UPDATE envoi_message SET statut = 'envoye', unites = $2,
                                reference_fournisseur = $3, erreur = NULL, horodatage = $4
                          WHERE id = $1 AND statut = 'en_attente'",
                        p.id,
                        unites,
                        reference,
                        maintenant
                    )
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if n == 1 && plateforme {
                        sqlx::query!(
                            "INSERT INTO mouvement_credit (id, ecole_id, canal, type, unites,
                                                           envoi_message_id, le)
                             VALUES ($1, $2, $3, 'consommation', $4, $5, $6)",
                            Uuid::now_v7(),
                            ecole.0,
                            p.canal,
                            -unites,
                            p.id,
                            maintenant
                        )
                        .execute(&mut *tx)
                        .await?;
                        *solde -= i64::from(unites);
                        r.unites += i64::from(unites);
                    }
                    tx.commit().await?;
                    r.envoyes += 1;
                }
                Remise::Panne(erreur) => {
                    let statut = sqlx::query_scalar!(
                        "UPDATE envoi_message
                            SET tentatives = tentatives + 1, erreur = $2, horodatage = $3,
                                statut = CASE WHEN tentatives + 1 >= $4 THEN 'echec' ELSE statut END
                          WHERE id = $1 AND statut = 'en_attente' RETURNING statut",
                        p.id,
                        erreur.chars().take(300).collect::<String>(),
                        maintenant,
                        i32::from(TENTATIVES_PERMISES)
                    )
                    .fetch_optional(&mut *cx)
                    .await?;
                    if statut.as_deref() == Some("echec") {
                        r.echecs += 1;
                        tombes += 1;
                    } else {
                        r.pannes += 1;
                    }
                }
                Remise::Refus(erreur) => {
                    sqlx::query!(
                        "UPDATE envoi_message SET statut = 'echec', erreur = $2, horodatage = $3
                          WHERE id = $1 AND statut = 'en_attente'",
                        p.id,
                        erreur.chars().take(300).collect::<String>(),
                        maintenant
                    )
                    .execute(&mut *cx)
                    .await?;
                    r.echecs += 1;
                    tombes += 1;
                }
            }
        }
        if tombes == 0 {
            break;
        }
    }
    r.sans_credit = sans_credit.len();
    Ok(r)
}

/// L'accusé du fournisseur : délivré, puis lu (WhatsApp). Un accusé en retard ne fait pas
/// reculer l'envoi. Rend vrai si l'envoi a avancé.
pub async fn noter_accuse(
    pool: &PgPool,
    envoi: Uuid,
    statut: StatutEnvoi,
    le: OffsetDateTime,
) -> Result<bool, Erreur> {
    if !matches!(statut, StatutEnvoi::Delivre | StatutEnvoi::Lu) {
        return Err(Erreur::validation(
            "ACCUSE_INVALIDE",
            "Un accusé dit « délivré » ou « lu ».",
        ));
    }
    let avant: &[&str] = if statut == StatutEnvoi::Lu {
        &["envoye", "delivre"]
    } else {
        &["envoye"]
    };
    let avant: Vec<String> = avant.iter().map(|s| (*s).to_owned()).collect();
    Ok(sqlx::query!(
        "UPDATE envoi_message SET statut = $2, horodatage = $3
          WHERE id = $1 AND statut = ANY($4) AND deleted_at IS NULL",
        envoi,
        statut.as_str(),
        le,
        &avant
    )
    .execute(pool)
    .await?
    .rows_affected()
        == 1)
}

/// Un mouvement du crédit, par l'opérateur de la plateforme (au cloud) : achat ou ajustement.
pub async fn crediter(
    pool: &PgPool,
    ecole: EcoleId,
    canal: CanalExterne,
    genre: TypeMouvement,
    unites: i32,
    montant_gnf: Option<i64>,
    reference: Option<&str>,
) -> Result<Uuid, Erreur> {
    match genre {
        TypeMouvement::Achat if unites > 0 => {}
        TypeMouvement::Ajustement if unites != 0 => {}
        TypeMouvement::Consommation => {
            return Err(Erreur::validation(
                "MOUVEMENT_INCOHERENT",
                "Une consommation naît d'un envoi, jamais à la main.",
            ));
        }
        _ => {
            return Err(Erreur::validation(
                "MOUVEMENT_INCOHERENT",
                "Un achat ajoute des unités ; un ajustement en ajoute ou en retire.",
            ));
        }
    }
    if montant_gnf.is_some_and(|m| m < 0) {
        return Err(Erreur::validation(
            "MONTANT_INVALIDE",
            "Le prix payé ne peut pas être négatif.",
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO mouvement_credit (id, ecole_id, canal, type, unites, montant_gnf, reference)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        id,
        ecole.0,
        canal.as_str(),
        genre.as_str(),
        unites,
        montant_gnf,
        reference.map(str::trim).filter(|r| !r.is_empty())
    )
    .execute(pool)
    .await?;
    Ok(id)
}

// --- À l'école : lire ce que le cloud a rendu -----------------------------------------------

/// Le crédit d'un canal allumé.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Credit {
    pub canal: CanalExterne,
    pub mode: ModeCanal,
    /// Vide en mode « compte de l'école » : l'école paie son fournisseur.
    pub solde: Option<i64>,
    /// **[AMÉLIORATION]** Prévenir avant l'épuisement.
    pub bas: bool,
    pub epuise: bool,
}

pub async fn credits(pool: &PgPool, ctx: &Contexte) -> Result<Vec<Credit>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(CONSULTER).is_err() {
        d.exiger(PARAMETRER)?;
    }
    let c = canaux(&mut cx, ctx.ecole_id).await?;
    let soldes = soldes_de(&mut cx, ctx.ecole_id).await?;
    let mut vus = Vec::new();
    for canal in c.allumes {
        let mode = c
            .modes
            .get(canal.as_str())
            .map_or(ModeCanal::Plateforme, |(m, _)| *m);
        let solde = (mode == ModeCanal::Plateforme)
            .then(|| soldes.get(canal.as_str()).copied().unwrap_or(0));
        vus.push(Credit {
            canal,
            mode,
            solde,
            bas: solde.is_some_and(|s| s < CREDIT_BAS),
            epuise: solde.is_some_and(|s| s <= 0),
        });
    }
    Ok(vus)
}

/// Le sort d'un message dehors, destinataire par destinataire.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SuiviEnvoi {
    pub nom: String,
    /// Les canaux essayés, dans l'ordre, et leur statut.
    pub essais: Vec<Essai>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Essai {
    pub canal: CanalExterne,
    pub statut: StatutEnvoi,
    pub erreur: Option<String>,
}

/// Pour qui peut consulter la communication, ou l'auteur du message.
pub async fn suivi_envois(
    pool: &PgPool,
    ctx: &Contexte,
    message: MessageId,
) -> Result<Vec<SuiviEnvoi>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let auteur = sqlx::query_scalar!(
        "SELECT auteur_id FROM message WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        message.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "message" })?;
    if d.exiger(CONSULTER).is_err() {
        if auteur != Some(ctx.utilisateur_id.0) {
            return Err(Erreur::interdit(CONSULTER));
        }
        d.exiger(SIENNES)
            .or_else(|_| d.exiger(super::ecriture::ENVOYER))?;
    }
    let lignes = sqlx::query!(
        r#"SELECT d.id, u.prenom || ' ' || u.nom AS "nom!", e.canal AS "canal?",
                  e.statut AS "statut?", e.erreur
             FROM destinataire_message d
             JOIN tuteur u ON u.id = d.tuteur_id
             LEFT JOIN envoi_message e ON e.destinataire_message_id = d.id AND e.deleted_at IS NULL
            WHERE d.message_id = $1 AND d.deleted_at IS NULL
            ORDER BY u.nom, u.prenom, d.id, e.created_at"#,
        message.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut suivi: Vec<(Uuid, SuiviEnvoi)> = Vec::new();
    for l in lignes {
        if suivi.last().is_none_or(|(id, _)| *id != l.id) {
            suivi.push((
                l.id,
                SuiviEnvoi {
                    nom: l.nom,
                    essais: Vec::new(),
                },
            ));
        }
        if let (Some(c), Some(s), Some((_, dernier))) = (l.canal, l.statut, suivi.last_mut()) {
            dernier.essais.push(Essai {
                canal: c.parse()?,
                statut: s.parse()?,
                erreur: l.erreur,
            });
        }
    }
    Ok(suivi.into_iter().map(|(_, s)| s).collect())
}

/// À l'école, avant chaque synchronisation : pose « traité » sur les messages pour lesquels
/// plus rien ne partira dehors (D39 : le message est à l'école, le cloud n'y écrit pas).
/// Rend le nombre de messages clos.
pub async fn clore_les_messages(pool: &PgPool) -> Result<u64, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT m.id, m.ecole_id, m.canaux_externes, m.origine,
                  coalesce(m.perime_le <= now(), false) AS "perime!", d.id AS "destinataire?",
                  u.telephone AS "telephone?", u.whatsapp AS "whatsapp?", u.email AS "email?",
                  u.canal_prefere AS "canal_prefere?",
                  u.consentement_whatsapp AS "consentement?",
                  u.refuse_messages_automatiques AS "refuse?",
                  coalesce(array_agg(e.canal) FILTER (WHERE e.id IS NOT NULL), '{}') AS "canaux!",
                  coalesce(array_agg(e.statut) FILTER (WHERE e.id IS NOT NULL), '{}') AS "statuts!"
             FROM message m
             JOIN annee_scolaire y ON y.id = m.annee_scolaire_id AND y.statut <> 'cloturee'
             LEFT JOIN destinataire_message d
                    ON d.message_id = m.id AND d.tuteur_id IS NOT NULL AND d.deleted_at IS NULL
             LEFT JOIN tuteur u ON u.id = d.tuteur_id AND u.deleted_at IS NULL
             LEFT JOIN envoi_message e ON e.destinataire_message_id = d.id AND e.deleted_at IS NULL
            WHERE m.statut = 'en_file' AND m.deleted_at IS NULL
            GROUP BY m.id, d.id, u.id
            ORDER BY m.id"#
    )
    .fetch_all(pool)
    .await?;
    let mut ouverts: BTreeSet<Uuid> = BTreeSet::new();
    let mut tous: BTreeSet<Uuid> = BTreeSet::new();
    let mut allumes: BTreeMap<Uuid, Vec<CanalExterne>> = BTreeMap::new();
    let mut cx = pool.acquire().await?;
    for l in lignes {
        tous.insert(l.id);
        if l.canaux_externes.is_empty() || ouverts.contains(&l.id) || l.destinataire.is_none() {
            continue;
        }
        let Some(prefere) = l.canal_prefere else {
            continue;
        };
        if let std::collections::btree_map::Entry::Vacant(v) = allumes.entry(l.ecole_id) {
            v.insert(canaux(&mut cx, EcoleId(l.ecole_id)).await?.allumes);
        }
        let demandes: Vec<CanalExterne> = l
            .canaux_externes
            .iter()
            .map(|x| x.parse())
            .collect::<Result<Vec<CanalExterne>, _>>()?
            .into_iter()
            .filter(|x| allumes.get(&l.ecole_id).is_some_and(|a| a.contains(x)))
            .collect();
        let etats = etats(&l.canaux, &l.statuts)?;
        // Périmé avant d'être ouvert : le cloud n'ouvrira plus rien.
        if l.perime && !etats.iter().any(|(_, s)| *s == StatutEnvoi::EnAttente) {
            continue;
        }
        let j = joignable(
            l.telephone,
            l.whatsapp,
            l.email,
            &prefere,
            l.consentement.unwrap_or(false),
            l.refuse.unwrap_or(false),
        )?;
        let ordre = j.canaux(&demandes, l.origine == "automatique");
        if !plus_rien_a_attendre(&ordre, &etats) {
            ouverts.insert(l.id);
        }
    }
    let clos: Vec<Uuid> = tous.difference(&ouverts).copied().collect();
    Ok(sqlx::query!(
        "UPDATE message SET statut = 'traite' WHERE id = ANY($1) AND statut = 'en_file'",
        &clos
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}
