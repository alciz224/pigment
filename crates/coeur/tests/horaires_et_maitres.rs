//! D-080 : des horaires partagés par des cycles, des niveaux ou des classes ; une classe
//! confiée à un maître, avec des enseignants spécialisés pour certaines matières.

mod commun;

use coeur::annee::classes::{
    DemandeConfier, ModificationClasse, attribuer, confier_classe, modifier_classe,
    organiser_par_matiere,
};
use coeur::annee::lecture::programme_de_la_classe_vue;
use coeur::emploi_du_temps::seances::{
    NatureAlerte, Place, conflits, deplacer_seance, placer_seance,
};
use coeur::emploi_du_temps::{
    CibleGrille, DemandeCreneau, DemandeGrille, DemandeVersion, NouvelleVersion, changer_cibles,
    creer_grille, creer_version, retirer_grille,
};
use coeur::vues::construire::{
    ActionConstruire, DemandeConstruire, Etape, JourneeType, agir, creneaux_de_la_journee,
    ecran_construire,
};
use commun::compter;
use commun::edt::{Publiee, le_creneau, publiee};
use commun::notes::{Monde, code, enseignant, preparer};
use domaine::id::{
    ClasseId, CreneauId, EnseignantId, GrilleHoraireId, ProgrammeId, VersionEmploiDuTempsId,
};
use sqlx::PgPool;
use time::Time;
use time::macros::{date, time};
use uuid::Uuid;

fn niveau() -> CibleGrille {
    CibleGrille::Niveau { code: "CM2".into() }
}

fn la_classe(classe: ClasseId) -> CibleGrille {
    CibleGrille::Classe { classe }
}

/// Trois cours d'une heure du lundi au vendredi, un quart d'heure de récréation.
async fn horaires(
    pool: &PgPool,
    m: &Monde,
    libelle: &str,
    cibles: Vec<CibleGrille>,
    debut: Time,
    pause_apres: i32,
) -> coeur::emploi_du_temps::NouvelleGrille {
    let creneaux: Vec<DemandeCreneau> = creneaux_de_la_journee(&JourneeType {
        jours: vec![1, 2, 3, 4, 5],
        debut,
        duree: 60,
        nombre: 3,
        pause_apres,
        duree_pause: 15,
    })
    .expect("journée");
    creer_grille(
        pool,
        &m.ctx,
        &DemandeGrille {
            annee: m.annee,
            cibles,
            libelle: libelle.into(),
            creneaux,
        },
    )
    .await
    .expect("horaires")
}

async fn grille_de(pool: &PgPool, classe: ClasseId) -> Option<GrilleHoraireId> {
    sqlx::query_scalar::<_, Option<Uuid>>("SELECT edt_grille_de($1)")
        .bind(classe.0)
        .fetch_one(pool)
        .await
        .expect("grille")
        .map(GrilleHoraireId)
}

async fn partir_de(pool: &PgPool, m: &Monde, p: &Publiee, libelle: &str) -> NouvelleVersion {
    creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: libelle.into(),
            date_debut: date!(2026 - 11 - 09),
            copier_de: Some(p.version),
            motif: Some("Nouveaux horaires".into()),
        },
    )
    .await
    .expect("version")
}

/// Les heures de début des séances d'une classe dans une version.
async fn debuts(pool: &PgPool, v: VersionEmploiDuTempsId, classe: ClasseId) -> Vec<Time> {
    sqlx::query_scalar(
        "SELECT heure_debut FROM seance WHERE version_id = $1 AND classe_id = $2
            AND deleted_at IS NULL ORDER BY heure_debut",
    )
    .bind(v.0)
    .bind(classe.0)
    .fetch_all(pool)
    .await
    .expect("séances")
}

