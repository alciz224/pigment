//! Phase 10, B41 (D-100) : l'écran « Messages automatiques » — allumer et éteindre en un geste, les
//! textes et leurs canaux, l'aperçu, les SMS, les heures calmes, les textes prêts, deux postes, une
//! année close, la rentrée.

mod commun;

use coeur::annee::{DemandeAnnee, annuler_ouverture, ouvrir_annee};
use coeur::messages::regles::{FicheAnnonce, regles};
use coeur::vues::messages_automatiques::*;
use commun::notes::{Monde, code, preparer};
use commun::{cloturer_d_office, compter, executer};
use domaine::enums::{Canal, CanalExterne, DestinatairesRegle, Evenement};
use domaine::id::AnneeScolaireId;
use sqlx::PgPool;
use time::macros::date;

async fn lire(pool: &PgPool, m: &Monde, onglet: Onglet) -> EcranMessages {
    lire_annee(pool, m, m.annee, onglet).await
}

async fn lire_annee(
    pool: &PgPool,
    m: &Monde,
    annee: AnneeScolaireId,
    onglet: Onglet,
) -> EcranMessages {
    let vue = VueMessages {
        annee: Some(annee),
        onglet: Some(onglet),
    };
    ecran_messages(pool, &m.ctx, &vue).await.expect("écran")
}

fn annonce(e: &EcranMessages, evenement: Evenement) -> AnnonceVue {
    e.groupes
        .iter()
        .flat_map(|g| &g.annonces)
        .find(|a| a.evenement == evenement)
        .expect("annonce")
        .clone()
}

fn allumees(e: &EcranMessages) -> Vec<&'static str> {
    e.groupes
        .iter()
        .flat_map(|g| &g.annonces)
        .filter(|a| a.actif)
        .map(|a| a.libelle)
        .collect()
}

/// Ce que l'écran renverrait sans rien toucher.
fn saisie(a: &AnnonceVue) -> SaisieAnnonce {
    SaisieAnnonce {
        destinataires: a.destinataires,
        resume_a: a.resume_a.clone(),
        canaux: a.canaux.clone(),
        objet: a.objet.clone(),
        texte: a.texte.clone(),
        texte_sms: a.texte_sms.clone(),
    }
}

async fn ouvrir_sms(pool: &PgPool, m: &Monde) -> EcranMessages {
    regler_canal(
        pool,
        &m.ctx,
        Some(m.annee),
        CanalExterne::Sms,
        None,
        Some("GS KALOUM"),
        true,
    )
    .await
    .expect("sms")
}

