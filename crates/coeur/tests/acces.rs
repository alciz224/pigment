//! Tranche 6a : installation, connexion, comptes, affectations, ajustements (SERVICES.md).

mod commun;

use coeur::acces::{self, CibleAffectation, DemandeCompte, droits};
use coeur::base::Serveur;
use coeur::contexte::Contexte;
use coeur::etablissement::{self, DemandeInstallation, Installation};
use coeur::{Erreur, Famille};
use domaine::enums::{StatutJuridique, TypeEnseignement};
use domaine::id::UtilisateurId;
use sqlx::PgPool;

const MOT_DE_PASSE: &str = "rentree2026";

fn demande(mot_de_passe: Option<&str>) -> DemandeInstallation {
    DemandeInstallation {
        nom_ecole: "Groupe scolaire Kaloum".into(),
        statut_juridique: StatutJuridique::Prive,
        type_enseignement: TypeEnseignement::General,
        cycles: vec!["PRIMAIRE".into(), "COLLEGE".into()],
        localite: Some("GN-C-KAL-ALMAMYA".into()),
        directeur_nom: "Bah".into(),
        directeur_prenom: "Mamadou".into(),
        directeur_identifiant: "622 00 01 11".into(),
        directeur_mot_de_passe: mot_de_passe.map(str::to_owned),
    }
}

async fn installer(pool: &PgPool) -> (Installation, Contexte) {
    commun::migrer(pool, Serveur::Ecole).await;
    let i = etablissement::installer_ecole(pool, &demande(Some(MOT_DE_PASSE)))
        .await
        .expect("installation");
    let ctx = Contexte {
        ecole_id: i.ecole_id,
        utilisateur_id: i.directeur_id,
        appareil_id: i.appareil_id,
        geste: None,
    };
    (i, ctx)
}

fn code(e: &Erreur) -> &str {
    e.code()
}

async fn compter(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql} : {e}"))
}

/// Un membre du personnel créé par le directeur, avec son mot de passe, et son contexte.
async fn membre(pool: &PgPool, ctx: &Contexte, identifiant: &str, role: &str) -> Contexte {
    let cree = acces::creer_compte_secours(
        pool,
        ctx,
        &DemandeCompte {
            nom: "Camara".into(),
            prenom: identifiant.into(),
            identifiant: identifiant.into(),
            role: role.into(),
            mot_de_passe: Some(MOT_DE_PASSE.into()),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("compte {identifiant} : {e:?}"));
    Contexte {
        utilisateur_id: cree.utilisateur_id,
        ..*ctx
    }
}

async fn permissions(pool: &PgPool, ctx: &Contexte) -> std::collections::BTreeSet<String> {
    let mut cx = pool.acquire().await.expect("connexion");
    droits::de(&mut cx, ctx)
        .await
        .expect("droits")
        .permissions()
}

// --- Installation -------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn installation_complete(pool: PgPool) {
    let (i, ctx) = installer(&pool).await;
    assert!(i.code_activation.is_none(), "un mot de passe a été fourni");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM permission").await,
        81,
        "référentiels chargés"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole_cycle").await, 2);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM appareil WHERE code = 'SRV' AND type = 'serveur_ecole'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM ecole e JOIN localite l ON l.id = e.localite_id WHERE l.code = 'GN-C-KAL-ALMAMYA'").await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM utilisateur WHERE identifiant = '+224622000111' AND telephone = '+224622000111'").await,
        1,
        "identifiant normalisé et recopié dans le téléphone"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM historique_droit WHERE table_nom = 'affectation' AND action = 'creation'").await,
        1,
        "l'affectation du premier directeur est tracée"
    );
    let p = permissions(&pool, &ctx).await;
    assert!(p.contains("utilisateur.affecter") && p.contains("reouverture.ouvrir"));
    assert!(!p.contains("ecole.gerer"), "réservé à la plateforme");

    let encore = etablissement::installer_ecole(&pool, &demande(Some(MOT_DE_PASSE)))
        .await
        .expect_err("une seule école");
    assert_eq!(code(&encore), "DEJA_INSTALLE");
}

#[sqlx::test(migrations = false)]
async fn installations_simultanees_une_seule_reussit(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let mut autre = demande(None);
    autre.directeur_identifiant = "623000222".into();
    let premiere = demande(None);
    let (a, b) = tokio::join!(
        etablissement::installer_ecole(&pool, &premiere),
        etablissement::installer_ecole(&pool, &autre),
    );
    assert_eq!(
        [a.is_ok(), b.is_ok()].iter().filter(|r| **r).count(),
        1,
        "{a:?} / {b:?}"
    );
    let refus = a.err().or(b.err()).expect("un refus");
    assert_eq!(code(&refus), "DEJA_INSTALLE");
    assert_eq!(compter(&pool, "SELECT count(*) FROM ecole").await, 1);
}

