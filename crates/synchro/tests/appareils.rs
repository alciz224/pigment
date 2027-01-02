//! T3 Y3 : les appareils de l'école (D-026) — inscription et clé, session, tirage selon le
//! rôle, gestes rejoués une seule fois, refus gardés, pannes, conflits tranchés (D38),
//! horloge (D174), routes HTTP du serveur d'école. Moteur seulement : l'appareil est simulé.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use std::collections::BTreeSet;

use coeur::acces::{DemandeAppareil, revoquer_appareil};
use coeur::contexte::Contexte;
use coeur::evaluation::creer_evaluation_identifiee;
use coeur::evaluation::notes::LigneNote;
use domaine::enums::TypeAppareil;
use domaine::id::{EvaluationId, InscriptionId};
use sqlx::PgPool;
use synchro::Ligne;
use synchro::appareil::{
    self, AppareilInscrit, fermer_session, inscrire_appareil, nouvelle_cle_appareil,
    ouvrir_session, reconnaitre_session,
};
use synchro::geste::{
    Accuse, Action, Choix, Geste, Statut, gestes_en_conflit, recevoir_gestes, trancher_geste,
};
use synchro::tirage::tirer;
use time::macros::date;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use commun::notes::{self, Monde};
use commun::{MOT_DE_PASSE, compter, executer};

fn code<T: std::fmt::Debug>(r: Result<T, coeur::Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

fn maintenant() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

async fn inscrire(pool: &PgPool, m: &Monde, code: &str) -> AppareilInscrit {
    inscrire_appareil(
        pool,
        &m.ctx,
        &DemandeAppareil {
            nom: format!("Tablette {code}"),
            code: code.into(),
            type_appareil: TypeAppareil::Mobile,
        },
    )
    .await
    .expect("inscrire l'appareil")
}

/// Le contexte d'une personne connectée sur un appareil neuf.
async fn sur_appareil(pool: &PgPool, m: &Monde, code: &str, identifiant: &str) -> Contexte {
    let a = inscrire(pool, m, code).await;
    let s = ouvrir_session(pool, &a.cle, identifiant, MOT_DE_PASSE, maintenant())
        .await
        .expect("session");
    reconnaitre_session(pool, &s.jeton, maintenant())
        .await
        .expect("reconnaître")
        .0
}

const DIRECTEUR: &str = "622000111";
const PROF: &str = "622000555";

fn horloge() -> appareil::Horloge {
    appareil::Horloge {
        ecart_secondes: 0,
        a_regler: false,
    }
}

fn geste(action: Action) -> Geste {
    Geste {
        cle: Uuid::now_v7(),
        fait_le: maintenant(),
        action,
    }
}

fn saisie(evaluation: EvaluationId, lignes: Vec<LigneNote>) -> Geste {
    geste(Action::SaisirNotes { evaluation, lignes })
}

fn version(l: LigneNote, v: i64) -> LigneNote {
    LigneNote {
        version: Some(v),
        ..l
    }
}

async fn recevoir(pool: &PgPool, ctx: &Contexte, gestes: &[Geste]) -> Vec<Accuse> {
    recevoir_gestes(pool, ctx, horloge(), gestes)
        .await
        .expect("recevoir")
}

/// Tout ce que l'appareil reçoit, depuis zéro, lot après lot ; et l'empreinte du périmètre.
async fn tout_tirer(pool: &PgPool, ctx: &Contexte) -> (Vec<Ligne>, String, i64) {
    let mut lignes = Vec::new();
    let mut depuis = 0;
    let mut perimetre: Option<String> = None;
    loop {
        let t = tirer(pool, ctx, depuis, perimetre.as_deref(), 50)
            .await
            .expect("tirer");
        if t.reinitialiser {
            lignes.clear();
        }
        perimetre = Some(t.perimetre);
        if t.paquet.vide() {
            return (lignes, perimetre.expect("périmètre"), depuis);
        }
        depuis = t.paquet.jusqu_a;
        lignes.extend(t.paquet.lignes);
    }
}

fn ids(lignes: &[Ligne], table: &str) -> BTreeSet<Uuid> {
    lignes
        .iter()
        .filter(|l| l.table == table)
        .map(|l| l.id)
        .collect()
}

/// D-026 (1, 2) : la clé ouvre une session ; le serveur ne garde que des empreintes ; une
/// nouvelle clé ferme les sessions ; un appareil révoqué n'ouvre plus rien.
#[sqlx::test(migrations = false)]
async fn un_appareil_inscrit_ouvre_une_session_et_rien_d_autre(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let a = inscrire(&pool, &m, "T01").await;
    assert_eq!(a.ecole, m.ctx.ecole_id);
    assert_eq!(a.cle.len(), 64);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM cle_appareil WHERE empreinte = '{}'",
                a.cle
            )
        )
        .await,
        0,
        "la clé elle-même n'est pas gardée"
    );
    // Sans le droit, pas d'inscription.
    let r = inscrire_appareil(
        &pool,
        &m.prof,
        &DemandeAppareil {
            nom: "Tablette pirate".into(),
            code: "T99".into(),
            type_appareil: TypeAppareil::Mobile,
        },
    )
    .await;
    assert_eq!(code(r), "INTERDIT");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM appareil WHERE code = 'T99'").await,
        0
    );

    let s = ouvrir_session(&pool, &a.cle, PROF, MOT_DE_PASSE, maintenant())
        .await
        .expect("session");
    assert_eq!(s.appareil, a.appareil);
    assert_eq!(s.utilisateur, m.prof.utilisateur_id);
    assert!(s.expire_le > maintenant() + Duration::days(29));
    let (ctx, h) = reconnaitre_session(&pool, &s.jeton, maintenant())
        .await
        .expect("reconnaître");
    assert_eq!(ctx.appareil_id, a.appareil);
    assert_eq!(ctx.utilisateur_id, m.prof.utilisateur_id);
    assert!(!h.a_regler);

    let inconnue = "0".repeat(64);
    assert_eq!(
        code(ouvrir_session(&pool, &inconnue, PROF, MOT_DE_PASSE, maintenant()).await),
        "CLE_APPAREIL_INCONNUE"
    );
    assert_eq!(
        code(ouvrir_session(&pool, "pas une clé", PROF, MOT_DE_PASSE, maintenant()).await),
        "CLE_APPAREIL_INCONNUE"
    );
    assert_eq!(
        code(ouvrir_session(&pool, &a.cle, PROF, "mauvais-mot", maintenant()).await),
        "IDENTIFIANTS_INCORRECTS"
    );
    assert_eq!(
        code(reconnaitre_session(&pool, &"f".repeat(64), maintenant()).await),
        "SESSION_EXPIREE"
    );

    // Une session expirée ne passe plus.
    executer(
        &pool,
        "UPDATE session_appareil SET ouverte_le = now() - interval '31 days',
                                     expire_le = now() - interval '1 day'",
    )
    .await;
    assert_eq!(
        code(reconnaitre_session(&pool, &s.jeton, maintenant()).await),
        "SESSION_EXPIREE"
    );

    // Nouvelle clé : l'ancienne ne vaut plus, la session en cours est fermée.
    let s = ouvrir_session(&pool, &a.cle, PROF, MOT_DE_PASSE, maintenant())
        .await
        .expect("session");
    let nouvelle = nouvelle_cle_appareil(&pool, &m.ctx, "T01")
        .await
        .expect("nouvelle clé");
    assert_ne!(nouvelle, a.cle);
    assert_eq!(
        code(reconnaitre_session(&pool, &s.jeton, maintenant()).await),
        "SESSION_EXPIREE"
    );
    assert_eq!(
        code(ouvrir_session(&pool, &a.cle, PROF, MOT_DE_PASSE, maintenant()).await),
        "CLE_APPAREIL_INCONNUE"
    );
    let s = ouvrir_session(&pool, &nouvelle, PROF, MOT_DE_PASSE, maintenant())
        .await
        .expect("session avec la nouvelle clé");

    // Déconnexion.
    let s2 = ouvrir_session(&pool, &nouvelle, PROF, MOT_DE_PASSE, maintenant())
        .await
        .expect("seconde session");
    fermer_session(&pool, &s2.jeton).await.expect("fermer");
    assert_eq!(
        code(reconnaitre_session(&pool, &s2.jeton, maintenant()).await),
        "SESSION_EXPIREE"
    );

    // Révoqué : la session en cours ne passe plus, et rien ne s'ouvre.
    revoquer_appareil(&pool, &m.ctx, "T01")
        .await
        .expect("révoquer");
    assert_eq!(
        code(reconnaitre_session(&pool, &s.jeton, maintenant()).await),
        "APPAREIL_NON_AUTORISE"
    );
    assert_eq!(
        code(ouvrir_session(&pool, &nouvelle, PROF, MOT_DE_PASSE, maintenant()).await),
        "APPAREIL_NON_AUTORISE"
    );
    assert_eq!(
        code(nouvelle_cle_appareil(&pool, &m.ctx, "T01").await),
        "APPAREIL_DEJA_REVOQUE"
    );
    assert_eq!(
        code(nouvelle_cle_appareil(&pool, &m.ctx, "T77").await),
        "INTROUVABLE"
    );
}

