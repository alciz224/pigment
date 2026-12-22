//! Les règles de notification : un message automatique par événement, activé par l'école
//! (D127, D131, D170 ; D-039). Toutes éteintes au départ.

use domaine::enums::{
    Canal, CanalExterne, DestinatairesRegle, Evenement, FormeExterne, Regroupement,
};
use domaine::id::{AnneeScolaireId, ModeleMessageId, RegleNotificationId};
use sqlx::PgPool;
use time::Time;
use uuid::Uuid;

use super::reglages::{CONSULTER, PARAMETRER, canaux_allumes};
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::{Erreur, rejouer};

/// Le réglage d'un événement pour l'année.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReglageNotification {
    pub annee: AnneeScolaireId,
    pub evenement: Evenement,
    pub destinataires: DestinatairesRegle,
    #[serde(default)]
    pub canaux_externes: Vec<CanalExterne>,
    #[serde(default)]
    pub forme_externe: Option<FormeExterne>,
    pub regroupement: Regroupement,
    #[serde(default)]
    pub heure_envoi: Option<Time>,
    #[serde(default)]
    pub validite_heures: Option<i16>,
    pub actif: bool,
    /// Un modèle par canal : la boîte de réception, et chaque canal externe demandé.
    pub modeles: Vec<ModeleMessageId>,
}

fn canal_externe(c: CanalExterne) -> Canal {
    match c {
        CanalExterne::Sms => Canal::Sms,
        CanalExterne::Whatsapp => Canal::Whatsapp,
        CanalExterne::Email => Canal::Email,
    }
}

