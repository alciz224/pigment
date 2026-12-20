//! Comparaison de noms sans accents ni majuscules (recherche d'élèves, homonymes D87/D88).

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// La forme de comparaison d'un texte : sans accents, en minuscules, espaces réduits.
/// « Aïssatou  BAH » et « aissatou bah » ont la même clé.
pub fn cle_de_comparaison(texte: &str) -> String {
    let sans_accents: String = texte.nfd().filter(|c| !is_combining_mark(*c)).collect();
    sans_accents
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_majuscules_et_espaces() {
        assert_eq!(cle_de_comparaison("Aïssatou  BAH"), "aissatou bah");
        assert_eq!(cle_de_comparaison("  Élève   Fodé "), "eleve fode");
        assert_eq!(cle_de_comparaison("N'Zérékoré"), "n'zerekore");
    }

    #[test]
    fn deux_ecritures_du_meme_nom() {
        assert_eq!(
            cle_de_comparaison("Mamadou Saliou"),
            cle_de_comparaison("MAMADOU SALIOU")
        );
        assert_ne!(cle_de_comparaison("Mamadou"), cle_de_comparaison("Mamady"));
    }
}
