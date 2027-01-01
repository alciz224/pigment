//! Sessions des portails au cloud (D-037) : le jeton n'est montré qu'à l'ouverture et
//! n'est gardé qu'en empreinte ; 5 mots de passe faux en 15 minutes ferment la porte.
//! Une session **de passage** (poste partagé) se ferme seule ; une session **gardée**, sur le
//! téléphone de la personne, dure 30 jours (D-114, point 3).

use domaine::connexion::Identifiant;
use domaine::id::UtilisateurId;
use domaine::portail::{
    DUREE_SESSION_DE_PASSAGE, DUREE_SESSION_PORTAIL, ECHECS_PERMIS, ECHECS_PERMIS_RESEAU,
    FENETRE_ECHECS, REPOS_SESSION_DE_PASSAGE, Reseau,
};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::comptes::{activer_compte_portail, se_connecter_portail};
use crate::{Erreur, securite};

/// Une session ouverte : le jeton n'est montré qu'ici.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionPortail {
    pub jeton: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expire_le: OffsetDateTime,
    pub utilisateur: UtilisateurId,
    /// La personne a demandé de rester connectée sur ce téléphone.
    pub gardee: bool,
    /// Sinon : après combien de minutes sans rien faire elle se ferme.
    pub repos_minutes: Option<i64>,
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

