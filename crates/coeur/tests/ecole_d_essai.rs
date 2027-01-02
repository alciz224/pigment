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

/// B43 (D-102) : ce que des parents auraient envoyé depuis leur portail, **simulé** : une absence
/// à justifier sans motif, un numéro à changer, un message et, s'il y a une sanction, un recours.
#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn des_demandes_simulees() {
    use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
    use coeur::portail::demandes::{NouvelleDemande, Objet, envoyer_demande};
    use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
    use domaine::enums::{DemiJournee, TypeAbsence};
    use domaine::id::{
        AbsenceId, AppareilId, ClasseId, EcoleId, InscriptionId, TuteurId, UtilisateurId,
    };
    use time::{Duration, OffsetDateTime, Weekday};
    use uuid::Uuid;
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let (ecole, direction, appareil): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT ecole_id, modifie_par, appareil_id FROM annee_scolaire ORDER BY created_at LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("direction");
    let ctx = coeur::contexte::Contexte {
        utilisateur_id: UtilisateurId(direction),
        ecole_id: EcoleId(ecole),
        appareil_id: AppareilId(appareil),
        geste: None,
    };
    let familles: Vec<(Uuid, Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (u.nom) i.id, i.classe_id, u.id, u.nom, u.prenom
           FROM inscription i
           JOIN tutelle t ON t.inscription_id = i.id AND t.acces_portail AND t.deleted_at IS NULL
           JOIN tuteur u ON u.id = t.tuteur_id AND u.deleted_at IS NULL
          WHERE i.statut = 'inscrit' AND i.deleted_at IS NULL AND i.classe_id IS NOT NULL
            AND u.utilisateur_id IS NULL AND u.nom IN ('Bah', 'Camara', 'Diallo')
          ORDER BY u.nom",
    )
    .fetch_all(&pool)
    .await
    .expect("familles");
    assert_eq!(familles.len(), 3, "{familles:?}");
    let mut comptes = Vec::new();
    for (k, f) in familles.iter().enumerate() {
        let compte = creer_compte_portail_secours(
            &pool,
            &ctx,
            FicheCompte::Tuteur(TuteurId(f.2)),
            &f.3,
            &f.4,
            &format!("62200090{k}"),
        )
        .await
        .expect("compte du parent")
        .utilisateur_id;
        comptes.push((compte, InscriptionId(f.0)));
    }
    let envoyer = async |k: usize, objet: Objet, contenu: &str| {
        let (compte, inscription) = comptes[k];
        envoyer_demande(
            &pool,
            compte,
            &NouvelleDemande {
                inscription,
                objet,
                contenu: contenu.into(),
                cle: None,
            },
        )
        .await
        .map(|d| d.id.0)
    };
    // Une absence de la semaine passée, un jour où la classe avait cours.
    let aujourd_hui = OffsetDateTime::now_utc().date();
    let mut absence = None;
    for k in 5..40 {
        let jour = aujourd_hui - Duration::days(k);
        if matches!(jour.weekday(), Weekday::Saturday | Weekday::Sunday) {
            continue;
        }
        let r = faire_l_appel(
            &pool,
            &ctx,
            Quand::Rattrapage(jour),
            &DemandeAppel {
                classe: ClasseId(familles[0].1),
                demi_journee: DemiJournee::Matin,
                attribution: None,
                moment: None,
                manquants: vec![LigneAppel {
                    inscription: comptes[0].1,
                    genre: TypeAbsence::Absence,
                    minutes_retard: None,
                    heure_depart: None,
                    commentaire: None,
                }],
            },
        )
        .await;
        if r.is_ok_and(|b| b.refus.is_empty()) {
            let id: Uuid = sqlx::query_scalar(
                "SELECT id FROM absence WHERE inscription_id = $1 AND date = $2 AND deleted_at IS NULL",
            )
            .bind(familles[0].0)
            .bind(jour)
            .fetch_one(&pool)
            .await
            .expect("absence");
            absence = Some((id, jour));
            break;
        }
    }
    let (id, jour) = absence.expect("un jour de classe");
    let justification = Objet::JustificationAbsence {
        absence: AbsenceId(id),
        motif: None,
    };
    let d = envoyer(
        0,
        justification,
        "Bonjour, elle avait de la fièvre ce matin-là. Merci.",
    )
    .await
    .expect("justification");
    // Envoyée le soir même : le portail, lui, ne sait écrire que maintenant.
    let mut cx = pool.acquire().await.expect("connexion");
    for sql in [
        "SET session_replication_role = replica".to_owned(),
        format!(
            "UPDATE demande_portail SET envoyee_le = to_timestamp({}) WHERE id = '{d}'",
            jour.with_hms(18, 20, 0)
                .expect("heure")
                .assume_utc()
                .unix_timestamp()
        ),
        "SET session_replication_role = DEFAULT".to_owned(),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *cx)
            .await
            .expect("date d'envoi");
    }
    envoyer(
        1,
        Objet::ModificationContact {
            telephone: "628 11 22 33".into(),
        },
        "J'ai changé de numéro.",
    )
    .await
    .expect("numéro");
    envoyer(
        2,
        Objet::Message,
        "Peut-on rencontrer le maître la semaine prochaine ?",
    )
    .await
    .expect("message");
    let sanctions: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.id, s.inscription_id FROM sanction s
          WHERE s.statut = 'prononcee' AND s.deleted_at IS NULL ORDER BY s.created_at",
    )
    .fetch_all(&pool)
    .await
    .expect("sanctions");
    for (s, i) in sanctions {
        if let Some(k) = familles.iter().position(|f| f.0 == i)
            && envoyer(
                k,
                Objet::RecoursSanction { sanction: s },
                "Il n'était pas dans la cour ce jour-là.",
            )
            .await
            .is_ok()
        {
            println!("un recours simulé");
            break;
        }
    }
    println!("demandes simulées : absence du {jour}");
}

