//! Valeurs validées. Une valeur de ces types est toujours correcte : on ne peut la
//! construire qu'en passant par sa vérification. Les mêmes règles sont aussi garanties
//! par les contraintes PostgreSQL (`*_non_vide`, `*_format`) : le domaine les vérifie
//! d'abord pour renvoyer un message précis, la base reste le dernier rempart.

/// Pourquoi une valeur est refusée.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurValeur {
    #[error("Le champ « {0} » est obligatoire.")]
    Vide(&'static str),
    #[error("Le champ « {champ} » dépasse {max} caractères.")]
    TropLong { champ: &'static str, max: usize },
    #[error("Numéro de téléphone guinéen invalide : il faut 9 chiffres, avec ou sans +224.")]
    Telephone,
    #[error("Adresse e-mail invalide.")]
    Email,
    #[error("Code d'appareil invalide : 1 à 10 lettres, chiffres ou tirets (ex. T03).")]
    CodeAppareil,
    #[error("Le mot de passe doit faire au moins {0} caractères.")]
    MotDePasseCourt(usize),
    #[error("Valeur non autorisée pour « {champ} » : {valeur}.")]
    NonAutorisee { champ: &'static str, valeur: String },
    #[error(
        "« {champ} » : un nombre positif, deux décimales au plus (ex. 4, 2,5), 999,99 au plus."
    )]
    Nombre { champ: &'static str },
    #[error("« {champ} » doit être plus grand que zéro.")]
    NonPositif { champ: &'static str },
    #[error("La date de fin doit venir après la date de début.")]
    DatesInversees,
    #[error("Jours de repos : de 1 (lundi) à 7 (dimanche), avec au moins un jour de cours.")]
    JoursDeRepos,
}

impl ErreurValeur {
    /// Code stable, le même que la traduction des contraintes de la base.
    pub fn code(&self) -> &'static str {
        match self {
            ErreurValeur::Vide(_) => "CHAMP_OBLIGATOIRE",
            ErreurValeur::TropLong { .. } => "CHAMP_TROP_LONG",
            ErreurValeur::Telephone | ErreurValeur::Email | ErreurValeur::CodeAppareil => {
                "FORMAT_INVALIDE"
            }
            ErreurValeur::NonAutorisee { .. } => "VALEUR_NON_AUTORISEE",
            ErreurValeur::MotDePasseCourt(_) => "MOT_DE_PASSE_TROP_COURT",
            ErreurValeur::Nombre { .. } => "NOMBRE_INVALIDE",
            ErreurValeur::NonPositif { .. } => "VALEUR_NON_POSITIVE",
            ErreurValeur::DatesInversees => "DATES_INVERSEES",
            ErreurValeur::JoursDeRepos => "JOURS_DE_REPOS_INVALIDES",
        }
    }
}

/// Longueur maximale d'un nom, d'un prénom ou d'un libellé [HYPOTHÈSE : 100 caractères].
pub const LONGUEUR_MAX_TEXTE: usize = 100;

/// Un texte obligatoire : nom, prénom, libellé. Espaces de début et de fin retirés,
/// espaces multiples réduits à un.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Texte(String);

impl Texte {
    pub fn nouveau(champ: &'static str, valeur: &str) -> Result<Self, ErreurValeur> {
        let propre = valeur.split_whitespace().collect::<Vec<_>>().join(" ");
        if propre.is_empty() {
            return Err(ErreurValeur::Vide(champ));
        }
        if propre.chars().count() > LONGUEUR_MAX_TEXTE {
            return Err(ErreurValeur::TropLong {
                champ,
                max: LONGUEUR_MAX_TEXTE,
            });
        }
        Ok(Self(propre))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Un numéro de téléphone guinéen, rangé sous la forme `+224` suivie de 9 chiffres
/// (D-010, point 4). Accepte les écritures courantes : « 620 00 00 01 »,
/// « +224 620-00-00-01 », « 00224620000001 ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Telephone(String);

impl Telephone {
    pub fn nouveau(valeur: &str) -> Result<Self, ErreurValeur> {
        let sans_separateurs: String = valeur
            .chars()
            .filter(|c| !matches!(c, ' ' | '-' | '.' | '(' | ')'))
            .collect();
        let chiffres = sans_separateurs
            .strip_prefix("+224")
            .or_else(|| sans_separateurs.strip_prefix("00224"))
            .unwrap_or(&sans_separateurs);
        if chiffres.len() == 9 && chiffres.bytes().all(|b| b.is_ascii_digit()) {
            Ok(Self(format!("+224{chiffres}")))
        } else {
            Err(ErreurValeur::Telephone)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// « 622 11 22 33 », comme on l'écrit ici.
    pub fn affiche(&self) -> String {
        let n = &self.0[4..];
        format!("{} {} {} {}", &n[..3], &n[3..5], &n[5..7], &n[7..])
    }
}

/// Une adresse e-mail, en minuscules. Vérification de forme seulement : l'adresse n'est
/// prouvée qu'après la saisie du code envoyé (D84).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Email(String);

impl Email {
    pub fn nouveau(valeur: &str) -> Result<Self, ErreurValeur> {
        let v = valeur.trim().to_lowercase();
        let Some((local, domaine)) = v.split_once('@') else {
            return Err(ErreurValeur::Email);
        };
        let correct = !local.is_empty()
            && domaine.contains('.')
            && !domaine.starts_with('.')
            && !domaine.ends_with('.')
            && !v.chars().any(char::is_whitespace)
            && !domaine.contains('@');
        if correct {
            Ok(Self(v))
        } else {
            Err(ErreurValeur::Email)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Le code court d'un appareil, qui entre dans les numéros de reçus et n'est jamais
/// réutilisé (D148). Saisi en minuscules, il est rangé en majuscules.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct CodeAppareil(String);

/// Le code entre dans les numéros de reçus : court (référence `appareils.py`, D148).
pub const LONGUEUR_MAX_CODE_APPAREIL: usize = 10;

impl CodeAppareil {
    pub fn nouveau(valeur: &str) -> Result<Self, ErreurValeur> {
        let v = valeur.trim().to_uppercase();
        if (1..=LONGUEUR_MAX_CODE_APPAREIL).contains(&v.len())
            && v.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        {
            Ok(Self(v))
        } else {
            Err(ErreurValeur::CodeAppareil)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texte_nettoye_et_borne() {
        assert_eq!(
            Texte::nouveau("nom", "  Camara   Fanta ").map(|t| t.0),
            Ok("Camara Fanta".into())
        );
        assert_eq!(Texte::nouveau("nom", "   "), Err(ErreurValeur::Vide("nom")));
        assert!(matches!(
            Texte::nouveau("nom", &"a".repeat(101)),
            Err(ErreurValeur::TropLong { .. })
        ));
        assert!(
            Texte::nouveau("nom", &"é".repeat(100)).is_ok(),
            "on compte des caractères, pas des octets"
        );
    }

    #[test]
    fn telephone_ecritures_courantes() {
        for ecriture in [
            "620000001",
            "620 00 00 01",
            "+224 620-00-00-01",
            "00224620000001",
            "+224620000001",
        ] {
            assert_eq!(
                Telephone::nouveau(ecriture).map(|t| t.0),
                Ok("+224620000001".into()),
                "{ecriture}"
            );
        }
        for faux in ["", "62000000", "6200000011", "+33620000001", "62000000a"] {
            assert_eq!(
                Telephone::nouveau(faux),
                Err(ErreurValeur::Telephone),
                "{faux}"
            );
        }
    }

    #[test]
    fn email_forme() {
        assert_eq!(
            Email::nouveau(" Fanta.Camara@Exemple.GN ").map(|e| e.0),
            Ok("fanta.camara@exemple.gn".into())
        );
        for faux in [
            "",
            "fanta",
            "fanta@",
            "@exemple.gn",
            "fanta@exemple",
            "fa nta@exemple.gn",
            "a@b@c.gn",
        ] {
            assert_eq!(Email::nouveau(faux), Err(ErreurValeur::Email), "{faux}");
        }
    }

    #[test]
    fn code_appareil() {
        assert_eq!(CodeAppareil::nouveau("t03").map(|c| c.0), Ok("T03".into()));
        assert_eq!(
            CodeAppareil::nouveau(" t-03 ").map(|c| c.0),
            Ok("T-03".into())
        );
        for faux in ["", "TROPLONG-10", "é1", "T 03"] {
            assert_eq!(
                CodeAppareil::nouveau(faux),
                Err(ErreurValeur::CodeAppareil),
                "{faux}"
            );
        }
    }

    #[test]
    fn codes_d_erreur_alignes_sur_la_base() {
        assert_eq!(ErreurValeur::Vide("x").code(), "CHAMP_OBLIGATOIRE");
        assert_eq!(ErreurValeur::Telephone.code(), "FORMAT_INVALIDE");
    }
}
