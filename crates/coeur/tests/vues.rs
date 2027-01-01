//! Phase 9, P9c (D-058) : les lectures d'écran (feuille d'appel, fiche de l'élève) et la
//! recherche d'un élève ouverte à qui doit le trouver.

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::{ReglagesAssiduite, regler_assiduite};
use coeur::scolarite::lecture::rechercher_eleves;
use coeur::vues::{Etat, classes_a_appeler, feuille_d_appel, fiche_eleve, mes_cours};
use commun::membre;
use commun::notes::preparer;
use domaine::enums::{DemiJournee, ModeAppel, MomentAppel, TypeAbsence};
use domaine::id::EleveId;
use sqlx::PgPool;
use time::macros::{date, datetime};

/// L'enseignant ouvre la feuille de sa classe : tout le monde présent par défaut, le matin
/// choisi ; après son appel, l'absent est marqué et le moment suivant est proposé.
#[sqlx::test(migrations = false)]
async fn la_feuille_d_appel_est_pre_remplie(pool: PgPool) {
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 11 - 02);
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, lundi, None, None, None)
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
    // B2 : ce que l'écran renverra, déjà choisi.
    let envoi = f.envoi.as_ref().expect("envoi");
    assert_eq!(
        (
            envoi.classe,
            envoi.demi_journee,
            envoi.attribution,
            envoi.moment
        ),
        (m.cm2a, DemiJournee::Matin, None, None)
    );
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
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, lundi, None, None, None)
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
        None,
    )
    .await
    .expect("feuille");
    let camara = &f.lignes[1];
    assert_eq!(camara.etat, Etat::Absent);
    assert!(camara.absence.is_some() && camara.version.is_some() && !camara.justifiee);
    assert_eq!(f.resume, "3 élèves : 2 présents, 1 absent.");

    // Un dimanche : fermé, la raison en une phrase.
    let f = feuille_d_appel(
        &pool,
        &m.prof,
        m.cm2a,
        date!(2026 - 11 - 08),
        None,
        None,
        None,
    )
    .await
    .expect("feuille");
    assert!(!f.ouvert && f.envoi.is_none());
    assert!(f.resume.starts_with("Pas d'appel : "), "{}", f.resume);

    // Pas sa classe : refusé (CM2 B n'a aucun de ses cours).
    let refus = feuille_d_appel(&pool, &m.prof, m.cm2b, lundi, None, None, None)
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
    assert!(f.situation.is_none() && f.peut_modifier && !f.liens.is_empty());
    assert!(f.pastilles.is_empty(), "{:?}", f.pastilles);
    let c = f.contact.as_ref().expect("contact");
    assert_eq!(c.nom_affiche, "BAH Mariama");
    assert_eq!(
        (c.lien_texte, c.telephone_affiche.as_deref()),
        ("mère", None)
    );
    assert_eq!(f.naissance.as_deref(), Some("née le 02/03/2015"));
    assert!(f.parents.is_none());
    assert_eq!(f.parcours.len(), 1);
    assert_eq!(
        (
            f.parcours[0].annee.as_str(),
            f.parcours[0].classe.as_deref(),
            f.parcours[0].situation.as_str()
        ),
        ("2026-2027", Some("CM2 A"), "Inscrite")
    );

    let t = coeur::vues::trouver_eleves(&pool, &m.ctx, "bah")
        .await
        .expect("trouver");
    assert_eq!(t.len(), 1);
    assert_eq!(
        (t[0].nom_affiche.as_str(), t[0].detail.as_str(), t[0].eleve),
        ("BAH Aïssatou", "CM2 A · 2026-2027", eleve)
    );
    assert_eq!(
        coeur::vues::trouver_eleves(&pool, &m.prof, "bah")
            .await
            .map(|_| ())
            .expect_err("prof")
            .famille(),
        Famille::Interdit
    );

    // Un deuxième tuteur, avec un téléphone ; le lieu et les parents connus (B5, D-063).
    {
        use coeur::scolarite::tuteurs::{
            DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur,
        };
        let t = creer_tuteur(
            &pool,
            &m.ctx,
            &FicheTuteur {
                nom: "Bah".into(),
                prenom: "Ibrahima".into(),
                telephone: Some("622 00 00 00".into()),
                profession: None,
            },
        )
        .await
        .expect("tuteur");
        rattacher_tuteur(
            &pool,
            &m.ctx,
            &DemandeTutelle {
                inscription: m.eleves[0],
                tuteur: t,
                lien: domaine::enums::LienTutelle::Oncle,
                contact_principal: false,
                acces_portail: None,
            },
        )
        .await
        .expect("tutelle");
        sqlx::query(
            "UPDATE eleve SET lieu_naissance = 'Conakry', nom_pere = 'Alpha BAH' WHERE id = $1",
        )
        .bind(eleve.0)
        .execute(&pool)
        .await
        .expect("état civil");
    }
    let f = fiche_eleve(&pool, &m.ctx, eleve, lundi)
        .await
        .expect("fiche");
    assert_eq!(f.naissance.as_deref(), Some("née le 02/03/2015 à Conakry"));
    assert_eq!(f.parents.as_deref(), Some("Père : Alpha BAH"));
    let t: Vec<_> = f
        .tuteurs
        .iter()
        .map(|t| {
            (
                t.nom_affiche.as_str(),
                t.lien,
                t.telephone.as_deref(),
                t.principal,
            )
        })
        .collect();
    assert_eq!(
        t,
        vec![
            ("BAH Mariama", "mère", None, true),
            ("BAH Ibrahima", "oncle", Some("622 00 00 00"), false)
        ]
    );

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
    assert!(!f.peut_modifier && f.liens.is_empty());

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

