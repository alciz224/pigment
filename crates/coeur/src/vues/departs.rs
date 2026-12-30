//! « Départs et exeats » (B49, D-109 ; D22, D26, D156, D-044 à D-046) : qui est parti cette
//! année, qui ne vient plus depuis longtemps, et le papier à remettre à la famille. L'école
//! note un départ en disant où va l'élève ; un exeat s'imprime, son dossier s'enregistre dans un
//! fichier ou se reçoit par le cloud.

use std::collections::{BTreeSet, HashMap};

use domaine::enums::{DecisionFinAnnee, Sexe, StatutAnnee, StatutInscription};
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId, TransfertId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::liste::{ClasseFiltre, PAR_PAGE};
use super::moyennes::pluriel;
use super::{lien_texte, nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::scolarite::eleves::{annuler_arret, noter_arret};
use crate::scolarite::transferts::{
    self, DemandeExeat, DossierTransfert, TRANSFERT, absents_de_longue_duree, annuler_transfert,
    dossier_dans, emettre_transfert, exeat_apres_depart,
};

const ELEVE: &str = "eleve.gerer";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeDepart {
    /// Absents depuis longtemps : la direction décide (D156).
    ADecider,
    Exeats,
    Arrets,
    Tous,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeDeparts {
    /// Vide : ceux à décider s'il y en a, sinon tous.
    pub groupe: Option<GroupeDepart>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteDepart {
    pub groupe: GroupeDepart,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDepart {
    pub inscription: InscriptionId,
    pub transfert: Option<TransfertId>,
    pub nom_affiche: String,
    /// « CM2 A · 2026-0012 ».
    pub detail: String,
    /// « Partie le 12/01/2027 vers École de Kankan ».
    pub quand: String,
    pub etat: String,
    pub ton: &'static str,
    /// Il faut décider : la ligne ouvre « Noter un départ ».
    pub a_noter: bool,
}

/// Le départ qu'on vient de noter : l'écran ouvre sa fiche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Ouverte {
    pub inscription: InscriptionId,
    pub transfert: Option<TransfertId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranDeparts {
    pub titre: &'static str,
    pub resume: String,
    pub cartes: Vec<CarteDepart>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneDepart>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub ouvrir: Option<Ouverte>,
    pub bloque: Option<&'static str>,
}

/// Ce que la personne peut faire ici.
#[derive(Clone, Copy)]
struct Droits {
    exeat: bool,
    eleve: bool,
    argent: bool,
}

async fn exiger(cx: &mut PgConnection, ctx: &Contexte) -> Result<Droits, Erreur> {
    let d = droits::de(cx, ctx).await?;
    let p = d.permissions();
    let r = Droits {
        exeat: p.contains(TRANSFERT),
        eleve: p.contains(ELEVE),
        argent: [
            "impaye.consulter",
            "paiement.encaisser",
            "frais.gerer",
            "finance.parametrer",
        ]
        .iter()
        .any(|x| p.contains(*x)),
    };
    if !r.exeat && !r.eleve {
        d.exiger(TRANSFERT)?;
    }
    Ok(r)
}

/// « Partie », « Parti ».
pub(super) fn accord(mot: &str, fille: bool) -> String {
    format!("{mot}{}", if fille { "e" } else { "" })
}

pub(super) fn fille(sexe: &str) -> Result<bool, Erreur> {
    Ok(sexe.parse::<Sexe>()? == Sexe::Feminin)
}

fn detail(classe: Option<&str>, matricule: Option<&str>) -> String {
    [Some(classe.unwrap_or("Sans classe")), matricule]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Une ligne, son groupe, et de quoi la filtrer.
struct Rang {
    ligne: LigneDepart,
    /// Un exeat annulé, ou l'exeat d'un élève revenu : dans « Exeats » seulement.
    parti: Option<StatutInscription>,
    exeat: bool,
    annule: bool,
    classe: Option<Uuid>,
    cle: String,
    date: Date,
}

impl Rang {
    fn dans(&self, g: GroupeDepart) -> bool {
        match g {
            GroupeDepart::ADecider => self.ligne.a_noter,
            GroupeDepart::Exeats => self.exeat,
            GroupeDepart::Arrets => self.parti == Some(StatutInscription::Abandon),
            GroupeDepart::Tous => self.parti.is_some(),
        }
    }
}

/// Les élèves partis de l'année (chacun une fois : son dernier départ, sans ceux qui sont
/// revenus ni les changements de classe, D21), et les exeats annulés.
async fn partis(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    jour: Date,
) -> Result<Vec<Rang>, Erreur> {
    sqlx::query!(
        r#"WITH departs AS (
               SELECT DISTINCT ON (i.eleve_id) i.id
                 FROM inscription i
                WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.deleted_at IS NULL
                  AND i.statut <> 'inscrit'
                  AND NOT EXISTS (SELECT 1 FROM inscription j
                                   WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                                     AND j.annee_scolaire_id = i.annee_scolaire_id
                                     AND j.statut = 'inscrit' AND j.deleted_at IS NULL)
                ORDER BY i.eleve_id, i.date_sortie DESC, i.id DESC),
           lignes AS (
               SELECT d.id AS inscription, t.id AS transfert, true AS parti
                 FROM departs d
                 LEFT JOIN transfert t ON t.inscription_id = d.id AND t.statut = 'emis'
                                      AND t.deleted_at IS NULL
               UNION ALL
               SELECT t.inscription_id, t.id, false
                 FROM transfert t
                WHERE t.ecole_id = $1 AND t.annee_scolaire_id = $2 AND t.deleted_at IS NULL
                  AND NOT (t.statut = 'emis'
                           AND EXISTS (SELECT 1 FROM departs d WHERE d.id = t.inscription_id)))
           SELECT l.inscription AS "inscription!", l.transfert AS "transfert?", l.parti AS "parti!",
                  i.statut, i.date_sortie, i.motif_sortie, i.suffixe_homonyme, i.classe_id,
                  c.nom AS "classe?", e.nom, e.prenom, e.sexe, e.nom_recherche,
                  m.matricule AS "matricule?", t.statut AS "exeat?", t.date_emission AS "emis_le?",
                  t.destination AS "destination?", t.motif_annulation AS "motif_annulation?",
                  a.recu_le AS "recu_le?"
             FROM lignes l
             JOIN inscription i ON i.id = l.inscription
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN transfert t ON t.id = l.transfert
             LEFT JOIN accuse_transfert a ON a.transfert_id = t.id AND a.deleted_at IS NULL"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let f = fille(&r.sexe)?;
        let statut: StatutInscription = r.statut.parse()?;
        let annule = r.exeat.as_deref() == Some("annule");
        let date = r.date_sortie.or(r.emis_le).unwrap_or(Date::MIN);
        let vers = r
            .destination
            .as_deref()
            .map(|d| format!(" vers {d}"))
            .unwrap_or_default();
        let (quand, etat, ton) = if !r.parti {
            let emis = r.emis_le.map(date_fr).unwrap_or_default();
            if let (true, Some(_)) = (annule, r.recu_le) {
                (
                    format!("Exeat du {emis}, annulé ici"),
                    accord("Reçu", f) + " ailleurs",
                    "alerte",
                )
            } else if annule {
                (
                    format!(
                        "Exeat du {emis} : {}",
                        r.motif_annulation.as_deref().unwrap_or_default()
                    ),
                    "Exeat annulé".into(),
                    "neutre",
                )
            } else {
                (
                    format!("Exeat du {emis}{vers}"),
                    accord("Revenu", f),
                    "neutre",
                )
            }
        } else {
            let le = date_fr(date);
            // Noté d'avance, l'élève vient encore jusqu'à ce jour.
            let part = if date > jour {
                "Part".to_owned()
            } else {
                accord("Parti", f)
            };
            match (statut, r.transfert.is_some(), r.recu_le) {
                (StatutInscription::Exclu, avec, _) => (
                    format!("{} le {le}{vers}", accord("Exclu", f)),
                    if avec { "Exeat remis" } else { "Exclusion" }.into(),
                    if avec { "bon" } else { "alerte" },
                ),
                (_, true, Some(recu)) => (
                    format!("{} le {le}{vers}", part),
                    format!("{} le {}", accord("Reçu", f), date_fr(recu)),
                    "bon",
                ),
                (_, true, None) => (
                    format!("{} le {le}{vers}", part),
                    "Exeat remis".into(),
                    "bon",
                ),
                (_, false, _) => (
                    match r.motif_sortie.as_deref() {
                        Some(m) => format!("{} le {le} : {m}", part),
                        None => format!("{} le {le}", part),
                    },
                    if statut == StatutInscription::Transfere {
                        accord("Transféré", f)
                    } else {
                        "A arrêté l'école".into()
                    },
                    "neutre",
                ),
            }
        };
        Ok(Rang {
            cle: format!(
                "{} {}",
                r.nom_recherche,
                cle_de_comparaison(r.matricule.as_deref().unwrap_or_default())
            ),
            exeat: r.transfert.is_some(),
            annule,
            parti: r.parti.then_some(statut),
            classe: r.classe_id,
            date,
            ligne: LigneDepart {
                inscription: InscriptionId(r.inscription),
                transfert: r.transfert.map(TransfertId),
                nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
                detail: detail(r.classe.as_deref(), r.matricule.as_deref()),
                quand,
                etat,
                ton,
                a_noter: false,
            },
        })
    })
    .collect()
}

/// Ceux qui ne viennent plus (D156), avec les absences justifiées : un élève malade n'a pas
/// quitté l'école.
async fn absents(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    le: Date,
) -> Result<Vec<Rang>, Erreur> {
    let liste = absents_de_longue_duree(cx, ctx, annee, le, None).await?;
    if liste.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = liste.iter().map(|p| p.inscription.0).collect();
    let mut fiches: HashMap<Uuid, _> = sqlx::query!(
        r#"SELECT i.id AS "id!", i.classe_id, i.suffixe_homonyme, e.sexe AS "sexe!",
                  e.nom_recherche AS "nom_recherche!",
                  m.matricule AS "matricule?", c.nom AS "classe?",
                  EXISTS (SELECT 1 FROM absence a
                           WHERE a.inscription_id = i.id AND a.statut = 'justifiee'
                             AND a.type = 'absence' AND a.deleted_at IS NULL
                             AND a.date > $2::date - 30) AS "justifiee!"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.id = ANY($1)"#,
        &ids,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, r))
    .collect();
    liste
        .into_iter()
        .filter_map(|p| fiches.remove(&p.inscription.0).map(|f| (p, f)))
        .map(|(p, r)| {
            let f = fille(&r.sexe)?;
            Ok(Rang {
                cle: format!(
                    "{} {}",
                    r.nom_recherche,
                    cle_de_comparaison(r.matricule.as_deref().unwrap_or_default())
                ),
                exeat: false,
                annule: false,
                parti: None,
                classe: r.classe_id,
                date: p.derniere_presence.unwrap_or(Date::MIN),
                ligne: LigneDepart {
                    inscription: p.inscription,
                    transfert: None,
                    nom_affiche: nom_affiche(&p.nom, &p.prenom, r.suffixe_homonyme),
                    detail: detail(r.classe.as_deref(), r.matricule.as_deref()),
                    quand: {
                        let mut t = vu(p.derniere_presence, f);
                        if r.justifiee {
                            t.push_str(" · absences justifiées");
                        }
                        t
                    },
                    etat: format!(
                        "{} d'absence",
                        pluriel(p.jours_d_absence as usize, "jour", "jours")
                    ),
                    ton: "attention",
                    a_noter: true,
                },
            })
        })
        .collect()
}

fn vu(derniere: Option<Date>, f: bool) -> String {
    match derniere {
        Some(d) => format!(
            "{} en classe pour la dernière fois le {}",
            accord("Vu", f),
            date_fr(d)
        ),
        None => format!("Jamais {} à l'appel", accord("présent", f)),
    }
}

/// L'année de travail ; entre deux années, la dernière close : c'est là que les familles
/// viennent chercher un dossier. Et si elle est ouverte.
async fn annee_montree(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<Option<(AnneeScolaireId, String, bool)>, Erreur> {
    if let Some((id, libelle, _)) = annee_de_travail(cx, ctx.ecole_id).await? {
        return Ok(Some((id, libelle, true)));
    }
    Ok(sqlx::query!(
        "SELECT s.id, a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL
          ORDER BY s.date_debut DESC LIMIT 1",
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|r| (AnneeScolaireId(r.id), r.libelle, false)))
}

/// L'écran : les départs de l'année, et ceux à décider.
pub async fn ecran_departs(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDeparts,
    le: Date,
) -> Result<EcranDeparts, Erreur> {
    let mut cx = pool.acquire().await?;
    let peut = exiger(&mut cx, ctx).await?;
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let mut e = EcranDeparts {
        titre: "Départs et exeats",
        resume: "Aucune année ouverte.".into(),
        cartes: Vec::new(),
        classes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: cle.is_some() || d.classe.is_some(),
        fait: None,
        ouvrir: None,
        bloque: None,
    };
    let Some((annee, libelle, ouverte)) = annee_montree(&mut cx, ctx).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    let decide = peut.eleve && ouverte;
    let delai = sqlx::query_scalar!(
        "SELECT delai_abandon_jours FROM annee_scolaire WHERE id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let mut tous = if decide {
        absents(&mut cx, ctx, annee, le).await?
    } else {
        Vec::new()
    };
    let a_decider = tous.len();
    let mut autres = partis(&mut cx, ctx, annee, le).await?;
    autres.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.cle.cmp(&b.cle)));
    tous.append(&mut autres);

    let compte = |g: GroupeDepart| tous.iter().filter(|r| r.dans(g)).count();
    let (partis, exeats, arrets) = (
        compte(GroupeDepart::Tous),
        compte(GroupeDepart::Exeats),
        compte(GroupeDepart::Arrets),
    );
    let annules = tous.iter().filter(|r| r.annule).count();
    let exclus = tous
        .iter()
        .filter(|r| r.parti == Some(StatutInscription::Exclu))
        .count();
    let ailleurs = tous.iter().filter(|r| r.parti.is_some() && r.exeat).count();
    e.resume = if partis == 0 {
        format!("Aucun départ en {libelle}.")
    } else {
        format!(
            "{} en {libelle}{}.",
            pluriel(partis, "départ", "départs"),
            if ailleurs == 0 {
                String::new()
            } else {
                format!(", dont {} avec un exeat", nombre(ailleurs as i64))
            }
        )
    };
    let groupe = match d.groupe {
        Some(GroupeDepart::ADecider) if !decide => GroupeDepart::Tous,
        Some(g) => g,
        None if a_decider > 0 => GroupeDepart::ADecider,
        None => GroupeDepart::Tous,
    };
    let carte = |g, titre, n: usize, detail: String, ton| CarteDepart {
        groupe: g,
        titre,
        nombre: nombre(n as i64),
        detail,
        ton,
        actif: g == groupe,
    };
    if decide {
        e.cartes.push(carte(
            GroupeDepart::ADecider,
            "À décider",
            a_decider,
            format!(
                "plus de {} d'absence",
                pluriel(delai.max(0) as usize, "jour", "jours")
            ),
            if a_decider > 0 { "attention" } else { "neutre" },
        ));
    }
    e.cartes.push(carte(
        GroupeDepart::Exeats,
        "Exeats",
        exeats,
        if annules > 0 {
            format!("dont {}", pluriel(annules, "annulé", "annulés"))
        } else {
            "vers une autre école".into()
        },
        "neutre",
    ));
    e.cartes.push(carte(
        GroupeDepart::Arrets,
        "Ont arrêté l'école",
        arrets,
        "sans exeat".into(),
        "neutre",
    ));
    e.cartes.push(carte(
        GroupeDepart::Tous,
        "Tous les départs",
        partis,
        if exclus > 0 {
            format!("dont {}", pluriel(exclus, "exclusion", "exclusions"))
        } else {
            libelle.clone()
        },
        "neutre",
    ));

    let presentes: BTreeSet<Uuid> = tous.iter().filter_map(|r| r.classe).collect();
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

    let choisis: Vec<LigneDepart> = tous
        .into_iter()
        .filter(|r| {
            r.dans(groupe)
                && d.classe.is_none_or(|c| r.classe == Some(c.0))
                && cle.as_ref().is_none_or(|t| r.cle.contains(t.as_str()))
        })
        .map(|r| r.ligne)
        .collect();
    let total = choisis.len();
    e.pages = total.div_ceil(PAR_PAGE).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = match groupe {
        GroupeDepart::ADecider => pluriel(total, "élève", "élèves"),
        GroupeDepart::Exeats => pluriel(total, "exeat", "exeats"),
        _ => pluriel(total, "départ", "départs"),
    };
    e.lignes = choisis
        .into_iter()
        .skip((e.page - 1) * PAR_PAGE)
        .take(PAR_PAGE)
        .collect();
    if total == 0 {
        e.vide = Some(if e.filtre {
            "Personne ne correspond à cette recherche.".into()
        } else {
            match groupe {
                GroupeDepart::ADecider => format!(
                    "Personne n'est absent depuis plus de {} d'appel.",
                    pluriel(delai.max(0) as usize, "jour", "jours")
                ),
                GroupeDepart::Exeats => format!("Aucun exeat en {libelle}."),
                GroupeDepart::Arrets => format!("Aucun élève n'a arrêté l'école en {libelle}."),
                GroupeDepart::Tous => format!("Aucun départ en {libelle}."),
            }
        });
    }
    Ok(e)
}

// --- Choisir l'élève -------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveTrouve {
    pub inscription: InscriptionId,
    pub transfert: Option<TransfertId>,
    /// Déjà parti : l'écran ouvre la fiche de son départ.
    pub parti: bool,
    /// « BAH Mariama · CM2 A », « … · 2025-2026, pas réinscrite ».
    pub libelle: String,
}

