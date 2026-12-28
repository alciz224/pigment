//! B31 (D-090) : l'écran « Années scolaires ».

mod commun;

use coeur::annee::calendrier::{PeriodeReglee, ReglageCalendrier, TypePondere, regler_calendrier};
use coeur::annee::{
    DemandeAnnee, ParametresAnnee, annuler_ouverture, ouvrir_annee, parametrer_annee,
};
use coeur::assiduite::{DemandeJourSansCours, ReglagesAssiduite, declarer_jour_sans_cours};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::evaluation::periodes::cloturer_periode;
use coeur::vues::annee::{
    AnneeDetail, CycleAnnee, EcranAnnees, annuler, cloturer, demarrer, ecran_annees, ouvrir,
    regler_appel, regler_cycle, regler_dates, retirer_cycle,
};
use commun::notes::*;
use commun::{cloturer_d_office, compter, decider_d_office, executer, installer, membre};
use domaine::enums::{ModeAppel, MotifJourSansCours};
use domaine::id::AnneeScolaireId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 08 - 20);

fn demande(code: &str, debut: Date, fin: Date) -> DemandeAnnee {
    DemandeAnnee {
        annee: code.into(),
        date_debut: debut,
        date_fin: fin,
    }
}

fn detail(e: &EcranAnnees) -> &AnneeDetail {
    e.choisie.as_ref().expect("une année choisie")
}

/// Ce que le formulaire renvoie si on n'y touche pas.
fn tel_quel(c: &CycleAnnee) -> ReglageCalendrier {
    let d = c
        .decoupages
        .iter()
        .find(|d| d.type_periode == c.type_periode)
        .expect("découpage");
    ReglageCalendrier {
        cycle: c.cycle.clone(),
        version: c.version,
        type_periode: c.type_periode.clone(),
        base_notation: c.base_notation.clone(),
        afficher_rang: c.afficher_rang,
        periodes: d
            .periodes
            .iter()
            .map(|p| PeriodeReglee {
                periode: p.periode.clone(),
                date_debut: p.date_debut,
                date_fin: p.date_fin,
                poids: p.poids.clone(),
            })
            .collect(),
        types: c
            .types
            .iter()
            .map(|t| TypePondere {
                type_evaluation: t.type_evaluation.clone(),
                poids: t.poids.clone(),
            })
            .collect(),
    }
}

async fn voir(pool: &PgPool, m: &Monde, a: AnneeScolaireId) -> EcranAnnees {
    ecran_annees(pool, &m.ctx, Some(a), LE)
        .await
        .expect("écran")
}

/// L'école de `preparer`, l'année démarrée.
async fn en_cours(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    let v = detail(&voir(pool, &m, m.annee).await).version;
    demarrer(pool, &m.ctx, m.annee, v, LE)
        .await
        .expect("démarrer");
    m
}

async fn suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
    ouvrir_annee(
        pool,
        &m.ctx,
        &demande("2027-2028", date!(2027 - 10 - 01), date!(2028 - 06 - 30)),
    )
    .await
    .expect("suivante")
    .id
}

