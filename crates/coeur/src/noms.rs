//! Ce que l'école déclare par son nom : frais, réductions, fautes, sanctions (D-098, D-099). Le code
//! interne se déduit et ne se voit jamais ; deux choses actives ne portent pas le même nom.

use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;

/// Un nom devient un code interne, que l'école ne voit jamais ; un code déjà pris reçoit un
/// numéro.
pub(crate) fn code_libre(libelle: &str, defaut: &str, pris: &[String]) -> String {
    let brut: String = cle_de_comparaison(libelle)
        .to_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let mut code: String = brut
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .take(16)
        .collect();
    if code.is_empty() {
        code = defaut.into();
    }
    let mut essai = code.clone();
    let mut n = 2;
    while pris.contains(&essai) {
        essai = format!("{code}_{n}");
        n += 1;
    }
    essai
}

/// Ce que l'école a déjà déclaré, sous un nom.
pub(crate) struct Nomme {
    pub id: Uuid,
    pub code: String,
    pub libelle: String,
    pub actif: bool,
}

/// Le même nom, actif : refusé (on ne saurait plus lequel choisir). Retiré : rendu, pour le
/// remettre au lieu d'en créer un second.
pub(crate) fn chercher_nom<'a>(
    deja: &'a [Nomme],
    libelle: &Texte,
    sauf: Option<Uuid>,
    code: &'static str,
) -> Result<Option<&'a Nomme>, Erreur> {
    let cle = cle_de_comparaison(libelle.as_str());
    let meme = |n: &&Nomme| Some(n.id) != sauf && cle_de_comparaison(&n.libelle) == cle;
    if let Some(n) = deja.iter().filter(|n| n.actif).find(meme) {
        return Err(Erreur::metier(
            code,
            format!(
                "« {} » existe déjà : le modifier, ou choisir un autre nom.",
                n.libelle
            ),
        ));
    }
    Ok(deja.iter().find(meme))
}

/// Ce qui a été enregistré ; `remis` : le même nom avait été retiré, c'est lui qui revient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enregistre<T> {
    pub id: T,
    pub remis: bool,
}

/// Un verrou de transaction sur une liste : deux postes ne la changent pas en même temps.
pub(crate) async fn verrou(cx: &mut PgConnection, cle: String) -> Result<(), Erreur> {
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", cle)
        .execute(&mut *cx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_nom_donne_un_code_libre() {
        assert_eq!(code_libre("Scolarité", "FRAIS", &[]), "SCOLARITE");
        assert_eq!(
            code_libre("Tenue de sport — filles", "FRAIS", &[]),
            "TENUE_DE_SPORT_F"
        );
        assert_eq!(
            code_libre("Cantine", "FRAIS", &["CANTINE".into(), "CANTINE_2".into()]),
            "CANTINE_3"
        );
        assert_eq!(code_libre("…", "FRAIS", &[]), "FRAIS");
    }
}
