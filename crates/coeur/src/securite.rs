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
    code_au_hasard(ALPHABET_CODE_ACTIVATION, LONGUEUR_CODE_ACTIVATION)
}

/// Des octets tirés au hasard.
fn hasard<const N: usize>() -> Result<[u8; N], Erreur> {
    let mut o = [0u8; N];
    getrandom::fill(&mut o).map_err(|e| Erreur::technique(Panne(e.to_string())))?;
    Ok(o)
}

/// En hexadécimal minuscule.
/// Un jeton de session tiré au hasard (32 octets, en hexadécimal).
pub fn jeton() -> Result<String, Erreur> {
    Ok(hex(&hasard::<32>()?))
}

pub fn hex(octets: &[u8]) -> String {
    octets.iter().map(|o| format!("{o:02x}")).collect()
}

fn octets(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) || !hex.is_ascii() {
        return None;
    }
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
        .collect()
}

/// Empreinte SHA-256, en hexadécimal (codes courts : tirés au hasard, une empreinte rapide
/// suffit, et elle se retrouve par index).
pub fn empreinte(texte: &str) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, texte.as_bytes()).as_ref())
}

/// Une paire de clés Ed25519 neuve : (graine, clé publique), en hexadécimal.
pub fn nouvelle_cle() -> Result<(String, String), Erreur> {
    let graine: [u8; 32] = hasard()?;
    let paire = ring::signature::Ed25519KeyPair::from_seed_unchecked(&graine)
        .map_err(|e| Erreur::technique(Panne(e.to_string())))?;
    use ring::signature::KeyPair;
    Ok((hex(&graine), hex(paire.public_key().as_ref())))
}

/// Signe `message` avec la graine (hexadécimal).
pub fn signer(graine: &str, message: &str) -> Result<Vec<u8>, Erreur> {
    let graine =
        octets(graine).ok_or_else(|| Erreur::technique(Panne("graine illisible".into())))?;
    let paire = ring::signature::Ed25519KeyPair::from_seed_unchecked(&graine)
        .map_err(|e| Erreur::technique(Panne(e.to_string())))?;
    Ok(paire.sign(message.as_bytes()).as_ref().to_vec())
}

/// Vrai si la signature de `message` est celle de la clé publique (hexadécimal).
pub fn signature_valide(cle_publique: &str, message: &str, signature: &[u8]) -> bool {
    octets(cle_publique).is_some_and(|cle| {
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, cle)
            .verify(message.as_bytes(), signature)
            .is_ok()
    })
}

/// Un code tiré sans biais dans `alphabet`.
pub fn code_au_hasard(alphabet: &[u8], longueur: usize) -> Result<String, Erreur> {
    let n = alphabet.len() as u8;
    let limite = u8::MAX - (u8::MAX % n);
    let mut code = String::with_capacity(longueur);
    while code.len() < longueur {
        for o in hasard::<16>()? {
            if o < limite && code.len() < longueur {
                code.push(alphabet[(o % n) as usize] as char);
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
    fn signature_ed25519() {
        let (graine, publique) = nouvelle_cle().expect("clé");
        let sig = signer(&graine, "PGL1.abc.1").expect("signer");
        assert!(signature_valide(&publique, "PGL1.abc.1", &sig));
        assert!(!signature_valide(&publique, "PGL1.abc.2", &sig));
        let (_, autre) = nouvelle_cle().expect("clé");
        assert!(!signature_valide(&autre, "PGL1.abc.1", &sig));
        assert!(!signature_valide("zz", "PGL1.abc.1", &sig));
        assert_eq!(empreinte("abc").len(), 64);
        assert_eq!(code_au_hasard(b"0123456789", 6).expect("code").len(), 6);
    }

    #[test]
    fn codes_d_activation() {
        let a = code_activation().expect("code");
        assert_eq!(a.len(), 8);
        assert!(a.bytes().all(|c| ALPHABET_CODE_ACTIVATION.contains(&c)));
        assert_ne!(a, code_activation().expect("code"));
    }
}