/// Les élèves de l'année de travail, et ceux de la dernière année close qui n'y sont pas
/// réinscrits (dossier de fin d'année, D-046 point 5 ; exeat à réimprimer). Huit au plus.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveTrouve>, Erreur> {
    let mut cx = pool.acquire().await?;
    let peut = exiger(&mut cx, ctx).await?;
    let cle = cle_de_comparaison(texte);
    if cle.is_empty() {
        return Ok(Vec::new());
    }
    let travail = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|(id, _, _)| id.0);
    sqlx::query!(
        r#"WITH close AS (
               SELECT id FROM annee_scolaire
                WHERE ecole_id = $1 AND statut = 'cloturee' AND deleted_at IS NULL
                ORDER BY date_debut DESC LIMIT 1),
           derniere AS (
               SELECT DISTINCT ON (i.eleve_id) i.*
                 FROM inscription i JOIN eleve e ON e.id = i.eleve_id
                 LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
                WHERE i.ecole_id = $1 AND i.deleted_at IS NULL
                  AND (i.annee_scolaire_id = $2 OR i.annee_scolaire_id = (SELECT id FROM close))
                  AND (e.nom_recherche LIKE '%' || $3 || '%' OR lower(m.matricule) = lower($4))
                ORDER BY i.eleve_id, (i.annee_scolaire_id IS NOT DISTINCT FROM $2) DESC,
                         (i.statut = 'inscrit') DESC, i.date_sortie DESC, i.id DESC)
           SELECT i.id, i.statut, i.date_sortie, i.suffixe_homonyme, e.nom, e.prenom, e.sexe,
                  c.nom AS "classe?", n.libelle AS niveau, a.libelle AS annee,
                  i.annee_scolaire_id IS NOT DISTINCT FROM $2 AS "travail!",
                  t.id AS "transfert?"
             FROM derniere i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN niveau n ON n.id = i.niveau_id
             JOIN annee a ON a.id = i.annee_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN transfert t ON t.inscription_id = i.id AND t.statut = 'emis'
                                  AND t.deleted_at IS NULL
            WHERE i.annee_scolaire_id = $2 OR $5
            ORDER BY (i.statut = 'inscrit') DESC, e.nom_recherche, i.id
            LIMIT 8"#,
        ctx.ecole_id.0,
        travail,
        cle,
        texte.trim(),
        peut.exeat
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let f = fille(&r.sexe)?;
        let mut mots = vec![nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme)];
        mots.push(r.classe.unwrap_or(r.niveau));
        if let Some(d) = r.date_sortie {
            mots.push(format!("{} le {}", accord("parti", f), date_fr(d)));
        } else if !r.travail {
            mots.push(format!("{}, pas {}", r.annee, accord("réinscrit", f)));
        }
        Ok(EleveTrouve {
            inscription: InscriptionId(r.id),
            transfert: r.transfert.map(TransfertId),
            parti: r.date_sortie.is_some(),
            libelle: mots.join(" · "),
        })
    })
    .collect()
}