/// Pour l'essai du bureau (B50) : le cloud a trouvé, dans le dernier dossier reçu, une note qui
/// n'est pas celle de l'ancienne école. Le vrai contrôle s'essaie à trois bases
/// (crates/synchro/tests/transferts.rs).
#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn un_controle_simule() {
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let n = sqlx::query(
        r#"INSERT INTO controle_transfert (id, ecole_id, annee_scolaire_id, transfert_recu_id,
                                           conforme, ecarts)
           SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, false,
                  '[{"nature":"absente_a_l_origine","matiere":"Mathématiques","date":"2026-10-15","valeur":1900},
                    {"nature":"ajoutee_a_l_origine","matiere":"Mathématiques","date":"2026-10-15","valeur":900}]'
             FROM transfert_recu WHERE deleted_at IS NULL ORDER BY created_at DESC LIMIT 1"#,
    )
    .execute(&pool)
    .await
    .expect("contrôle")
    .rows_affected();
    assert_eq!(n, 1);
}

/// B51 (D-112) : des enfants inscrits deux fois, **arrangés** pour l'écran « Fiches en double » :
/// TOURÉ Fatoumata dans deux classes, une absence d'un côté et un paiement de l'autre ; SOUMAH
/// Ibrahima payé sur ses deux fiches ; « Ba » et « Bah » Oumou, que la recherche ne propose pas.
#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn des_fiches_en_double() {
    use coeur::finances::caisse::{DemandePaiement, encaisser};
    use coeur::finances::compte::compte;
    use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire};
    use coeur::scolarite::guichet::{TuteurSaisi, ajouter_contact};
    use coeur::scolarite::repartition::placer_plusieurs;
    use domaine::enums::{LienTutelle, Sexe};
    use domaine::finances::Ligne;
    use domaine::id::{AnneeScolaireId, AppareilId, ClasseId, EcoleId, UtilisateurId};
    use time::macros::date;
    use uuid::Uuid;
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let (annee, ecole, direction, appareil): (Uuid, Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT s.id, s.ecole_id, s.modifie_par, s.appareil_id FROM annee_scolaire s
           JOIN annee a ON a.id = s.annee_id WHERE a.code = '2026-2027'",
    )
    .fetch_one(&pool)
    .await
    .expect("année");
    let ctx = coeur::contexte::Contexte {
        utilisateur_id: UtilisateurId(direction),
        ecole_id: EcoleId(ecole),
        appareil_id: AppareilId(appareil),
        geste: None,
    };
    let classes: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c.id FROM classe c JOIN niveau n ON n.id = c.niveau_id
          WHERE n.code = 'CM2' AND c.annee_scolaire_id = $1 AND c.deleted_at IS NULL
          ORDER BY c.nom",
    )
    .bind(annee)
    .fetch_all(&pool)
    .await
    .expect("classes");
    let le = time::OffsetDateTime::now_utc().date();
    let (fille, garcon) = (Sexe::Feminin, Sexe::Masculin);
    // Nom, prénom, sexe, naissance, père, contact, classe, payé.
    let fiches = [
        (
            "Touré",
            "Fatoumata",
            fille,
            date!(2015 - 04 - 12),
            Some("Mamadou Touré"),
            ("Aminata", "622410011"),
            0,
            100_000,
        ),
        (
            "Touré",
            "Fatoumata",
            fille,
            date!(2015 - 04 - 12),
            Some("Mamadou Touré"),
            ("Mamadou", "622410012"),
            1,
            0,
        ),
        (
            "Soumah",
            "Ibrahima",
            garcon,
            date!(2014 - 11 - 30),
            None,
            ("Fodé", "622410021"),
            0,
            50_000,
        ),
        (
            "Soumah",
            "Ibrahima",
            garcon,
            date!(2014 - 11 - 30),
            None,
            ("Fodé", "622410021"),
            0,
            50_000,
        ),
        (
            "Ba",
            "Oumou",
            fille,
            date!(2015 - 08 - 05),
            None,
            ("Alpha", "622410031"),
            0,
            0,
        ),
        (
            "Bah",
            "Oumou",
            fille,
            date!(2015 - 08 - 05),
            Some("Alpha Bah"),
            ("Alpha", "622410031"),
            0,
            0,
        ),
    ];
    for (rang, (nom, prenom, sexe, nee, pere, contact, classe, paye)) in
        fiches.into_iter().enumerate()
    {
        let i = inscrire(
            &pool,
            &ctx,
            &DemandeInscription {
                annee: AnneeScolaireId(annee),
                eleve: EleveAInscrire::Nouveau(EtatCivil {
                    nom: nom.into(),
                    prenom: prenom.into(),
                    sexe,
                    date_naissance: Some(nee),
                    lieu_naissance: (rang % 2 == 0).then(|| "Conakry".into()),
                    nom_pere: pere.map(str::to_owned),
                    nom_mere: None,
                }),
                niveau: "CM2".into(),
                serie: None,
                date_entree: None,
                redoublant: false,
            },
        )
        .await
        .expect("inscrire")
        .inscription;
        ajouter_contact(
            &pool,
            &ctx,
            i,
            &TuteurSaisi {
                nom: nom.into(),
                prenom: contact.0.into(),
                telephone: Some(contact.1.into()),
                lien: if contact.0 == "Aminata" {
                    LienTutelle::Mere
                } else {
                    LienTutelle::Pere
                },
            },
        )
        .await
        .expect("contact");
        let c = classes.get(classe).copied().unwrap_or(classes[0]);
        let b = placer_plusieurs(&pool, &ctx, &[(i, ClasseId(c))])
            .await
            .expect("placer");
        assert!(b.refus.is_empty(), "{:?}", b.refus);
        if rang == 1 {
            sqlx::query(
                "INSERT INTO absence (id, ecole_id, annee_scolaire_id, inscription_id, classe_id,
                                      date, demi_journee, type, signalee_par, modifie_par,
                                      appareil_id)
                 SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, classe_id,
                        '2026-12-14', 'matin', 'absence', modifie_par, modifie_par, appareil_id
                   FROM inscription WHERE id = $1",
            )
            .bind(i.0)
            .execute(&pool)
            .await
            .expect("absence");
        }
        if paye > 0 {
            let f = compte(&pool, &ctx, i, le).await.expect("compte").frais;
            encaisser(
                &pool,
                &ctx,
                &DemandePaiement {
                    annee: AnneeScolaireId(annee),
                    date: Some(le),
                    montant: paye,
                    mode: "ESPECES".into(),
                    reference: None,
                    payeur: format!("{} {nom}", contact.0),
                    tuteur: None,
                    lignes: vec![Ligne {
                        frais: f
                            .iter()
                            .find(|f| f.montant_initial >= paye)
                            .expect("un frais assez grand")
                            .id,
                        montant: paye,
                    }],
                },
            )
            .await
            .expect("encaissé");
        }
    }
}

