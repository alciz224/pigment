//! Phase 10, B23 (D-082) : « Indisponibilités », pour l'enseignant et pour la direction, et ce
//! qu'elles changent dans « Aujourd'hui » et « Changements du jour » (D103, D144).

mod commun;

use coeur::accueil::aujourdhui;
use coeur::contexte::Contexte;
use coeur::emploi_du_temps::enseignants::{DemandeIndisponibilite, declarer_indisponibilite};
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::emploi_du_temps::seances::conflits;
use coeur::emploi_du_temps::{DemandeVersion, creer_version};
use coeur::vues::changements::{DemandeChangements, ecran_changements};
use coeur::vues::indisponibilites::{
    Declarer, DemandeIndisponibilites, EcranIndisponibilites, GroupeIndisponibilite, MomentDuJour,
    declarer, ecran_indisponibilites, retirer,
};
use commun::edt::{place, publiee};
use commun::notes::{Monde, code, enseignant, preparer};
use commun::{compter, membre};
use sqlx::PgPool;
use time::Date;
use time::macros::{date, time};

/// Un jeudi ; la semaine publiée a ses trois cours le lundi.
const JEUDI: Date = date!(2026 - 11 - 05);
const LUNDI_9: Date = date!(2026 - 11 - 09);

fn le_matin(jours: &[i16]) -> Declarer {
    Declarer {
        enseignant: None,
        jours: jours.to_vec(),
        moment: MomentDuJour::Matin,
        heure_debut: None,
        heure_fin: None,
        date_debut: None,
        date_fin: None,
        commentaire: None,
    }
}

async fn voir(
    pool: &PgPool,
    ctx: &Contexte,
    groupe: Option<GroupeIndisponibilite>,
) -> EcranIndisponibilites {
    let d = DemandeIndisponibilites {
        groupe,
        ..Default::default()
    };
    ecran_indisponibilites(pool, ctx, &d, JEUDI)
        .await
        .expect("écran")
}

async fn noter(pool: &PgPool, ctx: &Contexte, d: &Declarer) -> EcranIndisponibilites {
    declarer(pool, ctx, &DemandeIndisponibilites::default(), d, JEUDI)
        .await
        .expect("noter")
}

/// Le nombre de la carte « Enseignants indisponibles », ou rien.
async fn carte(pool: &PgPool, ctx: &Contexte) -> Option<i64> {
    aujourdhui(pool, ctx, JEUDI)
        .await
        .expect("aujourd'hui")
        .cartes
        .into_iter()
        .find(|c| c.code == "edt_genes")
        .map(|c| c.nombre)
}

async fn annuler(pool: &PgPool, m: &Monde, seance: domaine::id::SeanceId, date: Date) {
    modifier_seance(
        pool,
        &m.ctx,
        &DemandeModification {
            seance,
            date,
            changement: Changement::Annulation,
            motif: "Enseignant indisponible".into(),
            absence: None,
        },
    )
    .await
    .expect("annuler");
}

