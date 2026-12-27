//! Phase 10, B27 (D-086) : « Clôturer la période » — ce qui manque, la clôture, rouvrir, terminer.

mod commun;

use coeur::contexte::Contexte;
use coeur::evaluation::periodes::preparer_cloture;
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::eleves::quitter;
use coeur::vues::cloture::{
    ClasseCloture, DemandeCloture, EcranCloture, GroupeCloture, cloturer, ecran_cloture, rouvrir,
    terminer,
};
use commun::notes::{Monde, code, evaluation, notee, noter, preparer};
use commun::{compter, membre};
use domaine::enums::StatutInscription;
use domaine::id::CalendrierPeriodeId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 12 - 27);

async fn voir(
    pool: &PgPool,
    ctx: &Contexte,
    p: Option<CalendrierPeriodeId>,
    le: Date,
) -> EcranCloture {
    let d = DemandeCloture {
        periode: p,
        groupe: None,
    };
    ecran_cloture(pool, ctx, &d, le).await.expect("écran")
}

fn de<'a>(e: &'a EcranCloture, nom: &str) -> &'a ClasseCloture {
    e.classes.iter().find(|c| c.libelle == nom).expect("classe")
}

fn nombres(e: &EcranCloture) -> Vec<&str> {
    e.cartes.iter().map(|c| c.nombre.as_str()).collect()
}

/// Un devoir de maths : Bah et Camara notées, Diallo oubliée.
async fn un_devoir(pool: &PgPool, m: &Monde) -> domaine::id::EvaluationId {
    let d = evaluation(pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 15)).await;
    noter(
        pool,
        &m.ctx,
        d,
        &[notee(m.eleves[0], "14"), notee(m.eleves[1], "8")],
    )
    .await;
    d
}

#[sqlx::test(migrations = false)]
async fn cloturer_ce_que_l_on_a_vu(pool: PgPool) {
    let m = preparer(&pool).await;
    // Rien encore : la classe est à compléter, et la clôture le dirait.
    let e = voir(&pool, &m.ctx, None, LE).await;
    assert_eq!(e.periode, Some(m.t1));
    assert_eq!(de(&e, "CM2 A").manques, ["Aucune évaluation cette période"]);
    assert_eq!(e.classes.len(), 1, "CM2 B n'a pas d'élève");
    assert_eq!(nombres(&e), ["1", "1", "0"]);

    un_devoir(&pool, &m).await;
    let e = voir(&pool, &m.ctx, None, LE).await;
    let c = de(&e, "CM2 A");
    assert_eq!(c.manques, ["1 note manque : Mathématiques (1)"]);
    assert_eq!(c.infos, ["Sans évaluation : Français"]);
    assert_eq!(c.etat, "3 bulletins à faire");
    let vu = e.a_cloturer.clone().expect("à clôturer");
    assert_eq!(
        (vu.manquantes_vues, vu.bouton.as_str()),
        (1, "Clôturer malgré 1 note manquante")
    );
    assert!(
        !vu.a_savoir.iter().any(|s| s.contains("d'ici là")),
        "période finie"
    );
    assert!(
        vu.a_savoir
            .iter()
            .any(|s| s.contains("matières sans évaluation") && s.contains("CM2 A"))
    );
    // Un devoir créé entre-temps : trois notes de plus manquent, rien ne se fait.
    let f = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    assert_eq!(
        code(cloturer(&pool, &m.ctx, m.t1, vu.manquantes_vues, LE).await),
        "NOTES_NON_SAISIES"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM bulletin").await, 0);
    let notes = [
        notee(m.eleves[0], "9"),
        notee(m.eleves[1], "9"),
        notee(m.eleves[2], "9"),
    ];
    noter(&pool, &m.ctx, f, &notes).await;
    let e = cloturer(&pool, &m.ctx, m.t1, 1, LE).await.expect("clôture");
    assert_eq!(
        e.fait.as_deref(),
        Some("Période clôturée : 3 bulletins faits.")
    );
    assert!(e.cloturee && e.a_cloturer.is_none());
    let c = de(&e, "CM2 A");
    assert_eq!(
        (c.etat.as_str(), c.manques.len(), c.peut_rouvrir),
        ("3 bulletins", 0, true)
    );
    assert_eq!(
        code(cloturer(&pool, &m.ctx, m.t1, 1, LE).await),
        "PERIODE_CLOTUREE"
    );
    // La suivante n'a pas commencé : on ne la propose pas, et le moteur la refuse.
    assert_eq!(voir(&pool, &m.ctx, None, LE).await.periode, Some(m.t1));
    let e = voir(&pool, &m.ctx, Some(m.t2), LE).await;
    assert!(e.a_cloturer.is_none() && e.nature.starts_with("Cette période commence le"));
    assert_eq!(
        code(cloturer(&pool, &m.ctx, m.t2, 0, LE).await),
        "PERIODE_PAS_COMMENCEE"
    );
}

/// D-022 point 1 : permise un peu avant la fin, en disant ce qui ne comptera pas.
#[sqlx::test(migrations = false)]
async fn avant_la_fin(pool: PgPool) {
    let m = preparer(&pool).await;
    un_devoir(&pool, &m).await;
    let le = date!(2026 - 12 - 15);
    let e = voir(&pool, &m.ctx, None, le).await;
    let vu = e.a_cloturer.expect("à clôturer");
    assert!(
        vu.a_savoir
            .iter()
            .any(|s| s.starts_with("La période finit le 20/12/2026"))
    );
    cloturer(&pool, &m.ctx, m.t1, 1, le).await.expect("clôture");
}

/// E-127 : un élève parti avant la fin n'a pas de bulletin, ses notes ne sont plus réclamées ;
/// passé dans une autre classe, elles le restent.
#[sqlx::test(migrations = false)]
async fn parti_ou_change_de_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let d = un_devoir(&pool, &m).await;
    // Camara aussi sans note, puis change de classe ; Diallo abandonne.
    let f = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    noter(&pool, &m.ctx, f, &[notee(m.eleves[0], "9")]).await;
    let _ = d;
    changer_de_classe(&pool, &m.ctx, m.eleves[1], m.cm2b, date!(2026 - 12 - 01))
        .await
        .expect("changer");
    quitter(
        &pool,
        &m.ctx,
        m.eleves[2],
        StatutInscription::Abandon,
        Some(date!(2026 - 12 - 05)),
    )
    .await
    .expect("départ");
    let b = preparer_cloture(&pool, &m.ctx, m.t1)
        .await
        .expect("préparer");
    assert_eq!(b.bulletins, 2);
    let e = voir(&pool, &m.ctx, None, LE).await;
    assert_eq!(
        de(&e, "CM2 A").manques,
        ["1 note manque : Français (1)"],
        "Camara seule"
    );
    assert_eq!(e.a_cloturer.expect("à clôturer").manquantes_vues, 1);

    // D46 (2) : rouvrir CM2 A annule aussi le bulletin de Camara, en CM2 B.
    cloturer(&pool, &m.ctx, m.t1, 1, LE).await.expect("clôture");
    let e = rouvrir(&pool, &m.ctx, m.t1, m.cm2a, "Note oubliée", LE)
        .await
        .expect("rouvrir");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .contains("2 bulletins annulés")
    );
    let a = de(&e, "CM2 A");
    assert!(a.en_cours.is_some() && a.peut_terminer && !a.peut_rouvrir);
    assert!(
        a.en_cours
            .as_ref()
            .expect("en cours")
            .phrase
            .ends_with(": Note oubliée")
    );
    assert_eq!(a.manques, ["1 note manque : Français (1)"]);
    let b = de(&e, "CM2 B");
    assert!(
        b.manques[0].starts_with("1 élève sans bulletin : refait à la fin"),
        "{:?}",
        b.manques
    );
    assert_eq!(nombres(&e), ["2", "1", "1"]);
    let accueil = coeur::accueil::aujourdhui(&pool, &m.ctx, LE)
        .await
        .expect("accueil");
    assert!(
        accueil
            .cartes
            .iter()
            .any(|c| c.code == "reouvertures" && c.nombre == 1)
    );

    let r = a.en_cours.as_ref().expect("en cours").reouverture;
    let e = terminer(&pool, &m.ctx, m.t1, r, LE)
        .await
        .expect("terminer");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .contains("2 bulletins refaits"),
        "{:?}",
        e.fait
    );
    assert_eq!(nombres(&e), ["2", "0"]);
    assert!(de(&e, "CM2 A").infos[0].contains("terminée le"));
    assert!(de(&e, "CM2 B").manques.is_empty());
    let accueil = coeur::accueil::aujourdhui(&pool, &m.ctx, LE)
        .await
        .expect("accueil");
    assert!(!accueil.cartes.iter().any(|c| c.code == "reouvertures"));
}

