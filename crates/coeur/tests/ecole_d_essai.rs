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
    // B12 (D-070) : un type de réduction et un frais facultatif, pour « Frais d'un élève ».
    coeur::finances::eleves::declarer_type_reduction(
        &pool,
        &m.ctx,
        &coeur::finances::eleves::DemandeTypeReduction {
            code: "FRATRIE".into(),
            libelle: "Fratrie".into(),
            mode: domaine::enums::ModeReduction::Pourcentage,
            valeur_defaut: Some(10),
        },
    )
    .await
    .expect("type de réduction");
    coeur::finances::declarer_type_frais(
        &pool,
        &m.ctx,
        &coeur::finances::DemandeTypeFrais {
            code: "CANTINE".into(),
            libelle: "Cantine".into(),
            categorie: domaine::enums::CategorieFrais::Cantine,
            obligatoire: false,
        },
    )
    .await
    .expect("cantine");
    coeur::finances::poser_tarif(
        &pool,
        &m.ctx,
        &coeur::finances::DemandeTarif {
            annee: m.annee,
            type_frais: "CANTINE".into(),
            cycle: None,
            niveau: None,
            montant: 150_000,
        },
    )
    .await
    .expect("tarif de cantine");
    // B14 (D-072) : un modèle pour « Écrire aux parents ».
    coeur::messages::reglages::creer_modele(
        &pool,
        &m.ctx,
        &coeur::messages::reglages::FicheModele {
            nom: "Réunion des parents".into(),
            evenement: None,
            canal: domaine::enums::Canal::Portail,
            objet: Some("Réunion des parents".into()),
            contenu: "Bonjour. Les parents de la {classe} sont invités à une réunion samedi à 9 h, à l'école. La direction.".into(),
            actif: true,
        },
    )
    .await
    .expect("modèle de message");
    // B19 (D-077) : un emploi du temps publié (les lundis), et le français de CM2 A annulé
    // lundi prochain, pour « Voir l'emploi du temps ».
    let p = commun::edt::publiee(&pool, &m).await;
    let mut lundi = time::OffsetDateTime::now_utc().date() + time::Duration::days(1);
    while lundi.weekday() != time::Weekday::Monday {
        lundi += time::Duration::days(1);
    }
    coeur::emploi_du_temps::jour::modifier_seance(
        &pool,
        &m.ctx,
        &coeur::emploi_du_temps::jour::DemandeModification {
            seance: p.francais_a,
            date: lundi,
            changement: coeur::emploi_du_temps::jour::Changement::Annulation,
            motif: "Formation des enseignants".into(),
            absence: None,
        },
    )
    .await
    .expect("français annulé");
    // B20 (D-078) : Sylla absent ce lundi matin ; ses deux séances sont à décider.
    coeur::assiduite::enseignants::signaler_absence_enseignant(
        &pool,
        &m.ctx,
        m.fiche_prof,
        &coeur::assiduite::enseignants::DemandeAbsenceEnseignant {
            date: lundi,
            demi_journee: domaine::enums::DemiJourneeFermee::Matin,
            genre: domaine::enums::TypeAbsenceEnseignant::Absence,
            minutes_retard: None,
            motif: None,
            commentaire: None,
        },
    )
    .await
    .expect("Sylla absent");
    // Le compte de l'enseignant porte son nom, pour des captures lisibles.
    sqlx::query(
        "UPDATE utilisateur SET nom = 'Sylla', prenom = 'Fanta' WHERE prenom = '622000555'",
    )
    .execute(&pool)
    .await
    .expect("nom du compte");
    // Un dimanche, l'appel est fermé : celui de la veille est déjà fait (une absente, un
    // retard), pour que « Absences à suivre » ait de quoi traiter quel que soit le jour (E-112).
    let aujourd_hui = time::OffsetDateTime::now_utc().date();
    if aujourd_hui.weekday() == time::Weekday::Sunday {
        use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
        let ligne = |i: usize, genre, minutes_retard| LigneAppel {
            inscription: m.eleves[i],
            genre,
            minutes_retard,
            heure_depart: None,
            commentaire: None,
        };
        let bilan = faire_l_appel(
            &pool,
            &m.ctx,
            Quand::Rattrapage(aujourd_hui - time::Duration::days(1)),
            &DemandeAppel {
                classe: m.cm2a,
                demi_journee: domaine::enums::DemiJournee::Matin,
                attribution: None,
                moment: None,
                manquants: vec![
                    ligne(1, domaine::enums::TypeAbsence::Absence, None),
                    ligne(2, domaine::enums::TypeAbsence::Retard, Some(10)),
                ],
            },
        )
        .await
        .expect("appel de la veille");
        assert!(bilan.refus.is_empty(), "{:?}", bilan.refus);
    }
    // B42 (D-101) : de quoi envoyer des SMS aux familles, pour « Suivi des envois ».
    for (nom, telephone) in [
        ("Bah", "+224622000211"),
        ("Camara", "+224622000222"),
        ("Diallo", "+224622000233"),
    ] {
        sqlx::query("UPDATE tuteur SET telephone = $2 WHERE nom = $1 AND telephone IS NULL")
            .bind(nom)
            .bind(telephone)
            .execute(&pool)
            .await
            .expect("téléphone");
    }
    println!("petite école prête : CM2 A, {} élèves", m.eleves.len());
}

/// B42 (D-101) : le cloud et son fournisseur de SMS, **simulés**, pour « Suivi des envois ».
/// Une unité achetée : un SMS part, un numéro est refusé, un autre envoi attend du crédit.
#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn des_envois_simules() {
    use coeur::messages::envois::{EnvoiPret, Fournisseur, Remise, crediter, expedier};
    use domaine::enums::{CanalExterne, TypeMouvement};
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let ecole: uuid::Uuid = sqlx::query_scalar("SELECT id FROM ecole")
        .fetch_one(&pool)
        .await
        .expect("école");
    crediter(
        &pool,
        domaine::id::EcoleId(ecole),
        CanalExterne::Sms,
        TypeMouvement::Achat,
        1,
        Some(300),
        None,
    )
    .await
    .expect("achat");
    // Le premier numéro essayé n'existe pas ; le suivant reçoit ; le reste attend.
    let essais = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fournisseur: Fournisseur = std::sync::Arc::new(move |_: EnvoiPret| {
        let n = essais.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            if n == 0 {
                Remise::Refus("Ce numéro n'est plus attribué".into())
            } else {
                Remise::Remis {
                    reference: None,
                    unites: None,
                }
            }
        })
    });
    let demain_midi = (time::OffsetDateTime::now_utc().date() + time::Duration::days(1))
        .with_time(time::macros::time!(12:00))
        .assume_utc();
    let r = expedier(&pool, &fournisseur, demain_midi)
        .await
        .expect("envois");
    println!("envois simulés : {r:?}");
}
