//! Les appareils de l'école côté serveur d'école (Y3, D-026 points 1, 2 et 6 ; D173, D174) :
//! la clé d'un appareil inscrit, la session d'une personne sur cet appareil, son horloge.
//!
//! Le serveur ne garde que des empreintes (clé, jeton) ; les empreintes de mot de passe ne
//! quittent jamais le serveur (la connexion passe par `coeur::acces::se_connecter`).

use coeur::Erreur;
use coeur::acces::appareils::{DemandeAppareil, enregistrer_appareil_dans};
use coeur::contexte::{self, Contexte};
use coeur::rejouer;
use domaine::id::{AppareilId, EcoleId, UtilisateurId};
use domaine::valeurs::CodeAppareil;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::liaison::{cle_bien_formee, empreinte, tirer};

/// Durée d'une session d'appareil, en jours (D-026, point 2) **[HYPOTHÈSE]**.
pub const SESSION_JOURS: i64 = 30;
/// Écart d'horloge toléré, en secondes (D-026, point 6) **[HYPOTHÈSE]**.
pub const ECART_TOLERE: i32 = 300;

/// Un appareil inscrit : sa clé n'est montrée qu'ici, une fois (à mettre dans le code à
/// scanner, avec l'identité de l'école).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppareilInscrit {
    pub appareil: AppareilId,
    pub code: String,
    pub cle: String,
    pub ecole: EcoleId,
}

/// **[AMÉLIORATION]** (D-041) Le premier poste du bureau, inscrit depuis le serveur lui-même
/// (commande `inscrire-poste`) : la personne se connecte comme sur un appareil (même garde
/// des essais), l'inscription passe pour le serveur de l'école et exige `appareil.gerer`.
pub async fn inscrire_poste(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
    code: &str,
    nom: &str,
) -> Result<AppareilInscrit, Erreur> {
    let ctx = depuis_le_serveur(pool, identifiant, mot_de_passe).await?;
    inscrire_appareil(
        pool,
        &ctx,
        &DemandeAppareil {
            nom: nom.to_owned(),
            code: code.to_owned(),
            type_appareil: domaine::enums::TypeAppareil::Poste,
        },
    )
    .await
}

/// Une personne reconnue sur le serveur lui-même, sans poste encore relié.
pub(crate) async fn depuis_le_serveur(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
) -> Result<Contexte, Erreur> {
    let utilisateur = connexion_gardee(pool, identifiant, mot_de_passe).await?;
    let mut cx = pool.acquire().await?;
    let (_, serveur) = contexte::installation(&mut cx).await?;
    Contexte::ouvrir_ecole(&mut cx, utilisateur, serveur).await
}

/// Inscrit un appareil et lui donne sa clé, dans la même transaction — `appareil.gerer`.
pub async fn inscrire_appareil(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeAppareil,
) -> Result<AppareilInscrit, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let a = inscrire_appareil_dans(&mut tx, ctx, d).await?;
        tx.commit().await?;
        Ok(a)
    })
    .await
}

/// [`inscrire_appareil`] dans une transaction ouverte (D-117 : le premier poste naît avec l'école).
pub(crate) async fn inscrire_appareil_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeAppareil,
) -> Result<AppareilInscrit, Erreur> {
    let cle = tirer()?;
    let code = CodeAppareil::nouveau(&d.code)?;
    let id = enregistrer_appareil_dans(&mut *tx, ctx, d).await?;
    sqlx::query!(
        "INSERT INTO cle_appareil (appareil_id, empreinte) VALUES ($1, $2)",
        id.0,
        empreinte(&cle)
    )
    .execute(&mut *tx)
    .await?;
    Ok(AppareilInscrit {
        appareil: id,
        code: code.as_str().to_owned(),
        cle,
        ecole: ctx.ecole_id,
    })
}

/// Donne une nouvelle clé à un appareil (l'ancienne ne vaut plus, ses sessions sont fermées
/// **[HYPOTHÈSE]**) — `appareil.gerer`. Un appareil révoqué n'en reçoit pas.
pub async fn nouvelle_cle_appareil(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
) -> Result<String, Erreur> {
    let code = CodeAppareil::nouveau(code)?;
    let cle = tirer()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        coeur::acces::droits::de(&mut tx, ctx)
            .await?
            .exiger("appareil.gerer")?;
        let appareil = sqlx::query!(
            r#"SELECT id, (actif AND deleted_at IS NULL) AS "actif!" FROM appareil
                WHERE ecole_id = $1 AND code = $2 FOR UPDATE"#,
            ctx.ecole_id.0,
            code.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "appareil" })?;
        if !appareil.actif {
            return Err(Erreur::metier(
                "APPAREIL_DEJA_REVOQUE",
                format!("L'appareil {} est révoqué.", code.as_str()),
            ));
        }
        sqlx::query!(
            "INSERT INTO cle_appareil (appareil_id, empreinte) VALUES ($1, $2)
             ON CONFLICT (appareil_id) DO UPDATE SET empreinte = EXCLUDED.empreinte, creee_le = now()",
            appareil.id,
            empreinte(&cle)
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE session_appareil SET fermee_le = now() WHERE appareil_id = $1 AND fermee_le IS NULL",
            appareil.id
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await?;
    Ok(cle)
}

