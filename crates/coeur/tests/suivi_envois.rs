//! Phase 10, B42 (D-101) : l'écran « Suivi des envois » — état de chacun, raisons, crédit
//! (D130), boîte de réception (D132), annulation, droits. Les envois sont simulés : un
//! fournisseur d'essai répond à la place d'un vrai.

mod commun;

use std::sync::{Arc, Mutex};

use coeur::accueil::aujourdhui;
use coeur::messages::ecriture::{NouveauMessage, ecrire_message};
use coeur::messages::envois::{
    EnvoiPret, Fournisseur, Remise, clore_les_messages, crediter, expedier,
};
use coeur::messages::reglages::{ReglageCanal, regler_canal};
use coeur::vues::suivi_envois::{
    DetailEnvoi, EcranSuivi, GroupeEnvoi, PeriodeSuivi, VueSuivi, annuler_du_suivi, detail_envoi,
    ecran_suivi,
};
use commun::notes::{Monde, code, preparer};
use commun::{cloturer_d_office, compter, executer};
use domaine::enums::{CanalExterne, ModeCanal, OrigineMessage, PublicMessage, TypeMouvement};
use domaine::id::{InscriptionId, MessageId};
use domaine::messages::Joignable;
use sqlx::PgPool;
use time::macros::time;
use time::{Duration, OffsetDateTime, Time};

/// Demain à l'heure dite : toujours après l'envoi différé d'un message écrit maintenant.
fn demain(h: Time) -> OffsetDateTime {
    (OffsetDateTime::now_utc().date() + Duration::days(1))
        .with_time(h)
        .assume_utc()
}

/// Un fournisseur d'essai : il note ce qu'on lui remet et répond selon le canal.
#[derive(Clone, Default)]
struct Banc {
    remis: Arc<Mutex<Vec<EnvoiPret>>>,
}

impl Banc {
    fn fournisseur(&self, reponse: fn(&EnvoiPret) -> Remise) -> Fournisseur {
        let remis = self.remis.clone();
        Arc::new(move |e: EnvoiPret| {
            let r = reponse(&e);
            remis.lock().expect("banc").push(e);
            Box::pin(async move { r })
        })
    }

    fn adresses(&self) -> Vec<String> {
        self.remis
            .lock()
            .expect("banc")
            .iter()
            .map(|e| format!("{}:{}", e.canal, e.adresse))
            .collect()
    }
}

fn remis(_: &EnvoiPret) -> Remise {
    Remise::Remis {
        reference: None,
        unites: None,
    }
}

fn whatsapp_refuse(e: &EnvoiPret) -> Remise {
    if e.canal == CanalExterne::Whatsapp {
        Remise::Refus("Numéro inconnu de WhatsApp".into())
    } else {
        remis(e)
    }
}

async fn allumer(pool: &PgPool, m: &Monde, canal: CanalExterne, mode: ModeCanal) {
    regler_canal(
        pool,
        &m.ctx,
        &ReglageCanal {
            canal,
            mode,
            nom_expediteur: (canal == CanalExterne::Sms).then(|| "GS KALOUM".into()),
            actif: true,
        },
    )
    .await
    .expect("canal");
}

/// Bah : un téléphone. Camara : un téléphone, WhatsApp accepté et préféré. Diallo : rien.
async fn ouvrir(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    allumer(pool, &m, CanalExterne::Sms, ModeCanal::Plateforme).await;
    allumer(pool, &m, CanalExterne::Whatsapp, ModeCanal::Plateforme).await;
    executer(
        pool,
        "UPDATE tuteur SET telephone = '+224622000111' WHERE nom = 'Bah'",
    )
    .await;
    executer(
        pool,
        "UPDATE tuteur SET telephone = '+224622000222', consentement_whatsapp = true,
                           canal_prefere = 'whatsapp' WHERE nom = 'Camara'",
    )
    .await;
    m
}

