//! Phase 10, B18 (D-076) : l'écran « Notes de conduite » — activer, saisir par période,
//! rappel des incidents et sanctions (jamais un calcul), titulaire, période clôturée.

mod commun;

use coeur::discipline::adopter_types_proposes;
use coeur::discipline::conduite::LigneConduite;
use coeur::discipline::incidents::{DemandeIncident, Impliquer, signaler_incident};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::vues::conduite::{
    DemandeConduite, EcranConduite, EnvoiConduite, GroupeConduite, activer, ecran_conduite,
    enregistrer,
};
use coeur::vues::sanctions::{DemandePrononcer, prononcer};
use commun::notes::{code, preparer};
use commun::{executer, membre};
use domaine::enums::RoleImplication;
use domaine::id::InscriptionId;
use sqlx::PgPool;
use time::macros::date;

fn ligne(i: InscriptionId, valeur: Option<&str>, version: Option<i64>) -> LigneConduite {
    LigneConduite {
        inscription: i,
        valeur: valeur.map(str::to_owned),
        appreciation: None,
        version,
    }
}

fn cartes(e: &EcranConduite) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn l_ecran_des_notes_de_conduite(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let le = date!(2026 - 11 - 15);
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;
    let vue = DemandeConduite::default();

    // Pas activée : la phrase ; seul qui paramètre peut l'activer.
    let e = ecran_conduite(&pool, &m.ctx, &vue, le)
        .await
        .expect("écran");
    assert!(e.inactive.is_some() && e.peut_activer);
    let s = ecran_conduite(&pool, &surveillant, &vue, le)
        .await
        .expect("surveillant");
    assert_eq!(
        s.inactive.as_deref(),
        Some("L'école n'utilise pas de note de conduite cette année.")
    );
    assert!(!s.peut_activer);
    assert_eq!(code(activer(&pool, &surveillant, le).await), "INTERDIT");
    assert_eq!(
        code(ecran_conduite(&pool, &comptable, &vue, le).await),
        "INTERDIT"
    );
    let e = activer(&pool, &m.ctx, le).await.expect("activer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Note de conduite activée : affichée sur le bulletin, hors de la moyenne.")
    );

    // La feuille : classes, période en cours, barème, cartes.
    assert_eq!(e.classe, Some(m.cm2a));
    let e = ecran_conduite(&pool, &m.ctx, &vue, le)
        .await
        .expect("écran");
    assert_eq!(e.classes.len(), 2);
    assert_eq!(e.periode, Some(m.t1));
    assert!(e.periodes[0].libelle.ends_with("· en cours"));
    assert_eq!(e.bareme, "sur 20");
    assert_eq!(e.regle, "Affichée sur le bulletin, hors de la moyenne");
    assert_eq!(
        cartes(&e),
        [
            ("Élèves", "3"),
            ("À noter", "3"),
            ("Notés", "0"),
            ("Incidents", "0")
        ]
    );
    assert!(e.resume.ends_with("· 3 élèves à noter sur 3"));
    assert!(e.lignes.iter().all(|l| l.rappel.is_none()));

    // Un incident et une sanction de la période : rappelés, la note n'est pas proposée.
    adopter_types_proposes(&pool, &m.ctx).await.expect("types");
    let incident = signaler_incident(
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
    prononcer(
        &pool,
        &m.ctx,
        &DemandePrononcer {
            inscription: bah,
            type_sanction: "AVERT_ECRIT".into(),
            incident: Some(incident),
            motif: "Bagarre.".into(),
            date_decision: Some(date!(2026 - 11 - 06)),
            date_debut: None,
            date_fin: None,
            informe_le: None,
            moyen: None,
            conseil: None,
        },
        le,
    )
    .await
    .expect("sanction");
    let e = ecran_conduite(
        &pool,
        &m.ctx,
        &DemandeConduite {
            groupe: Some(GroupeConduite::AvecIncidents),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("filtre");
    assert_eq!(e.lignes.len(), 1);
    let l = &e.lignes[0];
    assert_eq!(
        l.rappel.as_deref(),
        Some("1 incident · 1 sanction cette période")
    );
    assert_eq!((l.ton_rappel, l.valeur.as_str()), ("alerte", ""));

    // Saisir : une ligne hors barème n'empêche pas l'autre.
    let envoi = |lignes| EnvoiConduite {
        classe: m.cm2a,
        periode: m.t1,
        lignes,
    };
    let e = enregistrer(
        &pool,
        &surveillant,
        &envoi(vec![
            ligne(bah, Some("15,5"), None),
            ligne(camara, Some("25"), None),
        ]),
        le,
    )
    .await
    .expect("enregistrer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Note de conduite enregistrée pour 1 élève.")
    );
    assert_eq!(e.refus.len(), 1);
    assert_eq!(e.refus[0].nom_affiche, "CAMARA Aïssatou");
    assert_eq!(e.refus[0].message, "La note de conduite va de 0 à 20.");
    let b = e.lignes.iter().find(|l| l.inscription == bah).expect("bah");
    assert_eq!(b.valeur, "15,5");
    let version = b.version;
    assert!(version.is_some());
    assert_eq!(cartes(&e)[1], ("À noter", "2"));

    // Version ancienne : refusée ; vider avec la bonne version : la note est retirée.
    let e = enregistrer(
        &pool,
        &m.ctx,
        &envoi(vec![ligne(bah, Some("12"), None)]),
        le,
    )
    .await
    .expect("ancienne");
    assert!(e.fait.is_none());
    assert!(e.refus[0].message.starts_with("Cette note a changé"));
    let e = enregistrer(&pool, &m.ctx, &envoi(vec![ligne(bah, None, version)]), le)
        .await
        .expect("retirer");
    let b = e.lignes.iter().find(|l| l.inscription == bah).expect("bah");
    assert_eq!((b.valeur.as_str(), b.version), ("", None));

    // Recherche ; autre période.
    let e = ecran_conduite(
        &pool,
        &m.ctx,
        &DemandeConduite {
            texte: Some("diallo".into()),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("recherche");
    assert_eq!(e.compte, "1 élève");
    let e = ecran_conduite(
        &pool,
        &m.ctx,
        &DemandeConduite {
            periode: Some(m.t2),
            ..Default::default()
        },
        le,
    )
    .await
    .expect("T2");
    assert_eq!(e.periode, Some(m.t2));
    assert!(e.lignes.iter().all(|l| l.rappel.is_none()));

    // L'enseignant : seulement la classe dont il est titulaire.
    let p = ecran_conduite(&pool, &m.prof, &vue, le)
        .await
        .expect("prof");
    assert!(p.classes.is_empty());
    assert!(
        p.vide
            .as_deref()
            .unwrap_or("")
            .starts_with("Vous n'êtes titulaire")
    );
    executer(
        &pool,
        &format!(
            "UPDATE classe SET titulaire_id = '{}' WHERE id = '{}'",
            m.fiche_prof.0, m.cm2a.0
        ),
    )
    .await;
    let p = ecran_conduite(&pool, &m.prof, &vue, le)
        .await
        .expect("titulaire");
    assert_eq!(p.classes.len(), 1);
    assert_eq!(p.lignes.len(), 3);

    // Période clôturée : lecture seule.
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let e = ecran_conduite(&pool, &m.ctx, &vue, le)
        .await
        .expect("clôturée");
    assert!(e.fermee.is_some());
    let e = enregistrer(
        &pool,
        &m.ctx,
        &envoi(vec![ligne(bah, Some("14"), None)]),
        le,
    )
    .await;
    assert_eq!(code(e), "PERIODE_CLOTUREE");
}
