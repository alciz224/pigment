//! « Messages automatiques » (B41, D-100) : quand prévenir les familles, avec quel texte, par où, à
//! quelles heures. Tout est éteint au départ (D131) ; la boîte de réception sert toujours (D132).
//! L'école écrit un texte par événement : les modèles de chaque canal (D138) se tiennent seuls.

use std::collections::{BTreeMap, HashMap};

use domaine::enums::{Canal, CanalExterne, DestinatairesRegle, Evenement, ModeCanal, StatutAnnee};
use domaine::id::{AnneeScolaireId, ModeleMessageId};
use domaine::messages::{
    CREDIT_BAS, Silence, ecrire_la_date, ecrire_le_sms, expediteur_propose, forme_conseillee,
    nombre_de_sms, remplir, texte_du_canal,
};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};

use super::classes::{AnneeChoix, Renvoi, enumerer, pluriel};
use super::ecrire_parents::libelle_canal;
use super::regles_conduite::{Choix, Geste};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::contexte::Contexte;
use crate::messages::envois::credits;
use crate::messages::reglages::{
    self, FicheModele, PARAMETRER, changer_canal, changer_silence, modeles, silence_de,
};
use crate::messages::regles::{
    FicheAnnonce, activer_annonce, allumer_annonces, annonces, regler_annonce, verifier_annonce,
};
use crate::noms::{Nomme, chercher_nom};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onglet {
    #[default]
    Annonces,
    Textes,
    Dehors,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VueMessages {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    pub onglet: Option<Onglet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OngletVu {
    pub onglet: Onglet,
    pub libelle: &'static str,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Ce qu'on peut insérer dans un texte.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChampVu {
    /// « {prenom_eleve} », tel qu'il s'insère.
    pub code: String,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnnonceVue {
    pub evenement: Evenement,
    /// Vide : jamais réglé.
    pub version: Option<i64>,
    pub libelle: &'static str,
    pub aide: &'static str,
    pub actif: bool,
    /// « Au contact principal · tout de suite · boîte de réception et SMS » ; vide si éteint.
    pub detail: Option<String>,
    /// Allumé, mais quelque chose l'empêche de partir.
    pub manque: Option<Renvoi>,
    /// La réponse à une demande va à qui l'a faite : rien à choisir.
    pub choisir_destinataires: bool,
    /// Le seuil d'absences se dit une fois par période : pas de résumé par jour.
    pub choisir_rythme: bool,
    pub destinataires: DestinatairesRegle,
    /// « 16:00 » pour un résumé par jour.
    pub resume_a: Option<String>,
    pub canaux: Vec<CanalExterne>,
    pub objet: String,
    pub texte: String,
    pub texte_sms: Option<String>,
    pub champs: Vec<ChampVu>,
    /// Le texte proposé, quand l'école a écrit le sien.
    pub propose: Option<TexteDonne>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TexteDonne {
    pub objet: &'static str,
    pub texte: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeAnnonces {
    pub titre: &'static str,
    pub annonces: Vec<AnnonceVue>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CanalChoix {
    pub canal: CanalExterne,
    pub libelle: &'static str,
}

/// Un texte prêt pour « Écrire aux parents ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TextePret {
    pub texte: ModeleMessageId,
    pub version: i64,
    pub nom: String,
    pub objet: Option<String>,
    pub contenu: String,
    /// La question avant de le retirer.
    pub retirer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CanalVu {
    pub canal: CanalExterne,
    /// Vide : jamais réglé.
    pub version: Option<i64>,
    pub libelle: &'static str,
    pub aide: &'static str,
    pub actif: bool,
    /// « 1 240 SMS restants » ou « Aucun crédit : … ».
    pub credit: Option<String>,
    pub ton: &'static str,
    /// Le nom affiché à la réception : pour les SMS.
    pub demande_nom: bool,
    pub nom: String,
    /// Ce qui change si on l'éteint : dit seulement s'il sert.
    pub eteindre: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HeuresVues {
    pub version: Option<i64>,
    /// « De 20 h à 7 h ».
    pub phrase: String,
    pub debut: String,
    pub fin: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranMessages {
    pub titre: &'static str,
    pub resume: String,
    pub annee: Option<AnneeScolaireId>,
    /// Seulement s'il y en a plusieurs.
    pub annees: Vec<AnneeChoix>,
    pub sans_annee: Option<Renvoi>,
    pub ferme: Option<&'static str>,
    /// Sans le cloud, une famille ne lit rien.
    pub hors_ligne: Option<Renvoi>,
    pub onglets: Vec<OngletVu>,
    pub onglet: Onglet,
    pub principe: &'static str,
    /// Les messages d'une année ouverte.
    pub peut_regler: bool,
    pub proposes: Option<Geste>,
    pub groupes: Vec<GroupeAnnonces>,
    pub destinataires: Vec<Choix<DestinatairesRegle>>,
    pub rythmes: Vec<Choix<bool>>,
    /// L'heure proposée pour un résumé.
    pub heure_proposee: &'static str,
    /// Les canaux allumés, à cocher.
    pub canaux_offerts: Vec<CanalChoix>,
    pub sans_canal: Option<&'static str>,
    pub sans_texte: Option<&'static str>,
    pub textes: Vec<TextePret>,
    pub textes_retires: Vec<TextePret>,
    pub champs_textes: Vec<ChampVu>,
    pub canaux: Vec<CanalVu>,
    pub heures: Option<HeuresVues>,
    pub fait: Option<String>,
}

/// Ce que l'écran envoie pour un événement.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaisieAnnonce {
    pub destinataires: DestinatairesRegle,
    /// « 16:00 » ; vide : tout de suite.
    pub resume_a: Option<String>,
    pub canaux: Vec<CanalExterne>,
    pub objet: String,
    pub texte: String,
    pub texte_sms: Option<String>,
}

/// Le message tel que la famille le lira, avec un élève inventé.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ApercuAnnonce {
    pub objet: String,
    pub contenu: String,
    /// Le SMS tel qu'il part, et ce qu'il coûte.
    pub sms: Option<String>,
    pub cout: Option<String>,
}

const GROUPES: [(&str, &[Evenement]); 4] = [
    (
        "Présence",
        &[
            Evenement::Absence,
            Evenement::Retard,
            Evenement::DepartAnticipe,
            Evenement::SeuilAbsences,
        ],
    ),
    (
        "Paiements",
        &[
            Evenement::RecuPaiement,
            Evenement::EcheanceProche,
            Evenement::Impaye,
        ],
    ),
    (
        "Résultats",
        &[
            Evenement::BulletinDisponible,
            Evenement::ResultatExamenBlanc,
        ],
    ),
    (
        "Vie de l'école",
        &[
            Evenement::DemandeTraitee,
            Evenement::SeanceModifiee,
            Evenement::Sanction,
        ],
    ),
];

/// **[AMÉLIORATION]** Ce qui sert à toutes les écoles, allumé en un geste.
const ESSENTIEL: [Evenement; 4] = [
    Evenement::Absence,
    Evenement::RecuPaiement,
    Evenement::BulletinDisponible,
    Evenement::DemandeTraitee,
];

pub(super) fn evenement_dit(e: Evenement) -> (&'static str, &'static str) {
    match e {
        Evenement::Absence => (
            "Une absence",
            "Après l'appel. Si l'absence est retirée, le message l'est aussi.",
        ),
        Evenement::Retard => ("Un retard", "Après l'appel."),
        Evenement::DepartAnticipe => (
            "Un départ avant la fin",
            "Quand l'élève part avant la fin des cours.",
        ),
        Evenement::SeuilAbsences => (
            "Trop d'absences",
            "Quand l'élève atteint le seuil d'alerte de l'école. Une fois par période.",
        ),
        Evenement::RecuPaiement => (
            "Un paiement reçu",
            "Avec le numéro du reçu et ce qui reste. Un reçu annulé retire le message.",
        ),
        Evenement::EcheanceProche => (
            "Une échéance qui approche",
            "Dans les 7 jours qui la précèdent, une seule fois.",
        ),
        Evenement::Impaye => (
            "Un paiement en retard",
            "Le lendemain de l'échéance, une seule fois.",
        ),
        Evenement::BulletinDisponible => (
            "Un bulletin disponible",
            "Quand il est fait. Un bulletin bloqué par un impayé attend le paiement.",
        ),
        Evenement::ResultatExamenBlanc => (
            "Un résultat d'examen blanc",
            "Quand les résultats sont publiés.",
        ),
        Evenement::DemandeTraitee => (
            "La réponse à une demande",
            "À la personne qui a écrit depuis son portail.",
        ),
        Evenement::SeanceModifiee => (
            "Un cours annulé ou déplacé",
            "Aux familles de la classe. Un remplacement ne s'annonce pas.",
        ),
        Evenement::Sanction => (
            "Une sanction",
            "Seulement celles que la famille peut voir. Le motif n'est jamais écrit.",
        ),
    }
}

fn champ(code: &'static str) -> ChampVu {
    ChampVu {
        code: format!("{{{code}}}"),
        libelle: match code {
            "prenom_eleve" => "Prénom de l'élève",
            "nom_eleve" => "Nom de l'élève",
            "classe" => "Classe",
            "ecole" => "École",
            "date" => "Date",
            "heure" => "Heure",
            "montant" => "Montant",
            "numero_recu" => "Numéro du reçu",
            "periode" => "Période",
            "moyenne" => "Moyenne",
            "demi_journee" => "Matin ou après-midi",
            "motif" => "Détail",
            "solde" => "Reste à payer",
            "echeance" => "Date de l'échéance",
            _ => "Champ",
        },
    }
}

/// « 20 h », « 7 h 30 ».
fn heure_dite(t: Time) -> String {
    if t.minute() == 0 {
        format!("{} h", t.hour())
    } else {
        format!("{} h {:02}", t.hour(), t.minute())
    }
}

fn heure_ecrite(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// « 16:00 » (ou « 16:00:00 »), comme le champ d'heure l'envoie.
fn lire_heure(t: &str) -> Result<Time, Erreur> {
    let mut p = t.trim().split(':').map(|x| x.parse::<u8>().ok());
    match (p.next().flatten(), p.next().flatten()) {
        (Some(h), Some(m)) => Time::from_hms(h, m, 0).ok(),
        _ => None,
    }
    .ok_or_else(|| Erreur::validation("HEURE_INVALIDE", "Donner une heure, par exemple 16:00."))
}

fn detail(f: &FicheAnnonce, e: Evenement, allumes: &[CanalExterne]) -> String {
    let qui = match (e, f.destinataires) {
        (Evenement::DemandeTraitee, _) => "À qui a demandé",
        (_, DestinatairesRegle::ContactPrincipal) => "Au contact principal",
        (_, DestinatairesRegle::TuteursAvecAccesPortail) => "Aux tuteurs qui ont le portail",
    };
    let quand = f.resume_a.map_or_else(
        || "tout de suite".to_owned(),
        |h| format!("un résumé par jour, à {}", heure_dite(h)),
    );
    let mut par = vec!["boîte de réception".to_owned()];
    par.extend(
        f.canaux
            .iter()
            .filter(|c| allumes.contains(c))
            .map(|c| libelle_canal(*c).to_owned()),
    );
    format!("{qui} · {quand} · {}", enumerer(&par))
}

/// L'écran « Messages automatiques ». `communication.parametrer`.
pub async fn ecran_messages(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueMessages,
) -> Result<EcranMessages, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(PARAMETRER)?;
    let annees = sqlx::query!(
        "SELECT s.id, a.code, s.statut, s.seuil_alerte_absences
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let id = match vue.annee {
        Some(a) => Some(a.0),
        None => annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .map(|a| a.0.0)
            .or(annees.first().map(|a| a.id)),
    };
    let annee = annees.iter().find(|a| Some(a.id) == id);
    if annee.is_none() && vue.annee.is_some() {
        return Err(Erreur::Introuvable {
            entite: "année scolaire",
        });
    }
    let onglet = vue.onglet.unwrap_or_default();
    let ouverte = annee.is_some_and(|a| a.statut != StatutAnnee::Cloturee.as_str());
    let regles = match annee {
        Some(a) => annonces(&mut cx, ctx, a.id).await?,
        None => Vec::new(),
    };
    let relie = sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM liaison_cloud) AS "x!""#)
        .fetch_one(&mut *cx)
        .await?;
    let canaux = lire_canaux(&mut cx, pool, ctx, &regles).await?;
    let allumes: Vec<CanalExterne> = canaux.iter().filter(|c| c.actif).map(|c| c.canal).collect();
    let heures = lire_heures(&mut cx, ctx).await?;
    drop(cx);

    let groupes: Vec<GroupeAnnonces> = GROUPES
        .iter()
        .filter(|_| annee.is_some())
        .map(|(titre, evenements)| GroupeAnnonces {
            titre,
            annonces: evenements
                .iter()
                .map(|e| {
                    let r = regles.iter().find(|r| r.evenement == *e);
                    let mut v = annonce_vue(*e, r, &allumes);
                    if v.actif
                        && *e == Evenement::SeuilAbsences
                        && annee.is_some_and(|a| a.seuil_alerte_absences.is_none())
                    {
                        v.manque = Some(Renvoi {
                            phrase: "L'école n'a pas fixé de seuil d'absences : rien ne partira."
                                .into(),
                            ecran: "reglages.annee",
                            bouton: "Fixer le seuil",
                        });
                    }
                    v
                })
                .collect(),
        })
        .collect();
    let (mut textes, mut textes_retires) = (Vec::new(), Vec::new());
    for m in modeles(pool, ctx).await? {
        if m.fiche.evenement.is_some() {
            continue;
        }
        let liste = if m.fiche.actif {
            &mut textes
        } else {
            &mut textes_retires
        };
        liste.push(TextePret {
            texte: m.id,
            version: m.version,
            retirer: format!(
                "Retirer « {} » ? Il ne se choisira plus. On pourra le remettre.",
                m.fiche.nom
            ),
            nom: m.fiche.nom,
            objet: m.fiche.objet,
            contenu: m.fiche.contenu,
        });
    }
    let allumees = regles.iter().filter(|r| r.actif).count() as i64;
    let mut e = EcranMessages {
        titre: "Messages automatiques",
        resume: match (annee, allumees) {
            (None, _) => "Aucune année ouverte".into(),
            (Some(a), 0) => format!("{} · rien ne part tout seul", a.code),
            (Some(a), n) => format!(
                "{} · {}",
                a.code,
                pluriel(n, "message allumé", "messages allumés")
            ),
        },
        annee: annee.map(|a| a.id.into()),
        annees: if annees.len() > 1 {
            annees
                .iter()
                .map(|a| AnneeChoix {
                    annee: a.id.into(),
                    libelle: a.code.clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        sans_annee: annee.is_none().then(|| Renvoi {
            phrase: "Les messages automatiques appartiennent à une année : l'ouvrir d'abord.".into(),
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        }),
        ferme: (annee.is_some() && !ouverte)
            .then_some("Année clôturée : plus rien ne part, ses réglages ne changent plus."),
        hors_ligne: (!relie).then(|| Renvoi {
            phrase: "L'école n'est pas encore reliée au cloud : les familles ne recevront rien avant."
                .into(),
            ecran: "reglages.synchro",
            bouton: "Relier l'école",
        }),
        onglets: Vec::new(),
        onglet,
        principe: match onglet {
            Onglet::Annonces => {
                "Chaque message arrive dans la boîte de réception de la famille, sur son portail. C'est gratuit."
            }
            Onglet::Textes => "Des textes à reprendre dans « Écrire aux parents ».",
            Onglet::Dehors => {
                "Un SMS prévient la famille en plus de sa boîte de réception. L'école le paie sur son crédit ; s'il n'a pas pu partir à temps, il est abandonné."
            }
        },
        peut_regler: ouverte,
        proposes: (ouverte && allumees == 0).then_some(Geste {
            phrase: "Commencer par l'essentiel : une absence, un paiement reçu, un bulletin, la réponse à une demande.",
            bouton: "Allumer ces quatre messages",
        }),
        groupes,
        destinataires: vec![
            Choix {
                valeur: DestinatairesRegle::ContactPrincipal,
                libelle: "Le contact principal",
                aide: "Une seule personne par élève.".into(),
            },
            Choix {
                valeur: DestinatairesRegle::TuteursAvecAccesPortail,
                libelle: "Les tuteurs qui ont le portail",
                aide: "Tous ceux à qui l'école a ouvert l'accès.".into(),
            },
        ],
        rythmes: vec![
            Choix {
                valeur: false,
                libelle: "Tout de suite",
                aide: "Un message à chaque fois.".into(),
            },
            Choix {
                valeur: true,
                libelle: "Un résumé par jour",
                aide: "Tout ce qui concerne l'élève, en un seul message.".into(),
            },
        ],
        heure_proposee: "16:00",
        canaux_offerts: allumes
            .iter()
            .map(|c| CanalChoix {
                canal: *c,
                libelle: libelle_canal(*c),
            })
            .collect(),
        sans_canal: allumes
            .is_empty()
            .then_some("Dans la boîte de réception seulement : ni SMS, ni WhatsApp, ni e-mail ne sont allumés."),
        sans_texte: textes
            .is_empty()
            .then_some("Aucun texte prêt : chacun écrit le sien."),
        textes,
        textes_retires,
        champs_textes: domaine::enums::PublicMessage::TuteursEleve
            .champs_remplissables()
            .iter()
            .map(|c| champ(c))
            .collect(),
        canaux,
        heures: Some(heures),
        fait: None,
    };
    e.onglets = onglets(&e, allumees, allumes.len());
    Ok(e)
}

fn annonce_vue(
    e: Evenement,
    r: Option<&crate::messages::regles::Annonce>,
    allumes: &[CanalExterne],
) -> AnnonceVue {
    let (libelle, aide) = evenement_dit(e);
    let f = r.map_or_else(|| FicheAnnonce::proposee(e), |r| r.fiche.clone());
    let (objet, texte) = e.texte_propose();
    let actif = r.is_some_and(|r| r.actif);
    AnnonceVue {
        evenement: e,
        version: r.map(|r| r.version),
        libelle,
        aide,
        actif,
        detail: actif.then(|| detail(&f, e, allumes)),
        manque: None,
        choisir_destinataires: e != Evenement::DemandeTraitee,
        choisir_rythme: e != Evenement::SeuilAbsences,
        destinataires: f.destinataires,
        resume_a: f.resume_a.map(heure_ecrite),
        canaux: f
            .canaux
            .into_iter()
            .filter(|c| allumes.contains(c))
            .collect(),
        propose: (f.objet != objet || f.texte != texte).then_some(TexteDonne { objet, texte }),
        objet: f.objet,
        texte: f.texte,
        texte_sms: f.texte_sms,
        champs: e
            .champs()
            .into_iter()
            .map(|c| {
                let mut v = champ(c);
                match (e, c) {
                    (
                        Evenement::Absence | Evenement::Retard | Evenement::DepartAnticipe,
                        "motif",
                    ) => {
                        v.libelle = "Motif";
                    }
                    (Evenement::Retard, "heure") => v.libelle = "Durée du retard",
                    _ => {}
                }
                v
            })
            .collect(),
    }
}

async fn lire_canaux(
    cx: &mut PgConnection,
    pool: &PgPool,
    ctx: &Contexte,
    regles: &[crate::messages::regles::Annonce],
) -> Result<Vec<CanalVu>, Erreur> {
    let ecole = sqlx::query_scalar!("SELECT nom FROM ecole WHERE id = $1", ctx.ecole_id.0)
        .fetch_one(&mut *cx)
        .await?;
    let mut regle: HashMap<String, (i64, String, Option<String>, bool)> = sqlx::query!(
        "SELECT canal, version, mode, nom_expediteur, actif FROM configuration_canal
          WHERE ecole_id = $1 AND deleted_at IS NULL",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| (l.canal, (l.version, l.mode, l.nom_expediteur, l.actif)))
    .collect();
    let credit = credits(pool, ctx).await?;
    Ok([
        CanalExterne::Sms,
        CanalExterne::Whatsapp,
        CanalExterne::Email,
    ]
    .into_iter()
    .map(|c| {
        let r = regle.remove(c.as_str());
        let actif = r.as_ref().is_some_and(|r| r.3);
        let compte = r
            .as_ref()
            .is_some_and(|r| r.1 == ModeCanal::CompteEcole.as_str());
        let solde = credit.iter().find(|x| x.canal == c).and_then(|x| x.solde);
        let (credit, ton) = match solde {
            _ if !actif => (None, "neutre"),
            _ if compte => (Some("Payé par le compte de l'école.".to_owned()), "bon"),
            Some(n) if n > 0 => (
                Some(format!("Crédit : {}.", pluriel(n, "envoi", "envois"))),
                if n < CREDIT_BAS { "attention" } else { "bon" },
            ),
            _ => (
                Some("Aucun crédit : rien ne part encore par là.".into()),
                "attention",
            ),
        };
        let sert = regles
            .iter()
            .filter(|r| r.actif && r.fiche.canaux.contains(&c))
            .count() as i64;
        CanalVu {
            canal: c,
            version: r.as_ref().map(|r| r.0),
            libelle: libelle_canal(c),
            aide: match c {
                CanalExterne::Sms => "Sur tous les téléphones.",
                CanalExterne::Whatsapp => "Seulement aux tuteurs qui ont donné leur accord.",
                CanalExterne::Email => "Seulement aux tuteurs qui ont une adresse.",
            },
            actif,
            credit,
            ton,
            demande_nom: c == CanalExterne::Sms,
            nom: r
                .and_then(|r| r.2)
                .unwrap_or_else(|| expediteur_propose(&ecole)),
            eteindre: (actif && sert > 0).then(|| {
                format!(
                    "{} : {} plus que par la boîte de réception.",
                    pluriel(sert, "message s'en sert", "messages s'en servent"),
                    if sert > 1 { "ils n'iront" } else { "il n'ira" }
                )
            }),
        }
    })
    .collect())
}

async fn lire_heures(cx: &mut PgConnection, ctx: &Contexte) -> Result<HeuresVues, Erreur> {
    let version = sqlx::query_scalar!(
        "SELECT version FROM reglage_messages WHERE ecole_id = $1 AND deleted_at IS NULL",
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    let s = silence_de(&mut *cx, ctx.ecole_id.0).await?;
    Ok(HeuresVues {
        version,
        phrase: format!(
            "Rien ne sonne de {} à {} : le SMS attend le matin.",
            heure_dite(s.debut),
            heure_dite(s.fin)
        ),
        debut: heure_ecrite(s.debut),
        fin: heure_ecrite(s.fin),
    })
}

fn onglets(e: &EcranMessages, allumees: i64, canaux: usize) -> Vec<OngletVu> {
    let carte = |o, libelle, detail, ton| OngletVu {
        onglet: o,
        libelle,
        detail,
        ton,
        actif: o == e.onglet,
    };
    vec![
        carte(
            Onglet::Annonces,
            "Quand prévenir",
            match allumees {
                _ if e.annee.is_none() => "Avec l'année".into(),
                0 => "Rien d'allumé".into(),
                n => pluriel(n, "message allumé", "messages allumés"),
            },
            if allumees > 0 { "bon" } else { "neutre" },
        ),
        carte(
            Onglet::Dehors,
            "SMS et heures",
            if canaux == 0 {
                "Boîte de réception seule".into()
            } else {
                let mut par = vec!["Boîte de réception".to_owned()];
                par.extend(e.canaux_offerts.iter().map(|c| c.libelle.to_owned()));
                enumerer(&par)
            },
            if e.canaux.iter().any(|c| c.actif && c.ton == "attention") {
                "attention"
            } else if canaux > 0 {
                "bon"
            } else {
                "neutre"
            },
        ),
        carte(
            Onglet::Textes,
            "Textes prêts",
            match e.textes.len() as i64 {
                0 => "Aucun texte".into(),
                n => pluriel(n, "texte", "textes"),
            },
            "neutre",
        ),
    ]
}

// --- Les gestes de l'écran -------------------------------------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    onglet: Onglet,
    fait: String,
) -> Result<EcranMessages, Erreur> {
    let vue = VueMessages {
        annee,
        onglet: Some(onglet),
    };
    let mut e = ecran_messages(pool, ctx, &vue).await?;
    e.fait = Some(fait);
    Ok(e)
}

fn fiche(s: &SaisieAnnonce) -> Result<FicheAnnonce, Erreur> {
    Ok(FicheAnnonce {
        destinataires: s.destinataires,
        resume_a: s.resume_a.as_deref().map(lire_heure).transpose()?,
        canaux: s.canaux.clone(),
        objet: s.objet.clone(),
        texte: s.texte.clone(),
        texte_sms: s.texte_sms.clone(),
    })
}

/// Enregistre un message et l'allume : l'écran n'a qu'un bouton.
pub async fn regler(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    evenement: Evenement,
    version: Option<i64>,
    s: &SaisieAnnonce,
) -> Result<EcranMessages, Erreur> {
    regler_annonce(pool, ctx, annee, evenement, version, &fiche(s)?, true).await?;
    let fait = format!("« {} » : enregistré et allumé.", evenement_dit(evenement).0);
    relu(pool, ctx, Some(annee), Onglet::Annonces, fait).await
}

pub async fn activer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    evenement: Evenement,
    version: Option<i64>,
    actif: bool,
) -> Result<EcranMessages, Erreur> {
    activer_annonce(pool, ctx, annee, evenement, version, actif).await?;
    let nom = evenement_dit(evenement).0;
    let fait = if actif {
        format!("« {nom} » est allumé : il annonce ce qui arrive à partir de maintenant.")
    } else {
        format!("« {nom} » est éteint. Le texte est gardé.")
    };
    relu(pool, ctx, Some(annee), Onglet::Annonces, fait).await
}

/// Allume l'essentiel en un geste.
pub async fn commencer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<EcranMessages, Erreur> {
    let fait = match allumer_annonces(pool, ctx, annee, &ESSENTIEL).await? {
        0 => "Ces messages étaient déjà allumés : rien n'a changé.".into(),
        n => format!(
            "{}. À partir de maintenant, les familles sont prévenues.",
            pluriel(n as i64, "message allumé", "messages allumés")
        ),
    };
    relu(pool, ctx, Some(annee), Onglet::Annonces, fait).await
}

fn valeurs_d_exemple(ecole: String, le: Date) -> BTreeMap<&'static str, String> {
    BTreeMap::from([
        ("prenom_eleve", "Aïssatou".to_owned()),
        ("nom_eleve", "BARRY".into()),
        ("classe", "CM2 A".into()),
        ("ecole", ecole),
        ("date", ecrire_la_date(le)),
        ("heure", "10h00".into()),
        ("montant", domaine::messages::ecrire_le_montant(150_000)),
        ("numero_recu", "2026-00042".into()),
        ("periode", "Trimestre 1".into()),
        ("moyenne", "12,50/20".into()),
        ("demi_journee", "le matin".into()),
        ("solde", domaine::messages::ecrire_le_montant(300_000)),
        ("echeance", ecrire_la_date(le + Duration::days(5))),
    ])
}

fn motif_d_exemple(e: Evenement) -> &'static str {
    match e {
        Evenement::SeuilAbsences => "6 demi-journées sans justification",
        Evenement::EcheanceProche | Evenement::Impaye => "Scolarité",
        Evenement::DemandeTraitee => "Demande acceptée.",
        Evenement::SeanceModifiee => "Mathématiques annulé",
        Evenement::Sanction => "Retenue",
        Evenement::ResultatExamenBlanc => "Examen blanc",
        _ => "Maladie",
    }
}

/// L'aperçu avec un élève inventé, sans rien écrire.
pub async fn apercu(
    pool: &PgPool,
    ctx: &Contexte,
    evenement: Evenement,
    s: &SaisieAnnonce,
    le: Date,
) -> Result<ApercuAnnonce, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(PARAMETRER)?;
    let (objet, texte, sms) = verifier_annonce(evenement, &fiche(s)?)?;
    let ecole = sqlx::query_scalar!("SELECT nom FROM ecole WHERE id = $1", ctx.ecole_id.0)
        .fetch_one(&mut *cx)
        .await?;
    let mut v = valeurs_d_exemple(ecole, le);
    v.insert("motif", motif_d_exemple(evenement).into());
    if evenement == Evenement::Retard {
        v.insert("heure", "10 min de retard".into());
    }
    let contenu = remplir(&texte, &v);
    let sms = s.canaux.contains(&CanalExterne::Sms).then(|| {
        let propre = sms.map(|t| remplir(&t, &v));
        texte_du_canal(
            propre.as_deref(),
            &contenu,
            forme_conseillee(&contenu),
            CanalExterne::Sms,
        )
    });
    Ok(ApercuAnnonce {
        objet: remplir(&objet, &v),
        cout: sms.as_deref().map(|t| {
            let n = nombre_de_sms(&ecrire_le_sms(t));
            let entier = nombre_de_sms(&ecrire_le_sms(&contenu));
            if entier > 1 && t != contenu && s.texte_sms.as_deref().unwrap_or("").trim().is_empty() {
                format!(
                    "Le texte ferait {entier} SMS : un seul part, qui renvoie au portail. Écrire un texte plus court pour tout dire."
                )
            } else {
                format!("Coût : {} par personne.", pluriel(i64::from(n), "SMS", "SMS"))
            }
        }),
        sms,
        contenu,
    })
}

/// Allume (avec le nom affiché) ou éteint un canal.
pub async fn regler_canal(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    canal: CanalExterne,
    version: Option<i64>,
    nom: Option<&str>,
    actif: bool,
) -> Result<EcranMessages, Erreur> {
    changer_canal(pool, ctx, canal, version, nom, actif).await?;
    let libelle = libelle_canal(canal);
    let fait = if actif {
        format!("{libelle} : allumé. Choisir, message par message, ceux qui partent par là.")
    } else {
        format!("{libelle} : éteint. Les messages arrivent toujours dans la boîte de réception.")
    };
    relu(pool, ctx, annee, Onglet::Dehors, fait).await
}

pub async fn regler_heures(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    version: Option<i64>,
    debut: &str,
    fin: &str,
) -> Result<EcranMessages, Erreur> {
    let s = Silence {
        debut: lire_heure(debut)?,
        fin: lire_heure(fin)?,
    };
    changer_silence(pool, ctx, version, s).await?;
    let fait = format!(
        "Rien ne sonne de {} à {}.",
        heure_dite(s.debut),
        heure_dite(s.fin)
    );
    relu(pool, ctx, annee, Onglet::Dehors, fait).await
}

/// Ce que l'écran envoie pour un texte prêt.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaisieTexte {
    pub nom: String,
    pub objet: String,
    pub contenu: String,
}

/// Ajoute un texte prêt ; `existant` : le modifie. Le nom d'un texte retiré le fait revenir.
pub async fn enregistrer_texte(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    existant: Option<(ModeleMessageId, i64)>,
    s: &SaisieTexte,
) -> Result<EcranMessages, Erreur> {
    let nom = domaine::valeurs::Texte::nouveau("nom", &s.nom)
        .map_err(|_| Erreur::validation("NOM_REQUIS", "Donner un nom à ce texte."))?;
    let tous = modeles(pool, ctx).await?;
    let deja: Vec<Nomme> = tous
        .iter()
        .filter(|m| m.fiche.evenement.is_none())
        .map(|m| Nomme {
            id: m.id.0,
            code: String::new(),
            libelle: m.fiche.nom.clone(),
            actif: m.fiche.actif,
        })
        .collect();
    let meme = chercher_nom(&deja, &nom, existant.map(|e| e.0.0), "NOM_DEJA_PRIS")?;
    let revient = meme.filter(|_| existant.is_none()).map(|m| m.id);
    let vise = existant.or_else(|| {
        tous.iter()
            .find(|m| Some(m.id.0) == revient)
            .map(|m| (m.id, m.version))
    });
    let canal = vise
        .and_then(|(id, _)| tous.iter().find(|m| m.id == id))
        .map_or(Canal::Portail, |m| m.fiche.canal);
    let f = FicheModele {
        nom: nom.as_str().to_owned(),
        evenement: None,
        canal,
        objet: Some(s.objet.clone()),
        contenu: s.contenu.clone(),
        actif: true,
    };
    let fait = match vise {
        Some((id, version)) => {
            exiger_texte_pret(&tous, id)?;
            reglages::modifier_modele(pool, ctx, id, version, &f).await?;
            if revient.is_some() {
                format!("« {} » avait été retiré : c'est remis.", f.nom)
            } else {
                format!("« {} » : modification enregistrée.", f.nom)
            }
        }
        None => {
            reglages::creer_modele(pool, ctx, &f).await?;
            format!(
                "« {} » se choisit maintenant dans « Écrire aux parents ».",
                f.nom
            )
        }
    };
    relu(pool, ctx, annee, Onglet::Textes, fait).await
}

/// Le texte d'un message automatique ne se change pas par ici.
fn exiger_texte_pret(
    tous: &[reglages::ModeleVu],
    id: ModeleMessageId,
) -> Result<&reglages::ModeleVu, Erreur> {
    tous.iter()
        .find(|m| m.id == id && m.fiche.evenement.is_none())
        .ok_or(Erreur::Introuvable {
            entite: "texte prêt",
        })
}

/// Retire un texte prêt, ou le remet.
pub async fn activer_texte(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    texte: ModeleMessageId,
    version: i64,
    actif: bool,
) -> Result<EcranMessages, Erreur> {
    let tous = modeles(pool, ctx).await?;
    let mut f = exiger_texte_pret(&tous, texte)?.fiche.clone();
    f.actif = actif;
    reglages::modifier_modele(pool, ctx, texte, version, &f).await?;
    let fait = if actif {
        format!("« {} » est de nouveau dans la liste.", f.nom)
    } else {
        format!("« {} » n'est plus dans la liste.", f.nom)
    };
    relu(pool, ctx, annee, Onglet::Textes, fait).await
}