fn a_la_classe(m: &Monde, canaux: Vec<CanalExterne>) -> NouveauMessage {
    NouveauMessage {
        annee: m.annee,
        public: PublicMessage::Classe,
        inscription: None,
        classe: Some(m.cm2a),
        niveau: None,
        cycle: None,
        objet: Some("Réunion".into()),
        contenu: "Réunion des parents samedi à 9 h.".into(),
        canaux_externes: canaux,
        forme_externe: None,
        contact_principal_seulement: true,
    }
}

fn a_l_eleve(m: &Monde, i: InscriptionId) -> NouveauMessage {
    NouveauMessage {
        public: PublicMessage::TuteursEleve,
        classe: None,
        inscription: Some(i),
        ..a_la_classe(m, vec![CanalExterne::Sms])
    }
}

async fn ecrire(pool: &PgPool, m: &Monde, n: &NouveauMessage) -> MessageId {
    ecrire_message(pool, &m.ctx, n)
        .await
        .expect("message")
        .id
        .expect("écrit")
}

async fn acheter(pool: &PgPool, m: &Monde, canal: CanalExterne, unites: i32) {
    crediter(
        pool,
        m.ctx.ecole_id,
        canal,
        TypeMouvement::Achat,
        unites,
        Some(i64::from(unites) * 300),
        Some("Bon 12"),
    )
    .await
    .expect("achat");
}

async fn ecran(pool: &PgPool, m: &Monde, vue: &VueSuivi) -> EcranSuivi {
    ecran_suivi(pool, &m.ctx, vue, OffsetDateTime::now_utc())
        .await
        .expect("écran")
}

async fn detail(pool: &PgPool, m: &Monde, message: MessageId) -> DetailEnvoi {
    detail_envoi(pool, &m.ctx, message, None, OffsetDateTime::now_utc())
        .await
        .expect("détail")
}

/// « Nom : état | raison | raison ».
fn dit(d: &DetailEnvoi, nom: &str) -> String {
    let l = d
        .destinataires
        .iter()
        .find(|l| l.nom.starts_with(nom))
        .expect(nom);
    let mut t = vec![l.etat.texte.clone()];
    t.extend(l.raisons.iter().cloned());
    t.join(" | ")
}

fn pastilles(e: &EcranSuivi, i: usize) -> Vec<&str> {
    e.lignes[i].etats.iter().map(|p| p.texte.as_str()).collect()
}

fn carte(e: &EcranSuivi, g: GroupeEnvoi) -> (&str, &str) {
    let c = e.cartes.iter().find(|c| c.groupe == g).expect("carte");
    (c.nombre.as_str(), c.detail.as_str())
}

const SANS_COMPTE: &str = "Sans compte au portail : ne peut pas encore le lire.";

