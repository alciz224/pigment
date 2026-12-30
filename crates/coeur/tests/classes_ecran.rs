//! B32 (D-091) : l'écran « Classes et programme ».

mod commun;

use coeur::annee::calendrier::{
    DemandeCalendrier, DemandePeriode, ouvrir_calendrier, poser_periode,
};
use coeur::annee::classes::{
    DemandeClasse, DemandeConfier, ModificationClasse, attribuer, confier_classe, creer_classe,
    creer_classes, retirer_classe,
};
use coeur::annee::programme::{
    DemandeProgramme, FeuilleProgramme, LigneDeFeuille, enregistrer_programme, poser_programme,
    retirer_programme,
};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::evaluation::{DemandePonderation, ponderer};
use coeur::scolarite::import::{DemandeImport, controler_import};
use coeur::vues::classes::{
    ClasseLigne, DemandeOuvrir, EcranClasses, FeuilleVue, Onglet, VueClasses, creer, ecran_classes,
    enregistrer, modifier, reprendre, retirer,
};
use commun::notes::*;
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::TypeSalle;
use domaine::id::{AnneeScolaireId, ClasseId, ProgrammeId};
use sqlx::PgPool;
use time::macros::date;

fn programme_de(a: AnneeScolaireId, niveau: &str, serie: Option<&str>) -> VueClasses {
    VueClasses {
        annee: Some(a),
        onglet: Some(Onglet::Programme),
        niveau: Some(niveau.into()),
        serie: serie.map(Into::into),
    }
}

async fn voir(pool: &PgPool, m: &Monde) -> EcranClasses {
    ecran_classes(pool, &m.ctx, &VueClasses::default())
        .await
        .expect("écran")
}

async fn feuille(pool: &PgPool, m: &Monde, niveau: &str, serie: Option<&str>) -> FeuilleVue {
    ecran_classes(pool, &m.ctx, &programme_de(m.annee, niveau, serie))
        .await
        .expect("écran")
        .feuille
        .expect("feuille")
}

/// Ce que le formulaire renvoie si on n'y touche pas.
fn telle_quelle(f: &FeuilleVue) -> FeuilleProgramme {
    FeuilleProgramme {
        niveau: f.niveau.clone(),
        serie: f.serie.clone(),
        lignes: f
            .lignes
            .iter()
            .map(|l| LigneDeFeuille {
                matiere: l.matiere.clone(),
                coefficient: l.coefficient.clone(),
                heures: l.heures.clone(),
                type_salle: l.type_salle,
                vu: l.vu,
            })
            .collect(),
    }
}

fn mettre(f: &mut FeuilleProgramme, matiere: &str, coefficient: &str, heures: &str) {
    let l = f
        .lignes
        .iter_mut()
        .find(|l| l.matiere == matiere)
        .expect("matière");
    l.coefficient = coefficient.into();
    l.heures = heures.into();
}

fn ligne<'a>(e: &'a EcranClasses, nom: &str) -> &'a ClasseLigne {
    e.cycles
        .iter()
        .flat_map(|c| &c.niveaux)
        .flat_map(|n| &n.classes)
        .find(|c| c.nom == nom)
        .expect("classe")
}