/// Les enfants arrangés ci-dessus finissent l'année comme les autres : sans décision, l'école ne
/// pourrait pas la clôturer (`DECISIONS_MANQUANTES`), et la suite de l'essai la clôture.
#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn les_decisions_qui_manquent() {
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let n = sqlx::query(
        "INSERT INTO decision_fin_annee (id, ecole_id, annee_scolaire_id, inscription_id, decision,
                                         base_notation, niveau_suivant_id, date_decision)
         SELECT gen_random_uuid(), i.ecole_id, i.annee_scolaire_id, i.id, 'redouble', 20,
                i.niveau_id, i.date_entree
           FROM inscription i
           JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
           JOIN annee a ON a.id = s.annee_id
          WHERE a.code = '2026-2027' AND i.statut = 'inscrit' AND i.deleted_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM decision_fin_annee d
                             WHERE d.inscription_id = i.id AND d.deleted_at IS NULL)",
    )
    .execute(&pool)
    .await
    .expect("décisions")
    .rows_affected();
    assert!(n >= 4, "Touré, Bah et les deux Soumah : {n}");
}

/// B52 (D-113) : des comptes de familles, **arrangés** pour l'écran « Comptes des parents ». TOURÉ
/// Aminata a créé le sien et le cloud l'a confirmé ; le père de BAH Oumou, Alpha, a montré un code périmé, refusé ;
/// TOURÉ Mamadou travaille à l'école ; SOUMAH Fodé n'a rien. Le cloud répond ici sur la même base.
#[tokio::test]
#[ignore = "pour scripts/essai-bureau.sh"]
async fn des_comptes_de_familles() {
    use coeur::portail::rattachement::{
        DemandeRattachement, FicheCompte, appliquer_confirmations, rattacher_compte,
    };
    use domaine::id::{AppareilId, EcoleId, TuteurId, UtilisateurId};
    use uuid::Uuid;
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let (ecole, direction, appareil): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT s.ecole_id, s.modifie_par, s.appareil_id FROM annee_scolaire s
           JOIN annee a ON a.id = s.annee_id WHERE a.code = '2026-2027'",
    )
    .fetch_one(&pool)
    .await
    .expect("année");
    let ctx = coeur::contexte::Contexte {
        utilisateur_id: UtilisateurId(direction),
        ecole_id: EcoleId(ecole),
        appareil_id: AppareilId(appareil),
        geste: None,
    };
    coeur::acces::creer_compte_secours(
        &pool,
        &ctx,
        &coeur::acces::DemandeCompte {
            nom: "Touré".into(),
            prenom: "Mamadou".into(),
            identifiant: "622410012".into(),
            role: "secretaire".into(),
            mot_de_passe: Some(commun::MOT_DE_PASSE.into()),
        },
    )
    .await
    .expect("il travaille à l'école");
    // D75 : l'accès va d'abord au contact principal ; à l'école de l'ouvrir aussi au père.
    sqlx::query(
        "UPDATE tutelle u SET acces_portail = false FROM tuteur t
          WHERE t.id = u.tuteur_id AND t.telephone = '+224622410012'",
    )
    .execute(&pool)
    .await
    .expect("accès");
    let elle = commun::id();
    sqlx::query(
        "INSERT INTO utilisateur (id, nom, prenom, identifiant, telephone, telephone_verifie, mot_de_passe_hash)
         VALUES ($1, 'Touré', 'Aminata', '+224622410011', '+224622410011', true, 'hash')",
    )
    .bind(elle)
    .execute(&pool)
    .await
    .expect("son compte");
    for (telephone, compte) in [("+224622410011", Some(elle)), ("+224622410031", None)] {
        let t: Uuid = sqlx::query_scalar(
            "SELECT t.id FROM tuteur t
               JOIN tutelle u ON u.tuteur_id = t.id AND u.deleted_at IS NULL
               JOIN inscription i ON i.id = u.inscription_id AND i.deleted_at IS NULL
              WHERE t.telephone = $1 AND t.deleted_at IS NULL LIMIT 1",
        )
        .bind(telephone)
        .fetch_one(&pool)
        .await
        .expect("la fiche du parent");
        let r = rattacher_compte(
            &pool,
            &ctx,
            &DemandeRattachement {
                fiche: FicheCompte::Tuteur(TuteurId(t)),
                code: "ABCD-2345".into(),
                identite_verifiee: true,
            },
        )
        .await
        .expect("demande");
        sqlx::query(
            "INSERT INTO confirmation_rattachement (id, ecole_id, rattachement_compte_id, utilisateur_id, resultat, motif)
             VALUES (gen_random_uuid(), $1, $2, $3, $4, $5)",
        )
        .bind(ecole)
        .bind(r.id.0)
        .bind(compte)
        .bind(if compte.is_some() { "confirme" } else { "rejete" })
        .bind(compte.is_none().then_some("Code de liaison inconnu, déjà utilisé ou expiré."))
        .execute(&pool)
        .await
        .expect("le cloud répond");
    }
    assert_eq!(appliquer_confirmations(&pool).await.expect("réponses"), 2);
}

