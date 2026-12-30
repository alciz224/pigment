//! « Fiches en double » (B51, D-112 ; D92 à D95bis, D-020) : le logiciel montre les fiches qui se
//! ressemblent, une personne dit si c'est le même enfant. Avant de réunir, l'écran dit ce qui va
//! se passer : la réunion est faite pour de bon puis défaite, il ne peut donc pas se tromper.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{LienTutelle, NiveauDoublon, Sexe};
use domaine::id::{ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::departs::{accord, fille};
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::moyennes::pluriel;
use super::{lien_texte, nom_affiche, quand, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::nombre;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::scolarite::doublons::{PERMISSION, ecarter_doublon, rechercher_doublons};
use crate::scolarite::fusion::{
    AnneeEnDouble, Bilan, DemandeReunion, Fusion, Place, essayer_reunion, reunir_fiches,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeDoublon {
    ATrancher,
    Reunies,
    Differents,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeDoublons {
    pub groupe: Option<GroupeDoublon>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteDoublon {
    pub groupe: GroupeDoublon,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDoublon {
    /// Pour ouvrir la fenêtre (jamais montrés).
    pub eleves: [EleveId; 2],
    pub nom_affiche: String,
    /// Les deux fiches : « 2026-0012 · CM2 A ».
    pub fiches: [String; 2],
    /// « Même date de naissance et même père ».
    pub raison: String,
    pub etat: &'static str,
    pub ton: &'static str,
    /// Réunies : la fiche qui reste, à ouvrir ; il n'y a plus rien à trancher.
    pub fiche: Option<InscriptionId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranDoublons {
    pub titre: &'static str,
    pub resume: String,
    pub cartes: Vec<CarteDoublon>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneDoublon>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    /// Ce qui reste à faire à la main après une réunion.
    pub a_faire: Vec<String>,
}

/// Une fiche comme l'écran la montre.
struct FicheLue {
    nom: String,
    prenom: String,
    sexe: Sexe,
    naissance: Option<Date>,
    lieu: Option<String>,
    pere: Option<String>,
    mere: Option<String>,
    cle: String,
    matricule: Option<String>,
    creee_le: OffsetDateTime,
    derniere: Option<DerniereAnnee>,
}

/// Sa dernière année à l'école.
struct DerniereAnnee {
    inscription: InscriptionId,
    classe: Option<(Uuid, String)>,
    /// « CM2 A » ou « CM1 en 2025-2026 ».
    ou: String,
}

impl FicheLue {
    fn nom_affiche(&self) -> String {
        nom_affiche(&self.nom, &self.prenom, None)
    }

    /// « 2026-0012 · CM2 A ».
    fn detail(&self) -> String {
        [
            self.matricule.clone(),
            self.derniere.as_ref().map(|d| d.ou.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

async fn fiches(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleves: &[Uuid],
) -> Result<BTreeMap<Uuid, FicheLue>, Erreur> {
    let travail = crate::accueil::annee_de_travail(cx, ctx.ecole_id)
        .await?
        .map(|a| a.0.0);
    sqlx::query!(
        r#"SELECT e.id, e.nom, e.prenom, e.sexe, e.date_naissance, e.lieu_naissance, e.nom_pere,
                  e.nom_mere, e.nom_recherche, e.created_at, m.matricule AS "matricule?",
                  d.id AS "inscription?", d.classe_id AS "classe_id?", c.nom AS "classe?",
                  n.libelle AS "niveau?", d.annee AS "annee?",
                  (d.annee_scolaire_id IS NOT DISTINCT FROM $3) AS "travail!"
             FROM eleve e
             LEFT JOIN matricule_ecole m ON m.ecole_id = $1 AND m.eleve_id = e.id
             LEFT JOIN LATERAL (SELECT i.id, i.classe_id, i.niveau_id, i.annee_scolaire_id,
                                       a.libelle AS annee
                                  FROM inscription i
                                  JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                                  JOIN annee a ON a.id = s.annee_id
                                 WHERE i.eleve_id = e.id AND i.ecole_id = $1 AND i.deleted_at IS NULL
                                 ORDER BY (s.id = $3) DESC NULLS LAST, s.date_debut DESC,
                                          (i.statut = 'inscrit') DESC, i.date_entree DESC, i.id DESC
                                 LIMIT 1) d ON true
             LEFT JOIN classe c ON c.id = d.classe_id
             LEFT JOIN niveau n ON n.id = d.niveau_id
            WHERE e.id = ANY($2) AND e.deleted_at IS NULL"#,
        ctx.ecole_id.0,
        eleves,
        travail
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let derniere = r.inscription.map(|i| {
            let ou = match (&r.classe, &r.niveau) {
                (Some(c), _) => c.clone(),
                (None, Some(n)) => format!("{n}, sans classe"),
                (None, None) => String::new(),
            };
            let ou = match &r.annee {
                Some(a) if !r.travail => format!("{ou} en {a}"),
                _ => ou,
            };
            DerniereAnnee {
                inscription: InscriptionId(i),
                classe: r.classe_id.zip(r.classe.clone()),
                ou,
            }
        });
        Ok((
            r.id,
            FicheLue {
                nom: r.nom,
                prenom: r.prenom,
                sexe: r.sexe.parse()?,
                naissance: r.date_naissance,
                lieu: r.lieu_naissance,
                pere: r.nom_pere,
                mere: r.nom_mere,
                cle: r.nom_recherche,
                matricule: r.matricule,
                creee_le: r.created_at,
                derniere,
            },
        ))
    })
    .collect()
}

/// « Même date de naissance et même père » ; `None` si seul le nom concorde.
fn raison(criteres: &[String]) -> Option<String> {
    let mots: Vec<&str> = criteres
        .iter()
        .filter_map(|c| match c.as_str() {
            "date_naissance" => Some("même date de naissance"),
            "lieu_naissance" => Some("même lieu de naissance"),
            "nom_pere" => Some("même père"),
            "nom_mere" => Some("même mère"),
            _ => None,
        })
        .collect();
    (!mots.is_empty()).then(|| majuscule(&enumerer(&mots)))
}

/// « a, b et c ».
fn enumerer(mots: &[&str]) -> String {
    match mots {
        [] => String::new(),
        [seul] => (*seul).to_owned(),
        [debut @ .., dernier] => format!("{} et {dernier}", debut.join(", ")),
    }
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or_else(String::new, |p| p.to_uppercase().chain(c).collect())
}

/// Une ligne de la liste, avec de quoi la filtrer.
struct Rang {
    ligne: LigneDoublon,
    cles: Vec<String>,
    classes: Vec<(Uuid, String)>,
}

fn rang(
    eleves: [Uuid; 2],
    lues: &BTreeMap<Uuid, FicheLue>,
    raison: String,
    (etat, ton): (&'static str, &'static str),
) -> Option<Rang> {
    let (a, b) = (lues.get(&eleves[0])?, lues.get(&eleves[1])?);
    let (na, nb) = (a.nom_affiche(), b.nom_affiche());
    let memes = cle_de_comparaison(&na) == cle_de_comparaison(&nb);
    Some(Rang {
        cles: [&a.cle, &b.cle]
            .into_iter()
            .cloned()
            .chain(
                [a, b]
                    .iter()
                    .filter_map(|f| f.matricule.as_deref().map(cle_de_comparaison)),
            )
            .collect(),
        classes: [a, b]
            .iter()
            .filter_map(|f| f.derniere.as_ref().and_then(|d| d.classe.clone()))
            .collect(),
        ligne: LigneDoublon {
            eleves: eleves.map(EleveId),
            nom_affiche: if memes { na } else { format!("{na} et {nb}") },
            fiches: [a.detail(), b.detail()],
            raison,
            etat,
            ton,
            fiche: None,
        },
    })
}

/// Les paires dites différentes : qui, et quand.
async fn differents(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Rang>, Erreur> {
    let paires = sqlx::query!(
        r#"SELECT d.eleve_a_id, d.eleve_b_id, d.examine_le AS "le!", u.prenom || ' ' || u.nom AS "par!"
             FROM doublon_potentiel d
             JOIN utilisateur u ON u.id = d.examine_par
             JOIN eleve a ON a.id = d.eleve_a_id AND a.fusionnee_dans_id IS NULL AND a.deleted_at IS NULL
             JOIN eleve b ON b.id = d.eleve_b_id AND b.fusionnee_dans_id IS NULL AND b.deleted_at IS NULL
            WHERE d.ecole_id = $1 AND d.statut = 'ecarte' AND d.deleted_at IS NULL
            ORDER BY d.examine_le DESC, d.id"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = paires
        .iter()
        .flat_map(|p| [p.eleve_a_id, p.eleve_b_id])
        .collect();
    let lues = fiches(cx, ctx, &ids).await?;
    let maintenant = OffsetDateTime::now_utc();
    Ok(paires
        .into_iter()
        .filter_map(|p| {
            rang(
                [p.eleve_a_id, p.eleve_b_id],
                &lues,
                format!("Dit {} par {}", quand(p.le, maintenant), p.par),
                ("Deux enfants", "neutre"),
            )
        })
        .collect())
}

/// Les fiches réunies ici ; l'ancien matricule se cherche encore (une carte déjà imprimée).
async fn reunies(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Rang>, Erreur> {
    let fusions = sqlx::query!(
        r#"SELECT r.eleve_fusionne_id, r.realisee_le, u.prenom || ' ' || u.nom AS "par!",
                  coalesce(f.fusionnee_dans_id, r.eleve_garde_id) AS "garde!",
                  coalesce(r.elements_rattaches #>> '{matricules_ecole,0}', '') AS "ancien!"
             FROM fusion_eleve r
             JOIN utilisateur u ON u.id = r.realisee_par
             JOIN eleve f ON f.id = r.eleve_fusionne_id
            WHERE r.ecole_id = $1 AND r.statut = 'active' AND r.deleted_at IS NULL
            ORDER BY r.realisee_le DESC, r.id"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = fusions
        .iter()
        .flat_map(|f| [f.garde, f.eleve_fusionne_id])
        .collect();
    let lues = fiches(cx, ctx, &ids).await?;
    let maintenant = OffsetDateTime::now_utc();
    Ok(fusions
        .into_iter()
        .filter_map(|f| {
            let mut r = rang(
                [f.garde, f.eleve_fusionne_id],
                &lues,
                format!("Réunies {} par {}", quand(f.realisee_le, maintenant), f.par),
                ("Réunies", "bon"),
            )?;
            r.ligne.fiche = lues
                .get(&f.garde)
                .and_then(|g| g.derniere.as_ref())
                .map(|d| d.inscription);
            r.ligne.nom_affiche = lues.get(&f.garde)?.nom_affiche();
            r.ligne.fiches[1] = if f.ancien.is_empty() {
                "fiche sans matricule".into()
            } else {
                format!("ancien matricule {}", f.ancien)
            };
            Some(r)
        })
        .collect())
}

/// Les paires à trancher aujourd'hui, les presque sûres d'abord.
async fn a_trancher(
    cx: &mut PgConnection,
    ctx: &Contexte,
    paires: &[crate::scolarite::doublons::PaireAExaminer],
) -> Result<Vec<Rang>, Erreur> {
    let ids: Vec<Uuid> = paires
        .iter()
        .flat_map(|p| [p.eleve_a.0, p.eleve_b.0])
        .collect();
    let lues = fiches(cx, ctx, &ids).await?;
    let mut rangs: Vec<(bool, Rang)> = paires
        .iter()
        .filter_map(|p| {
            let sur = p.niveau == NiveauDoublon::QuasiCertain;
            let etat = if sur {
                ("Presque sûr", "alerte")
            } else {
                ("Possible", "attention")
            };
            let raison = raison(&p.criteres).unwrap_or_default();
            Some((!sur, rang([p.eleve_a.0, p.eleve_b.0], &lues, raison, etat)?))
        })
        .collect();
    rangs.sort_by(|a, b| (a.0, &a.1.cles).cmp(&(b.0, &b.1.cles)));
    Ok(rangs.into_iter().map(|r| r.1).collect())
}

/// Combien de paires attendent, pour « Aujourd'hui ». Rien n'est écrit.
pub(crate) async fn en_attente(cx: &mut PgConnection, ctx: &Contexte) -> Result<i64, Erreur> {
    Ok(crate::scolarite::doublons::paires_a_trancher(cx, ctx)
        .await?
        .len() as i64)
}

pub async fn ecran_doublons(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDoublons,
) -> Result<EcranDoublons, Erreur> {
    let paires = rechercher_doublons(pool, ctx).await?;
    let mut cx = pool.acquire().await?;
    let groupe = d.groupe.unwrap_or(GroupeDoublon::ATrancher);
    let (attente, faites, ecartees) = (
        a_trancher(&mut cx, ctx, &paires).await?,
        reunies(&mut cx, ctx).await?,
        differents(&mut cx, ctx).await?,
    );
    let carte = |g, titre, n: usize, detail, ton| CarteDoublon {
        groupe: g,
        titre,
        nombre: nombre(n as i64),
        detail,
        ton,
        actif: g == groupe,
    };
    let cartes = vec![
        carte(
            GroupeDoublon::ATrancher,
            "À regarder",
            attente.len(),
            if attente.len() == 1 {
                "paire qui se ressemble"
            } else {
                "paires qui se ressemblent"
            },
            if attente.is_empty() {
                "neutre"
            } else {
                "attention"
            },
        ),
        carte(
            GroupeDoublon::Reunies,
            "Réunies",
            faites.len(),
            "une seule fiche reste",
            "neutre",
        ),
        carte(
            GroupeDoublon::Differents,
            "Deux enfants",
            ecartees.len(),
            "dits différents",
            "neutre",
        ),
    ];
    let resume = match attente.len() {
        0 => "Aucune fiche en double à regarder.".to_owned(),
        n => format!(
            "{}.",
            pluriel(
                n,
                "paire de fiches à regarder",
                "paires de fiches à regarder"
            )
        ),
    };
    let toutes = match groupe {
        GroupeDoublon::ATrancher => attente,
        GroupeDoublon::Reunies => faites,
        GroupeDoublon::Differents => ecartees,
    };
    let presentes: BTreeSet<Uuid> = toutes
        .iter()
        .flat_map(|r| r.classes.iter().map(|c| c.0))
        .collect();
    let classes = sqlx::query!(
        "SELECT c.id, c.nom, a.libelle AS annee, s.statut <> 'cloturee' AS \"ouverte!\" FROM classe c
           JOIN cycle y ON y.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
           JOIN annee_scolaire s ON s.id = c.annee_scolaire_id JOIN annee a ON a.id = s.annee_id
          WHERE c.id = ANY($1) ORDER BY s.date_debut DESC, y.ordre, n.ordre, c.nom",
        &presentes.into_iter().collect::<Vec<_>>()
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: if c.ouverte {
            c.nom
        } else {
            format!("{} · {}", c.nom, c.annee)
        },
    })
    .collect();
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let filtre = cle.is_some() || d.classe.is_some();
    let choisies: Vec<Rang> = toutes
        .into_iter()
        .filter(|r| {
            d.classe
                .is_none_or(|c| r.classes.iter().any(|k| k.0 == c.0))
                && cle.as_ref().is_none_or(|t| {
                    r.cles.iter().any(|c| c.contains(t.as_str()))
                        || r.ligne
                            .fiches
                            .iter()
                            .any(|f| cle_de_comparaison(f).contains(t.as_str()))
                })
        })
        .collect();
    let total = choisies.len();
    let pages = total.div_ceil(PAR_PAGE).max(1);
    let page = d.page.unwrap_or(1).clamp(1, pages);
    let vide = (total == 0).then(|| {
        if filtre {
            "Aucune fiche ne correspond à cette recherche."
        } else {
            match groupe {
                GroupeDoublon::ATrancher => {
                    "Rien à regarder : aucune fiche ne ressemble à une autre."
                }
                GroupeDoublon::Reunies => "Aucune fiche réunie pour l'instant.",
                GroupeDoublon::Differents => {
                    "Personne n'a encore dit que deux fiches sont différentes."
                }
            }
        }
        .to_owned()
    });
    Ok(EcranDoublons {
        titre: "Fiches en double",
        resume,
        cartes,
        classes,
        lignes: choisies
            .into_iter()
            .skip((page - 1) * PAR_PAGE)
            .take(PAR_PAGE)
            .map(|r| r.ligne)
            .collect(),
        compte: match total {
            0 | 1 => format!("{total} paire"),
            n => format!("{} paires", nombre(n as i64)),
        },
        page,
        pages,
        vide,
        filtre,
        fait: None,
        a_faire: Vec::new(),
    })
}

// --- Comparer deux fiches -------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheComparee {
    pub nom_affiche: String,
    pub matricule: Option<String>,
    /// « Fiche faite le 03/10/2026 ».
    pub creee: String,
    /// « 2026-2027 · CM2 A · 12 notes · a déjà payé », la plus récente en haut.
    pub parcours: Vec<String>,
    pub contacts: Vec<ContactLu>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ContactLu {
    /// « SYLLA Mariama, mère ».
    pub qui: String,
    pub telephone: Option<String>,
}

/// Un élément de l'état civil des deux fiches.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChampCompare {
    /// Le nom du champ dans la demande.
    pub code: &'static str,
    pub libelle: &'static str,
    /// Ce qui se lit, puis ce qui s'envoie.
    pub valeurs: [Option<String>; 2],
    pub brutes: [Option<String>; 2],
    /// `pareil`, `a_choisir` (les deux fiches disent autre chose) ou `complete` (une seule le dit).
    pub etat: &'static str,
}

/// Une phrase sur ce qui va se passer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Suite {
    pub texte: String,
    /// `garde`, `perdu` ou `attention`.
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FenetreDoublon {
    /// La fiche qui reste d'abord.
    pub eleves: [EleveId; 2],
    pub titre: &'static str,
    pub phrase: String,
    pub fiches: [FicheComparee; 2],
    pub champs: Vec<ChampCompare>,
    /// « M. Camara a dit hier à 10:12 que ce sont deux enfants. »
    pub deja_ecarte: Option<String>,
    /// Ce qui se passe si on les réunit ; vide si ce n'est pas possible.
    pub suite: Vec<Suite>,
    /// Pourquoi l'école ne peut pas les réunir.
    pub refus: Option<String>,
    /// La paire est à trancher : « Ce sont deux enfants » a un sens.
    pub a_trancher: bool,
    pub definitif: &'static str,
}

pub async fn comparer_fiches(
    pool: &PgPool,
    ctx: &Contexte,
    eleves: [EleveId; 2],
) -> Result<FenetreDoublon, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(PERMISSION)?;
    let ids = eleves.map(|e| e.0);
    let connues = sqlx::query_scalar!(
        "SELECT DISTINCT e.id FROM eleve e JOIN inscription i ON i.eleve_id = e.id
          WHERE e.id = ANY($1) AND e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL
            AND i.ecole_id = $2 AND i.deleted_at IS NULL",
        &ids[..],
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    if ids[0] == ids[1] {
        return Err(Erreur::metier(
            "MEME_FICHE",
            "C'est deux fois la même fiche : choisir deux fiches différentes.",
        ));
    }
    if connues.len() != 2 {
        return Err(Erreur::metier(
            "FICHE_DEJA_REUNIE",
            "Une de ces fiches n'est plus là : elle vient sans doute d'être réunie à une autre.",
        ));
    }
    let paire = sqlx::query!(
        r#"SELECT d.statut, d.criteres, d.examine_le, u.prenom || ' ' || u.nom AS "par?"
             FROM doublon_potentiel d LEFT JOIN utilisateur u ON u.id = d.examine_par
            WHERE d.eleve_a_id = least($1::uuid, $2) AND d.eleve_b_id = greatest($1::uuid, $2)
              AND d.ecole_id = $3 AND d.deleted_at IS NULL"#,
        ids[0],
        ids[1],
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    let ecartee = paire.as_ref().is_some_and(|p| p.statut == "ecarte");
    drop(cx);
    let essai = essayer_reunion(
        pool,
        ctx,
        &DemandeReunion {
            eleves,
            choix: Default::default(),
            malgre_ecart: ecartee,
        },
    )
    .await;
    let mut cx = pool.acquire().await?;
    let lues = fiches(&mut cx, ctx, &ids).await?;
    let [mut premiere, mut seconde] = ids;
    let ancienne = |e: &Uuid| lues.get(e).map(|f| f.creee_le);
    if match &essai {
        Ok(f) => f.eleve_garde.0 == seconde,
        Err(_) => ancienne(&seconde) < ancienne(&premiere),
    } {
        std::mem::swap(&mut premiere, &mut seconde);
    }
    let (Some(a), Some(b)) = (lues.get(&premiere), lues.get(&seconde)) else {
        return Err(Erreur::Introuvable { entite: "élève" });
    };
    let parcours = parcours(&mut cx, ctx, &ids).await?;
    let contacts = contacts(&mut cx, ctx, &ids).await?;
    let montrer = |id: &Uuid, f: &FicheLue| FicheComparee {
        nom_affiche: f.nom_affiche(),
        matricule: f.matricule.clone(),
        creee: format!("Fiche faite le {}", date_fr(f.creee_le.date())),
        parcours: parcours.get(id).cloned().unwrap_or_default(),
        contacts: contacts.get(id).cloned().unwrap_or_default(),
    };
    let champs = champs(a, b);
    let (suite, refus) = match &essai {
        Ok(f) => {
            let dettes = dettes_passees(&mut cx, ctx, &ids).await?;
            (suite(f, a, &dettes), None)
        }
        Err(e) if e.famille() == crate::Famille::Metier => (Vec::new(), Some(e.to_string())),
        Err(_) => return essai.map(|_| unreachable!("un refus")),
    };
    let phrase = match paire.as_ref() {
        Some(p) => {
            raison(&serde_json::from_value::<Vec<String>>(p.criteres.clone()).unwrap_or_default())
        }
        None => None,
    }
    .map_or_else(
        || "Regarder les deux fiches côte à côte.".to_owned(),
        |r| format!("Même nom, {}.", minuscule(&r)),
    );
    Ok(FenetreDoublon {
        eleves: [EleveId(premiere), EleveId(seconde)],
        titre: "Est-ce le même enfant ?",
        phrase,
        fiches: [montrer(&premiere, a), montrer(&seconde, b)],
        champs,
        deja_ecarte: paire
            .as_ref()
            .filter(|_| ecartee)
            .and_then(|p| p.examine_le.zip(p.par.clone()))
            .map(|(le, par)| {
                format!(
                    "{par} a dit {} que ce sont deux enfants différents.",
                    quand(le, OffsetDateTime::now_utc())
                )
            }),
        a_trancher: paire.is_some_and(|p| p.statut == "a_examiner"),
        suite,
        refus,
        definitif: "Une fois réunies, l'école ne peut plus les séparer elle-même.",
    })
}

fn minuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or_else(String::new, |p| p.to_lowercase().chain(c).collect())
}

fn champs(a: &FicheLue, b: &FicheLue) -> Vec<ChampCompare> {
    let un = |code, libelle, lu: [Option<String>; 2], brutes: [Option<String>; 2]| {
        let vide = |v: &Option<String>| v.as_deref().is_none_or(|t| t.trim().is_empty());
        let etat = match (vide(&lu[0]), vide(&lu[1])) {
            (true, true) => return None,
            (false, false) if lu[0] == lu[1] => "pareil",
            (false, false) => "a_choisir",
            _ => "complete",
        };
        Some(ChampCompare {
            code,
            libelle,
            valeurs: lu,
            brutes,
            etat,
        })
    };
    let texte = |code, libelle, x: Option<String>, y: Option<String>| {
        un(code, libelle, [x.clone(), y.clone()], [x, y])
    };
    let sexe = |s: Sexe| match s {
        Sexe::Feminin => "Fille".to_owned(),
        Sexe::Masculin => "Garçon".to_owned(),
    };
    [
        texte("nom", "Nom", Some(a.nom.clone()), Some(b.nom.clone())),
        texte(
            "prenom",
            "Prénom",
            Some(a.prenom.clone()),
            Some(b.prenom.clone()),
        ),
        un(
            "sexe",
            "Sexe",
            [a, b].map(|f| Some(sexe(f.sexe))),
            [a, b].map(|f| Some(f.sexe.as_str().to_owned())),
        ),
        un(
            "date_naissance",
            "Date de naissance",
            [a, b].map(|f| f.naissance.map(date_fr)),
            [a, b].map(|f| f.naissance.map(|n| n.to_string())),
        ),
        texte(
            "lieu_naissance",
            "Lieu de naissance",
            a.lieu.clone(),
            b.lieu.clone(),
        ),
        texte("nom_pere", "Père", a.pere.clone(), b.pere.clone()),
        texte("nom_mere", "Mère", a.mere.clone(), b.mere.clone()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Les années de chaque fiche dans l'école.
async fn parcours(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleves: &[Uuid],
) -> Result<BTreeMap<Uuid, Vec<String>>, Erreur> {
    let mut par: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT i.eleve_id, a.libelle AS annee, c.nom AS "classe?", n.libelle AS niveau,
                  i.date_sortie, e.sexe,
                  (SELECT count(*) FROM note x WHERE x.inscription_id = i.id
                      AND x.deleted_at IS NULL AND x.statut = 'notee') AS "notes!",
                  (SELECT count(*) FROM absence x WHERE x.inscription_id = i.id
                      AND x.deleted_at IS NULL) AS "absences!",
                  EXISTS (SELECT 1 FROM frais_du f
                            JOIN paiement_ligne l ON l.frais_du_id = f.id AND l.deleted_at IS NULL
                            JOIN paiement p ON p.id = l.paiement_id AND p.statut = 'valide'
                           WHERE f.inscription_id = i.id AND f.deleted_at IS NULL) AS "paye!"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
             JOIN annee a ON a.id = s.annee_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.eleve_id = ANY($1) AND i.ecole_id = $2 AND i.deleted_at IS NULL
            ORDER BY s.date_debut DESC, i.date_entree DESC, i.id DESC"#,
        eleves,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let f = fille(&r.sexe)?;
        let mut mots = vec![
            r.annee,
            r.classe
                .unwrap_or_else(|| format!("{}, sans classe", r.niveau)),
        ];
        if let Some(d) = r.date_sortie {
            mots.push(format!("{} le {}", accord("parti", f), date_fr(d)));
        }
        if r.notes > 0 {
            mots.push(pluriel(r.notes as usize, "note", "notes"));
        }
        if r.absences > 0 {
            mots.push(pluriel(r.absences as usize, "absence", "absences"));
        }
        if r.paye {
            mots.push("a déjà payé".into());
        }
        par.entry(r.eleve_id).or_default().push(mots.join(" · "));
    }
    Ok(par)
}

/// Qui appeler, d'après la dernière année de chaque fiche.
async fn contacts(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleves: &[Uuid],
) -> Result<BTreeMap<Uuid, Vec<ContactLu>>, Erreur> {
    let mut par: BTreeMap<Uuid, Vec<ContactLu>> = BTreeMap::new();
    for r in sqlx::query!(
        "WITH derniere AS (
             SELECT DISTINCT ON (i.eleve_id) i.id, i.eleve_id FROM inscription i
              WHERE i.eleve_id = ANY($1) AND i.ecole_id = $2 AND i.deleted_at IS NULL
              ORDER BY i.eleve_id, (i.statut = 'inscrit') DESC, i.date_entree DESC, i.id DESC)
         SELECT d.eleve_id, t.lien, u.nom, u.prenom, u.telephone
           FROM derniere d JOIN tutelle t ON t.inscription_id = d.id AND t.deleted_at IS NULL
           JOIN tuteur u ON u.id = t.tuteur_id
          ORDER BY t.contact_principal DESC, u.nom, u.prenom, t.id",
        eleves,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let lien = lien_texte(r.lien.parse::<LienTutelle>()?);
        par.entry(r.eleve_id).or_default().push(ContactLu {
            qui: format!("{}, {lien}", nom_affiche(&r.nom, &r.prenom, None)),
            telephone: r.telephone.as_deref().map(telephone_affiche),
        });
    }
    Ok(par)
}

/// Les années finies où l'une des fiches doit encore quelque chose (D-033), sans montant : qui
/// réunit des fiches ne voit pas forcément la caisse.
async fn dettes_passees(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleves: &[Uuid],
) -> Result<Vec<String>, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT DISTINCT a.libelle FROM frais_du f
             JOIN annee_scolaire s ON s.id = f.annee_scolaire_id JOIN annee a ON a.id = s.annee_id
            WHERE f.eleve_id = ANY($1) AND f.ecole_id = $2 AND f.statut = 'actif'
              AND f.deleted_at IS NULL AND s.statut = 'cloturee'
              AND f.montant_initial
                  > (SELECT coalesce(sum(r.montant), 0) FROM reduction r WHERE r.frais_du_id = f.id
                        AND r.statut = 'active' AND r.deleted_at IS NULL)
                  + (SELECT coalesce(sum(l.montant), 0) FROM paiement_ligne l
                       JOIN paiement p ON p.id = l.paiement_id AND p.statut = 'valide'
                      WHERE l.frais_du_id = f.id AND l.deleted_at IS NULL)
            ORDER BY a.libelle"#,
        eleves,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

fn place(p: &Place) -> String {
    p.classe
        .clone()
        .unwrap_or_else(|| format!("{}, sans classe", p.niveau))
}

/// Ce que la ligne mise de côté emporte : « 2 notes, 4 absences et 1 bulletin ».
fn emporte(d: &AnneeEnDouble) -> Option<String> {
    let mots: Vec<String> = [
        (d.notes, "note", "notes"),
        (d.absences, "absence", "absences"),
        (d.dispenses, "dispense", "dispenses"),
        (d.bulletins, "bulletin", "bulletins"),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, un, des)| pluriel(n as usize, un, des))
    .collect();
    let mots: Vec<&str> = mots.iter().map(String::as_str).collect();
    (!mots.is_empty()).then(|| enumerer(&mots))
}

/// Ce que donne la réunion, en phrases qui valent avant comme après.
fn suite(f: &Fusion, garde: &FicheLue, dettes: &[String]) -> Vec<Suite> {
    let b: &Bilan = &f.bilan;
    let fille = garde.sexe == Sexe::Feminin;
    let elle = if fille { "Elle" } else { "Il" };
    let mut v = Vec::new();
    let mut dire = |ton, texte: String| v.push(Suite { texte, ton });
    match (&b.matricule, &b.matricule_ecarte) {
        (Some(m), Some(ancien)) => dire(
            "garde",
            format!("{elle} garde le matricule {m} ; le {ancien} ne sert plus."),
        ),
        (Some(m), None) => dire("garde", format!("{elle} garde le matricule {m}.")),
        _ => {}
    }
    for d in &b.annees_en_double {
        dire(
            "garde",
            format!(
                "{} deux fois en {} : sa place en {} reste.",
                accord("Inscrit", fille),
                d.annee,
                place(&d.gardee)
            ),
        );
        let ligne = if d.gardee == d.ecartee {
            "La ligne en double".to_owned()
        } else {
            format!("Sa ligne de {}", place(&d.ecartee))
        };
        match emporte(d) {
            Some(quoi) => dire(
                "perdu",
                format!(
                    "{ligne} disparaît avec {quoi}, qui ne {} plus.",
                    if d.notes + d.absences + d.dispenses + d.bulletins == 1 {
                        "comptera"
                    } else {
                        "compteront"
                    }
                ),
            ),
            None => dire("perdu", format!("{ligne} disparaît.")),
        }
        if d.bulletins > 0 {
            dire(
                "attention",
                "Les rangs des bulletins déjà faits dans cette classe ne changent pas.".into(),
            );
        }
        if d.sanctions > 0 {
            dire(
                "garde",
                format!(
                    "{} sur sa fiche.",
                    if d.sanctions == 1 {
                        "Sa sanction reste".to_owned()
                    } else {
                        format!("Ses {} sanctions restent", d.sanctions)
                    }
                ),
            );
        }
    }
    if b.annees_en_double.is_empty() {
        dire(
            "garde",
            "Ses années, ses notes et ses paiements se retrouvent sur une seule fiche.".into(),
        );
    }
    let mut par_annee: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for x in &b.frais_en_double {
        par_annee.entry(&x.annee).or_default().push(&x.libelle);
    }
    for (annee, types) in par_annee {
        let paye = b.frais_en_double.iter().any(|x| x.annee == annee && x.paye);
        dire(
            "garde",
            format!(
                "{} en {annee} : à payer une seule fois{}.",
                enumerer(&types),
                if paye {
                    ", ce qui est payé reste payé"
                } else {
                    ""
                }
            ),
        );
    }
    if b.frais_en_double.iter().any(|x| x.autre_montant) {
        dire(
            "attention",
            "Les deux fiches n'avaient pas les mêmes montants : vérifier ses frais.".into(),
        );
    }
    if b.reinscription {
        dire(
            "garde",
            format!(
                "Déjà élève ici, {} doit la réinscription à la place de l'inscription.",
                elle.to_lowercase()
            ),
        );
    }
    if !dettes.is_empty() {
        let annees: Vec<&str> = dettes.iter().map(String::as_str).collect();
        dire(
            "attention",
            format!(
                "Il reste à payer de {} : la caisse le montrera.",
                enumerer(&annees)
            ),
        );
    }
    if !b.tuteurs_repris.is_empty() {
        let noms: Vec<&str> = b.tuteurs_repris.iter().map(String::as_str).collect();
        dire(
            "garde",
            format!(
                "{} {} ses contacts.",
                enumerer(&noms),
                if noms.len() == 1 {
                    "rejoint"
                } else {
                    "rejoignent"
                }
            ),
        );
    }
    for examen in &b.releves_en_double {
        dire(
            "attention",
            format!("{examen} : saisi sur les deux fiches, le relevé de la fiche gardée reste."),
        );
    }
    if b.compte_detache {
        dire(
            "attention",
            "Chaque fiche a un compte d'élève : celui de la fiche qui disparaît ne s'ouvrira plus sur elle. Prévenir la famille.".into(),
        );
    }
    v
}

// --- Trancher -------------------------------------------------------------------------

/// « C'est le même enfant ».
pub async fn reunir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeDoublons,
    d: &DemandeReunion,
) -> Result<EcranDoublons, Erreur> {
    let f = reunir_fiches(pool, ctx, d).await?;
    let mut cx = pool.acquire().await?;
    let lues = fiches(&mut cx, ctx, &[f.eleve_garde.0]).await?;
    let garde = lues
        .get(&f.eleve_garde.0)
        .ok_or(Erreur::Introuvable { entite: "élève" })?;
    let a_faire = suite(&f, garde, &[])
        .into_iter()
        .filter(|s| s.ton == "attention")
        .map(|s| s.texte)
        .chain(f.avertissements.iter().map(|a| a.message.clone()))
        .collect();
    drop(cx);
    let mut e = ecran_doublons(pool, ctx, vue).await?;
    e.fait = Some(format!(
        "{} n'a plus qu'une fiche{}.",
        garde.nom_affiche(),
        garde
            .matricule
            .as_ref()
            .map_or_else(String::new, |m| format!(", au matricule {m}"))
    ));
    e.a_faire = a_faire;
    Ok(e)
}

/// « Ce sont deux enfants » : la paire ne revient plus.
pub async fn separer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeDoublons,
    eleves: [EleveId; 2],
) -> Result<EcranDoublons, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(PERMISSION)?;
    let paire = sqlx::query_scalar!(
        "SELECT id FROM doublon_potentiel
          WHERE eleve_a_id = least($1::uuid, $2) AND eleve_b_id = greatest($1::uuid, $2)
            AND ecole_id = $3 AND deleted_at IS NULL",
        eleves[0].0,
        eleves[1].0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "doublon" })?;
    drop(cx);
    ecarter_doublon(pool, ctx, paire.into()).await?;
    let mut e = ecran_doublons(pool, ctx, vue).await?;
    e.fait =
        Some("C'est noté : deux enfants différents. Ces fiches ne seront plus proposées.".into());
    Ok(e)
}
