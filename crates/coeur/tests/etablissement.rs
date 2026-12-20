//! Tranche 6b : localité, cycles, salles, enseignants, et leurs lectures (SERVICES.md).

mod commun;

use coeur::Famille;
use coeur::acces::{self, CibleAffectation};
use coeur::etablissement::lecture;
use coeur::etablissement::structure::{self, DemandeEnseignant, DemandeSalle};
use commun::{compter, installer, membre};
use domaine::enums::{Sexe, TypeSalle};
use domaine::id::SalleId;
use sqlx::PgPool;

fn salle(nom: &str) -> DemandeSalle {
    DemandeSalle {
        nom: nom.into(),
        capacite: Some(45),
        type_salle: TypeSalle::Ordinaire,
        partageable: false,
    }
}

fn enseignant(nom: &str) -> DemandeEnseignant {
    DemandeEnseignant {
        nom: nom.into(),
        prenom: "Fatoumata".into(),
        matricule: None,
        sexe: Some(Sexe::Feminin),
        telephone: Some("621 11 22 33".into()),
        compte: None,
    }
}

async fn version_ecole(pool: &PgPool) -> i64 {
    compter(pool, "SELECT version FROM ecole").await
}

#[sqlx::test(migrations = false)]
async fn situer_l_ecole(pool: PgPool) {
    let ctx = installer(&pool).await;
    let v = version_ecole(&pool).await;
    let v2 = structure::situer_ecole(&pool, &ctx, Some("GN-C-KAL-ALMAMYA"), v)
        .await
        .expect("situer");
    assert_eq!(v2, v + 1);
    let e = structure::situer_ecole(&pool, &ctx, None, v)
        .await
        .expect_err("version périmée");
    assert_eq!(e.code(), "MODIFIEE_ENTRE_TEMPS");
    let e = structure::situer_ecole(&pool, &ctx, Some("GN-NULLE-PART"), v2)
        .await
        .expect_err("inconnue");
    assert_eq!(e.code(), "LOCALITE_INCONNUE");
    assert_eq!(
        structure::situer_ecole(&pool, &ctx, None, v2)
            .await
            .expect("retirer"),
        v2 + 1
    );

    // Par défaut, seul le directeur situe l'école.
    let secretaire = membre(&pool, &ctx, "secr", "secretaire").await;
    let e = structure::situer_ecole(&pool, &secretaire, None, v2 + 1)
        .await
        .expect_err("interdit");
    assert_eq!(e.famille(), Famille::Interdit);
}

#[sqlx::test(migrations = false)]
async fn ajouter_des_cycles(pool: PgPool) {
    let ctx = installer(&pool).await;
    let ajoutes = structure::ajouter_cycles(&pool, &ctx, &["PRIMAIRE".into(), "COLLEGE".into()])
        .await
        .expect("cycles");
    assert_eq!(
        ajoutes,
        vec!["COLLEGE".to_owned()],
        "PRIMAIRE était déjà proposé"
    );
    let e = structure::ajouter_cycles(&pool, &ctx, &["LYCEE".into(), "FAC".into()])
        .await
        .expect_err("inconnu");
    assert_eq!(e.code(), "CYCLE_INCONNU");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM ecole_cycle").await,
        2,
        "refusé = rien d'écrit"
    );

    // Un cycle retiré (par la tranche T1) puis repris revit sous la même ligne.
    commun::executer(&pool, "UPDATE ecole_cycle SET deleted_at = now() FROM cycle c WHERE c.id = cycle_id AND c.code = 'COLLEGE'").await;
    assert_eq!(
        structure::ajouter_cycles(&pool, &ctx, &["COLLEGE".into()])
            .await
            .expect("reprise"),
        vec!["COLLEGE".to_owned()]
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM ecole_cycle WHERE deleted_at IS NULL"
        )
        .await,
        2
    );
}

#[sqlx::test(migrations = false)]
async fn salles(pool: PgPool) {
    let ctx = installer(&pool).await;
    let a = structure::creer_salle(&pool, &ctx, &salle("Salle 1"))
        .await
        .expect("salle");
    let e = structure::creer_salle(&pool, &ctx, &salle("SALLE 1"))
        .await
        .expect_err("même nom");
    assert_eq!(e.code(), "SALLE_NOM_DEJA_UTILISE");
    let e = structure::creer_salle(
        &pool,
        &ctx,
        &DemandeSalle {
            capacite: Some(0),
            ..salle("Salle 2")
        },
    )
    .await
    .expect_err("capacité");
    assert_eq!(e.famille(), Famille::Validation);
    let e = structure::creer_salle(&pool, &ctx, &salle("   "))
        .await
        .expect_err("sans nom");
    assert_eq!(e.code(), "CHAMP_OBLIGATOIRE");

    let terrain = DemandeSalle {
        nom: "Terrain".into(),
        capacite: None,
        type_salle: TypeSalle::Sport,
        partageable: true,
    };
    let v = structure::modifier_salle(&pool, &ctx, a, 1, &terrain)
        .await
        .expect("modifier");
    assert_eq!(v, 2);
    let e = structure::modifier_salle(&pool, &ctx, a, 1, &salle("Autre"))
        .await
        .expect_err("version périmée");
    assert_eq!(e.code(), "MODIFIEE_ENTRE_TEMPS");
    let e = structure::modifier_salle(&pool, &ctx, SalleId::nouveau(), 1, &salle("X"))
        .await
        .expect_err("inconnue");
    assert_eq!(e.famille(), Famille::Introuvable);

    let vues = lecture::salles(&pool, &ctx).await.expect("lecture");
    assert_eq!(vues.len(), 1);
    assert_eq!(
        (
            vues[0].nom.as_str(),
            vues[0].type_salle,
            vues[0].partageable,
            vues[0].version
        ),
        ("Terrain", TypeSalle::Sport, true, 2)
    );
}

