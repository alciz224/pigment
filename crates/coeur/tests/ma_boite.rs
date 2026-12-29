//! Phase 10, B44 (D-103) : l'écran « Ma boîte » — chacun ne lit que le sien (D132), ouvrir
//! marque lu, un message retiré ou d'une année clôturée, une personne reçue deux fois.

mod commun;

use coeur::accueil::aujourdhui;
use coeur::contexte::Contexte;
use coeur::messages::boites::{boite_personnel, boite_portail};
use coeur::messages::ecriture::{NouveauMessage, annuler_message, ecrire_message};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::vues::ma_boite::{EcranBoite, GroupeBoite, LigneBoite, VueBoite, ecran_boite, ouvrir};
use commun::notes::{Monde, code, enseignant, preparer};
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::PublicMessage;
use domaine::id::{MessageId, TuteurId};
use sqlx::PgPool;
use time::macros::date;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

async fn ecrire(
    pool: &PgPool,
    m: &Monde,
    public: PublicMessage,
    objet: &str,
    contenu: &str,
) -> MessageId {
    ecrire_message(
        pool,
        &m.ctx,
        &NouveauMessage {
            annee: m.annee,
            public,
            inscription: None,
            classe: None,
            niveau: None,
            cycle: None,
            objet: Some(objet.into()),
            contenu: contenu.into(),
            canaux_externes: Vec::new(),
            forme_externe: None,
            contact_principal_seulement: false,
        },
    )
    .await
    .expect("message")
    .id
    .expect("id")
}

async fn voir(pool: &PgPool, ctx: &Contexte, vue: VueBoite) -> EcranBoite {
    ecran_boite(pool, ctx, &vue, OffsetDateTime::now_utc())
        .await
        .expect("boîte")
}

async fn lire(pool: &PgPool, ctx: &Contexte, vue: &VueBoite, message: MessageId) -> EcranBoite {
    ouvrir(pool, ctx, vue, message, OffsetDateTime::now_utc())
        .await
        .expect("ouvrir")
}

fn nombres(e: &EcranBoite) -> (&str, &str) {
    (&e.cartes[0].nombre, &e.cartes[1].nombre)
}

fn titres(e: &EcranBoite) -> Vec<&str> {
    e.lignes.iter().map(|l| l.titre.as_str()).collect()
}

/// Le nombre de la carte « Messages » d'« Aujourd'hui » ; absente : rien à lire.
async fn a_l_accueil(pool: &PgPool, ctx: &Contexte) -> i64 {
    aujourdhui(pool, ctx, date!(2026 - 11 - 02))
        .await
        .expect("accueil")
        .cartes
        .iter()
        .find(|c| c.code == "messages")
        .map_or(0, |c| c.nombre)
}

