//! « Ma boîte » (B44, D-103) : ce que l'école écrit à la personne (D132), le plus récent
//! d'abord. Tout le personnel y a droit et n'y voit que le sien. Ouvrir un message le marque
//! lu, et l'école le voit dans « Suivi des envois » (D-101) : rien d'autre ne le marque.

use domaine::enums::PublicMessage;
use domaine::id::MessageId;
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::OffsetDateTime;

use super::incidents::jour_fr;
use super::liste::PAR_PAGE;
use super::suivi_envois::debut;
use crate::Erreur;
use crate::accueil::nombre;
use crate::contexte::Contexte;
use crate::messages::boites::lire_recu;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeBoite {
    #[default]
    Tous,
    ALire,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueBoite {
    pub groupe: Option<GroupeBoite>,
    pub texte: Option<String>,
    pub page: Option<usize>,
    /// Ouverts depuis ce filtre : lus, ils restent dans « À lire » sous les yeux.
    #[serde(default)]
    pub ouverts: Vec<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteBoite {
    pub groupe: GroupeBoite,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneBoite {
    pub message: MessageId,
    pub titre: String,
    /// « Mamadou Bah, à tout le personnel », « Vous, aux enseignants ».
    pub de: String,
    /// « Aujourd'hui à 10 h 20 », « Hier à 8 h 05 », « Jeudi 24/12/2026 à 18 h 20 ».
    pub quand: String,
    /// Les premiers mots, sur une ligne.
    pub debut: String,
    pub contenu: String,
    pub a_lire: bool,
    /// « Année 2025-2026, clôturée ».
    pub annee: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranBoite {
    pub titre: &'static str,
    pub resume: String,
    pub cartes: Vec<CarteBoite>,
    pub lignes: Vec<LigneBoite>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
}

fn messages(n: usize) -> String {
    let combien = nombre(i64::try_from(n).unwrap_or(0));
    format!("{combien} {}", if n > 1 { "messages" } else { "message" })
}

fn quand(t: OffsetDateTime, maintenant: OffsetDateTime) -> String {
    let jour = match (maintenant.date() - t.date()).whole_days() {
        0 => "Aujourd'hui".to_owned(),
        1 => "Hier".to_owned(),
        _ => {
            let j = jour_fr(t.date());
            let mut c = j.chars();
            c.next()
                .map(|p| p.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
    };
    format!("{jour} à {} h {:02}", t.hour(), t.minute())
}

/// L'écran. Aucune permission : chacun lit ce qui lui est adressé, et rien d'autre.
pub async fn ecran_boite(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueBoite,
    maintenant: OffsetDateTime,
) -> Result<EcranBoite, Erreur> {
    let mut recus = sqlx::query!(
        r#"SELECT r.message_id AS "id!", r.a_lire AS "a_lire!", m.objet, m.contenu, m.public,
                  m.created_at, m.auteur_id, u.nom AS "nom?", u.prenom AS "prenom?",
                  an.libelle AS annee, (y.statut = 'cloturee') AS "close!"
             FROM messages_recus($1, $2) r
             JOIN message m ON m.id = r.message_id
             JOIN annee_scolaire y ON y.id = m.annee_scolaire_id
             JOIN annee an ON an.id = y.annee_id
             LEFT JOIN utilisateur u ON u.id = m.auteur_id
            ORDER BY m.created_at DESC, m.id DESC"#,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_all(pool)
    .await?;
    let groupe = vue.groupe.unwrap_or_default();
    let mots: Vec<String> = cle_de_comparaison(vue.texte.as_deref().unwrap_or_default())
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let en_tout = recus.iter().filter(|l| l.a_lire).count();
    let resume = match (recus.is_empty(), en_tout) {
        (true, _) => "Aucun message pour l'instant".into(),
        (false, 0) => "Tout est lu".into(),
        (false, n) => format!("{} à lire", messages(n)),
    };
    if !mots.is_empty() {
        recus.retain(|l| {
            let ou = cle_de_comparaison(&format!(
                "{} {} {} {}",
                l.objet.as_deref().unwrap_or_default(),
                l.contenu,
                l.prenom.as_deref().unwrap_or_default(),
                l.nom.as_deref().unwrap_or_default()
            ));
            mots.iter().all(|m| ou.contains(m.as_str()))
        });
    }
    let a_lire = recus.iter().filter(|l| l.a_lire).count();
    let carte = |g, titre, n: usize, detail, ton| CarteBoite {
        groupe: g,
        titre,
        nombre: nombre(i64::try_from(n).unwrap_or(0)),
        detail,
        ton: if n == 0 { "neutre" } else { ton },
        actif: g == groupe,
    };
    let cartes = vec![
        carte(
            GroupeBoite::Tous,
            "Tous",
            recus.len(),
            "le plus récent d'abord",
            "neutre",
        ),
        carte(
            GroupeBoite::ALire,
            "À lire",
            a_lire,
            match a_lire {
                0 => "tout est lu",
                1 => "pas encore ouvert",
                _ => "pas encore ouverts",
            },
            "attention",
        ),
    ];
    if groupe == GroupeBoite::ALire {
        recus.retain(|l| l.a_lire || vue.ouverts.contains(&MessageId(l.id)));
    }
    let n = recus.len();
    let pages = n.div_ceil(PAR_PAGE).max(1);
    let page = vue.page.unwrap_or(1).clamp(1, pages);
    let lignes = recus
        .into_iter()
        .skip((page - 1) * PAR_PAGE)
        .take(PAR_PAGE)
        .map(|l| {
            let auteur = if l.auteur_id == Some(ctx.utilisateur_id.0) {
                "Vous".to_owned()
            } else {
                match (&l.prenom, &l.nom) {
                    (Some(p), Some(n)) => format!("{p} {n}"),
                    _ => "L'école".to_owned(),
                }
            };
            Ok(LigneBoite {
                message: MessageId(l.id),
                titre: l.objet.unwrap_or_else(|| "Message de l'école".into()),
                de: match l.public.parse()? {
                    PublicMessage::Enseignants => format!("{auteur}, aux enseignants"),
                    _ => format!("{auteur}, à tout le personnel"),
                },
                quand: quand(l.created_at, maintenant),
                debut: debut(&l.contenu, 110),
                contenu: l.contenu,
                a_lire: l.a_lire,
                annee: l.close.then(|| format!("Année {}, clôturée", l.annee)),
            })
        })
        .collect::<Result<Vec<_>, Erreur>>()?;
    Ok(EcranBoite {
        titre: "Ma boîte",
        resume,
        cartes,
        vide: lignes.is_empty().then_some(if !mots.is_empty() {
            "Aucun message ne correspond."
        } else if groupe == GroupeBoite::ALire {
            "Tout est lu."
        } else {
            "Aucun message pour l'instant. Ce que l'école écrit à son personnel arrive ici."
        }),
        lignes,
        compte: messages(n),
        page,
        pages,
        filtre: groupe != GroupeBoite::Tous || !mots.is_empty(),
    })
}

/// Ouvre un message : il est lu, l'école le sait. Puis relit l'écran.
pub async fn ouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueBoite,
    message: MessageId,
    maintenant: OffsetDateTime,
) -> Result<EcranBoite, Erreur> {
    lire_recu(pool, ctx, message).await?;
    ecran_boite(pool, ctx, vue, maintenant).await
}
