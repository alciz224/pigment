//! L'écran « Fiches en double » (B51, D-112) : la liste, la fenêtre « Est-ce le même enfant ? »,
//! et ce que disent les phrases avant de réunir.

mod commun;

use coeur::Famille;
use coeur::accueil::aujourdhui;
use coeur::contexte::Contexte;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::compte::compte;
use coeur::scolarite::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, Inscrit, inscrire, modifier_eleve,
};
use coeur::scolarite::fusion::DemandeReunion;
use coeur::scolarite::guichet::{TuteurSaisi, ajouter_contact};
use coeur::scolarite::lecture::rechercher_eleves;
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::vues::doublons::{
    DemandeDoublons, EcranDoublons, FenetreDoublon, GroupeDoublon, comparer_fiches, ecran_doublons,
    reunir, separer,
};
use commun::compter;
use commun::notes::{Monde, code, evaluation, notee, noter, ouvrir_la_caisse, preparer as monde};
use domaine::enums::{LienTutelle, Sexe};
use domaine::finances::Ligne;
use domaine::id::{ClasseId, EleveId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 12 - 10);
const NEE: Date = date!(2015 - 03 - 02);

fn civil(nom: &str, prenom: &str, naissance: Option<Date>, pere: Option<&str>) -> EtatCivil {
    EtatCivil {
        nom: nom.into(),
        prenom: prenom.into(),
        sexe: Sexe::Feminin,
        date_naissance: naissance,
        lieu_naissance: None,
        nom_pere: pere.map(str::to_owned),
        nom_mere: None,
    }
}

