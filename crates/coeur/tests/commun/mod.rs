//! Outils partagés par les tests d'intégration : base migrée et données minimales.
#![allow(dead_code)]

pub mod accueil;
pub mod edt;
pub mod notes;
pub mod portail;

use coeur::base::{Serveur, migrateur};
use sqlx::PgPool;
use uuid::Uuid;

pub fn id() -> Uuid {
    Uuid::now_v7()
}

pub async fn migrer(pool: &PgPool, serveur: Serveur) {
    migrateur(serveur).run(pool).await.expect("migrations");
}

/// Exécute une instruction et renvoie l'erreur traduite par le cœur.
pub async fn refus(pool: &PgPool, sql: &str) -> coeur::Erreur {
    match sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
    {
        Ok(_) => panic!("l'instruction aurait dû être refusée : {sql}"),
        Err(e) => coeur::Erreur::from(e),
    }
}

/// Clôture l'année sans ses conditions de fin d'année (périodes clôturées, décisions) : pour
/// tester une année clôturée sans dérouler toute l'année.
pub async fn cloturer_d_office(pool: &PgPool, annee: Uuid) {
    executer(
        pool,
        "ALTER TABLE annee_scolaire DISABLE TRIGGER annee_scolaire_verifier_cloture",
    )
    .await;
    executer(
        pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{annee}' AND statut = 'preparation'"
        ),
    )
    .await;
    executer(
        pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'cloturee', cloturee_le = now(), cloturee_par = modifie_par
              WHERE id = '{annee}'"
        ),
    )
    .await;
    executer(
        pool,
        "ALTER TABLE annee_scolaire ENABLE TRIGGER annee_scolaire_verifier_cloture",
    )
    .await;
}

/// Une décision « redouble » pour chaque élève encore inscrit, sans passer par le service
/// (qui demande un calendrier clôturé) : pour clôturer une année dans les tests d'avant E3.
pub async fn decider_d_office(pool: &PgPool) {
    executer(
        pool,
        "INSERT INTO decision_fin_annee (id, ecole_id, annee_scolaire_id, inscription_id, decision,
                                         base_notation, niveau_suivant_id, date_decision)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, 'redouble', 20, niveau_id, date_entree
           FROM inscription i
          WHERE statut = 'inscrit' AND deleted_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM decision_fin_annee d WHERE d.inscription_id = i.id
                              AND d.deleted_at IS NULL)",
    )
    .await;
}

pub async fn executer(pool: &PgPool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql} : {e}"));
}

pub async fn ecole(pool: &PgPool) -> Uuid {
    let e = id();
    executer(
        pool,
        &format!("INSERT INTO ecole (id, nom, statut_juridique, type_enseignement) VALUES ('{e}', 'École {e}', 'prive', 'general')"),
    )
    .await;
    e
}

pub async fn role(pool: &PgPool, code: &str, portee: &str, mode_acces: &str) -> Uuid {
    let r = id();
    executer(
        pool,
        &format!(
            "INSERT INTO role (id, code, libelle, portee, portail, mode_acces)
             VALUES ('{r}', '{code}', '{code}', '{portee}', 'administration', '{mode_acces}')"
        ),
    )
    .await;
    r
}

pub async fn permission(pool: &PgPool, code: &str, verrouillee: bool) -> Uuid {
    let p = id();
    executer(
        pool,
        &format!(
            "INSERT INTO permission (id, code, libelle, module, portee, verrouillee)
             VALUES ('{p}', '{code}', '{code}', 'test', 'ecole', {verrouillee})"
        ),
    )
    .await;
    p
}

pub async fn utilisateur(pool: &PgPool) -> Uuid {
    let u = id();
    executer(
        pool,
        &format!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, mot_de_passe_hash)
             VALUES ('{u}', 'Camara', 'Aïssatou', 'u{u}', 'hash')"
        ),
    )
    .await;
    u
}

pub const MOT_DE_PASSE: &str = "rentree2026";

pub async fn compter(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql} : {e}"))
}

/// Un serveur d'école installé ; renvoie le contexte du directeur sur l'appareil serveur.
pub async fn installer(pool: &PgPool) -> coeur::contexte::Contexte {
    use coeur::etablissement::{DemandeInstallation, installer_ecole};
    use domaine::enums::{StatutJuridique, TypeEnseignement};
    migrer(pool, Serveur::Ecole).await;
    let i = installer_ecole(
        pool,
        &DemandeInstallation {
            nom_ecole: "Groupe scolaire Kaloum".into(),
            statut_juridique: StatutJuridique::Prive,
            type_enseignement: TypeEnseignement::General,
            cycles: vec!["PRIMAIRE".into()],
            localite: None,
            directeur_nom: "Bah".into(),
            directeur_prenom: "Mamadou".into(),
            directeur_identifiant: "622000111".into(),
            directeur_mot_de_passe: Some(MOT_DE_PASSE.into()),
        },
    )
    .await
    .expect("installation");
    coeur::contexte::Contexte {
        ecole_id: i.ecole_id,
        utilisateur_id: i.directeur_id,
        appareil_id: i.appareil_id,
        geste: None,
    }
}

/// Un membre du personnel créé par `ctx` avec ce rôle ; renvoie son contexte.
pub async fn membre(
    pool: &PgPool,
    ctx: &coeur::contexte::Contexte,
    identifiant: &str,
    role: &str,
) -> coeur::contexte::Contexte {
    let cree = coeur::acces::creer_compte_secours(
        pool,
        ctx,
        &coeur::acces::DemandeCompte {
            nom: "Camara".into(),
            prenom: identifiant.into(),
            identifiant: identifiant.into(),
            role: role.into(),
            mot_de_passe: Some(MOT_DE_PASSE.into()),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("compte {identifiant} : {e:?}"));
    coeur::contexte::Contexte {
        utilisateur_id: cree.utilisateur_id,
        ..*ctx
    }
}
