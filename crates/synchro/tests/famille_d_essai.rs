//! D-114 : les familles de l'essai du portail web (`scripts/essai-portail.sh`). Hors de
//! `cargo test` : une petite école, **arrangée**, s'écrit dans `PIGMENT_BASE_ESSAI` (base vide
//! déjà créée), se relie au cloud `PIGMENT_CLOUD` avec la clé `PIGMENT_CLOUD_CLE`, et envoie tout.
//!
//! Mariama BAH suit Aïssatou (CM2 A : un premier trimestre complet et son bulletin, une absence à
//! expliquer, des frais en retard, une année d'avant) et Ibrahima (CM2 B : à jour, un
//! avertissement). L'école lui a ouvert son compte ; le papier est écrit à l'écran. Elle a aussi reçu
//! deux messages, et un troisième que l'école a retiré (D-116).
//! La mère de DIALLO n'a rien : elle crée son compte elle-même et montre son code.

#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::classes::{DemandeClasse, creer_classe};
use coeur::annee::{DemandeAnnee, demarrer_annee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::justification::{DemandeJustification, justifier};
use coeur::base::{self, Serveur};
use coeur::discipline::adopter_types_proposes;
use coeur::discipline::sanctions::{DemandeSanction, prononcer_sanction};
use coeur::emploi_du_temps::seances::placer_seance;
use coeur::emploi_du_temps::{DemandeVersion, creer_version, publier_version};
use coeur::evaluation::bulletins::{apprecier_bulletin, apprecier_matiere, bulletins};
use coeur::evaluation::creer_evaluation;
use coeur::evaluation::notes::LigneNote;
use coeur::evaluation::periodes::{cloturer_periode, fermer_reouverture, rouvrir_periode};
use coeur::examens::blancs;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::eleves::rattraper_frais;
use coeur::messages::ecriture::{NouveauMessage, annuler_message, ecrire_message};
use coeur::portail::demandes::{Decision, demandes_recues, traiter_demande};
use coeur::portail::rattachement::{
    DemandeRattachement, FicheCompte, appliquer_confirmations, creer_compte_portail_secours,
    rattacher_compte,
};
use commun::notes::{self, Monde, eleve, notee, noter, ouvrir_la_caisse, preparer};
use domaine::enums::{
    DemiJournee, Justificatif, PublicMessage, StatutAbsence, StatutNote, TypeAbsence, TypeDemande,
};
use domaine::finances::Ligne;
use domaine::id::{
    AbsenceId, AnneeScolaireId, AppareilId, AttributionId, CalendrierPeriodeId, ClasseId, EcoleId,
    EvaluationId, FraisId, InscriptionId, TuteurId, UtilisateurId,
};
use domaine::portail::{identifiant_de_secours, prefixe_de_secours};
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::liaison;
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

fn reglage(nom: &str) -> String {
    std::env::var(nom).unwrap_or_else(|_| panic!("{nom}"))
}

async fn ecole() -> PgPool {
    base::ouvrir(&reglage("PIGMENT_BASE_ESSAI"), Serveur::Ecole)
        .await
        .expect("base")
}

async fn envoyer(pool: &PgPool) {
    let client = ClientCloud::de_la_liaison(pool).await.expect("client");
    let (m, d) = client.synchroniser(pool).await.expect("synchro");
    assert!(m.rapport.refus.is_empty() && d.rapport.refus.is_empty());
}

async fn tuteur(pool: &PgPool, i: InscriptionId) -> TuteurId {
    TuteurId(
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("tuteur"),
    )
}

/// Des cours aujourd'hui aussi : l'emploi du temps commun n'en a que le lundi. Rend les maths de
/// CM2 B.
async fn des_cours_aujourd_hui(pool: &PgPool, m: &Monde) -> AttributionId {
    let p = commun::edt::publiee(pool, m).await;
    let aujourd_hui = OffsetDateTime::now_utc().date();
    let jour = i16::from(aujourd_hui.weekday().number_from_monday());
    if !(2..=5).contains(&jour) {
        return p.attribution_maths_b;
    }
    let v = creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Semaine type, suite".into(),
            date_debut: aujourd_hui,
            copier_de: Some(p.version),
            motif: Some("Des cours toute la semaine".into()),
        },
    )
    .await
    .expect("version")
    .id;
    for (a, debut) in [
        (m.maths, "08:00"),
        (m.francais, "09:00"),
        (p.attribution_maths_b, "10:15"),
    ] {
        let place = commun::edt::place(pool, jour, debut).await;
        placer_seance(pool, &m.ctx, v, a, &place)
            .await
            .expect("séance");
    }
    publier_version(pool, &m.ctx, v, commun::edt::numero(pool, v).await)
        .await
        .expect("publier");
    p.attribution_maths_b
}