// --- Noter un départ -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RaisonDepart {
    /// Un exeat (D26).
    AutreEcole,
    Arret,
    /// Rien ne change ici : le dossier de fin d'année (D-046 point 5).
    AnneeProchaine,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RaisonProposee {
    pub raison: RaisonDepart,
    pub titre: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleDepart {
    pub inscription: InscriptionId,
    pub transfert: Option<TransfertId>,
    pub nom_affiche: String,
    pub detail: String,
    pub raisons: Vec<RaisonProposee>,
    /// Le dernier jour à l'école, proposé ; fixe si l'élève est déjà parti.
    pub date: Date,
    pub date_min: Date,
    pub date_max: Date,
    pub date_fixe: bool,
    pub aide_date: Option<String>,
    pub motif: String,
    /// « Contact : BAH Fatou (mère) · 620 00 00 01 ».
    pub contact: Option<String>,
    /// Ce qu'il faut savoir avant de décider.
    pub signaux: Vec<String>,
    /// Aucune raison possible : pourquoi.
    pub empeche: Option<String>,
}

struct Lu {
    eleve: Uuid,
    annee: Uuid,
    annee_statut: StatutAnnee,
    statut: StatutInscription,
    entree: Date,
    sortie: Option<Date>,
    motif_sortie: Option<String>,
    debut: Date,
    fin: Date,
    fille: bool,
    prenom: String,
    nom_affiche: String,
    detail: String,
    transfert: Option<TransfertId>,
    /// La décision de fin d'année, et le niveau suivant.
    decision: Option<DecisionFinAnnee>,
    niveau_suivant: Option<String>,
    /// Réinscrit ici l'année suivante : son année, par exemple « 2027-2028 ».
    ensuite: Option<String>,
    /// Passé ici l'année suivante, même s'il en est reparti : pas de dossier de fin d'année.
    passe_ensuite: bool,
}

async fn lire(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Lu, Erreur> {
    let r = sqlx::query!(
        r#"SELECT i.eleve_id, i.annee_scolaire_id, y.statut AS annee_statut, i.statut, i.date_entree,
                  i.date_sortie, i.motif_sortie, y.date_debut, y.date_fin, i.suffixe_homonyme,
                  e.nom, e.prenom, e.sexe, m.matricule AS "matricule?", c.nom AS "classe?",
                  t.id AS "transfert?", d.decision AS "decision?", ns.libelle AS "suivant?",
                  (SELECT a2.libelle FROM inscription j
                     JOIN annee_scolaire y2 ON y2.id = j.annee_scolaire_id
                     JOIN annee a2 ON a2.id = y2.annee_id
                    WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                      AND j.deleted_at IS NULL AND j.statut = 'inscrit'
                      AND y2.date_debut > y.date_debut
                    ORDER BY y2.date_debut LIMIT 1) AS "ensuite?",
                  EXISTS (SELECT 1 FROM inscription j
                            JOIN annee_scolaire y2 ON y2.id = j.annee_scolaire_id
                           WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                             AND j.deleted_at IS NULL
                             AND y2.date_debut > y.date_debut) AS "passe_ensuite!"
             FROM inscription i
             JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN transfert t ON t.inscription_id = i.id AND t.statut = 'emis'
                                  AND t.deleted_at IS NULL
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN niveau ns ON ns.id = d.niveau_suivant_id
            WHERE i.id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL"#,
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    Ok(Lu {
        eleve: r.eleve_id,
        annee: r.annee_scolaire_id,
        annee_statut: r.annee_statut.parse()?,
        statut: r.statut.parse()?,
        entree: r.date_entree,
        sortie: r.date_sortie,
        motif_sortie: r.motif_sortie,
        debut: r.date_debut,
        fin: r.date_fin,
        fille: fille(&r.sexe)?,
        nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
        prenom: r.prenom,
        detail: detail(r.classe.as_deref(), r.matricule.as_deref()),
        transfert: r.transfert.map(TransfertId),
        decision: r.decision.map(|d| d.parse()).transpose()?,
        niveau_suivant: r.suivant,
        ensuite: r.ensuite,
        passe_ensuite: r.passe_ensuite,
    })
}

/// Le contact principal, à appeler avant de décider.
async fn contact(cx: &mut PgConnection, i: InscriptionId) -> Result<Option<String>, Erreur> {
    sqlx::query!(
        "SELECT t.nom, t.prenom, t.telephone, u.lien
           FROM tutelle u JOIN tuteur t ON t.id = u.tuteur_id
          WHERE u.inscription_id = $1 AND u.contact_principal
            AND u.deleted_at IS NULL AND t.deleted_at IS NULL
          LIMIT 1",
        i.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|t| {
        let mut c = format!(
            "{} ({})",
            nom_affiche(&t.nom, &t.prenom, None),
            lien_texte(t.lien.parse()?)
        );
        if let Some(n) = t.telephone.as_deref() {
            c.push_str(&format!(" · {}", telephone_affiche(n)));
        }
        Ok(c)
    })
    .transpose()
}

/// Ce qu'on peut noter pour cet élève, et ce qu'il faut savoir avant.
pub async fn preparer(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    le: Date,
) -> Result<FeuilleDepart, Erreur> {
    let mut cx = pool.acquire().await?;
    let peut = exiger(&mut cx, ctx).await?;
    let l = lire(&mut cx, ctx, inscription).await?;
    let ouverte = l.annee_statut != StatutAnnee::Cloturee;
    let il = if l.fille { "Elle" } else { "Il" };
    let inscrit = l.statut == StatutInscription::Inscrit;
    let mut raisons = Vec::new();
    if ouverte && peut.exeat && l.transfert.is_none() && l.statut != StatutInscription::Transfere {
        raisons.push(RaisonProposee {
            raison: RaisonDepart::AutreEcole,
            titre: if inscrit {
                format!("{il} part dans une autre école")
            } else {
                format!("{il} demande son exeat")
            },
            detail: "Un exeat à imprimer, et son dossier pour la nouvelle école.".into(),
        });
    }
    if ouverte && inscrit && peut.eleve {
        raisons.push(RaisonProposee {
            raison: RaisonDepart::Arret,
            titre: format!("{il} arrête l'école"),
            detail: "Ou ne vient plus, sans exeat.".into(),
        });
    }
    let suite = match (l.decision, &l.niveau_suivant) {
        (Some(DecisionFinAnnee::Redouble), Some(n)) => Some(format!("Redouble en {n}")),
        (Some(DecisionFinAnnee::EnAttenteExamen) | None, _) => None,
        (Some(_), Some(n)) => Some(format!("{} en {n}", accord("Admis", l.fille))),
        (Some(_), None) => Some("Fin de la scolarité ici".into()),
    };
    if inscrit
        && peut.exeat
        && !l.passe_ensuite
        && let Some(s) = &suite
    {
        raisons.push(RaisonProposee {
            raison: RaisonDepart::AnneeProchaine,
            titre: if ouverte {
                format!("{il} change d'école l'an prochain")
            } else {
                format!("{il} change d'école")
            },
            detail: format!("{s} : sa fiche et cette décision, dans un fichier à remettre."),
        });
    }

    let mut signaux = Vec::new();
    let mut aide_date = None;
    let mut date = l
        .sortie
        .unwrap_or_else(|| le.clamp(l.entree.max(l.debut), l.fin));
    if inscrit && ouverte {
        if peut.eleve
            && let Some(a) = absents_de_longue_duree(
                &mut cx,
                ctx,
                AnneeScolaireId(l.annee),
                le,
                Some(inscription),
            )
            .await?
            .pop()
        {
            signaux.push(format!(
                "{} d'absence de suite. {}.",
                pluriel(a.jours_d_absence as usize, "jour", "jours"),
                vu(a.derniere_presence, l.fille)
            ));
            // Jamais venu : il est parti le jour où il devait commencer.
            (date, aide_date) = match a.derniere_presence {
                Some(d) => (
                    d,
                    Some(format!(
                        "Proposé : le dernier jour où {} était là.",
                        l.prenom
                    )),
                ),
                None => (
                    l.entree.max(l.debut),
                    Some("Proposé : le jour de son entrée.".into()),
                ),
            };
        }
        if let Some(a) = &l.ensuite {
            signaux.push(format!(
                "Déjà {} pour {a} : annuler aussi cette réinscription.",
                accord("réinscrit", l.fille)
            ));
        }
    } else if !inscrit && let Some(s) = l.sortie {
        signaux.push(format!(
            "{} le {}. L'exeat porte cette date.",
            match l.statut {
                StatutInscription::Exclu => accord("Exclu", l.fille),
                _ => accord("Parti", l.fille),
            },
            date_fr(s)
        ));
    }
    let empeche = raisons.is_empty().then(|| {
        if l.statut == StatutInscription::Transfere || l.transfert.is_some() {
            format!("{} est déjà {}.", l.prenom, accord("parti", l.fille))
        } else if !ouverte && l.decision.is_none() {
            "La décision de fin d'année n'est pas encore prise pour cet élève.".into()
        } else if !ouverte && l.decision == Some(DecisionFinAnnee::EnAttenteExamen) {
            format!(
                "{} attend le résultat de son examen : son dossier se fera après.",
                l.prenom
            )
        } else if let Some(a) = &l.ensuite {
            format!(
                "{} est {} pour {a} : noter son départ dans cette année-là.",
                l.prenom,
                accord("réinscrit", l.fille)
            )
        } else if l.passe_ensuite {
            format!("{} était ici l'année suivante.", l.prenom)
        } else {
            "Votre rôle ne permet pas de noter ce départ.".into()
        }
    });
    let contact = if peut.eleve && inscrit {
        contact(&mut cx, inscription).await?
    } else {
        None
    };
    drop(cx);
    if peut.argent {
        let c = crate::finances::compte::compte(pool, ctx, inscription, le).await?;
        if c.restant > 0 {
            signaux.push(format!(
                "Reste à payer {}. Un départ n'efface pas ses frais.",
                gnf(c.restant)
            ));
        }
    }
    Ok(FeuilleDepart {
        inscription,
        transfert: l.transfert,
        nom_affiche: l.nom_affiche,
        detail: l.detail,
        raisons,
        date,
        date_min: l.entree.max(l.debut),
        date_max: l.fin,
        date_fixe: !inscrit,
        aide_date,
        motif: l.motif_sortie.unwrap_or_default(),
        contact,
        signaux,
        empeche,
    })
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandePartir {
    pub inscription: InscriptionId,
    pub raison: RaisonDepart,
    #[serde(default)]
    pub date: Option<Date>,
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub destination: Option<String>,
}

/// Noter le départ ; l'écran rend la liste, et ouvre la fiche du départ.
pub async fn partir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeDeparts,
    d: &DemandePartir,
    le: Date,
) -> Result<EcranDeparts, Erreur> {
    let l = {
        let mut cx = pool.acquire().await?;
        exiger(&mut cx, ctx).await?;
        lire(&mut cx, ctx, d.inscription).await?
    };
    let (fait, transfert, groupe) = match d.raison {
        RaisonDepart::AutreEcole => {
            let exeat = if l.statut == StatutInscription::Inscrit {
                emettre_transfert(
                    pool,
                    ctx,
                    &DemandeExeat {
                        inscription: d.inscription,
                        date: Some(d.date.unwrap_or(le)),
                        motif: d.motif.clone(),
                        destination: d.destination.clone(),
                    },
                )
                .await?
            } else {
                exeat_apres_depart(
                    pool,
                    ctx,
                    d.inscription,
                    d.motif.as_deref(),
                    d.destination.as_deref(),
                )
                .await?
            };
            (
                format!("L'exeat de {} est prêt : l'imprimer.", l.nom_affiche),
                Some(exeat.id),
                GroupeDepart::Exeats,
            )
        }
        RaisonDepart::Arret => {
            noter_arret(
                pool,
                ctx,
                d.inscription,
                Some(d.date.unwrap_or(le)),
                d.motif.as_deref(),
            )
            .await?;
            (
                format!("Le départ de {} est noté.", l.nom_affiche),
                None,
                GroupeDepart::Arrets,
            )
        }
        RaisonDepart::AnneeProchaine => {
            return Err(Erreur::validation(
                "RIEN_A_NOTER",
                "Rien n'est à noter cette année : enregistrer son dossier de fin d'année.",
            ));
        }
    };
    // Après une décision, on continue la liste de ceux à décider ; sinon on voit le départ.
    let reste = vue.groupe == Some(GroupeDepart::ADecider);
    let mut e = ecran_departs(
        pool,
        ctx,
        &DemandeDeparts {
            groupe: Some(if reste {
                GroupeDepart::ADecider
            } else {
                groupe
            }),
            classe: vue.classe.filter(|_| reste),
            texte: vue.texte.clone().filter(|_| reste),
            page: vue.page.filter(|_| reste),
        },
        le,
    )
    .await?;
    e.fait = Some(fait);
    e.ouvrir = transfert.map(|t| Ouverte {
        inscription: d.inscription,
        transfert: Some(t),
    });
    Ok(e)
}

// --- La fiche d'un départ --------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneFiche {
    pub titre: &'static str,
    pub texte: String,
}

/// Comment ce départ s'annule.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Annulable {
    pub bouton: &'static str,
    pub phrase: String,
    pub motif: bool,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheDepart {
    pub inscription: InscriptionId,
    pub transfert: Option<TransfertId>,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub detail: String,
    pub etat: String,
    pub ton: &'static str,
    pub lignes: Vec<LigneFiche>,
    /// Ce que le dossier contient, et comment la nouvelle école le reçoit.
    pub dossier: Vec<String>,
    pub alerte: Option<String>,
    pub peut_imprimer: bool,
    pub peut_exeat: bool,
    pub annulable: Option<Annulable>,
}

/// « sa fiche, 12 notes, 1 bulletin et 3 absences ».
pub(super) fn contenu(d: &DossierTransfert) -> String {
    let mut parts = vec!["sa fiche".to_owned()];
    for (n, un, plusieurs) in [
        (d.notes.len(), "note", "notes"),
        (d.bulletins.len(), "bulletin", "bulletins"),
        (
            d.absences.as_ref().map_or(0, Vec::len),
            "absence ou retard",
            "absences ou retards",
        ),
    ] {
        if n > 0 {
            parts.push(pluriel(n, un, plusieurs));
        }
    }
    let derniere = parts.pop().unwrap_or_default();
    if parts.is_empty() {
        derniere
    } else {
        format!("{} et {derniere}", parts.join(", "))
    }
}

pub(super) async fn reliee(cx: &mut PgConnection) -> Result<bool, Erreur> {
    Ok(
        sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM liaison_cloud) AS "oui!""#)
            .fetch_one(&mut *cx)
            .await?,
    )
}

/// Un départ, ou un exeat annulé.
pub async fn voir(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    transfert: Option<TransfertId>,
) -> Result<FicheDepart, Erreur> {
    let mut cx = pool.acquire().await?;
    let peut = exiger(&mut cx, ctx).await?;
    let l = lire(&mut cx, ctx, inscription).await?;
    let ouverte = l.annee_statut != StatutAnnee::Cloturee;
    let exeat = match transfert.or(l.transfert) {
        None => None,
        Some(t) => sqlx::query!(
            r#"SELECT t.id, t.version, t.code, t.date_emission, t.motif, t.destination, t.statut,
                      t.motif_annulation, a.recu_le AS "recu_le?"
                 FROM transfert t
                 LEFT JOIN accuse_transfert a ON a.transfert_id = t.id AND a.deleted_at IS NULL
                WHERE t.id = $1 AND t.inscription_id = $2 AND t.ecole_id = $3
                  AND t.deleted_at IS NULL"#,
            t.0,
            inscription.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?,
    };
    // De nouveau inscrit cette année, sur cette inscription ou une autre.
    let revenu = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM inscription j
                           WHERE j.eleve_id = $1 AND j.ecole_id = $2 AND j.annee_scolaire_id = $3
                             AND j.statut = 'inscrit' AND j.deleted_at IS NULL) AS "oui!""#,
        l.eleve,
        ctx.ecole_id.0,
        l.annee
    )
    .fetch_one(&mut *cx)
    .await?;
    let mut f = FicheDepart {
        inscription,
        transfert: exeat.as_ref().map(|t| TransfertId(t.id)),
        eleve: EleveId(l.eleve),
        nom_affiche: l.nom_affiche.clone(),
        detail: l.detail.clone(),
        etat: String::new(),
        ton: "neutre",
        lignes: Vec::new(),
        dossier: Vec::new(),
        alerte: None,
        peut_imprimer: false,
        peut_exeat: false,
        annulable: None,
    };
    let mut ligne = |titre, texte: String| f.lignes.push(LigneFiche { titre, texte });
    let retrouve = |quoi: &str| {
        format!(
            "{} retrouve son inscription : sa classe, ses notes, ses absences et ses frais. {quoi}",
            l.prenom
        )
    };
    if let Some(t) = &exeat {
        let annule = t.statut == "annule";
        ligne("Dernier jour", date_fr(t.date_emission));
        ligne(
            "Nouvelle école",
            t.destination
                .clone()
                .unwrap_or_else(|| "Non précisée".into()),
        );
        if let Some(m) = &t.motif {
            ligne("Motif", m.clone());
        }
        ligne("Code de l'exeat", t.code.clone());
        if let Some(m) = &t.motif_annulation {
            ligne("Annulé", m.clone());
        }
        (f.etat, f.ton) = match (annule, t.recu_le) {
            (true, Some(d)) => {
                f.alerte = Some(format!(
                    "Une autre école a reçu {} le {}, avec un exeat annulé ici : s'entendre avec elle.",
                    l.prenom,
                    date_fr(d)
                ));
                (accord("Reçu", l.fille) + " ailleurs", "alerte")
            }
            (true, None) => ("Exeat annulé".into(), "neutre"),
            (false, Some(d)) => (
                format!("{} le {}", accord("Reçu", l.fille), date_fr(d)),
                "bon",
            ),
            (false, None) if revenu => (accord("Revenu", l.fille), "neutre"),
            (false, None) => ("Exeat remis".into(), "bon"),
        };
        if !annule && peut.exeat {
            f.peut_imprimer = true;
            let d = dossier_dans(&mut cx, ctx.ecole_id, TransfertId(t.id), false).await?;
            f.dossier.push(format!(
                "Le dossier contient {}. Jamais ses tuteurs, l'argent ni la discipline.",
                contenu(&d)
            ));
            if t.recu_le.is_none() {
                f.dossier.push(if reliee(&mut cx).await? {
                    "Sans fichier, la nouvelle école le reçoit par Internet avec ce code et le nom de l'élève, une fois l'école synchronisée.".into()
                } else {
                    "Remettre le fichier à la nouvelle école, par exemple sur une clé USB.".into()
                });
            }
            if ouverte && t.recu_le.is_none() && !revenu {
                f.annulable = Some(Annulable {
                    bouton: "Annuler l'exeat",
                    phrase: if l.statut == StatutInscription::Exclu {
                        format!(
                            "Le code ne servira plus. {} reste {}.",
                            l.prenom,
                            accord("exclu", l.fille)
                        )
                    } else {
                        retrouve("Le code ne servira plus.")
                    },
                    motif: true,
                    version: t.version,
                });
            }
        }
    } else {
        if let Some(d) = l.sortie {
            ligne("Dernier jour", date_fr(d));
        }
        if let Some(m) = &l.motif_sortie {
            ligne("Motif", m.clone());
        }
        match l.statut {
            StatutInscription::Exclu => {
                f.etat = "Exclusion".into();
                f.ton = "alerte";
            }
            StatutInscription::Inscrit => f.etat = accord("Inscrit", l.fille),
            StatutInscription::Transfere => f.etat = accord("Transféré", l.fille),
            StatutInscription::Abandon => {
                f.etat = "A arrêté l'école".into();
                if ouverte && !revenu && peut.eleve {
                    let version = sqlx::query_scalar!(
                        "SELECT version FROM inscription WHERE id = $1",
                        inscription.0
                    )
                    .fetch_one(&mut *cx)
                    .await?;
                    f.annulable = Some(Annulable {
                        bouton: "Annuler ce départ",
                        phrase: retrouve("Pour un départ noté par erreur, ou un retour."),
                        motif: false,
                        version,
                    });
                }
            }
        }
        f.peut_exeat = ouverte
            && !revenu
            && peut.exeat
            && matches!(
                l.statut,
                StatutInscription::Abandon | StatutInscription::Exclu
            );
    }
    if peut.eleve
        && let Some(c) = contact(&mut cx, inscription).await?
    {
        f.lignes.push(LigneFiche {
            titre: "Contact",
            texte: c,
        });
    }
    Ok(f)
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeAnnulerDepart {
    pub inscription: InscriptionId,
    #[serde(default)]
    pub transfert: Option<TransfertId>,
    pub version: i64,
    #[serde(default)]
    pub motif: Option<String>,
}

/// Annuler l'exeat (motif, D-045 point 4) ou un arrêt noté (D-109).
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeDeparts,
    d: &DemandeAnnulerDepart,
    le: Date,
) -> Result<EcranDeparts, Erreur> {
    let (nom, fille) = {
        let mut cx = pool.acquire().await?;
        exiger(&mut cx, ctx).await?;
        let l = lire(&mut cx, ctx, d.inscription).await?;
        (l.nom_affiche, l.fille)
    };
    let fait = match d.transfert {
        Some(t) => {
            annuler_transfert(pool, ctx, t, d.version, d.motif.as_deref().unwrap_or("")).await?;
            format!("L'exeat de {nom} est annulé.")
        }
        None => {
            annuler_arret(pool, ctx, d.inscription, d.version).await?;
            format!("{nom} est de nouveau {}.", accord("inscrit", fille))
        }
    };
    let mut e = ecran_departs(pool, ctx, vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

// --- Ce que la famille emporte ---------------------------------------------------------------

/// L'exeat tel qu'il s'imprime.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PapierExeat {
    pub ecole: String,
    pub lieu: Option<String>,
    pub annee: String,
    pub code: String,
    pub texte: String,
    pub lignes: Vec<LigneFiche>,
    pub dossier: String,
    pub fait_le: String,
}

pub async fn papier(
    pool: &PgPool,
    ctx: &Contexte,
    transfert: TransfertId,
    le: Date,
) -> Result<PapierExeat, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
    let r = sqlx::query!(
        r#"SELECT t.code, t.date_emission, t.motif, t.destination, t.statut, i.date_entree,
                  i.redoublant, e.nom, e.prenom, e.sexe, e.date_naissance, e.lieu_naissance,
                  e.nom_pere, e.nom_mere, e.matricule_national, m.matricule AS "matricule?",
                  c.nom AS "classe?", n.libelle AS niveau, s.libelle AS "serie?",
                  a.libelle AS annee, o.nom AS ecole, q.libelle AS "quartier?",
                  k.libelle AS "commune?"
             FROM transfert t
             JOIN inscription i ON i.id = t.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN serie s ON s.id = i.serie_id
             LEFT JOIN classe c ON c.id = i.classe_id
             JOIN annee a ON a.id = i.annee_id
             JOIN ecole o ON o.id = t.ecole_id
             LEFT JOIN localite q ON q.id = o.localite_id
             LEFT JOIN commune k ON k.id = q.commune_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE t.id = $1 AND t.ecole_id = $2 AND t.deleted_at IS NULL"#,
        transfert.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "exeat" })?;
    if r.statut == "annule" {
        return Err(Erreur::metier(
            "TRANSFERT_ANNULE",
            "Cet exeat est annulé : il ne s'imprime plus.",
        ));
    }
    let f = fille(&r.sexe)?;
    let mut niveau = r.niveau;
    if let Some(s) = &r.serie {
        niveau.push_str(&format!(", {s}"));
    }
    let vide = |t: &Option<String>| {
        t.as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    let mut lignes = Vec::new();
    let mut ligne = |titre, texte: Option<String>| {
        if let Some(texte) = texte {
            lignes.push(LigneFiche { titre, texte });
        }
    };
    ligne(
        "Naissance",
        match (r.date_naissance.map(date_fr), vide(&r.lieu_naissance)) {
            (Some(d), Some(l)) => Some(format!("le {d} à {l}")),
            (Some(d), None) => Some(format!("le {d}")),
            (None, Some(l)) => Some(format!("à {l}")),
            (None, None) => None,
        },
    );
    ligne("Père", vide(&r.nom_pere));
    ligne("Mère", vide(&r.nom_mere));
    ligne("Matricule", r.matricule);
    ligne("Matricule national", r.matricule_national);
    ligne(
        "Classe",
        Some(match r.classe {
            Some(c) if c.starts_with(&niveau) => c,
            Some(c) => format!("{c} ({niveau})"),
            None => niveau,
        }),
    );
    if r.redoublant {
        ligne("Situation", Some(accord("Redoublant", f)));
    }
    ligne("Dernier jour", Some(date_fr(r.date_emission)));
    ligne("Nouvelle école", vide(&r.destination));
    ligne("Motif", vide(&r.motif));
    Ok(PapierExeat {
        lieu: match (r.quartier, r.commune) {
            (Some(q), Some(c)) if q != c => Some(format!("{q}, {c}")),
            (q, c) => q.or(c),
        },
        texte: format!(
            "La direction certifie que {} a fréquenté cette école pendant l'année scolaire {}, et l'autorise à s'inscrire dans une autre école.",
            nom_affiche(&r.nom, &r.prenom, None),
            r.annee
        ),
        annee: r.annee,
        ecole: r.ecole,
        code: r.code,
        lignes,
        dossier: format!(
            "La nouvelle école reçoit son dossier (notes et bulletins de l'année) avec le fichier remis{}.",
            if reliee(&mut cx).await? {
                ", ou par Internet avec ce code et le nom de l'élève"
            } else {
                ""
            }
        ),
        fait_le: format!("Fait le {}", date_fr(le)),
    })
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DossierVoulu {
    Transfert(TransfertId),
    /// Entre deux années : la fiche et la décision (D-046 point 5).
    FinAnnee(InscriptionId),
}

/// Un fichier que le poste enregistre où l'école veut (clé USB).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FichierDossier {
    pub nom: String,
    pub contenu: String,
}