async fn inscrite(pool: &PgPool, m: &Monde, e: EtatCivil) -> Inscrit {
    inscrire(
        pool,
        &m.ctx,
        &DemandeInscription {
            annee: m.annee,
            eleve: EleveAInscrire::Nouveau(e),
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire")
}

async fn placer(pool: &PgPool, m: &Monde, i: &Inscrit, classe: ClasseId, tuteur: (&str, &str)) {
    ajouter_contact(
        pool,
        &m.ctx,
        i.inscription,
        &TuteurSaisi {
            nom: "Sylla".into(),
            prenom: tuteur.0.into(),
            telephone: Some(tuteur.1.into()),
            lien: LienTutelle::Mere,
        },
    )
    .await
    .expect("contact");
    let b = placer_plusieurs(pool, &m.ctx, &[(i.inscription, classe)])
        .await
        .expect("placer");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

async fn voir(pool: &PgPool, ctx: &Contexte, d: DemandeDoublons) -> EcranDoublons {
    ecran_doublons(pool, ctx, &d).await.expect("écran")
}

async fn comparer(pool: &PgPool, m: &Monde, a: EleveId, b: EleveId) -> FenetreDoublon {
    comparer_fiches(pool, &m.ctx, [a, b])
        .await
        .expect("comparer")
}

fn du_groupe(g: GroupeDoublon) -> DemandeDoublons {
    DemandeDoublons {
        groupe: Some(g),
        ..Default::default()
    }
}

fn nombres(e: &EcranDoublons) -> Vec<&str> {
    e.cartes.iter().map(|c| c.nombre.as_str()).collect()
}

fn phrases(f: &FenetreDoublon) -> Vec<(&str, &str)> {
    f.suite.iter().map(|s| (s.ton, s.texte.as_str())).collect()
}

/// La carte d'« Aujourd'hui » pour qui peut trancher ; la liste, la presque sûre d'abord ; la
/// recherche, la classe ; rien si rien ne se ressemble.
#[sqlx::test(migrations = false)]
async fn la_liste_et_sa_carte(pool: PgPool) {
    let m = monde(&pool).await;
    let vide = voir(&pool, &m.ctx, Default::default()).await;
    assert_eq!(vide.resume, "Aucune fiche en double à regarder.");
    assert_eq!(nombres(&vide), ["0", "0", "0"]);
    assert!(vide.vide.is_some() && vide.lignes.is_empty() && !vide.filtre);

    // Deux homonymes sans rien d'autre en commun : rien à dire.
    inscrite(&pool, &m, civil("Barry", "Awa", None, None)).await;
    inscrite(&pool, &m, civil("Barry", "Awa", Some(NEE), None)).await;
    let a = inscrite(&pool, &m, civil("Bangoura", "Fanta", Some(NEE), None)).await;
    let b = inscrite(&pool, &m, civil("Bangoura", "Fanta", Some(NEE), None)).await;
    let pere = Some("Alpha Sylla");
    let x = inscrite(&pool, &m, civil("Sylla", "Fanta", Some(NEE), pere)).await;
    let y = inscrite(
        &pool,
        &m,
        civil("Sylla", "FANTA", Some(NEE), Some("alpha sylla")),
    )
    .await;
    placer(&pool, &m, &x, m.cm2a, ("Mariama", "622000801")).await;

    let cartes = async |ctx: &Contexte| {
        aujourdhui(&pool, ctx, LE)
            .await
            .expect("aujourd'hui")
            .cartes
            .into_iter()
            .find(|c| c.code == "fiches_en_double")
    };
    let carte = cartes(&m.ctx).await.expect("carte");
    assert_eq!((carte.nombre, carte.ecran), (2, "eleves.doublons"));
    assert_eq!(
        carte.phrase,
        "2 paires de fiches se ressemblent : dire si c'est le même enfant."
    );
    assert!(cartes(&m.prof).await.is_none());
    let ecrites = "SELECT count(*) FROM doublon_potentiel";
    assert_eq!(compter(&pool, ecrites).await, 0, "la carte n'écrit rien");

    let e = voir(&pool, &m.ctx, Default::default()).await;
    assert_eq!(e.resume, "2 paires de fiches à regarder.");
    assert_eq!(
        (nombres(&e), e.compte.as_str()),
        (vec!["2", "0", "0"], "2 paires")
    );
    let l: Vec<_> = e
        .lignes
        .iter()
        .map(|l| (l.nom_affiche.as_str(), l.etat, l.ton, l.raison.as_str()))
        .collect();
    assert_eq!(
        l,
        [
            (
                "SYLLA Fanta",
                "Presque sûr",
                "alerte",
                "Même date de naissance et même père"
            ),
            (
                "BANGOURA Fanta",
                "Possible",
                "attention",
                "Même date de naissance"
            ),
        ]
    );
    let mut deux = e.lignes[0].fiches.clone();
    deux.sort();
    let mut attendues = [
        format!("{} · CM2 A", x.matricule),
        format!("{} · CM2, sans classe", y.matricule),
    ];
    attendues.sort();
    assert_eq!(deux, attendues);
    assert_eq!(e.classes.len(), 1);

    for (texte, classe, nom) in [
        (Some(b.matricule.clone()), None, "BANGOURA Fanta"),
        (Some("sÿlla".into()), None, "SYLLA Fanta"),
        (None, Some(m.cm2a), "SYLLA Fanta"),
    ] {
        let d = DemandeDoublons {
            texte,
            classe,
            ..Default::default()
        };
        let e = voir(&pool, &m.ctx, d).await;
        assert_eq!((e.lignes.len(), e.filtre), (1, true));
        assert_eq!(e.lignes[0].nom_affiche, nom);
    }
    let rien = voir(
        &pool,
        &m.ctx,
        DemandeDoublons {
            texte: Some("zzz".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        rien.vide.as_deref(),
        Some("Aucune fiche ne correspond à cette recherche.")
    );
    let refus = ecran_doublons(&pool, &m.prof, &Default::default())
        .await
        .expect_err("prof");
    assert_eq!(refus.famille(), Famille::Interdit);
    let _ = a;
}

/// Tout ce qui va se passer est dit avant ; réunir le fait ; la liste « Réunies » se souvient.
#[sqlx::test(migrations = false)]
async fn dire_puis_reunir(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let x = inscrite(&pool, &m, civil("Sylla", "Fanta", Some(NEE), None)).await;
    let y = inscrite(&pool, &m, civil("Sylla", "Fanta", Some(NEE), Some("Alpha"))).await;
    placer(&pool, &m, &x, m.cm2a, ("Mariama", "622000801")).await;
    placer(&pool, &m, &y, m.cm2b, ("Aminata", "622000802")).await;
    let devoir = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &m.ctx, devoir, &[notee(x.inscription, "14")]).await;
    let frais = compte(&pool, &m.ctx, y.inscription, LE)
        .await
        .expect("compte")
        .frais[0]
        .id;
    encaisser(
        &pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(LE),
            montant: 50_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Aminata".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais,
                montant: 50_000,
            }],
        },
    )
    .await
    .expect("encaissé");
    voir(&pool, &m.ctx, Default::default()).await;

    // Dans un sens ou dans l'autre : la fiche qui reste d'abord.
    let f = comparer(&pool, &m, y.eleve, x.eleve).await;
    assert_eq!(f.eleves, [x.eleve, y.eleve]);
    assert_eq!(f.phrase, "Même nom, même date de naissance.");
    assert!(f.a_trancher && f.refus.is_none() && f.deja_ecarte.is_none());
    assert_eq!(f.fiches[0].parcours, ["2026-2027 · CM2 A · 1 note"]);
    assert_eq!(f.fiches[1].parcours, ["2026-2027 · CM2 B · a déjà payé"]);
    let c = &f.fiches[1].contacts[0];
    assert_eq!(
        (c.qui.as_str(), c.telephone.as_deref()),
        ("SYLLA Aminata, mère", Some("622 00 08 02"))
    );
    let etats: Vec<_> = f.champs.iter().map(|c| (c.code, c.etat)).collect();
    assert_eq!(
        etats,
        [
            ("nom", "pareil"),
            ("prenom", "pareil"),
            ("sexe", "pareil"),
            ("date_naissance", "pareil"),
            ("nom_pere", "complete"),
        ]
    );
    let garde = format!(
        "Elle garde le matricule {} ; le {} ne sert plus.",
        x.matricule, y.matricule
    );
    assert_eq!(
        phrases(&f),
        [
            ("garde", garde.as_str()),
            (
                "garde",
                "Inscrite deux fois en 2026-2027 : sa place en CM2 A reste."
            ),
            ("perdu", "Sa ligne de CM2 B disparaît."),
            (
                "garde",
                "Scolarité en 2026-2027 : à payer une seule fois, ce qui est payé reste payé."
            ),
            ("garde", "Aminata Sylla rejoint ses contacts."),
        ]
    );

    let e = reunir(
        &pool,
        &m.ctx,
        &DemandeDoublons::default(),
        &DemandeReunion {
            eleves: f.eleves,
            choix: Default::default(),
            malgre_ecart: false,
        },
    )
    .await
    .expect("réunir");
    assert_eq!(
        e.fait,
        Some(format!(
            "SYLLA Fanta n'a plus qu'une fiche, au matricule {}.",
            x.matricule
        ))
    );
    assert!(e.a_faire.is_empty(), "{:?}", e.a_faire);
    assert_eq!((nombres(&e), e.lignes.len()), (vec!["0", "1", "0"], 0));
    let r = voir(&pool, &m.ctx, du_groupe(GroupeDoublon::Reunies)).await;
    let l = &r.lignes[0];
    assert_eq!((l.nom_affiche.as_str(), l.etat), ("SYLLA Fanta", "Réunies"));
    assert_eq!(l.fiches[1], format!("ancien matricule {}", y.matricule));
    assert_eq!(l.fiche, Some(x.inscription));
    assert!(
        l.raison.starts_with("Réunies aujourd'hui à "),
        "{}",
        l.raison
    );
    // On la retrouve par l'ancien matricule, ici aussi.
    let par_l_ancien = voir(
        &pool,
        &m.ctx,
        DemandeDoublons {
            texte: Some(y.matricule.clone()),
            ..du_groupe(GroupeDoublon::Reunies)
        },
    )
    .await;
    assert_eq!(par_l_ancien.lignes.len(), 1);
    assert_eq!(
        code(comparer_fiches(&pool, &m.prof, [x.eleve, y.eleve]).await),
        "INTERDIT"
    );
    // La fenêtre restée ouverte sur un autre poste.
    assert_eq!(
        code(comparer_fiches(&pool, &m.ctx, [x.eleve, y.eleve]).await),
        "FICHE_DEJA_REUNIE"
    );
    assert_eq!(
        code(comparer_fiches(&pool, &m.ctx, [x.eleve, x.eleve]).await),
        "MEME_FICHE"
    );
}

/// « Ce sont deux enfants » : la paire sort de la liste, se retrouve sous sa carte avec qui l'a
/// dit, et la fenêtre permet d'y revenir.
#[sqlx::test(migrations = false)]
async fn dire_que_ce_sont_deux_enfants(pool: PgPool) {
    let m = monde(&pool).await;
    let x = inscrite(&pool, &m, civil("Sylla", "Fanta", Some(NEE), None)).await;
    let y = inscrite(&pool, &m, civil("Sylla", "Fanta", Some(NEE), None)).await;
    let deux = [x.eleve, y.eleve];
    voir(&pool, &m.ctx, Default::default()).await;
    let e = separer(&pool, &m.ctx, &DemandeDoublons::default(), deux)
        .await
        .expect("séparer");
    assert_eq!(nombres(&e), ["0", "0", "1"]);
    assert!(
        e.fait
            .expect("fait")
            .starts_with("C'est noté : deux enfants")
    );
    let jour = aujourdhui(&pool, &m.ctx, LE).await.expect("aujourd'hui");
    assert!(
        jour.cartes.iter().all(|c| c.code != "fiches_en_double"),
        "tranché : la carte n'en parle plus"
    );
    let d = voir(&pool, &m.ctx, du_groupe(GroupeDoublon::Differents)).await;
    assert_eq!(d.lignes.len(), 1);
    assert!(d.lignes[0].raison.starts_with("Dit aujourd'hui à "));
    let f = comparer(&pool, &m, x.eleve, y.eleve).await;
    assert!(!f.a_trancher && f.refus.is_none() && !f.suite.is_empty());
    assert!(
        f.deja_ecarte
            .as_deref()
            .is_some_and(|t| t.ends_with(" que ce sont deux enfants différents.")),
        "{:?}",
        f.deja_ecarte
    );
    // Une seconde fois : déjà dit.
    let encore = separer(&pool, &m.ctx, &DemandeDoublons::default(), deux).await;
    assert_eq!(code(encore), "DOUBLON_DEJA_TRANCHE");
    let e = reunir(
        &pool,
        &m.ctx,
        &DemandeDoublons::default(),
        &DemandeReunion {
            eleves: deux,
            choix: Default::default(),
            malgre_ecart: true,
        },
    )
    .await
    .expect("réunir");
    assert_eq!(nombres(&e), ["0", "1", "0"]);
}

/// Deux fiches choisies à la main : ce qu'elles disent chacune se choisit ; ce qui empêche est
/// dit avant de cliquer.
#[sqlx::test(migrations = false)]
async fn comparer_deux_fiches_choisies(pool: PgPool) {
    let m = monde(&pool).await;
    let x = inscrite(&pool, &m, civil("Ba", "Fanta", Some(NEE), None)).await;
    let y = inscrite(&pool, &m, civil("Bah", "Fanta", Some(NEE), None)).await;
    let autre = inscrite(
        &pool,
        &m,
        civil("Barry", "Awa", Some(date!(2014 - 01 - 05)), None),
    )
    .await;
    assert!(
        rechercher_eleves(&pool, &m.ctx, "fanta")
            .await
            .expect("chercher")
            .len()
            >= 2
    );
    let f = comparer(&pool, &m, x.eleve, y.eleve).await;
    assert_eq!(f.phrase, "Regarder les deux fiches côte à côte.");
    assert!(!f.a_trancher, "la recherche ne les propose pas");
    assert_eq!(
        (f.champs[0].etat, f.champs[0].valeurs.clone()),
        ("a_choisir", [Some("Ba".into()), Some("Bah".into())])
    );
    assert!(f.refus.is_none(), "{:?}", f.refus);
    let non = comparer(&pool, &m, x.eleve, autre.eleve).await;
    assert!(non.suite.is_empty());
    assert_eq!(
        non.refus.as_deref(),
        Some(
            "Leurs dates de naissance sont différentes : ce sont deux enfants. Si l'une des deux est fausse, il faut d'abord la corriger."
        )
    );
    // Rien n'est écrit tant qu'on ne décide rien.
    let ecrites = "SELECT count(*) FROM doublon_potentiel";
    assert_eq!(compter(&pool, ecrites).await, 0);
    let mut d = DemandeReunion {
        eleves: f.eleves,
        choix: Default::default(),
        malgre_ecart: false,
    };
    d.choix.nom = f.champs[0].brutes[1].clone();
    let e = reunir(&pool, &m.ctx, &DemandeDoublons::default(), &d)
        .await
        .expect("réunir");
    assert!(e.fait.expect("fait").starts_with("BAH Fanta n'a plus"));
    // Un nom corrigé ensuite se lit partout.
    let v: i64 = sqlx::query_scalar("SELECT version FROM eleve WHERE id = $1")
        .bind(x.eleve.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    modifier_eleve(
        &pool,
        &m.ctx,
        x.eleve,
        v,
        &civil("Bah", "Fatou", Some(NEE), None),
    )
    .await
    .expect("corriger");
    let r = voir(&pool, &m.ctx, du_groupe(GroupeDoublon::Reunies)).await;
    assert_eq!(r.lignes[0].nom_affiche, "BAH Fatou");
}
