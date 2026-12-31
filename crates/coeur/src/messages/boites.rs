//! Les boîtes de réception (D132) : celle du personnel au serveur d'école, celles des
//! familles au cloud. Un message annulé ne s'y lit plus, même déjà ouvert.

use std::collections::BTreeMap;

use domaine::id::{DestinataireMessageId, EcoleId, InscriptionId, MessageId, UtilisateurId};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::contexte::Contexte;
use crate::portail::lecture::{self, Lien};
use crate::{Erreur, rejouer};

/// Un message reçu.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MessageRecu {
    /// Ce qu'on donne pour le marquer lu.
    pub id: DestinataireMessageId,
    /// Le nom de l'école qui écrit (une famille peut en avoir deux).
    pub ecole: String,
    pub objet: Option<String>,
    pub contenu: String,
    #[serde(with = "time::serde::rfc3339")]
    pub ecrit_le: OffsetDateTime,
    /// Lu, ou d'une année clôturée : on ne l'attend plus (D-103).
    pub lu: bool,
    /// L'élève dont parle un message individuel.
    pub eleve: Option<String>,
    /// Son inscription, pour écrire à l'école à son sujet (D-116) ; elle ne sort pas du moteur.
    #[serde(skip)]
    pub inscription: Option<InscriptionId>,
    /// Au cloud : la dernière synchronisation reçue de l'école.
    #[serde(with = "time::serde::rfc3339::option")]
    pub a_jour_au: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BoiteDeReception {
    /// **[AMÉLIORATION]** Le nombre à afficher sur l'icône.
    pub non_lus: usize,
    pub messages: Vec<MessageRecu>,
}

fn boite(messages: Vec<MessageRecu>) -> BoiteDeReception {
    BoiteDeReception {
        non_lus: messages.iter().filter(|m| !m.lu).count(),
        messages,
    }
}

// --- Personnel (serveur d'école) --------------------------------------------------------------

/// Chaque membre du personnel lit toujours sa boîte, sans permission particulière.
pub async fn boite_personnel(pool: &PgPool, ctx: &Contexte) -> Result<BoiteDeReception, Erreur> {
    let messages = sqlx::query!(
        r#"SELECT r.destinataires[1] AS "id!", ec.nom AS ecole, m.objet, m.contenu, m.created_at,
                  r.a_lire AS "a_lire!"
             FROM messages_recus($1, $2) r
             JOIN message m ON m.id = r.message_id
             JOIN ecole ec ON ec.id = m.ecole_id
            ORDER BY m.created_at DESC, m.id DESC"#,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|l| MessageRecu {
        id: DestinataireMessageId(l.id),
        ecole: l.ecole,
        objet: l.objet,
        contenu: l.contenu,
        ecrit_le: l.created_at,
        lu: !l.a_lire,
        eleve: None,
        inscription: None,
        a_jour_au: None,
    })
    .collect();
    Ok(boite(messages))
}