/// Règle un événement (ou le règle de nouveau). Une règle active a un modèle pour la boîte de
/// réception et pour chaque canal externe demandé, et ses canaux sont allumés. Activée, elle
/// n'annonce que les faits qui suivent son activation.
pub async fn regler_notification(
    pool: &PgPool,
    ctx: &Contexte,
    r: &ReglageNotification,
) -> Result<RegleNotificationId, Erreur> {
    if (r.regroupement == Regroupement::ResumeQuotidien) != r.heure_envoi.is_some() {
        return Err(Erreur::validation(
            "HEURE_REQUISE",
            "Un résumé quotidien a son heure d'envoi ; un message immédiat n'en a pas.",
        ));
    }
    if r.validite_heures.is_some_and(|v| v <= 0) {
        return Err(Erreur::validation(
            "VALIDITE_INVALIDE",
            "La durée de validité se compte en heures, au moins une.",
        ));
    }
    if r.actif && !r.evenement.pris_en_charge() {
        return Err(Erreur::metier(
            "EVENEMENT_PAS_ENCORE",
            "Le moteur ne sait pas encore annoncer cet événement : il viendra avec son module.",
        ));
    }
    let mut canaux: Vec<CanalExterne> = Vec::new();
    for c in &r.canaux_externes {
        if !canaux.contains(c) {
            canaux.push(*c);
        }
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        annee_ouverte(&mut tx, ctx, r.annee.0).await?;
        let ids: Vec<Uuid> = r.modeles.iter().map(|m| m.0).collect();
        let modeles = sqlx::query!(
            "SELECT id, canal, evenement, actif FROM modele_message
              WHERE ecole_id = $1 AND id = ANY($2) AND deleted_at IS NULL",
            ctx.ecole_id.0,
            &ids
        )
        .fetch_all(&mut *tx)
        .await?;
        if modeles.len() != ids.len() {
            return Err(Erreur::Introuvable {
                entite: "modèle de message",
            });
        }
        let mut par_canal: Vec<(Canal, Uuid)> = Vec::new();
        for m in &modeles {
            let canal: Canal = m.canal.parse()?;
            if m.evenement.as_deref() != Some(r.evenement.as_str()) {
                return Err(Erreur::validation(
                    "MODELE_INCOMPATIBLE",
                    "Le modèle doit être écrit pour le même événement que la règle.",
                ));
            }
            if par_canal.iter().any(|(c, _)| *c == canal) {
                return Err(Erreur::validation(
                    "MODELE_EN_DOUBLE",
                    "Un seul modèle par canal dans une règle.",
                ));
            }
            if r.actif && !m.actif {
                return Err(Erreur::metier(
                    "MODELE_INACTIF",
                    "Un modèle désactivé ne peut pas servir une règle active.",
                ));
            }
            par_canal.push((canal, m.id));
        }
        if r.actif {
            let attendus =
                std::iter::once(Canal::Portail).chain(canaux.iter().copied().map(canal_externe));
            for c in attendus {
                if !par_canal.iter().any(|(m, _)| *m == c) {
                    return Err(Erreur::metier(
                        "MODELE_MANQUANT",
                        format!("Il manque le modèle du canal {c} : sans lui, la règle ne s'active pas."),
                    ));
                }
            }
            let allumes = canaux_allumes(&mut tx, ctx).await?;
            if let Some(c) = canaux.iter().find(|c| !allumes.contains(c)) {
                return Err(Erreur::metier(
                    "CANAL_ETEINT",
                    format!("Le canal {c} n'est pas allumé dans les réglages de l'école."),
                ));
            }
        }
        let textes: Vec<String> = canaux.iter().map(|c| c.as_str().to_owned()).collect();
        let id = sqlx::query_scalar!(
            "INSERT INTO regle_notification (id, ecole_id, annee_scolaire_id, evenement, destinataires,
                                             canaux_externes, forme_externe, regroupement,
                                             heure_envoi, validite_heures, actif, actif_depuis,
                                             modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                     CASE WHEN $11 THEN now() END, $12, $13)
             ON CONFLICT (annee_scolaire_id, evenement) WHERE deleted_at IS NULL DO UPDATE
                SET destinataires = EXCLUDED.destinataires,
                    canaux_externes = EXCLUDED.canaux_externes,
                    forme_externe = EXCLUDED.forme_externe,
                    regroupement = EXCLUDED.regroupement, heure_envoi = EXCLUDED.heure_envoi,
                    validite_heures = EXCLUDED.validite_heures, actif = EXCLUDED.actif,
                    actif_depuis = CASE WHEN NOT EXCLUDED.actif THEN NULL
                                        WHEN regle_notification.actif
                                            THEN regle_notification.actif_depuis
                                        ELSE now() END,
                    modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
             RETURNING id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            r.annee.0,
            r.evenement.as_str(),
            r.destinataires.as_str(),
            &textes,
            r.forme_externe.map(FormeExterne::as_str),
            r.regroupement.as_str(),
            r.heure_envoi,
            r.validite_heures,
            r.actif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE regle_notification_modele SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE regle_notification_id = $1 AND deleted_at IS NULL",
            id,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        for (canal, modele) in &par_canal {
            sqlx::query!(
                "INSERT INTO regle_notification_modele (id, ecole_id, annee_scolaire_id,
                                                        regle_notification_id, canal,
                                                        modele_message_id, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                Uuid::now_v7(),
                ctx.ecole_id.0,
                r.annee.0,
                id,
                canal.as_str(),
                modele,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(RegleNotificationId(id))
    })
    .await
}

/// Une règle telle que l'école la voit.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RegleVue {
    pub id: RegleNotificationId,
    #[serde(flatten)]
    pub reglage: ReglageNotification,
    /// Le canal de chaque modèle, dans l'ordre de `reglage.modeles`.
    pub canaux_des_modeles: Vec<Canal>,
}

