//! Phase 10, B22 (D-081) : montrer la semaine type aux enseignants, recueillir leurs avis, la
//! publier (D106, D-049 points 2, 4 et 6), depuis « Construire » et « Voir l'emploi du temps ».

mod commun;

use coeur::accueil::aujourdhui;
use coeur::contexte::Contexte;
use coeur::emploi_du_temps::enseignants::donner_avis;
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::emploi_du_temps::lecture::Vue;
use coeur::emploi_du_temps::seances::placer_seance;
use coeur::emploi_du_temps::{
    DemandeVersion, consulter_enseignants, creer_version, modifier_version, publier_version,
};
use coeur::vues::construire::{
    ActionConstruire, DemandeConstruire, EcranConstruire, Etape, agir, ecran_construire,
};
use coeur::vues::edt::{DemandeEdt, EcranEdt, Voir, ecran_edt};
use coeur::vues::publication::VuePublication;
use commun::edt::{Publiee, le_creneau, numero, place, publiee};
use commun::notes::{Monde, code, preparer};
use commun::{compter, membre};
use domaine::id::{SeanceId, VersionEmploiDuTempsId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const JEUDI: Date = date!(2026 - 11 - 05);
const LUNDI_9: Date = date!(2026 - 11 - 09);

/// Un brouillon repris de la semaine publiée, dès le lundi 9 novembre.
async fn suite(pool: &PgPool, m: &Monde, p: &Publiee, des: Date) -> VersionEmploiDuTempsId {
    creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: format!("Suite {des}"),
            date_debut: des,
            copier_de: Some(p.version),
            motif: Some("Nouveaux horaires".into()),
        },
    )
    .await
    .expect("suite")
    .id
}

fn sur(version: VersionEmploiDuTempsId) -> DemandeConstruire {
    DemandeConstruire {
        etape: Some(Etape::Publication),
        version: Some(version),
        ..Default::default()
    }
}

async fn ecran(pool: &PgPool, ctx: &Contexte, v: VersionEmploiDuTempsId) -> VuePublication {
    ecran_construire(pool, ctx, &sur(v), JEUDI)
        .await
        .expect("écran")
        .publication
        .expect("publication")
}

async fn fait(pool: &PgPool, m: &Monde, a: ActionConstruire) -> EcranConstruire {
    agir(pool, &m.ctx, &DemandeConstruire::default(), &a, JEUDI)
        .await
        .expect("action")
}

async fn voir(pool: &PgPool, ctx: &Contexte, d: DemandeEdt) -> EcranEdt {
    ecran_edt(pool, ctx, &d, JEUDI).await.expect("voir")
}

fn titres<'a>(p: &'a VuePublication, ton: &str) -> Vec<&'a str> {
    p.controles
        .iter()
        .filter(|c| c.ton == ton)
        .map(|c| c.titre.as_str())
        .collect()
}