#[sqlx::test(migrations = false)]
async fn installation_refusee_n_ecrit_rien(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let mut d = demande(Some(MOT_DE_PASSE));
    d.cycles.push("UNIVERSITE".into());
    let e = etablissement::installer_ecole(&pool, &d)
        .await
        .expect_err("cycle inconnu");
    assert_eq!(
        (e.famille(), code(&e)),
        (Famille::Validation, "CYCLE_INCONNU")
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM utilisateur").await, 0);
    let mut d = demande(Some("court"));
    d.cycles.clear();
    let e = etablissement::installer_ecole(&pool, &d)
        .await
        .expect_err("mot de passe court");
    assert_eq!(code(&e), "MOT_DE_PASSE_TROP_COURT");
}

// --- Connexion et activation ------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn connexion(pool: PgPool) {
    let (i, _) = installer(&pool).await;
    for ecrit in ["622000111", "+224 622 00 01 11", "00224622000111"] {
        assert_eq!(
            acces::se_connecter(&pool, ecrit, MOT_DE_PASSE)
                .await
                .expect(ecrit),
            i.directeur_id
        );
    }
    let faux = acces::se_connecter(&pool, "622000111", "pas-le-bon")
        .await
        .expect_err("faux");
    let inconnu = acces::se_connecter(&pool, "629999999", MOT_DE_PASSE)
        .await
        .expect_err("inconnu");
    let illisible = acces::se_connecter(&pool, "   ", MOT_DE_PASSE)
        .await
        .expect_err("illisible");
    assert_eq!(faux.message_utilisateur(), inconnu.message_utilisateur());
    assert_eq!(
        (code(&faux), code(&inconnu), code(&illisible)),
        (
            "IDENTIFIANTS_INCORRECTS",
            "IDENTIFIANTS_INCORRECTS",
            "IDENTIFIANTS_INCORRECTS"
        )
    );

    commun::executer(&pool, "UPDATE utilisateur SET actif = false").await;
    let e = acces::se_connecter(&pool, "622000111", MOT_DE_PASSE)
        .await
        .expect_err("désactivé");
    assert_eq!(code(&e), "COMPTE_DESACTIVE");
    assert!(e.message_utilisateur().contains("direction"));
}

#[sqlx::test(migrations = false)]
async fn sans_acces_dans_l_ecole(pool: PgPool) {
    let (_, ctx) = installer(&pool).await;
    let secretaire = membre(&pool, &ctx, "secretariat", "secretaire").await;
    acces::retirer_affectation(
        &pool,
        &ctx,
        secretaire.utilisateur_id,
        &CibleAffectation::Role("secretaire".into()),
    )
    .await
    .expect("retrait");
    let e = acces::se_connecter(&pool, "secretariat", MOT_DE_PASSE)
        .await
        .expect_err("aucun accès");
    assert_eq!(code(&e), "AUCUN_ACCES");
}

#[sqlx::test(migrations = false)]
async fn code_d_activation(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let i = etablissement::installer_ecole(&pool, &demande(None))
        .await
        .expect("installation");
    let code_remis = i.code_activation.clone().expect("code remis");
    assert_eq!(code_remis.len(), 8);
    assert_eq!(
        compter(&pool, &format!("SELECT count(*) FROM utilisateur WHERE code_activation_hash LIKE '$argon2id$%' AND code_activation_hash <> '{code_remis}'")).await,
        1,
        "seule l'empreinte du code est gardée"
    );
    let e = acces::se_connecter(&pool, "622000111", "peu importe")
        .await
        .expect_err("non activé");
    assert_eq!(code(&e), "COMPTE_NON_ACTIVE");

    let e = acces::activer_compte(&pool, "622000111", "ZZZZZZZZ", MOT_DE_PASSE)
        .await
        .expect_err("faux code");
    assert_eq!(code(&e), "CODE_ACTIVATION_INCORRECT");
    let e = acces::activer_compte(&pool, "622000111", &code_remis, "court")
        .await
        .expect_err("trop court");
    assert_eq!(code(&e), "MOT_DE_PASSE_TROP_COURT");

    // Saisi en minuscules, coupé en deux : accepté.
    let saisi = format!(
        " {} {} ",
        code_remis[..4].to_lowercase(),
        code_remis[4..].to_lowercase()
    );
    acces::activer_compte(&pool, "622000111", &saisi, MOT_DE_PASSE)
        .await
        .expect("activation");
    assert_eq!(
        acces::se_connecter(&pool, "622000111", MOT_DE_PASSE)
            .await
            .expect("connexion"),
        i.directeur_id
    );
    let e = acces::activer_compte(&pool, "622000111", &code_remis, "autre-mot-de-passe")
        .await
        .expect_err("code usé");
    assert_eq!(code(&e), "AUCUN_COMPTE_A_ACTIVER");
}

