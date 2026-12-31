//! M11b : examens nationaux (D111, D-048). L'école ne gère pas l'examen : elle recopie les
//! relevés des admis, qui font passer la décision « en attente d'examen » à « admis ».

mod commun;

use coeur::Famille;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::examens::nationaux::{
    ContenuReleve, DemandeReleves, EtatCandidat, LigneReleve, NoteReleve, candidats,
    corriger_releve, enregistrer_releves, releves, retirer_releve,
};
use coeur::portail::dossier::page;
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::scolarite::reinscription::reinscrire;
use coeur::scolarite::transferts::dossier_de_fin_d_annee;
use commun::notes::{Monde, c, code, eleve, preparer};
use commun::{cloturer_d_office, compter, decider_d_office, executer, refus};
use domaine::id::{AnneeScolaireId, InscriptionId, TuteurId};
use sqlx::PgPool;
use time::macros::{date, datetime};
use uuid::Uuid;

fn ligne(i: InscriptionId) -> LigneReleve {
    LigneReleve {
        inscription: i,
        serie_suivante: None,
        contenu: ContenuReleve::default(),
    }
}

fn demande(m: &Monde, lignes: Vec<LigneReleve>) -> DemandeReleves {
    DemandeReleves {
        annee: m.annee,
        examen: "CEE".into(),
        date: date!(2027 - 07 - 20),
        lignes,
    }
}

async fn decision(pool: &PgPool, i: InscriptionId) -> (String, Option<String>) {
    sqlx::query_as(
        "SELECT d.decision, n.code FROM decision_fin_annee d
           LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
          WHERE d.inscription_id = $1 AND d.deleted_at IS NULL",
    )
    .bind(i.0)
    .fetch_one(pool)
    .await
    .expect("décision")
}

async fn en_attente(pool: &PgPool, i: InscriptionId) {
    executer(
        pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL
              WHERE inscription_id = '{}'",
            i.0
        ),
    )
    .await;
}