/// D130 : ce qui part, ce qui échoue, ce qui attend du crédit, qui n'a pas d'adresse.
#[sqlx::test(migrations = false)]
async fn du_depart_a_l_arrivee(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let message = ecrire(
        &pool,
        &m,
        &a_la_classe(&m, vec![CanalExterne::Sms, CanalExterne::Whatsapp]),
    )
    .await;
    let e = ecran(&pool, &m, &VueSuivi::default()).await;
    assert!(e.hors_ligne.is_some(), "école pas reliée");
    assert!(e.sans_canal.is_none());
    assert_eq!(pastilles(&e, 0), vec!["1 pas joint", "2 en attente"]);
    assert_eq!(e.lignes[0].titre, "Réunion");
    assert!(e.lignes[0].detail.contains("CM2 A"), "{:?}", e.lignes[0]);
    assert!(e.credits.iter().all(|c| c.reste == "Aucun crédit"));
    let d = detail(&pool, &m, message).await;
    assert_eq!(d.canaux, "Boîte de réception, et SMS ou WhatsApp.");
    assert!(
        d.destinataires[0].nom.starts_with("DIALLO"),
        "les pas joints d'abord"
    );
    assert_eq!(
        dit(&d, "DIALLO"),
        format!("Pas joint | Aucune adresse pour SMS ou WhatsApp. | {SANS_COMPTE}")
    );
    assert_eq!(
        d.destinataires[0]
            .detail
            .split(" · ")
            .next()
            .map(|x| x.starts_with("Tuteur de ")),
        Some(true)
    );
    assert!(d.destinataires[0].eleve.is_some());

    // Une unité de SMS : elle va à Bah ; WhatsApp refuse Camara, dont le SMS attend.
    acheter(&pool, &m, CanalExterne::Sms, 1).await;
    acheter(&pool, &m, CanalExterne::Whatsapp, 500).await;
    let banc = Banc::default();
    let f = banc.fournisseur(whatsapp_refuse);
    expedier(&pool, &f, demain(time!(12:00)))
        .await
        .expect("passe");
    let d = detail(&pool, &m, message).await;
    assert_eq!(dit(&d, "BAH"), "Parti | SMS : parti.");
    assert_eq!(
        dit(&d, "CAMARA"),
        format!(
            "En attente | WhatsApp : pas arrivé (Numéro inconnu de WhatsApp). | SMS : attend du crédit. | {SANS_COMPTE}"
        )
    );
    let e = ecran(&pool, &m, &VueSuivi::default()).await;
    assert_eq!(
        pastilles(&e, 0),
        vec!["1 pas joint", "1 en attente", "1 parti"]
    );
    let sms = &e.credits[0];
    assert_eq!((sms.libelle, sms.reste.as_str()), ("SMS", "Aucun crédit"));
    assert_eq!(
        sms.alerte.as_deref(),
        Some("1 envoi attend du crédit. En racheter auprès de la plateforme.")
    );
    let detail_sms = sms.detail.clone().expect("détail");
    assert!(
        detail_sms.starts_with("Parti en 30 jours : 1 SMS · dernier achat : 1 (300\u{a0}GNF) le "),
        "{detail_sms}"
    );
    assert_eq!(e.credits[1].reste, "500 restants");
    assert_eq!(e.credits[1].alerte, None);

    // La direction est alertée dès l'accueil ; plus rien après l'achat.
    let le = OffsetDateTime::now_utc().date();
    let a = aujourdhui(&pool, &m.ctx, le).await.expect("accueil");
    let c = a.cartes.iter().find(|c| c.code == "credit").expect("carte");
    assert_eq!(c.phrase, "1 envoi attend du crédit pour partir.");
    assert_eq!(c.ecran, "messages.suivi");
    acheter(&pool, &m, CanalExterne::Sms, 50).await;
    let a = aujourdhui(&pool, &m.ctx, le).await.expect("accueil");
    assert!(a.cartes.iter().all(|c| c.code != "credit"));
    expedier(&pool, &f, demain(time!(12:10)))
        .await
        .expect("passe");
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 1);
    let e = ecran(&pool, &m, &VueSuivi::default()).await;
    assert_eq!(pastilles(&e, 0), vec!["1 pas joint", "2 partis"]);
    assert_eq!(e.credits[0].reste, "49 restants");
    assert_eq!(e.credits[0].alerte.as_deref(), Some("Bientôt épuisé."));
}

/// Un message de plusieurs SMS attend si le reste ne suffit pas : l'écran le dit.
#[sqlx::test(migrations = false)]
async fn un_reste_qui_ne_suffit_pas(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let message = ecrire(&pool, &m, &a_la_classe(&m, vec![CanalExterne::Sms])).await;
    // Le texte propre au SMS (D168) part tel quel : ici, deux SMS.
    let mut cx = pool.acquire().await.expect("connexion");
    sqlx::raw_sql(
        "SET session_replication_role = replica;
         UPDATE message SET textes_externes =
             jsonb_build_object('sms', repeat('Reunion des parents samedi. ', 10));
         SET session_replication_role = origin;",
    )
    .execute(&mut *cx)
    .await
    .expect("texte du SMS");
    drop(cx);
    acheter(&pool, &m, CanalExterne::Sms, 1).await;
    let f = Banc::default().fournisseur(remis);
    expedier(&pool, &f, demain(time!(12:00)))
        .await
        .expect("passe");
    let d = detail(&pool, &m, message).await;
    assert!(
        dit(&d, "BAH").contains("SMS : attend du crédit."),
        "{}",
        dit(&d, "BAH")
    );
}

