//! M9b : l'emploi du temps au jour le jour (D105, D-050). Annulation, remplacement,
//! déplacement, changement de salle pour une date ; conflits du jour ; absences d'enseignant ;
//! séances faites ; appel par le remplaçant ; portail et message aux familles.

mod commun;

use coeur::assiduite::appel::{DemandeAppel, Quand, faire_l_appel};
use coeur::assiduite::enseignants::{DemandeAbsenceEnseignant, signaler_absence_enseignant};
use coeur::assiduite::{DemandeJourSansCours, declarer_jour_sans_cours};
use coeur::emploi_du_temps::DemandeVersion;
use coeur::emploi_du_temps::enseignants::{DemandeIndisponibilite, declarer_indisponibilite};
use coeur::emploi_du_temps::jour::{
    Changement, DemandeModification, EtatSeance, a_decider, emploi_du_temps_du_jour,
    modifier_seance, retirer_modification, seances_faites,
};
use coeur::emploi_du_temps::lecture::Vue;
use coeur::etablissement::structure::{DemandeSalle, creer_salle};
use commun::edt::{le_creneau, publiee};
use commun::notes::{Monde, code, enseignant, preparer};
use commun::{compter, membre, refus};
use domaine::enums::{
    DemiJournee, DemiJourneeFermee, MotifJourSansCours, TypeAbsenceEnseignant, TypeSalle,
};
use domaine::id::{EnseignantId, SeanceId};
use sqlx::PgPool;
use time::Date;
use time::macros::{date, datetime, time};

const LUNDI: Date = date!(2026 - 11 - 02);

fn demande(seance: SeanceId, date: Date, changement: Changement) -> DemandeModification {
    DemandeModification {
        seance,
        date,
        changement,
        motif: "Réunion pédagogique".into(),
        absence: None,
    }
}

fn remplacement(e: EnseignantId) -> Changement {
    Changement::Remplacement {
        enseignant: e,
        activite: None,
    }
}

async fn deplacement(pool: &PgPool, vers: Date, jour: i16, debut: &str) -> Changement {
    Changement::Deplacement {
        nouvelle_date: vers,
        creneau_debut: le_creneau(pool, jour, debut).await,
        creneau_fin: None,
        salle: None,
    }
}

async fn etats(pool: &PgPool, m: &Monde, date: Date, vue: Vue) -> Vec<(String, EtatSeance)> {
    emploi_du_temps_du_jour(pool, &m.ctx, m.annee, date, vue)
        .await
        .expect("jour")
        .into_iter()
        .map(|s| {
            (
                format!("{} {} {}", s.classe, s.matiere, s.enseignant),
                s.etat,
            )
        })
        .collect()
}

