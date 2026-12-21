//! Tranche T2, sous-étape E3 : décisions de fin d'année, clôture de l'année.

mod commun;

use coeur::annee::{cloturer_annee, demarrer_annee};
use coeur::evaluation::decisions::{
    BilanDecisions, DemandeDecisions, LigneDecision, decider, preparer_decisions,
};
use coeur::evaluation::periodes::{cloturer_periode, fermer_reouverture, rouvrir_periode};
use commun::notes::*;
use commun::{compter, executer, refus};
use domaine::enums::DecisionFinAnnee;
use domaine::id::{AnneeScolaireId, InscriptionId};
use sqlx::PgPool;
use time::macros::date;

use DecisionFinAnnee::{Admis, EnAttenteExamen, Redouble};

async fn version_annee(pool: &PgPool, annee: AnneeScolaireId) -> i64 {
    sqlx::query_scalar("SELECT version FROM annee_scolaire WHERE id = $1")
        .bind(annee.0)
        .fetch_one(pool)
        .await
        .expect("version")
}

/// Bah 12 puis 14 (13 sur l'année), Camara 8 puis 9 (8,5), Diallo sans note ; les deux
/// trimestres clôturés si `tout`, sinon le premier seulement. L'année est en cours.
async fn une_annee_notee(pool: &PgPool, m: &Monde, tout: bool) {
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let v = version_annee(pool, m.annee).await;
    demarrer_annee(pool, &m.ctx, m.annee, v)
        .await
        .expect("démarrer");
    let t1 = evaluation(pool, &m.ctx, m.maths, "COMPO", date!(2026 - 12 - 10)).await;
    noter(pool, &m.ctx, t1, &[notee(a, "12"), notee(b, "8")]).await;
    let t2 = evaluation(pool, &m.ctx, m.maths, "COMPO", date!(2027 - 03 - 10)).await;
    noter(pool, &m.ctx, t2, &[notee(a, "14"), notee(b, "9")]).await;
    cloturer_periode(pool, &m.ctx, m.t1, true)
        .await
        .expect("T1");
    if tout {
        cloturer_periode(pool, &m.ctx, m.t2, true)
            .await
            .expect("T2");
    }
}

fn ligne(
    i: InscriptionId,
    d: DecisionFinAnnee,
    niveau: Option<&str>,
    version: Option<i64>,
) -> LigneDecision {
    LigneDecision {
        inscription: i,
        decision: d,
        niveau_suivant: niveau.map(Into::into),
        serie_suivante: None,
        observation: None,
        version,
    }
}

fn feuille(m: &Monde, lignes: Vec<LigneDecision>) -> DemandeDecisions {
    DemandeDecisions {
        classe: m.cm2a,
        date: date!(2027 - 06 - 20),
        lignes,
    }
}

async fn decider_ok(pool: &PgPool, m: &Monde, lignes: Vec<LigneDecision>) -> BilanDecisions {
    let b = decider(pool, &m.ctx, &feuille(m, lignes))
        .await
        .expect("décider");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    b
}

async fn un_refus(pool: &PgPool, m: &Monde, l: LigneDecision) -> &'static str {
    let b = decider(pool, &m.ctx, &feuille(m, vec![l]))
        .await
        .expect("décider");
    assert!(b.enregistrees.is_empty());
    b.refus.first().expect("un refus").code
}

async fn version_decision(pool: &PgPool, i: InscriptionId) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT version FROM decision_fin_annee WHERE inscription_id = $1 AND deleted_at IS NULL",
    )
    .bind(i.0)
    .fetch_optional(pool)
    .await
    .expect("version")
}

/// Nom, moyenne, rang, niveau suivant, auteur et base renseignés.
type LigneLue = (String, Option<String>, Option<i32>, Option<String>, bool);

