//! T6 P3 : les demandes du portail (SERVICES.md « Sous-étape P3 » ; D78, D79 ; D-036).
//! Envoyées et traitées ici sur la même base ; le passage par le cloud est vérifié dans
//! `synchro/tests/portail.rs`.

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::portail::demandes::{
    Decision, NouvelleDemande, Objet, demandes_envoyees, demandes_recues, envoyer_demande,
    prendre_en_charge, retirer_demande, traiter_demande,
};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use commun::notes::{Monde, code, preparer};
use commun::{compter, executer, membre, refus};
use domaine::enums::{DemiJournee, StatutReponse, TypeAbsence, TypeDemande};
use domaine::id::{AbsenceId, DemandePortailId, EleveId, InscriptionId, TuteurId, UtilisateurId};
use domaine::portail::{DEMANDES_PAR_JOUR, EtatDemande};
use sqlx::PgPool;
use time::macros::datetime;
use uuid::Uuid;

/// Le monde des notes ; Bah absent et Camara en retard le lundi 2 novembre ; la mère de
/// Bah a un compte.
struct Essai {
    m: Monde,
    mere: UtilisateurId,
    absence: AbsenceId,
}

async fn ouvrir(pool: &PgPool) -> Essai {
    let m = preparer(pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let ligne = |i, genre, minutes| LigneAppel {
        inscription: i,
        genre,
        minutes_retard: minutes,
        heure_depart: None,
        commentaire: None,
    };
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: datetime!(2026-11-02 08:00 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![
                ligne(bah, TypeAbsence::Absence, None),
                ligne(camara, TypeAbsence::Retard, Some(10)),
            ],
        },
    )
    .await
    .expect("appel");
    let mere = creer_compte_portail_secours(
        pool,
        &m.ctx,
        FicheCompte::Tuteur(tuteur_de(pool, bah).await),
        "Bah",
        "Mariama",
        "622000501",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let absence = absence_de(pool, bah).await;
    Essai { m, mere, absence }
}

async fn tuteur_de(pool: &PgPool, i: InscriptionId) -> TuteurId {
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("tutelle");
    TuteurId(t)
}

async fn absence_de(pool: &PgPool, i: InscriptionId) -> AbsenceId {
    let a: Uuid = sqlx::query_scalar("SELECT id FROM absence WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("absence");
    AbsenceId(a)
}

fn justification(i: InscriptionId, a: AbsenceId, motif: Option<&str>) -> NouvelleDemande {
    NouvelleDemande {
        inscription: i,
        objet: Objet::JustificationAbsence {
            absence: a,
            motif: motif.map(str::to_owned),
        },
        contenu: "Elle avait de la fièvre.".into(),
        cle: None,
    }
}

fn message(i: InscriptionId, texte: &str) -> NouvelleDemande {
    NouvelleDemande {
        inscription: i,
        objet: Objet::Message,
        contenu: texte.into(),
        cle: None,
    }
}

fn decision(accepter: bool, reponse: Option<&str>, appliquer: bool) -> Decision {
    Decision {
        accepter,
        reponse: reponse.map(str::to_owned),
        appliquer,
        motif: None,
    }
}

async fn etat(pool: &PgPool, e: &Essai, id: DemandePortailId) -> EtatDemande {
    demandes_envoyees(pool, e.mere, e.m.eleves[0])
        .await
        .expect("demandes")
        .demandes
        .into_iter()
        .find(|d| d.id == id)
        .expect("demande")
        .etat
}

/// D78 : la mère envoie, l'école reçoit, prend en charge, accepte en justifiant l'absence
/// d'un geste ; la réponse ne change plus.
#[sqlx::test(migrations = false)]
async fn une_justification_envoyee_puis_appliquee(pool: PgPool) {
    let e = ouvrir(&pool).await;
    let (bah, camara) = (e.m.eleves[0], e.m.eleves[1]);
    let ctx = &e.m.ctx;

    let envoyee = envoyer_demande(
        &pool,
        e.mere,
        &justification(bah, e.absence, Some("maladie")),
    )
    .await
    .expect("envoyer");
    assert!(envoyee.hors_delai, "plus de 7 jours après le 2 novembre");
    assert_eq!(
        code(envoyer_demande(&pool, e.mere, &justification(bah, e.absence, None)).await),
        "DEMANDE_DEJA_ENVOYEE"
    );
    // Le retard de Camara n'est pas une absence de Bah (D79).
    let autre = absence_de(&pool, camara).await;
    assert_eq!(
        code(envoyer_demande(&pool, e.mere, &justification(bah, autre, None)).await),
        "INTROUVABLE"
    );
    assert_eq!(
        code(envoyer_demande(&pool, e.mere, &justification(bah, e.absence, Some("XYZ"))).await),
        "MOTIF_INCONNU"
    );
    assert_eq!(
        code(envoyer_demande(&pool, e.mere, &message(camara, "Bonjour")).await),
        "INTROUVABLE"
    );

    // À l'école : la plus ancienne d'abord, avec qui demande et le retard.
    let recues = demandes_recues(&pool, ctx, false).await.expect("reçues");
    assert_eq!(recues.len(), 1);
    let r = &recues[0];
    assert_eq!(
        (r.type_demande, r.etat, r.hors_delai),
        (
            TypeDemande::JustificationAbsence,
            EtatDemande::Envoyee,
            true
        )
    );
    assert_eq!(r.eleve, "Aïssatou Bah");
    assert_eq!(r.tuteur, "Mariama Bah");
    assert_eq!(r.motif_propose.as_deref(), Some("Maladie"));
    assert_eq!(r.absence.as_ref().map(|a| a.id), Some(e.absence));
    assert_eq!(
        code(demandes_recues(&pool, &e.m.prof, false).await),
        "INTERDIT"
    );

    // Le parent voit qu'elle est lue ; une deuxième prise en charge ne change rien.
    prendre_en_charge(&pool, ctx, envoyee.id)
        .await
        .expect("prise");
    prendre_en_charge(&pool, ctx, envoyee.id)
        .await
        .expect("encore");
    assert_eq!(
        etat(&pool, &e, envoyee.id).await,
        EtatDemande::PriseEnCharge
    );
    let vue = demandes_envoyees(&pool, e.mere, bah).await.expect("vue");
    assert!(
        vue.demandes[0].tuteur.is_empty(),
        "le parent ne reçoit pas la vue de l'école"
    );

    let t = traiter_demande(
        &pool,
        ctx,
        envoyee.id,
        &decision(true, Some("Bon rétablissement."), true),
    )
    .await
    .expect("traiter");
    assert_eq!((t.statut, t.appliquee), (StatutReponse::Acceptee, true));
    assert_eq!(t.justification.expect("bilan").absences, 1);
    let (statut, justificatif, motif): (String, String, String) = sqlx::query_as(
        "SELECT a.statut, a.justificatif, m.code FROM absence a
           JOIN motif_absence m ON m.id = a.motif_absence_id WHERE a.id = $1",
    )
    .bind(e.absence.0)
    .fetch_one(&pool)
    .await
    .expect("absence");
    assert_eq!(
        (statut.as_str(), justificatif.as_str(), motif.as_str()),
        ("justifiee", "mot_tuteur", "MALADIE")
    );
    let vue = demandes_envoyees(&pool, e.mere, bah).await.expect("vue");
    assert_eq!(vue.demandes[0].etat, EtatDemande::Acceptee);
    assert_eq!(
        vue.demandes[0].reponse.as_deref(),
        Some("Bon rétablissement.")
    );
    assert!(
        demandes_recues(&pool, ctx, false)
            .await
            .expect("reçues")
            .is_empty()
    );
    assert_eq!(
        demandes_recues(&pool, ctx, true)
            .await
            .expect("toutes")
            .len(),
        1
    );

    // Plus de retour : ni l'école, ni le parent, ni la base.
    assert_eq!(
        code(traiter_demande(&pool, ctx, envoyee.id, &decision(false, Some("Non"), false)).await),
        "DEMANDE_DEJA_TRAITEE"
    );
    assert_eq!(
        code(retirer_demande(&pool, e.mere, envoyee.id).await),
        "DEMANDE_DEJA_TRAITEE"
    );
    assert_eq!(
        code(envoyer_demande(&pool, e.mere, &justification(bah, e.absence, None)).await),
        "ABSENCE_DEJA_JUSTIFIEE"
    );
    let r = refus(
        &pool,
        &format!(
            "UPDATE reponse_demande SET statut = 'refusee', reponse = 'x'
              WHERE demande_portail_id = '{}'",
            envoyee.id.0
        ),
    )
    .await;
    assert_eq!(r.code(), "DEMANDE_DEJA_TRAITEE");
}

/// Le reste des demandes : message, téléphone, refus motivé, retrait, permissions, limites.
#[sqlx::test(migrations = false)]
async fn messages_telephone_refus_et_retrait(pool: PgPool) {
    let e = ouvrir(&pool).await;
    let bah = e.m.eleves[0];
    let ctx = &e.m.ctx;

    for (d, attendu) in [
        (message(bah, "   "), "MESSAGE_VIDE"),
        (message(bah, &"a".repeat(2001)), "CONTENU_TROP_LONG"),
        (
            NouvelleDemande {
                inscription: bah,
                objet: Objet::RecoursSanction {
                    sanction: Uuid::now_v7(),
                },
                contenu: String::new(),
                cle: None,
            },
            "MOTIF_RECOURS_REQUIS",
        ),
    ] {
        assert_eq!(code(envoyer_demande(&pool, e.mere, &d).await), attendu);
    }
    let faux = NouvelleDemande {
        inscription: bah,
        objet: Objet::ModificationContact {
            telephone: "12".into(),
        },
        contenu: String::new(),
        cle: None,
    };
    let r = envoyer_demande(&pool, e.mere, &faux)
        .await
        .expect_err("refus");
    assert_eq!(r.famille(), Famille::Validation);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM demande_portail").await,
        0
    );

    // L'élève n'envoie pas de demande (permission du rôle parent seulement).
    let eleve: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    let compte_eleve = creer_compte_portail_secours(
        &pool,
        ctx,
        FicheCompte::Eleve(EleveId(eleve)),
        "Bah",
        "Aïssatou",
        "622000502",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    assert_eq!(
        code(envoyer_demande(&pool, compte_eleve, &message(bah, "Bonjour")).await),
        "INTERDIT"
    );

    // Téléphone : le surveillant traite les demandes, mais ne change pas une fiche.
    let contact = envoyer_demande(
        &pool,
        e.mere,
        &NouvelleDemande {
            inscription: bah,
            objet: Objet::ModificationContact {
                telephone: "+224 628 11 22 33".into(),
            },
            contenu: "Mon ancien numéro est perdu.".into(),
            cle: None,
        },
    )
    .await
    .expect("contact");
    let surveillant = membre(&pool, ctx, "622000503", "surveillant").await;
    assert_eq!(
        code(traiter_demande(&pool, &surveillant, contact.id, &decision(true, None, true)).await),
        "INTERDIT"
    );
    assert_eq!(
        etat(&pool, &e, contact.id).await,
        EtatDemande::Envoyee,
        "rien d'écrit"
    );
    let recue = demandes_recues(&pool, ctx, false).await.expect("reçues");
    assert_eq!(recue[0].telephone_actuel, None);
    assert_eq!(recue[0].telephone_propose.as_deref(), Some("+224628112233"));
    traiter_demande(&pool, ctx, contact.id, &decision(true, None, true))
        .await
        .expect("contact appliqué");
    let tel: Option<String> = sqlx::query_scalar("SELECT telephone FROM tuteur WHERE id = $1")
        .bind(tuteur_de(&pool, bah).await.0)
        .fetch_one(&pool)
        .await
        .expect("tuteur");
    assert_eq!(tel.as_deref(), Some("+224628112233"));

    // Un message : refus sans motif impossible, puis refus motivé ; rien à appliquer.
    let m1 = envoyer_demande(&pool, e.mere, &message(bah, "Peut-on avancer la réunion ?"))
        .await
        .expect("message");
    for (d, attendu) in [
        (decision(false, None, false), "REPONSE_REQUISE"),
        (decision(false, Some("  "), false), "REPONSE_REQUISE"),
        (decision(true, None, true), "APPLICATION_IMPOSSIBLE"),
    ] {
        assert_eq!(code(traiter_demande(&pool, ctx, m1.id, &d).await), attendu);
    }
    traiter_demande(
        &pool,
        ctx,
        m1.id,
        &decision(false, Some("La date est fixée par l'inspection."), false),
    )
    .await
    .expect("refus");
    assert_eq!(etat(&pool, &e, m1.id).await, EtatDemande::Refusee);

    // Retrait : par l'auteur seul, une fois ; l'école ne la traite plus.
    let m2 = envoyer_demande(&pool, e.mere, &message(bah, "Merci pour tout."))
        .await
        .expect("message");
    assert_eq!(
        code(retirer_demande(&pool, compte_eleve, m2.id).await),
        "INTROUVABLE"
    );
    retirer_demande(&pool, e.mere, m2.id)
        .await
        .expect("retirer");
    assert_eq!(etat(&pool, &e, m2.id).await, EtatDemande::Retiree);
    assert_eq!(
        code(retirer_demande(&pool, e.mere, m2.id).await),
        "DEMANDE_RETIREE"
    );
    assert_eq!(
        code(traiter_demande(&pool, ctx, m2.id, &decision(true, None, false)).await),
        "DEMANDE_RETIREE"
    );
    assert_eq!(
        code(prendre_en_charge(&pool, ctx, m2.id).await),
        "DEMANDE_RETIREE"
    );

    // La limite du jour, retraits compris.
    let envoyees = compter(&pool, "SELECT count(*) FROM demande_portail").await;
    for k in envoyees..DEMANDES_PAR_JOUR {
        envoyer_demande(&pool, e.mere, &message(bah, &format!("Message {k}")))
            .await
            .expect("message");
    }
    assert_eq!(
        code(envoyer_demande(&pool, e.mere, &message(bah, "Un de trop")).await),
        "TROP_DE_DEMANDES"
    );

    // Compte désactivé, base : une demande incohérente est refusée.
    executer(
        &pool,
        &format!(
            "UPDATE utilisateur SET actif = false WHERE id = '{}'",
            e.mere.0
        ),
    )
    .await;
    assert_eq!(
        code(retirer_demande(&pool, e.mere, m1.id).await),
        "COMPTE_DESACTIVE"
    );
    let r = refus(
        &pool,
        &format!(
            "UPDATE demande_portail SET telephone_propose = '+224628112233' WHERE id = '{}'",
            m1.id.0
        ),
    )
    .await;
    assert_eq!(r.famille(), Famille::Integrite);
    assert!(
        matches!(&r, coeur::Erreur::Integrite { contrainte, .. } if contrainte == "demande_portail_type_coherent"),
        "{r:?}"
    );
}

/// Concurrence : deux personnes traitent la même demande (accepter contre refuser) ; la
/// mère envoie deux fois la même justification en même temps.
#[sqlx::test(migrations = false)]
async fn deux_traitements_et_deux_envois_en_meme_temps(pool: PgPool) {
    let e = ouvrir(&pool).await;
    let bah = e.m.eleves[0];
    let secretaire = membre(&pool, &e.m.ctx, "622000504", "secretaire").await;
    for tour in 0..5 {
        let d = envoyer_demande(&pool, e.mere, &message(bah, &format!("Tour {tour}")))
            .await
            .expect("message");
        let (oui, non) = (
            decision(true, Some("Oui"), false),
            decision(false, Some("Non"), false),
        );
        let (a, b) = tokio::join!(
            traiter_demande(&pool, &e.m.ctx, d.id, &oui),
            traiter_demande(&pool, &secretaire, d.id, &non),
        );
        assert!(a.is_ok() != b.is_ok(), "tour {tour} : {a:?} {b:?}");
        let perdant = if a.is_ok() { b } else { a };
        assert_eq!(code(perdant), "DEMANDE_DEJA_TRAITEE");
    }
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM reponse_demande").await,
        5
    );

    // Les messages d'avant datent d'hier : la limite du jour ne compte pas ici.
    executer(
        &pool,
        "UPDATE demande_portail SET envoyee_le = envoyee_le - interval '2 days'",
    )
    .await;
    // Cinq fois : la gagnante est retirée, puis on recommence.
    let j = justification(bah, e.absence, None);
    for tour in 0..5 {
        let (a, b) = tokio::join!(
            envoyer_demande(&pool, e.mere, &j),
            envoyer_demande(&pool, e.mere, &j),
        );
        assert!(a.is_ok() != b.is_ok(), "tour {tour} : {a:?} {b:?}");
        let (gagnante, perdant) = if a.is_ok() { (a, b) } else { (b, a) };
        assert_eq!(code(perdant), "DEMANDE_DEJA_ENVOYEE");
        retirer_demande(&pool, e.mere, gagnante.expect("envoyée").id)
            .await
            .expect("retirer");
    }
}