// --- Quand prévenir ---------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn tout_est_eteint_puis_l_essentiel_en_un_geste(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = lire(&pool, &m, Onglet::Annonces).await;
    assert_eq!(e.resume, "2026-2027 · rien ne part tout seul");
    assert!(allumees(&e).is_empty());
    assert_eq!(
        e.groupes.iter().map(|g| g.annonces.len()).sum::<usize>(),
        Evenement::TOUTES.len(),
        "chaque événement a sa ligne"
    );
    assert!(e.hors_ligne.is_some(), "l'école n'est pas reliée au cloud");
    assert!(e.proposes.is_some());

    let e = commencer(&pool, &m.ctx, m.annee).await.expect("commencer");
    assert_eq!(
        allumees(&e),
        [
            "Une absence",
            "Un paiement reçu",
            "Un bulletin disponible",
            "La réponse à une demande"
        ]
    );
    assert!(e.proposes.is_none());
    let a = annonce(&e, Evenement::Absence);
    assert_eq!(
        a.detail.as_deref(),
        Some("Au contact principal · tout de suite · boîte de réception"),
        "rien à payer sans l'avoir choisi"
    );
    assert_eq!(a.propose, None, "le texte proposé est en place");
    // Deux fois : rien de plus.
    let e = commencer(&pool, &m.ctx, m.annee).await.expect("encore");
    assert_eq!(
        e.fait.as_deref(),
        Some("Ces messages étaient déjà allumés : rien n'a changé.")
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM regle_notification").await,
        4
    );

    // Éteindre garde le texte ; rallumer le reprend.
    let mut s = saisie(&a);
    s.texte = "Absence de {prenom_eleve}.".into();
    let e = regler(&pool, &m.ctx, m.annee, Evenement::Absence, a.version, &s)
        .await
        .expect("texte");
    let a = annonce(&e, Evenement::Absence);
    assert!(a.propose.is_some(), "on peut revenir au texte proposé");
    let e = activer(&pool, &m.ctx, m.annee, Evenement::Absence, a.version, false)
        .await
        .expect("éteindre");
    let a = annonce(&e, Evenement::Absence);
    assert!(!a.actif && a.detail.is_none());
    let e = activer(&pool, &m.ctx, m.annee, Evenement::Absence, a.version, true)
        .await
        .expect("rallumer");
    assert_eq!(
        annonce(&e, Evenement::Absence).texte,
        "Absence de {prenom_eleve}."
    );

    // Trop d'absences : sans seuil, rien ne partirait, et l'écran le dit.
    let e = activer(&pool, &m.ctx, m.annee, Evenement::SeuilAbsences, None, true)
        .await
        .expect("seuil");
    assert!(annonce(&e, Evenement::SeuilAbsences).manque.is_some());
    executer(&pool, "UPDATE annee_scolaire SET seuil_alerte_absences = 6").await;
    let e = lire(&pool, &m, Onglet::Annonces).await;
    assert!(annonce(&e, Evenement::SeuilAbsences).manque.is_none());
}

