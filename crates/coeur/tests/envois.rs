//! L'envoi dehors (T6 P5, D-040) : repli d'un canal à l'autre, crédit, silence de l'école,
//! annulation, péremption, pannes, accusés, clôture des messages à l'école. École et cloud
//! sur la même base ; le passage par la synchronisation est vérifié dans `synchro`.

mod commun;

use std::sync::{Arc, Mutex};

use coeur::messages::ecriture::{NouveauMessage, annuler_message, ecrire_message};
use coeur::messages::envois::{
    EnvoiPret, Fournisseur, Remise, clore_les_messages, crediter, credits, expedier, noter_accuse,
    suivi_envois,
};
use coeur::messages::reglages::{ReglageCanal, regler_canal, regler_silence};
use commun::notes::{Monde, code, preparer};
use commun::{compter, executer, refus};
use domaine::enums::{CanalExterne, ModeCanal, PublicMessage, StatutEnvoi, TypeMouvement};
use domaine::id::{InscriptionId, MessageId};
use domaine::messages::Silence;
use sqlx::PgPool;
use time::macros::time;
use time::{Duration, OffsetDateTime, Time};
use uuid::Uuid;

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

fn en_panne(_: &EnvoiPret) -> Remise {
    Remise::Panne("Délai dépassé".into())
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

async fn statuts(pool: &PgPool) -> Vec<(String, String)> {
    sqlx::query_as("SELECT canal, statut FROM envoi_message ORDER BY adresse, created_at")
        .fetch_all(pool)
        .await
        .expect("envois")
}

// --- Repli et crédit --------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn le_repli_et_le_credit(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let message = ecrire(
        &pool,
        &m,
        &a_la_classe(&m, vec![CanalExterne::Sms, CanalExterne::Whatsapp]),
    )
    .await;
    acheter(&pool, &m, CanalExterne::Sms, 1).await;
    acheter(&pool, &m, CanalExterne::Whatsapp, 5).await;
    let banc = Banc::default();
    let f = banc.fournisseur(whatsapp_refuse);

    // Camara : WhatsApp d'abord (préféré), refusé ; son SMS s'ouvre dans la même passe, mais
    // l'unité de SMS est partie pour Bah. Diallo n'a pas d'adresse : rien dehors.
    let r = expedier(&pool, &f, demain(time!(12:00)))
        .await
        .expect("passe");
    assert_eq!(
        (r.envoyes, r.echecs, r.sans_credit, r.unites, r.ouverts),
        (1, 1, 1, 1, 3)
    );
    assert_eq!(
        banc.adresses(),
        vec!["sms:+224622000111", "whatsapp:+224622000222"]
    );
    let c = credits(&pool, &m.ctx).await.expect("crédits");
    let sms = c
        .iter()
        .find(|c| c.canal == CanalExterne::Sms)
        .expect("sms");
    assert!(sms.epuise && sms.bas && sms.solde == Some(0));

    // Le SMS de Camara attend du crédit : le message reste ouvert.
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 0);

    // Sans crédit : rien de plus ne part, rien n'est envoyé deux fois.
    let r = expedier(&pool, &f, demain(time!(12:05)))
        .await
        .expect("passe");
    assert_eq!((r.envoyes, r.sans_credit), (0, 1));
    acheter(&pool, &m, CanalExterne::Sms, 10).await;
    let r = expedier(&pool, &f, demain(time!(12:10)))
        .await
        .expect("passe");
    assert_eq!((r.envoyes, r.unites), (1, 1));
    assert_eq!(banc.adresses().len(), 3);
    assert_eq!(
        compter(
            &pool,
            "SELECT sum(unites) FROM mouvement_credit WHERE canal = 'sms'"
        )
        .await,
        9
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM mouvement_credit WHERE canal = 'whatsapp' AND type = 'consommation'"
        )
        .await,
        0,
        "un refus ne se paie pas"
    );

    let suivi = suivi_envois(&pool, &m.ctx, message).await.expect("suivi");
    assert_eq!(suivi.len(), 3);
    let camara = suivi
        .iter()
        .find(|s| s.nom.ends_with("Camara"))
        .expect("Camara");
    assert_eq!(
        camara
            .essais
            .iter()
            .map(|e| (e.canal, e.statut))
            .collect::<Vec<_>>(),
        vec![
            (CanalExterne::Whatsapp, StatutEnvoi::Echec),
            (CanalExterne::Sms, StatutEnvoi::Envoye)
        ]
    );
    assert!(
        suivi
            .iter()
            .find(|s| s.nom.ends_with("Diallo"))
            .is_some_and(|s| s.essais.is_empty())
    );
    assert_eq!(
        code(suivi_envois(&pool, &m.prof, message).await),
        "INTERDIT"
    );

    // Accusés : délivré, lu ; un accusé en retard ne fait pas reculer.
    let envoi: Uuid =
        sqlx::query_scalar("SELECT id FROM envoi_message WHERE adresse = '+224622000111'")
            .fetch_one(&pool)
            .await
            .expect("envoi");
    let le = demain(time!(12:20));
    assert!(
        noter_accuse(&pool, envoi, StatutEnvoi::Delivre, le)
            .await
            .expect("délivré")
    );
    assert!(
        noter_accuse(&pool, envoi, StatutEnvoi::Lu, le)
            .await
            .expect("lu")
    );
    assert!(
        !noter_accuse(&pool, envoi, StatutEnvoi::Delivre, le)
            .await
            .expect("en retard")
    );
    assert_eq!(
        code(noter_accuse(&pool, envoi, StatutEnvoi::Echec, le).await),
        "ACCUSE_INVALIDE"
    );

    // La base garde : pas de retour en arrière, pas de second débit, pas de second envoi vivant.
    assert_eq!(
        refus(
            &pool,
            &format!(
                "UPDATE envoi_message SET statut = 'en_attente', unites = NULL WHERE id = '{envoi}'"
            )
        )
        .await
        .code(),
        "ENVOI_DEJA_PARTI"
    );
    assert_eq!(
        refus(
            &pool,
            "UPDATE envoi_message SET statut = 'envoye', unites = 1 WHERE statut = 'echec'"
        )
        .await
        .code(),
        "ENVOI_CLOS"
    );
    assert_eq!(
        refus(
            &pool,
            &format!(
                "INSERT INTO mouvement_credit (id, ecole_id, canal, type, unites, envoi_message_id)
                 SELECT gen_random_uuid(), ecole_id, 'sms', 'consommation', -1, id
                   FROM envoi_message WHERE id = '{envoi}'"
            )
        )
        .await
        .code(),
        "ENVOI_DEJA_DEBITE"
    );
    assert_eq!(
        refus(
            &pool,
            "INSERT INTO mouvement_credit (id, ecole_id, canal, type, unites)
             SELECT gen_random_uuid(), id, 'sms', 'achat', -3 FROM ecole"
        )
        .await
        .code(),
        "MOUVEMENT_INCOHERENT"
    );
    assert_eq!(
        code(
            crediter(
                &pool,
                m.ctx.ecole_id,
                CanalExterne::Sms,
                TypeMouvement::Consommation,
                -1,
                None,
                None
            )
            .await
        ),
        "MOUVEMENT_INCOHERENT"
    );

    // À l'école : plus rien n'attend dehors, le message est clos.
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 1);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM message WHERE statut = 'traite'"
        )
        .await,
        1
    );
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 0);
}

