//! Calcul des droits d'une personne dans une école (référence § 10, « Calcul des
//! droits » ; D47, D48, D81, D83, D145). Repris de `server/core/droits.py` de
//! scolaire-guinee.
//!
//! Fonctions pures : le cœur lit les rôles, permissions, affectations et ajustements
//! dans la base, puis demande ici qui peut faire quoi.

use std::collections::{BTreeMap, BTreeSet};

use crate::enums::{ModeAcces, PorteeRole};

pub const DIRECTEUR: &str = "directeur";
pub const ADMINISTRATEUR: &str = "administrateur";
pub const ELEVE: &str = "eleve";
pub const PARENT: &str = "parent";
pub const PERMISSION_AFFECTER: &str = "utilisateur.affecter";
pub const PERMISSION_CONFIGURER: &str = "permission.configurer";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub code: String,
    pub portee: PorteeRole,
    pub verrouillee: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    pub code: String,
    pub portee: PorteeRole,
    pub mode_acces: ModeAcces,
}

/// Ce que la plateforme publie : rôles, permissions, droits par défaut de chaque rôle.
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    pub roles: BTreeMap<String, Role>,
    pub permissions: BTreeMap<String, Permission>,
    pub par_defaut: BTreeMap<String, BTreeSet<String>>,
}

impl Catalogue {
    pub fn permissions_ecole(&self) -> impl Iterator<Item = &String> {
        self.permissions
            .values()
            .filter(|p| p.portee == PorteeRole::Ecole)
            .map(|p| &p.code)
    }
}

/// Une affectation active : un rôle national ou une fonction de l'école (D35, D82).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tenu {
    Role(String),
    Fonction(String),
}

/// Ce qu'une école ajoute ou retire à un rôle chez elle (D47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ajustement {
    pub role: String,
    pub permission: String,
    pub accordee: bool,
}

/// La situation d'une personne dans **une** école.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    /// Affectations **actives** seulement.
    pub affectations: Vec<Tenu>,
    /// Fonctions de l'école et leurs permissions choisies (D83).
    pub fonctions: BTreeMap<String, BTreeSet<String>>,
    pub ajustements: Vec<Ajustement>,
    /// L'accès de l'élève vient de son inscription, celui du parent d'une tutelle ouverte
    /// au portail : ni l'un ni l'autre n'est une affectation (D73).
    pub est_eleve: bool,
    pub est_parent: bool,
}

/// Les rôles nationaux tenus dans l'école.
pub fn roles_tenus(s: &Situation) -> BTreeSet<String> {
    let mut tenus: BTreeSet<String> = s
        .affectations
        .iter()
        .filter_map(|a| match a {
            Tenu::Role(r) => Some(r.clone()),
            Tenu::Fonction(_) => None,
        })
        .collect();
    if s.est_eleve {
        tenus.insert(ELEVE.to_owned());
    }
    if s.est_parent {
        tenus.insert(PARENT.to_owned());
    }
    tenus
}

fn fonctions_tenues(s: &Situation) -> impl Iterator<Item = &String> {
    s.affectations.iter().filter_map(|a| match a {
        Tenu::Fonction(f) => Some(f),
        Tenu::Role(_) => None,
    })
}

/// Toutes les permissions effectives de la personne dans l'école.
pub fn permissions_effectives(c: &Catalogue, s: &Situation) -> BTreeSet<String> {
    let mut accordees = BTreeSet::new();

    for role in roles_tenus(s) {
        if role == DIRECTEUR {
            // Le directeur garde toutes les permissions de l'école, sans ajustement (D47).
            accordees.extend(c.permissions_ecole().cloned());
            continue;
        }
        let ajustements = s.ajustements.iter().filter(|a| a.role == role);
        let mut droits = c.par_defaut.get(&role).cloned().unwrap_or_default();
        for a in ajustements {
            if a.accordee {
                droits.insert(a.permission.clone());
            } else {
                droits.remove(&a.permission);
            }
        }
        accordees.extend(droits);
    }

    for f in fonctions_tenues(s) {
        if let Some(choisies) = s.fonctions.get(f) {
            // Une permission verrouillée n'entre jamais dans une fonction d'école (D83).
            accordees.extend(
                choisies
                    .iter()
                    .filter(|p| c.permissions.get(*p).is_some_and(|p| !p.verrouillee))
                    .cloned(),
            );
        }
    }

    accordees.retain(|p| c.permissions.contains_key(p));
    accordees
}

