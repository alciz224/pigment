//! « L'école » (B34, D-093) : son nom, où elle est, ses cycles et ses salles.

use std::collections::{BTreeMap, HashSet};

use domaine::enums::{StatutJuridique, TypeEnseignement, TypeSalle};
use domaine::id::SalleId;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::classes::{Renvoi, TYPES_SALLE, enumerer, pluriel, salle_fr};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::contexte::Contexte;
use crate::etablissement::structure::{
    self, DemandeEcole, DemandeSalle, ajouter_cycles, corriger_ecole, creer_salles, modifier_salle,
    situer_ecole,
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Identite {
    pub nom: String,
    pub statut: StatutJuridique,
    pub enseignement: TypeEnseignement,
    /// « École privée · enseignement général · code 1234 ».
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix<T> {
    pub valeur: T,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Quartier {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Commune {
    pub libelle: String,
    pub quartiers: Vec<Quartier>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Region {
    pub libelle: String,
    pub communes: Vec<Commune>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CycleLigne {
    pub cycle: String,
    pub libelle: String,
    pub offert: bool,
    /// « De la 7e année à la 10e année · 12 classes, 640 élèves en 2026-2027 ».
    pub detail: String,
    /// Offert sans périodes cette année.
    pub a_faire: Option<Renvoi>,
    /// Pourquoi il ne se retire pas maintenant ; vide : il se retire.
    pub retenu: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SalleLigne {
    pub salle: SalleId,
    pub version: i64,
    pub nom: String,
    /// « 50 places · plusieurs classes à la fois ».
    pub detail: String,
    /// « 6e A et 7e B », « 12 cours par semaine », « Libre ».
    pub usage: String,
    pub a_savoir: Vec<String>,
    pub retenue: Option<String>,
    pub type_salle: TypeSalle,
    pub capacite: Option<i16>,
    pub partageable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeSalles {
    pub titre: String,
    pub type_salle: TypeSalle,
    pub salles: Vec<SalleLigne>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TypeSalleChoix {
    pub type_salle: TypeSalle,
    pub libelle: &'static str,
    /// Un terrain de sport accueille d'ordinaire plusieurs classes **[HYPOTHÈSE]**.
    pub partageable: bool,
    /// Les prochains noms libres.
    pub noms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranEcole {
    pub titre: &'static str,
    pub resume: String,
    pub version: i64,
    pub identite: Identite,
    /// « Hamdallaye, Ratoma, Conakry ».
    pub lieu: Option<String>,
    /// La localité choisie, pour la retrouver dans la liste.
    pub localite: Option<String>,
    pub peut_situer: bool,
    pub statuts: Vec<Choix<StatutJuridique>>,
    pub enseignements: Vec<Choix<TypeEnseignement>>,
    /// Ce que changer le nom change.
    pub nom_a_savoir: &'static str,
    pub regions: Vec<Region>,
    pub cycles: Vec<CycleLigne>,
    pub peut_salles: bool,
    pub salles: Vec<GroupeSalles>,
    pub rien_salles: Option<&'static str>,
    pub types_salle: Vec<TypeSalleChoix>,
    pub fait: Option<String>,
    pub ensuite: Option<Renvoi>,
}

/// Combien de salles s'ajoutent d'un coup.
const NOMS_PROPOSES: usize = 20;

/// « Salle 2 » avant « Salle 10 ».
fn cle_naturelle(nom: &str) -> (String, u64, String) {
    let bas = nom.to_lowercase();
    let texte: String = bas.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let chiffres: String = bas[texte.len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let suite = bas[texte.len() + chiffres.len()..].to_owned();
    (texte, chiffres.parse().unwrap_or(0), suite)
}

fn noms_libres(t: TypeSalle, pris: &HashSet<String>) -> Vec<String> {
    (1..)
        .map(|n| match (t, n) {
            (TypeSalle::Ordinaire, n) => format!("Salle {n}"),
            (t, 1) => salle_fr(t).to_owned(),
            (t, n) => format!("{} {n}", salle_fr(t)),
        })
        .filter(|nom| !pris.contains(&nom.to_lowercase()))
        .take(NOMS_PROPOSES)
        .collect()
}

fn groupe_fr(t: TypeSalle, n: usize) -> String {
    let (un, plusieurs) = match t {
        TypeSalle::Ordinaire => ("salle de classe", "salles de classe"),
        TypeSalle::Informatique => ("salle informatique", "salles informatiques"),
        TypeSalle::Laboratoire => ("laboratoire", "laboratoires"),
        TypeSalle::Sport => ("terrain de sport", "terrains de sport"),
        TypeSalle::Bibliotheque => ("bibliothèque", "bibliothèques"),
        TypeSalle::Autre => ("autre salle", "autres salles"),
    };
    pluriel(n as i64, un, plusieurs)
}

/// Quartier, commune, préfecture, région : un nom répété (Conakry, Boké) ne se dit qu'une fois.
fn lieu_fr(noms: [&str; 4]) -> String {
    let mut dits: Vec<&str> = Vec::new();
    for n in noms {
        if !dits.contains(&n) {
            dits.push(n);
        }
    }
    dits.join(", ")
}

async fn lire_regions(cx: &mut PgConnection) -> Result<Vec<Region>, Erreur> {
    let mut regions: Vec<Region> = Vec::new();
    for l in sqlx::query!(
        "SELECT r.libelle AS region, c.libelle AS commune, l.code, l.libelle
           FROM localite l
           JOIN commune c ON c.id = l.commune_id
           JOIN prefecture p ON p.id = c.prefecture_id
           JOIN region r ON r.id = p.region_id
          WHERE l.actif AND l.deleted_at IS NULL
          ORDER BY r.libelle, c.libelle, c.id, l.libelle"
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if regions.last().is_none_or(|r| r.libelle != l.region) {
            regions.push(Region {
                libelle: l.region,
                communes: Vec::new(),
            });
        }
        if let Some(r) = regions.last_mut() {
            if r.communes.last().is_none_or(|c| c.libelle != l.commune) {
                r.communes.push(Commune {
                    libelle: l.commune,
                    quartiers: Vec::new(),
                });
            }
            if let Some(c) = r.communes.last_mut() {
                c.quartiers.push(Quartier {
                    code: l.code,
                    libelle: l.libelle,
                });
            }
        }
    }
    Ok(regions)
}

/// « Petite section à Grande section ».
pub(super) fn etendue(premier: Option<String>, dernier: Option<String>) -> Option<String> {
    match (premier, dernier) {
        (Some(p), Some(d)) if p != d => Some(format!("{p} à {d}")),
        (p, _) => p,
    }
}

pub(super) fn statuts() -> Vec<Choix<StatutJuridique>> {
    vec![
        Choix {
            valeur: StatutJuridique::Public,
            libelle: "Publique",
        },
        Choix {
            valeur: StatutJuridique::Prive,
            libelle: "Privée",
        },
    ]
}

pub(super) fn enseignements() -> Vec<Choix<TypeEnseignement>> {
    vec![
        Choix {
            valeur: TypeEnseignement::General,
            libelle: "Général",
        },
        Choix {
            valeur: TypeEnseignement::FrancoArabe,
            libelle: "Franco-arabe",
        },
    ]
}

async fn lire_cycles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Option<&(Uuid, String)>,
) -> Result<Vec<CycleLigne>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT c.code, c.libelle, (o.id IS NOT NULL) AS "offert!",
                  (SELECT n.libelle FROM niveau n WHERE n.cycle_id = c.id AND n.actif AND n.deleted_at IS NULL
                    ORDER BY n.ordre LIMIT 1) AS premier,
                  (SELECT n.libelle FROM niveau n WHERE n.cycle_id = c.id AND n.actif AND n.deleted_at IS NULL
                    ORDER BY n.ordre DESC LIMIT 1) AS dernier,
                  EXISTS (SELECT 1 FROM calendrier k WHERE k.annee_scolaire_id = $2
                             AND k.cycle_id = c.id AND k.deleted_at IS NULL) AS "periodes!",
                  (SELECT count(*) FROM classe k WHERE k.annee_scolaire_id = $2
                      AND k.cycle_id = c.id AND k.deleted_at IS NULL) AS "classes!",
                  (SELECT count(*) FROM inscription i WHERE i.annee_scolaire_id = $2
                      AND i.cycle_id = c.id AND i.statut = 'inscrit' AND i.deleted_at IS NULL) AS "eleves!",
                  ARRAY(SELECT a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
                         WHERE s.ecole_id = $1 AND s.deleted_at IS NULL AND s.statut <> 'cloturee'
                           AND (EXISTS (SELECT 1 FROM calendrier k WHERE k.annee_scolaire_id = s.id
                                           AND k.cycle_id = c.id AND k.deleted_at IS NULL)
                                OR EXISTS (SELECT 1 FROM programme p WHERE p.annee_scolaire_id = s.id
                                              AND p.cycle_id = c.id AND p.deleted_at IS NULL))
                         ORDER BY s.date_debut) AS "organise!",
                  ARRAY(SELECT a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
                         WHERE s.ecole_id = $1 AND s.deleted_at IS NULL AND s.statut <> 'cloturee'
                           AND EXISTS (SELECT 1 FROM inscription i WHERE i.annee_scolaire_id = s.id
                                          AND i.cycle_id = c.id AND i.deleted_at IS NULL)
                         ORDER BY s.date_debut) AS "inscrits!"
             FROM cycle c
             LEFT JOIN ecole_cycle o ON o.cycle_id = c.id AND o.ecole_id = $1 AND o.deleted_at IS NULL
            WHERE c.deleted_at IS NULL AND (c.actif OR o.id IS NOT NULL)
            ORDER BY c.ordre"#,
        ctx.ecole_id.0,
        annee.map(|a| a.0)
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|c| {
            let mut detail = Vec::new();
            detail.extend(etendue(c.premier, c.dernier));
            if let Some((_, an)) = annee.filter(|_| c.offert && (c.classes > 0 || c.eleves > 0)) {
                detail.push(format!(
                    "{}, {} en {an}",
                    pluriel(c.classes, "classe", "classes"),
                    pluriel(c.eleves, "élève", "élèves")
                ));
            }
            CycleLigne {
                a_faire: annee
                    .filter(|_| c.offert && !c.periodes)
                    .map(|(_, an)| Renvoi {
                        phrase: format!("Pas encore de périodes en {an}."),
                        ecran: "reglages.annee",
                        bouton: "Poser ses périodes",
                    }),
                retenu: if !c.offert {
                    None
                } else if !c.inscrits.is_empty() {
                    Some(format!(
                        "Des élèves y sont inscrits en {}.",
                        enumerer(&c.inscrits)
                    ))
                } else if !c.organise.is_empty() {
                    Some(format!(
                        "Il a des périodes ou un programme en {}.",
                        enumerer(&c.organise)
                    ))
                } else {
                    None
                },
                cycle: c.code,
                libelle: c.libelle,
                offert: c.offert,
                detail: detail.join(" · "),
            }
        })
        .collect())
}

async fn lire_salles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Option<Uuid>,
) -> Result<Vec<GroupeSalles>, Erreur> {
    let mut salles = sqlx::query!(
        r#"SELECT s.id, s.version, s.nom, s.capacite, s.type AS genre, s.partageable,
                  -- Les mêmes raisons que `salle_controler_retrait`, hors classes.
                  (EXISTS (SELECT 1 FROM seance x
                             JOIN version_emploi_du_temps v ON v.id = x.version_id
                             JOIN annee_scolaire a ON a.id = v.annee_scolaire_id
                            WHERE x.salle_id = s.id AND x.deleted_at IS NULL AND v.deleted_at IS NULL
                              AND a.statut <> 'cloturee'
                              AND (v.statut <> 'remplacee' OR v.date_fin >= current_date))
                   OR EXISTS (SELECT 1 FROM modification_seance m
                                JOIN annee_scolaire a ON a.id = m.annee_scolaire_id
                               WHERE m.salle_id = s.id AND m.deleted_at IS NULL
                                 AND a.statut <> 'cloturee'
                                 AND coalesce(m.nouvelle_date, m.date) >= current_date)) AS "cours!"
             FROM salle s WHERE s.ecole_id = $1 AND s.deleted_at IS NULL"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    salles.sort_by_cached_key(|s| (cle_naturelle(&s.nom), s.id));
    let classes = sqlx::query!(
        r#"SELECT c.salle_id AS "salle!", c.nom, a.libelle AS annee, c.annee_scolaire_id AS an,
                  (SELECT count(*) FROM inscription i WHERE i.classe_id = c.id
                      AND i.statut = 'inscrit' AND i.deleted_at IS NULL) AS "eleves!"
             FROM classe c
             JOIN annee_scolaire s ON s.id = c.annee_scolaire_id
             JOIN annee a ON a.id = s.annee_id
            WHERE c.ecole_id = $1 AND c.salle_id IS NOT NULL AND c.deleted_at IS NULL
              AND s.statut <> 'cloturee'
            ORDER BY lower(c.nom), s.date_debut"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    // Ce que l'emploi du temps publié y met, salle de la classe comprise.
    let cours: BTreeMap<Uuid, i64> = sqlx::query!(
        r#"SELECT coalesce(s.salle_id, c.salle_id) AS "salle!", count(*) AS "n!"
             FROM version_emploi_du_temps v
             JOIN seance s ON s.version_id = v.id AND s.deleted_at IS NULL
             JOIN classe c ON c.id = s.classe_id
            WHERE v.ecole_id = $1 AND v.annee_scolaire_id = $2 AND v.statut = 'publiee'
              AND v.deleted_at IS NULL AND coalesce(s.salle_id, c.salle_id) IS NOT NULL
            GROUP BY 1"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.salle, r.n))
    .collect();
    // Deux classes au même moment dans une salle qui n'en accueille qu'une : possible après un
    // changement de salle ou de réglage. On le dit, on ne refuse rien.
    let ensemble = sqlx::query!(
        r#"WITH x AS (
               SELECT s.id, s.jour, s.heure_debut, s.heure_fin, c.nom, s.classe_id,
                      coalesce(s.salle_id, c.salle_id) AS salle
                 FROM version_emploi_du_temps v
                 JOIN seance s ON s.version_id = v.id AND s.deleted_at IS NULL
                 JOIN classe c ON c.id = s.classe_id
                WHERE v.ecole_id = $1 AND v.annee_scolaire_id = $2 AND v.statut = 'publiee'
                  AND v.deleted_at IS NULL)
           SELECT DISTINCT ON (a.salle) a.salle AS "salle!", a.nom AS un, b.nom AS deux
             FROM x a
             JOIN x b ON b.salle = a.salle AND b.jour = a.jour AND a.nom < b.nom
                     AND a.heure_debut < b.heure_fin AND b.heure_debut < a.heure_fin
             JOIN salle s ON s.id = a.salle AND NOT s.partageable
            ORDER BY a.salle, a.nom, b.nom"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut lignes = Vec::with_capacity(salles.len());
    for s in salles {
        let type_salle: TypeSalle = s.genre.parse()?;
        let siennes: Vec<_> = classes.iter().filter(|c| c.salle == s.id).collect();
        let mut noms: Vec<String> = Vec::new();
        for c in &siennes {
            if !noms.contains(&c.nom) {
                noms.push(c.nom.clone());
            }
        }
        let n = cours.get(&s.id).copied().unwrap_or(0);
        let mut detail = Vec::new();
        detail.extend(s.capacite.map(|c| pluriel(i64::from(c), "place", "places")));
        if s.partageable {
            detail.push("plusieurs classes à la fois".into());
        }
        let trop: Vec<String> = siennes
            .iter()
            .filter(|c| Some(c.an) == annee)
            .filter(|c| s.capacite.is_some_and(|p| c.eleves > i64::from(p)))
            .map(|c| format!("{} ({})", c.nom, c.eleves))
            .collect();
        let mut a_savoir = Vec::new();
        // Deux classes dans une salle : double vacation, ou erreur (remarque du 28/12, D-093).
        let n_classes = siennes.iter().filter(|c| Some(c.an) == annee).count();
        if n_classes > 1 && !s.partageable && !ensemble.iter().any(|e| e.salle == s.id) {
            a_savoir.push(format!(
                "{n_classes} classes ont cette salle : à des heures différentes, ou à corriger."
            ));
        }
        if !trop.is_empty() {
            a_savoir.push(format!(
                "Plus d'élèves que de places : {}.",
                enumerer(&trop)
            ));
        }
        a_savoir.extend(ensemble.iter().filter(|e| e.salle == s.id).map(|e| {
            format!(
                "{} et {} y ont cours en même temps dans l'emploi du temps.",
                e.un, e.deux
            )
        }));
        lignes.push(SalleLigne {
            salle: s.id.into(),
            version: s.version,
            nom: s.nom,
            detail: detail.join(" · "),
            usage: match (noms.is_empty(), n) {
                (false, _) => enumerer(&noms),
                (true, 0) if s.cours => "Utilisée par l'emploi du temps".into(),
                (true, 0) => "Libre".into(),
                (true, n) => pluriel(n, "cours par semaine", "cours par semaine"),
            },
            a_savoir,
            retenue: if !noms.is_empty() {
                Some(format!(
                    "Elle sert à {} : changer de salle d'abord.",
                    enumerer(&noms)
                ))
            } else if s.cours {
                Some("L'emploi du temps y met des cours : les changer de salle d'abord.".into())
            } else {
                None
            },
            type_salle,
            capacite: s.capacite,
            partageable: s.partageable,
        });
    }
    Ok(TYPES_SALLE
        .into_iter()
        .filter_map(|t| {
            let siennes: Vec<SalleLigne> = lignes
                .iter()
                .filter(|l| l.type_salle == t)
                .cloned()
                .collect();
            (!siennes.is_empty()).then(|| GroupeSalles {
                titre: groupe_fr(t, siennes.len()),
                type_salle: t,
                salles: siennes,
            })
        })
        .collect())
}

pub async fn ecran_ecole(pool: &PgPool, ctx: &Contexte) -> Result<EcranEcole, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let peut_situer = d.exiger("ecole.situer").is_ok();
    let peut_salles = d.exiger("classe.gerer").is_ok();
    if !peut_situer {
        d.exiger("classe.gerer")?;
    }
    let annee = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|(id, libelle, _)| (id.0, libelle));
    let e = sqlx::query!(
        r#"SELECT e.version, e.nom, e.statut_juridique, e.type_enseignement, e.code_officiel,
                  l.code AS "localite?", l.libelle AS "quartier?", c.libelle AS "commune?",
                  p.libelle AS "prefecture?", r.libelle AS "region?"
             FROM ecole e
             LEFT JOIN localite l ON l.id = e.localite_id
             LEFT JOIN commune c ON c.id = l.commune_id
             LEFT JOIN prefecture p ON p.id = c.prefecture_id
             LEFT JOIN region r ON r.id = p.region_id
            WHERE e.id = $1"#,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let statut: StatutJuridique = e.statut_juridique.parse()?;
    let enseignement: TypeEnseignement = e.type_enseignement.parse()?;
    let mut detail = vec![
        match statut {
            StatutJuridique::Public => "École publique",
            StatutJuridique::Prive => "École privée",
        }
        .to_owned(),
        match enseignement {
            TypeEnseignement::General => "enseignement général",
            TypeEnseignement::FrancoArabe => "enseignement franco-arabe",
        }
        .to_owned(),
    ];
    detail.extend(e.code_officiel.map(|c| format!("code {c}")));
    let lieu = match (&e.quartier, &e.commune, &e.prefecture, &e.region) {
        (Some(q), Some(c), Some(p), Some(r)) => Some(lieu_fr([q, c, p, r])),
        _ => None,
    };
    let regions = if peut_situer {
        lire_regions(&mut cx).await?
    } else {
        Vec::new()
    };
    let cycles = lire_cycles(&mut cx, ctx, annee.as_ref()).await?;
    let salles = lire_salles(&mut cx, ctx, annee.as_ref().map(|a| a.0)).await?;
    let pris: HashSet<String> = salles
        .iter()
        .flat_map(|g| &g.salles)
        .map(|s| s.nom.to_lowercase())
        .collect();
    let offerts = cycles.iter().filter(|c| c.offert).count() as i64;
    Ok(EcranEcole {
        titre: "L'école",
        resume: format!(
            "{} · {}",
            pluriel(offerts, "cycle", "cycles"),
            pluriel(pris.len() as i64, "salle", "salles")
        ),
        version: e.version,
        identite: Identite {
            nom: e.nom,
            statut,
            enseignement,
            detail: detail.join(" · "),
        },
        lieu,
        localite: e.localite,
        peut_situer,
        statuts: statuts(),
        enseignements: enseignements(),
        nom_a_savoir: "Le nom paraît sur les bulletins, les reçus et les messages, même réimprimés. Les numéros de reçu déjà donnés ne changent pas.",
        regions,
        cycles,
        peut_salles,
        rien_salles: pris.is_empty().then_some(
            "Aucune salle pour l'instant. Elles sont utiles pour les classes et l'emploi du temps.",
        ),
        salles,
        types_salle: if peut_salles {
            TYPES_SALLE
                .into_iter()
                .map(|t| TypeSalleChoix {
                    type_salle: t,
                    libelle: salle_fr(t),
                    partageable: t == TypeSalle::Sport,
                    noms: noms_libres(t, &pris),
                })
                .collect()
        } else {
            Vec::new()
        },
        fait: None,
        ensuite: None,
    })
}

// --- Actions : chacune rend l'écran relu --------------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    fait: String,
    ensuite: Option<Renvoi>,
) -> Result<EcranEcole, Erreur> {
    let mut e = ecran_ecole(pool, ctx).await?;
    e.fait = Some(fait);
    e.ensuite = ensuite;
    Ok(e)
}

pub async fn corriger(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeEcole,
    version: i64,
) -> Result<EcranEcole, Erreur> {
    corriger_ecole(pool, ctx, d, version).await?;
    relu(pool, ctx, "C'est corrigé.".into(), None).await
}

pub async fn situer(
    pool: &PgPool,
    ctx: &Contexte,
    localite: Option<&str>,
    version: i64,
) -> Result<EcranEcole, Erreur> {
    situer_ecole(pool, ctx, localite, version).await?;
    relu(pool, ctx, "Le lieu est enregistré.".into(), None).await
}

pub async fn ajouter_cycle(
    pool: &PgPool,
    ctx: &Contexte,
    cycle: &str,
) -> Result<EcranEcole, Erreur> {
    ajouter_cycles(pool, ctx, &[cycle.to_owned()]).await?;
    let mut e = relu(pool, ctx, String::new(), None).await?;
    let c = e.cycles.iter().find(|c| c.cycle == cycle);
    e.fait = c.map(|c| format!("{} : l'école le propose.", c.libelle));
    e.ensuite = c.and_then(|c| c.a_faire.clone());
    Ok(e)
}

pub async fn retirer_cycle(
    pool: &PgPool,
    ctx: &Contexte,
    cycle: &str,
) -> Result<EcranEcole, Erreur> {
    structure::retirer_cycle(pool, ctx, cycle).await?;
    let mut e = relu(pool, ctx, String::new(), None).await?;
    let c = e.cycles.iter().find(|c| c.cycle == cycle);
    e.fait = Some(match c {
        Some(c) => format!("{} : l'école ne le propose plus.", c.libelle),
        None => "Cycle retiré.".into(),
    });
    Ok(e)
}

pub async fn ajouter_salles(
    pool: &PgPool,
    ctx: &Contexte,
    demandes: &[DemandeSalle],
) -> Result<EcranEcole, Erreur> {
    let n = creer_salles(pool, ctx, demandes).await?.len() as i64;
    let ordinaires = demandes
        .iter()
        .any(|d| d.type_salle == TypeSalle::Ordinaire);
    relu(
        pool,
        ctx,
        format!("{}.", pluriel(n, "salle ajoutée", "salles ajoutées")),
        ordinaires.then(|| Renvoi {
            phrase: "Dire quelle classe y va.".into(),
            ecran: "reglages.classes",
            bouton: "Voir les classes",
        }),
    )
    .await
}

pub async fn changer_salle(
    pool: &PgPool,
    ctx: &Contexte,
    salle: SalleId,
    version: i64,
    d: &DemandeSalle,
) -> Result<EcranEcole, Erreur> {
    modifier_salle(pool, ctx, salle, version, d).await?;
    relu(
        pool,
        ctx,
        format!("{} est enregistrée.", d.nom.trim()),
        None,
    )
    .await
}

pub async fn retirer_salle(
    pool: &PgPool,
    ctx: &Contexte,
    salle: SalleId,
    version: i64,
) -> Result<EcranEcole, Erreur> {
    structure::retirer_salle(pool, ctx, salle, version).await?;
    relu(pool, ctx, "Salle retirée.".into(), None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_et_ordre() {
        let mut noms = vec!["Salle 10", "salle 2", "Labo", "Salle 2 bis", "Salle"];
        noms.sort_by_cached_key(|n| cle_naturelle(n));
        assert_eq!(
            noms,
            ["Labo", "Salle", "salle 2", "Salle 2 bis", "Salle 10"]
        );
        let pris = HashSet::from(["salle 2".to_owned(), "laboratoire".to_owned()]);
        assert_eq!(
            noms_libres(TypeSalle::Ordinaire, &pris)[..2],
            ["Salle 1", "Salle 3"]
        );
        assert_eq!(
            noms_libres(TypeSalle::Laboratoire, &pris)[0],
            "Laboratoire 2"
        );
        assert_eq!(noms_libres(TypeSalle::Autre, &pris).len(), NOMS_PROPOSES);
    }

    #[test]
    fn un_lieu_ne_se_repete_pas() {
        assert_eq!(
            lieu_fr(["Hamdallaye", "Ratoma", "Conakry", "Conakry"]),
            "Hamdallaye, Ratoma, Conakry"
        );
        assert_eq!(
            lieu_fr(["Boffa-Centre", "Boffa", "Boffa", "Boké"]),
            "Boffa-Centre, Boffa, Boké"
        );
    }
}
