//! D-121 : les notes du carnet disent exactement ce que dit « Saisir des notes » au bureau, pour
//! chaque cours, chaque évaluation et chaque élève ; et un téléphone ne reçoit que les cours de la
//! personne, aux périodes encore ouvertes.

mod commun;

use coeur::acces::{CibleAffectation, affecter};
use coeur::annee::classes::attribuer;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::dispenses::{DemandeDispense, accorder_dispense};
use coeur::assiduite::justification::{DemandeJustification, justifier};
use coeur::contexte::Contexte;
use coeur::evaluation::notes::saisir_notes;
use coeur::evaluation::periodes::{cloturer_periode, rouvrir_periode};
use coeur::evaluation::{creer_evaluation, creer_evaluation_identifiee};
use coeur::examens::blancs::{
    DemandeEpreuve, DemandeSession, ajouter_epreuve, creer_session, lancer_session, publier_session,
};
use coeur::scolarite::changement::changer_de_classe;
use coeur::vues::carnet::carnet;
use coeur::vues::{LigneDeNotes, carnet::Carnet, cours_a_noter, feuille_de_notes, notes_du_cours};
use commun::notes::{
    Monde, demande, eleve, enseignant, evaluation, notee, noter, preparer, statut,
};
use commun::{executer, membre};
use domaine::enums::{DemiJournee, Justificatif, StatutAbsence, StatutNote, TypeAbsence};
use domaine::id::{
    AbsenceId, AttributionId, EnseignantId, EvaluationId, InscriptionId, ProgrammeId,
    SessionExamenBlancId,
};
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

const JEUDI: Date = date!(2026 - 11 - 12);

/// Une ligne de la feuille : l'élève, sa note, sa version, et s'il peut être justifié ou dispensé.
type Ligne = (
    InscriptionId,
    String,
    StatutNote,
    Option<String>,
    Option<i64>,
    bool,
    bool,
);

/// Ce que le téléphone montre d'une évaluation ce jour-là : les élèves qui étaient dans la classe,
/// et ceux qui ont une note. Le même tri se fait dans `telephone/lib/modele.dart`.
fn lignes(
    c: &Carnet,
    classe: Uuid,
    matiere: Uuid,
    jour: Date,
    e: Option<EvaluationId>,
) -> Vec<Ligne> {
    let n = c.notes.as_ref().expect("notes");
    let evaluation = n
        .cours
        .iter()
        .flat_map(|c| &c.evaluations)
        .chain(&n.examens)
        .find(|x| Some(x.evaluation) == e);
    let eleves = &n
        .classes
        .iter()
        .find(|k| k.classe.0 == classe)
        .expect("classe")
        .eleves;
    eleves
        .iter()
        .filter_map(|i| {
            let note =
                evaluation.and_then(|e| e.notes.iter().find(|n| n.inscription == i.inscription));
            let la = i.du <= jour && i.au.is_none_or(|au| au >= jour);
            (la || note.is_some()).then(|| {
                (
                    i.inscription,
                    i.nom.clone(),
                    note.map_or(StatutNote::NonSaisie, |n| n.statut),
                    note.and_then(|n| n.valeur.clone()),
                    note.map(|n| n.version),
                    i.justifie.contains(&jour),
                    i.dispenses
                        .iter()
                        .any(|d| d.matiere == matiere && d.du <= jour && jour <= d.au),
                )
            })
        })
        .collect()
}

fn du_bureau(l: &[LigneDeNotes]) -> Vec<Ligne> {
    l.iter()
        .map(|l| {
            (
                l.inscription,
                l.nom_affiche.clone(),
                l.statut,
                l.valeur.clone(),
                l.version,
                l.peut_justifier,
                l.peut_dispenser,
            )
        })
        .collect()
}