#[sqlx::test(migrations = false)]
async fn montrer_ecouter_publier(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let v = suite(&pool, &m, &p, LUNDI_9).await;

    // Un brouillon : la direction seule le voit ; rien n'empêche de publier, des points à voir.
    let e = ecran(&pool, &m.ctx, v).await;
    assert_eq!(
        (e.statut, e.modifiable, e.en_consultation),
        ("Brouillon", true, false)
    );
    assert_eq!(e.periode, "Dès le lundi 09/11/2026");
    assert_eq!(e.empeche, None);
    assert!(titres(&e, "bon").contains(&"Aucun conflit"));
    assert!(titres(&e, "attention").contains(&"Les enseignants ne l'ont pas encore vue"));
    assert!(titres(&e, "attention").contains(&"Des heures ne suivent pas le programme"));
    assert_eq!(
        e.sans_compte.as_deref(),
        Some("Sans compte dans l'application : Touré Fanta. Leur montrer la semaine sur ce poste.")
    );
    assert_eq!(
        e.avant_publier[..2],
        [
            "Elle vaudra dès le lundi 09/11/2026.",
            "« Semaine type » s'arrêtera le dimanche 08/11/2026."
        ]
    );
    let moi = || DemandeEdt {
        voir: Some(Voir::Moi),
        proposition: Some(v),
        ..Default::default()
    };
    let x = voir(&pool, &m.prof, moi()).await;
    assert!(
        x.propositions.is_empty() && x.proposition.is_none(),
        "jamais un brouillon"
    );

    // Montrée : l'enseignant est prévenu sur « Aujourd'hui », voit ses cours, donne son avis.
    let ecran_apres = fait(
        &pool,
        &m,
        ActionConstruire::Consulter {
            version: v,
            numero: e.numero,
            montrer: true,
        },
    )
    .await;
    assert_eq!(ecran_apres.etape, Etape::Publication);
    assert_eq!(ecran_apres.etapes[3].detail, "En consultation");
    let carte = |a: coeur::accueil::Aujourdhui, code: &str| {
        a.cartes
            .into_iter()
            .find(|c| c.code == code)
            .map(|c| (c.nombre, c.ecran))
    };
    let a = aujourdhui(&pool, &m.prof, JEUDI).await.expect("cartes");
    assert_eq!(carte(a, "edt_propose"), Some((1, "edt.voir")));
    let x = voir(&pool, &m.prof, DemandeEdt::default()).await;
    assert_eq!(x.propositions.len(), 1);
    assert!(x.proposition.is_none(), "la semaine datée d'abord");
    let x = voir(&pool, &m.prof, moi()).await;
    assert_eq!(x.resume, "Semaine proposée, dès le lundi 09/11/2026");
    assert_eq!(x.jours[0].libelle, "Lundi");
    let cours: Vec<_> = x
        .rangees
        .iter()
        .flat_map(|r| r.cases.iter().flatten())
        .map(|c| (c.matiere.as_str(), c.detail.as_str()))
        .collect();
    assert_eq!(
        cours,
        [("Mathématiques", "CM2 A"), ("Mathématiques", "CM2 B")]
    );
    // Sa classe entière aussi, avec les cours des autres.
    let x = voir(
        &pool,
        &m.prof,
        DemandeEdt {
            voir: Some(Voir::Classe),
            classe: Some(m.cm2a),
            proposition: Some(v),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(x.rangees.len(), 2);
    let texte = "Trop de cours le lundi";
    let avis = donner_avis(&pool, &m.prof, v, texte).await.expect("avis");
    let a = aujourdhui(&pool, &m.prof, JEUDI).await.expect("cartes");
    assert_eq!(carte(a, "edt_propose"), None, "il a répondu");
    let a = aujourdhui(&pool, &m.ctx, JEUDI).await.expect("cartes");
    assert_eq!(carte(a, "avis_edt"), Some((1, "edt.construire")));

    // La direction lit, répond ; l'enseignant voit la réponse, même une fois publiée.
    let e = ecran(&pool, &m.ctx, v).await;
    assert_eq!(e.resume, "En consultation · 1 avis à lire");
    assert_eq!(
        (e.avis[0].enseignant.as_str(), e.avis[0].texte.as_str()),
        ("Sylla Fanta", texte)
    );
    assert!(e.avis[0].a_traiter);
    assert!(titres(&e, "attention").contains(&"1 avis sans réponse"));
    assert_eq!(e.empeche, None, "un avis n'empêche jamais de publier");
    let repondre = ActionConstruire::TraiterAvis {
        avis,
        retenu: true,
        reponse: Some("Un cours déplacé".into()),
    };
    let e = agir(&pool, &m.ctx, &sur(v), &repondre, JEUDI)
        .await
        .expect("réponse")
        .publication
        .expect("publication");
    assert_eq!(
        (e.avis[0].etat, e.avis[0].a_traiter),
        ("Pris en compte", false)
    );
    assert_eq!(e.resume, "En consultation");
    let refus = agir(&pool, &m.ctx, &sur(v), &repondre, JEUDI).await;
    assert_eq!(code(refus), "AVIS_DEJA_TRAITE");
    let publiee = fait(
        &pool,
        &m,
        ActionConstruire::Publier {
            version: v,
            numero: e.numero,
        },
    )
    .await;
    assert!(publiee.a_regler.is_empty());
    let e = publiee.publication.expect("publication");
    assert_eq!((e.statut, e.modifiable), ("Publiée", false));
    assert!(e.controles.is_empty() && e.avant_publier.is_empty());
    assert!(publiee.etapes[3].faite);
    // La précédente vaut encore jusqu'à dimanche, et c'est dit.
    let libelles: Vec<_> = publiee
        .semaine
        .versions
        .iter()
        .map(|v| v.libelle.as_str())
        .collect();
    assert_eq!(libelles[1], "Semaine type · en vigueur jusqu'au 08/11/2026");
    let x = voir(
        &pool,
        &m.prof,
        DemandeEdt {
            semaine: Some(LUNDI_9),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(x.avis[0].reponse.as_deref(), Some("Un cours déplacé"));
    assert!(x.propositions.is_empty());
}

#[sqlx::test(migrations = false)]
async fn ce_qui_empeche_est_dit_comme_le_service_le_refuse(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;

    // Vide : ni montrée, ni publiée.
    let vide = creer_version(
        &pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Vide".into(),
            date_debut: LUNDI_9,
            copier_de: None,
            motif: None,
        },
    )
    .await
    .expect("vide")
    .id;
    let e = ecran(&pool, &m.ctx, vide).await;
    assert!(!e.montrable && e.empeche.is_some());
    assert_eq!(titres(&e, "alerte"), ["Aucun cours n'est placé"]);
    let r = consulter_enseignants(&pool, &m.ctx, vide, e.numero, true).await;
    assert_eq!(code(r), "VERSION_VIDE");
    let r = publier_version(&pool, &m.ctx, vide, e.numero).await;
    assert_eq!(code(r), "VERSION_VIDE");

    // Un conflit : la même phrase que le refus.
    let v = suite(&pool, &m, &p, LUNDI_9).await;
    let c = placer_seance(&pool, &m.ctx, v, m.maths, &place(&pool, 1, "10:15").await)
        .await
        .expect("placée quand même");
    let e = ecran(&pool, &m.ctx, v).await;
    assert_eq!(titres(&e, "alerte"), ["1 conflit à régler"]);
    let refus = publier_version(&pool, &m.ctx, v, e.numero)
        .await
        .expect_err("conflit");
    assert_eq!(Some(refus.to_string()), e.empeche);
    coeur::emploi_du_temps::seances::retirer_seance(&pool, &m.ctx, c.seance)
        .await
        .expect("retirer");

    // Elle commence avec la publiée, ou avant : la date se change, puis elle se publie.
    let changer = |numero, date_debut| ActionConstruire::ModifierVersion {
        version: v,
        numero,
        libelle: "Dès la rentrée".into(),
        date_debut,
    };
    let e = ecran(&pool, &m.ctx, v).await;
    let e = fait(&pool, &m, changer(e.numero, date!(2026 - 10 - 05))).await;
    let e = e.publication.expect("publication");
    assert_eq!(e.libelle, "Dès la rentrée");
    assert_eq!(
        titres(&e, "alerte"),
        ["Elle doit commencer après le 05/10/2026"]
    );
    let refus = publier_version(&pool, &m.ctx, v, e.numero)
        .await
        .expect_err("trop tôt");
    assert_eq!(refus.code(), "VERSION_AVANT_PRECEDENTE");
    assert_eq!(Some(refus.to_string()), e.empeche);
    // Une date déjà passée : prévenir, sans empêcher.
    let e = fait(&pool, &m, changer(e.numero, date!(2026 - 11 - 02))).await;
    let e = e.publication.expect("publication");
    assert!(titres(&e, "attention").contains(&"Elle commence le 02/11/2026, déjà passé"));
    assert_eq!(e.empeche, None);
    // Hors de l'année, nom pris, numéro dépassé, droit manquant, publiée : refusés.
    let modifier = |ctx, version, numero, nom: &'static str, date| {
        let pool = pool.clone();
        async move { code(modifier_version(&pool, ctx, version, numero, nom, date).await) }
    };
    let n = e.numero;
    let hors = date!(2030 - 01 - 01);
    assert_eq!(
        modifier(&m.ctx, v, n, "X", hors).await,
        "VERSION_HORS_ANNEE"
    );
    assert_eq!(
        modifier(&m.ctx, v, n, "Vide", LUNDI_9).await,
        "LIBELLE_DEJA_UTILISE"
    );
    assert_eq!(
        modifier(&m.ctx, v, n - 1, "X", LUNDI_9).await,
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(modifier(&m.prof, v, n, "X", LUNDI_9).await, "INTERDIT");
    let autre = numero(&pool, p.version).await;
    assert_eq!(
        modifier(&m.ctx, p.version, autre, "X", LUNDI_9).await,
        "VERSION_FIGEE"
    );
    publier_version(&pool, &m.ctx, v, n).await.expect("publier");

    // La suivante se propose après celle qui vient d'être publiée, même à venir.
    let w = suite(&pool, &m, &p, date!(2026 - 12 - 07)).await;
    let n = numero(&pool, w).await;
    publier_version(&pool, &m.ctx, w, n)
        .await
        .expect("décembre");
    let e = ecran_construire(&pool, &m.ctx, &DemandeConstruire::default(), JEUDI)
        .await
        .expect("écran");
    assert_eq!(e.semaine.date_proposee, date!(2026 - 12 - 14));
}

/// Publier raccourcit la semaine précédente : ses changements du jour notés après cette date
/// n'ont plus de séance (D-050) ; ce qui a eu lieu avant reste.
#[sqlx::test(migrations = false)]
async fn publier_retire_les_changements_devenus_sans_objet(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let note = async |seance: SeanceId, date: Date, changement: Changement| {
        modifier_seance(
            &pool,
            &m.ctx,
            &DemandeModification {
                seance,
                date,
                changement,
                motif: "Réunion".into(),
                absence: None,
            },
        )
        .await
        .expect("changement");
    };
    let vers = async |nouvelle_date, jour| Changement::Deplacement {
        nouvelle_date,
        creneau_debut: le_creneau(&pool, jour, "09:00").await,
        creneau_fin: None,
        salle: None,
    };
    let lundi_16 = date!(2026 - 11 - 16);
    // Avant : une annulation ; une séance du 2, rattrapée le mardi 10 ; une du 9, avancée au 6.
    note(p.francais_a, date!(2026 - 11 - 02), Changement::Annulation).await;
    note(
        p.maths_a,
        date!(2026 - 11 - 02),
        vers(date!(2026 - 11 - 10), 2).await,
    )
    .await;
    note(p.maths_a, LUNDI_9, vers(date!(2026 - 11 - 06), 5).await).await;
    // Après : une annulation, et une séance déplacée au mercredi 18 (une séance fantôme sinon).
    note(p.francais_a, LUNDI_9, Changement::Annulation).await;
    note(p.maths_b, lundi_16, vers(date!(2026 - 11 - 18), 3).await).await;

    let v = suite(&pool, &m, &p, LUNDI_9).await;
    let e = ecran(&pool, &m.ctx, v).await;
    assert_eq!(
        e.avant_publier[2],
        "2 changements du jour ne vaudront plus après cette date : à refaire ensuite au besoin."
    );
    assert_eq!(
        e.avant_publier[3],
        "1 séance d'avant reste déplacée après cette date : vérifier qu'elle ne gêne pas la nouvelle semaine."
    );
    let e = fait(
        &pool,
        &m,
        ActionConstruire::Publier {
            version: v,
            numero: e.numero,
        },
    )
    .await;
    assert_eq!(e.a_regler.len(), 1);
    assert!(e.a_regler[0].starts_with("2 changements du jour ne valent plus"));
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM modification_seance WHERE deleted_at IS NULL"
        )
        .await,
        3
    );
    let le = async |jour| {
        coeur::emploi_du_temps::jour::emploi_du_temps_du_jour(
            &pool,
            &m.ctx,
            m.annee,
            jour,
            Vue::Tout,
        )
        .await
        .expect("jour")
        .len()
    };
    assert_eq!(le(date!(2026 - 11 - 18)).await, 0, "pas de séance fantôme");
    assert_eq!(le(LUNDI_9).await, 3, "la nouvelle semaine, entière");
    assert_eq!(
        le(date!(2026 - 11 - 06)).await,
        1,
        "avancée : elle a eu lieu"
    );
}

/// Un avis envoyé pendant qu'on publie : il passe avant, ou il est refusé ; jamais entre deux.
#[sqlx::test(migrations = false)]
async fn un_avis_pendant_la_publication(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    for i in 0..5 {
        let des = LUNDI_9 + time::Duration::days(7 * i);
        let v = suite(&pool, &m, &p, des).await;
        let n = numero(&pool, v).await;
        let n = consulter_enseignants(&pool, &m.ctx, v, n, true)
            .await
            .expect("montrer");
        let (a, b) = tokio::join!(
            donner_avis(&pool, &m.prof, v, "Bien"),
            publier_version(&pool, &m.ctx, v, n)
        );
        b.expect("publier");
        let ecrits = compter(
            &pool,
            &format!(
                "SELECT count(*) FROM avis_enseignant WHERE version_id = '{}'",
                v.0
            ),
        )
        .await;
        match a {
            Ok(_) => assert_eq!(ecrits, 1),
            Err(e) => {
                assert_eq!(e.code(), "VERSION_HORS_CONSULTATION");
                assert_eq!(ecrits, 0);
            }
        }
    }
    // Qui n'a pas de fiche d'enseignant ne voit aucune proposition ; qui ne gère pas ne publie pas.
    let v = suite(&pool, &m, &p, date!(2027 - 01 - 11)).await;
    let n = numero(&pool, v).await;
    consulter_enseignants(&pool, &m.ctx, v, n, true)
        .await
        .expect("montrer");
    let secretaire = membre(&pool, &m.ctx, "622000889", "secretaire").await;
    let x = voir(
        &pool,
        &secretaire,
        DemandeEdt {
            proposition: Some(v),
            ..Default::default()
        },
    )
    .await;
    assert!(x.propositions.is_empty() && x.proposition.is_none());
    let publier = ActionConstruire::Publier {
        version: v,
        numero: n + 1,
    };
    for ctx in [&secretaire, &m.prof] {
        let r = agir(&pool, ctx, &sur(v), &publier, JEUDI).await;
        assert_eq!(code(r), "INTERDIT");
    }
}
