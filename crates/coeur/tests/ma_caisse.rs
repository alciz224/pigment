//! Phase 10, B9 (D-067) : « Ma caisse » — les reçus du jour, ce que la caisse doit contenir,
//! l'annulation motivée (D66), l'arrêté du soir (D69, D150).

mod commun;

use coeur::Famille;
use coeur::finances::caisse::{DemandePaiement, arretes, encaisser, valider_arrete};
use coeur::finances::compte::compte;
use coeur::vues::ma_caisse::{annuler, arreter, ma_caisse};
use commun::notes::{Monde, preparer};
use domaine::finances::Ligne;
use domaine::id::{InscriptionId, PaiementId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const JOUR: Date = date!(2026 - 12 - 10);

async fn payer(
    pool: &PgPool,
    m: &Monde,
    i: InscriptionId,
    le: Date,
    mode: &str,
    montant: i64,
) -> PaiementId {
    let frais = compte(pool, &m.ctx, i, le).await.expect("compte").frais[0].id;
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(le),
            montant,
            mode: mode.into(),
            reference: (mode == "ORANGE_MONEY").then(|| "OM123".into()),
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: vec![Ligne { frais, montant }],
        },
    )
    .await
    .expect("encaissé")
    .id
}

#[sqlx::test(migrations = false)]
async fn la_caisse_du_jour_se_lit_toute_prete(pool: PgPool) {
    let m = preparer(&pool).await;
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    let c = ma_caisse(&pool, &m.ctx, JOUR).await.expect("caisse");
    assert_eq!(c.titre, "Ma caisse · jeudi 10/12/2026");
    assert_eq!(c.resume, "Aucun encaissement aujourd'hui.");
    assert!(c.vide.is_some());
    assert_eq!(c.arrete.as_ref().expect("arrêté").etat, "a_faire");

    payer(
        &pool,
        &m,
        m.eleves[0],
        date!(2026 - 12 - 09),
        "ESPECES",
        50_000,
    )
    .await;
    payer(&pool, &m, m.eleves[0], JOUR, "ESPECES", 100_000).await;
    payer(&pool, &m, m.eleves[1], JOUR, "ORANGE_MONEY", 200_000).await;
    let c = ma_caisse(&pool, &m.ctx, JOUR).await.expect("caisse");
    assert_eq!(c.resume, "3 reçus · 350\u{a0}000\u{a0}GNF encaissés");
    let cartes: Vec<_> = c
        .cartes
        .iter()
        .map(|k| (k.titre.as_str(), k.valeur.as_str(), k.detail.as_str()))
        .collect();
    assert_eq!(
        cartes,
        [
            (
                "Espèces attendues",
                "150\u{a0}000\u{a0}GNF",
                "dans la caisse"
            ),
            ("Autres modes", "200\u{a0}000\u{a0}GNF", "Orange Money"),
            ("Reçus", "3", "dont 1 d'un jour précédent"),
            ("Arrêté du soir", "À faire", "compter la caisse"),
        ]
    );
    // Les plus récents d'abord ; celui de la veille avec sa date.
    assert_eq!(c.recus.len(), 3);
    assert_eq!(c.recus[2].quand, "09/12/2026");
    assert_eq!(c.recus[0].eleves, "CAMARA Aïssatou");
    assert_eq!(c.recus[0].mode, "Orange Money · réf. OM123");
    assert_eq!(c.recus[0].montant, "200\u{a0}000\u{a0}GNF");
    assert!(c.recus.iter().all(|r| r.peut_annuler && r.annule.is_none()));
    assert_eq!(
        c.arrete.expect("arrêté").consigne,
        "Compter les espèces de la caisse : 150\u{a0}000\u{a0}GNF attendus."
    );
    // Sans permission de caisse : refusé.
    let e = ma_caisse(&pool, &m.prof, JOUR).await.expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
}

