//! Règles de connexion, sans base ni HTTP (référence : `server/core/authentification.py`).
//!
//! La connexion du personnel fonctionne **sans Internet** : c'est le serveur de l'école qui
//! décide, avec ce qu'il a. Ces règles disent quand un compte ouvre une session, et pourquoi
//! il est refusé.

use crate::{
    ErreurValeur,
    valeurs::{Email, Telephone, Texte},
};

/// Pourquoi une connexion est refusée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusConnexion {
    IdentifiantInconnu,
    MotDePasseIncorrect,
    CompteDesactive,
    CompteNonActive,
    AucunAcces,
}

impl RefusConnexion {
    pub fn code(self) -> &'static str {
        match self {
            // Le même code pour les deux : le code ne doit pas trahir ce que le message tait.
            RefusConnexion::IdentifiantInconnu | RefusConnexion::MotDePasseIncorrect => {
                "IDENTIFIANTS_INCORRECTS"
            }
            RefusConnexion::CompteDesactive => "COMPTE_DESACTIVE",
            RefusConnexion::CompteNonActive => "COMPTE_NON_ACTIVE",
            RefusConnexion::AucunAcces => "AUCUN_ACCES",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            RefusConnexion::IdentifiantInconnu | RefusConnexion::MotDePasseIncorrect => {
                "Identifiant ou mot de passe incorrect."
            }
            RefusConnexion::CompteDesactive => "Ce compte a été désactivé. Voir la direction.",
            RefusConnexion::CompteNonActive => {
                "Ce compte n'est pas encore activé : utiliser le code remis par l'école."
            }
            RefusConnexion::AucunAcces => {
                "Ce compte n'est rattaché à aucune école : voir le secrétariat."
            }
        }
    }
}

/// Ce qu'il faut savoir d'un compte pour décider, sans exposer son empreinte.
#[derive(Debug, Clone, Copy, Default)]
pub struct EtatDuCompte {
    pub existe: bool,
    pub actif: bool,
    pub mot_de_passe_defini: bool,
    pub mot_de_passe_correct: bool,
    pub a_un_acces: bool,
}

/// L'ordre compte. Identifiant inconnu et mot de passe faux rendent le même refus : sinon
/// n'importe qui découvrirait la liste des comptes d'une école. Un compte désactivé ou non
/// activé reçoit en revanche un message distinct, mais seulement **après** le bon mot de passe
/// (ou, pour un compte jamais activé, quand il n'en a pas).
pub fn verifier_connexion(etat: EtatDuCompte) -> Result<(), RefusConnexion> {
    if !etat.existe {
        return Err(RefusConnexion::IdentifiantInconnu);
    }
    if !etat.mot_de_passe_correct {
        return Err(if etat.mot_de_passe_defini {
            RefusConnexion::MotDePasseIncorrect
        } else {
            RefusConnexion::CompteNonActive
        });
    }
    if !etat.actif {
        return Err(RefusConnexion::CompteDesactive);
    }
    if !etat.a_un_acces {
        return Err(RefusConnexion::AucunAcces);
    }
    Ok(())
}

/// Longueur minimale d'un mot de passe. Exigence volontairement modeste (référence) :
/// imposer symboles et chiffres pousse à coller le mot de passe sur l'écran du secrétariat.
pub const LONGUEUR_MINIMALE_MOT_DE_PASSE: usize = 8;

pub fn verifier_mot_de_passe(mot_de_passe: &str) -> Result<(), ErreurValeur> {
    if mot_de_passe.chars().count() < LONGUEUR_MINIMALE_MOT_DE_PASSE {
        return Err(ErreurValeur::MotDePasseCourt(
            LONGUEUR_MINIMALE_MOT_DE_PASSE,
        ));
    }
    Ok(())
}

/// Longueur d'un code d'activation ; alphabet : majuscules et chiffres (il est lu à voix
/// haute, recopié à la main, parfois dicté au téléphone).
pub const LONGUEUR_CODE_ACTIVATION: usize = 8;
pub const ALPHABET_CODE_ACTIVATION: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// Ce qu'un code **neuf** peut contenir : ni O ni 0, ni I ni 1, qui se confondent à la main.
/// Ceux déjà remis restent valables (E-141).
pub const ALPHABET_CODE_NEUF: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Code saisi : espaces retirés, majuscules.
pub fn normaliser_code_activation(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

/// L'identifiant de connexion d'un compte.
///
/// **[HYPOTHÈSE]** (SERVICES.md) : un numéro guinéen est ramené à `+224…`, une adresse
/// e-mail en minuscules, pour qu'une même personne n'ait qu'une façon de l'écrire. Sinon
/// (compte de secours), l'identifiant est gardé tel quel, espaces réduits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identifiant {
    Telephone(Telephone),
    Email(Email),
    Libre(Texte),
}

