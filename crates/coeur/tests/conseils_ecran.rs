//! Phase 10, B17 (D-075) : l'écran « Conseils de discipline » — noter un conseil tenu (D117,
//! D124), suivre la sanction proposée jusqu'à ce qu'elle soit prononcée.

mod commun;

use coeur::discipline::adopter_types_proposes;
use coeur::discipline::incidents::{DemandeIncident, Impliquer, signaler_incident};
use coeur::vues::conseils::{
    DemandeConseils, DemandeTenir, EcranConseils, GroupeConseil, chercher, ecran_conseils, tenir,
};
use coeur::vues::sanctions::{DemandePrononcer, pour_eleve, prononcer};
use commun::membre;
use commun::notes::{code, preparer};
use domaine::enums::RoleImplication;
use domaine::id::{IncidentId, InscriptionId};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};

fn aujourd_hui() -> Date {
    OffsetDateTime::now_utc().date()
}

fn conseil(i: InscriptionId, propose: Option<&str>) -> DemandeTenir {
    let le = aujourd_hui();
    DemandeTenir {
        inscription: i,
        incident: None,
        date: le,
        membres: "Directeur, censeur, titulaire de la classe".into(),
        tuteur_convoque_le: le - Duration::days(2),
        tuteur_present: true,
        eleve_entendu: true,
        avis: "Faits graves et répétés malgré les avertissements.".into(),
        sanction_proposee: propose.map(str::to_owned),
    }
}