async fn manque(pool: &PgPool, m: &Monde, quand: OffsetDateTime, i: InscriptionId, tard: bool) {
    let ligne = LigneAppel {
        inscription: i,
        genre: if tard {
            TypeAbsence::Retard
        } else {
            TypeAbsence::Absence
        },
        minutes_retard: tard.then_some(10),
        heure_depart: None,
        commentaire: None,
    };
    let bilan = faire_l_appel(
        pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: quand,
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![ligne],
        },
    )
    .await
    .expect("appel");
    assert!(bilan.refus.is_empty(), "{:?}", bilan.refus);
}

/// Le premier trimestre : devoirs, compositions, examen blanc, absences, puis la clôture et les
/// appréciations du bulletin.
async fn le_premier_trimestre(pool: &PgPool, m: &Monde, ibrahima: InscriptionId, b: AttributionId) {
    let ctx = &m.ctx;
    let (elle, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    demarrer(pool, m).await;
    // Malade le 9 novembre (justifiée), en retard le 12, absente le 14 décembre sans un mot.
    manque(pool, m, datetime!(2026-11-09 08:10 UTC), elle, false).await;
    let (absence, version): (Uuid, i64) = sqlx::query_as("SELECT id, version FROM absence")
        .fetch_one(pool)
        .await
        .expect("absence");
    let maladie = DemandeJustification {
        statut: StatutAbsence::Justifiee,
        motif: Some("MALADIE".into()),
        justificatif: Some(Justificatif::CertificatMedical),
        commentaire: None,
    };
    justifier(pool, ctx, AbsenceId(absence), version, &maladie)
        .await
        .expect("justifier");
    manque(pool, m, datetime!(2026-11-12 08:10 UTC), elle, true).await;
    manque(pool, m, datetime!(2026-12-14 08:10 UTC), elle, false).await;

    let evaluer = async |a, t: &str, libelle: &str, jour, sur: &str, notes: &[LigneNote]| {
        let e = creer_evaluation(pool, ctx, &notes::demande(a, t, libelle, jour, sur))
            .await
            .expect("évaluation");
        noter(pool, ctx, e, notes).await;
    };
    let trois = |x: &str, y: &str, z: &str| [notee(elle, x), notee(camara, y), notee(diallo, z)];
    evaluer(
        m.maths,
        "DEVOIR",
        "Fractions",
        date!(2026 - 10 - 15),
        "20",
        &trois("12", "15", "9,5"),
    )
    .await;
    evaluer(
        m.francais,
        "DEVOIR",
        "Dictée",
        date!(2026 - 10 - 22),
        "10",
        &trois("4", "7", "6,5"),
    )
    .await;
    evaluer(
        m.maths,
        "DEVOIR",
        "Interrogation",
        date!(2026 - 11 - 09),
        "20",
        &[
            notes::statut(elle, StatutNote::AbsentJustifie),
            notee(camara, "13"),
            notee(diallo, "11"),
        ],
    )
    .await;
    evaluer(
        m.francais,
        "COMPO",
        "Composition",
        date!(2026 - 12 - 11),
        "20",
        &trois("12,5", "10", "13"),
    )
    .await;
    evaluer(
        m.maths,
        "COMPO",
        "Composition",
        date!(2026 - 12 - 15),
        "20",
        &trois("14,5", "16", "8"),
    )
    .await;
    evaluer(
        b,
        "COMPO",
        "Composition",
        date!(2026 - 12 - 15),
        "20",
        &[notee(ibrahima, "9,5")],
    )
    .await;
    examen_blanc(pool, m, ibrahima).await;

    cloturer_periode(pool, ctx, m.t1, true)
        .await
        .expect("clôture");
    let faits = bulletins(pool, ctx, m.cm2a, m.t1).await.expect("bulletins");
    let sien = faits
        .iter()
        .find(|x| x.inscription == elle)
        .expect("bulletin");
    let v = apprecier_bulletin(
        pool,
        ctx,
        sien.id,
        sien.version,
        "Un trimestre sérieux. La dictée demande encore un effort : dix minutes de lecture chaque soir.",
    )
    .await
    .expect("apprécier");
    assert!(v > sien.version);
    for (matiere, mot) in [
        ("Mathématiques", "Très bon raisonnement."),
        ("Français", "En progrès."),
    ] {
        let l = sien
            .lignes
            .iter()
            .find(|l| l.matiere == matiere)
            .expect("ligne");
        apprecier_matiere(pool, ctx, l.id, l.version, mot)
            .await
            .expect("apprécier la matière");
    }
}

async fn demarrer(pool: &PgPool, m: &Monde) {
    let v: i64 = sqlx::query_scalar("SELECT version FROM annee_scolaire WHERE id = $1")
        .bind(m.annee.0)
        .fetch_one(pool)
        .await
        .expect("version");
    demarrer_annee(pool, &m.ctx, m.annee, v)
        .await
        .expect("démarrer");
}

/// Un examen blanc de maths pour les deux CM2, publié.
async fn examen_blanc(pool: &PgPool, m: &Monde, ibrahima: InscriptionId) {
    let ctx = &m.ctx;
    let jour = date!(2026 - 12 - 07);
    let session = blancs::creer_session(
        pool,
        ctx,
        &blancs::DemandeSession {
            annee: m.annee,
            libelle: "Examen blanc de décembre".into(),
            niveau: "CM2".into(),
            serie: None,
            date_debut: jour,
            date_fin: jour,
            compte_dans_moyennes: false,
        },
    )
    .await
    .expect("session");
    let epreuve = blancs::DemandeEpreuve {
        matiere: "MATH".into(),
        coefficient: None,
        date: jour,
        heure_debut: None,
        heure_fin: None,
        note_sur: None,
        correcteur: None,
    };
    blancs::ajouter_epreuve(pool, ctx, session, &epreuve)
        .await
        .expect("épreuve");
    let version = async || -> i64 {
        sqlx::query_scalar("SELECT version FROM session_examen_blanc WHERE id = $1")
            .bind(session.0)
            .fetch_one(pool)
            .await
            .expect("version")
    };
    blancs::lancer_session(pool, ctx, session, version().await)
        .await
        .expect("lancer");
    let copies: [(ClasseId, Vec<LigneNote>); 2] = [
        (
            m.cm2a,
            vec![
                notee(m.eleves[0], "13"),
                notee(m.eleves[1], "13"),
                notee(m.eleves[2], "7,5"),
            ],
        ),
        (m.cm2b, vec![notee(ibrahima, "11")]),
    ];
    for (classe, lignes) in copies {
        let e: Uuid = sqlx::query_scalar(
            "SELECT id FROM evaluation WHERE epreuve_examen_blanc_id IS NOT NULL AND classe_id = $1",
        )
        .bind(classe.0)
        .fetch_one(pool)
        .await
        .expect("copies");
        noter(pool, ctx, EvaluationId(e), &lignes).await;
    }
    blancs::publier_session(pool, ctx, session, version().await)
        .await
        .expect("publier");
}

/// L'année d'avant d'Aïssatou, en CM1 B, finie : il y reste 75 000 GNF à payer (D-033).
async fn l_annee_d_avant(pool: &PgPool, m: &Monde) {
    let demande = DemandeAnnee {
        annee: "2025-2026".into(),
        date_debut: date!(2025 - 10 - 01),
        date_fin: date!(2026 - 06 - 30),
    };
    let avant = ouvrir_annee(pool, &m.ctx, &demande)
        .await
        .expect("année d'avant")
        .id;
    let trimestres = DemandeCalendrier {
        cycle: "PRIMAIRE".into(),
        type_periode: "TRIMESTRIEL".into(),
        base_notation: Some("20".into()),
        afficher_rang: true,
    };
    ouvrir_calendrier(pool, &m.ctx, avant, &trimestres)
        .await
        .expect("calendrier");
    let cm1b = creer_classe(
        pool,
        &m.ctx,
        avant,
        &DemandeClasse {
            niveau: "CM1".into(),
            serie: None,
            nom: "CM1 B".into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("CM1 B");
    let i = commun::portail::reinscrit(pool, m.eleves[0], avant.0).await;
    commun::executer(
        pool,
        &format!(
            "UPDATE inscription SET niveau_id = (SELECT id FROM niveau WHERE code = 'CM1'),
                    classe_id = '{}', reparti_le = now() WHERE id = '{}'",
            cm1b.0, i.0
        ),
    )
    .await;
    rattraper_frais(pool, &m.ctx, avant)
        .await
        .expect("rattraper");
    commun::executer(
        pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{}'",
            avant.0
        ),
    )
    .await;
    let frais: Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("frais de l'année d'avant");
    let mere = tuteur(pool, i).await;
    payer(
        pool,
        m,
        avant,
        date!(2025 - 10 - 14),
        mere,
        vec![Ligne {
            frais: FraisId(frais),
            montant: 525_000,
        }],
    )
    .await;
    commun::cloturer_d_office(pool, avant.0).await;
}

async fn payer(
    pool: &PgPool,
    m: &Monde,
    annee: AnneeScolaireId,
    date: Date,
    tuteur: TuteurId,
    lignes: Vec<Ligne<FraisId>>,
) {
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee,
            date: Some(date),
            montant: lignes.iter().map(|l| l.montant).sum(),
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: Some(tuteur),
            lignes,
        },
    )
    .await
    .expect("paiement");
}

