//! « Postes et téléphones » (B38, D-097) : inscrire un poste ou un téléphone, le relier avec un
//! code court, savoir qui s'en sert, en retirer un perdu ; trancher les notes saisies sur un
//! téléphone et changées entre-temps ici (D38, D-026).
//!
//! L'écran désigne un appareil par son code court (« T03 »), jamais par un identifiant interne.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::OnceLock;

use coeur::acces::appareils::{DemandeAppareil, enregistrer_appareil_dans, revoquer_appareil};
use coeur::acces::droits;
use coeur::contexte::Contexte;
use coeur::dessin::{Dessin, dessiner};
use coeur::evaluation::notes::LigneNote;
use coeur::{Erreur, rejouer, securite, vues};
use domaine::connexion::{ALPHABET_CODE_NEUF, normaliser_code_activation};
use domaine::enums::{StatutNote, TypeAppareil};
use domaine::id::{AppareilId, EvaluationId};
use domaine::valeurs::{CodeAppareil, Texte};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::appareil::{AppareilInscrit, ECART_TOLERE};
use crate::geste::{self, Choix};
use crate::liaison::{empreinte, tirer};

const GERER: &str = "appareil.gerer";
const CONSULTER: &str = "conflit.consulter";
const TRANCHER: &str = "conflit.resoudre";
/// Le temps de traverser la cour jusqu'au nouveau poste **[HYPOTHÈSE]**.
const CODE_MINUTES: i32 = 30;
const LONGUEUR_CODE: usize = 8;
/// Les saisies refusées restent montrées ce temps **[HYPOTHÈSE]**.
const REFUS_JOURS: i32 = 30;

// --- L'adresse du serveur sur le réseau de l'école ---------------------------------------------

static ECOUTE: OnceLock<SocketAddr> = OnceLock::new();

/// Le programme dit où il écoute ; l'écran en tire l'adresse à donner aux autres postes.
pub fn noter_ecoute(a: SocketAddr) {
    let _ = ECOUTE.set(a);
}

/// L'adresse de ce serveur vue du réseau ; `None` s'il n'écoute que lui-même. Ouvrir une prise UDP n'envoie rien : le système dit
/// seulement par quelle carte il passerait, avec ou sans Internet. Refait à chaque fois : la box
/// peut donner une autre adresse demain.
fn adresse() -> Option<String> {
    adresse_vue(*ECOUTE.get()?)
}

fn adresse_vue(e: SocketAddr) -> Option<String> {
    if e.ip().is_loopback() {
        return None;
    }
    if !e.ip().is_unspecified() {
        return Some(e.to_string());
    }
    ["192.168.255.254:9", "10.255.255.254:9", "172.31.255.254:9"]
        .iter()
        .filter_map(|cible| {
            let prise = UdpSocket::bind("0.0.0.0:0").ok()?;
            prise.connect(cible).ok()?;
            prise.local_addr().ok().map(|a| a.ip())
        })
        .find(|ip| matches!(ip, IpAddr::V4(v) if !v.is_loopback() && !v.is_unspecified()))
        .map(|ip| format!("{ip}:{}", e.port()))
}

// --- Ce que l'écran reçoit ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Genre {
    Poste,
    Telephone,
}

impl Genre {
    fn type_appareil(self) -> TypeAppareil {
        match self {
            Genre::Poste => TypeAppareil::Poste,
            Genre::Telephone => TypeAppareil::Mobile,
        }
    }

