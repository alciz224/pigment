//! Les messages écrits à la main (D128, D129, D131, D132 ; référence
//! `data/communication.py::ecrire_un_message`).
//!
//! Écrit, un message est déposé **tout de suite** dans la boîte de réception de chaque
//! destinataire, figés à l'écriture ; seuls les canaux externes attendent la fin du silence
//! de nuit, et partent par le cloud (P5).

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{CanalExterne, FormeExterne, OrigineMessage, PublicMessage, StatutMessage};
use domaine::id::{AnneeScolaireId, ClasseId, InscriptionId, MessageId, UtilisateurId};
use domaine::messages::{
    Joignable, forme_conseillee, nombre_de_sms, remplir, texte_externe, verifier_message,
};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::reglages::{CONSULTER, canaux_allumes};
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::{Erreur, rejouer};

pub const ENVOYER: &str = "message.envoyer";
pub const SIENNES: &str = "message.envoyer_siennes";

/// Un message à écrire.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NouveauMessage {
    pub annee: AnneeScolaireId,
    pub public: PublicMessage,
    #[serde(default)]
    pub inscription: Option<InscriptionId>,
    #[serde(default)]
    pub classe: Option<ClasseId>,
    #[serde(default)]
    pub niveau: Option<Uuid>,
    #[serde(default)]
    pub cycle: Option<Uuid>,
    #[serde(default)]
    pub objet: Option<String>,
    pub contenu: String,
    /// Vide : la boîte de réception seulement.
    #[serde(default)]
    pub canaux_externes: Vec<CanalExterne>,
    /// Vide : `copie` si le texte tient dans un SMS, `avis` sinon.
    #[serde(default)]
    pub forme_externe: Option<FormeExterne>,
    /// Les seuls contacts principaux des élèves.
    #[serde(default)]
    pub contact_principal_seulement: bool,
}

/// Ce qu'un message écrit (ou son aperçu) annonce.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MessageEcrit {
    /// Vide pour un aperçu.
    pub id: Option<MessageId>,
    pub objet: Option<String>,
    /// Le texte tel qu'il sera lu, champs remplis.
    pub contenu: String,
    pub forme_externe: FormeExterne,
    pub destinataires: usize,
    /// Sans compte du portail : ils retrouveront le message une fois leur compte rattaché.
    pub sans_compte: usize,
    /// Joints aussi dehors (SMS, WhatsApp, e-mail) : leur premier canal a une adresse.
    pub joints_dehors: usize,
    /// **[AMÉLIORATION]** SMS consommés par les premiers envois.
    pub sms: u32,
    /// L'envoi externe attend la fin du silence de nuit.
    #[serde(with = "time::serde::rfc3339::option")]
    pub differe_jusqu_a: Option<OffsetDateTime>,
}

struct Destinataire {
    tuteur: Option<Uuid>,
    enseignant: Option<Uuid>,
    utilisateur: Option<Uuid>,
    inscription: Option<Uuid>,
    adresse: Option<String>,
    premier: Option<CanalExterne>,
    a_compte: bool,
    /// Celui qui l'écrit : il l'a déjà lu (D-103).
    auteur: bool,
}

/// La cible attendue pour ce public, et rien d'autre.
fn verifier_cible(m: &NouveauMessage) -> Result<(), Erreur> {
    let donnees = [
        (
            PublicMessage::TuteursEleve,
            m.inscription.is_some(),
            "l'élève",
        ),
        (PublicMessage::Classe, m.classe.is_some(), "la classe"),
        (PublicMessage::Niveau, m.niveau.is_some(), "le niveau"),
        (PublicMessage::Cycle, m.cycle.is_some(), "le cycle"),
    ];
    for (public, donnee, quoi) in donnees {
        if public == m.public && !donnee {
            return Err(Erreur::validation(
                "CIBLE_REQUISE",
                format!("Dire à qui ce message s'adresse : {quoi}."),
            ));
        }
        if public != m.public && donnee {
            return Err(Erreur::validation(
                "CIBLE_INCOHERENTE",
                "Le public choisi et la cible donnée ne vont pas ensemble.",
            ));
        }
    }
    if !m.public.vers_des_familles() && m.contact_principal_seulement {
        return Err(Erreur::validation(
            "CIBLE_INCOHERENTE",
            "« Contacts principaux » ne vaut que pour les familles.",
        ));
    }
    Ok(())
}

