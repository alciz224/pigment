//! Phase 10, B43 (D-102) : l'écran « Demandes des parents » — la plus ancienne d'abord, ce que
//! la personne peut faire et pourquoi elle ne peut pas (D78, D51, D117, D-036), ce qui est déjà
//! fait, l'appel corrigé, les deux années ouvertes. Les demandes sont envoyées ici sur la même
//! base, à la place du cloud.

mod commun;

use coeur::accueil::aujourdhui;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::justification::{DemandeJustification, justifier};
use coeur::contexte::Contexte;
use coeur::discipline::adopter_types_proposes;
use coeur::discipline::sanctions::{DemandeSanction, annuler_sanction, prononcer_sanction};
use coeur::evaluation::periodes::rouvrir_periode;
use coeur::portail::demandes::{NouvelleDemande, Objet, envoyer_demande, retirer_demande};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::vues::absences_suivi::{DemandeSuivi, ecran_suivi};
use coeur::vues::annee::ecran_annees;
use coeur::vues::demandes_parents::{
    EcranDemandes, GroupeDemande, LigneDemande, Reponse, VueDemandes, ecran_demandes, prendre,
    repondre,
};
use commun::notes::{Monde, code, eleve, preparer};
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::{DemiJournee, Justificatif, StatutAbsence, TypeAbsence, TypeDemande};
use domaine::id::{
    AbsenceId, DemandePortailId, InscriptionId, SanctionId, TuteurId, UtilisateurId,
};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

/// Lundi 2 novembre 2026.
const LUNDI: Date = date!(2026 - 11 - 02);

fn maintenant() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

async fn mere_de(pool: &PgPool, m: &Monde, i: InscriptionId, telephone: &str) -> UtilisateurId {
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("tutelle");
    creer_compte_portail_secours(
        pool,
        &m.ctx,
        FicheCompte::Tuteur(TuteurId(t)),
        "Bah",
        "Mariama",
        telephone,
    )
    .await
    .expect("compte")
    .utilisateur_id
}

async fn appel(pool: &PgPool, m: &Monde, demi: DemiJournee, absents: &[InscriptionId]) {
    let b = faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(LUNDI),
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: demi,
            attribution: None,
            moment: None,
            manquants: absents
                .iter()
                .map(|i| LigneAppel {
                    inscription: *i,
                    genre: TypeAbsence::Absence,
                    minutes_retard: None,
                    heure_depart: None,
                    commentaire: None,
                })
                .collect(),
        },
    )
    .await
    .expect("appel");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

async fn absence_de(pool: &PgPool, i: InscriptionId, demi: &str) -> AbsenceId {
    let a: Uuid = sqlx::query_scalar(
        "SELECT id FROM absence WHERE inscription_id = $1 AND demi_journee = $2 AND deleted_at IS NULL",
    )
    .bind(i.0)
    .bind(demi)
    .fetch_one(pool)
    .await
    .expect("absence");
    AbsenceId(a)
}

async fn envoyer(
    pool: &PgPool,
    mere: UtilisateurId,
    i: InscriptionId,
    objet: Objet,
    contenu: &str,
) -> DemandePortailId {
    envoyer_demande(
        pool,
        mere,
        &NouvelleDemande {
            inscription: i,
            objet,
            contenu: contenu.into(),
            cle: None,
        },
    )
    .await
    .expect("envoyer")
    .id
}

/// La demande a été envoyée ce jour-là : le portail, lui, ne sait écrire que maintenant.
async fn envoyee_le(pool: &PgPool, d: DemandePortailId, le: OffsetDateTime) {
    let mut cx = pool.acquire().await.expect("connexion");
    for sql in [
        "SET session_replication_role = replica".to_owned(),
        format!(
            "UPDATE demande_portail SET envoyee_le = to_timestamp({}) WHERE id = '{}'",
            le.unix_timestamp(),
            d.0
        ),
        "SET session_replication_role = DEFAULT".to_owned(),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *cx)
            .await
            .expect("date");
    }
}

fn justification(a: AbsenceId, motif: Option<&str>) -> Objet {
    Objet::JustificationAbsence {
        absence: a,
        motif: motif.map(str::to_owned),
    }
}

