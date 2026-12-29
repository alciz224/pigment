//! « Incidents » (B15, D-073) : le registre des incidents de l'année (D114), qui était là
//! (auteurs, victimes, témoins), les sanctions déjà prononcées, et de quoi agir : signaler,
//! compléter, classer (traité, sans suite), écrire au tuteur sans rien dire des faits ni des
//! autres élèves (D120). Les alertes de seuil sont une lecture, jamais une sanction (D-043,
//! point 7). Le moteur rédige tout.

use std::collections::BTreeMap;

use domaine::discipline::{CONSULTER, CONSULTER_SIENNES, MAJEURE, MINEURE, PARAMETRER, SIGNALER};
use domaine::enums::{GraviteFaute, RoleImplication, Sexe, StatutIncident};
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, IncidentId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::{Date, Time};
use uuid::Uuid;

use super::impayes::ecrire_aux_tuteurs;
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::discipline::incidents::{
    DemandeIncident, Impliquer, classer_incident, impliquer, retirer_implication, signaler_incident,
};
use crate::discipline::lecture::incidents;
use crate::discipline::seuils::{AlerteDiscipline, alertes_discipline};
use crate::discipline::{adopter_types_proposes, types_de_faute};
use crate::emploi_du_temps::nom_du_jour;
use crate::messages::ecriture::{ENVOYER, SIENNES};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeIncident {
    #[default]
    ATraiter,
    Traites,
    SansSuite,
    Tous,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeIncidents {
    pub groupe: Option<GroupeIncident>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteIncident {
    pub groupe: GroupeIncident,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix {
    pub code: String,
    pub libelle: String,
}

/// Un élève signalé (D119) : une seule ligne, même s'il atteint plusieurs seuils.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlerteLigne {
    pub inscription: InscriptionId,
    pub texte: String,
    /// « Bah Aïssatou · CM2 A », pour le formulaire de sanction.
    pub libelle: String,
}

/// Les alertes au-delà des premières se déplient à la demande.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SuiteAlertes {
    pub visibles: usize,
    /// « Voir les 12 autres élèves signalés ».
    pub libelle: String,
}

const ALERTES_VISIBLES: usize = 5;

/// Une ligne par élève, dans l'ordre reçu (les alertes d'un élève s'y suivent).
pub(crate) fn alertes_par_eleve(
    alertes: Vec<AlerteDiscipline>,
) -> (Vec<AlerteLigne>, Option<SuiteAlertes>) {
    let lignes: Vec<AlerteLigne> = alertes
        .chunk_by(|a, b| a.inscription == b.inscription)
        .map(|siennes| {
            let e = &siennes[0];
            let nom = nom_affiche(&e.nom, &e.prenom, None);
            let classe = e.classe.as_deref().unwrap_or("sans classe");
            let seuils: Vec<String> = siennes
                .iter()
                .map(|a| {
                    format!(
                        "{} · seuil de {} atteint ({})",
                        pluriel(a.incidents as i64, "incident", "incidents"),
                        a.seuil.nombre,
                        a.seuil.fautes.to_lowercase()
                    )
                })
                .collect();
            AlerteLigne {
                inscription: e.inscription,
                texte: format!(
                    "{nom} ({classe}) : {}. Une alerte, pas une sanction.",
                    seuils.join(" ; ")
                ),
                libelle: format!("{nom} · {classe}"),
            }
        })
        .collect();
    let autres = lignes.len().saturating_sub(ALERTES_VISIBLES);
    let suite = (autres > 0).then(|| SuiteAlertes {
        visibles: ALERTES_VISIBLES,
        libelle: if autres == 1 {
            "Voir l'autre élève signalé".into()
        } else {
            format!("Voir les {} autres élèves signalés", nombre(autres as i64))
        },
    });
    (lignes, suite)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ImpliqueLigne {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub classe: String,
    pub role: RoleImplication,
    /// « Auteur », « Victime », « Témoin ».
    pub role_libelle: &'static str,
    pub commentaire: Option<String>,
    /// « Retenue », « Blâme (annulée) ».
    pub sanctions: Vec<String>,
    pub peut_retirer: bool,
    pub ecrire_a: Option<InscriptionId>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneIncident {
    pub incident: IncidentId,
    pub version: i64,
    /// « Bagarre ».
    pub titre: String,
    /// « Grave », « Moyenne », « Légère ».
    pub gravite: &'static str,
    pub ton_gravite: &'static str,
    /// « jeudi 24/12/2026 à 10 h 15 · cour de récréation ».
    pub quand: String,
    pub description: String,
    /// « Signalé par Mamadou Bah ».
    pub signale: String,
    pub etat: &'static str,
    pub ton: &'static str,
    pub impliques: Vec<ImpliqueLigne>,
    /// « Aucun élève nommé pour l'instant. »
    pub sans_eleve: Option<String>,
    pub peut_classer: bool,
    pub peut_completer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranIncidents {
    pub titre: String,
    pub resume: String,
    /// Les seuils atteints (D119) : une lecture, jamais une sanction.
    pub alertes: Vec<AlerteLigne>,
    pub alertes_suite: Option<SuiteAlertes>,
    pub cartes: Vec<CarteIncident>,
    pub classes: Vec<ClasseFiltre>,
    pub types: Vec<Choix>,
    pub roles: Vec<Choix>,
    /// Sans type de faute actif.
    pub sans_type: Option<String>,
    pub peut_adopter: bool,
    pub peut_signaler: bool,
    /// Aujourd'hui (aucun incident ne se signale d'avance).
    pub aujourd_hui: Date,
    pub lignes: Vec<LigneIncident>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

/// Ce que l'écran envoie pour signaler : l'année est celle de travail.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeSignalement {
    pub type_faute: String,
    pub date: Date,
    #[serde(default)]
    pub heure: Option<Time>,
    #[serde(default)]
    pub lieu: Option<String>,
    pub description: String,
    #[serde(default)]
    pub impliques: Vec<Impliquer>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveTrouve {
    pub inscription: InscriptionId,
    pub libelle: String,
}

/// Élève, classe, féminin, suffixe d'homonyme, nom de recherche.
type EleveImplique = (Uuid, Option<Uuid>, bool, Option<i16>, String);

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

pub fn libelle_role(r: RoleImplication) -> &'static str {
    match r {
        RoleImplication::Auteur => "Auteur",
        RoleImplication::Victime => "Victime",
        RoleImplication::Temoin => "Témoin",
    }
}

pub(crate) fn gravite(g: GraviteFaute) -> (&'static str, &'static str) {
    match g {
        GraviteFaute::Legere => ("Légère", "neutre"),
        GraviteFaute::Moyenne => ("Moyenne", "attention"),
        GraviteFaute::Grave => ("Grave", "alerte"),
    }
}

fn etat(s: StatutIncident) -> (&'static str, &'static str) {
    match s {
        StatutIncident::Signale => ("À traiter", "attention"),
        StatutIncident::Traite => ("Traité", "bon"),
        StatutIncident::ClasseSansSuite => ("Classé sans suite", "neutre"),
    }
}

pub(crate) fn jour_fr(d: Date) -> String {
    format!(
        "{} {}",
        nom_du_jour(i16::from(d.weekday().number_from_monday())),
        date_fr(d)
    )
}

/// Qui a un droit sur les incidents : signaler, consulter (tout ou les siens).
async fn exiger(pool: &PgPool, ctx: &Contexte) -> Result<droits::Droits, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if ![SIGNALER, CONSULTER, CONSULTER_SIENNES]
        .iter()
        .any(|p| d.exiger(p).is_ok())
    {
        return Err(Erreur::interdit(CONSULTER));
    }
    Ok(d)
}

/// L'écran des incidents.
pub async fn ecran_incidents(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeIncidents,
    le: Date,
) -> Result<EcranIncidents, Erreur> {
    let droits = exiger(pool, ctx).await?;
    let p = droits.permissions();
    let peut_signaler = p.contains(SIGNALER);
    let peut_lire = p.contains(CONSULTER) || p.contains(CONSULTER_SIENNES);
    let tout = p.contains(CONSULTER);
    let peut_classer = p.contains(MINEURE) || p.contains(MAJEURE);
    let groupe = d.groupe.unwrap_or_default();
    let filtre = groupe != GroupeIncident::ATraiter
        || d.classe.is_some()
        || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty());
    let mut ecran = EcranIncidents {
        titre: "Incidents".into(),
        resume: String::new(),
        alertes: Vec::new(),
        alertes_suite: None,
        cartes: Vec::new(),
        classes: Vec::new(),
        types: Vec::new(),
        roles: [
            RoleImplication::Auteur,
            RoleImplication::Victime,
            RoleImplication::Temoin,
        ]
        .into_iter()
        .map(|r| Choix {
            code: r.as_str().into(),
            libelle: libelle_role(r).into(),
        })
        .collect(),
        sans_type: None,
        peut_adopter: p.contains(PARAMETRER),
        peut_signaler,
        aujourd_hui: le,
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre,
        fait: None,
        bloque: None,
    };
    let mut cx = pool.acquire().await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        ecran.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(ecran);
    };
    ecran.types = types_de_faute(pool, ctx)
        .await?
        .into_iter()
        .filter(|t| t.actif)
        .map(|t| Choix {
            code: t.code,
            libelle: format!("{} · {}", t.libelle, gravite(t.gravite).0.to_lowercase()),
        })
        .collect();
    if ecran.types.is_empty() {
        ecran.sans_type = Some(if ecran.peut_adopter {
            "Aucun type de faute n'est encore choisi. Prendre la liste proposée (bagarre, insolence, tricherie…) : elle se retouche ensuite dans Réglages, Règles de conduite.".into()
        } else {
            "Aucun type de faute n'est encore choisi : la direction les fixe dans Réglages, Règles de conduite.".into()
        });
    }
    ecran.classes = sqlx::query!(
        r#"SELECT c.id, c.nom
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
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
        (ecran.alertes, ecran.alertes_suite) =
            alertes_par_eleve(alertes_discipline(pool, ctx, annee, Some(le)).await?);
    }
    if !peut_lire {
        ecran.vide = Some(
            "Vous pouvez signaler un incident ; la suite revient à la direction ou à la surveillance."
                .into(),
        );
        return Ok(ecran);
    }

    let registre = incidents(pool, ctx, annee).await?;
    // Écrire : à tout tuteur (`message.envoyer`) ou à ceux de ses classes (`…_siennes`).
    let ecrire_tous = p.contains(ENVOYER);
    let ses_classes: Vec<Uuid> = if !ecrire_tous && p.contains(SIENNES) {
        sqlx::query_scalar!(
            "SELECT DISTINCT a.classe_id FROM attribution a
               JOIN enseignant e ON e.id = a.enseignant_id
              WHERE a.ecole_id = $1 AND e.utilisateur_id = $2
                AND a.deleted_at IS NULL AND e.deleted_at IS NULL",
            ctx.ecole_id.0,
            ctx.utilisateur_id.0
        )
        .fetch_all(&mut *cx)
        .await?
    } else {
        Vec::new()
    };
    // Les élèves des impliqués : leur fiche, leur sexe, leur classe (filtre).
    let ids: Vec<Uuid> = registre
        .iter()
        .flat_map(|i| i.impliques.iter().map(|m| m.inscription.0))
        .collect();
    let mut eleves: BTreeMap<Uuid, EleveImplique> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT i.id, i.eleve_id, i.classe_id, e.sexe, i.suffixe_homonyme, e.nom_recherche
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
            WHERE i.id = ANY($1)"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let feminin = r.sexe.parse::<Sexe>()? == Sexe::Feminin;
        eleves.insert(
            r.id,
            (
                r.eleve_id,
                r.classe_id,
                feminin,
                r.suffixe_homonyme,
                r.nom_recherche,
            ),
        );
    }
    // Les sanctions liées à un incident, par (incident, élève).
    let mut sanctions: BTreeMap<(Uuid, Uuid), Vec<String>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT s.incident_id AS "incident!", s.inscription_id, t.libelle, s.statut
             FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
            WHERE s.ecole_id = $1 AND s.annee_scolaire_id = $2 AND s.incident_id IS NOT NULL
              AND s.deleted_at IS NULL
            ORDER BY s.date_decision, s.id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let t = if r.statut == "annulee" {
            format!("{} (annulée)", r.libelle)
        } else {
            r.libelle
        };
        sanctions
            .entry((r.incident, r.inscription_id))
            .or_default()
            .push(t);
    }

    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let (mut a_traiter, mut traites, mut sans_suite) = (0i64, 0i64, 0i64);
    let total = registre.len() as i64;
    let mut choisies = Vec::new();
    for i in registre {
        if let Some(k) = d.classe
            && !i
                .impliques
                .iter()
                .any(|m| eleves.get(&m.inscription.0).and_then(|e| e.1) == Some(k.0))
        {
            continue;
        }
        if let Some(cle) = &cle {
            let dans_eleves = i.impliques.iter().any(|m| {
                eleves
                    .get(&m.inscription.0)
                    .is_some_and(|e| e.4.contains(cle.as_str()))
            });
            if !dans_eleves && !cle_de_comparaison(&i.type_faute).contains(cle.as_str()) {
                continue;
            }
        }
        match i.statut {
            StatutIncident::Signale => a_traiter += 1,
            StatutIncident::Traite => traites += 1,
            StatutIncident::ClasseSansSuite => sans_suite += 1,
        }
        let garde = match groupe {
            GroupeIncident::ATraiter => i.statut == StatutIncident::Signale,
            GroupeIncident::Traites => i.statut == StatutIncident::Traite,
            GroupeIncident::SansSuite => i.statut == StatutIncident::ClasseSansSuite,
            GroupeIncident::Tous => true,
        };
        if !garde {
            continue;
        }
        let mut quand = jour_fr(i.date);
        if let Some(h) = i.heure {
            quand.push_str(&format!(" à {} h {:02}", h.hour(), h.minute()));
        }
        if let Some(l) = &i.lieu {
            quand.push_str(&format!(" · {l}"));
        }
        let ouvert = i.statut == StatutIncident::Signale;
        // Qui a signalé, ou qui lit tout, complète un incident encore ouvert.
        let peut_completer = ouvert && (tout || peut_signaler);
        let (g, ton_g) = gravite(i.gravite);
        let (e, ton) = etat(i.statut);
        let impliques: Vec<ImpliqueLigne> = i
            .impliques
            .iter()
            .map(|m| {
                let (eleve, classe, feminin, suffixe, _) = eleves
                    .get(&m.inscription.0)
                    .cloned()
                    .unwrap_or((Uuid::nil(), None, false, None, String::new()));
                let nom = nom_affiche(&m.nom, &m.prenom, suffixe);
                let s = sanctions
                    .get(&(i.id.0, m.inscription.0))
                    .cloned()
                    .unwrap_or_default();
                let e_ = if feminin { "e" } else { "" };
                let permis = ecrire_tous || classe.is_some_and(|c| ses_classes.contains(&c));
                let ecrire_a =
                    (permis && m.role != RoleImplication::Temoin).then_some(m.inscription);
                // D120 : le type et la date, jamais les faits ni les autres élèves.
                let message = ecrire_a.map(|_| {
                    let fait = if m.role == RoleImplication::Victime {
                        "a été victime d'un incident".to_string()
                    } else {
                        format!("a été mêlé{e_} à un incident")
                    };
                    format!(
                        "Bonjour. {nom} {fait} à l'école le {} ({}). Merci de passer voir la direction. La direction.",
                        jour_fr(i.date),
                        i.type_faute.to_lowercase()
                    )
                });
                ImpliqueLigne {
                    inscription: m.inscription,
                    eleve: EleveId(eleve),
                    classe: m.classe.clone().unwrap_or_else(|| "Sans classe".into()),
                    role: m.role,
                    role_libelle: libelle_role(m.role),
                    commentaire: m.commentaire.clone(),
                    peut_retirer: peut_completer && s.iter().all(|x| x.ends_with("(annulée)")),
                    sanctions: s,
                    ecrire_a,
                    message,
                    nom_affiche: nom,
                }
            })
            .collect();
        choisies.push(LigneIncident {
            incident: i.id,
            version: i.version,
            titre: i.type_faute.clone(),
            gravite: g,
            ton_gravite: ton_g,
            quand,
            description: i.description.clone(),
            signale: format!("Signalé par {}", i.signale_par),
            etat: e,
            ton,
            sans_eleve: impliques
                .is_empty()
                .then(|| "Aucun élève nommé pour l'instant.".into()),
            impliques,
            peut_classer: peut_classer && ouvert,
            peut_completer,
        });
    }
    let carte = |g, titre, n: i64, detail, ton| CarteIncident {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    ecran.cartes = vec![
        carte(
            GroupeIncident::ATraiter,
            "À traiter",
            a_traiter,
            "une suite à décider",
            if a_traiter == 0 { "bon" } else { "attention" },
        ),
        carte(
            GroupeIncident::Traites,
            "Traités",
            traites,
            "sanction ou suite donnée",
            "neutre",
        ),
        carte(
            GroupeIncident::SansSuite,
            "Classés sans suite",
            sans_suite,
            "rien de plus à faire",
            "neutre",
        ),
        carte(GroupeIncident::Tous, "Tous", total, "cette année", "neutre"),
    ];
    ecran.resume = if a_traiter == 0 {
        format!(
            "Rien à traiter · {} cette année",
            pluriel(total, "incident", "incidents")
        )
    } else {
        format!(
            "{} à traiter · {} cette année",
            pluriel(a_traiter, "incident", "incidents"),
            nombre(total)
        )
    };
    let n = choisies.len();
    ecran.pages = n.div_ceil(PAR_PAGE).max(1);
    ecran.page = d.page.unwrap_or(1).clamp(1, ecran.pages);
    let debut = (ecran.page - 1) * PAR_PAGE;
    ecran.lignes = choisies.into_iter().skip(debut).take(PAR_PAGE).collect();
    if n > 0 {
        ecran.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + ecran.lignes.len(),
            pluriel(n as i64, "incident", "incidents")
        );
    }
    if n == 0 {
        ecran.vide = Some(match groupe {
            _ if d.classe.is_some() || cle.is_some() => {
                "Aucun incident ne correspond à ces filtres.".into()
            }
            GroupeIncident::ATraiter => "Aucun incident à traiter.".into(),
            GroupeIncident::Traites => "Aucun incident traité pour l'instant.".into(),
            GroupeIncident::SansSuite => "Aucun incident classé sans suite.".into(),
            GroupeIncident::Tous => "Aucun incident signalé cette année.".into(),
        });
    }
    Ok(ecran)
}