/// B2 (D-060) : l'entrée de « Faire l'appel ». La direction voit toutes les classes, celles à
/// appeler en tête ; l'enseignant ses classes ; en mode par cours, une ligne par cours, et la
/// feuille demande le cours ; en mode journée, le moteur choisit le moment (début, puis fin).
#[sqlx::test(migrations = false)]
async fn les_classes_a_appeler_suivent_les_droits_et_le_mode(pool: PgPool) {
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 11 - 02);
    // CM2 B n'a aucun élève : elle n'apparaît pas.
    let toutes = classes_a_appeler(&pool, &m.ctx, lundi)
        .await
        .expect("direction");
    let noms: Vec<_> = toutes
        .lignes
        .iter()
        .map(|l| (l.classe_nom.as_str(), l.phrase))
        .collect();
    assert_eq!(noms, [("CM2 A", "Appel à faire")], "{toutes:?}");
    assert!(toutes.lignes[0].attribution.is_none());
    assert_eq!(toutes.resume, "1 classe à appeler sur 1.");

    let siennes = classes_a_appeler(&pool, &m.prof, lundi)
        .await
        .expect("prof");
    assert_eq!(siennes.lignes.len(), 1, "{siennes:?}");
    assert_eq!(siennes.lignes[0].classe, m.cm2a);

    // Le matin seul : encore à faire (l'après-midi manque) ; les deux : à jour.
    for (demi, encore) in [(DemiJournee::Matin, true), (DemiJournee::ApresMidi, false)] {
        faire_l_appel(
            &pool,
            &m.ctx,
            Quand::Rattrapage(lundi),
            &DemandeAppel {
                classe: m.cm2a,
                demi_journee: demi,
                attribution: None,
                moment: None,
                manquants: vec![],
            },
        )
        .await
        .expect("appel");
        let l = classes_a_appeler(&pool, &m.ctx, lundi)
            .await
            .expect("direction");
        assert_eq!(l.lignes[0].a_faire, encore, "{l:?}");
    }
    let toutes = classes_a_appeler(&pool, &m.ctx, lundi)
        .await
        .expect("direction");
    assert_eq!(toutes.lignes[0].phrase, "À jour");
    assert_eq!(toutes.resume, "Aucun appel à faire aujourd'hui.");

    // Un dimanche : rien à faire.
    let dimanche = classes_a_appeler(&pool, &m.ctx, date!(2026 - 11 - 08))
        .await
        .expect("dimanche");
    assert!(dimanche.lignes.iter().all(|l| !l.a_faire));
    assert_eq!(dimanche.resume, "Aucun appel à faire aujourd'hui.");

    // Sans aucun droit d'appel : refusé.
    let mut sans = m.prof;
    sans.utilisateur_id = domaine::id::UtilisateurId(uuid::Uuid::now_v7());
    assert!(classes_a_appeler(&pool, &sans, lundi).await.is_err());
}