/// Le carnet, comparé à l'écran du bureau pour la même personne. Rend les feuilles comparées.
async fn comparer(pool: &PgPool, ctx: &Contexte, le: Date) -> usize {
    let c = carnet(pool, ctx, le).await.expect("carnet");
    let n = c.notes.clone().expect("notes");
    let b = cours_a_noter(pool, ctx, le).await.expect("bureau");
    assert_eq!(n.resume, b.resume);
    assert_eq!(
        n.cours
            .iter()
            .map(|c| (
                c.attribution,
                c.classe,
                c.nom.clone(),
                c.phrase.clone(),
                c.a_jour
            ))
            .collect::<Vec<_>>(),
        b.lignes
            .iter()
            .map(|l| {
                let a_jour = l.notes_a_saisir == 0;
                (
                    l.attribution,
                    l.classe,
                    l.matiere.clone(),
                    l.phrase.clone(),
                    a_jour,
                )
            })
            .collect::<Vec<_>>()
    );
    assert_eq!(
        n.examens
            .iter()
            .map(|e| (e.evaluation, e.titre.clone(), e.compte.clone(), e.complete))
            .collect::<Vec<_>>(),
        b.examens
            .iter()
            .map(|e| (e.evaluation, e.titre.clone(), e.compte.clone(), e.complete))
            .collect::<Vec<_>>()
    );
    let mut comparees = 0;
    for cours in &n.cours {
        let d = notes_du_cours(pool, ctx, cours.attribution, le)
            .await
            .expect("cours");
        let ouvertes: Vec<_> = d
            .evaluations
            .iter()
            .filter(|e| e.fermee != Some("période clôturée"))
            .collect();
        assert_eq!(
            cours
                .evaluations
                .iter()
                .map(|e| (e.evaluation, e.compte.clone(), e.complete))
                .collect::<Vec<_>>(),
            ouvertes
                .iter()
                .map(|e| (e.evaluation, e.compte.clone(), e.complete))
                .collect::<Vec<_>>(),
            "{}",
            d.titre
        );
        assert_eq!(cours.closes.is_some(), ouvertes.len() < d.evaluations.len());
        assert_eq!(cours.types, d.types);
        assert_eq!(
            cours
                .periodes
                .iter()
                .map(|p| (p.libelle.clone(), p.du, p.au, p.dates.clone()))
                .collect::<Vec<_>>(),
            d.periodes
                .iter()
                .filter(|p| p.ouverte)
                .map(|p| (p.libelle.clone(), p.du, p.au, p.dates.clone()))
                .collect::<Vec<_>>()
        );
        assert_eq!(cours.note_sur, d.note_sur_proposee);
    }
    for e in n
        .cours
        .iter()
        .flat_map(|c| &c.evaluations)
        .chain(&n.examens)
    {
        let f = feuille_de_notes(pool, ctx, e.evaluation)
            .await
            .expect("feuille");
        assert_eq!(
            (
                &e.titre,
                &e.type_evaluation,
                &e.periode,
                &e.libelle,
                &e.note_sur
            ),
            (
                &f.titre,
                &f.type_evaluation,
                &f.periode,
                &f.libelle,
                &f.note_sur
            )
        );
        assert_eq!(
            (e.compte_dans_moyenne, &e.fermee),
            (f.compte_dans_moyenne, &f.fermee)
        );
        assert_eq!(
            lignes(&c, e.classe.0, e.matiere, e.date, Some(e.evaluation)),
            du_bureau(&f.lignes),
            "{} {}",
            e.titre,
            e.date
        );
        comparees += 1;
    }
    comparees
}

/// Le CM2 B : les maths à Sylla, le français à Touré.
async fn completer_cm2b(pool: &PgPool, m: &Monde) -> (AttributionId, EnseignantId) {
    let toure: Uuid = sqlx::query_scalar("SELECT id FROM enseignant WHERE nom = 'Touré'")
        .fetch_one(pool)
        .await
        .expect("Touré");
    let mut attributions = Vec::new();
    for (code, qui) in [("FR", EnseignantId(toure)), ("MATH", m.fiche_prof)] {
        let programme: Uuid = sqlx::query_scalar(
            "SELECT g.id FROM programme g JOIN matiere x ON x.id = g.matiere_id WHERE x.code = $1",
        )
        .bind(code)
        .fetch_one(pool)
        .await
        .expect("programme");
        attributions.push(
            attribuer(pool, &m.ctx, m.cm2b, ProgrammeId(programme), qui)
                .await
                .expect("attribuer"),
        );
    }
    (attributions[1], EnseignantId(toure))
}