#[sqlx::test(migrations = false)]
async fn annuler_puis_arreter_la_caisse(pool: PgPool) {
    let m = preparer(&pool).await;
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    let p = payer(&pool, &m, m.eleves[0], JOUR, "ESPECES", 100_000).await;
    payer(&pool, &m, m.eleves[1], JOUR, "ESPECES", 50_000).await;
    let c = ma_caisse(&pool, &m.ctx, JOUR).await.expect("caisse");
    let r = c.recus.iter().find(|r| r.paiement == p).expect("reçu");

    // Motif obligatoire (D66) ; puis l'annulation reste lisible, avec son motif.
    let e = annuler(&pool, &m.ctx, JOUR, p, r.version, "  ")
        .await
        .expect_err("motif");
    assert_eq!(e.code(), "MOTIF_OBLIGATOIRE");
    let c = annuler(&pool, &m.ctx, JOUR, p, r.version, "Erreur de montant")
        .await
        .expect("annulé");
    let r = c.recus.iter().find(|r| r.paiement == p).expect("reçu");
    assert_eq!(r.annule.as_deref(), Some("Annulé : Erreur de montant"));
    assert!(!r.peut_annuler);
    assert_eq!(c.resume, "1 reçu · 50\u{a0}000\u{a0}GNF encaissés");
    assert_eq!(c.cartes[0].valeur, "50\u{a0}000\u{a0}GNF");
    assert_eq!(c.cartes[2].detail, "et 1 annulé");

    // Un écart sans commentaire est refusé ; avec, l'arrêté est remis.
    let e = arreter(&pool, &m.ctx, JOUR, 45_000, None)
        .await
        .expect_err("commentaire");
    assert_eq!(e.code(), "COMMENTAIRE_OBLIGATOIRE");
    let c = arreter(&pool, &m.ctx, JOUR, 45_000, Some("Billet abîmé"))
        .await
        .expect("arrêté");
    let a = c.arrete.expect("arrêté");
    assert_eq!((a.etat, a.ton), ("remis", "attention"));
    assert_eq!(a.message.as_deref(), Some("Manque de 5\u{a0}000\u{a0}GNF."));
    assert_eq!(
        (a.especes_comptees, a.commentaire.as_deref()),
        (Some(45_000), Some("Billet abîmé"))
    );
    assert!(a.modifiable);
    // Un encaissement après l'arrêté remis : à refaire, dit avant la validation.
    let p2 = payer(&pool, &m, m.eleves[2], JOUR, "ESPECES", 10_000).await;
    let c = ma_caisse(&pool, &m.ctx, JOUR).await.expect("caisse");
    let a = c.arrete.expect("arrêté");
    assert!(
        a.consigne
            .starts_with("La caisse a changé depuis cet arrêté"),
        "{}",
        a.consigne
    );
    assert_eq!(c.cartes[3].detail, "à refaire : la caisse a changé");
    let r2 = c.recus.iter().find(|r| r.paiement == p2).expect("reçu");
    annuler(&pool, &m.ctx, JOUR, p2, r2.version, "Doublon")
        .await
        .expect("annulé");
    // Corrigé : la caisse tombe juste.
    let c = arreter(&pool, &m.ctx, JOUR, 50_000, None)
        .await
        .expect("corrigé");
    assert_eq!(
        c.arrete.expect("arrêté").message.as_deref(),
        Some("La caisse tombe juste.")
    );

    // Validé : figé, plus d'annulation par l'encaisseur seul… sauf avec `paiement.annuler`.
    let v = arretes(&pool, &m.ctx, m.annee).await.expect("arrêtés");
    valider_arrete(&pool, &m.ctx, v[0].id, v[0].version)
        .await
        .expect("validé");
    let c = ma_caisse(&pool, &m.ctx, JOUR).await.expect("caisse");
    let a = c.arrete.expect("arrêté");
    assert_eq!((a.etat, a.modifiable), ("valide", false));
    assert_eq!(c.cartes[3].valeur, "Validé");
    // (les reçus validés ne comptent plus : la caisse attend 0)
    let e = arreter(&pool, &m.ctx, JOUR, 0, None)
        .await
        .expect_err("figé");
    assert_eq!(e.code(), "ARRETE_VALIDE");
}
