//! M11a : examens blancs (D109, D110, D-047). Une session pour le CM2, deux classes, deux
//! épreuves ; lancement, notes, publication, correction, réouverture de la période.

mod commun;

use coeur::Famille;
use coeur::annee::classes::attribuer;
use coeur::evaluation::notes::{LigneNote, saisir_notes};
use coeur::evaluation::periodes::{cloturer_periode, fermer_reouverture, rouvrir_periode};
use coeur::evaluation::{DemandePonderation, ponderer};
use coeur::examens::blancs::{
    DemandeEpreuve, DemandeSession, ResultatVue, ajouter_epreuve, creer_session, lancer_session,
    publier_session, resultats, retirer_epreuve, rouvrir_session, sessions,
};
use coeur::portail::dossier::{dossier, page};
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use commun::notes::{Monde, c, code, eleve, notee, noter, preparer, statut};
use commun::{compter, executer, refus};
use domaine::enums::{StatutNote, StatutResultatExamen, StatutSessionExamen};
use domaine::id::{
    EnseignantId, EvaluationId, InscriptionId, ProgrammeId, SessionExamenBlancId, TuteurId,
};
use sqlx::PgPool;
use time::Date;
use time::macros::{date, datetime};
use uuid::Uuid;

fn session(m: &Monde, libelle: &str, du: Date, au: Date, compte: bool) -> DemandeSession {
    DemandeSession {
        annee: m.annee,
        libelle: libelle.into(),
        niveau: "CM2".into(),
        serie: None,
        date_debut: du,
        date_fin: au,
        compte_dans_moyennes: compte,
    }
}

fn epreuve(
    matiere: &str,
    jour: Date,
    coefficient: Option<&str>,
    sur: Option<&str>,
) -> DemandeEpreuve {
    DemandeEpreuve {
        matiere: matiere.into(),
        coefficient: coefficient.map(Into::into),
        date: jour,
        heure_debut: None,
        heure_fin: None,
        note_sur: sur.map(Into::into),
        correcteur: None,
    }
}

async fn version(pool: &PgPool, s: SessionExamenBlancId) -> i64 {
    sqlx::query_scalar("SELECT version FROM session_examen_blanc WHERE id = $1")
        .bind(s.0)
        .fetch_one(pool)
        .await
        .expect("version")
}

/// L'évaluation d'une épreuve (par sa matière) dans une classe.
async fn evaluation_de(
    pool: &PgPool,
    s: SessionExamenBlancId,
    matiere: &str,
    classe: Uuid,
) -> EvaluationId {
    EvaluationId(
        sqlx::query_scalar(
            "SELECT v.id FROM evaluation v
               JOIN epreuve_examen_blanc e ON e.id = v.epreuve_examen_blanc_id
               JOIN matiere m ON m.id = e.matiere_id
              WHERE e.session_id = $1 AND m.code = $2 AND v.classe_id = $3 AND v.deleted_at IS NULL",
        )
        .bind(s.0)
        .bind(matiere)
        .bind(classe)
        .fetch_one(pool)
        .await
        .expect("évaluation"),
    )
}

async fn version_note(pool: &PgPool, e: EvaluationId, i: InscriptionId) -> i64 {
    sqlx::query_scalar("SELECT version FROM note WHERE evaluation_id = $1 AND inscription_id = $2")
        .bind(e.0)
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("note")
}

/// Nom, moyenne, rang, mention.
type Ligne = (String, Option<String>, Option<u32>, Option<String>);

fn rangs(r: &[ResultatVue]) -> Vec<Ligne> {
    r.iter()
        .map(|r| {
            (
                r.nom.clone(),
                r.moyenne.map(|m| m.to_string()),
                r.rang,
                r.mention.clone(),
            )
        })
        .collect()
}

/// Le CM2 B reçoit ses attributions (maths : Touré, sans compte ; français : Sylla) et Sow.
async fn completer_cm2b(pool: &PgPool, m: &Monde) -> (InscriptionId, EnseignantId) {
    let programme = |code: &'static str| async move {
        ProgrammeId(
            sqlx::query_scalar(
                "SELECT g.id FROM programme g JOIN matiere x ON x.id = g.matiere_id WHERE x.code = $1",
            )
            .bind(code)
            .fetch_one(pool)
            .await
            .expect("programme"),
        )
    };
    let toure = EnseignantId(
        sqlx::query_scalar("SELECT id FROM enseignant WHERE nom = 'Touré'")
            .fetch_one(pool)
            .await
            .expect("Touré"),
    );
    attribuer(pool, &m.ctx, m.cm2b, programme("MATH").await, toure)
        .await
        .expect("maths CM2 B");
    attribuer(pool, &m.ctx, m.cm2b, programme("FR").await, m.fiche_prof)
        .await
        .expect("français CM2 B");
    (eleve(pool, &m.ctx, m.annee, "Sow", m.cm2b).await, toure)
}

