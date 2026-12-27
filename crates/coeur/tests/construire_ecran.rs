//! Phase 10, B21 (D-079) : « Construire l'emploi du temps », étape 1 — les horaires, puis une
//! version de la semaine type : placer, déplacer, fixer, générer (D98 à D104, D-049, D-051).

mod commun;

use coeur::contexte::Contexte;
use coeur::emploi_du_temps::DemandeCreneau;
use coeur::vues::construire::{
    ActionConstruire, DemandeConstruire, EcranConstruire, Etape, JourneeType, Pause, SeancePlacee,
    agir, creneaux_de_la_journee, ecran_construire,
};
use commun::edt::publiee;
use commun::notes::preparer;
use domaine::enums::TypeCreneau;
use sqlx::PgPool;
use time::Date;
use time::macros::{date, time};

const JEUDI: Date = date!(2026 - 11 - 05);

fn journee() -> JourneeType {
    JourneeType {
        jours: vec![1, 2, 3, 4, 5],
        debut: time!(8:00),
        duree: 60,
        nombre: 3,
        pauses: vec![Pause {
            apres: 2,
            duree: 15,
        }],
    }
}

fn seances(e: &EcranConstruire) -> Vec<(usize, &SeancePlacee)> {
    e.semaine
        .rangees
        .iter()
        .flat_map(|r| r.cases.iter().enumerate())
        .flat_map(|(j, c)| c.seances.iter().map(move |s| (j, s)))
        .collect()
}

async fn fait(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeConstruire,
    a: ActionConstruire,
) -> EcranConstruire {
    agir(pool, ctx, vue, &a, JEUDI).await.expect("action")
}

#[test]
fn une_journee_type_donne_tous_ses_creneaux() {
    let v = creneaux_de_la_journee(&journee()).expect("journée");
    let heures: Vec<_> = v
        .iter()
        .map(|c| (c.heure_debut, c.heure_fin, c.type_creneau))
        .collect();
    assert_eq!(
        heures,
        [
            (time!(8:00), time!(9:00), TypeCreneau::Cours),
            (time!(9:00), time!(10:00), TypeCreneau::Cours),
            (time!(10:00), time!(10:15), TypeCreneau::Pause),
            (time!(10:15), time!(11:15), TypeCreneau::Cours),
        ]
    );
    // Sans pause (0, ou après le dernier cours) ; une journée qui passe minuit est refusée.
    let sans = JourneeType {
        pauses: vec![Pause {
            apres: 3,
            duree: 15,
        }],
        ..journee()
    };
    assert_eq!(creneaux_de_la_journee(&sans).expect("sans pause").len(), 3);
    let trop = JourneeType {
        debut: time!(20:00),
        nombre: 5,
        ..journee()
    };
    let refus = creneaux_de_la_journee(&trop).expect_err("minuit");
    assert_eq!(refus.code(), "JOURNEE_INCOHERENTE");

    // Une récréation, puis la pause de midi (D-081), dites dans n'importe quel ordre.
    let deux = JourneeType {
        nombre: 6,
        pauses: vec![
            Pause {
                apres: 4,
                duree: 60,
            },
            Pause {
                apres: 2,
                duree: 15,
            },
        ],
        ..journee()
    };
    let v = creneaux_de_la_journee(&deux).expect("deux pauses");
    let pauses: Vec<_> = v
        .iter()
        .filter(|c| c.type_creneau == TypeCreneau::Pause)
        .map(|c| (c.heure_debut, c.heure_fin, c.libelle.as_deref()))
        .collect();
    assert_eq!(
        pauses,
        [
            (time!(10:00), time!(10:15), None),
            (time!(12:15), time!(13:15), Some("Pause de midi")),
        ]
    );
    assert_eq!(v.last().map(|c| c.heure_fin), Some(time!(15:15)));
    let double = JourneeType {
        pauses: vec![deux.pauses[0], deux.pauses[0]],
        ..deux
    };
    let refus = creneaux_de_la_journee(&double).expect_err("même moment");
    assert_eq!(refus.code(), "JOURNEE_INCOHERENTE");
}