#[sqlx::test(migrations = false)]
async fn une_ecole_neuve_ouvre_pose_et_demarre(pool: PgPool) {
    let ctx = installer(&pool).await;
    let e = ecran_annees(&pool, &ctx, None, LE).await.expect("vide");
    assert!(e.vide.is_some() && e.choisie.is_none());
    let o = e.ouvrir.expect("à ouvrir");
    assert_eq!(o.choix[0].annee, "2026-2027");
    let proposees: Vec<&str> = o.choix.iter().map(|c| c.annee.as_str()).collect();
    assert_eq!(proposees, ["2026-2027", "2027-2028"]);
    assert_eq!(
        (o.choix[0].date_debut, o.choix[0].date_fin),
        (date!(2026 - 10 - 01), date!(2027 - 06 - 30))
    );
    // En mars, c'est l'année déjà commencée qui se propose.
    let mars = ecran_annees(&pool, &ctx, None, date!(2027 - 03 - 01)).await;
    assert_eq!(
        mars.expect("mars").ouvrir.expect("choix").choix[0].annee,
        "2026-2027"
    );

    // Une faute de frappe d'un an ne passe pas.
    let faux = demande("2026-2027", date!(2025 - 10 - 01), date!(2027 - 06 - 30));
    assert_eq!(
        code(ouvrir(&pool, &ctx, &faux, LE).await),
        "DATES_AUTRE_ANNEE"
    );
    let e = ouvrir(
        &pool,
        &ctx,
        &demande("2026-2027", date!(2026 - 10 - 01), date!(2027 - 06 - 30)),
        LE,
    )
    .await
    .expect("ouvrir");
    assert_eq!(
        e.fait.as_deref(),
        Some("2026-2027 est ouverte. Poser maintenant le calendrier de chaque cycle.")
    );
    assert!(e.ouvrir.is_none(), "une seule année se prépare à la fois");
    let a = detail(&e);
    assert_eq!(a.etat, "En préparation");
    assert_eq!(
        a.phrase,
        "Rentrée dans 42 jours. 0 classe, 0 élève inscrit."
    );
    assert_eq!(
        a.regles.phrases_dates,
        [
            "Du 01/10/2026 au 30/06/2027.",
            "Pas de cours le dimanche.",
            "Parti sans prévenir : la direction décide après 30 jours d'absence."
        ]
    );
    let p = a.passage.as_ref().expect("démarrer");
    assert_eq!((p.action, p.obstacles.len()), ("demarrer", 0));
    assert!(
        p.a_savoir
            .contains(&"Sans calendrier, donc sans notes possibles : Primaire.".into())
    );
    let c = &a.cycles[0];
    assert!(c.alerte.is_some() && c.calendrier.is_none());
    assert_eq!(
        (c.type_periode.as_str(), c.base_notation.as_str()),
        ("TRIMESTRIEL", "20")
    );
    // Des parts égales, bout à bout, dans les deux découpages.
    assert_eq!(
        c.decoupages
            .iter()
            .map(|d| d.periodes.len())
            .collect::<Vec<_>>(),
        [3, 2]
    );
    let r = tel_quel(c);
    assert_eq!(r.periodes[0].date_debut, date!(2026 - 10 - 01));
    assert_eq!(r.periodes[2].date_fin, date!(2027 - 06 - 30));

    let (annee, version) = (a.annee, a.version);
    let e = regler_cycle(&pool, &ctx, annee, &r, LE)
        .await
        .expect("calendrier");
    assert_eq!(e.fait.as_deref(), Some("Primaire : calendrier enregistré."));
    let c = &detail(&e).cycles[0];
    assert_eq!(c.resume, "Trimestriel · notes sur 20 · rang imprimé");
    assert_eq!((c.periodes.len(), c.alerte), (3, None));
    assert_eq!(c.version, Some(1));
    let e = demarrer(&pool, &ctx, annee, version, LE)
        .await
        .expect("démarrer");
    assert_eq!(e.fait.as_deref(), Some("2026-2027 est l'année en cours."));
    assert_eq!(detail(&e).etat, "En cours");
    assert_eq!(e.resume, "Année en cours : 2026-2027");
}

