//! B29 (D-088) : l'écran « Décisions de fin d'année ».

mod commun;

use coeur::accueil::aujourdhui;
use coeur::annee::cloturer_annee;
use coeur::evaluation::decisions::LigneDecision;
use coeur::evaluation::notes::{LigneNote, saisir_notes};
use coeur::evaluation::periodes::{cloturer_periode, fermer_reouverture, rouvrir_periode};
use coeur::vues::fin_annee::{
    EcranFinAnnee, GroupeDecisions, LigneFinAnnee, VueDecisions, choisir, confirmer,
    ecran_fin_annee,
};
use commun::notes::*;
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::DecisionFinAnnee::{self, Admis, EnAttenteExamen, Redouble};
use domaine::enums::StatutNote;
use domaine::id::{ClasseId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2027 - 06 - 20);

/// CM2 n'est plus le dernier niveau du primaire : on y est admis ou l'on redouble. Le suivant
/// est CM1, déplacé après lui.
async fn sans_examen(pool: &PgPool) {
    executer(pool, "UPDATE niveau SET ordre = 99 WHERE code = 'CM1'").await;
}

fn vue(classe: ClasseId, groupe: GroupeDecisions) -> VueDecisions {
    VueDecisions {
        classe: Some(classe),
        groupe: Some(groupe),
        ..Default::default()
    }
}

async fn voir(pool: &PgPool, m: &Monde) -> EcranFinAnnee {
    let mut tous = vue(m.cm2a, GroupeDecisions::Tous);
    tous.annee = Some(m.annee);
    ecran_fin_annee(pool, &m.ctx, &tous).await.expect("écran")
}

fn de(e: &EcranFinAnnee, i: InscriptionId) -> &LigneFinAnnee {
    e.lignes
        .iter()
        .find(|l| l.inscription == i)
        .expect("la ligne")
}

fn envoi(l: &LigneFinAnnee, decision: DecisionFinAnnee) -> LigneDecision {
    LigneDecision {
        inscription: l.inscription,
        decision,
        niveau_suivant: None,
        serie_suivante: None,
        observation: None,
        version: l.version,
    }
}

async fn decide(
    pool: &PgPool,
    m: &Monde,
    i: InscriptionId,
    d: DecisionFinAnnee,
    le: Date,
) -> Result<EcranFinAnnee, coeur::Erreur> {
    let e = voir(pool, m).await;
    let tous = vue(m.cm2a, GroupeDecisions::Tous);
    choisir(pool, &m.ctx, &tous, m.cm2a, envoi(de(&e, i), d), le).await
}

/// Le nombre de décisions en base.
async fn prises(pool: &PgPool) -> i64 {
    compter(
        pool,
        "SELECT count(*) FROM decision_fin_annee WHERE deleted_at IS NULL",
    )
    .await
}

#[sqlx::test(migrations = false)]
async fn avant_la_derniere_cloture(pool: PgPool) {
    let m = preparer(&pool).await;
    sans_examen(&pool).await;
    une_annee_notee(&pool, &m, false).await;
    let e = voir(&pool, &m).await;
    assert!(e.nature.contains("Reste : 2e trimestre."), "{}", e.nature);
    assert_eq!(e.suite.as_ref().map(|s| s.ecran), Some("notes.cloturer"));
    assert!(e.a_confirmer.is_none() && e.cartes.is_empty());
    let bah = de(&e, m.eleves[0]);
    assert!(bah.etat.is_none() && !bah.modifiable && !bah.a_decider);
    assert_eq!(bah.moyenne.as_deref(), Some("12,00"));
    // Rien ne se confirme, même en l'envoyant quand même.
    assert_eq!(
        code(decide(&pool, &m, m.eleves[0], Admis, LE).await),
        "PERIODES_NON_CLOTUREES"
    );
    let carte = |a: &coeur::accueil::Aujourdhui| {
        a.cartes
            .iter()
            .find(|c| c.code == "decisions")
            .map(|c| c.nombre)
    };
    let a = aujourdhui(&pool, &m.ctx, LE).await.expect("accueil");
    assert_eq!(carte(&a), None);
    cloturer_periode(&pool, &m.ctx, m.t2, true)
        .await
        .expect("T2");
    let a = aujourdhui(&pool, &m.ctx, LE).await.expect("accueil");
    assert_eq!(carte(&a), Some(3));
    let r = rouvrir_periode(&pool, &m.ctx, m.t2, m.cm2a, "Erreur").await;
    r.expect("rouvrir");
    let a = aujourdhui(&pool, &m.ctx, LE).await.expect("accueil");
    assert_eq!(carte(&a), None, "classe rouverte : pas encore");
    let e = voir(&pool, &m).await;
    assert!(e.nature.starts_with("Classe rouverte"), "{}", e.nature);
    assert!(e.a_confirmer.is_none());
}