/// Un lycée à côté du primaire, avec son calendrier.
async fn lycee(pool: &PgPool, m: &Monde) {
    ajouter_cycles(pool, &m.ctx, &["LYCEE".into()])
        .await
        .expect("cycle");
    let k = ouvrir_calendrier(
        pool,
        &m.ctx,
        m.annee,
        &DemandeCalendrier {
            cycle: "LYCEE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    poser_periode(
        pool,
        &m.ctx,
        k,
        &DemandePeriode {
            periode: "T1".into(),
            date_debut: date!(2026 - 10 - 01),
            date_fin: date!(2026 - 12 - 20),
            poids: None,
        },
    )
    .await
    .expect("période");
    ponderer(
        pool,
        &m.ctx,
        &DemandePonderation {
            annee: m.annee,
            cycle: "LYCEE".into(),
            type_evaluation: "DEVOIR".into(),
            poids: "1".into(),
        },
    )
    .await
    .expect("poids");
}

fn demande_programme(serie: Option<&str>, coefficient: &str) -> DemandeProgramme {
    DemandeProgramme {
        niveau: "11E".into(),
        serie: serie.map(Into::into),
        matiere: "MATH".into(),
        coefficient: coefficient.into(),
        heures_semaine: "5".into(),
        type_salle: None,
    }
}

fn onzieme(serie: &str) -> DemandeClasse {
    DemandeClasse {
        niveau: "11E".into(),
        serie: Some(serie.into()),
        nom: format!("11ème Année {serie} A"),
        salle: None,
        titulaire: None,
    }
}

async fn ligne_enseignee(pool: &PgPool, classe: ClasseId) -> uuid::Uuid {
    sqlx::query_scalar(
        "SELECT programme_id FROM attribution WHERE classe_id = $1 AND deleted_at IS NULL",
    )
    .bind(classe.0)
    .fetch_one(pool)
    .await
    .expect("une attribution")
}

// --- Classes ------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn l_ecran_range_les_classes_par_cycle_et_niveau(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = voir(&pool, &m).await;
    assert_eq!(e.resume, "2026-2027 · 2 classes · 3 élèves placés");
    assert_eq!(e.cycles.len(), 1);
    assert_eq!(e.cycles[0].niveaux[0].detail, "2 classes · 3 élèves");
    let a = ligne(&e, "CM2 A");
    assert!(a.detail.starts_with("3 élèves"), "{}", a.detail);
    assert_eq!(a.alerte, None);
    assert!(!a.peut_retirer);
    let b = ligne(&e, "CM2 B");
    assert_eq!(b.detail, "Pas encore d'élève");
    assert_eq!(b.alerte.as_deref(), Some("2 matières sans enseignant"));
    assert!(b.peut_retirer);
    assert_eq!(e.renvois[0].ecran, "edt.construire");
    // Les prochains noms libres, en toutes lettres (D177).
    let cm2 = e.ouvrir.iter().find(|n| n.niveau == "CM2").expect("CM2");
    assert_eq!(cm2.noms.len(), 6);
    assert!(cm2.noms.iter().all(|n| n != "CM2 A" && n != "CM2 B"));
    assert!(e.reprendre.is_none(), "pas d'année d'avant");
}

#[sqlx::test(migrations = false)]
async fn plusieurs_classes_ou_aucune(pool: PgPool) {
    let m = preparer(&pool).await;
    let d = |noms: &[&str]| DemandeOuvrir {
        niveau: "CM1".into(),
        serie: None,
        noms: noms.iter().map(|n| (*n).into()).collect(),
    };
    let e = creer(&pool, &m.ctx, m.annee, &d(&["CM1 A", "CM1 B", "CM1 C"]))
        .await
        .expect("ouvrir");
    assert_eq!(
        e.fait.as_deref(),
        Some("CM1 A, CM1 B et CM1 C sont ouvertes.")
    );
    // Un nom déjà pris : aucune des deux ne s'ouvre.
    let avant = compter(&pool, "SELECT count(*) FROM classe").await;
    let r = creer(&pool, &m.ctx, m.annee, &d(&["CM1 D", "cm1 a"])).await;
    assert!(r.is_err());
    assert_eq!(compter(&pool, "SELECT count(*) FROM classe").await, avant);
    assert_eq!(
        code(creer(&pool, &m.ctx, m.annee, &d(&[])).await),
        "AUCUNE_CLASSE"
    );
}

#[sqlx::test(migrations = false)]
async fn un_cycle_sans_periodes_est_signale(pool: PgPool) {
    let m = preparer(&pool).await;
    ajouter_cycles(&pool, &m.ctx, &["LYCEE".into()])
        .await
        .expect("cycle");
    let e = voir(&pool, &m).await;
    assert!(e.ouvrir.iter().all(|n| n.niveau != "11E"));
    let r = e
        .renvois
        .iter()
        .find(|r| r.ecran == "reglages.annee")
        .expect("renvoi");
    assert!(r.phrase.contains("pas encore de périodes"), "{}", r.phrase);
}

