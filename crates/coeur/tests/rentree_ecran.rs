//! « Préparer l'année » (D-057, D-107) : l'ordre, ce qui se coche seul, ce qui attend, l'année
//! qu'on prépare pendant que l'autre court, les droits, et la carte qui tombe à zéro.

mod commun;

use coeur::accueil::{Importance, aujourdhui};
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::classes::{DemandeClasse, attribuer, creer_classe};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::erreur::Famille;
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire};
use coeur::vues::rentree::{EcranRentree, Etape, EtatEtape, QuelleAnnee, rentree};
use commun::notes::*;
use commun::*;
use domaine::enums::Sexe;
use domaine::id::{AnneeScolaireId, ProgrammeId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

use EtatEtape::{AFaire, Attend, Faite};

const OCTOBRE: Date = date!(2026 - 10 - 12);

async fn voir(
    pool: &PgPool,
    ctx: &Contexte,
    annee: impl Into<Option<AnneeScolaireId>>,
    le: Date,
) -> EcranRentree {
    let annee = annee.into().map(QuelleAnnee::Celle).unwrap_or_default();
    lue(pool, ctx, annee, le).await
}

async fn lue(pool: &PgPool, ctx: &Contexte, annee: QuelleAnnee, le: Date) -> EcranRentree {
    let e = rentree(pool, ctx, annee, le).await.expect("rentrée");
    let texte = serde_json::to_string(&e).expect("json");
    assert!(!texte.contains("ecole_id") && !texte.contains(&ctx.ecole_id.0.to_string()));
    e
}

fn etape(e: &EcranRentree, code: &str) -> Etape {
    e.etapes().find(|x| x.code == code).cloned().expect(code)
}

fn codes(e: &EcranRentree, etat: EtatEtape) -> Vec<&'static str> {
    e.etapes()
        .filter(|x| x.etat == etat)
        .map(|x| x.code)
        .collect()
}

/// La phrase de la carte d'« Aujourd'hui », son nombre, son importance.
async fn carte(pool: &PgPool, ctx: &Contexte, le: Date) -> Option<(i64, String, Importance)> {
    aujourdhui(pool, ctx, le)
        .await
        .expect("accueil")
        .cartes
        .into_iter()
        .find(|c| c.code == "rentree")
        .map(|c| (c.nombre, c.phrase, c.importance))
}

async fn suivante(pool: &PgPool, ctx: &Contexte) -> AnneeScolaireId {
    ouvrir_annee(
        pool,
        ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante")
    .id
}

async fn en_cours(pool: &PgPool, annee: AnneeScolaireId) {
    executer(
        pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{}'",
            annee.0
        ),
    )
    .await;
}

