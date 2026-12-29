//! Phase 10, B12 (D-070) : « Frais d'un élève » — frais sur la chaîne (D63), ajout et
//! annulation, rattrapage (D-032), réduction (D64, D142), échéancier de l'élève (D62),
//! fratrie proposée jamais appliquée.

mod commun;

use coeur::Famille;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::eleves::{DemandeReduction, DemandeTypeReduction, declarer_type_reduction};
use coeur::finances::{DemandeTarif, DemandeTypeFrais, declarer_type_frais, poser_tarif};
use coeur::scolarite::tuteurs::{DemandeTutelle, rattacher_tuteur};
use coeur::vues::frais_eleve::{
    ajouter, annuler, chercher, echeancier, frais_eleve, rattraper, reduire, retirer_reduction,
};
use commun::notes::preparer;
use domaine::enums::{CategorieFrais, LienTutelle, ModeReduction};
use domaine::finances::{Echeance, Ligne};
use domaine::id::TuteurId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const JOUR: Date = date!(2026 - 12 - 10);
const NB: &str = "\u{a0}";

fn g(n: &str) -> String {
    format!("{}{NB}GNF", n.replace(' ', NB))
}

async fn type_frais(
    pool: &PgPool,
    m: &commun::notes::Monde,
    code: &str,
    libelle: &str,
    obligatoire: bool,
    montant: i64,
) {
    declarer_type_frais(
        pool,
        &m.ctx,
        &DemandeTypeFrais {
            code: code.into(),
            libelle: libelle.into(),
            categorie: CategorieFrais::Cantine,
            obligatoire,
        },
    )
    .await
    .expect("type");
    poser_tarif(
        pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: code.into(),
            cycle: None,
            niveau: None,
            montant,
        },
    )
    .await
    .expect("tarif");
}