async fn voir(pool: &PgPool, ctx: &Contexte, v: VueDemandes) -> EcranDemandes {
    ecran_demandes(pool, ctx, &v, maintenant())
        .await
        .expect("écran")
}

async fn seule(pool: &PgPool, ctx: &Contexte) -> LigneDemande {
    let mut e = voir(pool, ctx, VueDemandes::default()).await;
    assert_eq!(e.lignes.len(), 1, "{:?}", e.lignes);
    e.lignes.remove(0)
}

fn terminees() -> VueDemandes {
    VueDemandes {
        groupe: Some(GroupeDemande::Terminees),
        ..VueDemandes::default()
    }
}

fn oui(motif: Option<&str>, reponse: Option<&str>) -> Reponse {
    Reponse {
        accepter: true,
        motif: motif.map(str::to_owned),
        reponse: reponse.map(str::to_owned),
    }
}

fn non(reponse: Option<&str>) -> Reponse {
    Reponse {
        accepter: false,
        motif: None,
        reponse: reponse.map(str::to_owned),
    }
}

async fn dire(
    pool: &PgPool,
    ctx: &Contexte,
    d: DemandePortailId,
    r: Reponse,
) -> Result<EcranDemandes, coeur::Erreur> {
    repondre(pool, ctx, &VueDemandes::default(), d, r, maintenant()).await
}

fn cartes(e: &EcranDemandes) -> Vec<(&str, &str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str(), c.detail.as_str()))
        .collect()
}