/// L'horloge de l'appareil vue du serveur (D174).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Horloge {
    /// Heure de l'appareil moins heure du serveur, en secondes.
    pub ecart_secondes: i32,
    /// Au-delà de l'écart toléré : demander à la personne de régler l'heure.
    pub a_regler: bool,
}

impl Horloge {
    fn de(ecart_secondes: i32) -> Horloge {
        Horloge {
            ecart_secondes,
            a_regler: ecart_secondes.unsigned_abs() > ECART_TOLERE.unsigned_abs(),
        }
    }

    /// Ce que l'application dit quand l'heure est à régler (D174).
    pub fn conseil(self) -> Option<String> {
        self.a_regler.then(|| {
            format!(
                "L'heure de cet appareil est en {} : la régler, elle date les appels.",
                ecart_dit(self.ecart_secondes)
            )
        })
    }
}

/// « avance de 12 minutes », « retard de 2 heures ».
pub(crate) fn ecart_dit(secondes: i32) -> String {
    let s = secondes.unsigned_abs();
    let combien = match s {
        0..=5_399 => format!("{} minutes", (s + 30) / 60),
        5_400..=129_599 => format!("{} heures", (s + 1_800) / 3_600),
        _ => format!("{} jours", (s + 43_200) / 86_400),
    };
    format!(
        "{} de {combien}",
        if secondes > 0 { "avance" } else { "retard" }
    )
}

/// Note l'heure donnée par l'appareil et l'écart avec le serveur.
async fn noter_horloge(
    cx: &mut PgConnection,
    appareil: AppareilId,
    heure_appareil: OffsetDateTime,
) -> Result<Horloge, Erreur> {
    let ecart = sqlx::query_scalar!(
        r#"INSERT INTO etat_appareil (appareil_id, vu_le, ecart_horloge_secondes)
           VALUES ($1, now(), round(extract(epoch FROM ($2::timestamptz - now())))::int4)
           ON CONFLICT (appareil_id) DO UPDATE
              SET vu_le = EXCLUDED.vu_le, ecart_horloge_secondes = EXCLUDED.ecart_horloge_secondes
           RETURNING ecart_horloge_secondes"#,
        appareil.0,
        heure_appareil
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(Horloge::de(ecart))
}

/// Une session ouverte : le jeton n'est montré qu'ici.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub jeton: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expire_le: OffsetDateTime,
    pub ecole: EcoleId,
    pub appareil: AppareilId,
    pub utilisateur: UtilisateurId,
    pub horloge: Horloge,
}

fn cle_inconnue() -> Erreur {
    Erreur::metier(
        "CLE_APPAREIL_INCONNUE",
        "Cet appareil n'est pas reconnu par l'école : demander un nouveau code à la direction.",
    )
}

fn session_expiree() -> Erreur {
    Erreur::metier(
        "SESSION_EXPIREE",
        "La session a expiré : se reconnecter. Rien de ce qui a été saisi n'est perdu.",
    )
}

/// **[AMÉLIORATION]** (D-041) Cinq mots de passe faux en quinze minutes bloquent
/// l'identifiant ; une connexion réussie remet le compte à zéro. Un identifiant mal écrit
/// n'est pas compté.
async fn connexion_gardee(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
) -> Result<UtilisateurId, Erreur> {
    use domaine::portail::{ECHECS_PERMIS, FENETRE_ECHECS};
    let Ok(cle) = domaine::connexion::Identifiant::nouveau(identifiant) else {
        return coeur::acces::comptes::se_connecter(pool, identifiant, mot_de_passe).await;
    };
    let cle = cle.as_str().to_owned();
    let echecs = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM tentative_session t
            WHERE t.identifiant = $1 AND NOT t.reussie
              AND t.le > now() - $2::bigint * interval '1 second'
              AND t.le > coalesce((SELECT max(r.le) FROM tentative_session r
                                    WHERE r.identifiant = $1 AND r.reussie), '-infinity')"#,
        cle,
        FENETRE_ECHECS.whole_seconds()
    )
    .fetch_one(pool)
    .await?;
    if echecs >= ECHECS_PERMIS {
        return Err(Erreur::metier(
            "TROP_D_ESSAIS",
            format!(
                "Trop de mots de passe faux : réessayer dans {} minutes, ou voir la direction.",
                FENETRE_ECHECS.whole_minutes()
            ),
        ));
    }
    let r = coeur::acces::comptes::se_connecter(pool, identifiant, mot_de_passe).await;
    let reussie = match &r {
        Ok(_) => true,
        Err(e) if e.code() == "IDENTIFIANTS_INCORRECTS" => false,
        Err(_) => return r,
    };
    sqlx::query!(
        "INSERT INTO tentative_session (id, identifiant, reussie) VALUES ($1, $2, $3)",
        Uuid::now_v7(),
        cle,
        reussie
    )
    .execute(pool)
    .await?;
    r
}

