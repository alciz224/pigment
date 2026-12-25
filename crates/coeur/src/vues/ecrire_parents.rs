//! « Écrire aux parents » (B14, D-072) : choisir à qui (un élève, une classe, un niveau, un
//! cycle, toute l'école, le personnel — D128), écrire ou partir d'un modèle, voir l'aperçu
//! (D-038, point 5), envoyer ; ses derniers messages, qu'on peut annuler (D-038, point 2). Le
//! message est toujours déposé dans la boîte de réception ; SMS, WhatsApp et e-mail ne font que
//! prévenir (D130, D132). Le moteur rédige tout.

use domaine::enums::{CanalExterne, OrigineMessage, PublicMessage, StatutMessage};
use domaine::id::{ClasseId, InscriptionId, MessageId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::liste::ClasseFiltre;
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::messages::ecriture::{
    ENVOYER, MessageEcrit, NouveauMessage, SIENNES, annuler_message, apercu_message,
    ecrire_message, messages_ecrits,
};
use crate::messages::reglages::canaux_allumes;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PublicChoix {
    pub public: PublicMessage,
    pub libelle: &'static str,
    /// « Tous les tuteurs des élèves de la classe, une fois chacun. »
    pub aide: &'static str,
    /// Les champs qu'un message à ce public sait remplir.
    pub champs: Vec<ChampChoix>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChampChoix {
    /// « {prenom_eleve} », à insérer tel quel.
    pub code: String,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModeleChoix {
    pub nom: String,
    pub objet: Option<String>,
    pub contenu: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CanalChoix {
    pub canal: CanalExterne,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CibleChoix {
    pub id: Uuid,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveTrouve {
    pub inscription: InscriptionId,
    /// « BAH Aïssatou · CM2 A · 2026-0001 ».
    pub libelle: String,
}

/// Un message écrit par la personne.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MessageLigne {
    pub message: MessageId,
    pub version: i64,
    /// L'objet, ou le début du texte.
    pub titre: String,
    /// « Une classe · 25/12/2026 à 10 h 12 · 3 destinataires · 1 l'a lu ».
    pub detail: String,
    pub annule: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Apercu {
    pub objet: Option<String>,
    /// Le texte tel qu'il sera lu, champs remplis.
    pub contenu: String,
    /// « 3 tuteurs le recevront dans leur boîte de réception. »…
    pub lignes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranEcrire {
    pub titre: String,
    /// Sens unique (D129).
    pub aide: String,
    pub publics: Vec<PublicChoix>,
    pub classes: Vec<ClasseFiltre>,
    pub niveaux: Vec<CibleChoix>,
    pub cycles: Vec<CibleChoix>,
    pub modeles: Vec<ModeleChoix>,
    pub canaux: Vec<CanalChoix>,
    /// Sans canal allumé : la boîte de réception seulement.
    pub sans_canal: Option<String>,
    pub derniers: Vec<MessageLigne>,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

/// Ce que l'écran envoie : la cible, le texte, les canaux cochés.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeMessage {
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
    #[serde(default)]
    pub canaux: Vec<CanalExterne>,
    #[serde(default)]
    pub contact_principal_seulement: bool,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

pub fn libelle_public(p: PublicMessage) -> &'static str {
    match p {
        PublicMessage::TuteursEleve => "Les tuteurs d'un élève",
        PublicMessage::Classe => "Une classe",
        PublicMessage::Niveau => "Un niveau",
        PublicMessage::Cycle => "Un cycle",
        PublicMessage::Ecole => "Toute l'école",
        PublicMessage::Enseignants => "Les enseignants",
        PublicMessage::Personnel => "Tout le personnel",
    }
}

fn aide_public(p: PublicMessage) -> &'static str {
    match p {
        PublicMessage::TuteursEleve => "Chaque tuteur de l'élève choisi.",
        PublicMessage::Classe => "Les tuteurs des élèves de la classe, une fois chacun.",
        PublicMessage::Niveau => "Les tuteurs de tous les élèves du niveau.",
        PublicMessage::Cycle => "Les tuteurs de tous les élèves du cycle.",
        PublicMessage::Ecole => "Les tuteurs de tous les élèves inscrits.",
        PublicMessage::Enseignants => "Les enseignants, dans leur boîte de réception.",
        PublicMessage::Personnel => "Tous ceux qui travaillent à l'école, enseignants compris.",
    }
}

fn libelle_champ(c: &str) -> &'static str {
    match c {
        "prenom_eleve" => "Prénom de l'élève",
        "nom_eleve" => "Nom de l'élève",
        "classe" => "Classe",
        "ecole" => "École",
        "date" => "Date du jour",
        _ => "Champ",
    }
}

fn libelle_canal(c: CanalExterne) -> &'static str {
    match c {
        CanalExterne::Sms => "SMS",
        CanalExterne::Whatsapp => "WhatsApp",
        CanalExterne::Email => "E-mail",
    }
}

fn heure_fr(t: OffsetDateTime) -> String {
    format!("{} à {} h {:02}", date_fr(t.date()), t.hour(), t.minute())
}

/// L'écran « Écrire aux parents ». `message.envoyer`, ou `message.envoyer_siennes` (les
/// familles de ses classes, D131).
pub async fn ecran_ecrire(pool: &PgPool, ctx: &Contexte) -> Result<EcranEcrire, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let tout = d.exiger(ENVOYER).is_ok();
    if !tout {
        d.exiger(SIENNES).map_err(|_| Erreur::interdit(ENVOYER))?;
    }
    let publics: Vec<PublicMessage> = if tout {
        vec![
            PublicMessage::TuteursEleve,
            PublicMessage::Classe,
            PublicMessage::Niveau,
            PublicMessage::Cycle,
            PublicMessage::Ecole,
            PublicMessage::Enseignants,
            PublicMessage::Personnel,
        ]
    } else {
        vec![PublicMessage::TuteursEleve, PublicMessage::Classe]
    };
    let mut ecran = EcranEcrire {
        titre: "Écrire aux parents".into(),
        aide: "Il arrive dans la boîte de réception du portail. Les parents répondent par leurs demandes.".into(),
        publics: publics
            .into_iter()
            .map(|p| PublicChoix {
                public: p,
                libelle: libelle_public(p),
                aide: aide_public(p),
                champs: p
                    .champs_remplissables()
                    .iter()
                    .map(|c| ChampChoix {
                        code: format!("{{{c}}}"),
                        libelle: libelle_champ(c),
                    })
                    .collect(),
            })
            .collect(),
        classes: Vec::new(),
        niveaux: Vec::new(),
        cycles: Vec::new(),
        modeles: Vec::new(),
        canaux: Vec::new(),
        sans_canal: None,
        derniers: Vec::new(),
        fait: None,
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        ecran.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(ecran);
    };
    // Les classes : toutes, ou celles où l'on enseigne.
    ecran.classes = sqlx::query!(
        r#"SELECT c.id, c.nom
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND ($3 OR EXISTS (SELECT 1 FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                                  WHERE a.classe_id = c.id AND e.utilisateur_id = $4
                                    AND a.deleted_at IS NULL AND e.deleted_at IS NULL))
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0,
        tout,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: c.nom,
    })
    .collect();
    if tout {
        ecran.niveaux = sqlx::query!(
            "SELECT n.id, n.libelle FROM niveau n
               JOIN cycle cy ON cy.id = n.cycle_id
               JOIN ecole_cycle e ON e.cycle_id = n.cycle_id
              WHERE e.ecole_id = $1 AND e.deleted_at IS NULL AND n.deleted_at IS NULL
              ORDER BY cy.ordre, n.ordre",
            ctx.ecole_id.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|n| CibleChoix {
            id: n.id,
            libelle: n.libelle,
        })
        .collect();
        ecran.cycles = sqlx::query!(
            "SELECT cy.id, cy.libelle FROM cycle cy
               JOIN ecole_cycle e ON e.cycle_id = cy.id
              WHERE e.ecole_id = $1 AND e.deleted_at IS NULL AND cy.deleted_at IS NULL
              ORDER BY cy.ordre",
            ctx.ecole_id.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|c| CibleChoix {
            id: c.id,
            libelle: c.libelle,
        })
        .collect();
    }
    // Les modèles à écrire à la main (sans événement), actifs.
    ecran.modeles = sqlx::query!(
        "SELECT nom, objet, contenu FROM modele_message
          WHERE ecole_id = $1 AND evenement IS NULL AND actif AND deleted_at IS NULL
          ORDER BY lower(nom), canal",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|m| ModeleChoix {
        nom: m.nom,
        objet: m.objet,
        contenu: m.contenu,
    })
    .collect();
    let mut canaux = canaux_allumes(&mut cx, ctx).await?;
    canaux.sort_by_key(|c| c.as_str());
    ecran.canaux = canaux
        .into_iter()
        .map(|c| CanalChoix {
            canal: c,
            libelle: libelle_canal(c),
        })
        .collect();
    if ecran.canaux.is_empty() {
        ecran.sans_canal = Some(
            "Aucun SMS, WhatsApp ni e-mail n'est allumé : le message part dans la boîte de réception seulement. Les canaux se règlent dans Réglages, Messages automatiques.".into(),
        );
    }
    drop(cx);
    // Ses cinq derniers messages écrits à la main.
    ecran.derniers = messages_ecrits(pool, ctx, annee)
        .await?
        .into_iter()
        .filter(|m| {
            m.origine == OrigineMessage::Manuel
                && m.auteur.map(|a| a.0) == Some(ctx.utilisateur_id.0)
        })
        .take(5)
        .map(|m| {
            let titre = m.objet.clone().unwrap_or_else(|| {
                let debut: String = m.contenu.chars().take(60).collect();
                if m.contenu.chars().count() > 60 {
                    format!("{}…", debut.trim_end())
                } else {
                    debut
                }
            });
            let mut detail = format!(
                "{} · {} · {}",
                libelle_public(m.public),
                heure_fr(m.ecrit_le),
                pluriel(m.destinataires, "destinataire", "destinataires")
            );
            if m.lus > 0 {
                detail.push_str(&format!(
                    " · {}",
                    if m.lus > 1 {
                        format!("{} l'ont lu", nombre(m.lus))
                    } else {
                        "1 l'a lu".into()
                    }
                ));
            }
            let annule = m.statut == StatutMessage::Annule;
            if annule {
                detail.push_str(" · annulé");
            }
            MessageLigne {
                message: m.id,
                version: m.version,
                titre,
                detail,
                annule,
            }
        })
        .collect();
    Ok(ecran)
}

/// Les élèves inscrits de l'année de travail (nom sans accents ou matricule), huit au plus ;
/// avec `message.envoyer_siennes`, ceux de ses classes seulement.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveTrouve>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let tout = d.exiger(ENVOYER).is_ok();
    if !tout {
        d.exiger(SIENNES).map_err(|_| Erreur::interdit(ENVOYER))?;
    }
    let cle = cle_de_comparaison(texte);
    let brut = texte.trim();
    if cle.len() < 2 && brut.is_empty() {
        return Ok(Vec::new());
    }
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, c.nom AS "classe?",
                  m.matricule AS "matricule?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND (e.nom_recherche LIKE '%' || $3 || '%' OR upper(m.matricule) = upper($4))
              AND ($5 OR EXISTS (SELECT 1 FROM attribution a JOIN enseignant t ON t.id = a.enseignant_id
                                  WHERE a.classe_id = i.classe_id AND t.utilisateur_id = $6
                                    AND a.deleted_at IS NULL AND t.deleted_at IS NULL))
            ORDER BY e.nom_recherche, i.id
            LIMIT 8"#,
        ctx.ecole_id.0,
        annee.0,
        cle,
        brut,
        tout,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let mut l = nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme);
        l.push_str(&format!(
            " · {}",
            r.classe.unwrap_or_else(|| "sans classe".into())
        ));
        if let Some(m) = r.matricule {
            l.push_str(&format!(" · {m}"));
        }
        EleveTrouve {
            inscription: InscriptionId(r.id),
            libelle: l,
        }
    })
    .collect())
}