#[sqlx::test(migrations = false)]
async fn le_texte_ses_canaux_et_l_apercu(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = ouvrir_sms(&pool, &m).await;
    assert_eq!(e.canaux_offerts.len(), 1);
    let a = annonce(&e, Evenement::RecuPaiement);
    let mut s = saisie(&a);
    let voir = |s: SaisieAnnonce| {
        let (pool, ctx) = (pool.clone(), m.ctx);
        async move {
            apercu(
                &pool,
                &ctx,
                Evenement::RecuPaiement,
                &s,
                date!(2027 - 01 - 12),
            )
            .await
        }
    };
    let v = voir(s.clone()).await.expect("aperçu");
    assert_eq!(
        v.contenu,
        "Paiement reçu pour Aïssatou : 150 000 GNF, reçu n° 2026-00042 du 12/01/2027. Reste à payer : 300 000 GNF."
    );
    assert_eq!((v.sms, v.cout), (None, None), "sans SMS, rien à payer");
    s.canaux = vec![CanalExterne::Sms];
    let v = voir(s.clone()).await.expect("aperçu");
    assert!(v.sms.expect("sms").contains("Aissatou"));
    assert_eq!(v.cout.as_deref(), Some("Coût : 1 SMS par personne."));
    // Chaque texte proposé tient dans un seul SMS : la famille lit le texte, pas l'avis.
    for a in e.groupes.iter().flat_map(|g| &g.annonces) {
        let mut s = saisie(a);
        s.canaux = vec![CanalExterne::Sms];
        let v = apercu(&pool, &m.ctx, a.evenement, &s, date!(2027 - 01 - 12))
            .await
            .expect("aperçu");
        assert_eq!(
            v.cout.as_deref(),
            Some("Coût : 1 SMS par personne."),
            "{}",
            a.libelle
        );
        assert!(!v.contenu.contains(['{', '}']), "{}", v.contenu);
        assert!(v.sms.expect("sms").contains("ssatou"), "{}", a.libelle);
    }
    // Un texte trop long : l'avis part à sa place, et l'écran le dit.
    s.texte = format!("{{prenom_eleve}} {}", "a".repeat(200));
    let v = voir(s.clone()).await.expect("aperçu");
    assert_eq!(v.sms.as_deref(), Some(domaine::messages::AVIS_PAR_DEFAUT));
    assert!(v.cout.expect("coût").starts_with("Le texte ferait 2 SMS"));
    s.texte_sms = Some("Reçu {numero_recu}.".into());
    let v = voir(s.clone()).await.expect("aperçu");
    assert_eq!(v.sms.as_deref(), Some("Reçu 2026-00042."));
    let mut faux = s.clone();
    faux.objet = "Moyenne {moyenne}".into();
    assert_eq!(code(voir(faux.clone()).await), "CHAMP_NON_REMPLI");
    assert_eq!(
        code(regler(&pool, &m.ctx, m.annee, Evenement::RecuPaiement, None, &faux).await),
        "CHAMP_NON_REMPLI"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM modele_message").await,
        0,
        "refusé : rien d'écrit"
    );

    s.destinataires = DestinatairesRegle::TuteursAvecAccesPortail;
    s.resume_a = Some("16:30".into());
    let e = regler(&pool, &m.ctx, m.annee, Evenement::RecuPaiement, None, &s)
        .await
        .expect("régler");
    let a = annonce(&e, Evenement::RecuPaiement);
    assert_eq!(
        a.detail.as_deref(),
        Some(
            "Aux tuteurs qui ont le portail · un résumé par jour, à 16 h 30 · boîte de réception et SMS"
        )
    );
    assert_eq!(a.resume_a.as_deref(), Some("16:30"));
    assert_eq!(a.texte_sms.as_deref(), Some("Reçu {numero_recu}."));
    let r = regles(&pool, &m.ctx, m.annee).await.expect("règles");
    assert_eq!(r[0].canaux_des_modeles, [Canal::Portail, Canal::Sms]);

    // Éteindre les SMS : dit ce que cela change ; régler le texte ensuite ne les oublie pas.
    let e = lire(&pool, &m, Onglet::Dehors).await;
    let sms = e.canaux[0].clone();
    assert_eq!(
        sms.eteindre.as_deref(),
        Some("1 message s'en sert : il n'ira plus que par la boîte de réception.")
    );
    let e = regler_canal(
        &pool,
        &m.ctx,
        Some(m.annee),
        CanalExterne::Sms,
        sms.version,
        None,
        false,
    )
    .await
    .expect("éteindre");
    let a = annonce(&e, Evenement::RecuPaiement);
    assert!(a.canaux.is_empty(), "un canal éteint ne se propose pas");
    let mut s = saisie(&a);
    s.texte = "Paiement reçu : {montant}.".into();
    regler(
        &pool,
        &m.ctx,
        m.annee,
        Evenement::RecuPaiement,
        a.version,
        &s,
    )
    .await
    .expect("texte");
    let sms = e.canaux[0].clone();
    assert_eq!(sms.nom, "GS KALOUM", "le nom revient quand on rallume");
    let e = regler_canal(
        &pool,
        &m.ctx,
        Some(m.annee),
        CanalExterne::Sms,
        sms.version,
        None,
        true,
    )
    .await
    .expect("rallumer");
    let a = annonce(&e, Evenement::RecuPaiement);
    assert_eq!(a.canaux, [CanalExterne::Sms]);
    assert_eq!(a.texte_sms.as_deref(), Some("Reçu {numero_recu}."));
}