/// D78, D-036 : la plus ancienne d'abord ; l'école la prend, choisit le motif que le parent n'a
/// pas donné, justifie d'un geste ; un message se répond ou se classe, un refus s'explique.
#[sqlx::test(migrations = false)]
async fn de_la_demande_a_la_reponse(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let e = voir(&pool, &m.ctx, VueDemandes::default()).await;
    assert_eq!(
        e.vide.as_deref(),
        Some("Aucune demande n'attend de réponse.")
    );
    assert_eq!(e.resume, "2026-2027 · rien à traiter");
    let r = e.hors_ligne.expect("pas encore reliée");
    assert_eq!(r.ecran, "reglages.synchro");
    executer(
        &pool,
        &format!(
            "INSERT INTO liaison_cloud (id, adresse, cle, liee_par) VALUES (1, 'https://essai', '{}', '{}')",
            "a".repeat(64),
            m.ctx.utilisateur_id.0
        ),
    )
    .await;

    appel(&pool, &m, DemiJournee::Matin, &[bah]).await;
    let mere = mere_de(&pool, &m, bah, "622000501").await;
    let autre = mere_de(&pool, &m, camara, "622000502").await;
    let absence = absence_de(&pool, bah, "matin").await;
    let ici = maintenant();
    let mot = envoyer(&pool, autre, camara, Objet::Message, "Peut-on se voir ?").await;
    let abs = envoyer(
        &pool,
        mere,
        bah,
        justification(absence, None),
        "Elle avait de la fièvre.",
    )
    .await;
    envoyee_le(&pool, abs, ici - Duration::days(4)).await;

    let e = voir(&pool, &m.ctx, VueDemandes::default()).await;
    assert!(e.hors_ligne.is_none(), "reliée");
    assert_eq!(
        cartes(&e),
        [
            ("À traiter", "2", "2 pas encore vues"),
            ("En retard", "1", "depuis 3 jours ou plus"),
            ("Terminées", "0", "répondues ou retirées"),
        ]
    );
    assert_eq!(e.resume, "2026-2027 · 2 demandes à traiter");
    assert_eq!(e.motifs.last().expect("motifs").code, "AUTRE");
    let l = &e.lignes[0];
    assert_eq!((l.demande, l.titre), (abs, "Justifier une absence"));
    assert_eq!(l.nom_affiche, "BAH Aïssatou");
    assert_eq!(l.classe, "CM2 A");
    assert_eq!(l.parent, "BAH Mariama (mère)");
    assert_eq!(
        l.sujet.as_deref(),
        Some("Absence du lundi 02/11/2026, matin")
    );
    assert_eq!(l.contenu.as_deref(), Some("Elle avait de la fièvre."));
    assert_eq!(l.motif, None);
    assert_eq!((l.etat.texte.as_str(), l.prendre), ("Nouvelle", true));
    let attente = l.attente.as_ref().expect("attend");
    assert_eq!(
        (attente.texte.as_str(), attente.ton),
        ("Attend depuis 4 jours", "alerte")
    );
    let a = l.accepter.as_ref().expect("accepter");
    assert!(a.choisir_motif && a.motif.is_none() && l.refuser);
    assert_eq!(a.bouton, "Justifier l'absence");
    assert!(e.lignes[1].repondre && e.lignes[1].attente.is_none());
    // L'écran des absences y renvoie, pour cet élève.
    let suivi = ecran_suivi(&pool, &m.ctx, &DemandeSuivi::default(), LUNDI)
        .await
        .expect("absences");
    assert!(suivi.lignes[0].demande_parent.is_some());

    let e = prendre(&pool, &m.ctx, &VueDemandes::default(), abs, maintenant())
        .await
        .expect("prendre");
    assert!(e.fait.is_some() && !e.lignes[0].prendre);
    assert!(
        e.lignes[0].etat.texte.ends_with(" s'en occupe"),
        "{}",
        e.lignes[0].etat.texte
    );
    assert_eq!(e.cartes[0].detail, "1 pas encore vue");

    // Sans motif, rien ne s'écrit ; avec celui de l'école, l'absence est justifiée.
    assert_eq!(
        code(dire(&pool, &m.ctx, abs, oui(None, None)).await),
        "MOTIF_REQUIS"
    );
    let e = dire(
        &pool,
        &m.ctx,
        abs,
        oui(Some("MALADIE"), Some("Bon rétablissement.")),
    )
    .await
    .expect("justifier");
    assert_eq!(e.fait.as_deref(), Some("Absence justifiée."));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM absence a JOIN motif_absence m ON m.id = a.motif_absence_id
              WHERE a.statut = 'justifiee' AND a.justificatif = 'mot_tuteur' AND m.code = 'MALADIE'"
        )
        .await,
        1
    );

    // Un message : ni accepté ni refusé. Classé sans un mot, la famille le voit « lu ».
    assert_eq!(
        code(dire(&pool, &m.ctx, mot, non(None)).await),
        "REPONSE_REQUISE"
    );
    let e = dire(&pool, &m.ctx, mot, oui(None, Some("  ")))
        .await
        .expect("classer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Message classé : la famille verra qu'il a été lu.")
    );
    assert_eq!(
        cartes(&e)[0],
        ("À traiter", "0", "tout a sa réponse"),
        "plus rien"
    );
    let second = envoyer(&pool, autre, camara, Objet::Message, "Et lundi ?").await;
    let e = dire(&pool, &m.ctx, second, oui(None, Some("Lundi à 10 h.")))
        .await
        .expect("répondre");
    assert_eq!(e.fait.as_deref(), Some("Réponse envoyée."));
    let troisieme = envoyer(&pool, autre, camara, Objet::Message, "Oubliez.").await;
    retirer_demande(&pool, autre, troisieme)
        .await
        .expect("retirer");

    // Terminées : la dernière d'abord, avec qui a répondu, et plus aucun geste.
    let e = voir(&pool, &m.ctx, terminees()).await;
    let vues: Vec<(&str, bool)> = e
        .lignes
        .iter()
        .map(|l| (l.etat.texte.as_str(), l.reponse.is_some()))
        .collect();
    assert_eq!(
        vues,
        [
            ("Retirée par le parent", false),
            ("Répondu", true),
            ("Lu", true),
            ("Acceptée", true),
        ]
    );
    assert!(
        e.lignes[3]
            .reponse
            .as_deref()
            .expect("réponse")
            .ends_with(" : « Bon rétablissement. »")
    );
    assert!(e.lignes.iter().all(|l| !l.prendre
        && l.accepter.is_none()
        && !l.refuser
        && !l.repondre
        && l.attente.is_none()));
}