async fn blanc(
    pool: &PgPool,
    m: &Monde,
    libelle: &str,
    matiere: &str,
    jour: Date,
    correcteur: Option<EnseignantId>,
) -> SessionExamenBlancId {
    let s = creer_session(
        pool,
        &m.ctx,
        &DemandeSession {
            annee: m.annee,
            libelle: libelle.into(),
            niveau: "CM2".into(),
            serie: None,
            date_debut: jour,
            date_fin: jour,
            compte_dans_moyennes: false,
        },
    )
    .await
    .expect("session");
    ajouter_epreuve(
        pool,
        &m.ctx,
        s,
        &DemandeEpreuve {
            matiere: matiere.into(),
            coefficient: None,
            date: jour,
            heure_debut: None,
            heure_fin: None,
            note_sur: None,
            correcteur,
        },
    )
    .await
    .expect("épreuve");
    lancer_session(pool, &m.ctx, s, version(pool, s).await)
        .await
        .expect("lancer");
    s
}

async fn version(pool: &PgPool, s: SessionExamenBlancId) -> i64 {
    sqlx::query_scalar("SELECT version FROM session_examen_blanc WHERE id = $1")
        .bind(s.0)
        .fetch_one(pool)
        .await
        .expect("version")
}

/// Absent ce jour-là, et justifié.
async fn justifier_ce_jour(pool: &PgPool, m: &Monde, i: InscriptionId, jour: Date) {
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(jour),
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: i,
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    let (id, v): (Uuid, i64) =
        sqlx::query_as("SELECT id, version FROM absence WHERE inscription_id = $1 AND date = $2")
            .bind(i.0)
            .bind(jour)
            .fetch_one(pool)
            .await
            .expect("absence");
    let d = DemandeJustification {
        statut: StatutAbsence::Justifiee,
        motif: Some("maladie".into()),
        justificatif: Some(Justificatif::CertificatMedical),
        commentaire: None,
    };
    justifier(pool, &m.ctx, AbsenceId(id), v, &d)
        .await
        .expect("justifier");
}