fn date_fr(d: time::Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

/// Le droit d'écrire à ce public : `message.envoyer` partout ; `message.envoyer_siennes`
/// aux familles d'une classe où l'on enseigne, ou d'un élève de cette classe.
async fn exiger_droit(
    cx: &mut PgConnection,
    ctx: &Contexte,
    m: &NouveauMessage,
) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger(ENVOYER).is_ok() {
        return Ok(());
    }
    d.exiger(SIENNES).map_err(|_| Erreur::interdit(ENVOYER))?;
    let classe = match m.public {
        PublicMessage::Classe => m.classe.map(|c| c.0),
        PublicMessage::TuteursEleve => {
            sqlx::query_scalar!(
                "SELECT classe_id FROM inscription WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
                m.inscription.map(|i| i.0),
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *cx)
            .await?
            .flatten()
        }
        _ => {
            return Err(Erreur::metier(
                "PUBLIC_NON_PERMIS",
                "Un enseignant écrit aux familles de ses classes, pas à tout un niveau, à toute l'école ni au personnel.",
            ));
        }
    };
    let sienne = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                           WHERE a.classe_id = $1 AND a.ecole_id = $2 AND e.utilisateur_id = $3
                             AND a.deleted_at IS NULL AND e.deleted_at IS NULL) AS "existe!""#,
        classe,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !sienne {
        return Err(Erreur::metier(
            "PAS_SA_CLASSE",
            "Vous n'enseignez pas dans cette classe : ce message revient à son titulaire ou à la direction.",
        ));
    }
    Ok(())
}

/// Les valeurs des champs qu'un message manuel sait remplir.
async fn valeurs(
    cx: &mut PgConnection,
    ctx: &Contexte,
    m: &NouveauMessage,
) -> Result<BTreeMap<&'static str, String>, Erreur> {
    let mut v = BTreeMap::new();
    let ecole = sqlx::query_scalar!("SELECT nom FROM ecole WHERE id = $1", ctx.ecole_id.0)
        .fetch_one(&mut *cx)
        .await?;
    v.insert("ecole", ecole);
    v.insert("date", date_fr(OffsetDateTime::now_utc().date()));
    match m.public {
        PublicMessage::TuteursEleve => {
            let e = sqlx::query!(
                "SELECT e.nom, e.prenom, c.nom AS \"classe?\"
                   FROM inscription i JOIN eleve e ON e.id = i.eleve_id
                   LEFT JOIN classe c ON c.id = i.classe_id
                  WHERE i.id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
                    AND i.deleted_at IS NULL",
                m.inscription.map(|i| i.0),
                ctx.ecole_id.0,
                m.annee.0
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or(Erreur::Introuvable {
                entite: "inscription",
            })?;
            v.insert("nom_eleve", e.nom);
            v.insert("prenom_eleve", e.prenom);
            if let Some(c) = e.classe {
                v.insert("classe", c);
            }
        }
        PublicMessage::Classe => {
            let c = sqlx::query_scalar!(
                "SELECT nom FROM classe
                  WHERE id = $1 AND ecole_id = $2 AND annee_scolaire_id = $3 AND deleted_at IS NULL",
                m.classe.map(|c| c.0),
                ctx.ecole_id.0,
                m.annee.0
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or(Erreur::Introuvable { entite: "classe" })?;
            v.insert("classe", c);
        }
        PublicMessage::Niveau => {
            let existe = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM niveau n JOIN ecole_cycle c ON c.cycle_id = n.cycle_id
                                   WHERE n.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL) AS "existe!""#,
                m.niveau,
                ctx.ecole_id.0
            )
            .fetch_one(&mut *cx)
            .await?;
            if !existe {
                return Err(Erreur::Introuvable { entite: "niveau" });
            }
        }
        PublicMessage::Cycle => {
            let existe = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM ecole_cycle
                                   WHERE cycle_id = $1 AND ecole_id = $2 AND deleted_at IS NULL) AS "existe!""#,
                m.cycle,
                ctx.ecole_id.0
            )
            .fetch_one(&mut *cx)
            .await?;
            if !existe {
                return Err(Erreur::Introuvable { entite: "cycle" });
            }
        }
        _ => {}
    }
    Ok(v)
}