/// Deux années ouvertes : l'ancienne reste montrée d'abord, la nouvelle reprend tout.
#[sqlx::test(migrations = false)]
async fn la_suivante_se_prepare_pendant_l_annee(pool: PgPool) {
    let m = en_cours(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let e = ecran_annees(&pool, &m.ctx, None, LE).await.expect("écran");
    let o = e.ouvrir.as_ref().expect("suivante");
    assert_eq!(o.bouton, "Ouvrir 2027-2028");
    assert_eq!(o.choix.len(), 1, "pas de saut d'année");
    assert_eq!(
        (o.choix[0].date_debut, o.choix[0].date_fin),
        (date!(2027 - 10 - 01), date!(2028 - 06 - 30))
    );
    assert_eq!(
        o.a_savoir[0],
        "Le programme de 2026-2027 est repris (2 matières) ; il se corrige ensuite."
    );
    assert!(o.a_savoir[1].starts_with("Les frais sont repris (1 tarif)"));

    // Sur les dates de l'année en cours : refusé.
    let dessus = demande("2027-2028", date!(2027 - 06 - 15), date!(2028 - 06 - 30));
    assert_eq!(
        code(ouvrir(&pool, &m.ctx, &dessus, LE).await),
        "ANNEES_CHEVAUCHEES"
    );
    let e = ouvrir(
        &pool,
        &m.ctx,
        &demande("2027-2028", o.choix[0].date_debut, o.choix[0].date_fin),
        LE,
    )
    .await
    .expect("ouvrir");
    assert_eq!(
        e.fait.as_deref(),
        Some(
            "2027-2028 est ouverte. Repris : 2 matières au programme et 1 tarif. Poser maintenant le calendrier de chaque cycle."
        )
    );
    let a = detail(&e);
    assert_eq!(a.libelle, "2027-2028");
    assert_eq!(
        a.passage.as_ref().expect("démarrer").obstacles[0].phrase,
        "2026-2027 est encore en cours : la clôturer d'abord."
    );
    // Le calendrier de l'année d'avant, un an plus tard : T1 et T2 repris, T3 dans la place libre.
    let c = &a.cycles[0];
    assert_eq!(
        c.a_savoir,
        ["Repris de l'année d'avant, un an plus tard : à corriger si besoin."]
    );
    let r = tel_quel(c);
    let dates: Vec<_> = r
        .periodes
        .iter()
        .map(|p| (p.date_debut, p.date_fin))
        .collect();
    assert_eq!(
        dates,
        [
            (date!(2027 - 10 - 01), date!(2027 - 12 - 20)),
            (date!(2028 - 01 - 05), date!(2028 - 03 - 31)),
            (date!(2028 - 04 - 01), date!(2028 - 06 - 30)),
        ]
    );
    let poids: Vec<_> = r
        .types
        .iter()
        .filter(|t| !t.poids.is_empty())
        .map(|t| (t.type_evaluation.as_str(), t.poids.as_str()))
        .collect();
    assert_eq!(poids, [("COMPO", "2"), ("DEVOIR", "1")]);
    assert_eq!(
        code(demarrer(&pool, &m.ctx, a.annee, a.version, LE).await),
        "ANNEE_DEJA_EN_COURS"
    );
    regler_cycle(&pool, &m.ctx, a.annee, &r, LE)
        .await
        .expect("calendrier");
    // Sans rien choisir, l'écran montre l'année de travail : l'ancienne.
    let e = ecran_annees(&pool, &m.ctx, None, LE).await.expect("écran");
    assert_eq!(detail(&e).annee, m.annee);
    let actifs: Vec<_> = e
        .annees
        .iter()
        .map(|a| (a.libelle.as_str(), a.actif))
        .collect();
    assert_eq!(actifs, [("2027-2028", false), ("2026-2027", true)]);
}

/// L'école travaille sans avoir jamais appuyé sur « démarrer » : la suivante s'ouvre quand même,
/// mais ne démarre pas en sautant l'ancienne, qui ne pourrait plus se clôturer.
#[sqlx::test(migrations = false)]
async fn une_annee_jamais_demarree_ne_se_saute_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    let avant = ecran_annees(&pool, &m.ctx, None, LE).await.expect("écran");
    assert!(avant.ouvrir.is_none(), "elle se prépare encore");
    let e = ecran_annees(&pool, &m.ctx, None, date!(2027 - 05 - 02))
        .await
        .expect("écran");
    assert_eq!(e.ouvrir.expect("suivante").choix[0].annee, "2027-2028");
    let s = suivante(&pool, &m).await;
    let e = voir(&pool, &m, s).await;
    let a = detail(&e);
    assert_eq!(
        a.passage.as_ref().expect("démarrer").obstacles[0].phrase,
        "2026-2027 n'a jamais été démarrée : la démarrer, puis la clôturer d'abord."
    );
    assert_eq!(
        code(demarrer(&pool, &m.ctx, s, a.version, LE).await),
        "ANNEE_PRECEDENTE_OUVERTE"
    );
    // L'ancienne, elle, démarre toujours, même avec la suivante ouverte.
    let v = detail(&voir(&pool, &m, m.annee).await).version;
    demarrer(&pool, &m.ctx, m.annee, v, LE)
        .await
        .expect("démarrer l'ancienne");
}