#[sqlx::test(migrations = false)]
async fn le_plus_precis_l_emporte(pool: PgPool) {
    let m = preparer(&pool).await;
    assert_eq!(grille_de(&pool, m.cm2a).await, None);
    let ecole = horaires(&pool, &m, "École", vec![], time!(8:00), 2)
        .await
        .id;
    let cycle = CibleGrille::Cycle {
        code: "PRIMAIRE".into(),
    };
    assert_eq!(grille_de(&pool, m.cm2a).await, Some(ecole));
    let primaire = horaires(&pool, &m, "Primaire", vec![cycle.clone()], time!(8:00), 1)
        .await
        .id;
    assert_eq!(grille_de(&pool, m.cm2a).await, Some(primaire));
    let cm2 = horaires(&pool, &m, "CM2", vec![niveau()], time!(7:30), 2)
        .await
        .id;
    assert_eq!(grille_de(&pool, m.cm2b).await, Some(cm2));
    // La classe avant son niveau ; l'autre classe ne bouge pas.
    let soir = horaires(
        &pool,
        &m,
        "Après-midi",
        vec![la_classe(m.cm2b)],
        time!(13:00),
        2,
    )
    .await
    .id;
    assert_eq!(grille_de(&pool, m.cm2b).await, Some(soir));
    assert_eq!(grille_de(&pool, m.cm2a).await, Some(cm2));

    // Un horaire se partage ; ce qui en suivait un autre le quitte.
    changer_cibles(&pool, &m.ctx, soir, &[la_classe(m.cm2a), la_classe(m.cm2b)])
        .await
        .expect("partager");
    assert_eq!(grille_de(&pool, m.cm2a).await, Some(soir));
    changer_cibles(&pool, &m.ctx, cm2, &[la_classe(m.cm2a)])
        .await
        .expect("reprendre");
    assert_eq!(grille_de(&pool, m.cm2a).await, Some(cm2));
    assert_eq!(grille_de(&pool, m.cm2b).await, Some(soir), "elle reste");
    // Retiré : la classe revient au suivant, ici le cycle (le niveau n'a plus d'horaire).
    retirer_grille(&pool, &m.ctx, soir).await.expect("retirer");
    assert_eq!(grille_de(&pool, m.cm2b).await, Some(primaire));

    // L'horaire de l'école n'a pas de liste, et ne se retire pas ; un enseignant ne gère rien.
    let r = changer_cibles(&pool, &m.ctx, ecole, &[niveau()]).await;
    assert_eq!(code(r), "HORAIRE_DE_L_ECOLE");
    assert_eq!(
        code(retirer_grille(&pool, &m.ctx, ecole).await),
        "HORAIRE_DE_L_ECOLE"
    );
    let r = changer_cibles(&pool, &m.prof, cm2, &[niveau()]).await;
    assert_eq!(code(r), "INTERDIT");
    // Une cible inconnue : rien n'est écrit, la liste d'avant reste.
    let inconnue = CibleGrille::Niveau { code: "XX".into() };
    let r = changer_cibles(&pool, &m.ctx, cm2, &[inconnue]).await;
    assert_eq!(code(r), "NIVEAU_INCONNU");
    assert_eq!(grille_de(&pool, m.cm2a).await, Some(cm2));
}