/// Les tuteurs des élèves que le public désigne, à cet instant ; un message collectif ne
/// part qu'une fois à un même tuteur, même avec trois enfants dans la classe.
async fn familles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    m: &NouveauMessage,
    demandes: &[CanalExterne],
) -> Result<Vec<Destinataire>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT u.id AS tuteur, i.id AS inscription, u.telephone, u.whatsapp, u.email,
                  u.canal_prefere, u.consentement_whatsapp, u.refuse_messages_automatiques,
                  (u.utilisateur_id IS NOT NULL) AS "a_compte!"
             FROM inscription i
             JOIN tutelle t ON t.inscription_id = i.id AND t.deleted_at IS NULL
             JOIN tuteur u ON u.id = t.tuteur_id AND u.deleted_at IS NULL
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.deleted_at IS NULL
              AND i.statut = 'inscrit'
              AND (NOT $3 OR t.contact_principal)
              AND CASE $4::text WHEN 'tuteurs_eleve' THEN i.id = $5::uuid
                                WHEN 'classe' THEN i.classe_id = $6::uuid
                                WHEN 'niveau' THEN i.niveau_id = $7::uuid
                                WHEN 'cycle' THEN i.cycle_id = $8::uuid
                                ELSE true END
            ORDER BY u.nom, u.prenom, u.id, i.id"#,
        ctx.ecole_id.0,
        m.annee.0,
        m.contact_principal_seulement,
        m.public.as_str(),
        m.inscription.map(|i| i.0),
        m.classe.map(|c| c.0),
        m.niveau,
        m.cycle
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut vus = BTreeSet::new();
    let mut sortie = Vec::new();
    for l in lignes {
        let inscription = (!m.public.collectif()).then_some(l.inscription);
        if !vus.insert((l.tuteur, inscription)) {
            continue;
        }
        let j = Joignable {
            telephone: l.telephone,
            whatsapp: l.whatsapp,
            email: l.email,
            canal_prefere: Some(l.canal_prefere.parse()?),
            consentement_whatsapp: l.consentement_whatsapp,
            refuse_messages_automatiques: l.refuse_messages_automatiques,
        };
        let premier = j.canaux(demandes, false).first().copied();
        sortie.push(Destinataire {
            tuteur: Some(l.tuteur),
            enseignant: None,
            utilisateur: None,
            inscription,
            adresse: premier.and_then(|c| j.adresse(c)).map(str::to_owned),
            premier,
            a_compte: l.a_compte,
            auteur: false,
        });
    }
    Ok(sortie)
}