async fn annee_suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
    ajouter_cycles(pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    let a = ouvrir_annee(
        pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante")
    .id;
    for cycle in ["PRIMAIRE", "COLLEGE"] {
        ouvrir_calendrier(
            pool,
            &m.ctx,
            a,
            &DemandeCalendrier {
                cycle: cycle.into(),
                type_periode: "TRIMESTRIEL".into(),
                base_notation: Some("20".into()),
                afficher_rang: true,
            },
        )
        .await
        .expect("calendrier");
    }
    a
}

/// D111 : les relevés des admis, en lot, après la clôture de l'année ; chaque ligne jugée
/// seule ; la décision passe à admis au niveau suivant (même un « redouble » décidé trop tôt) ;
/// sans relevé, l'élève reste en attente ; correction tracée ; retrait (la décision revient en
/// attente) ; visible au portail et dans le dossier de fin d'année ; déjà réinscrit.
#[sqlx::test(migrations = false)]
async fn releves_des_admis(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let sow = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    let keita = eleve(&pool, ctx, m.annee, "Keïta", m.cm2b).await;
    decider_d_office(&pool).await;
    for i in [bah, camara] {
        en_attente(&pool, i).await;
    }
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET deleted_at = now() WHERE inscription_id = '{}'",
            keita.0
        ),
    )
    .await;
    cloturer_d_office(&pool, m.annee.0).await;
    // Diallo, déjà réinscrit comme redoublant l'année suivante.
    let suivante = annee_suivante(&pool, &m).await;
    reinscrire(&pool, ctx, suivante, &[diallo])
        .await
        .expect("réinscrire");

    let e = enregistrer_releves(&pool, &m.prof, &demande(&m, vec![ligne(bah)]))
        .await
        .expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
    let mut autre = demande(&m, vec![ligne(bah)]);
    autre.examen = "BREVET".into();
    assert_eq!(
        code(enregistrer_releves(&pool, ctx, &autre).await),
        "EXAMEN_INCONNU"
    );
    let mut bepc = demande(&m, vec![ligne(bah)]);
    bepc.examen = "BEPC".into();
    let b = enregistrer_releves(&pool, ctx, &bepc).await.expect("bepc");
    assert_eq!(b.refus[0].code, "RELEVE_AUTRE_NIVEAU");

    // La liste officielle : Bah (relevé complet), Sow (« redouble » décidé trop tôt), Diallo
    // (déjà réinscrit), Keïta (sans décision) ; Camara mal recopié ; un inconnu ; Bah deux fois.
    let mut l_bah = ligne(bah);
    l_bah.contenu = ContenuReleve {
        moyenne: Some("7,5".into()),
        moyenne_sur: Some("10".into()),
        mention: Some("Bien".into()),
        numero_candidat: Some("CEE-0412".into()),
        centre: Some("Kaloum 2".into()),
        reference_releve: None,
        notes: vec![
            NoteReleve {
                epreuve: "Calcul".into(),
                matiere: Some("MATH".into()),
                note: Some("8".into()),
                note_sur: Some("10".into()),
                coefficient: Some("2".into()),
            },
            NoteReleve {
                epreuve: "Dictée".into(),
                note: Some("7".into()),
                note_sur: Some("10".into()),
                ..NoteReleve::default()
            },
        ],
    };
    let mut l_camara = ligne(camara);
    l_camara.contenu.moyenne = Some("12".into());
    l_camara.contenu.moyenne_sur = Some("10".into());
    let b = enregistrer_releves(
        &pool,
        ctx,
        &demande(
            &m,
            vec![
                l_bah.clone(),
                ligne(sow),
                ligne(diallo),
                ligne(keita),
                l_camara,
                ligne(InscriptionId(Uuid::now_v7())),
                ligne(bah),
            ],
        ),
    )
    .await
    .expect("relevés");
    assert_eq!(
        b.enregistres.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        [bah, sow, diallo, keita]
    );
    assert_eq!(b.admis, [bah, sow]);
    assert_eq!(
        b.a_completer
            .iter()
            .map(|s| (s.inscription, s.code.as_str()))
            .collect::<Vec<_>>(),
        [(diallo, "DEJA_REINSCRIT"), (keita, "DECISION_A_PRENDRE")]
    );
    assert_eq!(
        b.refus.iter().map(|s| s.code.as_str()).collect::<Vec<_>>(),
        ["NOTE_HORS_BAREME", "INTROUVABLE", "DEMANDE_EN_DOUBLE"]
    );
    assert_eq!(
        decision(&pool, bah).await,
        ("admis".into(), Some("7E".into()))
    );
    assert_eq!(
        decision(&pool, sow).await,
        ("admis".into(), Some("7E".into()))
    );
    assert_eq!(
        decision(&pool, diallo).await,
        ("redouble".into(), Some("CM2".into()))
    );
    assert_eq!(
        decision(&pool, camara).await,
        ("en_attente_examen".into(), None)
    );
    // Une fois.
    let b = enregistrer_releves(&pool, ctx, &demande(&m, vec![ligne(bah)]))
        .await
        .expect("encore");
    assert_eq!(b.refus[0].code, "RELEVE_EXISTANT");

    // Les candidats : Camara sans relevé, en attente : à l'école de trancher.
    let vus = candidats(&pool, ctx, m.annee).await.expect("candidats");
    let etat = |i: InscriptionId| {
        vus.iter()
            .find(|c| c.inscription == i)
            .expect("candidat")
            .etat
    };
    assert_eq!(vus.len(), 5);
    assert_eq!(etat(bah), EtatCandidat::Admis);
    assert_eq!(etat(camara), EtatCandidat::EnAttente);

    // Le relevé, recopié tel quel.
    let r = releves(&pool, ctx, bah).await.expect("relevé");
    assert_eq!(r.len(), 1);
    let r = &r[0];
    assert_eq!(
        (
            r.examen.as_str(),
            r.moyenne,
            r.moyenne_sur,
            r.mention.as_deref()
        ),
        ("CEE", Some(c(750)), Some(c(1000)), Some("Bien"))
    );
    assert_eq!(r.annee, "2026-2027");
    assert_eq!(
        r.notes
            .iter()
            .map(|n| (
                n.epreuve.as_str(),
                n.matiere.as_deref(),
                n.note,
                n.coefficient
            ))
            .collect::<Vec<_>>(),
        [
            ("Calcul", Some("Mathématiques"), Some(c(800)), Some(c(200))),
            ("Dictée", None, Some(c(700)), None)
        ]
    );

    // Au portail de la mère, et dans le dossier de fin d'année pour l'école suivante.
    let tuteur: Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(bah.0)
            .fetch_one(&pool)
            .await
            .expect("tutelle");
    let mere = creer_compte_portail_secours(
        &pool,
        ctx,
        FicheCompte::Tuteur(TuteurId(tuteur)),
        "Bah",
        "Mariama",
        "622000301",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let vu = lecture::examens(&pool, mere, bah).await.expect("portail");
    assert_eq!(vu.examens_nationaux.len(), 1);
    assert_eq!(vu.examens_nationaux[0].centre.as_deref(), Some("Kaloum 2"));
    // La page de la famille (D-115) : le relevé recopié, note par note.
    let p = page(
        &pool,
        mere,
        bah,
        "examens",
        None,
        datetime!(2027-07-25 09:00 UTC),
    )
    .await
    .expect("page");
    let g = p.groupes.last().expect("relevé");
    assert!(g.titre.ends_with(" · 2026-2027"), "{}", g.titre);
    assert_eq!(g.lignes.len(), 1 + vu.examens_nationaux[0].notes.len());
    assert!(g.lignes[0].titre.starts_with("Admise"), "{:?}", g.lignes[0]);
    assert_eq!(g.lignes[0].detail.as_deref(), Some("Centre : Kaloum 2"));
    let dossier = dossier_de_fin_d_annee(&pool, ctx, bah)
        .await
        .expect("dossier");
    assert_eq!(dossier.examens_nationaux, vu.examens_nationaux);

    // Corriger : la version, puis tout le contenu remplacé.
    let (id, version) = (r.id, r.version);
    let mut correction = l_bah.contenu.clone();
    correction.moyenne = Some("7,75".into());
    correction.notes.truncate(1);
    assert_eq!(
        code(corriger_releve(&pool, ctx, id, version + 1, &correction).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    correction.notes[0].note = Some("11".into());
    assert_eq!(
        code(corriger_releve(&pool, ctx, id, version, &correction).await),
        "NOTE_HORS_BAREME"
    );
    correction.notes[0].note = Some("8,5".into());
    let v = corriger_releve(&pool, ctx, id, version, &correction)
        .await
        .expect("corriger");
    let r = &releves(&pool, ctx, bah).await.expect("relevé")[0];
    assert_eq!((r.moyenne, r.notes.len(), r.version), (Some(c(775)), 1, v));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM note_examen_national WHERE deleted_at IS NOT NULL"
        )
        .await,
        2
    );

    // En base : l'élève et l'examen du relevé ne changent pas ; la décision d'une année close
    // ne revient pas en attente hors du service.
    assert_eq!(
        refus(&pool, "UPDATE releve_examen_national SET examen_national_id = (SELECT id FROM examen_national WHERE code = 'BEPC')").await.code(),
        "RELEVE_IDENTITE_FIGEE"
    );
    assert_eq!(
        refus(&pool, &format!("UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL WHERE inscription_id = '{}'", sow.0)).await.code(),
        "ANNEE_CLOTUREE"
    );

    // Retirer un relevé saisi par erreur : Sow revient en attente.
    let (rs, vs) = candidats(&pool, ctx, m.annee)
        .await
        .expect("candidats")
        .into_iter()
        .find(|c| c.inscription == sow)
        .and_then(|c| c.releve)
        .expect("relevé de Sow");
    assert!(
        retirer_releve(&pool, ctx, rs, vs)
            .await
            .expect("retirer")
            .decision_remise_en_attente
    );
    assert_eq!(
        decision(&pool, sow).await,
        ("en_attente_examen".into(), None)
    );
    // Saisi de nouveau, il repasse.
    let b = enregistrer_releves(&pool, ctx, &demande(&m, vec![ligne(sow)]))
        .await
        .expect("de nouveau");
    assert_eq!(b.admis, [sow]);

    // Bah réinscrit en 7e : son relevé ne se retire plus.
    reinscrire(&pool, ctx, suivante, &[bah])
        .await
        .expect("réinscrire Bah");
    assert_eq!(
        code(retirer_releve(&pool, ctx, id, v).await),
        "DEJA_REINSCRIT"
    );
}