/// Un avertissement écrit pour Ibrahima.
async fn un_avertissement(pool: &PgPool, m: &Monde, ibrahima: InscriptionId) {
    adopter_types_proposes(pool, &m.ctx).await.expect("types");
    prononcer_sanction(
        pool,
        &m.ctx,
        &DemandeSanction {
            inscription: ibrahima,
            type_sanction: "AVERT_ECRIT".into(),
            incident: None,
            motif: "Bavardages répétés en classe".into(),
            date_decision: Some(date!(2026 - 12 - 04)),
            date_debut: None,
            date_fin: None,
            tuteur_informe: None,
            conseil: None,
        },
    )
    .await
    .expect("avertissement");
}

/// Un message à la classe, un à propos d'Aïssatou, et un que l'école a retiré.
async fn les_messages(pool: &PgPool, m: &Monde) {
    let message = |inscription: Option<InscriptionId>, objet: &str, contenu: &str| NouveauMessage {
        annee: m.annee,
        public: match inscription {
            Some(_) => PublicMessage::TuteursEleve,
            None => PublicMessage::Classe,
        },
        inscription,
        classe: inscription.is_none().then_some(m.cm2a),
        niveau: None,
        cycle: None,
        objet: Some(objet.into()),
        contenu: contenu.into(),
        canaux_externes: Vec::new(),
        forme_externe: None,
        contact_principal_seulement: false,
    };
    for x in [
        message(
            None,
            "Sortie annulée",
            "La sortie de vendredi n'aura pas lieu.",
        ),
        message(
            None,
            "Réunion des parents",
            "Chers parents,\n\nLa réunion du deuxième trimestre aura lieu le samedi 9 janvier à 9 heures, dans la cour de l'école. Les bulletins y seront expliqués.\n\nLa direction",
        ),
        message(
            Some(m.eleves[0]),
            "Cahier de français",
            "Aïssatou est venue deux fois sans son cahier de français. Merci de vérifier son sac le soir.",
        ),
    ] {
        let ecrit = ecrire_message(pool, &m.ctx, &x).await.expect("message");
        if x.objet.as_deref() == Some("Sortie annulée") {
            let id = ecrit.id.expect("id");
            let version: i64 = sqlx::query_scalar("SELECT version FROM message WHERE id = $1")
                .bind(id.0)
                .fetch_one(pool)
                .await
                .expect("version");
            annuler_message(pool, &m.ctx, id, version)
                .await
                .expect("annuler");
        }
    }
}