pub fn a_permission(c: &Catalogue, s: &Situation, code: &str) -> bool {
    permissions_effectives(c, s).contains(code)
}

/// Pourquoi une opération sur les droits est refusée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refus {
    PermissionManquante(&'static str),
    SoiMeme,
    RoleInconnu(String),
    RoleNonAffectable(String),
    ReserveAuDirecteur(String),
    FonctionInconnue(String),
    DirecteurNonAjustable,
    RoleTenuParSoi(String),
    PermissionInconnue(String),
    PermissionVerrouillee(String),
    HorsEcole(String),
    FonctionOccupeeParSoi(String),
    FonctionCodeReserve(String),
}

impl Refus {
    /// Code stable ; le même que celui du déclencheur quand la base porte la même règle.
    pub fn code(&self) -> &'static str {
        match self {
            Refus::PermissionManquante(_) => "PERMISSION_MANQUANTE",
            Refus::SoiMeme => "AFFECTATION_SOI_MEME",
            Refus::RoleInconnu(_) => "ROLE_INCONNU",
            Refus::RoleNonAffectable(_) => "AFFECTATION_ROLE_NON_AFFECTABLE",
            Refus::ReserveAuDirecteur(_) => "RESERVE_AU_DIRECTEUR",
            Refus::FonctionInconnue(_) => "FONCTION_INCONNUE",
            Refus::DirecteurNonAjustable => "AJUSTEMENT_ROLE_INTERDIT",
            Refus::RoleTenuParSoi(_) => "AJUSTEMENT_ROLE_TENU",
            Refus::PermissionInconnue(_) => "PERMISSION_INCONNUE",
            Refus::PermissionVerrouillee(_) => "PERMISSION_NON_ATTRIBUABLE",
            Refus::HorsEcole(_) => "HORS_ECOLE",
            Refus::FonctionOccupeeParSoi(_) => "FONCTION_OCCUPEE_PAR_SOI",
            Refus::FonctionCodeReserve(_) => "FONCTION_CODE_RESERVE",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Refus::PermissionManquante(p) => format!("La permission {p} est nécessaire."),
            Refus::SoiMeme => "Personne ne modifie ses propres affectations.".into(),
            Refus::RoleInconnu(r) => format!("Rôle inconnu : {r}."),
            Refus::RoleNonAffectable(r) => {
                format!(
                    "Le rôle {r} ne s'attribue pas : il découle d'une inscription ou d'une tutelle."
                )
            }
            Refus::ReserveAuDirecteur(r) => format!("Seul un directeur attribue le rôle {r}."),
            Refus::FonctionInconnue(f) => format!("Fonction inconnue dans cette école : {f}."),
            Refus::DirecteurNonAjustable => "Le rôle directeur ne s'ajuste pas.".into(),
            Refus::RoleTenuParSoi(r) => {
                format!("Personne n'ajuste les permissions d'un rôle qu'il tient lui-même ({r}).")
            }
            Refus::PermissionInconnue(p) => format!("Permission inconnue : {p}."),
            Refus::PermissionVerrouillee(p) => format!("La permission {p} est verrouillée."),
            Refus::HorsEcole(x) => format!("{x} n'appartient pas à l'école."),
            Refus::FonctionOccupeeParSoi(f) => {
                format!("Personne ne modifie une fonction qu'il occupe lui-même ({f}).")
            }
            Refus::FonctionCodeReserve(f) => {
                format!(
                    "Le code {f} est celui d'un rôle national : choisir un autre code de fonction."
                )
            }
        }
    }
}