async fn noter(
    cx: &mut PgConnection,
    identifiant: &str,
    reseau: Option<&Reseau>,
    reussie: bool,
) -> Result<(), Erreur> {
    sqlx::query!(
        "INSERT INTO tentative_connexion (id, identifiant, reseau, reussie) VALUES ($1, $2, $3, $4)",
        Uuid::now_v7(),
        identifiant,
        reseau.map(Reseau::as_str),
        reussie
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Le compte que la personne désigne. **[AMÉLIORATION]** Le nom de connexion d'un papier
/// (« gskipe-622000211 ») se recopie sur un téléphone, qui met une majuscule ou une espace : on
/// le retrouve quand même, si un seul compte lui ressemble. Rien ne dit s'il existe.
async fn designer(pool: &PgPool, saisi: &str) -> Result<Option<String>, Erreur> {
    let Ok(identifiant) = Identifiant::nouveau(saisi) else {
        return Ok(None);
    };
    if !matches!(identifiant, Identifiant::Libre(_)) {
        return Ok(Some(identifiant.as_str().to_owned()));
    }
    let proches = sqlx::query_scalar!(
        "SELECT identifiant FROM utilisateur
          WHERE regexp_replace(lower(identifiant), '[^a-z0-9]', '', 'g')
                = regexp_replace(lower($1), '[^a-z0-9]', '', 'g')
            AND deleted_at IS NULL
          ORDER BY identifiant <> $1 LIMIT 2",
        identifiant.as_str()
    )
    .fetch_all(pool)
    .await?;
    Ok(Some(match proches.as_slice() {
        [seul] => seul.clone(),
        _ => identifiant.as_str().to_owned(),
    }))
}

/// La porte est-elle fermée à cet identifiant (trop d'échecs) ? Ou à ce réseau (D-118) : un
/// robot essaie un mot de passe sur mille comptes, aucun ne voit plus d'un échec.
async fn exiger_porte_ouverte(
    pool: &PgPool,
    cle: &str,
    reseau: Option<&Reseau>,
    sinon: &str,
) -> Result<(), Erreur> {
    let mut cx = pool.acquire().await?;
    let du_reseau = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM tentative_connexion
            WHERE reseau = $1 AND NOT reussie AND le > now() - $2::bigint * interval '1 second'"#,
        reseau.map(Reseau::as_str),
        secondes(FENETRE_ECHECS)
    )
    .fetch_one(&mut *cx)
    .await?;
    if du_reseau >= ECHECS_PERMIS_RESEAU || echecs(&mut cx, cle).await? >= ECHECS_PERMIS {
        return Err(Erreur::metier(
            "TROP_D_ESSAIS",
            format!(
                "Trop d'essais faux : réessayer dans {} minutes{sinon}.",
                FENETRE_ECHECS.whole_minutes()
            ),
        ));
    }
    Ok(())
}

/// Le code remis par l'école, puis la personne est connectée d'emblée. **[AMÉLIORATION]** Un
/// code faux compte comme un mot de passe faux : on n'essaie pas des codes au hasard.
pub async fn activer_et_ouvrir(
    pool: &PgPool,
    reseau: Option<&Reseau>,
    identifiant: &str,
    code: &str,
    mot_de_passe: &str,
    garder: bool,
) -> Result<SessionPortail, Erreur> {
    let cle = designer(pool, identifiant).await?;
    let identifiant = cle.as_deref().unwrap_or(identifiant);
    if let Some(cle) = &cle {
        exiger_porte_ouverte(pool, cle, reseau, ", ou demander un nouveau code à l'école").await?;
    }
    if let Err(e) = activer_compte_portail(pool, identifiant, code, mot_de_passe).await {
        if let Some(cle) = &cle
            && matches!(
                e.code(),
                "CODE_ACTIVATION_INCORRECT" | "AUCUN_COMPTE_A_ACTIVER"
            )
        {
            noter(&mut *pool.acquire().await?, cle, reseau, false).await?;
        }
        return Err(e);
    }
    ouvrir_session(pool, reseau, identifiant, mot_de_passe, garder).await
}

/// Se connecter à son portail. Un identifiant mal écrit est refusé comme un mauvais mot de
/// passe, sans rien noter.
pub async fn ouvrir_session(
    pool: &PgPool,
    reseau: Option<&Reseau>,
    identifiant: &str,
    mot_de_passe: &str,
    garder: bool,
) -> Result<SessionPortail, Erreur> {
    let Some(cle) = designer(pool, identifiant).await? else {
        return Err(se_connecter_portail(pool, identifiant, mot_de_passe)
            .await
            .err()
            .unwrap_or_else(|| Erreur::Introuvable { entite: "compte" }));
    };
    exiger_porte_ouverte(
        pool,
        &cle,
        reseau,
        ", ou demander un code (mot de passe oublié)",
    )
    .await?;
    let utilisateur = match se_connecter_portail(pool, &cle, mot_de_passe).await {
        Ok(u) => u,
        Err(e) => {
            // L'échec est noté hors de toute transaction : il reste, même si on s'arrête là.
            // Un compte pas encore activé le dit : compté pour le réseau (un robot chercherait
            // lesquels attendent leur code), pas pour la personne, qui va taper le sien.
            let sous = match e.code() {
                "IDENTIFIANTS_INCORRECTS" => Some(cle),
                "COMPTE_NON_ACTIVE" => Some(format!("{cle} (à activer)")),
                _ => None,
            };
            if let Some(sous) = sous {
                noter(&mut *pool.acquire().await?, &sous, reseau, false).await?;
            }
            return Err(e);
        }
    };
    let jeton = securite::jeton()?;
    let mut tx = pool.begin().await?;
    noter(&mut tx, &cle, reseau, true).await?;
    let duree = if garder {
        DUREE_SESSION_PORTAIL
    } else {
        DUREE_SESSION_DE_PASSAGE
    };
    let expire_le = sqlx::query_scalar!(
        "INSERT INTO session_portail (id, utilisateur_id, empreinte, expire_le, gardee, modifie_par)
         VALUES ($1, $2, $3, now() + $4::bigint * interval '1 second', $5, $2)
         RETURNING expire_le",
        Uuid::now_v7(),
        utilisateur.0,
        securite::empreinte(&jeton),
        secondes(duree),
        garder
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(SessionPortail {
        jeton,
        expire_le,
        utilisateur,
        gardee: garder,
        repos_minutes: (!garder).then(|| REPOS_SESSION_DE_PASSAGE.whole_minutes()),
    })
}

fn session_invalide() -> Erreur {
    Erreur::metier(
        "SESSION_EXPIREE",
        "La session est fermée ou expirée : se reconnecter.",
    )
}

/// Le compte d'un jeton : session ouverte, non expirée, pas restée trop longtemps sans rien
/// faire si elle est de passage, compte actif.
pub async fn reconnaitre(pool: &PgPool, jeton: &str) -> Result<UtilisateurId, Erreur> {
    let u = sqlx::query_scalar!(
        "UPDATE session_portail s SET vue_le = now()
           FROM utilisateur u
          WHERE s.empreinte = $1 AND s.fermee_le IS NULL AND s.expire_le > now()
            AND (s.gardee OR s.vue_le > now() - $2::bigint * interval '1 second')
            AND u.id = s.utilisateur_id AND u.actif AND u.deleted_at IS NULL
          RETURNING s.utilisateur_id",
        securite::empreinte(jeton),
        secondes(REPOS_SESSION_DE_PASSAGE)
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
