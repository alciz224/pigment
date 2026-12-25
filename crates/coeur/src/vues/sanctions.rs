//! « Sanctions » (B16, D-074) : prononcer selon son niveau (D116), noter le tuteur informé
//! (D117), annuler avec un motif tant que la sanction n'est pas exécutée (D123), trancher les
//! recours des familles (D-042, point 7), voir les élèves qui atteignent un seuil (D119, une
//! lecture). Le moteur rédige tout ; une sanction ne s'efface jamais.

use std::collections::BTreeMap;

use domaine::discipline::{
    ANNULER, CONSULTER, CONSULTER_SIENNES, DEFINITIVE, EtatSanction, MAJEURE, MINEURE,
    MINEURE_SIENNES, Niveau, PARAMETRER,
};
use domaine::enums::{MoyenInformation, NatureSanction, Sexe};
use domaine::id::{
    ClasseId, ConseilDisciplineId, DemandePortailId, EleveId, IncidentId, InscriptionId, SanctionId,
};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::incidents::{jour_fr, libelle_role};
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::discipline::lecture::sanctions;
use crate::discipline::sanctions::{
    DemandeSanction, Information, annuler_sanction, informer_tuteur, prononcer_sanction,
};
use crate::discipline::seuils::alertes_discipline;
use crate::discipline::{adopter_types_proposes, types_de_sanction};
use crate::portail::demandes::{Decision, TRAITER, traiter_demande};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeSanction {
    #[default]
    ASuivre,
    EnCours,
    Executees,
    Annulees,
    Toutes,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeSanctions {
    pub groupe: Option<GroupeSanction>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteSanction {
    pub groupe: GroupeSanction,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TypeChoix {
    pub code: String,
    /// « Retenue · mineure ».
    pub libelle: String,
    /// Une date de début et de fin.
    pub dates: bool,
    /// Exclusion définitive : un seul jour (le premier), et un conseil tenu.
    pub definitive: bool,
    /// Blâme, exclusions : le tuteur doit être informé avant le début (D117).
    pub tuteur: bool,
    /// « La famille la verra sur le portail. » ou « Reste à l'école. » ; la durée maximale.
    pub aide: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlerteLigne {
    pub inscription: InscriptionId,
    pub texte: String,
    /// « Prononcer » prérempli avec cet élève.
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RecoursLigne {
    pub demande: DemandePortailId,
    /// « Recours du parent, le 06/11/2026 : « … » ».
    pub texte: String,
    pub peut_trancher: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneSanction {
    pub sanction: SanctionId,
    pub version: i64,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub classe: String,
    /// « Retenue ».
    pub titre: String,
    /// « Mineure », « Majeure », « Définitive ».
    pub niveau: &'static str,
    pub ton_niveau: &'static str,
    /// « le lundi 09/11/2026 », « du lundi 09/11/2026 au mardi 10/11/2026 ».
    pub quand: Option<String>,
    pub motif: String,
    /// « Décidée le 05/11/2026 par Mamadou Bah · suite à : Bagarre ».
    pub decidee: String,
    pub etat: &'static str,
    pub ton: &'static str,
    /// « Tuteur informé le 05/11/2026 (appel) » ; « Tuteur à informer avant le début ».
    pub tuteur: Option<String>,
    pub tuteur_a_informer: bool,
    pub visible: &'static str,
    pub annulation: Option<String>,
    pub recours: Option<RecoursLigne>,
    pub peut_informer: bool,
    pub peut_annuler: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranSanctions {
    pub titre: String,
    pub resume: String,
    pub alertes: Vec<AlerteLigne>,
    pub cartes: Vec<CarteSanction>,
    pub classes: Vec<ClasseFiltre>,
    /// Les types que la personne peut prononcer.
    pub types: Vec<TypeChoix>,
    pub moyens: Vec<Choix>,
    pub sans_type: Option<String>,
    pub peut_adopter: bool,
    pub peut_prononcer: bool,
    pub aujourd_hui: Date,
    pub lignes: Vec<LigneSanction>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveTrouve {
    pub inscription: InscriptionId,
    pub libelle: String,
    /// Les incidents à traiter dont l'élève est auteur (D-042, point 9).
    pub incidents: Vec<Choix>,
    /// Les conseils tenus pour lui, sans sanction encore (D124).
    pub conseils: Vec<Choix>,
}

/// Ce que l'écran envoie pour prononcer.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandePrononcer {
    pub inscription: InscriptionId,
    pub type_sanction: String,
    #[serde(default)]
    pub incident: Option<IncidentId>,
    pub motif: String,
    #[serde(default)]
    pub date_decision: Option<Date>,
    #[serde(default)]
    pub date_debut: Option<Date>,
    #[serde(default)]
    pub date_fin: Option<Date>,
    /// Le jour où le tuteur a été informé, et comment.
    #[serde(default)]
    pub informe_le: Option<Date>,
    #[serde(default)]
    pub moyen: Option<MoyenInformation>,
    #[serde(default)]
    pub conseil: Option<ConseilDisciplineId>,
}

/// Élève, classe, féminin, suffixe d'homonyme, nom de recherche.
type EleveSanctionne = (Uuid, Option<Uuid>, bool, Option<i16>, String);

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn niveau(n: Niveau) -> (&'static str, &'static str) {
    match n {
        Niveau::Mineure => ("Mineure", "neutre"),
        Niveau::Majeure => ("Majeure", "attention"),
        Niveau::Definitive => ("Définitive", "alerte"),
    }
}

fn etat(e: EtatSanction) -> (&'static str, &'static str) {
    match e {
        EtatSanction::AVenir => ("À venir", "neutre"),
        EtatSanction::EnCours => ("En cours", "attention"),
        EtatSanction::Executee => ("Exécutée", "bon"),
        EtatSanction::Annulee => ("Annulée", "neutre"),
    }
}

pub fn libelle_moyen(m: MoyenInformation) -> &'static str {
    match m {
        MoyenInformation::Convocation => "convocation",
        MoyenInformation::Appel => "appel téléphonique",
        MoyenInformation::Courrier => "courrier",
        MoyenInformation::Portail => "portail",
        MoyenInformation::Autre => "autre moyen",
    }
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map(|p| p.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Ce que la personne peut prononcer, et si elle peut lire.
struct Droits {
    mineure: bool,
    majeure: bool,
    definitive: bool,
    annuler: bool,
    trancher: bool,
    lire: bool,
    tout: bool,
    adopter: bool,
}

async fn droits_de(pool: &PgPool, ctx: &Contexte) -> Result<Droits, Erreur> {
    let mut cx = pool.acquire().await?;
    let p = droits::de(&mut cx, ctx).await?.permissions();
    let d = Droits {
        mineure: p.contains(MINEURE) || p.contains(MINEURE_SIENNES),
        majeure: p.contains(MAJEURE),
        definitive: p.contains(DEFINITIVE),
        annuler: p.contains(ANNULER),
        trancher: p.contains(TRAITER) && p.contains(ANNULER),
        lire: p.contains(CONSULTER) || p.contains(CONSULTER_SIENNES),
        tout: p.contains(CONSULTER),
        adopter: p.contains(PARAMETRER),
    };
    if !(d.mineure || d.majeure || d.definitive || d.annuler || d.lire) {
        return Err(Erreur::interdit(MINEURE));
    }
    Ok(d)
}

impl Droits {
    fn peut(&self, n: Niveau) -> bool {
        match n {
            Niveau::Mineure => self.mineure,
            Niveau::Majeure => self.majeure,
            Niveau::Definitive => self.definitive,
        }
    }
}

/// L'écran des sanctions.
pub async fn ecran_sanctions(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSanctions,
    le: Date,
) -> Result<EcranSanctions, Erreur> {
    let dr = droits_de(pool, ctx).await?;
    let groupe = d.groupe.unwrap_or_default();
    let filtre = groupe != GroupeSanction::ASuivre
        || d.classe.is_some()
        || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty());
    let mut ecran = EcranSanctions {
        titre: "Sanctions".into(),
        resume: String::new(),
        alertes: Vec::new(),
        cartes: Vec::new(),
        classes: Vec::new(),
        types: Vec::new(),
        moyens: [
            MoyenInformation::Appel,
            MoyenInformation::Convocation,
            MoyenInformation::Courrier,
            MoyenInformation::Portail,
            MoyenInformation::Autre,
        ]
        .into_iter()
        .map(|m| Choix {
            code: m.as_str().into(),
            libelle: majuscule(libelle_moyen(m)),
        })
        .collect(),
        sans_type: None,
        peut_adopter: dr.adopter,
        peut_prononcer: false,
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
    let tous_types = types_de_sanction(pool, ctx).await?;
    ecran.types = tous_types
        .iter()
        .filter(|t| t.actif && dr.peut(t.niveau))
        .map(|t| {
            let mut aide = if t.visible_portail {
                "La famille la verra sur le portail.".to_string()
            } else {
                "Reste à l'école : la famille ne la voit pas.".to_string()
            };
            if let Some(n) = t.duree_max_jours {
                aide.push_str(&format!(
                    " {} au plus.",
                    pluriel(i64::from(n), "jour de cours", "jours de cours")
                ));
            }
            if t.nature == NatureSanction::ExclusionDefinitive {
                aide.push_str(" Après un conseil de discipline ; l'élève quitte l'école.");
            }
            type_choix(t, aide)
        })
        .collect();
    ecran.peut_prononcer = !ecran.types.is_empty();
    if tous_types.iter().all(|t| !t.actif) {
        ecran.sans_type = Some(if dr.adopter {
            "Aucun type de sanction n'est encore choisi. Prendre la liste proposée (avertissement, retenue, blâme, exclusion…) : elle se retouche ensuite dans Réglages, Règles de conduite.".into()
        } else {
            "Aucun type de sanction n'est encore choisi : la direction les fixe dans Réglages, Règles de conduite.".into()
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
    if dr.tout {
        ecran.alertes = alertes_discipline(pool, ctx, annee, Some(le))
            .await?
            .into_iter()
            .map(|a| {
                let nom = nom_affiche(&a.nom, &a.prenom, None);
                AlerteLigne {
                    inscription: a.inscription,
                    texte: format!(
                        "{nom} ({}) : {} · seuil de {} atteint ({}). Une alerte, pas une sanction.",
                        a.classe.clone().unwrap_or_else(|| "sans classe".into()),
                        pluriel(a.incidents as i64, "incident", "incidents"),
                        a.seuil.nombre,
                        a.seuil.fautes.to_lowercase()
                    ),
                    libelle: format!(
                        "{nom} · {}",
                        a.classe.unwrap_or_else(|| "sans classe".into())
                    ),
                }
            })
            .collect();
    }
    if !dr.lire {
        ecran.vide = Some(
            "Vous pouvez prononcer une sanction ; la liste revient à la direction ou à la surveillance."
                .into(),
        );
        return Ok(ecran);
    }

    let registre = sanctions(pool, ctx, annee, None).await?;
    let ids: Vec<Uuid> = registre.iter().map(|s| s.inscription.0).collect();
    let mut eleves: BTreeMap<Uuid, EleveSanctionne> = BTreeMap::new();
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
    // Les incidents liés : leur faute.
    let incidents: BTreeMap<Uuid, String> = sqlx::query!(
        r#"SELECT i.id, f.libelle FROM incident i JOIN type_faute f ON f.id = i.type_faute_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, r.libelle))
    .collect();
    // Les recours encore ouverts (envoyés, pris en charge, pas tranchés ni retirés).
    let recours: BTreeMap<Uuid, (Uuid, OffsetDateTime, String)> = sqlx::query!(
        r#"SELECT d.id, d.sanction_id AS "sanction!", d.envoyee_le, d.contenu
             FROM demande_portail d
            WHERE d.ecole_id = $1 AND d.annee_scolaire_id = $2 AND d.type = 'recours_sanction'
              AND d.retiree_le IS NULL AND d.deleted_at IS NULL
              AND NOT EXISTS (SELECT 1 FROM reponse_demande r
                               WHERE r.demande_portail_id = d.id AND r.deleted_at IS NULL
                                 AND r.statut IN ('acceptee', 'refusee'))"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.sanction, (r.id, r.envoyee_le, r.contenu)))
    .collect();

    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let (mut a_suivre, mut en_cours, mut executees, mut annulees, mut total) =
        (0i64, 0i64, 0i64, 0i64, 0i64);
    let mut choisies = Vec::new();
    for s in registre {
        let (eleve, classe_id, _, suffixe, recherche) = eleves
            .get(&s.inscription.0)
            .cloned()
            .unwrap_or((Uuid::nil(), None, false, None, String::new()));
        if let Some(k) = d.classe
            && classe_id != Some(k.0)
        {
            continue;
        }
        if let Some(cle) = &cle
            && !recherche.contains(cle.as_str())
            && !cle_de_comparaison(&s.type_sanction).contains(cle.as_str())
        {
            continue;
        }
        let rec = recours.get(&s.id.0);
        let ouverte = matches!(s.etat, EtatSanction::AVenir | EtatSanction::EnCours);
        let peut_informer = s.niveau >= Niveau::Majeure
            && s.tuteur_informe_le.is_none()
            && s.etat != EtatSanction::Annulee
            && dr.peut(s.niveau);
        let suivre = rec.is_some() || s.tuteur_a_informer;
        total += 1;
        if suivre {
            a_suivre += 1;
        }
        match s.etat {
            EtatSanction::AVenir | EtatSanction::EnCours => en_cours += 1,
            EtatSanction::Executee => executees += 1,
            EtatSanction::Annulee => annulees += 1,
        }
        let garde = match groupe {
            GroupeSanction::ASuivre => suivre,
            GroupeSanction::EnCours => ouverte,
            GroupeSanction::Executees => s.etat == EtatSanction::Executee,
            GroupeSanction::Annulees => s.etat == EtatSanction::Annulee,
            GroupeSanction::Toutes => true,
        };
        if !garde {
            continue;
        }
        let quand = match (s.date_debut, s.date_fin) {
            (Some(a), _) if s.nature == NatureSanction::ExclusionDefinitive => {
                Some(format!("à partir du {}", jour_fr(a)))
            }
            (Some(a), Some(b)) if a == b => Some(format!("le {}", jour_fr(a))),
            (Some(a), Some(b)) => Some(format!("du {} au {}", jour_fr(a), jour_fr(b))),
            _ => None,
        };
        let mut decidee = format!(
            "Décidée le {} par {}",
            date_fr(s.date_decision),
            s.decidee_par
        );
        if let Some(f) = s.incident.and_then(|i| incidents.get(&i.0)) {
            decidee.push_str(&format!(" · suite à : {f}"));
        }
        let tuteur = match (s.tuteur_informe_le, s.moyen_information) {
            (Some(t), m) => Some(format!(
                "Tuteur informé le {}{}",
                date_fr(t.to_offset(time::UtcOffset::UTC).date()),
                m.map(|m| format!(" ({})", libelle_moyen(m)))
                    .unwrap_or_default()
            )),
            (None, _) if s.tuteur_a_informer => Some("Tuteur à informer avant le début.".into()),
            _ => None,
        };
        let (n, ton_n) = niveau(s.niveau);
        let (et, ton) = etat(s.etat);
        choisies.push(LigneSanction {
            sanction: s.id,
            version: s.version,
            eleve: EleveId(eleve),
            nom_affiche: nom_affiche(&s.nom, &s.prenom, suffixe),
            classe: s.classe.clone().unwrap_or_else(|| "Sans classe".into()),
            titre: s.type_sanction.clone(),
            niveau: n,
            ton_niveau: ton_n,
            quand,
            motif: s.motif.clone(),
            decidee,
            etat: et,
            ton,
            tuteur,
            tuteur_a_informer: s.tuteur_a_informer,
            visible: if tous_types
                .iter()
                .any(|t| t.libelle == s.type_sanction && t.visible_portail)
            {
                "Visible par la famille"
            } else {
                "Reste à l'école"
            },
            annulation: s
                .motif_annulation
                .as_ref()
                .map(|m| format!("Annulée : {m}")),
            recours: rec.map(|(id, le, contenu)| RecoursLigne {
                demande: DemandePortailId(*id),
                // Le parent dit toujours pourquoi il conteste (MOTIF_RECOURS_REQUIS).
                texte: format!(
                    "Recours du parent, le {} : « {} »",
                    date_fr(le.to_offset(time::UtcOffset::UTC).date()),
                    contenu.trim()
                ),
                peut_trancher: dr.trancher,
            }),
            peut_informer,
            peut_annuler: dr.annuler && ouverte,
        });
    }
    let carte = |g, titre, n: i64, detail, ton| CarteSanction {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    ecran.cartes = vec![
        carte(
            GroupeSanction::ASuivre,
            "À suivre",
            a_suivre,
            "tuteur, recours",
            if a_suivre == 0 { "bon" } else { "attention" },
        ),
        carte(
            GroupeSanction::EnCours,
            "En cours ou à venir",
            en_cours,
            "pas encore exécutées",
            "neutre",
        ),
        carte(
            GroupeSanction::Executees,
            "Exécutées",
            executees,
            "faites",
            "neutre",
        ),
        carte(
            GroupeSanction::Annulees,
            "Annulées",
            annulees,
            "erreur ou recours",
            "neutre",
        ),
        carte(
            GroupeSanction::Toutes,
            "Toutes",
            total,
            "cette année",
            "neutre",
        ),
    ];
    ecran.resume = if a_suivre == 0 {
        format!(
            "Rien à suivre · {} cette année",
            pluriel(total, "sanction", "sanctions")
        )
    } else {
        format!(
            "{} à suivre · {} cette année",
            pluriel(a_suivre, "sanction", "sanctions"),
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
            pluriel(n as i64, "sanction", "sanctions")
        );
    } else {
        ecran.vide = Some(match groupe {
            _ if d.classe.is_some() || cle.is_some() => {
                "Aucune sanction ne correspond à ces filtres.".into()
            }
            GroupeSanction::ASuivre => {
                "Rien à suivre : aucun tuteur à informer, aucun recours.".into()
            }
            GroupeSanction::EnCours => "Aucune sanction en cours ni à venir.".into(),
            GroupeSanction::Executees => "Aucune sanction exécutée pour l'instant.".into(),
            GroupeSanction::Annulees => "Aucune sanction annulée.".into(),
            GroupeSanction::Toutes => "Aucune sanction cette année.".into(),
        });
    }
    Ok(ecran)
}

fn type_choix(t: &crate::discipline::TypeSanctionVue, aide: String) -> TypeChoix {
    TypeChoix {
        code: t.code.clone(),
        libelle: format!("{} · {}", t.libelle, niveau(t.niveau).0.to_lowercase()),
        dates: t.nature.a_des_dates(),
        definitive: t.nature == NatureSanction::ExclusionDefinitive,
        tuteur: t.niveau >= Niveau::Majeure,
        aide,
    }
}

async fn annee(pool: &PgPool, ctx: &Contexte) -> Result<Uuid, Erreur> {
    let mut cx = pool.acquire().await?;
    Ok(annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .ok_or_else(|| Erreur::metier("ANNEE_REQUISE", "Ouvrir l'année scolaire d'abord."))?
        .0
        .0)
}

/// Les élèves inscrits (nom ou matricule), huit au plus, avec leurs incidents à traiter
/// (auteur) et leurs conseils sans sanction.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveTrouve>, Erreur> {
    droits_de(pool, ctx).await?;
    let cle = cle_de_comparaison(texte);
    let brut = texte.trim();
    if cle.len() < 2 && brut.is_empty() {
        return Ok(Vec::new());
    }
    trouver(pool, ctx, &cle, brut, None).await
}

/// Un élève donné (ouvert depuis un autre écran, ex. un conseil de discipline), avec ses
/// incidents à traiter et ses conseils sans sanction.
pub async fn pour_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<EleveTrouve, Erreur> {
    droits_de(pool, ctx).await?;
    trouver(pool, ctx, "", "", Some(inscription.0))
        .await?
        .into_iter()
        .next()
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })
}

async fn trouver(
    pool: &PgPool,
    ctx: &Contexte,
    cle: &str,
    brut: &str,
    une: Option<Uuid>,
) -> Result<Vec<EleveTrouve>, Erreur> {
    let annee = annee(pool, ctx).await?;
    let mut cx = pool.acquire().await?;
    let lignes = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, c.nom AS "classe?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND (CASE WHEN $5::uuid IS NULL
                        THEN e.nom_recherche LIKE '%' || $3 || '%' OR upper(m.matricule) = upper($4)
                        ELSE i.id = $5 END)
            ORDER BY e.nom_recherche, i.id
            LIMIT 8"#,
        ctx.ecole_id.0,
        annee,
        cle,
        brut,
        une
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = lignes.iter().map(|l| l.id).collect();
    let incidents = sqlx::query!(
        r#"SELECT m.inscription_id, i.id, i.date, f.libelle
             FROM implication m JOIN incident i ON i.id = m.incident_id
             JOIN type_faute f ON f.id = i.type_faute_id
            WHERE m.inscription_id = ANY($1) AND m.role = 'auteur' AND m.deleted_at IS NULL
              AND i.statut = 'signale' AND i.deleted_at IS NULL
            ORDER BY i.date DESC, i.id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?;
    let conseils = sqlx::query!(
        r#"SELECT c.inscription_id, c.id, c.date FROM conseil_discipline c
            WHERE c.inscription_id = ANY($1) AND c.deleted_at IS NULL
              AND NOT EXISTS (SELECT 1 FROM sanction s WHERE s.conseil_discipline_id = c.id
                                AND s.statut = 'prononcee' AND s.deleted_at IS NULL)
            ORDER BY c.date DESC, c.id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|r| EleveTrouve {
            inscription: InscriptionId(r.id),
            libelle: format!(
                "{} · {}",
                nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
                r.classe.unwrap_or_else(|| "sans classe".into())
            ),
            incidents: incidents
                .iter()
                .filter(|i| i.inscription_id == r.id)
                .map(|i| Choix {
                    code: i.id.to_string(),
                    libelle: format!(
                        "{} du {} ({})",
                        i.libelle,
                        date_fr(i.date),
                        libelle_role(domaine::enums::RoleImplication::Auteur).to_lowercase()
                    ),
                })
                .collect(),
            conseils: conseils
                .iter()
                .filter(|c| c.inscription_id == r.id)
                .map(|c| Choix {
                    code: c.id.to_string(),
                    libelle: format!("Conseil du {}", date_fr(c.date)),
                })
                .collect(),
        })
        .collect())
}

/// Prononce, puis relit l'écran (groupe « toutes ») avec ce qui est fait.
pub async fn prononcer(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandePrononcer,
    le: Date,
) -> Result<EcranSanctions, Erreur> {
    let information = match (d.informe_le, d.moyen) {
        (Some(j), Some(m)) => Some(Information {
            le: j.midnight().assume_utc(),
            moyen: m,
        }),
        (Some(_), None) => {
            return Err(Erreur::validation(
                "MOYEN_REQUIS",
                "Dire comment le tuteur a été informé.",
            ));
        }
        _ => None,
    };
    let p = prononcer_sanction(
        pool,
        ctx,
        &DemandeSanction {
            inscription: d.inscription,
            type_sanction: d.type_sanction.clone(),
            incident: d.incident,
            motif: d.motif.clone(),
            date_decision: d.date_decision,
            date_debut: d.date_debut,
            date_fin: d.date_fin,
            tuteur_informe: information,
            conseil: d.conseil,
        },
    )
    .await?;
    let mut e = ecran_sanctions(
        pool,
        ctx,
        &DemandeSanctions {
            groupe: Some(GroupeSanction::Toutes),
            ..Default::default()
        },
        le,
    )
    .await?;
    let ligne = e.lignes.iter().find(|l| l.sanction == p.id);
    let mut fait = match ligne {
        Some(l) => format!("{} prononcée pour {}.", l.titre, l.nom_affiche),
        None => "Sanction prononcée.".into(),
    };
    if p.absences_retirees > 0 {
        fait.push_str(&format!(
            " {} pendant l'exclusion.",
            pluriel(
                p.absences_retirees as i64,
                "absence déjà notée retirée",
                "absences déjà notées retirées"
            )
        ));
    }
    if p.tuteur_a_informer {
        fait.push_str(" Le tuteur reste à informer avant le début.");
    }
    e.fait = Some(fait);
    Ok(e)
}

/// Le jour où le tuteur a été informé, et comment.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct InformationJour {
    pub le: Date,
    pub moyen: MoyenInformation,
}

/// Note le tuteur informé, puis relit l'écran.
pub async fn informer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeSanctions,
    sanction: SanctionId,
    version: i64,
    i: &InformationJour,
    le: Date,
) -> Result<EcranSanctions, Erreur> {
    let (jour, moyen) = (i.le, i.moyen);
    informer_tuteur(
        pool,
        ctx,
        sanction,
        version,
        &Information {
            le: jour.midnight().assume_utc(),
            moyen,
        },
    )
    .await?;
    let mut e = ecran_sanctions(pool, ctx, &vue, le).await?;
    e.fait = Some(format!(
        "Tuteur informé le {} ({}).",
        date_fr(jour),
        libelle_moyen(moyen)
    ));
    Ok(e)
}

/// Annule avec un motif, puis relit l'écran.
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeSanctions,
    sanction: SanctionId,
    version: i64,
    motif: &str,
    le: Date,
) -> Result<EcranSanctions, Erreur> {
    annuler_sanction(pool, ctx, sanction, version, motif).await?;
    let mut e = ecran_sanctions(pool, ctx, &vue, le).await?;
    e.fait = Some("Sanction annulée ; elle reste lisible avec son motif.".into());
    Ok(e)
}

/// Tranche un recours : accepté, la sanction est annulée ; refusé, elle reste (réponse
/// obligatoire). Puis relit l'écran.
pub async fn trancher(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeSanctions,
    demande: DemandePortailId,
    accepter: bool,
    reponse: Option<String>,
    le: Date,
) -> Result<EcranSanctions, Erreur> {
    traiter_demande(
        pool,
        ctx,
        demande,
        &Decision {
            accepter,
            reponse,
            appliquer: accepter,
        },
    )
    .await?;
    let mut e = ecran_sanctions(pool, ctx, &vue, le).await?;
    e.fait = Some(if accepter {
        "Recours accepté : la sanction est annulée, la famille le voit sur le portail.".into()
    } else {
        "Recours refusé : la sanction reste ; la famille lit votre réponse sur le portail.".into()
    });
    Ok(e)
}

/// Prend les types proposés (D-042, point 10), puis relit l'écran.
pub async fn adopter(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<EcranSanctions, Erreur> {
    adopter_types_proposes(pool, ctx).await?;
    let mut e = ecran_sanctions(pool, ctx, &DemandeSanctions::default(), le).await?;
    e.fait =
        Some("Types proposés pris : ils se retouchent dans Réglages, Règles de conduite.".into());
    Ok(e)
}
