//! Chargement des référentiels nationaux : contenu, idempotence, identifiants partagés
//! entre cloud et école, désactivation des codes retirés (D05).

mod commun;

use coeur::base::Serveur;
use coeur::referentiels::{self, Referentiels};
use domaine::id::id_referentiel;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

async fn compter(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql} : {e}"))
}

async fn charger(pool: &PgPool, r: &Referentiels) -> referentiels::Bilan {
    let mut cx = pool.acquire().await.expect("connexion");
    referentiels::charger(&mut cx, r).await.expect("chargement")
}

#[sqlx::test(migrations = false)]
async fn premier_chargement_complet(pool: PgPool) {
    commun::migrer(&pool, Serveur::Cloud).await;
    let r = Referentiels::embarques().expect("fichiers");
    let bilan = charger(&pool, &r).await;

    for (table, attendu) in [
        ("region", 8),
        ("prefecture", 34),
        ("commune", 38),
        ("localite", 71),
        ("cycle", 4),
        ("niveau", 16),
        ("serie", 3),
        ("niveau_serie", 9),
        ("matiere", 13),
        ("annee", 15),
        ("type_periode", 2),
        ("periode", 5),
        ("role", 10),
        ("permission", 81),
        ("role_permission", 158),
    ] {
        assert_eq!(
            compter(&pool, &format!("SELECT count(*) FROM {table}")).await,
            attendu,
            "{table}"
        );
        assert_eq!(
            bilan.tables[table].ajoutees, attendu as u64,
            "bilan {table}"
        );
    }
    assert_eq!(bilan.total().modifiees, 0);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM permission WHERE verrouillee").await,
        4
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM role WHERE libelle = 'Élève' AND code = 'eleve'"
        )
        .await,
        1,
        "libellé de rôle déduit du code"
    );
    // Les identifiants sont ceux que le domaine calcule.
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM region WHERE code = 'GN-C'")
        .fetch_one(&pool)
        .await
        .expect("Conakry");
    assert_eq!(id, id_referentiel("region", "GN-C"));
}

#[sqlx::test(migrations = false)]
async fn recharger_ne_change_rien_et_ne_journalise_rien(pool: PgPool) {
    commun::migrer(&pool, Serveur::Cloud).await;
    let r = Referentiels::embarques().expect("fichiers");
    charger(&pool, &r).await;
    let journal = compter(&pool, "SELECT count(*) FROM journal_modification").await;
    let versions = compter(&pool, "SELECT sum(version)::bigint FROM permission").await;

    let bilan = charger(&pool, &r).await;
    assert!(bilan.rien_n_a_change(), "{bilan:?}");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM journal_modification").await,
        journal
    );
    assert_eq!(
        compter(&pool, "SELECT sum(version)::bigint FROM permission").await,
        versions
    );
}

#[sqlx::test(migrations = false)]
async fn modification_retrait_et_retour(pool: PgPool) {
    commun::migrer(&pool, Serveur::Cloud).await;
    let r = Referentiels::embarques().expect("fichiers");
    charger(&pool, &r).await;

    // Version suivante : une matière renommée, une retirée, un lien rôle-permission retiré.
    let mut v2 = r.clone();
    v2.pedagogie.matieres[0].libelle = "Maths".into();
    let retiree = v2.pedagogie.matieres.pop().expect("une matière");
    let permission = v2
        .droits
        .permissions
        .iter_mut()
        .find(|p| !p.roles_par_defaut.is_empty())
        .expect("une permission par défaut");
    permission.roles_par_defaut.remove(0);

    let bilan = charger(&pool, &v2).await;
    assert_eq!(bilan.tables["matiere"].modifiees, 1);
    assert_eq!(bilan.tables["matiere"].retirees, 1);
    assert_eq!(bilan.tables["role_permission"].retirees, 1);
    assert_eq!(bilan.total().ajoutees, 0);
    let code0 = &r.pedagogie.matieres[0].code;
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT version FROM matiere WHERE code = '{code0}' AND libelle = 'Maths'")
        )
        .await,
        2,
        "la ligne renommée change de version"
    );
    // Retiré = désactivé, jamais supprimé : des écoles peuvent le référencer (D05).
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM matiere WHERE code = '{}' AND NOT actif",
                retiree.code
            )
        )
        .await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM role_permission").await,
        158
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM role_permission WHERE deleted_at IS NULL"
        )
        .await,
        157
    );

    // Retour à la première version : tout revit, sous les mêmes identifiants.
    let bilan = charger(&pool, &r).await;
    assert_eq!(bilan.tables["matiere"].modifiees, 2);
    assert_eq!(bilan.tables["role_permission"].modifiees, 1);
    assert_eq!(bilan.total().ajoutees, 0);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM matiere WHERE actif").await,
        13
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM role_permission WHERE deleted_at IS NULL"
        )
        .await,
        158
    );
}

#[sqlx::test(migrations = false)]
async fn un_chargement_refuse_n_ecrit_rien(pool: PgPool) {
    commun::migrer(&pool, Serveur::Cloud).await;
    let mut r = Referentiels::embarques().expect("fichiers");
    // La dernière table chargée échoue : tout ce qui précède doit être annulé.
    r.droits.permissions[0].code = "pas un code".into();
    let mut cx = pool.acquire().await.expect("connexion");
    let erreur = referentiels::charger(&mut cx, &r)
        .await
        .expect_err("code refusé");
    assert_eq!(erreur.famille(), coeur::Famille::Validation, "{erreur:?}");
    assert_eq!(compter(&pool, "SELECT count(*) FROM region").await, 0);
}

/// Le cloud et une école chargent chacun de leur côté : mêmes lignes, mêmes identifiants.
#[sqlx::test(migrations = false)]
async fn cloud_et_ecole_ont_les_memes_identifiants(cloud: PgPool) {
    commun::migrer(&cloud, Serveur::Cloud).await;
    let nom = format!("ecole_{}", commun::id().simple());
    commun::executer(&cloud, &format!("CREATE DATABASE {nom}")).await;
    let options = cloud.connect_options().as_ref().clone().database(&nom);
    let ecole = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .expect("école");
    commun::migrer(&ecole, Serveur::Ecole).await;

    let r = Referentiels::embarques().expect("fichiers");
    charger(&cloud, &r).await;
    let mut cx = ecole.acquire().await.expect("connexion");
    assert!(
        referentiels::charger_si_vide(&mut cx)
            .await
            .expect("école")
            .is_some()
    );
    assert!(
        referentiels::charger_si_vide(&mut cx)
            .await
            .expect("école")
            .is_none(),
        "une seule fois"
    );
    drop(cx);

    let empreinte = "SELECT string_agg(t.id::text || t.code, ',' ORDER BY t.id) FROM (
        SELECT id, code FROM region UNION ALL SELECT id, code FROM localite
        UNION ALL SELECT id, code FROM niveau UNION ALL SELECT id, code FROM permission
        UNION ALL SELECT id, id::text FROM niveau_serie UNION ALL SELECT id, id::text FROM role_permission) t";
    let a: String = sqlx::query_scalar(empreinte)
        .fetch_one(&cloud)
        .await
        .expect("cloud");
    let b: String = sqlx::query_scalar(empreinte)
        .fetch_one(&ecole)
        .await
        .expect("école");
    assert_eq!(a, b);

    ecole.close().await;
    commun::executer(&cloud, &format!("DROP DATABASE {nom}")).await;
}
