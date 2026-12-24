//! Le schéma de chaque serveur : tables attendues, portées, traductions des contraintes.

mod commun;

use std::collections::BTreeSet;

use coeur::base::{Serveur, migrateur};
use coeur::erreur::traduction;
use coeur::portee::{self, tables_de};
use sqlx::PgPool;

async fn tables_de_la_base(pool: &PgPool) -> BTreeSet<String> {
    sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
          WHERE table_schema = current_schema() AND table_type = 'BASE TABLE'
            AND table_name <> '_sqlx_migrations'",
    )
    .fetch_all(pool)
    .await
    .expect("tables")
    .into_iter()
    .collect()
}

async fn verifier_tables(pool: PgPool, serveur: Serveur) {
    commun::migrer(&pool, serveur).await;
    let presentes = tables_de_la_base(&pool).await;
    let attendues: BTreeSet<String> = tables_de(serveur).map(|t| t.nom.to_owned()).collect();

    let sans_portee: Vec<_> = presentes
        .iter()
        .filter(|t| portee::table(t).is_none())
        .collect();
    assert!(
        sans_portee.is_empty(),
        "tables sans portée déclarée : {sans_portee:?}"
    );
    assert_eq!(
        presentes, attendues,
        "{serveur:?} : tables présentes ≠ tables attendues"
    );
}

#[sqlx::test(migrations = false)]
async fn le_serveur_ecole_a_exactement_ses_tables(pool: PgPool) {
    verifier_tables(pool, Serveur::Ecole).await;
}

#[sqlx::test(migrations = false)]
async fn le_serveur_cloud_a_exactement_ses_tables(pool: PgPool) {
    verifier_tables(pool, Serveur::Cloud).await;
    // L'identité d'installation n'existe que dans l'école.
}

#[sqlx::test(migrations = false)]
async fn les_migrations_rejouees_ne_changent_rien(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    migrateur(Serveur::Ecole)
        .run(&pool)
        .await
        .expect("second passage");
}

/// Chaque contrainte nommée (unicité, vérification, exclusion), chaque index unique et
/// chaque code levé par un déclencheur a une traduction en erreur du cœur.
async fn verifier_traductions(pool: PgPool, serveur: Serveur) {
    commun::migrer(&pool, serveur).await;

    let contraintes: Vec<String> = sqlx::query_scalar(
        "SELECT conname::text FROM pg_constraint
          WHERE connamespace = current_schema()::regnamespace AND contype IN ('u', 'c', 'x')",
    )
    .fetch_all(&pool)
    .await
    .expect("contraintes");

    let index_uniques: Vec<String> = sqlx::query_scalar(
        "SELECT i.relname::text
           FROM pg_index x
           JOIN pg_class i ON i.oid = x.indexrelid
          WHERE i.relnamespace = current_schema()::regnamespace
            AND x.indisunique AND NOT x.indisprimary
            AND NOT EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = x.indexrelid)",
    )
    .fetch_all(&pool)
    .await
    .expect("index");

    let sources: Vec<String> = sqlx::query_scalar(
        "SELECT prosrc FROM pg_proc WHERE pronamespace = current_schema()::regnamespace",
    )
    .fetch_all(&pool)
    .await
    .expect("fonctions");
    let codes_leves: Vec<String> = sources
        .iter()
        .flat_map(|s| s.split("RAISE EXCEPTION '").skip(1))
        .filter_map(|reste| reste.split('\'').next())
        .map(str::to_owned)
        .collect();
    assert!(
        !codes_leves.is_empty(),
        "aucun code de déclencheur trouvé : la lecture est cassée"
    );

    let manquantes: Vec<_> = contraintes
        .iter()
        .chain(&index_uniques)
        .chain(&codes_leves)
        .filter(|nom| traduction(nom).is_none())
        .collect();
    assert!(
        manquantes.is_empty(),
        "{serveur:?} : sans traduction dans erreur.rs : {manquantes:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn toutes_les_contraintes_ecole_sont_traduites(pool: PgPool) {
    verifier_traductions(pool, Serveur::Ecole).await;
}

#[sqlx::test(migrations = false)]
async fn toutes_les_contraintes_cloud_sont_traduites(pool: PgPool) {
    verifier_traductions(pool, Serveur::Cloud).await;
}

/// D-055 : un déclencheur qui lit une table refait son plan à chaque appel ; un plan gardé pour
/// la session, fait quand la table était vide, la parcourt entière à chaque ligne.
async fn verifier_plans_des_declencheurs(pool: PgPool, serveur: Serveur) {
    commun::migrer(&pool, serveur).await;
    let oubliees: Vec<String> = sqlx::query_scalar(
        r"SELECT p.proname::text FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
           WHERE n.nspname = 'public' AND p.prorettype = 'trigger'::regtype
             AND p.prolang = (SELECT oid FROM pg_language WHERE lanname = 'plpgsql')
             AND p.prosrc ~* '\mFROM\M'
             AND NOT coalesce('plan_cache_mode=force_custom_plan' = ANY (p.proconfig), false)
           ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .expect("fonctions");
    assert!(
        oubliees.is_empty(),
        "{serveur:?} : déclencheurs sans plan_cache_mode = force_custom_plan : {oubliees:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn les_declencheurs_de_l_ecole_refont_leur_plan(pool: PgPool) {
    verifier_plans_des_declencheurs(pool, Serveur::Ecole).await;
}

#[sqlx::test(migrations = false)]
async fn les_declencheurs_du_cloud_refont_leur_plan(pool: PgPool) {
    verifier_plans_des_declencheurs(pool, Serveur::Cloud).await;
}