/// D174 : l'écart d'horloge est noté sur l'appareil et sur chaque geste ; au-delà de cinq
/// minutes, la réponse demande de régler l'heure.
#[sqlx::test(migrations = false)]
async fn l_horloge_de_l_appareil_est_notee(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let a = inscrire(&pool, &m, "T01").await;
    let s = ouvrir_session(
        &pool,
        &a.cle,
        PROF,
        MOT_DE_PASSE,
        maintenant() + Duration::minutes(2),
    )
    .await
    .expect("session");
    assert!(!s.horloge.a_regler);
    assert!(
        (110..=130).contains(&s.horloge.ecart_secondes),
        "{:?}",
        s.horloge
    );

    let (ctx, h) = reconnaitre_session(&pool, &s.jeton, maintenant() - Duration::minutes(10))
        .await
        .expect("reconnaître");
    assert!(h.a_regler);
    assert!((-610..=-590).contains(&h.ecart_secondes), "{h:?}");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM etat_appareil WHERE appareil_id = '{}'
                    AND ecart_horloge_secondes BETWEEN -610 AND -590",
                a.appareil.0
            )
        )
        .await,
        1
    );
    let e = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    let g = saisie(e, vec![notes::notee(m.eleves[0], "12")]);
    let acc = recevoir_gestes(&pool, &ctx, h, std::slice::from_ref(&g))
        .await
        .expect("recevoir");
    assert_eq!(acc[0].statut, Statut::Applique);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM geste_recu WHERE cle = '{}' AND ecart_horloge_secondes = {}",
                g.cle, h.ecart_secondes
            )
        )
        .await,
        1
    );
}

/// D-026 (3), choix du porteur du projet : chacun reçoit selon son rôle ; aucune empreinte de
/// mot de passe ne part.
#[sqlx::test(migrations = false)]
async fn chacun_recoit_selon_son_role(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    // Un élève d'une autre classe, une évaluation d'une autre matière, des notes.
    let ailleurs = notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let maths = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    notes::noter(&pool, &m.prof, maths, &[notes::notee(m.eleves[0], "14")]).await;
    let francais =
        notes::evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 10 - 13)).await;
    notes::noter(&pool, &m.ctx, francais, &[notes::notee(m.eleves[1], "9")]).await;
    // Un élève parti : l'enseignant voit qu'il est parti, pas pourquoi (D-109).
    let motif = "La famille ne peut plus payer";
    coeur::scolarite::eleves::noter_arret(
        &pool,
        &m.ctx,
        m.eleves[2],
        Some(date!(2026 - 10 - 20)),
        Some(motif),
    )
    .await
    .expect("arrêt");

    let directeur = sur_appareil(&pool, &m, "T01", DIRECTEUR).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let (d, _, _) = tout_tirer(&pool, &directeur).await;
    let (p, _, _) = tout_tirer(&pool, &prof).await;

    for lignes in [&d, &p] {
        let texte = serde_json::to_string(lignes).expect("json");
        assert!(
            !texte.contains("mot_de_passe_hash"),
            "empreinte de mot de passe partie"
        );
        assert!(!texte.contains("code_activation_hash"));
        assert!(
            !texte.contains("$argon2"),
            "empreinte de mot de passe partie"
        );
        for table in [
            "journal_modification",
            "cle_appareil",
            "session_appareil",
            "geste_recu",
        ] {
            assert!(ids(lignes, table).is_empty(), "table locale {table} partie");
        }
        // Pour tous : référentiels et structure.
        for table in [
            "niveau",
            "matiere",
            "classe",
            "attribution",
            "enseignant",
            "programme",
        ] {
            assert!(!ids(lignes, table).is_empty(), "{table} manque");
        }
    }

    let texte = |l: &Vec<Ligne>| serde_json::to_string(l).expect("json");
    assert!(texte(&d).contains(motif));
    assert!(!texte(&p).contains(motif) && texte(&p).contains("2026-10-20"));

    // La direction : toute la scolarité, tuteurs compris, toutes les notes, tous les comptes.
    let inscriptions_d = ids(&d, "inscription");
    assert!(inscriptions_d.contains(&ailleurs.0));
    assert_eq!(inscriptions_d.len(), 4);
    assert_eq!(ids(&d, "eleve").len(), 4);
    assert_eq!(ids(&d, "tuteur").len(), 4);
    assert_eq!(ids(&d, "tutelle").len(), 4);
    assert_eq!(ids(&d, "evaluation"), BTreeSet::from([maths.0, francais.0]));
    assert_eq!(ids(&d, "note").len(), 2);
    assert!(ids(&d, "utilisateur").contains(&m.prof.utilisateur_id.0));
    assert!(ids(&d, "affectation").len() >= 2);

    // L'enseignant : les élèves de sa classe, ses évaluations et leurs notes ; ni tuteurs, ni
    // l'autre matière, ni les autres comptes.
    let siennes: BTreeSet<Uuid> = m.eleves.iter().map(|i| i.0).collect();
    assert_eq!(ids(&p, "inscription"), siennes);
    assert_eq!(ids(&p, "eleve").len(), 3);
    assert_eq!(ids(&p, "matricule_ecole").len(), 3);
    assert!(ids(&p, "tuteur").is_empty());
    assert!(ids(&p, "tutelle").is_empty());
    assert_eq!(ids(&p, "evaluation"), BTreeSet::from([maths.0]));
    assert_eq!(ids(&p, "note").len(), 1);
    assert_eq!(
        ids(&p, "utilisateur"),
        BTreeSet::from([m.prof.utilisateur_id.0])
    );
    assert_eq!(ids(&p, "affectation").len(), 1);
    assert!(ids(&p, "historique_droit").is_empty());
}