// --- Contexte -----------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn contexte_refuse_appareil_revoque_et_compte_desactive(pool: PgPool) {
    let (i, _) = installer(&pool).await;
    let mut cx = pool.acquire().await.expect("connexion");
    let ctx = Contexte::ouvrir_ecole(&mut cx, i.directeur_id, i.appareil_id)
        .await
        .expect("contexte");
    assert_eq!(ctx.ecole_id, i.ecole_id, "l'école vient de l'installation");
    let inconnu =
        Contexte::ouvrir_ecole(&mut cx, i.directeur_id, domaine::id::AppareilId::nouveau())
            .await
            .expect_err("inconnu");
    assert_eq!(code(&inconnu), "APPAREIL_NON_AUTORISE");
    commun::executer(&pool, "UPDATE utilisateur SET actif = false").await;
    let e = Contexte::ouvrir_ecole(&mut cx, i.directeur_id, i.appareil_id)
        .await
        .expect_err("désactivé");
    assert_eq!(code(&e), "COMPTE_DESACTIVE");
}

// --- Comptes de secours et affectations --------------------------------------------

#[sqlx::test(migrations = false)]
async fn compte_de_secours(pool: PgPool) {
    let (_, ctx) = installer(&pool).await;
    let cree = acces::creer_compte_secours(
        &pool,
        &ctx,
        &DemandeCompte {
            nom: "Diallo".into(),
            prenom: "Aïssatou".into(),
            identifiant: "secr.kaloum".into(),
            role: "secretaire".into(),
            mot_de_passe: None,
        },
    )
    .await
    .expect("compte");
    assert!(cree.code_activation.is_some());
    let deux = acces::creer_compte_secours(
        &pool,
        &ctx,
        &DemandeCompte {
            nom: "Autre".into(),
            prenom: "Personne".into(),
            identifiant: "SECR.KALOUM".into(),
            role: "secretaire".into(),
            mot_de_passe: None,
        },
    )
    .await
    .expect_err("identifiant pris, sans tenir compte des majuscules");
    assert_eq!(code(&deux), "IDENTIFIANT_DEJA_UTILISE");

    // Toute écriture porte son auteur et son appareil.
    assert_eq!(
        compter(&pool, &format!(
            "SELECT count(*) FROM utilisateur WHERE id = '{}' AND modifie_par = '{}' AND appareil_id = '{}'",
            cree.utilisateur_id, ctx.utilisateur_id, ctx.appareil_id
        )).await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM affectation WHERE modifie_par IS NULL OR appareil_id IS NULL"
        )
        .await,
        0
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM historique_droit WHERE modifie_par IS NULL OR appareil_id IS NULL"
        )
        .await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn garde_fous_des_affectations(pool: PgPool) {
    let (_, ctx) = installer(&pool).await;
    let admin = membre(&pool, &ctx, "admin", "administrateur").await;
    let secretaire = membre(&pool, &ctx, "secr", "secretaire").await;

    let role = |r: &str| CibleAffectation::Role(r.into());
    let e = acces::affecter(&pool, &admin, admin.utilisateur_id, &role("censeur"))
        .await
        .expect_err("soi-même");
    assert_eq!(code(&e), "AFFECTATION_SOI_MEME");
    let e = acces::affecter(&pool, &admin, secretaire.utilisateur_id, &role("directeur"))
        .await
        .expect_err("second directeur");
    assert_eq!(code(&e), "RESERVE_AU_DIRECTEUR");
    let e = acces::affecter(&pool, &admin, secretaire.utilisateur_id, &role("parent"))
        .await
        .expect_err("parent");
    assert_eq!(code(&e), "AFFECTATION_ROLE_NON_AFFECTABLE");
    let e = acces::affecter(&pool, &secretaire, admin.utilisateur_id, &role("censeur"))
        .await
        .expect_err("sans permission");
    assert_eq!(e.famille(), Famille::Interdit);
    let e = acces::retirer_affectation(&pool, &admin, secretaire.utilisateur_id, &role("censeur"))
        .await
        .expect_err("absente");
    assert_eq!(code(&e), "AFFECTATION_ABSENTE");
    let e = acces::affecter(&pool, &admin, UtilisateurId::nouveau(), &role("censeur"))
        .await
        .expect_err("compte inconnu");
    assert_eq!(e.famille(), Famille::Introuvable);

    // Retirer puis redonner : la même affectation revit, chaque pas est tracé.
    let a = acces::affecter(&pool, &admin, secretaire.utilisateur_id, &role("censeur"))
        .await
        .expect("affecter");
    acces::retirer_affectation(&pool, &admin, secretaire.utilisateur_id, &role("censeur"))
        .await
        .expect("retirer");
    assert!(
        !permissions(&pool, &secretaire)
            .await
            .contains("periode.cloturer"),
        "retiré = plus de droit"
    );
    let b = acces::affecter(&pool, &admin, secretaire.utilisateur_id, &role("censeur"))
        .await
        .expect("redonner");
    let c = acces::affecter(&pool, &admin, secretaire.utilisateur_id, &role("censeur"))
        .await
        .expect("déjà actif");
    assert_eq!((a, b), (b, c));
    assert!(
        permissions(&pool, &secretaire)
            .await
            .contains("periode.cloturer")
    );
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT count(*) FROM historique_droit WHERE ligne_id = '{a}'")
        )
        .await,
        3,
        "création, retrait, retour ; rien pour l'affectation déjà active"
    );
    assert_eq!(
        compter(&pool, &format!(
            "SELECT count(*) FROM historique_droit WHERE ligne_id = '{a}' AND (avant->>'actif')::bool AND NOT (apres->>'actif')::bool"
        )).await,
        1,
        "le retrait garde l'état d'avant et d'après"
    );
}