#[sqlx::test(migrations = false)]
async fn modifier_puis_retirer_une_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let b = ligne(&voir(&pool, &m).await, "CM2 B").clone();
    let modif = |nom: &str| ModificationClasse {
        nom: nom.into(),
        salle: None,
        titulaire: Some(m.fiche_prof),
    };
    let e = modifier(
        &pool,
        &m.ctx,
        m.annee,
        b.classe,
        b.version,
        &modif("CM2 Bleu"),
    )
    .await
    .expect("modifier");
    let vu = ligne(&e, "CM2 Bleu").clone();
    assert!(vu.detail.contains("titulaire"), "{}", vu.detail);
    // L'ancienne version ne passe plus.
    assert!(
        retirer(&pool, &m.ctx, m.annee, b.classe, b.version)
            .await
            .is_err()
    );
    let maths: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("ligne");
    attribuer(&pool, &m.ctx, b.classe, ProgrammeId(maths), m.fiche_prof)
        .await
        .expect("attribuer");
    let e = retirer(&pool, &m.ctx, m.annee, b.classe, vu.version)
        .await
        .expect("retirer");
    assert_eq!(e.cycles[0].niveaux[0].classes.len(), 1);
    // Son attribution part avec elle ; rien n'est effacé.
    let sql = format!(
        "SELECT count(*) FROM attribution WHERE classe_id = '{}' AND deleted_at IS NOT NULL",
        b.classe.0
    );
    assert_eq!(compter(&pool, &sql).await, 1);
    // Le nom est de nouveau libre.
    classe(&pool, &m.ctx, m.annee, "CM2 Bleu").await;
    // Une classe qui a des élèves reste.
    let a = ligne(&voir(&pool, &m).await, "CM2 A").clone();
    assert_eq!(
        code(retirer(&pool, &m.ctx, m.annee, a.classe, a.version).await),
        "CLASSE_UTILISEE"
    );
}

#[sqlx::test(migrations = false)]
async fn une_classe_evaluee_sans_eleve_ne_se_retire_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET deleted_at = now() WHERE classe_id = '{}'",
            m.cm2a.0
        ),
    )
    .await;
    let a = ligne(&voir(&pool, &m).await, "CM2 A").clone();
    assert!(!a.peut_retirer);
    assert_eq!(
        code(retirer_classe(&pool, &m.ctx, a.classe, a.version).await),
        "CLASSE_UTILISEE"
    );
}

#[sqlx::test(migrations = false)]
async fn retrait_et_attribution_simultanes(pool: PgPool) {
    let m = preparer(&pool).await;
    let maths: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("ligne");
    for i in 0..8 {
        let k = classe(&pool, &m.ctx, m.annee, &format!("CM2 essai {i}")).await;
        let (x, y) = tokio::join!(
            retirer_classe(&pool, &m.ctx, k, 1),
            attribuer(&pool, &m.ctx, k, ProgrammeId(maths), m.fiche_prof)
        );
        // Attribuée avant ou refusée : jamais d'attribution vivante dans une classe retirée.
        assert!(x.is_ok() || y.is_ok(), "{x:?} {y:?}");
    }
    let orphelines = "SELECT count(*) FROM attribution a JOIN classe c ON c.id = a.classe_id
                       WHERE c.deleted_at IS NOT NULL AND a.deleted_at IS NULL";
    assert_eq!(compter(&pool, orphelines).await, 0);
}

#[sqlx::test(migrations = false)]
async fn la_base_refuse_un_eleve_dans_une_classe_retiree(pool: PgPool) {
    let m = preparer(&pool).await;
    retirer_classe(&pool, &m.ctx, m.cm2b, 1)
        .await
        .expect("retirer");
    let r = sqlx::query("UPDATE inscription SET classe_id = $1 WHERE id = $2")
        .bind(m.cm2b.0)
        .bind(m.eleves[0].0)
        .execute(&pool)
        .await;
    assert!(format!("{r:?}").contains("CLASSE_RETIREE"), "{r:?}");
}