#[sqlx::test(migrations = false)]
async fn confirmer_puis_un_par_un(pool: PgPool) {
    let m = preparer(&pool).await;
    sans_examen(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET redoublant = true WHERE id = '{}'",
            camara.0
        ),
    )
    .await;
    // Sans rien demander : la première classe où il reste à décider.
    let e = ecran_fin_annee(&pool, &m.ctx, &VueDecisions::default())
        .await
        .expect("écran");
    assert_eq!(e.classe, Some(m.cm2a));
    assert_eq!(e.classes[0].libelle, "CM2 A · 3 à décider");
    assert_eq!(e.classes[0].groupe, "Primaire · CM2");
    let etats: Vec<_> = e
        .lignes
        .iter()
        .map(|l| (l.rang.as_deref(), l.etat.as_deref()))
        .collect();
    assert_eq!(
        etats,
        [
            (Some("1re"), Some("Proposition : admise en CM1")),
            (Some("2e"), Some("Proposition : redouble")),
            (None, Some("À décider")),
        ]
    );
    let l = de(&e, bah);
    let periodes: Vec<_> = l.periodes.iter().map(|p| p.moyenne.as_str()).collect();
    assert_eq!(
        (periodes, l.moyenne.as_deref()),
        (vec!["12,00", "14,00"], Some("13,00"))
    );
    assert_eq!(de(&e, camara).infos, ["Redouble déjà cette année"]);
    let p = e.a_confirmer.clone().expect("à confirmer");
    assert_eq!(p.appel, "Confirmer les 2 propositions");
    assert_eq!(p.a_savoir[0], "1 élève passe en CM1.");
    assert_eq!(
        p.a_savoir[1],
        "1 élève redouble : moins de 10 de moyenne sur l'année."
    );
    assert!(
        p.a_savoir[2].starts_with("1 élève reste"),
        "{:?}",
        p.a_savoir
    );

    // Une proposition différente de celle du moteur ne passe pas par ce geste.
    let mut fausses = p.vues.clone();
    fausses[0].decision = Redouble;
    let e = confirmer(&pool, &m.ctx, m.cm2a, &fausses, LE)
        .await
        .expect("confirmer");
    assert_eq!(
        e.fait.as_deref(),
        Some("1 décision enregistrée. 1 élève a changé entre-temps : à regarder de nouveau.")
    );
    assert_eq!(prises(&pool).await, 1);
    // Renvoyer la même demande n'écrit rien de plus (double clic).
    let e = confirmer(&pool, &m.ctx, m.cm2a, &p.vues, LE)
        .await
        .expect("confirmer");
    assert!(
        e.fait
            .as_deref()
            .is_some_and(|f| f.starts_with("1 décision enregistrée. 1 élève"))
    );
    assert_eq!(prises(&pool).await, 2);
    assert_eq!(de(&e, bah).etat.as_deref(), Some("Admise en CM1"));
    assert!(e.a_confirmer.is_none());

    // Diallo, sans moyenne : un choix, une observation. Un saut de classe se choisit aussi.
    let e = ecran_fin_annee(&pool, &m.ctx, &vue(m.cm2a, GroupeDecisions::ADecider))
        .await
        .expect("à décider");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.niveaux[0].code, "CM1");
    let mut x = envoi(&e.lignes[0], Admis);
    x.niveau_suivant = Some("7E".into());
    x.observation = Some("Malade toute l'année".into());
    let a_decider = vue(m.cm2a, GroupeDecisions::ADecider);
    let e = choisir(&pool, &m.ctx, &a_decider, m.cm2a, x.clone(), LE)
        .await
        .expect("choisir");
    assert!(
        e.fait
            .as_deref()
            .is_some_and(|f| f.ends_with(": admise en 7ème Année.")),
        "{:?}",
        e.fait
    );
    assert_eq!(
        e.vide.as_deref(),
        Some("Tous les élèves ont leur décision.")
    );
    assert_eq!(
        e.nature,
        "Toutes les décisions de l'école sont prises : l'année peut se clôturer."
    );
    // La même feuille renvoyée : quelqu'un a déjà décidé.
    assert_eq!(
        code(choisir(&pool, &m.ctx, &a_decider, m.cm2a, x, LE).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Une décision se change ; ce que l'on avait choisi est montré d'abord.
    let e = voir(&pool, &m).await;
    let l = de(&e, diallo);
    assert_eq!((l.niveau.as_deref(), l.version), (Some("7E"), Some(1)));
    assert_eq!(l.observation.as_deref(), Some("Malade toute l'année"));
    let e = decide(&pool, &m, diallo, Redouble, LE)
        .await
        .expect("changer");
    assert_eq!(de(&e, diallo).etat.as_deref(), Some("Redouble"));
    assert_eq!(prises(&pool).await, 3);
    // Après la fin de l'année, la décision est datée de son dernier jour.
    decide(&pool, &m, diallo, Admis, date!(2027 - 07 - 10))
        .await
        .expect("juillet");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM decision_fin_annee WHERE date_decision = '2027-06-30'"
        )
        .await,
        1
    );
}