/// D51, D-036 point 5 : le délai se compte jusqu'à l'envoi du parent, pas jusqu'au jour où
/// l'école lit ; envoyée trop tard, la direction décide.
#[sqlx::test(migrations = false)]
async fn le_delai_se_compte_a_l_envoi(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    appel(&pool, &m, DemiJournee::Matin, &[bah]).await;
    let mere = mere_de(&pool, &m, bah, "622000501").await;
    let surveillant = membre(&pool, &m.ctx, "622000503", "surveillant").await;
    let absence = absence_de(&pool, bah, "matin").await;
    let d = envoyer(
        &pool,
        mere,
        bah,
        justification(absence, Some("MALADIE")),
        "",
    )
    .await;
    let l = seule(&pool, &surveillant).await;
    assert!(l.accepter.is_none() && !l.refuser, "hors délai");
    assert_eq!(
        l.pourquoi_pas.as_deref(),
        Some("Hors délai : la direction peut encore l'accepter.")
    );
    assert!(l.a_savoir[0].ends_with("le délai de l'école est de 7 jours."));
    assert!(seule(&pool, &m.ctx).await.accepter.is_some());
    assert_eq!(
        code(dire(&pool, &surveillant, d, oui(None, None)).await),
        "DELAI_DEPASSE"
    );

    // Envoyée deux jours après l'absence, lue des semaines plus tard : dans le délai.
    envoyee_le(&pool, d, LUNDI.midnight().assume_utc() + Duration::days(2)).await;
    let l = seule(&pool, &surveillant).await;
    assert!(l.a_savoir.is_empty(), "{:?}", l.a_savoir);
    let a = l.accepter.expect("dans le délai");
    assert_eq!(a.motif.as_deref(), Some("MALADIE"));
    assert_eq!(l.motif.as_deref(), Some("Motif proposé : Maladie"));
    // Un justificatif refusé hier n'empêche pas d'accepter aujourd'hui ; c'est dit.
    executer(
        &pool,
        "UPDATE absence SET statut = 'refusee', decidee_le = now(), decidee_par = modifie_par",
    )
    .await;
    let l = seule(&pool, &surveillant).await;
    assert_eq!(
        l.a_savoir,
        ["L'école a déjà refusé un justificatif pour cette absence."]
    );
    assert!(l.accepter.is_some());
    // Le secrétariat traite les demandes, mais ne justifie pas.
    let secretaire = membre(&pool, &m.ctx, "622000504", "secretaire").await;
    let l = seule(&pool, &secretaire).await;
    assert!(l.accepter.is_none() && !l.refuser && l.prendre);
    assert!(l.pourquoi_pas.expect("dit").starts_with("Justifier"));
    // La période close : la base refuse, l'écran le dit avant.
    executer(&pool, "UPDATE calendrier_periode SET cloturee = true").await;
    let l = seule(&pool, &surveillant).await;
    assert!(l.accepter.is_none() && l.refuser);
    assert!(l.pourquoi_pas.expect("dit").contains("clôturée"));
    assert_eq!(
        code(dire(&pool, &surveillant, d, oui(None, None)).await),
        "PERIODE_CLOTUREE"
    );
    // Rouverte pour la classe (D-021) : l'écran et la base suivent ensemble.
    rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Un justificatif du portail")
        .await
        .expect("rouvrir");
    assert!(seule(&pool, &surveillant).await.accepter.is_some());
    dire(&pool, &surveillant, d, oui(None, None))
        .await
        .expect("accepter");
    assert_eq!(
        code(ecran_demandes(&pool, &m.prof, &VueDemandes::default(), maintenant()).await),
        "INTERDIT"
    );
}

