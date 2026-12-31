//! M9a : emploi du temps (section 14, D98 à D106 ; D-049). Horaires, semaines types datées,
//! séances, conflits bloquants et alertes, indisponibilités et avis des enseignants.

mod commun;

use coeur::Famille;
use coeur::annee::classes::attribuer;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::emploi_du_temps::enseignants::{
    DemandeIndisponibilite, avis, declarer_indisponibilite, donner_avis, indisponibilites,
    retirer_indisponibilite, traiter_avis,
};
use coeur::emploi_du_temps::lecture::{Vue, grilles, semaine, version_a_la_date, versions};
use coeur::emploi_du_temps::seances::{
    NatureAlerte, NatureConflit, Place, conflits, deplacer_seance, placer_seance, retirer_seance,
};
use coeur::emploi_du_temps::{
    CibleGrille, DemandeCreneau, DemandeGrille, DemandeVersion, ajouter_creneaux,
    consulter_enseignants, creer_grille, creer_version, publier_version, reconduire_grilles,
    retirer_creneau, retirer_version,
};
use coeur::etablissement::structure::{DemandeSalle, creer_salle};
use commun::notes::{Monde, code, enseignant, preparer};
use commun::{compter, executer, refus};
use domaine::enums::{StatutAvis, StatutVersionEdt, TypeCreneau, TypeSalle};
use domaine::id::{CreneauId, GrilleHoraireId, VersionEmploiDuTempsId};
use sqlx::PgPool;
use time::Time;
use time::macros::{date, time};

fn creneau(jours: &[i16], debut: Time, fin: Time, t: TypeCreneau) -> DemandeCreneau {
    DemandeCreneau {
        jours: jours.to_vec(),
        heure_debut: debut,
        heure_fin: fin,
        type_creneau: t,
        libelle: (t == TypeCreneau::Pause).then(|| "Récréation".into()),
    }
}

const SEMAINE: [i16; 5] = [1, 2, 3, 4, 5];

/// Les horaires de l'école : 8 h–9 h, 9 h–10 h, récréation, 10 h 15–11 h 15, du lundi au
/// vendredi.
async fn horaires(pool: &PgPool, m: &Monde) -> GrilleHoraireId {
    creer_grille(
        pool,
        &m.ctx,
        &DemandeGrille {
            annee: m.annee,
            cibles: vec![],
            libelle: "Horaires de l'école".into(),
            creneaux: vec![
                creneau(&SEMAINE, time!(8:00), time!(9:00), TypeCreneau::Cours),
                creneau(&SEMAINE, time!(9:00), time!(10:00), TypeCreneau::Cours),
                creneau(&SEMAINE, time!(10:00), time!(10:15), TypeCreneau::Pause),
                creneau(&SEMAINE, time!(10:15), time!(11:15), TypeCreneau::Cours),
            ],
        },
    )
    .await
    .expect("grille")
    .id
}

async fn le_creneau(pool: &PgPool, jour: i16, debut: &str) -> CreneauId {
    CreneauId(
        sqlx::query_scalar(
            "SELECT id FROM creneau WHERE jour = $1 AND heure_debut = $2::time AND deleted_at IS NULL",
        )
        .bind(jour)
        .bind(debut)
        .fetch_one(pool)
        .await
        .expect("créneau"),
    )
}

async fn place(pool: &PgPool, jour: i16, debut: &str) -> Place {
    Place {
        jour,
        creneau_debut: le_creneau(pool, jour, debut).await,
        creneau_fin: None,
        salle: None,
    }
}

async fn version(pool: &PgPool, m: &Monde, libelle: &str) -> VersionEmploiDuTempsId {
    creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: libelle.into(),
            date_debut: date!(2026 - 10 - 05),
            copier_de: None,
            motif: None,
        },
    )
    .await
    .expect("version")
    .id
}

async fn numero(pool: &PgPool, v: VersionEmploiDuTempsId) -> i64 {
    compter(
        pool,
        &format!(
            "SELECT version FROM version_emploi_du_temps WHERE id = '{}'",
            v.0
        ),
    )
    .await
}