// --- Deux postes, droits, année close ---------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_postes_ne_s_ecrasent_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    // Jamais réglé : le second ne remplace pas le premier.
    let s = saisie(&annonce(
        &lire(&pool, &m, Onglet::Annonces).await,
        Evenement::Absence,
    ));
    let (a, b) = tokio::join!(
        regler(&pool, &m.ctx, m.annee, Evenement::Absence, None, &s),
        regler(&pool, &m.ctx, m.annee, Evenement::Absence, None, &s)
    );
    let (bon, refus) = if a.is_ok() { (a, b) } else { (b, a) };
    assert!(bon.is_ok());
    assert_eq!(code(refus), "MODIFIEE_ENTRE_TEMPS");
    assert_eq!(
        code(activer(&pool, &m.ctx, m.annee, Evenement::Absence, Some(99), false).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let sms = |version, nom: &'static str| {
        let (pool, ctx) = (pool.clone(), m.ctx);
        async move {
            regler_canal(
                &pool,
                &ctx,
                None,
                CanalExterne::Sms,
                version,
                Some(nom),
                true,
            )
            .await
        }
    };
    assert_eq!(
        code(sms(None, "GS Kaloum Élite").await),
        "EXPEDITEUR_SMS_INVALIDE"
    );
    sms(None, "KALOUM").await.expect("sms");
    assert_eq!(code(sms(None, "AUTRE").await), "MODIFIEE_ENTRE_TEMPS");
    let heures = |version, debut: &'static str, fin: &'static str| {
        let (pool, ctx) = (pool.clone(), m.ctx);
        async move { regler_heures(&pool, &ctx, None, version, debut, fin).await }
    };
    let e = heures(None, "21:30", "06:00").await.expect("heures");
    assert_eq!(e.fait.as_deref(), Some("Rien ne sonne de 21 h 30 à 6 h."));
    assert_eq!(
        code(heures(None, "20:00", "07:00").await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let v = e.heures.expect("heures").version;
    assert_eq!(code(heures(v, "20:00", "20:00").await), "SILENCE_INVALIDE");
    assert_eq!(code(heures(v, "", "20:00").await), "HEURE_INVALIDE");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM configuration_canal WHERE nom_expediteur = 'KALOUM'"
        )
        .await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn les_droits_et_l_annee_close(pool: PgPool) {
    let m = preparer(&pool).await;
    let vue = VueMessages::default();
    assert_eq!(code(ecran_messages(&pool, &m.prof, &vue).await), "INTERDIT");
    assert_eq!(code(commencer(&pool, &m.prof, m.annee).await), "INTERDIT");
    // Voir les envois n'ouvre pas les réglages.
    coeur::acces::ajuster_permission(&pool, &m.ctx, "enseignant", "communication.consulter", true)
        .await
        .expect("droit de consulter");
    assert!(
        coeur::messages::reglages::canaux(&pool, &m.prof)
            .await
            .is_ok()
    );
    assert_eq!(code(ecran_messages(&pool, &m.prof, &vue).await), "INTERDIT");
    let s = saisie(&annonce(
        &lire(&pool, &m, Onglet::Annonces).await,
        Evenement::Absence,
    ));
    assert_eq!(
        code(
            apercu(
                &pool,
                &m.prof,
                Evenement::Absence,
                &s,
                date!(2027 - 01 - 12)
            )
            .await
        ),
        "INTERDIT"
    );
    commencer(&pool, &m.ctx, m.annee).await.expect("commencer");
    cloturer_d_office(&pool, m.annee.0).await;
    let e = lire(&pool, &m, Onglet::Annonces).await;
    assert!(!e.peut_regler && e.ferme.is_some() && e.proposes.is_none());
    let a = annonce(&e, Evenement::Absence);
    assert_eq!(
        code(activer(&pool, &m.ctx, m.annee, Evenement::Absence, a.version, false).await),
        "ANNEE_CLOTUREE"
    );
    // Les canaux ne dépendent pas de l'année.
    ouvrir_sms(&pool, &m).await;
}

// --- La rentrée -------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn la_rentree_reprend_les_messages(pool: PgPool) {
    let m = preparer(&pool).await;
    commencer(&pool, &m.ctx, m.annee).await.expect("commencer");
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
    assert_eq!(suivante.messages_reconduits, 4);
    let e = lire_annee(&pool, &m, suivante.id, Onglet::Annonces).await;
    assert_eq!(allumees(&e).len(), 4);
    // Le texte de l'une ne change pas celui de l'autre.
    let a = annonce(&e, Evenement::Absence);
    let mut s = saisie(&a);
    s.texte = "Nouveau texte.".into();
    regler(
        &pool,
        &m.ctx,
        suivante.id,
        Evenement::Absence,
        a.version,
        &s,
    )
    .await
    .expect("texte");
    let e = lire(&pool, &m, Onglet::Annonces).await;
    assert_eq!(
        annonce(&e, Evenement::Absence).texte,
        FicheAnnonce::proposee(Evenement::Absence).texte
    );
    // Une année préparée par erreur se supprime avec ses messages.
    let version: i64 = sqlx::query_scalar("SELECT version FROM annee_scolaire WHERE id = $1")
        .bind(suivante.id.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_ouverture(&pool, &m.ctx, suivante.id, version)
        .await
        .expect("supprimer");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM regle_notification_modele l
               JOIN regle_notification r ON r.id = l.regle_notification_id
              WHERE l.deleted_at IS NULL AND r.deleted_at IS NOT NULL"
        )
        .await,
        0
    );
}

