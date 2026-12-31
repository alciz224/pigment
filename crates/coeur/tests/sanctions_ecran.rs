//! Phase 10, B16 (D-074) : l'écran « Sanctions » — prononcer selon son niveau (D116), tuteur
//! informé (D117), annuler avec motif (D123), trancher un recours (D-042, point 7).

mod commun;

use coeur::discipline::incidents::{DemandeIncident, Impliquer, signaler_incident};
use coeur::portail::demandes::{NouvelleDemande, Objet, envoyer_demande};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::vues::sanctions::{
    DemandePrononcer, DemandeSanctions, EcranSanctions, GroupeSanction, InformationJour, adopter,
    annuler, chercher, ecran_sanctions, informer, prononcer, trancher,
};
use commun::membre;
use commun::notes::{code, preparer};
use domaine::enums::{MoyenInformation, RoleImplication};
use domaine::id::{IncidentId, InscriptionId, TuteurId};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

fn aujourd_hui() -> Date {
    OffsetDateTime::now_utc().date()
}

fn demande(i: InscriptionId, type_sanction: &str) -> DemandePrononcer {
    DemandePrononcer {
        inscription: i,
        type_sanction: type_sanction.into(),
        incident: None,
        motif: "Comportement en classe".into(),
        date_decision: None,
        date_debut: None,
        date_fin: None,
        informe_le: None,
        moyen: None,
        conseil: None,
    }
}

fn vue(groupe: GroupeSanction) -> DemandeSanctions {
    DemandeSanctions {
        groupe: Some(groupe),
        ..Default::default()
    }
}

fn cartes(e: &EcranSanctions) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

async fn tuteur_de(pool: &PgPool, i: InscriptionId) -> TuteurId {
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("tutelle");
    TuteurId(t)
}