async fn nouveau(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeMessage,
) -> Result<NouveauMessage, Erreur> {
    let mut cx = pool.acquire().await?;
    let (annee, _, _) = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .ok_or_else(|| Erreur::metier("ANNEE_REQUISE", "Ouvrir l'année scolaire d'abord."))?;
    Ok(NouveauMessage {
        annee,
        public: d.public,
        inscription: d
            .inscription
            .filter(|_| d.public == PublicMessage::TuteursEleve),
        classe: d.classe.filter(|_| d.public == PublicMessage::Classe),
        niveau: d.niveau.filter(|_| d.public == PublicMessage::Niveau),
        cycle: d.cycle.filter(|_| d.public == PublicMessage::Cycle),
        objet: d.objet.clone().filter(|o| !o.trim().is_empty()),
        contenu: d.contenu.clone(),
        canaux_externes: d.canaux.clone(),
        forme_externe: None,
        contact_principal_seulement: d.contact_principal_seulement && d.public.vers_des_familles(),
    })
}

/// Ce que l'aperçu annonce, en phrases.
fn phrases(p: PublicMessage, m: &MessageEcrit) -> Vec<String> {
    let (un, plusieurs) = if p.vers_des_familles() {
        ("tuteur", "tuteurs")
    } else {
        ("personne", "personnes")
    };
    let n = m.destinataires as i64;
    let mut l = vec![format!(
        "{} {} dans {} boîte de réception.",
        pluriel(n, un, plusieurs),
        if n > 1 { "le recevront" } else { "le recevra" },
        if n > 1 { "leur" } else { "sa" }
    )];
    if m.sans_compte > 0 {
        l.push(format!(
            "{} pas encore de compte au portail : {} le {} une fois le compte rattaché.",
            if m.sans_compte > 1 {
                format!("{} n'ont", nombre(m.sans_compte as i64))
            } else {
                "1 n'a".into()
            },
            if m.sans_compte > 1 { "ils" } else { "il" },
            if m.sans_compte > 1 { "liront" } else { "lira" }
        ));
    }
    if m.joints_dehors > 0 {
        l.push(format!(
            "{} aussi {} par SMS, WhatsApp ou e-mail.",
            nombre(m.joints_dehors as i64),
            if m.joints_dehors > 1 {
                "seront prévenus"
            } else {
                "sera prévenu"
            }
        ));
        if m.sms > 0 {
            l.push(format!(
                "Coût : {} par envoi ({} sans accents).",
                pluriel(i64::from(m.sms), "SMS", "SMS"),
                nombre(i64::from(m.sms_sans_accents))
            ));
        }
    }
    if let Some(t) = m.differe_jusqu_a {
        l.push(format!(
            "Silence de nuit : les SMS, WhatsApp et e-mails partiront le {} ; la boîte de réception, tout de suite.",
            heure_fr(t)
        ));
    }
    l
}