#[sqlx::test(migrations = false)]
async fn des_horaires_a_la_semaine_type(pool: PgPool) {
    let m = preparer(&pool).await;
    let vue = DemandeConstruire::default();

    // Rien encore : l'écran s'ouvre sur les horaires.
    let e = ecran_construire(&pool, &m.ctx, &vue, JEUDI)
        .await
        .expect("écran");
    assert_eq!(e.etape, Etape::Horaires);
    assert_eq!(e.jours.len(), 6, "le dimanche est jour de repos");
    assert_eq!(e.jours[0].court, "Lun");
    assert!(e.horaires.vide.is_some() && !e.etapes[0].faite);
    assert!(e.horaires.sans_commun);
    assert!(!e.horaires.peut_reprendre);

    // Une journée type ; une heure de plus le samedi ; on la retire.
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::CreerHoraires {
            cibles: vec![],
            libelle: String::new(),
            journee: journee(),
        },
    )
    .await;
    assert_eq!(e.fait.as_deref(), Some("Horaires créés."));
    assert!(e.a_regler.is_empty());
    assert_eq!(e.horaires.lignes.len(), 4);
    assert_eq!(e.horaires.lignes[0].heures, "08:00 – 09:00");
    assert_eq!(e.horaires.lignes[2].libelle, "Récréation");
    assert!(e.horaires.lignes[2].pause);
    assert_eq!(e.horaires.lignes[0].jours.iter().flatten().count(), 5);
    let modele = e.horaires.modele.as_ref().expect("modèle");
    assert_eq!(
        modele.pauses,
        journee().pauses,
        "la journée se relit telle quelle"
    );
    let grille = e.horaires.grille.expect("grille");
    let samedi = |debut, fin| ActionConstruire::AjouterHeure {
        grille,
        heure: DemandeCreneau {
            jours: vec![6],
            heure_debut: debut,
            heure_fin: fin,
            type_creneau: TypeCreneau::Cours,
            libelle: None,
        },
    };
    let e = fait(&pool, &m.ctx, &vue, samedi(time!(8:00), time!(9:00))).await;
    let le_samedi = e.horaires.lignes[0].jours[5].expect("samedi");
    let refus = agir(
        &pool,
        &m.ctx,
        &vue,
        &samedi(time!(8:30), time!(9:30)),
        JEUDI,
    )
    .await
    .expect_err("chevauchement");
    assert_eq!(refus.code(), "CRENEAUX_CHEVAUCHES");
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::RetirerHeures {
            creneaux: vec![le_samedi],
        },
    )
    .await;
    assert!(e.horaires.lignes[0].jours[5].is_none());

    // Une version vide : proposée pour lundi prochain ; brouillon modifiable.
    let e = ecran_construire(&pool, &m.ctx, &vue, JEUDI)
        .await
        .expect("écran");
    assert_eq!(e.etape, Etape::Semaine, "les horaires sont là");
    assert_eq!(e.semaine.date_proposee, date!(2026 - 11 - 09));
    assert!(e.semaine.vide.is_some() && e.semaine.depart.is_none());
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::CreerVersion {
            libelle: "Novembre".into(),
            date_debut: date!(2026 - 11 - 09),
            depart: None,
            motif: None,
        },
    )
    .await;
    let s = &e.semaine;
    assert_eq!((s.statut.as_str(), s.modifiable), ("Brouillon", true));
    assert_eq!(s.classes[0].libelle, "CM2 A · 0 h sur 8 h");
    assert_eq!(s.matieres[1].avancement, "0 h sur 4 h");
    assert_eq!(s.matieres[1].reste, "reste 4 h");
    assert_eq!(s.rangees[2].pause.as_deref(), Some("Récréation"));
    let version = s.version.expect("version");

    // Lundi 8 h : une ou deux heures, jamais au-delà de la récréation. On place un bloc de 2 h.
    let huit = &s.rangees[0].cases[0];
    assert!(huit.libre);
    let d: Vec<_> = huit.durees.iter().map(|d| d.libelle.as_str()).collect();
    assert_eq!(d, ["1 h (jusqu'à 09:00)", "2 h (jusqu'à 10:00)"]);
    let maths = |classe: &EcranConstruire| {
        let x = classe
            .semaine
            .matieres
            .iter()
            .find(|x| x.matiere == "Mathématiques");
        x.expect("maths").attribution
    };
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::Placer {
            version,
            attribution: maths(&e),
            creneau: huit.creneau.expect("8 h"),
            creneau_fin: huit.durees[1].creneau_fin,
            salle: None,
        },
    )
    .await;
    assert_eq!(e.semaine.classes[0].libelle, "CM2 A · 2 h sur 8 h");
    let v = seances(&e);
    assert_eq!(v.len(), 2, "le bloc est montré sur ses deux heures");
    assert!(!v[0].1.suite && v[1].1.suite && v[0].1.fixee);
    assert_eq!(v[0].1.quand, "Lundi 08:00 – 10:00");
    let bloc = v[0].1.seance;

    // Déplacer garde la durée : mardi 9 h ne laisse qu'une heure avant la récréation.
    let refus = agir(
        &pool,
        &m.ctx,
        &vue,
        &ActionConstruire::Deplacer {
            seance: bloc,
            creneau: e.semaine.rangees[1].cases[1].creneau.expect("mardi 9 h"),
        },
        JEUDI,
    )
    .await
    .expect_err("trop court");
    assert_eq!(refus.code(), "PAS_ASSEZ_DE_PLACE");
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::Deplacer {
            seance: bloc,
            creneau: e.semaine.rangees[0].cases[1].creneau.expect("mardi 8 h"),
        },
    )
    .await;
    assert_eq!(seances(&e)[0].1.quand, "Mardi 08:00 – 10:00");

    // Un conflit n'empêche pas de placer : il est dit en clair, pour toute la version.
    let francais = e.semaine.matieres[0].attribution;
    let neuf = &e.semaine.rangees[1].cases[1];
    assert!(!neuf.libre && neuf.durees.is_empty());
    let c = neuf.creneau.expect("mardi 9 h");
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::Placer {
            version,
            attribution: francais,
            creneau: c,
            creneau_fin: c,
            salle: None,
        },
    )
    .await;
    let phrase = "Mardi 09:00–10:00 : la classe CM2 A a deux cours en même temps";
    assert_eq!(e.a_regler, [phrase]);
    assert_eq!(e.semaine.conflits, [phrase]);
    assert_eq!(
        e.semaine.etat_conflits,
        "1 conflit à régler avant de publier"
    );
    let gene = seances(&e)
        .into_iter()
        .find(|(_, s)| s.matiere == "Français")
        .expect("français")
        .1;
    assert_eq!(gene.conflits, [phrase]);
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::RetirerSeance {
            seance: gene.seance,
        },
    )
    .await;
    assert!(e.semaine.conflits.is_empty());

    // Générer garde le bloc fixé et complète ; un numéro dépassé est refusé.
    assert!(
        e.semaine
            .avant_generer
            .contains("1 séance fixée reste en place")
    );
    let generer = |numero| ActionConstruire::Generer { version, numero };
    let refus = agir(&pool, &m.ctx, &vue, &generer(e.semaine.numero - 1), JEUDI)
        .await
        .expect_err("dépassé");
    assert_eq!(refus.code(), "MODIFIEE_ENTRE_TEMPS");
    let e = fait(&pool, &m.ctx, &vue, generer(e.semaine.numero)).await;
    assert_eq!(e.fait.as_deref(), Some("6 séances placées."));
    assert!(e.a_regler.is_empty() && e.semaine.conflits.is_empty());
    assert_eq!(e.semaine.classes[0].libelle, "CM2 A · 8 h sur 8 h");
    assert!(e.semaine.matieres.iter().all(|x| x.reste == "complet"));
    assert!(e.semaine.complete && e.etapes[2].faite);
    let v = seances(&e);
    assert!(
        v.iter()
            .any(|(j, s)| *j == 1 && s.seance == bloc && s.fixee)
    );
    assert!(v.iter().any(|(_, s)| !s.fixee));

    // Libérer ; un créneau occupé ne se retire pas ; un brouillon se supprime.
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::Fixer {
            seance: bloc,
            fixee: false,
        },
    )
    .await;
    assert!(seances(&e).iter().all(|(_, s)| !s.fixee));
    let refus = agir(
        &pool,
        &m.ctx,
        &vue,
        &ActionConstruire::RetirerHeures {
            creneaux: e.horaires.lignes[0]
                .jours
                .iter()
                .flatten()
                .copied()
                .collect(),
        },
        JEUDI,
    )
    .await
    .expect_err("occupé");
    assert_eq!(refus.code(), "CRENEAU_UTILISE");
    let e = ecran_construire(&pool, &m.ctx, &vue, JEUDI)
        .await
        .expect("écran");
    assert_eq!(
        e.horaires.lignes[0].jours.iter().flatten().count(),
        5,
        "tous ou aucun"
    );
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::SupprimerVersion {
            version,
            numero: e.semaine.numero,
        },
    )
    .await;
    assert!(e.semaine.versions.is_empty());

    // Un enseignant ne construit pas.
    let refus = ecran_construire(&pool, &m.prof, &vue, JEUDI)
        .await
        .expect_err("prof");
    assert_eq!(refus.code(), "INTERDIT");
}

