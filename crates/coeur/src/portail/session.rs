//! Sessions des portails au cloud (D-037) : le jeton n'est montré qu'à l'ouverture et
//! n'est gardé qu'en empreinte ; 5 mots de passe faux en 15 minutes ferment la porte.

use domaine::connexion::Identifiant;
use domaine::id::UtilisateurId;
use domaine::portail::{DUREE_SESSION_PORTAIL, ECHECS_PERMIS, FENETRE_ECHECS};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::comptes::se_connecter_portail;
use crate::{Erreur, securite};

/// Une session ouverte : le jeton n'est montré qu'ici.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionPortail {
    pub jeton: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expire_le: OffsetDateTime,
    pub utilisateur: UtilisateurId,
}

fn secondes(d: time::Duration) -> i64 {
    d.whole_seconds()
}

/// Les échecs récents sur cet identifiant, depuis la dernière connexion réussie.
async fn echecs(cx: &mut PgConnection, identifiant: &str) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM tentative_connexion t
            WHERE t.identifiant = $1 AND NOT t.reussie
              AND t.le > now() - $2::bigint * interval '1 second'
              AND t.le > coalesce((SELECT max(r.le) FROM tentative_connexion r
                                    WHERE r.identifiant = $1 AND r.reussie), '-infinity')"#,
        identifiant,
        secondes(FENETRE_ECHECS)
    )
    .fetch_one(&mut *cx)
    .await?)
}

async fn noter(cx: &mut PgConnection, identifiant: &str, reussie: bool) -> Result<(), Erreur> {
    sqlx::query!(
        "INSERT INTO tentative_connexion (id, identifiant, reussie) VALUES ($1, $2, $3)",
        Uuid::now_v7(),
        identifiant,
        reussie
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Se connecter à son portail. Un identifiant mal écrit est refusé comme un mauvais mot de
/// passe, sans rien noter.
pub async fn ouvrir_session(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
) -> Result<SessionPortail, Erreur> {
    let Ok(cle) = Identifiant::nouveau(identifiant) else {
        return Err(se_connecter_portail(pool, identifiant, mot_de_passe)
            .await
            .err()
            .unwrap_or_else(|| Erreur::Introuvable { entite: "compte" }));
    };
    let cle = cle.as_str().to_owned();
    {
        let mut cx = pool.acquire().await?;
        if echecs(&mut cx, &cle).await? >= ECHECS_PERMIS {
            return Err(Erreur::metier(
                "TROP_D_ESSAIS",
                format!(
                    "Trop de mots de passe faux : réessayer dans {} minutes, ou demander un code (mot de passe oublié).",
                    FENETRE_ECHECS.whole_minutes()
                ),
            ));
        }
    }
    let utilisateur = match se_connecter_portail(pool, identifiant, mot_de_passe).await {
        Ok(u) => u,
        Err(e) => {
            // L'échec est noté hors de toute transaction : il reste, même si on s'arrête là.
            if e.code() == "IDENTIFIANTS_INCORRECTS" {
                noter(&mut *pool.acquire().await?, &cle, false).await?;
            }
            return Err(e);
        }
    };
    let jeton = securite::jeton()?;
    let mut tx = pool.begin().await?;
    noter(&mut tx, &cle, true).await?;
    let expire_le = sqlx::query_scalar!(
        "INSERT INTO session_portail (id, utilisateur_id, empreinte, expire_le, modifie_par)
         VALUES ($1, $2, $3, now() + $4::bigint * interval '1 second', $2)
         RETURNING expire_le",
        Uuid::now_v7(),
        utilisateur.0,
        securite::empreinte(&jeton),
        secondes(DUREE_SESSION_PORTAIL)
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(SessionPortail {
        jeton,
        expire_le,
        utilisateur,
    })
}

fn session_invalide() -> Erreur {
    Erreur::metier(
        "SESSION_EXPIREE",
        "La session est fermée ou expirée : se reconnecter.",
    )
}

/// Le compte d'un jeton : session ouverte, non expirée, compte actif.
pub async fn reconnaitre(pool: &PgPool, jeton: &str) -> Result<UtilisateurId, Erreur> {
    let u = sqlx::query_scalar!(
        "UPDATE session_portail s SET vue_le = now()
           FROM utilisateur u
          WHERE s.empreinte = $1 AND s.fermee_le IS NULL AND s.expire_le > now()
            AND u.id = s.utilisateur_id AND u.actif AND u.deleted_at IS NULL
          RETURNING s.utilisateur_id",
        securite::empreinte(jeton)
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(session_invalide)?;
    Ok(UtilisateurId(u))
}

pub async fn fermer_session(pool: &PgPool, jeton: &str) -> Result<(), Erreur> {
    let n = sqlx::query!(
        "UPDATE session_portail SET fermee_le = now()
          WHERE empreinte = $1 AND fermee_le IS NULL",
        securite::empreinte(jeton)
    )
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(session_invalide());
    }
    Ok(())
}

/// Ferme toutes les sessions d'un compte (mot de passe changé).
pub(crate) async fn fermer_toutes(cx: &mut PgConnection, utilisateur: Uuid) -> Result<u64, Erreur> {
    Ok(sqlx::query!(
        "UPDATE session_portail SET fermee_le = now()
          WHERE utilisateur_id = $1 AND fermee_le IS NULL",
        utilisateur
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}
