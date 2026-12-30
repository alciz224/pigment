//! « Recevoir un élève transféré » (B50, D-110 ; D17, D25, D26, D33, D-044 à D-046) : le dossier
//! arrive par un fichier ou par le code de l'exeat ; l'école voit ce qu'il contient avant
//! d'enregistrer ; un élève déjà inscrit sur papier est reconnu, son dossier le rejoint. Rien
//! n'est placé en classe ici (D96) : la fiche dit ce qui reste à faire.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::{
    DecisionFinAnnee, Sexe, StatutAnnee, StatutInscription, StatutNote, TypeAbsence,
};
use domaine::id::{
    AdmissionRecueId, AnneeScolaireId, ClasseId, EleveId, InscriptionId, TransfertRecuId,
};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::departs::{accord, contenu, fille, reliee};
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::moyennes::{moyenne_fr, pluriel, rang_fr};
use super::{lien_texte, nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::nombre;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::finances::impayes::reinscription_bloquee;
use crate::scolarite::guichet::{
    Choix, NiveauAChoisir, TuteurSaisi, liens_proposes, niveaux_proposes,
};
use crate::scolarite::transferts::{
    self, ControleVue, DossierFinAnnee, DossierTransfert, Ecart, Entree, FORMAT_DOSSIER,
    FORMAT_FIN_ANNEE, FicheTransferee, NatureEcart, NoteTransferee, Reception, TRANSFERT,
    annee_suivante, niveau_de_la_decision, notes_connues,
};

const ELEVE: &str = "eleve.gerer";

/// Un dossier fait quelques dizaines de kilo-octets : au-delà, c'est un autre fichier.
pub const TAILLE_MAX: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeArrivee {
    /// Il manque son contact ou sa classe.
    ACompleter,
    /// Le contrôle du cloud a trouvé quelque chose, que personne n'a encore vu.
    AVerifier,
    Toutes,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeArrivees {
    pub groupe: Option<GroupeArrivee>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteArrivee {
    pub groupe: GroupeArrivee,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneArrivee {
    pub reception: Reception,
    pub nom_affiche: String,
    /// « CM2 A · 2026-0012 ».
    pub detail: String,
    /// « Arrivée le 12/01/2027 de l'école Les Palmiers ».
    pub quand: String,
    pub etat: String,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranArrivees {
    pub titre: &'static str,
    pub resume: String,
    pub cartes: Vec<CarteArrivee>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneArrivee>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    /// Une année est ouverte : on peut recevoir.
    pub peut_recevoir: bool,
    /// Pourquoi le code ne peut pas servir ici.
    pub sans_code: Option<&'static str>,
    pub taille_max: usize,
    pub trop_gros: &'static str,
    pub fait: Option<String>,
    /// La réception qu'on vient d'enregistrer : l'écran ouvre sa fiche.
    pub ouvrir: Option<Reception>,
    pub bloque: Option<&'static str>,
}

/// Une réception lue avec son élève d'aujourd'hui (il a pu changer de classe, D21).
struct Rang {
    reception: Reception,
    actuelle: InscriptionId,
    eleve: EleveId,
    annee: AnneeScolaireId,
    annee_libelle: String,
    ouverte: bool,
    statut: StatutInscription,
    entree: Date,
    rejoint: bool,
    fille: bool,
    prenom: String,
    nom_affiche: String,
    cle: String,
    classe: Option<(Uuid, String)>,
    niveau: String,
    matricule: Option<String>,
    contact: Option<String>,
    ecole: String,
    vu: bool,
    controle: Option<ControleVue>,
}

impl Rang {
    fn inscrit(&self) -> bool {
        self.statut == StatutInscription::Inscrit
    }

    /// Le contrôle dit quelque chose : un écart, ou un exeat annulé à l'origine.
    fn trouve(&self) -> bool {
        self.controle
            .as_ref()
            .is_some_and(|c| !c.ecarts.is_empty() || c.annule_a_l_origine)
    }

    fn dans(&self, g: GroupeArrivee) -> bool {
        match g {
            GroupeArrivee::ACompleter => {
                self.ouverte && self.inscrit() && (self.contact.is_none() || self.classe.is_none())
            }
            GroupeArrivee::AVerifier => self.ouverte && self.trouve() && !self.vu,
            GroupeArrivee::Toutes => true,
        }
    }

    fn detail(&self, meme_annee: bool) -> String {
        [
            Some(
                self.classe
                    .as_ref()
                    .map_or_else(|| self.niveau.clone(), |c| c.1.clone()),
            ),
            self.matricule.clone(),
            (!meme_annee).then(|| self.annee_libelle.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    fn etat(&self) -> (String, &'static str) {
        if !self.inscrit() {
            return (accord("Reparti", self.fille), "neutre");
        }
        if self.dans(GroupeArrivee::AVerifier) {
            return ("À vérifier".into(), "alerte");
        }
        if self.ouverte {
            match (self.contact.is_none(), self.classe.is_none()) {
                (true, true) => return ("Contact et classe à donner".into(), "attention"),
                (true, false) => return ("Contact à donner".into(), "attention"),
                (false, true) => return ("Classe à donner".into(), "attention"),
                (false, false) => {}
            }
        }
        match &self.controle {
            Some(c) if c.conforme && !self.trouve() => ("Dossier vérifié".into(), "bon"),
            _ => (accord("Reçu", self.fille), "bon"),
        }
    }
}

/// « de l'école Les Palmiers », « de l'École de Kankan » : sans dire deux fois « école ».
fn de_l_ecole(nom: &str) -> String {
    let cle = cle_de_comparaison(nom);
    let premier = cle.split_whitespace().next().unwrap_or_default();
    match premier {
        "ecole" | "institut" | "academie" => format!("de l'{nom}"),
        "lycee" | "college" | "groupe" | "complexe" | "centre" | "gs" => format!("du {nom}"),
        _ => format!("de l'école {nom}"),
    }
}

/// Les réceptions des années données, ou une seule.
async fn receptions(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annees: &[Uuid],
    une: Option<Reception>,
) -> Result<Vec<Rang>, Erreur> {
    let seule = une.map(|r| match r {
        Reception::Exeat(id) => id.0,
        Reception::FinAnnee(id) => id.0,
    });
    sqlx::query!(
        r#"WITH recues AS (
               SELECT true AS exeat, r.id, r.inscription_id, r.ecole_origine_nom, r.rejoint,
                      r.vu_le IS NOT NULL AS vu, r.created_at,
                      c.conforme, c.ecarts, c.annule_a_l_origine
                 FROM transfert_recu r
                 LEFT JOIN controle_transfert c ON c.transfert_recu_id = r.id
                                               AND c.deleted_at IS NULL
                WHERE r.ecole_id = $1 AND r.deleted_at IS NULL
                  AND (r.annee_scolaire_id = ANY($2) OR r.id = $3)
               UNION ALL
               SELECT false, a.id, a.inscription_id, a.ecole_origine_nom, a.rejoint, false,
                      a.created_at, NULL, NULL, NULL
                 FROM admission_recue a
                WHERE a.ecole_id = $1 AND a.deleted_at IS NULL
                  AND (a.annee_scolaire_id = ANY($2) OR a.id = $3))
           SELECT r.exeat AS "exeat!", r.id AS "id!", r.ecole_origine_nom AS "ecole!",
                  r.rejoint AS "rejoint!", r.vu AS "vu!", r.conforme AS "conforme?",
                  r.ecarts AS "ecarts?", r.annule_a_l_origine AS "annule?",
                  i.id AS "actuelle!", i.eleve_id AS "eleve!", i.annee_scolaire_id AS "annee!",
                  i.statut AS "statut!", i.classe_id AS "classe_id?",
                  i.suffixe_homonyme AS "suffixe?", o.date_entree AS "entree!",
                  y.statut AS "annee_statut!", a.libelle AS "annee_libelle!",
                  n.libelle AS "niveau!", k.nom AS "classe?", e.nom AS "nom!",
                  e.prenom AS "prenom!", e.sexe AS "sexe!", e.nom_recherche AS "cle!",
                  m.matricule AS "matricule?", p.nom AS "contact_nom?",
                  p.prenom AS "contact_prenom?", p.telephone AS "contact_telephone?",
                  p.lien AS "contact_lien?"
             FROM recues r
             JOIN inscription o ON o.id = r.inscription_id
             JOIN LATERAL (SELECT j.* FROM inscription j
                            WHERE j.eleve_id = o.eleve_id AND j.ecole_id = o.ecole_id
                              AND j.annee_scolaire_id = o.annee_scolaire_id
                              AND j.deleted_at IS NULL
                            ORDER BY (j.statut = 'inscrit') DESC, j.date_entree DESC, j.id DESC
                            LIMIT 1) i ON true
             JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
             JOIN annee a ON a.id = y.annee_id
             JOIN niveau n ON n.id = i.niveau_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe k ON k.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN LATERAL (SELECT t.nom, t.prenom, t.telephone, u.lien
                                  FROM tutelle u JOIN tuteur t ON t.id = u.tuteur_id
                                 WHERE u.inscription_id = i.id AND u.contact_principal
                                   AND u.deleted_at IS NULL AND t.deleted_at IS NULL
                                 LIMIT 1) p ON true
            WHERE $3::uuid IS NULL OR r.id = $3
            ORDER BY r.created_at DESC, r.id DESC"#,
        ctx.ecole_id.0,
        annees,
        seule
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let contact = match (r.contact_nom, r.contact_prenom, r.contact_lien) {
            (Some(nom), Some(prenom), Some(lien)) => {
                let mut c = format!(
                    "{} ({})",
                    nom_affiche(&nom, &prenom, None),
                    lien_texte(lien.parse()?)
                );
                if let Some(t) = r.contact_telephone.as_deref() {
                    c.push_str(&format!(" · {}", telephone_affiche(t)));
                }
                Some(c)
            }
            _ => None,
        };
        Ok(Rang {
            reception: if r.exeat {
                Reception::Exeat(TransfertRecuId(r.id))
            } else {
                Reception::FinAnnee(AdmissionRecueId(r.id))
            },
            actuelle: InscriptionId(r.actuelle),
            eleve: EleveId(r.eleve),
            annee: AnneeScolaireId(r.annee),
            annee_libelle: r.annee_libelle,
            ouverte: r.annee_statut.parse::<StatutAnnee>()? != StatutAnnee::Cloturee,
            statut: r.statut.parse()?,
            entree: r.entree,
            rejoint: r.rejoint,
            fille: fille(&r.sexe)?,
            nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe),
            prenom: r.prenom,
            cle: r.cle,
            classe: r.classe_id.zip(r.classe),
            niveau: r.niveau,
            matricule: r.matricule,
            contact,
            ecole: r.ecole,
            vu: r.vu,
            controle: match (r.conforme, r.ecarts) {
                (Some(conforme), Some(ecarts)) => Some(ControleVue {
                    conforme,
                    ecarts: serde_json::from_value(ecarts).map_err(Erreur::technique)?,
                    annule_a_l_origine: r.annule.unwrap_or(false),
                }),
                _ => None,
            },
        })
    })
    .collect()
}

/// Une année de l'école, la plus ancienne d'abord.
struct Annee {
    id: Uuid,
    code: String,
    libelle: String,
    debut: Date,
    fin: Date,
    ouverte: bool,
}

async fn annees(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Annee>, Erreur> {
    Ok(sqlx::query!(
        "SELECT s.id, a.code, a.libelle, s.date_debut, s.date_fin, s.statut
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut",
        ctx.ecole_id.0
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .map(|r| Annee {
        id: r.id,
        code: r.code,
        libelle: r.libelle,
        debut: r.date_debut,
        fin: r.date_fin,
        ouverte: r.statut != StatutAnnee::Cloturee.as_str(),
    })
    .collect())
}

/// L'écran : les élèves reçus des années ouvertes, ou de la dernière close entre deux années.
pub async fn ecran_arrivees(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeArrivees,
) -> Result<EcranArrivees, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let mut e = EcranArrivees {
        titre: "Recevoir un élève transféré",
        resume: "Aucune année ouverte.".into(),
        cartes: Vec::new(),
        classes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: cle.is_some() || d.classe.is_some(),
        peut_recevoir: false,
        sans_code: None,
        taille_max: TAILLE_MAX,
        trop_gros: "Ce fichier est trop gros pour être le dossier d'un élève.",
        fait: None,
        ouvrir: None,
        bloque: None,
    };
    let toutes = annees(&mut cx, ctx).await?;
    e.peut_recevoir = toutes.iter().any(|a| a.ouverte);
    let montrees: Vec<&Annee> = if e.peut_recevoir {
        toutes.iter().filter(|a| a.ouverte).collect()
    } else {
        toutes.last().into_iter().collect()
    };
    if montrees.is_empty() {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    }
    if !reliee(&mut cx).await? {
        e.sans_code = Some("L'école n'est pas reliée au cloud : demander le fichier du dossier.");
    }
    let libelle = montrees
        .iter()
        .map(|a| a.libelle.as_str())
        .collect::<Vec<_>>()
        .join(" et ");
    let ids: Vec<Uuid> = montrees.iter().map(|a| a.id).collect();
    let tous = receptions(&mut cx, ctx, &ids, None).await?;

    let compte = |g: GroupeArrivee| tous.iter().filter(|r| r.dans(g)).count();
    let (a_completer, a_verifier) = (
        compte(GroupeArrivee::ACompleter),
        compte(GroupeArrivee::AVerifier),
    );
    e.resume = if tous.is_empty() {
        format!("Aucun élève venu d'une autre école en {libelle}.")
    } else {
        format!(
            "{} d'une autre école en {libelle}.",
            pluriel(tous.len(), "élève venu", "élèves venus")
        )
    };
    let groupe = d.groupe.unwrap_or(GroupeArrivee::Toutes);
    let carte = |g, titre, n: usize, detail: String, ton| CarteArrivee {
        groupe: g,
        titre,
        nombre: nombre(n as i64),
        detail,
        ton,
        actif: g == groupe,
    };
    e.cartes = vec![
        carte(
            GroupeArrivee::Toutes,
            "Toutes les arrivées",
            tous.len(),
            libelle.clone(),
            "neutre",
        ),
        carte(
            GroupeArrivee::ACompleter,
            "À compléter",
            a_completer,
            "contact ou classe à donner".into(),
            if a_completer > 0 {
                "attention"
            } else {
                "neutre"
            },
        ),
        carte(
            GroupeArrivee::AVerifier,
            "À vérifier",
            a_verifier,
            "différents de l'ancienne école".into(),
            if a_verifier > 0 { "alerte" } else { "neutre" },
        ),
    ];

    let presentes: BTreeSet<Uuid> = tous
        .iter()
        .filter_map(|r| r.classe.as_ref().map(|c| c.0))
        .collect();
    e.classes = sqlx::query!(
        "SELECT c.id, c.nom FROM classe c
           JOIN cycle y ON y.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
          WHERE c.id = ANY($1) ORDER BY y.ordre, n.ordre, c.nom",
        &presentes.into_iter().collect::<Vec<_>>()
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: c.nom,
    })
    .collect();

    let une_annee = montrees.len() == 1;
    let choisis: Vec<&Rang> = tous
        .iter()
        .filter(|r| {
            r.dans(groupe)
                && d.classe
                    .is_none_or(|c| r.classe.as_ref().is_some_and(|k| k.0 == c.0))
                && cle.as_ref().is_none_or(|t| {
                    r.cle.contains(t.as_str())
                        || cle_de_comparaison(&r.ecole).contains(t.as_str())
                        || r.matricule
                            .as_deref()
                            .is_some_and(|m| cle_de_comparaison(m) == *t)
                })
        })
        .collect();
    let total = choisis.len();
    e.pages = total.div_ceil(PAR_PAGE).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = pluriel(total, "élève", "élèves");
    e.lignes = choisis
        .into_iter()
        .skip((e.page - 1) * PAR_PAGE)
        .take(PAR_PAGE)
        .map(|r| {
            let (etat, ton) = r.etat();
            LigneArrivee {
                reception: r.reception,
                nom_affiche: r.nom_affiche.clone(),
                detail: r.detail(une_annee),
                quand: format!(
                    "{} le {} {}",
                    accord("Arrivé", r.fille),
                    date_fr(r.entree),
                    de_l_ecole(&r.ecole)
                ),
                etat,
                ton,
            }
        })
        .collect();
    if total == 0 {
        e.vide = Some(if e.filtre {
            "Personne ne correspond à cette recherche.".into()
        } else {
            match groupe {
                GroupeArrivee::ACompleter => "Chaque élève reçu a son contact et sa classe.".into(),
                GroupeArrivee::AVerifier => "Aucun dossier à vérifier.".into(),
                GroupeArrivee::Toutes => {
                    format!("Aucun élève venu d'une autre école en {libelle}.")
                }
            }
        });
    }
    Ok(e)
}

/// Combien de dossiers à vérifier, pour « Aujourd'hui ».
pub(crate) async fn a_verifier(cx: &mut PgConnection, ctx: &Contexte) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!"
             FROM transfert_recu r
             JOIN controle_transfert c ON c.transfert_recu_id = r.id AND c.deleted_at IS NULL
             JOIN annee_scolaire y ON y.id = r.annee_scolaire_id
            WHERE r.ecole_id = $1 AND r.deleted_at IS NULL AND r.vu_le IS NULL
              AND y.statut <> 'cloturee' AND y.deleted_at IS NULL
              AND (c.annule_a_l_origine OR jsonb_array_length(c.ecarts) > 0)"#,
        ctx.ecole_id.0
    )
    .fetch_one(cx)
    .await?)
}

// --- Lire un dossier -------------------------------------------------------------------------

/// Le contenu d'un fichier remis par la famille, ou du dossier que le cloud a donné.
enum Dossier {
    Exeat(Box<DossierTransfert>),
    FinAnnee(Box<DossierFinAnnee>),
}

impl Dossier {
    fn eleve(&self) -> &FicheTransferee {
        match self {
            Dossier::Exeat(d) => &d.eleve,
            Dossier::FinAnnee(d) => &d.eleve,
        }
    }

    fn ecole(&self) -> &str {
        match self {
            Dossier::Exeat(d) => d.ecole_origine_nom.trim(),
            Dossier::FinAnnee(d) => d.ecole_origine_nom.trim(),
        }
    }
}

/// Le dossier du fichier, ou un refus que l'école comprend : le fichier vient d'ailleurs, tout
/// peut y être faux.
fn lire_dossier(ctx: &Contexte, texte: &str) -> Result<Dossier, Erreur> {
    let autre = || {
        Erreur::validation(
            "DOSSIER_ILLISIBLE",
            "Ce fichier n'est pas le dossier d'un élève : choisir le fichier « Dossier … » remis par l'ancienne école.",
        )
    };
    if texte.len() > TAILLE_MAX {
        return Err(autre());
    }
    let v: serde_json::Value =
        serde_json::from_str(texte.trim_start_matches('\u{feff}').trim()).map_err(|_| autre())?;
    let exeat = v.get("transfert").is_some() && v.get("code").is_some();
    let fin_annee = v.get("decision").is_some() && v.get("inscription_origine").is_some();
    if !exeat && !fin_annee {
        return Err(autre());
    }
    let connu = if exeat {
        u64::from(FORMAT_DOSSIER)
    } else {
        FORMAT_FIN_ANNEE.unsigned_abs().into()
    };
    if v.get("format").and_then(serde_json::Value::as_u64) > Some(connu) {
        return Err(Erreur::validation(
            "DOSSIER_FORMAT_INCONNU",
            "Ce dossier vient d'une version plus récente du logiciel : mettre à jour celui de cette école.",
        ));
    }
    let abime = || {
        Erreur::validation(
            "DOSSIER_ABIME",
            "Ce dossier est abîmé : demander à l'ancienne école de l'enregistrer de nouveau.",
        )
    };
    let d = if exeat {
        let d: DossierTransfert = serde_json::from_value(v).map_err(|_| abime())?;
        let note = |n: &NoteTransferee| {
            n.note_sur.en_centiemes() > 0
                && n.note_sur.en_centiemes() < 100_000
                && (n.statut == StatutNote::Notee) == n.valeur.is_some()
                && n.valeur
                    .is_none_or(|v| (0..=n.note_sur.en_centiemes()).contains(&v.en_centiemes()))
        };
        if d.code.trim().is_empty() || d.code.len() > 60 || !d.notes.iter().all(note) {
            return Err(abime());
        }
        Dossier::Exeat(Box::new(d))
    } else {
        Dossier::FinAnnee(Box::new(serde_json::from_value(v).map_err(|_| abime())?))
    };
    if d.ecole().is_empty() || d.ecole().chars().count() > 200 {
        return Err(abime());
    }
    let origine = match &d {
        Dossier::Exeat(d) => d.ecole_origine,
        Dossier::FinAnnee(d) => d.ecole_origine,
    };
    if origine == ctx.ecole_id.0 {
        return Err(Erreur::metier(
            "TRANSFERT_MEME_ECOLE",
            match &d {
                Dossier::Exeat(_) => {
                    "Ce dossier vient de cette école : si l'élève revient, annuler son exeat dans « Départs et exeats »."
                }
                Dossier::FinAnnee(_) => {
                    "Ce dossier vient de cette école : l'élève se réinscrit dans « Réinscriptions »."
                }
            },
        ));
    }
    if let Dossier::FinAnnee(d) = &d
        && d.decision == DecisionFinAnnee::EnAttenteExamen
    {
        return Err(Erreur::metier(
            "DECISION_EN_ATTENTE",
            "L'élève attend le résultat de son examen : demander un nouveau dossier à l'ancienne école, une fois le résultat connu.",
        ));
    }
    Ok(d)
}

// --- L'aperçu ---------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDossier {
    pub titre: String,
    pub texte: String,
}

fn ligne(titre: &str, texte: impl Into<String>) -> LigneDossier {
    LigneDossier {
        titre: titre.into(),
        texte: texte.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeArrivee {
    pub annee: AnneeScolaireId,
    pub libelle: String,
    /// « l'année de l'exeat », « sans ses notes ».
    pub detail: &'static str,
}

/// Un élève d'ici qui ressemble à celui du dossier : le même enfant, peut-être.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SemblableArrivee {
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « née le 02/03/2015 · CM2 A · 2026-0001 ».
    pub detail: String,
    /// Déjà inscrit cette année : son niveau ne se demande plus.
    pub inscrit: bool,
    /// Ce qui se passe si c'est lui.
    pub choisi: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleArrivee {
    /// Le dossier lui-même, à renvoyer tel quel.
    pub dossier: String,
    pub nom_affiche: String,
    /// « Fille, née le 02/03/2015 à Kankan ».
    pub identite: String,
    pub lignes: Vec<LigneDossier>,
    /// Ce que le dossier apporte, en phrases.
    pub contenu: Vec<String>,
    pub signaux: Vec<String>,
    /// Pourquoi il ne se reçoit pas.
    pub empeche: Option<String>,
    /// Déjà reçu : l'écran ouvre sa fiche.
    pub deja: Option<Reception>,
    pub annees: Vec<AnneeArrivee>,
    pub annee: Option<AnneeScolaireId>,
    pub semblables: Vec<SemblableArrivee>,
    /// Déjà inscrit ici sous la même fiche : le dossier le rejoint.
    pub rejoint: Option<String>,
    pub niveaux: Vec<NiveauAChoisir>,
    pub niveau: String,
    pub serie: String,
    pub date: Date,
    pub date_min: Date,
    pub date_max: Date,
    /// Les liens d'un contact ; vide si la personne ne peut pas en noter.
    pub liens: Vec<Choix>,
}

fn identite(e: &FicheTransferee) -> String {
    let f = e.sexe == Sexe::Feminin;
    let mut t = (if f { "Fille" } else { "Garçon" }).to_owned();
    let lieu = e
        .lieu_naissance
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty());
    if e.date_naissance.is_some() || lieu.is_some() {
        t.push_str(&format!(", {}", accord("né", f)));
        if let Some(d) = e.date_naissance {
            t.push_str(&format!(" le {}", date_fr(d)));
        }
        if let Some(l) = lieu {
            t.push_str(&format!(" à {l}"));
        }
    }
    t
}

/// Le niveau d'un dossier, en toutes lettres, ou son code si ce serveur ne le connaît pas.
async fn libelle_du_niveau(cx: &mut PgConnection, code: &str) -> Result<String, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT libelle FROM niveau WHERE code = $1 AND deleted_at IS NULL",
        code
    )
    .fetch_optional(cx)
    .await?
    .unwrap_or_else(|| code.to_owned()))
}