#[sqlx::test(migrations = false)]
async fn decisions_et_cloture_de_l_annee(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let ailleurs = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    une_annee_notee(&pool, &m, false).await;

    // Le deuxième trimestre est ouvert : pas encore de décision, ni de clôture.
    let vue = preparer_decisions(&pool, ctx, m.cm2a)
        .await
        .expect("préparer");
    assert!(!vue.periodes_cloturees);
    assert_eq!(
        code(
            decider(
                &pool,
                ctx,
                &feuille(&m, vec![ligne(bah, Admis, None, None)])
            )
            .await
        ),
        "PERIODES_NON_CLOTUREES"
    );
    let v = version_annee(&pool, m.annee).await;
    assert_eq!(
        code(cloturer_annee(&pool, ctx, m.annee, v).await),
        "PERIODES_NON_CLOTUREES"
    );
    cloturer_periode(&pool, ctx, m.t2, true).await.expect("T2");

    // Moyennes et rangs annuels ; CM2 finit le primaire : l'examen (CEE) est proposé.
    let vue = preparer_decisions(&pool, ctx, m.cm2a)
        .await
        .expect("préparer");
    assert!(vue.periodes_cloturees && vue.niveau_a_examen);
    assert_eq!(vue.niveau.code, "CM2");
    assert_eq!(
        vue.niveau_suivant.as_ref().map(|n| n.code.as_str()),
        Some("7E")
    );
    let lu: Vec<_> = vue
        .eleves
        .iter()
        .map(|e| {
            (
                e.nom.as_str(),
                e.moyenne_annuelle,
                e.rang_annuel,
                e.proposition,
            )
        })
        .collect();
    assert_eq!(
        lu,
        [
            ("Bah", Some(c(1300)), Some(1), Some(EnAttenteExamen)),
            ("Camara", Some(c(850)), Some(2), Some(EnAttenteExamen)),
            ("Diallo", None, None, Some(EnAttenteExamen)),
        ]
    );
    assert_eq!(
        code(preparer_decisions(&pool, &m.prof, m.cm2a).await),
        "INTERDIT"
    );

    // Refus ligne par ligne.
    assert_eq!(
        un_refus(&pool, &m, ligne(ailleurs, Admis, None, None)).await,
        "ELEVE_AUTRE_CLASSE"
    );
    assert_eq!(
        un_refus(&pool, &m, ligne(bah, Redouble, Some("7E"), None)).await,
        "DECISION_INCOHERENTE"
    );
    assert_eq!(
        un_refus(&pool, &m, ligne(bah, Admis, Some("CM2"), None)).await,
        "DECISION_INCOHERENTE"
    );
    assert_eq!(
        un_refus(&pool, &m, ligne(bah, EnAttenteExamen, Some("7E"), None)).await,
        "DECISION_INCOHERENTE"
    );
    assert_eq!(
        un_refus(&pool, &m, ligne(bah, Admis, Some("XX"), None)).await,
        "NIVEAU_INCONNU"
    );
    // Admis en 11e (pour l'épreuve) : le niveau a des séries.
    assert_eq!(
        un_refus(&pool, &m, ligne(bah, Admis, Some("11E"), None)).await,
        "SERIE_REQUISE"
    );
    assert_eq!(
        un_refus(&pool, &m, ligne(bah, Admis, None, Some(1))).await,
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM decision_fin_annee").await,
        0
    );

    // Succès partiel : la ligne en double est refusée, les autres passent.
    let b = decider(
        &pool,
        ctx,
        &feuille(
            &m,
            vec![
                ligne(bah, EnAttenteExamen, None, None),
                ligne(camara, Redouble, None, None),
                ligne(diallo, Admis, None, None),
                ligne(diallo, Redouble, None, None),
            ],
        ),
    )
    .await
    .expect("décider");
    assert_eq!(b.enregistrees.len(), 3);
    assert_eq!(
        b.refus.iter().map(|r| r.code).collect::<Vec<_>>(),
        ["DEMANDE_EN_DOUBLE"]
    );
    // Figés : moyenne, rang, base ; le niveau proposé (7E) ou le sien (CM2) ; l'auteur.
    let lignes: Vec<LigneLue> = sqlx::query_as(
        "SELECT el.nom, d.moyenne_annuelle::text, d.rang_annuel, n.code,
                d.modifie_par IS NOT NULL AND d.appareil_id IS NOT NULL AND d.base_notation = 20
           FROM decision_fin_annee d JOIN inscription i ON i.id = d.inscription_id
           JOIN eleve el ON el.id = i.eleve_id LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
          ORDER BY el.nom",
    )
    .fetch_all(&pool)
    .await
    .expect("décisions");
    assert_eq!(
        lignes,
        [
            ("Bah".into(), Some("13.00".into()), Some(1), None, true),
            (
                "Camara".into(),
                Some("8.50".into()),
                Some(2),
                Some("CM2".into()),
                true
            ),
            ("Diallo".into(), None, None, Some("7E".into()), true),
        ]
    );
    // Une autre feuille ouverte avant : la décision a changé entre-temps.
    assert_eq!(
        un_refus(&pool, &m, ligne(camara, Admis, None, None)).await,
        "MODIFIEE_ENTRE_TEMPS"
    );

    // Sow (CM2 B) n'a pas de décision : l'année reste ouverte.
    let v = version_annee(&pool, m.annee).await;
    let e = cloturer_annee(&pool, ctx, m.annee, v)
        .await
        .expect_err("refus");
    assert_eq!(e.code(), "DECISIONS_MANQUANTES");
    assert!(e.to_string().starts_with("1 élève(s)"), "{e}");
    let b = decider(
        &pool,
        ctx,
        &DemandeDecisions {
            classe: m.cm2b,
            date: date!(2027 - 06 - 20),
            lignes: vec![ligne(ailleurs, Redouble, None, None)],
        },
    )
    .await
    .expect("CM2 B");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    cloturer_annee(&pool, ctx, m.annee, v)
        .await
        .expect("clôturer");

    // Année clôturée : seule l'attente d'examen se tranche, même après la fin de l'année.
    let apres = |l| DemandeDecisions {
        classe: m.cm2a,
        date: date!(2027 - 07 - 15),
        lignes: vec![l],
    };
    let vc = version_decision(&pool, camara).await;
    let b = decider(&pool, ctx, &apres(ligne(camara, Admis, None, vc)))
        .await
        .expect("décider");
    assert_eq!(b.refus[0].code, "ANNEE_CLOTUREE");
    let vb = version_decision(&pool, bah).await;
    let b = decider(&pool, ctx, &apres(ligne(bah, EnAttenteExamen, None, vb)))
        .await
        .expect("décider");
    assert_eq!(b.refus[0].code, "ANNEE_CLOTUREE");
    let b = decider(&pool, ctx, &apres(ligne(bah, Admis, None, vb)))
        .await
        .expect("décider");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM decision_fin_annee d JOIN niveau n ON n.id = d.niveau_suivant_id
              WHERE d.decision = 'admis' AND n.code = '7E' AND d.moyenne_annuelle = 13
                AND d.date_decision = '2027-07-15'"
        )
        .await,
        1
    );
    let vb = version_decision(&pool, bah).await;
    let b = decider(&pool, ctx, &apres(ligne(bah, Redouble, None, vb)))
        .await
        .expect("décider");
    assert_eq!(b.refus[0].code, "ANNEE_CLOTUREE");
}