// --- Silence, annulation, péremption, pannes, compte de l'école -------------------------------

#[sqlx::test(migrations = false)]
async fn silence_annulation_peremption_et_pannes(pool: PgPool) {
    let m = ouvrir(&pool).await;
    acheter(&pool, &m, CanalExterne::Sms, 50).await;
    let bah = m.eleves[0];
    let banc = Banc::default();
    let f = banc.fournisseur(remis);

    // L'école se tait de 12 h à 14 h : rien ne part à 13 h, même écrit avant.
    regler_silence(
        &pool,
        &m.ctx,
        Silence {
            debut: time!(12:00),
            fin: time!(14:00),
        },
    )
    .await
    .expect("silence");
    assert_eq!(
        code(
            regler_silence(
                &pool,
                &m.ctx,
                Silence {
                    debut: time!(12:00),
                    fin: time!(12:00)
                }
            )
            .await
        ),
        "SILENCE_INVALIDE"
    );
    assert_eq!(
        code(regler_silence(&pool, &m.prof, Silence::DEFAUT).await),
        "INTERDIT"
    );
    let premier = ecrire(&pool, &m, &a_l_eleve(&m, bah)).await;
    let r = expedier(&pool, &f, demain(time!(13:00)))
        .await
        .expect("passe");
    assert_eq!((r.ouverts, r.envoyes), (1, 0));

    // Annulé avant 14 h : abandonné, jamais remis.
    let version: i64 = sqlx::query_scalar("SELECT version FROM message WHERE id = $1")
        .bind(premier.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_message(&pool, &m.ctx, premier, version)
        .await
        .expect("annuler");
    let r = expedier(&pool, &f, demain(time!(14:30)))
        .await
        .expect("passe");
    assert_eq!((r.abandonnes, r.envoyes), (1, 0));
    assert!(banc.adresses().is_empty());

    // Périmé avant de partir : abandonné aussi.
    let second = ecrire(&pool, &m, &a_l_eleve(&m, bah)).await;
    expedier(&pool, &f, demain(time!(13:00)))
        .await
        .expect("passe");
    executer(
        &pool,
        &format!(
            "UPDATE message SET perime_le = now() - interval '1 hour' WHERE id = '{}'",
            second.0
        ),
    )
    .await;
    let r = expedier(&pool, &f, demain(time!(14:30)))
        .await
        .expect("passe");
    assert_eq!((r.abandonnes, r.envoyes), (1, 0));
    assert_eq!(clore_les_messages(&pool).await.expect("clore"), 1);

    // Pannes passagères : réessayées, puis échec au troisième refus.
    let troisieme = ecrire(&pool, &m, &a_l_eleve(&m, bah)).await;
    let panne = banc.fournisseur(en_panne);
    for (heure, pannes, echecs) in [
        (time!(15:00), 1, 0),
        (time!(15:01), 1, 0),
        (time!(15:02), 0, 1),
    ] {
        let r = expedier(&pool, &panne, demain(heure)).await.expect("passe");
        assert_eq!((r.pannes, r.echecs, r.unites), (pannes, echecs, 0));
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM envoi_message WHERE statut = 'echec' AND tentatives = 3"
        )
        .await,
        1
    );
    let suivi = suivi_envois(&pool, &m.ctx, troisieme).await.expect("suivi");
    assert_eq!(suivi[0].essais[0].erreur.as_deref(), Some("Délai dépassé"));

    // WhatsApp par le compte de l'école : pas de crédit de la plateforme, pas de débit.
    allumer(&pool, &m, CanalExterne::Whatsapp, ModeCanal::CompteEcole).await;
    let camara = m.eleves[1];
    let mut n = a_l_eleve(&m, camara);
    n.canaux_externes = vec![CanalExterne::Whatsapp];
    ecrire(&pool, &m, &n).await;
    let r = expedier(&pool, &f, demain(time!(16:00)))
        .await
        .expect("passe");
    assert_eq!((r.envoyes, r.unites), (1, 0));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM mouvement_credit WHERE canal = 'whatsapp'"
        )
        .await,
        0
    );
    let wa = credits(&pool, &m.ctx).await.expect("crédits");
    assert!(
        wa.iter()
            .any(|c| c.canal == CanalExterne::Whatsapp && c.solde.is_none() && !c.epuise)
    );
    assert_eq!(statuts(&pool).await.len(), 4);
}