/// D132 : qui a ouvert le message dans sa boîte est informé, même si le SMS a échoué ; un
/// compte sans lecture ni adresse a au moins le message dans sa boîte.
#[sqlx::test(migrations = false)]
async fn la_boite_de_reception_compte(pool: PgPool) {
    let m = ouvrir(&pool).await;
    executer(
        &pool,
        "UPDATE tuteur SET utilisateur_id = (SELECT id FROM utilisateur ORDER BY id LIMIT 1)
          WHERE nom = 'Bah'",
    )
    .await;
    let message = ecrire(&pool, &m, &a_la_classe(&m, vec![CanalExterne::Sms])).await;
    acheter(&pool, &m, CanalExterne::Sms, 50).await;
    let f = Banc::default().fournisseur(|_| Remise::Refus("Numéro inconnu".into()));
    expedier(&pool, &f, demain(time!(12:00)))
        .await
        .expect("passe");
    let d = detail(&pool, &m, message).await;
    assert_eq!(
        dit(&d, "BAH"),
        "Pas joint | SMS : pas arrivé (Numéro inconnu). | Le message est dans sa boîte de réception, pas encore lu."
    );
    executer(
        &pool,
        "INSERT INTO lecture_message (id, ecole_id, annee_scolaire_id, destinataire_message_id, lecteur_id)
         SELECT gen_random_uuid(), d.ecole_id, d.annee_scolaire_id, d.id, t.utilisateur_id
           FROM destinataire_message d JOIN tuteur t ON t.id = d.tuteur_id WHERE t.nom = 'Bah'",
    )
    .await;
    let d = detail(&pool, &m, message).await;
    assert!(dit(&d, "BAH").starts_with("Lu"), "{}", dit(&d, "BAH"));

    // Boîte seulement : avec un compte, elle suffit ; sans compte, personne n'est informé.
    let seul = ecrire(&pool, &m, &a_la_classe(&m, Vec::new())).await;
    let d = detail(&pool, &m, seul).await;
    assert_eq!(d.canaux, "Boîte de réception du portail seulement.");
    assert_eq!(dit(&d, "BAH"), "Dans sa boîte, pas encore lu");
    assert_eq!(dit(&d, "CAMARA"), format!("Pas joint | {SANS_COMPTE}"));
}

/// D131 : un refus des messages automatiques n'est pas un échec.
#[sqlx::test(migrations = false)]
async fn un_refus_n_est_pas_un_echec(pool: PgPool) {
    let m = ouvrir(&pool).await;
    executer(
        &pool,
        "UPDATE tuteur SET refuse_messages_automatiques = true WHERE nom = 'Bah'",
    )
    .await;
    let message = ecrire(&pool, &m, &a_la_classe(&m, vec![CanalExterne::Sms])).await;
    let mut cx = pool.acquire().await.expect("connexion");
    sqlx::raw_sql(
        "SET session_replication_role = replica;
         UPDATE message SET origine = 'automatique', evenement = 'absence', auteur_id = NULL,
                            sources = ARRAY['absence:essai'],
                            public = 'tuteurs_eleve', classe_id = NULL,
                            inscription_id = (SELECT inscription_id FROM tutelle LIMIT 1);
         SET session_replication_role = origin;",
    )
    .execute(&mut *cx)
    .await
    .expect("automatique");
    drop(cx);
    let d = detail(&pool, &m, message).await;
    assert_eq!(
        dit(&d, "BAH"),
        format!("N'en veut pas | Ne veut pas de messages automatiques dehors. | {SANS_COMPTE}")
    );
    let e = ecran(&pool, &m, &VueSuivi::default()).await;
    assert!(e.lignes[0].titre.starts_with("Une absence"));
    assert!(
        e.lignes[0].annuler.is_none(),
        "un automatique se retire tout seul"
    );
    assert_eq!(carte(&e, GroupeEnvoi::NonJoints).1, "1 destinataire");
}

