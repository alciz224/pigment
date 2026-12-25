//! Phase 10, B13 (D-071) : l'écran « Absences à suivre » — absences à justifier, justificatifs
//! déposés, élèves au-dessus du seuil (D52), classes sans appel (information, D-030),
//! décisions (D50, D51, D58) et message au tuteur.

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::justification::DemandeJustification;
use coeur::assiduite::{ReglagesAssiduite, regler_assiduite};
use coeur::vues::absences_suivi::{
    DemandeSuivi, EcranSuivi, GroupeSuivi, decider, ecran_suivi, ecrire,
};
use commun::membre;
use commun::notes::{Monde, code, preparer};
use domaine::enums::{DemiJournee, Justificatif, ModeAppel, StatutAbsence, TypeAbsence};
use domaine::id::{ClasseId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

/// Jeudi 5 novembre 2026 : l'écran est lu ce jour-là.
const JEUDI: Date = date!(2026 - 11 - 05);

fn manquant(i: InscriptionId, genre: TypeAbsence, minutes: Option<i16>) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre,
        minutes_retard: minutes,
        heure_depart: None,
        commentaire: None,
    }
}

async fn rattraper(
    pool: &PgPool,
    m: &Monde,
    classe: ClasseId,
    jour: Date,
    demi: DemiJournee,
    l: Vec<LigneAppel>,
) {
    let b = faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(jour),
        &DemandeAppel {
            classe,
            demi_journee: demi,
            attribution: None,
            moment: None,
            manquants: l,
        },
    )
    .await
    .expect("appel");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

fn cartes(e: &EcranSuivi) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

fn vue(groupe: GroupeSuivi) -> DemandeSuivi {
    DemandeSuivi {
        groupe: Some(groupe),
        ..DemandeSuivi::default()
    }
}

fn demande(s: StatutAbsence, motif: Option<&str>, j: Option<Justificatif>) -> DemandeJustification {
    DemandeJustification {
        statut: s,
        motif: motif.map(str::to_owned),
        justificatif: j,
        commentaire: None,
    }
}