/// D58 et l'appel corrigé : une absence déjà justifiée, retirée ou refaite entre-temps ne laisse
/// pas la famille sans réponse.
#[sqlx::test(migrations = false)]
async fn deja_justifiee_ou_appel_corrige(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    appel(&pool, &m, DemiJournee::Matin, &[bah, camara]).await;
    appel(&pool, &m, DemiJournee::ApresMidi, &[bah]).await;
    let mere = mere_de(&pool, &m, bah, "622000501").await;
    let (matin, soir) = (
        absence_de(&pool, bah, "matin").await,
        absence_de(&pool, bah, "apres_midi").await,
    );
    let d1 = envoyer(&pool, mere, bah, justification(matin, Some("MALADIE")), "").await;
    // D58 : une explication vaut pour la journée, le portail n'en laisse plus partir deux
    // (D-116) ; mais une école en service peut en avoir reçu avant.
    assert_eq!(
        code(
            envoyer_demande(
                &pool,
                mere,
                &NouvelleDemande {
                    inscription: bah,
                    objet: justification(soir, Some("MALADIE")),
                    contenu: String::new(),
                    cle: None,
                }
            )
            .await
        ),
        "DEMANDE_DEJA_ENVOYEE"
    );
    let d2 = DemandePortailId(Uuid::now_v7());
    executer(
        &pool,
        &format!(
            "INSERT INTO demande_portail (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id,
                                          auteur_id, type, absence_id, contenu, envoyee_le, modifie_par)
             SELECT '{}', ecole_id, annee_scolaire_id, inscription_id, tuteur_id, auteur_id, type,
                    '{}', contenu, envoyee_le + interval '1 second', modifie_par
               FROM demande_portail WHERE id = '{}'",
            d2.0, soir.0, d1.0
        ),
    )
    .await;
    dire(&pool, &m.ctx, d1, oui(None, None))
        .await
        .expect("toute la journée");
    let l = seule(&pool, &m.ctx).await;
    assert_eq!(l.demande, d2);
    assert_eq!(l.a_savoir, ["Cette absence est déjà justifiée."]);
    let a = l.accepter.expect("dire que c'est fait");
    assert_eq!(a.bouton, "Répondre que c'est fait");
    assert!(!a.choisir_motif && !l.refuser);
    let version = "SELECT sum(version)::bigint FROM absence";
    let avant = compter(&pool, version).await;
    let e = dire(&pool, &m.ctx, d2, oui(None, a.reponse.as_deref()))
        .await
        .expect("déjà fait");
    assert_eq!(e.fait.as_deref(), Some("Réponse envoyée."));
    assert_eq!(compter(&pool, version).await, avant, "rien de réécrit");

    // Camara : l'appel est corrigé deux fois ; la ligne d'origine est retirée, une autre la remplace.
    let mere = mere_de(&pool, &m, camara, "622000502").await;
    let origine = absence_de(&pool, camara, "matin").await;
    let d3 = envoyer(
        &pool,
        mere,
        camara,
        justification(origine, Some("DECES")),
        "",
    )
    .await;
    appel(&pool, &m, DemiJournee::Matin, &[bah]).await;
    let l = seule(&pool, &m.ctx).await;
    assert_eq!(
        l.a_savoir,
        ["L'appel a été corrigé : plus d'absence ce jour-là."]
    );
    assert_eq!(
        l.sujet.as_deref(),
        Some("Absence du lundi 02/11/2026, matin")
    );
    appel(&pool, &m, DemiJournee::Matin, &[bah, camara]).await;
    let nouvelle = absence_de(&pool, camara, "matin").await;
    assert_ne!(nouvelle, origine);
    let l = seule(&pool, &m.ctx).await;
    assert_eq!(l.accepter.expect("justifier").bouton, "Justifier l'absence");
    let suivi = ecran_suivi(&pool, &m.ctx, &DemandeSuivi::default(), LUNDI)
        .await
        .expect("absences");
    assert!(suivi.lignes[0].demande_parent.is_some(), "encore signalée");
    dire(&pool, &m.ctx, d3, oui(None, None))
        .await
        .expect("la nouvelle ligne");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM absence WHERE id = '{}' AND statut = 'justifiee'",
                nouvelle.0
            )
        )
        .await,
        1
    );

    // Diallo : corrigé, et plus d'absence du tout.
    let diallo = m.eleves[2];
    appel(&pool, &m, DemiJournee::ApresMidi, &[bah, diallo]).await;
    let mere = mere_de(&pool, &m, diallo, "622000503").await;
    let a = absence_de(&pool, diallo, "apres_midi").await;
    let d4 = envoyer(
        &pool,
        mere,
        diallo,
        justification(a, None),
        "Elle toussait.",
    )
    .await;
    appel(&pool, &m, DemiJournee::ApresMidi, &[bah]).await;
    let a = seule(&pool, &m.ctx).await.accepter.expect("répondre");
    dire(&pool, &m.ctx, d4, oui(None, a.reponse.as_deref()))
        .await
        .expect("sans objet");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM reponse_demande WHERE demande_portail_id = '{}'
                   AND statut = 'acceptee' AND NOT appliquee AND reponse LIKE 'L''appel a été corrigé%'",
                d4.0
            )
        )
        .await,
        1,
        "acceptée, rien d'appliqué"
    );
}