#[sqlx::test(migrations = false)]
async fn ajustements(pool: PgPool) {
    let (_, ctx) = installer(&pool).await;
    let admin = membre(&pool, &ctx, "admin", "administrateur").await;
    let secretaire = membre(&pool, &ctx, "secr", "secretaire").await;

    // L'exemple de la référence : une école sans censeur donne la clôture au secrétariat.
    acces::ajuster_permission(&pool, &admin, "secretaire", "periode.cloturer", true)
        .await
        .expect("accorder");
    assert!(
        permissions(&pool, &secretaire)
            .await
            .contains("periode.cloturer")
    );
    acces::ajuster_permission(&pool, &admin, "secretaire", "periode.cloturer", true)
        .await
        .expect("idempotent");
    acces::ajuster_permission(&pool, &admin, "secretaire", "eleve.gerer", false)
        .await
        .expect("retirer");
    assert!(
        !permissions(&pool, &secretaire)
            .await
            .contains("eleve.gerer")
    );
    acces::annuler_ajustement(&pool, &admin, "secretaire", "eleve.gerer")
        .await
        .expect("annuler");
    assert!(
        permissions(&pool, &secretaire)
            .await
            .contains("eleve.gerer"),
        "retour au défaut national"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM historique_droit WHERE table_nom = 'ajustement_permission'"
        )
        .await,
        3
    );

    for (role, permission, attendu) in [
        ("directeur", "eleve.gerer", "AJUSTEMENT_ROLE_INTERDIT"),
        ("administrateur", "eleve.gerer", "AJUSTEMENT_ROLE_TENU"),
        (
            "secretaire",
            "reouverture.ouvrir",
            "PERMISSION_NON_ATTRIBUABLE",
        ),
        ("secretaire", "ecole.gerer", "HORS_ECOLE"),
    ] {
        let e = acces::ajuster_permission(&pool, &admin, role, permission, true)
            .await
            .expect_err(attendu);
        assert_eq!(code(&e), attendu, "{role} / {permission}");
    }
    let e = acces::ajuster_permission(&pool, &secretaire, "enseignant", "eleve.gerer", true)
        .await
        .expect_err("sans permission");
    assert_eq!(e.famille(), Famille::Interdit);
}

/// Deux directeurs se retirent mutuellement leur rôle au même instant : sans sérialisation,
/// les deux réussiraient et l'école n'aurait plus de directeur.
#[sqlx::test(migrations = false)]
async fn deux_directeurs_ne_se_destituent_pas_en_meme_temps(pool: PgPool) {
    let (_, d1) = installer(&pool).await;
    let d2 = membre(&pool, &d1, "directeur2", "directeur").await;
    let role = CibleAffectation::Role("directeur".into());
    for _ in 0..5 {
        let (a, b) = tokio::join!(
            acces::retirer_affectation(&pool, &d1, d2.utilisateur_id, &role),
            acces::retirer_affectation(&pool, &d2, d1.utilisateur_id, &role),
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|r| **r).count(),
            1,
            "{a:?} / {b:?}"
        );
        assert_eq!(
            compter(&pool, "SELECT count(*) FROM affectation a JOIN role r ON r.id = a.role_id WHERE r.code = 'directeur' AND a.actif").await,
            1
        );
        // Le survivant renomme l'autre, pour recommencer.
        let (survivant, destitue) = if a.is_ok() { (&d1, &d2) } else { (&d2, &d1) };
        acces::affecter(&pool, survivant, destitue.utilisateur_id, &role)
            .await
            .expect("renommer");
    }
}
