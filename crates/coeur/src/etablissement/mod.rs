//! L'établissement : installation du serveur d'école (SERVICES.md, tranche 6a).

use domaine::enums::{StatutJuridique, TypeAppareil, TypeEnseignement};
use domaine::id::{AppareilId, EcoleId, UtilisateurId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::acces::comptes::{NouveauCompte, Ouverture, inserer_compte, preparer_ouverture};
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

#[derive(Debug, Clone, serde::Deserialize)]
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

#[derive(Debug, Clone, serde::Serialize)]
pub struct Installation {
    pub ecole_id: EcoleId,
    pub appareil_id: AppareilId,
    pub directeur_id: UtilisateurId,
    pub code_activation: Option<String>,
}

impl Installation {
    /// Le directeur, sur le serveur : pour ce qui naît avec l'école (son premier poste).
    pub fn contexte(&self) -> Contexte {
        Contexte {
            ecole_id: self.ecole_id,
            utilisateur_id: self.directeur_id,
            appareil_id: self.appareil_id,
            geste: None,
        }
    }
}

/// Une demande relue, mot de passe déjà haché : c'est lent exprès, donc **avant** la transaction.
pub struct InstallationPrete {
    nom: Texte,
    directeur: NouveauCompte,
    ouverture: Ouverture,
}

pub fn preparer_installation(d: &DemandeInstallation) -> Result<InstallationPrete, Erreur> {
    Ok(InstallationPrete {
        nom: Texte::nouveau("nom de l'école", &d.nom_ecole)?,
        directeur: NouveauCompte::verifier(
            &d.directeur_nom,
            &d.directeur_prenom,
            &d.directeur_identifiant,
        )?,
        ouverture: preparer_ouverture(d.directeur_mot_de_passe.as_deref())?,
    })
}

/// Première mise en route d'une école, sans Internet. Le premier directeur ne peut être
/// nommé par personne : c'est l'installation qui le crée (D81).
pub async fn installer_ecole(
    pool: &PgPool,
    d: &DemandeInstallation,
) -> Result<Installation, Erreur> {
    let prete = preparer_installation(d)?;
    let mut tx = pool.begin().await?;
    let i = installer_ecole_dans(&mut tx, d, prete).await?;
    tx.commit().await?;
    tracing::info!(ecole_id = %i.ecole_id, "école installée");
    Ok(i)
}

/// [`installer_ecole`] dans une transaction ouverte, pour qu'un appelant y ajoute ce qui doit
/// naître avec l'école (D-117 : le premier poste, sa clé).
pub async fn installer_ecole_dans(
    tx: &mut PgConnection,
    d: &DemandeInstallation,
    prete: InstallationPrete,
) -> Result<Installation, Erreur> {
    let InstallationPrete {
        nom,
        directeur,
        ouverture,
    } = prete;
    sqlx::query!("SELECT pg_advisory_xact_lock($1)", VERROU_INSTALLATION)
        .execute(&mut *tx)
        .await?;
    let deja: bool =
        sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM installation) AS \"existe!\"")
            .fetch_one(&mut *tx)
            .await?;
    if deja {
        return Err(Erreur::metier(
            "DEJA_INSTALLE",
            "Ce serveur est déjà installé : un serveur d'école n'en sert qu'une.",
        ));
    }
    referentiels::charger_si_vide(&mut *tx).await?;

    let localite: Option<Uuid> = match &d.localite {
        None => None,
        Some(code) => Some(
            sqlx::query_scalar!(
                "SELECT id FROM localite WHERE code = $1 AND actif AND deleted_at IS NULL",
                code
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| {
                Erreur::validation("LOCALITE_INCONNUE", format!("Localité inconnue : {code}."))
            })?,
        ),
    };
    let cycles: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT id, code FROM cycle WHERE code = ANY($1) AND actif AND deleted_at IS NULL",
        &d.cycles
    )
    .map(|r| (r.id, r.code))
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
    let directeur_id = inserer_compte(&mut *tx, &directeur, &ouverture, None, None).await?;
    let ecole_id = EcoleId::nouveau();
    sqlx::query!(
        "INSERT INTO ecole (id, nom, statut_juridique, type_enseignement, localite_id, modifie_par)
         VALUES ($1, $2, $3, $4, $5, $6)",
        ecole_id.0,
        nom.as_str(),
        d.statut_juridique.as_str(),
        d.type_enseignement.as_str(),
        localite,
        directeur_id.0
    )
    .execute(&mut *tx)
    .await?;
    let appareil_id = AppareilId::nouveau();
    sqlx::query!(
        "INSERT INTO appareil (id, ecole_id, nom, code, type, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $1)",
        appareil_id.0,
        ecole_id.0,
        format!("Serveur de {}", nom.as_str()),
        CODE_SERVEUR,
        TypeAppareil::ServeurEcole.as_str(),
        directeur_id.0
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO installation (ecole_id, appareil_id) VALUES ($1, $2)",
        ecole_id.0,
        appareil_id.0
    )
    .execute(&mut *tx)
    .await?;

    let ctx = Contexte {
        ecole_id,
        utilisateur_id: directeur_id,
        appareil_id,
        geste: None,
    };
    for (cycle, _) in &cycles {
        sqlx::query!("INSERT INTO ecole_cycle (id, ecole_id, cycle_id, modifie_par, appareil_id) VALUES ($1, $2, $3, $4, $5)", Uuid::now_v7(), ecole_id.0, cycle, directeur_id.0, appareil_id.0)
        .execute(&mut *tx)
        .await?;
    }
    let affectation = Uuid::now_v7();
    let insere = sqlx::query!("INSERT INTO affectation (id, utilisateur_id, ecole_id, role_id, date_debut, modifie_par, appareil_id)
         SELECT $1, $2, $3, id, current_date, $2, $4 FROM role WHERE code = 'directeur' AND actif", affectation, directeur_id.0, ecole_id.0, appareil_id.0)
    .execute(&mut *tx)
    .await?;
    if insere.rows_affected() != 1 {
        return Err(Erreur::Introuvable {
            entite: "rôle directeur",
        });
    }
    tracer(
        &mut *tx,
        &ctx,
        TableTracee::Affectation,
        affectation,
        Action::Creation,
        None,
    )
    .await?;
    Ok(Installation {
        ecole_id,
        appareil_id,
        directeur_id,
        code_activation: ouverture.code_activation,
    })
}

