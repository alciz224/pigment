//! Phase 10, B10 (D-068) : « Arrêtés à valider » — les arrêtés remis, leur écart, la
//! validation (D69, D150) ; un arrêté dont la caisse a changé est signalé à refaire.

mod commun;

use coeur::Famille;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::compte::compte;
use coeur::vues::arretes::{arretes_a_valider, valider};
use coeur::vues::ma_caisse::arreter;
use commun::notes::{Monde, preparer};
use domaine::finances::Ligne;
use domaine::id::InscriptionId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const JOUR: Date = date!(2026 - 12 - 10);

async fn payer(pool: &PgPool, m: &Monde, i: InscriptionId, montant: i64) {
    let frais = compte(pool, &m.ctx, i, JOUR).await.expect("compte").frais[0].id;
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(JOUR),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: vec![Ligne { frais, montant }],
        },
    )
    .await
    .expect("encaissé");
}

#[sqlx::test(migrations = false)]
async fn valider_les_arretes_remis(pool: PgPool) {
    let m = preparer(&pool).await;
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    let v = arretes_a_valider(&pool, &m.ctx).await.expect("liste");
    assert_eq!(v.titre, "Arrêtés à valider · 2026-2027");
    assert_eq!(v.resume, "Aucun arrêté n'attend votre validation.");
    assert!(v.vide.is_some());

    payer(&pool, &m, m.eleves[0], 100_000).await;
    payer(&pool, &m, m.eleves[1], 50_000).await;
    arreter(&pool, &m.ctx, JOUR, 145_000, Some("Billet abîmé"))
        .await
        .expect("arrêté");
    let v = arretes_a_valider(&pool, &m.ctx).await.expect("liste");
    assert_eq!(v.resume, "1 arrêté attend votre validation.");
    let a = &v.a_valider[0];
    assert_eq!(a.jour, "jeudi 10/12/2026");
    assert_eq!(
        (a.attendues.as_str(), a.comptees.as_str(), a.recus.as_str()),
        ("150\u{a0}000\u{a0}GNF", "145\u{a0}000\u{a0}GNF", "2 reçus")
    );
    assert_eq!(
        (a.ecart.as_str(), a.ton),
        ("Manque de 5\u{a0}000\u{a0}GNF.", "attention")
    );
    assert_eq!(a.commentaire.as_deref(), Some("Billet abîmé"));
    assert!(a.a_refaire.is_none());
    assert_eq!(v.cartes[0].detail, "arrêté remis");
    let cartes: Vec<_> = v
        .cartes
        .iter()
        .map(|c| (c.titre.as_str(), c.valeur.as_str()))
        .collect();
    assert_eq!(
        cartes,
        [
            ("À valider", "1"),
            ("Avec un écart", "1"),
            ("À refaire", "0"),
            ("Espèces remises", "145\u{a0}000\u{a0}GNF")
        ]
    );

    // Un encaissement après l'arrêté : signalé à refaire, et la validation le refuse.
    payer(&pool, &m, m.eleves[2], 10_000).await;
    let v = arretes_a_valider(&pool, &m.ctx).await.expect("liste");
    let a = v.a_valider[0].clone();
    assert!(
        a.a_refaire
            .as_deref()
            .is_some_and(|t| t.starts_with("La caisse a changé")),
        "{a:?}"
    );
    assert_eq!(v.cartes[2].valeur, "1");
    let e = valider(&pool, &m.ctx, a.arrete, a.version)
        .await
        .expect_err("à refaire");
    assert_eq!(e.code(), "ARRETE_A_REFAIRE");

    // Refait par le caissier, puis validé : figé, rangé avec les validés.
    arreter(&pool, &m.ctx, JOUR, 160_000, None)
        .await
        .expect("refait");
    let v = arretes_a_valider(&pool, &m.ctx).await.expect("liste");
    let a = v.a_valider[0].clone();
    assert_eq!((a.ecart.as_str(), a.ton), ("La caisse tombe juste.", "bon"));
    let v = valider(&pool, &m.ctx, a.arrete, a.version)
        .await
        .expect("validé");
    assert_eq!(
        v.fait.as_deref(),
        Some(format!("Arrêté de {} du jeudi 10/12/2026 validé.", a.caissier).as_str())
    );
    assert!(v.a_valider.is_empty());
    assert_eq!(v.valides.len(), 1);
    assert!(
        v.valides[0]
            .validation
            .as_deref()
            .is_some_and(|t| t.starts_with("Validé le "))
    );
    // Réservé à qui valide.
    let e = arretes_a_valider(&pool, &m.prof).await.expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
}
