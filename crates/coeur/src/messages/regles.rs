//! Les règles de notification : un message automatique par événement, activé par l'école
//! (D127, D131, D170 ; D-039). Toutes éteintes au départ.

use domaine::enums::{
    Canal, CanalExterne, DestinatairesRegle, Evenement, FormeExterne, Regroupement,
};
use domaine::id::{AnneeScolaireId, ModeleMessageId, RegleNotificationId};
use domaine::messages::{verifier_champs_evenement, verifier_modele};
use sqlx::{PgConnection, PgPool};
use time::Time;
use uuid::Uuid;

use super::reglages::{CONSULTER, PARAMETRER, canaux_allumes, exiger_version, verrouiller};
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
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        annee_ouverte(&mut tx, ctx, r.annee.0).await?;
        let id = poser_regle(&mut tx, ctx, r).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Dans la transaction de l'appelant, qui a vérifié le droit et l'année.
async fn poser_regle(
    tx: &mut PgConnection,
    ctx: &Contexte,
    r: &ReglageNotification,
) -> Result<RegleNotificationId, Erreur> {
    let mut canaux: Vec<CanalExterne> = Vec::new();
    for c in &r.canaux_externes {
        if !canaux.contains(c) {
            canaux.push(*c);
        }
    }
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
                    format!(
                        "Il manque le modèle du canal {c} : sans lui, la règle ne s'active pas."
                    ),
                ));
            }
        }
        let allumes = canaux_allumes(&mut *tx, ctx).await?;
        // Un canal éteint depuis reste dans la règle : il servira de nouveau s'il se rallume.
        let deja = sqlx::query_scalar!(
            "SELECT canaux_externes FROM regle_notification
                  WHERE annee_scolaire_id = $1 AND evenement = $2 AND deleted_at IS NULL",
            r.annee.0,
            r.evenement.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or_default();
        if let Some(c) = canaux
            .iter()
            .find(|c| !allumes.contains(c) && !deja.iter().any(|d| d == c.as_str()))
        {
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
    Ok(RegleNotificationId(id))
}

/// Ce que l'école règle pour un événement : à qui, quand, par où, et le texte. Les modèles, eux,
/// se tiennent tout seuls (D138 : un par canal).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheAnnonce {
    pub destinataires: DestinatairesRegle,
    /// L'heure d'un résumé par jour ; vide : tout de suite.
    pub resume_a: Option<Time>,
    pub canaux: Vec<CanalExterne>,
    pub objet: String,
    pub texte: String,
    /// Un texte plus court pour le SMS ; vide : le même.
    pub texte_sms: Option<String>,
}

impl FicheAnnonce {
    /// D170 : ce qui est proposé, dans la boîte de réception seulement (D132) : rien à payer.
    pub fn proposee(e: Evenement) -> Self {
        let (objet, texte) = e.texte_propose();
        FicheAnnonce {
            destinataires: DestinatairesRegle::ContactPrincipal,
            resume_a: None,
            canaux: Vec::new(),
            objet: objet.into(),
            texte: texte.into(),
            texte_sms: None,
        }
    }
}

/// Une annonce telle qu'elle est réglée ; jamais réglée : pas de ligne.
#[derive(Debug, Clone)]
pub struct Annonce {
    pub evenement: Evenement,
    pub version: i64,
    pub actif: bool,
    pub fiche: FicheAnnonce,
}

/// Les événements réglés de l'année, avec leurs textes.
pub(crate) async fn annonces(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Vec<Annonce>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT r.evenement, r.version, r.actif, r.destinataires, r.canaux_externes, r.heure_envoi,
                  p.objet AS "objet?", p.contenu AS "contenu?", p.actif AS "texte_actif?",
                  s.contenu AS "sms?"
             FROM regle_notification r
             LEFT JOIN (regle_notification_modele lp JOIN modele_message p
                          ON p.id = lp.modele_message_id AND p.deleted_at IS NULL)
                    ON lp.regle_notification_id = r.id AND lp.canal = 'portail' AND lp.deleted_at IS NULL
             LEFT JOIN (regle_notification_modele ls JOIN modele_message s
                          ON s.id = ls.modele_message_id AND s.deleted_at IS NULL AND s.actif)
                    ON ls.regle_notification_id = r.id AND ls.canal = 'sms' AND ls.deleted_at IS NULL
            WHERE r.ecole_id = $1 AND r.annee_scolaire_id = $2 AND r.deleted_at IS NULL
            ORDER BY r.evenement"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|l| {
            let evenement: Evenement = l.evenement.parse()?;
            let propose = FicheAnnonce::proposee(evenement);
            let texte = l.contenu.unwrap_or(propose.texte);
            Ok(Annonce {
                evenement,
                version: l.version,
                // Sans son texte, la passe se tait : l'écran ne la dit pas allumée.
                actif: l.actif && l.texte_actif == Some(true),
                fiche: FicheAnnonce {
                    destinataires: l.destinataires.parse()?,
                    resume_a: l.heure_envoi,
                    canaux: l
                        .canaux_externes
                        .iter()
                        .map(|c| c.parse())
                        .collect::<Result<_, _>>()?,
                    objet: l.objet.unwrap_or(propose.objet),
                    texte_sms: l.sms.filter(|s| *s != texte),
                    texte,
                },
            })
        })
        .collect()
}

