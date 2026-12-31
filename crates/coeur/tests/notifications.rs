//! Les messages automatiques (T6 P4b, D-039) : règles de notification, passe des messages,
//! un fait dit une fois, retrait, résumé du jour, échéances, demandes, bulletins.

mod commun;

use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::finances::caisse::{DemandePaiement, annuler_paiement, encaisser};
use coeur::finances::compte::compte;
use coeur::finances::eleves::rattraper_frais;
use coeur::finances::impayes::{DemandePolitique, poser_politique};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_echeancier,
    poser_tarif,
};
use coeur::messages::automatiques::{RapportPasse, passe_des_messages};
use coeur::messages::reglages::{FicheModele, ReglageCanal, creer_modele, regler_canal};
use coeur::messages::regles::{
    ReglageNotification, propositions, reconduire_regles, regler_notification, regles,
};
use coeur::portail::demandes::{
    Decision, NouvelleDemande, Objet, envoyer_demande, prendre_en_charge, traiter_demande,
};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use commun::notes::{Monde, code, evaluation, notee, noter, preparer};
use commun::{compter, executer};
use domaine::enums::{
    Canal, CanalExterne, CategorieFrais, Consequence, DemiJournee, DestinatairesRegle, Evenement,
    ModeCanal, Regroupement, TypeAbsence,
};
use domaine::finances::{Echeance, Ligne};
use domaine::id::{InscriptionId, ModeleMessageId, TuteurId};
use sqlx::PgPool;
use time::macros::{date, datetime, time};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

async fn modele(pool: &PgPool, m: &Monde, e: Evenement, canal: Canal) -> ModeleMessageId {
    let (objet, texte) = e.texte_propose();
    creer_modele(
        pool,
        &m.ctx,
        &FicheModele {
            nom: format!("{} {}", e.as_str(), canal.as_str()),
            evenement: Some(e),
            canal,
            objet: canal.exige_un_objet().then(|| objet.to_owned()),
            contenu: texte.into(),
            actif: true,
        },
    )
    .await
    .expect("modèle")
}

fn reglage(m: &Monde, e: Evenement, modeles: Vec<ModeleMessageId>) -> ReglageNotification {
    ReglageNotification {
        annee: m.annee,
        evenement: e,
        destinataires: DestinatairesRegle::ContactPrincipal,
        canaux_externes: Vec::new(),
        forme_externe: None,
        regroupement: Regroupement::Immediat,
        heure_envoi: None,
        validite_heures: None,
        actif: true,
        modeles,
    }
}

/// Active l'événement, avec son modèle de boîte de réception.
async fn activer(pool: &PgPool, m: &Monde, e: Evenement) {
    let p = modele(pool, m, e, Canal::Portail).await;
    regler_notification(pool, &m.ctx, &reglage(m, e, vec![p]))
        .await
        .expect("règle");
}

async fn passe(pool: &PgPool, le: OffsetDateTime) -> RapportPasse {
    passe_des_messages(pool, le).await.expect("passe")
}

fn rapport(crees: usize, annules: u64) -> RapportPasse {
    RapportPasse { crees, annules }
}

async fn appel(pool: &PgPool, m: &Monde, manquants: &[(InscriptionId, TypeAbsence)]) {
    appel_de(pool, m, DemiJournee::Matin, manquants).await;
}

async fn appel_de(
    pool: &PgPool,
    m: &Monde,
    demi_journee: DemiJournee,
    manquants: &[(InscriptionId, TypeAbsence)],
) {
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: datetime!(2026-11-02 08:00 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee,
            attribution: None,
            moment: None,
            manquants: manquants
                .iter()
                .map(|(i, genre)| LigneAppel {
                    inscription: *i,
                    genre: *genre,
                    minutes_retard: (*genre == TypeAbsence::Retard).then_some(10),
                    heure_depart: None,
                    commentaire: None,
                })
                .collect(),
        },
    )
    .await
    .expect("appel");
}