/// Les périodes se déplacent ensemble, sans jamais laisser une évaluation dehors.
#[sqlx::test(migrations = false)]
async fn corriger_un_calendrier(pool: PgPool) {
    let m = preparer(&pool).await;
    evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 12 - 15)).await;
    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    assert_eq!(
        c.alerte,
        Some("Des périodes manquent : la moyenne de l'année serait incomplète.")
    );
    assert!(c.decoupage_fixe && !c.base_fixe && !c.poids_fixes && !c.peut_retirer);
    let depart = tel_quel(&c);
    assert_eq!(depart.periodes[2].date_debut, date!(2027 - 04 - 01));
    let regler = async |r: &ReglageCalendrier| regler_calendrier(&pool, &m.ctx, m.annee, r).await;

    // La fin du premier trimestre recule sur le deuxième, qui recule aussi : d'un seul coup.
    let mut r = depart.clone();
    r.periodes[0].date_fin = date!(2027 - 01 - 15);
    r.periodes[1].date_debut = date!(2027 - 01 - 16);
    r.periodes[2].poids = "2".into();
    r.base_notation = "10".into();
    r.types
        .iter_mut()
        .find(|t| t.type_evaluation == "INTERRO")
        .expect("interrogation")
        .poids = "0,5".into();
    regler(&r).await.expect("corriger");
    assert_eq!(
        code(regler(&r).await),
        "MODIFIEE_ENTRE_TEMPS",
        "l'ancienne version"
    );
    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    assert_eq!(c.resume, "Trimestriel · notes sur 10 · rang imprimé");
    assert_eq!(c.periodes[0].dates, "du 01/10/2026 au 15/01/2027");
    assert_eq!(c.periodes[2].poids.as_deref(), Some("compte 2"));
    assert_eq!(
        c.poids.as_deref(),
        Some("Composition compte 2, Devoir compte 1 et Interrogation compte 0,5.")
    );
    // Et dans l'autre sens.
    let mut r = tel_quel(&c);
    r.periodes[0].date_fin = date!(2026 - 12 - 20);
    r.periodes[1].date_debut = date!(2026 - 12 - 21);
    regler(&r).await.expect("revenir");

    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    let refuse = async |f: &dyn Fn(&mut ReglageCalendrier)| {
        let mut r = tel_quel(&c);
        f(&mut r);
        code(regler(&r).await)
    };
    // Le devoir du 15 décembre resterait dehors.
    assert_eq!(
        refuse(&|r| r.periodes[0].date_fin = date!(2026 - 12 - 10)).await,
        "PERIODE_RETRECIE"
    );
    assert_eq!(
        refuse(&|r| r.periodes[1].date_debut = date!(2026 - 12 - 01)).await,
        "PERIODES_CHEVAUCHEES"
    );
    assert_eq!(
        refuse(&|r| r.periodes[2].date_fin = date!(2027 - 07 - 30)).await,
        "PERIODE_HORS_ANNEE"
    );
    assert_eq!(
        refuse(&|r| {
            r.periodes.pop();
        })
        .await,
        "PERIODES_INCOMPLETES"
    );
    assert_eq!(
        refuse(&|r| r.types[1].poids = String::new()).await,
        "PONDERATION_UTILISEE"
    );
    let semestres = |r: &mut ReglageCalendrier| {
        r.type_periode = "SEMESTRIEL".into();
        r.periodes = c.decoupages[1]
            .periodes
            .iter()
            .map(|p| PeriodeReglee {
                periode: p.periode.clone(),
                date_debut: p.date_debut,
                date_fin: p.date_fin,
                poids: "1".into(),
            })
            .collect();
    };
    assert_eq!(refuse(&semestres).await, "PERIODE_UTILISEE");
    assert_eq!(
        compter(
            &pool,
            "SELECT version FROM calendrier WHERE deleted_at IS NULL"
        )
        .await,
        3,
        "un refus n'écrit rien"
    );

    // Première période clôturée, avec ses bulletins : ses dates, la base et rien d'autre se figent.
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    assert!(c.base_fixe && c.decoupages[0].periodes[0].fixe && !c.decoupages[0].periodes[1].fixe);
    let refuse = async |f: &dyn Fn(&mut ReglageCalendrier)| {
        let mut r = tel_quel(&c);
        f(&mut r);
        code(regler_calendrier(&pool, &m.ctx, m.annee, &r).await)
    };
    assert_eq!(
        refuse(&|r| r.base_notation = "20".into()).await,
        "BASE_UTILISEE"
    );
    assert_eq!(
        refuse(&|r| r.periodes[0].date_fin = date!(2026 - 12 - 18)).await,
        "PERIODE_CLOTUREE"
    );
    let mut r = tel_quel(&c);
    r.periodes[1].date_fin = date!(2027 - 03 - 20);
    r.afficher_rang = false;
    regler(&r).await.expect("le reste se corrige encore");

    // Des décisions prises : le poids d'une période ne change plus, une date encore ouverte oui.
    decider_d_office(&pool).await;
    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    assert!(c.poids_fixes);
    let mut r = tel_quel(&c);
    r.periodes[2].poids = "3".into();
    assert_eq!(code(regler(&r).await), "POIDS_FIGES");
}