#[sqlx::test(migrations = false)]
async fn l_ecran_des_sanctions(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let le = aujourd_hui();
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;

    // Sans type : la direction prend la liste proposée (D-042, point 10).
    let e = ecran_sanctions(&pool, &m.ctx, &DemandeSanctions::default(), le)
        .await
        .expect("écran");
    assert!(
        e.sans_type
            .as_deref()
            .expect("sans type")
            .contains("liste proposée")
    );
    assert!(!e.peut_prononcer && e.peut_adopter);
    assert_eq!(code(adopter(&pool, &surveillant, le).await), "INTERDIT");
    let e = adopter(&pool, &m.ctx, le).await.expect("adopter");
    assert!(e.sans_type.is_none() && e.peut_prononcer);
    let types: Vec<_> = e.types.iter().map(|t| t.libelle.as_str()).collect();
    assert!(types.contains(&"Retenue · mineure"));
    assert!(types.contains(&"Blâme · majeure"));
    assert!(types.contains(&"Exclusion définitive · définitive"));
    let retenue = e
        .types
        .iter()
        .find(|t| t.code == "RETENUE")
        .expect("retenue");
    assert!(retenue.dates && !retenue.tuteur && !retenue.definitive);
    assert_eq!(retenue.aide, "La famille la verra sur le portail.");
    let oral = e
        .types
        .iter()
        .find(|t| t.code == "AVERT_ORAL")
        .expect("oral");
    assert!(!oral.dates && oral.aide.starts_with("Reste à l'école"));
    let definitive = e
        .types
        .iter()
        .find(|t| t.code == "EXCL_DEF")
        .expect("définitive");
    assert!(definitive.definitive && definitive.tuteur);
    assert!(definitive.aide.contains("conseil de discipline"));
    assert_eq!(e.moyens[0].libelle, "Appel téléphonique");
    assert_eq!(
        e.vide.as_deref(),
        Some("Rien à suivre : aucun tuteur à informer, aucun recours.")
    );

    // Chaque personne ne voit que les types de son niveau (D116).
    let s = ecran_sanctions(&pool, &surveillant, &DemandeSanctions::default(), le)
        .await
        .expect("surveillant");
    assert!(s.types.iter().all(|t| t.libelle.ends_with("mineure")));
    let p = ecran_sanctions(&pool, &m.prof, &DemandeSanctions::default(), le)
        .await
        .expect("enseignant");
    assert!(!p.types.is_empty() && p.types.iter().all(|t| t.libelle.ends_with("mineure")));

    // L'élève cherché porte ses incidents à traiter dont il est l'auteur (D-042, point 9).
    let incident: IncidentId = signaler_incident(
        &pool,
        &m.ctx,
        &DemandeIncident {
            annee: m.annee,
            type_faute: "BAGARRE".into(),
            date: date!(2026 - 11 - 05),
            heure: None,
            lieu: None,
            description: "Bousculade.".into(),
            impliques: vec![Impliquer {
                inscription: bah,
                role: RoleImplication::Auteur,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("incident");
    let t = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].incidents.len(), 1);
    assert_eq!(t[0].incidents[0].libelle, "Bagarre du 05/11/2026 (auteur)");
    assert!(t[0].conseils.is_empty());

    // Une retenue à venir, suite à l'incident.
    let mut d = demande(bah, "RETENUE");
    d.incident = Some(incident);
    d.date_debut = Some(date!(2027 - 01 - 08));
    d.date_fin = Some(date!(2027 - 01 - 08));
    let e = prononcer(&pool, &m.ctx, &d, le).await.expect("retenue");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .starts_with("Retenue prononcée pour BAH ")
    );
    let l = &e.lignes[0];
    assert_eq!((l.niveau, l.etat), ("Mineure", "À venir"));
    assert_eq!(l.quand.as_deref(), Some("le vendredi 08/01/2027"));
    assert!(l.decidee.ends_with("· suite à : Bagarre"));
    assert_eq!(l.visible, "Visible par la famille");
    assert!(l.peut_annuler && !l.peut_informer && l.tuteur.is_none());
    let retenue = (l.sanction, l.version);
    let t = chercher(&pool, &m.ctx, "bah").await.expect("chercher");
    assert!(t[0].incidents.is_empty(), "l'incident est traité");

    // Un blâme commence aujourd'hui : le tuteur doit être informé (D117).
    assert_eq!(
        code(prononcer(&pool, &m.ctx, &demande(camara, "BLAME"), le).await),
        "TUTEUR_A_INFORMER"
    );
    let mut d = demande(camara, "BLAME");
    d.informe_le = Some(le);
    assert_eq!(code(prononcer(&pool, &m.ctx, &d, le).await), "MOYEN_REQUIS");
    d.moyen = Some(MoyenInformation::Appel);
    let e = prononcer(&pool, &m.ctx, &d, le).await.expect("blâme");
    let blame = e.lignes.iter().find(|l| l.titre == "Blâme").expect("blâme");
    assert_eq!(blame.etat, "Exécutée");
    assert!(
        blame
            .tuteur
            .as_deref()
            .expect("tuteur")
            .ends_with("(appel téléphonique)")
    );
    assert!(!blame.peut_annuler, "exécutée : seul un recours l'annule");
    let blame = blame.sanction;

    // Une exclusion qui commence plus tard : le tuteur reste à informer.
    let mut d = demande(diallo, "EXCL_3J");
    d.date_debut = Some(date!(2027 - 01 - 11));
    d.date_fin = Some(date!(2027 - 01 - 12));
    let e = prononcer(&pool, &m.ctx, &d, le).await.expect("exclusion");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .ends_with("Le tuteur reste à informer avant le début.")
    );
    let e = ecran_sanctions(&pool, &m.ctx, &DemandeSanctions::default(), le)
        .await
        .expect("à suivre");
    assert_eq!(e.lignes.len(), 1);
    let l = &e.lignes[0];
    assert_eq!(
        l.tuteur.as_deref(),
        Some("Tuteur à informer avant le début.")
    );
    assert_eq!(
        l.quand.as_deref(),
        Some("du lundi 11/01/2027 au mardi 12/01/2027")
    );
    assert!(l.peut_informer && l.tuteur_a_informer);
    let exclusion = (l.sanction, l.version);
    assert_eq!(
        cartes(&e),
        [
            ("À suivre", "1"),
            ("En cours ou à venir", "2"),
            ("Exécutées", "1"),
            ("Annulées", "0"),
            ("Toutes", "3")
        ]
    );
    assert_eq!(e.resume, "1 sanction à suivre · 3 cette année");
    let e = informer(
        &pool,
        &m.ctx,
        DemandeSanctions::default(),
        exclusion.0,
        exclusion.1,
        &InformationJour {
            le,
            moyen: MoyenInformation::Convocation,
        },
        le,
    )
    .await
    .expect("informer");
    assert!(e.fait.as_deref().expect("fait").ends_with("(convocation)."));
    assert!(e.lignes.is_empty(), "plus rien à suivre");

    // Annuler : motif obligatoire ; la sanction reste lisible.
    assert_eq!(
        code(
            annuler(
                &pool,
                &m.ctx,
                DemandeSanctions::default(),
                retenue.0,
                retenue.1,
                " ",
                le
            )
            .await
        ),
        "MOTIF_REQUIS"
    );
    annuler(
        &pool,
        &m.ctx,
        DemandeSanctions::default(),
        retenue.0,
        retenue.1,
        "Erreur d'élève",
        le,
    )
    .await
    .expect("annuler");
    let e = ecran_sanctions(&pool, &m.ctx, &vue(GroupeSanction::Annulees), le)
        .await
        .expect("annulées");
    assert_eq!(
        e.lignes[0].annulation.as_deref(),
        Some("Annulée : Erreur d'élève")
    );
    assert!(!e.lignes[0].peut_annuler);

    // Recours par le portail : refusé (réponse obligatoire), puis accepté sur une autre.
    let pere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(tuteur_de(&pool, camara).await),
        "Camara",
        "Sékou",
        "622000502",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    envoyer_demande(
        &pool,
        pere,
        &NouvelleDemande {
            inscription: camara,
            objet: Objet::RecoursSanction { sanction: blame.0 },
            contenu: "Il n'était pas en classe ce jour-là.".into(),
            cle: None,
        },
    )
    .await
    .expect("recours");
    let e = ecran_sanctions(&pool, &m.ctx, &DemandeSanctions::default(), le)
        .await
        .expect("recours");
    let r = e.lignes[0].recours.clone().expect("recours");
    assert!(
        r.texte
            .ends_with(": « Il n'était pas en classe ce jour-là. »")
    );
    assert!(r.peut_trancher);
    let s = ecran_sanctions(&pool, &surveillant, &DemandeSanctions::default(), le)
        .await
        .expect("surveillant");
    assert!(!s.lignes[0].recours.as_ref().expect("recours").peut_trancher);
    assert_eq!(
        code(
            trancher(
                &pool,
                &m.ctx,
                DemandeSanctions::default(),
                r.demande,
                false,
                None,
                le
            )
            .await
        ),
        "REPONSE_REQUISE"
    );
    let e = trancher(
        &pool,
        &m.ctx,
        DemandeSanctions::default(),
        r.demande,
        false,
        Some("Le blâme est confirmé : il était présent.".into()),
        le,
    )
    .await
    .expect("refuser");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .starts_with("Recours refusé")
    );
    assert!(e.lignes.is_empty());

    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(tuteur_de(&pool, diallo).await),
        "Diallo",
        "Kadiatou",
        "622000503",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    envoyer_demande(
        &pool,
        mere,
        &NouvelleDemande {
            inscription: diallo,
            objet: Objet::RecoursSanction {
                sanction: exclusion.0.0,
            },
            contenu: "Elle était malade ce jour-là.".into(),
            cle: None,
        },
    )
    .await
    .expect("recours");
    let e = ecran_sanctions(&pool, &m.ctx, &DemandeSanctions::default(), le)
        .await
        .expect("recours");
    let r = e.lignes[0].recours.clone().expect("recours");
    assert!(r.texte.starts_with("Recours du parent, le ") && r.texte.contains("malade"));
    let e = trancher(
        &pool,
        &m.ctx,
        vue(GroupeSanction::Toutes),
        r.demande,
        true,
        None,
        le,
    )
    .await
    .expect("accepter");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .starts_with("Recours accepté")
    );
    let l = e
        .lignes
        .iter()
        .find(|l| l.sanction == exclusion.0)
        .expect("exclusion");
    assert_eq!(l.etat, "Annulée");
    assert!(
        l.annulation
            .as_deref()
            .expect("motif")
            .starts_with("Annulée : Recours accepté")
    );

    // Recherche et filtre de classe ; l'enseignant lit, n'annule pas ; le comptable n'entre pas.
    let e = ecran_sanctions(
        &pool,
        &m.ctx,
        &DemandeSanctions {
            groupe: Some(GroupeSanction::Toutes),
            texte: Some("camara".into()),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("recherche");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.compte, "1 à 1 sur 1 sanction");
    let e = ecran_sanctions(
        &pool,
        &m.ctx,
        &DemandeSanctions {
            groupe: Some(GroupeSanction::Toutes),
            classe: Some(m.cm2b),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("filtre");
    assert_eq!(
        e.vide.as_deref(),
        Some("Aucune sanction ne correspond à ces filtres.")
    );
    let p = ecran_sanctions(&pool, &m.prof, &vue(GroupeSanction::Toutes), le)
        .await
        .expect("enseignant");
    assert_eq!(p.lignes.len(), 3);
    assert!(p.lignes.iter().all(|l| !l.peut_annuler && !l.peut_informer));
    assert_eq!(
        code(ecran_sanctions(&pool, &comptable, &DemandeSanctions::default(), le).await),
        "INTERDIT"
    );
}