/// D-100, point 10 : un canal éteint n'emporte plus rien, même ce qui l'attendait déjà.
#[sqlx::test(migrations = false)]
async fn un_canal_eteint_n_emporte_plus_rien(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let message = ecrire(&pool, &m, &a_la_classe(&m, vec![CanalExterne::Sms])).await;
    let banc = Banc::default();
    let f = banc.fournisseur(remis);
    // Sans crédit : les SMS sont ouverts et attendent.
    expedier(&pool, &f, demain(time!(12:00)))
        .await
        .expect("passe");
    executer(
        &pool,
        "UPDATE configuration_canal SET actif = false WHERE canal = 'sms'",
    )
    .await;
    acheter(&pool, &m, CanalExterne::Sms, 50).await;
    expedier(&pool, &f, demain(time!(12:10)))
        .await
        .expect("passe");
    assert!(banc.adresses().is_empty(), "{:?}", banc.adresses());
    let d = detail(&pool, &m, message).await;
    assert_eq!(
        dit(&d, "BAH"),
        format!("Pas joint | SMS : pas arrivé (Canal éteint par l'école). | {SANS_COMPTE}")
    );
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 1);
    // Le crédit payé d'un canal éteint reste visible.
    let e = ecran(&pool, &m, &VueSuivi::default()).await;
    let sms = e
        .credits
        .iter()
        .find(|c| c.canal == CanalExterne::Sms)
        .expect("sms");
    assert_eq!(
        sms.alerte.as_deref(),
        Some("Éteint : ce crédit reste à l'école.")
    );
}

/// Un message périmé avant d'avoir pu partir (école sans Internet) se clôt et se dit.
#[sqlx::test(migrations = false)]
async fn un_message_perime_se_clot(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let message = ecrire(&pool, &m, &a_la_classe(&m, vec![CanalExterne::Sms])).await;
    let mut cx = pool.acquire().await.expect("connexion");
    sqlx::raw_sql(
        "SET session_replication_role = replica;
         UPDATE message SET programme_pour = NULL, perime_le = now() - interval '1 hour';
         SET session_replication_role = origin;",
    )
    .execute(&mut *cx)
    .await
    .expect("périmé");
    drop(cx);
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 1);
    let d = detail(&pool, &m, message).await;
    assert_eq!(
        dit(&d, "BAH"),
        format!("Pas joint | Pas parti à temps : le message n'était plus utile. | {SANS_COMPTE}")
    );
}