/// D-026 (3) : quand le périmètre change (un élève arrive dans sa classe), l'appareil
/// recommence depuis zéro ; sinon il reprend où il en était.
#[sqlx::test(migrations = false)]
async fn le_perimetre_change_tout_recommence(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let (_, perimetre, depuis) = tout_tirer(&pool, &prof).await;

    // Rien de nouveau : rien à recevoir, pas de remise à zéro.
    let t = tirer(&pool, &prof, depuis, Some(&perimetre), 50)
        .await
        .expect("tirer");
    assert!(!t.reinitialiser);
    assert!(t.paquet.vide());

    // Un élève dans une autre classe : le périmètre de l'enseignant ne change pas, la ligne
    // ne lui parvient pas.
    notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let t = tirer(&pool, &prof, depuis, Some(&perimetre), 500)
        .await
        .expect("tirer");
    assert!(!t.reinitialiser);
    assert!(!t.paquet.vide());
    assert!(
        t.paquet
            .lignes
            .iter()
            .all(|l| l.table != "inscription" && l.table != "eleve")
    );
    let depuis = t.paquet.jusqu_a;

    // Un élève arrive dans sa classe : tout recommence.
    let nouveau = notes::eleve(&pool, &m.ctx, m.annee, "Keita", m.cm2a).await;
    let t = tirer(&pool, &prof, depuis, Some(&perimetre), 50)
        .await
        .expect("tirer");
    assert!(t.reinitialiser);
    assert_eq!(t.paquet.depuis, 0);
    assert_ne!(t.perimetre, perimetre);
    let (p, _, _) = tout_tirer(&pool, &prof).await;
    assert!(ids(&p, "inscription").contains(&nouveau.0));
    assert_eq!(ids(&p, "inscription").len(), 4);
}

/// T17, D-026 (4) : une évaluation créée hors réseau garde son identifiant, ses notes la
/// suivent ; un geste renvoyé (réponse perdue) ne s'applique pas deux fois.
#[sqlx::test(migrations = false)]
async fn un_geste_renvoye_ne_s_applique_qu_une_fois(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let id = EvaluationId(Uuid::now_v7());
    let file = vec![
        geste(Action::CreerEvaluation {
            evaluation: id,
            demande: notes::demande(
                m.maths,
                "DEVOIR",
                "Dictée de nombres",
                date!(2026 - 10 - 12),
                "20",
            ),
        }),
        saisie(
            id,
            m.eleves.iter().map(|i| notes::notee(*i, "13")).collect(),
        ),
    ];
    let acc = recevoir(&pool, &prof, &file).await;
    assert!(
        acc.iter()
            .all(|a| a.statut == Statut::Applique && !a.deja_recu),
        "{acc:?}"
    );
    let evaluation = format!("SELECT count(*) FROM evaluation WHERE id = '{}'", id.0);
    let notes_ = format!(
        "SELECT count(*) FROM note WHERE evaluation_id = '{}' AND deleted_at IS NULL",
        id.0
    );
    assert_eq!(compter(&pool, &evaluation).await, 1);
    assert_eq!(compter(&pool, &notes_).await, 3);
    // Auteur et appareil : la personne, sur son appareil.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM note WHERE evaluation_id = '{}' AND modifie_par = '{}'
                    AND appareil_id = '{}'",
                id.0, prof.utilisateur_id.0, prof.appareil_id.0
            )
        )
        .await,
        3
    );

    // Renvoyée telle quelle : mêmes accusés, rien de plus.
    let encore = recevoir(&pool, &prof, &file).await;
    assert!(encore.iter().all(|a| a.deja_recu));
    assert_eq!(
        encore
            .iter()
            .map(|a| (a.cle, a.statut, a.resultat.clone()))
            .collect::<Vec<_>>(),
        acc.iter()
            .map(|a| (a.cle, a.statut, a.resultat.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(compter(&pool, &evaluation).await, 1);
    assert_eq!(compter(&pool, &notes_).await, 3);

    // Appliqué, mais l'accusé s'est perdu avant d'être gardé (coupure) : pas rejoué.
    let id2 = EvaluationId(Uuid::now_v7());
    let g = geste(Action::CreerEvaluation {
        evaluation: id2,
        demande: notes::demande(m.maths, "DEVOIR", "Problèmes", date!(2026 - 10 - 14), "20"),
    });
    let Action::CreerEvaluation { demande, .. } = &g.action else {
        unreachable!()
    };
    creer_evaluation_identifiee(
        &pool,
        &Contexte {
            geste: Some(g.cle),
            ..prof
        },
        id2,
        demande,
    )
    .await
    .expect("appliqué une première fois");
    let acc = recevoir(&pool, &prof, std::slice::from_ref(&g)).await;
    assert_eq!(acc[0].statut, Statut::Applique);
    assert!(acc[0].deja_recu);
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT count(*) FROM evaluation WHERE id = '{}'", id2.0)
        )
        .await,
        1
    );

    // Le même geste envoyé deux fois en même temps : une seule application.
    for _ in 0..3 {
        let id3 = EvaluationId(Uuid::now_v7());
        let file = vec![
            geste(Action::CreerEvaluation {
                evaluation: id3,
                demande: notes::demande(m.maths, "DEVOIR", "Calcul", date!(2026 - 10 - 15), "20"),
            }),
            saisie(id3, vec![notes::notee(m.eleves[0], "11")]),
        ];
        let (a, b) = tokio::join!(
            recevoir_gestes(&pool, &prof, horloge(), &file),
            recevoir_gestes(&pool, &prof, horloge(), &file)
        );
        let (a, b) = (a.expect("a"), b.expect("b"));
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.statut, Statut::Applique, "{a:?} {b:?}");
            assert_eq!(y.statut, Statut::Applique, "{a:?} {b:?}");
        }
        assert_eq!(
            compter(
                &pool,
                &format!("SELECT count(*) FROM evaluation WHERE id = '{}'", id3.0)
            )
            .await,
            1
        );
        assert_eq!(
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM journal_modification j JOIN note n ON n.id = j.ligne_id
                      WHERE n.evaluation_id = '{}'",
                    id3.0
                )
            )
            .await,
            1,
            "la note n'est écrite qu'une fois"
        );
    }
}

