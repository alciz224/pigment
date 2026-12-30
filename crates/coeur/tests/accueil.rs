//! Phase 9, P9b (D-057) : les cartes « Aujourd'hui ».

mod commun;

use coeur::accueil::{Aujourdhui, Importance, aujourdhui};
use commun::notes::*;
use sqlx::PgPool;
use time::macros::date;

fn carte<'a>(a: &'a Aujourdhui, code: &str) -> Option<&'a coeur::accueil::Carte> {
    a.cartes.iter().find(|c| c.code == code)
}

fn codes(a: &Aujourdhui) -> Vec<&str> {
    a.cartes.iter().map(|c| c.code).collect()
}

/// L'enseignant : l'appel de sa classe et ses évaluations sans notes ; rien de l'argent ni de
/// la direction. Une carte disparaît quand la tâche est faite.
#[sqlx::test(migrations = false)]
async fn l_enseignant_voit_ses_taches(pool: PgPool) {
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 10 - 12);
    let e = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 09)).await;
    // Une évaluation datée après aujourd'hui n'attend pas encore ses notes.
    evaluation(&pool, &m.prof, m.maths, "COMPO", date!(2026 - 10 - 20)).await;

    let a = aujourdhui(&pool, &m.prof, lundi).await.expect("accueil");
    // Le compte de test a son numéro pour prénom.
    assert_eq!(a.salutation, "Bonjour 622000555", "{a:?}");
    assert_eq!(a.annee.as_deref(), Some("2026-2027"));
    let appel = carte(&a, "appel").expect("appel");
    assert_eq!((appel.nombre, appel.ecran), (1, "appel.faire"));
    assert_eq!(appel.phrase, "Appel à faire : CM2 A.");
    assert_eq!(appel.importance, Importance::Importante);
    let notes = carte(&a, "notes").expect("notes");
    assert_eq!((notes.nombre, notes.ecran), (1, "notes.saisir"));
    assert_eq!(notes.phrase, "1 évaluation attend encore des notes.");
    for interdite in [
        "caisse",
        "impayes",
        "rentree",
        "arretes",
        "classes_sans_appel",
        "periode",
    ] {
        assert!(
            carte(&a, interdite).is_none(),
            "{interdite} : {:?}",
            codes(&a)
        );
    }
    // Rien de technique dans ce que l'écran reçoit.
    let texte = serde_json::to_string(&a).expect("json");
    assert!(!texte.contains("ecole_id") && !texte.contains(&m.ctx.ecole_id.0.to_string()));

    // Les notes saisies : la carte s'en va.
    noter(
        &pool,
        &m.prof,
        e,
        &m.eleves.iter().map(|i| notee(*i, "12")).collect::<Vec<_>>(),
    )
    .await;
    let a = aujourdhui(&pool, &m.prof, lundi).await.expect("accueil");
    assert!(carte(&a, "notes").is_none(), "{:?}", codes(&a));

    // Un dimanche (jour de repos) : pas d'appel attendu.
    let a = aujourdhui(&pool, &m.prof, date!(2026 - 10 - 18))
        .await
        .expect("accueil");
    assert!(carte(&a, "appel").is_none(), "{:?}", codes(&a));
}

/// La direction : préparer l'année, une période finie à clôturer, les classes sans appel
/// (une information, D-030) ; les importantes d'abord.
#[sqlx::test(migrations = false)]
async fn la_direction_voit_les_siennes(pool: PgPool) {
    let m = preparer(&pool).await;
    // Le lundi après la fin du premier trimestre (20 décembre).
    let a = aujourdhui(&pool, &m.ctx, date!(2026 - 12 - 21))
        .await
        .expect("accueil");
    let rentree = carte(&a, "rentree").expect("rentrée");
    assert_eq!(rentree.ecran, "aujourdhui.rentree");
    assert_eq!(
        rentree.phrase,
        "8 étapes faites sur 16. Ensuite : situer l'école."
    );
    let periode = carte(&a, "periode").expect("période");
    assert_eq!((periode.nombre, periode.ecran), (1, "notes.cloturer"));
    let sans_appel = carte(&a, "classes_sans_appel").expect("sans appel");
    // CM2 B n'a pas d'élève : pas d'appel attendu.
    assert_eq!(
        sans_appel.phrase,
        "1 classe n'a pas encore d'appel aujourd'hui."
    );
    assert_eq!(sans_appel.importance, Importance::Normale);
    // Les importantes d'abord.
    let rangs: Vec<Importance> = a.cartes.iter().map(|c| c.importance).collect();
    let mut tries = rangs.clone();
    tries.sort();
    assert_eq!(rangs, tries, "{:?}", codes(&a));
    // Pas de carte vide.
    assert!(a.cartes.iter().all(|c| c.nombre > 0));
    // Avant la fin du trimestre, rien à clôturer.
    let a = aujourdhui(&pool, &m.ctx, date!(2026 - 12 - 14))
        .await
        .expect("accueil");
    assert!(carte(&a, "periode").is_none(), "{:?}", codes(&a));
}