/// Les textes d'une annonce, vérifiés : l'objet, le texte, celui du SMS s'il est différent.
pub(crate) fn verifier_annonce(
    e: Evenement,
    f: &FicheAnnonce,
) -> Result<(String, String, Option<String>), Erreur> {
    let (objet, texte) = verifier_modele(Canal::Portail, Some(&f.objet), &f.texte)?;
    let objet = objet.unwrap_or_default();
    verifier_champs_evenement(e, &objet)?;
    verifier_champs_evenement(e, &texte)?;
    let sms = match f.texte_sms.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(s) => {
            let (_, s) = verifier_modele(Canal::Sms, None, s)?;
            verifier_champs_evenement(e, &s)?;
            Some(s).filter(|s| *s != texte)
        }
    };
    Ok((objet, texte, sms))
}

/// Règle une annonce, allumée ou éteinte, avec ses textes, en un geste. `version` : celle lue,
/// vide si l'événement n'avait jamais été réglé.
pub async fn regler_annonce(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    evenement: Evenement,
    version: Option<i64>,
    f: &FicheAnnonce,
    actif: bool,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        poser_annonce(&mut tx, ctx, annee, evenement, version, f, actif).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Allume ou éteint, sans toucher au reste ; jamais réglée : comme proposée.
pub async fn activer_annonce(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    evenement: Evenement,
    version: Option<i64>,
    actif: bool,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let f = annonces(&mut tx, ctx, annee.0)
            .await?
            .into_iter()
            .find(|a| a.evenement == evenement)
            .map_or_else(|| FicheAnnonce::proposee(evenement), |a| a.fiche);
        poser_annonce(&mut tx, ctx, annee, evenement, version, &f, actif).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Allume d'un coup les événements donnés, avec leurs réglages s'ils en ont ; ce qui est déjà
/// allumé ne change pas. Rend le nombre allumé.
pub async fn allumer_annonces(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    evenements: &[Evenement],
) -> Result<usize, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let deja = annonces(&mut tx, ctx, annee.0).await?;
        let mut n = 0;
        for e in evenements {
            let a = deja.iter().find(|a| a.evenement == *e);
            if a.is_some_and(|a| a.actif) {
                continue;
            }
            let f = a.map_or_else(|| FicheAnnonce::proposee(*e), |a| a.fiche.clone());
            poser_annonce(&mut tx, ctx, annee, *e, a.map(|a| a.version), &f, true).await?;
            n += 1;
        }
        tx.commit().await?;
        Ok(n)
    })
    .await
}

async fn poser_annonce(
    tx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    evenement: Evenement,
    version: Option<i64>,
    f: &FicheAnnonce,
    actif: bool,
) -> Result<(), Erreur> {
    let (objet, texte, sms) = verifier_annonce(evenement, f)?;
    let regle = sqlx::query!(
        "SELECT id, version, canaux_externes, forme_externe, validite_heures
           FROM regle_notification
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND evenement = $3 AND deleted_at IS NULL",
        ctx.ecole_id.0,
        annee.0,
        evenement.as_str()
    )
    .fetch_optional(&mut *tx)
    .await?;
    exiger_version(version, regle.as_ref().map(|r| r.version))?;
    let allumes = canaux_allumes(&mut *tx, ctx).await?;
    let mut canaux = f.canaux.clone();
    if let Some(r) = &regle {
        // L'écran ne montre pas un canal éteint : l'enregistrer ne le retire pas pour autant.
        for c in &r.canaux_externes {
            let c: CanalExterne = c.parse()?;
            if !allumes.contains(&c) && !canaux.contains(&c) {
                canaux.push(c);
            }
        }
    }
    canaux.sort_by_key(|c| c.as_str());
    canaux.dedup();
    let lien = regle.as_ref().map(|r| r.id);
    let mut modeles = vec![
        poser_texte(
            tx,
            ctx,
            evenement,
            Canal::Portail,
            lien,
            Some(&objet),
            &texte,
        )
        .await?,
    ];
    for c in [
        CanalExterne::Sms,
        CanalExterne::Whatsapp,
        CanalExterne::Email,
    ] {
        let du_sms = c == CanalExterne::Sms && sms.is_some();
        if canaux.contains(&c) || du_sms {
            let propre = sms.as_deref().filter(|_| du_sms).unwrap_or(&texte);
            let objet = canal_externe(c).exige_un_objet().then_some(objet.as_str());
            modeles.push(
                poser_texte(tx, ctx, evenement, canal_externe(c), lien, objet, propre).await?,
            );
        }
    }
    let r = ReglageNotification {
        annee,
        evenement,
        destinataires: f.destinataires,
        canaux_externes: canaux,
        forme_externe: regle
            .as_ref()
            .and_then(|r| r.forme_externe.as_deref())
            .map(str::parse)
            .transpose()?,
        regroupement: if f.resume_a.is_some() {
            Regroupement::ResumeQuotidien
        } else {
            Regroupement::Immediat
        },
        heure_envoi: f.resume_a,
        validite_heures: regle
            .and_then(|r| r.validite_heures)
            .or(Some(evenement.validite_proposee())),
        actif,
        modeles,
    };
    poser_regle(tx, ctx, &r).await?;
    Ok(())
}

