//! Phase 10, B25 (D-084) : « Dispenses » — accorder, prolonger, retirer, revoir les notes.

mod commun;

use coeur::assiduite::dispenses::{DemandeDispense, ModificationDispense, accorder_dispense};
use coeur::contexte::Contexte;
use coeur::evaluation::periodes::cloturer_periode;
use coeur::scolarite::changement::changer_de_classe;
use coeur::vues::dispenses::{
    DemandeDispenses, EcranDispenses, GroupeDispense, accorder, chercher, ecran_dispenses,
    modifier, noter, retirer,
};
use commun::notes::{code, evaluation, notee, noter as saisir, preparer, statut};
use commun::{compter, executer, membre, refus};
use domaine::enums::{Justificatif, StatutNote};
use domaine::id::InscriptionId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LUNDI: Date = date!(2026 - 11 - 02);
const JEUDI: Date = date!(2026 - 11 - 05);

fn demande(i: InscriptionId, debut: Date, fin: Date) -> DemandeDispense {
    DemandeDispense {
        inscription: i,
        matiere: "MATH".into(),
        date_debut: debut,
        date_fin: fin,
        motif: "Bras cassé".into(),
        justificatif: Justificatif::CertificatMedical,
    }
}

fn change(debut: Date, fin: Date) -> ModificationDispense {
    ModificationDispense {
        date_debut: debut,
        date_fin: fin,
        motif: "Plâtre gardé".into(),
        justificatif: Justificatif::MotTuteur,
    }
}

async fn voir(
    pool: &PgPool,
    ctx: &Contexte,
    g: Option<GroupeDispense>,
    le: Date,
) -> EcranDispenses {
    let d = DemandeDispenses {
        groupe: g,
        ..Default::default()
    };
    ecran_dispenses(pool, ctx, &d, le).await.expect("écran")
}

fn nombres(e: &EcranDispenses) -> Vec<&str> {
    e.cartes.iter().map(|c| c.nombre.as_str()).collect()
}

/// Accorder, puis passer en « dispensé » les notes « absent » ou pas saisies, jamais les autres.
#[sqlx::test(migrations = false)]
async fn accorder_puis_revoir_les_notes(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, vue) = (m.eleves[0], DemandeDispenses::default());
    let absent = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", LUNDI).await;
    saisir(&pool, &m.ctx, absent, &[statut(bah, StatutNote::Absent)]).await;
    evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 03)).await;
    let faite = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 04)).await;
    saisir(&pool, &m.ctx, faite, &[notee(bah, "12")]).await;
    // Hors des dates, et une autre matière : rien à proposer.
    evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 12 - 01)).await;
    evaluation(&pool, &m.ctx, m.francais, "DEVOIR", LUNDI).await;

    let trouves = chercher(&pool, &m.ctx, "bah", JEUDI)
        .await
        .expect("chercher");
    assert_eq!(trouves.len(), 1);
    assert_eq!(trouves[0].inscription, bah);
    assert_eq!(trouves[0].debut, JEUDI);
    assert_eq!(
        trouves[0].fins.len(),
        2,
        "la période en cours, puis l'année"
    );
    let codes: Vec<&str> = trouves[0]
        .matieres
        .iter()
        .map(|x| x.code.as_str())
        .collect();
    assert!(
        codes.contains(&"MATH") && !codes.contains(&"EPS"),
        "{codes:?}"
    );
    // Chaque date proposée est acceptée (règle 75) : essayée puis défaite plus bas.
    let e = accorder(
        &pool,
        &m.ctx,
        &demande(bah, LUNDI, date!(2026 - 11 - 20)),
        JEUDI,
    )
    .await
    .expect("accorder");
    assert_eq!(e.fait.as_deref(), Some("Dispense accordée."));
    assert!(
        e.a_savoir
            .as_deref()
            .expect("un texte")
            .starts_with("2 notes restent à passer")
    );
    assert_eq!(nombres(&e), ["1", "1", "0", "0"]);
    let l = &e.lignes[0];
    assert_eq!(l.quand, "Du 02/11/2026 au 20/11/2026");
    assert_eq!(l.reste.as_deref(), Some("encore 15 jours"));
    assert_eq!((l.etat, l.notes.as_deref()), ("En cours", None));
    assert!(
        l.a_noter
            .as_deref()
            .expect("un texte")
            .starts_with("2 notes à passer en « dispensé » : ")
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM note WHERE statut = 'dispense'").await,
        0,
        "proposé, jamais d'office"
    );

    let e = noter(&pool, &m.ctx, &vue, l.dispense, JEUDI)
        .await
        .expect("noter");
    assert_eq!(
        e.fait.as_deref(),
        Some("2 notes passées en « dispensé » : hors de la moyenne.")
    );
    let l = &e.lignes[0];
    assert_eq!(
        (l.a_noter.as_deref(), l.notes.as_deref()),
        (None, Some("2 notes « dispensé »"))
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM note WHERE statut = 'notee' AND valeur = 12"
        )
        .await,
        1,
        "une note chiffrée reste"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM note").await, 3);

    // Écourtée ou retirée sous une note « dispensé » : refusé, rien ne change.
    let r = modifier(
        &pool,
        &m.ctx,
        l.dispense,
        l.version,
        &change(LUNDI, LUNDI),
        JEUDI,
    )
    .await;
    assert_eq!(code(r), "DISPENSE_UTILISEE");
    let r = retirer(&pool, &m.ctx, &vue, l.dispense, l.version, JEUDI).await;
    assert_eq!(code(r), "DISPENSE_UTILISEE");
    // Prolongée : permis ; la même version ne sert pas deux fois.
    let fin = change(LUNDI, date!(2026 - 11 - 30));
    let e = modifier(&pool, &m.ctx, l.dispense, l.version, &fin, JEUDI)
        .await
        .expect("prolonger");
    let x = &e.lignes[0];
    assert_eq!(
        (x.motif.as_str(), x.justificatif.as_str()),
        ("Plâtre gardé", "mot du tuteur")
    );
    let r = modifier(&pool, &m.ctx, l.dispense, l.version, &fin, JEUDI).await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
}