#[sqlx::test(migrations = false)]
async fn chacun_lit_le_sien(pool: PgPool) {
    let m = preparer(&pool).await;
    let secretaire = membre(&pool, &m.ctx, "622000701", "secretaire").await;
    let vide = voir(&pool, &m.prof, VueBoite::default()).await;
    assert_eq!(vide.resume, "Aucun message pour l'instant");
    assert!(vide.vide.expect("phrase").starts_with("Aucun message"));
    assert!(!vide.filtre);

    let reunion = ecrire(
        &pool,
        &m,
        PublicMessage::Personnel,
        "Réunion",
        "Lundi à 15 h,\nsalle des maîtres.",
    )
    .await;
    let notes = ecrire(
        &pool,
        &m,
        PublicMessage::Enseignants,
        "Notes",
        "À rendre vendredi.",
    )
    .await;

    // L'enseignant a les deux, le plus récent d'abord ; la secrétaire, le premier seulement.
    let e = voir(&pool, &m.prof, VueBoite::default()).await;
    assert_eq!(e.resume, "2 messages à lire");
    assert_eq!(nombres(&e), ("2", "2"));
    assert_eq!(titres(&e), ["Notes", "Réunion"]);
    let auteur = e.lignes[0]
        .de
        .strip_suffix(", aux enseignants")
        .expect("public")
        .to_owned();
    assert!(!auteur.is_empty() && auteur != "L'école" && auteur != "Vous");
    let LigneBoite {
        de,
        debut,
        contenu,
        quand,
        a_lire,
        annee,
        ..
    } = &e.lignes[1];
    assert_eq!(de, &format!("{auteur}, à tout le personnel"));
    assert_eq!(debut, "Lundi à 15 h, salle des maîtres.");
    assert_eq!(contenu, "Lundi à 15 h,\nsalle des maîtres.");
    assert!(quand.starts_with("Aujourd'hui à "), "{quand}");
    assert!(*a_lire && annee.is_none());
    let s = voir(&pool, &secretaire, VueBoite::default()).await;
    assert_eq!(titres(&s), ["Réunion"]);
    assert_eq!(a_l_accueil(&pool, &m.prof).await, 2);
    assert_eq!(a_l_accueil(&pool, &secretaire).await, 1);

    // Qui l'a écrit l'a déjà lu : rien ne l'attend.
    let d = voir(&pool, &m.ctx, VueBoite::default()).await;
    assert_eq!(d.resume, "Tout est lu");
    assert_eq!(d.lignes[0].de, "Vous, à tout le personnel");
    assert_eq!(a_l_accueil(&pool, &m.ctx).await, 0);

    // Ouvrir marque lu, une fois, pour soi seulement, et l'école le sait.
    let e = lire(&pool, &m.prof, &VueBoite::default(), reunion).await;
    assert_eq!(e.resume, "1 message à lire");
    assert!(!e.lignes[1].a_lire && e.lignes[0].a_lire);
    let lu = "SELECT count(*) FROM destinataire_message d JOIN message m ON m.id = d.message_id
               WHERE m.objet = 'Réunion' AND d.lu_le IS NOT NULL";
    assert_eq!(compter(&pool, lu).await, 2, "l'enseignant et l'auteur");
    executer(
        &pool,
        "UPDATE destinataire_message SET lu_le = '2026-11-02 08:00Z' WHERE lu_le IS NOT NULL",
    )
    .await;
    lire(&pool, &m.prof, &VueBoite::default(), reunion).await;
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM destinataire_message WHERE lu_le > '2026-11-02 08:00Z'"
        )
        .await,
        0,
        "la première lecture reste"
    );
    assert_eq!(a_l_accueil(&pool, &m.prof).await, 1);
    assert_eq!(a_l_accueil(&pool, &secretaire).await, 1);

    // Un message qu'elle n'a pas reçu n'existe pas pour elle.
    let maintenant = OffsetDateTime::now_utc();
    assert_eq!(
        code(ouvrir(&pool, &secretaire, &VueBoite::default(), notes, maintenant).await),
        "INTROUVABLE"
    );
    // Retiré par son auteur, il quitte la boîte ; qui l'avait sous les yeux l'apprend.
    annuler_message(&pool, &m.ctx, notes, 1)
        .await
        .expect("retirer");
    assert_eq!(
        code(ouvrir(&pool, &m.prof, &VueBoite::default(), notes, maintenant).await),
        "MESSAGE_RETIRE"
    );
    assert_eq!(
        code(ouvrir(&pool, &secretaire, &VueBoite::default(), notes, maintenant).await),
        "INTROUVABLE",
        "elle n'apprend pas qu'il a existé"
    );
    let e = voir(&pool, &m.prof, VueBoite::default()).await;
    assert_eq!(
        (titres(&e), e.resume.as_str()),
        (vec!["Réunion"], "Tout est lu")
    );
}

