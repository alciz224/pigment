//! Assiduité, sous-étape A2 : justifications, départs signalés, dispenses, absences des
//! enseignants, notes appuyées, compteurs (SERVICES.md « Tranche T4 », A2).

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::dispenses::{
    DemandeDispense, accorder_dispense, dispenses_de, retirer_dispense,
};
use coeur::assiduite::enseignants::{
    DemandeAbsenceEnseignant, absences_des_enseignants, signaler_absence_enseignant,
    trancher_absence_enseignant,
};
use coeur::assiduite::justification::{
    BilanJustification, DemandeDepart, DemandeJustification, justifier, signaler_depart,
};
use coeur::assiduite::lecture::{compteurs_eleve, eleves_au_dessus_du_seuil, motifs_absence};
use coeur::assiduite::{
    DemandeJourSansCours, ReglagesAssiduite, declarer_jour_sans_cours, regler_assiduite,
};
use coeur::contexte::Contexte;
use coeur::evaluation::bulletins::bulletins;
use coeur::evaluation::notes::{LigneNote, saisir_notes};
use coeur::evaluation::periodes::{cloturer_periode, rouvrir_periode};
use commun::notes::{Monde, code, enseignant, evaluation, notee, noter, preparer, statut};
use commun::{compter, executer, membre, refus};
use domaine::enums::{
    DemiJournee, DemiJourneeFermee, Justificatif, ModeAppel, MomentAppel, MotifJourSansCours,
    StatutAbsence, StatutNote, TypeAbsence, TypeAbsenceEnseignant,
};
use domaine::id::{AbsenceId, ClasseId, InscriptionId};
use sqlx::PgPool;
use time::macros::{date, datetime, time};
use time::{Date, OffsetDateTime, Time};

const LUNDI: Date = date!(2026 - 11 - 02);

fn a(heure: u8, minute: u8) -> Quand {
    Quand::Appareil {
        fait_le: datetime!(2026-11-02 00:00 UTC)
            .replace_time(Time::from_hms(heure, minute, 0).expect("heure")),
        ecart_secondes: None,
    }
}

fn absent(i: InscriptionId) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre: TypeAbsence::Absence,
        minutes_retard: None,
        heure_depart: None,
        commentaire: None,
    }
}

fn appel(classe: ClasseId, demi: DemiJournee, manquants: Vec<LigneAppel>) -> DemandeAppel {
    DemandeAppel {
        classe,
        demi_journee: demi,
        attribution: None,
        moment: None,
        manquants,
    }
}

/// Un appel rattrapé au bureau, ce jour-là.
async fn rattraper(pool: &PgPool, m: &Monde, jour: Date, demi: DemiJournee, l: Vec<LigneAppel>) {
    let b = faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(jour),
        &appel(m.cm2a, demi, l),
    )
    .await
    .expect("appel");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

/// La ligne vivante de l'élève à ce moment : (id, version).
async fn ligne(pool: &PgPool, i: InscriptionId, jour: Date, demi: &str) -> (AbsenceId, i64) {
    let (id, v) = sqlx::query_as::<_, (uuid::Uuid, i64)>(
        "SELECT id, version FROM absence
          WHERE inscription_id = $1 AND date = $2 AND demi_journee = $3 AND deleted_at IS NULL",
    )
    .bind(i.0)
    .bind(jour)
    .bind(demi)
    .fetch_one(pool)
    .await
    .expect("absence");
    (AbsenceId(id), v)
}

fn demande(
    statut: StatutAbsence,
    motif: Option<&str>,
    justificatif: Option<Justificatif>,
) -> DemandeJustification {
    DemandeJustification {
        statut,
        motif: motif.map(str::to_owned),
        justificatif,
        commentaire: None,
    }
}

fn certificat() -> DemandeJustification {
    demande(
        StatutAbsence::Justifiee,
        Some("maladie"),
        Some(Justificatif::CertificatMedical),
    )
}

async fn justifier_ok(
    pool: &PgPool,
    ctx: &Contexte,
    l: (AbsenceId, i64),
    d: &DemandeJustification,
) -> BilanJustification {
    justifier(pool, ctx, l.0, l.1, d).await.expect("justifier")
}

/// Jours écoulés depuis ce jour-là, comme le service les compte (Conakry : UTC).
fn ecoules(jour: Date) -> i64 {
    (OffsetDateTime::now_utc().date() - jour).whole_days()
}

async fn delai(pool: &PgPool, jours: i64) {
    executer(
        pool,
        &format!("UPDATE annee_scolaire SET delai_justification_jours = {jours}"),
    )
    .await;
}