#[tokio::test]
#[ignore = "pour scripts/essai-portail.sh"]
async fn les_familles_de_l_essai() {
    let pool = ecole().await;
    let m = preparer(&pool).await;
    let aissatou = m.eleves[0];
    let ibrahima = eleve(&pool, &m.ctx, m.annee, "Bah", m.cm2b).await;
    let mere = tuteur(&pool, aissatou).await;
    sqlx::query(
        "UPDATE eleve SET prenom = 'Ibrahima', sexe = 'M'
          WHERE id = (SELECT eleve_id FROM inscription WHERE id = $1)",
    )
    .bind(ibrahima.0)
    .execute(&pool)
    .await
    .expect("Ibrahima");
    sqlx::query("UPDATE tutelle SET tuteur_id = $1 WHERE inscription_id = $2")
        .bind(mere.0)
        .bind(ibrahima.0)
        .execute(&pool)
        .await
        .expect("la même mère");
    ouvrir_la_caisse(&pool, &m).await;
    let maths_b = des_cours_aujourd_hui(&pool, &m).await;
    l_annee_d_avant(&pool, &m).await;
    le_premier_trimestre(&pool, &m, ibrahima, maths_b).await;
    un_avertissement(&pool, &m, ibrahima).await;
    les_messages(&pool, &m).await;
    commun::executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = '+224622000211' WHERE id = '{}'",
            mere.0
        ),
    )
    .await;
    // Ibrahima est à jour de toute l'année ; pour Aïssatou, une partie de la première tranche.
    let mut lignes = Vec::new();
    for (i, montant) in [(ibrahima, 600_000), (aissatou, 50_000)] {
        let frais: Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
            .bind(i.0)
            .fetch_one(&pool)
            .await
            .expect("frais");
        lignes.push(Ligne {
            frais: FraisId(frais),
            montant,
        });
    }
    payer(&pool, &m, m.annee, date!(2026 - 10 - 12), mere, lignes).await;

    let prefixe = prefixe_de_secours(None, "Groupe scolaire Kaloum", m.ctx.ecole_id.0);
    let nom = identifiant_de_secours(&prefixe, "622000211");
    let c = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(mere),
        "Bah",
        "Mariama",
        &nom,
    )
    .await
    .expect("compte");
    liaison::lier_au_cloud(
        &pool,
        &m.ctx,
        &reglage("PIGMENT_CLOUD"),
        &reglage("PIGMENT_CLOUD_CLE"),
    )
    .await
    .expect("lier");
    envoyer(&pool).await;
    println!("papier: {nom} {}", c.code_activation.expect("code"));
}