#[sqlx::test(migrations = false)]
async fn changements_d_un_jour(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let toure: EnseignantId = EnseignantId(
        sqlx::query_scalar("SELECT enseignant_id FROM attribution WHERE id = $1")
            .bind(m.francais.0)
            .fetch_one(&pool)
            .await
            .expect("Touré"),
    );
    let prevu = |s: &str| (s.to_owned(), EtatSeance::Prevue);
    assert_eq!(
        etats(&pool, &m, LUNDI, Vue::Tout).await,
        [
            prevu("CM2 A Mathématiques Sylla Fanta"),
            prevu("CM2 A Français Touré Fanta"),
            prevu("CM2 B Mathématiques Sylla Fanta"),
        ]
    );
    // Pas de séance le mardi ; pas pour l'enseignant ; motif exigé.
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.ctx,
                &demande(p.maths_a, date!(2026 - 11 - 03), Changement::Annulation)
            )
            .await
        ),
        "SEANCE_PAS_CE_JOUR"
    );
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.prof,
                &demande(p.maths_a, LUNDI, Changement::Annulation)
            )
            .await
        ),
        "INTERDIT"
    );
    let mut sans_motif = demande(p.maths_a, LUNDI, Changement::Annulation);
    sans_motif.motif = " ".into();
    assert_eq!(
        code(modifier_seance(&pool, &m.ctx, &sans_motif).await),
        "CHAMP_OBLIGATOIRE"
    );
    // Annulée ; une seule modification par séance et par date.
    let annulation = modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_a, LUNDI, Changement::Annulation),
    )
    .await
    .expect("annuler");
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.ctx,
                &demande(p.maths_a, LUNDI, remplacement(toure))
            )
            .await
        ),
        "MODIFICATION_EXISTANTE"
    );
    // Le français remplacé par Sylla, libre à 9 h ; pas par Touré lui-même.
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.ctx,
                &demande(p.francais_a, LUNDI, remplacement(toure))
            )
            .await
        ),
        "REMPLACANT_TITULAIRE"
    );
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.francais_a, LUNDI, remplacement(m.fiche_prof)),
    )
    .await
    .expect("remplacer");
    // Les maths de CM2 B déplacées au mardi 8 h.
    let mardi = date!(2026 - 11 - 03);
    let vers_mardi = deplacement(&pool, mardi, 2, "08:00").await;
    modifier_seance(&pool, &m.ctx, &demande(p.maths_b, LUNDI, vers_mardi))
        .await
        .expect("déplacer");
    assert_eq!(
        etats(&pool, &m, LUNDI, Vue::Tout).await,
        [
            (
                "CM2 A Mathématiques Sylla Fanta".into(),
                EtatSeance::Annulee
            ),
            ("CM2 A Français Sylla Fanta".into(), EtatSeance::Remplacee),
            (
                "CM2 B Mathématiques Sylla Fanta".into(),
                EtatSeance::DeplaceeAilleurs {
                    date: mardi,
                    heure_debut: time!(8:00),
                    heure_fin: time!(9:00)
                }
            ),
        ]
    );
    let vu = emploi_du_temps_du_jour(&pool, &m.ctx, m.annee, LUNDI, Vue::Tout)
        .await
        .expect("jour");
    assert_eq!(vu[1].enseignant_remplace.as_deref(), Some("Touré Fanta"));
    assert_eq!(vu[0].motif.as_deref(), Some("Réunion pédagogique"));
    assert_eq!(
        etats(&pool, &m, mardi, Vue::Classe(m.cm2b)).await,
        [(
            "CM2 B Mathématiques Sylla Fanta".into(),
            EtatSeance::DeplaceeIci {
                depuis: LUNDI,
                heure_prevue: time!(10:15)
            }
        )]
    );

    // Conflits du jour, refusés en clair et rien d'écrit.
    let avant = compter(&pool, "SELECT count(*) FROM modification_seance").await;
    let lundi9 = date!(2026 - 11 - 09);
    let sur_le_francais = deplacement(&pool, lundi9, 1, "09:00").await;
    let e = modifier_seance(&pool, &m.ctx, &demande(p.maths_a, lundi9, sur_le_francais))
        .await
        .expect_err("conflit de classe");
    assert_eq!(e.code(), "CONFLIT_CE_JOUR");
    assert_eq!(
        e.message_utilisateur(),
        "lundi 09/11 09:00–10:00 : la classe CM2 A a déjà cours."
    );
    let lundi16 = date!(2026 - 11 - 16);
    let sur_les_maths_a = deplacement(&pool, lundi16, 1, "08:00").await;
    let e = modifier_seance(&pool, &m.ctx, &demande(p.maths_b, lundi16, sur_les_maths_a))
        .await
        .expect_err("conflit d'enseignant");
    assert_eq!(
        e.message_utilisateur(),
        "lundi 16/11 08:00–09:00 : Sylla Fanta a déjà cours en CM2 A."
    );
    // Le lundi 9, les maths de CM2 A sont faites par Touré : Sylla est libre à 8 h.
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_a, lundi9, remplacement(toure)),
    )
    .await
    .expect("remplacer");
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(
            p.maths_b,
            lundi9,
            deplacement(&pool, lundi9, 1, "08:00").await,
        ),
    )
    .await
    .expect("maths de CM2 B à 8 h");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM modification_seance").await,
        avant + 2
    );
    // Un remplaçant indisponible ; une salle déjà prise.
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    declarer_indisponibilite(
        &pool,
        &m.ctx,
        &DemandeIndisponibilite {
            annee: m.annee,
            enseignant: Some(kaba),
            jours: vec![1],
            heure_debut: time!(8:00),
            heure_fin: time!(10:00),
            date_debut: None,
            date_fin: None,
            commentaire: None,
        },
    )
    .await
    .expect("indisponible");
    let e = modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.francais_a, lundi16, remplacement(kaba)),
    )
    .await
    .expect_err("indisponible");
    assert_eq!(
        e.message_utilisateur(),
        "lundi 16/11 09:00–10:00 : Kaba Fanta est indisponible."
    );
    let salle = creer_salle(
        &pool,
        &m.ctx,
        &DemandeSalle {
            nom: "Salle 1".into(),
            capacite: None,
            type_salle: TypeSalle::Ordinaire,
            partageable: false,
        },
    )
    .await
    .expect("salle");
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_a, lundi16, Changement::ChangementSalle { salle }),
    )
    .await
    .expect("salle 1");
    let e = modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_b, lundi16, Changement::ChangementSalle { salle }),
    )
    .await;
    assert!(e.is_ok(), "10 h 15 : la salle est libre");

    // L'absence d'un enseignant : ses séances restent à décider.
    let lundi23 = date!(2026 - 11 - 23);
    let absence = signaler_absence_enseignant(
        &pool,
        &m.ctx,
        toure,
        &DemandeAbsenceEnseignant {
            date: lundi23,
            demi_journee: DemiJourneeFermee::Matin,
            genre: TypeAbsenceEnseignant::Absence,
            minutes_retard: None,
            motif: None,
            commentaire: None,
        },
    )
    .await
    .expect("absence");
    let attente = a_decider(&pool, &m.ctx, m.annee, lundi23)
        .await
        .expect("à décider");
    assert_eq!(attente.len(), 1);
    assert_eq!(attente[0].absence, absence);
    assert_eq!(attente[0].seance.seance, p.francais_a);
    // Touré absent ne remplace personne ; l'absence ne se rattache qu'à ses séances.
    let e = modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_a, lundi23, remplacement(toure)),
    )
    .await
    .expect_err("absent");
    assert_eq!(
        e.message_utilisateur(),
        "lundi 23/11 08:00–09:00 : Touré Fanta est absent(e)."
    );
    let mut autre = demande(p.maths_a, lundi23, Changement::Annulation);
    autre.absence = Some(absence);
    assert_eq!(
        code(modifier_seance(&pool, &m.ctx, &autre).await),
        "ABSENCE_AUTRE"
    );
    let mut decidee = demande(p.francais_a, lundi23, Changement::Annulation);
    decidee.absence = Some(absence);
    modifier_seance(&pool, &m.ctx, &decidee)
        .await
        .expect("annuler");
    assert!(
        a_decider(&pool, &m.ctx, m.annee, lundi23)
            .await
            .expect("vide")
            .is_empty()
    );

    // Un jour sans cours : rien à changer, rien au programme.
    let lundi30 = date!(2026 - 11 - 30);
    declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            date_debut: lundi30,
            date_fin: lundi30,
            demi_journee: None,
            cycle: None,
            motif: MotifJourSansCours::Ferie,
            libelle: "Fête".into(),
        },
    )
    .await
    .expect("jour sans cours");
    assert!(etats(&pool, &m, lundi30, Vue::Tout).await.is_empty());
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.ctx,
                &demande(p.maths_a, lundi30, Changement::Annulation)
            )
            .await
        ),
        "JOUR_SANS_COURS"
    );
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.ctx,
                &demande(
                    p.maths_b,
                    lundi23,
                    deplacement(&pool, lundi30, 1, "08:00").await
                )
            )
            .await
        ),
        "JOUR_SANS_COURS"
    );
    // Une séance d'un brouillon ne se modifie pas pour une date.
    let v2 = coeur::emploi_du_temps::creer_version(
        &pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Après les congés".into(),
            date_debut: date!(2027 - 01 - 04),
            copier_de: Some(p.version),
            motif: Some("Essai".into()),
        },
    )
    .await
    .expect("v2");
    let brouillon = SeanceId(
        sqlx::query_scalar("SELECT id FROM seance WHERE version_id = $1 LIMIT 1")
            .bind(v2.id.0)
            .fetch_one(&pool)
            .await
            .expect("séance"),
    );
    assert_eq!(
        code(
            modifier_seance(
                &pool,
                &m.ctx,
                &demande(brouillon, date!(2027 - 01 - 04), Changement::Annulation)
            )
            .await
        ),
        "VERSION_NON_PUBLIEE"
    );

    // Les séances faites la première semaine, après le retrait de l'annulation.
    retirer_modification(&pool, &m.ctx, annulation)
        .await
        .expect("retirer");
    let faites = seances_faites(&pool, &m.ctx, m.annee, LUNDI, date!(2026 - 11 - 08))
        .await
        .expect("faites");
    let lignes: Vec<_> = faites
        .iter()
        .map(|f| {
            (
                f.nom.as_str(),
                f.prevues,
                f.annulees,
                f.remplacees,
                f.remplacements,
                f.faites,
                f.minutes_faites,
            )
        })
        .collect();
    assert_eq!(
        lignes,
        [
            ("Sylla Fanta", 2, 0, 0, 1, 3, 180),
            ("Touré Fanta", 1, 0, 1, 0, 0, 0),
        ]
    );
    // L'enseignant ne voit que les siennes, et son jour : ses séances et ses remplacements.
    let siennes = seances_faites(&pool, &m.prof, m.annee, LUNDI, date!(2026 - 11 - 08))
        .await
        .expect("siennes");
    assert_eq!(siennes.len(), 1);
    let jour = emploi_du_temps_du_jour(&pool, &m.prof, m.annee, LUNDI, Vue::Moi)
        .await
        .expect("mon jour");
    assert_eq!(jour.len(), 3);
    assert_eq!(
        code(emploi_du_temps_du_jour(&pool, &m.prof, m.annee, LUNDI, Vue::Enseignant(toure)).await),
        "INTERDIT"
    );
    // Auteur et appareil.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM modification_seance
              WHERE modifie_par IS NULL OR appareil_id IS NULL OR decidee_par IS NULL"
        )
        .await,
        0
    );
    // La base garde la règle, vérifiée à la validation : Kaba, indisponible, ne remplace pas.
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO modification_seance (id, ecole_id, annee_scolaire_id, seance_id, date, type,
                    enseignant_remplacant_id, motif, decidee_par, modifie_par, appareil_id)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, '{}', '2026-12-07',
                    'remplacement', '{}', 'Essai', decidee_par, modifie_par, appareil_id
               FROM modification_seance LIMIT 1",
            p.francais_a.0, kaba.0
        ),
    )
    .await;
    assert_eq!(e.code(), "CONFLIT_CE_JOUR");
    let _ = p.attribution_maths_b;
}