/// Des classes, mais rien de noté : on passe encore des trimestres aux semestres.
#[sqlx::test(migrations = false)]
async fn changer_de_decoupage_avant_les_notes(pool: PgPool) {
    let m = preparer(&pool).await;
    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    let mut r = tel_quel(&c);
    r.type_periode = "SEMESTRIEL".into();
    // Des trimestres dans un calendrier semestriel : refusé.
    assert_eq!(
        code(regler_calendrier(&pool, &m.ctx, m.annee, &r).await),
        "PERIODES_INCOMPLETES"
    );
    r.periodes = c.decoupages[1]
        .periodes
        .iter()
        .map(|p| PeriodeReglee {
            periode: p.periode.clone(),
            date_debut: p.date_debut,
            date_fin: p.date_fin,
            poids: String::new(),
        })
        .collect();
    regler_cycle(&pool, &m.ctx, m.annee, &r, LE)
        .await
        .expect("semestres");
    let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
    assert_eq!(
        (c.type_periode.as_str(), c.periodes.len()),
        ("SEMESTRIEL", 2)
    );
    assert_eq!(c.periodes[0].libelle, "1er semestre");
    // Retour aux trimestres : trois périodes neuves.
    let mut r = tel_quel(&c);
    r.type_periode = "TRIMESTRIEL".into();
    r.periodes = c.decoupages[0]
        .periodes
        .iter()
        .map(|p| PeriodeReglee {
            periode: p.periode.clone(),
            date_debut: p.date_debut,
            date_fin: p.date_fin,
            poids: "1".into(),
        })
        .collect();
    regler_calendrier(&pool, &m.ctx, m.annee, &r)
        .await
        .expect("trimestres");
    // La base garde la règle même sans le service.
    let e = commun::refus(
        &pool,
        "UPDATE calendrier SET type_periode_id = (SELECT id FROM type_periode WHERE code = 'SEMESTRIEL')",
    )
    .await;
    assert_eq!(e.code(), "PERIODE_AUTRE_DECOUPAGE");
}

/// Les obstacles se disent avant ; une fois levés, l'année se clôture et la suivante se montre.
#[sqlx::test(migrations = false)]
async fn cloturer_dit_ce_qui_manque(pool: PgPool) {
    let m = en_cours(&pool).await;
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = NULL, reparti_le = NULL, suffixe_homonyme = NULL WHERE id = '{}'",
            m.eleves[2].0
        ),
    )
    .await;
    let e = voir(&pool, &m, m.annee).await;
    let p = detail(&e).passage.clone().expect("clôturer");
    let dits: Vec<_> = p
        .obstacles
        .iter()
        .map(|o| (o.phrase.as_str(), o.ecran))
        .collect();
    assert_eq!(
        dits,
        [
            ("2 périodes ne sont pas clôturées.", "notes.cloturer"),
            ("1 élève n'a pas de classe.", "eleves.classes"),
            (
                "3 élèves n'ont pas de décision de fin d'année.",
                "notes.fin_d_annee"
            ),
        ]
    );
    assert_eq!(
        p.a_savoir[0],
        "L'année finit le 30/06/2027 : la clôturer si les cours sont vraiment terminés."
    );
    assert_eq!(
        code(cloturer(&pool, &m.ctx, m.annee, detail(&e).version, LE).await),
        "INSCRIPTIONS_NON_REPARTIES"
    );
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = '{}', reparti_le = date_entree WHERE id = '{}'",
            m.cm2a.0, m.eleves[2].0
        ),
    )
    .await;
    executer(&pool, "UPDATE calendrier_periode SET cloturee = true").await;
    decider_d_office(&pool).await;
    executer(
        &pool,
        "UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL",
    )
    .await;
    let s = suivante(&pool, &m).await;
    let e = voir(&pool, &m, m.annee).await;
    let p = detail(&e).passage.clone().expect("clôturer");
    assert!(p.obstacles.is_empty(), "{:?}", p.obstacles);
    assert!(
        p.a_savoir.contains(
            &"3 élèves attendent le résultat de l'examen : il s'enregistre aussi après la clôture."
                .into()
        )
    );
    let e = cloturer(&pool, &m.ctx, m.annee, detail(&e).version, LE)
        .await
        .expect("clôturer");
    assert_eq!(
        e.fait.as_deref(),
        Some("2026-2027 est clôturée. 2027-2028 peut maintenant démarrer.")
    );
    let a = detail(&e);
    assert_eq!(a.annee, s);
    assert!(a.passage.as_ref().expect("démarrer").obstacles.is_empty());
    // Clôturée : elle se lit, rien ne s'y règle.
    let vieille = voir(&pool, &m, m.annee).await;
    let v = detail(&vieille);
    assert!(v.passage.is_none() && !v.peut_regler && !v.peut_annuler);
    assert!(v.cycles[0].decoupages.is_empty() && !v.cycles[0].peut_retirer);
    assert_eq!(v.cycles[0].periodes[0].etat, "Clôturée");
}