/// Les messages automatiques encore valables : (inscription, contenu).
async fn valables(pool: &PgPool) -> Vec<(Uuid, String)> {
    sqlx::query_as(
        "SELECT inscription_id, contenu FROM message
          WHERE origine = 'automatique' AND statut <> 'annule' ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await
    .expect("messages")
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

const MIDI: OffsetDateTime = datetime!(2026-11-02 12:00 UTC);

// --- Règles -----------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn les_regles_et_leurs_refus(pool: PgPool) {
    let m = preparer(&pool).await;
    let portail = modele(&pool, &m, Evenement::Absence, Canal::Portail).await;
    let sms = modele(&pool, &m, Evenement::Absence, Canal::Sms).await;
    let recu = modele(&pool, &m, Evenement::RecuPaiement, Canal::Portail).await;

    // Un modèle d'absence ne demande pas le solde : l'absence ne sait pas le remplir.
    let mut f = FicheModele {
        nom: "Trou".into(),
        evenement: Some(Evenement::Absence),
        canal: Canal::Portail,
        objet: Some("Absence".into()),
        contenu: "Absence ; reste {solde}".into(),
        actif: true,
    };
    assert_eq!(
        code(creer_modele(&pool, &m.ctx, &f).await),
        "CHAMP_NON_REMPLI"
    );
    f.evenement = None;
    f.contenu = "Bonjour {prenom_eleve}".into();
    let libre = creer_modele(&pool, &m.ctx, &f).await.expect("modèle libre");

    let r = |modeles| reglage(&m, Evenement::Absence, modeles);
    assert_eq!(
        code(regler_notification(&pool, &m.ctx, &r(vec![])).await),
        "MODELE_MANQUANT"
    );
    assert_eq!(
        code(regler_notification(&pool, &m.ctx, &r(vec![recu])).await),
        "MODELE_INCOMPATIBLE"
    );
    assert_eq!(
        code(regler_notification(&pool, &m.ctx, &r(vec![libre])).await),
        "MODELE_INCOMPATIBLE"
    );
    let mut avec_sms = r(vec![portail]);
    avec_sms.canaux_externes = vec![CanalExterne::Sms];
    assert_eq!(
        code(regler_notification(&pool, &m.ctx, &avec_sms).await),
        "MODELE_MANQUANT"
    );
    avec_sms.modeles.push(sms);
    assert_eq!(
        code(regler_notification(&pool, &m.ctx, &avec_sms).await),
        "CANAL_ETEINT"
    );
    let mut resume = r(vec![portail]);
    resume.regroupement = Regroupement::ResumeQuotidien;
    assert_eq!(
        code(regler_notification(&pool, &m.ctx, &resume).await),
        "HEURE_REQUISE"
    );
    assert_eq!(
        code(regler_notification(&pool, &m.prof, &r(vec![portail])).await),
        "INTERDIT"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM regle_notification").await,
        0
    );

    // Éteinte, une règle se prépare sans modèle ; allumée, elle a sa date d'activation.
    let mut eteinte = r(vec![]);
    eteinte.actif = false;
    let id = regler_notification(&pool, &m.ctx, &eteinte)
        .await
        .expect("éteinte");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM regle_notification WHERE actif_depuis IS NULL"
        )
        .await,
        1
    );
    let allumee = regler_notification(&pool, &m.ctx, &r(vec![portail]))
        .await
        .expect("allumée");
    assert_eq!(id, allumee, "une règle par événement, réglée de nouveau");
    let depuis: OffsetDateTime = sqlx::query_scalar("SELECT actif_depuis FROM regle_notification")
        .fetch_one(&pool)
        .await
        .expect("depuis");
    regler_notification(&pool, &m.ctx, &r(vec![portail]))
        .await
        .expect("encore");
    let encore: OffsetDateTime = sqlx::query_scalar("SELECT actif_depuis FROM regle_notification")
        .fetch_one(&pool)
        .await
        .expect("depuis");
    assert_eq!(depuis, encore, "réglée de nouveau, elle garde sa date");

    // Le canal allumé, la règle part aussi par SMS.
    regler_canal(
        &pool,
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
    regler_notification(&pool, &m.ctx, &avec_sms)
        .await
        .expect("avec sms");
    let vues = regles(&pool, &m.ctx, m.annee).await.expect("règles");
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].reglage.canaux_externes, vec![CanalExterne::Sms]);
    assert_eq!(vues[0].canaux_des_modeles, vec![Canal::Portail, Canal::Sms]);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM regle_notification_modele WHERE deleted_at IS NULL"
        )
        .await,
        2
    );

    // La base aussi refuse un modèle d'un autre événement.
    assert_eq!(
        commun::refus(
            &pool,
            &format!(
                "UPDATE regle_notification_modele SET modele_message_id = '{}' WHERE canal = 'portail'",
                recu.0
            )
        )
        .await
        .code(),
        "MODELE_INCOMPATIBLE"
    );

    let p = propositions();
    assert_eq!(p.len(), Evenement::TOUTES.len());

    // Reconduite à l'ouverture de l'année suivante, avec ses modèles.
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
    .expect("année suivante");
    assert_eq!(suivante.messages_reconduits, 1);
    let suivante = suivante.id;
    assert_eq!(
        reconduire_regles(&pool, &m.ctx, m.annee, suivante)
            .await
            .expect("encore"),
        0,
        "déjà réglé : laissé tel quel"
    );
    let la = regles(&pool, &m.ctx, suivante).await.expect("règles");
    assert_eq!((la.len(), la[0].reglage.modeles.len()), (1, 2));
}