/// Filtres, recherche, pages, année passée, annulation, droits.
#[sqlx::test(migrations = false)]
async fn trouver_et_annuler(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let premier = ecrire(&pool, &m, &a_la_classe(&m, vec![CanalExterne::Sms])).await;
    let mut autre = a_l_eleve(&m, m.eleves[0]);
    autre.objet = Some("Cahier oublié".into());
    ecrire(&pool, &m, &autre).await;
    let e = ecran(&pool, &m, &VueSuivi::default()).await;
    assert_eq!(e.compte, "2 messages");
    assert_eq!(e.lignes[0].titre.split(" · ").next(), Some("Cahier oublié"));
    assert!(e.lignes[0].titre.contains(" · "), "l'élève est nommé");
    let chercher = |t: &str| VueSuivi {
        texte: Some(t.into()),
        ..VueSuivi::default()
    };
    for (texte, attendu) in [
        ("cahier", 1),
        ("REUNION", 2),
        ("parents", 2),
        ("bah zzz", 0),
        ("réunion samedi", 2),
        ("oublie cahier", 1),
        ("camara", 1),
        ("zzz", 0),
        ("!!", 0),
        ("%", 0),
    ] {
        let e = ecran(&pool, &m, &chercher(texte)).await;
        assert_eq!(e.lignes.len(), attendu, "{texte}");
        assert_eq!(e.vide.is_some(), attendu == 0, "{texte}");
        assert!(e.filtre);
    }
    for (origine, attendu) in [
        (OrigineMessage::Manuel, 2),
        (OrigineMessage::Automatique, 0),
    ] {
        let v = VueSuivi {
            origine: Some(origine),
            ..VueSuivi::default()
        };
        assert_eq!(ecran(&pool, &m, &v).await.lignes.len(), attendu);
    }
    let non_joints = VueSuivi {
        groupe: Some(GroupeEnvoi::NonJoints),
        page: Some(99),
        ..VueSuivi::default()
    };
    let e = ecran(&pool, &m, &non_joints).await;
    assert_eq!((e.lignes.len(), e.page, e.pages), (1, 1, 1));

    // Le mois d'abord : un vieux message se retrouve sur l'année.
    let mut cx = pool.acquire().await.expect("connexion");
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SET session_replication_role = replica;
         UPDATE message SET created_at = now() - interval '40 days' WHERE id = '{premier}';
         SET session_replication_role = origin;"
    )))
    .execute(&mut *cx)
    .await
    .expect("vieux");
    drop(cx);
    assert_eq!(ecran(&pool, &m, &VueSuivi::default()).await.lignes.len(), 1);
    let annee = VueSuivi {
        periode: Some(PeriodeSuivi::Annee),
        ..VueSuivi::default()
    };
    let e = ecran(&pool, &m, &annee).await;
    assert_eq!(e.lignes.len(), 2);

    // Annuler : la question, le refus d'une version dépassée, puis l'état.
    let l = &e.lignes[1];
    assert!(
        l.annuler
            .as_deref()
            .is_some_and(|q| q.starts_with("Annuler ce message ?"))
    );
    let maintenant = OffsetDateTime::now_utc();
    assert_eq!(
        code(annuler_du_suivi(&pool, &m.ctx, l.message, l.version + 1, &annee, maintenant).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let e = annuler_du_suivi(&pool, &m.ctx, l.message, l.version, &annee, maintenant)
        .await
        .expect("annulé");
    assert!(e.fait.is_some());
    assert_eq!(pastilles(&e, 1), vec!["Annulé"]);
    assert!(e.lignes[1].annuler.is_none());
    assert_eq!(carte(&e, GroupeEnvoi::NonJoints).0, "0");

    // Sans le droit : rien, ni l'écran, ni un message, ni l'annulation.
    let l = &e.lignes[0];
    assert_eq!(
        code(ecran_suivi(&pool, &m.prof, &annee, maintenant).await),
        "INTERDIT"
    );
    assert_eq!(
        code(detail_envoi(&pool, &m.prof, l.message, None, maintenant).await),
        "INTERDIT"
    );
    assert_eq!(
        code(annuler_du_suivi(&pool, &m.prof, l.message, l.version, &annee, maintenant).await),
        "INTERDIT"
    );
    // Qui consulte seulement ne se voit pas proposer d'annuler le message d'un autre.
    coeur::acces::ajuster_permission(&pool, &m.ctx, "enseignant", "communication.consulter", true)
        .await
        .expect("droit");
    let e = ecran_suivi(&pool, &m.prof, &annee, maintenant)
        .await
        .expect("consulter");
    assert!(e.lignes.iter().all(|l| l.annuler.is_none()));

    // Ni à qui n'a plus aucun droit d'écrire, même sur son propre message.
    let mut cx = pool.acquire().await.expect("connexion");
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SET session_replication_role = replica;
         UPDATE message SET auteur_id = '{}' WHERE statut <> 'annule';
         SET session_replication_role = origin;",
        m.prof.utilisateur_id.0
    )))
    .execute(&mut *cx)
    .await
    .expect("auteur");
    drop(cx);
    let e = ecran_suivi(&pool, &m.prof, &annee, maintenant)
        .await
        .expect("le sien");
    assert!(e.lignes[0].annuler.is_some(), "le sien s'annule");
    coeur::acces::ajuster_permission(
        &pool,
        &m.ctx,
        "enseignant",
        "message.envoyer_siennes",
        false,
    )
    .await
    .expect("droit retiré");
    let e = ecran_suivi(&pool, &m.prof, &annee, maintenant)
        .await
        .expect("consulter");
    assert!(e.lignes.iter().all(|l| l.annuler.is_none()));

    // Une année close se lit, sans rien proposer.
    cloturer_d_office(&pool, m.annee.0).await;
    let e = ecran(
        &pool,
        &m,
        &VueSuivi {
            annee: Some(m.annee),
            ..VueSuivi::default()
        },
    )
    .await;
    assert_eq!(e.lignes.len(), 2);
    assert!(e.periodes.is_empty());
    assert!(e.lignes.iter().all(|l| l.annuler.is_none()));
    assert_eq!(
        carte(&e, GroupeEnvoi::Attente).0,
        "0",
        "plus rien ne partira"
    );
}

