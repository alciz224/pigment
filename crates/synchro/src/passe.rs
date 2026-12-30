//! L'échange avec le cloud, tout seul et à la demande (B37, D-096) : une **passe** monte puis
//! descend, et note comment elle s'est terminée. Une seule à la fois par serveur d'école ; sans
//! Internet, rien n'est perdu et rien n'est bloqué : la suivante reprend.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use coeur::contexte::Contexte;
use coeur::erreur::Famille;
use coeur::portee::TABLES;
use coeur::{Erreur, acces::droits, vues};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::catalogue::circule;
use crate::client::ClientCloud;
use crate::conflits::{ConflitSync, conflits_en_attente};
use crate::{Partenaire, Sens, dernier_accuse, liaison};

/// Le rythme ordinaire **[HYPOTHÈSE]**.
pub const CADENCE_MINUTES: u64 = 10;
/// Sans Internet, on réessaie plus vite : la connexion ne revient parfois qu'un moment
/// **[HYPOTHÈSE]**.
const REPRISE: Duration = Duration::from_secs(120);
/// Ce qu'une demande faite à l'écran attend ; l'échange continue ensuite sans elle.
const PATIENCE: Duration = Duration::from_secs(8);
/// Le verrou consultatif de la passe.
const VERROU: (i32, i32) = (0x5049_474D, 1);

/// Le rythme de ce serveur, en secondes, pour le dire à l'écran. Zéro : jamais tout seul.
static CADENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resultat {
    Reussie,
    SansInternet,
    /// Le cloud a refusé, avec sa phrase (clé inconnue ou révoquée…).
    Refusee(String),
    Panne,
}

impl Resultat {
    fn code(&self) -> &'static str {
        match self {
            Resultat::Reussie => "reussie",
            Resultat::SansInternet => "sans_internet",
            Resultat::Refusee(_) => "refusee",
            Resultat::Panne => "panne",
        }
    }
}

/// Ce qu'une passe a donné.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Passe {
    PasDeLiaison,
    DejaEnCours,
    Faite(Resultat),
}

/// Le cloud n'a pas été joint (pas d'Internet, délai dépassé), à la différence d'un cloud qui
/// répond mal.
pub(crate) fn sans_internet(e: &Erreur) -> bool {
    match e {
        Erreur::Technique { source, .. } => source
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|r| r.is_connect() || r.is_timeout() || r.is_request()),
        _ => false,
    }
}

fn juger(e: &Erreur) -> Resultat {
    match e.famille() {
        Famille::Technique if sans_internet(e) => Resultat::SansInternet,
        Famille::Technique | Famille::Integrite => Resultat::Panne,
        _ => Resultat::Refusee(e.message_utilisateur()),
    }
}

/// Un échange complet, noté. Le verrou vit dans une transaction ouverte : il tombe avec elle,
/// même si la passe est abandonnée en route.
pub async fn passer(pool: &PgPool) -> Result<Passe, Erreur> {
    let mut garde = pool.begin().await?;
    let libre = sqlx::query_scalar!(
        r#"SELECT pg_try_advisory_xact_lock($1, $2) AS "libre!""#,
        VERROU.0,
        VERROU.1
    )
    .fetch_one(&mut *garde)
    .await?;
    if !libre {
        return Ok(Passe::DejaEnCours);
    }
    let client = match ClientCloud::de_la_liaison(pool).await {
        Ok(c) => c,
        Err(e) if e.code() == "PAS_DE_LIAISON" => return Ok(Passe::PasDeLiaison),
        Err(e) => return Err(e),
    };
    let (resultat, non_passees) = match client.synchroniser(pool).await {
        Ok((montee, descente)) => {
            if montee.lots + descente.lots > 0 {
                tracing::info!(
                    envoyes = montee.lots,
                    recus = descente.lots,
                    "synchronisation : lots"
                );
            }
            (Resultat::Reussie, montee.rapport.refus.len())
        }
        Err(e) => {
            let r = juger(&e);
            if r == Resultat::SansInternet {
                tracing::info!("synchronisation : le cloud n'est pas joignable");
            } else {
                tracing::warn!(erreur = %e, "synchronisation");
            }
            (r, 0)
        }
    };
    let message = match &resultat {
        Resultat::Refusee(m) => Some(m.as_str()),
        _ => None,
    };
    let non_passees = i32::try_from(non_passees).unwrap_or(i32::MAX);
    if non_passees > 0 {
        tracing::warn!(non_passees, "lignes non acceptées par le cloud");
    }
    sqlx::query!(
        "INSERT INTO passe_synchro (id, essayee_le, reussie_le, resultat, message, non_passees, non_passees_le)
         VALUES (1, clock_timestamp(), CASE WHEN $1 = 'reussie' THEN clock_timestamp() END, $1, $2, $3,
                 CASE WHEN $3 > 0 THEN clock_timestamp() END)
         ON CONFLICT (id) DO UPDATE
            SET essayee_le = EXCLUDED.essayee_le,
                reussie_le = coalesce(EXCLUDED.reussie_le, passe_synchro.reussie_le),
                resultat = EXCLUDED.resultat, message = EXCLUDED.message,
                non_passees = CASE WHEN EXCLUDED.non_passees > 0 THEN EXCLUDED.non_passees
                                   ELSE passe_synchro.non_passees END,
                non_passees_le = coalesce(EXCLUDED.non_passees_le, passe_synchro.non_passees_le)",
        resultat.code(),
        message,
        non_passees
    )
    .execute(&mut *garde)
    .await?;
    garde.commit().await?;
    Ok(Passe::Faite(resultat))
}