    fn lettre(self) -> char {
        match self {
            Genre::Poste => 'P',
            Genre::Telephone => 'T',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pastille {
    pub ton: &'static str,
    pub texte: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CarteAppareils {
    pub groupe: &'static str,
    pub titre: &'static str,
    pub nombre: usize,
    pub detail: &'static str,
    /// Quand cette carte n'a rien à montrer.
    pub vide: &'static str,
}

/// Où en est le dernier code court donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeDonne {
    EnAttente,
    Servi,
    Expire,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LigneAppareil {
    pub code: String,
    pub nom: String,
    /// `serveur`, `poste` ou `telephone` : l'icône.
    pub genre: &'static str,
    pub sorte: &'static str,
    /// Les cartes de filtre où il compte.
    pub groupes: Vec<&'static str>,
    pub usage: String,
    pub etat: Option<Pastille>,
    pub code_donne: Option<CodeDonne>,
    /// Ce qu'il faut savoir : l'heure à régler, pourquoi il ne se retire pas ici.
    pub note: Option<String>,
    pub peut_renommer: bool,
    pub peut_relier: bool,
    pub peut_retirer: bool,
    /// Ce que retirer veut dire, à lire avant de confirmer.
    pub retirer: &'static str,
}

/// Le code à recopier ou à scanner sur l'appareil : montré une fois.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Remise {
    pub appareil: String,
    pub nom: String,
    pub code: String,
    pub adresse: Option<String>,
    pub dessin: Option<Dessin>,
    pub phrase: String,
    /// Pour un téléphone : quoi faire, dans l'ordre (D-120). Vide pour un poste.
    pub etapes: Vec<&'static str>,
    /// Quand la première étape ne marche pas.
    pub secours: Option<&'static str>,
    pub limite: String,
    /// Ce que l'écran dit quand le code a servi, ou quand il est trop tard.
    pub relie: String,
    pub trop_tard: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteEnConflit {
    pub eleve: String,
    pub telephone: String,
    pub ici: String,
    pub ici_par: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SaisieEnConflit {
    /// Pour les boutons, jamais montrés.
    pub saisie: Uuid,
    pub vu: String,
    pub titre: String,
    pub detail: String,
    pub notes: Vec<NoteEnConflit>,
    pub peut_trancher: bool,
    pub pourquoi: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SaisieRefusee {
    pub titre: String,
    pub raison: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EcranAppareils {
    pub titre: &'static str,
    pub resume: String,
    pub peut_gerer: bool,
    pub cartes: Vec<CarteAppareils>,
    pub lignes: Vec<LigneAppareil>,
    pub vide: Option<&'static str>,
    pub conflits: Vec<SaisieEnConflit>,
    pub refusees: Vec<SaisieRefusee>,
    pub remise: Option<Remise>,
    pub fait: Option<String>,
}

// --- Lire --------------------------------------------------------------------------------------

struct Brut {
    id: Uuid,
    code: String,
    nom: String,
    genre: String,
    actif: bool,
    cle: bool,
    code_expire: Option<OffsetDateTime>,
    code_servi: bool,
    vu_le: Option<OffsetDateTime>,
    ecart: Option<i32>,
    personne: Option<String>,
}

fn accorder(n: usize, un: &str, plusieurs: &str) -> String {
    format!("{n} {}", if n > 1 { plusieurs } else { un })
}

fn ligne(b: Brut, ctx: &Contexte, maintenant: OffsetDateTime) -> LigneAppareil {
    let genre = match b.genre.as_str() {
        "poste" => "poste",
        "mobile" => "telephone",
        _ => "serveur",
    };
    let ici = b.id == ctx.appareil_id.0;
    let serveur = genre == "serveur";
    let attend = b.actif && !b.cle && !serveur;
    let mut groupes = Vec::new();
    if b.actif {
        groupes.push("tous");
        groupes.push(if genre == "telephone" {
            "telephones"
        } else {
            "postes"
        });
        if attend {
            groupes.push("a_relier");
        }
    } else {
        groupes.push("retires");
    }
    let usage = match (&b.personne, b.vu_le) {
        _ if serveur && b.actif => "Garde les données de l'école".to_owned(),
        (Some(p), Some(t)) => format!("{p}, {}", vues::quand(t, maintenant)),
        (None, Some(t)) => format!("Vu {}", vues::quand(t, maintenant)),
        _ => "Personne ne s'y est encore connecté".to_owned(),
    };
    let pastille = |ton, texte: &str| {
        Some(Pastille {
            ton,
            texte: texte.to_owned(),
        })
    };
    let a_regler = b.actif
        && b.ecart
            .is_some_and(|e| e.unsigned_abs() > ECART_TOLERE.unsigned_abs());
    let etat = if !b.actif {
        pastille("doux", "Retiré")
    } else if ici {
        pastille("info", "Vous êtes ici")
    } else if a_regler {
        pastille("attention", "Heure à régler")
    } else if attend {
        pastille("attention", "À relier")
    } else {
        None
    };
    let code_donne = b.code_expire.map(|t| {
        if b.code_servi {
            CodeDonne::Servi
        } else if t > maintenant {
            CodeDonne::EnAttente
        } else {
            CodeDonne::Expire
        }
    });
    let note = if !b.actif || serveur {
        None
    } else if a_regler {
        b.ecart.map(|e| {
            format!(
                "Son heure est en {} : la régler, elle date les appels.",
                crate::appareil::ecart_dit(e)
            )
        })
    } else if let (Some(CodeDonne::EnAttente), Some(t)) = (code_donne, b.code_expire) {
        Some(format!(
            "Un code a été donné ; il vaut jusqu'à {:02}:{:02}.",
            t.hour(),
            t.minute()
        ))
    } else if ici {
        Some("C'est le poste où vous êtes : il se retire depuis un autre.".into())
    } else {
        None
    };
    LigneAppareil {
        genre,
        sorte: match genre {
            "poste" => "Poste du bureau",
            "telephone" => "Téléphone ou tablette",
            _ => "Serveur de l'école",
        },
        groupes,
        usage,
        etat,
        code_donne,
        note,
        peut_renommer: b.actif,
        peut_relier: b.actif && !serveur && !ici,
        peut_retirer: b.actif && !serveur && !ici,
        retirer: if genre == "telephone" {
            "Il ne pourra plus rien lire ni envoyer. Ce qui est déjà arrivé reste ; ce qui n'est \
             pas encore envoyé ne passera plus. Retrouvé, il s'inscrit de nouveau."
        } else {
            "Plus personne ne pourra y travailler. Ce qui y a été fait reste. Pour le remettre en \
             service, il s'inscrit de nouveau."
        },
        code: b.code,
        nom: b.nom,
    }
}

async fn appareils(
    cx: &mut PgConnection,
    ctx: &Contexte,
    maintenant: OffsetDateTime,
) -> Result<Vec<LigneAppareil>, Erreur> {
    Ok(sqlx::query_as!(
        Brut,
        r#"SELECT a.id, a.code, a.nom, a.type AS genre, a.actif,
                  k.appareil_id IS NOT NULL AS "cle!",
                  c.expire_le AS "code_expire?", c.utilise_le IS NOT NULL AS "code_servi!",
                  e.vu_le AS "vu_le?", e.ecart_horloge_secondes AS "ecart?",
                  s.personne AS "personne?"
             FROM appareil a
             LEFT JOIN cle_appareil k ON k.appareil_id = a.id
             LEFT JOIN code_appareil c ON c.appareil_id = a.id
             LEFT JOIN etat_appareil e ON e.appareil_id = a.id
             LEFT JOIN LATERAL (
                 SELECT upper(u.nom) || ' ' || u.prenom AS personne
                   FROM session_appareil s JOIN utilisateur u ON u.id = s.utilisateur_id
                  WHERE s.appareil_id = a.id ORDER BY s.ouverte_le DESC LIMIT 1) s ON true
            WHERE a.ecole_id = $1 AND a.deleted_at IS NULL
            ORDER BY a.actif DESC, a.type = 'serveur_ecole' DESC, a.type = 'poste' DESC,
                     lower(a.nom), a.code"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|b| ligne(b, ctx, maintenant))
    .collect())
}

fn cartes(lignes: &[LigneAppareil]) -> Vec<CarteAppareils> {
    [
        ("tous", "Tous", "En service", "Aucun appareil en service."),
        ("postes", "Postes", "Au bureau", "Aucun poste en service."),
        (
            "telephones",
            "Téléphones",
            "Et tablettes",
            "Aucun téléphone inscrit pour l'instant.",
        ),
        (
            "a_relier",
            "À relier",
            "Pas encore en service",
            "Tous les appareils sont reliés.",
        ),
        (
            "retires",
            "Retirés",
            "Perdus ou remplacés",
            "Aucun appareil retiré.",
        ),
    ]
    .into_iter()
    .map(|(groupe, titre, detail, vide)| CarteAppareils {
        groupe,
        titre,
        nombre: lignes
            .iter()
            .filter(|l| l.groupes.contains(&groupe))
            .count(),
        detail,
        vide,
    })
    .collect()
}

/// Une note telle qu'on la dit : « 16 », « 8,5 », « Absent ».
fn note_dite(statut: Option<&str>, valeur: Option<&str>) -> String {
    match statut.and_then(|s| s.parse::<StatutNote>().ok()) {
        Some(StatutNote::Notee) => valeur.map_or_else(
            || "Notée".to_owned(),
            |v| {
                let v = if v.contains(['.', ',']) {
                    v.trim_end_matches('0').trim_end_matches(['.', ','])
                } else {
                    v
                };
                v.replace('.', ",")
            },
        ),
        Some(StatutNote::AbsentJustifie) => "Absent, justifié".into(),
        Some(StatutNote::Absent) => "Absent".into(),
        Some(StatutNote::Dispense) => "Dispensé".into(),
        Some(StatutNote::NonSaisie) | None => "Aucune note".into(),
    }
}

async fn evaluation_dite(cx: &mut PgConnection, id: Uuid) -> Result<String, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT coalesce(e.libelle, t.libelle) AS "quoi!", m.libelle AS matiere, c.nom AS classe,
                  e.date
             FROM evaluation e
             JOIN type_evaluation t ON t.id = e.type_evaluation_id
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id
             JOIN matiere m ON m.id = p.matiere_id
             JOIN classe c ON c.id = e.classe_id
            WHERE e.id = $1"#,
        id
    )
    .fetch_optional(&mut *cx)
    .await?
    .map_or_else(
        || "Une évaluation".to_owned(),
        |e| {
            format!(
                "{}, {} : {}, {}",
                e.matiere,
                e.classe,
                e.quoi,
                vues::jour(e.date)
            )
        },
    ))
}

/// Les saisies en conflit, avec la valeur **d'aujourd'hui** ici : elle a pu changer encore
/// depuis l'arrivée de la saisie.
async fn conflits(
    cx: &mut PgConnection,
    ctx: &Contexte,
    peut: bool,
    maintenant: OffsetDateTime,
) -> Result<Vec<SaisieEnConflit>, Erreur> {
    let gestes = sqlx::query!(
        r#"SELECT g.cle, g.utilisateur_id, g.fait_le, g.resultat, a.nom AS appareil,
                  upper(u.nom) || ' ' || u.prenom AS "auteur!"
             FROM geste_recu g JOIN appareil a ON a.id = g.appareil_id
             JOIN utilisateur u ON u.id = g.utilisateur_id
            WHERE g.statut = 'conflit' ORDER BY g.recu_le, g.cle"#
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut vus = Vec::with_capacity(gestes.len());
    for g in gestes {
        let resultat = g.resultat.unwrap_or(Value::Null);
        let Some((evaluation, telephone)) = lire_conflit(&resultat) else {
            continue;
        };
        let ids: Vec<Uuid> = telephone.keys().copied().collect();
        let lignes = sqlx::query!(
            r#"SELECT i.id, upper(el.nom) || ' ' || el.prenom AS "eleve!", n.statut AS "statut?",
                      n.valeur::text AS valeur, n.version AS "version?",
                      upper(u.nom) || ' ' || u.prenom AS par
                 FROM inscription i JOIN eleve el ON el.id = i.eleve_id
                 LEFT JOIN note n ON n.inscription_id = i.id AND n.evaluation_id = $1
                                 AND n.deleted_at IS NULL
                 LEFT JOIN utilisateur u ON u.id = n.modifie_par
                WHERE i.id = ANY($2) ORDER BY el.nom, el.prenom, i.id"#,
            evaluation.0,
            &ids
        )
        .fetch_all(&mut *cx)
        .await?;
        let versions: BTreeMap<Uuid, Option<i64>> =
            lignes.iter().map(|l| (l.id, l.version)).collect();
        let sienne = g.utilisateur_id == ctx.utilisateur_id.0;
        vus.push(SaisieEnConflit {
            saisie: g.cle,
            vu: geste::vu(&versions),
            titre: evaluation_dite(cx, evaluation.0).await?,
            detail: format!(
                "Saisie par {} sur « {} », {}.",
                g.auteur,
                g.appareil,
                vues::quand(g.fait_le, maintenant)
            ),
            notes: lignes
                .into_iter()
                .map(|l| {
                    let t = &telephone[&l.id];
                    NoteEnConflit {
                        eleve: l.eleve,
                        telephone: note_dite(Some(t.statut.as_str()), t.valeur.as_deref()),
                        ici: note_dite(l.statut.as_deref(), l.valeur.as_deref()),
                        ici_par: l.par,
                    }
                })
                .collect(),
            peut_trancher: peut && !sienne,
            pourquoi: if sienne && peut {
                Some("C'est votre propre saisie : une autre personne de la direction choisit.")
            } else if !peut {
                Some("La direction choisit.")
            } else {
                None
            },
        });
    }
    Ok(vus)
}

fn lire_conflit(resultat: &Value) -> Option<(EvaluationId, BTreeMap<Uuid, LigneNote>)> {
    let evaluation = serde_json::from_value(resultat["evaluation"].clone()).ok()?;
    let lignes = resultat["conflits"]
        .as_array()?
        .iter()
        .filter_map(|c| serde_json::from_value::<LigneNote>(c["appareil"].clone()).ok())
        .map(|l| (l.inscription.0, l))
        .collect();
    Some((evaluation, lignes))
}

/// Les saisies de téléphone refusées récemment : l'enseignant l'a lu sur son téléphone, la
/// direction peut l'aider **[AMÉLIORATION]**.
async fn refusees(
    cx: &mut PgConnection,
    maintenant: OffsetDateTime,
) -> Result<Vec<SaisieRefusee>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT g.nature, g.code, g.message, g.fait_le, a.nom AS appareil,
                  upper(u.nom) || ' ' || u.prenom AS "auteur!"
             FROM geste_recu g JOIN appareil a ON a.id = g.appareil_id
             JOIN utilisateur u ON u.id = g.utilisateur_id
            WHERE g.statut = 'refuse' AND g.recu_le > now() - make_interval(days => $1)
            ORDER BY g.recu_le DESC, g.cle LIMIT 20"#,
        REFUS_JOURS
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| SaisieRefusee {
        titre: match r.nature.as_str() {
            "faire_l_appel" => "Un appel",
            "saisir_notes" => "Des notes",
            "creer_evaluation" => "Une évaluation",
            _ => "Une saisie",
        }
        .to_owned(),
        raison: (r.code.as_deref() == Some("INTROUVABLE"))
            .then(|| {
                "Ce qu'elle visait n'existe plus ici (une évaluation supprimée, par exemple)."
                    .to_owned()
            })
            .or(r.message)
            .unwrap_or_else(|| "Le serveur ne l'a pas acceptée.".into()),
        detail: format!(
            "{}, sur « {} », {}",
            r.auteur,
            r.appareil,
            vues::quand(r.fait_le, maintenant)
        ),
    })
    .collect())
}

pub async fn ecran(pool: &PgPool, ctx: &Contexte) -> Result<EcranAppareils, Erreur> {
    let maintenant = OffsetDateTime::now_utc();
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let p = d.permissions();
    let peut_gerer = p.contains(GERER);
    let peut_trancher = p.contains(TRANCHER);
    let peut_lire = peut_trancher || p.contains(CONSULTER);
    if !peut_gerer && !peut_lire {
        d.exiger(GERER)?;
    }
    let lignes = if peut_gerer {
        appareils(&mut cx, ctx, maintenant).await?
    } else {
        Vec::new()
    };
    let (conflits, refusees) = if peut_lire {
        (
            conflits(&mut cx, ctx, peut_trancher, maintenant).await?,
            refusees(&mut cx, maintenant).await?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let cartes = cartes(&lignes);
    let resume = if peut_gerer {
        format!(
            "{}, {}",
            accorder(cartes[1].nombre, "poste", "postes"),
            accorder(cartes[2].nombre, "téléphone", "téléphones")
        )
    } else {
        "Les saisies des téléphones".to_owned()
    };
    Ok(EcranAppareils {
        titre: "Postes et téléphones",
        resume,
        peut_gerer,
        cartes,
        lignes,
        vide: (!peut_gerer && conflits.is_empty() && refusees.is_empty())
            .then_some("Rien à trancher : toutes les saisies des téléphones sont passées."),
        conflits,
        refusees,
        remise: None,
        fait: None,
    })
}

// --- Inscrire, relier, renommer, retirer --------------------------------------------------------

/// Un code court tout neuf pour cet appareil ; le précédent ne vaut plus.
async fn donner_code(cx: &mut PgConnection, appareil: Uuid) -> Result<String, Erreur> {
    let code = securite::code_au_hasard(ALPHABET_CODE_NEUF, LONGUEUR_CODE)?;
    sqlx::query!(
        "INSERT INTO code_appareil (appareil_id, empreinte, expire_le)
         VALUES ($1, $2, now() + make_interval(mins => $3))
         ON CONFLICT (appareil_id) DO UPDATE
            SET empreinte = EXCLUDED.empreinte, donne_le = now(), expire_le = EXCLUDED.expire_le,
                utilise_le = NULL",
        appareil,
        empreinte(&code),
        CODE_MINUTES
    )
    .execute(&mut *cx)
    .await?;
    Ok(code)
}

const ETAPES: [&str; 2] = [
    "La première fois : lire l'image avec l'appareil photo du téléphone. Elle ouvre une page qui donne \
     l'application à installer.",
    "Dans l'application, « Scanner l'image » : c'est la même image. Ou recopier l'adresse et le code.",
];
/// Android passe par les données mobiles quand le Wi-Fi n'a pas Internet (E-298).
const SECOURS: &str =
    "La page ne s'ouvre pas ? Couper les données mobiles du téléphone, le temps d'installer.";

/// Ce que le téléphone lit : où est le serveur, et le code. L'école elle-même se présente à
/// l'échange (D173). Une seule image pour installer puis relier (D-120) : l'appareil photo ouvre la
/// page de l'application, et un navigateur n'envoie pas ce qui suit « # ».
fn image_du_telephone(adresse: &str, code: &str) -> String {
    format!("http://{adresse}/telephone#{code}")
}

fn remise(appareil: &str, nom: &str, genre: Genre, code: &str) -> Remise {
    let adresse = adresse();
    let lisible = format!("{} {}", &code[..4], &code[4..]);
    let guide =
        genre == Genre::Telephone && adresse.is_some() && crate::application::ici().is_some();
    Remise {
        appareil: appareil.to_owned(),
        nom: nom.to_owned(),
        dessin: match (genre, &adresse) {
            (Genre::Telephone, Some(a)) => dessiner(&image_du_telephone(a, code)),
            _ => None,
        },
        etapes: if guide { ETAPES.to_vec() } else { Vec::new() },
        secours: guide.then_some(SECOURS),
        phrase: match (genre, adresse.is_some()) {
            (_, false) => {
                "Ce serveur n'est pas encore ouvert au réseau de l'école : aucun autre appareil ne peut \
                 le joindre. Voir la personne qui l'a installé, puis donner un nouveau code."
            }
            (Genre::Poste, _) => {
                "Ouvrir Pigment sur ce poste, puis y recopier l'adresse et le code."
            }
            (Genre::Telephone, _) if guide => "Le téléphone doit être sur le Wi-Fi de l'école.",
            (Genre::Telephone, _) => {
                "L'application des téléphones n'est pas encore sur ce serveur : voir la personne qui \
                 l'a installé. Un téléphone qui l'a déjà, sur le Wi-Fi de l'école, peut scanner \
                 l'image ou recopier l'adresse et le code."
            }
        }
        .into(),
        limite: format!("Vaut {CODE_MINUTES} minutes, une seule fois."),
        relie: format!("« {nom} » est relié : on peut s'y connecter."),
        trop_tard: "Ce code n'est plus valable : ouvrir l'appareil dans la liste pour en donner un autre.",
        adresse,
        code: lisible,
    }
}

/// Le prochain code libre : « P02 », « T14 ». Un code ne ressert jamais, même retiré (D148).
pub(crate) async fn prochain_code(
    cx: &mut PgConnection,
    ctx: &Contexte,
    lettre: char,
) -> Result<String, Erreur> {
    let n = sqlx::query_scalar!(
        r#"SELECT coalesce(max(substr(code, 2)::int8), 0) + 1 AS "n!" FROM appareil
            WHERE ecole_id = $1 AND code ~ ('^' || $2::text || '[0-9]{1,8}$')"#,
        ctx.ecole_id.0,
        lettre.to_string()
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(format!("{lettre}{n:02}"))
}

/// Inscrit un poste ou un téléphone — `appareil.gerer`. Son code est choisi ici ; la clé naît
/// quand l'appareil se relie.
pub async fn inscrire(
    pool: &PgPool,
    ctx: &Contexte,
    genre: Genre,
    nom: &str,
) -> Result<EcranAppareils, Erreur> {
    let (appareil, code) = rejouer!(async {
        let mut tx = pool.begin().await?;
        // Deux inscriptions à la fois : la seconde prend le code suivant.
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let appareil = prochain_code(&mut tx, ctx, genre.lettre()).await?;
        let d = DemandeAppareil {
            nom: nom.to_owned(),
            code: appareil.clone(),
            type_appareil: genre.type_appareil(),
        };
        let id = enregistrer_appareil_dans(&mut tx, ctx, &d).await?;
        let code = donner_code(&mut tx, id.0).await?;
        tx.commit().await?;
        Ok((appareil, code))
    })
    .await?;
    let mut e = ecran(pool, ctx).await?;
    e.remise = Some(remise(&appareil, nom.trim(), genre, &code));
    Ok(e)
}

struct Cible {
    id: Uuid,
    nom: String,
    genre: String,
}

/// L'appareil en service qui porte ce code, verrouillé — `appareil.gerer`.
async fn en_service(tx: &mut PgConnection, ctx: &Contexte, code: &str) -> Result<Cible, Erreur> {
    droits::de(tx, ctx).await?.exiger(GERER)?;
    let code = CodeAppareil::nouveau(code)?;
    let a = sqlx::query!(
        "SELECT id, nom, type AS genre, actif FROM appareil
          WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL FOR UPDATE",
        ctx.ecole_id.0,
        code.as_str()
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "appareil" })?;
    if !a.actif {
        return Err(Erreur::metier(
            "APPAREIL_DEJA_REVOQUE",
            format!("« {} » a été retiré.", a.nom),
        ));
    }
    Ok(Cible {
        id: a.id,
        nom: a.nom,
        genre: a.genre,
    })
}

fn pas_soi_meme(cible: &Cible, ctx: &Contexte) -> Result<(), Erreur> {
    if cible.id == ctx.appareil_id.0 {
        return Err(Erreur::metier(
            "POSTE_OU_L_ON_EST",
            "C'est le poste où vous êtes : le faire depuis un autre poste.",
        ));
    }
    Ok(())
}

/// Un nouveau code pour un appareil déjà inscrit (jamais relié, ou réinstallé). Rien ne change
/// pour lui tant que le code n'a pas servi.
pub async fn nouveau_code(
    pool: &PgPool,
    ctx: &Contexte,
    appareil: &str,
) -> Result<EcranAppareils, Erreur> {
    let mut tx = pool.begin().await?;
    let a = en_service(&mut tx, ctx, appareil).await?;
    pas_soi_meme(&a, ctx)?;
    let genre = match a.genre.as_str() {
        "poste" => Genre::Poste,
        "mobile" => Genre::Telephone,
        _ => {
            return Err(Erreur::metier(
                "SERVEUR_SANS_CODE",
                "Le serveur de l'école ne se relie pas avec un code.",
            ));
        }
    };
    let code = donner_code(&mut tx, a.id).await?;
    tx.commit().await?;
    let mut e = ecran(pool, ctx).await?;
    e.remise = Some(remise(appareil, &a.nom, genre, &code));
    Ok(e)
}

/// Change le nom d'un appareil **[AMÉLIORATION]** ; `avant` est le nom lu à l'écran.
pub async fn renommer(
    pool: &PgPool,
    ctx: &Contexte,
    appareil: &str,
    avant: &str,
    nom: &str,
) -> Result<EcranAppareils, Erreur> {
    let nom = Texte::nouveau("nom de l'appareil", nom)?;
    let mut tx = pool.begin().await?;
    let a = en_service(&mut tx, ctx, appareil).await?;
    if a.nom != avant {
        return Err(Erreur::modifiee_entre_temps());
    }
    sqlx::query!(
        "UPDATE appareil SET nom = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
        a.id,
        nom.as_str(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut e = ecran(pool, ctx).await?;
    e.fait = Some(format!("Il s'appelle maintenant « {} ».", nom.as_str()));
    Ok(e)
}

/// Retire un appareil perdu, volé ou remplacé.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    appareil: &str,
) -> Result<EcranAppareils, Erreur> {
    let nom = {
        let mut tx = pool.begin().await?;
        let a = en_service(&mut tx, ctx, appareil).await?;
        pas_soi_meme(&a, ctx)?;
        a.nom
    };
    revoquer_appareil(pool, ctx, appareil).await?;
    let mut e = ecran(pool, ctx).await?;
    e.fait = Some(format!("« {nom} » est retiré : il n'ouvre plus rien."));
    Ok(e)
}

/// Tranche une saisie en conflit, telle qu'elle a été lue à l'écran.
pub async fn trancher(
    pool: &PgPool,
    ctx: &Contexte,
    saisie: Uuid,
    choix: Choix,
    vu: &str,
) -> Result<EcranAppareils, Erreur> {
    let a = geste::trancher_geste_vu(pool, ctx, saisie, choix, Some(vu)).await?;
    // Appliquer la saisie peut encore être refusé note par note (période close, par exemple).
    let refus = a
        .resultat
        .as_ref()
        .and_then(|r| r["force"]["refus"].as_array())
        .and_then(|r| r.first())
        .and_then(|r| r["message"].as_str().map(str::to_owned));
    let mut e = ecran(pool, ctx).await?;
    e.fait = Some(match (choix, a.statut, refus) {
        (_, geste::Statut::Conflit, _) => a.message.unwrap_or_default(),
        (Choix::GarderServeur, ..) => "Les notes d'ici restent.".into(),
        (Choix::AppliquerAppareil, _, Some(r)) => {
            format!("Une partie n'est pas passée : {r}")
        }
        (Choix::AppliquerAppareil, ..) => "Les notes du téléphone sont prises.".into(),
    });
    Ok(e)
}

// --- L'appareil se relie ------------------------------------------------------------------------

/// Échange un code court contre la clé de l'appareil. Sans session : l'appareil n'en a pas
/// encore. Le code ne sert qu'une fois ; l'ancienne clé, s'il y en avait une, ne vaut plus et
/// ses sessions sont fermées (D-026, point 1).
pub async fn relier(pool: &PgPool, code: &str) -> Result<AppareilInscrit, Erreur> {
    let code = normaliser_code_activation(code).replace('-', "");
    let cle = tirer()?;
    let mut tx = pool.begin().await?;
    let (ecole, _) = coeur::contexte::installation(&mut tx).await?;
    let a = sqlx::query!(
        "SELECT a.id, a.code FROM code_appareil c JOIN appareil a ON a.id = c.appareil_id
          WHERE c.empreinte = $1 AND c.utilise_le IS NULL AND c.expire_le > now()
            AND a.actif AND a.deleted_at IS NULL AND a.ecole_id = $2
            FOR UPDATE",
        empreinte(&code),
        ecole.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        Erreur::metier(
            "CODE_APPAREIL_INCONNU",
            "Ce code n'est pas bon, a déjà servi ou n'est plus valable : en demander un autre à \
             la direction.",
        )
    })?;
    sqlx::query!(
        "INSERT INTO cle_appareil (appareil_id, empreinte) VALUES ($1, $2)
         ON CONFLICT (appareil_id) DO UPDATE SET empreinte = EXCLUDED.empreinte, creee_le = now()",
        a.id,
        empreinte(&cle)
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE session_appareil SET fermee_le = now() WHERE appareil_id = $1 AND fermee_le IS NULL",
        a.id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE code_appareil SET utilise_le = now() WHERE appareil_id = $1",
        a.id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(AppareilInscrit {
        appareil: AppareilId(a.id),
        code: a.code,
        cle,
        ecole,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appareil::ecart_dit;

    #[test]
    fn les_notes_se_disent() {
        assert_eq!(note_dite(Some("notee"), Some("16.00")), "16");
        assert_eq!(note_dite(Some("notee"), Some("8.50")), "8,5");
        assert_eq!(note_dite(Some("notee"), Some("10")), "10");
        assert_eq!(note_dite(Some("notee"), Some("0.00")), "0");
        assert_eq!(note_dite(None, None), "Aucune note");
    }

    #[test]
    fn l_ecart_d_heure_se_dit() {
        assert_eq!(ecart_dit(720), "avance de 12 minutes");
        assert_eq!(ecart_dit(-7_200), "retard de 2 heures");
        assert_eq!(ecart_dit(-172_800), "retard de 2 jours");
    }

    /// La même image que dans les essais de l'application (telephone/test/telephone_test.dart).
    #[test]
    fn l_image_ouvre_la_page_sans_donner_le_code() {
        let image = image_du_telephone("192.168.1.10:8080", "ABCD2345");
        assert_eq!(image, "http://192.168.1.10:8080/telephone#ABCD2345");
        let (envoye, garde) = image.split_once('#').expect("une adresse, puis le code");
        assert!(!envoye.contains("ABCD2345"));
        assert_eq!(garde, "ABCD2345");
    }

    #[test]
    fn l_adresse_donnee_est_joignable() {
        let vue = |a: &str| adresse_vue(a.parse().expect("adresse"));
        assert_eq!(vue("127.0.0.1:8080"), None);
        assert_eq!(
            vue("192.168.1.10:8080").as_deref(),
            Some("192.168.1.10:8080")
        );
        // Ouvert à tous : une vraie adresse du réseau, ou rien, jamais 0.0.0.0.
        if let Some(a) = vue("0.0.0.0:8080") {
            assert!(a.ends_with(":8080") && !a.starts_with("0.") && !a.starts_with("127."));
        }
    }
}