/// D-119 : l'école de l'essai du téléphone. Aujourd'hui y est un jour de cours, quel qu'il soit :
/// Fanta Sylla y a deux cours (maths en CM2 A puis en CM2 B), et CM2 A compte vingt-quatre élèves.
#[tokio::test]
#[ignore = "pour scripts/essai-application.sh"]
async fn l_ecole_des_telephones() {
    let adresse = std::env::var("PIGMENT_BASE_ESSAI").expect("PIGMENT_BASE_ESSAI");
    let pool = base::ouvrir(&adresse, Serveur::Ecole).await.expect("base");
    let m = commun::notes::preparer(&pool).await;
    let jour = time::OffsetDateTime::now_utc()
        .weekday()
        .number_from_monday() as i16;
    sqlx::query("UPDATE annee_scolaire SET jours_de_repos = ARRAY[$1]::smallint[]")
        .bind(if jour == 7 { 6i16 } else { 7 })
        .execute(&pool)
        .await
        .expect("jour de repos");
    commun::edt::publiee_le(&pool, &m, jour).await;
    let eleves = [
        ("Bah", "Aïssatou", "F"),
        ("Camara", "Mamadou Lamarana", "M"),
        ("Diallo", "Kadiatou", "F"),
        ("Baldé", "Alpha Oumar", "M"),
        ("Bangoura", "M'Mah", "F"),
        ("Barry", "Fatoumata Binta", "F"),
        ("Condé", "Sékou", "M"),
        ("Cissé", "Mariam", "F"),
        ("Diaby", "Ousmane", "M"),
        ("Doumbouya", "Nènè Aïcha", "F"),
        ("Fofana", "Ibrahima Sory", "M"),
        ("Guilavogui", "Cécé", "M"),
        ("Haba", "Marie Claire", "F"),
        ("Kaba", "Djénabou", "F"),
        ("Keïta", "Mory", "M"),
        ("Kourouma", "Saran", "F"),
        ("Loua", "Jean Pierre", "M"),
        ("Magassouba", "Hawa", "F"),
        ("Oularé", "Fanta", "F"),
        ("Soumah", "Abdoulaye", "M"),
        ("Sow", "Thierno Souleymane", "M"),
        ("Sylla", "M'Balia", "F"),
        ("Touré", "Almamy", "M"),
        ("Traoré", "Nagnouma", "F"),
        // CM2 B
        ("Béavogui", "Koikoi", "M"),
        ("Dramé", "Hadja Kankou", "F"),
        ("Yansané", "Lansana", "M"),
    ];
    for (i, (nom, prenom, sexe)) in eleves.into_iter().enumerate() {
        let deja: Option<uuid::Uuid> = sqlx::query_scalar(
            "SELECT eleve_id FROM inscription i JOIN eleve e ON e.id = i.eleve_id WHERE e.nom = $1",
        )
        .bind(nom)
        .fetch_optional(&pool)
        .await
        .expect("élève");
        if deja.is_none() {
            let classe = if i < 24 { m.cm2a } else { m.cm2b };
            commun::notes::eleve(&pool, &m.ctx, m.annee, nom, classe).await;
        }
        sqlx::query("UPDATE eleve SET prenom = $2, sexe = $3 WHERE nom = $1")
            .bind(nom)
            .bind(prenom)
            .bind(sexe)
            .execute(&pool)
            .await
            .expect("prénom");
    }
    sqlx::query(
        "UPDATE utilisateur SET nom = 'Sylla', prenom = 'Fanta' WHERE prenom = '622000555'",
    )
    .execute(&pool)
    .await
    .expect("nom du compte");
    les_notes_de_fanta(&pool, &m).await;
}