/// La boucle du serveur d'école : une passe au démarrage, puis à chaque `cadence` ; plus tôt
/// quand le cloud n'était pas joignable. `cadence` nulle : jamais tout seul.
pub async fn boucle(pool: PgPool, cadence: Duration, reprise: Duration) {
    CADENCE.store(cadence.as_secs(), Ordering::Relaxed);
    if cadence.is_zero() {
        tracing::info!("synchronisation automatique coupée (SYNCHRO_MINUTES=0)");
        return;
    }
    loop {
        let attente = match passer(&pool).await {
            Ok(Passe::Faite(Resultat::SansInternet)) => reprise.min(cadence),
            Ok(_) => cadence,
            Err(e) => {
                tracing::warn!(erreur = %e, "synchronisation automatique");
                cadence
            }
        };
        tokio::time::sleep(attente).await;
    }
}

/// La cadence demandée par la configuration (`SYNCHRO_MINUTES`) : dix minutes si rien n'est
/// écrit, ou si la valeur ne se lit pas.
pub fn cadence(valeur: Option<&str>) -> Duration {
    let minutes = match valeur.map(str::trim).filter(|v| !v.is_empty()) {
        None => CADENCE_MINUTES,
        Some(v) => v.parse().unwrap_or_else(|_| {
            tracing::warn!(valeur = v, "SYNCHRO_MINUTES illisible : dix minutes");
            CADENCE_MINUTES
        }),
    };
    Duration::from_secs(minutes.min(24 * 60) * 60)
}

/// La reprise ordinaire après une coupure d'Internet.
pub fn reprise() -> Duration {
    REPRISE
}

// --- L'écran « Synchronisation » --------------------------------------------------------------

