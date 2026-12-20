//! Tranche 6b : fonctions de l'école, appareils, liste du personnel, rejeu automatique.

mod commun;

use std::sync::atomic::{AtomicU32, Ordering};

use coeur::acces::{self, CibleAffectation, DemandeAppareil, DemandeFonction, droits, lecture};
use coeur::transaction::rejouer;
use coeur::{Erreur, Famille};
use commun::{compter, installer, membre};
use domaine::enums::{Portail, TypeAppareil};
use sqlx::PgPool;

fn fonction(code: &str, permissions: &[&str], modele: Option<&str>) -> DemandeFonction {
    DemandeFonction {
        code: code.into(),
        libelle: "Économe".into(),
        portail: Portail::Comptabilite,
        permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        modele: modele.map(str::to_owned),
    }
}

async fn permissions(
    pool: &PgPool,
    ctx: &coeur::contexte::Contexte,
) -> std::collections::BTreeSet<String> {
    let mut cx = pool.acquire().await.expect("connexion");
    droits::de(&mut cx, ctx)
        .await
        .expect("droits")
        .permissions()
}

#[sqlx::test(migrations = false)]
async fn fonctions_de_l_ecole(pool: PgPool) {
    let ctx = installer(&pool).await;
    let admin = membre(&pool, &ctx, "admin", "administrateur").await;
    let agent = membre(&pool, &ctx, "agent", "surveillant").await;

    // Partir d'un modèle : ses permissions effectives sont copiées, les verrouillées écartées.
    acces::creer_fonction(
        &pool,
        &admin,
        &fonction("econome", &["frais.gerer"], Some("comptable")),
    )
    .await
    .expect("fonction");
    let copiees = compter(&pool, "SELECT count(*) FROM fonction_permission").await;
    assert!(copiees > 1, "frais.gerer et les droits du comptable");
    acces::affecter(
        &pool,
        &admin,
        agent.utilisateur_id,
        &CibleAffectation::Fonction("econome".into()),
    )
    .await
    .expect("affecter");
    assert!(permissions(&pool, &agent).await.contains("frais.gerer"));

    for (demande, attendu) in [
        (fonction("censeur", &[], None), "FONCTION_CODE_RESERVE"),
        (
            fonction("caissier", &["reouverture.ouvrir"], None),
            "PERMISSION_NON_ATTRIBUABLE",
        ),
        (fonction("caissier", &["ecole.gerer"], None), "HORS_ECOLE"),
        (fonction("econome", &[], None), "FONCTION_CODE_DEJA_UTILISE"),
        (
            DemandeFonction {
                portail: Portail::Parent,
                ..fonction("caissier", &[], None)
            },
            "VALEUR_NON_AUTORISEE",
        ),
    ] {
        let e = acces::creer_fonction(&pool, &admin, &demande)
            .await
            .expect_err(attendu);
        assert_eq!(e.code(), attendu);
    }
    let e = acces::creer_fonction(&pool, &agent, &fonction("caissier", &[], None))
        .await
        .expect_err("sans permission");
    assert_eq!(e.famille(), Famille::Interdit);

    // Redéfinir : ajoute et retire, chaque pas tracé.
    let traces = compter(&pool, "SELECT count(*) FROM historique_droit").await;
    let (ajoutees, retirees) = acces::definir_permissions_fonction(
        &pool,
        &admin,
        "econome",
        &["frais.gerer".into(), "eleve.gerer".into()],
    )
    .await
    .expect("redéfinir");
    assert_eq!((ajoutees, retirees as i64), (1, copiees - 1));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM historique_droit").await,
        traces + 1 + copiees - 1
    );
    assert_eq!(
        permissions(&pool, &agent)
            .await
            .iter()
            .filter(|p| ["frais.gerer", "eleve.gerer"].contains(&p.as_str()))
            .count(),
        2
    );

    // Personne ne modifie une fonction qu'il occupe (D81).
    acces::affecter(
        &pool,
        &ctx,
        admin.utilisateur_id,
        &CibleAffectation::Fonction("econome".into()),
    )
    .await
    .expect("admin économe");
    let e = acces::definir_permissions_fonction(&pool, &admin, "econome", &[])
        .await
        .expect_err("occupée");
    assert_eq!(e.code(), "FONCTION_OCCUPEE_PAR_SOI");
    let e = acces::desactiver_fonction(&pool, &admin, "econome")
        .await
        .expect_err("occupée");
    assert_eq!(e.code(), "FONCTION_OCCUPEE_PAR_SOI");

    // Désactivée : plus aucun droit, l'affectation reste dans l'historique.
    acces::desactiver_fonction(&pool, &ctx, "econome")
        .await
        .expect("désactiver");
    assert!(!permissions(&pool, &agent).await.contains("frais.gerer"));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM affectation WHERE fonction_id IS NOT NULL"
        )
        .await,
        2
    );
    let e = acces::desactiver_fonction(&pool, &ctx, "econome")
        .await
        .expect_err("déjà");
    assert_eq!(e.famille(), Famille::Introuvable);
}

fn appareil(nom: &str, code: &str, type_appareil: TypeAppareil) -> DemandeAppareil {
    DemandeAppareil {
        nom: nom.into(),
        code: code.into(),
        type_appareil,
    }
}