fn cartes(e: &EcranConseils) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn l_ecran_des_conseils(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let le = aujourd_hui();
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;
    adopter_types_proposes(&pool, &m.ctx).await.expect("types");

    let e = ecran_conseils(&pool, &m.ctx, &DemandeConseils::default(), le)
        .await
        .expect("écran");
    assert!(e.peut_tenir);
    assert_eq!(e.veille, le - Duration::days(1));
    assert_eq!(
        e.types[0].libelle, "Exclusion définitive",
        "la plus lourde d'abord"
    );
    assert_eq!(
        e.vide.as_deref(),
        Some("Aucune sanction proposée en attente.")
    );
    assert_eq!(e.resume, "Rien en attente · 0 conseil cette année");

    // L'élève cherché porte ses incidents de l'année où il est auteur.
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
    assert_eq!(t[0].incidents[0].libelle, "Bagarre du 05/11/2026");

    // Convoqué le jour même : refusé (au moins la veille, D-042 point 5) ; d'avance : refusé.
    let mut d = conseil(bah, Some("EXCL_DEF"));
    d.incident = Some(incident);
    d.tuteur_convoque_le = le;
    assert_eq!(
        code(tenir(&pool, &m.ctx, &d, le).await),
        "CONVOCATION_TARDIVE"
    );
    let mut futur = conseil(bah, None);
    futur.date = le + Duration::days(1);
    assert_eq!(
        code(tenir(&pool, &m.ctx, &futur, le).await),
        "CONSEIL_FUTUR"
    );
    assert_eq!(code(tenir(&pool, &surveillant, &d, le).await), "INTERDIT");

    d.tuteur_convoque_le = le - Duration::days(2);
    let e = tenir(&pool, &m.ctx, &d, le).await.expect("tenir");
    assert_eq!(
        e.fait.as_deref(),
        Some("Conseil noté. La sanction proposée se prononce maintenant, depuis « Sanctions ».")
    );
    let l = &e.lignes[0];
    assert!(l.titre.starts_with("Conseil du ") && l.titre.ends_with("· suite à : Bagarre"));
    assert!(l.tuteur.ends_with("· présent"));
    assert_eq!(l.eleve_entendu, "Élève entendu");
    assert_eq!(l.proposition, "Sanction proposée : Exclusion définitive");
    assert_eq!(
        (l.suite.as_str(), l.ton),
        ("Pas encore prononcée.", "attention")
    );
    assert!(l.peut_prononcer, "le directeur prononce la définitive");
    assert_eq!(l.inscription, bah);

    // Un conseil sans proposition, et un autre qui propose un blâme.
    let mut sans = conseil(camara, None);
    sans.tuteur_present = false;
    sans.eleve_entendu = false;
    let e = tenir(&pool, &m.ctx, &sans, le)
        .await
        .expect("sans proposition");
    assert_eq!(e.fait.as_deref(), Some("Conseil noté."));
    tenir(&pool, &m.ctx, &conseil(diallo, Some("BLAME")), le)
        .await
        .expect("blâme proposé");
    let e = ecran_conseils(&pool, &m.ctx, &DemandeConseils::default(), le)
        .await
        .expect("écran");
    assert_eq!(
        cartes(&e),
        [
            ("Sanction à prononcer", "2"),
            ("Suivis", "1"),
            ("Tous", "3")
        ]
    );
    assert_eq!(
        e.resume,
        "2 sanctions proposées à prononcer · 3 conseils cette année"
    );

    // Le censeur suit, mais ne prononce pas la définitive.
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    let c = ecran_conseils(&pool, &censeur, &DemandeConseils::default(), le)
        .await
        .expect("censeur");
    let def = c.lignes.iter().find(|l| l.inscription == bah).expect("bah");
    assert!(!def.peut_prononcer);
    let blame = c
        .lignes
        .iter()
        .find(|l| l.inscription == diallo)
        .expect("diallo");
    assert!(blame.peut_prononcer);

    // Prononcer depuis « Sanctions », l'élève ouvert avec son conseil.
    let p = pour_eleve(&pool, &m.ctx, bah).await.expect("élève");
    assert_eq!(p.conseils.len(), 1);
    let mut s = DemandePrononcer {
        inscription: bah,
        type_sanction: "EXCL_DEF".into(),
        incident: None,
        motif: "Décision après le conseil de discipline.".into(),
        date_decision: None,
        date_debut: Some(le + Duration::days(7)),
        date_fin: None,
        informe_le: Some(le),
        moyen: Some(domaine::enums::MoyenInformation::Convocation),
        conseil: None,
    };
    assert_eq!(
        code(prononcer(&pool, &m.ctx, &s, le).await),
        "CONSEIL_REQUIS"
    );
    s.conseil = Some(domaine::id::ConseilDisciplineId(
        p.conseils[0].code.parse().expect("uuid"),
    ));
    prononcer(&pool, &m.ctx, &s, le).await.expect("prononcer");
    let e = ecran_conseils(
        &pool,
        &m.ctx,
        &DemandeConseils {
            groupe: Some(GroupeConseil::Suivis),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("suivis");
    let l = e.lignes.iter().find(|l| l.inscription == bah).expect("bah");
    assert!(
        l.suite
            .starts_with("Prononcée : Exclusion définitive, à partir du ")
    );
    assert_eq!(l.ton, "bon");
    assert!(!l.peut_prononcer);
    let sans = e
        .lignes
        .iter()
        .find(|l| l.inscription == camara)
        .expect("camara");
    assert_eq!(sans.suite, "Le conseil n'a proposé aucune sanction.");
    assert!(sans.tuteur.ends_with("· absent"));
    assert_eq!(sans.eleve_entendu, "Élève non entendu");

    // Recherche, filtre de classe ; le comptable n'entre pas.
    let e = ecran_conseils(
        &pool,
        &m.ctx,
        &DemandeConseils {
            groupe: Some(GroupeConseil::Tous),
            texte: Some("diallo".into()),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("recherche");
    assert_eq!(e.compte, "1 à 1 sur 1 conseil");
    let e = ecran_conseils(
        &pool,
        &m.ctx,
        &DemandeConseils {
            groupe: Some(GroupeConseil::Tous),
            classe: Some(m.cm2b),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("filtre");
    assert_eq!(
        e.vide.as_deref(),
        Some("Aucun conseil ne correspond à ces filtres.")
    );
    assert_eq!(
        code(ecran_conseils(&pool, &comptable, &DemandeConseils::default(), le).await),
        "INTERDIT"
    );
}