async fn compteurs(pool: &PgPool, m: &Monde, i: InscriptionId) -> (i32, i32, i32, i32) {
    let k = compteurs_eleve(
        pool,
        &m.ctx,
        i,
        date!(2026 - 10 - 01),
        date!(2026 - 12 - 20),
    )
    .await
    .expect("compteurs");
    (
        k.absences_justifiees,
        k.absences_non_justifiees,
        k.retards,
        k.departs_anticipes,
    )
}

// --- Justifier ---------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn justifier_la_journee_d_un_coup_dans_le_delai(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    rattraper(&pool, &m, LUNDI, DemiJournee::Matin, vec![absent(bah)]).await;
    rattraper(&pool, &m, LUNDI, DemiJournee::ApresMidi, vec![absent(bah)]).await;
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let matin = ligne(&pool, bah, LUNDI, "matin").await;

    // Refus dans l'ordre : retour à « non justifiée », motif, justificatif, délai.
    let refus_de = async |ctx: &Contexte, d: DemandeJustification| {
        code(justifier(&pool, ctx, matin.0, matin.1, &d).await)
    };
    assert_eq!(
        refus_de(
            &surveillant,
            demande(StatutAbsence::NonJustifiee, None, None)
        )
        .await,
        "ABSENCE_DEJA_DECIDEE"
    );
    assert_eq!(
        refus_de(&surveillant, demande(StatutAbsence::EnAttente, None, None)).await,
        "MOTIF_REQUIS"
    );
    assert_eq!(
        refus_de(
            &surveillant,
            demande(StatutAbsence::Justifiee, Some("MALADIE"), None)
        )
        .await,
        "JUSTIFICATIF_REQUIS"
    );
    assert_eq!(
        refus_de(
            &surveillant,
            demande(StatutAbsence::EnAttente, Some("INCONNU"), None)
        )
        .await,
        "MOTIF_INCONNU"
    );
    // Le délai de l'école : la veille de la limite, puis le dernier jour.
    let n = ecoules(LUNDI);
    delai(&pool, n - 1).await;
    assert_eq!(refus_de(&surveillant, certificat()).await, "DELAI_DEPASSE");
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(refus_de(&secretaire, certificat()).await, "INTERDIT");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence WHERE statut <> 'non_justifiee'"
        )
        .await,
        0,
        "refusé = rien d'écrit"
    );
    delai(&pool, n).await;

    // Une seule action justifie toute la journée (D58).
    let b = justifier_ok(&pool, &surveillant, matin, &certificat()).await;
    assert_eq!(b.absences, 2);
    assert!(b.notes_a_requalifier.is_empty());
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM absence a JOIN motif_absence m ON m.id = a.motif_absence_id
                  WHERE a.statut = 'justifiee' AND m.code = 'MALADIE'
                    AND a.justificatif = 'certificat_medical' AND a.decidee_par = '{}'
                    AND a.modifie_par = '{0}' AND a.decidee_le IS NOT NULL",
                surveillant.utilisateur_id.0
            )
        )
        .await,
        2
    );
    assert_eq!(compteurs(&pool, &m, bah).await, (2, 0, 0, 0));
    // Version périmée, puis même statut.
    assert_eq!(
        code(justifier(&pool, &surveillant, matin.0, matin.1, &certificat()).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let matin = (matin.0, b.version);
    assert_eq!(
        code(justifier(&pool, &surveillant, matin.0, matin.1, &certificat()).await),
        "DEJA_DECIDEE"
    );

    // Hors délai, seul le directeur revient sur la décision (D51).
    delai(&pool, 7).await;
    let refusee = demande(StatutAbsence::Refusee, None, None);
    assert_eq!(
        code(justifier(&pool, &surveillant, matin.0, matin.1, &refusee).await),
        "DELAI_DEPASSE"
    );
    let b = justifier_ok(&pool, &m.ctx, matin, &refusee).await;
    assert_eq!(b.absences, 2);
    assert_eq!(compteurs(&pool, &m, bah).await, (0, 2, 0, 0));

    // La base : une décision ne se défait pas.
    let e = refus(&pool, "UPDATE absence SET statut = 'non_justifiee'").await;
    assert_eq!(e.code(), "ABSENCE_DEJA_DECIDEE");
    // Les motifs nationaux se lisent.
    let motifs = motifs_absence(&pool).await.expect("motifs");
    assert!(motifs.iter().any(|m| m.code == "MALADIE"));
}

#[sqlx::test(migrations = false)]
async fn une_periode_close_ne_se_justifie_plus(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, _] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    executer(
        &pool,
        "UPDATE annee_scolaire SET afficher_absences_bulletin = true",
    )
    .await;
    rattraper(&pool, &m, LUNDI, DemiJournee::Matin, vec![absent(bah)]).await;
    rattraper(
        &pool,
        &m,
        LUNDI,
        DemiJournee::ApresMidi,
        vec![
            absent(bah),
            LigneAppel {
                genre: TypeAbsence::Retard,
                minutes_retard: Some(10),
                ..absent(camara)
            },
        ],
    )
    .await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");

    // Les compteurs sont dans le bulletin, et figés avec lui.
    let liste = bulletins(&pool, &m.ctx, m.cm2a, m.t1)
        .await
        .expect("bulletins");
    let de = |nom: &str| {
        let b = liste.iter().find(|b| b.nom == nom).expect("bulletin");
        (
            b.absences_justifiees,
            b.absences_non_justifiees,
            b.retards,
            b.departs_anticipes,
            b.afficher_absences,
        )
    };
    assert_eq!(de("Bah"), (0, 2, 0, 0, true));
    assert_eq!(de("Camara"), (0, 0, 1, 0, true));
    let e = refus(&pool, "UPDATE bulletin SET retards = 9").await;
    assert_eq!(e.code(), "BULLETIN_FIGE");

    let matin = ligne(&pool, bah, LUNDI, "matin").await;
    assert_eq!(
        code(justifier(&pool, &m.ctx, matin.0, matin.1, &certificat()).await),
        "PERIODE_CLOTUREE"
    );
    let e = refus(
        &pool,
        "UPDATE absence SET statut = 'refusee', decidee_par = modifie_par, decidee_le = now()",
    )
    .await;
    assert_eq!(e.code(), "PERIODE_CLOTUREE");
    // Rouverte pour la classe : la justification passe.
    rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Certificat arrivé en retard")
        .await
        .expect("réouverture");
    let b = justifier_ok(&pool, &m.ctx, matin, &certificat()).await;
    assert_eq!(b.absences, 2);
}