#[sqlx::test(migrations = false)]
async fn les_frais_d_un_eleve(pool: PgPool) {
    let m = preparer(&pool).await;
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    let i = m.eleves[0];

    let v = frais_eleve(&pool, &m.ctx, None, JOUR)
        .await
        .expect("accueil");
    assert!(
        v.vide
            .as_deref()
            .is_some_and(|t| t.starts_with("Chercher un élève"))
    );
    let t = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(
        (t.len(), t[0].nom_affiche.as_str(), t[0].detail.as_str()),
        (1, "BAH Aïssatou", "CM2 A · 2026-0001")
    );

    let v = frais_eleve(&pool, &m.ctx, Some(i), JOUR)
        .await
        .expect("frais");
    assert_eq!(v.titre, "Frais de BAH Aïssatou");
    assert_eq!(
        v.detail.as_deref(),
        Some("CM2 A · 2026-0001 · inscrite le 01/10/2026")
    );
    assert_eq!(v.cartes[0].valeur, g("600 000"));
    assert_eq!(
        v.cartes[3].detail,
        format!("dont {} en retard", g("200 000"))
    );
    let s = &v.frais[0];
    assert_eq!(
        (s.libelle.as_str(), s.categorie, s.echeances.len()),
        ("Scolarité", "Scolarité", 3)
    );
    assert_eq!(
        (s.echeances[0].date.as_str(), s.echeances[0].etat.as_str()),
        ("31/10/2026", "En retard")
    );
    assert!(s.peut_annuler && s.peut_reduire && s.peut_echeancier);
    let paye = s.paye.as_ref().expect("part payée");
    assert_eq!((paye.part, paye.libelle.as_str()), (0, "Rien de versé"));

    // Un frais obligatoire posé après les inscriptions : manquant, puis rattrapé.
    type_frais(&pool, &m, "TENUE", "Tenue", true, 50_000).await;
    let v = frais_eleve(&pool, &m.ctx, Some(i), JOUR)
        .await
        .expect("frais");
    assert!(
        v.manquants
            .as_deref()
            .is_some_and(|t| t.starts_with("3 frais obligatoires manquent à 3 élèves")),
        "{:?}",
        v.manquants
    );
    let v = rattraper(&pool, &m.ctx, Some(i), JOUR)
        .await
        .expect("rattrapé");
    assert_eq!(v.fait.as_deref(), Some("3 frais créés."));
    assert!(v.manquants.is_none());
    assert!(v.frais.iter().any(|f| f.libelle == "Tenue"));
    assert!(
        v.frais
            .iter()
            .find(|f| f.libelle == "Tenue")
            .expect("tenue")
            .sans_echeancier
            .is_some()
    );

    // Un frais facultatif : proposé avec son tarif, ajouté, puis annulé avec son motif.
    type_frais(&pool, &m, "CANTINE", "Cantine", false, 150_000).await;
    let v = frais_eleve(&pool, &m.ctx, Some(i), JOUR)
        .await
        .expect("frais");
    assert_eq!(
        v.a_ajouter
            .iter()
            .map(|a| a.libelle.as_str())
            .collect::<Vec<_>>(),
        [format!("Cantine · {}", g("150 000"))]
    );
    let v = ajouter(&pool, &m.ctx, i, "CANTINE", None, JOUR)
        .await
        .expect("ajouté");
    assert!(v.a_ajouter.is_empty());
    let cantine = v
        .frais
        .iter()
        .find(|f| f.libelle == "Cantine")
        .expect("cantine")
        .clone();
    let e = annuler(&pool, &m.ctx, i, cantine.frais, cantine.version, " ", JOUR)
        .await
        .expect_err("motif");
    assert_eq!(e.code(), "MOTIF_OBLIGATOIRE");
    let v = annuler(
        &pool,
        &m.ctx,
        i,
        cantine.frais,
        cantine.version,
        "Mange à la maison",
        JOUR,
    )
    .await
    .expect("annulé");
    let c = v
        .frais
        .iter()
        .find(|f| f.libelle == "Cantine")
        .expect("cantine");
    assert_eq!(c.annule.as_deref(), Some("Annulé : Mange à la maison"));
    assert!(!c.peut_annuler && !c.peut_reduire);

    // Payé en partie : l'annulation n'est plus proposée.
    let scol = v
        .frais
        .iter()
        .find(|f| f.libelle == "Scolarité")
        .expect("scolarité")
        .clone();
    encaisser(
        &pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(JOUR),
            montant: 50_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais: scol.frais,
                montant: 50_000,
            }],
        },
    )
    .await
    .expect("encaissé");
    let v = frais_eleve(&pool, &m.ctx, Some(i), JOUR)
        .await
        .expect("frais");
    let scol = v
        .frais
        .iter()
        .find(|f| f.libelle == "Scolarité")
        .expect("scolarité")
        .clone();
    assert!(!scol.peut_annuler && scol.annulation_impossible.is_some());
    assert_eq!(
        scol.echeances[0].etat,
        format!("En retard · {} payés", g("50 000"))
    );

    // Réduction : 10 % du montant initial, puis l'échéancier ajusté, puis retirée.
    declarer_type_reduction(
        &pool,
        &m.ctx,
        &DemandeTypeReduction {
            code: "FRATRIE".into(),
            libelle: "Fratrie".into(),
            mode: ModeReduction::Pourcentage,
            valeur_defaut: Some(10),
        },
    )
    .await
    .expect("type de réduction");
    let d = DemandeReduction {
        frais: scol.frais,
        version: scol.version,
        type_reduction: "FRATRIE".into(),
        valeur: None,
        motif: "Deux enfants".into(),
    };
    let v = reduire(&pool, &m.ctx, i, &d, JOUR)
        .await
        .expect("réduction");
    assert_eq!(
        v.fait.as_deref(),
        Some(
            format!(
                "Réduction accordée : −{}, répartie sur les échéances non payées.",
                g("60 000")
            )
            .as_str()
        )
    );
    let scol = v
        .frais
        .iter()
        .find(|f| f.libelle == "Scolarité")
        .expect("scolarité")
        .clone();
    assert_eq!(
        scol.reductions[0].texte,
        format!("Fratrie 10 % : −{} · Deux enfants", g("60 000"))
    );
    assert_eq!(
        scol.cible,
        format!("Les échéances doivent faire {} en tout.", g("540 000"))
    );
    let e = |libelle: &str, date_limite, montant| Echeance {
        libelle: libelle.into(),
        date_limite,
        montant,
    };
    let faux = [
        e("Octobre", date!(2026 - 10 - 31), 200_000),
        e("Mars", date!(2027 - 03 - 31), 300_000),
    ];
    let err = echeancier(&pool, &m.ctx, i, scol.frais, scol.version, &faux, JOUR)
        .await
        .expect_err("incomplet");
    assert_eq!(err.code(), "ECHEANCIER_INCOMPLET");
    let bon = [
        e("Octobre", date!(2026 - 10 - 31), 200_000),
        e("Mars", date!(2027 - 03 - 31), 340_000),
    ];
    let v = echeancier(&pool, &m.ctx, i, scol.frais, scol.version, &bon, JOUR)
        .await
        .expect("échéancier");
    assert_eq!(v.fait.as_deref(), Some("Échéancier ajusté : 2 échéances."));
    let scol = v
        .frais
        .iter()
        .find(|f| f.libelle == "Scolarité")
        .expect("scolarité")
        .clone();
    assert_eq!(scol.echeances.len(), 2);
    let r = &scol.reductions[0];
    let v = retirer_reduction(&pool, &m.ctx, i, r.reduction, r.version, "Erreur", JOUR)
        .await
        .expect("retirée");
    let scol = v
        .frais
        .iter()
        .find(|f| f.libelle == "Scolarité")
        .expect("scolarité");
    assert_eq!(
        scol.reductions[0].annulee.as_deref(),
        Some("Retirée : Erreur")
    );
    assert_eq!(scol.echeances[1].valeur, 400_000);

    // Fratrie : la mère de BAH devient aussi tutrice de CAMARA — proposé, rien d'appliqué.
    let tuteur: uuid::Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(i.0)
            .fetch_one(&pool)
            .await
            .expect("tuteur");
    rattacher_tuteur(
        &pool,
        &m.ctx,
        &DemandeTutelle {
            inscription: m.eleves[1],
            tuteur: TuteurId(tuteur),
            lien: LienTutelle::Tante,
            contact_principal: false,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
    let v = frais_eleve(&pool, &m.ctx, Some(i), JOUR)
        .await
        .expect("frais");
    assert!(
        v.fratrie
            .as_deref()
            .is_some_and(|t| t.contains("2 enfants inscrits") && t.contains("CAMARA")),
        "{:?}",
        v.fratrie
    );

    let err = frais_eleve(&pool, &m.prof, Some(i), JOUR)
        .await
        .expect_err("prof");
    assert_eq!(err.famille(), Famille::Interdit);
}