/// Le personnel : les enseignants par leur fiche (« les enseignants »), ou tous ceux qui
/// travaillent à l'école, enseignants compris (« le personnel ») ; une fiche sans compte
/// retrouvera le message le jour où son compte sera rattaché. Rien ne part dehors.
async fn personnel(
    cx: &mut PgConnection,
    ctx: &Contexte,
    public: PublicMessage,
) -> Result<Vec<Destinataire>, Erreur> {
    let enseignants = sqlx::query!(
        "SELECT id, utilisateur_id FROM enseignant
          WHERE ecole_id = $1 AND actif AND deleted_at IS NULL ORDER BY nom, prenom, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let recoit = |enseignant, utilisateur, compte: Option<Uuid>| Destinataire {
        tuteur: None,
        enseignant,
        utilisateur,
        inscription: None,
        adresse: None,
        premier: None,
        a_compte: compte.is_some(),
        auteur: compte == Some(ctx.utilisateur_id.0),
    };
    if public == PublicMessage::Enseignants {
        return Ok(enseignants
            .into_iter()
            .map(|e| recoit(Some(e.id), None, e.utilisateur_id))
            .collect());
    }
    let comptes = sqlx::query_scalar!(
        r#"SELECT DISTINCT a.utilisateur_id AS "u!"
             FROM affectation a JOIN utilisateur u ON u.id = a.utilisateur_id
             LEFT JOIN role r ON r.id = a.role_id
            WHERE a.ecole_id = $1 AND a.actif AND a.deleted_at IS NULL
              AND a.date_debut <= current_date AND (a.date_fin IS NULL OR a.date_fin > current_date)
              AND u.actif AND u.deleted_at IS NULL
              AND (a.fonction_id IS NOT NULL OR r.portail NOT IN ('parent', 'eleve', 'plateforme'))"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut connus: BTreeSet<Uuid> = comptes.iter().copied().collect();
    let mut sortie: Vec<Destinataire> = comptes
        .into_iter()
        .map(|u| recoit(None, Some(u), Some(u)))
        .collect();
    for e in enseignants {
        match e.utilisateur_id {
            None => sortie.push(recoit(Some(e.id), None, None)),
            Some(u) if connus.insert(u) => sortie.push(recoit(None, Some(u), Some(u))),
            Some(_) => {}
        }
    }
    Ok(sortie)
}

/// Écrit le message dans la transaction ouverte ; l'appelant valide (écrire) ou annule
/// (aperçu).
async fn preparer(
    tx: &mut PgConnection,
    ctx: &Contexte,
    m: &NouveauMessage,
) -> Result<MessageEcrit, Erreur> {
    verifier_cible(m)?;
    let (objet, contenu) = verifier_message(m.public, m.objet.as_deref(), &m.contenu)?;
    exiger_droit(tx, ctx, m).await?;
    annee_ouverte(tx, ctx, m.annee.0).await?;
    let mut demandes: Vec<CanalExterne> = Vec::new();
    for c in &m.canaux_externes {
        if !demandes.contains(c) {
            demandes.push(*c);
        }
    }
    if !demandes.is_empty() && !m.public.vers_des_familles() {
        return Err(Erreur::validation(
            "CANAL_INUTILE",
            "Un message au personnel se lit dans sa boîte de réception : rien ne part dehors.",
        ));
    }
    let allumes = canaux_allumes(tx, ctx).await?;
    if let Some(c) = demandes.iter().find(|c| !allumes.contains(c)) {
        return Err(Erreur::metier(
            "CANAL_ETEINT",
            format!(
                "Le canal {c} n'est pas allumé dans les réglages de l'école : le message partirait dans les boîtes de réception seulement."
            ),
        ));
    }
    let v = valeurs(tx, ctx, m).await?;
    let contenu = remplir(&contenu, &v);
    let objet = objet.map(|o| remplir(&o, &v));
    let forme = m
        .forme_externe
        .unwrap_or_else(|| forme_conseillee(&contenu));
    let destinataires = if m.public.vers_des_familles() {
        familles(tx, ctx, m, &demandes).await?
    } else {
        personnel(tx, ctx, m.public).await?
    };
    if destinataires.is_empty() {
        return Err(Erreur::metier(
            "AUCUN_DESTINATAIRE",
            "Personne ne recevrait ce message : vérifier le public (classe vide, élèves sans tuteur ?).",
        ));
    }
    let maintenant = OffsetDateTime::now_utc();
    let differe = if demandes.is_empty() {
        None
    } else {
        super::reglages::silence_de(tx, ctx.ecole_id.0)
            .await?
            .prochaine_ouverture(maintenant)
    };
    let sms = |texte: &str| -> u32 {
        destinataires
            .iter()
            .filter(|d| d.premier == Some(CanalExterne::Sms))
            .map(|_| nombre_de_sms(&texte_externe(texte, forme, CanalExterne::Sms)))
            .sum()
    };
    let ecrit = MessageEcrit {
        id: Some(MessageId(Uuid::now_v7())),
        objet,
        sms: sms(&contenu),
        contenu,
        forme_externe: forme,
        destinataires: destinataires.len(),
        sans_compte: destinataires.iter().filter(|d| !d.a_compte).count(),
        joints_dehors: destinataires.iter().filter(|d| d.premier.is_some()).count(),
        differe_jusqu_a: differe,
    };
    let id = ecrit.id.map(|i| i.0);
    let canaux: Vec<String> = demandes.iter().map(|c| c.as_str().to_owned()).collect();
    sqlx::query!(
        "INSERT INTO message (id, ecole_id, annee_scolaire_id, origine, auteur_id, public,
                              inscription_id, classe_id, niveau_id, cycle_id,
                              contact_principal_seulement, objet, contenu, canaux_externes,
                              forme_externe, programme_pour, statut, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $5, $18)",
        id,
        ctx.ecole_id.0,
        m.annee.0,
        OrigineMessage::Manuel.as_str(),
        ctx.utilisateur_id.0,
        m.public.as_str(),
        m.inscription.map(|i| i.0),
        m.classe.map(|c| c.0),
        m.niveau,
        m.cycle,
        m.contact_principal_seulement,
        ecrit.objet,
        ecrit.contenu,
        &canaux,
        forme.as_str(),
        differe,
        StatutMessage::EnFile.as_str(),
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    let n = destinataires.len();
    let ids: Vec<Uuid> = (0..n).map(|_| Uuid::now_v7()).collect();
    let tuteurs: Vec<Option<Uuid>> = destinataires.iter().map(|d| d.tuteur).collect();
    let enseignants: Vec<Option<Uuid>> = destinataires.iter().map(|d| d.enseignant).collect();
    let utilisateurs: Vec<Option<Uuid>> = destinataires.iter().map(|d| d.utilisateur).collect();
    let inscriptions: Vec<Option<Uuid>> = destinataires.iter().map(|d| d.inscription).collect();
    let adresses: Vec<Option<String>> = destinataires.iter().map(|d| d.adresse.clone()).collect();
    let lus: Vec<bool> = destinataires.iter().map(|d| d.auteur).collect();
    sqlx::query!(
        "INSERT INTO destinataire_message (id, ecole_id, annee_scolaire_id, message_id, tuteur_id,
                                           enseignant_id, utilisateur_id, inscription_id, adresse,
                                           lu_le, modifie_par, appareil_id)
         SELECT d.id, $1, $2, $3, d.tuteur, d.enseignant, d.utilisateur, d.inscription, d.adresse,
                CASE WHEN d.lu THEN now() END, $4, $5
           FROM unnest($6::uuid[], $7::uuid[], $8::uuid[], $9::uuid[], $10::uuid[], $11::text[],
                       $12::bool[])
                AS d (id, tuteur, enseignant, utilisateur, inscription, adresse, lu)",
        ctx.ecole_id.0,
        m.annee.0,
        id,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        &ids,
        &tuteurs as &[Option<Uuid>],
        &enseignants as &[Option<Uuid>],
        &utilisateurs as &[Option<Uuid>],
        &inscriptions as &[Option<Uuid>],
        &adresses as &[Option<String>],
        &lus
    )
    .execute(&mut *tx)
    .await?;
    Ok(ecrit)
}

/// Écrit et dépose le message.
pub async fn ecrire_message(
    pool: &PgPool,
    ctx: &Contexte,
    m: &NouveauMessage,
) -> Result<MessageEcrit, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let r = preparer(&mut tx, ctx, m).await?;
        tx.commit().await?;
        Ok(r)
    })
    .await
}

