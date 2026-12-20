//! Les règles du socle garanties par PostgreSQL, et leur traduction en erreurs du cœur.

mod commun;

use coeur::Famille;
use coeur::base::Serveur;
use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn telephone_unique_et_bien_forme(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let sql = |id: uuid::Uuid, tel: &str| {
        format!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, telephone, mot_de_passe_hash)
             VALUES ('{id}', 'Diallo', 'Ibrahima', 'i{id}', '{tel}', 'h')"
        )
    };
    commun::executer(&pool, &sql(commun::id(), "+224620000001")).await;

    let e = commun::refus(&pool, &sql(commun::id(), "+224620000001")).await;
    assert_eq!(e.code(), "TELEPHONE_DEJA_UTILISE");

    let e = commun::refus(&pool, &sql(commun::id(), "620000001")).await;
    assert_eq!(
        (e.famille(), e.code()),
        (Famille::Validation, "FORMAT_INVALIDE")
    );
}

#[sqlx::test(migrations = false)]
async fn une_salle_supprimee_libere_son_nom(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let ecole = commun::ecole(&pool).await;
    let salle = |id: uuid::Uuid, nom: &str| {
        format!("INSERT INTO salle (id, ecole_id, nom) VALUES ('{id}', '{ecole}', '{nom}')")
    };
    let premiere = commun::id();
    commun::executer(&pool, &salle(premiere, "Salle 1")).await;

    // Même nom, majuscules comprises : refusé.
    let e = commun::refus(&pool, &salle(commun::id(), "SALLE 1")).await;
    assert_eq!(e.code(), "SALLE_NOM_DEJA_UTILISE");

    // Après suppression logique de la première, le nom est de nouveau libre.
    commun::executer(
        &pool,
        &format!("UPDATE salle SET deleted_at = now() WHERE id = '{premiere}'"),
    )
    .await;
    commun::executer(&pool, &salle(commun::id(), "Salle 1")).await;
}

#[sqlx::test(migrations = false)]
async fn un_code_d_appareil_ne_sert_qu_une_fois(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let ecole = commun::ecole(&pool).await;
    let appareil = |id: uuid::Uuid, nom: &str, code: &str, kind: &str| {
        format!(
            "INSERT INTO appareil (id, ecole_id, nom, code, type)
             VALUES ('{id}', '{ecole}', '{nom}', '{code}', '{kind}')"
        )
    };
    let t03 = commun::id();
    commun::executer(&pool, &appareil(t03, "Tablette M. Camara", "T03", "mobile")).await;
    // D148 : même révoqué et supprimé, son code ne revient jamais.
    commun::executer(
        &pool,
        &format!("UPDATE appareil SET actif = false, deleted_at = now() WHERE id = '{t03}'"),
    )
    .await;
    let e = commun::refus(
        &pool,
        &appareil(commun::id(), "Nouvelle tablette", "T03", "mobile"),
    )
    .await;
    assert_eq!(e.code(), "APPAREIL_CODE_DEJA_UTILISE");

    // Un seul serveur d'école actif.
    commun::executer(
        &pool,
        &appareil(commun::id(), "Serveur", "S01", "serveur_ecole"),
    )
    .await;
    let e = commun::refus(
        &pool,
        &appareil(commun::id(), "Serveur 2", "S02", "serveur_ecole"),
    )
    .await;
    assert_eq!(e.code(), "SERVEUR_ECOLE_DEJA_ACTIF");
}

