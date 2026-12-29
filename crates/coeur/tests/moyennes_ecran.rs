//! Phase 10, B26 (D-085) : « Moyennes de la classe » — provisoires, puis celles des bulletins.

mod commun;

use coeur::contexte::Contexte;
use coeur::evaluation::periodes::{cloturer_periode, rouvrir_periode};
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::eleves::quitter;
use coeur::vues::moyennes::{
    DemandeMoyennes, EcranMoyennes, GroupeMoyennes, LigneMoyenne, OrdreMoyennes, ecran_moyennes,
};
use commun::notes::{Monde, code, evaluation, notee, noter, preparer, statut};
use commun::{executer, membre};
use domaine::enums::{StatutInscription, StatutNote};
use domaine::id::ClasseId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const VACANCES: Date = date!(2026 - 12 - 27);

async fn voir(pool: &PgPool, ctx: &Contexte, d: DemandeMoyennes, le: Date) -> EcranMoyennes {
    ecran_moyennes(pool, ctx, &d, le).await.expect("écran")
}

fn classe(c: ClasseId) -> DemandeMoyennes {
    DemandeMoyennes {
        classe: Some(c),
        ..Default::default()
    }
}

fn nombres(e: &EcranMoyennes) -> Vec<&str> {
    e.cartes.iter().map(|c| c.nombre.as_str()).collect()
}

fn de<'a>(e: &'a EcranMoyennes, nom: &str) -> &'a LigneMoyenne {
    e.lignes
        .iter()
        .find(|l| l.nom_affiche.starts_with(nom))
        .expect("élève")
}