/// Deux classes, des notes de toutes sortes, un élève arrivé, un élève passé d'une classe à
/// l'autre, une absence justifiée, une exclusion, une dispense, trois examens blancs ; puis les
/// résultats publiés, la période clôturée, et rouverte pour une classe.
#[sqlx::test(migrations = false)]
async fn les_notes_du_carnet_disent_ce_que_dit_le_bureau(pool: PgPool) {
    let m = preparer(&pool).await;
    let (maths_b, toure) = completer_cm2b(&pool, &m).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let sow = eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    sqlx::query("UPDATE inscription SET date_entree = '2026-11-05' WHERE id = $1")
        .bind(sow.0)
        .execute(&pool)
        .await
        .expect("arrivée");
    justifier_ce_jour(&pool, &m, bah, date!(2026 - 11 - 02)).await;
    justifier_ce_jour(&pool, &m, camara, date!(2026 - 11 - 03)).await;
    accorder_dispense(
        &pool,
        &m.ctx,
        &DemandeDispense {
            inscription: bah,
            matiere: "MATH".into(),
            date_debut: date!(2026 - 11 - 09),
            date_fin: date!(2026 - 11 - 20),
            motif: "Opération des yeux".into(),
            justificatif: Justificatif::CertificatMedical,
        },
    )
    .await
    .expect("dispense");

    let octobre = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 20)).await;
    noter(
        &pool,
        &m.prof,
        octobre,
        &[notee(bah, "12,5"), notee(camara, "9"), notee(diallo, "20")],
    )
    .await;
    let lundi = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 02)).await;
    noter(
        &pool,
        &m.prof,
        lundi,
        &[
            statut(bah, StatutNote::AbsentJustifie),
            statut(diallo, StatutNote::Absent),
        ],
    )
    .await;
    let compo = creer_evaluation(
        &pool,
        &m.prof,
        &demande(m.maths, "COMPO", "Composition", date!(2026 - 11 - 10), "10"),
    )
    .await
    .expect("compo");
    noter(&pool, &m.prof, compo, &[statut(bah, StatutNote::Dispense)]).await;
    evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 25)).await; // à venir
    evaluation(&pool, &m.prof, maths_b, "DEVOIR", date!(2026 - 11 - 03)).await; // avant Sow
    evaluation(&pool, &m.prof, maths_b, "DEVOIR", date!(2026 - 11 - 11)).await;
    evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 04)).await; // pas à lui
    blanc(
        &pool,
        &m,
        "Blanc de français",
        "FR",
        date!(2026 - 11 - 06),
        Some(m.fiche_prof),
    )
    .await;
    let sien = blanc(&pool, &m, "Blanc n°1", "MATH", date!(2026 - 11 - 05), None).await;
    blanc(
        &pool,
        &m,
        "Blanc n°2",
        "MATH",
        date!(2026 - 11 - 09),
        Some(toure),
    )
    .await;
    // Camara a des notes : en CM2 B, il reçoit une seconde inscription.
    let c = changer_de_classe(&pool, &m.ctx, camara, m.cm2b, date!(2026 - 11 - 11))
        .await
        .expect("changer");
    assert!(c.nouvelle_inscription);

    assert_eq!(comparer(&pool, &m.prof, JEUDI).await, 12);
    let n = carnet(&pool, &m.prof, JEUDI)
        .await
        .expect("carnet")
        .notes
        .expect("notes");
    assert_eq!(n.cours.len(), 2);
    assert_eq!(
        n.examens.len(),
        2,
        "le français des deux classes, qu'il n'enseigne pas"
    );
    let lus = |n: &coeur::vues::carnet::Carnet| {
        let n = n.notes.clone().expect("notes");
        n.cours[0]
            .evaluations
            .iter()
            .filter_map(|e| e.fermee.clone())
            .collect::<Vec<_>>()
    };
    let c = carnet(&pool, &m.prof, JEUDI).await.expect("carnet");
    assert_eq!(
        lus(&c),
        ["Fanta Touré corrige cette épreuve. La feuille se lit seulement."]
    );

    publier_session(&pool, &m.ctx, sien, version(&pool, sien).await)
        .await
        .expect("publier");
    comparer(&pool, &m.prof, JEUDI).await;
    let c = carnet(&pool, &m.prof, JEUDI).await.expect("carnet");
    assert!(
        lus(&c).iter().any(|f| f.starts_with("Résultats publiés")),
        "{:?}",
        lus(&c)
    );

    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôturer");
    assert_eq!(
        comparer(&pool, &m.prof, JEUDI).await,
        0,
        "rien d'une période close"
    );
    let c = carnet(&pool, &m.prof, JEUDI)
        .await
        .expect("carnet")
        .notes
        .expect("notes");
    assert_eq!(
        c.cours[0].closes.as_deref(),
        Some("Période clôturée (1er trimestre) : ses évaluations se lisent au bureau.")
    );
    assert_eq!(c.cours[0].periodes.len(), 1, "le trimestre 2, à venir");
    rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Une note oubliée")
        .await
        .expect("rouvrir");
    assert_eq!(
        comparer(&pool, &m.prof, JEUDI).await,
        6,
        "celles du CM2 A, et pas du CM2 B"
    );
}

