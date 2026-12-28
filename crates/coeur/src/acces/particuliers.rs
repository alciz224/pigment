//! « Droits particuliers » (B36, D-095) : régler d'un seul geste ce qu'un rôle peut faire dans
//! l'école, et tenir les fonctions que l'école crée. Tout ou rien, tracé, et refusé si quelqu'un
//! d'autre a changé ces droits depuis la lecture (D47, D79, D81, D82, D83).

use std::collections::BTreeSet;

use domaine::droits::{
    Catalogue, Refus, Situation, Tenu, a_permission, permissions_attribuables,
    permissions_du_modele, permissions_effectives, peut_ajuster, peut_configurer_fonction,
    verifier_code_fonction,
};
use domaine::enums::PorteeRole;
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};

use super::affectations::{CibleAffectation, regler_ajustement};
use super::droits::{self, Droits};
use super::fonctions::{fonction_active, inserer_fonction, poser_permissions};
use super::trace::{Action, TableTracee, photo, tracer};
use crate::Erreur;
use crate::contexte::Contexte;
use crate::rejouer;

pub const CONFIGURER: &str = "permission.configurer";
const DIRECTEUR: &str = "directeur";
const ENSEIGNANT: &str = "enseignant";
const PARENT: &str = "parent";
const ELEVE: &str = "eleve";

/// Ce qu'un droit a ajouté et retiré.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bilan {
    pub ajoutes: usize,
    pub retires: usize,
}

/// Ce que ce rôle ou cette fonction peut faire dans l'école aujourd'hui.
pub fn detenus(d: &Droits, cible: &CibleAffectation) -> BTreeSet<String> {
    permissions_effectives(&d.catalogue, &tient(&d.situation, cible))
        .into_iter()
        .filter(|p| d.catalogue.permissions[p].portee == PorteeRole::Ecole)
        .collect()
}

fn tient(s: &Situation, cible: &CibleAffectation) -> Situation {
    Situation {
        affectations: vec![match cible {
            CibleAffectation::Role(r) => Tenu::Role(r.clone()),
            CibleAffectation::Fonction(f) => Tenu::Fonction(f.clone()),
        }],
        fonctions: s.fonctions.clone(),
        ajustements: s.ajustements.clone(),
        ..Default::default()
    }
}

/// Un droit qui se règle : ceux que le pays a fixés ne bougent pas (D47).
fn libre(c: &Catalogue, p: &str) -> bool {
    c.permissions.get(p).is_some_and(|p| !p.verrouillee)
}

/// **[AMÉLIORATION]** Un droit qui a un sens pour ce rôle : ceux du portail vont aux parents et
/// aux élèves, « ses classes » suppose une fiche d'enseignant (D83), et une demande à l'école ne
/// part que d'un parent.
pub fn a_un_sens(cible: &CibleAffectation, permission: &str) -> bool {
    let portail = permission.starts_with("portail.");
    match cible {
        CibleAffectation::Role(r) if r == PARENT => portail,
        CibleAffectation::Role(r) if r == ELEVE => {
            portail && permission != crate::portail::lecture::DEMANDER
        }
        CibleAffectation::Role(r) if r == ENSEIGNANT => !portail,
        _ => !portail && !permission.ends_with("_siennes"),
    }
}

/// Le réglage habituel du pays pour ce rôle ; une fonction n'en a pas (D83).
pub fn habituels(c: &Catalogue, cible: &CibleAffectation) -> Option<BTreeSet<String>> {
    match cible {
        // Le directeur garde toujours tout (D47) : ce n'est pas un écart de l'école.
        CibleAffectation::Role(r) if r == DIRECTEUR => {
            Some(c.permissions_ecole().cloned().collect())
        }
        CibleAffectation::Role(r) => Some(c.par_defaut.get(r).cloned().unwrap_or_default()),
        CibleAffectation::Fonction(_) => None,
    }
}

/// Pourquoi la personne connectée ne règle pas ces droits.
pub fn peut_regler(d: &Droits, cible: &CibleAffectation) -> Result<(), Refus> {
    if !a_permission(&d.catalogue, &d.situation, CONFIGURER) {
        return Err(Refus::PermissionManquante(CONFIGURER));
    }
    match cible {
        CibleAffectation::Role(r) => {
            // Les garde-fous d'un rôle ne dépendent pas du droit choisi : le premier libre suffit.
            match d
                .catalogue
                .permissions
                .values()
                .find(|p| !p.verrouillee && p.portee == PorteeRole::Ecole)
            {
                Some(p) => peut_ajuster(&d.catalogue, &d.situation, r, &p.code),
                None => Ok(()),
            }
        }
        CibleAffectation::Fonction(f) => {
            if !d.situation.fonctions.contains_key(f) {
                return Err(Refus::FonctionInconnue(f.clone()));
            }
            peut_configurer_fonction(&d.catalogue, &d.situation, Some(f))
        }
    }
}