/// L'ordre, ce qui est là, ce qui manque ; une étape faite se coche toute seule.
#[sqlx::test(migrations = false)]
async fn les_etapes_dans_l_ordre(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = voir(&pool, &m.ctx, None, OCTOBRE).await;
    let ordre: Vec<&str> = e.etapes().map(|x| x.code).collect();
    assert_eq!(
        ordre,
        [
            "ecole",
            "cycles",
            "annee",
            "periodes",
            "jours",
            "classes",
            "programme",
            "enseignants",
            "attributions",
            "emploi_du_temps",
            "frais",
            "modes",
            "eleves",
            "repartition",
            "appareils",
            "demarrer"
        ]
    );
    assert_eq!(e.resume, "2026-2027 · la rentrée du 01/10/2026 est passée");
    assert!(e.annees.is_empty(), "une seule année : rien à choisir");
    assert_eq!(
        codes(&e, Faite),
        [
            "cycles",
            "annee",
            "periodes",
            "classes",
            "programme",
            "enseignants",
            "eleves",
            "repartition"
        ]
    );
    assert_eq!(e.avancement.libelle, "8 étapes faites sur 16");
    assert_eq!(e.avancement.part, 50);
    assert_eq!(etape(&e, "periodes").detail, "2 périodes.");
    assert_eq!(etape(&e, "eleves").detail, "3 élèves inscrits.");
    // La première année de l'école : ses élèves sont dans des listes.
    assert_eq!(etape(&e, "eleves").ecran, "eleves.importer");
    assert_eq!(etape(&e, "repartition").detail, "Chaque élève a sa classe.");
    assert_eq!(etape(&e, "annee").detail, "Du 01/10/2026 au 30/06/2027.");
    let a = etape(&e, "attributions");
    assert_eq!(
        (a.etat, a.ecran, a.rubrique),
        (AFaire, "edt.construire", Some("enseignants"))
    );
    assert_eq!(a.detail, "1 classe encore sans enseignant.");
    assert!(a.ouvrable && !a.facultative);
    // Les modes de paiement viennent après les frais.
    let modes = etape(&e, "modes");
    assert_eq!((modes.etat, modes.ouvrable), (Attend, false));
    assert_eq!(modes.detail, "Après les frais.");
    assert_eq!(e.suivante, Some("ecole"));
    let resumes: Vec<(&str, &str, bool)> = e
        .chapitres
        .iter()
        .map(|c| (c.code, c.resume.as_str(), c.fait))
        .collect();
    assert_eq!(resumes[2], ("classes", "2 sur 2", true));
    assert_eq!(resumes[3], ("enseignants", "1 sur 3", false));

    // CM2 B reçoit un enseignant pour une matière sur deux : c'est assez pour cocher (on n'est pas
    // strict), et la matière qui manque est dite.
    let maths: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("programme");
    attribuer(&pool, &m.ctx, m.cm2b, ProgrammeId(maths), m.fiche_prof)
        .await
        .expect("attribuer");
    let e = voir(&pool, &m.ctx, None, OCTOBRE).await;
    let a = etape(&e, "attributions");
    assert_eq!(a.etat, Faite);
    assert_eq!(a.detail, "1 matière encore sans enseignant.");
    assert_eq!(e.avancement.libelle, "9 étapes faites sur 16");

    // Un cycle ajouté sans périodes, une classe d'un niveau sans programme : à compléter.
    executer(
        &pool,
        "INSERT INTO ecole_cycle (id, ecole_id, cycle_id)
         SELECT gen_random_uuid(), e.id, c.id FROM ecole e, cycle c WHERE c.code = 'COLLEGE'",
    )
    .await;
    creer_classe(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeClasse {
            niveau: "CM1".into(),
            serie: None,
            nom: "CM1 A".into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("CM1 A");
    let e = voir(&pool, &m.ctx, None, OCTOBRE).await;
    assert_eq!(
        etape(&e, "periodes").detail,
        "1 cycle encore sans périodes."
    );
    assert_eq!(etape(&e, "periodes").etat, AFaire);
    assert_eq!(
        etape(&e, "programme").detail,
        "1 niveau encore sans matières."
    );
    assert_eq!(etape(&e, "programme").etat, AFaire);

    // Une année inconnue ; un enseignant n'a rien à y faire.
    assert_eq!(
        rentree(
            &pool,
            &m.ctx,
            QuelleAnnee::Celle(AnneeScolaireId(id())),
            OCTOBRE
        )
        .await
        .expect_err("inconnue")
        .famille(),
        Famille::Introuvable
    );
    assert_eq!(
        rentree(&pool, &m.prof, Default::default(), OCTOBRE)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
}

/// Une école qui s'installe : tout attend l'ouverture de l'année, une seule chose à faire à la fois.
#[sqlx::test(migrations = false)]
async fn une_ecole_neuve(pool: PgPool) {
    let ctx = installer(&pool).await;
    let e = voir(&pool, &ctx, None, date!(2026 - 9 - 1)).await;
    assert_eq!(e.resume, "Aucune année ouverte");
    assert_eq!(etape(&e, "annee").titre, "Ouvrir l'année");
    for code in [
        "periodes",
        "classes",
        "programme",
        "frais",
        "eleves",
        "repartition",
        "demarrer",
    ] {
        let x = etape(&e, code);
        assert_eq!((x.etat, x.ouvrable), (Attend, false), "{code}");
        assert_eq!(x.detail, "Après l'ouverture de l'année.", "{code}");
    }
    assert!(e.etapes().all(|x| x.code != "cloture"));
    assert!(e.phrase.is_none() && !e.pret);
}

/// D90 : en juillet, on prépare la suivante ; ce qui dépend de l'année de travail attend la
/// clôture, et les réinscriptions attendent les décisions.
#[sqlx::test(migrations = false)]
async fn l_annee_suivante_se_prepare(pool: PgPool) {
    let m = preparer(&pool).await;
    en_cours(&pool, m.annee).await;
    // En janvier, l'année en cours ; en mai, la suivante est proposée.
    let e = voir(&pool, &m.ctx, None, date!(2027 - 01 - 15)).await;
    assert_eq!(e.resume, "2026-2027 · en cours depuis le 01/10/2026");
    assert_eq!(etape(&e, "demarrer").etat, Faite);
    let mai = date!(2027 - 05 - 15);
    let e = voir(&pool, &m.ctx, None, mai).await;
    assert_eq!(e.resume, "2027-2028 · à ouvrir");
    let choix: Vec<(&str, bool, bool)> = e
        .annees
        .iter()
        .map(|a| (a.libelle.as_str(), a.annee.is_some(), a.actif))
        .collect();
    assert_eq!(
        choix,
        [("2026-2027", true, false), ("2027-2028", false, true)]
    );
    assert_eq!(etape(&e, "annee").titre, "Ouvrir 2027-2028");
    assert_eq!(etape(&e, "frais").detail, "Après l'ouverture de 2027-2028.");
    let cloture = etape(&e, "cloture");
    assert_eq!(cloture.titre, "Clôturer 2026-2027");
    assert_eq!((cloture.etat, cloture.annee), (Attend, Some(m.annee)));
    assert_eq!(
        cloture.detail,
        "Quand ses cours seront finis, le 30/06/2027."
    );
    // Rien ne presse tant que l'année court.
    assert_eq!(
        carte(&pool, &m.ctx, mai).await.expect("carte").2,
        Importance::Normale
    );
    // L'autre année reste à portée.
    let e = voir(&pool, &m.ctx, Some(m.annee), mai).await;
    assert_eq!(etape(&e, "classes").detail, "2 classes.");

    // Ouverte : le programme est repris, les classes sont à créer après les périodes.
    let a = suivante(&pool, &m.ctx).await;
    let e = lue(&pool, &m.ctx, QuelleAnnee::AOuvrir, mai).await;
    assert_eq!(etape(&e, "periodes").annee, Some(a), "ouverte entre-temps");
    let juillet = date!(2027 - 07 - 10);
    let e = voir(&pool, &m.ctx, None, juillet).await;
    assert_eq!(e.resume, "2027-2028 · rentrée le 01/10/2027, dans 83 jours");
    assert!(e.annees.iter().all(|x| x.annee.is_some()));
    assert_eq!(etape(&e, "programme").etat, Faite);
    assert_eq!(etape(&e, "periodes").annee, Some(a));
    assert_eq!(etape(&e, "classes").detail, "Après les périodes.");
    for code in ["attributions", "emploi_du_temps", "repartition", "demarrer"] {
        assert_eq!(
            etape(&e, code).detail,
            "Après la clôture de 2026-2027.",
            "{code}"
        );
        assert!(!etape(&e, code).ouvrable, "{code}");
    }
    let eleves = etape(&e, "eleves");
    assert_eq!(
        (eleves.etat, eleves.titre.as_str()),
        (Attend, "Réinscrire les élèves")
    );
    assert_eq!(eleves.detail, "Après les décisions de fin d'année.");
    let cloture = etape(&e, "cloture");
    assert_eq!((cloture.etat, cloture.ouvrable), (AFaire, true));
    assert_eq!(cloture.detail, "2 périodes à clôturer.");
    assert_eq!(
        carte(&pool, &m.ctx, juillet).await.expect("carte").2,
        Importance::Importante
    );

    // Les décisions prises : on réinscrit. Un élève attend l'examen national.
    decider_d_office(&pool).await;
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL
              WHERE inscription_id = '{}'",
            m.eleves[0].0
        ),
    )
    .await;
    let e = voir(&pool, &m.ctx, None, juillet).await;
    let eleves = etape(&e, "eleves");
    assert_eq!((eleves.etat, eleves.ecran), (AFaire, "eleves.reinscrire"));
    assert_eq!(
        eleves.detail,
        "2 élèves à réinscrire, 1 attend encore sa décision."
    );
    // Un mois après la rentrée, ceux qui ne sont pas revenus sont partis (D-089).
    let e = voir(&pool, &m.ctx, None, date!(2027 - 11 - 02)).await;
    assert_eq!(etape(&e, "eleves").etat, Attend);

    // L'année d'avant clôturée : tout se débloque, et l'étape s'en va.
    cloturer_d_office(&pool, m.annee.0).await;
    let e = voir(&pool, &m.ctx, None, juillet).await;
    assert!(e.etapes().all(|x| x.code != "cloture"));
    assert_eq!(etape(&e, "demarrer").etat, AFaire);
    assert_eq!(etape(&e, "demarrer").titre, "Démarrer 2027-2028");
    // « Démarrer » s'ouvre sur son geste ; l'année ouverte, elle, se regarde.
    assert_eq!(etape(&e, "demarrer").rubrique, Some("passage"));
    assert_eq!(etape(&e, "annee").rubrique, None);
    // L'élève qui attend l'examen ne retient plus rien : les nouveaux s'inscrivent.
    assert_eq!(etape(&e, "eleves").etat, AFaire);
    // Les retours passés, les nouveaux viennent un à un, au guichet.
    let e = voir(&pool, &m.ctx, None, date!(2027 - 11 - 02)).await;
    assert_eq!(etape(&e, "eleves").ecran, "eleves.inscrire");
    assert_eq!(etape(&e, "attributions").detail, "Après les classes.");
    // Une année clôturée ne se prépare plus : on revient à celle qui vient.
    let e = voir(&pool, &m.ctx, Some(m.annee), juillet).await;
    assert_eq!(e.resume, "2027-2028 · rentrée le 01/10/2027, dans 83 jours");
    // Démarrée avant sa rentrée : pas « en cours depuis » une date à venir.
    en_cours(&pool, a).await;
    let e = voir(&pool, &m.ctx, None, juillet).await;
    assert_eq!(
        e.annees
            .iter()
            .map(|x| x.libelle.as_str())
            .collect::<Vec<_>>(),
        Vec::<&str>::new()
    );
    assert_eq!(
        e.resume,
        "2027-2028 · démarrée, rentrée le 01/10/2027, dans 83 jours"
    );
}

/// La carte d'« Aujourd'hui » : une fois l'année démarrée, le facultatif n'est plus réclamé. Elle
/// tombe à zéro ; l'assistant, lui, le montre toujours.
#[sqlx::test(migrations = false)]
async fn la_carte_tombe_a_zero(pool: PgPool) {
    let m = preparer(&pool).await;
    let (n, phrase, importance) = carte(&pool, &m.ctx, OCTOBRE).await.expect("carte");
    let e = voir(&pool, &m.ctx, None, OCTOBRE).await;
    assert_eq!(
        n as usize,
        e.etapes()
            .filter(|x| x.etat == AFaire && x.ouvrable)
            .count()
    );
    assert_eq!(phrase, "8 étapes faites sur 16. Ensuite : situer l'école.");
    assert_eq!(importance, Importance::Importante);

    executer(
        &pool,
        "UPDATE ecole SET localite_id = (SELECT id FROM localite WHERE type = 'quartier' LIMIT 1)",
    )
    .await;
    let maths: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("programme");
    attribuer(&pool, &m.ctx, m.cm2b, ProgrammeId(maths), m.fiche_prof)
        .await
        .expect("attribuer");
    en_cours(&pool, m.annee).await;
    assert_eq!(
        carte(&pool, &m.ctx, OCTOBRE).await,
        None,
        "le facultatif ne se réclame plus"
    );
    let e = voir(&pool, &m.ctx, None, OCTOBRE).await;
    assert!(e.pret);
    assert_eq!(
        e.phrase.as_deref(),
        Some("L'essentiel est fait. Le reste est facultatif.")
    );
    let restent = codes(&e, AFaire);
    assert!(
        restent.iter().all(|c| etape(&e, c).facultative),
        "{restent:?}"
    );
    assert_eq!(e.suivante, Some("jours"));

    // Un nouvel élève sans classe : la carte revient, elle dit quoi faire, sans crier.
    let nouveau = EtatCivil {
        nom: "Keïta".into(),
        prenom: "Fanta".into(),
        sexe: Sexe::Feminin,
        date_naissance: Some(date!(2015 - 03 - 02)),
        lieu_naissance: None,
        nom_pere: None,
        nom_mere: None,
    };
    inscrire(
        &pool,
        &m.ctx,
        &DemandeInscription {
            annee: m.annee,
            eleve: EleveAInscrire::Nouveau(nouveau),
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire");
    let (n, phrase, importance) = carte(&pool, &m.ctx, OCTOBRE).await.expect("carte");
    assert_eq!((n, importance), (1, Importance::Normale));
    assert!(
        phrase.ends_with("Ensuite : placer les élèves dans les classes."),
        "{phrase}"
    );
}

/// Chacun n'ouvre que ce qu'il peut faire ; « Continuer » saute le reste.
#[sqlx::test(migrations = false)]
async fn les_droits(pool: PgPool) {
    let m = preparer(&pool).await;
    let comptable = membre(&pool, &m.ctx, "622000777", "comptable").await;
    let e = voir(&pool, &comptable, None, OCTOBRE).await;
    // La première étape à faire est celle de l'école : elle n'est pas pour le comptable.
    let ecole = etape(&e, "ecole");
    assert_eq!(
        (ecole.etat, ecole.autre_compte, ecole.ouvrable),
        (AFaire, true, false)
    );
    assert!(etape(&e, "frais").ouvrable);
    assert_eq!(e.suivante, Some("frais"));
    assert!(e.phrase.is_none());
    // La carte est pour qui prépare l'année.
    assert_eq!(carte(&pool, &comptable, OCTOBRE).await, None);

    // Le secrétaire : tous les élèves sont inscrits et placés, la suite est pour un autre compte.
    let secretaire = membre(&pool, &m.ctx, "622000778", "secretaire").await;
    let e = voir(&pool, &secretaire, None, OCTOBRE).await;
    assert_eq!(e.suivante, None);
    assert_eq!(
        e.phrase.as_deref(),
        Some("La suite se fait avec un autre compte.")
    );
    assert!(etape(&e, "eleves").ouvrable, "une étape faite se rouvre");
}

/// Un calendrier pour la suivante : ses classes ne s'ouvrent qu'ensuite.
#[sqlx::test(migrations = false)]
async fn les_periodes_de_la_suivante(pool: PgPool) {
    let m = preparer(&pool).await;
    // En mai, une année jamais démarrée : c'est elle qu'on montre, la suivante reste à un clic.
    let mai = date!(2027 - 05 - 15);
    let e = voir(&pool, &m.ctx, None, mai).await;
    assert!(e.resume.starts_with("2026-2027 · "), "{}", e.resume);
    assert_eq!(e.annees.len(), 2);
    let e = lue(&pool, &m.ctx, QuelleAnnee::AOuvrir, mai).await;
    assert_eq!(e.resume, "2027-2028 · à ouvrir");
    let a = suivante(&pool, &m.ctx).await;
    let juillet = date!(2027 - 07 - 10);
    // Deux années en préparation : la première d'abord ; la seconde attend son tour.
    let decembre = date!(2026 - 12 - 15);
    let e = voir(&pool, &m.ctx, None, decembre).await;
    assert!(e.resume.starts_with("2026-2027 · "), "{}", e.resume);
    let e = voir(&pool, &m.ctx, Some(a), decembre).await;
    assert_eq!(
        etape(&e, "cloture").detail,
        "Quand ses cours seront finis, le 30/06/2027."
    );
    assert_eq!(
        etape(&e, "demarrer").detail,
        "Après la clôture de 2026-2027."
    );
    // Ses cours finis, une année jamais démarrée ne retient plus l'écran ; il dit quoi en faire.
    let e = voir(&pool, &m.ctx, None, juillet).await;
    assert!(e.resume.starts_with("2027-2028 · "), "{}", e.resume);
    let x = etape(&e, "cloture");
    assert_eq!((x.etat, x.annee), (AFaire, Some(m.annee)));
    assert_eq!(
        x.detail,
        "Elle n'a jamais été démarrée : la démarrer d'abord."
    );
    en_cours(&pool, m.annee).await;
    ouvrir_calendrier(
        &pool,
        &m.ctx,
        a,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    let e = voir(&pool, &m.ctx, None, juillet).await;
    // Le calendrier existe, ses périodes pas encore.
    let x = etape(&e, "periodes");
    assert_eq!((x.etat, x.rubrique), (AFaire, None));
    assert_eq!(x.detail, "Rien pour l'instant.");
}