#[sqlx::test(migrations = false)]
async fn le_mode_decide_du_cours_et_du_moment(pool: PgPool) {
    let m = preparer(&pool).await;
    let mardi = date!(2026 - 11 - 03);
    let regler = |mode| {
        let pool = pool.clone();
        let ctx = m.ctx;
        let annee = m.annee;
        async move {
            let v: i64 = sqlx::query_scalar("SELECT version FROM annee_scolaire WHERE id = $1")
                .bind(annee.0)
                .fetch_one(&pool)
                .await
                .expect("version");
            regler_assiduite(
                &pool,
                &ctx,
                annee,
                v,
                &ReglagesAssiduite {
                    mode_appel: mode,
                    delai_justification_jours: 5,
                    seuil_alerte_absences: None,
                    afficher_absences_bulletin: false,
                    transmettre_absences_transfert: true,
                },
            )
            .await
            .expect("réglage");
        }
    };

    // Par cours : une ligne par cours ; la feuille sans cours ne s'envoie pas.
    regler(ModeAppel::Cours).await;
    let cours = classes_a_appeler(&pool, &m.prof, mardi)
        .await
        .expect("prof");
    assert_eq!(cours.lignes.len(), 1, "{cours:?}");
    assert_eq!(cours.lignes[0].attribution, Some(m.maths));
    assert!(cours.lignes[0].matiere.is_some());
    let toutes = classes_a_appeler(&pool, &m.ctx, mardi)
        .await
        .expect("direction");
    assert!(toutes.lignes.iter().all(|l| l.attribution.is_some()));
    assert!(!toutes.lignes.is_empty(), "{toutes:?}");
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, mardi, None, None, None)
        .await
        .expect("feuille");
    assert!(!f.ouvert && f.envoi.is_none());
    assert!(f.resume.contains("choisissez le cours"), "{}", f.resume);
    let f = feuille_d_appel(&pool, &m.prof, m.cm2a, mardi, None, None, Some(m.maths))
        .await
        .expect("feuille");
    assert_eq!(f.envoi.as_ref().and_then(|e| e.attribution), Some(m.maths));

    // Journée : le premier appel, puis celui de fin de journée.
    regler(ModeAppel::Journee).await;
    let f = feuille_d_appel(&pool, &m.ctx, m.cm2a, mardi, None, None, None)
        .await
        .expect("feuille");
    let envoi = f.envoi.clone().expect("envoi");
    assert_eq!(
        (envoi.demi_journee, envoi.moment),
        (DemiJournee::Journee, Some(MomentAppel::Debut))
    );
    faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Rattrapage(mardi),
        &DemandeAppel {
            classe: envoi.classe,
            demi_journee: envoi.demi_journee,
            attribution: envoi.attribution,
            moment: envoi.moment,
            manquants: vec![],
        },
    )
    .await
    .expect("appel du début");
    let f = feuille_d_appel(
        &pool,
        &m.ctx,
        m.cm2a,
        mardi,
        Some(DemiJournee::Journee),
        None,
        None,
    )
    .await
    .expect("feuille");
    assert_eq!(f.envoi.and_then(|e| e.moment), Some(MomentAppel::Fin));
}