#[sqlx::test(migrations = false)]
async fn chercher_filtrer_et_tourner_les_pages(pool: PgPool) {
    let m = preparer(&pool).await;
    let modele = ecrire(&pool, &m, PublicMessage::Personnel, "Modèle", "Texte.").await;
    // La date d'écriture ne se change pas : on écrit à la main hier, puis à la rentrée.
    let copier = async |objet: &str, contenu: &str, quand: &str, combien: i32| {
        executer(
            &pool,
            &format!(
                "WITH n AS (INSERT INTO message (id, ecole_id, annee_scolaire_id, origine, auteur_id,
                                                 public, objet, contenu, created_at)
                            SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, origine, auteur_id,
                                   public, '{objet}', '{contenu}', {quand}
                              FROM message, generate_series(1, {combien}) WHERE objet = 'Modèle'
                            RETURNING id, ecole_id, annee_scolaire_id)
                 INSERT INTO destinataire_message (id, ecole_id, annee_scolaire_id, message_id,
                                                   utilisateur_id)
                 SELECT gen_random_uuid(), n.ecole_id, n.annee_scolaire_id, n.id, '{}' FROM n",
                m.prof.utilisateur_id.0
            ),
        )
        .await;
        let id: Uuid = sqlx::query_scalar("SELECT id FROM message WHERE objet = $1 LIMIT 1")
            .bind(objet)
            .fetch_one(&pool)
            .await
            .expect("copie");
        MessageId(id)
    };
    let fete = copier("Fête", "Répétition à midi.", "now() - interval '1 day'", 1).await;
    let cantine = copier("Cantine", "Fermée jeudi.", "'2026-10-01 08:05Z'", 1).await;
    copier("Note", "Texte.", "now() - interval '1 hour'", 26).await;
    let e = voir(&pool, &m.prof, VueBoite::default()).await;
    assert_eq!(
        (e.lignes.len(), e.page, e.pages, e.compte.as_str()),
        (25, 1, 2, "29 messages")
    );
    let loin = VueBoite {
        page: Some(9),
        ..VueBoite::default()
    };
    let e = voir(&pool, &m.prof, loin).await;
    assert_eq!(e.page, 2, "une page qui n'existe plus ramène à la dernière");
    assert_eq!(titres(&e), ["Note", "Note", "Fête", "Cantine"]);
    executer(
        &pool,
        "UPDATE message SET statut = 'annule', annule_le = now() WHERE objet = 'Note'",
    )
    .await;
    annuler_message(&pool, &m.ctx, modele, 1)
        .await
        .expect("retirer");
    let e = ecran_boite(
        &pool,
        &m.prof,
        &VueBoite::default(),
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("boîte");
    assert_eq!(titres(&e), ["Fête", "Cantine"]);
    assert!(
        e.lignes[0].quand.starts_with("Hier à "),
        "{}",
        e.lignes[0].quand
    );
    assert_eq!(e.lignes[1].quand, "Jeudi 01/10/2026 à 8 h 05");

    // Sans accents ni majuscules, dans l'objet, le texte ou le nom de l'auteur.
    let cherche = |t: &str| VueBoite {
        texte: Some(t.into()),
        ..VueBoite::default()
    };
    assert_eq!(
        titres(&voir(&pool, &m.prof, cherche("FETE")).await),
        ["Fête"]
    );
    assert_eq!(
        titres(&voir(&pool, &m.prof, cherche("fermee jeudi")).await),
        ["Cantine"]
    );
    let auteur = e.lignes[0].de.split(',').next().expect("nom").to_owned();
    assert_eq!(voir(&pool, &m.prof, cherche(&auteur)).await.lignes.len(), 2);
    let rien = voir(&pool, &m.prof, cherche("zzz")).await;
    assert_eq!(rien.vide, Some("Aucun message ne correspond."));
    assert_eq!(
        rien.resume, "2 messages à lire",
        "la recherche ne cache pas ce qui attend"
    );

    // « À lire » : ce qu'on vient d'ouvrir reste sous les yeux, puis s'en va.
    let mut vue = VueBoite {
        groupe: Some(GroupeBoite::ALire),
        ouverts: vec![fete],
        ..VueBoite::default()
    };
    let e = lire(&pool, &m.prof, &vue, fete).await;
    assert_eq!(titres(&e), ["Fête", "Cantine"]);
    assert_eq!(nombres(&e), ("2", "1"));
    assert_eq!(e.cartes[1].detail, "pas encore ouvert");
    vue.ouverts.clear();
    assert_eq!(
        titres(&voir(&pool, &m.prof, vue.clone()).await),
        ["Cantine"]
    );
    let e = lire(&pool, &m.prof, &vue, cantine).await;
    assert_eq!((e.vide, e.filtre), (Some("Tout est lu."), true));
}

