//! Phase 10, B14 (D-072) : l'écran « Écrire aux parents » — publics (D128), aperçu (D-038,
//! point 5), envoi, annulation, droits d'un enseignant (D131).

mod commun;

use coeur::Famille;
use coeur::messages::reglages::{FicheModele, creer_modele};
use coeur::vues::ecrire_parents::{
    DemandeMessage, annuler, apercu, chercher, ecran_ecrire, envoyer,
};
use commun::notes::{code, preparer};
use domaine::enums::{Canal, PublicMessage};
use sqlx::PgPool;

fn demande(public: PublicMessage, contenu: &str) -> DemandeMessage {
    DemandeMessage {
        public,
        inscription: None,
        classe: None,
        niveau: None,
        cycle: None,
        objet: None,
        contenu: contenu.into(),
        canaux: Vec::new(),
        contact_principal_seulement: false,
    }
}

#[sqlx::test(migrations = false)]
async fn ecrire_aux_parents(pool: PgPool) {
    let m = preparer(&pool).await;
    creer_modele(
        &pool,
        &m.ctx,
        &FicheModele {
            nom: "Réunion des parents".into(),
            evenement: None,
            canal: Canal::Portail,
            objet: Some("Réunion".into()),
            contenu: "Réunion des parents de la {classe} samedi à 9 h.".into(),
            actif: true,
        },
    )
    .await
    .expect("modèle");

    let e = ecran_ecrire(&pool, &m.ctx).await.expect("écran");
    assert_eq!(e.publics.len(), 7);
    assert_eq!(e.publics[1].libelle, "Une classe");
    let champs: Vec<&str> = e.publics[1]
        .champs
        .iter()
        .map(|c| c.code.as_str())
        .collect();
    assert_eq!(champs, vec!["{classe}", "{ecole}", "{date}"]);
    assert_eq!(e.classes.len(), 2);
    assert!(!e.niveaux.is_empty() && !e.cycles.is_empty());
    assert_eq!(e.modeles.len(), 1);
    assert!(
        e.sans_canal.is_some(),
        "aucun canal allumé : la boîte seulement"
    );
    assert!(e.derniers.is_empty());

    let trouves = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(trouves.len(), 1);
    assert_eq!(trouves[0].libelle, "BAH Aïssatou · CM2 A · 2026-0001");

    // Aperçu : le champ rempli, les destinataires comptés ; rien n'est écrit.
    let mut classe = demande(PublicMessage::Classe, &e.modeles[0].contenu);
    classe.classe = Some(m.cm2a);
    classe.objet = e.modeles[0].objet.clone();
    let a = apercu(&pool, &m.ctx, &classe).await.expect("aperçu");
    assert_eq!(a.contenu, "Réunion des parents de la CM2 A samedi à 9 h.");
    assert_eq!(
        a.lignes[0],
        "3 tuteurs le recevront dans leur boîte de réception."
    );
    assert_eq!(
        a.lignes[1],
        "3 n'ont pas encore de compte au portail : ils le liront une fois le compte rattaché."
    );
    let n = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message")
        .fetch_one(&pool)
        .await
        .expect("compte");
    assert_eq!(n, 0);
    // Un message à une classe ne nomme pas un élève (D131).
    let mut individuel = classe.clone();
    individuel.contenu = "Bonjour, {prenom_eleve} est attendu.".into();
    assert_eq!(
        code(apercu(&pool, &m.ctx, &individuel).await),
        "MESSAGE_COLLECTIF_INDIVIDUEL"
    );
    // Une classe sans la classe choisie : refus du moteur.
    assert_eq!(
        code(apercu(&pool, &m.ctx, &demande(PublicMessage::Classe, "Bonjour")).await),
        "CIBLE_REQUISE"
    );

    // Envoyer, puis annuler.
    let e = envoyer(&pool, &m.ctx, &classe).await.expect("envoyé");
    assert_eq!(e.fait.as_deref(), Some("Message déposé pour 3 tuteurs."));
    assert_eq!(e.derniers.len(), 1);
    assert_eq!(e.derniers[0].titre, "Réunion");
    assert!(e.derniers[0].detail.starts_with("Une classe · "));
    assert!(e.derniers[0].detail.ends_with(" · 3 destinataires"));
    let d = e.derniers[0].clone();
    let e = annuler(&pool, &m.ctx, d.message, d.version)
        .await
        .expect("annulé");
    assert!(e.derniers[0].annule && e.derniers[0].detail.ends_with(" · annulé"));

    // Les tuteurs d'un élève, par la recherche.
    let mut un = demande(
        PublicMessage::TuteursEleve,
        "Bonjour, {prenom_eleve} a oublié son cahier.",
    );
    un.inscription = Some(trouves[0].inscription);
    let a = apercu(&pool, &m.ctx, &un).await.expect("aperçu");
    assert_eq!(a.contenu, "Bonjour, Aïssatou a oublié son cahier.");
    assert_eq!(
        a.lignes[0],
        "1 tuteur le recevra dans sa boîte de réception."
    );

    // Le personnel.
    let a = apercu(
        &pool,
        &m.ctx,
        &demande(PublicMessage::Personnel, "Conseil des maîtres lundi."),
    )
    .await
    .expect("aperçu");
    assert!(a.lignes[0].contains("personne"));

    // L'enseignant : les familles de ses classes seulement (D131).
    let p = ecran_ecrire(&pool, &m.prof)
        .await
        .expect("écran du professeur");
    let publics: Vec<PublicMessage> = p.publics.iter().map(|x| x.public).collect();
    assert_eq!(
        publics,
        vec![PublicMessage::TuteursEleve, PublicMessage::Classe]
    );
    assert_eq!(p.classes.len(), 1);
    assert!(p.niveaux.is_empty());
    assert_eq!(
        code(apercu(&pool, &m.prof, &demande(PublicMessage::Ecole, "Bonjour")).await),
        "PUBLIC_NON_PERMIS"
    );
    let e = envoyer(&pool, &m.prof, &classe)
        .await
        .expect("envoyé par le professeur");
    assert_eq!(e.derniers.len(), 1, "il voit ses propres messages");

    // Sans droit d'écrire : refus.
    let compta = commun::membre(&pool, &m.ctx, "622000888", "comptable").await;
    assert_eq!(
        ecran_ecrire(&pool, &compta)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
}