/// Une année ouverte par erreur disparaît avec ce qu'elle avait repris, et se rouvre.
#[sqlx::test(migrations = false)]
async fn annuler_une_ouverture(pool: PgPool) {
    let m = en_cours(&pool).await;
    assert_eq!(
        code(
            annuler_ouverture(
                &pool,
                &m.ctx,
                m.annee,
                detail(&voir(&pool, &m, m.annee).await).version
            )
            .await
        ),
        "ANNEE_DEMARREE"
    );
    let s = suivante(&pool, &m).await;
    let e = voir(&pool, &m, s).await;
    let a = detail(&e).clone();
    assert!(a.peut_annuler);
    let e = regler_cycle(&pool, &m.ctx, s, &tel_quel(&a.cycles[0]), LE)
        .await
        .expect("calendrier");
    assert!(detail(&e).cycles[0].peut_retirer);
    let e = annuler(&pool, &m.ctx, s, a.version, LE)
        .await
        .expect("annuler");
    assert_eq!(
        e.fait.as_deref(),
        Some("L'ouverture de 2027-2028 est annulée.")
    );
    assert_eq!(detail(&e).annee, m.annee);
    for t in [
        "programme",
        "calendrier",
        "calendrier_periode",
        "ponderation",
    ] {
        let n = compter(
            &pool,
            &format!(
                "SELECT count(*) FROM {t} WHERE annee_scolaire_id = '{}' AND deleted_at IS NULL",
                s.0
            ),
        )
        .await;
        assert_eq!(n, 0, "{t}");
    }
    // Rouverte, puis une classe : l'annulation est refusée, par le service comme par la base.
    let s = suivante(&pool, &m).await;
    let a = detail(&voir(&pool, &m, s).await).clone();
    regler_cycle(&pool, &m.ctx, s, &tel_quel(&a.cycles[0]), LE)
        .await
        .expect("calendrier");
    let k = classe(&pool, &m.ctx, s, "CM2 A").await;
    let a = detail(&voir(&pool, &m, s).await).clone();
    assert!(!a.peut_annuler && !a.cycles[0].peut_retirer);
    let c = code(annuler_ouverture(&pool, &m.ctx, s, a.version).await);
    assert_eq!(c, "ANNEE_UTILISEE");
    let r = commun::refus(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET deleted_at = now() WHERE id = '{}'",
            s.0
        ),
    )
    .await;
    assert_eq!(r.code(), "ANNEE_UTILISEE");
    executer(
        &pool,
        &format!("UPDATE classe SET deleted_at = now() WHERE id = '{}'", k.0),
    )
    .await;
    let c = &detail(&voir(&pool, &m, s).await).cycles[0].clone();
    let e = retirer_cycle(
        &pool,
        &m.ctx,
        s,
        c.calendrier.expect("id"),
        c.version.expect("version"),
        LE,
    )
    .await
    .expect("retirer");
    assert!(detail(&e).cycles[0].calendrier.is_none());
}

