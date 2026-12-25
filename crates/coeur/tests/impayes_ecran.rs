//! Phase 10, B11 (D-069) : l'écran « Impayés » — tous les élèves en retard, ce qui s'applique
//! (D68), dérogations, message au tuteur ; sans règle rien n'est bloqué (D-032, point 1).

mod commun;

use coeur::Famille;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::compte::compte;
use coeur::finances::impayes::{DemandeDerogation, DemandePolitique, poser_politique};
use coeur::vues::impayes::{DemandeImpayes, GroupeImpaye, deroger, ecran_impayes, ecrire, retirer};
use commun::notes::{Monde, preparer};
use domaine::enums::Consequence;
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

fn cartes(e: &coeur::vues::impayes::EcranImpayes) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn les_impayes_tout_prets(pool: PgPool) {
    let m = preparer(&pool).await;
    let tous = DemandeImpayes::default();
    let e = ecran_impayes(&pool, &m.ctx, &tous, JOUR)
        .await
        .expect("écran");
    assert_eq!(e.resume, "Aucun élève en retard de paiement.");
    assert!(e.vide.is_some());

    // Sans règle : tout le monde est montré, rien n'est bloqué.
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    payer(&pool, &m, m.eleves[0], 200_000).await;
    let e = ecran_impayes(&pool, &m.ctx, &tous, JOUR)
        .await
        .expect("écran");
    assert_eq!(e.titre, "Impayés · 2026-2027");
    assert_eq!(e.resume, "2 élèves en retard · 400\u{a0}000\u{a0}GNF");
    assert!(
        e.sans_regle
            .as_deref()
            .is_some_and(|t| t.contains("rien n'est bloqué"))
    );
    assert_eq!(e.annees.len(), 1);
    assert!(e.annees[0].choisie);
    let l = &e.lignes[0];
    assert_eq!(l.impaye, "200\u{a0}000\u{a0}GNF en retard");
    assert_eq!(l.restant, "reste 600\u{a0}000\u{a0}GNF sur l'année");
    assert_eq!(l.depuis.as_deref(), Some("depuis le 31/10/2026 · 40 jours"));
    assert_eq!(l.classe, "CM2 A");
    assert!(l.consequences.is_empty() && l.a_deroger.is_empty());
    assert!(l.message.as_deref().is_some_and(|t| {
        t.contains("retard de paiement de 200\u{a0}000\u{a0}GNF (échéance du 31/10/2026)")
    }));
    assert_eq!(e.compte, "1 à 2 sur 2 élèves");

    // Une règle : bulletin retenu 30 jours après l'échéance.
    poser_politique(
        &pool,
        &m.ctx,
        &DemandePolitique {
            annee: m.annee,
            consequence: Consequence::BloquerDelivranceBulletin,
            type_frais: None,
            jours_apres_echeance: 30,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    let e = ecran_impayes(&pool, &m.ctx, &tous, JOUR)
        .await
        .expect("écran");
    assert!(e.sans_regle.is_none());
    assert_eq!(
        cartes(&e),
        [
            ("En retard", "2"),
            ("Sous une règle", "2"),
            ("Bulletin retenu", "2"),
            ("Réinscription bloquée", "0"),
            ("Avec dérogation", "0")
        ]
    );
    let l = e
        .lignes
        .iter()
        .find(|l| l.nom_affiche.starts_with("CAMARA"))
        .expect("camara")
        .clone();
    assert_eq!(l.consequences[0].texte, "Bulletin retenu");
    assert_eq!(
        l.a_deroger[0].libelle,
        "Remettre le bulletin malgré l'impayé"
    );

    // Recherche et carte de filtre.
    let cherche = DemandeImpayes {
        texte: Some("camara".into()),
        ..Default::default()
    };
    assert_eq!(
        ecran_impayes(&pool, &m.ctx, &cherche, JOUR)
            .await
            .expect("écran")
            .lignes
            .len(),
        1
    );

    // Dérogation : motif exigé, puis accordée ; retirée.
    let d = |motif: &str| DemandeDerogation {
        inscription: l.inscription,
        consequence: Consequence::BloquerDelivranceBulletin,
        motif: motif.into(),
        date_fin: Some(date!(2027 - 01 - 31)),
    };
    let err = deroger(&pool, &m.ctx, tous.clone(), &d(" "), JOUR)
        .await
        .expect_err("motif");
    assert_eq!(err.code(), "MOTIF_OBLIGATOIRE");
    let e = deroger(&pool, &m.ctx, tous.clone(), &d("Promesse du père"), JOUR)
        .await
        .expect("dérogation");
    assert_eq!(
        e.fait.as_deref(),
        Some("Dérogation accordée : remettre le bulletin malgré l'impayé.")
    );
    assert_eq!(cartes(&e)[2], ("Bulletin retenu", "1"));
    let filtre = DemandeImpayes {
        groupe: Some(GroupeImpaye::Derogation),
        ..Default::default()
    };
    let e = ecran_impayes(&pool, &m.ctx, &filtre, JOUR)
        .await
        .expect("écran");
    assert_eq!(e.lignes.len(), 1);
    let l2 = &e.lignes[0];
    assert!(l2.consequences.is_empty() && l2.a_deroger.is_empty());
    assert!(
        l2.derogations[0]
            .texte
            .starts_with("Bulletin remis malgré l'impayé, jusqu'au 31/01/2027 ("),
        "{}",
        l2.derogations[0].texte
    );
    assert!(l2.derogations[0].texte.ends_with(") : Promesse du père"));
    let e = retirer(
        &pool,
        &m.ctx,
        filtre,
        l2.derogations[0].derogation,
        l2.derogations[0].version,
        JOUR,
    )
    .await
    .expect("retirée");
    assert!(e.vide.as_deref().is_some_and(|t| t.contains("filtres")));

    // Message au tuteur.
    let e = ecrire(
        &pool,
        &m.ctx,
        tous.clone(),
        l.inscription,
        l.message.as_deref().expect("texte"),
        JOUR,
    )
    .await
    .expect("message");
    assert_eq!(
        e.fait.as_deref(),
        Some(
            "Message déposé pour 1 tuteur ; 1 sans compte au portail le lira une fois son compte rattaché."
        )
    );

    // Réservé à qui voit l'argent.
    let err = ecran_impayes(&pool, &m.prof, &tous, JOUR)
        .await
        .expect_err("prof");
    assert_eq!(err.famille(), Famille::Interdit);
}
