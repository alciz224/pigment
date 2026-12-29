//! Les réglages des messages : canaux de l'école, modèles, coordonnées des tuteurs
//! (D126, D127, D131, D170).

use domaine::enums::{Canal, CanalExterne, Evenement, ModeCanal, PublicMessage};
use domaine::id::{ConfigurationCanalId, ModeleMessageId, TuteurId};
use domaine::messages::{
    Joignable, Silence, verifier_expediteur, verifier_modele, verifier_preference,
};
use domaine::valeurs::Telephone;
use sqlx::PgPool;
use uuid::Uuid;

use crate::acces::droits;
use crate::contexte::Contexte;
use crate::transaction::controler_version;
use crate::{Erreur, rejouer};

pub const PARAMETRER: &str = "communication.parametrer";
pub const CONSULTER: &str = "communication.consulter";

/// Le réglage d'un canal externe.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReglageCanal {
    pub canal: CanalExterne,
    pub mode: ModeCanal,
    pub nom_expediteur: Option<String>,
    pub actif: bool,
}

/// Les réglages des messages d'une école se changent l'un après l'autre.
pub(crate) async fn verrouiller(cx: &mut sqlx::PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    crate::noms::verrou(cx, format!("reglages-messages:{}", ctx.ecole_id)).await
}

/// Ce que la personne a lu est encore ce qui est réglé ; `None` : rien n'était réglé.
pub(crate) fn exiger_version(lue: Option<i64>, actuelle: Option<i64>) -> Result<(), Erreur> {
    if lue == actuelle {
        Ok(())
    } else {
        Err(Erreur::modifiee_entre_temps())
    }
}

/// Règle (ou règle de nouveau) un canal : une ligne par canal et par école.
pub async fn regler_canal(
    pool: &PgPool,
    ctx: &Contexte,
    r: &ReglageCanal,
) -> Result<ConfigurationCanalId, Erreur> {
    let nom = verifier_expediteur(r.canal, r.mode, r.nom_expediteur.as_deref())?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        let id = poser_canal(&mut tx, ctx, r.canal, r.mode, nom.as_deref(), r.actif).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

async fn poser_canal(
    cx: &mut sqlx::PgConnection,
    ctx: &Contexte,
    canal: CanalExterne,
    mode: ModeCanal,
    nom: Option<&str>,
    actif: bool,
) -> Result<ConfigurationCanalId, Erreur> {
    Ok(ConfigurationCanalId(
        sqlx::query_scalar!(
            "INSERT INTO configuration_canal (id, ecole_id, canal, mode, nom_expediteur, actif,
                                              modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (ecole_id, canal) WHERE deleted_at IS NULL DO UPDATE
                SET mode = EXCLUDED.mode, nom_expediteur = EXCLUDED.nom_expediteur,
                    actif = EXCLUDED.actif, modifie_par = EXCLUDED.modifie_par,
                    appareil_id = EXCLUDED.appareil_id
             RETURNING id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            canal.as_str(),
            mode.as_str(),
            nom,
            actif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *cx)
        .await?,
    ))
}

/// Allume ou éteint un canal depuis l'écran : le mode déjà choisi reste, et ce qu'un autre
/// poste a réglé entre-temps ne s'écrase pas.
pub async fn changer_canal(
    pool: &PgPool,
    ctx: &Contexte,
    canal: CanalExterne,
    version: Option<i64>,
    nom_expediteur: Option<&str>,
    actif: bool,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        let regle = sqlx::query!(
            "SELECT version, mode, nom_expediteur FROM configuration_canal
              WHERE ecole_id = $1 AND canal = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            canal.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?;
        exiger_version(version, regle.as_ref().map(|r| r.version))?;
        let mode = match &regle {
            Some(r) => r.mode.parse()?,
            None => ModeCanal::Plateforme,
        };
        // Éteindre garde le nom : il revient quand on rallume.
        let nom = nom_expediteur.or(regle.as_ref().and_then(|r| r.nom_expediteur.as_deref()));
        let nom = verifier_expediteur(canal, mode, nom)?;
        poser_canal(&mut tx, ctx, canal, mode, nom.as_deref(), actif).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Les canaux réglés de l'école.
pub async fn canaux(pool: &PgPool, ctx: &Contexte) -> Result<Vec<ReglageCanal>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(CONSULTER).is_err() {
        d.exiger(PARAMETRER)?;
    }
    sqlx::query!(
        "SELECT canal, mode, nom_expediteur, actif FROM configuration_canal
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY canal",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        Ok(ReglageCanal {
            canal: l.canal.parse()?,
            mode: l.mode.parse()?,
            nom_expediteur: l.nom_expediteur,
            actif: l.actif,
        })
    })
    .collect()
}