// --- Absences ---------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn une_absence_est_dite_une_fois_et_retiree(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    // Avant toute règle : rien n'est dit, même après activation (pas de rafale).
    appel(&pool, &m, &[(m.eleves[2], TypeAbsence::Absence)]).await;
    activer(&pool, &m, Evenement::Absence).await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));

    appel(
        &pool,
        &m,
        &[
            (m.eleves[2], TypeAbsence::Absence),
            (bah, TypeAbsence::Absence),
            (camara, TypeAbsence::Absence),
        ],
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(2, 0));
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0), "dit une fois");
    let v = valables(&pool).await;
    assert!(
        v[0].1
            .starts_with("Absence de Aïssatou le 02/11/2026, le matin."),
        "{}",
        v[0].1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM destinataire_message d JOIN message m ON m.id = d.message_id
              WHERE m.origine = 'automatique' AND d.tuteur_id IS NOT NULL"
        )
        .await,
        2,
        "le contact principal de chacun"
    );

    // Bah passe en retard, Camara n'est plus absent : les deux messages sont retirés.
    appel(
        &pool,
        &m,
        &[
            (m.eleves[2], TypeAbsence::Absence),
            (bah, TypeAbsence::Retard),
        ],
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 2));
    assert!(valables(&pool).await.is_empty());
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM message WHERE statut = 'annule' AND annule_par IS NULL"
        )
        .await,
        2,
        "retirés par la passe, sans auteur"
    );
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));

    // Le retard de Bah date d'avant l'activation des retards : il n'est pas annoncé.
    activer(&pool, &m, Evenement::Retard).await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
    // Bah de nouveau absent : l'absence (même ligne) est redite.
    appel(
        &pool,
        &m,
        &[
            (m.eleves[2], TypeAbsence::Absence),
            (bah, TypeAbsence::Absence),
        ],
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(1, 0));
}