async fn annee(pool: &PgPool, ctx: &Contexte) -> Result<AnneeScolaireId, Erreur> {
    let mut cx = pool.acquire().await?;
    Ok(annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .ok_or_else(|| Erreur::metier("ANNEE_REQUISE", "Ouvrir l'année scolaire d'abord."))?
        .0)
}

/// Les élèves inscrits de l'année (nom sans accents ou matricule), huit au plus.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveTrouve>, Erreur> {
    exiger(pool, ctx).await?;
    let cle = cle_de_comparaison(texte);
    let brut = texte.trim();
    if cle.len() < 2 && brut.is_empty() {
        return Ok(Vec::new());
    }
    let annee = annee(pool, ctx).await?;
    let mut cx = pool.acquire().await?;
    Ok(sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, c.nom AS "classe?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND (e.nom_recherche LIKE '%' || $3 || '%' OR upper(m.matricule) = upper($4))
            ORDER BY e.nom_recherche, i.id
            LIMIT 8"#,
        ctx.ecole_id.0,
        annee.0,
        cle,
        brut
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| EleveTrouve {
        inscription: InscriptionId(r.id),
        libelle: format!(
            "{} · {}",
            nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            r.classe.unwrap_or_else(|| "sans classe".into())
        ),
    })
    .collect())
}