/// Le directeur créé à l'installation, tant que personne n'a encore choisi de mot de passe.
#[derive(Debug, Clone)]
pub struct DirecteurAttendu {
    pub utilisateur_id: UtilisateurId,
    pub nom: String,
    pub prenom: String,
    pub identifiant: String,
}

/// Personne n'est encore jamais entré : aucun compte de cette base n'a de mot de passe.
pub async fn directeur_attendu(cx: &mut PgConnection) -> Result<Option<DirecteurAttendu>, Erreur> {
    Ok(sqlx::query!(
        "SELECT u.id, u.nom, u.prenom, u.identifiant
           FROM installation i
           JOIN affectation a ON a.ecole_id = i.ecole_id AND a.actif AND a.deleted_at IS NULL
           JOIN role r ON r.id = a.role_id AND r.code = 'directeur'
           JOIN utilisateur u ON u.id = a.utilisateur_id AND u.actif AND u.deleted_at IS NULL
          WHERE NOT EXISTS (SELECT 1 FROM utilisateur p WHERE p.mot_de_passe_hash IS NOT NULL)
          ORDER BY u.id LIMIT 1"
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|r| DirecteurAttendu {
        utilisateur_id: UtilisateurId(r.id),
        nom: r.nom,
        prenom: r.prenom,
        identifiant: r.identifiant,
    }))
}

/// **[AMÉLIORATION]** (D-117) Le code du premier directeur, perdu avant d'avoir servi : sans
/// lui personne n'entrerait plus dans l'école, et personne ne peut en donner un autre. Permis
/// seulement tant que **personne** n'a jamais choisi de mot de passe ; l'ancien code ne vaut plus.
pub async fn refaire_code_directeur(pool: &PgPool) -> Result<(DirecteurAttendu, String), Erreur> {
    let code = crate::securite::code_activation()?;
    let empreinte = crate::securite::hacher(&code)?;
    let mut tx = pool.begin().await?;
    sqlx::query!("SELECT pg_advisory_xact_lock($1)", VERROU_INSTALLATION)
        .execute(&mut *tx)
        .await?;
    let refus = || {
        Erreur::metier(
            "CODE_DEJA_SERVI",
            "Le directeur a déjà choisi son mot de passe : entrer avec, ou voir avec lui.",
        )
    };
    let d = directeur_attendu(&mut tx).await?.ok_or_else(refus)?;
    // Le code perdu peut servir au même moment : le mot de passe choisi gagne.
    let change = sqlx::query!(
        "UPDATE utilisateur
            SET code_activation_hash = $2, modifie_par = $1,
                appareil_id = (SELECT appareil_id FROM installation)
          WHERE id = $1 AND mot_de_passe_hash IS NULL",
        d.utilisateur_id.0,
        empreinte
    )
    .execute(&mut *tx)
    .await?;
    if change.rows_affected() != 1 {
        return Err(refus());
    }
    tx.commit().await?;
    Ok((d, code))
}