/// Une exclusion excuse l'absence à un devoir si l'école en a décidé ainsi, et pas autrement : la
/// même règle que la feuille du bureau, le jour même et pas le lendemain de la fin.
#[sqlx::test(migrations = false)]
async fn un_exclu_n_est_excuse_que_si_l_ecole_le_veut(pool: PgPool) {
    use coeur::discipline::sanctions::{DemandeSanction, Information, prononcer_sanction};
    let m = preparer(&pool).await;
    coeur::discipline::adopter_types_proposes(&pool, &m.ctx)
        .await
        .expect("types");
    let diallo = m.eleves[2];
    prononcer_sanction(
        &pool,
        &m.ctx,
        &DemandeSanction {
            inscription: diallo,
            type_sanction: "EXCL_3J".into(),
            incident: None,
            motif: "Comportement en classe".into(),
            date_decision: Some(date!(2026 - 11 - 04)),
            date_debut: Some(date!(2026 - 11 - 05)),
            date_fin: Some(date!(2026 - 11 - 06)),
            tuteur_informe: Some(Information {
                le: time::macros::datetime!(2026-11-04 16:00 UTC),
                moyen: domaine::enums::MoyenInformation::Convocation,
            }),
            conseil: None,
        },
    )
    .await
    .expect("exclusion");
    for jour in [5, 6, 7] {
        let jour = Date::from_calendar_date(2026, time::Month::November, jour).expect("jour");
        evaluation(&pool, &m.prof, m.maths, "DEVOIR", jour).await;
    }
    for (regle, excuse) in [
        ("exclue", vec![date!(2026 - 11 - 05), date!(2026 - 11 - 06)]),
        ("absent", vec![]),
    ] {
        executer(
            &pool,
            &format!("UPDATE annee_scolaire SET evaluation_pendant_exclusion = '{regle}'"),
        )
        .await;
        assert_eq!(comparer(&pool, &m.prof, JEUDI).await, 3, "{regle}");
        let c = carnet(&pool, &m.prof, JEUDI).await.expect("carnet");
        let eleves = &c.notes.as_ref().expect("notes").classes[0].eleves;
        let lui = eleves
            .iter()
            .find(|e| e.inscription == diallo)
            .expect("lui");
        assert_eq!(lui.justifie, excuse, "{regle}");
    }
}

/// Chaque élève, chaque jour et chaque choix que le carnet propose pour une **nouvelle**
/// évaluation est accepté par le moteur, et il n'en manque aucun.
#[sqlx::test(migrations = false)]
async fn une_nouvelle_evaluation_propose_ce_que_le_moteur_accepte(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    justifier_ce_jour(&pool, &m, bah, date!(2026 - 11 - 02)).await;
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET date_entree = '2026-11-03' WHERE id = '{}'",
            camara.0
        ),
    )
    .await;
    accorder_dispense(
        &pool,
        &m.ctx,
        &DemandeDispense {
            inscription: diallo,
            matiere: "MATH".into(),
            date_debut: date!(2026 - 11 - 03),
            date_fin: date!(2026 - 11 - 04),
            motif: "Opération des yeux".into(),
            justificatif: Justificatif::CertificatMedical,
        },
    )
    .await
    .expect("dispense");
    let c = carnet(&pool, &m.prof, JEUDI).await.expect("carnet");
    let cours = c.notes.clone().expect("notes").cours.remove(0);
    assert_eq!(
        cours
            .types
            .iter()
            .map(|t| t.code.as_str())
            .collect::<Vec<_>>(),
        ["DEVOIR", "COMPO"]
    );
    let mut essayes = 0;
    for jour in [2, 3, 4, 5].map(|n| date!(2026 - 11 - 01).replace_day(n).expect("jour")) {
        for t in &cours.types {
            let e = creer_evaluation_identifiee(
                &pool,
                &m.prof,
                EvaluationId(Uuid::now_v7()),
                &demande(
                    cours.attribution,
                    &t.code,
                    &t.libelle,
                    jour,
                    &cours.note_sur,
                ),
            )
            .await
            .expect("création");
            let l = lignes(&c, cours.classe.0, cours.matiere, jour, None);
            let b = feuille_de_notes(&pool, &m.prof, e).await.expect("feuille");
            assert_eq!(l, du_bureau(&b.lignes), "{jour}");
            for (i, _, _, _, _, justifie, dispense) in &l {
                for (s, permis) in [
                    (StatutNote::Absent, true),
                    (StatutNote::AbsentJustifie, *justifie),
                    (StatutNote::Dispense, *dispense),
                ] {
                    let r = saisir_notes(&pool, &m.prof, e, &[statut(*i, s)])
                        .await
                        .expect("saisie");
                    assert_eq!(r.refus.is_empty(), permis, "{jour} {s:?} {:?}", r.refus);
                    if permis {
                        executer(
                            &pool,
                            "UPDATE note SET deleted_at = now() WHERE deleted_at IS NULL",
                        )
                        .await;
                    }
                    essayes += 1;
                }
            }
        }
    }
    assert!(essayes > 60, "{essayes}");
}