/// Signale un incident, puis relit l'écran (groupe « à traiter »).
pub async fn signaler(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSignalement,
    le: Date,
) -> Result<EcranIncidents, Erreur> {
    let annee = annee(pool, ctx).await?;
    signaler_incident(
        pool,
        ctx,
        &DemandeIncident {
            annee,
            type_faute: d.type_faute.clone(),
            date: d.date,
            heure: d.heure,
            lieu: d.lieu.clone(),
            description: d.description.clone(),
            impliques: d.impliques.clone(),
        },
    )
    .await?;
    let mut e = ecran_incidents(pool, ctx, &DemandeIncidents::default(), le).await?;
    e.fait = Some(if d.impliques.is_empty() {
        "Incident signalé. Les élèves pourront être ajoutés ensuite.".into()
    } else {
        format!(
            "Incident signalé avec {}.",
            pluriel(d.impliques.len() as i64, "élève", "élèves")
        )
    });
    Ok(e)
}

/// Ajoute un élève à l'incident, puis relit l'écran.
pub async fn ajouter(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeIncidents,
    incident: IncidentId,
    i: &Impliquer,
    le: Date,
) -> Result<EcranIncidents, Erreur> {
    impliquer(pool, ctx, incident, i).await?;
    let mut e = ecran_incidents(pool, ctx, &vue, le).await?;
    e.fait = Some(format!(
        "Élève ajouté ({}).",
        libelle_role(i.role).to_lowercase()
    ));
    Ok(e)
}