#[sqlx::test(migrations = false)]
async fn l_enseignant_declare_et_la_direction_regle(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let e = voir(&pool, &m.prof, None).await;
    assert!(!e.direction && e.cartes.is_empty() && e.enseignants.is_empty());
    assert!(e.vide.is_some());
    assert_eq!(e.jours[0].libelle, "Lundi");
    assert_eq!(carte(&pool, &m.ctx).await, None);

    // Un seul lundi matin : deux cours de Sylla tombent à ces heures.
    let mut d = le_matin(&[1]);
    d.date_debut = Some(date!(2026 - 11 - 06));
    d.date_fin = Some(date!(2026 - 11 - 12));
    let e = noter(&pool, &m.prof, &d).await;
    assert_eq!(e.fait.as_deref(), Some("C'est noté."));
    assert!(
        e.a_savoir
            .as_deref()
            .is_some_and(|t| t.starts_with("2 cours") && t.contains("la direction le voit"))
    );
    let l = &e.blocs[0].lignes[0];
    assert_eq!((l.jour.as_str(), l.heures.as_str()), ("Lundi", "le matin"));
    // Les dates se calent sur le jour : le seul lundi de la période.
    assert_eq!(l.periode, "Le 09/11/2026 seulement");
    assert_eq!(l.genes.len(), 2);
    assert_eq!(l.a_regler_le, None, "l'enseignant ne règle pas");

    // La direction : la carte du jour, puis « À régler » d'office.
    assert_eq!(carte(&pool, &m.ctx).await, Some(2));
    assert_eq!(carte(&pool, &m.prof).await, None);
    let e = voir(&pool, &m.ctx, None).await;
    assert!(e.direction);
    assert_eq!(e.cartes[0].nombre, "1");
    assert!(e.cartes[0].actif);
    let l = &e.blocs[0].lignes[0];
    assert_eq!(e.blocs[0].nom, "Sylla Fanta");
    assert_eq!(l.a_regler_le, Some(LUNDI_9));
    assert_eq!(l.conseil, None);
    assert_eq!(
        l.genes[0],
        "Mathématiques · CM2 A, 08:00 – 09:00 : le lundi 09/11/2026"
    );

    // Ces cours sont « à décider » ce lundi-là, et pas le suivant.
    let jour = |date| DemandeChangements {
        date: Some(date),
        ..Default::default()
    };
    let c = ecran_changements(&pool, &m.ctx, &jour(LUNDI_9), JEUDI)
        .await
        .expect("changements");
    assert_eq!(c.lignes.len(), 2);
    assert_eq!(
        c.lignes[0].alerte.as_deref(),
        Some("Sylla Fanta est indisponible ce matin : à décider")
    );
    assert!(c.lignes[0].peut_changer && c.lignes[0].absence.is_none());
    let c = ecran_changements(&pool, &m.ctx, &jour(date!(2026 - 11 - 16)), JEUDI)
        .await
        .expect("changements");
    assert!(c.lignes.is_empty());

    // Réglés un à un : la carte descend, puis disparaît.
    annuler(&pool, &m, p.maths_a, LUNDI_9).await;
    assert_eq!(carte(&pool, &m.ctx).await, Some(1));
    annuler(&pool, &m, p.maths_b, LUNDI_9).await;
    assert_eq!(carte(&pool, &m.ctx).await, None);
    let e = voir(&pool, &m.ctx, None).await;
    assert!(e.cartes[1].actif, "plus rien à régler : celles en cours");
    assert_eq!(e.blocs[0].lignes[0].genes.len(), 0);
}