/// Qui reçoit des notes : l'enseignant, les siennes ; la direction qui n'enseigne pas, aucune ;
/// qui enseigne aussi, ses cours seulement ; et rien de ce qui ne sert pas.
#[sqlx::test(migrations = false)]
async fn chacun_ne_recoit_que_ses_cours(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 02)).await;
    noter(&pool, &m.ctx, e, &[notee(m.eleves[0], "17,25")]).await;
    executer(&pool, "UPDATE evaluation SET libelle = 'Dictée'").await;

    assert!(
        carnet(&pool, &m.ctx, JEUDI)
            .await
            .expect("carnet")
            .notes
            .is_none()
    );
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;
    assert!(
        carnet(&pool, &comptable, JEUDI)
            .await
            .expect("carnet")
            .notes
            .is_none()
    );
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    assert!(
        carnet(&pool, &surveillant, JEUDI)
            .await
            .expect("carnet")
            .notes
            .is_none()
    );

    let neuf = membre(&pool, &m.ctx, "622000999", "enseignant").await;
    let n = carnet(&pool, &neuf, JEUDI)
        .await
        .expect("carnet")
        .notes
        .expect("notes");
    assert!(n.cours.is_empty() && n.classes.is_empty());
    assert!(
        n.resume.contains("la direction les attribue"),
        "{}",
        n.resume
    );

    let json =
        serde_json::to_string(&carnet(&pool, &m.prof, JEUDI).await.expect("carnet")).expect("json");
    for mot in [
        "Dictée",
        "17,25",
        "tuteur",
        "telephone",
        "ecole_id",
        "Opération",
        "moyenne\"",
        "622000111",
    ] {
        assert!(!json.contains(mot), "{mot}");
    }

    // Le censeur enseigne aussi le français du CM2 A : ce cours-là, et pas les maths.
    let censeur = membre(&pool, &m.ctx, "622000666", "censeur").await;
    affecter(
        &pool,
        &m.ctx,
        censeur.utilisateur_id,
        &CibleAffectation::Role("enseignant".into()),
    )
    .await
    .expect("enseignant aussi");
    let fiche = enseignant(&pool, &m.ctx, "Camara", Some(censeur.utilisateur_id)).await;
    executer(
        &pool,
        &format!(
            "UPDATE attribution SET enseignant_id = '{}' WHERE id = '{}'",
            fiche.0, m.francais.0
        ),
    )
    .await;
    let n = carnet(&pool, &censeur, JEUDI)
        .await
        .expect("carnet")
        .notes
        .expect("notes");
    assert_eq!(
        n.cours.iter().map(|c| c.nom.as_str()).collect::<Vec<_>>(),
        ["Français"]
    );
    assert_eq!(n.cours[0].evaluations[0].libelle.as_deref(), Some("Dictée"));
    assert_eq!(
        n.cours[0].evaluations[0].notes[0].valeur.as_deref(),
        Some("17,25")
    );

    // Une épreuve d'examen blanc à corriger, puis le droit de corriger retiré : elle ne part plus.
    completer_cm2b(&pool, &m).await;
    let jour = date!(2026 - 11 - 06);
    blanc(&pool, &m, "Blanc", "FR", jour, Some(m.fiche_prof)).await;
    let examens = async || {
        let c = carnet(&pool, &m.prof, JEUDI).await.expect("carnet");
        c.notes.expect("notes").examens.len()
    };
    assert_eq!(examens().await, 1, "le CM2 B n'a pas d'élève");
    executer(
        &pool,
        "UPDATE role_permission SET deleted_at = now() WHERE permission_id IN
           (SELECT id FROM permission WHERE code = 'examen_blanc.noter_siennes')",
    )
    .await;
    assert_eq!(examens().await, 0);

    // Le droit de noter retiré à l'école : plus de notes ; l'appel reste.
    executer(
        &pool,
        "UPDATE role_permission SET deleted_at = now() WHERE permission_id IN
           (SELECT id FROM permission WHERE code = 'evaluation.gerer_siennes')",
    )
    .await;
    let c = carnet(&pool, &m.prof, JEUDI).await.expect("carnet");
    assert!(c.notes.is_none() && c.rien.is_none() && !c.jours.is_empty());
}
