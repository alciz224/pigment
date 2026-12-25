//! Phase 10, B15 (D-073) : l'écran « Incidents » — registre de l'année, qui était là,
//! signaler, compléter, classer, écrire au tuteur sans les faits ni les autres élèves (D120).

mod commun;

use coeur::Famille;
use coeur::discipline::incidents::Impliquer;
use coeur::vues::incidents::{
    DemandeIncidents, DemandeSignalement, EcranIncidents, GroupeIncident, adopter, ajouter,
    chercher, classer, ecran_incidents, ecrire, retirer, signaler,
};
use commun::membre;
use commun::notes::{code, preparer};
use domaine::enums::{RoleImplication, StatutIncident};
use domaine::id::InscriptionId;
use sqlx::PgPool;
use time::Date;
use time::macros::{date, time};

/// Jeudi 5 novembre 2026.
const JEUDI: Date = date!(2026 - 11 - 05);

fn qui(i: InscriptionId, role: RoleImplication) -> Impliquer {
    Impliquer {
        inscription: i,
        role,
        commentaire: None,
    }
}

fn cartes(e: &EcranIncidents) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

fn vue(groupe: GroupeIncident) -> DemandeIncidents {
    DemandeIncidents {
        groupe: Some(groupe),
        ..Default::default()
    }
}