/// Remplace les droits **réglables** du rôle ou de la fonction. `avant` : ceux que l'écran
/// montrait.
pub async fn regler(
    pool: &PgPool,
    ctx: &Contexte,
    cible: &CibleAffectation,
    avant: &[String],
    voulus: &[String],
) -> Result<Bilan, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        peut_regler(&d, cible)?;
        let bilan = appliquer(
            &mut tx,
            ctx,
            &d,
            cible,
            avant,
            voulus.iter().cloned().collect(),
        )
        .await?;
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}

/// **[AMÉLIORATION]** Rend au rôle le réglage habituel du pays, en une fois.
pub async fn remettre_habituel(
    pool: &PgPool,
    ctx: &Contexte,
    role: &str,
    avant: &[String],
) -> Result<Bilan, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        let cible = CibleAffectation::Role(role.into());
        peut_regler(&d, &cible)?;
        let voulus = habituels(&d.catalogue, &cible)
            .unwrap_or_default()
            .into_iter()
            .filter(|p| libre(&d.catalogue, p))
            .collect();
        let bilan = appliquer(&mut tx, ctx, &d, &cible, avant, voulus).await?;
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}

async fn appliquer(
    tx: &mut PgConnection,
    ctx: &Contexte,
    d: &Droits,
    cible: &CibleAffectation,
    avant: &[String],
    voulus: BTreeSet<String>,
) -> Result<Bilan, Erreur> {
    let actuels: BTreeSet<String> = detenus(d, cible)
        .into_iter()
        .filter(|p| libre(&d.catalogue, p))
        .collect();
    if avant.iter().cloned().collect::<BTreeSet<_>>() != actuels {
        return Err(Erreur::modifiee_entre_temps());
    }
    // Connus, de l'école, et pas fixés par le pays.
    permissions_attribuables(&d.catalogue, voulus.iter().map(String::as_str))?;
    let habituels = habituels(&d.catalogue, cible);
    let ajoutes: Vec<&String> = voulus.difference(&actuels).collect();
    let retires: Vec<&String> = actuels.difference(&voulus).collect();
    if ajoutes
        .iter()
        .any(|p| !a_un_sens(cible, p) && !habituels.as_ref().is_some_and(|h| h.contains(*p)))
    {
        return Err(Erreur::metier(
            "DROIT_SANS_EFFET",
            "Un de ces droits ne servirait à rien pour ce rôle.",
        ));
    }
    match cible {
        CibleAffectation::Role(r) => {
            let h = habituels.unwrap_or_default();
            for (liste, accordee) in [(&ajoutes, true), (&retires, false)] {
                for p in liste {
                    // Revenir au réglage du pays, c'est ne plus avoir d'écart.
                    let ecart = (h.contains(*p) != accordee).then_some(accordee);
                    regler_ajustement(tx, ctx, r, p, ecart).await?;
                }
            }
        }
        CibleAffectation::Fonction(f) => {
            let fonction = fonction_active(tx, ctx, f).await?;
            poser_permissions(tx, ctx, fonction, &voulus).await?;
        }
    }
    Ok(Bilan {
        ajoutes: ajoutes.len(),
        retires: retires.len(),
    })
}

/// Deux noms qui se confondent à l'écran sont refusés : on ne saurait plus lequel on donne.
async fn nom_libre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    libelle: &Texte,
    sauf: Option<&str>,
) -> Result<(), Erreur> {
    let cle = cle_de_comparaison(libelle.as_str());
    let noms = sqlx::query!(
        r#"SELECT NULL AS "code?", libelle AS "libelle!" FROM role WHERE deleted_at IS NULL
            UNION ALL
           SELECT code, libelle FROM fonction
            WHERE ecole_id = $1 AND actif AND deleted_at IS NULL"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    if noms.iter().any(|n| {
        cle_de_comparaison(&n.libelle) == cle && (n.code.is_none() || n.code.as_deref() != sauf)
    }) {
        return Err(Erreur::metier(
            "FONCTION_MEME_NOM",
            "Ce nom est déjà celui d'un rôle ou d'une fonction : choisissez-en un autre.",
        ));
    }
    Ok(())
}