#[sqlx::test(migrations = false)]
async fn le_resume_du_jour(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let p = modele(&pool, &m, Evenement::Absence, Canal::Portail).await;
    let mut r = reglage(&m, Evenement::Absence, vec![p]);
    r.regroupement = Regroupement::ResumeQuotidien;
    r.heure_envoi = Some(time!(18:00));
    regler_notification(&pool, &m.ctx, &r)
        .await
        .expect("résumé");
    appel(
        &pool,
        &m,
        &[
            (bah, TypeAbsence::Absence),
            (m.eleves[1], TypeAbsence::Absence),
        ],
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0), "pas avant l'heure");
    let soir = datetime!(2026-11-02 18:30 UTC);
    assert_eq!(passe(&pool, soir).await, rapport(2, 0));
    assert_eq!(passe(&pool, soir).await, rapport(0, 0));
    let sources: Vec<String> = sqlx::query_scalar(
        "SELECT unnest(sources) FROM message WHERE inscription_id = $1 ORDER BY 1",
    )
    .bind(bah.0)
    .fetch_all(&pool)
    .await
    .expect("sources");
    assert_eq!(sources.len(), 2);
    assert!(sources[1].starts_with("resume:absence:"), "{sources:?}");

    // Arrivé après le résumé du jour : attend celui du lendemain ; Diallo n'avait pas eu le
    // sien.
    appel_de(
        &pool,
        &m,
        DemiJournee::ApresMidi,
        &[
            (bah, TypeAbsence::Absence),
            (m.eleves[2], TypeAbsence::Absence),
        ],
    )
    .await;
    assert_eq!(
        passe(&pool, datetime!(2026-11-02 19:00 UTC)).await,
        rapport(1, 0)
    );
    assert_eq!(
        passe(&pool, datetime!(2026-11-03 18:30 UTC)).await,
        rapport(1, 0)
    );
    let dernier = valables(&pool).await.pop().expect("lendemain");
    assert_eq!(dernier.0, bah.0);
    assert!(dernier.1.contains("l'après-midi"), "{}", dernier.1);
}

// --- Finances ---------------------------------------------------------------------------------

/// Scolarité de 600 000 en trois fois (31 octobre, 31 janvier, 30 avril), espèces.
async fn ouvrir_caisse(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    declarer_type_frais(
        pool,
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
    let t = poser_tarif(
        pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 600_000,
        },
    )
    .await
    .expect("tarif");
    let e = |libelle: &str, date_limite: Date| Echeance {
        libelle: libelle.into(),
        date_limite,
        montant: 200_000,
    };
    poser_echeancier(
        pool,
        &m.ctx,
        t.id,
        t.version,
        &[
            e("Octobre", date!(2026 - 10 - 31)),
            e("Janvier", date!(2027 - 01 - 31)),
            e("Avril", date!(2027 - 04 - 30)),
        ],
    )
    .await
    .expect("échéancier");
    rattraper_frais(pool, &m.ctx, m.annee)
        .await
        .expect("rattrapage");
    accepter_modes(pool, &m.ctx, &["ESPECES".into()])
        .await
        .expect("modes");
    m
}

async fn payer(
    pool: &PgPool,
    m: &Monde,
    i: InscriptionId,
    montant: i64,
) -> domaine::id::PaiementId {
    let f = compte(pool, &m.ctx, i, date!(2026 - 12 - 01))
        .await
        .expect("compte")
        .frais[0]
        .id;
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(OffsetDateTime::now_utc().date()),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: vec![Ligne { frais: f, montant }],
        },
    )
    .await
    .expect("paiement")
    .id
}