#[sqlx::test(migrations = false)]
async fn horaires_de_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let g = horaires(&pool, &m).await;
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM creneau WHERE deleted_at IS NULL"
        )
        .await,
        20
    );
    // Un créneau qui chevauche, un dimanche (jour de repos), des heures à l'envers.
    let e = ajouter_creneaux(
        &pool,
        &m.ctx,
        g,
        &[creneau(&[1], time!(8:30), time!(9:30), TypeCreneau::Cours)],
    )
    .await
    .expect_err("refus attendu");
    assert_eq!(
        (e.famille(), e.code()),
        (Famille::Metier, "CRENEAUX_CHEVAUCHES")
    );
    let e = ajouter_creneaux(
        &pool,
        &m.ctx,
        g,
        &[creneau(&[7], time!(8:00), time!(9:00), TypeCreneau::Cours)],
    )
    .await
    .expect_err("refus attendu");
    assert_eq!(e.code(), "JOUR_DE_REPOS");
    let refuse = ajouter_creneaux(
        &pool,
        &m.ctx,
        g,
        &[creneau(&[6], time!(9:00), time!(8:00), TypeCreneau::Cours)],
    )
    .await;
    assert_eq!(code(refuse), "HEURES_INCOHERENTES");
    // Refusé = rien d'écrit.
    assert_eq!(compter(&pool, "SELECT count(*) FROM creneau").await, 20);
    // Le samedi matin, ajouté d'un coup.
    let ids = ajouter_creneaux(
        &pool,
        &m.ctx,
        g,
        &[creneau(&[6], time!(8:00), time!(10:00), TypeCreneau::Cours)],
    )
    .await
    .expect("samedi");
    assert_eq!(ids.len(), 1);
    // Une seule grille d'école par année ; une par cycle en plus.
    let doublon = creer_grille(
        &pool,
        &m.ctx,
        &DemandeGrille {
            annee: m.annee,
            cibles: vec![],
            libelle: "Autres horaires".into(),
            creneaux: vec![],
        },
    )
    .await;
    assert_eq!(code(doublon), "GRILLE_EXISTANTE");
    creer_grille(
        &pool,
        &m.ctx,
        &DemandeGrille {
            annee: m.annee,
            cibles: vec![CibleGrille::Cycle {
                code: "PRIMAIRE".into(),
            }],
            libelle: "Horaires du primaire".into(),
            creneaux: vec![creneau(&[1], time!(7:30), time!(9:00), TypeCreneau::Cours)],
        },
    )
    .await
    .expect("grille du primaire");
    let vues = grilles(&pool, &m.ctx, m.annee).await.expect("grilles");
    assert_eq!(vues.len(), 2);
    assert!(vues[0].toute_l_ecole && vues[0].cibles.is_empty());
    assert_eq!(vues[0].creneaux.len(), 21);
    let primaire = [CibleGrille::Cycle {
        code: "PRIMAIRE".into(),
    }];
    assert_eq!(vues[1].cibles, primaire);
    // Le samedi est retiré ; l'enseignant ne gère pas les horaires.
    retirer_creneau(&pool, &m.ctx, ids[0])
        .await
        .expect("retirer");
    let refuse = retirer_creneau(&pool, &m.prof, le_creneau(&pool, 1, "08:00").await).await;
    assert_eq!(code(refuse), "INTERDIT");
    // L'année suivante reprend les horaires (le samedi retiré ne revient pas).
    let suivante = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante")
    .id;
    assert_eq!(
        reconduire_grilles(&pool, &m.ctx, suivante)
            .await
            .expect("reprise"),
        2
    );
    assert_eq!(
        reconduire_grilles(&pool, &m.ctx, suivante)
            .await
            .expect("rien"),
        0
    );
    let reprises = grilles(&pool, &m.ctx, suivante).await.expect("reprises");
    assert_eq!(reprises[0].creneaux.len(), 20);
    assert_eq!(reprises[1].creneaux.len(), 1);
    assert_eq!(reprises[1].cibles, primaire, "qui suit est repris aussi");
    assert_eq!(reprises[0].creneaux[0].heure_debut, time!(8:00));
}