#[sqlx::test(migrations = false)]
async fn reprendre_les_classes_de_l_an_passe(pool: PgPool) {
    let m = preparer(&pool).await;
    let salle = uuid::Uuid::now_v7();
    executer(
        &pool,
        &format!(
            "INSERT INTO salle (id, ecole_id, nom, capacite) VALUES ('{salle}', '{}', 'Salle 4', 40)",
            m.ctx.ecole_id.0
        ),
    )
    .await;
    let a = ligne(&voir(&pool, &m).await, "CM2 A").clone();
    modifier(
        &pool,
        &m.ctx,
        m.annee,
        a.classe,
        a.version,
        &ModificationClasse {
            nom: a.nom.clone(),
            salle: Some(salle.into()),
            titulaire: Some(m.fiche_prof),
        },
    )
    .await
    .expect("salle");
    // Les places de la salle, dites avec la classe ; sans salle, rien n'est inventé (D-104).
    let e = voir(&pool, &m).await;
    let places = ligne(&e, "CM2 A").places.as_ref().expect("places");
    assert_eq!(
        (places.part, places.libelle.as_str(), places.ton),
        (7, "37 places libres sur 40", "neutre")
    );
    assert_eq!(ligne(&e, "CM2 B").places, None);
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
    .expect("année")
    .id;
    let vue = VueClasses {
        annee: Some(suivante),
        ..VueClasses::default()
    };
    // Sans calendrier, rien ne peut s'ouvrir : on ne le propose pas.
    let e = ecran_classes(&pool, &m.ctx, &vue).await.expect("écran");
    assert!(e.reprendre.is_none());
    ouvrir_calendrier(
        &pool,
        &m.ctx,
        suivante,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    creer(
        &pool,
        &m.ctx,
        suivante,
        &DemandeOuvrir {
            niveau: "CM2".into(),
            serie: None,
            noms: vec!["CM2 B".into()],
        },
    )
    .await
    .expect("ouvrir");
    let e = ecran_classes(&pool, &m.ctx, &vue).await.expect("écran");
    assert_eq!(e.reprendre.expect("reprise").bouton, "Reprendre 1 classe");
    let e = reprendre(&pool, &m.ctx, suivante).await.expect("reprendre");
    assert_eq!(e.fait.as_deref(), Some("1 classe reprise de 2026-2027."));
    let a = ligne(&e, "CM2 A");
    assert_eq!(a.salle.map(|s| s.0), Some(salle));
    assert_eq!(a.titulaire, None, "le titulaire se choisit chaque année");
    assert!(e.reprendre.is_none());
    // Une seconde fois : rien à refaire.
    let avant = compter(&pool, "SELECT count(*) FROM classe").await;
    reprendre(&pool, &m.ctx, suivante).await.expect("rien");
    assert_eq!(compter(&pool, "SELECT count(*) FROM classe").await, avant);
}

// --- Programme ----------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn la_feuille_s_enregistre_d_un_coup(pool: PgPool) {
    let m = preparer(&pool).await;
    let f = feuille(&pool, &m, "CM2", None).await;
    assert_eq!(
        f.lignes.len(),
        13,
        "toutes les matières du catalogue (D164)"
    );
    assert!(f.series.is_empty());
    assert!(
        f.resume
            .starts_with("2 matières · coefficients : 6 en tout"),
        "{}",
        f.resume
    );
    // Rien touché : rien d'écrit.
    let e = enregistrer(&pool, &m.ctx, m.annee, &telle_quelle(&f))
        .await
        .expect("rien");
    assert_eq!(e.fait.as_deref(), Some("CM2 : rien n'a changé."));
    let mut d = telle_quelle(&f);
    let libre: Vec<String> = f
        .lignes
        .iter()
        .filter(|l| l.vu.is_none())
        .map(|l| l.matiere.clone())
        .collect();
    mettre(&mut d, "MATH", "5", "6,5");
    mettre(&mut d, &libre[0], "1", "");
    let e = enregistrer(&pool, &m.ctx, m.annee, &d)
        .await
        .expect("feuille");
    assert_eq!(
        e.fait.as_deref(),
        Some("CM2 : 1 matière ajoutée et 1 matière modifiée.")
    );
    let f2 = e.feuille.expect("feuille");
    let math = f2
        .lignes
        .iter()
        .find(|l| l.matiere == "MATH")
        .expect("maths");
    assert_eq!(
        (math.coefficient.as_str(), math.heures.as_str()),
        ("5", "6,5")
    );
    // La même feuille, renvoyée par quelqu'un qui n'a pas vu ce changement.
    assert!(enregistrer(&pool, &m.ctx, m.annee, &d).await.is_err());
    // Retirer celle qui n'est pas enseignée ; une matière enseignée se garde, et rien d'autre
    // n'est écrit avec elle.
    let mut d = telle_quelle(&f2);
    mettre(&mut d, &libre[0], "", "");
    mettre(&mut d, "MATH", "", "");
    assert_eq!(
        code(enregistrer(&pool, &m.ctx, m.annee, &d).await),
        "MATIERE_ATTRIBUEE"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM programme WHERE deleted_at IS NULL"
        )
        .await,
        3
    );
    let mut d = telle_quelle(&f2);
    mettre(&mut d, &libre[0], "", "");
    let e = enregistrer(&pool, &m.ctx, m.annee, &d)
        .await
        .expect("retirer");
    assert_eq!(e.fait.as_deref(), Some("CM2 : 1 matière retirée."));
    // Ce que l'école tape mal.
    for (coefficient, heures) in [("0", "1"), ("abc", "1"), ("2", "-3")] {
        let mut d = telle_quelle(&feuille(&pool, &m, "CM2", None).await);
        mettre(&mut d, "MATH", coefficient, heures);
        assert!(
            enregistrer_programme(&pool, &m.ctx, m.annee, &d)
                .await
                .is_err(),
            "{coefficient} {heures}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn partir_du_programme_d_un_autre_niveau(pool: PgPool) {
    let m = preparer(&pool).await;
    let f = feuille(&pool, &m, "CM1", None).await;
    assert_eq!(f.modeles.len(), 1);
    assert_eq!(f.modeles[0].libelle, "CM2");
    assert_eq!(f.modeles[0].lignes.len(), 2);
    assert!(feuille(&pool, &m, "CM2", None).await.modeles.is_empty());
    // Un niveau plus bas, déjà rempli : ce n'est pas lui qu'il faut montrer.
    poser_programme(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeProgramme {
            niveau: "CP1".into(),
            ..demande_programme(None, "3")
        },
    )
    .await
    .expect("CP1");
    creer_classe(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeClasse {
            niveau: "CP1".into(),
            serie: None,
            nom: "CP1 A".into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("CP1 A");
    // Une classe de CM1 ouverte : l'écran mène au niveau à remplir.
    creer(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeOuvrir {
            niveau: "CM1".into(),
            serie: None,
            noms: vec!["CM1 A".into()],
        },
    )
    .await
    .expect("classe");
    let e = ecran_classes(
        &pool,
        &m.ctx,
        &VueClasses {
            onglet: Some(Onglet::Programme),
            ..VueClasses::default()
        },
    )
    .await
    .expect("écran");
    assert_eq!(e.feuille.expect("feuille").niveau, "CM1");
    assert_eq!(e.onglets[1].detail, "1 niveau à compléter");
}

/// E-137 : une ligne de série posée après coup cachait l'enseignant déjà choisi.
#[sqlx::test(migrations = false)]
async fn l_enseignant_suit_la_ligne_de_sa_serie(pool: PgPool) {
    let m = preparer(&pool).await;
    lycee(&pool, &m).await;
    let commune = poser_programme(&pool, &m.ctx, m.annee, &demande_programme(None, "4"))
        .await
        .expect("commune");
    let sm = creer_classe(&pool, &m.ctx, m.annee, &onzieme("SM"))
        .await
        .expect("SM");
    let se = creer_classe(&pool, &m.ctx, m.annee, &onzieme("SE"))
        .await
        .expect("SE");
    for k in [sm, se] {
        attribuer(&pool, &m.ctx, k, commune, m.fiche_prof)
            .await
            .expect("attribuer");
    }
    let cours: uuid::Uuid = sqlx::query_scalar("SELECT id FROM attribution WHERE classe_id = $1")
        .bind(sm.0)
        .fetch_one(&pool)
        .await
        .expect("cours");
    evaluation(&pool, &m.ctx, cours.into(), "DEVOIR", date!(2026 - 10 - 12)).await;

    // La feuille de la série : seulement les maths, plus lourdes.
    let f = feuille(&pool, &m, "11E", Some("SM")).await;
    let math = f
        .lignes
        .iter()
        .find(|l| l.matiere == "MATH")
        .expect("maths");
    assert_eq!(math.commun.as_deref(), Some("4 pour toutes les séries"));
    assert_eq!(math.coefficient, "");
    let mut d = telle_quelle(&f);
    mettre(&mut d, "MATH", "7", "6");
    let e = enregistrer(&pool, &m.ctx, m.annee, &d)
        .await
        .expect("série");
    let ligne_sm = e
        .feuille
        .as_ref()
        .and_then(|f| f.lignes.iter().find(|l| l.matiere == "MATH")?.vu)
        .expect("ligne")
        .ligne;
    assert_eq!(ligne_enseignee(&pool, sm).await, ligne_sm.0);
    assert_eq!(
        ligne_enseignee(&pool, se).await,
        commune.0,
        "l'autre série ne bouge pas"
    );
    let vu = voir(&pool, &m).await;
    assert_eq!(ligne(&vu, "11ème Année SM A").alerte, None);
    assert_eq!(ligne(&vu, "11ème Année SE A").alerte, None);
    // Le cours garde son évaluation : même attribution.
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT count(*) FROM evaluation WHERE attribution_id = '{cours}'")
        )
        .await,
        1
    );
    // Un écran resté sur la ligne commune : la bonne ligne est prise quand même.
    attribuer(&pool, &m.ctx, sm, commune, m.fiche_prof)
        .await
        .expect("même cours");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM attribution WHERE classe_id = '{}' AND deleted_at IS NULL",
                sm.0
            )
        )
        .await,
        1
    );
    assert_eq!(ligne_enseignee(&pool, sm).await, ligne_sm.0);
    // Retirer la ligne de la série rend l'enseignant à la ligne commune.
    let v = compter(
        &pool,
        &format!("SELECT version FROM programme WHERE id = '{}'", ligne_sm.0),
    )
    .await;
    retirer_programme(&pool, &m.ctx, ligne_sm, v)
        .await
        .expect("retirer");
    assert_eq!(ligne_enseignee(&pool, sm).await, commune.0);
}