#[sqlx::test(migrations = false)]
async fn le_recu_par_sms_et_son_retrait(pool: PgPool) {
    let m = ouvrir_caisse(&pool).await;
    let bah = m.eleves[0];
    regler_canal(
        &pool,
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
    let t = tuteur_de(&pool, bah).await;
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = '+224622000111' WHERE id = '{}'",
            t.0
        ),
    )
    .await;
    let p = modele(&pool, &m, Evenement::RecuPaiement, Canal::Portail).await;
    let s = modele(&pool, &m, Evenement::RecuPaiement, Canal::Sms).await;
    let mut r = reglage(&m, Evenement::RecuPaiement, vec![p, s]);
    r.canaux_externes = vec![CanalExterne::Sms];
    r.validite_heures = Some(48);
    regler_notification(&pool, &m.ctx, &r).await.expect("reçu");

    let paiement = payer(&pool, &m, bah, 150_000).await;
    // Saisi à 22 h : la boîte le reçoit tout de suite, le SMS attend 7 h (D131).
    let nuit = datetime!(2026-12-22 22:00 UTC);
    assert_eq!(passe(&pool, nuit).await, rapport(1, 0));
    let (contenu, externes, programme, perime, adresse): (
        String,
        serde_json::Value,
        Option<OffsetDateTime>,
        Option<OffsetDateTime>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT m.contenu, m.textes_externes, m.programme_pour, m.perime_le, d.adresse
           FROM message m JOIN destinataire_message d ON d.message_id = m.id",
    )
    .fetch_one(&pool)
    .await
    .expect("message");
    assert!(contenu.contains("150 000 GNF"), "{contenu}");
    assert!(
        contenu.contains("Reste à payer : 450 000 GNF."),
        "{contenu}"
    );
    assert!(
        externes["sms"]
            .as_str()
            .is_some_and(|t| t.contains("150 000 GNF"))
    );
    assert_eq!(programme, Some(datetime!(2026-12-23 07:00 UTC)));
    assert_eq!(perime, Some(datetime!(2026-12-24 22:00 UTC)));
    assert_eq!(adresse.as_deref(), Some("+224622000111"));

    let version: i64 = sqlx::query_scalar("SELECT version FROM paiement WHERE id = $1")
        .bind(paiement.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_paiement(&pool, &m.ctx, paiement, version, "Erreur de saisie")
        .await
        .expect("annulation");
    assert_eq!(passe(&pool, nuit).await, rapport(0, 1));
}

#[sqlx::test(migrations = false)]
async fn echeances_proches_et_retards(pool: PgPool) {
    let m = ouvrir_caisse(&pool).await;
    activer(&pool, &m, Evenement::EcheanceProche).await;
    activer(&pool, &m, Evenement::Impaye).await;
    payer(&pool, &m, m.eleves[0], 400_000).await;

    // Le 26 janvier : l'échéance du 31 approche pour Camara et Diallo (Bah a payé). Celle
    // d'octobre, en retard, est d'avant l'activation : pas de rappel.
    let le_26 = datetime!(2027-01-26 10:00 UTC);
    assert_eq!(passe(&pool, le_26).await, rapport(2, 0));
    assert_eq!(
        passe(&pool, le_26).await,
        rapport(0, 0),
        "relu une fois par jour"
    );
    let v = valables(&pool).await;
    assert!(
        v[0].1
            .contains("200 000 GNF sont à régler avant le 31/01/2027"),
        "{}",
        v[0].1
    );
    assert_eq!(
        passe(&pool, datetime!(2027-01-27 10:00 UTC)).await,
        rapport(0, 0),
        "le lendemain, déjà dit"
    );
    // Le 2 février : l'échéance de janvier est en retard.
    assert_eq!(
        passe(&pool, datetime!(2027-02-02 10:00 UTC)).await,
        rapport(2, 0)
    );
    let dernier = valables(&pool).await.pop().expect("retard").1;
    assert!(
        dernier.starts_with("Un paiement est en retard"),
        "{dernier}"
    );
}

// --- Demandes et bulletins --------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn la_reponse_va_a_qui_a_demande(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    activer(&pool, &m, Evenement::DemandeTraitee).await;
    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(tuteur_de(&pool, bah).await),
        "Bah",
        "Mariama",
        "622000501",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let envoyee = envoyer_demande(
        &pool,
        mere,
        &NouvelleDemande {
            inscription: bah,
            objet: Objet::Message,
            contenu: "Peut-on avoir un rendez-vous ?".into(),
            cle: None,
        },
    )
    .await
    .expect("demande");
    prendre_en_charge(&pool, &m.ctx, envoyee.id)
        .await
        .expect("prise en charge");
    assert_eq!(
        passe(&pool, MIDI).await,
        rapport(0, 0),
        "pas encore répondu"
    );
    traiter_demande(
        &pool,
        &m.ctx,
        envoyee.id,
        &Decision {
            accepter: true,
            reponse: Some("Jeudi à 10 h.".into()),
            appliquer: false,
            motif: None,
        },
    )
    .await
    .expect("réponse");
    assert_eq!(passe(&pool, MIDI).await, rapport(1, 0));
    let v = valables(&pool).await;
    assert!(
        v[0].1.ends_with(" Jeudi à 10 h.") && !v[0].1.contains("acceptée"),
        "{}",
        v[0].1
    );
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
}