/// Deux postes modifient la même salle à partir de la même version : une seule modification
/// passe, l'autre apprend que la fiche a changé (aucune n'écrase l'autre en silence).
#[sqlx::test(migrations = false)]
async fn verrou_optimiste_sous_concurrence(pool: PgPool) {
    let ctx = installer(&pool).await;
    let s = structure::creer_salle(&pool, &ctx, &salle("Salle 1"))
        .await
        .expect("salle");
    for version in 1..=5 {
        let (da, db) = (salle(&format!("A{version}")), salle(&format!("B{version}")));
        let (a, b) = tokio::join!(
            structure::modifier_salle(&pool, &ctx, s, version, &da),
            structure::modifier_salle(&pool, &ctx, s, version, &db),
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|r| **r).count(),
            1,
            "{a:?} / {b:?}"
        );
        let perdant = a.as_ref().err().or(b.as_ref().err()).expect("un refus");
        assert_eq!(perdant.code(), "MODIFIEE_ENTRE_TEMPS");
        assert_eq!(
            compter(&pool, "SELECT version FROM salle").await,
            version + 1
        );
    }
}

#[sqlx::test(migrations = false)]
async fn enseignants(pool: PgPool) {
    let ctx = installer(&pool).await;
    let sans_compte = structure::creer_enseignant(&pool, &ctx, &enseignant("Sylla"))
        .await
        .expect("fiche");
    let e = structure::creer_enseignant(
        &pool,
        &ctx,
        &DemandeEnseignant {
            telephone: Some("12".into()),
            ..enseignant("Bangoura")
        },
    )
    .await
    .expect_err("téléphone");
    assert_eq!(e.code(), "FORMAT_INVALIDE");
    let avec_matricule = DemandeEnseignant {
        matricule: Some("ENS-01".into()),
        ..enseignant("Keita")
    };
    structure::creer_enseignant(&pool, &ctx, &avec_matricule)
        .await
        .expect("matricule");
    let e = structure::creer_enseignant(&pool, &ctx, &avec_matricule)
        .await
        .expect_err("matricule pris");
    assert_eq!(e.code(), "ENSEIGNANT_MATRICULE_DEJA_UTILISE");

    // Compte lié : exige le rôle enseignant dans l'école (référence § 6).
    let secretaire = membre(&pool, &ctx, "secr", "secretaire").await;
    let lie = DemandeEnseignant {
        compte: Some(secretaire.utilisateur_id),
        ..enseignant("Diallo")
    };
    let e = structure::creer_enseignant(&pool, &ctx, &lie)
        .await
        .expect_err("sans rôle");
    assert_eq!(e.code(), "ENSEIGNANT_SANS_ROLE");
    acces::affecter(
        &pool,
        &ctx,
        secretaire.utilisateur_id,
        &CibleAffectation::Role("enseignant".into()),
    )
    .await
    .expect("rôle");
    let fiche = structure::creer_enseignant(&pool, &ctx, &lie)
        .await
        .expect("fiche liée");
    let e = structure::creer_enseignant(&pool, &ctx, &lie)
        .await
        .expect_err("une fiche par compte");
    assert_eq!(e.code(), "ENSEIGNANT_COMPTE_DEJA_LIE");

    let v = structure::modifier_enseignant(
        &pool,
        &ctx,
        sans_compte,
        1,
        &DemandeEnseignant {
            prenom: "Mariama".into(),
            ..enseignant("Sylla")
        },
    )
    .await
    .expect("modifier");
    let v = structure::retirer_enseignant(&pool, &ctx, sans_compte, v)
        .await
        .expect("retirer");
    assert_eq!(v, 3);
    let e = structure::retirer_enseignant(&pool, &ctx, fiche, 7)
        .await
        .expect_err("version");
    assert_eq!(e.code(), "MODIFIEE_ENTRE_TEMPS");

    let vues = lecture::enseignants(&pool, &ctx).await.expect("lecture");
    let noms: Vec<_> = vues
        .iter()
        .map(|v| (v.nom.as_str(), v.actif, v.a_un_compte))
        .collect();
    assert_eq!(
        noms,
        [
            ("Diallo", true, true),
            ("Keita", true, false),
            ("Sylla", false, false)
        ]
    );
    assert_eq!(vues[2].telephone.as_deref(), Some("+224621112233"));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM enseignant WHERE modifie_par IS NULL OR appareil_id IS NULL"
        )
        .await,
        0
    );

    let e = lecture::enseignants(&pool, &secretaire)
        .await
        .expect_err("lecture interdite");
    assert_eq!(e.famille(), Famille::Interdit);
}
