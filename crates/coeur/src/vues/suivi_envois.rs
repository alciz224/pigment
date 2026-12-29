//! « Suivi des envois » (B42, D-101) : ce qui est parti, ce qui attend, qui n'a pas été joint
//! et pourquoi, le crédit restant (D130, D136). Une personne qui a ouvert le message dans sa
//! boîte est informée, même si son SMS a échoué (D132) ; une personne sans compte que rien
//! n'a touchée ne l'est pas, et l'écran le dit. Le cloud écrit les envois ; l'école les lit.

use std::collections::BTreeMap;

use domaine::enums::{
    CanalExterne, Evenement, FormeExterne, ModeCanal, OrigineMessage, PublicMessage, StatutEnvoi,
    StatutMessage,
};
use domaine::id::{AnneeScolaireId, EleveId, MessageId};
use domaine::messages::{CREDIT_BAS, texte_du_canal, unites_d_envoi};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::classes::Renvoi;
use super::ecrire_parents::{heure_fr, libelle_canal, libelle_public};
use super::impayes::{AnneeChoix, annees};
use super::liste::PAR_PAGE;
use super::messages_automatiques::evenement_dit;
use super::{nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::messages::ecriture::{ENVOYER, SIENNES, annuler_message};
use crate::messages::reglages::CONSULTER;

/// Les destinataires montrés d'abord ; les autres à la demande.
const PREMIERS: i64 = 30;
/// Ce qu'on ajoute à chaque « Voir la suite ».
const SUITE: i64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeEnvoi {
    #[default]
    Tous,
    Attente,
    NonJoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PeriodeSuivi {
    Semaine,
    #[default]
    Mois,
    Annee,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueSuivi {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    pub periode: Option<PeriodeSuivi>,
    /// Écrits à la main, ou automatiques ; vide : tous.
    pub origine: Option<OrigineMessage>,
    pub groupe: Option<GroupeEnvoi>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix<T> {
    pub valeur: T,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteEnvoi {
    pub groupe: GroupeEnvoi,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Pastille {
    pub texte: String,
    pub ton: &'static str,
}

/// Le crédit d'un canal.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CreditVu {
    pub canal: CanalExterne,
    pub libelle: &'static str,
    /// « 412 restants », « Compte de l'école ».
    pub reste: String,
    /// « Parti en 30 jours : 88 SMS · dernier achat : 500 (150 000 GNF) le 12/12/2026 ».
    pub detail: Option<String>,
    /// « 12 envois attendent : racheter du crédit auprès de la plateforme. »
    pub alerte: Option<String>,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneEnvoi {
    pub message: MessageId,
    pub version: i64,
    /// « Une absence · BAH Aïssatou », « Réunion des parents ».
    pub titre: String,
    /// « 29/12/2026 à 10 h 12 · CM2 A · écrit par Mamadou Bah ».
    pub detail: String,
    pub etats: Vec<Pastille>,
    /// La question avant d'annuler, si la personne le peut.
    pub annuler: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranSuivi {
    pub titre: &'static str,
    /// « 2026-2027 · 124 messages ces 30 derniers jours ».
    pub resume: String,
    pub annees: Vec<AnneeChoix>,
    pub annee: Option<AnneeScolaireId>,
    pub hors_ligne: Option<Renvoi>,
    pub credits: Vec<CreditVu>,
    /// Aucun canal allumé : la boîte de réception seulement.
    pub sans_canal: Option<Renvoi>,
    /// Vide pour une année passée : elle se lit en entier.
    pub periodes: Vec<Choix<PeriodeSuivi>>,
    pub periode: PeriodeSuivi,
    pub origines: Vec<Choix<OrigineMessage>>,
    pub cartes: Vec<CarteEnvoi>,
    pub lignes: Vec<LigneEnvoi>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

/// Où en est une personne.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDestinataire {
    /// Pour la clé de la liste (jamais montré).
    pub destinataire: Uuid,
    pub nom: String,
    /// « Tuteur de BAH Aïssatou · 622 00 01 11 ».
    pub detail: String,
    pub etat: Pastille,
    /// Ce qui a été essayé, ou ce qu'on attend, une phrase par ligne.
    pub raisons: Vec<String>,
    /// Pour ouvrir la fiche de l'élève et corriger un numéro (jamais montré).
    pub eleve: Option<EleveId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Suite {
    pub nombre: i64,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DetailEnvoi {
    pub message: MessageId,
    pub objet: Option<String>,
    pub contenu: String,
    /// « Aussi par SMS et WhatsApp. »
    pub canaux: String,
    pub destinataires: Vec<LigneDestinataire>,
    pub suite: Option<Suite>,
}

fn accorder(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or_else(String::new, |p| p.to_uppercase().chain(c).collect())
}

/// Le nom d'une unité payée : un SMS, un message ailleurs.
fn unites(n: i64, canal: CanalExterne) -> String {
    match canal {
        CanalExterne::Sms => format!("{} SMS", nombre(n)),
        CanalExterne::Whatsapp => accorder(n, "message", "messages"),
        CanalExterne::Email => accorder(n, "e-mail", "e-mails"),
    }
}

async fn lire_credits(
    cx: &mut PgConnection,
    ctx: &Contexte,
    maintenant: OffsetDateTime,
) -> Result<Vec<CreditVu>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT c.canal, c.mode, c.actif,
                  coalesce((SELECT sum(k.unites) FROM mouvement_credit k
                             WHERE k.ecole_id = c.ecole_id AND k.canal = c.canal
                               AND k.deleted_at IS NULL), 0)::int8 AS "solde!",
                  (SELECT coalesce(sum(e.unites), 0)::int8 FROM envoi_message e
                    WHERE e.ecole_id = c.ecole_id AND e.canal = c.canal AND e.deleted_at IS NULL
                      AND e.unites IS NOT NULL AND e.horodatage > $2) AS "partis!",
                  (SELECT count(*) FROM envoi_message e
                     JOIN destinataire_message d ON d.id = e.destinataire_message_id
                     JOIN message m ON m.id = d.message_id AND m.statut = 'en_file'
                    WHERE e.ecole_id = c.ecole_id AND e.canal = c.canal AND e.deleted_at IS NULL
                      AND e.statut = 'en_attente') AS "attend!",
                  a.unites AS "achat?", a.montant_gnf AS "prix?", a.le AS "achat_le?"
             FROM configuration_canal c
             LEFT JOIN LATERAL (SELECT k.unites, k.montant_gnf, k.le FROM mouvement_credit k
                                 WHERE k.ecole_id = c.ecole_id AND k.canal = c.canal
                                   AND k.type = 'achat' AND k.deleted_at IS NULL
                                 ORDER BY k.le DESC, k.id DESC LIMIT 1) a ON true
            WHERE c.ecole_id = $1 AND c.deleted_at IS NULL
            ORDER BY array_position(ARRAY['sms', 'whatsapp', 'email'], c.canal)"#,
        ctx.ecole_id.0,
        maintenant - Duration::days(30)
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut vus = Vec::new();
    for l in lignes {
        let plateforme = l.mode == ModeCanal::Plateforme.as_str();
        // Éteint, un canal ne se montre que s'il reste du crédit payé.
        if !l.actif && !(plateforme && l.solde > 0) {
            continue;
        }
        let canal: CanalExterne = l.canal.parse()?;
        let mut detail = Vec::new();
        if l.partis > 0 {
            detail.push(format!("parti en 30 jours : {}", unites(l.partis, canal)));
        }
        if let (true, Some(n), Some(le)) = (plateforme, l.achat, l.achat_le) {
            let prix = l.prix.map(|p| format!(" ({})", gnf(p))).unwrap_or_default();
            detail.push(format!(
                "dernier achat : {}{prix} le {}",
                nombre(i64::from(n)),
                date_fr(le.date())
            ));
        }
        let (alerte, ton) = if !l.actif {
            (
                Some("Éteint : ce crédit reste à l'école.".to_owned()),
                "neutre",
            )
        } else if !plateforme {
            (None, "neutre")
        } else if l.solde <= 0 && l.attend > 0 {
            (
                Some(format!(
                    "{} du crédit. En racheter auprès de la plateforme.",
                    accorder(l.attend, "envoi attend", "envois attendent")
                )),
                "alerte",
            )
        } else if l.solde <= 0 {
            (
                Some("Plus rien ne part par là. En acheter auprès de la plateforme.".to_owned()),
                "alerte",
            )
        } else if l.solde < CREDIT_BAS {
            (Some("Bientôt épuisé.".to_owned()), "attention")
        } else {
            (None, "bon")
        };
        vus.push(CreditVu {
            canal,
            libelle: libelle_canal(canal),
            reste: if !plateforme {
                "Payé par l'école".into()
            } else if l.solde <= 0 {
                "Aucun crédit".into()
            } else {
                accorder(l.solde, "restant", "restants")
            },
            detail: (!detail.is_empty()).then(|| majuscule(&detail.join(" · "))),
            alerte,
            ton,
        });
    }
    Ok(vus)
}

/// Un message et ses destinataires comptés par état.
struct Compte {
    id: Uuid,
    total: i64,
    lus: i64,
    partis: i64,
    attente: i64,
    boite: i64,
    refus: i64,
    non_joints: i64,
}

impl Compte {
    fn dans(&self, g: GroupeEnvoi) -> bool {
        match g {
            GroupeEnvoi::Tous => true,
            GroupeEnvoi::Attente => self.attente > 0,
            GroupeEnvoi::NonJoints => self.non_joints > 0,
        }
    }

    fn pastilles(&self, annule: bool) -> Vec<Pastille> {
        let p = |texte: &str, ton| Pastille {
            texte: texte.to_owned(),
            ton,
        };
        if annule {
            return vec![p("Annulé", "neutre")];
        }
        let seul = self.total == 1;
        [
            (
                self.non_joints,
                "Pas joint",
                "pas joint",
                "pas joints",
                "alerte",
            ),
            (
                self.attente,
                "En attente",
                "en attente",
                "en attente",
                "attention",
            ),
            (self.partis, "Parti", "parti", "partis", "bon"),
            (self.lus, "Lu", "lu", "lus", "bon"),
            (
                self.boite,
                "Dans sa boîte, pas encore lu",
                "dans sa boîte, pas encore lu",
                "dans leur boîte, pas encore lus",
                "neutre",
            ),
            (
                self.refus,
                "N'en veut pas",
                "n'en veut pas",
                "n'en veulent pas",
                "neutre",
            ),
        ]
        .into_iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, tout, un, plusieurs, ton)| {
            if seul {
                p(tout, ton)
            } else {
                p(&accorder(n, un, plusieurs), ton)
            }
        })
        .collect()
    }
}

/// L'écran. `communication.consulter`.
pub async fn ecran_suivi(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueSuivi,
    maintenant: OffsetDateTime,
) -> Result<EcranSuivi, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(CONSULTER)?;
    let tout_annuler = d.exiger(ENVOYER).is_ok();
    let les_siens = d.exiger(SIENNES).is_ok();
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?.map(|a| a.0);
    let liste = annees(&mut cx, ctx, travail).await?;
    let choisie = vue
        .annee
        .filter(|a| liste.iter().any(|(x, _, _)| x == a))
        .or(travail)
        .or(liste.first().map(|(x, _, _)| *x));
    let en_travail = choisie.is_some() && choisie == travail;
    let periode = if en_travail {
        vue.periode.unwrap_or_default()
    } else {
        PeriodeSuivi::Annee
    };
    let texte = vue
        .texte
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let groupe = vue.groupe.unwrap_or_default();
    let relie = sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM liaison_cloud) AS "x!""#)
        .fetch_one(&mut *cx)
        .await?;
    let credits = lire_credits(&mut cx, ctx, maintenant).await?;
    let mut e = EcranSuivi {
        titre: "Suivi des envois",
        resume: String::new(),
        annees: liste
            .iter()
            .map(|(a, l, _)| AnneeChoix {
                annee: *a,
                libelle: l.clone(),
                choisie: Some(*a) == choisie,
            })
            .collect(),
        annee: choisie,
        hors_ligne: (!relie).then(|| Renvoi {
            phrase: "L'école n'est pas encore reliée au cloud : rien ne part vers les familles."
                .into(),
            ecran: "reglages.synchro",
            bouton: "Relier l'école",
        }),
        sans_canal: credits.is_empty().then(|| Renvoi {
            phrase: "SMS, WhatsApp et e-mail sont éteints : seul le portail prévient les familles."
                .into(),
            ecran: "reglages.messages",
            bouton: "Régler",
        }),
        credits,
        periodes: if en_travail {
            vec![
                Choix {
                    valeur: PeriodeSuivi::Semaine,
                    libelle: "7 derniers jours",
                },
                Choix {
                    valeur: PeriodeSuivi::Mois,
                    libelle: "30 derniers jours",
                },
                Choix {
                    valeur: PeriodeSuivi::Annee,
                    libelle: "Toute l'année",
                },
            ]
        } else {
            Vec::new()
        },
        periode,
        origines: vec![
            Choix {
                valeur: OrigineMessage::Manuel,
                libelle: "Écrits par l'école",
            },
            Choix {
                valeur: OrigineMessage::Automatique,
                libelle: "Automatiques",
            },
        ],
        cartes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: groupe != GroupeEnvoi::Tous || vue.origine.is_some() || texte.is_some(),
        fait: None,
        bloque: None,
    };
    let Some(annee) = choisie else {
        e.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(e);
    };
    let depuis: Option<Date> = match periode {
        PeriodeSuivi::Semaine => Some(maintenant.date() - Duration::days(7)),
        PeriodeSuivi::Mois => Some(maintenant.date() - Duration::days(30)),
        PeriodeSuivi::Annee => None,
    };
    let comptes = compter(&mut cx, ctx, annee, depuis, vue.origine, texte).await?;
    let somme = |f: fn(&Compte) -> i64| comptes.iter().map(f).sum::<i64>();
    let combien = |g| i64::try_from(comptes.iter().filter(|c| c.dans(g)).count()).unwrap_or(0);
    let tous = combien(GroupeEnvoi::Tous);
    let personnes = |n: i64| accorder(n, "destinataire", "destinataires");
    e.cartes = [
        (
            GroupeEnvoi::Tous,
            "Tous les messages",
            somme(|c| c.total),
            "neutre",
        ),
        (
            GroupeEnvoi::Attente,
            "En attente",
            somme(|c| c.attente),
            "attention",
        ),
        (
            GroupeEnvoi::NonJoints,
            "Pas joints",
            somme(|c| c.non_joints),
            "alerte",
        ),
    ]
    .into_iter()
    .map(|(g, titre, n, ton)| {
        let messages = combien(g);
        CarteEnvoi {
            groupe: g,
            titre,
            nombre: nombre(messages),
            detail: personnes(n),
            ton: if messages == 0 { "neutre" } else { ton },
            actif: g == groupe,
        }
    })
    .collect();
    let libelle_annee = liste
        .iter()
        .find(|(a, _, _)| *a == annee)
        .map_or("", |(_, l, _)| l.as_str());
    e.resume = format!(
        "{libelle_annee} · {}{}",
        accorder(tous, "message", "messages"),
        match periode {
            PeriodeSuivi::Semaine => " en 7 jours",
            PeriodeSuivi::Mois => " en 30 jours",
            PeriodeSuivi::Annee => "",
        }
    );
    let retenus: Vec<&Compte> = comptes.iter().filter(|c| c.dans(groupe)).collect();
    if retenus.is_empty() {
        e.vide = Some(
            match (texte.is_some() || vue.origine.is_some(), groupe) {
                (true, _) => "Aucun message ne correspond.",
                (_, GroupeEnvoi::Attente) => "Rien n'attend : tout ce qui devait partir est parti.",
                (_, GroupeEnvoi::NonJoints) => "Personne n'a été manqué.",
                (_, GroupeEnvoi::Tous) if periode == PeriodeSuivi::Annee => {
                    "Aucun message pour l'instant."
                }
                (_, GroupeEnvoi::Tous) => "Aucun message sur cette période.",
            }
            .into(),
        );
        return Ok(e);
    }
    e.pages = retenus.len().div_ceil(PAR_PAGE);
    e.page = vue.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = accorder(
        i64::try_from(retenus.len()).unwrap_or(0),
        "message",
        "messages",
    );
    let page: Vec<&Compte> = retenus
        .into_iter()
        .skip((e.page - 1) * PAR_PAGE)
        .take(PAR_PAGE)
        .collect();
    e.lignes = lignes(&mut cx, ctx, &page, en_travail, tout_annuler, les_siens).await?;
    Ok(e)
}

/// Les messages retenus, les plus récents d'abord, comptés par état.
async fn compter(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    depuis: Option<Date>,
    origine: Option<OrigineMessage>,
    texte: Option<&str>,
) -> Result<Vec<Compte>, Erreur> {
    // Tous les mots, dans n'importe quel ordre et sans accents : « Aïssatou Bah », « bah aissatou ».
    let mots: Vec<String> = texte
        .map(cle_de_comparaison)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    // Un message qui concerne un élève se retrouve par cet élève ; un message de groupe, par
    // les élèves de ses destinataires ; tout message, par le nom d'un destinataire.
    let trouves: Option<Vec<Uuid>> = match texte {
        None => None,
        Some(_) => Some(
            sqlx::query_scalar!(
                r#"WITH el AS MATERIALIZED (
                       SELECT i.id FROM inscription i JOIN eleve e ON e.id = i.eleve_id
                        WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.deleted_at IS NULL
                          AND (SELECT bool_and(position(w IN e.nom_recherche) > 0)
                                 FROM unnest($3::text[]) w)),
                   tu AS MATERIALIZED (
                       SELECT t.id FROM tuteur t
                        WHERE t.ecole_id = $1
                          AND (SELECT bool_and(position(w IN t.nom_recherche) > 0)
                                 FROM unnest($3::text[]) w))
                   SELECT m.id FROM message m
                    WHERE m.ecole_id = $1 AND m.annee_scolaire_id = $2 AND m.deleted_at IS NULL
                      AND ((SELECT bool_and(position(w IN outil_cle_recherche(concat_ws(' ', m.objet, m.contenu))) > 0)
                                FROM unnest($3::text[]) w)
                           OR m.inscription_id IN (SELECT id FROM el))
                   UNION
                   SELECT d.message_id FROM destinataire_message d
                    WHERE d.ecole_id = $1 AND d.annee_scolaire_id = $2 AND d.deleted_at IS NULL
                      AND d.tuteur_id IN (SELECT id FROM tu)
                   UNION
                   SELECT d.message_id FROM destinataire_message d
                     JOIN message m ON m.id = d.message_id AND m.inscription_id IS NULL
                    WHERE d.ecole_id = $1 AND d.annee_scolaire_id = $2 AND d.deleted_at IS NULL
                      AND d.tuteur_id IN (SELECT u.tuteur_id FROM tutelle u
                                           WHERE u.deleted_at IS NULL
                                             AND u.inscription_id IN (SELECT id FROM el))"#,
                ctx.ecole_id.0,
                annee.0,
                &mots
            )
            .fetch_all(&mut *cx)
            .await?
            .into_iter()
            .flatten()
            .collect(),
        ),
    };
    Ok(sqlx::query_as!(
        Compte,
        r#"SELECT m.id AS "id!",
                  count(s.id) AS "total!",
                  count(*) FILTER (WHERE s.etat = 'lu') AS "lus!",
                  count(*) FILTER (WHERE s.etat = 'parti') AS "partis!",
                  count(*) FILTER (WHERE s.etat = 'attente') AS "attente!",
                  count(*) FILTER (WHERE s.etat = 'boite') AS "boite!",
                  count(*) FILTER (WHERE s.etat = 'refus') AS "refus!",
                  count(*) FILTER (WHERE s.etat = 'non_joint') AS "non_joints!"
             FROM message m
             LEFT JOIN suivi_destinataire s ON s.message_id = m.id
            WHERE m.ecole_id = $1 AND m.annee_scolaire_id = $2 AND m.deleted_at IS NULL
              AND ($3::date IS NULL OR m.created_at >= $3)
              AND ($4::text IS NULL OR m.origine = $4)
              AND ($5::uuid[] IS NULL OR m.id = ANY($5))
            GROUP BY m.id
            ORDER BY m.created_at DESC, m.id DESC"#,
        ctx.ecole_id.0,
        annee.0,
        depuis,
        origine.map(|o| o.as_str()),
        trouves.as_deref()
    )
    .fetch_all(&mut *cx)
    .await?)
}

async fn lignes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    page: &[&Compte],
    ouverte: bool,
    tout_annuler: bool,
    les_siens: bool,
) -> Result<Vec<LigneEnvoi>, Erreur> {
    let ids: Vec<Uuid> = page.iter().map(|c| c.id).collect();
    let mut fiches: BTreeMap<Uuid, _> = sqlx::query!(
        r#"SELECT m.id AS "id!", m.version AS "version!", m.origine AS "origine!", m.evenement,
                  m.public AS "public!", m.objet, m.contenu AS "contenu!", m.statut AS "statut!",
                  m.auteur_id, m.created_at AS "created_at!", m.annule_le,
                  u.prenom || ' ' || u.nom AS "auteur?",
                  e.nom AS "nom?", e.prenom AS "prenom?", i.suffixe_homonyme AS "suffixe?",
                  coalesce(c.nom, n.libelle, y.libelle) AS "cible?"
             FROM message m
             LEFT JOIN utilisateur u ON u.id = m.auteur_id
             LEFT JOIN inscription i ON i.id = m.inscription_id
             LEFT JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = m.classe_id
             LEFT JOIN niveau n ON n.id = m.niveau_id
             LEFT JOIN cycle y ON y.id = m.cycle_id
            WHERE m.id = ANY($1)"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| (l.id, l))
    .collect();
    let mut vues = Vec::new();
    for c in page {
        let Some(l) = fiches.remove(&c.id) else {
            continue;
        };
        let annule = l.statut == StatutMessage::Annule.as_str();
        let automatique = l.origine == OrigineMessage::Automatique.as_str();
        let eleve = l
            .nom
            .as_deref()
            .zip(l.prenom.as_deref())
            .map(|(n, p)| nom_affiche(n, p, l.suffixe));
        let sujet = match l.evenement.as_deref() {
            Some(ev) => evenement_dit(ev.parse::<Evenement>()?).0.to_owned(),
            None => l.objet.clone().unwrap_or_else(|| debut(&l.contenu, 60)),
        };
        let mut detail = vec![heure_fr(l.created_at)];
        if eleve.is_none() {
            detail.push(match &l.cible {
                Some(x) => x.clone(),
                None => libelle_public(l.public.parse::<PublicMessage>()?).to_owned(),
            });
        }
        detail.push(match l.auteur {
            _ if automatique => "automatique".into(),
            Some(a) => format!("écrit par {a}"),
            None => "écrit par l'école".into(),
        });
        if let Some(t) = l.annule_le {
            detail.push(format!("annulé le {}", date_fr(t.date())));
        }
        let peut = ouverte
            && !annule
            && !automatique
            && (tout_annuler || les_siens && l.auteur_id == Some(ctx.utilisateur_id.0));
        vues.push(LigneEnvoi {
            message: MessageId(l.id),
            version: l.version,
            titre: match eleve {
                Some(x) => format!("{sujet} · {x}"),
                None => sujet,
            },
            detail: detail.join(" · "),
            etats: c.pastilles(annule),
            annuler: peut.then(|| {
                let mut q = "Annuler ce message ? Il quitte les boîtes de réception.".to_owned();
                if c.partis > 0 {
                    q.push_str(" Ce qui est déjà parti ne se rattrape pas.");
                }
                q
            }),
        });
    }
    Ok(vues)
}

/// Les premiers mots d'un message, sur une seule ligne.
pub(super) fn debut(contenu: &str, longueur: usize) -> String {
    let contenu = contenu.split_whitespace().collect::<Vec<_>>().join(" ");
    let d: String = contenu.chars().take(longueur).collect();
    if contenu.chars().count() > longueur {
        format!("{}…", d.trim_end())
    } else {
        d
    }
}

/// Un canal essayé, dit simplement.
fn essai(
    canal: CanalExterne,
    statut: StatutEnvoi,
    erreur: Option<&str>,
    sans_credit: bool,
) -> String {
    let c = libelle_canal(canal);
    match statut {
        StatutEnvoi::EnAttente if sans_credit => format!("{c} : attend du crédit."),
        StatutEnvoi::EnAttente => format!("{c} : prêt à partir."),
        StatutEnvoi::Envoye => format!("{c} : parti."),
        StatutEnvoi::Delivre => format!("{c} : arrivé sur son téléphone."),
        StatutEnvoi::Lu => format!("{c} : lu."),
        StatutEnvoi::Echec => match erreur.map(|e| e.trim().trim_end_matches('.')) {
            Some(e) if !e.is_empty() => format!("{c} : pas arrivé ({e})."),
            _ => format!("{c} : pas arrivé."),
        },
        StatutEnvoi::Abandonne => match erreur {
            Some(e) => format!("{c} : pas envoyé. {e}"),
            None => format!("{c} : pas envoyé."),
        },
    }
}

/// Un message et ses destinataires, ceux qui n'ont pas été joints d'abord.
pub async fn detail_envoi(
    pool: &PgPool,
    ctx: &Contexte,
    message: MessageId,
    combien: Option<i64>,
    maintenant: OffsetDateTime,
) -> Result<DetailEnvoi, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(CONSULTER)?;
    let m = sqlx::query!(
        "SELECT objet, contenu, canaux_externes, programme_pour, perime_le, public, inscription_id,
                origine, forme_externe, textes_externes FROM message
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        message.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "message" })?;
    let demandes: Vec<CanalExterne> = m
        .canaux_externes
        .iter()
        .map(|c| c.parse())
        .collect::<Result<_, _>>()?;
    let combien = combien.unwrap_or(PREMIERS).clamp(1, 10_000);
    let gens = sqlx::query!(
        r#"SELECT s.id AS "id!", s.etat AS "etat!", s.compte AS "compte!",
                  coalesce(t.nom, n.nom, u.nom) AS "nom!",
                  coalesce(t.prenom, n.prenom, u.prenom) AS "prenom!",
                  t.telephone AS "telephone?", s.tuteur_id,
                  coalesce(t.refuse_messages_automatiques, false) AS "refuse!",
                  s.adresse_connue AS "adresse_connue!", s.joignable AS "joignable!",
                  k.eleve_id AS "eleve?", k.nom AS "eleve_nom?", k.prenom AS "eleve_prenom?",
                  k.suffixe_homonyme AS "eleve_suffixe?",
                  count(*) OVER () AS "total!"
             FROM suivi_destinataire s
             LEFT JOIN tuteur t ON t.id = s.tuteur_id
             LEFT JOIN enseignant n ON n.id = s.enseignant_id
             LEFT JOIN utilisateur u ON u.id = s.utilisateur_id
             -- L'élève du message, sinon le premier de ses enfants cette année.
             LEFT JOIN LATERAL (
                 SELECT i.eleve_id, e.nom, e.prenom, i.suffixe_homonyme
                   FROM tutelle x JOIN inscription i ON i.id = x.inscription_id
                   JOIN eleve e ON e.id = i.eleve_id
                  WHERE x.tuteur_id = s.tuteur_id AND x.annee_scolaire_id = s.annee_scolaire_id
                    AND ($3::uuid IS NULL OR i.id = $3)
                  ORDER BY x.deleted_at IS NOT NULL, i.deleted_at IS NOT NULL, e.nom_recherche, i.id
                  LIMIT 1) k ON true
            WHERE s.message_id = $1
            ORDER BY array_position(ARRAY['non_joint', 'attente', 'refus', 'boite', 'parti', 'lu'],
                                    s.etat),
                     lower(coalesce(t.nom, n.nom, u.nom)), lower(coalesce(t.prenom, n.prenom, u.prenom)),
                     s.id
            LIMIT $2"#,
        message.0,
        combien,
        m.inscription_id
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = gens.iter().map(|g| g.id).collect();
    let forme: FormeExterne = m.forme_externe.parse()?;
    let mut essais: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for l in sqlx::query!(
        r#"WITH soldes AS MATERIALIZED (
               SELECT k.canal, sum(k.unites) AS solde FROM mouvement_credit k
                WHERE k.ecole_id = $2 AND k.deleted_at IS NULL GROUP BY k.canal)
           SELECT e.destinataire_message_id AS "destinataire!", e.canal AS "canal!",
                  e.statut AS "statut!", e.erreur,
                  coalesce(c.mode = 'plateforme', true) AS "plateforme!",
                  coalesce(k.solde, 0)::int8 AS "solde!"
             FROM envoi_message e
             LEFT JOIN soldes k ON k.canal = e.canal
             LEFT JOIN configuration_canal c ON c.ecole_id = e.ecole_id AND c.canal = e.canal
                                            AND c.deleted_at IS NULL
            WHERE e.destinataire_message_id = ANY($1) AND e.deleted_at IS NULL
            ORDER BY e.created_at, e.id"#,
        &ids,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let canal: CanalExterne = l.canal.parse()?;
        // Un long message coûte plusieurs unités : un reste peut ne pas suffire.
        let propre = m
            .textes_externes
            .as_ref()
            .and_then(|t| t.get(canal.as_str()))
            .and_then(|t| t.as_str());
        let cout = unites_d_envoi(canal, &texte_du_canal(propre, &m.contenu, forme, canal));
        essais.entry(l.destinataire).or_default().push(essai(
            canal,
            l.statut.parse()?,
            l.erreur.as_deref(),
            l.plateforme && l.solde < i64::from(cout),
        ));
    }
    let total = gens.first().map_or(0, |g| g.total);
    let automatique = m.origine == OrigineMessage::Automatique.as_str();
    let destinataires: Vec<LigneDestinataire> = gens
        .into_iter()
        .map(|g| {
            let mut raisons = essais.remove(&g.id).unwrap_or_default();
            let dehors = !raisons.is_empty();
            match g.etat.as_str() {
                "attente" if !dehors => raisons.push(match m.programme_pour {
                    Some(t) if t > maintenant && !demandes.is_empty() => {
                        format!("Partira après le {}, hors des heures calmes.", heure_fr(t))
                    }
                    _ => "Partira au prochain échange avec le cloud.".into(),
                }),
                "non_joint" | "boite" | "refus" if !dehors && !demandes.is_empty() => {
                    raisons.push(if automatique && g.refuse {
                        "Ne veut pas de messages automatiques dehors.".into()
                    } else if !g.adresse_connue {
                        format!("Aucune adresse pour {}.", enumerer(&demandes, " ou "))
                    } else if !g.joignable {
                        format!(
                            "{} : éteint dans les réglages.",
                            enumerer(&demandes, " et ")
                        )
                    } else if m.perime_le.is_some_and(|t| t <= maintenant) {
                        "Pas parti à temps : le message n'était plus utile.".into()
                    } else {
                        "Pas parti : son numéro a été ajouté après le message.".into()
                    });
                }
                _ => {}
            }
            if matches!(g.etat.as_str(), "non_joint" | "attente" | "refus") && !g.compte {
                raisons.push("Sans compte au portail : ne peut pas encore le lire.".into());
            } else if g.etat == "non_joint" {
                raisons.push("Le message est dans sa boîte de réception, pas encore lu.".into());
            }
            let mut detail = Vec::new();
            if let (Some(n), Some(p)) = (&g.eleve_nom, &g.eleve_prenom) {
                detail.push(format!("Tuteur de {}", nom_affiche(n, p, g.eleve_suffixe)));
            }
            if let Some(t) = &g.telephone {
                detail.push(telephone_affiche(t).replace(' ', "\u{a0}"));
            }
            let (texte, ton) = match g.etat.as_str() {
                "annule" => ("Annulé", "neutre"),
                "lu" => ("Lu", "bon"),
                "parti" => ("Parti", "bon"),
                "attente" => ("En attente", "attention"),
                "boite" => ("Dans sa boîte, pas encore lu", "neutre"),
                "refus" => ("N'en veut pas", "neutre"),
                _ => ("Pas joint", "alerte"),
            };
            LigneDestinataire {
                destinataire: g.id,
                nom: nom_affiche(&g.nom, &g.prenom, None),
                detail: detail.join(" · "),
                etat: Pastille {
                    texte: texte.into(),
                    ton,
                },
                raisons,
                eleve: g.eleve.map(EleveId),
            }
        })
        .collect();
    let reste = total - i64::try_from(destinataires.len()).unwrap_or(0);
    Ok(DetailEnvoi {
        message,
        objet: m.objet,
        contenu: m.contenu,
        canaux: if m.public.parse::<PublicMessage>()?.vers_des_familles() {
            if demandes.is_empty() {
                "Boîte de réception du portail seulement.".into()
            } else {
                format!("Boîte de réception, et {}.", enumerer(&demandes, " ou "))
            }
        } else {
            "Boîte de réception du personnel.".into()
        },
        destinataires,
        suite: (reste > 0).then(|| Suite {
            nombre: combien + SUITE,
            libelle: format!(
                "Voir la suite ({})",
                accorder(reste, "autre personne", "autres personnes")
            ),
        }),
    })
}

fn enumerer(canaux: &[CanalExterne], lien: &str) -> String {
    canaux
        .iter()
        .map(|c| libelle_canal(*c))
        .collect::<Vec<_>>()
        .join(lien)
}

/// Annule un message écrit à la main, puis rend l'écran à jour.
pub async fn annuler_du_suivi(
    pool: &PgPool,
    ctx: &Contexte,
    message: MessageId,
    version: i64,
    vue: &VueSuivi,
    maintenant: OffsetDateTime,
) -> Result<EcranSuivi, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(CONSULTER)?;
    drop(cx);
    annuler_message(pool, ctx, message, version).await?;
    let mut e = ecran_suivi(pool, ctx, vue, maintenant).await?;
    e.fait = Some("Message annulé : il n'est plus dans les boîtes de réception.".into());
    Ok(e)
}