/// Les canaux externes allumés de l'école.
pub(crate) async fn canaux_allumes(
    cx: &mut sqlx::PgConnection,
    ctx: &Contexte,
) -> Result<Vec<CanalExterne>, Erreur> {
    sqlx::query_scalar!(
        "SELECT canal FROM configuration_canal
          WHERE ecole_id = $1 AND actif AND deleted_at IS NULL",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| Ok(c.parse()?))
    .collect()
}

/// La plage de silence de l'école (la plage par défaut sans réglage).
pub(crate) async fn silence_de(
    cx: &mut sqlx::PgConnection,
    ecole: Uuid,
) -> Result<Silence, Erreur> {
    Ok(sqlx::query!(
        "SELECT silence_debut, silence_fin FROM reglage_messages
          WHERE ecole_id = $1 AND deleted_at IS NULL",
        ecole
    )
    .fetch_optional(&mut *cx)
    .await?
    .map_or(Silence::DEFAUT, |r| Silence {
        debut: r.silence_debut,
        fin: r.silence_fin,
    }))
}

/// D131 : l'école règle les heures où rien ne part dehors.
pub async fn regler_silence(pool: &PgPool, ctx: &Contexte, s: Silence) -> Result<(), Erreur> {
    poser_silence(pool, ctx, None, s).await
}

/// Depuis l'écran : ce qu'un autre poste a réglé entre-temps ne s'écrase pas.
pub async fn changer_silence(
    pool: &PgPool,
    ctx: &Contexte,
    version: Option<i64>,
    s: Silence,
) -> Result<(), Erreur> {
    poser_silence(pool, ctx, Some(version), s).await
}

async fn poser_silence(
    pool: &PgPool,
    ctx: &Contexte,
    lue: Option<Option<i64>>,
    s: Silence,
) -> Result<(), Erreur> {
    let s = s.verifier()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        if let Some(lue) = lue {
            let actuelle = sqlx::query_scalar!(
                "SELECT version FROM reglage_messages WHERE ecole_id = $1 AND deleted_at IS NULL",
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *tx)
            .await?;
            exiger_version(lue, actuelle)?;
        }
        sqlx::query!(
            "INSERT INTO reglage_messages (id, ecole_id, silence_debut, silence_fin, modifie_par,
                                           appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (ecole_id) WHERE deleted_at IS NULL DO UPDATE
                SET silence_debut = EXCLUDED.silence_debut, silence_fin = EXCLUDED.silence_fin,
                    modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            s.debut,
            s.fin,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

pub async fn silence(pool: &PgPool, ctx: &Contexte) -> Result<Silence, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(CONSULTER).is_err() {
        d.exiger(PARAMETRER)?;
    }
    silence_de(&mut cx, ctx.ecole_id.0).await
}

// --- Modèles ---------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FicheModele {
    pub nom: String,
    /// Vide : un modèle pour les messages écrits à la main.
    pub evenement: Option<Evenement>,
    pub canal: Canal,
    pub objet: Option<String>,
    pub contenu: String,
    pub actif: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ModeleVu {
    pub id: ModeleMessageId,
    pub version: i64,
    #[serde(flatten)]
    pub fiche: FicheModele,
    /// Ce que le texte coûte en SMS, tel quel et sans accents.
    pub sms: u32,
    pub sms_sans_accents: u32,
}

struct ModeleVerifie {
    nom: String,
    objet: Option<String>,
    contenu: String,
}

fn verifier(f: &FicheModele) -> Result<ModeleVerifie, Erreur> {
    let nom = f.nom.trim();
    if nom.is_empty() {
        return Err(Erreur::validation("NOM_REQUIS", "Donner un nom au modèle."));
    }
    let (objet, contenu) = verifier_modele(f.canal, f.objet.as_deref(), &f.contenu)?;
    match f.evenement {
        Some(e) => {
            domaine::messages::verifier_champs_evenement(e, &contenu)?;
            domaine::messages::verifier_champs_evenement(e, objet.as_deref().unwrap_or_default())?;
        }
        // Un texte prêt sert aux messages écrits à la main : il ne demande que ce qu'ils savent
        // remplir, sinon il serait refusé le jour où on s'en sert.
        None if !f.actif => {}
        None => {
            domaine::messages::verifier_message(
                PublicMessage::TuteursEleve,
                objet.as_deref(),
                &contenu,
            )?;
        }
    }
    Ok(ModeleVerifie {
        nom: nom.to_owned(),
        objet,
        contenu,
    })
}

pub async fn creer_modele(
    pool: &PgPool,
    ctx: &Contexte,
    f: &FicheModele,
) -> Result<ModeleMessageId, Erreur> {
    let v = verifier(f)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let id = ModeleMessageId(Uuid::now_v7());
        sqlx::query!(
            "INSERT INTO modele_message (id, ecole_id, nom, evenement, canal, objet, contenu, actif,
                                         modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            id.0,
            ctx.ecole_id.0,
            v.nom,
            f.evenement.map(Evenement::as_str),
            f.canal.as_str(),
            v.objet,
            v.contenu,
            f.actif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Renvoie la nouvelle version.
pub async fn modifier_modele(
    pool: &PgPool,
    ctx: &Contexte,
    modele: ModeleMessageId,
    version: i64,
    f: &FicheModele,
) -> Result<i64, Erreur> {
    let v = verifier(f)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        verrouiller(&mut tx, ctx).await?;
        // Un message automatique allumé s'en sert : l'éteindre par ce chemin le ferait taire
        // sans que personne le sache.
        let sert = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM modele_message m
                     JOIN regle_notification_modele l
                       ON l.modele_message_id = m.id AND l.deleted_at IS NULL
                     JOIN regle_notification r
                       ON r.id = l.regle_notification_id AND r.actif AND r.deleted_at IS NULL
                     JOIN annee_scolaire y ON y.id = r.annee_scolaire_id AND y.statut <> 'cloturee'
                    WHERE m.id = $1 AND m.ecole_id = $2
                      AND (NOT $3 OR m.canal <> $4 OR m.evenement IS DISTINCT FROM $5)) AS "sert!""#,
            modele.0,
            ctx.ecole_id.0,
            f.actif,
            f.canal.as_str(),
            f.evenement.map(Evenement::as_str)
        )
        .fetch_one(&mut *tx)
        .await?;
        if sert {
            return Err(Erreur::metier(
                "MODELE_UTILISE",
                "Un message automatique allumé se sert de ce texte : éteindre d'abord ce message.",
            ));
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE modele_message SET nom = $4, evenement = $5, canal = $6, objet = $7,
                                       contenu = $8, actif = $9, modifie_par = $10, appareil_id = $11
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL
              RETURNING version",
            modele.0,
            ctx.ecole_id.0,
            version,
            v.nom,
            f.evenement.map(Evenement::as_str),
            f.canal.as_str(),
            v.objet,
            v.contenu,
            f.actif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(nouvelle) = nouvelle else {
            return Err(controler_version(
                &mut tx,
                "modele_message",
                "modèle de message",
                modele.0,
                ctx.ecole_id,
                0,
            )
            .await
            .err()
            .unwrap_or_else(Erreur::modifiee_entre_temps));
        };
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Les modèles de l'école : ceux qui servent à écrire, pour qui écrit ou règle.
pub async fn modeles(pool: &PgPool, ctx: &Contexte) -> Result<Vec<ModeleVu>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if ![
        PARAMETRER,
        CONSULTER,
        super::ecriture::ENVOYER,
        super::ecriture::SIENNES,
    ]
    .iter()
    .any(|p| d.exiger(p).is_ok())
    {
        return Err(Erreur::interdit(PARAMETRER));
    }
    sqlx::query!(
        "SELECT id, version, nom, evenement, canal, objet, contenu, actif FROM modele_message
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY lower(nom), canal",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        Ok(ModeleVu {
            id: ModeleMessageId(l.id),
            version: l.version,
            sms: domaine::messages::nombre_de_sms(&l.contenu),
            sms_sans_accents: domaine::messages::nombre_de_sms(&domaine::messages::sans_accents(
                &l.contenu,
            )),
            fiche: FicheModele {
                nom: l.nom,
                evenement: l.evenement.map(|e| e.parse()).transpose()?,
                canal: l.canal.parse()?,
                objet: l.objet,
                contenu: l.contenu,
                actif: l.actif,
            },
        })
    })
    .collect()
}