/// T17 : un refus est gardé avec son motif, et rendu tel quel si le geste revient ; une
/// panne n'est pas un refus, et la suite de la file attend.
#[sqlx::test(migrations = false)]
async fn un_refus_est_garde_une_panne_se_reessaie(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    // Le français n'est pas à lui.
    let refuse = geste(Action::CreerEvaluation {
        evaluation: EvaluationId(Uuid::now_v7()),
        demande: notes::demande(m.francais, "DEVOIR", "Dictée", date!(2026 - 10 - 12), "20"),
    });
    let acc = recevoir(&pool, &prof, std::slice::from_ref(&refuse)).await;
    assert_eq!(acc[0].statut, Statut::Refuse);
    assert_eq!(acc[0].code.as_deref(), Some("INTERDIT"));
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM geste_recu WHERE cle = '{}' AND statut = 'refuse'
                    AND code = 'INTERDIT' AND nature = 'creer_evaluation'",
                refuse.cle
            )
        )
        .await,
        1
    );
    let encore = recevoir(&pool, &prof, std::slice::from_ref(&refuse)).await;
    assert_eq!(encore[0].statut, Statut::Refuse);
    assert!(encore[0].deja_recu);

    // Une note hors barème : la saisie passe pour le reste, le refus est dans le bilan.
    let e = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    let acc = recevoir(
        &pool,
        &prof,
        &[saisie(
            e,
            vec![
                notes::notee(m.eleves[0], "25"),
                notes::notee(m.eleves[1], "10"),
            ],
        )],
    )
    .await;
    assert_eq!(acc[0].statut, Statut::Applique);
    let r = acc[0].resultat.as_ref().expect("bilan");
    assert_eq!(r["enregistrees"].as_array().map(Vec::len), Some(1));
    assert_eq!(r["refus"].as_array().map(Vec::len), Some(1));

    // Panne (la table des évaluations est indisponible) : à réessayer, rien de gardé, et la
    // saisie qui suit attend.
    let id = EvaluationId(Uuid::now_v7());
    let file = vec![
        geste(Action::CreerEvaluation {
            evaluation: id,
            demande: notes::demande(m.maths, "COMPO", "Composition", date!(2026 - 11 - 20), "20"),
        }),
        saisie(id, vec![notes::notee(m.eleves[2], "15")]),
    ];
    executer(
        &pool,
        "ALTER TABLE evaluation RENAME TO evaluation_en_panne",
    )
    .await;
    let acc = recevoir(&pool, &prof, &file).await;
    executer(
        &pool,
        "ALTER TABLE evaluation_en_panne RENAME TO evaluation",
    )
    .await;
    assert!(
        acc.iter().all(|a| a.statut == Statut::AReessayer),
        "{acc:?}"
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM geste_recu WHERE cle IN ('{}', '{}')",
                file[0].cle, file[1].cle
            )
        )
        .await,
        0
    );
    let acc = recevoir(&pool, &prof, &file).await;
    assert!(
        acc.iter()
            .all(|a| a.statut == Statut::Applique && !a.deja_recu),
        "{acc:?}"
    );
}

/// Prépare un conflit (D38) : le professeur a lu la note de Bah (version 1) sur sa tablette ;
/// la direction la change ; la tablette envoie sa saisie. Renvoie le geste en conflit.
async fn un_conflit(pool: &PgPool, m: &Monde, prof: &Contexte, e: EvaluationId) -> Geste {
    notes::noter(pool, &m.prof, e, &[notes::notee(m.eleves[0], "10")]).await;
    let v = compter(
        pool,
        &format!(
            "SELECT version FROM note WHERE evaluation_id = '{}' AND inscription_id = '{}'
                AND deleted_at IS NULL",
            e.0, m.eleves[0].0
        ),
    )
    .await;
    notes::noter(
        pool,
        &m.ctx,
        e,
        &[version(notes::notee(m.eleves[0], "12"), v)],
    )
    .await;
    let g = saisie(
        e,
        vec![
            version(notes::notee(m.eleves[0], "16"), v),
            notes::notee(m.eleves[1], "8"),
        ],
    );
    let acc = recevoir(pool, prof, std::slice::from_ref(&g)).await;
    assert_eq!(acc[0].statut, Statut::Conflit, "{acc:?}");
    let r = acc[0].resultat.as_ref().expect("bilan");
    let conflits = r["conflits"].as_array().expect("conflits");
    assert_eq!(conflits.len(), 1);
    assert_eq!(conflits[0]["appareil"]["valeur"], "16");
    assert_eq!(conflits[0]["serveur"]["valeur"], "12.00");
    g
}

async fn valeur(pool: &PgPool, e: EvaluationId, i: InscriptionId) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT valeur::text FROM note WHERE evaluation_id = $1 AND inscription_id = $2
            AND deleted_at IS NULL",
    )
    .bind(e.0)
    .bind(i.0)
    .fetch_one(pool)
    .await
    .expect("note")
}

