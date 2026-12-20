//! L'établissement : installation du serveur d'école (SERVICES.md, tranche 6a).

use domaine::enums::{StatutJuridique, TypeAppareil, TypeEnseignement};
use domaine::id::{AppareilId, EcoleId, UtilisateurId};
use domaine::valeurs::Texte;
use sqlx::PgPool;
use uuid::Uuid;

use crate::acces::comptes::{NouveauCompte, inserer_compte, preparer_ouverture};
use crate::acces::trace::{Action, TableTracee, tracer};
use crate::contexte::Contexte;
use crate::{Erreur, referentiels};

pub mod lecture;
pub mod structure;

/// Code de l'appareil serveur, comme dans la référence. Il entre dans les numéros de reçus.
pub const CODE_SERVEUR: &str = "SRV";

/// Verrou consultatif de l'installation : deux installations simultanées sur une base neuve
/// ne peuvent pas se croiser.
const VERROU_INSTALLATION: i64 = 7_340_120_002;

#[derive(Debug, Clone)]
pub struct DemandeInstallation {
    pub nom_ecole: String,
    pub statut_juridique: StatutJuridique,
    pub type_enseignement: TypeEnseignement,
    /// Codes nationaux des cycles proposés (`PRIMAIRE`, `COLLEGE`…).
    pub cycles: Vec<String>,
    /// Code de la localité ; facultative tant que le référentiel est incomplet (D166).
    pub localite: Option<String>,
    pub directeur_nom: String,
    pub directeur_prenom: String,
    pub directeur_identifiant: String,
    /// Absent : un code d'activation est produit (mieux qu'un mot de passe écrit dans un
    /// fichier d'installation).
    pub directeur_mot_de_passe: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Installation {
    pub ecole_id: EcoleId,
    pub appareil_id: AppareilId,
    pub directeur_id: UtilisateurId,
    pub code_activation: Option<String>,
}

/// Première mise en route d'une école, sans Internet. Le premier directeur ne peut être
/// nommé par personne : c'est l'installation qui le crée (D81).
pub async fn installer_ecole(
    pool: &PgPool,
    d: &DemandeInstallation,
) -> Result<Installation, Erreur> {
    let nom = Texte::nouveau("nom de l'école", &d.nom_ecole)?;
    let directeur = NouveauCompte::verifier(
        &d.directeur_nom,
        &d.directeur_prenom,
        &d.directeur_identifiant,
    )?;
    let ouverture = preparer_ouverture(d.directeur_mot_de_passe.as_deref())?;

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(VERROU_INSTALLATION)
        .execute(&mut *tx)
        .await?;
    let deja: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM installation)")
        .fetch_one(&mut *tx)
        .await?;
    if deja {
        return Err(Erreur::metier(
            "DEJA_INSTALLE",
            "Ce serveur est déjà installé : un serveur d'école n'en sert qu'une.",
        ));
    }
    referentiels::charger_si_vide(&mut tx).await?;

    let localite: Option<Uuid> = match &d.localite {
        None => None,
        Some(code) => Some(
            sqlx::query_scalar(
                "SELECT id FROM localite WHERE code = $1 AND actif AND deleted_at IS NULL",
            )
            .bind(code)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| {
                Erreur::validation("LOCALITE_INCONNUE", format!("Localité inconnue : {code}."))
            })?,
        ),
    };
    let cycles: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, code FROM cycle WHERE code = ANY($1) AND actif AND deleted_at IS NULL",
    )
    .bind(&d.cycles)
    .fetch_all(&mut *tx)
    .await?;
    if let Some(inconnu) = d
        .cycles
        .iter()
        .find(|c| !cycles.iter().any(|(_, code)| code == *c))
    {
        return Err(Erreur::validation(
            "CYCLE_INCONNU",
            format!("Cycle inconnu : {inconnu}."),
        ));
    }

    // Le compte d'abord (son propre auteur), puis l'école, puis l'appareil serveur. Le compte
    // et l'école sont écrits avant que l'appareil existe : leur `appareil_id` reste vide.
    let directeur_id = inserer_compte(&mut tx, &directeur, &ouverture, None, None).await?;
    let ecole_id = EcoleId::nouveau();
    sqlx::query(
        "INSERT INTO ecole (id, nom, statut_juridique, type_enseignement, localite_id, modifie_par)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(ecole_id.0)
    .bind(nom.as_str())
    .bind(d.statut_juridique.as_str())
    .bind(d.type_enseignement.as_str())
    .bind(localite)
    .bind(directeur_id.0)
    .execute(&mut *tx)
    .await?;
    let appareil_id = AppareilId::nouveau();
    sqlx::query(
        "INSERT INTO appareil (id, ecole_id, nom, code, type, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $1)",
    )
    .bind(appareil_id.0)
    .bind(ecole_id.0)
    .bind(format!("Serveur de {}", nom.as_str()))
    .bind(CODE_SERVEUR)
    .bind(TypeAppareil::ServeurEcole.as_str())
    .bind(directeur_id.0)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO installation (ecole_id, appareil_id) VALUES ($1, $2)")
        .bind(ecole_id.0)
        .bind(appareil_id.0)
        .execute(&mut *tx)
        .await?;

    let ctx = Contexte {
        ecole_id,
        utilisateur_id: directeur_id,
        appareil_id,
    };
    for (cycle, _) in &cycles {
        sqlx::query(
            "INSERT INTO ecole_cycle (id, ecole_id, cycle_id, modifie_par, appareil_id) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(Uuid::now_v7())
        .bind(ecole_id.0)
        .bind(cycle)
        .bind(directeur_id.0)
        .bind(appareil_id.0)
        .execute(&mut *tx)
        .await?;
    }
    let affectation = Uuid::now_v7();
    let insere = sqlx::query(
        "INSERT INTO affectation (id, utilisateur_id, ecole_id, role_id, date_debut, modifie_par, appareil_id)
         SELECT $1, $2, $3, id, current_date, $2, $4 FROM role WHERE code = 'directeur' AND actif",
    )
    .bind(affectation)
    .bind(directeur_id.0)
    .bind(ecole_id.0)
    .bind(appareil_id.0)
    .execute(&mut *tx)
    .await?;
    if insere.rows_affected() != 1 {
        return Err(Erreur::Introuvable {
            entite: "rôle directeur",
        });
    }
    tracer(
        &mut tx,
        &ctx,
        TableTracee::Affectation,
        affectation,
        Action::Creation,
        None,
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%ecole_id, "école installée");
    Ok(Installation {
        ecole_id,
        appareil_id,
        directeur_id,
        code_activation: ouverture.code_activation,
    })
}