#[sqlx::test(migrations = false)]
async fn deux_changements_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    for semaine in 0..3 {
        let jour = LUNDI + time::Duration::weeks(semaine);
        let annuler = demande(p.maths_a, jour, Changement::Annulation);
        let vers = deplacement(&pool, jour + time::Duration::days(1), 2, "08:00").await;
        let deplacer = demande(p.maths_a, jour, vers);
        let (a, b) = tokio::join!(
            modifier_seance(&pool, &m.ctx, &annuler),
            modifier_seance(&pool, &m.ctx, &deplacer)
        );
        assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
        let perdant = if a.is_ok() { b } else { a };
        assert_eq!(code(perdant), "MODIFICATION_EXISTANTE");
    }
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM modification_seance").await,
        3
    );
}

#[sqlx::test(migrations = false)]
async fn le_remplacant_fait_l_appel(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let compte = membre(&pool, &m.ctx, "622000777", "enseignant").await;
    let kaba = enseignant(&pool, &m.ctx, "Kaba", Some(compte.utilisateur_id)).await;
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.francais_a, LUNDI, remplacement(kaba)),
    )
    .await
    .expect("remplacer");
    let appel = DemandeAppel {
        classe: m.cm2a,
        demi_journee: DemiJournee::Matin,
        attribution: None,
        moment: None,
        manquants: vec![],
    };
    let ce_lundi = Quand::Appareil {
        fait_le: datetime!(2026-11-02 09:05 UTC),
        ecart_secondes: None,
    };
    faire_l_appel(&pool, &compte, ce_lundi, &appel)
        .await
        .expect("le remplaçant fait l'appel");
    // Pas dans une autre classe.
    let mut autre_classe = appel.clone();
    autre_classe.classe = m.cm2b;
    assert_eq!(
        code(faire_l_appel(&pool, &compte, ce_lundi, &autre_classe).await),
        "PAS_SA_CLASSE"
    );
    let lundi_suivant = Quand::Appareil {
        fait_le: datetime!(2026-11-09 09:05 UTC),
        ecart_secondes: None,
    };
    assert_eq!(
        code(faire_l_appel(&pool, &compte, lundi_suivant, &appel).await),
        "PAS_SA_CLASSE"
    );
    // L'enseignant de la classe le fait toujours.
    faire_l_appel(&pool, &m.prof, lundi_suivant, &appel)
        .await
        .expect("le titulaire");
}