/// Un code tiré du nom ; l'école ne le voit jamais.
fn code_depuis(libelle: &str) -> String {
    let brut: String = cle_de_comparaison(libelle)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let code = brut.split_whitespace().collect::<Vec<_>>().join("_");
    if code.is_empty() {
        "fonction".into()
    } else {
        code
    }
}

/// Crée une fonction de l'école, avec les droits d'un rôle pris comme modèle (copie sans lien,
/// D83) ou sans aucun droit. Renvoie son code.
///
/// **[AMÉLIORATION]** Ni code ni portail à choisir : le code vient du nom, le portail du modèle.
pub async fn creer(
    pool: &PgPool,
    ctx: &Contexte,
    libelle: &str,
    modele: Option<&str>,
) -> Result<String, Erreur> {
    let libelle = Texte::nouveau("nom de la fonction", libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        peut_configurer_fonction(&d.catalogue, &d.situation, None)?;
        nom_libre(&mut tx, ctx, &libelle, None).await?;
        let base = code_depuis(libelle.as_str());
        let pris: BTreeSet<String> = sqlx::query_scalar!(
            "SELECT code FROM fonction WHERE ecole_id = $1 AND deleted_at IS NULL",
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        let libre =
            |c: &String| !pris.contains(c) && verifier_code_fonction(&d.catalogue, c).is_ok();
        let code = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}_{n}")))
            .find(libre)
            .unwrap_or(base);
        let visee = CibleAffectation::Fonction(code.clone());
        let droits_copies: BTreeSet<String> = match modele {
            Some(m) => permissions_du_modele(&d.catalogue, &d.situation.ajustements, m)?
                .into_iter()
                .filter(|p| a_un_sens(&visee, p))
                .collect(),
            None => BTreeSet::new(),
        };
        let portail = match modele {
            Some("comptable") => domaine::enums::Portail::Comptabilite,
            _ => domaine::enums::Portail::Administration,
        };
        let id = inserer_fonction(&mut tx, ctx, &code, &libelle, portail).await?;
        poser_permissions(&mut tx, ctx, id.0, &droits_copies).await?;
        tx.commit().await?;
        Ok(code)
    })
    .await
}

/// Renomme une fonction. `avant` : le nom que l'écran montrait.
pub async fn renommer(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
    avant: &str,
    libelle: &str,
) -> Result<(), Erreur> {
    let libelle = Texte::nouveau("nom de la fonction", libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        peut_regler(&d, &CibleAffectation::Fonction(code.into()))?;
        let id = fonction_active(&mut tx, ctx, code).await?;
        let actuel = sqlx::query_scalar!("SELECT libelle FROM fonction WHERE id = $1", id)
            .fetch_one(&mut *tx)
            .await?;
        if actuel != avant {
            return Err(Erreur::modifiee_entre_temps());
        }
        if actuel == libelle.as_str() {
            return Ok(());
        }
        nom_libre(&mut tx, ctx, &libelle, Some(code)).await?;
        let photo_avant = photo(&mut tx, TableTracee::Fonction, id).await?;
        sqlx::query!(
            "UPDATE fonction SET libelle = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
            id,
            libelle.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tracer(
            &mut tx,
            ctx,
            TableTracee::Fonction,
            id,
            Action::Modification,
            photo_avant,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_code_vient_du_nom() {
        assert_eq!(code_depuis("Surveillant général"), "surveillant_general");
        assert_eq!(
            code_depuis("Directeur des études (lycée)"),
            "directeur_des_etudes_lycee"
        );
        assert_eq!(code_depuis("ߒߞߏ"), "fonction");
    }

    #[test]
    fn a_chacun_les_droits_qui_lui_servent() {
        let r = |c: &str| CibleAffectation::Role(c.into());
        assert!(a_un_sens(&r("parent"), "portail.demande_envoyer"));
        assert!(!a_un_sens(&r("eleve"), "portail.demande_envoyer"));
        assert!(!a_un_sens(&r("parent"), "eleve.gerer"));
        assert!(!a_un_sens(&r("secretaire"), "portail.notes_consulter"));
        assert!(!a_un_sens(&r("secretaire"), "absence.saisir_siennes"));
        assert!(a_un_sens(&r("enseignant"), "absence.saisir_siennes"));
        assert!(!a_un_sens(
            &CibleAffectation::Fonction("econome".into()),
            "absence.saisir_siennes"
        ));
    }
}