// --- Coordonnées des tuteurs ------------------------------------------------------------------

/// Où et comment l'école joint un tuteur (D131).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Coordonnees {
    pub email: Option<String>,
    pub whatsapp: Option<String>,
    pub canal_prefere: Option<CanalExterne>,
    pub consentement_whatsapp: bool,
    pub refuse_messages_automatiques: bool,
}

/// Renvoie la nouvelle version de la fiche du tuteur.
pub async fn modifier_coordonnees(
    pool: &PgPool,
    ctx: &Contexte,
    tuteur: TuteurId,
    version: i64,
    c: &Coordonnees,
) -> Result<i64, Erreur> {
    let email = c
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_lowercase);
    if let Some(e) = &email
        && !(e.contains('@')
            && e.split_once('@')
                .is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))
            && !e.contains(char::is_whitespace))
    {
        return Err(Erreur::validation(
            "EMAIL_INVALIDE",
            "Une adresse e-mail s'écrit nom@domaine.gn.",
        ));
    }
    let whatsapp = c
        .whatsapp
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(Telephone::nouveau)
        .transpose()?;
    let canal = c.canal_prefere.unwrap_or(CanalExterne::Sms);
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let telephone = sqlx::query_scalar!(
            "SELECT telephone FROM tuteur WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            tuteur.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "tuteur" })?;
        verifier_preference(&Joignable {
            telephone,
            whatsapp: whatsapp.as_ref().map(|w| w.as_str().to_owned()),
            email: email.clone(),
            canal_prefere: Some(canal),
            consentement_whatsapp: c.consentement_whatsapp,
            refuse_messages_automatiques: c.refuse_messages_automatiques,
        })?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE tuteur SET email = $4, whatsapp = $5, canal_prefere = $6,
                               consentement_whatsapp = $7, refuse_messages_automatiques = $8,
                               modifie_par = $9, appareil_id = $10
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL
              RETURNING version",
            tuteur.0,
            ctx.ecole_id.0,
            version,
            email,
            whatsapp.as_ref().map(Telephone::as_str),
            canal.as_str(),
            c.consentement_whatsapp,
            c.refuse_messages_automatiques,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}