/// D38, D-026 (5) : une note changée entre-temps ne s'écrase pas ; la direction garde la
/// valeur du serveur ou applique celle de l'appareil ; l'auteur ne tranche pas.
#[sqlx::test(migrations = false)]
async fn un_conflit_se_tranche_dans_un_sens_ou_dans_l_autre(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let e = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    let g = un_conflit(&pool, &m, &prof, e).await;
    // Le reste de la saisie est passé ; la note en conflit n'a pas bougé.
    assert_eq!(valeur(&pool, e, m.eleves[1]).await, "8.00");
    assert_eq!(valeur(&pool, e, m.eleves[0]).await, "12.00");

    // Qui consulte, qui tranche.
    assert_eq!(code(gestes_en_conflit(&pool, &m.prof).await), "INTERDIT");
    assert_eq!(
        code(trancher_geste(&pool, &m.prof, g.cle, Choix::AppliquerAppareil).await),
        "INTERDIT"
    );
    let liste = gestes_en_conflit(&pool, &m.ctx).await.expect("liste");
    assert_eq!(liste.len(), 1);
    assert_eq!(liste[0].cle, g.cle);
    assert_eq!(liste[0].auteur, m.prof.utilisateur_id);

    // Garder la valeur du serveur.
    let a = trancher_geste(&pool, &m.ctx, g.cle, Choix::GarderServeur)
        .await
        .expect("trancher");
    assert_eq!(a.statut, Statut::Abandonne);
    assert_eq!(valeur(&pool, e, m.eleves[0]).await, "12.00");
    assert_eq!(
        code(trancher_geste(&pool, &m.ctx, g.cle, Choix::AppliquerAppareil).await),
        "GESTE_PAS_EN_CONFLIT"
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM geste_recu WHERE cle = '{}' AND resolu_par = '{}'
                    AND resolu_le IS NOT NULL",
                g.cle, m.ctx.utilisateur_id.0
            )
        )
        .await,
        1,
        "la décision est gardée"
    );
    // L'appareil qui renvoie le geste reçoit la décision.
    let acc = recevoir(&pool, &prof, std::slice::from_ref(&g)).await;
    assert_eq!(acc[0].statut, Statut::Abandonne);

    // Appliquer la valeur de l'appareil, sur une autre évaluation.
    let e2 = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 19)).await;
    let g2 = un_conflit(&pool, &m, &prof, e2).await;
    let a = trancher_geste(&pool, &m.ctx, g2.cle, Choix::AppliquerAppareil)
        .await
        .expect("trancher");
    assert_eq!(a.statut, Statut::Force);
    assert_eq!(valeur(&pool, e2, m.eleves[0]).await, "16.00");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM note WHERE evaluation_id = '{}' AND inscription_id = '{}'
                    AND modifie_par = '{}' AND deleted_at IS NULL",
                e2.0, m.eleves[0].0, m.ctx.utilisateur_id.0
            )
        )
        .await,
        1,
        "écrite sous l'identité de qui tranche"
    );
    assert_eq!(valeur(&pool, e2, m.eleves[1]).await, "8.00");
    assert!(
        gestes_en_conflit(&pool, &m.ctx)
            .await
            .expect("liste")
            .is_empty()
    );

    // Deux décisions en même temps : une seule passe.
    for n in 0..3 {
        let e3 = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 20)).await;
        let g3 = un_conflit(&pool, &m, &prof, e3).await;
        let (a, b) = tokio::join!(
            trancher_geste(&pool, &m.ctx, g3.cle, Choix::AppliquerAppareil),
            trancher_geste(&pool, &m.ctx, g3.cle, Choix::GarderServeur)
        );
        let passees = [a.is_ok(), b.is_ok()].iter().filter(|x| **x).count();
        assert_eq!(passees, 1, "essai {n} : {a:?} {b:?}");
        let refus = if a.is_err() { a } else { b };
        assert_eq!(code(refus), "GESTE_PAS_EN_CONFLIT");
    }

    // Le directeur qui saisit lui-même sur sa tablette ne tranche pas son propre conflit.
    let directeur = sur_appareil(&pool, &m, "T03", DIRECTEUR).await;
    let e4 = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 21)).await;
    let g4 = un_conflit(&pool, &m, &directeur, e4).await;
    assert_eq!(
        code(trancher_geste(&pool, &m.ctx, g4.cle, Choix::GarderServeur).await),
        "AUTEUR_DU_GESTE"
    );
}

/// Les routes du serveur d'école : session, tirage, gestes ; heure et jeton exigés.
#[sqlx::test(migrations = false)]
async fn les_routes_des_appareils(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let a = inscrire(&pool, &m, "T02").await;
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_ecole(pool.clone());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    // Le fournisseur de chiffrement de rustls, comme le fait `ClientCloud::nouveau`.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::new();
    let heure = maintenant()
        .format(&time::format_description::well_known::Rfc3339)
        .expect("heure");
    let corps =
        serde_json::json!({"cle": a.cle, "identifiant": PROF, "mot_de_passe": MOT_DE_PASSE});

    let r = client
        .post(format!("{adresse}/appareil/session"))
        .json(&corps)
        .send()
        .await
        .expect("envoi");
    assert_eq!(r.status(), 422, "sans l'heure de l'appareil");
    let r = client
        .post(format!("{adresse}/appareil/session"))
        .header("X-Heure-Appareil", &heure)
        .json(&serde_json::json!({"cle": "0".repeat(64), "identifiant": PROF, "mot_de_passe": MOT_DE_PASSE}))
        .send()
        .await
        .expect("envoi");
    assert_eq!(r.status(), 401);
    let s: appareil::Session = client
        .post(format!("{adresse}/appareil/session"))
        .header("X-Heure-Appareil", &heure)
        .json(&corps)
        .send()
        .await
        .expect("envoi")
        .json()
        .await
        .expect("session");

    let r = client
        .get(format!("{adresse}/appareil/tirage?depuis=0"))
        .header("X-Heure-Appareil", &heure)
        .send()
        .await
        .expect("envoi");
    assert_eq!(r.status(), 401, "sans jeton");
    let t: serde_json::Value = client
        .get(format!("{adresse}/appareil/tirage?depuis=0&limite=2000"))
        .header("X-Heure-Appareil", &heure)
        .bearer_auth(&s.jeton)
        .send()
        .await
        .expect("envoi")
        .json()
        .await
        .expect("tirage");
    assert_eq!(t["reinitialiser"], true);
    assert_eq!(t["horloge"]["a_regler"], false);
    assert!(!t["paquet"]["lignes"].as_array().expect("lignes").is_empty());

    let id = Uuid::now_v7();
    let file = serde_json::json!([{
        "cle": Uuid::now_v7(),
        "fait_le": heure,
        "nature": "creer_evaluation",
        "evaluation": id,
        "demande": notes::demande(m.maths, "DEVOIR", "Tables", date!(2026 - 10 - 12), "20"),
    }]);
    let r: serde_json::Value = client
        .post(format!("{adresse}/appareil/gestes"))
        .header("X-Heure-Appareil", &heure)
        .bearer_auth(&s.jeton)
        .json(&file)
        .send()
        .await
        .expect("envoi")
        .json()
        .await
        .expect("accusés");
    assert_eq!(r["accuses"][0]["statut"], "applique", "{r}");
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT count(*) FROM evaluation WHERE id = '{id}'")
        )
        .await,
        1
    );

    let r = client
        .delete(format!("{adresse}/appareil/session"))
        .bearer_auth(&s.jeton)
        .send()
        .await
        .expect("envoi");
    assert!(r.status().is_success());
    let r = client
        .post(format!("{adresse}/appareil/gestes"))
        .header("X-Heure-Appareil", &heure)
        .bearer_auth(&s.jeton)
        .json(&file)
        .send()
        .await
        .expect("envoi");
    assert_eq!(r.status(), 401, "session fermée");
}