#[sqlx::test(migrations = false)]
async fn toute_l_annee_deja_note_et_retirer(pool: PgPool) {
    let m = preparer(&pool).await;
    publiee(&pool, &m).await;
    let mut d = le_matin(&[1, 2]);
    d.enseignant = Some(m.fiche_prof);
    let e = noter(&pool, &m.ctx, &d).await;
    assert_eq!(e.blocs[0].lignes.len(), 2);
    let l = &e.blocs[0].lignes[0];
    assert_eq!(l.periode, "Toute l'année");
    assert!(l.genes[0].contains("fois dès le lundi 09/11/2026"));
    assert!(l.conseil.is_some(), "chaque semaine : une nouvelle semaine");
    // Le compte des dates : tous les lundis de l'année qui restent, sauf les jours sans cours.
    let lundis = compter(
        &pool,
        &format!(
            "SELECT count(*) FROM annee_scolaire y, generate_series(date '2026-11-05', y.date_fin, '1 day') j
              WHERE y.id = '{}' AND extract(isodow FROM j) = 1
                AND pas_de_cours('{}', j::date, 'matin') IS NULL",
            m.annee.0, m.cm2a.0
        ),
    )
    .await;
    assert!(
        l.genes[0].contains(&format!(": {lundis} fois")),
        "{:?}",
        l.genes
    );

    // Déjà couvert : rien de plus, et on le dit ; un jour de plus s'ajoute seul.
    d.moment = MomentDuJour::Heures;
    d.heure_debut = Some(time!(8:00));
    d.heure_fin = Some(time!(9:00));
    let e = noter(&pool, &m.ctx, &d).await;
    assert_eq!(
        e.fait.as_deref(),
        Some("C'était déjà noté : rien n'a changé.")
    );
    d.jours = vec![2, 3, 3];
    let e = noter(&pool, &m.ctx, &d).await;
    assert_eq!(
        e.fait.as_deref(),
        Some("C'est noté. Déjà noté avant : mardi.")
    );
    assert_eq!(e.blocs[0].lignes.len(), 3);
    assert_eq!(e.blocs[0].lignes[2].heures, "08:00 – 09:00");
    // Deux envois en même temps n'en font qu'une.
    for jour in [4, 5] {
        let mut d = le_matin(&[jour]);
        d.enseignant = Some(m.fiche_prof);
        let vue = DemandeIndisponibilites::default();
        let la_sienne = le_matin(&[jour]);
        let (a, b) = tokio::join!(
            declarer(&pool, &m.ctx, &vue, &d, JEUDI),
            declarer(&pool, &m.prof, &vue, &la_sienne, JEUDI)
        );
        a.expect("a");
        b.expect("b");
        assert_eq!(
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM indisponibilite_enseignant WHERE jour = {jour} AND deleted_at IS NULL"
                )
            )
            .await,
            1
        );
    }
    // Retirer : tracé, et plus rien à régler.
    let e = voir(&pool, &m.ctx, None).await;
    let id = e.blocs[0].lignes[0].id;
    let e = retirer(
        &pool,
        &m.ctx,
        &DemandeIndisponibilites::default(),
        id,
        JEUDI,
    )
    .await
    .expect("retirer");
    assert_eq!(e.cartes[0].nombre, "0");
    assert_eq!(carte(&pool, &m.ctx).await, None);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM indisponibilite_enseignant WHERE deleted_at IS NOT NULL"
        )
        .await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn chacun_les_siennes_et_les_refus(pool: PgPool) {
    let m = preparer(&pool).await;
    publiee(&pool, &m).await;
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let mut d = le_matin(&[3]);
    d.enseignant = Some(kaba);
    let vue = DemandeIndisponibilites::default();
    assert_eq!(
        code(declarer(&pool, &m.prof, &vue, &d, JEUDI).await),
        "INTERDIT"
    );
    noter(&pool, &m.ctx, &d).await;
    assert!(voir(&pool, &m.prof, None).await.blocs.is_empty());
    // Même s'il peut consulter tout l'emploi du temps : l'écran ne lui montre que les siennes.
    coeur::acces::ajuster_permission(
        &pool,
        &m.ctx,
        "enseignant",
        "emploi_du_temps.consulter",
        true,
    )
    .await
    .expect("accorder");
    assert!(voir(&pool, &m.prof, None).await.blocs.is_empty());
    let e = ecran_indisponibilites(
        &pool,
        &m.ctx,
        &DemandeIndisponibilites {
            texte: Some("kàba".into()),
            ..Default::default()
        },
        JEUDI,
    )
    .await
    .expect("recherche");
    assert_eq!((e.blocs.len(), e.filtre), (1, true));

    // La direction sans fiche doit choisir ; les heures, les dates et le jour sont vérifiés.
    let refus = async |d: Declarer| code(declarer(&pool, &m.ctx, &vue, &d, JEUDI).await);
    assert_eq!(refus(le_matin(&[1])).await, "ENSEIGNANT_REQUIS");
    let de_kaba = |jours: &[i16]| Declarer {
        enseignant: Some(kaba),
        ..le_matin(jours)
    };
    assert_eq!(refus(de_kaba(&[])).await, "JOUR_INVALIDE");
    assert_eq!(
        refus(Declarer {
            moment: MomentDuJour::Heures,
            ..de_kaba(&[1])
        })
        .await,
        "HEURES_REQUISES"
    );
    let dates = |a, b| Declarer {
        date_debut: Some(a),
        date_fin: Some(b),
        ..de_kaba(&[1])
    };
    assert_eq!(
        refus(dates(date!(2026 - 11 - 10), date!(2026 - 11 - 13))).await,
        "DATES_SANS_CE_JOUR"
    );
    assert_eq!(
        refus(dates(date!(2026 - 11 - 20), date!(2026 - 11 - 13))).await,
        "DATES_INCOHERENTES"
    );
    assert_eq!(
        refus(dates(date!(2030 - 01 - 01), date!(2030 - 02 - 01))).await,
        "DATES_HORS_ANNEE"
    );
    sqlx::query("UPDATE enseignant SET actif = false WHERE id = $1")
        .bind(kaba.0)
        .execute(&pool)
        .await
        .expect("parti");
    assert_eq!(refus(de_kaba(&[5])).await, "ENSEIGNANT_INACTIF");
    // Un compte d'enseignant sans fiche est renvoyé à la direction ; un comptable est refusé.
    let sans_fiche = membre(&pool, &m.ctx, "622000777", "enseignant").await;
    assert!(voir(&pool, &sans_fiche, None).await.bloque.is_some());
    let caisse = membre(&pool, &m.ctx, "622000778", "comptable").await;
    assert_eq!(
        code(ecran_indisponibilites(&pool, &caisse, &vue, JEUDI).await),
        "INTERDIT"
    );
}