/// Le texte d'un canal : celui de la règle, réécrit s'il ne sert qu'à elle ; sinon un nouveau.
/// Une autre année ouverte garde ainsi le sien.
async fn poser_texte(
    tx: &mut PgConnection,
    ctx: &Contexte,
    evenement: Evenement,
    canal: Canal,
    regle: Option<Uuid>,
    objet: Option<&str>,
    contenu: &str,
) -> Result<ModeleMessageId, Erreur> {
    let lie = sqlx::query!(
        r#"SELECT m.id, m.objet, m.contenu, m.actif,
                  EXISTS (SELECT 1 FROM regle_notification_modele x
                           WHERE x.modele_message_id = m.id AND x.deleted_at IS NULL
                             AND x.regle_notification_id <> l.regle_notification_id) AS "partage!"
             FROM regle_notification_modele l
             JOIN modele_message m ON m.id = l.modele_message_id AND m.deleted_at IS NULL
            WHERE l.regle_notification_id = $1 AND l.canal = $2 AND l.deleted_at IS NULL"#,
        regle,
        canal.as_str()
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(m) = lie {
        if m.actif && m.objet.as_deref() == objet && m.contenu == contenu {
            return Ok(ModeleMessageId(m.id));
        }
        if !m.partage {
            sqlx::query!(
                "UPDATE modele_message SET objet = $2, contenu = $3, actif = true,
                                           modifie_par = $4, appareil_id = $5
                  WHERE id = $1",
                m.id,
                objet,
                contenu,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            return Ok(ModeleMessageId(m.id));
        }
    }
    let pris = sqlx::query_scalar!(
        r#"SELECT lower(nom) AS "nom!" FROM modele_message
            WHERE ecole_id = $1 AND canal = $2 AND deleted_at IS NULL"#,
        ctx.ecole_id.0,
        canal.as_str()
    )
    .fetch_all(&mut *tx)
    .await?;
    let base = format!("Automatique : {}", evenement.texte_propose().0);
    let mut nom = base.clone();
    let mut n = 2;
    while pris.contains(&nom.to_lowercase()) {
        nom = format!("{base} {n}");
        n += 1;
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO modele_message (id, ecole_id, nom, evenement, canal, objet, contenu, actif,
                                     modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, true, $8, $9)",
        id,
        ctx.ecole_id.0,
        nom,
        evenement.as_str(),
        canal.as_str(),
        objet,
        contenu,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(ModeleMessageId(id))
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
        verrouiller(&mut tx, ctx).await?;
        let n = reconduire(&mut tx, ctx, de.0, vers.0).await?;
        tx.commit().await?;
        Ok(n)
    })
    .await
}

/// Dans la transaction de l'appelant : l'ouverture d'une année reprend les messages de la
/// précédente (référence, section 17), éteints ou allumés.
pub(crate) async fn reconduire(
    tx: &mut PgConnection,
    ctx: &Contexte,
    de: Uuid,
    vers: Uuid,
) -> Result<u64, Erreur> {
    let copiees = sqlx::query!(
        r#"SELECT r.id AS ancienne FROM regle_notification r
                WHERE r.ecole_id = $1 AND r.annee_scolaire_id = $2 AND r.deleted_at IS NULL
                  AND NOT EXISTS (SELECT 1 FROM regle_notification n
                                   WHERE n.annee_scolaire_id = $3 AND n.evenement = r.evenement
                                     AND n.deleted_at IS NULL)"#,
        ctx.ecole_id.0,
        de,
        vers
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
            vers,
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
            vers,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(copiees.len() as u64)
}