/// La vue et `Joignable::canaux` disent la même chose, pour toutes les situations d'un tuteur.
#[sqlx::test(migrations = false)]
async fn le_suivi_et_le_moteur_disent_pareil(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let canaux = [CanalExterne::Sms, CanalExterne::Whatsapp];
    ecrire(&pool, &m, &a_l_eleve(&m, m.eleves[0])).await;
    let mut cx = pool.acquire().await.expect("connexion");
    sqlx::raw_sql(
        "SET session_replication_role = replica;
         UPDATE message SET canaux_externes = ARRAY['sms', 'whatsapp']",
    )
    .execute(&mut *cx)
    .await
    .expect("canaux");
    let mut vus = [0, 0];
    for n in 0..64_u32 {
        let b = |i: u32| n >> i & 1 == 1;
        let j = Joignable {
            telephone: b(0).then(|| "+224622000001".into()),
            whatsapp: b(1).then(|| "+224622000002".into()),
            consentement_whatsapp: b(2),
            refuse_messages_automatiques: b(3),
            ..Joignable::default()
        };
        let (automatique, sms) = (b(4), b(5));
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "UPDATE tuteur SET telephone = {}, whatsapp = {}, consentement_whatsapp = {},
                               refuse_messages_automatiques = {};
             UPDATE message SET {};
             UPDATE configuration_canal SET actif = {sms} WHERE canal = 'sms';",
            j.telephone
                .as_deref()
                .map_or("NULL".into(), |t| format!("'{t}'")),
            j.whatsapp
                .as_deref()
                .map_or("NULL".into(), |t| format!("'{t}'")),
            b(2),
            b(3),
            if automatique {
                "origine = 'automatique', evenement = 'absence', sources = ARRAY['x'], auteur_id = NULL"
            } else {
                "origine = 'manuel', evenement = NULL, auteur_id = gen_random_uuid()"
            },
        )))
        .execute(&mut *cx)
        .await
        .expect("situation");
        let allumes: Vec<CanalExterne> = canaux
            .into_iter()
            .filter(|c| sms || *c != CanalExterne::Sms)
            .collect();
        let attendu = !j.canaux(&allumes, automatique).is_empty();
        let (joignable, attente): (bool, bool) = sqlx::query_as(
            "SELECT bool_and(joignable), bool_and(etat = 'attente') FROM suivi_destinataire",
        )
        .fetch_one(&mut *cx)
        .await
        .expect("vue");
        assert_eq!((joignable, attente), (attendu, attendu), "situation {n}");
        vus[usize::from(attendu)] += 1;
    }
    assert!(vus[0] > 5 && vus[1] > 5, "{vus:?}");
    sqlx::raw_sql("SET session_replication_role = origin")
        .execute(&mut *cx)
        .await
        .expect("fin");
    drop(cx);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM envoi_message").await,
        0
    );
}