/// Connecte une personne sur un appareil inscrit, sur le réseau de l'école (D-026, point 2).
pub async fn ouvrir_session(
    pool: &PgPool,
    cle_appareil: &str,
    identifiant: &str,
    mot_de_passe: &str,
    heure_appareil: OffsetDateTime,
) -> Result<Session, Erreur> {
    let cle = cle_appareil.trim().to_lowercase();
    let appareil: Option<Uuid> = if cle_bien_formee(&cle) {
        sqlx::query_scalar!(
            "SELECT appareil_id FROM cle_appareil WHERE empreinte = $1",
            empreinte(&cle)
        )
        .fetch_optional(pool)
        .await?
    } else {
        None
    };
    let appareil = AppareilId(appareil.ok_or_else(cle_inconnue)?);
    let utilisateur = connexion_gardee(pool, identifiant, mot_de_passe).await?;
    let jeton = tirer()?;
    let mut tx = pool.begin().await?;
    let ctx = Contexte::ouvrir_ecole(&mut tx, utilisateur, appareil).await?;
    let expire_le = sqlx::query_scalar!(
        "INSERT INTO session_appareil (id, appareil_id, utilisateur_id, empreinte, expire_le)
         VALUES ($1, $2, $3, $4, now() + make_interval(days => $5::int4))
         RETURNING expire_le",
        Uuid::now_v7(),
        appareil.0,
        utilisateur.0,
        empreinte(&jeton),
        SESSION_JOURS as i32
    )
    .fetch_one(&mut *tx)
    .await?;
    let horloge = noter_horloge(&mut tx, appareil, heure_appareil).await?;
    tx.commit().await?;
    Ok(Session {
        jeton,
        expire_le,
        ecole: ctx.ecole_id,
        appareil,
        utilisateur,
        horloge,
    })
}

/// Reconnaît le jeton d'une session : le contexte de la personne sur cet appareil. L'appareil
/// révoqué et le compte désactivé ne passent plus, même avec une session en cours.
pub async fn reconnaitre_session(
    pool: &PgPool,
    jeton: &str,
    heure_appareil: OffsetDateTime,
) -> Result<(Contexte, Horloge), Erreur> {
    let mut tx = pool.begin().await?;
    let session = sqlx::query!(
        "SELECT appareil_id, utilisateur_id FROM session_appareil
          WHERE empreinte = $1 AND fermee_le IS NULL AND expire_le > now()",
        empreinte(jeton)
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(session_expiree)?;
    let appareil = AppareilId(session.appareil_id);
    let ctx =
        Contexte::ouvrir_ecole(&mut tx, UtilisateurId(session.utilisateur_id), appareil).await?;
    let horloge = noter_horloge(&mut tx, appareil, heure_appareil).await?;
    tx.commit().await?;
    Ok((ctx, horloge))
}

/// Ferme une session (déconnexion). Un jeton inconnu ou déjà fermé ne change rien.
pub async fn fermer_session(pool: &PgPool, jeton: &str) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE session_appareil SET fermee_le = now() WHERE empreinte = $1 AND fermee_le IS NULL",
        empreinte(jeton)
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// L'école de ce serveur (pour le code à scanner).
pub async fn ecole_installee(pool: &PgPool) -> Result<EcoleId, Erreur> {
    let mut cx = pool.acquire().await?;
    Ok(contexte::installation(&mut cx).await?.0)
}

/// Quelle école répond à cette adresse (D173) : deux écoles peuvent avoir la même sur leurs
/// deux réseaux. Le téléphone le demande avant d'envoyer quoi que ce soit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EcoleIci {
    pub ecole: EcoleId,
    pub nom: String,
}

pub async fn ecole_ici(pool: &PgPool) -> Result<EcoleIci, Erreur> {
    let ecole = ecole_installee(pool).await?;
    let nom = sqlx::query_scalar!("SELECT nom FROM ecole WHERE id = $1", ecole.0)
        .fetch_one(pool)
        .await?;
    Ok(EcoleIci { ecole, nom })
}