/// Les notes de `moyennes_provisoires_calculees_a_la_main` : Bah 11, Camara 10,67, Diallo rien.
async fn des_notes(pool: &PgPool, m: &Monde) {
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let ctx = &m.ctx;
    let m1 = evaluation(pool, ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    let m2 = evaluation(pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 15)).await;
    let m3 = evaluation(pool, ctx, m.maths, "COMPO", date!(2026 - 12 - 10)).await;
    let f1 = evaluation(pool, ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    noter(pool, ctx, m1, &[notee(a, "14"), notee(b, "16")]).await;
    noter(pool, ctx, m2, &[notee(a, "10")]).await;
    noter(pool, ctx, m3, &[notee(a, "9")]).await;
    let absent = statut(b, StatutNote::Absent);
    noter(pool, ctx, f1, &[notee(a, "13"), absent]).await;
}

#[sqlx::test(migrations = false)]
async fn provisoires_et_ce_qui_manque(pool: PgPool) {
    let m = preparer(&pool).await;
    // Rien encore : les matières le disent, sans erreur.
    let e = voir(&pool, &m.ctx, classe(m.cm2a), date!(2026 - 10 - 02)).await;
    assert!(
        e.resume.ends_with("aucune moyenne pour l'instant"),
        "{}",
        e.resume
    );
    assert_eq!(e.reperes, None);
    assert_eq!(
        e.matieres[0].etat.as_deref(),
        Some("Pas encore d'évaluation")
    );
    assert_eq!(e.matieres[0].part, None);
    assert_eq!(e.cartes[0].detail, "dont 3 sans moyenne");

    des_notes(&pool, &m).await;
    // En vacances : la période qui vient de finir s'ouvre d'elle-même.
    let e = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    assert_eq!(e.periode, Some(m.t1));
    assert!(!e.definitives);
    assert!(
        e.resume.contains("CM2 A") && e.resume.ends_with("10,83 sur 20"),
        "{}",
        e.resume
    );
    // La barre de chaque matière est sa moyenne sur le barème (D-104).
    for x in &e.matieres {
        let sur_vingt = x.moyenne.as_ref().map(|t| t.replace(',', "."));
        let part = sur_vingt.map(|t| (t.parse::<f64>().expect("moyenne") * 5.0) as u8);
        assert_eq!(x.part, part, "{}", x.libelle);
    }
    assert!(e.matieres.iter().any(|x| x.part.is_some()));
    let r = e.reperes.as_ref().expect("repères");
    assert_eq!(
        (r.plus_haute.as_str(), r.plus_basse.as_str()),
        ("11,00", "10,67")
    );
    assert_eq!(nombres(&e), ["3", "2", "0", "2"]);
    let noms: Vec<&str> = e.lignes.iter().map(|l| l.nom_affiche.as_str()).collect();
    assert_eq!(noms, ["BAH Aïssatou", "CAMARA Aïssatou", "DIALLO Aïssatou"]);
    let bah = &e.lignes[0];
    assert_eq!(bah.rang.as_deref(), Some("1re"));
    assert_eq!(bah.moyenne.as_deref(), Some("11,00"));
    assert_eq!(
        (bah.mention.as_deref(), bah.manque.as_deref()),
        (Some("Passable"), None)
    );
    let camara = &e.lignes[1];
    assert_eq!(camara.manque.as_deref(), Some("2 notes manquent"));
    let maths = camara
        .matieres
        .iter()
        .find(|x| x.coefficient == "Coefficient 4")
        .expect("maths");
    assert_eq!(
        (maths.moyenne.as_deref(), maths.rang.as_deref()),
        (Some("16,00"), Some("1re"))
    );
    assert!(
        maths
            .manque
            .as_deref()
            .expect("manque")
            .starts_with("2 notes manquent : Devoir du 15/11/2026, ")
    );
    let diallo = &e.lignes[2];
    assert_eq!(
        (diallo.rang.as_deref(), diallo.moyenne.as_deref()),
        (None, None)
    );
    // Les matières de la classe : cinq notes de maths manquent, une de français.
    let etat = |c: &str| {
        e.matieres
            .iter()
            .find(|x| x.coefficient == c)
            .and_then(|x| x.etat.clone())
            .expect("état")
    };
    assert!(
        etat("Coefficient 4").starts_with(
            "5 notes manquent : Devoir du 15/10/2026, Devoir du 15/11/2026 et 1 autre"
        )
    );
    assert_eq!(
        etat("Coefficient 2"),
        "1 note manque : Devoir du 20/11/2026"
    );
    // Une évaluation à venir n'est pas « manquante ».
    let e = voir(&pool, &m.ctx, classe(m.cm2a), date!(2026 - 11 - 16)).await;
    assert_eq!(de(&e, "CAMARA").manque.as_deref(), Some("1 note manque"));

    // Filtres, recherche, ordre.
    let d = |groupe, texte: &str| DemandeMoyennes {
        groupe: Some(groupe),
        texte: Some(texte.into()),
        ordre: Some(OrdreMoyennes::Nom),
        ..classe(m.cm2a)
    };
    let e = voir(&pool, &m.ctx, d(GroupeMoyennes::ACompleter, ""), VACANCES).await;
    assert_eq!((e.lignes.len(), e.filtre), (2, true));
    let e = voir(&pool, &m.ctx, d(GroupeMoyennes::Tous, "diallo"), VACANCES).await;
    assert_eq!(e.lignes.len(), 1);
    let e = voir(&pool, &m.ctx, d(GroupeMoyennes::EnDessous, ""), VACANCES).await;
    assert_eq!(e.vide.as_deref(), Some("Aucun élève sous la moyenne."));
    // Ex æquo (D44) : le rang partagé se dit, et le suivant est sauté.
    let f = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2027 - 01 - 12)).await;
    let notes = [
        notee(m.eleves[0], "9"),
        notee(m.eleves[1], "9"),
        notee(m.eleves[2], "8"),
    ];
    noter(&pool, &m.ctx, f, &notes).await;
    let e = voir(&pool, &m.ctx, classe(m.cm2a), date!(2027 - 01 - 15)).await;
    let rangs: Vec<_> = e
        .lignes
        .iter()
        .map(|l| l.rang.as_deref().expect("rang"))
        .collect();
    assert_eq!(rangs, ["1re ex æquo", "1re ex æquo", "3e"]);
    assert_eq!(nombres(&e), ["3", "0", "3", "0"]);
}