/// Les élèves de l'école qui peuvent être celui du dossier : même nom, prénom proche, même sexe,
/// et pas deux dates de naissance différentes (D94). Cinq au plus ; une personne décide.
async fn semblables(
    cx: &mut PgConnection,
    ctx: &Contexte,
    f: &FicheTransferee,
    annee: AnneeScolaireId,
    exeat: bool,
) -> Result<Vec<SemblableArrivee>, Erreur> {
    let (nom, prenom) = (cle_de_comparaison(&f.nom), cle_de_comparaison(&f.prenom));
    if nom.is_empty() || prenom.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query!(
        r#"SELECT e.id, e.nom, e.prenom, e.date_naissance, m.matricule AS "matricule?",
                  i.annee_scolaire_id = $3 AND i.statut = 'inscrit' AS "inscrit!",
                  k.nom AS "classe?", n.libelle AS "niveau!", a.libelle AS "annee!",
                  -- Son inscription a déjà le dossier d'un autre exeat : un autre enfant.
                  CASE WHEN $6 THEN EXISTS (SELECT 1 FROM transfert_recu x
                                             WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                       ELSE EXISTS (SELECT 1 FROM admission_recue x
                                     WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                  END AND i.annee_scolaire_id = $3 AS "occupe!"
             FROM eleve e
             JOIN LATERAL (SELECT j.* FROM inscription j JOIN annee_scolaire y ON y.id = j.annee_scolaire_id
                            WHERE j.eleve_id = e.id AND j.ecole_id = $1 AND j.deleted_at IS NULL
                            ORDER BY (j.annee_scolaire_id = $3) DESC, y.date_debut DESC,
                                     (j.statut = 'inscrit') DESC, j.id DESC LIMIT 1) i ON true
             JOIN niveau n ON n.id = i.niveau_id
             JOIN annee a ON a.id = i.annee_id
             LEFT JOIN classe k ON k.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = $1 AND m.eleve_id = e.id
            WHERE e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL AND e.id <> $2
              AND e.sexe = $4 AND e.nom_recherche LIKE $5 || ' %'
            ORDER BY 6 DESC, e.nom_recherche, e.id"#,
        ctx.ecole_id.0,
        f.id.0,
        annee.0,
        f.sexe.as_str(),
        nom,
        exeat
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .filter(|r| {
        let p = cle_de_comparaison(&r.prenom);
        !r.occupe
            && cle_de_comparaison(&r.nom) == nom
            && (p.contains(&prenom) || prenom.contains(&p))
            && r.date_naissance
                .zip(f.date_naissance)
                .is_none_or(|(a, b)| a == b)
    })
    .take(5)
    .map(|r| {
        let fem = f.sexe == Sexe::Feminin;
        let mut detail = vec![match r.date_naissance {
            Some(d) => format!("{} le {}", accord("né", fem), date_fr(d)),
            None => "date de naissance inconnue".into(),
        }];
        detail.push(r.classe.unwrap_or(r.niveau));
        if !r.inscrit {
            detail.push(r.annee);
        }
        detail.extend(r.matricule);
        SemblableArrivee {
            eleve: EleveId(r.id),
            nom_affiche: nom_affiche(&r.nom, &r.prenom, None),
            detail: detail.join(" · "),
            inscrit: r.inscrit,
            choisi: if r.inscrit {
                "Le dossier rejoint son inscription : sa classe et ses frais ne changent pas."
            } else {
                "Sa fiche et son matricule sont repris."
            },
        }
    })
    .collect())
}

/// Les matières du dossier que l'école n'enseigne pas à ce niveau : elles ne comptent pas
/// (D-044 point 4). Vide si le programme du niveau n'est pas encore saisi.
async fn matieres_enseignees(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    niveau: &str,
    serie: Option<&str>,
) -> Result<BTreeSet<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT p.matiere_id FROM programme p
           JOIN niveau n ON n.id = p.niveau_id AND n.code = $3
           LEFT JOIN serie s ON s.id = p.serie_id
          WHERE p.ecole_id = $1 AND p.annee_scolaire_id = $2 AND p.deleted_at IS NULL
            AND (p.serie_id IS NULL OR s.code = $4)",
        ctx.ecole_id.0,
        annee.0,
        niveau,
        serie
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .collect())
}

