//! La première installation d'une école, depuis l'application et sans aucune commande (D-117).
//! Ce que l'écran montre avant toute connexion, sur l'ordinateur du serveur seulement.

use domaine::enums::{StatutJuridique, TypeEnseignement};
use domaine::valeurs::Telephone;
use sqlx::PgPool;

use super::ecole::Choix;
use super::personnel::code_lisible;
use super::{nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::etablissement::{
    DemandeInstallation, DirecteurAttendu, directeur_attendu, refaire_code_directeur,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatServeur {
    /// Aucune école ici : la créer.
    ACreer,
    /// L'école existe, mais le directeur n'est jamais entré.
    DirecteurAttendu,
    Installe,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CycleAuChoix {
    pub cycle: String,
    pub libelle: String,
    /// « 1ère année à 6ème année ».
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Attendu {
    pub nom_affiche: String,
    pub identifiant: String,
    pub phrase: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranPremiere {
    pub etat: EtatServeur,
    pub ecole: Option<String>,
    pub statuts: Vec<Choix<StatutJuridique>>,
    pub enseignements: Vec<Choix<TypeEnseignement>>,
    pub cycles: Vec<CycleAuChoix>,
    pub directeur: Option<Attendu>,
}

/// Le code à remettre au directeur, montré une fois.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RemiseDirecteur {
    pub nom_affiche: String,
    pub identifiant: String,
    /// « AB12 CD34 ».
    pub code: String,
    pub phrase: &'static str,
}

pub fn remise(nom: &str, prenom: &str, identifiant: &str, code: &str) -> RemiseDirecteur {
    RemiseDirecteur {
        nom_affiche: nom_affiche(nom, prenom, None),
        identifiant: telephone_affiche(identifiant),
        code: code_lisible(code),
        phrase: "À noter et à remettre en main propre : ce code ne sera plus montré. À la première connexion, il se change en mot de passe.",
    }
}

pub async fn ecran(pool: &PgPool) -> Result<EcranPremiere, Erreur> {
    let mut cx = pool.acquire().await?;
    let ecole =
        sqlx::query_scalar!("SELECT e.nom FROM installation i JOIN ecole e ON e.id = i.ecole_id")
            .fetch_optional(&mut *cx)
            .await?;
    if ecole.is_some() {
        let directeur = directeur_attendu(&mut cx).await?.map(attendu);
        return Ok(EcranPremiere {
            etat: if directeur.is_some() {
                EtatServeur::DirecteurAttendu
            } else {
                EtatServeur::Installe
            },
            ecole,
            statuts: vec![],
            enseignements: vec![],
            cycles: vec![],
            directeur,
        });
    }
    let cycles = sqlx::query!(
        r#"SELECT c.code, c.libelle,
                  (SELECT n.libelle FROM niveau n WHERE n.cycle_id = c.id AND n.actif AND n.deleted_at IS NULL
                    ORDER BY n.ordre LIMIT 1) AS premier,
                  (SELECT n.libelle FROM niveau n WHERE n.cycle_id = c.id AND n.actif AND n.deleted_at IS NULL
                    ORDER BY n.ordre DESC LIMIT 1) AS dernier
             FROM cycle c WHERE c.actif AND c.deleted_at IS NULL ORDER BY c.ordre"#
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(EcranPremiere {
        etat: EtatServeur::ACreer,
        ecole: None,
        statuts: super::ecole::statuts(),
        enseignements: super::ecole::enseignements(),
        cycles: cycles
            .into_iter()
            .map(|c| CycleAuChoix {
                detail: super::ecole::etendue(c.premier, c.dernier).unwrap_or_default(),
                cycle: c.code,
                libelle: c.libelle,
            })
            .collect(),
        directeur: None,
    })
}

fn attendu(d: DirecteurAttendu) -> Attendu {
    let nom = nom_affiche(&d.nom, &d.prenom, None);
    Attendu {
        phrase: format!(
            "{nom} n'est pas encore entré : avec le code remis, choisir un mot de passe."
        ),
        identifiant: telephone_affiche(&d.identifiant),
        nom_affiche: nom,
    }
}

/// Ce que l'écran demande de plus que l'installation elle-même.
pub fn verifier(d: &DemandeInstallation) -> Result<(), Erreur> {
    // **[HYPOTHÈSE]** Une école ouvre au moins un cycle ; les autres s'ajoutent à « L'école ».
    if d.cycles.is_empty() {
        return Err(Erreur::validation(
            "CYCLE_MANQUANT",
            "Choisir au moins un cycle : les autres s'ajoutent plus tard.",
        ));
    }
    // **[AMÉLIORATION]** Un numéro mal tapé ne devient pas un identifiant que personne ne retrouvera.
    let i = d.directeur_identifiant.trim();
    if i.chars().any(|c| c.is_ascii_digit()) && !i.chars().any(char::is_alphabetic) {
        Telephone::nouveau(i)?;
    }
    Ok(())
}

/// Un autre code pour le premier directeur, tant que personne n'est jamais entré.
pub async fn nouveau_code(pool: &PgPool) -> Result<RemiseDirecteur, Erreur> {
    let (d, code) = refaire_code_directeur(pool).await?;
    Ok(remise(&d.nom, &d.prenom, &d.identifiant, &code))
}