/// **[AMÉLIORATION]** Ce que le message ferait — destinataires, comptes manquants, SMS à
/// payer, envoi différé — sans rien écrire : la même préparation, annulée.
pub async fn apercu_message(
    pool: &PgPool,
    ctx: &Contexte,
    m: &NouveauMessage,
) -> Result<MessageEcrit, Erreur> {
    let mut tx = pool.begin().await?;
    let mut r = preparer(&mut tx, ctx, m).await?;
    tx.rollback().await?;
    r.id = None;
    Ok(r)
}

/// Annule un message : il quitte les boîtes de réception (même déjà lu) et ce qui n'est pas
/// parti dehors ne partira plus. Un SMS déjà parti ne se rattrape pas. Renvoie la version.
pub async fn annuler_message(
    pool: &PgPool,
    ctx: &Contexte,
    message: MessageId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let d = droits::de(&mut tx, ctx).await?;
        let m = sqlx::query!(
            "SELECT annee_scolaire_id, auteur_id, statut, version FROM message
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            message.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "message" })?;
        if d.exiger(ENVOYER).is_err() {
            d.exiger(SIENNES).map_err(|_| Erreur::interdit(ENVOYER))?;
            if m.auteur_id != Some(ctx.utilisateur_id.0) {
                return Err(Erreur::metier(
                    "PAS_SON_MESSAGE",
                    "Seul son auteur ou la direction annule ce message.",
                ));
            }
        }
        if m.statut == StatutMessage::Annule.as_str() {
            return Err(Erreur::metier(
                "MESSAGE_DEJA_ANNULE",
                "Ce message est déjà annulé.",
            ));
        }
        if m.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        annee_ouverte(&mut tx, ctx, m.annee_scolaire_id).await?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE message SET statut = 'annule', annule_le = now(), annule_par = $2,
                                modifie_par = $2, appareil_id = $3
              WHERE id = $1 RETURNING version",
            message.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Le suivi d'un message écrit par l'école.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MessageSuivi {
    pub id: MessageId,
    pub version: i64,
    pub origine: OrigineMessage,
    pub public: PublicMessage,
    pub objet: Option<String>,
    pub contenu: String,
    pub statut: StatutMessage,
    pub auteur: Option<UtilisateurId>,
    #[serde(with = "time::serde::rfc3339")]
    pub ecrit_le: OffsetDateTime,
    pub destinataires: i64,
    pub sans_compte: i64,
    /// **[AMÉLIORATION]** Combien l'ont ouvert dans leur boîte de réception.
    pub lus: i64,
}