#[sqlx::test(migrations = false)]
async fn la_base_garde_un_seul_enseignant_par_matiere(pool: PgPool) {
    let m = preparer(&pool).await;
    lycee(&pool, &m).await;
    let commune = poser_programme(&pool, &m.ctx, m.annee, &demande_programme(None, "4"))
        .await
        .expect("commune");
    let serie = poser_programme(&pool, &m.ctx, m.annee, &demande_programme(Some("SM"), "7"))
        .await
        .expect("série");
    let sm = creer_classe(&pool, &m.ctx, m.annee, &onzieme("SM"))
        .await
        .expect("SM");
    // La ligne de la série l'emporte : la commune ne s'attribue plus à cette classe.
    let r = sqlx::query(
        "INSERT INTO attribution (id, ecole_id, annee_scolaire_id, classe_id, niveau_id, programme_id, enseignant_id)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, niveau_id, $2, $3 FROM classe WHERE id = $1",
    )
    .bind(sm.0)
    .bind(commune.0)
    .bind(m.fiche_prof.0)
    .execute(&pool)
    .await;
    assert!(format!("{r:?}").contains("PROGRAMME_AUTRE_LIGNE"), "{r:?}");
    attribuer(&pool, &m.ctx, sm, serie, m.fiche_prof)
        .await
        .expect("attribuer");
    let r = sqlx::query(
        "INSERT INTO attribution (id, ecole_id, annee_scolaire_id, classe_id, niveau_id, programme_id, enseignant_id)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, classe_id, niveau_id, $2, enseignant_id
           FROM attribution WHERE classe_id = $1",
    )
    .bind(sm.0)
    .bind(commune.0)
    .execute(&pool)
    .await;
    assert!(format!("{r:?}").contains("MATIERE_DEJA_ATTRIBUEE"), "{r:?}");
    let r = sqlx::query("UPDATE programme SET deleted_at = now() WHERE id = $1")
        .bind(serie.0)
        .execute(&pool)
        .await;
    assert!(format!("{r:?}").contains("MATIERE_ATTRIBUEE"), "{r:?}");
}