/// D-022 point 5 : l'enseignant, ses classes seulement ; « Saisir », sa matière seulement.
#[sqlx::test(migrations = false)]
async fn chacun_ses_classes(pool: PgPool) {
    let m = preparer(&pool).await;
    des_notes(&pool, &m).await;
    let e = voir(&pool, &m.prof, DemandeMoyennes::default(), VACANCES).await;
    assert_eq!(e.classes.len(), 1);
    assert_eq!(e.classe, Some(m.cm2a));
    let saisir: Vec<_> = e.matieres.iter().filter_map(|x| x.saisir).collect();
    assert_eq!(saisir, [m.maths], "pas le français d'un collègue");
    // Demander une autre classe ne l'ouvre pas.
    let e = voir(&pool, &m.prof, classe(m.cm2b), VACANCES).await;
    assert_eq!(e.classe, Some(m.cm2a));
    // Titulaire de CM2 B sans y enseigner : il la lit.
    executer(
        &pool,
        &format!(
            "UPDATE classe SET titulaire_id = '{}' WHERE id = '{}'",
            m.fiche_prof.0, m.cm2b.0
        ),
    )
    .await;
    let e = voir(&pool, &m.prof, classe(m.cm2b), VACANCES).await;
    assert_eq!((e.classe, e.classes.len()), (Some(m.cm2b), 2));
    assert_eq!(e.vide.as_deref(), Some("Aucun élève dans cette classe."));

    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let e = voir(&pool, &censeur, DemandeMoyennes::default(), VACANCES).await;
    assert_eq!(e.classes.len(), 2);
    assert_eq!(e.matieres.iter().filter(|x| x.saisir.is_some()).count(), 2);
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;
    let r = ecran_moyennes(&pool, &comptable, &classe(m.cm2a), VACANCES).await;
    assert_eq!(code(r), "INTERDIT");
}