/// Les messages de l'année, les plus récents d'abord : tous avec `communication.consulter`,
/// sinon les siens.
pub async fn messages_ecrits(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<MessageSuivi>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let tous = d.exiger(CONSULTER).is_ok();
    if !tous && d.exiger(ENVOYER).is_err() && d.exiger(SIENNES).is_err() {
        return Err(Erreur::interdit(CONSULTER));
    }
    sqlx::query!(
        r#"SELECT m.id, m.version, m.origine, m.public, m.objet, m.contenu, m.statut, m.auteur_id,
                  m.created_at,
                  count(d.id) AS "destinataires!",
                  count(d.id) FILTER (WHERE d.enseignant_id IS NOT NULL AND e.utilisateur_id IS NULL
                                         OR d.tuteur_id IS NOT NULL AND t.utilisateur_id IS NULL)
                      AS "sans_compte!",
                  count(d.id) FILTER (WHERE d.lu_le IS NOT NULL OR EXISTS (
                      SELECT 1 FROM lecture_message l
                       WHERE l.destinataire_message_id = d.id AND l.deleted_at IS NULL)) AS "lus!"
             FROM message m
             LEFT JOIN destinataire_message d ON d.message_id = m.id AND d.deleted_at IS NULL
             LEFT JOIN tuteur t ON t.id = d.tuteur_id
             LEFT JOIN enseignant e ON e.id = d.enseignant_id
            WHERE m.ecole_id = $1 AND m.annee_scolaire_id = $2 AND m.deleted_at IS NULL
              AND ($3 OR m.auteur_id = $4)
            GROUP BY m.id
            ORDER BY m.created_at DESC, m.id DESC"#,
        ctx.ecole_id.0,
        annee.0,
        tous,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        Ok(MessageSuivi {
            id: MessageId(l.id),
            version: l.version,
            origine: l.origine.parse()?,
            public: l.public.parse()?,
            objet: l.objet,
            contenu: l.contenu,
            statut: l.statut.parse()?,
            auteur: l.auteur_id.map(UtilisateurId),
            ecrit_le: l.created_at,
            destinataires: l.destinataires,
            sans_compte: l.sans_compte,
            lus: l.lus,
        })
    })
    .collect()
}