impl Identifiant {
    pub fn nouveau(valeur: &str) -> Result<Self, ErreurValeur> {
        if let Ok(t) = Telephone::nouveau(valeur) {
            return Ok(Identifiant::Telephone(t));
        }
        if valeur.contains('@') {
            return Email::nouveau(valeur).map(Identifiant::Email);
        }
        Texte::nouveau("identifiant", valeur).map(Identifiant::Libre)
    }

    pub fn as_str(&self) -> &str {
        match self {
            Identifiant::Telephone(t) => t.as_str(),
            Identifiant::Email(e) => e.as_str(),
            Identifiant::Libre(t) => t.as_str(),
        }
    }

    pub fn telephone(&self) -> Option<&Telephone> {
        match self {
            Identifiant::Telephone(t) => Some(t),
            _ => None,
        }
    }

    pub fn email(&self) -> Option<&Email> {
        match self {
            Identifiant::Email(e) => Some(e),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat(existe: bool, actif: bool, defini: bool, correct: bool, acces: bool) -> EtatDuCompte {
        EtatDuCompte {
            existe,
            actif,
            mot_de_passe_defini: defini,
            mot_de_passe_correct: correct,
            a_un_acces: acces,
        }
    }

    #[test]
    fn ordre_des_refus() {
        assert_eq!(
            verifier_connexion(etat(false, false, false, false, false)),
            Err(RefusConnexion::IdentifiantInconnu)
        );
        assert_eq!(
            verifier_connexion(etat(true, true, true, false, true)),
            Err(RefusConnexion::MotDePasseIncorrect)
        );
        assert_eq!(
            verifier_connexion(etat(true, true, false, false, true)),
            Err(RefusConnexion::CompteNonActive)
        );
        // Désactivé : on ne le dit qu'à qui connaît le mot de passe.
        assert_eq!(
            verifier_connexion(etat(true, false, true, false, true)),
            Err(RefusConnexion::MotDePasseIncorrect)
        );
        assert_eq!(
            verifier_connexion(etat(true, false, true, true, true)),
            Err(RefusConnexion::CompteDesactive)
        );
        assert_eq!(
            verifier_connexion(etat(true, true, true, true, false)),
            Err(RefusConnexion::AucunAcces)
        );
        assert_eq!(
            verifier_connexion(etat(true, true, true, true, true)),
            Ok(())
        );
    }

    #[test]
    fn inconnu_et_faux_sont_indiscernables() {
        let a = RefusConnexion::IdentifiantInconnu;
        let b = RefusConnexion::MotDePasseIncorrect;
        assert_eq!((a.code(), a.message()), (b.code(), b.message()));
    }

    #[test]
    fn identifiants() {
        assert_eq!(
            Identifiant::nouveau("620 00 00 01").expect("tél").as_str(),
            "+224620000001"
        );
        assert_eq!(
            Identifiant::nouveau(" Bah@Ecole.GN ")
                .expect("e-mail")
                .as_str(),
            "bah@ecole.gn"
        );
        assert_eq!(
            Identifiant::nouveau("  secr  kaloum ")
                .expect("libre")
                .as_str(),
            "secr kaloum"
        );
        assert!(Identifiant::nouveau("bah@").is_err());
        assert!(Identifiant::nouveau("   ").is_err());
    }

    #[test]
    fn mot_de_passe_et_code() {
        assert!(verifier_mot_de_passe("court").is_err());
        assert!(verifier_mot_de_passe("rentrée26").is_ok());
        assert_eq!(normaliser_code_activation(" ab12 cd34 "), "AB12CD34");
        assert!(!ALPHABET_CODE_NEUF.iter().any(|c| b"O0I1".contains(c)));
        assert!(
            ALPHABET_CODE_NEUF
                .iter()
                .all(|c| ALPHABET_CODE_ACTIVATION.contains(c))
        );
    }
}