#[sqlx::test(migrations = false)]
async fn une_semaine_publiee_ne_change_plus(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let vue = DemandeConstruire::default();
    let e = ecran_construire(&pool, &m.ctx, &vue, JEUDI)
        .await
        .expect("écran");
    assert_eq!(
        (e.semaine.statut.as_str(), e.semaine.modifiable),
        ("Publiée", false)
    );
    assert!(e.semaine.figee.is_some());
    let refus = agir(
        &pool,
        &m.ctx,
        &vue,
        &ActionConstruire::RetirerSeance { seance: p.maths_a },
        JEUDI,
    )
    .await
    .expect_err("figée");
    assert_eq!(refus.code(), "VERSION_FIGEE");

    // Partir de la publiée : motif exigé, séances reprises.
    let partir = |motif: Option<&str>| ActionConstruire::CreerVersion {
        libelle: "Suite".into(),
        date_debut: date!(2026 - 11 - 09),
        depart: Some(p.version),
        motif: motif.map(Into::into),
    };
    let refus = agir(&pool, &m.ctx, &vue, &partir(None), JEUDI)
        .await
        .expect_err("motif");
    assert_eq!(refus.code(), "MOTIF_REQUIS");
    let e = fait(&pool, &m.ctx, &vue, partir(Some("Départ d'un enseignant"))).await;
    assert_eq!(
        e.fait.as_deref(),
        Some("Brouillon créé avec 3 séances reprises : les enseignants ne le voient pas.")
    );
    assert!(e.semaine.modifiable);
    assert_eq!(e.etapes[2].detail, "Suite · brouillon");
    assert!(!e.etapes[2].faite, "il manque des heures");
    assert_eq!(e.semaine.nom_propose, "Semaine type n° 3");
    assert_eq!(e.semaine.versions.len(), 2);

    // Des horaires propres au primaire, l'après-midi : le brouillon suit (le premier cours reste
    // le premier cours), la semaine publiée garde ses heures et c'est dit (D-080).
    let cycle = e.horaires.cibles[0].choix[0].cible.clone();
    let e = fait(
        &pool,
        &m.ctx,
        &vue,
        ActionConstruire::CreerHoraires {
            cibles: vec![cycle],
            libelle: String::new(),
            journee: JourneeType {
                debut: time!(14:00),
                ..journee()
            },
        },
    )
    .await;
    assert_eq!(e.a_regler.len(), 2);
    assert!(e.a_regler[0].starts_with("3 séances du brouillon passent aux nouvelles heures"));
    assert!(e.a_regler[1].starts_with("La semaine publiée garde ses anciennes heures"));
    assert_eq!(e.horaires.grilles[1].libelle, e.horaires.grilles[1].pour);
    assert_eq!(e.horaires.grilles[0].pour, "toutes les autres classes");
    assert_eq!(seances(&e)[0].1.quand, "Lundi 14:00 – 15:00");
    assert!(e.semaine.remarques.is_empty(), "{:?}", e.semaine.remarques);
    assert_eq!(seances(&e).len(), 2, "maths et français de CM2 A");
}