#[sqlx::test(migrations = false)]
async fn l_ecran_des_incidents(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;

    // Sans type de faute : la direction prend la liste proposée d'un geste (D-042, point 10).
    let e = ecran_incidents(&pool, &m.ctx, &DemandeIncidents::default(), JEUDI)
        .await
        .expect("écran");
    assert!(e.types.is_empty());
    assert!(
        e.sans_type
            .as_deref()
            .expect("sans type")
            .contains("liste proposée")
    );
    assert!(e.peut_adopter && e.peut_signaler);
    assert_eq!(e.vide.as_deref(), Some("Aucun incident à traiter."));
    assert_eq!(e.resume, "Rien à traiter · 0 incident cette année");
    let s = ecran_incidents(&pool, &surveillant, &DemandeIncidents::default(), JEUDI)
        .await
        .expect("écran du surveillant");
    assert!(!s.peut_adopter);
    assert!(
        s.sans_type
            .as_deref()
            .expect("sans type")
            .contains("la direction")
    );
    assert_eq!(code(adopter(&pool, &surveillant, JEUDI).await), "INTERDIT");
    let e = adopter(&pool, &m.ctx, JEUDI).await.expect("adopter");
    assert!(e.sans_type.is_none());
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .ends_with("Règles de conduite.")
    );
    assert!(
        e.types
            .iter()
            .any(|t| t.code == "BAGARRE" && t.libelle == "Bagarre · grave")
    );
    assert_eq!(
        e.roles
            .iter()
            .map(|r| r.libelle.as_str())
            .collect::<Vec<_>>(),
        ["Auteur", "Victime", "Témoin"]
    );

    // Le surveillant signale une bagarre avec les trois élèves.
    let bagarre = DemandeSignalement {
        type_faute: "BAGARRE".into(),
        date: JEUDI,
        heure: Some(time!(10:15)),
        lieu: Some("  Cour de récréation ".into()),
        description: "Bousculade à la récréation, un élève est tombé.".into(),
        impliques: vec![
            qui(bah, RoleImplication::Auteur),
            qui(camara, RoleImplication::Victime),
            qui(diallo, RoleImplication::Temoin),
        ],
    };
    let e = signaler(&pool, &surveillant, &bagarre, JEUDI)
        .await
        .expect("signaler");
    assert_eq!(e.fait.as_deref(), Some("Incident signalé avec 3 élèves."));
    assert_eq!(e.lignes.len(), 1);
    let l = &e.lignes[0];
    assert_eq!(l.titre, "Bagarre");
    assert_eq!((l.gravite, l.ton_gravite), ("Grave", "alerte"));
    assert_eq!(l.quand, "jeudi 05/11/2026 à 10 h 15 · Cour de récréation");
    assert_eq!((l.etat, l.ton), ("À traiter", "attention"));
    assert!(l.signale.starts_with("Signalé par "));
    // Le surveillant classe (il sanctionne en mineur) mais n'écrit pas aux familles.
    assert!(l.peut_classer && l.peut_completer);
    assert!(l.impliques.iter().all(|i| i.ecrire_a.is_none()));

    // La direction : les rôles, et un message sans les faits ni les autres élèves (D120).
    let e = ecran_incidents(&pool, &m.ctx, &DemandeIncidents::default(), JEUDI)
        .await
        .expect("écran");
    assert_eq!(e.resume, "1 incident à traiter · 1 cette année");
    assert_eq!(
        cartes(&e),
        [
            ("À traiter", "1"),
            ("Traités", "0"),
            ("Classés sans suite", "0"),
            ("Tous", "1")
        ]
    );
    let l = &e.lignes[0];
    let roles: Vec<_> = l.impliques.iter().map(|i| i.role_libelle).collect();
    assert_eq!(roles, ["Auteur", "Témoin", "Victime"]);
    let auteur = &l.impliques[0];
    assert_eq!(auteur.inscription, bah);
    assert_eq!(auteur.classe, "CM2 A");
    assert!(auteur.peut_retirer);
    let mot = auteur.message.as_deref().expect("message");
    assert!(mot.contains("à un incident à l'école le jeudi 05/11/2026 (bagarre)"));
    assert!(!mot.contains("Bousculade") && !mot.contains("CAMARA"));
    assert!(
        l.impliques[1].ecrire_a.is_none(),
        "un témoin : pas de message"
    );
    let victime = &l.impliques[2];
    assert!(
        victime
            .message
            .as_deref()
            .expect("message")
            .contains("victime d'un incident")
    );
    let incident = l.incident;
    let version = l.version;

    // Écrire au tuteur de l'auteur.
    let e = ecrire(
        &pool,
        &m.ctx,
        DemandeIncidents::default(),
        bah,
        auteur.message.as_deref().expect("message"),
        JEUDI,
    )
    .await
    .expect("écrire");
    assert!(
        e.fait
            .as_deref()
            .expect("fait")
            .starts_with("Message déposé pour 1 tuteur")
    );

    // Retirer le témoin nommé par erreur, puis le rajouter.
    let e = retirer(
        &pool,
        &m.ctx,
        DemandeIncidents::default(),
        incident,
        diallo,
        JEUDI,
    )
    .await
    .expect("retirer");
    assert_eq!(e.fait.as_deref(), Some("Élève retiré de l'incident."));
    assert_eq!(e.lignes[0].impliques.len(), 2);
    let e = ajouter(
        &pool,
        &m.ctx,
        DemandeIncidents::default(),
        incident,
        &qui(diallo, RoleImplication::Temoin),
        JEUDI,
    )
    .await
    .expect("ajouter");
    assert_eq!(e.fait.as_deref(), Some("Élève ajouté (témoin)."));
    let version = e
        .lignes
        .iter()
        .find(|l| l.incident == incident)
        .map_or(version, |l| l.version);

    // L'enseignant signale un incident sans élève, puis le complète ; il ne voit que les siens.
    let e = signaler(
        &pool,
        &m.prof,
        &DemandeSignalement {
            type_faute: "tricherie".into(),
            date: JEUDI,
            heure: None,
            lieu: None,
            description: "Antisèche pendant le devoir.".into(),
            impliques: vec![],
        },
        JEUDI,
    )
    .await
    .expect("signaler");
    assert_eq!(
        e.fait.as_deref(),
        Some("Incident signalé. Les élèves pourront être ajoutés ensuite.")
    );
    assert_eq!(e.lignes.len(), 1, "seulement le sien");
    let l = &e.lignes[0];
    assert_eq!(
        l.sans_eleve.as_deref(),
        Some("Aucun élève nommé pour l'instant.")
    );
    assert!(!l.peut_classer && l.peut_completer);
    assert!(e.alertes.is_empty() && !e.peut_adopter);
    let tricherie = l.incident;
    let e = ajouter(
        &pool,
        &m.prof,
        DemandeIncidents::default(),
        tricherie,
        &qui(camara, RoleImplication::Auteur),
        JEUDI,
    )
    .await
    .expect("ajouter");
    // Son élève (CM2 A) : il peut écrire à son tuteur (`message.envoyer_siennes`).
    assert!(e.lignes[0].impliques[0].ecrire_a.is_some());
    assert_eq!(e.lignes[0].quand, "jeudi 05/11/2026");

    // Classer : traité ; la version périmée est refusée.
    let e = classer(
        &pool,
        &m.ctx,
        DemandeIncidents::default(),
        incident,
        version,
        StatutIncident::Traite,
        JEUDI,
    )
    .await
    .expect("classer");
    assert_eq!(e.fait.as_deref(), Some("Incident marqué traité."));
    assert_eq!(e.lignes.len(), 1, "il reste la tricherie à traiter");
    assert_eq!(
        classer(
            &pool,
            &m.ctx,
            DemandeIncidents::default(),
            incident,
            version,
            StatutIncident::ClasseSansSuite,
            JEUDI,
        )
        .await
        .expect_err("version")
        .famille(),
        Famille::Conflit
    );
    let e = ecran_incidents(&pool, &m.ctx, &vue(GroupeIncident::Traites), JEUDI)
        .await
        .expect("traités");
    let l = &e.lignes[0];
    assert_eq!((l.etat, l.ton), ("Traité", "bon"));
    assert!(!l.peut_classer && !l.peut_completer);
    assert!(l.impliques.iter().all(|i| !i.peut_retirer));

    // Recherche par élève ou par faute, filtre de classe, pages, état vide.
    let tous = |texte: &str| DemandeIncidents {
        groupe: Some(GroupeIncident::Tous),
        texte: Some(texte.into()),
        ..Default::default()
    };
    let e = ecran_incidents(&pool, &m.ctx, &tous("bah"), JEUDI)
        .await
        .expect("recherche");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.compte, "1 à 1 sur 1 incident");
    let e = ecran_incidents(&pool, &m.ctx, &tous("triche"), JEUDI)
        .await
        .expect("recherche");
    assert_eq!(e.lignes[0].titre, "Tricherie en devoir");
    let e = ecran_incidents(
        &pool,
        &m.ctx,
        &DemandeIncidents {
            groupe: Some(GroupeIncident::Tous),
            classe: Some(m.cm2b),
            ..Default::default()
        },
        JEUDI,
    )
    .await
    .expect("filtre");
    assert!(e.filtre && e.lignes.is_empty());
    assert_eq!(
        e.vide.as_deref(),
        Some("Aucun incident ne correspond à ces filtres.")
    );
    assert_eq!(e.classes.len(), 2);

    // Chercher un élève à impliquer.
    let t = chercher(&pool, &surveillant, "camar")
        .await
        .expect("chercher");
    assert_eq!(t.len(), 1);
    assert!(t[0].libelle.ends_with("· CM2 A"));

    // Refus : jamais d'avance ; le comptable n'a pas d'accès.
    let mut demain = bagarre.clone();
    demain.date = time::OffsetDateTime::now_utc()
        .date()
        .next_day()
        .expect("demain");
    assert_eq!(
        code(signaler(&pool, &m.ctx, &demain, JEUDI).await),
        "INCIDENT_FUTUR"
    );
    assert_eq!(
        code(ecran_incidents(&pool, &comptable, &DemandeIncidents::default(), JEUDI).await),
        "INTERDIT"
    );
}