/// La direction, telle qu'elle a ouvert l'année.
async fn direction(pool: &PgPool) -> coeur::contexte::Contexte {
    let (ecole, direction, appareil): (Uuid, Uuid, Uuid) =
        sqlx::query_as("SELECT ecole_id, modifie_par, appareil_id FROM annee_scolaire LIMIT 1")
            .fetch_one(pool)
            .await
            .expect("la direction");
    coeur::contexte::Contexte {
        utilisateur_id: UtilisateurId(direction),
        ecole_id: EcoleId(ecole),
        appareil_id: AppareilId(appareil),
        geste: None,
    }
}

/// D-116 : l'école se connecte, lit les demandes, y répond, puis renvoie. L'explication est acceptée
/// et l'absence justifiée d'un geste ; le message reçoit une réponse.
#[tokio::test]
#[ignore = "pour scripts/essai-portail.sh"]
async fn l_ecole_repond_aux_demandes() {
    let pool = ecole().await;
    let ctx = direction(&pool).await;
    envoyer(&pool).await;
    // Le premier trimestre est clôturé : l'école le rouvre pour la classe, le temps de justifier.
    let (periode, classe): (Uuid, Uuid) = sqlx::query_as(
        "SELECT DISTINCT b.calendrier_periode_id, i.classe_id
           FROM bulletin b JOIN inscription i ON i.id = b.inscription_id
           JOIN classe c ON c.id = i.classe_id WHERE c.nom = 'CM2 A'",
    )
    .fetch_one(&pool)
    .await
    .expect("période");
    let reouverte = rouvrir_periode(
        &pool,
        &ctx,
        CalendrierPeriodeId(periode),
        ClasseId(classe),
        "Une absence expliquée",
    )
    .await
    .expect("rouvrir");
    let mut traitees = 0;
    for d in demandes_recues(&pool, &ctx, false).await.expect("reçues") {
        let (reponse, appliquer) = match d.type_demande {
            TypeDemande::JustificationAbsence => ("Bon rétablissement à Aïssatou.", true),
            TypeDemande::Message => ("Oui, il peut la passer lundi prochain à 10 heures.", false),
            _ => continue,
        };
        traiter_demande(
            &pool,
            &ctx,
            d.id,
            &Decision {
                accepter: true,
                reponse: Some(reponse.into()),
                appliquer,
                motif: None,
            },
        )
        .await
        .expect("traiter");
        traitees += 1;
    }
    assert_eq!(traitees, 2, "une seule explication, un seul message");
    fermer_reouverture(&pool, &ctx, reouverte.id)
        .await
        .expect("refermer");
    envoyer(&pool).await;
}

/// Au secrétariat : le code montré par la mère de DIALLO, le cloud confirme, l'école renvoie.
#[tokio::test]
#[ignore = "pour scripts/essai-portail.sh"]
async fn l_ecole_relie_la_famille_diallo() {
    let pool = ecole().await;
    let ctx = direction(&pool).await;
    let tuteur: Uuid = sqlx::query_scalar("SELECT id FROM tuteur WHERE nom = 'Diallo'")
        .fetch_one(&pool)
        .await
        .expect("la fiche de la mère");
    rattacher_compte(
        &pool,
        &ctx,
        &DemandeRattachement {
            fiche: FicheCompte::Tuteur(TuteurId(tuteur)),
            code: reglage("PIGMENT_CODE"),
            identite_verifiee: true,
        },
    )
    .await
    .expect("rattacher");
    envoyer(&pool).await;
    appliquer_confirmations(&pool)
        .await
        .expect("réponse du cloud");
    envoyer(&pool).await;
}