#[sqlx::test(migrations = false)]
async fn ligne_de_serie_et_attribution_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    lycee(&pool, &m).await;
    let commune = poser_programme(&pool, &m.ctx, m.annee, &demande_programme(None, "4"))
        .await
        .expect("commune");
    let sm = creer_classe(&pool, &m.ctx, m.annee, &onzieme("SM"))
        .await
        .expect("SM");
    for _ in 0..8 {
        let serie = demande_programme(Some("SM"), "7");
        let (x, y) = tokio::join!(
            poser_programme(&pool, &m.ctx, m.annee, &serie),
            attribuer(&pool, &m.ctx, sm, commune, m.fiche_prof)
        );
        let x = x.expect("ligne");
        y.expect("attribution");
        assert_eq!(ligne_enseignee(&pool, sm).await, x.0);
        retirer_programme(&pool, &m.ctx, x, 1)
            .await
            .expect("retirer");
        executer(
            &pool,
            "UPDATE attribution SET deleted_at = now() WHERE programme_id IN
               (SELECT id FROM programme WHERE coefficient = 4 AND niveau_id =
                  (SELECT id FROM niveau WHERE code = '11E'))",
        )
        .await;
    }
}

#[sqlx::test(migrations = false)]
async fn deux_feuilles_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    for i in 0..6 {
        let f = telle_quelle(&feuille(&pool, &m, "CM2", None).await);
        let (mut a, mut b) = (f.clone(), f);
        mettre(&mut a, "MATH", &format!("{}", 10 + i), "5");
        mettre(&mut b, "MATH", &format!("{}", 20 + i), "5");
        let (x, y) = tokio::join!(
            enregistrer_programme(&pool, &m.ctx, m.annee, &a),
            enregistrer_programme(&pool, &m.ctx, m.annee, &b)
        );
        assert_eq!(
            usize::from(x.is_ok()) + usize::from(y.is_ok()),
            1,
            "{x:?} {y:?}"
        );
    }
}