/// Le double envoi et le chevauchement nomment la dispense qui existe ; les dates proposées
/// passent ; au-delà de l'année, non.
#[sqlx::test(migrations = false)]
async fn une_seule_a_la_fois_et_dans_l_annee(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let d = demande(bah, LUNDI, date!(2026 - 11 - 20));
    // Plusieurs tours, sur une autre matière : au premier, une connexion s'ouvre encore et les
    // deux envois ne se croisent pas.
    for tour in 0..8 {
        let jour = date!(2026 - 12 - 01) + time::Duration::days(tour);
        let f = DemandeDispense {
            matiere: "FR".into(),
            ..demande(bah, jour, jour)
        };
        let (a, b) = tokio::join!(
            accorder_dispense(&pool, &m.ctx, &f),
            accorder_dispense(&pool, &m.ctx, &f)
        );
        assert!(a.is_ok() != b.is_ok(), "une seule passe (tour {tour})");
    }
    assert_eq!(compter(&pool, "SELECT count(*) FROM dispense").await, 8);
    executer(&pool, "UPDATE dispense SET deleted_at = now()").await;
    let (a, b) = tokio::join!(
        accorder_dispense(&pool, &m.ctx, &d),
        accorder_dispense(&pool, &m.ctx, &d)
    );
    assert!(a.is_ok() != b.is_ok(), "une seule passe");
    let refusee = if a.is_ok() { b } else { a }.expect_err("refus");
    assert_eq!(refusee.code(), "DISPENSE_DEJA_ACCORDEE");
    assert!(
        refusee
            .message_utilisateur()
            .contains("du 02/11/2026 au 20/11/2026")
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM dispense WHERE deleted_at IS NULL"
        )
        .await,
        1
    );

    let camara = chercher(&pool, &m.ctx, "camara", JEUDI)
        .await
        .expect("chercher")[0]
        .clone();
    let an = camara.fins.last().expect("fin d'année").date;
    assert_eq!(an, camara.dernier_jour);
    let trop = demande(
        camara.inscription,
        camara.debut,
        an + time::Duration::days(1),
    );
    assert_eq!(
        code(accorder_dispense(&pool, &m.ctx, &trop).await),
        "DISPENSE_HORS_INSCRIPTION"
    );
    accorder_dispense(
        &pool,
        &m.ctx,
        &demande(camara.inscription, camara.debut, an),
    )
    .await
    .expect("jusqu'à la fin de l'année");
    // Deux dispenses qui se suivent : la seconde ne peut pas s'étendre sur la première.
    let suite = demande(bah, date!(2026 - 11 - 21), date!(2026 - 12 - 01));
    accorder_dispense(&pool, &m.ctx, &suite)
        .await
        .expect("à la suite");
    let e = voir(&pool, &m.ctx, Some(GroupeDispense::AVenir), JEUDI).await;
    let l = &e.lignes[0];
    assert_eq!(l.reste.as_deref(), Some("dans 16 jours"));
    let r = modifier(
        &pool,
        &m.ctx,
        l.dispense,
        l.version,
        &change(date!(2026 - 11 - 15), l.date_fin),
        JEUDI,
    )
    .await;
    assert_eq!(code(r), "DISPENSE_DEJA_ACCORDEE");
}