/// La récréation d'une classe change (après un cours, plus après deux) : le brouillon suit, le
/// premier cours reste le premier ; la semaine publiée ne bouge pas ; en repartir donne les
/// nouvelles heures ; un bloc que la récréation couperait est dit.
#[sqlx::test(migrations = false)]
async fn une_recreation_a_une_autre_heure(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let brouillon = partir_de(&pool, &m, &p, "Brouillon").await;
    // Mardi, un bloc de deux heures de maths en CM2 B, de 8 h à 10 h.
    let bloc = placer_seance(
        &pool,
        &m.ctx,
        brouillon.id,
        p.attribution_maths_b,
        &Place {
            jour: 2,
            creneau_debut: le_creneau(&pool, 2, "08:00").await,
            creneau_fin: Some(le_creneau(&pool, 2, "09:00").await),
            salle: None,
        },
    )
    .await
    .expect("bloc")
    .seance;

    let g = horaires(
        &pool,
        &m,
        "Petites",
        vec![la_classe(m.cm2b)],
        time!(8:00),
        1,
    )
    .await;
    // CM2 B : maths du lundi au 3e cours, 10 h 15 dans les deux horaires ; le bloc est coupé.
    assert_eq!((g.suite.deplacees, g.suite.sans_place), (1, 1));
    assert_eq!(g.suite.publiees, 1, "la publiée garde ses heures");
    let analyse = conflits(&pool, &m.ctx, brouillon.id)
        .await
        .expect("analyse");
    let hors: Vec<_> = analyse
        .alertes
        .iter()
        .filter(|a| a.nature == NatureAlerte::Horaires)
        .map(|a| (a.seance, a.libelle.as_str()))
        .collect();
    assert_eq!(
        hors,
        [(
            Some(bloc),
            "CM2 B — Mathématiques : mardi 08:00–10:00 n'est plus dans les horaires de la classe"
        )]
    );
    // Le bloc se replace à la main, aux nouvelles heures (9 h 15 et 10 h 15).
    let nouveau = |debut: &'static str| {
        let pool = pool.clone();
        async move {
            CreneauId(
                sqlx::query_scalar(
                    "SELECT id FROM creneau WHERE grille_id = $1 AND jour = 2 AND heure_debut = $2::time",
                )
                .bind(g.id.0)
                .bind(debut)
                .fetch_one(&pool)
                .await
                .expect("créneau"),
            )
        }
    };
    let place = Place {
        jour: 2,
        creneau_debut: nouveau("09:15").await,
        creneau_fin: Some(nouveau("10:15").await),
        salle: None,
    };
    deplacer_seance(&pool, &m.ctx, bloc, &place)
        .await
        .expect("replacer");
    assert_eq!(
        debuts(&pool, brouillon.id, m.cm2b).await,
        [time!(9:15), time!(10:15)]
    );

    // CM2 A passe à l'après-midi : 8 h → 13 h, 9 h → 14 h.
    let g = horaires(
        &pool,
        &m,
        "Après-midi",
        vec![la_classe(m.cm2a)],
        time!(13:00),
        2,
    )
    .await;
    assert_eq!((g.suite.deplacees, g.suite.sans_place), (2, 0));
    assert_eq!(
        debuts(&pool, brouillon.id, m.cm2a).await,
        [time!(13:00), time!(14:00)]
    );
    assert_eq!(
        debuts(&pool, p.version, m.cm2a).await,
        [time!(8:00), time!(9:00)],
        "publiée : figée"
    );
    // Repartir de la publiée, dont les horaires ne sont plus ceux des classes : rien ne bloque,
    // chaque séance prend la nouvelle heure de son rang.
    let suite = partir_de(&pool, &m, &p, "Suite").await;
    assert_eq!((suite.seances_copiees, suite.seances_sans_horaire), (3, 0));
    assert_eq!(
        debuts(&pool, suite.id, m.cm2a).await,
        [time!(13:00), time!(14:00)]
    );
    // Une journée de deux cours : le troisième n'a pas d'équivalent, il est compté.
    let creneaux = creneaux_de_la_journee(&JourneeType {
        jours: vec![1],
        debut: time!(8:00),
        duree: 60,
        nombre: 2,
        pause_apres: 0,
        duree_pause: 0,
    })
    .expect("journée courte");
    creer_grille(
        &pool,
        &m.ctx,
        &DemandeGrille {
            annee: m.annee,
            cibles: vec![la_classe(m.cm2b)],
            libelle: "Courte".into(),
            creneaux,
        },
    )
    .await
    .expect("courte");
    let courte = partir_de(&pool, &m, &p, "Courte").await;
    assert_eq!(
        (courte.seances_copiees, courte.seances_sans_horaire),
        (2, 1)
    );
}

async fn confier(
    pool: &PgPool,
    m: &Monde,
    classe: ClasseId,
    maitre: EnseignantId,
    malgre: bool,
) -> Result<coeur::annee::classes::ClasseConfiee, coeur::Erreur> {
    let version = compter(
        pool,
        &format!("SELECT version FROM classe WHERE id = '{}'", classe.0),
    )
    .await;
    confier_classe(
        pool,
        &m.ctx,
        &DemandeConfier {
            classe,
            version,
            maitre,
            malgre_autre_classe: malgre,
        },
    )
    .await
}