#[sqlx::test(migrations = false)]
async fn les_notes_s_appuient_sur_l_assiduite(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    rattraper(
        &pool,
        &m,
        LUNDI,
        DemiJournee::Matin,
        vec![absent(bah), absent(camara)],
    )
    .await;
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", LUNDI).await;
    let b = saisir_notes(
        &pool,
        &m.ctx,
        e,
        &[
            statut(bah, StatutNote::Absent),
            statut(camara, StatutNote::AbsentJustifie),
            statut(diallo, StatutNote::Dispense),
        ],
    )
    .await
    .expect("saisie");
    let refus_vus: Vec<(InscriptionId, &str)> =
        b.refus.iter().map(|r| (r.inscription, r.code)).collect();
    assert_eq!(
        refus_vus,
        [
            (camara, "JUSTIFICATION_INCONNUE"),
            (diallo, "DISPENSE_INCONNUE")
        ]
    );
    noter(&pool, &m.ctx, e, &[notee(diallo, "12")]).await;

    // Justifiée : la note « absent » est à requalifier (D53) — proposée, jamais d'office.
    let matin = ligne(&pool, bah, LUNDI, "matin").await;
    let j = justifier_ok(&pool, &m.ctx, matin, &certificat()).await;
    let proposees: Vec<_> = j
        .notes_a_requalifier
        .iter()
        .map(|n| (n.statut, n.propose, n.matiere.as_str(), n.version))
        .collect();
    assert_eq!(
        proposees,
        [(
            StatutNote::Absent,
            StatutNote::AbsentJustifie,
            "Mathématiques",
            1
        )]
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM note WHERE statut = 'absent'").await,
        1
    );
    noter(
        &pool,
        &m.ctx,
        e,
        &[LigneNote {
            version: Some(1),
            ..statut(bah, StatutNote::AbsentJustifie)
        }],
    )
    .await;

    // Refusée ensuite : l'inverse est proposé ; la note reste telle quelle en attendant.
    let j = justifier_ok(
        &pool,
        &m.ctx,
        (matin.0, j.version),
        &demande(StatutAbsence::Refusee, None, None),
    )
    .await;
    let proposees: Vec<_> = j
        .notes_a_requalifier
        .iter()
        .map(|n| (n.statut, n.propose))
        .collect();
    assert_eq!(
        proposees,
        [(StatutNote::AbsentJustifie, StatutNote::Absent)]
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM note WHERE statut = 'absent_justifie'"
        )
        .await,
        1
    );

    // La base refuse aussi, pour qui écrirait sans le service.
    let sql = |s: &str| {
        format!(
            "UPDATE note SET statut = '{s}', valeur = NULL WHERE inscription_id = '{}'",
            diallo.0
        )
    };
    assert_eq!(
        refus(&pool, &sql("absent_justifie")).await.code(),
        "JUSTIFICATION_INCONNUE"
    );
    assert_eq!(
        refus(&pool, &sql("dispense")).await.code(),
        "DISPENSE_INCONNUE"
    );
}