/// Le numéro : la fiche change, le WhatsApp au même ancien numéro suit ; déjà à jour, il
/// suffit de le dire ; un tuteur sorti du portail est à appeler.
#[sqlx::test(migrations = false)]
async fn changer_de_numero(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let mere = mere_de(&pool, &m, bah, "622000501").await;
    executer(
        &pool,
        "UPDATE tuteur SET telephone = '+224622000211', whatsapp = '+224622000211'
          WHERE nom = 'Bah'",
    )
    .await;
    let numero = |t: &str| Objet::ModificationContact {
        telephone: t.into(),
    };
    let d = envoyer(&pool, mere, bah, numero("628112233"), "").await;
    let surveillant = membre(&pool, &m.ctx, "622000503", "surveillant").await;
    let l = seule(&pool, &surveillant).await;
    assert!(l.accepter.is_none() && !l.refuser && l.pourquoi_pas.is_some());
    let l = seule(&pool, &m.ctx).await;
    assert_eq!(
        l.sujet.as_deref(),
        Some("Nouveau numéro : 628\u{a0}11\u{a0}22\u{a0}33")
    );
    assert_eq!(l.contenu, None);
    assert!(
        l.parent.ends_with(" · 622\u{a0}00\u{a0}02\u{a0}11"),
        "{}",
        l.parent
    );
    assert_eq!(
        l.accepter.expect("changer").aide,
        "Le numéro de BAH Mariama passera de 622\u{a0}00\u{a0}02\u{a0}11 à 628\u{a0}11\u{a0}22\u{a0}33."
    );
    let e = dire(&pool, &m.ctx, d, oui(None, None))
        .await
        .expect("changer");
    assert_eq!(e.fait.as_deref(), Some("Numéro changé sur la fiche."));
    let fiche = "SELECT count(*) FROM tuteur WHERE telephone = '+224628112233' AND whatsapp = ";
    assert_eq!(
        compter(&pool, &format!("{fiche}'+224628112233'")).await,
        1,
        "le WhatsApp suit"
    );
    // Un WhatsApp différent reste ; un numéro déjà noté ne demande plus rien.
    executer(
        &pool,
        "UPDATE tuteur SET whatsapp = '+224655000000' WHERE nom = 'Bah'",
    )
    .await;
    let d = envoyer(&pool, mere, bah, numero("628112255"), "").await;
    executer(
        &pool,
        "UPDATE tuteur SET telephone = '+224628112255' WHERE nom = 'Bah'",
    )
    .await;
    executer(
        &pool,
        "UPDATE tutelle SET acces_portail = false
          WHERE tuteur_id = (SELECT id FROM tuteur WHERE nom = 'Bah')",
    )
    .await;
    let l = seule(&pool, &surveillant).await;
    assert_eq!(l.a_savoir[0], "Ce numéro est déjà sur sa fiche.");
    assert!(l.a_savoir[1].starts_with("Ce tuteur n'a plus accès au portail : l'appeler au 628"));
    assert!(
        l.accepter.is_some(),
        "rien à changer : tout le monde peut le dire"
    );
    dire(&pool, &surveillant, d, oui(None, None))
        .await
        .expect("déjà fait");
    executer(
        &pool,
        "UPDATE tutelle SET acces_portail = true
          WHERE tuteur_id = (SELECT id FROM tuteur WHERE nom = 'Bah')",
    )
    .await;
    let d = envoyer(&pool, mere, bah, numero("628112244"), "").await;
    dire(&pool, &m.ctx, d, oui(None, None))
        .await
        .expect("changer");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE telephone = '+224628112244' AND whatsapp = '+224655000000'"
        )
        .await,
        1
    );
}