/// « Le lundi, jusqu'au mercredi 11 » ne gêne pas une semaine qui commence le mardi 10.
#[sqlx::test(migrations = false)]
async fn une_periode_finie_ne_bloque_pas_la_semaine_suivante(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let mut d = DemandeIndisponibilite {
        annee: m.annee,
        enseignant: None,
        jours: vec![1],
        heure_debut: time!(8:00),
        heure_fin: time!(9:00),
        date_debut: None,
        date_fin: Some(date!(2026 - 11 - 11)),
        commentaire: None,
    };
    declarer_indisponibilite(&pool, &m.prof, &d)
        .await
        .expect("déclarer");
    let v = creer_version(
        &pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Suite".into(),
            date_debut: date!(2026 - 11 - 10),
            copier_de: Some(p.version),
            motif: Some("Suite".into()),
        },
    )
    .await
    .expect("suite")
    .id;
    let c = conflits(&pool, &m.ctx, v).await.expect("conflits");
    assert!(c.bloquants.is_empty(), "{:?}", c.bloquants);
    // Une semaine plus tard, elle gêne bien.
    d.date_fin = Some(date!(2026 - 11 - 18));
    declarer_indisponibilite(&pool, &m.prof, &d)
        .await
        .expect("prolonger");
    let c = conflits(&pool, &m.ctx, v).await.expect("conflits");
    assert_eq!(c.bloquants.len(), 1);
}

/// Le remplaçant noté avant de se dire indisponible est signalé lui aussi.
#[sqlx::test(migrations = false)]
async fn un_remplacant_et_un_cours_deplace_sont_signales(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let change = async |seance, changement| {
        modifier_seance(
            &pool,
            &m.ctx,
            &DemandeModification {
                seance,
                date: LUNDI_9,
                changement,
                motif: "Essai".into(),
                absence: None,
            },
        )
        .await
        .expect("changer")
    };
    change(
        p.francais_a,
        Changement::Remplacement {
            enseignant: kaba,
            activite: Some("Étude surveillée".into()),
        },
    )
    .await;
    let mardi = place(&pool, 2, "08:00").await;
    change(
        p.maths_a,
        Changement::Deplacement {
            nouvelle_date: date!(2026 - 11 - 10),
            creneau_debut: mardi.creneau_debut,
            creneau_fin: None,
            salle: None,
        },
    )
    .await;
    let mut d = le_matin(&[1]);
    d.enseignant = Some(kaba);
    let e = noter(&pool, &m.ctx, &d).await;
    assert_eq!(
        e.blocs[0].lignes[0].genes,
        ["Français · CM2 A, 09:00 – 10:00 : le lundi 09/11/2026"]
    );
    let e = noter(&pool, &m.prof, &le_matin(&[2])).await;
    assert_eq!(
        e.blocs[0].lignes[0].genes,
        ["Mathématiques · CM2 A, 08:00 – 09:00 : le mardi 10/11/2026"]
    );
}