// --- Dispenses ---------------------------------------------------------------------------

fn dispense(i: InscriptionId, matiere: &str, debut: Date, fin: Date) -> DemandeDispense {
    DemandeDispense {
        inscription: i,
        matiere: matiere.into(),
        date_debut: debut,
        date_fin: fin,
        motif: "Bras cassé".into(),
        justificatif: Justificatif::CertificatMedical,
    }
}

#[sqlx::test(migrations = false)]
async fn dispenses(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, _] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let debut = date!(2026 - 10 - 15);
    let fin = date!(2026 - 12 - 15);

    let essai =
        async |ctx: &Contexte, d: DemandeDispense| code(accorder_dispense(&pool, ctx, &d).await);
    assert_eq!(
        essai(&m.ctx, dispense(bah, "math", fin, debut)).await,
        "DATES_INVERSEES"
    );
    assert_eq!(
        essai(
            &m.ctx,
            DemandeDispense {
                motif: " ".into(),
                ..dispense(bah, "MATH", debut, fin)
            }
        )
        .await,
        "MOTIF_REQUIS"
    );
    assert_eq!(
        essai(&m.ctx, dispense(bah, "XYZ", debut, fin)).await,
        "MATIERE_INCONNUE"
    );
    assert_eq!(
        essai(&m.ctx, dispense(bah, "EPS", debut, fin)).await,
        "MATIERE_HORS_PROGRAMME"
    );
    assert_eq!(
        essai(&m.ctx, dispense(bah, "MATH", date!(2026 - 09 - 01), fin)).await,
        "DISPENSE_HORS_INSCRIPTION"
    );
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(
        essai(&secretaire, dispense(bah, "MATH", debut, fin)).await,
        "INTERDIT"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM dispense").await, 0);

    let id = accorder_dispense(&pool, &m.ctx, &dispense(bah, "math", debut, fin))
        .await
        .expect("dispense");
    // L'enseignant la lit pour noter « dispensé ».
    let vues = dispenses_de(&pool, &m.prof, bah).await.expect("lecture");
    assert_eq!(vues.len(), 1);
    assert_eq!(
        (vues[0].matiere.as_str(), vues[0].date_debut),
        ("MATH", debut)
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM dispense WHERE accordee_par = '{}' AND appareil_id = '{}'",
                m.ctx.utilisateur_id.0, m.ctx.appareil_id.0
            )
        )
        .await,
        1
    );

    // La note « dispensé » : en maths, dans les dates, pour Bah seulement.
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", LUNDI).await;
    let b = saisir_notes(
        &pool,
        &m.ctx,
        e,
        &[
            statut(bah, StatutNote::Dispense),
            statut(camara, StatutNote::Dispense),
        ],
    )
    .await
    .expect("saisie");
    assert_eq!(b.refus.len(), 1);
    assert_eq!(
        (b.refus[0].inscription, b.refus[0].code),
        (camara, "DISPENSE_INCONNUE")
    );
    let fr = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", LUNDI).await;
    let b = saisir_notes(&pool, &m.ctx, fr, &[statut(bah, StatutNote::Dispense)])
        .await
        .expect("saisie");
    assert_eq!(b.refus[0].code, "DISPENSE_INCONNUE");
    let tard = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 12 - 16)).await;
    let b = saisir_notes(&pool, &m.ctx, tard, &[statut(bah, StatutNote::Dispense)])
        .await
        .expect("saisie");
    assert_eq!(b.refus[0].code, "DISPENSE_INCONNUE");

    // Retirée tant qu'une note s'appuie dessus : refusé ; la note effacée, elle part.
    assert_eq!(
        code(retirer_dispense(&pool, &m.ctx, id, 1).await),
        "DISPENSE_UTILISEE"
    );
    let e2 = refus(&pool, "UPDATE dispense SET date_fin = '2026-10-20'").await;
    assert_eq!(e2.code(), "DISPENSE_UTILISEE");
    noter(
        &pool,
        &m.ctx,
        e,
        &[LigneNote {
            version: Some(1),
            ..statut(bah, StatutNote::NonSaisie)
        }],
    )
    .await;
    retirer_dispense(&pool, &m.ctx, id, 1)
        .await
        .expect("retirer");
    assert!(
        dispenses_de(&pool, &m.ctx, bah)
            .await
            .expect("lecture")
            .is_empty()
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM dispense WHERE deleted_at IS NOT NULL"
        )
        .await,
        1,
        "retirée, pas effacée"
    );
}