/// Ce que vise une affectation.
#[derive(Debug, Clone, Copy)]
pub enum Cible<'a> {
    Role(&'a str),
    Fonction(&'a str),
}

/// Garde-fous de D81 et D145 : celui qui distribue les droits ne peut ni s'en donner,
/// ni fabriquer un second directeur.
pub fn peut_affecter(
    c: &Catalogue,
    acteur: &Situation,
    acteur_est_la_cible: bool,
    cible: Cible<'_>,
) -> Result<(), Refus> {
    if !a_permission(c, acteur, PERMISSION_AFFECTER) {
        return Err(Refus::PermissionManquante(PERMISSION_AFFECTER));
    }
    if acteur_est_la_cible {
        return Err(Refus::SoiMeme);
    }
    match cible {
        Cible::Role(code) => {
            let role = c
                .roles
                .get(code)
                .ok_or_else(|| Refus::RoleInconnu(code.into()))?;
            if role.mode_acces != ModeAcces::Affectation {
                return Err(Refus::RoleNonAffectable(code.into()));
            }
            if (code == DIRECTEUR || code == ADMINISTRATEUR)
                && !roles_tenus(acteur).contains(DIRECTEUR)
            {
                return Err(Refus::ReserveAuDirecteur(code.into()));
            }
        }
        Cible::Fonction(code) => {
            if !acteur.fonctions.contains_key(code) {
                return Err(Refus::FonctionInconnue(code.into()));
            }
        }
    }
    Ok(())
}

/// Garde-fous de D47 et D81 sur le réglage des permissions d'un rôle dans l'école.
pub fn peut_ajuster(
    c: &Catalogue,
    acteur: &Situation,
    role_cible: &str,
    permission: &str,
) -> Result<(), Refus> {
    if !a_permission(c, acteur, PERMISSION_CONFIGURER) {
        return Err(Refus::PermissionManquante(PERMISSION_CONFIGURER));
    }
    if role_cible == DIRECTEUR {
        return Err(Refus::DirecteurNonAjustable);
    }
    if roles_tenus(acteur).contains(role_cible) {
        return Err(Refus::RoleTenuParSoi(role_cible.into()));
    }
    let droit = c
        .permissions
        .get(permission)
        .ok_or_else(|| Refus::PermissionInconnue(permission.into()))?;
    if droit.verrouillee {
        return Err(Refus::PermissionVerrouillee(permission.into()));
    }
    if droit.portee != PorteeRole::Ecole {
        return Err(Refus::HorsEcole(permission.into()));
    }
    match c.roles.get(role_cible) {
        Some(r) if r.portee == PorteeRole::Ecole => Ok(()),
        _ => Err(Refus::HorsEcole(role_cible.into())),
    }
}

/// Garde-fous des fonctions d'école (D81, D83) : `permission.configurer`, et personne ne
/// modifie une fonction qu'il occupe. `fonction` vide : création (personne ne l'occupe encore).
pub fn peut_configurer_fonction(
    c: &Catalogue,
    acteur: &Situation,
    fonction: Option<&str>,
) -> Result<(), Refus> {
    if !a_permission(c, acteur, PERMISSION_CONFIGURER) {
        return Err(Refus::PermissionManquante(PERMISSION_CONFIGURER));
    }
    if let Some(f) = fonction
        && acteur.affectations.contains(&Tenu::Fonction(f.to_owned()))
    {
        return Err(Refus::FonctionOccupeeParSoi(f.to_owned()));
    }
    Ok(())
}

/// Le code d'une fonction ne reprend jamais celui d'un rôle national (référence § 10).
pub fn verifier_code_fonction(c: &Catalogue, code: &str) -> Result<(), Refus> {
    if c.roles.contains_key(code) {
        return Err(Refus::FonctionCodeReserve(code.to_owned()));
    }
    Ok(())
}

/// Les permissions qu'une école choisit pour une fonction : connues, d'école, non verrouillées.
pub fn permissions_attribuables<'a>(
    c: &Catalogue,
    choisies: impl IntoIterator<Item = &'a str>,
) -> Result<BTreeSet<String>, Refus> {
    let mut retenues = BTreeSet::new();
    for code in choisies {
        let p = c
            .permissions
            .get(code)
            .ok_or_else(|| Refus::PermissionInconnue(code.into()))?;
        if p.portee != PorteeRole::Ecole {
            return Err(Refus::HorsEcole(code.into()));
        }
        if p.verrouillee {
            return Err(Refus::PermissionVerrouillee(code.into()));
        }
        retenues.insert(code.to_owned());
    }
    Ok(retenues)
}