/// B3 (D-061) : « Saisir des notes ». L'enseignant voit ses cours, la direction tous ; le cours
/// ouvert donne ses évaluations (la plus récente en haut) et de quoi en créer une ; la feuille
/// donne les noms, le compte et ce qui est permis ligne par ligne.
#[sqlx::test(migrations = false)]
async fn la_saisie_des_notes_se_lit_toute_prete(pool: PgPool) {
    use coeur::evaluation::notes::saisir_notes;
    use coeur::vues::{cours_a_noter, notes_du_cours};
    use domaine::enums::StatutNote;
    let m = preparer(&pool).await;
    let lundi = date!(2026 - 11 - 02);

    let siens = cours_a_noter(&pool, &m.prof, lundi).await.expect("prof");
    assert_eq!(siens.lignes.len(), 1, "{siens:?}");
    assert_eq!(siens.lignes[0].attribution, m.maths);
    assert_eq!(siens.lignes[0].phrase, "À jour");
    assert_eq!(siens.resume, "Toutes les notes sont saisies.");
    let tous = cours_a_noter(&pool, &m.ctx, lundi)
        .await
        .expect("direction");
    assert_eq!(tous.lignes.len(), 2, "{tous:?}");

    let vide = notes_du_cours(&pool, &m.prof, m.maths, lundi)
        .await
        .expect("cours");
    assert_eq!(vide.titre, "CM2 A · Mathématiques");
    assert!(vide.evaluations.is_empty());
    assert_eq!(
        vide.types.first().map(|t| t.code.as_str()),
        Some("DEVOIR"),
        "{:?}",
        vide.types
    );
    assert_eq!(vide.note_sur_proposee, "20");
    assert_eq!(vide.date_proposee, lundi);
    assert!(vide.creation_impossible.is_none());
    // En vacances (entre T1 et T2), la date proposée est le dernier jour de T1.
    let noel = notes_du_cours(&pool, &m.prof, m.maths, date!(2026 - 12 - 24))
        .await
        .expect("noël");
    assert_eq!(noel.date_proposee, date!(2026 - 12 - 20));
    assert_eq!(noel.periode_proposee.as_deref(), Some("1er trimestre"));
    assert_eq!(noel.periodes.len(), 2, "{:?}", noel.periodes);
    assert_eq!(noel.periodes[0].dates, "du 01/10/2026 au 20/12/2026");
    assert!(noel.periodes.iter().all(|p| p.ouverte && !p.en_cours));
    assert_eq!(noel.periodes[1].date_proposee, date!(2027 - 01 - 05));
    let avant = notes_du_cours(&pool, &m.prof, m.maths, date!(2026 - 09 - 15))
        .await
        .expect("avant");
    assert_eq!(avant.date_proposee, date!(2026 - 10 - 01));

    let e = commun::notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", lundi).await;
    let siens = cours_a_noter(&pool, &m.prof, lundi).await.expect("prof");
    assert_eq!(siens.lignes[0].phrase, "1 évaluation attend ses notes");
    assert_eq!(siens.resume, "1 cours sur 1 attend des notes.");
    let cours = notes_du_cours(&pool, &m.prof, m.maths, lundi)
        .await
        .expect("cours");
    let l = &cours.evaluations[0];
    assert_eq!(l.titre, "Devoir du 02/11/2026 · Contrôle");
    assert!(l.detail.starts_with("sur 20 · "), "{}", l.detail);
    assert_eq!(l.compte, "0 note sur 3");
    assert!(!l.complete && l.ouverte);
    assert_eq!(
        (l.type_evaluation.as_str(), l.periode.as_str()),
        ("Devoir", "1er trimestre")
    );
    assert_eq!(
        (l.date.as_str(), l.libelle.as_deref()),
        ("02/11/2026", Some("Contrôle"))
    );

    let f = coeur::vues::feuille_de_notes(&pool, &m.prof, e)
        .await
        .expect("feuille");
    assert_eq!(f.titre, "CM2 A · Mathématiques");
    assert_eq!(f.sous_titre, "Devoir du 02/11/2026 · Contrôle · sur 20");
    assert_eq!(f.note_sur, "20");
    assert_eq!(
        (f.type_evaluation.as_str(), f.periode.as_str()),
        ("Devoir", "1er trimestre")
    );
    assert_eq!(f.date, "02/11/2026");
    assert!(f.compte_dans_moyenne);
    assert_eq!(f.compte, "0 note sur 3");
    assert!(f.ouverte && f.fermee.is_none());
    assert_eq!(f.lignes[0].nom_affiche, "BAH Aïssatou");
    assert!(
        f.lignes
            .iter()
            .all(|l| l.statut == StatutNote::NonSaisie && !l.peut_dispenser)
    );

    let b = saisir_notes(
        &pool,
        &m.prof,
        e,
        &[commun::notes::notee(m.eleves[0], "14,5")],
    )
    .await
    .expect("saisie");
    assert!(b.refus.is_empty(), "{b:?}");
    let f = coeur::vues::feuille_de_notes(&pool, &m.prof, e)
        .await
        .expect("feuille");
    assert_eq!(f.lignes[0].valeur.as_deref(), Some("14,5"));
    assert!(f.lignes[0].version.is_some());
    assert_eq!(f.compte, "1 note sur 3");

    // Le français n'est pas à lui : refusé, comme la saisie.
    let refus = notes_du_cours(&pool, &m.prof, m.francais, lundi)
        .await
        .expect_err("refus");
    assert_eq!(refus.famille(), Famille::Interdit, "{refus:?}");
}