// --- Départs signalés pendant la journée -------------------------------------------------

fn depart(
    i: InscriptionId,
    h: Time,
    motif: Option<&str>,
    j: Option<Justificatif>,
) -> DemandeDepart {
    DemandeDepart {
        inscription: i,
        heure_depart: h,
        attribution: None,
        motif: motif.map(str::to_owned),
        justificatif: j,
        commentaire: None,
    }
}

#[sqlx::test(migrations = false)]
async fn depart_signale_pendant_la_journee(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;

    // Le statut dépend de ce qui est présenté et du droit de l'auteur (D-028 point 5).
    let s = signaler_depart(
        &pool,
        &surveillant,
        a(10, 0),
        &depart(
            bah,
            time!(10:00),
            Some("MALADIE"),
            Some(Justificatif::MotTuteur),
        ),
    )
    .await
    .expect("départ");
    assert_eq!(
        (s.date, s.demi_journee, s.statut),
        (LUNDI, DemiJournee::Matin, StatutAbsence::Justifiee)
    );
    let s = signaler_depart(
        &pool,
        &m.prof,
        a(10, 5),
        &depart(
            camara,
            time!(10:05),
            Some("FAMILLE"),
            Some(Justificatif::MotTuteur),
        ),
    )
    .await
    .expect("départ");
    assert_eq!(
        s.statut,
        StatutAbsence::EnAttente,
        "l'enseignant ne tranche pas"
    );
    let s = signaler_depart(
        &pool,
        &m.prof,
        a(14, 30),
        &depart(diallo, time!(14:30), None, None),
    )
    .await
    .expect("départ");
    assert_eq!(
        (s.demi_journee, s.statut),
        (DemiJournee::ApresMidi, StatutAbsence::NonJustifiee)
    );
    assert_eq!(
        code(
            signaler_depart(
                &pool,
                &m.prof,
                a(15, 0),
                &depart(diallo, time!(15:00), None, Some(Justificatif::Autre)),
            )
            .await
        ),
        "MOTIF_REQUIS"
    );

    // Les appels du téléphone hors ligne arrivent après : les départs restent (D59).
    let b = faire_l_appel(
        &pool,
        &m.prof,
        a(8, 0),
        &appel(m.cm2a, DemiJournee::Matin, vec![]),
    )
    .await
    .expect("appel du matin");
    assert_eq!(b.retires, 0);
    let b = faire_l_appel(
        &pool,
        &m.prof,
        a(14, 0),
        &appel(m.cm2a, DemiJournee::ApresMidi, vec![]),
    )
    .await
    .expect("appel de l'après-midi");
    assert_eq!(b.retires, 0);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence WHERE type = 'depart_anticipe' AND signale_hors_appel
               AND deleted_at IS NULL"
        )
        .await,
        3
    );

    // Signalé de nouveau : la même ligne, précisée.
    let s = signaler_depart(
        &pool,
        &m.prof,
        a(15, 0),
        &depart(diallo, time!(14:45), Some("MALADIE"), None),
    )
    .await
    .expect("précisé");
    assert_eq!(s.statut, StatutAbsence::EnAttente);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM absence WHERE inscription_id = '{}' AND heure_depart = '14:45'",
                diallo.0
            )
        )
        .await,
        1
    );
    assert_eq!(compteurs(&pool, &m, diallo).await, (0, 0, 0, 1));

    // Un élève noté absent à ce moment ne « part » pas.
    rattraper(
        &pool,
        &m,
        date!(2026 - 11 - 03),
        DemiJournee::Matin,
        vec![absent(bah)],
    )
    .await;
    let mardi = Quand::Appareil {
        fait_le: datetime!(2026-11-03 10:00 UTC),
        ecart_secondes: None,
    };
    assert_eq!(
        code(
            signaler_depart(
                &pool,
                &surveillant,
                mardi,
                &depart(bah, time!(10:00), None, None)
            )
            .await
        ),
        "ELEVE_DEJA_SIGNALE"
    );
    // En appel par cours, dire quel cours l'élève quitte.
    let v = sqlx::query_scalar::<_, i64>("SELECT version FROM annee_scolaire")
        .fetch_one(&pool)
        .await
        .expect("version");
    regler_assiduite(
        &pool,
        &m.ctx,
        m.annee,
        v,
        &ReglagesAssiduite {
            mode_appel: ModeAppel::Cours,
            delai_justification_jours: 7,
            seuil_alerte_absences: None,
            afficher_absences_bulletin: false,
            transmettre_absences_transfert: true,
        },
    )
    .await
    .expect("régler");
    let mercredi = Quand::Appareil {
        fait_le: datetime!(2026-11-04 10:00 UTC),
        ecart_secondes: None,
    };
    assert_eq!(
        code(
            signaler_depart(
                &pool,
                &surveillant,
                mercredi,
                &depart(camara, time!(10:00), None, None)
            )
            .await
        ),
        "COURS_REQUIS"
    );
    let s = signaler_depart(
        &pool,
        &m.prof,
        mercredi,
        &DemandeDepart {
            attribution: Some(m.maths),
            ..depart(camara, time!(10:00), None, None)
        },
    )
    .await
    .expect("départ du cours");
    assert_eq!(s.demi_journee, DemiJournee::Matin);
    assert_eq!(
        code(
            signaler_depart(
                &pool,
                &m.prof,
                mercredi,
                &DemandeDepart {
                    attribution: Some(m.francais),
                    ..depart(diallo, time!(10:00), None, None)
                },
            )
            .await
        ),
        "PAS_SON_COURS"
    );
    // La base : seul un départ se signale hors appel.
    let e = refus(
        &pool,
        "UPDATE absence SET signale_hors_appel = true WHERE type = 'absence'",
    )
    .await;
    assert_eq!(e.famille(), Famille::Integrite);
}