/// D117, D-042.7 : une sanction contestée se tranche par qui peut l'annuler ; déjà annulée, on
/// le dit.
#[sqlx::test(migrations = false)]
async fn une_sanction_contestee(pool: PgPool) {
    let m = preparer(&pool).await;
    adopter_types_proposes(&pool, &m.ctx).await.expect("types");
    let bah = m.eleves[0];
    let mere = mere_de(&pool, &m, bah, "622000501").await;
    let mut sanctions: Vec<SanctionId> = Vec::new();
    // La seconde n'est pas commencée : l'école peut encore l'annuler elle-même.
    let juin = Some(date!(2027 - 06 - 25));
    for (motif, genre, le) in [
        ("Bavardage", "AVERT_ECRIT", None),
        ("Retards", "RETENUE", juin),
    ] {
        sanctions.push(
            prononcer_sanction(
                &pool,
                &m.ctx,
                &DemandeSanction {
                    inscription: bah,
                    type_sanction: genre.into(),
                    incident: None,
                    motif: motif.into(),
                    date_decision: Some(LUNDI),
                    date_debut: le,
                    date_fin: le,
                    tuteur_informe: None,
                    conseil: None,
                },
            )
            .await
            .expect("sanction")
            .id,
        );
    }
    let recours = |s: SanctionId| Objet::RecoursSanction { sanction: s.0 };
    let d = envoyer(
        &pool,
        mere,
        bah,
        recours(sanctions[0]),
        "Ce n'est pas elle.",
    )
    .await;
    let censeur = membre(&pool, &m.ctx, "622000503", "censeur").await;
    let l = seule(&pool, &censeur).await;
    assert!(l.accepter.is_none() && !l.refuser && l.prendre);
    assert_eq!(
        l.pourquoi_pas.as_deref(),
        Some("Une sanction contestée se tranche par la direction.")
    );
    let l = seule(&pool, &m.ctx).await;
    assert_eq!(
        l.sujet.as_deref(),
        Some("Avertissement écrit du 02/11/2026 : Bavardage")
    );
    assert_eq!(
        code(dire(&pool, &m.ctx, d, non(None)).await),
        "REPONSE_REQUISE"
    );
    let e = dire(&pool, &m.ctx, d, oui(None, Some("Vérifié.")))
        .await
        .expect("accepter");
    assert_eq!(
        e.fait.as_deref(),
        Some("Recours accepté : la sanction est annulée.")
    );

    let d = envoyer(&pool, mere, bah, recours(sanctions[1]), "Le bus.").await;
    let version = compter(
        &pool,
        &format!(
            "SELECT version FROM sanction WHERE id = '{}'",
            sanctions[1].0
        ),
    )
    .await;
    annuler_sanction(&pool, &m.ctx, sanctions[1], version, "Erreur d'élève")
        .await
        .expect("annuler");
    let l = seule(&pool, &m.ctx).await;
    assert_eq!(l.a_savoir, ["Cette sanction est déjà annulée."]);
    assert_eq!(l.sujet.as_deref(), Some("Retenue du 25/06/2027 : Retards"));
    let reponse = l.accepter.expect("le dire").reponse;
    let e = dire(&pool, &m.ctx, d, oui(None, reponse.as_deref()))
        .await
        .expect("déjà annulée");
    assert_eq!(e.fait.as_deref(), Some("Réponse envoyée."));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM sanction WHERE motif_annulation = 'Erreur d''élève'"
        )
        .await,
        1,
        "le motif de l'école reste"
    );
}