/// D-102 : une réponse longue ne part pas en dix SMS : le SMS prévient, le texte est au portail.
#[sqlx::test(migrations = false)]
async fn une_longue_reponse_ne_coute_qu_un_sms(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    regler_canal(
        &pool,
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
    let p = modele(&pool, &m, Evenement::DemandeTraitee, Canal::Portail).await;
    let s = modele(&pool, &m, Evenement::DemandeTraitee, Canal::Sms).await;
    let mut r = reglage(&m, Evenement::DemandeTraitee, vec![p, s]);
    r.canaux_externes = vec![CanalExterne::Sms];
    regler_notification(&pool, &m.ctx, &r).await.expect("règle");
    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(tuteur_de(&pool, bah).await),
        "Bah",
        "Mariama",
        "622000501",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    for (reponse, dans_le_sms) in [
        (Some("Jeudi.".to_owned()), true),
        (Some("a b ".repeat(120)), false),
        (None, true),
    ] {
        let d = envoyer_demande(
            &pool,
            mere,
            &NouvelleDemande {
                inscription: bah,
                objet: Objet::Message,
                contenu: "Quand se voir ?".into(),
                cle: None,
            },
        )
        .await
        .expect("demande");
        traiter_demande(
            &pool,
            &m.ctx,
            d.id,
            &Decision {
                accepter: true,
                reponse: reponse.clone(),
                appliquer: false,
                motif: None,
            },
        )
        .await
        .expect("réponse");
        assert_eq!(passe(&pool, MIDI).await, rapport(1, 0));
        let (contenu, forme, externes): (String, String, Option<serde_json::Value>) =
            sqlx::query_as(
                "SELECT contenu, forme_externe, textes_externes FROM message
                  ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .fetch_one(&pool)
            .await
            .expect("message");
        // Classé sans un mot : la famille sait au moins qu'il a été lu.
        let attendu = reponse.as_deref().unwrap_or("Votre message a été lu.");
        assert!(contenu.contains(attendu.trim()), "{contenu}");
        assert_eq!(externes.is_some(), dans_le_sms, "{externes:?}");
        assert_eq!(forme == "copie", dans_le_sms, "{forme}");
    }
}

/// D68 : un bulletin bloqué par un impayé n'est annoncé qu'une fois le blocage tombé.
#[sqlx::test(migrations = false)]
async fn le_bulletin_disponible(pool: PgPool) {
    let m = ouvrir_caisse(&pool).await;
    poser_politique(
        &pool,
        &m.ctx,
        &DemandePolitique {
            annee: m.annee,
            consequence: Consequence::BloquerDelivranceBulletin,
            type_frais: None,
            jours_apres_echeance: 0,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    activer(&pool, &m, Evenement::BulletinDisponible).await;
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(
        &pool,
        &m.ctx,
        e,
        &[notee(m.eleves[0], "14"), notee(m.eleves[1], "9")],
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let n = compter(
        &pool,
        "SELECT count(*) FROM bulletin WHERE statut = 'valide'",
    )
    .await;
    assert_eq!(n, 3);
    // L'échéance d'octobre n'est payée par personne : tous bloqués.
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
    payer(&pool, &m, m.eleves[0], 200_000).await;
    assert_eq!(passe(&pool, MIDI).await, rapport(1, 0));
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
    let v = valables(&pool).await;
    assert_eq!(v[0].0, m.eleves[0].0);
    assert!(
        v[0].1.starts_with("Le bulletin de Aïssatou est disponible"),
        "{}",
        v[0].1
    );
}

// --- Concurrence ------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_passes_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    activer(&pool, &m, Evenement::Absence).await;
    // Six tours : chaque appel ajoute une absence ; deux passes se la disputent.
    let mut tour = 0;
    for dj in [DemiJournee::Matin, DemiJournee::ApresMidi] {
        for n in 0..3 {
            let manquants: Vec<_> = m.eleves[..=n]
                .iter()
                .map(|i| (*i, TypeAbsence::Absence))
                .collect();
            appel_de(&pool, &m, dj, &manquants).await;
            let (a, b) = tokio::join!(passe(&pool, MIDI), passe(&pool, MIDI));
            assert_eq!(a.crees + b.crees, 1, "tour {tour}");
            tour += 1;
        }
    }
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM message").await,
        6,
        "aucun fait dit deux fois"
    );
}

// --- Seuil d'absences, résumé des échéances (D-100) ---------------------------------------------

#[sqlx::test(migrations = false)]
async fn trop_d_absences_se_dit_une_fois_par_periode(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    executer(&pool, "UPDATE annee_scolaire SET seuil_alerte_absences = 2").await;
    // Diallo y est déjà avant l'activation : pas de rafale le premier jour.
    let absents = |v: &[InscriptionId]| -> Vec<(InscriptionId, TypeAbsence)> {
        v.iter().map(|i| (*i, TypeAbsence::Absence)).collect()
    };
    appel_de(&pool, &m, DemiJournee::Matin, &absents(&[diallo])).await;
    appel_de(&pool, &m, DemiJournee::ApresMidi, &absents(&[diallo])).await;
    activer(&pool, &m, Evenement::SeuilAbsences).await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));

    // Camara manque une demi-journée, Bah deux : seul Bah atteint le seuil.
    appel_de(
        &pool,
        &m,
        DemiJournee::Matin,
        &absents(&[diallo, bah, camara]),
    )
    .await;
    appel_de(&pool, &m, DemiJournee::ApresMidi, &absents(&[diallo, bah])).await;
    assert_eq!(passe(&pool, MIDI).await, rapport(1, 0));
    let v = valables(&pool).await;
    assert_eq!(v[0].0, bah.0);
    assert_eq!(
        v[0].1,
        "Absences de Aïssatou : 2 demi-journées sans justification. Merci de prendre contact avec l'école."
    );
    assert_eq!(
        passe(&pool, datetime!(2026-11-03 12:00 UTC)).await,
        rapport(0, 0),
        "une fois par période"
    );
    // Justifiées, elles ne comptent plus ; sans seuil, rien.
    executer(&pool, "UPDATE message SET deleted_at = now()").await;
    executer(
        &pool,
        "UPDATE annee_scolaire SET seuil_alerte_absences = NULL",
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
    executer(&pool, "UPDATE annee_scolaire SET seuil_alerte_absences = 2").await;
    executer(
        &pool,
        "UPDATE absence SET statut = 'justifiee', decidee_le = now(), decidee_par = modifie_par, justificatif = 'certificat_medical',
                motif_absence_id = (SELECT id FROM motif_absence LIMIT 1)
          WHERE demi_journee = 'matin'",
    )
    .await;
    assert_eq!(passe(&pool, MIDI).await, rapport(0, 0));
}

#[sqlx::test(migrations = false)]
async fn le_resume_des_echeances_attend_son_heure_sans_se_perdre(pool: PgPool) {
    let m = ouvrir_caisse(&pool).await;
    let p = modele(&pool, &m, Evenement::EcheanceProche, Canal::Portail).await;
    let mut r = reglage(&m, Evenement::EcheanceProche, vec![p]);
    r.regroupement = Regroupement::ResumeQuotidien;
    r.heure_envoi = Some(time!(16:00));
    regler_notification(&pool, &m.ctx, &r).await.expect("règle");
    assert_eq!(
        passe(&pool, datetime!(2027-01-26 08:00 UTC)).await,
        rapport(0, 0),
        "trop tôt"
    );
    assert_eq!(
        passe(&pool, datetime!(2027-01-26 16:05 UTC)).await,
        rapport(3, 0),
        "la synchronisation du matin n'a rien perdu"
    );
}