/// Quand l'élève et son dossier sont arrivés.
struct Arrivee {
    eleve: Option<EleveId>,
    /// Vide si son premier jour n'est pas sûr : seul ce qui est clos est alors fini.
    entree: Option<Date>,
    /// Le dossier, s'il est déjà reçu.
    recu: Option<OffsetDateTime>,
}

/// Les périodes de ces notes déjà finies pour lui : close avant son dossier, ou terminée avant
/// son premier jour (le bulletin va à ceux qui sont là le dernier jour). Ses notes d'alors se
/// lisent, sans entrer dans un bulletin d'ici.
async fn periodes_finies(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    niveau: &str,
    notes: &[NoteTransferee],
    arrivee: &Arrivee,
) -> Result<Vec<(Uuid, String)>, Erreur> {
    let periodes: BTreeSet<Uuid> = notes.iter().map(|n| n.periode).collect();
    Ok(sqlx::query!(
        "SELECT p.id, p.libelle FROM calendrier_periode cp
           JOIN calendrier c ON c.id = cp.calendrier_id
           JOIN niveau n ON n.cycle_id = c.cycle_id AND n.code = $3
           JOIN periode p ON p.id = cp.periode_id
          WHERE cp.ecole_id = $1 AND cp.annee_scolaire_id = $2
            AND (cp.cloturee OR cp.date_fin < $5)
            AND cp.deleted_at IS NULL AND cp.periode_id = ANY($4)
            AND NOT EXISTS (SELECT 1 FROM bulletin b JOIN inscription i ON i.id = b.inscription_id
                             WHERE b.calendrier_periode_id = cp.id AND i.eleve_id = $6
                               AND b.deleted_at IS NULL AND b.created_at >= $7)
          ORDER BY cp.date_debut",
        ctx.ecole_id.0,
        annee.0,
        niveau,
        &periodes.into_iter().collect::<Vec<_>>(),
        arrivee.entree as Option<Date>,
        arrivee.eleve.map(|e| e.0),
        arrivee.recu
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .map(|r| (r.id, r.libelle))
    .collect())
}

fn noms(periodes: &[(Uuid, String)]) -> String {
    periodes
        .iter()
        .map(|(_, nom)| nom.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Ce que l'école voit avant d'enregistrer : `texte` est le fichier, ou le dossier du cloud.
pub async fn preparer(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
    voulue: Option<AnneeScolaireId>,
    le: Date,
) -> Result<FeuilleArrivee, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(TRANSFERT)?;
    let peut_contact = d.permissions().contains(ELEVE);
    let dossier = lire_dossier(ctx, texte)?;
    let f = dossier.eleve();
    let fem = f.sexe == Sexe::Feminin;
    let il = if fem { "elle" } else { "il" };
    let nom = nom_affiche(&f.nom, &f.prenom, None);
    let mut e = FeuilleArrivee {
        dossier: texte.to_owned(),
        nom_affiche: nom.clone(),
        identite: identite(f),
        lignes: vec![ligne("Ancienne école", dossier.ecole())],
        contenu: Vec::new(),
        signaux: Vec::new(),
        empeche: None,
        deja: None,
        annees: Vec::new(),
        annee: None,
        semblables: Vec::new(),
        rejoint: None,
        niveaux: Vec::new(),
        niveau: String::new(),
        serie: String::new(),
        date: le,
        date_min: le,
        date_max: le,
        liens: if peut_contact {
            liens_proposes()
        } else {
            Vec::new()
        },
    };
    // Ce que dit le dossier.
    let (code_annee, prevu) = match &dossier {
        Dossier::Exeat(d) => {
            let mut n = libelle_du_niveau(&mut cx, &d.niveau).await?;
            if let Some(s) = &d.serie {
                n.push_str(&format!(" {s}"));
            }
            if d.redoublant {
                n.push_str(&format!(", {}", accord("redoublant", fem)));
            }
            e.lignes.push(ligne("Niveau", n));
            e.lignes.push(ligne(
                "Exeat",
                format!("{}, du {}", d.code.trim(), date_fr(d.date_emission)),
            ));
            if let Some(m) = d.motif.as_deref().filter(|m| !m.trim().is_empty()) {
                e.lignes.push(ligne("Motif", m));
            }
            e.contenu
                .push(format!("Le dossier apporte {}.", contenu(d)));
            (d.annee.clone(), Some((d.niveau.clone(), d.serie.clone())))
        }
        Dossier::FinAnnee(d) => {
            let ancien = libelle_du_niveau(&mut cx, &d.niveau).await?;
            let suite = match (&d.decision, &d.niveau_suivant) {
                (DecisionFinAnnee::Redouble, _) => "redouble".to_owned(),
                (_, Some(n)) => format!(
                    "{} en {}",
                    accord("admis", fem),
                    libelle_du_niveau(&mut cx, n).await?
                ),
                _ => accord("admis", fem),
            };
            e.lignes.push(ligne("Année finie", d.annee.clone()));
            e.lignes
                .push(ligne("Décision", format!("{ancien} : {suite}")));
            if let Some(m) = d.moyenne_annuelle.as_deref() {
                e.lignes
                    .push(ligne("Moyenne de l'année", m.replace('.', ",")));
            }
            e.contenu.push(if d.examens_nationaux.is_empty() {
                "Le dossier apporte sa fiche et la décision de fin d'année.".into()
            } else {
                "Le dossier apporte sa fiche, la décision de fin d'année et ses examens nationaux."
                    .to_owned()
            });
            (d.annee.clone(), niveau_de_la_decision(d))
        }
    };
    let deja = match &dossier {
        Dossier::Exeat(d) => sqlx::query_scalar!(
            "SELECT id FROM transfert_recu
              WHERE transfert_id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.transfert.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .map(|id| Reception::Exeat(TransfertRecuId(id))),
        Dossier::FinAnnee(d) => sqlx::query_scalar!(
            "SELECT id FROM admission_recue
              WHERE inscription_origine_id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.inscription_origine.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .map(|id| Reception::FinAnnee(AdmissionRecueId(id))),
    };
    if let Some(r) = deja {
        let quand = receptions(&mut cx, ctx, &[], Some(r))
            .await?
            .first()
            .map(|r| {
                format!(
                    " : {} est {} le {}",
                    r.nom_affiche,
                    accord("arrivé", r.fille),
                    date_fr(r.entree)
                )
            })
            .unwrap_or_default();
        e.empeche = Some(format!("Ce dossier est déjà reçu{quand}."));
        e.deja = Some(r);
        return Ok(e);
    }

    // L'année d'accueil.
    let ecole = annees(&mut cx, ctx).await?;
    let possibles: Vec<&Annee> = ecole
        .iter()
        .filter(|a| {
            a.ouverte
                && match &dossier {
                    Dossier::Exeat(d) => a.code >= code_annee && a.fin >= d.date_emission,
                    Dossier::FinAnnee(_) => {
                        Some(a.code.as_str()) == annee_suivante(&code_annee).as_deref()
                    }
                }
        })
        .collect();
    let Some(a) = possibles
        .iter()
        .find(|a| Some(a.id) == voulue.map(|v| v.0))
        .or_else(|| possibles.iter().find(|a| le <= a.fin))
        .or(possibles.first())
    else {
        let derniere = ecole.last().map(|a| a.code.clone()).unwrap_or_default();
        e.empeche = Some(match &dossier {
            Dossier::Exeat(_) if derniere < code_annee => {
                format!("Cet exeat est de l'année {code_annee} : ouvrir d'abord cette année-là.")
            }
            Dossier::Exeat(_) => {
                "L'année de cet exeat est finie ici : ouvrir d'abord la suivante.".into()
            }
            Dossier::FinAnnee(_) => {
                let suivante = annee_suivante(&code_annee).unwrap_or_default();
                if derniere < suivante {
                    format!(
                        "Ce dossier est pour l'année {suivante} : ouvrir d'abord cette année-là."
                    )
                } else {
                    format!(
                        "Ce dossier était pour l'année {suivante}, déjà finie ici : utiliser « Inscrire un élève »."
                    )
                }
            }
        });
        return Ok(e);
    };
    let annee = AnneeScolaireId(a.id);
    let meme_annee = matches!(dossier, Dossier::Exeat(_)) && a.code == code_annee;
    e.annee = Some(annee);
    e.annees = possibles
        .iter()
        .map(|a| AnneeArrivee {
            annee: AnneeScolaireId(a.id),
            libelle: a.libelle.clone(),
            detail: if a.code == code_annee {
                "l'année de l'exeat"
            } else {
                "sans ses notes"
            },
        })
        .collect();
    e.date_min = match &dossier {
        Dossier::Exeat(d) => a.debut.max(d.date_emission),
        Dossier::FinAnnee(_) => a.debut,
    };
    e.date_max = a.fin;
    e.date = le.clamp(e.date_min, e.date_max);
    e.niveaux = niveaux_proposes(&mut cx, ctx, annee).await?;
    if e.niveaux.is_empty() {
        e.empeche = Some("Déclarer les cycles de l'école avant de recevoir un élève.".into());
        return Ok(e);
    }

    // Déjà connu ici sous la même fiche ?
    let ici = sqlx::query!(
        r#"SELECT e.fusionnee_dans_id,
                  i.id AS "inscription?", i.statut AS "statut?", i.date_entree AS "entree?",
                  k.nom AS "classe?", n.libelle AS "niveau?", n.code AS "code?", s.code AS "serie?",
                  a.libelle AS "annee?", i.annee_scolaire_id = $3 AS "cette_annee?",
                  x.ecole AS "autre?"
             FROM eleve e
             LEFT JOIN LATERAL (SELECT j.* FROM inscription j
                                  JOIN annee_scolaire y ON y.id = j.annee_scolaire_id
                                 WHERE j.eleve_id = coalesce(e.fusionnee_dans_id, e.id)
                                   AND j.ecole_id = $2 AND j.deleted_at IS NULL
                                 ORDER BY (j.annee_scolaire_id = $3) DESC, y.date_debut DESC,
                                          (j.statut = 'inscrit') DESC, j.id DESC LIMIT 1) i ON true
             LEFT JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN serie s ON s.id = i.serie_id
             LEFT JOIN annee a ON a.id = i.annee_id
             LEFT JOIN classe k ON k.id = i.classe_id
             LEFT JOIN LATERAL (
                 SELECT r.ecole_origine_nom AS ecole FROM transfert_recu r
                  WHERE $4 AND r.inscription_id = i.id AND r.deleted_at IS NULL
                 UNION ALL
                 SELECT r.ecole_origine_nom FROM admission_recue r
                  WHERE NOT $4 AND r.inscription_id = i.id AND r.deleted_at IS NULL) x ON true
            WHERE e.id = $1 AND e.deleted_at IS NULL"#,
        f.id.0,
        ctx.ecole_id.0,
        annee.0,
        matches!(dossier, Dossier::Exeat(_))
    )
    .fetch_optional(&mut *cx)
    .await?;
    let fiche = ici
        .as_ref()
        .map_or(f.id.0, |r| r.fusionnee_dans_id.unwrap_or(f.id.0));
    let passage = ici.filter(|r| r.inscription.is_some());
    let mut place = prevu.clone();
    let mut depuis = None;
    if let Some(p) = &passage {
        let ou = p
            .classe
            .clone()
            .or_else(|| p.niveau.clone())
            .unwrap_or_default();
        if p.cette_annee == Some(true) && p.statut.as_deref() == Some("inscrit") {
            if let Some(ecole) = &p.autre {
                e.empeche = Some(format!(
                    "{nom} est déjà {} ici avec un autre dossier ({ecole}) : retirer d'abord celui-là.",
                    accord("inscrit", fem)
                ));
                return Ok(e);
            }
            e.rejoint = Some(format!(
                "{nom} est déjà {} ici ({ou}) : le dossier {} rejoint.",
                accord("inscrit", fem),
                if fem { "la" } else { "le" }
            ));
            place = p.code.clone().map(|c| (c, p.serie.clone()));
            depuis = p.entree;
        } else {
            e.signaux.push(format!(
                "{} est déjà {} par l'école ({ou}, {}) : {il} retrouve son matricule.",
                nom,
                accord("passé", fem),
                p.annee.clone().unwrap_or_default()
            ));
        }
    }
    if e.rejoint.is_none() {
        // D143 : une dette d'ici, si l'école la fait bloquer.
        if passage.is_some()
            && let Some(m) = reinscription_bloquee(&mut cx, ctx, fiche, annee.0).await?
        {
            e.empeche = Some(m);
            return Ok(e);
        }
        e.semblables =
            semblables(&mut cx, ctx, f, annee, matches!(dossier, Dossier::Exeat(_))).await?;
        // Un exeat d'une autre année ne dit pas le niveau de celle-ci.
        if meme_annee || matches!(dossier, Dossier::FinAnnee(_)) {
            if let Some((n, s)) = &prevu
                && let Some(ici) = e.niveaux.iter().find(|x| x.code == *n)
            {
                e.niveau = n.clone();
                e.serie = s
                    .clone()
                    .filter(|s| ici.series.iter().any(|x| x.code == *s))
                    .unwrap_or_default();
            } else if let Some((n, _)) = &prevu {
                e.signaux.push(format!(
                    "L'école n'a pas le niveau du dossier ({}) : choisir le sien.",
                    libelle_du_niveau(&mut cx, n).await?
                ));
            }
        } else {
            e.signaux.push(format!(
                "Cet exeat est de l'année {code_annee} : les notes se lisent dans le dossier, sans compter cette année. Choisir le niveau."
            ));
        }
    }
    if let Dossier::Exeat(d) = &dossier
        && meme_annee
        && !d.notes.is_empty()
    {
        let connues = notes_connues(&mut cx, d).await?;
        let (mut ici, mut finies) = (BTreeSet::new(), Vec::new());
        if let Some((n, s)) = &place {
            ici = matieres_enseignees(&mut cx, ctx, annee, n, s.as_deref()).await?;
            // Peut-être déjà là depuis la rentrée : son premier jour n'est pas sûr.
            let entree =
                depuis.or_else(|| (!e.semblables.iter().any(|s| s.inscrit)).then_some(e.date));
            let arrivee = Arrivee {
                eleve: None,
                entree,
                recu: None,
            };
            finies = periodes_finies(&mut cx, ctx, annee, n, &d.notes, &arrivee).await?;
        }
        let enseignee = |n: &NoteTransferee| ici.is_empty() || ici.contains(&n.matiere);
        let connue = |n: &NoteTransferee| connues.iter().any(|c| std::ptr::eq(*c, n));
        if d.notes.iter().any(|n| {
            connue(n) && enseignee(n) && !finies.iter().any(|(periode, _)| *periode == n.periode)
        }) {
            e.contenu
                .push("Ses notes comptent ici, avec les coefficients de l'école.".into());
        }
        let hors: BTreeSet<&str> = d
            .notes
            .iter()
            .filter(|n| !connue(n) || !enseignee(n))
            .map(|n| n.matiere_libelle.as_str())
            .collect();
        if !hors.is_empty() {
            e.signaux.push(format!(
                "Pas au programme de ce niveau ici : {}. Ces notes se lisent dans le dossier, sans compter.",
                hors.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
        if !finies.is_empty() {
            e.signaux.push(format!(
                "Déjà fini ici : {}. Ses notes d'alors se lisent dans le dossier, sans bulletin de l'école.",
                noms(&finies)
            ));
        }
    }
    Ok(e)
}

// --- Recevoir ---------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeRecevoir {
    /// Celui de l'aperçu, tel quel.
    pub dossier: String,
    pub annee: AnneeScolaireId,
    /// Le même enfant, déjà connu ici.
    #[serde(default)]
    pub connu: Option<EleveId>,
    #[serde(default)]
    pub niveau: Option<String>,
    #[serde(default)]
    pub serie: Option<String>,
    #[serde(default)]
    pub date: Option<Date>,
    #[serde(default)]
    pub tuteur: Option<TuteurSaisi>,
}

pub async fn recevoir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeArrivees,
    d: &DemandeRecevoir,
) -> Result<EcranArrivees, Erreur> {
    let vide = |t: &Option<String>| t.clone().filter(|t| !t.trim().is_empty());
    let entree = Entree {
        niveau: vide(&d.niveau),
        serie: vide(&d.serie),
        date: d.date,
        connu: d.connu,
        tuteur: d.tuteur.clone(),
    };
    let dossier = {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
        lire_dossier(ctx, &d.dossier)?
    };
    let (reception, rejoint) = match &dossier {
        Dossier::Exeat(x) => {
            let r = transferts::recevoir_exeat(pool, ctx, d.annee, x, &entree).await?;
            (Reception::Exeat(r.transfert_recu), r.rejoint)
        }
        Dossier::FinAnnee(x) => {
            let r = transferts::recevoir_admission(pool, ctx, d.annee, x, &entree).await?;
            (Reception::FinAnnee(r.admission), r.rejoint)
        }
    };
    let r = {
        let mut cx = pool.acquire().await?;
        une(&mut cx, ctx, reception).await?
    };
    let fait = if rejoint {
        format!("Le dossier de {} a rejoint son inscription.", r.nom_affiche)
    } else {
        format!(
            "{} est {} en {}.",
            r.nom_affiche,
            accord("inscrit", r.fille),
            r.niveau
        )
    };
    let mut e = ecran_arrivees(pool, ctx, vue).await?;
    e.fait = Some(fait);
    e.ouvrir = Some(reception);
    Ok(e)
}

// --- La fiche d'une arrivée -------------------------------------------------------------------

/// Ce qui reste à faire pour l'élève, et l'écran où le faire.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Reste {
    pub texte: &'static str,
    /// Vide : l'étape d'avant d'abord, ou une autre personne la fait.
    pub bouton: Option<&'static str>,
    /// Vide : sur la fiche même (son contact).
    pub ecran: Option<&'static str>,
}

/// Ce que le cloud a trouvé en comparant le dossier à celui de l'ancienne école.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Trouvaille {
    pub titre: &'static str,
    pub ton: &'static str,
    pub lignes: Vec<String>,
    /// Le dossier d'origine peut remplacer celui-ci.
    pub peut_reprendre: bool,
    /// Déjà vu : il se remet à vérifier.
    pub vu: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneMatiere {
    pub titre: String,
    pub texte: String,
    /// Hors du programme d'ici : elle se lit, sans compter.
    pub hors: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheArrivee {
    pub reception: Reception,
    pub eleve: EleveId,
    /// Pour ouvrir ses autres écrans.
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub detail: String,
    pub etat: String,
    pub ton: &'static str,
    pub lignes: Vec<LigneDossier>,
    pub reste: Vec<Reste>,
    /// Les liens d'un contact à ajouter ; vide s'il n'en manque pas.
    pub liens: Vec<Choix>,
    pub controle: Option<Trouvaille>,
    pub bulletins: Vec<LigneDossier>,
    pub matieres: Vec<LigneMatiere>,
    /// Ce que l'absence de notes veut dire, ou ce qui ne compte pas.
    pub aide_notes: Option<String>,
    pub absences: Option<String>,
    /// Ce qui se passe en retirant le dossier ; vide s'il ne se retire pas.
    pub retirer: Option<String>,
}

async fn une(cx: &mut PgConnection, ctx: &Contexte, r: Reception) -> Result<Rang, Erreur> {
    receptions(cx, ctx, &[], Some(r))
        .await?
        .pop()
        .ok_or(Erreur::Introuvable {
            entite: "dossier reçu",
        })
}

fn note_fr(n: &NoteTransferee, fem: bool) -> String {
    match (n.statut, n.valeur) {
        (_, Some(v)) => format!("{v}/{}", n.note_sur),
        (StatutNote::AbsentJustifie, _) => "absence justifiée".into(),
        (StatutNote::Dispense, _) => accord("dispensé", fem),
        _ => accord("absent", fem),
    }
}

/// « 1er trimestre : 14/20, 12/20 · 2e trimestre : 9/20 », matière par matière.
fn matieres(
    notes: &[NoteTransferee],
    ici: Option<&BTreeSet<Uuid>>,
    fem: bool,
) -> Vec<LigneMatiere> {
    type Periodes<'a> = Vec<(&'a str, Vec<String>)>;
    let mut par: BTreeMap<(String, Uuid), Periodes> = BTreeMap::new();
    for n in notes {
        let periodes = par
            .entry((n.matiere_libelle.clone(), n.matiere))
            .or_default();
        if periodes
            .last()
            .is_none_or(|p| p.0 != n.periode_libelle.as_str())
        {
            periodes.push((&n.periode_libelle, Vec::new()));
        }
        if let Some(p) = periodes.last_mut() {
            p.1.push(note_fr(n, fem));
        }
    }
    par.into_iter()
        .map(|((titre, id), periodes)| LigneMatiere {
            titre,
            texte: periodes
                .into_iter()
                .map(|(p, n)| format!("{p} : {}", n.join(", ")))
                .collect::<Vec<_>>()
                .join(" · "),
            hors: ici.is_some_and(|i| !i.contains(&id)),
        })
        .collect()
}

fn bulletins(d: &DossierTransfert, fem: bool) -> Vec<LigneDossier> {
    d.bulletins
        .iter()
        .map(|b| {
            let mut t = vec![match b.moyenne_generale {
                Some(m) => format!("{}/{}", moyenne_fr(m), b.base_notation),
                None => "sans moyenne".into(),
            }];
            if let Some(r) = b.rang.and_then(|r| u32::try_from(r).ok()) {
                t.push(format!(
                    "{} sur {}",
                    rang_fr(r, false, fem),
                    b.effectif_classe
                ));
            }
            t.extend(b.mention.clone());
            ligne(&b.periode_libelle, t.join(" · "))
        })
        .collect()
}

fn absences(d: &DossierTransfert) -> String {
    let Some(liste) = &d.absences else {
        return "L'ancienne école ne les transmet pas.".into();
    };
    let demis = |justifiees: Option<bool>| -> usize {
        liste
            .iter()
            .filter(|a| {
                a.type_absence == TypeAbsence::Absence
                    && justifiees.is_none_or(|j| a.justifiee == j)
            })
            .map(|a| usize::from(a.demi_journee.as_str() == "journee") + 1)
            .sum()
    };
    let compte = |t: TypeAbsence| liste.iter().filter(|a| a.type_absence == t).count();
    let mut v = Vec::new();
    let (total, justifiees) = (demis(None), demis(Some(true)));
    if total > 0 {
        v.push(format!(
            "{} d'absence{}",
            pluriel(total, "demi-journée", "demi-journées"),
            if justifiees > 0 {
                format!(", dont {}", pluriel(justifiees, "justifiée", "justifiées"))
            } else {
                String::new()
            }
        ));
    }
    for (t, un, plusieurs) in [
        (TypeAbsence::Retard, "retard", "retards"),
        (
            TypeAbsence::DepartAnticipe,
            "départ avant l'heure",
            "départs avant l'heure",
        ),
    ] {
        let n = compte(t);
        if n > 0 {
            v.push(pluriel(n, un, plusieurs));
        }
    }
    if v.is_empty() {
        "Aucune absence.".into()
    } else {
        v.join(" · ")
    }
}

/// Le contrôle du cloud en phrases : une note changée se lit sur une ligne.
fn trouvaille(r: &Rang, reliee: bool) -> Option<Trouvaille> {
    let c = r.controle.as_ref().filter(|_| r.trouve())?;
    let valeur = |v: Option<Centiemes>| v.map_or_else(|| "une absence".into(), |v| v.to_string());
    let mut lignes = Vec::new();
    if c.annule_a_l_origine {
        lignes.push("L'ancienne école a annulé cet exeat : s'entendre avec elle.".to_owned());
    }
    let mut origine: Vec<&Ecart> = c
        .ecarts
        .iter()
        .filter(|e| e.nature == NatureEcart::AjouteeALOrigine)
        .collect();
    for e in c
        .ecarts
        .iter()
        .filter(|e| e.nature == NatureEcart::AbsenteALOrigine)
    {
        if e.valeur.is_none() && e.matiere == "Fiche de l'élève" {
            lignes.push("Le code ou l'élève ne sont pas ceux de cet exeat.".into());
            continue;
        }
        let debut = format!(
            "{}, {} : {} dans ce dossier",
            e.matiere,
            date_fr(e.date),
            valeur(e.valeur)
        );
        // La même note, avec une autre valeur à l'origine.
        let paire = origine
            .iter()
            .position(|o| o.matiere == e.matiere && o.date == e.date);
        lignes.push(match paire {
            Some(p) => format!(
                "{debut}, {} à l'ancienne école.",
                valeur(origine.remove(p).valeur)
            ),
            None => format!("{debut}, rien à l'ancienne école."),
        });
    }
    for o in origine {
        lignes.push(format!(
            "{}, {} : {} à l'ancienne école, pas dans ce dossier.",
            o.matiere,
            date_fr(o.date),
            valeur(o.valeur)
        ));
    }
    Some(Trouvaille {
        titre: if !c.conforme {
            "Ce dossier n'est pas celui de l'ancienne école"
        } else if c.annule_a_l_origine {
            "Exeat annulé par l'ancienne école"
        } else {
            "L'ancienne école a noté depuis"
        },
        ton: if c.conforme && !c.annule_a_l_origine {
            "attention"
        } else {
            "alerte"
        },
        lignes,
        peut_reprendre: reliee
            && r.ouverte
            && r.inscrit()
            && !c.annule_a_l_origine
            && !c.ecarts.is_empty(),
        vu: r.vu,
    })
}

/// Un élève reçu : d'où il vient, ce que son dossier contient, ce qui reste à faire.
pub async fn voir(
    pool: &PgPool,
    ctx: &Contexte,
    reception: Reception,
) -> Result<FicheArrivee, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(TRANSFERT)?;
    let peut_contact = d.permissions().contains(ELEVE);
    let r = une(&mut cx, ctx, reception).await?;
    let (etat, ton) = r.etat();
    let mut f = FicheArrivee {
        reception,
        eleve: r.eleve,
        inscription: r.actuelle,
        nom_affiche: r.nom_affiche.clone(),
        detail: r.detail(true),
        etat,
        ton,
        lignes: vec![
            ligne(
                accord("Arrivé", r.fille).as_str(),
                format!("le {}", date_fr(r.entree)),
            ),
            ligne("Ancienne école", r.ecole.clone()),
        ],
        reste: Vec::new(),
        liens: Vec::new(),
        controle: trouvaille(&r, reliee(&mut cx).await?),
        bulletins: Vec::new(),
        matieres: Vec::new(),
        aide_notes: None,
        absences: None,
        retirer: None,
    };
    let mut bulletin_fait = false;
    match reception {
        Reception::Exeat(id) => {
            let x = sqlx::query!(
                r#"SELECT r.code, r.date_emission, r.dossier, r.created_at, a.code AS annee, n.code AS niveau,
                          s.code AS "serie?",
                          EXISTS (SELECT 1 FROM bulletin b JOIN inscription j ON j.id = b.inscription_id
                                   WHERE j.eleve_id = i.eleve_id AND b.annee_scolaire_id = r.annee_scolaire_id
                                     AND b.ecole_id = r.ecole_id AND b.deleted_at IS NULL
                                     AND b.created_at >= r.created_at) AS "bulletin!"
                     FROM transfert_recu r
                     JOIN annee_scolaire y ON y.id = r.annee_scolaire_id
                     JOIN annee a ON a.id = y.annee_id
                     JOIN inscription i ON i.id = $2
                     JOIN niveau n ON n.id = i.niveau_id
                     LEFT JOIN serie s ON s.id = i.serie_id
                    WHERE r.id = $1"#,
                id.0,
                r.actuelle.0
            )
            .fetch_one(&mut *cx)
            .await?;
            bulletin_fait = x.bulletin;
            let d: DossierTransfert =
                serde_json::from_value(x.dossier).map_err(Erreur::technique)?;
            f.lignes.push(ligne(
                "Exeat",
                format!("{}, du {}", x.code, date_fr(x.date_emission)),
            ));
            let ici =
                matieres_enseignees(&mut cx, ctx, r.annee, &x.niveau, x.serie.as_deref()).await?;
            let compte = x.annee == d.annee;
            f.matieres = matieres(
                &d.notes,
                Some(&ici).filter(|i| compte && !i.is_empty()),
                r.fille,
            );
            f.bulletins = bulletins(&d, r.fille);
            f.absences = Some(absences(&d));
            let finies = if compte {
                let arrivee = Arrivee {
                    eleve: Some(r.eleve),
                    entree: Some(r.entree),
                    recu: Some(x.created_at),
                };
                periodes_finies(&mut cx, ctx, r.annee, &x.niveau, &d.notes, &arrivee).await?
            } else {
                Vec::new()
            };
            let comptees = d.notes.iter().any(|n| {
                (ici.is_empty() || ici.contains(&n.matiere))
                    && !finies.iter().any(|(periode, _)| *periode == n.periode)
            });
            // Rejoint : l'élève était peut-être déjà là, c'est son dossier qui arrive tard.
            let quand = if r.rejoint {
                "quand ce dossier est arrivé"
            } else {
                "à son arrivée"
            };
            f.aide_notes = Some(if d.notes.is_empty() {
                "Aucune note dans ce dossier.".into()
            } else if !compte {
                "Notes d'une année passée : elles ne comptent pas cette année.".into()
            } else if comptees && finies.is_empty() {
                "Elles comptent dans ses moyennes, avec les coefficients de l'école.".into()
            } else if comptees {
                format!(
                    "Elles comptent dans ses moyennes. Sans bulletin de l'école pour {}, déjà fini {quand}.",
                    noms(&finies)
                )
            } else if finies.is_empty() {
                "Elles se lisent ici, sans compter.".into()
            } else {
                format!(
                    "Elles se lisent ici, sans bulletin de l'école : {} déjà fini {quand}.",
                    noms(&finies)
                )
            });
        }
        Reception::FinAnnee(id) => {
            let x = sqlx::query_scalar!("SELECT dossier FROM admission_recue WHERE id = $1", id.0)
                .fetch_one(&mut *cx)
                .await?;
            let d: DossierFinAnnee = serde_json::from_value(x).map_err(Erreur::technique)?;
            let ancien = libelle_du_niveau(&mut cx, &d.niveau).await?;
            f.lignes.push(ligne(
                "Année d'avant",
                format!(
                    "{}, {ancien} : {}",
                    d.annee,
                    if d.decision == DecisionFinAnnee::Redouble {
                        "redouble".into()
                    } else {
                        accord("admis", r.fille)
                    }
                ),
            ));
            if let Some(m) = d.moyenne_annuelle.as_deref() {
                f.lignes
                    .push(ligne("Moyenne de l'année", m.replace('.', ",")));
            }
            for x in &d.examens_nationaux {
                let mut t = vec![x.annee.clone()];
                if let Some(m) = x.moyenne {
                    t.push(match x.moyenne_sur {
                        Some(sur) => format!("{}/{sur}", moyenne_fr(m)),
                        None => moyenne_fr(m),
                    });
                }
                t.extend(x.mention.clone());
                f.lignes.push(ligne(&x.examen, t.join(" · ")));
            }
        }
    }
    if let Some(c) = &r.contact {
        f.lignes.push(ligne("Contact", c.clone()));
    }
    if r.ouverte && r.inscrit() {
        if r.contact.is_none() {
            if peut_contact {
                f.liens = liens_proposes();
            }
            f.reste.push(Reste {
                texte: "Personne à appeler pour cet élève.",
                bouton: peut_contact.then_some("Ajouter un contact"),
                ecran: None,
            });
        }
        if r.classe.is_none() {
            f.reste.push(Reste {
                texte: if r.contact.is_none() {
                    "Ensuite, sa classe."
                } else {
                    "Pas encore de classe."
                },
                bouton: r.contact.is_some().then_some("Choisir sa classe"),
                ecran: Some("eleves.classes"),
            });
        }
        f.retirer = Some(if r.rejoint {
            format!(
                "Pour un dossier reçu par erreur. {} reste {} ; ce que le dossier apporte ne compte plus.{}",
                r.prenom,
                accord("inscrit", r.fille),
                if bulletin_fait {
                    " Un bulletin déjà fait ne change pas : rouvrir la période pour le refaire."
                } else {
                    ""
                }
            )
        } else {
            format!(
                "Pour un dossier reçu par erreur. {} n'est plus {} ici cette année ; ses frais et son contact partent aussi.",
                r.prenom,
                accord("inscrit", r.fille)
            )
        });
    }
    Ok(f)
}

/// Retire un dossier reçu par erreur.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeArrivees,
    reception: Reception,
) -> Result<EcranArrivees, Erreur> {
    let r = {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
        une(&mut cx, ctx, reception).await?
    };
    let reste = transferts::retirer_reception(pool, ctx, reception).await?;
    let mut e = ecran_arrivees(pool, ctx, vue).await?;
    e.fait = Some(if reste {
        format!(
            "Le dossier de {} est retiré ; {} reste {}.",
            r.nom_affiche,
            if r.fille { "elle" } else { "il" },
            accord("inscrit", r.fille)
        )
    } else {
        format!(
            "Le dossier de {} est retiré, et son inscription avec.",
            r.nom_affiche
        )
    });
    Ok(e)
}

/// « C'est vu », ou à revoir : l'écran relu, et la fiche.
pub async fn noter_vu(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeArrivees,
    recu: TransfertRecuId,
    vu: bool,
) -> Result<EcranArrivees, Erreur> {
    transferts::noter_controle_vu(pool, ctx, recu, vu).await?;
    ecran_arrivees(pool, ctx, vue).await
}

/// Le code et le nom de l'exeat d'une réception, pour redemander son dossier au cloud.
pub async fn exeat_de(
    pool: &PgPool,
    ctx: &Contexte,
    recu: TransfertRecuId,
) -> Result<(String, String), Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
    let r = sqlx::query!(
        "SELECT code, dossier FROM transfert_recu
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        recu.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "dossier reçu",
    })?;
    let d: DossierTransfert = serde_json::from_value(r.dossier).map_err(Erreur::technique)?;
    Ok((r.code, d.eleve.nom))
}

/// Après [`transferts::remplacer_dossier`] : l'écran, et la nouvelle réception ouverte.
pub async fn repris(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeArrivees,
    recu: TransfertRecuId,
) -> Result<EcranArrivees, Erreur> {
    let mut e = ecran_arrivees(pool, ctx, vue).await?;
    e.fait = Some("Le dossier est celui de l'ancienne école.".into());
    e.ouvrir = Some(Reception::Exeat(recu));
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::de_l_ecole;

    #[test]
    fn l_ecole_d_origine_se_dit_en_francais() {
        assert_eq!(de_l_ecole("École de Kankan"), "de l'École de Kankan");
        assert_eq!(de_l_ecole("Les Palmiers"), "de l'école Les Palmiers");
        assert_eq!(de_l_ecole("Lycée Donka"), "du Lycée Donka");
        assert_eq!(
            de_l_ecole("Groupe scolaire Sainte-Marie"),
            "du Groupe scolaire Sainte-Marie"
        );
    }
}