/// Chercher, filtrer, et ne perdre aucune demande de l'année d'après.
#[sqlx::test(migrations = false)]
async fn filtres_et_deux_annees(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let mere = mere_de(&pool, &m, bah, "622000501").await;
    let autre = mere_de(&pool, &m, camara, "622000502").await;
    envoyer(&pool, mere, bah, Objet::Message, "Une question de cantine").await;
    envoyer(&pool, autre, camara, Objet::Message, "Bonjour").await;
    let numero = Objet::ModificationContact {
        telephone: "628112233".into(),
    };
    envoyer(&pool, autre, camara, numero, "").await;
    let combien = async |v: VueDemandes| voir(&pool, &m.ctx, v).await.lignes.len();
    let texte = |t: &str| VueDemandes {
        texte: Some(t.into()),
        ..VueDemandes::default()
    };
    assert_eq!(combien(texte("aissatou CAMARA")).await, 2);
    assert_eq!(combien(texte("Cantine")).await, 1);
    assert_eq!(combien(texte("mariama bah")).await, 1);
    assert_eq!(
        combien(VueDemandes {
            type_demande: Some(TypeDemande::ModificationContact),
            ..VueDemandes::default()
        })
        .await,
        1
    );
    assert_eq!(
        combien(VueDemandes {
            inscription: Some(bah),
            ..VueDemandes::default()
        })
        .await,
        1
    );
    let e = voir(
        &pool,
        &m.ctx,
        VueDemandes {
            classe: Some(m.cm2b),
            ..VueDemandes::default()
        },
    )
    .await;
    assert!(e.filtre);
    assert_eq!(e.vide.as_deref(), Some("Aucune demande ne correspond."));

    // Une inscription pour 2027-2028, ouverte en même temps : sa demande se voit aussi.
    let suivante = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année")
    .id;
    executer(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{}'",
            m.annee.0
        ),
    )
    .await;
    ouvrir_calendrier(
        &pool,
        &m.ctx,
        suivante,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    let cm2 = commun::notes::classe(&pool, &m.ctx, suivante, "CM2 A").await;
    let barry = eleve(&pool, &m.ctx, suivante, "Barry", cm2).await;
    let mere = mere_de(&pool, &m, barry, "622000504").await;
    envoyer(&pool, mere, barry, Objet::Message, "La rentrée ?").await;
    let e = voir(&pool, &m.ctx, VueDemandes::default()).await;
    assert_eq!(e.lignes.len(), 4);
    assert_eq!(e.lignes[3].classe, "CM2 A · 2027-2028");
    let accueil = aujourdhui(&pool, &m.ctx, LUNDI).await.expect("accueil");
    let c = accueil
        .cartes
        .iter()
        .find(|c| c.code == "demandes")
        .expect("carte");
    assert_eq!(c.nombre, 4, "l'accueil et l'écran disent pareil");

    // Avant de clôturer, l'année dit qu'elles attendent ; après, on les lit sans y répondre.
    let annees = ecran_annees(&pool, &m.ctx, Some(m.annee), LUNDI)
        .await
        .expect("années");
    let savoir = annees
        .choisie
        .expect("détail")
        .passage
        .expect("clôturer")
        .a_savoir;
    assert!(
        savoir.contains(
            &"3 demandes de parents attendent une réponse : y répondre avant, dans Messages."
                .to_owned()
        ),
        "{savoir:?}"
    );
    cloturer_d_office(&pool, m.annee.0).await;
    let e = voir(
        &pool,
        &m.ctx,
        VueDemandes {
            annee: Some(m.annee),
            ..VueDemandes::default()
        },
    )
    .await;
    assert_eq!(e.lignes.len(), 3);
    assert!(e.lignes.iter().all(|l| {
        !l.prendre
            && !l.repondre
            && l.accepter.is_none()
            && l.pourquoi_pas.as_deref() == Some("L'année est close : on n'y répond plus ici.")
    }));
    let e = voir(&pool, &m.ctx, VueDemandes::default()).await;
    assert_eq!(e.lignes.len(), 1, "l'année de travail seulement");
}

/// D51 : ce que l'école décide directement dans « Absences à suivre » compte jusqu'à ce jour.
#[sqlx::test(migrations = false)]
async fn le_delai_direct_ne_change_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    appel(&pool, &m, DemiJournee::Matin, &[bah]).await;
    let surveillant = membre(&pool, &m.ctx, "622000503", "surveillant").await;
    let a = absence_de(&pool, bah, "matin").await;
    let r = justifier(
        &pool,
        &surveillant,
        a,
        1,
        &DemandeJustification {
            statut: StatutAbsence::Justifiee,
            motif: Some("MALADIE".into()),
            justificatif: Some(Justificatif::MotTuteur),
            commentaire: None,
        },
    )
    .await;
    assert_eq!(code(r), "DELAI_DEPASSE");
}