/// L'autre classe attend encore : on y va ; un élève sans classe se dit.
#[sqlx::test(migrations = false)]
async fn la_classe_suivante(pool: PgPool) {
    let m = preparer(&pool).await;
    let ailleurs = eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    une_annee_notee(&pool, &m, true).await;
    let p = voir(&pool, &m).await.a_confirmer.expect("propositions");
    // Le CM2 finit le primaire : tous attendent l'examen, même sans moyenne.
    assert_eq!(p.a_savoir[0], "3 élèves attendent le résultat de l'examen.");
    let e = confirmer(&pool, &m.ctx, m.cm2a, &p.vues, LE)
        .await
        .expect("confirmer");
    assert_eq!(e.ailleurs.len(), 1);
    assert_eq!(e.ailleurs[0].bouton, "Ouvrir CM2 B");
    assert_eq!(
        e.ailleurs[0].phrase,
        "Dans l'école, 1 élève attend encore une décision (1 classe)."
    );
    let e = ecran_fin_annee(&pool, &m.ctx, &VueDecisions::default())
        .await
        .expect("écran");
    assert_eq!(e.classe, Some(m.cm2b), "la classe où il reste à faire");
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = NULL, reparti_le = NULL WHERE id = '{}'",
            ailleurs.0
        ),
    )
    .await;
    let e = voir(&pool, &m).await;
    assert!(
        e.nature.contains("1 élève est encore sans classe"),
        "{}",
        e.nature
    );
}