/// Ce que la base garantit seule.
#[sqlx::test(migrations = false)]
async fn garde_fous_de_la_base(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, false).await;
    let insertion = |i: InscriptionId, decision: &str, niveau: &str| {
        format!(
            "INSERT INTO decision_fin_annee (id, ecole_id, annee_scolaire_id, inscription_id, decision,
                                             base_notation, niveau_suivant_id, date_decision)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, '{decision}', 20,
                    (SELECT id FROM niveau WHERE code = '{niveau}'), '2027-06-20'
               FROM inscription WHERE id = '{}'",
            i.0
        )
    };
    let bah = m.eleves[0];
    for (decision, niveau, attendu) in [
        ("redouble", "7E", "DECISION_INCOHERENTE"),
        ("redouble", "-", "DECISION_INCOHERENTE"),
        ("en_attente_examen", "7E", "DECISION_INCOHERENTE"),
        ("admis", "-", "NIVEAU_SUIVANT_REQUIS"),
        ("admis", "11E", "SERIE_REQUISE"),
    ] {
        assert_eq!(
            refus(&pool, &insertion(bah, decision, niveau)).await.code(),
            attendu,
            "{decision} {niveau}"
        );
    }
    executer(&pool, &insertion(bah, "admis", "7E")).await;
    let e = refus(&pool, &insertion(bah, "admis", "7E")).await;
    assert_eq!(e.code(), "MODIFIEE_ENTRE_TEMPS");

    // La clôture par la base : périodes, puis décisions.
    let cloture = format!(
        "UPDATE annee_scolaire SET statut = 'cloturee', cloturee_le = now(), cloturee_par = modifie_par
          WHERE id = '{}'",
        m.annee.0
    );
    assert_eq!(
        refus(&pool, &cloture).await.code(),
        "PERIODES_NON_CLOTUREES"
    );
    cloturer_periode(&pool, &m.ctx, m.t2, true)
        .await
        .expect("T2");
    assert_eq!(refus(&pool, &cloture).await.code(), "DECISIONS_MANQUANTES");
    executer(&pool, &insertion(m.eleves[1], "en_attente_examen", "-")).await;
    executer(&pool, &insertion(m.eleves[2], "redouble", "CM2")).await;
    executer(&pool, &cloture).await;

    // Année clôturée : seule l'attente d'examen se tranche, sans toucher au reste.
    let camara = m.eleves[1].0;
    for sql in [
        format!(
            "UPDATE decision_fin_annee SET observation = 'x' WHERE inscription_id = '{}'",
            bah.0
        ),
        format!(
            "UPDATE decision_fin_annee SET decision = 'admis', moyenne_annuelle = 20,
                    niveau_suivant_id = (SELECT id FROM niveau WHERE code = '7E')
              WHERE inscription_id = '{camara}'"
        ),
        insertion(InscriptionId::from(camara), "admis", "7E"),
    ] {
        assert_eq!(refus(&pool, &sql).await.code(), "ANNEE_CLOTUREE", "{sql}");
    }
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'redouble', observation = 'Échec au CEE',
                    niveau_suivant_id = (SELECT id FROM niveau WHERE code = 'CM2')
              WHERE inscription_id = '{camara}'"
        ),
    )
    .await;
}

