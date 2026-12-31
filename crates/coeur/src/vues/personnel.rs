//! « Personnel » (B35, D-094) : une ligne par personne, qu'elle ait une fiche d'enseignant, un
//! compte, ou les deux. L'écran montre ce qu'elle fait, ce qu'elle enseigne, si elle se connecte,
//! et ce que la personne connectée peut changer. Les règles sont dans `acces::personnel`.

use std::collections::{BTreeMap, BTreeSet};

use domaine::droits::{Cible, peut_affecter};
use domaine::enums::{ModeAcces, PorteeRole, Sexe};
use domaine::id::{EnseignantId, UtilisateurId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::classes::{Renvoi, enumerer, pluriel};
use super::liste::{EtatLigne, PAR_PAGE};
use super::{nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::affectations::CibleAffectation;
use crate::acces::droits::{self, Droits};
use crate::acces::personnel::{
    self, Ajout, CodeRemis, DemandeCorriger, DemandePersonne, ENSEIGNANT, Personne,
};
use crate::accueil::{annee_de_travail, nombre};
use crate::contexte::Contexte;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Groupe {
    #[default]
    Tous,
    Enseignants,
    Autres,
    SansCompte,
    AActiver,
    Partis,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filtres {
    #[serde(default)]
    pub texte: Option<String>,
    #[serde(default)]
    pub groupe: Option<Groupe>,
    #[serde(default)]
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Carte {
    pub groupe: Groupe,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

/// Un rôle que la personne connectée peut donner.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RoleAuChoix {
    pub cible: CibleAffectation,
    pub libelle: String,
    /// « Élèves, inscriptions, parents ».
    pub detail: &'static str,
    /// Peut être noté sans compte.
    pub sans_compte: bool,
}

/// Ce que l'on peut faire sur cette ligne.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Peut {
    pub corriger: bool,
    pub roles: bool,
    pub ouvrir_compte: bool,
    pub code: bool,
    pub partir: bool,
    pub revenir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LignePersonne {
    /// Pour agir (jamais montrés).
    pub compte: Option<UtilisateurId>,
    pub enseignant: Option<EnseignantId>,
    pub version_fiche: Option<i64>,
    pub version_compte: Option<i64>,
    pub roles: Vec<CibleAffectation>,
    pub nom_affiche: String,
    pub nom: String,
    pub prenom: String,
    pub sexe: Option<Sexe>,
    pub telephone: Option<String>,
    pub matricule: Option<String>,
    /// Avec quoi elle se connecte.
    pub identifiant: Option<String>,
    /// « Enseignante · Secrétaire ».
    pub fait_quoi: String,
    /// « Maître de CM2 A », « Mathématiques · 7e A et 7e B ».
    pub cours: Option<String>,
    pub etat: Option<EtatLigne>,
    pub parti: bool,
    /// Ce qui restera à confier si elle part.
    pub a_confier: Option<String>,
    pub peut: Peut,
    /// Pourquoi on ne change pas ses droits.
    pub bloque: Option<&'static str>,
}

/// Le code, montré une seule fois.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Remise {
    pub nom_affiche: String,
    pub identifiant: String,
    /// « AB12 CD34 ».
    pub code: String,
    pub phrase: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranPersonnel {
    pub titre: &'static str,
    pub resume: String,
    pub cartes: Vec<Carte>,
    pub lignes: Vec<LignePersonne>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    /// Les rôles à donner ; vide : on ne peut ajouter personne.
    pub roles: Vec<RoleAuChoix>,
    pub peut_comptes: bool,
    pub fait: Option<String>,
    pub ensuite: Option<Renvoi>,
    pub remise: Option<Remise>,
}

pub(super) fn detail_role(code: &str) -> &'static str {
    match code {
        "directeur" => "Tout dans l'école",
        "censeur" => "Classes, emploi du temps, notes",
        "secretaire" => "Élèves, inscriptions, parents",
        "surveillant" => "Appel, absences, conduite",
        "administrateur" => "Comptes, rôles, postes",
        "comptable" => "Frais, paiements, caisse",
        "enseignant" => "Ses classes, ses notes, son appel",
        _ => "",
    }
}

pub(crate) fn code_lisible(code: &str) -> String {
    code.chars()
        .collect::<Vec<_>>()
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

struct Brute {
    compte: Option<Uuid>,
    fiche: Option<Uuid>,
    version_fiche: Option<i64>,
    version_compte: Option<i64>,
    nom: String,
    prenom: String,
    sexe: Option<Sexe>,
    telephone: Option<String>,
    matricule: Option<String>,
    identifiant: Option<String>,
    fiche_active: bool,
    compte_actif: bool,
    a_activer: bool,
    verifie: bool,
    roles: Vec<CibleAffectation>,
}

impl Brute {
    fn partie(&self) -> bool {
        self.roles.is_empty() && !self.fiche_active
    }
    fn enseigne(&self) -> bool {
        self.fiche_active
            || self
                .roles
                .iter()
                .any(|r| matches!(r, CibleAffectation::Role(c) if c == ENSEIGNANT))
    }
}

async fn lire(cx: &mut PgConnection, ctx: &Contexte, d: &Droits) -> Result<Vec<Brute>, Erreur> {
    let p = d.permissions();
    let (fiches, comptes) = (
        p.contains("enseignant.gerer"),
        p.contains("utilisateur.affecter"),
    );
    if !fiches && !comptes {
        return Err(Erreur::interdit("enseignant.gerer"));
    }
    let mut roles: BTreeMap<Uuid, Vec<CibleAffectation>> = BTreeMap::new();
    let tenus = sqlx::query!(
        r#"SELECT a.utilisateur_id, r.code AS "role?", f.code AS "fonction?"
             FROM affectation a
             LEFT JOIN role r ON r.id = a.role_id
             LEFT JOIN fonction f ON f.id = a.fonction_id AND f.actif AND f.deleted_at IS NULL
            WHERE a.ecole_id = $1 AND a.actif AND a.deleted_at IS NULL
              AND a.date_debut <= current_date AND (a.date_fin IS NULL OR a.date_fin > current_date)
            ORDER BY r.code IS NULL, r.code, f.code"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    for t in tenus {
        let cible = match (t.role, t.fonction) {
            (Some(r), _) => CibleAffectation::Role(r),
            (None, Some(f)) => CibleAffectation::Fonction(f),
            (None, None) => continue,
        };
        roles.entry(t.utilisateur_id).or_default().push(cible);
    }
    // Une personne : sa fiche et son compte réunis.
    let lignes = sqlx::query!(
        r#"WITH u AS (
               SELECT * FROM utilisateur x
                WHERE x.deleted_at IS NULL
                  AND EXISTS (SELECT 1 FROM affectation a WHERE a.utilisateur_id = x.id
                                 AND a.ecole_id = $1 AND a.deleted_at IS NULL)
           ), e AS (
               SELECT * FROM enseignant WHERE ecole_id = $1 AND deleted_at IS NULL
           )
           SELECT u.id AS "compte?", e.id AS "fiche?", e.version AS "version_fiche?",
                  u.version AS "version_compte?", coalesce(e.nom, u.nom) AS "nom!",
                  coalesce(e.prenom, u.prenom) AS "prenom!", e.sexe AS "sexe?",
                  e.telephone AS "telephone?", e.matricule AS "matricule?",
                  u.identifiant::text AS "identifiant?", coalesce(e.actif, false) AS "fiche_active!",
                  coalesce(u.actif, true) AS "compte_actif!",
                  coalesce(u.mot_de_passe_hash IS NULL AND u.id IS NOT NULL, false) AS "a_activer!",
                  coalesce(u.telephone_verifie OR u.email_verifie, false) AS "verifie!"
             FROM u FULL JOIN e ON e.utilisateur_id = u.id"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut v = Vec::with_capacity(lignes.len());
    for l in lignes {
        // Qui ne tient pas les comptes ne voit que les enseignants, et rien de leurs comptes.
        if l.fiche.is_none() && !comptes {
            continue;
        }
        v.push(Brute {
            roles: l
                .compte
                .and_then(|c| roles.get(&c).cloned())
                .unwrap_or_default(),
            compte: l.compte,
            fiche: l.fiche,
            version_fiche: l.version_fiche,
            version_compte: l.version_compte,
            nom: l.nom,
            prenom: l.prenom,
            sexe: l.sexe.as_deref().map(str::parse).transpose()?,
            telephone: l.telephone,
            matricule: l.matricule,
            identifiant: l.identifiant.filter(|_| comptes),
            fiche_active: l.fiche_active,
            compte_actif: l.compte_actif,
            a_activer: l.a_activer,
            verifie: l.verifie,
        });
    }
    v.sort_by_cached_key(|b| {
        (
            cle_de_comparaison(&format!("{} {}", b.nom, b.prenom)),
            b.fiche,
            b.compte,
        )
    });
    Ok(v)
}

/// Ce que chacun enseigne dans l'année de travail, et les classes à confier s'il part.
async fn cours(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<BTreeMap<Uuid, (String, String)>, Erreur> {
    let Some((annee, _, _)) = annee_de_travail(cx, ctx.ecole_id).await? else {
        return Ok(BTreeMap::new());
    };
    let lignes = sqlx::query!(
        r#"SELECT x.enseignant AS "enseignant!", c.nom AS classe, x.matiere,
                  (c.maitre_unique AND c.titulaire_id = x.enseignant) AS "maitre!"
             FROM (SELECT a.enseignant_id AS enseignant, a.classe_id, m.libelle AS matiere
                     FROM attribution a JOIN programme p ON p.id = a.programme_id
                     JOIN matiere m ON m.id = p.matiere_id
                    WHERE a.annee_scolaire_id = $1 AND a.deleted_at IS NULL
                    UNION
                   SELECT titulaire_id, id, NULL FROM classe
                    WHERE annee_scolaire_id = $1 AND maitre_unique AND titulaire_id IS NOT NULL
                      AND deleted_at IS NULL) x
             JOIN classe c ON c.id = x.classe_id AND c.deleted_at IS NULL
             JOIN niveau n ON n.id = c.niveau_id JOIN cycle cy ON cy.id = c.cycle_id
            ORDER BY cy.ordre, n.ordre, c.nom, x.matiere"#,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    #[derive(Default)]
    struct Siens {
        maitre: Vec<String>,
        classes: Vec<String>,
        matieres: BTreeSet<String>,
    }
    let mut par: BTreeMap<Uuid, Siens> = BTreeMap::new();
    for l in lignes {
        let s = par.entry(l.enseignant).or_default();
        let liste = if l.maitre {
            &mut s.maitre
        } else {
            s.matieres.extend(l.matiere);
            &mut s.classes
        };
        if !liste.contains(&l.classe) {
            liste.push(l.classe);
        }
    }
    let courte = |noms: &[String]| match noms.len() {
        0..=4 => enumerer(noms),
        n => format!("{} et {} autres", noms[..3].join(", "), n - 3),
    };
    Ok(par
        .into_iter()
        .map(|(id, s)| {
            let mut phrases = Vec::new();
            if !s.maitre.is_empty() {
                phrases.push(format!("Classe confiée : {}", courte(&s.maitre)));
            }
            if !s.classes.is_empty() {
                let m: Vec<String> = s.matieres.into_iter().collect();
                let quoi = if m.len() > 2 {
                    pluriel(m.len() as i64, "matière", "matières")
                } else {
                    enumerer(&m)
                };
                phrases.push(format!("{quoi} · {}", courte(&s.classes)));
            }
            let toutes: Vec<String> = s.maitre.into_iter().chain(s.classes).collect();
            (id, (phrases.join(" ; "), courte(&toutes)))
        })
        .collect())
}

struct Suite {
    fait: Option<String>,
    ensuite: Option<Renvoi>,
    code: Option<CodeRemis>,
}

impl Suite {
    const RIEN: Suite = Suite {
        fait: None,
        ensuite: None,
        code: None,
    };
    fn dire(fait: impl Into<String>) -> Self {
        Suite {
            fait: Some(fait.into()),
            ..Self::RIEN
        }
    }
}

pub async fn ecran_personnel(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
) -> Result<EcranPersonnel, Erreur> {
    relire(pool, ctx, f, Suite::RIEN).await
}

async fn relire(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    suite: Suite,
) -> Result<EcranPersonnel, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let gens = lire(&mut cx, ctx, &d).await?;
    let cours = cours(&mut cx, ctx).await?;
    let noms_roles = sqlx::query!(
        r#"SELECT code AS "code!", libelle AS "libelle!", false AS "fonction!" FROM role
            WHERE deleted_at IS NULL
            UNION ALL
           SELECT code, libelle, true FROM fonction WHERE ecole_id = $1 AND deleted_at IS NULL"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    drop(cx);
    let libelle = |c: &CibleAffectation, sexe: Option<Sexe>| {
        let (code, fonction) = match c {
            CibleAffectation::Role(r) if r == ENSEIGNANT && sexe == Some(Sexe::Feminin) => {
                return "Enseignante".to_owned();
            }
            CibleAffectation::Role(r) => (r, false),
            CibleAffectation::Fonction(f) => (f, true),
        };
        noms_roles
            .iter()
            .find(|n| n.code == *code && n.fonction == fonction)
            .map_or_else(String::new, |n| n.libelle.clone())
    };
    let permissions = d.permissions();
    let fiches = permissions.contains("enseignant.gerer");
    let peut_comptes = permissions.contains("utilisateur.affecter");
    let donner = |c: &CibleAffectation, soi: bool| {
        peut_affecter(&d.catalogue, &d.situation, soi, c.pour_le_domaine()).is_ok()
    };

    // Les rôles à donner : ceux de l'école, dans l'ordre du quotidien, puis ses fonctions.
    let mut roles: Vec<RoleAuChoix> = Vec::new();
    for code in [
        ENSEIGNANT,
        "secretaire",
        "comptable",
        "surveillant",
        "censeur",
        "administrateur",
        "directeur",
    ]
    .into_iter()
    .chain(
        d.catalogue
            .roles
            .values()
            .filter(|r| r.portee == PorteeRole::Ecole && r.mode_acces == ModeAcces::Affectation)
            .map(|r| r.code.as_str()),
    ) {
        let cible = CibleAffectation::Role(code.into());
        let enseigne = code == ENSEIGNANT;
        let possible = if enseigne {
            fiches
        } else {
            peut_affecter(&d.catalogue, &d.situation, false, Cible::Role(code)).is_ok()
        };
        if possible && !roles.iter().any(|r| r.cible == cible) {
            roles.push(RoleAuChoix {
                libelle: libelle(&cible, None),
                detail: detail_role(code),
                sans_compte: enseigne,
                cible,
            });
        }
    }
    if peut_comptes {
        for code in d.situation.fonctions.keys() {
            let cible = CibleAffectation::Fonction(code.clone());
            roles.push(RoleAuChoix {
                libelle: libelle(&cible, None),
                detail: "Fonction de l'école",
                sans_compte: false,
                cible,
            });
        }
    }

    let groupe = f.groupe.unwrap_or_default();
    let cle = f
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let chiffres: String = f
        .texte
        .iter()
        .flat_map(|t| t.chars())
        .filter(char::is_ascii_digit)
        .collect();
    let brut = f.texte.as_deref().map(str::trim).unwrap_or("");
    let trouve = |b: &Brute| {
        let Some(cle) = &cle else { return true };
        let contient = |v: &Option<String>| {
            chiffres.len() >= 3 && v.as_deref().is_some_and(|v| v.contains(&chiffres))
        };
        cle_de_comparaison(&format!("{} {} {}", b.nom, b.prenom, b.nom)).contains(cle)
            || contient(&b.telephone)
            || contient(&b.identifiant)
            || b.matricule
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case(brut))
    };
    let dedans = |b: &Brute, g: Groupe| match g {
        Groupe::Tous => !b.partie(),
        Groupe::Enseignants => !b.partie() && b.enseigne(),
        Groupe::Autres => !b.partie() && !b.enseigne(),
        Groupe::SansCompte => !b.partie() && b.compte.is_none(),
        Groupe::AActiver => !b.partie() && b.a_activer,
        Groupe::Partis => b.partie(),
    };
    let trouves: Vec<&Brute> = gens.iter().filter(|b| trouve(b)).collect();
    let compter = |g: Groupe| trouves.iter().filter(|b| dedans(b, g)).count() as i64;
    let carte = |g: Groupe, titre, detail, ton| Carte {
        groupe: g,
        titre,
        nombre: nombre(compter(g)),
        detail,
        ton,
        actif: g == groupe,
    };
    let mut cartes = Vec::new();
    if peut_comptes {
        cartes.push(carte(Groupe::Tous, "Tous", "dans l'école", "neutre"));
    }
    cartes.push(carte(
        if peut_comptes {
            Groupe::Enseignants
        } else {
            Groupe::Tous
        },
        "Enseignants",
        "font cours",
        "neutre",
    ));
    if peut_comptes {
        cartes.push(carte(Groupe::Autres, "Bureau", "sans classe", "neutre"));
        cartes.push(carte(
            Groupe::SansCompte,
            "Sans compte",
            "sans connexion",
            "neutre",
        ));
        let n = compter(Groupe::AActiver);
        cartes.push(carte(
            Groupe::AActiver,
            "À activer",
            "code à utiliser",
            if n > 0 { "attention" } else { "bon" },
        ));
    }
    cartes.push(carte(Groupe::Partis, "Partis", "peuvent revenir", "neutre"));

    let choisis: Vec<&Brute> = trouves.into_iter().filter(|b| dedans(b, groupe)).collect();
    let total = choisis.len();
    let pages = total.div_ceil(PAR_PAGE).max(1);
    let page = f.page.unwrap_or(1).clamp(1, pages);
    let debut = (page - 1) * PAR_PAGE;
    let lignes: Vec<LignePersonne> = choisis
        .into_iter()
        .skip(debut)
        .take(PAR_PAGE)
        .map(|b| {
            let partie = b.partie();
            let soi = b.compte == Some(ctx.utilisateur_id.0);
            // Tous ses rôles sont à notre portée : on peut prendre la main sur son compte.
            let portee = b.roles.iter().all(|r| donner(r, soi));
            let siens = b.fiche.and_then(|e| cours.get(&e));
            let mut quoi: Vec<String> = b.roles.iter().map(|r| libelle(r, b.sexe)).collect();
            if quoi.is_empty() || (!peut_comptes && b.fiche_active) {
                quoi = vec![libelle(&CibleAffectation::Role(ENSEIGNANT.into()), b.sexe)];
            }
            let e = |texte: &str, ton| {
                Some(EtatLigne {
                    texte: texte.into(),
                    ton,
                })
            };
            let compte_gere = peut_comptes && b.compte.is_some();
            LignePersonne {
                compte: b.compte.map(UtilisateurId),
                enseignant: b.fiche.map(EnseignantId),
                version_fiche: b.version_fiche,
                version_compte: b.version_compte,
                roles: b.roles.clone(),
                nom_affiche: nom_affiche(&b.nom, &b.prenom, None),
                nom: b.nom.clone(),
                prenom: b.prenom.clone(),
                sexe: b.sexe,
                telephone: b.telephone.as_deref().map(telephone_affiche),
                matricule: b.matricule.clone(),
                identifiant: b.identifiant.as_deref().map(telephone_affiche),
                fait_quoi: if partie {
                    "Ne travaille plus ici".into()
                } else {
                    quoi.join(" · ")
                },
                cours: match siens {
                    Some((c, _)) if b.fiche_active => Some(c.clone()),
                    Some((_, c)) => Some(format!("À confier : {c}")),
                    None if b.fiche_active => Some("Aucun cours cette année".into()),
                    None => None,
                },
                etat: match () {
                    () if soi => e("Vous", "info"),
                    () if partie => None,
                    () if !b.compte_actif => e("Compte désactivé", "alerte"),
                    () if peut_comptes && b.a_activer => e("Code à utiliser", "attention"),
                    () if b.compte.is_none() => e("Sans compte", "neutre"),
                    () => None,
                },
                parti: partie,
                a_confier: siens.filter(|_| b.fiche_active).map(|(_, c)| {
                    format!("Ses cours resteront à confier à quelqu'un d'autre : {c}.")
                }),
                peut: Peut {
                    corriger: !partie
                        && ((fiches && b.fiche.is_some())
                            || (compte_gere && !b.verifie && (soi || portee))),
                    roles: compte_gere && !soi && !roles.is_empty(),
                    ouvrir_compte: peut_comptes && !partie && b.compte.is_none(),
                    code: compte_gere && !partie && !soi && portee && !b.verifie,
                    partir: !partie
                        && !soi
                        && (b.fiche.is_none() || fiches)
                        && (b.compte.is_none() || (peut_comptes && portee)),
                    revenir: partie
                        && fiches
                        && b.fiche.is_some()
                        && (b.compte.is_none() || peut_comptes),
                },
                bloque: if partie {
                    None
                } else if soi {
                    Some("Personne ne change ses propres rôles : un autre responsable le fait.")
                } else if compte_gere && !portee {
                    Some("Seul un directeur change le code ou le départ de cette personne.")
                } else {
                    None
                },
            }
        })
        .collect();

    let actifs = gens.iter().filter(|b| !b.partie()).count() as i64;
    let profs = gens.iter().filter(|b| !b.partie() && b.enseigne()).count() as i64;
    let resume = if peut_comptes {
        format!(
            "{} · {}",
            pluriel(actifs, "personne", "personnes"),
            pluriel(profs, "enseignant", "enseignants")
        )
    } else {
        pluriel(profs, "enseignant", "enseignants")
    };
    let filtre = groupe != Groupe::Tous || cle.is_some();
    Ok(EcranPersonnel {
        titre: "Personnel",
        resume,
        cartes,
        compte: match total {
            0 => String::new(),
            n => format!(
                "{} à {} sur {}",
                debut + 1,
                debut + lignes.len(),
                pluriel(n as i64, "personne", "personnes")
            ),
        },
        lignes,
        page,
        pages,
        vide: match (total, filtre) {
            (0, true) => Some("Personne ne correspond."),
            (0, false) => Some("Personne pour l'instant."),
            _ => None,
        },
        filtre,
        roles,
        peut_comptes,
        fait: suite.fait,
        ensuite: suite.ensuite,
        remise: suite.code.map(|c| Remise {
            nom_affiche: nom_affiche(&c.nom, &c.prenom, None),
            identifiant: telephone_affiche(&c.identifiant),
            code: code_lisible(&c.code),
            phrase: "À noter et à remettre en main propre : ce code ne sera plus montré. À la première connexion, choisir « J'ai un code », puis un mot de passe.",
        }),
    })
}

fn apres_ajout(qui: String, a: Ajout) -> Suite {
    Suite {
        fait: Some(if a.compte_connu {
            format!("{qui} se connecte avec son compte et son mot de passe habituels.")
        } else {
            format!("C'est fait pour {qui}.")
        }),
        ensuite: None,
        code: a.code,
    }
}

pub async fn ajouter(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    p: &DemandePersonne,
) -> Result<EcranPersonnel, Erreur> {
    let a = personnel::ajouter(pool, ctx, p).await?;
    let qui = nom_affiche(p.nom.trim(), p.prenom.trim(), None);
    let mut suite = apres_ajout(qui.clone(), a);
    if suite.code.is_none() && !p.compte {
        suite.fait = Some(format!("{qui} est dans la liste."));
    }
    if p.roles
        .iter()
        .any(|r| matches!(r, CibleAffectation::Role(c) if c == ENSEIGNANT))
    {
        suite.ensuite = Some(a_confier("Il reste à dire ses matières et ses classes."));
    }
    relire(pool, ctx, f, suite).await
}

fn a_confier(phrase: &str) -> Renvoi {
    Renvoi {
        phrase: phrase.into(),
        ecran: "edt.construire",
        bouton: "Confier des cours",
    }
}

pub async fn ouvrir_compte(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    fiche: EnseignantId,
    identifiant: &str,
    meme_compte: bool,
) -> Result<EcranPersonnel, Erreur> {
    let a = personnel::ouvrir_compte(pool, ctx, fiche, identifiant, meme_compte).await?;
    let u = sqlx::query!("SELECT nom, prenom FROM enseignant WHERE id = $1", fiche.0)
        .fetch_one(pool)
        .await?;
    let suite = apres_ajout(nom_affiche(&u.nom, &u.prenom, None), a);
    relire(pool, ctx, f, suite).await
}

pub async fn changer_roles(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    compte: UtilisateurId,
    avant: &[CibleAffectation],
    ajouter: &[CibleAffectation],
    retirer: &[CibleAffectation],
) -> Result<EcranPersonnel, Erreur> {
    personnel::changer_roles(pool, ctx, compte, avant, ajouter, retirer).await?;
    let mut suite = Suite::dire("C'est changé, dès maintenant.");
    let enseigne = |l: &[CibleAffectation]| {
        l.iter()
            .any(|r| matches!(r, CibleAffectation::Role(c) if c == ENSEIGNANT))
    };
    if enseigne(retirer) || enseigne(ajouter) {
        let fiche = sqlx::query_scalar!(
            "SELECT id FROM enseignant WHERE utilisateur_id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            compte.0,
            ctx.ecole_id.0
        )
        .fetch_optional(pool)
        .await?;
        suite.ensuite = if enseigne(ajouter) {
            Some(a_confier("Il reste à dire ses matières et ses classes."))
        } else {
            laisses(pool, ctx, fiche).await?
        };
    }
    relire(pool, ctx, f, suite).await
}

pub async fn nouveau_code(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    compte: UtilisateurId,
) -> Result<EcranPersonnel, Erreur> {
    let code = personnel::nouveau_code(pool, ctx, compte).await?;
    let suite = Suite {
        fait: Some("Nouveau code fait. L'ancien mot de passe ne marche plus.".into()),
        ensuite: None,
        code: Some(code),
    };
    relire(pool, ctx, f, suite).await
}

pub async fn corriger(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    qui: Personne,
    d: &DemandeCorriger,
) -> Result<EcranPersonnel, Erreur> {
    personnel::corriger(pool, ctx, qui, d).await?;
    relire(pool, ctx, f, Suite::dire("C'est corrigé.")).await
}

/// Les cours laissés par quelqu'un qui n'enseigne plus.
async fn laisses(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: Option<Uuid>,
) -> Result<Option<Renvoi>, Erreur> {
    let Some(fiche) = fiche else { return Ok(None) };
    let mut cx = pool.acquire().await?;
    Ok(cours(&mut cx, ctx)
        .await?
        .get(&fiche)
        .map(|(_, classes)| a_confier(&format!("Cours à confier : {classes}."))))
}

pub async fn partir(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    qui: Personne,
) -> Result<EcranPersonnel, Erreur> {
    personnel::partir(pool, ctx, qui).await?;
    let mut suite = Suite::dire("Son départ est noté.");
    suite.ensuite = laisses(pool, ctx, qui.enseignant.map(|e| e.0)).await?;
    relire(pool, ctx, f, suite).await
}

pub async fn revenir(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    qui: Personne,
) -> Result<EcranPersonnel, Erreur> {
    personnel::revenir(pool, ctx, qui).await?;
    let fait = Suite::dire("De retour dans l'école, comme enseignant.");
    relire(pool, ctx, f, fait).await
}

#[cfg(test)]
mod tests {
    use super::code_lisible;

    #[test]
    fn un_code_se_lit_en_deux_groupes() {
        assert_eq!(code_lisible("AB12CD34"), "AB12 CD34");
    }
}