/// D46 : après une réouverture, ce qui change vraiment est à revoir ; le reste se met à jour.
#[sqlx::test(migrations = false)]
async fn apres_une_reouverture(pool: PgPool) {
    let m = preparer(&pool).await;
    sans_examen(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let [bah, camara, _] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let p = voir(&pool, &m).await.a_confirmer.expect("propositions");
    confirmer(&pool, &m.ctx, m.cm2a, &p.vues, LE)
        .await
        .expect("confirmer");
    let mut x = envoi(de(&voir(&pool, &m).await, bah), Admis);
    x.observation = Some("Très sérieuse".into());
    let tous = vue(m.cm2a, GroupeDecisions::Tous);
    choisir(&pool, &m.ctx, &tous, m.cm2a, x, LE)
        .await
        .expect("avis");
    // Camara passe de 8,50 à 14 ; Bah garde sa moyenne et perd son rang.
    let r = rouvrir_periode(&pool, &m.ctx, m.t2, m.cm2a, "Note mal recopiée")
        .await
        .expect("rouvrir");
    let evaluation: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM evaluation WHERE date = '2027-03-10'")
            .fetch_one(&pool)
            .await
            .expect("évaluation");
    let version: i64 = sqlx::query_scalar(
        "SELECT version FROM note WHERE evaluation_id = $1 AND inscription_id = $2",
    )
    .bind(evaluation)
    .bind(camara.0)
    .fetch_one(&pool)
    .await
    .expect("note");
    let l = LigneNote {
        inscription: camara,
        statut: StatutNote::Notee,
        valeur: Some("20".into()),
        version: Some(version),
    };
    let b = saisir_notes(&pool, &m.ctx, evaluation.into(), &[l])
        .await
        .expect("corriger");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    fermer_reouverture(&pool, &m.ctx, r.id)
        .await
        .expect("terminer");
    let e = ecran_fin_annee(&pool, &m.ctx, &vue(m.cm2a, GroupeDecisions::ARevoir))
        .await
        .expect("à revoir");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(
        e.lignes[0].signaux,
        ["À revoir : la moyenne est passée de 8,50 à 14,00 depuis la décision"]
    );
    // Rien n'a changé d'office.
    assert_eq!(e.lignes[0].etat.as_deref(), Some("Redouble"));
    let p = e.a_confirmer.expect("mise à jour");
    assert_eq!(p.appel, "Mettre à jour les moyennes");
    assert_eq!((p.vues.len(), p.vues[0].inscription), (1, bah));
    let e = confirmer(&pool, &m.ctx, m.cm2a, &p.vues, LE)
        .await
        .expect("mettre à jour");
    assert_eq!(
        e.fait.as_deref(),
        Some("1 moyenne mise à jour : les décisions n'ont pas changé.")
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM decision_fin_annee WHERE decision = 'admis' AND rang_annuel = 2
               AND observation = 'Très sérieuse'"
        )
        .await,
        1
    );
    decide(&pool, &m, camara, Admis, LE).await.expect("revoir");
    let e = ecran_fin_annee(&pool, &m.ctx, &vue(m.cm2a, GroupeDecisions::ARevoir))
        .await
        .expect("plus rien");
    assert!(
        e.lignes.len() == 3 && !e.filtre,
        "la carte vidée montre la classe"
    );
}