/// Les permissions d'un rôle national pris comme **modèle** d'une fonction : ses permissions
/// effectives dans l'école (défauts et ajustements), moins celles qu'une fonction ne peut pas
/// recevoir. La copie ne crée aucun lien (référence § 10).
pub fn permissions_du_modele(
    c: &Catalogue,
    ajustements: &[Ajustement],
    role: &str,
) -> Result<BTreeSet<String>, Refus> {
    if !c
        .roles
        .get(role)
        .is_some_and(|r| r.portee == PorteeRole::Ecole)
    {
        return Err(Refus::RoleInconnu(role.into()));
    }
    let tient = Situation {
        affectations: vec![Tenu::Role(role.into())],
        ajustements: ajustements.to_vec(),
        ..Default::default()
    };
    Ok(permissions_effectives(c, &tient)
        .into_iter()
        .filter(|p| {
            c.permissions
                .get(p)
                .is_some_and(|p| p.portee == PorteeRole::Ecole && !p.verrouillee)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Catalogue {
        let mut c = Catalogue::default();
        for (code, portee, mode) in [
            ("directeur", PorteeRole::Ecole, ModeAcces::Affectation),
            ("administrateur", PorteeRole::Ecole, ModeAcces::Affectation),
            ("secretaire", PorteeRole::Ecole, ModeAcces::Affectation),
            ("censeur", PorteeRole::Ecole, ModeAcces::Affectation),
            ("parent", PorteeRole::Ecole, ModeAcces::Tutelle),
            (
                "admin_plateforme",
                PorteeRole::Plateforme,
                ModeAcces::Affectation,
            ),
        ] {
            c.roles.insert(
                code.into(),
                Role {
                    code: code.into(),
                    portee,
                    mode_acces: mode,
                },
            );
        }
        for (code, portee, verrou, roles) in [
            ("eleve.gerer", PorteeRole::Ecole, false, &["secretaire"][..]),
            (
                "periode.cloturer",
                PorteeRole::Ecole,
                false,
                &["censeur"][..],
            ),
            ("reouverture.ouvrir", PorteeRole::Ecole, true, &[][..]),
            (
                "utilisateur.affecter",
                PorteeRole::Ecole,
                false,
                &["administrateur"][..],
            ),
            (
                "permission.configurer",
                PorteeRole::Ecole,
                true,
                &["administrateur"][..],
            ),
            (
                "ecole.gerer",
                PorteeRole::Plateforme,
                false,
                &["admin_plateforme"][..],
            ),
        ] {
            c.permissions.insert(
                code.into(),
                Permission {
                    code: code.into(),
                    portee,
                    verrouillee: verrou,
                },
            );
            for r in roles {
                c.par_defaut
                    .entry((*r).into())
                    .or_default()
                    .insert(code.into());
            }
        }
        c
    }

    fn role(r: &str) -> Situation {
        Situation {
            affectations: vec![Tenu::Role(r.into())],
            ..Default::default()
        }
    }

    #[test]
    fn le_directeur_a_toutes_les_permissions_d_ecole_et_seulement_elles() {
        let p = permissions_effectives(&catalogue(), &role("directeur"));
        assert!(p.contains("reouverture.ouvrir") && p.contains("eleve.gerer"));
        assert!(
            !p.contains("ecole.gerer"),
            "une permission de plateforme reste à la plateforme"
        );
    }

    #[test]
    fn le_directeur_ne_perd_rien_par_ajustement() {
        let mut s = role("directeur");
        s.ajustements.push(Ajustement {
            role: "directeur".into(),
            permission: "eleve.gerer".into(),
            accordee: false,
        });
        assert!(a_permission(&catalogue(), &s, "eleve.gerer"));
    }

    #[test]
    fn ajustement_ajoute_et_retire() {
        // L'exemple de la référence : une école sans censeur donne la clôture au secrétariat.
        let mut s = role("secretaire");
        s.ajustements.push(Ajustement {
            role: "secretaire".into(),
            permission: "periode.cloturer".into(),
            accordee: true,
        });
        s.ajustements.push(Ajustement {
            role: "secretaire".into(),
            permission: "eleve.gerer".into(),
            accordee: false,
        });
        let p = permissions_effectives(&catalogue(), &s);
        assert!(p.contains("periode.cloturer"));
        assert!(!p.contains("eleve.gerer"));
    }

    #[test]
    fn une_fonction_n_obtient_jamais_une_permission_verrouillee() {
        let mut s = Situation {
            affectations: vec![Tenu::Fonction("econome".into())],
            ..Default::default()
        };
        s.fonctions.insert(
            "econome".into(),
            ["eleve.gerer".into(), "reouverture.ouvrir".into()].into(),
        );
        let p = permissions_effectives(&catalogue(), &s);
        assert!(p.contains("eleve.gerer"));
        assert!(!p.contains("reouverture.ouvrir"));
    }

    #[test]
    fn le_parent_vient_de_la_tutelle() {
        let s = Situation {
            est_parent: true,
            ..Default::default()
        };
        assert!(roles_tenus(&s).contains("parent"));
    }

    #[test]
    fn garde_fous_des_affectations() {
        let c = catalogue();
        let admin = role("administrateur");
        assert_eq!(
            peut_affecter(&c, &admin, true, Cible::Role("secretaire")),
            Err(Refus::SoiMeme)
        );
        assert_eq!(
            peut_affecter(&c, &admin, false, Cible::Role("directeur")),
            Err(Refus::ReserveAuDirecteur("directeur".into()))
        );
        assert_eq!(
            peut_affecter(&c, &admin, false, Cible::Role("administrateur")),
            Err(Refus::ReserveAuDirecteur("administrateur".into()))
        );
        assert_eq!(
            peut_affecter(&c, &admin, false, Cible::Role("parent")),
            Err(Refus::RoleNonAffectable("parent".into()))
        );
        assert_eq!(
            peut_affecter(&c, &admin, false, Cible::Role("secretaire")),
            Ok(())
        );
        assert_eq!(
            peut_affecter(&c, &role("directeur"), false, Cible::Role("administrateur")),
            Ok(())
        );
        assert_eq!(
            peut_affecter(&c, &role("secretaire"), false, Cible::Role("censeur")),
            Err(Refus::PermissionManquante(PERMISSION_AFFECTER))
        );
    }

    #[test]
    fn garde_fous_des_ajustements() {
        let c = catalogue();
        let admin = role("administrateur");
        assert_eq!(
            peut_ajuster(&c, &admin, "directeur", "eleve.gerer"),
            Err(Refus::DirecteurNonAjustable)
        );
        assert_eq!(
            peut_ajuster(&c, &admin, "administrateur", "eleve.gerer"),
            Err(Refus::RoleTenuParSoi("administrateur".into())),
            "l'administrateur ne peut pas s'ajouter de droits"
        );
        assert_eq!(
            peut_ajuster(&c, &admin, "secretaire", "reouverture.ouvrir"),
            Err(Refus::PermissionVerrouillee("reouverture.ouvrir".into()))
        );
        assert_eq!(
            peut_ajuster(&c, &admin, "secretaire", "ecole.gerer"),
            Err(Refus::HorsEcole("ecole.gerer".into()))
        );
        assert_eq!(
            peut_ajuster(&c, &admin, "secretaire", "periode.cloturer"),
            Ok(())
        );
    }

    #[test]
    fn fonctions_d_ecole() {
        let c = catalogue();
        let admin = role("administrateur");
        assert_eq!(peut_configurer_fonction(&c, &admin, None), Ok(()));
        let mut occupe = admin.clone();
        occupe.affectations.push(Tenu::Fonction("econome".into()));
        assert_eq!(
            peut_configurer_fonction(&c, &occupe, Some("econome")),
            Err(Refus::FonctionOccupeeParSoi("econome".into()))
        );
        assert_eq!(
            peut_configurer_fonction(&c, &role("secretaire"), None),
            Err(Refus::PermissionManquante(PERMISSION_CONFIGURER))
        );
        assert_eq!(
            verifier_code_fonction(&c, "censeur"),
            Err(Refus::FonctionCodeReserve("censeur".into()))
        );
        assert_eq!(verifier_code_fonction(&c, "econome"), Ok(()));
    }

    #[test]
    fn permissions_choisies_et_modele() {
        let c = catalogue();
        assert_eq!(
            permissions_attribuables(&c, ["eleve.gerer"]).map(|p| p.len()),
            Ok(1)
        );
        assert_eq!(
            permissions_attribuables(&c, ["reouverture.ouvrir"]),
            Err(Refus::PermissionVerrouillee("reouverture.ouvrir".into()))
        );
        assert_eq!(
            permissions_attribuables(&c, ["ecole.gerer"]),
            Err(Refus::HorsEcole("ecole.gerer".into()))
        );
        assert_eq!(
            permissions_attribuables(&c, ["x.y"]),
            Err(Refus::PermissionInconnue("x.y".into()))
        );

        // Modèle : le directeur a tout, mais la copie écarte les permissions verrouillées.
        let modele = permissions_du_modele(&c, &[], "directeur").expect("modèle");
        assert!(modele.contains("eleve.gerer") && !modele.contains("reouverture.ouvrir"));
        // Les ajustements de l'école comptent.
        let ajuste = [Ajustement {
            role: "secretaire".into(),
            permission: "periode.cloturer".into(),
            accordee: true,
        }];
        let modele = permissions_du_modele(&c, &ajuste, "secretaire").expect("modèle");
        assert_eq!(
            modele,
            ["eleve.gerer".to_owned(), "periode.cloturer".to_owned()].into()
        );
        assert!(permissions_du_modele(&c, &[], "admin_plateforme").is_err());
    }
}