#[sqlx::test(migrations = false)]
async fn qui_peut_quoi(pool: PgPool) {
    let m = preparer(&pool).await;
    un_devoir(&pool, &m).await;
    let r = ecran_cloture(&pool, &m.prof, &DemandeCloture::default(), LE).await;
    assert_eq!(code(r), "INTERDIT");
    assert_eq!(
        code(cloturer(&pool, &m.prof, m.t1, 9, LE).await),
        "INTERDIT"
    );
    // Le censeur clôture et termine ; il ne rouvre pas (D43).
    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let e = cloturer(&pool, &censeur, m.t1, 1, LE)
        .await
        .expect("clôture");
    assert!(!de(&e, "CM2 A").peut_rouvrir && e.rouvrir_a_savoir.is_empty());
    assert_eq!(
        code(rouvrir(&pool, &censeur, m.t1, m.cm2a, "x", LE).await),
        "INTERDIT"
    );
    assert_eq!(
        code(rouvrir(&pool, &m.ctx, m.t1, m.cm2a, "  ", LE).await),
        "CHAMP_OBLIGATOIRE"
    );
    let e = rouvrir(&pool, &m.ctx, m.t1, m.cm2a, "Erreur", LE)
        .await
        .expect("rouvrir");
    let id = de(&e, "CM2 A")
        .en_cours
        .clone()
        .expect("en cours")
        .reouverture;
    let e = voir(&pool, &censeur, None, LE).await;
    assert!(de(&e, "CM2 A").peut_terminer);
    let d = DemandeCloture {
        periode: None,
        groupe: Some(GroupeCloture::Rouvertes),
    };
    assert_eq!(
        ecran_cloture(&pool, &censeur, &d, LE)
            .await
            .expect("écran")
            .classes
            .len(),
        1
    );
    terminer(&pool, &censeur, m.t1, id, LE)
        .await
        .expect("terminer");
    assert_eq!(
        code(terminer(&pool, &censeur, m.t1, id, LE).await),
        "REOUVERTURE_FERMEE"
    );
    let e = ecran_cloture(&pool, &censeur, &d, LE).await.expect("écran");
    assert_eq!(e.vide.as_deref(), Some("Aucune classe rouverte."));
}