/// D-121 : le téléphone crée une évaluation et la note, hors réseau, avec ce que dit son carnet ;
/// le carnet suivant la contient. Deux personnes qui ont écrit la même note ne se disputent pas.
#[sqlx::test(migrations = false)]
async fn les_notes_saisies_d_apres_le_carnet(pool: PgPool) {
    use coeur::vues::carnet::carnet;
    let m = notes::preparer(&pool).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let le = date!(2026 - 11 - 12);
    let lu = async || {
        let c = carnet(&pool, &prof, le).await.expect("carnet");
        serde_json::to_value(c.notes).expect("json")
    };
    let c = lu().await;
    let (cours, eleves) = (&c["cours"][0], &c["classes"][0]["eleves"]);
    let id = Uuid::now_v7();
    // Ce que l'application envoie, à la lettre.
    let gestes: Vec<Geste> = serde_json::from_value(serde_json::json!([{
        "cle": Uuid::now_v7(),
        "fait_le": "2026-11-12T19:05:00.000Z",
        "nature": "creer_evaluation",
        "evaluation": id,
        "demande": {
            "attribution": cours["attribution"],
            "type_evaluation": cours["types"][0]["code"],
            "libelle": cours["types"][0]["libelle"],
            "date": "2026-11-12",
            "note_sur": cours["note_sur"],
            "compte_dans_moyenne": true,
        },
    }, {
        "cle": Uuid::now_v7(),
        "fait_le": "2026-11-12T19:05:00.000Z",
        "nature": "saisir_notes",
        "evaluation": id,
        "lignes": [
            {"inscription": eleves[0]["inscription"], "statut": "notee", "valeur": "14,5", "version": null},
            {"inscription": eleves[1]["inscription"], "statut": "absent", "valeur": null, "version": null},
        ],
    }]))
    .expect("gestes");
    let acc = recevoir(&pool, &prof, &gestes).await;
    assert!(acc.iter().all(|a| a.statut == Statut::Applique), "{acc:?}");
    let c = lu().await;
    let e = &c["cours"][0]["evaluations"][0];
    assert_eq!(e["evaluation"], serde_json::json!(id));
    assert_eq!(e["compte"], "2 notes sur 3");
    assert_eq!(e["libelle"], serde_json::Value::Null);
    let bah = e["notes"]
        .as_array()
        .expect("notes")
        .iter()
        .find(|n| n["inscription"] == c["classes"][0]["eleves"][0]["inscription"])
        .expect("Bah")
        .clone();
    assert_eq!(
        (&bah["statut"], &bah["valeur"]),
        (&"notee".into(), &"14,5".into())
    );

    // La direction a écrit 16 au bureau ; le téléphone, qui ne le sait pas, envoie 16 aussi.
    let e = EvaluationId(id);
    let v = bah["version"].as_i64().expect("version");
    notes::noter(
        &pool,
        &m.ctx,
        e,
        &[version(notes::notee(m.eleves[0], "16"), v)],
    )
    .await;
    let acc = recevoir(
        &pool,
        &prof,
        &[saisie(
            e,
            vec![version(notes::notee(m.eleves[0], "16,00"), v)],
        )],
    )
    .await;
    assert_eq!(acc[0].statut, Statut::Applique, "{acc:?}");
    let r = acc[0].resultat.as_ref().expect("bilan");
    assert!(r["refus"].as_array().expect("refus").is_empty());
    assert_eq!(
        r["enregistrees"][0]["version"],
        v + 1,
        "la version d'ici, pour la suite"
    );
    // 15 au lieu de 16 : là, il faut choisir. Et l'absence d'une note n'est pas une note pareille.
    let acc = recevoir(
        &pool,
        &prof,
        &[saisie(e, vec![version(notes::notee(m.eleves[0], "15"), v)])],
    )
    .await;
    assert_eq!(acc[0].statut, Statut::Conflit);
    let acc = recevoir(
        &pool,
        &prof,
        &[saisie(e, vec![version(notes::notee(m.eleves[2], "9"), 4)])],
    )
    .await;
    assert_eq!(acc[0].statut, Statut::Conflit, "la note lue n'existe plus");
    // Effacée des deux côtés : rien à choisir non plus.
    let effacee = notes::statut(m.eleves[2], domaine::enums::StatutNote::NonSaisie);
    let acc = recevoir(&pool, &prof, &[saisie(e, vec![version(effacee, 4)])]).await;
    assert_eq!(acc[0].statut, Statut::Applique, "{acc:?}");
}

/// D-119 : le téléphone demande d'abord quelle école répond, lit son carnet, renvoie l'`envoi`
/// d'un moment tel quel ; un téléphone mal réglé reçoit la phrase à montrer.
#[sqlx::test(migrations = false)]
async fn le_carnet_du_telephone_par_les_routes(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let a = inscrire(&pool, &m, "T02").await;
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_ecole(pool.clone());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::new();
    let ecrite = |t: OffsetDateTime| {
        t.format(&time::format_description::well_known::Rfc3339)
            .expect("heure")
    };
    let ici: appareil::EcoleIci = client
        .get(format!("{adresse}/appareil/ecole"))
        .send()
        .await
        .expect("envoi")
        .json()
        .await
        .expect("école");
    assert_eq!(ici.ecole, a.ecole);
    assert!(!ici.nom.is_empty());

    let carnet = async |jeton: &str, heure: OffsetDateTime| {
        client
            .get(format!("{adresse}/appareil/carnet"))
            .header("X-Heure-Appareil", ecrite(heure))
            .bearer_auth(jeton)
            .send()
            .await
            .expect("envoi")
    };
    assert_eq!(carnet("rien", maintenant()).await.status(), 401);
    let s = ouvrir_session(&pool, &a.cle, PROF, MOT_DE_PASSE, maintenant())
        .await
        .expect("session");
    let c: serde_json::Value = carnet(&s.jeton, maintenant())
        .await
        .json()
        .await
        .expect("carnet");
    assert_eq!(c["ecole"], ici.nom);
    assert_eq!(c["conseil"], serde_json::Value::Null);
    assert_eq!(
        c["classes"][0]["eleves"].as_array().expect("élèves").len(),
        3
    );
    assert_eq!(c["jours"].as_array().expect("jours").len(), 15);
    let c2: serde_json::Value = carnet(&s.jeton, maintenant() + Duration::minutes(20))
        .await
        .json()
        .await
        .expect("carnet");
    assert!(
        c2["conseil"]
            .as_str()
            .is_some_and(|t| t.contains("avance de 20 minutes")),
        "{}",
        c2["conseil"]
    );

    // Le premier moment ouvert, renvoyé tel quel avec un absent, daté du lundi 2 novembre.
    let envoi = c["jours"]
        .as_array()
        .expect("jours")
        .iter()
        .flat_map(|j| j["groupes"].as_array().expect("groupes"))
        .flat_map(|g| g["feuilles"].as_array().expect("feuilles"))
        .flat_map(|f| f["moments"].as_array().expect("moments"))
        .find(|m| !m["envoi"].is_null())
        .expect("un jour de cours")["envoi"]
        .clone();
    let mut appel = envoi;
    appel["manquants"] = serde_json::json!([{
        "inscription": c["classes"][0]["eleves"][1]["inscription"],
        "type": "retard",
        "minutes_retard": c["minutes_proposees"][1],
    }]);
    let r: serde_json::Value = client
        .post(format!("{adresse}/appareil/gestes"))
        .header("X-Heure-Appareil", ecrite(maintenant()))
        .bearer_auth(&s.jeton)
        .json(&serde_json::json!([{
            "cle": Uuid::now_v7(),
            "fait_le": "2026-11-02T08:05:00Z",
            "nature": "faire_l_appel",
            "appel": appel,
        }, {
            // Daté de demain par un téléphone en avance : refusé, avec sa raison.
            "cle": Uuid::now_v7(),
            "fait_le": ecrite(maintenant() + Duration::days(1)),
            "nature": "faire_l_appel",
            "appel": appel,
        }]))
        .send()
        .await
        .expect("envoi")
        .json()
        .await
        .expect("accusés");
    assert_eq!(r["accuses"][0]["statut"], "applique", "{r}");
    assert_eq!(r["accuses"][1]["statut"], "refuse", "{r}");
    assert_eq!(r["accuses"][1]["code"], "DATE_FUTURE", "{r}");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence WHERE type = 'retard' AND minutes_retard = 10
               AND date = '2026-11-02'"
        )
        .await,
        1
    );
}