/// D43 : clôturée, l'écran lit les bulletins et ne recalcule rien ; rouverte, il recalcule.
#[sqlx::test(migrations = false)]
async fn cloturee_ce_sont_les_bulletins(pool: PgPool) {
    let m = preparer(&pool).await;
    des_notes(&pool, &m).await;
    let avant = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    // Un coefficient change ensuite (déclencheurs coupés : c'est le pire cas).
    let mut tx = pool.begin().await.expect("tx");
    for q in [
        "SET LOCAL session_replication_role = replica",
        "UPDATE programme SET coefficient = 9 WHERE coefficient = 2",
    ] {
        sqlx::query(q).execute(&mut *tx).await.expect(q);
    }
    tx.commit().await.expect("commit");
    let apres = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    assert!(apres.definitives);
    assert_eq!(
        apres.nature,
        "Période clôturée : ce sont les moyennes des bulletins."
    );
    assert!(apres.periodes[0].libelle.ends_with("· clôturée"));
    assert_eq!(apres.reperes, avant.reperes);
    assert_eq!(apres.cartes.len(), 3, "plus rien à compléter");
    for (a, b) in avant.lignes.iter().zip(&apres.lignes) {
        assert_eq!(
            (&a.nom_affiche, &a.rang, &a.moyenne, &a.mention),
            (&b.nom_affiche, &b.rang, &b.moyenne, &b.mention)
        );
        assert_eq!(b.manque, None);
        let l = |x: &LigneMoyenne| {
            x.matieres
                .iter()
                .map(|m| {
                    (
                        m.libelle.clone(),
                        m.coefficient.clone(),
                        m.moyenne.clone(),
                        m.rang.clone(),
                        m.classe.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(l(a), l(b));
    }
    assert!(
        apres
            .matieres
            .iter()
            .all(|x| x.etat.is_none() && x.saisir.is_none())
    );

    rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Notes oubliées")
        .await
        .expect("rouvrir");
    let e = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    assert!(!e.definitives);
    assert_ne!(de(&e, "CAMARA").moyenne, de(&avant, "CAMARA").moyenne);
    // L'autre classe reste clôturée ; elle n'a pas de bulletin.
    let e = voir(&pool, &m.ctx, classe(m.cm2b), VACANCES).await;
    assert!(e.definitives && e.vide.is_some());
}

/// Les mouvements d'élèves : l'écran montre, la période finie, les élèves du futur bulletin.
#[sqlx::test(migrations = false)]
async fn les_eleves_du_futur_bulletin(pool: PgPool) {
    let m = preparer(&pool).await;
    des_notes(&pool, &m).await;
    // Bah change de classe avant la fin : ses notes la suivent (D33).
    changer_de_classe(&pool, &m.ctx, m.eleves[0], m.cm2b, date!(2026 - 12 - 15))
        .await
        .expect("changer");
    // Camara part après la fin de la période : elle aura son bulletin.
    quitter(
        &pool,
        &m.ctx,
        m.eleves[1],
        StatutInscription::Abandon,
        Some(date!(2026 - 12 - 23)),
    )
    .await
    .expect("départ");
    let e = voir(&pool, &m.ctx, classe(m.cm2b), VACANCES).await;
    assert_eq!(de(&e, "BAH").moyenne.as_deref(), Some("11,00"));
    let e = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    let noms: Vec<&str> = e.lignes.iter().map(|l| l.nom_affiche.as_str()).collect();
    assert_eq!(noms, ["CAMARA Aïssatou", "DIALLO Aïssatou"]);
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let f = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    let apres: Vec<&str> = f.lignes.iter().map(|l| l.nom_affiche.as_str()).collect();
    assert_eq!(noms, apres, "les mêmes que le bulletin");
}

/// D118 : la conduite, affichée hors de la moyenne puis comptée ; pareil une fois clôturée.
#[sqlx::test(migrations = false)]
async fn la_conduite(pool: PgPool) {
    use coeur::discipline::conduite::{LigneConduite, saisir_conduite};
    let m = preparer(&pool).await;
    des_notes(&pool, &m).await;
    coeur::vues::conduite::activer(&pool, &m.ctx, VACANCES)
        .await
        .expect("activer");
    let l = LigneConduite {
        inscription: m.eleves[0],
        valeur: Some("17".into()),
        appreciation: None,
        version: None,
    };
    saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[l])
        .await
        .expect("conduite");
    let lue = |e: &EcranMoyennes| {
        let c = de(e, "BAH").matieres.last().expect("conduite").clone();
        (c.libelle, c.coefficient, c.moyenne)
    };
    let attendu = (
        "Conduite".to_owned(),
        "Hors de la moyenne".to_owned(),
        Some("17,00".to_owned()),
    );
    let e = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    assert_eq!(lue(&e), attendu);
    assert_eq!(
        de(&e, "BAH").moyenne.as_deref(),
        Some("11,00"),
        "hors de la moyenne"
    );
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    assert_eq!(
        lue(&voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await),
        attendu
    );
}

/// E-125 : une note restée vide dans l'ancienne classe ne se perd pas au changement de classe :
/// elle se voit sur l'élève (dans sa nouvelle classe) et sur la matière (dans l'ancienne).
#[sqlx::test(migrations = false)]
async fn la_note_oubliee_de_l_ancienne_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    des_notes(&pool, &m).await;
    // Les maths ont un enseignant dans les deux classes.
    let programme: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("programme");
    coeur::annee::classes::attribuer(&pool, &m.ctx, m.cm2b, programme.into(), m.fiche_prof)
        .await
        .expect("maths en CM2 B");
    // Camara : maths du 15/11 et du 10/12 jamais saisies.
    changer_de_classe(&pool, &m.ctx, m.eleves[1], m.cm2b, date!(2026 - 12 - 15))
        .await
        .expect("changer");
    let e = voir(&pool, &m.ctx, classe(m.cm2b), VACANCES).await;
    let camara = de(&e, "CAMARA");
    assert_eq!(camara.manque.as_deref(), Some("2 notes manquent"));
    assert_eq!(nombres(&e)[3], "1");
    let maths = camara
        .matieres
        .iter()
        .find(|x| x.manque.is_some())
        .expect("maths");
    assert!(
        maths
            .manque
            .as_deref()
            .expect("manque")
            .contains("Devoir du 15/11/2026 (CM2 A)")
    );
    // La nouvelle classe n'y peut rien : sa matière ne réclame pas cette note.
    assert!(
        e.matieres
            .iter()
            .all(|x| !x.etat.as_deref().unwrap_or("").contains("manque"))
    );
    let e = voir(&pool, &m.ctx, classe(m.cm2a), VACANCES).await;
    let maths = e
        .matieres
        .iter()
        .find(|x| x.coefficient == "Coefficient 4")
        .expect("maths");
    assert!(
        maths
            .etat
            .as_deref()
            .expect("état")
            .starts_with("5 notes manquent"),
        "{:?}",
        maths.etat
    );
    assert_eq!(nombres(&e)[3], "1", "Diallo seul");
}