/// Une année clôturée ne s'écrit plus : un message resté fermé ne doit pas attendre pour
/// toujours, ni ici, ni sur « Aujourd'hui », ni au portail d'un parent.
#[sqlx::test(migrations = false)]
async fn une_annee_cloturee_n_attend_plus(pool: PgPool) {
    let m = preparer(&pool).await;
    let tuteur: Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(m.eleves[0].0)
            .fetch_one(&pool)
            .await
            .expect("tutelle");
    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(TuteurId(tuteur)),
        "Bah",
        "Mariama",
        "622000702",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let ancien = ecrire(&pool, &m, PublicMessage::Personnel, "Bilan", "Bon repos.").await;
    ecrire(&pool, &m, PublicMessage::Ecole, "Vacances", "Bon repos.").await;
    let portail = boite_portail(&pool, mere).await.expect("portail");
    assert_eq!((portail.non_lus, portail.messages.len()), (1, 1));
    assert_eq!(a_l_accueil(&pool, &m.prof).await, 1);

    cloturer_d_office(&pool, m.annee.0).await;
    let e = voir(&pool, &m.prof, VueBoite::default()).await;
    assert_eq!(
        (e.resume.as_str(), nombres(&e)),
        ("Tout est lu", ("1", "0"))
    );
    assert_eq!(
        e.lignes[0].annee.as_deref(),
        Some("Année 2026-2027, clôturée")
    );
    assert_eq!(a_l_accueil(&pool, &m.prof).await, 0);
    let e = lire(&pool, &m.prof, &VueBoite::default(), ancien).await;
    assert_eq!(e.lignes[0].contenu, "Bon repos.", "il se lit encore");
    let boite = boite_personnel(&pool, &m.prof).await.expect("boîte");
    assert_eq!((boite.non_lus, boite.messages.len()), (0, 1));
    let portail = boite_portail(&pool, mere).await.expect("portail");
    assert_eq!((portail.non_lus, portail.messages.len()), (0, 1));
}

/// Une fiche d'enseignant sans compte, et le compte de la même personne : écrit aux deux, le
/// message n'arrive qu'une fois quand la fiche est reliée (D132), et s'ouvre en une fois.
#[sqlx::test(migrations = false)]
async fn une_fiche_reliee_apres_coup(pool: PgPool) {
    let m = preparer(&pool).await;
    let conde = membre(&pool, &m.ctx, "622000703", "enseignant").await;
    let fiche = enseignant(&pool, &m.ctx, "Condé", None).await;
    let tous = ecrire(&pool, &m, PublicMessage::Personnel, "À tous", "Bonjour.").await;
    ecrire(
        &pool,
        &m,
        PublicMessage::Enseignants,
        "Aux maîtres",
        "Bonjour.",
    )
    .await;
    let avant = voir(&pool, &conde, VueBoite::default()).await;
    assert_eq!(
        titres(&avant),
        ["À tous"],
        "la fiche n'est pas encore la sienne"
    );
    executer(
        &pool,
        &format!(
            "UPDATE enseignant SET utilisateur_id = '{}' WHERE id = '{}'",
            conde.utilisateur_id.0, fiche.0
        ),
    )
    .await;
    let e = voir(&pool, &conde, VueBoite::default()).await;
    assert_eq!(titres(&e), ["Aux maîtres", "À tous"]);
    assert_eq!(a_l_accueil(&pool, &conde).await, 2);
    let e = lire(&pool, &conde, &VueBoite::default(), tous).await;
    assert_eq!(e.resume, "1 message à lire");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM destinataire_message d JOIN message m ON m.id = d.message_id
              WHERE m.objet = 'À tous' AND d.lu_le IS NOT NULL"
        )
        .await,
        3,
        "l'auteur, son compte et sa fiche"
    );
    // Une réponse qui tarde n'y change rien : la boîte reste celle de la personne.
    assert_eq!(
        ecran_boite(
            &pool,
            &m.prof,
            &VueBoite::default(),
            OffsetDateTime::now_utc() + Duration::days(1)
        )
        .await
        .expect("boîte")
        .lignes
        .len(),
        2
    );
}

/// Deux postes ouvrent le même message en même temps : une seule lecture est écrite.
#[sqlx::test(migrations = false)]
async fn ouvert_deux_fois_au_meme_instant(pool: PgPool) {
    let m = preparer(&pool).await;
    let vue = VueBoite::default();
    let maintenant = OffsetDateTime::now_utc();
    for tour in 0..8 {
        let objet = format!("Tour {tour}");
        let id = ecrire(&pool, &m, PublicMessage::Enseignants, &objet, "Texte.").await;
        let (a, b) = tokio::join!(
            ouvrir(&pool, &m.prof, &vue, id, maintenant),
            ouvrir(&pool, &m.prof, &vue, id, maintenant)
        );
        assert_eq!(a.expect("premier").resume, "Tout est lu");
        assert_eq!(b.expect("second").resume, "Tout est lu");
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM destinataire_message WHERE lu_le IS NOT NULL AND version > 2"
        )
        .await,
        0
    );
}