/// Retire un élève nommé par erreur, puis relit l'écran.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeIncidents,
    incident: IncidentId,
    inscription: InscriptionId,
    le: Date,
) -> Result<EcranIncidents, Erreur> {
    retirer_implication(pool, ctx, incident, inscription).await?;
    let mut e = ecran_incidents(pool, ctx, &vue, le).await?;
    e.fait = Some("Élève retiré de l'incident.".into());
    Ok(e)
}

/// Classe l'incident (traité ou sans suite), puis relit l'écran.
pub async fn classer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeIncidents,
    incident: IncidentId,
    version: i64,
    statut: StatutIncident,
    le: Date,
) -> Result<EcranIncidents, Erreur> {
    classer_incident(pool, ctx, incident, version, statut).await?;
    let mut e = ecran_incidents(pool, ctx, &vue, le).await?;
    e.fait = Some(match statut {
        StatutIncident::ClasseSansSuite => "Incident classé sans suite.".into(),
        _ => "Incident marqué traité.".into(),
    });
    Ok(e)
}

/// Écrit aux tuteurs d'un élève impliqué, puis relit l'écran. `message.envoyer`.
pub async fn ecrire(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeIncidents,
    inscription: InscriptionId,
    contenu: &str,
    le: Date,
) -> Result<EcranIncidents, Erreur> {
    let fait = ecrire_aux_tuteurs(pool, ctx, inscription, "Incident à l'école", contenu).await?;
    let mut e = ecran_incidents(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

/// Prend les types proposés (D-042, point 10), puis relit l'écran. `discipline.parametrer`.
pub async fn adopter(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<EcranIncidents, Erreur> {
    adopter_types_proposes(pool, ctx).await?;
    let mut e = ecran_incidents(pool, ctx, &DemandeIncidents::default(), le).await?;
    e.fait = Some(format!(
        "{} : ils se retouchent dans Réglages, Règles de conduite.",
        pluriel(
            e.types.len() as i64,
            "type de faute pris",
            "types de faute pris"
        )
    ));
    Ok(e)
}

#[cfg(test)]
mod tests {
    use domaine::enums::PorteeSeuil;

    use super::*;
    use crate::discipline::seuils::SeuilVue;

    fn alerte(eleve: u128, fautes: &str) -> AlerteDiscipline {
        AlerteDiscipline {
            inscription: InscriptionId(Uuid::from_u128(eleve)),
            nom: "Bah".into(),
            prenom: format!("Numéro {eleve}"),
            classe: None,
            seuil: SeuilVue {
                id: Uuid::nil(),
                version: 1,
                retiree: false,
                fautes: fautes.into(),
                nombre: 2,
                portee: PorteeSeuil::Annee,
            },
            incidents: 3,
        }
    }

    /// E-156 : une ligne par élève, cinq visibles, les autres à la demande.
    #[test]
    fn une_ligne_par_eleve_puis_la_suite() {
        let pour = |n: u128| {
            alertes_par_eleve(
                (1..=n)
                    .flat_map(|e| [alerte(e, "Violence"), alerte(e, "Toutes les fautes")])
                    .collect(),
            )
        };
        let (lignes, suite) = pour(5);
        assert_eq!((lignes.len(), suite), (5, None));
        let (_, suite) = pour(6);
        assert_eq!(suite.expect("suite").libelle, "Voir l'autre élève signalé");
        let (lignes, suite) = pour(7);
        let suite = suite.expect("suite");
        assert_eq!((lignes.len(), suite.visibles), (7, 5));
        assert_eq!(suite.libelle, "Voir les 2 autres élèves signalés");
        assert!(
            lignes[0]
                .texte
                .contains("(violence) ; 3 incidents · seuil de 2 atteint (toutes les fautes).")
        );
    }
}