/// Marque lu un message de sa boîte. Déjà lu, ou d'une année clôturée : rien ne change.
pub async fn lire_message_personnel(
    pool: &PgPool,
    ctx: &Contexte,
    destinataire: DestinataireMessageId,
) -> Result<(), Erreur> {
    let message = sqlx::query_scalar!(
        r#"SELECT message_id AS "id!" FROM messages_recus($1, $2)
            WHERE $3::uuid = ANY (destinataires)"#,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        destinataire.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable { entite: "message" })?;
    lire_recu(pool, ctx, MessageId(message)).await
}

/// Marque lu un message reçu, qu'il soit adressé au compte de la personne ou à sa fiche
/// d'enseignant. Déjà lu, ou d'une année clôturée : rien ne change.
pub async fn lire_recu(pool: &PgPool, ctx: &Contexte, message: MessageId) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let a_lire = sqlx::query_scalar!(
            r#"SELECT a_lire AS "a_lire!" FROM messages_recus($1, $2) WHERE message_id = $3"#,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            message.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(a_lire) = a_lire else {
            // Il était là, son auteur l'a retiré depuis : le dire simplement (D-038).
            let retire = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                     SELECT 1 FROM destinataire_message d JOIN message m ON m.id = d.message_id
                       LEFT JOIN enseignant e ON e.id = d.enseignant_id
                      WHERE d.message_id = $1 AND d.ecole_id = $2 AND m.statut = 'annule'
                        AND $3 IN (d.utilisateur_id, e.utilisateur_id)) AS "retire!""#,
                message.0,
                ctx.ecole_id.0,
                ctx.utilisateur_id.0
            )
            .fetch_one(&mut *tx)
            .await?;
            return Err(if retire {
                Erreur::metier("MESSAGE_RETIRE", "Ce message a été retiré par l'école.")
            } else {
                Erreur::Introuvable { entite: "message" }
            });
        };
        if a_lire {
            sqlx::query!(
                "UPDATE destinataire_message d
                    SET lu_le = now(), modifie_par = $3, appareil_id = $4
                  WHERE d.message_id = $1 AND d.ecole_id = $2 AND d.lu_le IS NULL
                    AND d.deleted_at IS NULL
                    AND (d.utilisateur_id = $3
                         OR d.enseignant_id IN (SELECT e.id FROM enseignant e
                                                 WHERE e.utilisateur_id = $3 AND e.ecole_id = $2))",
                message.0,
                ctx.ecole_id.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Familles (cloud) -------------------------------------------------------------------------

/// La permission du portail qui ouvre la boîte de réception.
pub const LIRE: &str = lecture::MESSAGES;

/// La boîte d'un parent au cloud : ses messages de chaque école, les années où il a l'accès
/// au portail pour au moins un enfant (D75), si l'école le lui permet.
pub async fn boite_portail(
    pool: &PgPool,
    utilisateur: UtilisateurId,
) -> Result<BoiteDeReception, Erreur> {
    let mut cx = pool.acquire().await?;
    lecture::compte_actif(&mut cx, utilisateur).await?;
    let lignes = sqlx::query!(
        r#"SELECT d.id, m.ecole_id, ec.nom AS ecole, m.objet, m.contenu, m.created_at,
                  (y.statut = 'cloturee'
                   OR EXISTS (SELECT 1 FROM lecture_message l
                               WHERE l.destinataire_message_id = d.id
                                 AND l.deleted_at IS NULL)) AS "lu!",
                  el.prenom AS "prenom?", el.nom AS "nom?", d.inscription_id
             FROM destinataire_message d
             JOIN message m ON m.id = d.message_id
             JOIN tuteur u ON u.id = d.tuteur_id
             JOIN ecole ec ON ec.id = m.ecole_id
             JOIN annee_scolaire y ON y.id = m.annee_scolaire_id
             LEFT JOIN inscription i ON i.id = d.inscription_id
             LEFT JOIN eleve el ON el.id = i.eleve_id
            WHERE u.utilisateur_id = $1 AND u.deleted_at IS NULL
              AND d.deleted_at IS NULL AND m.deleted_at IS NULL AND m.statut <> 'annule'
              AND EXISTS (SELECT 1 FROM tutelle t
                           WHERE t.tuteur_id = u.id AND t.annee_scolaire_id = m.annee_scolaire_id
                             AND t.acces_portail AND t.deleted_at IS NULL)
            ORDER BY m.created_at DESC, d.id DESC"#,
        utilisateur.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut ecoles: BTreeMap<Uuid, (bool, Option<OffsetDateTime>)> = BTreeMap::new();
    let mut messages = Vec::new();
    for l in lignes {
        if let std::collections::btree_map::Entry::Vacant(place) = ecoles.entry(l.ecole_id) {
            let ecole = EcoleId(l.ecole_id);
            let permis = lecture::lectures(&mut cx, ecole, utilisateur, Lien::Parent)
                .await?
                .contains(LIRE);
            let a_jour = lecture::a_jour_au(&mut cx, ecole).await?;
            place.insert((permis, a_jour));
        }
        let (permis, a_jour_au) = ecoles[&l.ecole_id];
        if !permis {
            continue;
        }
        messages.push(MessageRecu {
            id: DestinataireMessageId(l.id),
            ecole: l.ecole,
            objet: l.objet,
            contenu: l.contenu,
            ecrit_le: l.created_at,
            lu: l.lu,
            eleve: match (l.prenom, l.nom) {
                (Some(p), Some(n)) => Some(format!("{p} {n}")),
                _ => None,
            },
            inscription: l.inscription_id.map(InscriptionId),
            a_jour_au,
        });
    }
    Ok(boite(messages))
}

/// Un message de sa boîte. Il y était et l'école l'a retiré depuis : le dire simplement
/// (D-038) ; celui d'un autre, ou inventé : comme s'il n'existait pas.
pub async fn message_portail(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    destinataire: DestinataireMessageId,
) -> Result<MessageRecu, Erreur> {
    let boite = boite_portail(pool, utilisateur).await?;
    if let Some(m) = boite.messages.into_iter().find(|m| m.id == destinataire) {
        return Ok(m);
    }
    let retire = sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM destinataire_message d
               JOIN message m ON m.id = d.message_id
               JOIN tuteur u ON u.id = d.tuteur_id
              WHERE d.id = $1 AND m.statut = 'annule' AND u.utilisateur_id = $2
                AND u.deleted_at IS NULL) AS "retire!""#,
        destinataire.0,
        utilisateur.0
    )
    .fetch_one(pool)
    .await?;
    Err(if retire {
        Erreur::metier("MESSAGE_RETIRE", "Ce message a été retiré par l'école.")
    } else {
        Erreur::Introuvable { entite: "message" }
    })
}

/// Marque lu au cloud ; la lecture descend vers l'école à la synchronisation. Déjà lu, ou
/// d'une année clôturée : rien ne change. Un message d'un autre : comme s'il n'existait pas.
pub async fn lire_message_portail(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    destinataire: DestinataireMessageId,
) -> Result<(), Erreur> {
    message_portail(pool, utilisateur, destinataire).await?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        sqlx::query!(
            "INSERT INTO lecture_message (id, ecole_id, annee_scolaire_id, destinataire_message_id,
                                          lecteur_id, modifie_par)
             SELECT $1, d.ecole_id, d.annee_scolaire_id, d.id, $3, $3
               FROM destinataire_message d JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
              WHERE d.id = $2 AND y.statut <> 'cloturee'
             ON CONFLICT (destinataire_message_id) WHERE deleted_at IS NULL DO NOTHING",
            Uuid::now_v7(),
            destinataire.0,
            utilisateur.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