/// D46 (4) : les décisions déjà prises sont à revoir quand les bulletins changent.
#[sqlx::test(migrations = false)]
async fn reouverture_apres_les_decisions(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    decider_ok(
        &pool,
        &m,
        vec![
            ligne(bah, Admis, None, None),
            ligne(camara, Redouble, None, None),
        ],
    )
    .await;
    let r = rouvrir_periode(&pool, &m.ctx, m.t2, m.cm2a, "Erreur de saisie")
        .await
        .expect("rouvrir");
    assert_eq!(
        code(
            decider(
                &pool,
                &m.ctx,
                &feuille(&m, vec![ligne(diallo, Redouble, None, None)])
            )
            .await
        ),
        "PERIODES_NON_CLOTUREES"
    );
    let v = version_annee(&pool, m.annee).await;
    assert_eq!(
        code(cloturer_annee(&pool, &m.ctx, m.annee, v).await),
        "PERIODES_NON_CLOTUREES"
    );
    let f = fermer_reouverture(&pool, &m.ctx, r.id)
        .await
        .expect("fermer");
    assert_eq!(f.bulletins, 3);
    let a_revoir: Vec<_> = f.decisions_a_revoir.iter().map(|d| d.inscription).collect();
    assert_eq!(a_revoir, [bah, camara]);
    assert!(f.decisions_a_revoir.iter().all(|d| d.classe == m.cm2a));
    // Rien n'a changé d'office : la décision se reprend avec sa version.
    let vb = version_decision(&pool, bah).await;
    assert_eq!(vb, Some(1));
    decider_ok(
        &pool,
        &m,
        vec![
            ligne(bah, Admis, None, vb),
            ligne(diallo, Redouble, None, None),
        ],
    )
    .await;
}