#[sqlx::test(migrations = false)]
async fn appareils(pool: PgPool) {
    let ctx = installer(&pool).await;
    acces::enregistrer_appareil(
        &pool,
        &ctx,
        &appareil("Tablette M. Camara", "t-03", TypeAppareil::Mobile),
    )
    .await
    .expect("tablette");
    for (demande, attendu) in [
        (
            appareil("Autre tablette", "T-03", TypeAppareil::Mobile),
            "APPAREIL_CODE_DEJA_UTILISE",
        ),
        (
            appareil("tablette m. camara", "T04", TypeAppareil::Mobile),
            "APPAREIL_NOM_DEJA_UTILISE",
        ),
        (
            appareil("Second serveur", "SRV2", TypeAppareil::ServeurEcole),
            "SERVEUR_ECOLE_DEJA_ACTIF",
        ),
        (
            appareil("Code trop long", "ABCDEFGHIJK", TypeAppareil::Poste),
            "FORMAT_INVALIDE",
        ),
    ] {
        let e = acces::enregistrer_appareil(&pool, &ctx, &demande)
            .await
            .expect_err(attendu);
        assert_eq!(e.code(), attendu);
    }

    // Révoquée : son nom peut resservir, son code jamais (D148).
    acces::revoquer_appareil(&pool, &ctx, "T-03")
        .await
        .expect("révoquer");
    let e = acces::revoquer_appareil(&pool, &ctx, "t-03")
        .await
        .expect_err("déjà");
    assert_eq!(e.code(), "APPAREIL_DEJA_REVOQUE");
    acces::enregistrer_appareil(
        &pool,
        &ctx,
        &appareil("Tablette M. Camara", "T05", TypeAppareil::Mobile),
    )
    .await
    .expect("même nom");
    let e = acces::enregistrer_appareil(
        &pool,
        &ctx,
        &appareil("Encore", "T-03", TypeAppareil::Mobile),
    )
    .await
    .expect_err("code révoqué");
    assert_eq!(e.code(), "APPAREIL_CODE_DEJA_UTILISE");

    // Le serveur seul ne se révoque pas ; une fois remplacé, si.
    let e = acces::revoquer_appareil(&pool, &ctx, "SRV")
        .await
        .expect_err("seul serveur");
    assert_eq!(e.code(), "SERVEUR_SEUL");
    let e = acces::revoquer_appareil(&pool, &ctx, "INCONNU")
        .await
        .expect_err("inconnu");
    assert_eq!(e.famille(), Famille::Introuvable);

    let vues = lecture::appareils(&pool, &ctx).await.expect("lecture");
    let codes: Vec<_> = vues.iter().map(|v| (v.code.as_str(), v.actif)).collect();
    assert_eq!(codes, [("SRV", true), ("T-03", false), ("T05", true)]);

    let secretaire = membre(&pool, &ctx, "secr", "secretaire").await;
    let e = acces::enregistrer_appareil(
        &pool,
        &secretaire,
        &appareil("P", "P1", TypeAppareil::Poste),
    )
    .await
    .expect_err("interdit");
    assert_eq!(e.famille(), Famille::Interdit);
}

#[sqlx::test(migrations = false)]
async fn liste_du_personnel(pool: PgPool) {
    let ctx = installer(&pool).await;
    let secretaire = membre(&pool, &ctx, "secr", "secretaire").await;
    acces::affecter(
        &pool,
        &ctx,
        secretaire.utilisateur_id,
        &CibleAffectation::Role("enseignant".into()),
    )
    .await
    .expect("rôle");
    let partie = membre(&pool, &ctx, "parti", "surveillant").await;
    acces::retirer_affectation(
        &pool,
        &ctx,
        partie.utilisateur_id,
        &CibleAffectation::Role("surveillant".into()),
    )
    .await
    .expect("retrait");

    let membres = lecture::personnel(&pool, &ctx).await.expect("personnel");
    let vue: Vec<_> = membres
        .iter()
        .map(|m| (m.prenom.as_str(), m.roles.clone()))
        .collect();
    assert_eq!(
        vue,
        [
            ("Mamadou", vec!["directeur".to_owned()]),
            (
                "secr",
                vec!["enseignant".to_owned(), "secretaire".to_owned()]
            )
        ],
        "le départ n'apparaît plus ; rôles triés"
    );
    let e = lecture::personnel(&pool, &secretaire)
        .await
        .expect_err("interdit");
    assert_eq!(e.famille(), Famille::Interdit);
}

/// Un interblocage (40P01) est rejoué ; une autre erreur ne l'est pas ; au-delà de trois
/// essais, l'erreur remonte.
#[sqlx::test(migrations = false)]
async fn rejeu_automatique(pool: PgPool) {
    let interblocage = "DO $$ BEGIN RAISE EXCEPTION 'simulé' USING ERRCODE = '40P01'; END $$";
    let essais = AtomicU32::new(0);
    let resultat = rejouer(async || {
        let n = essais.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            sqlx::query(interblocage).execute(&pool).await?;
        }
        Ok::<_, Erreur>(n)
    })
    .await;
    assert_eq!(resultat.expect("réussi au troisième essai"), 2);

    essais.store(0, Ordering::SeqCst);
    let e = rejouer(async || {
        essais.fetch_add(1, Ordering::SeqCst);
        sqlx::query(interblocage).execute(&pool).await?;
        Ok::<_, Erreur>(())
    })
    .await
    .expect_err("toujours bloqué");
    assert!(e.est_rejouable());
    assert_eq!(essais.load(Ordering::SeqCst), coeur::transaction::ESSAIS);

    essais.store(0, Ordering::SeqCst);
    let _ = rejouer(async || {
        essais.fetch_add(1, Ordering::SeqCst);
        Err::<(), _>(Erreur::metier("X", "refus métier"))
    })
    .await;
    assert_eq!(
        essais.load(Ordering::SeqCst),
        1,
        "un refus métier n'est pas rejoué"
    );
}