/// « Matière → enseignant » de la classe, et s'il est spécialiste.
async fn qui(pool: &PgPool, m: &Monde, classe: ClasseId) -> Vec<(String, Option<Uuid>, bool)> {
    programme_de_la_classe_vue(pool, &m.ctx, classe)
        .await
        .expect("programme")
        .matieres
        .into_iter()
        .map(|x| (x.matiere, x.enseignant.map(|e| e.0), x.specialiste))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn une_classe_confiee_a_un_maitre(pool: PgPool) {
    let m = preparer(&pool).await;
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let anglais = enseignant(&pool, &m.ctx, "Smith", None).await;
    let fr = ProgrammeId(
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.francais.0)
            .fetch_one(&pool)
            .await
            .expect("français"),
    );
    // CM2 B n'a personne : Kaba prend tout, et devient le titulaire.
    let c = confier(&pool, &m, m.cm2b, kaba, false)
        .await
        .expect("confier");
    assert_eq!((c.confiees, c.gardees), (2, 0));
    assert_eq!(
        qui(&pool, &m, m.cm2b).await,
        [
            ("FR".into(), Some(kaba.0), false),
            ("MATH".into(), Some(kaba.0), false)
        ]
    );
    // Un spécialiste prend une matière ; changer de maître la lui laisse.
    attribuer(&pool, &m.ctx, m.cm2b, fr, anglais)
        .await
        .expect("spécialiste");
    assert!(qui(&pool, &m, m.cm2b).await[0].2);
    let bah = enseignant(&pool, &m.ctx, "Bah", None).await;
    let c = confier(&pool, &m, m.cm2b, bah, false)
        .await
        .expect("changer");
    assert_eq!((c.confiees, c.gardees), (1, 1));
    assert_eq!(
        qui(&pool, &m, m.cm2b).await,
        [
            ("FR".into(), Some(anglais.0), true),
            ("MATH".into(), Some(bah.0), false)
        ]
    );
    // Un maître n'a qu'une classe, sauf si on le confirme ; un numéro dépassé est refusé.
    let r = confier(&pool, &m, m.cm2a, bah, false).await;
    assert_eq!(code(r), "MAITRE_AUTRE_CLASSE");
    let vieux = DemandeConfier {
        classe: m.cm2a,
        version: 99,
        maitre: bah,
        malgre_autre_classe: true,
    };
    assert_eq!(
        code(confier_classe(&pool, &m.ctx, &vieux).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(confier_classe(&pool, &m.prof, &vieux).await),
        "INTERDIT"
    );
    // CM2 A avait un enseignant par matière : personne n'est écarté sans le dire.
    let c = confier(&pool, &m, m.cm2a, bah, true).await.expect("malgré");
    assert_eq!((c.confiees, c.gardees), (0, 2));

    // Le titulaire d'une classe confiée ne change pas par la fiche ; « par matière », si.
    let fiche = ModificationClasse {
        nom: "CM2 B".into(),
        salle: None,
        titulaire: Some(kaba),
    };
    let v = |pool: PgPool| async move {
        compter(&pool, "SELECT version FROM classe WHERE nom = 'CM2 B'").await
    };
    let r = modifier_classe(&pool, &m.ctx, m.cm2b, v(pool.clone()).await, &fiche).await;
    assert_eq!(code(r), "CLASSE_CONFIEE");
    organiser_par_matiere(&pool, &m.ctx, m.cm2b, v(pool.clone()).await)
        .await
        .expect("par matière");
    modifier_classe(&pool, &m.ctx, m.cm2b, v(pool.clone()).await, &fiche)
        .await
        .expect("titulaire");
    assert_eq!(
        qui(&pool, &m, m.cm2b).await[1].1,
        Some(bah.0),
        "rien d'autre"
    );
}

/// Deux classes confiées en même temps au même maître : une seule passe.
#[sqlx::test(migrations = false)]
async fn deux_classes_a_la_fois_pour_un_maitre(pool: PgPool) {
    let m = preparer(&pool).await;
    for i in 0..5 {
        let qui = enseignant(&pool, &m.ctx, &format!("Maître{i}"), None).await;
        let (a, b) = tokio::join!(
            confier(&pool, &m, m.cm2a, qui, false),
            confier(&pool, &m, m.cm2b, qui, false)
        );
        let reussis = [&a, &b].iter().filter(|r| r.is_ok()).count();
        assert_eq!(reussis, 1, "{a:?} {b:?}");
        let r = if a.is_err() { a } else { b };
        assert_eq!(code(r), "MAITRE_AUTRE_CLASSE");
    }
}

/// Changer d'enseignant : les séances du brouillon suivent ; la semaine publiée est signalée.
#[sqlx::test(migrations = false)]
async fn les_seances_suivent_le_nouvel_enseignant(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let brouillon = partir_de(&pool, &m, &p, "Brouillon").await.id;
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let c = confier(&pool, &m, m.cm2b, kaba, false)
        .await
        .expect("confier");
    assert!(!c.semaine_a_refaire, "les maths de CM2 B sont à Sylla");
    assert_eq!((c.confiees, c.gardees), (1, 1));
    let maths_b = ProgrammeId(
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(p.attribution_maths_b.0)
            .fetch_one(&pool)
            .await
            .expect("maths"),
    );
    attribuer(&pool, &m.ctx, m.cm2b, maths_b, kaba)
        .await
        .expect("maths au maître");
    let enseignant_de = |v: VersionEmploiDuTempsId| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT enseignant_id FROM seance WHERE version_id = $1 AND attribution_id = $2",
            )
            .bind(v.0)
            .bind(p.attribution_maths_b.0)
            .fetch_one(&pool)
            .await
            .expect("séance")
        }
    };
    assert_eq!(enseignant_de(brouillon).await, kaba.0);
    assert_eq!(enseignant_de(p.version).await, m.fiche_prof.0, "figée");
    let c = confier(&pool, &m, m.cm2b, kaba, false)
        .await
        .expect("refaire");
    assert_eq!((c.confiees, c.gardees), (2, 0));
    assert!(c.semaine_a_refaire);
}