/// D-121 : Fanta a les maths des deux CM2, et un devoir déjà rendu où il manque une note.
async fn les_notes_de_fanta(pool: &sqlx::PgPool, m: &commun::notes::Monde) {
    use domaine::enums::StatutNote;
    let programme: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(pool)
            .await
            .expect("programme des maths");
    coeur::annee::classes::attribuer(
        pool,
        &m.ctx,
        m.cm2b,
        domaine::id::ProgrammeId(programme),
        m.fiche_prof,
    )
    .await
    .expect("maths du CM2 B");
    let jour = time::macros::date!(2026 - 11 - 12);
    let devoir = commun::notes::evaluation(pool, &m.ctx, m.maths, "DEVOIR", jour).await;
    let classe: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT i.id FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE i.classe_id = $1 ORDER BY e.nom",
    )
    .bind(m.cm2a.0)
    .fetch_all(pool)
    .await
    .expect("élèves du CM2 A");
    let lignes: Vec<_> = classe
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, e)| {
            let e = domaine::id::InscriptionId(*e);
            match i {
                5 => commun::notes::statut(e, StatutNote::Absent),
                _ => commun::notes::notee(e, ["12", "9,5", "14", "16", "7", "11", "13,5"][i % 7]),
            }
        })
        .collect();
    commun::notes::noter(pool, &m.ctx, devoir, &lignes).await;
}