// --- Compteurs et alertes ----------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn compteurs_et_alertes(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, _] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    // Lundi, en demi-journées : Bah absent matin et après-midi, Camara en retard.
    rattraper(
        &pool,
        &m,
        LUNDI,
        DemiJournee::Matin,
        vec![
            absent(bah),
            LigneAppel {
                genre: TypeAbsence::Retard,
                minutes_retard: Some(5),
                ..absent(camara)
            },
        ],
    )
    .await;
    rattraper(&pool, &m, LUNDI, DemiJournee::ApresMidi, vec![absent(bah)]).await;
    // Dès mardi, un seul appel par jour : une journée manquée vaut deux demi-journées.
    let v = sqlx::query_scalar::<_, i64>("SELECT version FROM annee_scolaire")
        .fetch_one(&pool)
        .await
        .expect("version");
    regler_assiduite(
        &pool,
        &m.ctx,
        m.annee,
        v,
        &ReglagesAssiduite {
            mode_appel: ModeAppel::Journee,
            delai_justification_jours: 400,
            seuil_alerte_absences: Some(6),
            afficher_absences_bulletin: true,
            transmettre_absences_transfert: true,
        },
    )
    .await
    .expect("régler");
    let mardi = date!(2026 - 11 - 03);
    faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Rattrapage(mardi),
        &DemandeAppel {
            moment: Some(MomentAppel::Debut),
            ..appel(m.cm2a, DemiJournee::Journee, vec![absent(bah)])
        },
    )
    .await
    .expect("mardi");
    // Mercredi : absent aussi ; le justificatif « en attente » compte encore comme non justifié.
    let mercredi = date!(2026 - 11 - 04);
    faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Rattrapage(mercredi),
        &DemandeAppel {
            moment: Some(MomentAppel::Debut),
            ..appel(m.cm2a, DemiJournee::Journee, vec![absent(bah)])
        },
    )
    .await
    .expect("mercredi");
    let l = ligne(&pool, bah, mercredi, "journee").await;
    justifier_ok(
        &pool,
        &m.ctx,
        l,
        &demande(StatutAbsence::EnAttente, Some("MALADIE"), None),
    )
    .await;
    assert_eq!(compteurs(&pool, &m, bah).await, (0, 6, 0, 0));
    assert_eq!(compteurs(&pool, &m, camara).await, (0, 0, 1, 0));

    // Le seuil d'alerte (D52) : six demi-journées non justifiées.
    let alertes = async || {
        eleves_au_dessus_du_seuil(
            &pool,
            &m.ctx,
            m.annee,
            date!(2026 - 10 - 01),
            date!(2026 - 12 - 20),
        )
        .await
        .expect("alertes")
        .into_iter()
        .map(|e| (e.nom, e.compteurs.absences_non_justifiees))
        .collect::<Vec<_>>()
    };
    assert_eq!(alertes().await, [("Bah".to_owned(), 6)]);

    // Mercredi déclaré sans cours après coup : il ne compte plus (D172) ; sous le seuil.
    declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            date_debut: mercredi,
            date_fin: mercredi,
            demi_journee: None,
            cycle: None,
            motif: MotifJourSansCours::EmpechementNaturel,
            libelle: "Inondation".into(),
        },
    )
    .await
    .expect("jour sans cours");
    assert_eq!(compteurs(&pool, &m, bah).await, (0, 4, 0, 0));
    assert!(alertes().await.is_empty());
    // Un retard n'est pas une absence ; sans seuil, pas d'alerte.
    executer(&pool, "UPDATE annee_scolaire SET seuil_alerte_absences = 1").await;
    assert_eq!(alertes().await, [("Bah".to_owned(), 4)]);
    executer(
        &pool,
        "UPDATE annee_scolaire SET seuil_alerte_absences = NULL",
    )
    .await;
    assert!(alertes().await.is_empty());
}