#[sqlx::test(migrations = false)]
async fn affectations_controlees(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let ecole = commun::ecole(&pool).await;
    let u = commun::utilisateur(&pool).await;
    let parent = commun::role(&pool, "parent", "ecole", "tutelle").await;
    let censeur = commun::role(&pool, "censeur", "ecole", "affectation").await;
    let affecter = |role: uuid::Uuid, ecole: String| {
        format!(
            "INSERT INTO affectation (id, utilisateur_id, ecole_id, role_id, date_debut)
             VALUES ('{}', '{u}', {ecole}, '{role}', '2026-09-01')",
            commun::id()
        )
    };

    // D145 : le rôle parent ne s'affecte jamais.
    let e = commun::refus(&pool, &affecter(parent, format!("'{ecole}'"))).await;
    assert_eq!(e.code(), "AFFECTATION_ROLE_NON_AFFECTABLE");
    // Un rôle d'école sans école.
    let e = commun::refus(&pool, &affecter(censeur, "NULL".into())).await;
    assert_eq!(e.code(), "AFFECTATION_PORTEE_ECOLE");
    // Correct, puis en double.
    commun::executer(&pool, &affecter(censeur, format!("'{ecole}'"))).await;
    let e = commun::refus(&pool, &affecter(censeur, format!("'{ecole}'"))).await;
    assert_eq!(e.code(), "AFFECTATION_DEJA_EXISTANTE");
    // Ni rôle ni fonction.
    let e = commun::refus(
        &pool,
        &format!(
            "INSERT INTO affectation (id, utilisateur_id, ecole_id, date_debut)
             VALUES ('{}', '{u}', '{ecole}', '2026-09-01')",
            commun::id()
        ),
    )
    .await;
    assert_eq!(e.code(), "AFFECTATION_ROLE_OU_FONCTION");
}

#[sqlx::test(migrations = false)]
async fn le_directeur_et_les_permissions_verrouillees_ne_s_ajustent_pas(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let ecole = commun::ecole(&pool).await;
    let directeur = commun::role(&pool, "directeur", "ecole", "affectation").await;
    let secretaire = commun::role(&pool, "secretaire", "ecole", "affectation").await;
    let libre = commun::permission(&pool, "periode.cloturer", false).await;
    let verrouillee = commun::permission(&pool, "reouverture.ouvrir", true).await;
    let ajuster = |role: uuid::Uuid, perm: uuid::Uuid| {
        format!(
            "INSERT INTO ajustement_permission (id, ecole_id, role_id, permission_id, accordee)
             VALUES ('{}', '{ecole}', '{role}', '{perm}', true)",
            commun::id()
        )
    };
    assert_eq!(
        commun::refus(&pool, &ajuster(directeur, libre))
            .await
            .code(),
        "AJUSTEMENT_ROLE_INTERDIT"
    );
    assert_eq!(
        commun::refus(&pool, &ajuster(secretaire, verrouillee))
            .await
            .code(),
        "PERMISSION_NON_ATTRIBUABLE"
    );
    // L'exemple de la référence : une école sans censeur donne la clôture au secrétariat.
    commun::executer(&pool, &ajuster(secretaire, libre)).await;
}

#[sqlx::test(migrations = false)]
async fn une_fonction_ne_sort_pas_de_son_ecole(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let ecole_a = commun::ecole(&pool).await;
    let ecole_b = commun::ecole(&pool).await;
    let fonction = commun::id();
    commun::executer(
        &pool,
        &format!(
            "INSERT INTO fonction (id, ecole_id, code, libelle, portail)
             VALUES ('{fonction}', '{ecole_a}', 'econome', 'Économe', 'comptabilite')"
        ),
    )
    .await;
    let perm = commun::permission(&pool, "paiement.encaisser", false).await;
    // La fonction de l'école A rattachée à l'école B : refusé par la clé composite.
    let e = commun::refus(
        &pool,
        &format!(
            "INSERT INTO fonction_permission (id, ecole_id, fonction_id, permission_id)
             VALUES ('{}', '{ecole_b}', '{fonction}', '{perm}')",
            commun::id()
        ),
    )
    .await;
    assert_eq!(e.famille(), Famille::Integrite);
}

#[sqlx::test(migrations = false)]
async fn l_historique_des_droits_est_immuable(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let ecole = commun::ecole(&pool).await;
    let auteur = commun::utilisateur(&pool).await;
    let h = commun::id();
    commun::executer(
        &pool,
        &format!(
            "INSERT INTO historique_droit (id, ecole_id, table_nom, ligne_id, action, auteur_id)
             VALUES ('{h}', '{ecole}', 'affectation', '{}', 'creation', '{auteur}')",
            commun::id()
        ),
    )
    .await;
    let e = commun::refus(
        &pool,
        &format!("UPDATE historique_droit SET action = 'suppression' WHERE id = '{h}'"),
    )
    .await;
    assert_eq!(e.code(), "TRACE_IMMUABLE");
    let e = commun::refus(
        &pool,
        &format!("DELETE FROM historique_droit WHERE id = '{h}'"),
    )
    .await;
    assert_eq!(e.code(), "TRACE_IMMUABLE");
}