/// « Dossier BAH Mariama 2026-2027.json », sans signe interdit sous Windows.
fn nom_du_fichier(nom: &str, prenom: &str, annee: &str) -> String {
    let nom = format!("Dossier {} {prenom} {annee}", nom.to_uppercase());
    let mots: String = nom
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect();
    format!(
        "{}.json",
        mots.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

pub async fn dossier(
    pool: &PgPool,
    ctx: &Contexte,
    voulu: &DossierVoulu,
) -> Result<FichierDossier, Erreur> {
    let (fiche, annee, contenu) = match voulu {
        DossierVoulu::Transfert(t) => {
            let d = transferts::dossier_de_transfert(pool, ctx, *t).await?;
            let c = serde_json::to_string_pretty(&d).map_err(Erreur::technique)?;
            (d.eleve, d.annee, c)
        }
        DossierVoulu::FinAnnee(i) => {
            let d = transferts::dossier_de_fin_d_annee(pool, ctx, *i).await?;
            let c = serde_json::to_string_pretty(&d).map_err(Erreur::technique)?;
            (d.eleve, d.annee, c)
        }
    };
    Ok(FichierDossier {
        nom: nom_du_fichier(&fiche.nom, &fiche.prenom, &annee),
        contenu,
    })
}

/// Combien attendent une décision, pour « Aujourd'hui ».
pub(crate) async fn a_decider(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    le: Date,
) -> Result<i64, Erreur> {
    Ok(absents_de_longue_duree(cx, ctx, annee, le, None)
        .await?
        .len() as i64)
}

#[cfg(test)]
mod tests {
    use super::nom_du_fichier;

    #[test]
    fn le_nom_du_fichier_passe_sous_windows() {
        assert_eq!(
            nom_du_fichier("N'Diaye", "Aïssatou", "2026-2027"),
            "Dossier N'DIAYE Aïssatou 2026-2027.json"
        );
        assert_eq!(
            nom_du_fichier("Bah / Sow", "A:b?", "2026-2027"),
            "Dossier BAH SOW A b 2026-2027.json"
        );
    }
}