// --- Droits, année close, école vide --------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn chacun_ce_qu_il_gere_et_une_annee_close_se_lit(pool: PgPool) {
    let m = preparer(&pool).await;
    assert!(
        ecran_classes(&pool, &m.prof, &VueClasses::default())
            .await
            .is_err(),
        "un enseignant ne règle rien ici"
    );
    let censeur = membre(&pool, &m.ctx, "+224620000077", "censeur").await;
    let e = ecran_classes(&pool, &censeur, &VueClasses::default())
        .await
        .expect("censeur");
    assert_eq!(e.onglets.len(), 2);
    assert!(e.peut_modifier);

    cloturer_d_office(&pool, m.annee.0).await;
    let e = ecran_classes(
        &pool,
        &m.ctx,
        &VueClasses {
            annee: Some(m.annee),
            ..VueClasses::default()
        },
    )
    .await
    .expect("lecture");
    assert!(!e.peut_modifier && e.ferme.is_some());
    assert!(e.ouvrir.is_empty() && e.renvois.is_empty() && e.salles.is_empty());
    let r = creer_classes(
        &pool,
        &m.ctx,
        m.annee,
        &[DemandeClasse {
            niveau: "CM2".into(),
            serie: None,
            nom: "CM2 Z".into(),
            salle: None,
            titulaire: None,
        }],
    )
    .await;
    assert!(r.is_err());
    let f = telle_quelle(&feuille(&pool, &m, "CM2", None).await);
    assert!(
        enregistrer_programme(&pool, &m.ctx, m.annee, &f)
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = false)]
async fn une_ecole_sans_annee_sait_par_ou_commencer(pool: PgPool) {
    let ctx = commun::installer(&pool).await;
    let e = ecran_classes(&pool, &ctx, &VueClasses::default())
        .await
        .expect("écran");
    assert_eq!(e.vide.expect("vide").ecran, "reglages.annee");
}

#[sqlx::test(migrations = false)]
async fn les_types_de_salle_se_reglent_par_matiere(pool: PgPool) {
    let m = preparer(&pool).await;
    let mut d = telle_quelle(&feuille(&pool, &m, "CM2", None).await);
    let l = d
        .lignes
        .iter_mut()
        .find(|l| l.matiere == "MATH")
        .expect("maths");
    l.type_salle = Some(TypeSalle::Informatique);
    enregistrer(&pool, &m.ctx, m.annee, &d)
        .await
        .expect("salle");
    let f = feuille(&pool, &m, "CM2", None).await;
    let math = f
        .lignes
        .iter()
        .find(|l| l.matiere == "MATH")
        .expect("maths");
    assert_eq!(math.type_salle, Some(TypeSalle::Informatique));
}

/// Une école installée avant D-091 a pu garder l'enseignant sur la ligne commune (E-137) : la
/// migration le rend à la ligne de la série.
#[sqlx::test(migrations = false)]
async fn la_migration_repare_les_lignes_de_serie(pool: PgPool) {
    let m = preparer(&pool).await;
    lycee(&pool, &m).await;
    let commune = poser_programme(&pool, &m.ctx, m.annee, &demande_programme(None, "4"))
        .await
        .expect("commune");
    let sm = creer_classe(&pool, &m.ctx, m.annee, &onzieme("SM"))
        .await
        .expect("SM");
    attribuer(&pool, &m.ctx, sm, commune, m.fiche_prof)
        .await
        .expect("attribuer");
    // L'ancien service : la ligne de la série, sans toucher aux attributions.
    let serie = uuid::Uuid::now_v7();
    executer(
        &pool,
        &format!(
            "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, serie_id, matiere_id,
                                    coefficient, heures_semaine)
             SELECT '{serie}', ecole_id, annee_scolaire_id, cycle_id, niveau_id,
                    (SELECT id FROM serie WHERE code = 'SM'), matiere_id, 7, 5
               FROM programme WHERE id = '{}'",
            commune.0
        ),
    )
    .await;
    assert_eq!(ligne_enseignee(&pool, sm).await, commune.0);
    let sql = include_str!("../../../migrations/commun/20270115090000_classes_et_programme.sql");
    let (_, reparation) = sql
        .split_once("-- Les données d'avant")
        .expect("réparation");
    executer(&pool, &format!("-- {reparation}")).await;
    assert_eq!(ligne_enseignee(&pool, sm).await, serie);
}