// --- Absences des enseignants ------------------------------------------------------------

fn absence_prof(
    jour: Date,
    demi: DemiJourneeFermee,
    genre: TypeAbsenceEnseignant,
    minutes: Option<i16>,
    motif: Option<&str>,
) -> DemandeAbsenceEnseignant {
    DemandeAbsenceEnseignant {
        date: jour,
        demi_journee: demi,
        genre,
        minutes_retard: minutes,
        motif: motif.map(str::to_owned),
        commentaire: None,
    }
}

#[sqlx::test(migrations = false)]
async fn absences_des_enseignants_par_la_direction(pool: PgPool) {
    let m = preparer(&pool).await;
    let barry = enseignant(&pool, &m.ctx, "Barry", None).await;
    let matin = DemiJourneeFermee::Matin;
    let id = signaler_absence_enseignant(
        &pool,
        &m.ctx,
        m.fiche_prof,
        &absence_prof(LUNDI, matin, TypeAbsenceEnseignant::Absence, None, None),
    )
    .await
    .expect("absence");
    // Précisé : arrivé en retard finalement — la même ligne.
    let id2 = signaler_absence_enseignant(
        &pool,
        &m.ctx,
        m.fiche_prof,
        &absence_prof(LUNDI, matin, TypeAbsenceEnseignant::Retard, Some(20), None),
    )
    .await
    .expect("retard");
    assert_eq!(id, id2);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM absence_enseignant").await,
        1
    );
    signaler_absence_enseignant(
        &pool,
        &m.ctx,
        barry,
        &absence_prof(
            LUNDI,
            DemiJourneeFermee::ApresMidi,
            TypeAbsenceEnseignant::Absence,
            None,
            Some("MALADIE"),
        ),
    )
    .await
    .expect("Barry");

    let essai = async |ctx: &Contexte, d: DemandeAbsenceEnseignant| {
        code(signaler_absence_enseignant(&pool, ctx, barry, &d).await)
    };
    assert_eq!(
        essai(
            &m.ctx,
            absence_prof(LUNDI, matin, TypeAbsenceEnseignant::Retard, None, None)
        )
        .await,
        "MINUTES_RETARD_REQUISES"
    );
    assert_eq!(
        essai(
            &m.ctx,
            absence_prof(
                date!(2027 - 08 - 01),
                matin,
                TypeAbsenceEnseignant::Absence,
                None,
                None
            )
        )
        .await,
        "HORS_ANNEE"
    );
    assert_eq!(
        essai(
            &m.prof,
            absence_prof(LUNDI, matin, TypeAbsenceEnseignant::Absence, None, None)
        )
        .await,
        "INTERDIT"
    );

    // Chacun voit les siennes ; la direction voit tout.
    let r = absences_des_enseignants(&pool, &m.prof, m.annee, Some(barry)).await;
    assert_eq!(r.expect_err("pas les siennes").famille(), Famille::Interdit);
    let siennes = absences_des_enseignants(&pool, &m.prof, m.annee, None)
        .await
        .expect("siennes");
    assert_eq!(siennes.len(), 1);
    assert_eq!(
        (
            siennes[0].enseignant,
            siennes[0].genre,
            siennes[0].minutes_retard
        ),
        (m.fiche_prof, TypeAbsenceEnseignant::Retard, Some(20))
    );
    let toutes = absences_des_enseignants(&pool, &m.ctx, m.annee, None)
        .await
        .expect("toutes");
    assert_eq!(toutes.len(), 2);
    let de_barry = toutes
        .iter()
        .find(|a| a.enseignant == barry)
        .expect("Barry");
    assert_eq!(
        de_barry.statut,
        StatutAbsence::EnAttente,
        "un motif : en attente"
    );

    // Trancher.
    let v = siennes[0].version;
    assert_eq!(
        code(
            trancher_absence_enseignant(&pool, &m.ctx, id, v, StatutAbsence::Justifiee, None, None)
                .await
        ),
        "MOTIF_REQUIS"
    );
    let v = trancher_absence_enseignant(
        &pool,
        &m.ctx,
        id,
        v,
        StatutAbsence::Justifiee,
        Some("CONVOCATION"),
        Some("Réunion à l'inspection".into()),
    )
    .await
    .expect("trancher");
    assert_eq!(
        code(
            trancher_absence_enseignant(
                &pool,
                &m.ctx,
                id,
                v - 1,
                StatutAbsence::Refusee,
                None,
                None
            )
            .await
        ),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(
            trancher_absence_enseignant(
                &pool,
                &m.ctx,
                id,
                v,
                StatutAbsence::NonJustifiee,
                None,
                None
            )
            .await
        ),
        "ABSENCE_DEJA_DECIDEE"
    );
    // Signalée de nouveau, elle garde sa décision.
    signaler_absence_enseignant(
        &pool,
        &m.ctx,
        m.fiche_prof,
        &absence_prof(LUNDI, matin, TypeAbsenceEnseignant::Absence, None, None),
    )
    .await
    .expect("précisée");
    let e = refus(&pool, "UPDATE absence_enseignant SET statut = 'non_justifiee', decidee_par = NULL, decidee_le = NULL").await;
    assert_eq!(e.code(), "ABSENCE_DEJA_DECIDEE");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM absence_enseignant
                  WHERE statut = 'justifiee' AND decidee_par = '{}' AND decidee_le IS NOT NULL",
                m.ctx.utilisateur_id.0
            )
        )
        .await,
        1
    );
    let r = absences_des_enseignants(&pool, &m.prof, m.annee, None).await;
    assert_eq!(r.expect("siennes").len(), 1);
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    let r = absences_des_enseignants(&pool, &secretaire, m.annee, None).await;
    assert_eq!(r.expect_err("sans fiche").famille(), Famille::Interdit);
}