const PERMISSIONS: [&str; 3] = ["appareil.gerer", "conflit.consulter", "conflit.resoudre"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EtatVu {
    /// `bon`, `neutre`, `attention` ou `alerte`.
    pub ton: &'static str,
    pub titre: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fait {
    pub libelle: &'static str,
    pub valeur: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DifferenceVue {
    pub quoi: String,
    pub ici: String,
    pub cloud: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConflitVu {
    /// Pour le bouton, jamais montré.
    pub id: Uuid,
    pub titre: String,
    pub detail: String,
    pub differences: Vec<DifferenceVue>,
    /// Faux : rien à choisir (la copie attend qu'une place se libère), ou pas le droit.
    pub a_trancher: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EcranSynchro {
    pub titre: &'static str,
    pub resume: String,
    pub relie: bool,
    pub en_cours: bool,
    pub etat: EtatVu,
    pub faits: Vec<Fait>,
    /// L'adresse enregistrée, pour préremplir le formulaire. La clé n'est jamais rendue.
    pub adresse: Option<String>,
    pub peut_relier: bool,
    pub conflits: Vec<ConflitVu>,
    pub fait: Option<String>,
}

struct Ligne {
    adresse: String,
    liee_le: OffsetDateTime,
    essayee_le: Option<OffsetDateTime>,
    reussie_le: Option<OffsetDateTime>,
    resultat: Option<String>,
    message: Option<String>,
    non_passees: Option<i32>,
    non_passees_le: Option<OffsetDateTime>,
}

async fn droits_de(cx: &mut PgConnection, ctx: &Contexte) -> Result<(bool, bool), Erreur> {
    let d = droits::de(&mut *cx, ctx).await?;
    let p = d.permissions();
    if !PERMISSIONS.iter().any(|x| p.contains(*x)) {
        d.exiger(PERMISSIONS[0])?;
    }
    Ok((p.contains("appareil.gerer"), p.contains("conflit.resoudre")))
}

/// L'écran : où en est l'échange, ce qui attend, les désaccords.
pub async fn ecran(pool: &PgPool, ctx: &Contexte) -> Result<EcranSynchro, Erreur> {
    let maintenant = OffsetDateTime::now_utc();
    let mut cx = pool.acquire().await?;
    let (peut_relier, peut_trancher) = droits_de(&mut cx, ctx).await?;
    let l = sqlx::query_as!(
        Ligne,
        r#"SELECT l.adresse, l.liee_le, p.essayee_le AS "essayee_le?", p.reussie_le,
                  p.resultat AS "resultat?", p.message, p.non_passees AS "non_passees?",
                  p.non_passees_le
             FROM liaison_cloud l LEFT JOIN passe_synchro p ON p.id = l.id"#
    )
    .fetch_optional(&mut *cx)
    .await?;
    let en_cours = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM pg_locks
                           WHERE locktype = 'advisory' AND granted AND objsubid = 2
                             AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
                             AND classid::bigint = $1 AND objid::bigint = $2) AS "oui!""#,
        i64::from(VERROU.0),
        i64::from(VERROU.1)
    )
    .fetch_one(&mut *cx)
    .await?;
    drop(cx);
    let conflits = conflits_en_attente(pool, Some(Uuid::nil()))
        .await?
        .into_iter()
        .map(|c| conflit_vu(c, peut_trancher, maintenant))
        .collect();
    let mut e = EcranSynchro {
        titre: "Synchronisation",
        resume: String::new(),
        relie: l.is_some(),
        en_cours: en_cours && l.is_some(),
        etat: EtatVu {
            ton: "neutre",
            titre: "Pas encore relié au cloud".into(),
            detail: "L'école travaille normalement. Relié, le cloud garde une copie de vos \
                     données et ouvre le portail aux parents."
                .into(),
        },
        faits: Vec::new(),
        adresse: None,
        peut_relier,
        conflits,
        fait: None,
    };
    let Some(l) = l else {
        e.resume = "L'école et le cloud ne se parlent pas encore".into();
        return Ok(e);
    };
    let reste = a_envoyer(pool).await?;
    e.etat = etat(&l, e.en_cours, reste, maintenant);
    e.resume = match l.reussie_le {
        Some(t) => format!("Dernier échange réussi : {}", vues::quand(t, maintenant)),
        None => "Aucun échange réussi pour l'instant".into(),
    };
    if l.resultat.as_deref().is_some_and(|r| r != "reussie")
        && let Some(t) = l.essayee_le
    {
        e.faits.push(Fait {
            libelle: "Dernier essai",
            valeur: vues::quand(t, maintenant),
        });
    }
    e.faits.push(Fait {
        libelle: "À envoyer",
        valeur: if reste == 0 {
            "Rien, tout est parti".into()
        } else {
            changements(reste)
        },
    });
    e.faits.push(Fait {
        libelle: "Envoi automatique",
        valeur: rythme(CADENCE.load(Ordering::Relaxed)),
    });
    if let (Some(n), Some(t)) = (l.non_passees.filter(|n| *n > 0), l.non_passees_le) {
        e.faits.push(Fait {
            libelle: "Pas accepté par le cloud",
            valeur: format!(
                "{} {}. Le service Pigment le voit et s'en occupe.",
                changements(i64::from(n)),
                vues::quand(t, maintenant)
            ),
        });
    }
    e.adresse = Some(l.adresse);
    Ok(e)
}

fn changements(n: i64) -> String {
    if n > 1 {
        format!("{} changements", coeur::accueil::nombre(n))
    } else {
        format!("{n} changement")
    }
}

fn rythme(secondes: u64) -> String {
    match secondes / 60 {
        0 => "Coupé sur ce serveur : utiliser le bouton".into(),
        1 => "Chaque minute, s'il y a Internet".into(),
        m => format!("Toutes les {m} minutes, s'il y a Internet"),
    }
}

fn etat(l: &Ligne, en_cours: bool, reste: i64, maintenant: OffsetDateTime) -> EtatVu {
    let vu = |ton, titre: &str, detail: String| EtatVu {
        ton,
        titre: titre.to_owned(),
        detail,
    };
    if en_cours {
        return vu(
            "neutre",
            "Échange en cours…",
            "Vous pouvez continuer à travailler.".into(),
        );
    }
    let depuis = l.reussie_le.unwrap_or(l.liee_le);
    let jours = (maintenant.date() - depuis.date()).whole_days();
    match l.resultat.as_deref() {
        None => vu(
            "neutre",
            "Premier échange à venir",
            "Il part tout seul, ou tout de suite avec le bouton.".into(),
        ),
        Some("refusee") => vu(
            "alerte",
            "Le cloud a refusé l'échange",
            l.message
                .clone()
                .unwrap_or_else(|| "Prévenir le service Pigment.".into()),
        ),
        Some("reussie") if jours < coeur::accueil::JOURS_SANS_CLOUD => vu(
            "bon",
            if reste == 0 {
                "Tout est à jour"
            } else {
                "L'échange se passe bien"
            },
            if reste == 0 {
                "Le cloud a les mêmes données que l'école.".into()
            } else if reste == 1 {
                "1 changement partira au prochain échange.".into()
            } else {
                format!("{} partiront au prochain échange.", changements(reste))
            },
        ),
        Some(r) if jours >= coeur::accueil::JOURS_SANS_CLOUD => vu(
            "attention",
            &format!("Rien n'est parti depuis {jours} jours"),
            if r == "sans_internet" {
                "Vérifier Internet sur l'ordinateur du serveur. Rien n'est perdu : tout partira \
                 à son retour."
                    .into()
            } else {
                "Rien n'est perdu. Prévenir le service Pigment si cela dure.".into()
            },
        ),
        Some("sans_internet") => vu(
            "neutre",
            "Le cloud n'est pas joignable",
            "Sans doute pas d'Internet. Rien n'est perdu : tout partira à son retour.".into(),
        ),
        Some(_) => vu(
            "attention",
            "Le dernier échange n'a pas abouti",
            "Rien n'est perdu : un nouvel essai part tout seul.".into(),
        ),
    }
}

/// Les fiches changées depuis ce que le cloud a confirmé, chacune comptée une fois.
async fn a_envoyer(pool: &PgPool) -> Result<i64, Erreur> {
    let depuis = dernier_accuse(pool, Partenaire::Cloud).await?;
    let tables: Vec<String> = TABLES
        .iter()
        .filter(|t| circule(t.nom, Sens::Montant))
        .map(|t| t.nom.to_owned())
        .collect();
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM (
             SELECT DISTINCT table_nom, ligne_id FROM journal_modification
              WHERE seq > $1 AND table_nom = ANY($2)) x"#,
        depuis,
        &tables
    )
    .fetch_one(pool)
    .await?)
}

/// « Synchroniser maintenant ». L'échange se fait à côté : si la personne quitte l'écran ou si
/// c'est long, il continue ; l'écran le dit et se relit.
pub async fn lancer(pool: &PgPool, ctx: &Contexte) -> Result<EcranSynchro, Erreur> {
    droits_de(&mut *pool.acquire().await?, ctx).await?;
    let a_part = pool.clone();
    let tache = tokio::spawn(async move { passer(&a_part).await });
    let passe = match tokio::time::timeout(PATIENCE, tache).await {
        Ok(fini) => Some(fini.map_err(Erreur::technique)??),
        Err(_) => None,
    };
    if passe == Some(Passe::PasDeLiaison) {
        return Err(Erreur::metier(
            "PAS_DE_LIAISON",
            "L'école n'est pas encore reliée au cloud.",
        ));
    }
    let mut e = ecran(pool, ctx).await?;
    if passe == Some(Passe::Faite(Resultat::Reussie)) {
        e.fait = Some("L'échange avec le cloud est fait.".into());
    }
    Ok(e)
}

/// Relie l'école au cloud, ou change sa clé — `appareil.gerer`. La clé est essayée d'abord :
/// refusée par le cloud, ou celle d'une autre école, elle n'est pas enregistrée. Sans Internet
/// elle l'est, et le premier échange dira si elle convient.
pub async fn relier(
    pool: &PgPool,
    ctx: &Contexte,
    adresse: &str,
    cle: &str,
) -> Result<EcranSynchro, Erreur> {
    droits::de(&mut *pool.acquire().await?, ctx)
        .await?
        .exiger("appareil.gerer")?;
    let adresse = adresse.trim();
    let adresse = if adresse.contains("://") {
        adresse.to_owned()
    } else {
        format!("https://{adresse}")
    };
    // Une clé recopiée d'un message arrive souvent avec des espaces ou des retours à la ligne.
    let cle: String = cle.split_whitespace().collect();
    let (adresse, cle) = liaison::valider(&adresse, &cle)?;
    let client = ClientCloud::nouveau(&adresse, &cle)?;
    let joint = match tokio::time::timeout(PATIENCE * 2, client.verifier(ctx.ecole_id)).await {
        Err(_) => false,
        Ok(Ok(())) => true,
        Ok(Err(e)) if sans_internet(&e) => false,
        Ok(Err(e)) if e.famille() == Famille::Technique => {
            return Err(Erreur::metier(
                "PAS_LE_CLOUD",
                "Cette adresse répond, mais ce n'est pas le cloud Pigment. Vérifier l'adresse.",
            ));
        }
        Ok(Err(e)) if e.code() == "CLE_INCONNUE" => {
            return Err(Erreur::metier(
                "CLE_INCONNUE",
                "Le cloud ne connaît pas cette clé. La copier de nouveau, en entier.",
            ));
        }
        Ok(Err(e)) => return Err(e),
    };
    liaison::lier_au_cloud(pool, ctx, &adresse, &cle).await?;
    let mut e = lancer(pool, ctx).await?;
    e.fait = Some(
        if joint {
            "L'école est reliée au cloud."
        } else {
            "C'est enregistré, mais le cloud n'a pas répondu : Internet est coupé, ou l'adresse \
             est fausse."
        }
        .into(),
    );
    Ok(e)
}

/// Tranche un désaccord, et rend l'écran relu.
pub async fn trancher(
    pool: &PgPool,
    ctx: &Contexte,
    id: Uuid,
    choix: crate::conflits::ChoixSync,
) -> Result<EcranSynchro, Erreur> {
    crate::conflits::trancher_a_l_ecole(pool, ctx, id, choix).await?;
    let mut e = ecran(pool, ctx).await?;
    e.fait = Some("C'est tranché.".into());
    Ok(e)
}

fn conflit_vu(c: ConflitSync, peut_trancher: bool, maintenant: OffsetDateTime) -> ConflitVu {
    let versions = c.motif == "version";
    ConflitVu {
        id: c.id,
        titre: nom_de_table(&c.table).to_owned(),
        detail: format!(
            "Reçu {}. {}",
            vues::quand(c.recu_le, maintenant),
            if versions {
                "L'école et le cloud n'ont pas la même chose."
            } else {
                "La place est déjà prise ici : cela passera tout seul quand elle se libérera."
            }
        ),
        differences: c
            .differences
            .into_iter()
            .filter(|d| !d.colonne.ends_with("_id"))
            .map(|d| DifferenceVue {
                quoi: en_mots(&d.colonne),
                ici: valeur(&d.ici),
                cloud: valeur(&d.recue),
            })
            .collect(),
        a_trancher: versions && peut_trancher,
    }
}

/// Ce qui descend du cloud : les référentiels du pays et ce qui vient du portail.
fn nom_de_table(table: &str) -> &'static str {
    match table {
        "utilisateur" => "Un compte",
        "demande_portail" => "Une demande d'un parent",
        "confirmation_rattachement" => "Le rattachement d'un compte",
        "lecture_message" | "envoi_message" => "Un message",
        "mouvement_credit" => "Le crédit des messages",
        "accuse_transfert" | "controle_transfert" => "Un transfert d'élève",
        "region" | "prefecture" | "commune" | "localite" => "Un lieu du pays",
        "matiere" | "niveau" | "serie" | "cycle" | "niveau_serie" => "Le programme du pays",
        "role" | "permission" | "role_permission" => "Les droits fixés par le pays",
        _ => "Une information du pays",
    }
}

fn en_mots(colonne: &str) -> String {
    let mots = colonne.replace('_', " ");
    let mut c = mots.chars();
    c.next()
        .map(|p| p.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn valeur(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "Rien".into(),
        serde_json::Value::Bool(b) => if *b { "Oui" } else { "Non" }.into(),
        serde_json::Value::String(s) if s.is_empty() => "Rien".into(),
        serde_json::Value::String(s) => s.clone(),
        autre => autre.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_cadence_se_lit_sans_jamais_bloquer() {
        assert_eq!(cadence(None), Duration::from_secs(600));
        assert_eq!(cadence(Some(" 5 ")), Duration::from_secs(300));
        assert_eq!(cadence(Some("0")), Duration::ZERO);
        assert_eq!(cadence(Some("dix")), Duration::from_secs(600));
        assert_eq!(cadence(Some("")), Duration::from_secs(600));
    }

    #[test]
    fn le_rythme_se_dit() {
        assert_eq!(rythme(600), "Toutes les 10 minutes, s'il y a Internet");
        assert!(rythme(0).starts_with("Coupé"));
    }
}