/// À cheval sur un changement de classe : acceptée, couvre les notes des deux classes, se
/// prolonge encore après, et l'élève est montré dans sa nouvelle classe.
#[sqlx::test(migrations = false)]
async fn a_cheval_sur_un_changement_de_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", LUNDI).await;
    saisir(&pool, &m.ctx, e, &[statut(bah, StatutNote::Absent)]).await;
    changer_de_classe(&pool, &m.ctx, bah, m.cm2b, date!(2026 - 11 - 10))
        .await
        .expect("changer de classe");
    let le = date!(2026 - 11 - 12);
    let nouvelle = chercher(&pool, &m.ctx, "bah", le).await.expect("chercher")[0].clone();
    assert_ne!(nouvelle.inscription, bah);
    assert!(nouvelle.premier_jour < LUNDI, "depuis son entrée à l'école");
    let d = demande(nouvelle.inscription, LUNDI, date!(2026 - 11 - 20));
    let e = accorder(&pool, &m.ctx, &d, le).await.expect("à cheval");
    let l = &e.lignes[0];
    assert_eq!(l.classe, "CM2 B");
    assert!(
        l.a_noter
            .as_deref()
            .expect("un texte")
            .starts_with("1 note à passer")
    );
    let r = modifier(
        &pool,
        &m.ctx,
        l.dispense,
        l.version,
        &change(LUNDI, date!(2026 - 12 - 01)),
        le,
    )
    .await
    .expect("prolonger");
    assert!(r.lignes[0].quand.ends_with("01/12/2026"));
    // La note de l'ancienne classe, elle, ne se saisit plus dans la nouvelle : la même dispense
    // couvre une évaluation de chaque classe.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM (VALUES ('{}'::uuid, date '2026-11-02'), ('{}'::uuid, date '2026-11-25')) v (i, j)
                  WHERE dispense_couvre(i, (SELECT id FROM matiere WHERE code = 'MATH'), j)",
                bah.0, nouvelle.inscription.0
            )
        )
        .await,
        2
    );
    let e = noter(
        &pool,
        &m.ctx,
        &DemandeDispenses::default(),
        r.lignes[0].dispense,
        le,
    )
    .await
    .expect("noter");
    assert!(
        e.fait
            .as_deref()
            .expect("un texte")
            .starts_with("1 note passée"),
        "{:?}",
        e
    );
}

/// Qui ouvre l'écran, les filtres, retirer, et une période clôturée.
#[sqlx::test(migrations = false)]
async fn droits_filtres_et_retrait(pool: PgPool) {
    let m = preparer(&pool).await;
    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    let vue = DemandeDispenses::default();
    for ctx in [&secretaire, &m.prof] {
        assert_eq!(
            code(ecran_dispenses(&pool, ctx, &vue, JEUDI).await),
            "INTERDIT"
        );
        assert_eq!(code(chercher(&pool, ctx, "bah", JEUDI).await), "INTERDIT");
    }
    let e = voir(&pool, &censeur, None, JEUDI).await;
    assert_eq!(e.vide, Some("Aucun élève n'est dispensé en ce moment."));
    assert!(e.peut_noter);

    let bah = m.eleves[0];
    let d = demande(bah, LUNDI, date!(2026 - 11 - 04));
    let e = accorder(&pool, &censeur, &d, JEUDI)
        .await
        .expect("accorder");
    assert_eq!(nombres(&e), ["0", "0", "0", "1"]);
    assert_eq!(e.lignes[0].etat, "Terminée");
    let l = e.lignes[0].clone();
    for r in [
        retirer(&pool, &secretaire, &vue, l.dispense, l.version, JEUDI).await,
        noter(&pool, &secretaire, &vue, l.dispense, JEUDI).await,
        modifier(
            &pool,
            &secretaire,
            l.dispense,
            l.version,
            &change(LUNDI, JEUDI),
            JEUDI,
        )
        .await,
    ] {
        assert_eq!(code(r), "INTERDIT");
    }
    let cherche = |texte: &str, classe| DemandeDispenses {
        texte: Some(texte.into()),
        classe,
        ..Default::default()
    };
    let trouve = ecran_dispenses(&pool, &censeur, &cherche("BÂH", Some(m.cm2a)), JEUDI)
        .await
        .expect("filtre");
    assert_eq!((trouve.lignes.len(), trouve.filtre), (1, true));
    let rien = ecran_dispenses(&pool, &censeur, &cherche("bah", Some(m.cm2b)), JEUDI)
        .await
        .expect("filtre");
    assert_eq!(
        rien.vide,
        Some("Aucune dispense ne correspond à ces filtres.")
    );
    let e = retirer(&pool, &censeur, &vue, l.dispense, l.version, JEUDI)
        .await
        .expect("retirer");
    assert_eq!(
        (e.fait.as_deref(), e.lignes.len()),
        (Some("Dispense retirée."), 0)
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
    // Période clôturée : la note « absent » n'est plus proposée, la saisie la refuserait.
    let ev = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", LUNDI).await;
    saisir(&pool, &m.ctx, ev, &[statut(bah, StatutNote::Absent)]).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    // Une fois retirée, la même se redonne.
    let e = accorder(&pool, &censeur, &d, JEUDI)
        .await
        .expect("redonner");
    assert_eq!(nombres(&e), ["0", "0", "0", "1"], "rien à revoir");
    let r = refus(
        &pool,
        "UPDATE dispense SET date_fin = '2027-12-31' WHERE deleted_at IS NULL",
    )
    .await;
    assert_eq!(r.code(), "DISPENSE_HORS_INSCRIPTION");
}