// --- Concurrence -------------------------------------------------------------------------

/// Deux surveillants tranchent la même absence en même temps : une seule décision passe.
#[sqlx::test(migrations = false)]
async fn deux_decisions_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    delai(&pool, 400).await;
    for tour in 0..5u8 {
        let jour = date!(2026 - 11 - 02).replace_day(2 + tour).expect("jour");
        rattraper(&pool, &m, jour, DemiJournee::Matin, vec![absent(bah)]).await;
        let l = ligne(&pool, bah, jour, "matin").await;
        let refusee = demande(StatutAbsence::Refusee, None, None);
        let accepte = certificat();
        let (x, y) = tokio::join!(
            justifier(&pool, &m.ctx, l.0, l.1, &accepte),
            justifier(&pool, &surveillant, l.0, l.1, &refusee)
        );
        let ok = [x.is_ok(), y.is_ok()].iter().filter(|v| **v).count();
        assert_eq!(ok, 1, "tour {tour}");
        let perdant = if x.is_ok() { y } else { x };
        assert_eq!(code(perdant), "MODIFIEE_ENTRE_TEMPS", "tour {tour}");
        assert_eq!(
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM absence WHERE date = '{jour}' AND version = {}",
                    l.1 + 1
                )
            )
            .await,
            1,
            "tour {tour}"
        );
    }
}

/// Un départ signalé pendant que l'appel du même moment arrive : toujours une seule ligne
/// pour l'élève, cohérente.
#[sqlx::test(migrations = false)]
async fn depart_et_appel_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    for tour in 0..5u8 {
        let jour = date!(2026 - 11 - 02).replace_day(2 + tour).expect("jour");
        let q = Quand::Appareil {
            fait_le: jour.with_hms(10, 0, 0).expect("heure").assume_utc(),
            ecart_secondes: None,
        };
        let un = appel(m.cm2a, DemiJournee::Matin, vec![absent(bah)]);
        let deux = depart(bah, time!(10:00), None, None);
        let (x, y) = tokio::join!(
            faire_l_appel(&pool, &m.ctx, q, &un),
            signaler_depart(&pool, &surveillant, q, &deux)
        );
        x.expect("l'appel passe toujours");
        if let Err(e) = y {
            assert_eq!(e.code(), "ELEVE_DEJA_SIGNALE", "tour {tour}");
        }
        assert_eq!(
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM absence
                      WHERE date = '{jour}' AND deleted_at IS NULL AND type = 'absence'
                        AND NOT signale_hors_appel"
                )
            )
            .await,
            1,
            "tour {tour}"
        );
        assert_eq!(
            compter(
                &pool,
                &format!("SELECT count(*) FROM absence WHERE date = '{jour}'")
            )
            .await,
            1,
            "tour {tour}"
        );
    }
}