#[sqlx::test(migrations = false)]
async fn les_absences_a_suivre(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = sqlx::query_scalar::<_, i64>("SELECT version FROM annee_scolaire")
        .fetch_one(&pool)
        .await
        .expect("version");
    regler_assiduite(
        &pool,
        &m.ctx,
        m.annee,
        v,
        &ReglagesAssiduite {
            mode_appel: ModeAppel::DemiJournee,
            delai_justification_jours: 7,
            seuil_alerte_absences: Some(2),
            afficher_absences_bulletin: false,
            transmettre_absences_transfert: true,
        },
    )
    .await
    .expect("régler");

    let rien = ecran_suivi(&pool, &m.ctx, &DemandeSuivi::default(), JEUDI)
        .await
        .expect("écran");
    assert_eq!(
        rien.vide.as_deref(),
        Some("Aucune absence à traiter : tout est justifié ou décidé.")
    );
    // Aucun appel ce jeudi (la CM2 B, sans élève, n'est pas citée) : une information, pas une alerte (D-030).
    assert_eq!(
        rien.sans_appel.as_deref(),
        Some(
            "Pas d'appel aujourd'hui : CM2 A (matin, après-midi). C'est une information, pas une faute."
        )
    );
    assert!(
        rien.seuil
            .as_deref()
            .expect("présent")
            .starts_with("Seuil d'alerte : 2 demi-journées non justifiées sur ")
    );
    assert_eq!(rien.motifs[0].code, "CONVOCATION");
    assert_eq!(rien.justificatifs[0].libelle, "Certificat médical");

    // BAH absente toute la journée de lundi ; CAMARA en retard mardi ; DIALLO absente il y a
    // dix jours (délai dépassé).
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let lundi = date!(2026 - 11 - 02);
    for demi in [DemiJournee::Matin, DemiJournee::ApresMidi] {
        rattraper(
            &pool,
            &m,
            m.cm2a,
            lundi,
            demi,
            vec![manquant(bah, TypeAbsence::Absence, None)],
        )
        .await;
    }
    rattraper(
        &pool,
        &m,
        m.cm2a,
        date!(2026 - 11 - 03),
        DemiJournee::Matin,
        vec![manquant(camara, TypeAbsence::Retard, Some(15))],
    )
    .await;
    rattraper(
        &pool,
        &m,
        m.cm2a,
        date!(2026 - 10 - 26),
        DemiJournee::Matin,
        vec![manquant(diallo, TypeAbsence::Absence, None)],
    )
    .await;

    let e = ecran_suivi(&pool, &m.ctx, &DemandeSuivi::default(), JEUDI)
        .await
        .expect("écran");
    assert_eq!(
        cartes(&e),
        vec![
            ("À traiter", "3"),
            ("Justificatif déposé", "0"),
            ("Au-dessus du seuil", "1"),
            ("Décidées", "0"),
        ]
    );
    assert_eq!(
        e.resume,
        "3 absences à traiter · délai de justification : 7 jours"
    );
    // Une ligne par élève et par jour : la journée de BAH tient en une ligne (D58).
    assert_eq!(e.lignes.len(), 3);
    let l = &e.lignes[1];
    assert_eq!(l.nom_affiche, "BAH Aïssatou");
    assert_eq!(l.quand, "lundi 02/11/2026 · matin et après-midi");
    assert_eq!(l.quoi, "Absence");
    assert_eq!(l.etat, "Non justifiée");
    assert_eq!(l.delai.as_deref(), Some("Encore 4 jours pour justifier"));
    assert!(l.au_dessus_du_seuil && l.peut_justifier && l.peut_deposer && l.peut_refuser);
    assert_eq!(
        l.message.as_deref(),
        Some(
            "Bonjour. BAH Aïssatou était absente le lundi 02/11/2026 (matin et après-midi). Merci de nous en dire la raison, au bureau de l'école ou par le portail. La direction."
        )
    );
    assert_eq!(e.lignes[0].quoi, "Retard de 15 min");
    let vieille = &e.lignes[2];
    assert_eq!(
        vieille.delai.as_deref(),
        Some("Délai dépassé depuis 3 jours")
    );
    // Le directeur peut encore trancher hors délai (D51).
    assert!(vieille.peut_justifier && vieille.pourquoi_pas.is_none());

    // Le surveillant justifie, mais pas hors délai.
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;
    let s = ecran_suivi(&pool, &surveillant, &DemandeSuivi::default(), JEUDI)
        .await
        .expect("écran");
    let vieille = s
        .lignes
        .iter()
        .find(|l| l.inscription == diallo)
        .expect("présent");
    assert!(!vieille.peut_justifier && !vieille.peut_refuser);
    assert_eq!(
        vieille.pourquoi_pas.as_deref(),
        Some("Délai dépassé : seul le directeur peut encore trancher.")
    );
    // Le professeur n'a pas cet écran.
    assert_eq!(
        ecran_suivi(&pool, &m.prof, &DemandeSuivi::default(), JEUDI)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );

    // Filtres : recherche, classe, groupe du seuil.
    let f = ecran_suivi(
        &pool,
        &m.ctx,
        &DemandeSuivi {
            texte: Some("camara".into()),
            ..DemandeSuivi::default()
        },
        JEUDI,
    )
    .await
    .expect("écran");
    assert_eq!(f.lignes.len(), 1);
    let f = ecran_suivi(
        &pool,
        &m.ctx,
        &DemandeSuivi {
            classe: Some(m.cm2b),
            ..DemandeSuivi::default()
        },
        JEUDI,
    )
    .await
    .expect("écran");
    assert_eq!(
        f.vide.as_deref(),
        Some("Aucune absence ne correspond à ces filtres.")
    );
    let f = ecran_suivi(&pool, &m.ctx, &vue(GroupeSuivi::Seuil), JEUDI)
        .await
        .expect("écran");
    assert_eq!(f.lignes.len(), 1);
    assert_eq!(f.lignes[0].inscription, bah);

    // Justifier sans motif : refusé ; avec, toute la journée est justifiée (D50, D58).
    let bah_l = e.lignes[1].clone();
    assert_eq!(
        code(
            decider(
                &pool,
                &m.ctx,
                DemandeSuivi::default(),
                bah_l.absence,
                bah_l.version,
                &demande(
                    StatutAbsence::Justifiee,
                    None,
                    Some(Justificatif::CertificatMedical)
                ),
                JEUDI,
            )
            .await
        ),
        "MOTIF_REQUIS"
    );
    let e = decider(
        &pool,
        &m.ctx,
        DemandeSuivi::default(),
        bah_l.absence,
        bah_l.version,
        &demande(
            StatutAbsence::Justifiee,
            Some("MALADIE"),
            Some(Justificatif::CertificatMedical),
        ),
        JEUDI,
    )
    .await
    .expect("justifiée");
    assert_eq!(e.fait.as_deref(), Some("Absence justifiée."));
    assert_eq!(e.cartes[0].nombre, "2");
    assert_eq!(e.cartes[2].nombre, "0", "BAH n'est plus au-dessus du seuil");
    let statuts = sqlx::query_scalar::<_, String>(
        "SELECT statut FROM absence WHERE inscription_id = $1 ORDER BY demi_journee",
    )
    .bind(bah.0)
    .fetch_all(&pool)
    .await
    .expect("statuts");
    assert_eq!(statuts, vec!["justifiee", "justifiee"]);
    let d = ecran_suivi(&pool, &m.ctx, &vue(GroupeSuivi::Decidees), JEUDI)
        .await
        .expect("écran");
    assert_eq!(d.lignes.len(), 1);
    assert_eq!(
        d.lignes[0].motif.as_deref(),
        Some("Maladie · certificat médical")
    );
    assert!(!d.lignes[0].peut_justifier && d.lignes[0].peut_refuser);
    assert!(d.lignes[0].message.is_none());

    // Le retard de CAMARA : justificatif déposé, puis refusé.
    let c = e
        .lignes
        .iter()
        .find(|l| l.inscription == camara)
        .expect("présent")
        .clone();
    let e = decider(
        &pool,
        &m.ctx,
        DemandeSuivi::default(),
        c.absence,
        c.version,
        &demande(
            StatutAbsence::EnAttente,
            Some("MALADIE"),
            Some(Justificatif::MotTuteur),
        ),
        JEUDI,
    )
    .await
    .expect("déposé");
    assert_eq!(
        e.fait.as_deref(),
        Some("Justificatif noté : il reste à l'accepter ou le refuser.")
    );
    assert_eq!(e.cartes[1].nombre, "1");
    let c = e
        .lignes
        .iter()
        .find(|l| l.inscription == camara)
        .expect("présent")
        .clone();
    assert_eq!(c.etat, "Justificatif déposé");
    assert!(c.peut_justifier && !c.peut_deposer && c.peut_refuser);
    let e = decider(
        &pool,
        &m.ctx,
        DemandeSuivi::default(),
        c.absence,
        c.version,
        &demande(StatutAbsence::Refusee, None, None),
        JEUDI,
    )
    .await
    .expect("refusé");
    assert_eq!(
        e.fait.as_deref(),
        Some("Justificatif refusé : l'absence compte comme non justifiée.")
    );
    assert_eq!(
        cartes(&e),
        vec![
            ("À traiter", "1"),
            ("Justificatif déposé", "0"),
            ("Au-dessus du seuil", "0"),
            ("Décidées", "2"),
        ]
    );

    // Écrire au tuteur de DIALLO.
    let l = e.lignes[0].clone();
    assert_eq!(l.inscription, diallo);
    let e = ecrire(
        &pool,
        &m.ctx,
        DemandeSuivi::default(),
        l.ecrire_a.expect("on peut écrire"),
        l.message.as_deref().expect("présent"),
        JEUDI,
    )
    .await
    .expect("écrit");
    assert!(
        e.fait
            .as_deref()
            .expect("présent")
            .starts_with("Message déposé pour 1 tuteur")
    );
}