/// Confier toute la classe pendant qu'une ligne de série se pose : le maître a la bonne ligne.
#[sqlx::test(migrations = false)]
async fn ligne_de_serie_et_classe_confiee_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    lycee(&pool, &m).await;
    poser_programme(&pool, &m.ctx, m.annee, &demande_programme(None, "4"))
        .await
        .expect("commune");
    for i in 0..10 {
        let k = creer_classe(
            &pool,
            &m.ctx,
            m.annee,
            &DemandeClasse {
                nom: format!("SM essai {i}"),
                ..onzieme("SM")
            },
        )
        .await
        .expect("classe");
        let d = DemandeConfier {
            classe: k,
            version: 1,
            maitre: m.fiche_prof,
            malgre_autre_classe: true,
        };
        let serie = demande_programme(Some("SM"), "7");
        let (x, y) = tokio::join!(
            poser_programme(&pool, &m.ctx, m.annee, &serie),
            confier_classe(&pool, &m.ctx, &d)
        );
        let x = x.expect("ligne");
        y.expect("confier");
        assert_eq!(ligne_enseignee(&pool, k).await, x.0);
        retirer_programme(&pool, &m.ctx, x, 1)
            .await
            .expect("retirer");
    }
}

/// D-108 : la 13ème année est toujours la Terminale. Une classe d'un autre niveau ne prend pas ce
/// nom, et une liste retrouve la Terminale de quelque façon qu'elle l'écrive.
#[sqlx::test(migrations = false)]
async fn la_13eme_est_toujours_la_terminale(pool: PgPool) {
    let m = preparer(&pool).await;
    lycee(&pool, &m).await;
    let d = |niveau: &str, nom: &str| DemandeOuvrir {
        niveau: niveau.into(),
        serie: Some("SM".into()),
        noms: vec![nom.into()],
    };
    let r = creer(&pool, &m.ctx, m.annee, &d("12E", "13ème SM A")).await;
    assert_eq!(
        r.as_ref().expect_err("refus").message_utilisateur(),
        "« 13ème SM A » : la 13ème année est la Terminale. Choisir ce niveau, ou un autre nom."
    );
    assert_eq!(code(r), "TREIZIEME_HORS_TERMINALE");
    // Une Terminale nommée « 13ème… » s'écrit « Tle ».
    let e = creer(&pool, &m.ctx, m.annee, &d("TERMINALE", "13ème année SM A"))
        .await
        .expect("Terminale");
    assert_eq!(e.fait.as_deref(), Some("Tle SM A est ouverte."));
    let terminale = ligne(&e, "Tle SM A").clone();
    let propose = e
        .ouvrir
        .iter()
        .find(|n| n.niveau == "TERMINALE" && n.serie.as_deref() == Some("SM"))
        .expect("niveau");
    assert!(
        propose.noms.contains(&"Tle SM B".to_owned()),
        "{:?}",
        propose.noms
    );
    let e = creer(&pool, &m.ctx, m.annee, &d("12E", "12ème SM A"))
        .await
        .expect("12ème");
    let douzieme = ligne(&e, "12ème SM A").clone();
    let modif = |nom: &str| ModificationClasse {
        nom: nom.into(),
        salle: None,
        titulaire: None,
    };
    assert_eq!(
        code(
            modifier(
                &pool,
                &m.ctx,
                m.annee,
                douzieme.classe,
                douzieme.version,
                &modif("13e année SM")
            )
            .await
        ),
        "TREIZIEME_HORS_TERMINALE"
    );

    // Renommée « 13ème… », elle reste « Tle ».
    let e = modifier(
        &pool,
        &m.ctx,
        m.annee,
        terminale.classe,
        terminale.version,
        &modif("13e SM A"),
    )
    .await
    .expect("renommer");
    ligne(&e, "Tle SM A");

    let ecrites = [
        "13ème SM A",
        "13e année SM A",
        "Tle SM A",
        "Terminale (13ème année) SM A",
        "13 SM A",
        "13ÈME ANNÉE Sciences Mathématiques A",
    ];
    let mut liste = String::from("Nom;Prénom;Sexe;Classe\n");
    for (n, c) in ecrites.iter().enumerate() {
        liste += &format!("Bah{n};Awa;F;{c}\n");
    }
    let r = controler_import(
        &pool,
        &m.ctx,
        &DemandeImport {
            nom_fichier: "terminale.csv".into(),
            contenu: liste.into_bytes(),
            ..DemandeImport::default()
        },
    )
    .await
    .expect("contrôle");
    for (l, c) in r.lignes.iter().zip(ecrites) {
        assert_eq!(l.niveau.as_deref(), Some("TERMINALE"), "{c}");
        assert_eq!(l.serie.as_deref(), Some("SM"), "{c}");
        assert_eq!(l.classe.as_deref(), Some("Tle SM A"), "{c}");
    }
    assert_eq!(r.lignes.len(), ecrites.len());
}