pub async fn regles(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<RegleVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(CONSULTER).is_err() {
        d.exiger(PARAMETRER)?;
    }
    let lignes = sqlx::query!(
        r#"SELECT r.id, r.evenement, r.destinataires, r.canaux_externes, r.forme_externe,
                  r.regroupement, r.heure_envoi, r.validite_heures, r.actif,
                  coalesce(array_agg(l.modele_message_id ORDER BY l.canal)
                           FILTER (WHERE l.id IS NOT NULL), '{}') AS "modeles!",
                  coalesce(array_agg(l.canal ORDER BY l.canal)
                           FILTER (WHERE l.id IS NOT NULL), '{}') AS "canaux!"
             FROM regle_notification r
             LEFT JOIN regle_notification_modele l
                    ON l.regle_notification_id = r.id AND l.deleted_at IS NULL
            WHERE r.ecole_id = $1 AND r.annee_scolaire_id = $2 AND r.deleted_at IS NULL
            GROUP BY r.id ORDER BY r.evenement"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|l| {
            Ok(RegleVue {
                id: RegleNotificationId(l.id),
                reglage: ReglageNotification {
                    annee,
                    evenement: l.evenement.parse()?,
                    destinataires: l.destinataires.parse()?,
                    canaux_externes: l
                        .canaux_externes
                        .iter()
                        .map(|c| c.parse())
                        .collect::<Result<_, _>>()?,
                    forme_externe: l.forme_externe.map(|f| f.parse()).transpose()?,
                    regroupement: l.regroupement.parse()?,
                    heure_envoi: l.heure_envoi,
                    validite_heures: l.validite_heures,
                    actif: l.actif,
                    modeles: l.modeles.into_iter().map(ModeleMessageId).collect(),
                },
                canaux_des_modeles: l
                    .canaux
                    .iter()
                    .map(|c| c.parse())
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect()
}

/// D170 : le texte de départ de chaque événement, et les champs qu'il sait remplir.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Proposition {
    pub evenement: Evenement,
    pub objet: String,
    pub texte: String,
    pub champs: Vec<String>,
    pub pris_en_charge: bool,
}

pub fn propositions() -> Vec<Proposition> {
    Evenement::TOUTES
        .iter()
        .map(|e| {
            let (objet, texte) = e.texte_propose();
            Proposition {
                evenement: *e,
                objet: objet.into(),
                texte: texte.into(),
                champs: e.champs().into_iter().map(str::to_owned).collect(),
                pris_en_charge: e.pris_en_charge(),
            }
        })
        .collect()
}

/// Reconduit les règles d'une année vers la suivante (section 17), avec leurs modèles ; un
/// événement déjà réglé dans l'année d'arrivée est laissé tel quel. Rend le nombre reconduit.
pub async fn reconduire_regles(
    pool: &PgPool,
    ctx: &Contexte,
    de: AnneeScolaireId,
    vers: AnneeScolaireId,
) -> Result<u64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        annee_ouverte(&mut tx, ctx, vers.0).await?;
        let copiees = sqlx::query!(
            r#"SELECT r.id AS ancienne FROM regle_notification r
                WHERE r.ecole_id = $1 AND r.annee_scolaire_id = $2 AND r.deleted_at IS NULL
                  AND NOT EXISTS (SELECT 1 FROM regle_notification n
                                   WHERE n.annee_scolaire_id = $3 AND n.evenement = r.evenement
                                     AND n.deleted_at IS NULL)"#,
            ctx.ecole_id.0,
            de.0,
            vers.0
        )
        .fetch_all(&mut *tx)
        .await?;
        for c in &copiees {
            let nouvelle = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO regle_notification (id, ecole_id, annee_scolaire_id, evenement,
                                                 destinataires, canaux_externes, forme_externe,
                                                 regroupement, heure_envoi, validite_heures, actif,
                                                 actif_depuis, modifie_par, appareil_id)
                 SELECT $1, ecole_id, $3, evenement, destinataires, canaux_externes, forme_externe,
                        regroupement, heure_envoi, validite_heures, actif,
                        CASE WHEN actif THEN now() END, $4, $5
                   FROM regle_notification WHERE id = $2",
                nouvelle,
                c.ancienne,
                vers.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!(
                "INSERT INTO regle_notification_modele (id, ecole_id, annee_scolaire_id,
                                                        regle_notification_id, canal,
                                                        modele_message_id, modifie_par, appareil_id)
                 SELECT gen_random_uuid(), ecole_id, $3, $1, canal, modele_message_id, $4, $5
                   FROM regle_notification_modele
                  WHERE regle_notification_id = $2 AND deleted_at IS NULL",
                nouvelle,
                c.ancienne,
                vers.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(copiees.len() as u64)
    })
    .await
}