/// Deux postes décident en même temps pour le même élève : une seule décision.
#[sqlx::test(migrations = false)]
async fn deux_decisions_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    // Décalages de quelques millisecondes, dans les deux sens (règle 35) : un écart plus long
    // que le service ferait passer les deux appels l'un après l'autre.
    let eleve = &m.eleves[0];
    for (tour, (attente_a, attente_b)) in [
        (0, 0),
        (0, 1),
        (1, 0),
        (0, 2),
        (2, 0),
        (0, 0),
        (0, 3),
        (3, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let (a, b) = tokio::join!(
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_a)).await;
                decider(
                    &pool,
                    &m.ctx,
                    &feuille(&m, vec![ligne(*eleve, Admis, None, None)]),
                )
                .await
            },
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_b)).await;
                decider(
                    &pool,
                    &m.ctx,
                    &feuille(&m, vec![ligne(*eleve, Redouble, None, None)]),
                )
                .await
            }
        );
        let (a, b) = (a.expect("a"), b.expect("b"));
        assert_eq!(
            a.enregistrees.len() + b.enregistrees.len(),
            1,
            "tour {tour}"
        );
        let refus: Vec<_> = a.refus.iter().chain(&b.refus).map(|r| r.code).collect();
        assert_eq!(refus, ["MODIFIEE_ENTRE_TEMPS"], "tour {tour}");
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM decision_fin_annee WHERE deleted_at IS NULL"
            )
            .await,
            1,
            "tour {tour}"
        );
        executer(&pool, "UPDATE decision_fin_annee SET deleted_at = now()").await;
    }
}

/// La clôture de l'année et la dernière décision en même temps : jamais d'année clôturée avec
/// un élève sans décision.
#[sqlx::test(migrations = false)]
async fn decision_pendant_la_cloture_de_l_annee(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    decider_ok(
        &pool,
        &m,
        vec![
            ligne(bah, Admis, None, None),
            ligne(camara, Admis, None, None),
        ],
    )
    .await;
    let mut cloturees = 0;
    for tour in 0..8 {
        let (attente_d, attente_c) = [
            (0, 0),
            (0, 2),
            (2, 0),
            (0, 5),
            (5, 0),
            (0, 1),
            (1, 0),
            (0, 0),
        ][tour];
        let v = version_annee(&pool, m.annee).await;
        let (d, c) = tokio::join!(
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_d)).await;
                decider(
                    &pool,
                    &m.ctx,
                    &feuille(&m, vec![ligne(diallo, Redouble, None, None)]),
                )
                .await
            },
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_c)).await;
                cloturer_annee(&pool, &m.ctx, m.annee, v).await
            }
        );
        let d = d.expect("décider");
        assert!(d.refus.is_empty(), "tour {tour} : {:?}", d.refus);
        match c {
            Ok(_) => cloturees += 1,
            Err(e) => assert_eq!(e.code(), "DECISIONS_MANQUANTES", "tour {tour}"),
        }
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM annee_scolaire a WHERE a.statut = 'cloturee'
                   AND EXISTS (SELECT 1 FROM inscription i WHERE i.annee_scolaire_id = a.id
                                 AND i.statut = 'inscrit' AND i.deleted_at IS NULL
                                 AND NOT EXISTS (SELECT 1 FROM decision_fin_annee d
                                                  WHERE d.inscription_id = i.id AND d.deleted_at IS NULL))"
            )
            .await,
            0,
            "tour {tour}"
        );
        // Tour suivant : l'année rouverte d'office, la décision de Diallo retirée.
        executer(
            &pool,
            "ALTER TABLE annee_scolaire DISABLE TRIGGER annee_scolaire_controle",
        )
        .await;
        executer(
            &pool,
            "UPDATE annee_scolaire SET statut = 'en_cours', cloturee_le = NULL, cloturee_par = NULL",
        )
        .await;
        executer(
            &pool,
            "ALTER TABLE annee_scolaire ENABLE TRIGGER annee_scolaire_controle",
        )
        .await;
        executer(
            &pool,
            &format!(
                "UPDATE decision_fin_annee SET deleted_at = now() WHERE inscription_id = '{}'",
                diallo.0
            ),
        )
        .await;
    }
    // La décision passe d'abord dans les tours où elle part la première.
    assert!(cloturees >= 1, "aucune clôture");
}