// --- Textes prêts -----------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn les_textes_prets(pool: PgPool) {
    let m = preparer(&pool).await;
    commencer(&pool, &m.ctx, m.annee).await.expect("commencer");
    let s = |nom: &str, contenu: &str| SaisieTexte {
        nom: nom.into(),
        objet: "Réunion".into(),
        contenu: contenu.into(),
    };
    let poser = |existant, s: SaisieTexte| {
        let (pool, ctx) = (pool.clone(), m.ctx);
        async move { enregistrer_texte(&pool, &ctx, None, existant, &s).await }
    };
    let e = poser(None, s("Réunion des parents", "Réunion le {date}."))
        .await
        .expect("texte");
    assert_eq!(e.textes.len(), 1, "les textes automatiques n'y sont pas");
    assert_eq!(
        code(poser(None, s("reunion  des parents", "Autre.")).await),
        "NOM_DEJA_PRIS"
    );
    assert_eq!(code(poser(None, s("  ", "Autre.")).await), "NOM_REQUIS");
    assert_eq!(
        code(poser(None, s("Rappel", "Il reste {solde}.")).await),
        "CHAMP_NON_REMPLI",
        "un message écrit à la main ne saurait pas le remplir"
    );
    let t = e.textes[0].clone();
    let e = activer_texte(&pool, &m.ctx, None, t.texte, t.version, false)
        .await
        .expect("retirer");
    assert_eq!((e.textes.len(), e.textes_retires.len()), (0, 1));
    // Le même nom le fait revenir, avec le nouveau texte.
    let e = poser(None, s("Réunion des parents", "Samedi."))
        .await
        .expect("revient");
    assert_eq!(
        e.fait.as_deref(),
        Some("« Réunion des parents » avait été retiré : c'est remis.")
    );
    assert_eq!(e.textes[0].contenu, "Samedi.");
    assert_eq!(e.textes[0].texte, t.texte);

    // Le texte d'un message automatique ne passe pas par là, ni ne s'éteint dans son dos.
    let tous = coeur::messages::reglages::modeles(&pool, &m.ctx)
        .await
        .expect("modèles");
    let auto = tous
        .iter()
        .find(|t| t.fiche.evenement == Some(Evenement::Absence))
        .expect("absence");
    assert_eq!(
        code(activer_texte(&pool, &m.ctx, None, auto.id, auto.version, false).await),
        "INTROUVABLE"
    );
    let mut f = auto.fiche.clone();
    f.actif = false;
    assert_eq!(
        code(
            coeur::messages::reglages::modifier_modele(&pool, &m.ctx, auto.id, auto.version, &f)
                .await
        ),
        "MODELE_UTILISE"
    );
}
