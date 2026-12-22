//! Comptes : connexion, activation, création de secours (SERVICES.md, tranche 6a ; D77, D84).

use domaine::connexion::{
    EtatDuCompte, Identifiant, normaliser_code_activation, verifier_connexion,
    verifier_mot_de_passe,
};
use domaine::droits::{Cible, peut_affecter};
use domaine::id::UtilisateurId;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::affectations::{CibleAffectation, affecter_dans};
use super::droits;
use crate::contexte::{self, Contexte};
use crate::rejouer;
use crate::{Erreur, securite};

/// Comment le compte s'ouvrira : un mot de passe déjà choisi, ou un code d'activation remis
/// en main propre. Préparé **avant** la transaction : Argon2 est lent exprès.
pub(crate) struct Ouverture {
    mot_de_passe_hash: Option<String>,
    code_activation_hash: Option<String>,
    /// À remettre à la personne ; la base n'en garde que l'empreinte.
    pub code_activation: Option<String>,
}

pub(crate) fn preparer_ouverture(mot_de_passe: Option<&str>) -> Result<Ouverture, Erreur> {
    match mot_de_passe {
        Some(m) => {
            verifier_mot_de_passe(m)?;
            Ok(Ouverture {
                mot_de_passe_hash: Some(securite::hacher(m)?),
                code_activation_hash: None,
                code_activation: None,
            })
        }
        None => {
            let code = securite::code_activation()?;
            Ok(Ouverture {
                mot_de_passe_hash: None,
                code_activation_hash: Some(securite::hacher(&code)?),
                code_activation: Some(code),
            })
        }
    }
}

/// Un compte à créer, valeurs déjà vérifiées.
pub(crate) struct NouveauCompte {
    pub nom: Texte,
    pub prenom: Texte,
    pub identifiant: Identifiant,
}

impl NouveauCompte {
    pub fn verifier(nom: &str, prenom: &str, identifiant: &str) -> Result<Self, Erreur> {
        Ok(Self {
            nom: Texte::nouveau("nom", nom)?,
            prenom: Texte::nouveau("prénom", prenom)?,
            identifiant: Identifiant::nouveau(identifiant)?,
        })
    }
}

/// Insère le compte. `auteur` vide : le compte est son propre auteur (installation).
pub(crate) async fn inserer_compte(
    cx: &mut PgConnection,
    compte: &NouveauCompte,
    ouverture: &Ouverture,
    auteur: Option<UtilisateurId>,
    appareil: Option<Uuid>,
) -> Result<UtilisateurId, Erreur> {
    let id = Uuid::now_v7();
    let deja: bool = sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM utilisateur WHERE identifiant = $1 AND deleted_at IS NULL) AS \"existe!\"", compte.identifiant.as_str())
    .fetch_one(&mut *cx)
    .await?;
    if deja {
        return Err(Erreur::metier(
            "IDENTIFIANT_DEJA_UTILISE",
            "Cet identifiant est déjà utilisé. Si la personne a déjà un compte, la rattacher plutôt que d'en créer un second.",
        ));
    }
    sqlx::query!(
        "INSERT INTO utilisateur (id, nom, prenom, identifiant, telephone, email,
                                  mot_de_passe_hash, code_activation_hash, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        id,
        compte.nom.as_str(),
        compte.prenom.as_str(),
        compte.identifiant.as_str(),
        compte.identifiant.telephone().map(|t| t.as_str()),
        compte.identifiant.email().map(|e| e.as_str()),
        ouverture.mot_de_passe_hash.as_deref(),
        ouverture.code_activation_hash.as_deref(),
        auteur.map_or(id, |a| a.0),
        appareil
    )
    .execute(&mut *cx)
    .await?;
    Ok(UtilisateurId(id))
}