/// B4 (D-062) : « Encaisser ». La recherche, le compte tout prêt, la répartition d'un montant,
/// le refus d'une avance, l'envoi tel quel à `encaisser`, puis le reçu et son duplicata.
#[sqlx::test(migrations = false)]
async fn la_caisse_se_lit_toute_prete(pool: PgPool) {
    use coeur::finances::caisse::{DemandePaiement, encaisser};
    use coeur::vues::caisse::{chercher, encaissement, recu};
    let g = |s: &str| s.replace(" 000", "\u{a0}000").replace(" GNF", "\u{a0}GNF");
    let m = preparer(&pool).await;
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    let le = date!(2026 - 12 - 01);

    let trouves = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(trouves.len(), 1, "{trouves:?}");
    assert_eq!(trouves[0].nom_affiche, "BAH Aïssatou");
    assert!(
        trouves[0].detail.starts_with("CM2 A · "),
        "{}",
        trouves[0].detail
    );
    let bah = trouves[0].inscription;
    assert_eq!(bah, m.eleves[0]);

    let e = encaissement(&pool, &m.ctx, &[bah], None, None, le)
        .await
        .expect("compte");
    assert_eq!(e.titre, "BAH Aïssatou · CM2 A");
    let f = &e.eleves[0].frais[0];
    assert_eq!((f.libelle.as_str(), f.etat), ("Scolarité", "En retard"));
    assert_eq!(
        (f.du.clone(), f.verse.clone()),
        (g("600 000 GNF"), g("0 GNF"))
    );
    assert!(f.en_retard && !f.regle);
    assert_eq!(e.reste_total, g("Reste à payer : 600 000 GNF"));
    assert_eq!(
        e.eleves[0].retard.as_deref(),
        Some(g("dont 200 000 GNF en retard").as_str())
    );
    assert_eq!(e.modes[0].code, "ESPECES");
    assert_eq!(e.payeur_propose, "Mariama BAH");
    assert!(e.tuteur.is_some() && e.repartition.is_empty() && e.envoi.is_none());

    // Une avance est refusée avant l'envoi (D161).
    let trop = encaissement(&pool, &m.ctx, &[bah], Some(700_000), None, le)
        .await
        .expect("trop");
    assert_eq!(
        trop.depassement.as_deref(),
        Some(g("Il ne reste que 600 000 GNF à payer.").as_str())
    );
    assert!(trop.envoi.is_none());

    let e = encaissement(&pool, &m.ctx, &[bah], Some(250_000), None, le)
        .await
        .expect("répartition");
    assert_eq!(e.repartition.len(), 1, "{:?}", e.repartition);
    assert_eq!(e.repartition[0].montant, g("250 000 GNF"));
    assert_eq!(e.repartition[0].eleve, "BAH Aïssatou");
    assert_eq!(e.repartition[0].libelle, "Scolarité");
    assert_eq!(
        e.bouton.as_deref(),
        Some(g("Encaisser 250 000 GNF").as_str())
    );
    let envoi = e.envoi.expect("envoi");
    assert_eq!(envoi.montant, 250_000);
    let fait = encaisser(
        &pool,
        &m.ctx,
        &DemandePaiement {
            annee: envoi.annee,
            date: None,
            montant: envoi.montant,
            mode: e.modes[0].code.clone(),
            reference: None,
            payeur: e.payeur_propose.clone(),
            tuteur: e.tuteur,
            lignes: envoi.lignes,
        },
    )
    .await
    .expect("encaisser");
    let r = recu(&pool, &m.ctx, fait.id, true).await.expect("reçu");
    assert!(r.numero.starts_with("Reçu n° "), "{}", r.numero);
    assert_eq!(
        (r.montant.clone(), r.mode.as_str()),
        (g("250 000 GNF"), "Espèces")
    );
    assert_eq!(r.lignes[0].eleve, "BAH Aïssatou · CM2 A");
    assert!(!r.duplicata && r.annule.is_none());
    assert!(
        recu(&pool, &m.ctx, fait.id, true)
            .await
            .expect("deuxième")
            .duplicata
    );
    let apres = encaissement(&pool, &m.ctx, &[bah], None, None, le)
        .await
        .expect("après");
    assert_eq!(apres.reste_total, g("Reste à payer : 350 000 GNF"));

    // Un frère, une sœur sur le même reçu (D66).
    let deux = encaissement(&pool, &m.ctx, &[bah, m.eleves[1]], None, None, le)
        .await
        .expect("deux");
    assert_eq!(deux.titre, "2 élèves sur le même reçu");
    assert_eq!(deux.reste_total, g("Reste à payer : 950 000 GNF"));

    // Plusieurs types de frais : la caisse coche ceux qu'elle règle (D-062, point 6).
    commun::notes::ajouter_un_frais(&pool, &m, "TENUE", "Tenue", 50_000).await;
    let deux_frais = encaissement(&pool, &m.ctx, &[bah], None, None, le)
        .await
        .expect("frais");
    let tenue = deux_frais.eleves[0]
        .frais
        .iter()
        .find(|f| f.libelle == "Tenue")
        .expect("tenue")
        .clone();
    assert!(tenue.choisi && tenue.etat == "À payer", "{tenue:?}");
    assert_eq!(deux_frais.reste_choisi, g("Tout régler : 400 000 GNF"));
    let seule = [tenue.frais];
    let e = encaissement(&pool, &m.ctx, &[bah], Some(50_000), Some(&seule), le)
        .await
        .expect("tenue");
    assert_eq!(e.repartition.len(), 1, "{:?}", e.repartition);
    assert_eq!(
        (
            e.repartition[0].libelle.as_str(),
            e.repartition[0].montant.clone()
        ),
        ("Tenue", g("50 000 GNF"))
    );
    assert_eq!(e.reste_choisi, g("Tout régler : 50 000 GNF"));
    let scolarite = e.eleves[0]
        .frais
        .iter()
        .find(|f| f.libelle == "Scolarité")
        .expect("scol");
    assert!(!scolarite.choisi);
    assert_eq!(e.envoi.expect("envoi").lignes[0].frais, tenue.frais);
    let trop = encaissement(&pool, &m.ctx, &[bah], Some(60_000), Some(&seule), le)
        .await
        .expect("trop");
    assert_eq!(
        trop.depassement.as_deref(),
        Some(g("Il ne reste que 50 000 GNF à payer sur les frais cochés.").as_str())
    );
    let aucun = encaissement(&pool, &m.ctx, &[bah], Some(10_000), Some(&[]), le)
        .await
        .expect("aucun");
    assert_eq!(
        aucun.depassement.as_deref(),
        Some("Cocher au moins un frais à régler.")
    );
    assert!(aucun.envoi.is_none());

    // Sans `paiement.encaisser` : refusé.
    let refus = encaissement(&pool, &m.prof, &[bah], None, None, le)
        .await
        .expect_err("refus");
    assert_eq!(refus.famille(), Famille::Interdit, "{refus:?}");
}

