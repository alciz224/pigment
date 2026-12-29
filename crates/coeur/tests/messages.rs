//! Les messages de l'école (T6 P4a, D-038) : canaux, modèles, coordonnées, messages écrits à
//! la main, boîte de réception du personnel, annulation.

mod commun;

use coeur::Erreur;
use coeur::messages::boites::{boite_personnel, lire_message_personnel};
use coeur::messages::ecriture::{
    MessageEcrit, NouveauMessage, annuler_message, apercu_message, ecrire_message, messages_ecrits,
};
use coeur::messages::reglages::{
    Coordonnees, FicheModele, ReglageCanal, canaux, creer_modele, modeles, modifier_coordonnees,
    modifier_modele, regler_canal,
};
use coeur::scolarite::tuteurs::{DemandeTutelle, rattacher_tuteur};
use domaine::enums::{
    Canal, CanalExterne, FormeExterne, LienTutelle, ModeCanal, PublicMessage, StatutMessage,
};
use domaine::id::{DestinataireMessageId, InscriptionId, MessageId, TuteurId};
use sqlx::PgPool;
use uuid::Uuid;

use commun::notes::{self, Monde, code};
use commun::{compter, executer, refus};

fn message(m: &Monde, public: PublicMessage, contenu: &str) -> NouveauMessage {
    NouveauMessage {
        annee: m.annee,
        public,
        inscription: None,
        classe: (public == PublicMessage::Classe).then_some(m.cm2a),
        niveau: None,
        cycle: None,
        objet: Some("Information".into()),
        contenu: contenu.into(),
        canaux_externes: Vec::new(),
        forme_externe: None,
        contact_principal_seulement: false,
    }
}

fn a_l_eleve(m: &Monde, i: InscriptionId, contenu: &str) -> NouveauMessage {
    NouveauMessage {
        inscription: Some(i),
        ..message(m, PublicMessage::TuteursEleve, contenu)
    }
}

async fn tuteur_de(pool: &PgPool, i: InscriptionId) -> TuteurId {
    TuteurId(
        sqlx::query_scalar(
            "SELECT tuteur_id FROM tutelle WHERE inscription_id = $1 AND contact_principal",
        )
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("tuteur"),
    )
}

async fn version_tuteur(pool: &PgPool, t: TuteurId) -> i64 {
    sqlx::query_scalar("SELECT version FROM tuteur WHERE id = $1")
        .bind(t.0)
        .fetch_one(pool)
        .await
        .expect("version")
}

async fn sms_allume(pool: &PgPool, m: &Monde) {
    regler_canal(
        pool,
        &m.ctx,
        &ReglageCanal {
            canal: CanalExterne::Sms,
            mode: ModeCanal::Plateforme,
            nom_expediteur: Some("GS KALOUM".into()),
            actif: true,
        },
    )
    .await
    .expect("sms");
}