/// Tout près de la barre, série à choisir : jamais dans le geste d'ensemble.
#[sqlx::test(migrations = false)]
async fn les_cas_a_regarder(pool: PgPool) {
    let m = preparer(&pool).await;
    sans_examen(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    executer(&pool, "ALTER TABLE bulletin DISABLE TRIGGER USER").await;
    executer(
        &pool,
        &format!(
            "UPDATE bulletin SET moyenne_generale = 9.6 WHERE inscription_id = '{}'",
            camara.0
        ),
    )
    .await;
    executer(
        &pool,
        "INSERT INTO niveau_serie (id, niveau_id, serie_id)
         SELECT gen_random_uuid(), n.id, s.id FROM niveau n, serie s
          WHERE n.code = 'CM1' AND s.code IN ('SM', 'SS')",
    )
    .await;
    let e = voir(&pool, &m).await;
    assert_eq!(
        de(&e, camara).signaux,
        ["Tout près de la moyenne : à regarder en conseil"]
    );
    assert_eq!(
        de(&e, camara).etat.as_deref(),
        Some("Proposition : redouble")
    );
    assert_eq!(de(&e, bah).signaux, ["Série à choisir pour la suite"]);
    assert_eq!(
        de(&e, diallo).signaux,
        ["Aucune moyenne cette année : à décider en conseil"]
    );
    assert!(e.a_confirmer.is_none());
    assert_eq!(e.niveaux[0].series.len(), 2);
    assert_eq!(
        code(decide(&pool, &m, bah, Admis, LE).await),
        "SERIE_REQUISE"
    );
    let mut x = envoi(de(&e, bah), Admis);
    x.serie_suivante = Some("SM".into());
    let tous = vue(m.cm2a, GroupeDecisions::Tous);
    let e = choisir(&pool, &m.ctx, &tous, m.cm2a, x, LE)
        .await
        .expect("série");
    assert_eq!(de(&e, bah).serie.as_deref(), Some("SM"));
    assert!(de(&e, bah).signaux.is_empty());
}

/// La maternelle n'a pas de notes : le passage est proposé à tous (D-088).
#[sqlx::test(migrations = false)]
async fn la_maternelle(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    executer(
        &pool,
        "UPDATE cycle SET code = 'AUTRE' WHERE code = 'PRESCOLAIRE'",
    )
    .await;
    executer(
        &pool,
        "UPDATE cycle SET code = 'PRESCOLAIRE' WHERE code = 'PRIMAIRE'",
    )
    .await;
    let e = voir(&pool, &m).await;
    let diallo = de(&e, m.eleves[2]);
    assert_eq!(
        diallo.etat.as_deref(),
        Some("Proposition : admise en 7ème Année")
    );
    assert!(diallo.signaux.is_empty());
}

/// D34 : l'année clôturée, seuls les élèves en attente d'examen se décident, une seule fois.
#[sqlx::test(migrations = false)]
async fn apres_la_cloture(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    decide(&pool, &m, diallo, Redouble, LE)
        .await
        .expect("diallo");
    let p = voir(&pool, &m).await.a_confirmer.expect("propositions");
    confirmer(&pool, &m.ctx, m.cm2a, &p.vues, LE)
        .await
        .expect("confirmer");
    let v: i64 = sqlx::query_scalar("SELECT version FROM annee_scolaire")
        .fetch_one(&pool)
        .await
        .expect("version");
    cloturer_annee(&pool, &m.ctx, m.annee, v)
        .await
        .expect("clôturer l'année");
    // Plus d'année de travail : la dernière reste ouverte à la lecture.
    let e = ecran_fin_annee(&pool, &m.ctx, &VueDecisions::default())
        .await
        .expect("écran");
    assert_eq!(e.classes[0].libelle, "CM2 A · 2 en attente");
    assert!(e.definitif.is_some() && e.a_confirmer.is_none());
    assert_eq!(e.choix.len(), 2, "plus d'attente à choisir");
    assert!(de(&e, bah).modifiable && !de(&e, diallo).modifiable);
    assert!(de(&e, bah).decision.is_none(), "rien de coché d'avance");
    // Une confirmation d'ensemble venue d'un vieil écran n'écrit rien.
    let avant = compter(&pool, "SELECT sum(version)::int8 FROM decision_fin_annee").await;
    confirmer(&pool, &m.ctx, m.cm2a, &p.vues, LE)
        .await
        .expect("sans effet");
    assert_eq!(
        compter(&pool, "SELECT sum(version)::int8 FROM decision_fin_annee").await,
        avant
    );
    let e = decide(&pool, &m, bah, Admis, date!(2027 - 07 - 28))
        .await
        .expect("résultat");
    assert_eq!(de(&e, bah).etat.as_deref(), Some("Admise en 7ème Année"));
    assert!(!de(&e, bah).modifiable);
    assert_eq!(
        code(decide(&pool, &m, bah, Redouble, date!(2027 - 07 - 29)).await),
        "ANNEE_CLOTUREE"
    );
    // L'année suivante ouverte, on rappelle les résultats encore attendus.
    let suivante = coeur::annee::ouvrir_annee(
        &pool,
        &m.ctx,
        &coeur::annee::DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante")
    .id;
    let e = ecran_fin_annee(&pool, &m.ctx, &VueDecisions::default())
        .await
        .expect("écran");
    // Même sans classe à lire, l'écran (et ce rappel) reste à qui décide.
    assert_eq!(
        code(ecran_fin_annee(&pool, &m.prof, &VueDecisions::default()).await),
        "INTERDIT"
    );
    assert_eq!((e.annee, e.annees.len()), (Some(suivante), 2));
    assert_eq!(e.ailleurs.len(), 1);
    assert_eq!(
        e.ailleurs[0].phrase,
        "2026-2027 : 1 élève attend encore le résultat d'un examen."
    );
    // Camara, déjà réinscrite en CM2 par prudence, est admise : la réinscription est à revoir.
    executer(
        &pool,
        &format!(
            "INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id,
                                      date_entree, statut, redoublant)
             SELECT gen_random_uuid(), ecole_id, '{0}',
                    (SELECT annee_id FROM annee_scolaire WHERE id = '{0}'), eleve_id, cycle_id, niveau_id, '2027-10-01',
                    'inscrit', false FROM inscription WHERE id = '{1}'",
            suivante.0, camara.0
        ),
    )
    .await;
    let e = decide(&pool, &m, camara, Admis, date!(2027 - 10 - 05))
        .await
        .expect("tardif");
    assert!(
        de(&e, camara).signaux[0].starts_with("Déjà réinscrit en CM2 : pas en accord"),
        "{:?}",
        de(&e, camara).signaux
    );
}

#[sqlx::test(migrations = false)]
async fn droits_et_recherche(pool: PgPool) {
    let m = preparer(&pool).await;
    une_annee_notee(&pool, &m, true).await;
    let tous = vue(m.cm2a, GroupeDecisions::Tous);
    assert_eq!(
        code(ecran_fin_annee(&pool, &m.prof, &tous).await),
        "INTERDIT"
    );
    assert_eq!(
        code(confirmer(&pool, &m.prof, m.cm2a, &[], LE).await),
        "INTERDIT"
    );
    let x = envoi(de(&voir(&pool, &m).await, m.eleves[0]), EnAttenteExamen);
    assert_eq!(
        code(choisir(&pool, &m.prof, &tous, m.cm2a, x.clone(), LE).await),
        "INTERDIT"
    );
    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let e = choisir(&pool, &censeur, &tous, m.cm2a, x, LE)
        .await
        .expect("censeur");
    assert_eq!(de(&e, m.eleves[0]).etat.as_deref(), Some("Attend l'examen"));
    let mut cherche = tous.clone();
    cherche.texte = Some("CÂMARA".into());
    let e = ecran_fin_annee(&pool, &m.ctx, &cherche)
        .await
        .expect("écran");
    assert_eq!((e.lignes.len(), e.compte.as_str()), (1, "1 sur 3 élèves"));
    cherche.texte = Some("zz".into());
    let e = ecran_fin_annee(&pool, &m.ctx, &cherche)
        .await
        .expect("écran");
    assert_eq!(e.vide.as_deref(), Some("Aucun élève à ce nom."));
    // Une année close d'office, sans décision : rien à décider, rien ne casse.
    cloturer_d_office(&pool, m.annee.0).await;
    let e = voir(&pool, &m).await;
    assert!(e.lignes.iter().all(|l| !l.a_decider));
}