#[sqlx::test(migrations = false)]
async fn la_liste_des_eleves_se_filtre(pool: PgPool) {
    use coeur::vues::liste::{Filtres, Groupe, liste_eleves};
    let m = preparer(&pool).await;
    let le = date!(2026 - 11 - 15);
    let tout = |l: &coeur::vues::liste::ListeEleves| {
        l.cartes
            .iter()
            .map(|c| (c.titre, c.nombre.clone(), c.actif))
            .collect::<Vec<_>>()
    };
    let l = liste_eleves(&pool, &m.ctx, &Filtres::default(), le)
        .await
        .expect("liste");
    assert_eq!(l.titre, "Élèves · 2026-2027");
    assert_eq!(l.resume, "3 élèves inscrits");
    assert_eq!(
        tout(&l),
        vec![
            ("Inscrits", "3".into(), true),
            ("Filles", "3".into(), false),
            ("Garçons", "0".into(), false),
            ("Sans classe", "0".into(), false),
            ("En retard", "0".into(), false),
            ("Partis", "0".into(), false),
        ]
    );
    assert_eq!(l.cartes[1].detail.as_deref(), Some("100 % des inscrits"));
    assert_eq!(l.cartes[3].detail.as_deref(), Some("tous placés"));
    let noms: Vec<_> = l.lignes.iter().map(|x| x.nom_affiche.as_str()).collect();
    assert_eq!(noms, ["BAH Aïssatou", "CAMARA Aïssatou", "DIALLO Aïssatou"]);
    let bah = &l.lignes[0];
    assert_eq!(
        (bah.sexe, bah.age.as_deref(), bah.classe.as_deref()),
        ("F", Some("11 ans"), Some("CM2 A"))
    );
    assert_eq!(bah.contact.as_deref(), Some("BAH Mariama"));
    assert!(bah.etat.is_none());
    assert_eq!(l.compte, "1 à 3 sur 3 élèves");
    assert!(!l.filtre && l.vide.is_none());
    assert!(
        l.classes.iter().any(|c| c.libelle == "CM2 A · 3"),
        "{:?}",
        l.classes
    );

    // La caisse ouverte : l'échéance d'octobre passée, les trois sont en retard.
    commun::notes::ouvrir_la_caisse(&pool, &m).await;
    let r = liste_eleves(
        &pool,
        &m.ctx,
        &Filtres {
            groupe: Some(Groupe::EnRetard),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("retard");
    assert_eq!(r.cartes[4].nombre, "3");
    assert_eq!(r.cartes[4].detail.as_deref(), Some("100 % des inscrits"));
    assert!(r.cartes[4].actif && r.filtre);
    assert_eq!(r.lignes.len(), 3);
    assert_eq!(
        r.lignes[0].etat.as_ref().map(|e| e.texte.as_str()),
        Some("Paiement en retard")
    );
    // Le 15 octobre, rien n'est encore en retard.
    let avant = liste_eleves(&pool, &m.ctx, &Filtres::default(), date!(2026 - 10 - 15))
        .await
        .expect("avant");
    assert_eq!(avant.cartes[4].nombre, "0");

    // Une élève partie : hors des inscrits, dans « Partis ».
    sqlx::query(
        "UPDATE inscription SET statut = 'abandon', date_sortie = '2026-11-10' WHERE id = $1",
    )
    .bind(m.eleves[2].0)
    .execute(&pool)
    .await
    .expect("départ");
    let l = liste_eleves(&pool, &m.ctx, &Filtres::default(), le)
        .await
        .expect("liste");
    assert_eq!(l.resume, "2 élèves inscrits");
    assert_eq!(l.cartes[5].nombre, "1");
    let p = liste_eleves(
        &pool,
        &m.ctx,
        &Filtres {
            groupe: Some(Groupe::Partis),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("partis");
    assert_eq!(p.lignes.len(), 1);
    assert_eq!(
        p.lignes[0].etat.as_ref().map(|e| e.texte.as_str()),
        Some("A quitté l'école le 10/11/2026")
    );

    // La recherche (sans accents ni majuscules), la classe, la page hors limites.
    let c = liste_eleves(
        &pool,
        &m.ctx,
        &Filtres {
            texte: Some("Camára".into()),
            page: Some(9),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("cherche");
    assert_eq!(c.lignes.len(), 1);
    assert_eq!((c.page, c.pages), (1, 1));
    assert_eq!(c.cartes[0].nombre, "1");
    let k = liste_eleves(
        &pool,
        &m.ctx,
        &Filtres {
            classe: Some(m.cm2a),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("classe");
    assert_eq!(k.lignes.len(), 2);
    // Une autre classe de l'année, vide : la liste l'est aussi, les cartes à zéro.
    let autre = l
        .classes
        .iter()
        .find(|c| !c.libelle.starts_with("CM2 A"))
        .expect("autre classe")
        .classe;
    let v = liste_eleves(
        &pool,
        &m.ctx,
        &Filtres {
            classe: Some(autre),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("autre");
    assert!(v.lignes.is_empty() && v.vide.is_some());
    assert_eq!(v.cartes[0].nombre, "0");
    let rien = liste_eleves(
        &pool,
        &m.ctx,
        &Filtres {
            texte: Some("zzz".into()),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("rien");
    assert_eq!(
        rien.vide.as_deref(),
        Some("Aucun élève ne correspond à ces filtres.")
    );
    assert_eq!(rien.compte, "");

    // Le professeur ne liste pas les élèves de l'école.
    assert_eq!(
        liste_eleves(&pool, &m.prof, &Filtres::default(), le)
            .await
            .map(|_| ())
            .expect_err("prof")
            .famille(),
        Famille::Interdit
    );
}