#[sqlx::test(migrations = false)]
async fn dates_et_regles_de_l_annee(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = async || detail(&voir(&pool, &m, m.annee).await).version;
    let p = |debut, fin| ParametresAnnee {
        date_debut: debut,
        date_fin: fin,
        jours_de_repos: vec![5, 7],
        delai_abandon_jours: 20,
    };
    declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            date_debut: date!(2027 - 05 - 01),
            date_fin: date!(2027 - 05 - 01),
            demi_journee: None,
            cycle: None,
            motif: MotifJourSansCours::Ferie,
            libelle: "Fête du travail".into(),
        },
    )
    .await
    .expect("férié");
    let court = p(date!(2026 - 10 - 01), date!(2027 - 04 - 15));
    assert_eq!(
        code(parametrer_annee(&pool, &m.ctx, m.annee, v().await, &court).await),
        "ANNEE_RETRECIE"
    );
    let faux = p(date!(2026 - 10 - 01), date!(2028 - 06 - 30));
    assert_eq!(
        code(parametrer_annee(&pool, &m.ctx, m.annee, v().await, &faux).await),
        "DATES_AUTRE_ANNEE"
    );
    let bon = p(date!(2026 - 10 - 01), date!(2027 - 05 - 31));
    let e = regler_dates(&pool, &m.ctx, m.annee, v().await, &bon, LE)
        .await
        .expect("dates");
    assert_eq!(
        detail(&e).regles.phrases_dates[1],
        "Pas de cours les vendredi et dimanche."
    );

    let r = ReglagesAssiduite {
        mode_appel: ModeAppel::Cours,
        delai_justification_jours: 3,
        seuil_alerte_absences: Some(6),
        afficher_absences_bulletin: true,
        transmettre_absences_transfert: false,
    };
    let e = regler_appel(&pool, &m.ctx, m.annee, v().await, &r, LE)
        .await
        .expect("appel");
    assert_eq!(
        detail(&e).regles.phrases_appel,
        [
            "Appel : à chaque cours.",
            "Une absence se justifie dans les 3 jours.",
            "Alerte dès 6 demi-journées non justifiées dans une période.",
            "Absences écrites sur le bulletin, non écrites dans le dossier de transfert."
        ]
    );
}

/// Le censeur règle les calendriers, pas l'année ; un enseignant n'ouvre pas l'écran.
#[sqlx::test(migrations = false)]
async fn chacun_selon_ses_droits(pool: PgPool) {
    let m = preparer(&pool).await;
    assert_eq!(
        code(ecran_annees(&pool, &m.prof, None, LE).await),
        "INTERDIT"
    );
    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let e = ecran_annees(&pool, &censeur, None, LE)
        .await
        .expect("censeur");
    let a = detail(&e);
    assert!(e.ouvrir.is_none() && a.passage.is_none() && !a.peut_regler && !a.peut_annuler);
    assert!(!a.cycles[0].decoupages.is_empty());
    regler_cycle(&pool, &censeur, a.annee, &tel_quel(&a.cycles[0]), LE)
        .await
        .expect("calendrier");
    assert_eq!(
        code(annuler_ouverture(&pool, &censeur, a.annee, a.version).await),
        "INTERDIT"
    );
}

/// Un cycle ajouté en cours d'année attend son calendrier ; l'année clôturée ne le montre pas.
#[sqlx::test(migrations = false)]
async fn un_cycle_ajoute_attend_son_calendrier(pool: PgPool) {
    let m = preparer(&pool).await;
    ajouter_cycles(&pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    let e = voir(&pool, &m, m.annee).await;
    let c = &detail(&e).cycles;
    assert_eq!(c.len(), 2);
    assert_eq!(c[1].resume, "Pas encore de calendrier.");
    cloturer_d_office(&pool, m.annee.0).await;
    assert_eq!(detail(&voir(&pool, &m, m.annee).await).cycles.len(), 1);
}

/// Une évaluation et une période raccourcie au même moment : jamais l'évaluation dehors.
#[sqlx::test(migrations = false)]
async fn evaluation_et_correction_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    let jour = date!(2026 - 12 - 15);
    for tour in 0..8u64 {
        let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
        let mut court = tel_quel(&c);
        court.periodes[0].date_fin = date!(2026 - 12 - 10);
        let attendre = |n: u64| tokio::time::sleep(std::time::Duration::from_millis(n));
        let d = commun::notes::demande(m.maths, "DEVOIR", "Contrôle", jour, "20");
        let (a, b) = tokio::join!(
            async {
                attendre(tour % 4).await;
                regler_calendrier(&pool, &m.ctx, m.annee, &court).await
            },
            async {
                attendre((tour + 2) % 4).await;
                coeur::evaluation::creer_evaluation(&pool, &m.ctx, &d).await
            }
        );
        assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
        let dehors = compter(
            &pool,
            "SELECT count(*) FROM evaluation e JOIN calendrier_periode p ON p.id = e.calendrier_periode_id
              WHERE e.deleted_at IS NULL AND e.date NOT BETWEEN p.date_debut AND p.date_fin",
        )
        .await;
        assert_eq!(dehors, 0);
        executer(
            &pool,
            "UPDATE evaluation SET deleted_at = now() WHERE deleted_at IS NULL",
        )
        .await;
        let c = detail(&voir(&pool, &m, m.annee).await).cycles[0].clone();
        let mut long = tel_quel(&c);
        long.periodes[0].date_fin = date!(2026 - 12 - 20);
        regler_calendrier(&pool, &m.ctx, m.annee, &long)
            .await
            .expect("remettre");
    }
}