// --- Concurrence ------------------------------------------------------------------------------

/// Deux passes en même temps (cinq tours) : un seul envoi remis au fournisseur, une seule
/// unité débitée.
#[sqlx::test(migrations = false)]
async fn deux_expeditions_en_meme_temps(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let banc = Banc::default();
    let f = banc.fournisseur(remis);
    for tour in 1..=5 {
        acheter(&pool, &m, CanalExterne::Sms, 1).await;
        ecrire(&pool, &m, &a_l_eleve(&m, m.eleves[0])).await;
        let le = demain(time!(12:00));
        let (a, b) = tokio::join!(expedier(&pool, &f, le), expedier(&pool, &f, le));
        let (a, b) = (a.expect("a"), b.expect("b"));
        assert_eq!(a.envoyes + b.envoyes, 1, "tour {tour}");
        assert_eq!(banc.adresses().len(), tour, "tour {tour}");
    }
    assert_eq!(
        compter(&pool, "SELECT sum(unites) FROM mouvement_credit").await,
        0,
        "jamais en négatif, jamais deux fois"
    );
}

/// D168, D-100 : ce que la famille reçoit vraiment par SMS.
#[sqlx::test(migrations = false)]
async fn le_sms_dit_ce_que_l_ecole_a_ecrit(pool: PgPool) {
    use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
    use coeur::messages::automatiques::passe_des_messages;
    use coeur::messages::regles::{FicheAnnonce, regler_annonce};
    use domaine::enums::{DemiJournee, Evenement, TypeAbsence};
    let m = ouvrir(&pool).await;
    acheter(&pool, &m, CanalExterne::Sms, 10).await;
    // Un long texte dans la boîte, un texte court et accentué pour le SMS.
    let f = FicheAnnonce {
        canaux: vec![CanalExterne::Sms],
        texte: format!(
            "Absence de {{prenom_eleve}}. {}",
            "Merci d'écrire à l'école. ".repeat(10)
        ),
        texte_sms: Some(format!("{{prenom_eleve}} : absence. {}", "x".repeat(80))),
        ..FicheAnnonce::proposee(Evenement::Absence)
    };
    regler_annonce(&pool, &m.ctx, m.annee, Evenement::Absence, None, &f, true)
        .await
        .expect("règle");
    faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: time::macros::datetime!(2026-11-02 08:00 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: m.eleves[0],
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    let le = demain(time!(12:00));
    passe_des_messages(&pool, le).await.expect("passe");
    let banc = Banc::default();
    let r = expedier(&pool, &banc.fournisseur(remis), le)
        .await
        .expect("envoi");
    assert_eq!((r.envoyes, r.unites), (1, 1), "un seul SMS malgré le « ï »");
    assert_eq!(
        banc.remis.lock().expect("banc")[0].texte,
        format!("Aissatou : absence. {}", "x".repeat(80))
    );
    // Abandonné s'il n'est pas parti sous 48 h.
    assert_eq!(
        compter(
            &pool,
            "SELECT extract(epoch FROM validite_heures * interval '1 hour')::int8 / 3600
               FROM regle_notification"
        )
        .await,
        48
    );
}