/// T4 : l'appel fait sur le téléphone arrive au serveur et respecte les règles ; daté par
/// l'horloge du téléphone (D174) ; chacun ne reçoit que les appels qu'il peut voir.
#[sqlx::test(migrations = false)]
async fn l_appel_du_matin_saisi_sur_le_telephone(pool: PgPool) {
    use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
    use domaine::enums::{DemiJournee, TypeAbsence};
    use time::macros::datetime;

    let m = notes::preparer(&pool).await;
    let ailleurs = notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let appel = |classe, qui: InscriptionId| DemandeAppel {
        classe,
        demi_journee: DemiJournee::Matin,
        attribution: None,
        moment: None,
        manquants: vec![LigneAppel {
            inscription: qui,
            genre: TypeAbsence::Absence,
            minutes_retard: None,
            heure_depart: None,
            commentaire: None,
        }],
    };
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let g = Geste {
        cle: Uuid::now_v7(),
        fait_le: datetime!(2026-11-02 08:05 UTC),
        action: Action::FaireLAppel {
            appel: appel(m.cm2a, m.eleves[0]),
        },
    };
    let decale = appareil::Horloge {
        ecart_secondes: 40,
        a_regler: false,
    };
    let a = recevoir_gestes(&pool, &prof, decale, std::slice::from_ref(&g))
        .await
        .expect("recevoir");
    assert_eq!(a[0].statut, Statut::Applique, "{:?}", a[0]);
    let r = a[0].resultat.as_ref().expect("bilan");
    assert_eq!(r["date"], "2026-11-02");
    assert_eq!(r["signales"], 1);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM appel WHERE fait_par = '{}' AND ecart_horloge_secondes = 40
                   AND fait_le = '2026-11-02 08:05Z' AND appareil_id = '{}'",
                m.prof.utilisateur_id.0, prof.appareil_id.0
            )
        )
        .await,
        1
    );
    // Un appel plus ancien du même moment, arrivé après : refusé, gardé avec son motif.
    let ancien = Geste {
        cle: Uuid::now_v7(),
        fait_le: datetime!(2026-11-02 08:00 UTC),
        action: Action::FaireLAppel {
            appel: appel(m.cm2a, m.eleves[1]),
        },
    };
    let a = recevoir(&pool, &prof, &[ancien]).await;
    assert_eq!(a[0].statut, Statut::Refuse);
    assert_eq!(a[0].code.as_deref(), Some("APPEL_PLUS_RECENT"));
    // Une classe où il n'enseigne pas : refusé.
    let autre = geste(Action::FaireLAppel {
        appel: appel(m.cm2b, ailleurs),
    });
    let a = recevoir(&pool, &prof, &[autre]).await;
    assert_eq!(a[0].code.as_deref(), Some("PAS_SA_CLASSE"));

    // Le surveillant fait l'appel de l'autre classe, au bureau.
    commun::membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let surveillant = sur_appareil(&pool, &m, "T03", "622000777").await;
    faire_l_appel(
        &pool,
        &surveillant,
        Quand::Rattrapage(date!(2026 - 11 - 02)),
        &appel(m.cm2b, ailleurs),
    )
    .await
    .expect("appel du surveillant");

    let (p, _, _) = tout_tirer(&pool, &prof).await;
    let (s, _, _) = tout_tirer(&pool, &surveillant).await;
    assert_eq!(
        ids(&p, "appel").len(),
        1,
        "l'enseignant : sa classe seulement"
    );
    assert_eq!(ids(&p, "absence").len(), 1);
    assert_eq!(
        ids(&s, "appel").len(),
        2,
        "le surveillant : toutes les classes"
    );
    assert_eq!(ids(&s, "absence").len(), 2);
    assert_eq!(ids(&s, "inscription").len(), 4, "avec leurs élèves");
    assert!(!ids(&p, "motif_absence").is_empty());
}