#[sqlx::test(migrations = false)]
async fn portail_et_message_aux_familles(pool: PgPool) {
    use coeur::messages::automatiques::passe_des_messages;
    use coeur::messages::reglages::{FicheModele, creer_modele};
    use coeur::messages::regles::{ReglageNotification, regler_notification};
    use coeur::portail::lecture;
    use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
    use domaine::enums::{Canal, DestinatairesRegle, Evenement, Regroupement};
    use domaine::id::TuteurId;

    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let e = Evenement::SeanceModifiee;
    let (objet, texte) = e.texte_propose();
    let modele = creer_modele(
        &pool,
        &m.ctx,
        &FicheModele {
            nom: "Cours changé".into(),
            evenement: Some(e),
            canal: Canal::Portail,
            objet: Some(objet.to_owned()),
            contenu: texte.into(),
            actif: true,
        },
    )
    .await
    .expect("modèle");
    regler_notification(
        &pool,
        &m.ctx,
        &ReglageNotification {
            annee: m.annee,
            evenement: e,
            destinataires: DestinatairesRegle::ContactPrincipal,
            canaux_externes: Vec::new(),
            forme_externe: None,
            regroupement: Regroupement::Immediat,
            heure_envoi: None,
            validite_heures: None,
            actif: true,
            modeles: vec![modele],
        },
    )
    .await
    .expect("règle");
    let veille = datetime!(2026-11-01 12:00 UTC);
    let passe = || async { passe_des_messages(&pool, veille).await.expect("passe") };
    // Annulé : un message par élève de CM2 A ; remplacé : rien ; un cours passé : rien.
    let annulation = modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_a, LUNDI, Changement::Annulation),
    )
    .await
    .expect("annuler");
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.maths_a, date!(2026 - 10 - 26), Changement::Annulation),
    )
    .await
    .expect("passé");
    modifier_seance(
        &pool,
        &m.ctx,
        &demande(p.francais_a, LUNDI, remplacement(m.fiche_prof)),
    )
    .await
    .expect("remplacer");
    assert_eq!(passe().await.crees, 3);
    assert_eq!(passe().await.crees, 0);
    let texte: String = sqlx::query_scalar(
        "SELECT contenu FROM message WHERE statut <> 'annule' ORDER BY created_at LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("message");
    assert!(
        texte.starts_with("Le cours du 02/11/2026 à 08h00 de la classe de"),
        "{texte}"
    );
    assert!(texte.ends_with("change : Mathématiques annulé."), "{texte}");

    // Au portail de la mère de Bah : la semaine, ses changements, le dimanche de repos.
    let bah = m.eleves[0];
    let tuteur: uuid::Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(bah.0)
            .fetch_one(&pool)
            .await
            .expect("tutelle");
    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(TuteurId(tuteur)),
        "Bah",
        "Mariama",
        "622000301",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let semaine = lecture::emploi_du_temps(&pool, mere, bah, date!(2026 - 11 - 04))
        .await
        .expect("portail");
    assert_eq!((semaine.du, semaine.au), (LUNDI, date!(2026 - 11 - 08)));
    assert_eq!(
        semaine.jours[0]
            .seances
            .iter()
            .map(|s| (s.matiere.as_str(), s.etat.clone()))
            .collect::<Vec<_>>(),
        [
            ("Mathématiques", EtatSeance::Annulee),
            ("Français", EtatSeance::Remplacee),
        ]
    );
    assert!(semaine.jours[1].seances.is_empty());
    assert_eq!(
        semaine.jours[6].sans_cours.as_deref(),
        Some("Jour de repos")
    );
    assert_eq!(semaine.jours[0].sans_cours, None);

    // Le changement retiré, le message se retire.
    retirer_modification(&pool, &m.ctx, annulation)
        .await
        .expect("retirer");
    assert_eq!(passe().await.annules, 3);
}