/// L'aperçu, sans rien écrire.
pub async fn apercu(pool: &PgPool, ctx: &Contexte, d: &DemandeMessage) -> Result<Apercu, Erreur> {
    let m = nouveau(pool, ctx, d).await?;
    let e = apercu_message(pool, ctx, &m).await?;
    Ok(Apercu {
        objet: e.objet.clone(),
        contenu: e.contenu.clone(),
        lignes: phrases(d.public, &e),
    })
}

/// Écrit et dépose le message, puis relit l'écran.
pub async fn envoyer(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeMessage,
) -> Result<EcranEcrire, Erreur> {
    let m = nouveau(pool, ctx, d).await?;
    let e = ecrire_message(pool, ctx, &m).await?;
    let mut ecran = ecran_ecrire(pool, ctx).await?;
    let n = e.destinataires as i64;
    let mut fait = format!(
        "Message déposé pour {}.",
        if d.public.vers_des_familles() {
            pluriel(n, "tuteur", "tuteurs")
        } else {
            pluriel(n, "personne", "personnes")
        }
    );
    if e.differe_jusqu_a.is_some() && e.joints_dehors > 0 {
        fait.push_str(" Les SMS partiront après le silence de nuit.");
    }
    ecran.fait = Some(fait);
    Ok(ecran)
}

/// Annule un message (il quitte les boîtes, même lu), puis relit l'écran.
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    message: MessageId,
    version: i64,
) -> Result<EcranEcrire, Erreur> {
    annuler_message(pool, ctx, message, version).await?;
    let mut ecran = ecran_ecrire(pool, ctx).await?;
    ecran.fait = Some(
        "Message annulé : il a quitté les boîtes de réception. Un SMS déjà parti ne se rattrape pas."
            .into(),
    );
    Ok(ecran)
}
