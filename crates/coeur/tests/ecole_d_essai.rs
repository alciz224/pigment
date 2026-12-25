//! B2 (D-060) : la petite école de l'essai du bureau (`scripts/essai-bureau.sh`). Hors de
//! `cargo test` : elle s'écrit dans la base nommée par `PIGMENT_BASE_ESSAI` (adresse complète,
//! base vide déjà créée). Une école, l'année 2026-2027, CM2 A avec trois élèves, les maths à
//! l'enseignant `622000555` ; la direction `622000111` ; la scolarité
//! (600 000 GNF en trois fois) et les espèces à la caisse (B4). Mot de passe : `rentree2026`.

mod commun;

use coeur::base::{self, Serveur};

#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn la_petite_ecole_de_l_essai() {
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let m = commun::notes::preparer(&pool).await;
    // B4 (D-062) : la caisse, pour « Encaisser ».
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    commun::notes::ajouter_un_frais(&pool, &m, "TENUE", "Tenue", 50_000).await;
    // B11 (D-069) : une règle d'impayé, pour « Impayés » (bulletin retenu 30 jours après).
    coeur::finances::impayes::poser_politique(
        &pool,
        &m.ctx,
        &coeur::finances::impayes::DemandePolitique {
            annee: m.annee,
            consequence: domaine::enums::Consequence::BloquerDelivranceBulletin,
            type_frais: None,
            jours_apres_echeance: 30,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    println!("petite école prête : CM2 A, {} élèves", m.eleves.len());
}