#[sqlx::test(migrations = false)]
async fn l_ecran_montre_qui_suit_et_qui_enseigne(pool: PgPool) {
    let m = preparer(&pool).await;
    publiee(&pool, &m).await;
    let le = date!(2026 - 11 - 05);
    let vue = DemandeConstruire {
        classe: Some(m.cm2b),
        ..Default::default()
    };
    let e = ecran_construire(&pool, &m.ctx, &vue, le)
        .await
        .expect("écran");
    let titres: Vec<_> = e.etapes.iter().map(|x| x.titre).collect();
    assert_eq!(titres, ["Horaires", "Enseignants", "Semaine type"]);
    assert_eq!(e.etapes[1].detail, "1 matière sans enseignant");
    assert_eq!(e.horaires.grilles[0].pour, "toutes les classes");
    let groupes: Vec<_> = e
        .horaires
        .cibles
        .iter()
        .map(|g| (g.titre, g.choix.len()))
        .collect();
    assert_eq!(groupes, [("Cycles", 1), ("Niveaux", 1), ("Classes", 2)]);
    // La journée montrée sert de départ : on n'en change que la récréation.
    let j = e.horaires.modele.clone().expect("modèle");
    assert_eq!(
        (j.debut, j.duree, j.nombre, j.pause_apres, j.duree_pause),
        (time!(8:00), 60, 3, 2, 15)
    );
    assert_eq!(j.jours, [1, 2, 3, 4, 5]);
    let t = &e.enseignants;
    assert_eq!(t.organisation, "Un enseignant par matière");
    assert_eq!(t.classes[1].libelle, "CM2 B · 1 matière sans enseignant");
    assert_eq!(t.matieres[0].role, "Sans enseignant");
    assert_eq!(t.matieres[0].heures, "4 h par semaine");
    let sylla = t
        .enseignants
        .iter()
        .find(|x| x.enseignant == m.fiche_prof)
        .expect("Sylla");
    assert!(
        sylla.libelle.ends_with("· CM2 A, CM2 B"),
        "{}",
        sylla.libelle
    );
    assert!(
        sylla
            .prevenir
            .as_deref()
            .expect("prévenir")
            .contains("CM2 A")
    );

    // Confier la classe depuis l'écran ; les horaires de cette seule classe.
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let e = agir(
        &pool,
        &m.ctx,
        &vue,
        &ActionConstruire::Confier {
            classe: m.cm2b,
            numero: t.numero,
            maitre: kaba,
            malgre_autre_classe: false,
        },
        le,
    )
    .await
    .expect("confier");
    assert_eq!(e.etape, Etape::Enseignants);
    assert_eq!(
        e.fait.as_deref(),
        Some("Classe confiée : 1 matière au maître, 1 à un spécialiste.")
    );
    assert!(e.enseignants.organisation.starts_with("Maître : Kaba"));
    let roles: Vec<_> = e.enseignants.matieres.iter().map(|x| x.role).collect();
    assert_eq!(roles, ["Maître", "Spécialiste"]);
    assert!(e.etapes[1].faite);
    let specialistes: Vec<_> = e
        .semaine
        .matieres
        .iter()
        .map(|x| (x.matiere.as_str(), x.specialiste))
        .collect();
    assert_eq!(
        specialistes,
        [("Mathématiques", true), ("Français", false)],
        "le spécialiste d'abord"
    );
    let e = agir(
        &pool,
        &m.ctx,
        &vue,
        &ActionConstruire::CreerHoraires {
            cibles: vec![la_classe(m.cm2b)],
            libelle: String::new(),
            journee: JourneeType {
                jours: vec![1, 2],
                debut: time!(8:00),
                duree: 60,
                nombre: 3,
                pause_apres: 1,
                duree_pause: 15,
            },
        },
        le,
    )
    .await
    .expect("horaires");
    let g = &e.horaires.grilles[1];
    assert_eq!((g.libelle.as_str(), g.pour.as_str()), ("CM2 B", "CM2 B"));
    assert_eq!(e.horaires.cibles[2].choix[1].suit, Some(g.grille));
    assert_eq!(e.semaine.horaire.as_deref(), Some("CM2 B"));
}