#[sqlx::test(migrations = false)]
async fn canaux_modeles_et_coordonnees(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let mut r = ReglageCanal {
        canal: CanalExterne::Sms,
        mode: ModeCanal::Plateforme,
        nom_expediteur: None,
        actif: true,
    };
    assert_eq!(
        code(regler_canal(&pool, &m.ctx, &r).await),
        "EXPEDITEUR_REQUIS"
    );
    r.nom_expediteur = Some("Groupe scolaire".into());
    assert_eq!(
        code(regler_canal(&pool, &m.ctx, &r).await),
        "EXPEDITEUR_SMS_INVALIDE"
    );
    r.nom_expediteur = Some("GS KALOUM".into());
    let premier = regler_canal(&pool, &m.ctx, &r).await.expect("sms");
    r.actif = false;
    assert_eq!(
        regler_canal(&pool, &m.ctx, &r).await.expect("de nouveau"),
        premier
    );
    assert_eq!(code(regler_canal(&pool, &m.prof, &r).await), "INTERDIT");
    let vus = canaux(&pool, &m.ctx).await.expect("canaux");
    assert_eq!((vus.len(), vus[0].actif), (1, false));
    assert_eq!(
        refus(
            &pool,
            "UPDATE configuration_canal SET nom_expediteur = NULL"
        )
        .await
        .code(),
        "EXPEDITEUR_REQUIS"
    );

    // Modèles.
    let mut f = FicheModele {
        nom: "Sortie".into(),
        evenement: None,
        canal: Canal::Portail,
        objet: None,
        contenu: "La sortie de la {classe} aura lieu le {date}.".into(),
        actif: true,
    };
    assert_eq!(code(creer_modele(&pool, &m.ctx, &f).await), "OBJET_REQUIS");
    f.objet = Some("Sortie scolaire".into());
    f.contenu = "Bonjour {prenom}".into();
    assert_eq!(code(creer_modele(&pool, &m.ctx, &f).await), "CHAMP_INCONNU");
    f.contenu =
        "La fête de la {classe} aura lieu le {date}. Prévoir une tenue légère et de l'eau.".into();
    let id = creer_modele(&pool, &m.ctx, &f).await.expect("modèle");
    assert_eq!(
        code(creer_modele(&pool, &m.ctx, &f).await),
        "MODELE_EN_DOUBLE"
    );
    f.canal = Canal::Sms;
    creer_modele(&pool, &m.ctx, &f)
        .await
        .expect("même nom, autre canal");
    assert_eq!(
        code(modifier_modele(&pool, &m.ctx, id, 7, &f).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    f.canal = Canal::Portail;
    assert_eq!(
        modifier_modele(&pool, &m.ctx, id, 1, &f)
            .await
            .expect("modifier"),
        2
    );
    let liste = modeles(&pool, &m.prof).await.expect("l'enseignant les lit");
    assert_eq!(liste.len(), 2);
    assert_eq!(
        (liste[0].sms, liste[0].sms_sans_accents),
        (2, 1),
        "« ê » coûte un SMS de plus"
    );

    // Coordonnées du tuteur.
    let t = tuteur_de(&pool, m.eleves[0]).await;
    let mut c = Coordonnees {
        email: Some("pas une adresse".into()),
        ..Coordonnees::default()
    };
    let v = version_tuteur(&pool, t).await;
    assert_eq!(
        code(modifier_coordonnees(&pool, &m.ctx, t, v, &c).await),
        "EMAIL_INVALIDE"
    );
    c.email = None;
    c.canal_prefere = Some(CanalExterne::Email);
    assert_eq!(
        code(modifier_coordonnees(&pool, &m.ctx, t, v, &c).await),
        "PREFERENCE_SANS_ADRESSE"
    );
    c.canal_prefere = Some(CanalExterne::Sms);
    assert_eq!(
        code(modifier_coordonnees(&pool, &m.ctx, t, v, &c).await),
        "PREFERENCE_SANS_ADRESSE",
        "pas encore de téléphone"
    );
    c.canal_prefere = Some(CanalExterne::Whatsapp);
    c.whatsapp = Some("622 00 07 01".into());
    assert_eq!(
        code(modifier_coordonnees(&pool, &m.ctx, t, v, &c).await),
        "WHATSAPP_SANS_ACCORD"
    );
    c.consentement_whatsapp = true;
    c.email = Some("Mariama.Bah@Exemple.GN ".into());
    let nouvelle = modifier_coordonnees(&pool, &m.ctx, t, v, &c)
        .await
        .expect("coordonnées");
    assert_eq!(nouvelle, v + 1);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE email = 'mariama.bah@exemple.gn'
               AND whatsapp = '+224622000701' AND canal_prefere = 'whatsapp'"
        )
        .await,
        1
    );
    assert_eq!(
        code(modifier_coordonnees(&pool, &m.ctx, t, v, &c).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
}

#[sqlx::test(migrations = false)]
async fn un_message_aux_familles(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    for (tel, nom) in [("801", "Bah"), ("802", "Camara")] {
        executer(
            &pool,
            &format!("UPDATE tuteur SET telephone = '+224622000{tel}' WHERE nom = '{nom}'"),
        )
        .await;
    }
    // La tutrice de Camara répond aussi de Diallo, sans en être le contact principal.
    rattacher_tuteur(
        &pool,
        &m.ctx,
        &DemandeTutelle {
            inscription: diallo,
            tuteur: tuteur_de(&pool, camara).await,
            lien: LienTutelle::Tante,
            contact_principal: false,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");

    // Un message collectif ne nomme aucun élève.
    let mut classe = message(
        &m,
        PublicMessage::Classe,
        "Bonjour, {prenom_eleve} sort tôt.",
    );
    assert_eq!(
        code(ecrire_message(&pool, &m.ctx, &classe).await),
        "MESSAGE_COLLECTIF_INDIVIDUEL"
    );
    classe.contenu = "La {classe} sort à 11 h le {date}.".into();
    classe.canaux_externes = vec![CanalExterne::Sms, CanalExterne::Sms];
    assert_eq!(
        code(ecrire_message(&pool, &m.ctx, &classe).await),
        "CANAL_ETEINT"
    );
    sms_allume(&pool, &m).await;

    // L'aperçu dit tout et n'écrit rien.
    let apercu = apercu_message(&pool, &m.ctx, &classe)
        .await
        .expect("aperçu");
    assert_eq!(compter(&pool, "SELECT count(*) FROM message").await, 0);
    assert_eq!(apercu.id, None);
    assert!(
        apercu.contenu.starts_with("La CM2 A sort à 11 h le "),
        "{}",
        apercu.contenu
    );
    assert_eq!(
        (
            apercu.destinataires,
            apercu.sans_compte,
            apercu.joints_dehors,
            apercu.sms
        ),
        (3, 3, 2, 2),
        "un tuteur de deux enfants reçoit une fois ; Diallo n'a pas de téléphone"
    );
    assert_eq!(apercu.forme_externe, FormeExterne::Copie);
    let ecrit = ecrire_message(&pool, &m.ctx, &classe)
        .await
        .expect("écrire");
    assert_eq!(
        MessageEcrit {
            id: None,
            ..ecrit.clone()
        },
        apercu
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM destinataire_message
              WHERE inscription_id IS NULL AND adresse IS NOT NULL"
        )
        .await,
        2
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM message WHERE canaux_externes = '{sms}'"
        )
        .await,
        1,
        "un canal demandé deux fois l'est une fois"
    );

    // Un message individuel : le prénom est rempli ; la tante de Diallo le reçoit aussi,
    // sauf si l'on n'écrit qu'aux contacts principaux.
    let mut individuel = a_l_eleve(
        &m,
        diallo,
        "Bonjour, {prenom_eleve} {nom_eleve} a oublié son cahier.",
    );
    let e = ecrire_message(&pool, &m.ctx, &individuel)
        .await
        .expect("individuel");
    assert_eq!(e.contenu, "Bonjour, Aïssatou Diallo a oublié son cahier.");
    assert_eq!(e.destinataires, 2);
    individuel.contact_principal_seulement = true;
    assert_eq!(
        apercu_message(&pool, &m.ctx, &individuel)
            .await
            .expect("aperçu")
            .destinataires,
        1
    );
    assert_eq!(
        code(
            ecrire_message(
                &pool,
                &m.ctx,
                &a_l_eleve(&m, bah, "Reste à payer : {solde}")
            )
            .await
        ),
        "CHAMP_NON_REMPLI"
    );

    // Cibles et publics.
    let mut vide = message(&m, PublicMessage::Classe, "Bonjour");
    vide.classe = Some(m.cm2b);
    assert_eq!(
        code(ecrire_message(&pool, &m.ctx, &vide).await),
        "AUCUN_DESTINATAIRE"
    );
    vide.classe = None;
    assert_eq!(
        code(ecrire_message(&pool, &m.ctx, &vide).await),
        "CIBLE_REQUISE"
    );
    vide.classe = Some(m.cm2a);
    vide.inscription = Some(bah);
    assert_eq!(
        code(ecrire_message(&pool, &m.ctx, &vide).await),
        "CIBLE_INCOHERENTE"
    );
    let ecole = ecrire_message(
        &pool,
        &m.ctx,
        &message(&m, PublicMessage::Ecole, "Rentrée le {date}."),
    )
    .await
    .expect("école");
    assert_eq!(ecole.destinataires, 3);

    // Personnel : le directeur, l'enseignant qui a un compte, la fiche de Touré.
    let personnel = ecrire_message(
        &pool,
        &m.ctx,
        &message(&m, PublicMessage::Personnel, "Réunion à 15 h."),
    )
    .await
    .expect("personnel");
    assert_eq!((personnel.destinataires, personnel.sans_compte), (3, 1));
    let ens = apercu_message(
        &pool,
        &m.ctx,
        &message(&m, PublicMessage::Enseignants, "Conseil"),
    )
    .await
    .expect("enseignants");
    assert_eq!(ens.destinataires, 2);
    let mut dehors = message(&m, PublicMessage::Personnel, "Réunion");
    dehors.canaux_externes = vec![CanalExterne::Sms];
    assert_eq!(
        code(ecrire_message(&pool, &m.ctx, &dehors).await),
        "CANAL_INUTILE"
    );

    // L'enseignant écrit aux familles de ses classes, et à elles seules.
    let mien = ecrire_message(
        &pool,
        &m.prof,
        &message(&m, PublicMessage::Classe, "Contrôle lundi."),
    )
    .await
    .expect("sa classe");
    ecrire_message(
        &pool,
        &m.prof,
        &a_l_eleve(&m, bah, "Bon travail de {prenom_eleve}."),
    )
    .await
    .expect("un élève de sa classe");
    let mut ailleurs = message(&m, PublicMessage::Classe, "Contrôle lundi.");
    ailleurs.classe = Some(m.cm2b);
    assert_eq!(
        code(ecrire_message(&pool, &m.prof, &ailleurs).await),
        "PAS_SA_CLASSE"
    );
    assert_eq!(
        code(
            ecrire_message(
                &pool,
                &m.prof,
                &message(&m, PublicMessage::Ecole, "Bonjour")
            )
            .await
        ),
        "PUBLIC_NON_PERMIS"
    );
    let du_directeur = ecole.id.expect("id");
    assert_eq!(
        code(annuler_message(&pool, &m.prof, du_directeur, 1).await),
        "PAS_SON_MESSAGE"
    );
    annuler_message(&pool, &m.prof, mien.id.expect("id"), 1)
        .await
        .expect("il annule le sien");
    let siens = messages_ecrits(&pool, &m.prof, m.annee)
        .await
        .expect("les siens");
    assert_eq!(siens.len(), 2);
    assert_eq!(siens[1].statut, StatutMessage::Annule);
    assert_eq!(
        messages_ecrits(&pool, &m.ctx, m.annee)
            .await
            .expect("tous")
            .len(),
        6
    );

    // La base garde le message et ses destinataires figés.
    for (sql, attendu) in [
        (
            "UPDATE message SET contenu = 'autre' WHERE public = 'ecole'",
            "MESSAGE_FIGE",
        ),
        (
            "UPDATE message SET statut = 'en_file', annule_le = NULL WHERE statut = 'annule'",
            "MESSAGE_ANNULE",
        ),
        (
            "UPDATE destinataire_message SET adresse = '+224622000999' WHERE adresse IS NOT NULL",
            "DESTINATAIRE_FIGE",
        ),
    ] {
        assert_eq!(refus(&pool, sql).await.code(), attendu, "{sql}");
    }
    let e = refus(
        &pool,
        "UPDATE destinataire_message SET lu_le = now() WHERE tuteur_id IS NOT NULL",
    )
    .await;
    assert!(
        matches!(&e, Erreur::Integrite { contrainte, .. } if contrainte == "destinataire_message_lecture_personnel"),
        "{e:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn la_boite_du_personnel_et_l_annulation(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let ecrit = ecrire_message(
        &pool,
        &m.ctx,
        &message(&m, PublicMessage::Personnel, "Réunion à 15 h."),
    )
    .await
    .expect("personnel");
    let id: MessageId = ecrit.id.expect("id");
    let boite = boite_personnel(&pool, &m.prof).await.expect("boîte");
    assert_eq!((boite.non_lus, boite.messages.len()), (1, 1));
    let recu = boite.messages[0].id;
    assert_eq!(boite.messages[0].contenu, "Réunion à 15 h.");
    assert_eq!(
        code(lire_message_personnel(&pool, &m.ctx, recu).await),
        "INTROUVABLE",
        "le message d'un autre"
    );
    lire_message_personnel(&pool, &m.prof, recu)
        .await
        .expect("lu");
    lire_message_personnel(&pool, &m.prof, recu)
        .await
        .expect("deux fois : rien ne change");
    assert_eq!(
        boite_personnel(&pool, &m.prof)
            .await
            .expect("boîte")
            .non_lus,
        0
    );
    assert_eq!(
        messages_ecrits(&pool, &m.ctx, m.annee)
            .await
            .expect("suivi")[0]
            .lus,
        2,
        "lui et l'auteur (D-103)"
    );
    assert_eq!(
        code(lire_message_personnel(&pool, &m.prof, DestinataireMessageId(Uuid::now_v7())).await),
        "INTROUVABLE"
    );

    // Annulé, il quitte les boîtes, même lu.
    assert_eq!(
        code(annuler_message(&pool, &m.ctx, id, 9).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        annuler_message(&pool, &m.ctx, id, 1)
            .await
            .expect("annuler"),
        2
    );
    assert_eq!(
        code(annuler_message(&pool, &m.ctx, id, 2).await),
        "MESSAGE_DEJA_ANNULE"
    );
    assert!(
        boite_personnel(&pool, &m.prof)
            .await
            .expect("boîte")
            .messages
            .is_empty()
    );
    assert_eq!(
        code(lire_message_personnel(&pool, &m.prof, recu).await),
        "INTROUVABLE"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM message WHERE annule_par IS NOT NULL"
        )
        .await,
        1
    );
}

/// Deux annulations en même temps : une seule passe. Deux réglages du même canal en même
/// temps : une seule ligne.
#[sqlx::test(migrations = false)]
async fn deux_annulations_et_deux_reglages_en_meme_temps(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    for tour in 0..5 {
        let e = ecrire_message(
            &pool,
            &m.ctx,
            &message(&m, PublicMessage::Personnel, "Réunion"),
        )
        .await
        .expect("écrire");
        let id = e.id.expect("id");
        let (a, b) = tokio::join!(
            annuler_message(&pool, &m.ctx, id, 1),
            annuler_message(&pool, &m.ctx, id, 1)
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|x| **x).count(),
            1,
            "tour {tour} : {a:?} {b:?}"
        );
        let r = ReglageCanal {
            canal: CanalExterne::Email,
            mode: ModeCanal::Plateforme,
            nom_expediteur: Some(format!("École {tour}")),
            actif: true,
        };
        let (a, b) = tokio::join!(
            regler_canal(&pool, &m.ctx, &r),
            regler_canal(&pool, &m.ctx, &r)
        );
        assert_eq!(a.expect("a"), b.expect("b"));
    }
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM configuration_canal").await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM message WHERE statut = 'annule'"
        )
        .await,
        5
    );
}