/// E-254 : la phrase d'un conflit ne dépend pas de la séance placée en premier.
#[sqlx::test(migrations = false)]
async fn les_classes_d_un_conflit_dans_le_meme_ordre(pool: PgPool) {
    let m = preparer(&pool).await;
    horaires(&pool, &m).await;
    let v1 = version(&pool, &m, "Semaine type").await;
    let lundi8 = place(&pool, 1, "08:00").await;
    let p_maths = sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
        .bind(m.maths.0)
        .fetch_one(&pool)
        .await
        .expect("programme");
    let maths_b = attribuer(
        &pool,
        &m.ctx,
        m.cm2b,
        domaine::id::ProgrammeId(p_maths),
        m.fiche_prof,
    )
    .await
    .expect("maths de CM2 B");
    placer_seance(&pool, &m.ctx, v1, maths_b, &lundi8)
        .await
        .expect("CM2 B d'abord");
    let p = placer_seance(&pool, &m.ctx, v1, m.maths, &lundi8)
        .await
        .expect("puis CM2 A");
    assert_eq!(
        p.conflits[0].libelle,
        "lundi 08:00–09:00 : Sylla Fanta est attendu(e) en CM2 A et en CM2 B"
    );
}

#[sqlx::test(migrations = false)]
async fn semaine_type_conflits_et_publication(pool: PgPool) {
    let m = preparer(&pool).await;
    horaires(&pool, &m).await;
    let v1 = version(&pool, &m, "Semaine type").await;
    // Lundi 8 h : maths de CM2 A.
    let lundi8 = place(&pool, 1, "08:00").await;
    let p = placer_seance(&pool, &m.ctx, v1, m.maths, &lundi8)
        .await
        .expect("placer");
    assert!(p.conflits.is_empty());
    let s1 = p.seance;
    // Un bloc de 9 h à 11 h 15 passe sur la récréation.
    let mut bloc = place(&pool, 1, "09:00").await;
    bloc.creneau_fin = Some(le_creneau(&pool, 1, "10:15").await);
    let refuse = placer_seance(&pool, &m.ctx, v1, m.francais, &bloc).await;
    assert_eq!(code(refuse), "SEANCE_SUR_PAUSE");
    // Le jour de la place et celui du créneau ne collent pas.
    let mut faux = place(&pool, 1, "09:00").await;
    faux.jour = 2;
    assert_eq!(
        code(placer_seance(&pool, &m.ctx, v1, m.francais, &faux).await),
        "CRENEAUX_INCOHERENTS"
    );
    // Un bloc de deux heures, 8 h–10 h le mardi.
    let mut deux_heures = place(&pool, 2, "08:00").await;
    deux_heures.creneau_fin = Some(le_creneau(&pool, 2, "09:00").await);
    placer_seance(&pool, &m.ctx, v1, m.francais, &deux_heures)
        .await
        .expect("bloc de deux heures");
    // Le même enseignant en CM2 B au même moment : la séance est posée, le conflit rendu.
    let p_maths = sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
        .bind(m.maths.0)
        .fetch_one(&pool)
        .await
        .expect("programme");
    let maths_b = attribuer(
        &pool,
        &m.ctx,
        m.cm2b,
        domaine::id::ProgrammeId(p_maths),
        m.fiche_prof,
    )
    .await
    .expect("maths de CM2 B");
    let p = placer_seance(&pool, &m.ctx, v1, maths_b, &lundi8)
        .await
        .expect("placée malgré le conflit");
    assert_eq!(p.conflits.len(), 1);
    assert_eq!(p.conflits[0].nature, NatureConflit::Enseignant);
    assert_eq!(
        p.conflits[0].libelle,
        "lundi 08:00–09:00 : Sylla Fanta est attendu(e) en CM2 A et en CM2 B"
    );
    let s_b = p.seance;
    // Deux cours de la même classe en même temps.
    let p = placer_seance(&pool, &m.ctx, v1, m.francais, &lundi8)
        .await
        .expect("placée");
    assert_eq!(p.conflits[0].nature, NatureConflit::Classe);
    retirer_seance(&pool, &m.ctx, p.seance)
        .await
        .expect("retirer");
    // Publier avec un conflit : refusé, rien ne change.
    let n = numero(&pool, v1).await;
    let refuse = publier_version(&pool, &m.ctx, v1, n).await;
    let e = refuse.expect_err("refus attendu");
    assert_eq!(
        (e.famille(), e.code()),
        (Famille::Metier, "CONFLITS_BLOQUANTS")
    );
    assert!(
        e.message_utilisateur().starts_with("1 conflit(s)"),
        "{}",
        e.message_utilisateur()
    );
    // La base garde la même règle.
    let e = refus(
        &pool,
        &format!(
            "UPDATE version_emploi_du_temps SET statut = 'publiee', publiee_par = modifie_par,
                    publiee_le = now() WHERE id = '{}'",
            v1.0
        ),
    )
    .await;
    assert_eq!(e.code(), "CONFLITS_BLOQUANTS");
    // On déplace la séance de CM2 B au jeudi : plus de conflit.
    let p = deplacer_seance(&pool, &m.ctx, s_b, &place(&pool, 4, "10:15").await)
        .await
        .expect("déplacer");
    assert!(p.conflits.is_empty());
    let a = conflits(&pool, &m.ctx, v1).await.expect("conflits");
    assert!(a.bloquants.is_empty());
    // Les heures du programme : 4 h chacune ; 1 h de maths en A, 2 h de français, 1 h en B.
    let heures: Vec<_> = a
        .alertes
        .iter()
        .filter(|x| x.nature == NatureAlerte::Heures)
        .map(|x| x.libelle.as_str())
        .collect();
    assert_eq!(
        heures,
        [
            "CM2 A — Français : 2 h placée(s) sur 4 h au programme",
            "CM2 A — Mathématiques : 1 h placée(s) sur 4 h au programme",
            "CM2 B — Mathématiques : 1 h placée(s) sur 4 h au programme",
        ]
    );
    // Publier : l'enseignant ne peut pas ; la direction oui, avec les alertes.
    let n = numero(&pool, v1).await;
    assert_eq!(
        code(publier_version(&pool, &m.prof, v1, n).await),
        "INTERDIT"
    );
    let publication = publier_version(&pool, &m.ctx, v1, n)
        .await
        .expect("publier");
    assert_eq!(publication.remplacee, None);
    assert_eq!(publication.alertes.len(), 3);
    // Publiée, elle ne change plus : ni séance, ni dates, ni retrait.
    let refuse = placer_seance(
        &pool,
        &m.ctx,
        v1,
        m.francais,
        &place(&pool, 3, "08:00").await,
    )
    .await;
    assert_eq!(code(refuse), "VERSION_FIGEE");
    assert_eq!(
        code(retirer_seance(&pool, &m.ctx, s1).await),
        "VERSION_FIGEE"
    );
    assert_eq!(
        code(retirer_version(&pool, &m.ctx, v1, publication.version).await),
        "VERSION_FIGEE"
    );
    for sql in [
        format!("UPDATE seance SET jour = 3 WHERE id = '{}'", s1.0),
        format!(
            "UPDATE version_emploi_du_temps SET date_debut = '2026-10-12' WHERE id = '{}'",
            v1.0
        ),
    ] {
        assert_eq!(refus(&pool, &sql).await.code(), "VERSION_FIGEE");
    }
    // Le passage à « remplacée » ne change rien d'autre.
    let e = refus(
        &pool,
        &format!(
            "UPDATE version_emploi_du_temps SET statut = 'remplacee', date_fin = '2026-12-31',
                    libelle = 'Autre' WHERE id = '{}'",
            v1.0
        ),
    )
    .await;
    assert_eq!(e.code(), "VERSION_FIGEE");
    // Un créneau occupé ne change plus.
    let e = refus(
        &pool,
        &format!(
            "UPDATE creneau SET heure_fin = '09:30' WHERE id = '{}'",
            lundi8.creneau_debut.0
        ),
    )
    .await;
    assert_eq!(e.code(), "CRENEAU_UTILISE");
    assert_eq!(
        code(retirer_creneau(&pool, &m.ctx, lundi8.creneau_debut).await),
        "CRENEAU_UTILISE"
    );

    // Une nouvelle version à partir de la publiée : le motif est exigé.
    let mut d = DemandeVersion {
        annee: m.annee,
        libelle: "Après les congés".into(),
        date_debut: date!(2027 - 01 - 05),
        copier_de: Some(v1),
        motif: None,
    };
    assert_eq!(code(creer_version(&pool, &m.ctx, &d).await), "MOTIF_REQUIS");
    d.motif = Some("Nouvel enseignant de français".into());
    let v2 = creer_version(&pool, &m.ctx, &d).await.expect("version 2");
    assert_eq!((v2.seances_copiees, v2.seances_ecartees), (3, 0));
    // On ajoute une heure de maths le mercredi, puis on publie : la première est remplacée,
    // close la veille.
    placer_seance(
        &pool,
        &m.ctx,
        v2.id,
        m.maths,
        &place(&pool, 3, "08:00").await,
    )
    .await
    .expect("mercredi");
    let n2 = numero(&pool, v2.id).await;
    let p2 = publier_version(&pool, &m.ctx, v2.id, n2)
        .await
        .expect("publier v2");
    assert_eq!(p2.remplacee, Some(v1));
    let vues = versions(&pool, &m.ctx, m.annee).await.expect("versions");
    assert_eq!(
        vues.iter()
            .map(|v| (v.statut, v.date_fin, v.seances))
            .collect::<Vec<_>>(),
        [
            (StatutVersionEdt::Remplacee, Some(date!(2027 - 01 - 04)), 3),
            (StatutVersionEdt::Publiee, None, 4),
        ]
    );
    assert_eq!(
        vues[1].motif_changement.as_deref(),
        Some("Nouvel enseignant de français")
    );
    for (jour, attendu) in [
        (date!(2026 - 10 - 01), None),
        (date!(2026 - 12 - 15), Some(v1)),
        (date!(2027 - 01 - 04), Some(v1)),
        (date!(2027 - 01 - 05), Some(v2.id)),
        (date!(2027 - 06 - 30), Some(v2.id)),
    ] {
        assert_eq!(
            version_a_la_date(&pool, &m.ctx, m.annee, jour)
                .await
                .expect("lire"),
            attendu,
            "{jour}"
        );
    }
    // La version remplacée ne se rouvre pas ; une troisième qui commencerait avant la
    // deuxième ne se publie pas.
    let e = refus(
        &pool,
        &format!(
            "UPDATE version_emploi_du_temps SET statut = 'publiee', date_fin = NULL WHERE id = '{}'",
            v1.0
        ),
    )
    .await;
    assert_eq!(e.code(), "VERSION_FIGEE");
    let v3 = version(&pool, &m, "Essai").await;
    placer_seance(&pool, &m.ctx, v3, m.maths, &place(&pool, 4, "08:00").await)
        .await
        .expect("un cours");
    let n3 = numero(&pool, v3).await;
    assert_eq!(
        code(publier_version(&pool, &m.ctx, v3, n3).await),
        "VERSION_AVANT_PRECEDENTE"
    );
    // Retirée en brouillon : ses séances partent avec elle.
    placer_seance(&pool, &m.ctx, v3, m.maths, &lundi8)
        .await
        .expect("essai");
    retirer_version(&pool, &m.ctx, v3, numero(&pool, v3).await)
        .await
        .expect("retirer");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM seance WHERE version_id = '{}' AND deleted_at IS NULL",
                v3.0
            )
        )
        .await,
        0
    );
    // Auteur et appareil sur les lignes écrites.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM seance WHERE modifie_par IS NULL OR appareil_id IS NULL"
        )
        .await,
        0
    );
    // La semaine de CM2 A dans la version 2, dans l'ordre.
    let vue = semaine(&pool, &m.ctx, v2.id, Vue::Classe(m.cm2a))
        .await
        .expect("semaine");
    assert_eq!(
        vue.iter()
            .map(|s| (s.jour, s.heure_debut, s.heure_fin, s.matiere.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, time!(8:00), time!(9:00), "Mathématiques"),
            (2, time!(8:00), time!(10:00), "Français"),
            (3, time!(8:00), time!(9:00), "Mathématiques"),
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn salles_partagees_et_capacite(pool: PgPool) {
    let m = preparer(&pool).await;
    horaires(&pool, &m).await;
    let v = version(&pool, &m, "Semaine type").await;
    let petite = creer_salle(
        &pool,
        &m.ctx,
        &DemandeSalle {
            nom: "Salle 1".into(),
            capacite: Some(2),
            type_salle: TypeSalle::Ordinaire,
            partageable: false,
        },
    )
    .await
    .expect("salle");
    let terrain = creer_salle(
        &pool,
        &m.ctx,
        &DemandeSalle {
            nom: "Terrain".into(),
            capacite: None,
            type_salle: TypeSalle::Sport,
            partageable: true,
        },
    )
    .await
    .expect("terrain");
    let p_fr = sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
        .bind(m.francais.0)
        .fetch_one(&pool)
        .await
        .expect("programme");
    let kaba = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let fr_b = attribuer(&pool, &m.ctx, m.cm2b, domaine::id::ProgrammeId(p_fr), kaba)
        .await
        .expect("français de CM2 B");
    let mut a = place(&pool, 1, "08:00").await;
    a.salle = Some(petite);
    placer_seance(&pool, &m.ctx, v, m.maths, &a)
        .await
        .expect("A");
    // La même salle non partageable : conflit ; le terrain se partage.
    let p = placer_seance(&pool, &m.ctx, v, fr_b, &a).await.expect("B");
    assert_eq!(p.conflits.len(), 1);
    assert_eq!(p.conflits[0].nature, NatureConflit::Salle);
    assert_eq!(
        p.conflits[0].libelle,
        "lundi 08:00–09:00 : la salle Salle 1 sert à CM2 A et à CM2 B"
    );
    let mut t = a.clone();
    t.salle = Some(terrain);
    let p = deplacer_seance(&pool, &m.ctx, p.seance, &t)
        .await
        .expect("terrain");
    assert!(p.conflits.is_empty());
    // Trois élèves pour deux places.
    let analyse = conflits(&pool, &m.ctx, v).await.expect("analyse");
    let capacite: Vec<_> = analyse
        .alertes
        .iter()
        .filter(|x| x.nature == NatureAlerte::Capacite)
        .map(|x| x.libelle.as_str())
        .collect();
    assert_eq!(
        capacite,
        ["CM2 A — Mathématiques : 3 élèves pour 2 places en Salle 1"]
    );
    // La matière qui demande un laboratoire, faite en salle ordinaire.
    executer(
        &pool,
        &format!(
            "UPDATE programme SET type_salle = 'laboratoire' WHERE id = (SELECT programme_id
               FROM attribution WHERE id = '{}')",
            m.maths.0
        ),
    )
    .await;
    let analyse = conflits(&pool, &m.ctx, v).await.expect("analyse");
    assert!(analyse.alertes.iter().any(|x| x.nature == NatureAlerte::TypeSalle
        && x.libelle == "CM2 A — Mathématiques : demande une salle « laboratoire », placée en Salle 1"));
}

#[sqlx::test(migrations = false)]
async fn indisponibilites_et_avis_des_enseignants(pool: PgPool) {
    let m = preparer(&pool).await;
    horaires(&pool, &m).await;
    let v = version(&pool, &m, "Semaine type").await;
    // L'enseignant déclare lui-même : le mardi de 8 h à 10 h, il enseigne ailleurs.
    let d = DemandeIndisponibilite {
        annee: m.annee,
        enseignant: None,
        jours: vec![2],
        heure_debut: time!(8:00),
        heure_fin: time!(10:00),
        date_debut: None,
        date_fin: None,
        commentaire: Some("  ".into()),
    };
    let decl = declarer_indisponibilite(&pool, &m.prof, &d)
        .await
        .expect("déclarer");
    assert!(decl.seances_genees.is_empty());
    // Pas pour un autre enseignant ; la direction peut, pour qui elle veut.
    let autre = enseignant(&pool, &m.ctx, "Kaba", None).await;
    let mut pour_autre = d.clone();
    pour_autre.enseignant = Some(autre);
    assert_eq!(
        code(declarer_indisponibilite(&pool, &m.prof, &pour_autre).await),
        "INTERDIT"
    );
    pour_autre.jours = vec![4, 5];
    let decl_autre = declarer_indisponibilite(&pool, &m.ctx, &pour_autre)
        .await
        .expect("par la direction");
    assert_eq!(decl_autre.ids.len(), 2);
    // La direction déclare sans dire pour qui : refusé, elle n'a pas de fiche d'enseignant.
    assert_eq!(
        code(declarer_indisponibilite(&pool, &m.ctx, &d).await),
        "ENSEIGNANT_REQUIS"
    );
    // Chacun voit les siennes ; la direction voit tout.
    assert_eq!(
        indisponibilites(&pool, &m.prof, m.annee)
            .await
            .expect("siennes")
            .len(),
        1
    );
    assert_eq!(
        indisponibilites(&pool, &m.ctx, m.annee)
            .await
            .expect("toutes")
            .len(),
        3
    );
    // Une séance de maths le mardi 9 h tombe sur l'indisponibilité : conflit bloquant.
    let p = placer_seance(&pool, &m.ctx, v, m.maths, &place(&pool, 2, "09:00").await)
        .await
        .expect("placer");
    assert_eq!(p.conflits.len(), 1);
    assert_eq!(p.conflits[0].nature, NatureConflit::Indisponibilite);
    assert_eq!(
        p.conflits[0].libelle,
        "mardi 09:00–10:00 : Sylla Fanta est indisponible (cours de CM2 A)"
    );
    // Hors des dates de la version, l'indisponibilité ne gêne pas.
    executer(
        &pool,
        &format!(
            "UPDATE indisponibilite_enseignant SET date_fin = '2026-10-04' WHERE id = '{}'",
            decl.ids[0].0
        ),
    )
    .await;
    assert!(
        conflits(&pool, &m.ctx, v)
            .await
            .expect("a")
            .bloquants
            .is_empty()
    );
    retirer_indisponibilite(&pool, &m.prof, decl.ids[0])
        .await
        .expect("retirer la sienne");
    assert_eq!(
        code(retirer_indisponibilite(&pool, &m.prof, decl_autre.ids[0]).await),
        "INTERDIT"
    );

    // Un brouillon n'est pas visible de l'enseignant ; l'avis attend la consultation.
    assert_eq!(
        code(semaine(&pool, &m.prof, v, Vue::Moi).await),
        "INTROUVABLE"
    );
    assert_eq!(
        code(donner_avis(&pool, &m.prof, v, "Le mardi ne m'arrange pas").await),
        "VERSION_HORS_CONSULTATION"
    );
    let n = numero(&pool, v).await;
    consulter_enseignants(&pool, &m.ctx, v, n, true)
        .await
        .expect("consultation");
    // L'enseignant voit ses séances, et la semaine de sa classe ; pas celle d'une autre.
    let miennes = semaine(&pool, &m.prof, v, Vue::Tout)
        .await
        .expect("miennes");
    assert_eq!(miennes.len(), 1);
    assert_eq!(
        semaine(&pool, &m.prof, v, Vue::Classe(m.cm2a))
            .await
            .expect("classe")
            .len(),
        1
    );
    assert_eq!(
        code(semaine(&pool, &m.prof, v, Vue::Classe(m.cm2b)).await),
        "INTERDIT"
    );
    assert_eq!(
        code(semaine(&pool, &m.prof, v, Vue::Enseignant(autre)).await),
        "INTERDIT"
    );
    let a = donner_avis(&pool, &m.prof, v, "Le mardi ne m'arrange pas")
        .await
        .expect("avis");
    // La direction (sans fiche d'enseignant) ne donne pas d'avis ; elle répond.
    assert_eq!(
        code(donner_avis(&pool, &m.ctx, v, "Bien").await),
        "ENSEIGNANT_REQUIS"
    );
    traiter_avis(&pool, &m.ctx, a, true, Some("Déplacé au jeudi"))
        .await
        .expect("traiter");
    assert_eq!(
        code(traiter_avis(&pool, &m.ctx, a, false, None).await),
        "AVIS_DEJA_TRAITE"
    );
    let lus = avis(&pool, &m.prof, v).await.expect("avis lus");
    assert_eq!(lus.len(), 1);
    assert_eq!(lus[0].statut, StatutAvis::PrisEnCompte);
    assert_eq!(lus[0].reponse.as_deref(), Some("Déplacé au jeudi"));
    assert_eq!(lus[0].enseignant, "Sylla Fanta");
    let e = refus(
        &pool,
        &format!(
            "UPDATE avis_enseignant SET texte = 'Autre' WHERE id = '{}'",
            a.0
        ),
    )
    .await;
    assert_eq!(e.code(), "AVIS_FIGE");
    // Retour en brouillon, puis publication ; une indisponibilité déclarée ensuite signale
    // les séances publiées qu'elle gêne, sans toucher la version.
    let n = numero(&pool, v).await;
    let n = consulter_enseignants(&pool, &m.ctx, v, n, false)
        .await
        .expect("brouillon");
    // Ancien numéro : modifiée entre-temps.
    assert_eq!(
        code(publier_version(&pool, &m.ctx, v, n - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    publier_version(&pool, &m.ctx, v, n).await.expect("publier");
    let decl = declarer_indisponibilite(&pool, &m.prof, &d)
        .await
        .expect("déclarer après");
    assert_eq!(decl.seances_genees.len(), 1);
    assert_eq!(decl.seances_genees[0].libelle, "mardi 09:00–10:00, CM2 A");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM version_emploi_du_temps WHERE id = '{}' AND statut = 'publiee'",
                v.0
            )
        )
        .await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn deux_publications_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    horaires(&pool, &m).await;
    for (i, debut) in [
        date!(2026 - 10 - 05),
        date!(2026 - 11 - 02),
        date!(2026 - 12 - 07),
    ]
    .into_iter()
    .enumerate()
    {
        let mut ids = Vec::new();
        for c in ["A", "B"] {
            ids.push(
                creer_version(
                    &pool,
                    &m.ctx,
                    &DemandeVersion {
                        annee: m.annee,
                        libelle: format!("{c}{i}"),
                        date_debut: debut,
                        copier_de: None,
                        motif: None,
                    },
                )
                .await
                .expect("version")
                .id,
            );
        }
        // Une semaine vide ne se publie pas : un cours dans chacune.
        assert_eq!(
            code(publier_version(&pool, &m.ctx, ids[0], numero(&pool, ids[0]).await).await),
            "VERSION_VIDE"
        );
        for id in &ids {
            placer_seance(&pool, &m.ctx, *id, m.maths, &place(&pool, 1, "08:00").await)
                .await
                .expect("un cours");
        }
        let (na, nb) = (numero(&pool, ids[0]).await, numero(&pool, ids[1]).await);
        let (ra, rb) = tokio::join!(
            publier_version(&pool, &m.ctx, ids[0], na),
            publier_version(&pool, &m.ctx, ids[1], nb)
        );
        // Même date de début : une seule passe ; l'autre voit qu'elle ne remplace rien.
        assert!(ra.is_ok() != rb.is_ok(), "{ra:?} {rb:?}");
        let perdante = if ra.is_ok() { rb } else { ra };
        assert_eq!(code(perdante), "VERSION_AVANT_PRECEDENTE");
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM version_emploi_du_temps WHERE statut = 'publiee'"
            )
            .await,
            1
        );
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM version_emploi_du_temps WHERE statut = 'remplacee'"
            )
            .await,
            i as i64
        );
    }
}