/// Vérifie une connexion avec les seules données de l'école (pas besoin d'Internet).
/// Renvoie le compte accepté ; les jetons de session sont l'affaire du serveur HTTP.
pub async fn se_connecter(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
) -> Result<UtilisateurId, Erreur> {
    let mut cx = pool.acquire().await?;
    let (ecole, _) = contexte::installation(&mut cx).await?;
    let ligne: Option<(Uuid, bool, Option<String>, bool)> = match Identifiant::nouveau(identifiant)
    {
        Err(_) => None,
        Ok(i) => {
            sqlx::query!("SELECT u.id, u.actif, u.mot_de_passe_hash,
                        EXISTS (SELECT 1 FROM affectation a
                                 WHERE a.utilisateur_id = u.id AND a.ecole_id = $2
                                   AND a.actif AND a.deleted_at IS NULL
                                   AND a.date_debut <= current_date
                                   AND (a.date_fin IS NULL OR a.date_fin > current_date)) AS \"a_un_acces!\"
                   FROM utilisateur u WHERE u.identifiant = $1 AND u.deleted_at IS NULL", i.as_str(), ecole.0).map(|r| (r.id, r.actif, r.mot_de_passe_hash, r.a_un_acces))
            .fetch_optional(&mut *cx)
            .await?
        }
    };
    let (id, etat) = match ligne {
        None => {
            securite::verifier_factice(mot_de_passe);
            (None, EtatDuCompte::default())
        }
        Some((id, actif, empreinte, a_un_acces)) => {
            let correct = match &empreinte {
                Some(e) => securite::verifier(e, mot_de_passe),
                None => {
                    securite::verifier_factice(mot_de_passe);
                    false
                }
            };
            (
                Some(id),
                EtatDuCompte {
                    existe: true,
                    actif,
                    mot_de_passe_defini: empreinte.is_some(),
                    mot_de_passe_correct: correct,
                    a_un_acces,
                },
            )
        }
    };
    match (verifier_connexion(etat), id) {
        (Ok(()), Some(id)) => Ok(UtilisateurId(id)),
        (Err(refus), _) => Err(Erreur::metier(refus.code(), refus.message())),
        (Ok(()), None) => unreachable!("un compte accepté existe"),
    }
}

/// Première connexion d'un compte créé par l'école : le code devient un mot de passe, et
/// ne resservira pas.
pub async fn activer_compte(
    pool: &PgPool,
    identifiant: &str,
    code: &str,
    mot_de_passe: &str,
) -> Result<UtilisateurId, Erreur> {
    verifier_mot_de_passe(mot_de_passe)?;
    let empreinte = securite::hacher(mot_de_passe)?;
    let aucun = || {
        Erreur::metier(
            "AUCUN_COMPTE_A_ACTIVER",
            "Aucun compte à activer avec cet identifiant.",
        )
    };
    let identifiant = Identifiant::nouveau(identifiant).map_err(|_| aucun())?;

    let mut tx = pool.begin().await?;
    let ligne: Option<(Uuid, Option<String>)> = sqlx::query!("SELECT id, code_activation_hash FROM utilisateur WHERE identifiant = $1 AND deleted_at IS NULL FOR UPDATE", identifiant.as_str()).map(|r| (r.id, r.code_activation_hash))
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, Some(code_hash))) = ligne else {
        return Err(aucun());
    };
    if !securite::verifier(&code_hash, &normaliser_code_activation(code)) {
        return Err(Erreur::metier(
            "CODE_ACTIVATION_INCORRECT",
            "Code d'activation incorrect.",
        ));
    }
    sqlx::query!(
        "UPDATE utilisateur
            SET mot_de_passe_hash = $2, code_activation_hash = NULL, modifie_par = $1,
                appareil_id = (SELECT appareil_id FROM installation)
          WHERE id = $1",
        id,
        empreinte
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(UtilisateurId(id))
}

/// Demande de création d'un compte par l'école (chemin de secours, D84).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeCompte {
    pub nom: String,
    pub prenom: String,
    pub identifiant: String,
    pub role: String,
    /// Absent : un code d'activation est produit, à remettre en main propre.
    pub mot_de_passe: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CompteCree {
    pub utilisateur_id: UtilisateurId,
    pub code_activation: Option<String>,
}

/// Ouvre un compte à un membre du personnel et lui donne son rôle.
pub async fn creer_compte_secours(
    pool: &PgPool,
    ctx: &Contexte,
    demande: &DemandeCompte,
) -> Result<CompteCree, Erreur> {
    rejouer!(async { creer_compte_secours_une_fois(pool, ctx, demande).await }).await
}

async fn creer_compte_secours_une_fois(
    pool: &PgPool,
    ctx: &Contexte,
    demande: &DemandeCompte,
) -> Result<CompteCree, Erreur> {
    let compte = NouveauCompte::verifier(&demande.nom, &demande.prenom, &demande.identifiant)?;
    let mut tx = pool.begin().await?;
    droits::verrouiller(&mut tx, ctx.ecole_id).await?;
    let d = droits::de(&mut tx, ctx).await?;
    peut_affecter(
        &d.catalogue,
        &d.situation,
        false,
        Cible::Role(&demande.role),
    )?;
    // Les droits vérifiés, on peut payer le coût d'Argon2. La transaction reste ouverte :
    // l'opération est rare et le verrou ne bloque que les changements de droits de l'école.
    let ouverture = preparer_ouverture(demande.mot_de_passe.as_deref())?;
    let utilisateur = inserer_compte(
        &mut tx,
        &compte,
        &ouverture,
        Some(ctx.utilisateur_id),
        Some(ctx.appareil_id.0),
    )
    .await?;
    affecter_dans(
        &mut tx,
        ctx,
        utilisateur.0,
        &CibleAffectation::Role(demande.role.clone()),
    )
    .await?;
    tx.commit().await?;
    Ok(CompteCree {
        utilisateur_id: utilisateur,
        code_activation: ouverture.code_activation,
    })
}
