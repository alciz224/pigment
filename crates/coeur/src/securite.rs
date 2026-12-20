//! Empreintes de mots de passe et codes d'activation. Aucune règle métier ici, seulement la
//! mécanique : ce qui accepte ou refuse une connexion est dans `domaine::connexion`.
//!
//! Argon2id (T13 de la référence), réglé comme la référence pour un PC d'entrée de gamme :
//! trop gourmand, la connexion prendrait plusieurs secondes et le secrétariat croirait le
//! logiciel planté.

use std::sync::LazyLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use domaine::connexion::{ALPHABET_CODE_ACTIVATION, LONGUEUR_CODE_ACTIVATION};

use crate::Erreur;

fn hacheur() -> Argon2<'static> {
    // 64 Mio, 2 passes, 2 fils [HYPOTHÈSE reprise de la référence].
    let params = Params::new(64 * 1024, 2, 2, None).expect("réglages Argon2 valides");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Empreinte PHC (`$argon2id$v=19$…`), sel aléatoire compris.
pub fn hacher(secret: &str) -> Result<String, Erreur> {
    hacheur()
        .hash_password(secret.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| Erreur::technique(Panne(e.to_string())))
}

/// Vrai si `secret` correspond à l'empreinte. Une empreinte illisible vaut un refus.
pub fn verifier(empreinte: &str, secret: &str) -> bool {
    PasswordHash::new(empreinte)
        .map(|h| hacheur().verify_password(secret.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

/// Pour un identifiant inconnu : on vérifie quand même une empreinte, pour que la réponse
/// prenne le même temps et ne trahisse pas l'existence du compte.
pub fn verifier_factice(secret: &str) {
    static FACTICE: LazyLock<String> =
        LazyLock::new(|| hacher("empreinte factice").unwrap_or_default());
    let _ = verifier(&FACTICE, secret);
}

/// Un code d'activation : 8 majuscules ou chiffres, tirés sans biais.
pub fn code_activation() -> Result<String, Erreur> {
    let n = ALPHABET_CODE_ACTIVATION.len() as u8;
    // Rejet des octets au-delà du plus grand multiple de n, pour une distribution uniforme.
    let limite = u8::MAX - (u8::MAX % n);
    let mut code = String::with_capacity(LONGUEUR_CODE_ACTIVATION);
    while code.len() < LONGUEUR_CODE_ACTIVATION {
        let mut octets = [0u8; 16];
        getrandom::fill(&mut octets).map_err(|e| Erreur::technique(Panne(e.to_string())))?;
        for o in octets {
            if o < limite && code.len() < LONGUEUR_CODE_ACTIVATION {
                code.push(ALPHABET_CODE_ACTIVATION[(o % n) as usize] as char);
            }
        }
    }
    Ok(code)
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Panne(String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empreinte_verifiable_et_salee() {
        let a = hacher("rentree2026").expect("empreinte");
        let b = hacher("rentree2026").expect("empreinte");
        assert!(a.starts_with("$argon2id$"));
        assert_ne!(a, b, "sel aléatoire");
        assert!(verifier(&a, "rentree2026"));
        assert!(!verifier(&a, "rentree2027"));
        assert!(!verifier("pas une empreinte", "rentree2026"));
    }

    #[test]
    fn codes_d_activation() {
        let a = code_activation().expect("code");
        assert_eq!(a.len(), 8);
        assert!(a.bytes().all(|c| ALPHABET_CODE_ACTIVATION.contains(&c)));
        assert_ne!(a, code_activation().expect("code"));
    }
}