/// Deux personnes posent le calendrier du même cycle : une seule passe, l'autre relit.
#[sqlx::test(migrations = false)]
async fn deux_calendriers_simultanes(pool: PgPool) {
    let m = preparer(&pool).await;
    let s = suivante(&pool, &m).await;
    for _ in 0..6 {
        let c = detail(&voir(&pool, &m, s).await).cycles[0].clone();
        let r = tel_quel(&c);
        let (a, b) = tokio::join!(
            regler_calendrier(&pool, &m.ctx, s, &r),
            regler_calendrier(&pool, &m.ctx, s, &r)
        );
        assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
        let perdant = code(if a.is_ok() { b } else { a });
        assert!(
            ["MODIFIEE_ENTRE_TEMPS", "CALENDRIER_DEJA_OUVERT"].contains(&perdant.as_str()),
            "{perdant}"
        );
        assert_eq!(
            compter(&pool, &format!("SELECT count(*) FROM calendrier_periode WHERE annee_scolaire_id = '{}' AND deleted_at IS NULL", s.0)).await,
            3
        );
    }
}

/// On annule l'ouverture pendant qu'une classe s'y crée : jamais de classe dans une année annulée.
#[sqlx::test(migrations = false)]
async fn annulation_et_classe_simultanees(pool: PgPool) {
    let m = en_cours(&pool).await;
    for tour in 0..8u64 {
        let s = suivante(&pool, &m).await;
        let a = detail(&voir(&pool, &m, s).await).clone();
        regler_cycle(&pool, &m.ctx, s, &tel_quel(&a.cycles[0]), LE)
            .await
            .expect("calendrier");
        let classe = coeur::annee::classes::DemandeClasse {
            niveau: "CM2".into(),
            serie: None,
            nom: "CM2 A".into(),
            salle: None,
            titulaire: None,
        };
        let attendre = |n: u64| tokio::time::sleep(std::time::Duration::from_millis(n));
        let (x, y) = tokio::join!(
            async {
                attendre(tour % 4).await;
                annuler_ouverture(&pool, &m.ctx, s, a.version).await
            },
            async {
                attendre((tour + 2) % 4).await;
                coeur::annee::classes::creer_classe(&pool, &m.ctx, s, &classe).await
            }
        );
        assert!(x.is_ok() != y.is_ok(), "{x:?} {y:?}");
        executer(
            &pool,
            &format!(
                "UPDATE classe SET deleted_at = now() WHERE annee_scolaire_id = '{}'",
                s.0
            ),
        )
        .await;
        if x.is_err() {
            annuler_ouverture(&pool, &m.ctx, s, a.version)
                .await
                .expect("annuler ensuite");
        }
        // La base le garde aussi, sans le service.
        let directe = format!(
            "INSERT INTO jour_sans_cours (id, ecole_id, annee_scolaire_id, date_debut, date_fin, motif)
             SELECT gen_random_uuid(), ecole_id, id, '2027-11-01', '2027-11-01', 'ferie'
               FROM annee_scolaire WHERE id = '{}'",
            s.0
        );
        assert_eq!(commun::refus(&pool, &directe).await.code(), "ANNEE_ANNULEE");
    }
}