async fn ponderer_examens(pool: &PgPool, m: &Monde) {
    ponderer(
        pool,
        &m.ctx,
        &DemandePonderation {
            annee: m.annee,
            cycle: "PRIMAIRE".into(),
            type_evaluation: "EXAMEN_BLANC".into(),
            poids: "1".into(),
        },
    )
    .await
    .expect("pondérer");
}

/// D110 : préparation (droits, période, poids, épreuves au programme et dans la session) ;
/// lancement (attributions manquantes listées, une évaluation par classe et par épreuve,
/// épreuves figées) ; notes par le correcteur ou l'enseignant ; publication (moyenne avec les
/// coefficients des épreuves, absent 0, dispensé hors calcul, rang sur toute la session,
/// mention) ; résultats figés ; correction par réouverture de la session ; résultats refaits
/// après une réouverture de la période.
#[sqlx::test(migrations = false)]
async fn session_d_examen_blanc(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let (du, au) = (date!(2026 - 12 - 01), date!(2026 - 12 - 05));
    let s1 = session(&m, "CM2 blanc n°1", du, au, true);

    let e = creer_session(&pool, &m.prof, &s1).await.expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
    assert_eq!(
        code(creer_session(&pool, ctx, &s1).await),
        "EXAMEN_BLANC_NON_PONDERE"
    );
    // Hors de la période : le 1er trimestre finit le 20 décembre.
    assert_eq!(
        code(
            creer_session(
                &pool,
                ctx,
                &session(&m, "X", du, date!(2026 - 12 - 28), false)
            )
            .await
        ),
        "SESSION_HORS_PERIODE"
    );
    assert_eq!(
        code(
            creer_session(
                &pool,
                ctx,
                &session(&m, "X", date!(2026 - 12 - 22), date!(2026 - 12 - 23), false)
            )
            .await
        ),
        "SESSION_HORS_PERIODE"
    );
    ponderer_examens(&pool, &m).await;
    let s = creer_session(&pool, ctx, &s1).await.expect("session");
    assert_eq!(
        code(creer_session(&pool, ctx, &s1).await),
        "LIBELLE_DEJA_UTILISE"
    );

    // Épreuves : maths (coefficient du programme, 4 ; sur la base, 20), français sur 10,
    // coefficient 1, corrigé par Sylla.
    ajouter_epreuve(&pool, ctx, s, &epreuve("MATH", du, None, None))
        .await
        .expect("maths");
    let mut fr = epreuve("FR", date!(2026 - 12 - 02), Some("1"), Some("10"));
    fr.correcteur = Some(m.fiche_prof);
    ajouter_epreuve(&pool, ctx, s, &fr).await.expect("français");
    assert_eq!(
        code(ajouter_epreuve(&pool, ctx, s, &epreuve("MATH", du, None, None)).await),
        "EPREUVE_EXISTANTE"
    );
    assert_eq!(
        code(ajouter_epreuve(&pool, ctx, s, &epreuve("ANG", du, None, None)).await),
        "EPREUVE_HORS_PROGRAMME"
    );
    assert_eq!(
        code(
            ajouter_epreuve(
                &pool,
                ctx,
                s,
                &epreuve("FR", date!(2026 - 12 - 10), None, None)
            )
            .await
        ),
        "EPREUVE_HORS_SESSION"
    );
    let vue = sessions(&pool, &m.prof, m.annee).await.expect("sessions");
    assert_eq!(vue.len(), 1);
    let (maths, francais) = (&vue[0].epreuves[0], &vue[0].epreuves[1]);
    assert_eq!(
        (maths.matiere.as_str(), maths.coefficient, maths.note_sur),
        ("Mathématiques", c(400), c(2000))
    );
    assert_eq!(francais.correcteur.as_deref(), Some("Sylla Fanta"));

    // Lancer : version, puis les attributions du CM2 B manquent.
    let v = version(&pool, s).await;
    assert_eq!(
        code(lancer_session(&pool, ctx, s, v - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let e = lancer_session(&pool, ctx, s, v).await.expect_err("manques");
    assert_eq!(e.code(), "ATTRIBUTIONS_MANQUANTES");
    assert!(
        e.message_utilisateur().contains("CM2 B : Mathématiques"),
        "{}",
        e.message_utilisateur()
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM evaluation").await, 0);
    let (sow, _toure) = completer_cm2b(&pool, &m).await;
    let l = lancer_session(&pool, ctx, s, v).await.expect("lancer");
    assert_eq!((l.classes, l.evaluations), (2, 4));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM evaluation e JOIN type_evaluation t ON t.id = e.type_evaluation_id WHERE t.code = 'EXAMEN_BLANC' AND e.compte_dans_moyenne").await,
        4
    );
    // Lancée : épreuves et évaluations figées.
    assert_eq!(
        code(ajouter_epreuve(&pool, ctx, s, &epreuve("FR", du, None, None)).await),
        "SESSION_LANCEE"
    );
    assert_eq!(
        code(retirer_epreuve(&pool, ctx, francais.id).await),
        "SESSION_LANCEE"
    );
    assert_eq!(
        refus(&pool, "UPDATE evaluation SET libelle = 'x'")
            .await
            .code(),
        "EVALUATION_D_EXAMEN_BLANC"
    );
    assert_eq!(
        refus(
            &pool,
            "UPDATE session_examen_blanc SET date_fin = '2026-12-06'"
        )
        .await
        .code(),
        "SESSION_LANCEE"
    );

    // Notes : maths CM2 A par Sylla (sa classe) ; français par Sylla, correcteur désigné ;
    // maths CM2 B : pas la sienne, refusé ; le directeur la saisit.
    let (ma, fa) = (
        evaluation_de(&pool, s, "MATH", m.cm2a.0).await,
        evaluation_de(&pool, s, "FR", m.cm2a.0).await,
    );
    let (mb, fb) = (
        evaluation_de(&pool, s, "MATH", m.cm2b.0).await,
        evaluation_de(&pool, s, "FR", m.cm2b.0).await,
    );
    noter(&pool, &m.prof, ma, &[notee(bah, "14"), notee(camara, "10")]).await;
    noter(
        &pool,
        &m.prof,
        fa,
        &[
            notee(bah, "8"),
            statut(camara, StatutNote::Absent),
            notee(diallo, "5"),
        ],
    )
    .await;
    noter(&pool, &m.prof, fb, &[notee(sow, "9")]).await;
    let e = saisir_notes(&pool, &m.prof, mb, &[notee(sow, "16")])
        .await
        .expect_err("pas sa classe");
    assert_eq!(e.famille(), Famille::Interdit);
    noter(&pool, ctx, mb, &[notee(sow, "16")]).await;

    // Publier : Sow (64 + 18) / 5 = 16,4 ; Bah (56 + 16) / 5 = 14,4 ; Diallo sans note de maths,
    // 5/10 → 10 ; Camara absent en français (0) : 40 / 5 = 8.
    let v = version(&pool, s).await;
    let p = publier_session(&pool, ctx, s, v).await.expect("publier");
    assert_eq!((p.resultats, p.sans_moyenne), (4, 0));
    let r = resultats(&pool, ctx, s, false).await.expect("résultats");
    assert_eq!(
        rangs(&r),
        [
            (
                "Sow".into(),
                Some("16,4".into()),
                Some(1),
                Some("Très bien".into())
            ),
            (
                "Bah".into(),
                Some("14,4".into()),
                Some(2),
                Some("Bien".into())
            ),
            (
                "Diallo".into(),
                Some("10".into()),
                Some(3),
                Some("Passable".into())
            ),
            (
                "Camara".into(),
                Some("8".into()),
                Some(4),
                Some("Insuffisant".into())
            ),
        ]
    );
    assert_eq!(r[0].classe, "CM2 B");
    // Le portail : la mère de Bah voit son résultat, rien de celui des autres.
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
    assert_eq!(vu.examens_blancs.len(), 1);
    let b = &vu.examens_blancs[0];
    assert_eq!(
        (
            b.session.as_str(),
            b.moyenne,
            b.rang,
            b.candidats,
            b.mention.as_deref()
        ),
        ("CM2 blanc n°1", Some(c(1440)), Some(2), 4, Some("Bien"))
    );
    // La page de la famille (D-115).
    let le = datetime!(2026-12-15 09:00 UTC);
    let vue = page(&pool, mere, bah, "examens", None, le)
        .await
        .expect("page");
    assert_eq!((vue.groupes.len(), vue.vide), (1, None));
    assert_eq!(vue.groupes[0].titre, "Examens blancs");
    let l = &vue.groupes[0].lignes[0];
    assert_eq!(
        (
            l.titre.as_str(),
            l.detail.as_deref(),
            l.valeur.as_deref(),
            l.sous_valeur.as_deref(),
            l.ton
        ),
        (
            "CM2 blanc n°1",
            Some("1er trimestre · 2e sur 4 · Bien"),
            Some("14,40"),
            Some("sur 20"),
            "bon"
        )
    );
    // Dans ses notes, l'épreuve se lit une fois : type, session, date ; la matière est le titre.
    let vue = page(&pool, mere, bah, "note", None, le)
        .await
        .expect("page");
    let l = &vue.groupes[0].lignes[1];
    assert_eq!(
        (l.titre.as_str(), l.detail.as_deref()),
        (
            "Mathématiques",
            Some("Examen blanc · CM2 blanc n°1 · mardi 01/12/2026")
        )
    );
    let d = dossier(&pool, mere, bah, le).await.expect("dossier");
    let r = d.rubriques.iter().find(|f| f.genre == "examens");
    assert_eq!(r.map(|f| f.texte.as_str()), Some("1 résultat"));
    assert_eq!(
        code(lecture::examens(&pool, mere, camara).await),
        "INTROUVABLE"
    );
    // Publiée : plus de note, résultats figés.
    let e = saisir_notes(
        &pool,
        ctx,
        fa,
        &[LigneNote {
            version: Some(version_note(&pool, fa, camara).await),
            ..notee(camara, "6")
        }],
    )
    .await
    .expect_err("publiée");
    assert_eq!(e.code(), "SESSION_PUBLIEE");
    assert_eq!(
        refus(&pool, "UPDATE resultat_examen_blanc SET rang = 9")
            .await
            .code(),
        "RESULTAT_FIGE"
    );

    // Corriger : rouvrir (résultats annulés, gardés), la note de Camara, republier.
    assert_eq!(
        code(rouvrir_session(&pool, ctx, s, v).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let v = rouvrir_session(&pool, ctx, s, p.version)
        .await
        .expect("rouvrir");
    assert!(
        resultats(&pool, ctx, s, false)
            .await
            .expect("résultats")
            .is_empty()
    );
    // Rouverte : plus rien au portail jusqu'à la republication.
    assert!(
        lecture::examens(&pool, mere, bah)
            .await
            .expect("portail")
            .examens_blancs
            .is_empty()
    );
    noter(
        &pool,
        ctx,
        fa,
        &[LigneNote {
            version: Some(version_note(&pool, fa, camara).await),
            ..notee(camara, "6")
        }],
    )
    .await;
    let p = publier_session(&pool, ctx, s, v).await.expect("republier");
    let r = resultats(&pool, ctx, s, false).await.expect("résultats");
    assert_eq!(
        rangs(&r)[2],
        (
            "Camara".into(),
            Some("10,4".into()),
            Some(3),
            Some("Passable".into())
        )
    );
    let tout = resultats(&pool, ctx, s, true).await.expect("historique");
    assert_eq!(tout.len(), 8);
    assert_eq!(
        tout.iter()
            .filter(|r| r.statut == StatutResultatExamen::Annule)
            .count(),
        4
    );

    // Réouverture de la période : la note de Bah corrigée, les résultats refaits à la fermeture.
    cloturer_periode(&pool, ctx, m.t1, true)
        .await
        .expect("clôturer");
    let o = rouvrir_periode(&pool, ctx, m.t1, m.cm2a, "Erreur de report")
        .await
        .expect("rouvrir");
    noter(
        &pool,
        ctx,
        ma,
        &[LigneNote {
            version: Some(version_note(&pool, ma, bah).await),
            ..notee(bah, "18")
        }],
    )
    .await;
    let f = fermer_reouverture(&pool, ctx, o.id).await.expect("fermer");
    assert_eq!(f.examens_blancs_refaits, 1);
    let r = resultats(&pool, ctx, s, false).await.expect("résultats");
    assert_eq!(
        rangs(&r)[0],
        (
            "Bah".into(),
            Some("17,6".into()),
            Some(1),
            Some("Très bien".into())
        )
    );
    // Rien n'a changé : une seconde réouverture ne refait rien.
    let o = rouvrir_periode(&pool, ctx, m.t1, m.cm2a, "Vérification")
        .await
        .expect("rouvrir");
    assert_eq!(
        fermer_reouverture(&pool, ctx, o.id)
            .await
            .expect("fermer")
            .examens_blancs_refaits,
        0
    );
    assert_eq!(
        sessions(&pool, ctx, m.annee).await.expect("sessions")[0].statut,
        StatutSessionExamen::Publiee
    );
    let _ = p;
}

/// Une session hors des moyennes n'a pas besoin de poids ; un élève sans aucune note n'a ni
/// moyenne ni rang ; deux publications en même temps n'écrivent qu'une série de résultats.
#[sqlx::test(migrations = false)]
async fn hors_moyennes_et_publications_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    executer(
        &pool,
        "UPDATE classe SET deleted_at = now() WHERE nom = 'CM2 B'",
    )
    .await;
    for tour in 0..4 {
        let du = date!(2026 - 11 - 02) + time::Duration::days(tour * 7);
        let s = creer_session(
            &pool,
            ctx,
            &session(&m, &format!("Blanc {tour}"), du, du, false),
        )
        .await
        .expect("session");
        ajouter_epreuve(&pool, ctx, s, &epreuve("MATH", du, None, None))
            .await
            .expect("maths");
        let v = version(&pool, s).await;
        lancer_session(&pool, ctx, s, v).await.expect("lancer");
        let ma = evaluation_de(&pool, s, "MATH", m.cm2a.0).await;
        noter(&pool, &m.prof, ma, &[notee(bah, "12"), notee(camara, "12")]).await;
        let v = version(&pool, s).await;
        let (a, b) = tokio::join!(
            publier_session(&pool, ctx, s, v),
            publier_session(&pool, ctx, s, v)
        );
        assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
        let r = resultats(&pool, ctx, s, true).await.expect("résultats");
        // Bah et Camara ex aequo, premiers ; Diallo sans note : ni moyenne ni rang.
        assert_eq!(r.len(), 3, "{r:?}");
        assert_eq!(
            r.iter()
                .map(|r| (r.rang, r.moyenne.is_some()))
                .collect::<Vec<_>>(),
            [(Some(1), true), (Some(1), true), (None, false)]
        );
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM evaluation WHERE compte_dans_moyenne"
        )
        .await,
        0
    );
}

/// Le message aux familles (D-047) : un résultat publié est dit une fois ; la session rouverte,
/// le message se retire ; republiée, un nouveau message part.
#[sqlx::test(migrations = false)]
async fn message_des_resultats(pool: PgPool) {
    use coeur::messages::automatiques::{RapportPasse, passe_des_messages};
    use coeur::messages::reglages::{FicheModele, creer_modele};
    use coeur::messages::regles::{ReglageNotification, regler_notification};
    use domaine::enums::{Canal, DestinatairesRegle, Evenement, Regroupement};
    use time::macros::datetime;

    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    executer(
        &pool,
        "UPDATE classe SET deleted_at = now() WHERE nom = 'CM2 B'",
    )
    .await;
    let e = Evenement::ResultatExamenBlanc;
    let (objet, texte) = e.texte_propose();
    let modele = creer_modele(
        &pool,
        ctx,
        &FicheModele {
            nom: "Examen blanc".into(),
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
        ctx,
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
    let midi = datetime!(2026-11-20 12:00 UTC);
    let passe = || async { passe_des_messages(&pool, midi).await.expect("passe") };

    let du = date!(2026 - 11 - 16);
    let s = creer_session(&pool, ctx, &session(&m, "Blanc", du, du, false))
        .await
        .expect("session");
    ajouter_epreuve(&pool, ctx, s, &epreuve("MATH", du, None, None))
        .await
        .expect("maths");
    lancer_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("lancer");
    let ma = evaluation_de(&pool, s, "MATH", m.cm2a.0).await;
    noter(&pool, &m.prof, ma, &[notee(m.eleves[0], "12")]).await;
    assert_eq!(
        passe().await,
        RapportPasse {
            crees: 0,
            annules: 0
        }
    );
    let p = publier_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("publier");
    assert_eq!(
        passe().await,
        RapportPasse {
            crees: 3,
            annules: 0
        }
    );
    assert_eq!(
        passe().await,
        RapportPasse {
            crees: 0,
            annules: 0
        }
    );
    let v = rouvrir_session(&pool, ctx, s, p.version)
        .await
        .expect("rouvrir");
    assert_eq!(
        passe().await,
        RapportPasse {
            crees: 0,
            annules: 3
        }
    );
    publier_session(&pool, ctx, s, v).await.expect("republier");
    assert_eq!(
        passe().await,
        RapportPasse {
            crees: 3,
            annules: 0
        }
    );
    let texte: String = sqlx::query_scalar(
        "SELECT contenu FROM message WHERE statut <> 'annule' ORDER BY created_at LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("message");
    assert!(
        texte.starts_with("Les résultats de l'examen blanc de"),
        "{texte}"
    );
}
