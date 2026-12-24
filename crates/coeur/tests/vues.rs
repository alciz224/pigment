//! Phase 9, P9c (D-058) : les lectures d'écran (feuille d'appel, fiche de l'élève) et la
//! recherche d'un élève ouverte à qui doit le trouver.

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::scolarite::lecture::rechercher_eleves;
use coeur::vues::{Etat, feuille_d_appel, fiche_eleve, mes_cours};
use commun::membre;
use commun::notes::preparer;
use domaine::enums::{DemiJournee, TypeAbsence};
use domaine::id::EleveId;
use sqlx::PgPool;
use time::macros::{date, datetime};

/// L'enseignant ouvre la feuille de sa classe : tout le monde présent par défaut, le matin
/// choisi ; après son appel, l'absent est marqué et le moment suivant est proposé.
#[sqlx::test(migrations = false)]
async fn la_feuille_d_appel_est_pre_remplie(pool: PgPool) {
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 11 - 02);
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, lundi, None, None)
        .await
        .expect("feuille");
    assert_eq!(f.classe, "CM2 A");
    assert_eq!(f.demi_journee, Some(DemiJournee::Matin), "{f:?}");
    assert!(f.ouvert);
    assert_eq!(
        f.lignes
            .iter()
            .map(|l| l.nom_affiche.as_str())
            .collect::<Vec<_>>(),
        ["BAH Aïssatou", "CAMARA Aïssatou", "DIALLO Aïssatou"]
    );
    assert!(f.lignes.iter().all(|l| l.etat == Etat::Present));
    assert_eq!(f.resume, "3 élèves : 3 présents.");
    assert!(
        f.moments
            .iter()
            .all(|m| m.fait.is_none() && m.ferme.is_none())
    );

    faire_l_appel(
        &pool,
        &m.prof,
        Quand::Appareil {
            fait_le: datetime!(2026-11-02 08:05 UTC),
            ecart_secondes: Some(3),
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: m.eleves[1],
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");

    // Sans moment demandé : l'après-midi, encore à faire.
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, lundi, None, None)
        .await
        .expect("feuille");
    assert_eq!(f.demi_journee, Some(DemiJournee::ApresMidi), "{f:?}");
    let matin = &f.moments[0];
    assert!(
        matin
            .fait
            .as_deref()
            .is_some_and(|t| t.ends_with(" à 08:05")),
        "{matin:?}"
    );
    // Le matin, demandé : l'absente y est, avec de quoi justifier.
    let f = feuille_d_appel(
        &pool,
        &m.prof,
        m.cm2a,
        lundi,
        Some(DemiJournee::Matin),
        None,
    )
    .await
    .expect("feuille");
    let camara = &f.lignes[1];
    assert_eq!(camara.etat, Etat::Absent);
    assert!(camara.absence.is_some() && camara.version.is_some() && !camara.justifiee);
    assert_eq!(f.resume, "3 élèves : 2 présents, 1 absent.");

    // Un dimanche : fermé, la raison en une phrase.
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, date!(2026 - 11 - 08), None, None)
        .await
        .expect("feuille");
    assert!(!f.ouvert);
    assert!(f.resume.starts_with("Pas d'appel : "), "{}", f.resume);

    // Pas sa classe : refusé (CM2 B n'a aucun de ses cours).
    let refus = feuille_d_appel(&pool, &m.prof, m.cm2b, lundi, None, None)
        .await
        .expect_err("refus");
    assert_eq!(refus.famille(), Famille::Interdit, "{refus:?}");
}

/// La fiche : identité, classe, contact principal ; les pastilles suivent les permissions et
/// disparaissent à zéro ; le comptable trouve l'élève et l'ouvre, sans bouton de modification.
#[sqlx::test(migrations = false)]
async fn la_fiche_et_la_recherche_suivent_les_droits(pool: PgPool) {
    let m = preparer(&pool).await;
    let eleve: uuid::Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(m.eleves[0].0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    let eleve = EleveId(eleve);
    let lundi = date!(2026 - 11 - 02);

    let f = fiche_eleve(&pool, &m.ctx, eleve, lundi)
        .await
        .expect("fiche");
    assert_eq!(f.nom_affiche, "BAH Aïssatou");
    assert_eq!(f.identite, "fille, 11 ans");
    assert_eq!(f.classe.as_deref(), Some("CM2 A"));
    assert_eq!(f.annee, "2026-2027");
    assert!(f.situation.is_none() && f.peut_modifier);
    assert!(f.pastilles.is_empty(), "{:?}", f.pastilles);
    let c = f.contact.as_ref().expect("contact");
    assert_eq!(c.nom_affiche, "BAH Mariama");

    // Une absence non justifiée : la pastille apparaît pour la direction.
    faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Rattrapage(lundi),
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: m.eleves[0],
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    let f = fiche_eleve(&pool, &m.ctx, eleve, lundi)
        .await
        .expect("fiche");
    let p = f
        .pastilles
        .iter()
        .find(|p| p.code == "absences")
        .expect("absences");
    assert_eq!(
        (p.nombre, p.phrase.as_str(), p.ecran),
        (1, "1 absence non justifiée", "appel.suivi")
    );

    // Le comptable : il trouve l'élève (refusé avant D-058), avec sa classe et son
    // inscription ; sa fiche n'a pas la pastille des absences, ni de bouton de modification.
    let comptable = membre(&pool, &m.ctx, "622000777", "comptable").await;
    let trouves = rechercher_eleves(&pool, &comptable, "bah")
        .await
        .expect("recherche");
    assert_eq!(trouves.len(), 1, "{trouves:?}");
    assert_eq!(trouves[0].inscription, m.eleves[0]);
    assert_eq!(trouves[0].classe.as_deref(), Some("CM2 A"));
    let f = fiche_eleve(&pool, &comptable, eleve, lundi)
        .await
        .expect("fiche");
    assert!(
        f.pastilles.iter().all(|p| p.code != "absences"),
        "{:?}",
        f.pastilles
    );
    assert!(!f.peut_modifier);

    // L'enseignant ne cherche pas dans toute l'école.
    for r in [
        rechercher_eleves(&pool, &m.prof, "bah").await.map(|_| ()),
        fiche_eleve(&pool, &m.prof, eleve, lundi).await.map(|_| ()),
    ] {
        assert_eq!(r.expect_err("refus").famille(), Famille::Interdit);
    }
}

/// « Mes cours » : les cours de l'enseignant, avec l'appel et les notes qui l'attendent ;
/// vide pour qui n'enseigne pas.
#[sqlx::test(migrations = false)]
async fn mes_cours_disent_ce_qui_attend(pool: PgPool) {
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 11 - 02);
    commun::notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 30)).await;
    let cours = mes_cours(&pool, &m.prof, lundi).await.expect("cours");
    assert_eq!(cours.len(), 1, "{cours:?}");
    let c = &cours[0];
    assert_eq!((c.classe_nom.as_str(), c.attribution), ("CM2 A", m.maths));
    assert_eq!(c.notes_a_saisir, 1);
    assert!(c.appel_a_faire);
    // Le dimanche, pas d'appel attendu.
    let cours = mes_cours(&pool, &m.prof, date!(2026 - 11 - 08))
        .await
        .expect("cours");
    assert!(!cours[0].appel_a_faire);
    // Le directeur n'a pas de cours.
    assert!(
        mes_cours(&pool, &m.ctx, lundi)
            .await
            .expect("cours")
            .is_empty()
    );
}