/// T4 A2 : les dispenses et les absences des enseignants ne partent que vers qui doit les voir.
#[sqlx::test(migrations = false)]
async fn dispenses_et_absences_des_enseignants_au_tirage(pool: PgPool) {
    use coeur::assiduite::dispenses::{DemandeDispense, accorder_dispense};
    use coeur::assiduite::enseignants::{DemandeAbsenceEnseignant, signaler_absence_enseignant};
    use domaine::enums::{DemiJourneeFermee, Justificatif, TypeAbsenceEnseignant};

    let m = notes::preparer(&pool).await;
    let ailleurs = notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let barry = notes::enseignant(&pool, &m.ctx, "Barry", None).await;
    for qui in [m.eleves[0], ailleurs] {
        accorder_dispense(
            &pool,
            &m.ctx,
            &DemandeDispense {
                inscription: qui,
                matiere: "MATH".into(),
                date_debut: date!(2026 - 10 - 15),
                date_fin: date!(2026 - 12 - 15),
                motif: "Bras cassé".into(),
                justificatif: Justificatif::CertificatMedical,
            },
        )
        .await
        .expect("dispense");
    }
    for e in [m.fiche_prof, barry] {
        signaler_absence_enseignant(
            &pool,
            &m.ctx,
            e,
            &DemandeAbsenceEnseignant {
                date: date!(2026 - 11 - 02),
                demi_journee: DemiJourneeFermee::Matin,
                genre: TypeAbsenceEnseignant::Absence,
                minutes_retard: None,
                motif: None,
                commentaire: None,
            },
        )
        .await
        .expect("absence");
    }
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    commun::membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let surveillant = sur_appareil(&pool, &m, "T03", "622000777").await;
    let (p, _, _) = tout_tirer(&pool, &prof).await;
    let (s, _, _) = tout_tirer(&pool, &surveillant).await;
    assert_eq!(ids(&p, "dispense").len(), 1, "l'enseignant : ses classes");
    assert_eq!(ids(&s, "dispense").len(), 2, "le surveillant : toutes");
    assert_eq!(
        ids(&p, "absence_enseignant").len(),
        1,
        "l'enseignant : les siennes"
    );
    assert!(
        ids(&s, "absence_enseignant").is_empty(),
        "le surveillant ne gère pas les enseignants"
    );
}

/// E-122 : l'élève change de classe avec sa dispense ; l'enseignant de la nouvelle la reçoit.
#[sqlx::test(migrations = false)]
async fn la_dispense_suit_l_eleve_jusqu_au_telephone(pool: PgPool) {
    use coeur::assiduite::dispenses::{DemandeDispense, accorder_dispense};
    use domaine::enums::Justificatif;

    let m = notes::preparer(&pool).await;
    let arrive = notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let reste = notes::eleve(&pool, &m.ctx, m.annee, "Keita", m.cm2b).await;
    for qui in [arrive, reste] {
        accorder_dispense(
            &pool,
            &m.ctx,
            &DemandeDispense {
                inscription: qui,
                matiere: "MATH".into(),
                date_debut: date!(2026 - 10 - 15),
                date_fin: date!(2026 - 12 - 15),
                motif: "Bras cassé".into(),
                justificatif: Justificatif::CertificatMedical,
            },
        )
        .await
        .expect("dispense");
    }
    // Une note dans l'ancienne classe : sans elle, le changement garde la même inscription.
    let maths = sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
        .bind(m.maths.0)
        .fetch_one(&pool)
        .await
        .expect("programme");
    let barry = notes::enseignant(&pool, &m.ctx, "Barry", None).await;
    let cours = coeur::annee::classes::attribuer(
        &pool,
        &m.ctx,
        m.cm2b,
        domaine::id::ProgrammeId(maths),
        barry,
    )
    .await
    .expect("maths en CM2 B");
    let devoir = notes::evaluation(&pool, &m.ctx, cours, "DEVOIR", date!(2026 - 11 - 02)).await;
    notes::noter(&pool, &m.ctx, devoir, &[notes::notee(arrive, "12")]).await;
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    let (avant, _, _) = tout_tirer(&pool, &prof).await;
    assert!(ids(&avant, "dispense").is_empty(), "une autre classe");
    let eleves = ids(&avant, "inscription").len();
    coeur::scolarite::changement::changer_de_classe(
        &pool,
        &m.ctx,
        arrive,
        m.cm2a,
        date!(2026 - 11 - 10),
    )
    .await
    .expect("changer de classe");
    let (apres, _, _) = tout_tirer(&pool, &prof).await;
    assert_eq!(
        ids(&apres, "dispense").len(),
        1,
        "celle du nouvel élève, pas l'autre"
    );
    assert_eq!(
        ids(&apres, "inscription").len(),
        eleves + 2,
        "ses deux inscriptions"
    );
}

/// T5 F1 : le paramétrage financier ne part que vers qui a une permission financière.
#[sqlx::test(migrations = false)]
async fn le_parametrage_financier_au_tirage(pool: PgPool) {
    use coeur::finances::{
        DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_tarif,
    };
    use domaine::enums::CategorieFrais;

    let m = notes::preparer(&pool).await;
    accepter_modes(&pool, &m.ctx, &["ESPECES".to_owned()])
        .await
        .expect("modes");
    declarer_type_frais(
        &pool,
        &m.ctx,
        &DemandeTypeFrais {
            code: "SCOLARITE".into(),
            libelle: "Scolarité".into(),
            categorie: CategorieFrais::Scolarite,
            obligatoire: true,
        },
    )
    .await
    .expect("type");
    poser_tarif(
        &pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 500_000,
        },
    )
    .await
    .expect("tarif");
    // F2 : les frais des trois élèves du monde.
    coeur::finances::eleves::rattraper_frais(&pool, &m.ctx, m.annee)
        .await
        .expect("frais");
    // F3 : un paiement, au bureau.
    let frais: uuid::Uuid = sqlx::query_scalar("SELECT id FROM frais_du LIMIT 1")
        .fetch_one(&pool)
        .await
        .expect("frais");
    coeur::finances::caisse::encaisser(
        &pool,
        &m.ctx,
        &coeur::finances::caisse::DemandePaiement {
            annee: m.annee,
            date: Some(date!(2026 - 11 - 02)),
            montant: 1_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mamadou Bah".into(),
            tuteur: None,
            lignes: vec![domaine::finances::Ligne {
                frais: domaine::id::FraisId(frais),
                montant: 1_000,
            }],
        },
    )
    .await
    .expect("paiement");
    // F4 : une politique d'impayé.
    coeur::finances::impayes::poser_politique(
        &pool,
        &m.ctx,
        &coeur::finances::impayes::DemandePolitique {
            annee: m.annee,
            consequence: domaine::enums::Consequence::Alerte,
            type_frais: None,
            jours_apres_echeance: 0,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    let prof = sur_appareil(&pool, &m, "T02", PROF).await;
    commun::membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let surveillant = sur_appareil(&pool, &m, "T03", "622000777").await;
    commun::membre(&pool, &m.ctx, "622000888", "secretaire").await;
    let secretaire = sur_appareil(&pool, &m, "T04", "622000888").await;
    for (qui, attendu) in [(&prof, 0), (&surveillant, 0), (&secretaire, 1)] {
        let (l, _, _) = tout_tirer(&pool, qui).await;
        for table in ["ecole_mode_paiement", "type_frais", "tarif"] {
            assert_eq!(ids(&l, table).len(), attendu, "{table}");
        }
        assert_eq!(ids(&l, "frais_du").len(), 3 * attendu, "frais des élèves");
        for table in ["paiement", "paiement_ligne", "politique_impaye"] {
            assert_eq!(ids(&l, table).len(), attendu, "{table}");
        }
        assert!(
            !ids(&l, "mode_paiement").is_empty(),
            "le référentiel part partout"
        );
    }
}
