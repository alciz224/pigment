//! Phase 10, B28 (D-087) : « Bulletins » — la liste, la feuille, les appréciations, les
//! distinctions, la remise bloquée, l'impression.

mod commun;

use coeur::contexte::Contexte;
use coeur::evaluation::periodes::{cloturer_periode, fermer_reouverture, rouvrir_periode};
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::compte::compte;
use coeur::finances::impayes::{
    DemandeDerogation, DemandePolitique, accorder_derogation, poser_politique,
};
use coeur::vues::bulletins::{
    AppreciationGenerale, AppreciationMatiere, DemandeBulletins, EcranBulletins,
    EnvoiAppreciations, Feuille, GroupeBulletins, apprecier, distinguer, ecran_bulletins, feuille,
    feuilles, reprendre_les_phrases,
};
use commun::notes::{Monde, code, evaluation, notee, noter, ouvrir_la_caisse, preparer};
use commun::{compter, executer, membre};
use domaine::enums::{Consequence, TypeDistinction};
use domaine::finances::Ligne;
use domaine::id::BulletinId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 12 - 27);

fn vue(m: &Monde, groupe: GroupeBulletins, texte: &str) -> DemandeBulletins {
    DemandeBulletins {
        classe: Some(m.cm2a),
        periode: Some(m.t1),
        groupe: Some(groupe),
        texte: Some(texte.into()),
    }
}

async fn voir(pool: &PgPool, ctx: &Contexte, d: &DemandeBulletins) -> EcranBulletins {
    ecran_bulletins(pool, ctx, d, LE).await.expect("écran")
}

/// Bah 14, Camara 14 en maths (ex æquo), Diallo 6 ; français seulement pour Bah et Camara.
async fn trois_bulletins(pool: &PgPool, m: &Monde) {
    let d = evaluation(pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 15)).await;
    let notes = [
        notee(m.eleves[0], "14"),
        notee(m.eleves[1], "14"),
        notee(m.eleves[2], "6"),
    ];
    noter(pool, &m.ctx, d, &notes).await;
    cloturer_periode(pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
}

async fn de(pool: &PgPool, m: &Monde, nom: &str) -> BulletinId {
    voir(pool, &m.ctx, &vue(m, GroupeBulletins::Tous, nom))
        .await
        .lignes[0]
        .bulletin
}

async fn ouvrir(pool: &PgPool, ctx: &Contexte, b: BulletinId) -> Feuille {
    feuille(pool, ctx, b, LE).await.expect("feuille")
}

async fn titulaire(pool: &PgPool, m: &Monde) {
    let sql = format!(
        "UPDATE classe SET titulaire_id = '{}' WHERE id = '{}'",
        m.fiche_prof.0, m.cm2a.0
    );
    executer(pool, &sql).await;
}

fn nombres(e: &EcranBulletins) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn avant_pendant_apres(pool: PgPool) {
    let m = preparer(&pool).await;
    let tout = DemandeBulletins::default();
    let e = voir(&pool, &m.ctx, &tout).await;
    assert_eq!(e.classes[0].groupe, "Primaire · CM2");
    assert_eq!(
        e.vide.as_deref(),
        Some("Les bulletins se font à la clôture de la période.")
    );
    assert_eq!(e.suite.expect("suite").ecran, "notes.cloturer");
    let e = voir(&pool, &m.prof, &tout).await;
    assert_eq!(e.suite.expect("suite").ecran, "notes.moyennes");

    trois_bulletins(&pool, &m).await;
    // Même le deuxième trimestre commencé, on ouvre sur le dernier clôturé.
    let e = ecran_bulletins(&pool, &m.ctx, &tout, date!(2027 - 02 - 01))
        .await
        .expect("écran");
    assert_eq!(e.periode, Some(m.t1));
    assert!(e.resume.ends_with("3 bulletins"), "{}", e.resume);
    assert_eq!(
        nombres(&e),
        [
            ("Bulletins", "3"),
            ("À apprécier", "3"),
            ("Distinctions", "0")
        ]
    );
    let bah = &e.lignes[0];
    assert_eq!(
        (bah.nom_affiche.as_str(), bah.moyenne.as_deref()),
        ("BAH Aïssatou", Some("14,00"))
    );
    assert!(bah.rang.as_deref().expect("rang").ends_with("ex æquo"));
    assert_eq!(e.lignes[2].rang.as_deref(), Some("3e"));
    assert_eq!(e.imprimer.as_deref(), Some("Imprimer les 3 bulletins"));

    // Classe rouverte : on dit pourquoi il n'y a plus rien, et la feuille ouverte aussi.
    let b = bah.bulletin;
    let r = rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Une erreur")
        .await
        .expect("rouvrir");
    let e = voir(&pool, &m.ctx, &tout).await;
    assert!(e.vide.expect("vide").starts_with("Classe rouverte le"));
    assert!(e.periodes[0].libelle.ends_with("rouverte") && e.lignes.is_empty());
    assert_eq!(code(feuille(&pool, &m.ctx, b, LE).await), "BULLETIN_ANNULE");
    fermer_reouverture(&pool, &m.ctx, r.id)
        .await
        .expect("fermer");
    assert_eq!(voir(&pool, &m.ctx, &tout).await.lignes.len(), 3);
}

#[sqlx::test(migrations = false)]
async fn la_feuille_suit_les_reglages(pool: PgPool) {
    let m = preparer(&pool).await;
    trois_bulletins(&pool, &m).await;
    let f = ouvrir(&pool, &m.ctx, de(&pool, &m, "Bah").await).await;
    assert_eq!(f.rang.as_deref(), Some("1re ex æquo sur 3"));
    assert_eq!(
        (f.moyenne.as_deref(), f.bareme.as_str()),
        (Some("14,00"), "sur 20")
    );
    assert_eq!(
        f.reperes.as_deref(),
        Some("Moyenne de la classe 11,33 · la plus haute 14,00 · la plus basse 6,00")
    );
    assert_eq!(f.assiduite, ["Aucune absence, aucun retard"]);
    assert!(f.sanctions.is_empty() && f.avec_rang && f.retenu.is_none());
    let matieres: Vec<_> = f
        .matieres
        .iter()
        .map(|x| (x.matiere.as_str(), x.moyenne.as_deref(), x.note))
        .collect();
    assert_eq!(
        matieres,
        [
            ("Français", None, Some("Non classée")),
            ("Mathématiques", Some("14,00"), None)
        ]
    );
    // D44, D56 : l'école ne les imprime pas ; la liste, elle, garde le rang (D-085).
    executer(&pool, "UPDATE calendrier SET afficher_rang = false").await;
    executer(
        &pool,
        "UPDATE annee_scolaire SET afficher_absences_bulletin = false",
    )
    .await;
    let f = ouvrir(&pool, &m.ctx, f.bulletin).await;
    assert!(f.rang.is_none() && !f.avec_rang && f.assiduite.is_empty());
    assert!(f.matieres.iter().all(|x| x.rang.is_none()));
    let e = voir(&pool, &m.ctx, &vue(&m, GroupeBulletins::Tous, "")).await;
    assert!(e.lignes.iter().all(|l| l.rang.is_some()));
}

/// L'enseignant écrit sa matière ; titulaire, l'appréciation générale ; tout, ou rien.
#[sqlx::test(migrations = false)]
async fn apprecier_ce_qui_est_a_soi(pool: PgPool) {
    let m = preparer(&pool).await;
    trois_bulletins(&pool, &m).await;
    let b = de(&pool, &m, "Bah").await;
    let e = voir(&pool, &m.prof, &DemandeBulletins::default()).await;
    assert_eq!(
        e.lignes[0].a_faire.as_deref(),
        Some("À écrire : Mathématiques")
    );
    assert!(e.propositions.is_none());
    let f = ouvrir(&pool, &m.prof, b).await;
    assert!(!f.peut_apprecier && f.proposition.is_none() && !f.peut_distinguer);
    let modifiables: Vec<bool> = f.matieres.iter().map(|x| x.modifiable).collect();
    assert_eq!(modifiables, [false, true]);
    let ecrire = |f: &Feuille, generale: Option<&str>, i: usize, texte: &str| EnvoiAppreciations {
        bulletin: f.bulletin,
        generale: generale.map(|t| AppreciationGenerale {
            version: f.version,
            texte: t.into(),
        }),
        matieres: vec![AppreciationMatiere {
            ligne: f.matieres[i].ligne,
            version: f.matieres[i].version,
            texte: texte.into(),
        }],
    };
    // Pas titulaire : l'appréciation générale est refusée, et sa matière n'est pas écrite.
    let trop = ecrire(&f, Some("Sérieuse"), 1, "Bien");
    assert_eq!(code(apprecier(&pool, &m.prof, &trop, LE).await), "INTERDIT");
    let ecrites = "SELECT count(*) FROM bulletin_ligne WHERE appreciation IS NOT NULL";
    assert_eq!(compter(&pool, ecrites).await, 0);
    // L'ordre inverse : la générale permise ne reste pas si la matière d'un autre est refusée.
    titulaire(&pool, &m).await;
    let trop = ecrire(&f, Some("Sérieuse"), 0, "Bien");
    assert_eq!(code(apprecier(&pool, &m.prof, &trop, LE).await), "INTERDIT");
    let generales = "SELECT count(*) FROM bulletin WHERE appreciation IS NOT NULL";
    assert_eq!(compter(&pool, generales).await, 0);
    // Une matière d'un autre bulletin ne passe pas par celui-ci.
    let autre = ouvrir(&pool, &m.prof, de(&pool, &m, "Camara").await).await;
    let mut faux = ecrire(&f, None, 1, "Bien");
    faux.matieres[0].ligne = autre.matieres[1].ligne;
    assert_eq!(
        code(apprecier(&pool, &m.prof, &faux, LE).await),
        "LIGNE_D_UN_AUTRE_BULLETIN"
    );

    let bon = ecrire(&f, Some("Sérieuse"), 1, "Bien");
    let g = apprecier(&pool, &m.prof, &bon, LE).await.expect("écrire");
    assert_eq!(g.appreciation.as_deref(), Some("Sérieuse"));
    assert_eq!(g.matieres[1].appreciation.as_deref(), Some("Bien"));
    assert_eq!(
        code(apprecier(&pool, &m.prof, &bon, LE).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let e = voir(&pool, &m.prof, &vue(&m, GroupeBulletins::AApprecier, "")).await;
    assert_eq!(e.lignes.len(), 2);
    assert_eq!(e.imprimer.as_deref(), Some("Imprimer les 2 bulletins"));
    let f = feuilles(
        &pool,
        &m.prof,
        &vue(&m, GroupeBulletins::AApprecier, ""),
        LE,
    )
    .await
    .expect("feuilles");
    assert_eq!(f.len(), 2, "on imprime ce que l'on voit");
    // Hors de ses classes, et sans permission.
    let ailleurs = DemandeBulletins {
        classe: Some(m.cm2b),
        ..vue(&m, GroupeBulletins::Tous, "")
    };
    assert_eq!(
        code(feuilles(&pool, &m.prof, &ailleurs, LE).await),
        "INTERDIT"
    );
    let comptable = membre(&pool, &m.ctx, "622000222", "comptable").await;
    assert_eq!(code(feuille(&pool, &comptable, b, LE).await), "INTERDIT");
}

#[sqlx::test(migrations = false)]
async fn reprendre_la_phrase_de_la_mention(pool: PgPool) {
    let m = preparer(&pool).await;
    trois_bulletins(&pool, &m).await;
    let d = vue(&m, GroupeBulletins::Tous, "");
    assert_eq!(
        code(reprendre_les_phrases(&pool, &m.prof, &d, LE).await),
        "INTERDIT"
    );
    let b = de(&pool, &m, "Bah").await;
    let f = ouvrir(&pool, &m.ctx, b).await;
    let envoi = EnvoiAppreciations {
        bulletin: b,
        generale: Some(AppreciationGenerale {
            version: f.version,
            texte: "La sienne".into(),
        }),
        matieres: Vec::new(),
    };
    apprecier(&pool, &m.ctx, &envoi, LE).await.expect("écrire");
    let e = voir(&pool, &m.ctx, &d).await;
    let p = e.propositions.expect("propositions");
    assert_eq!(
        (p.phrases.len(), p.bouton.as_str()),
        (2, "Remplir les 2 appréciations")
    );
    let e = reprendre_les_phrases(&pool, &m.ctx, &d, LE)
        .await
        .expect("phrases");
    assert!(e.fait.expect("fait").starts_with("2 appréciations"));
    assert!(e.propositions.is_none());
    assert_eq!(e.lignes[0].appreciation.as_deref(), Some("La sienne"));
    assert!(e.lignes.iter().all(|l| l.a_faire.is_none()));
    // Une correction change la mention de Diallo : sa phrase reprise n'est plus la bonne.
    let r = rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Erreur")
        .await
        .expect("rouvrir");
    let ev = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    let notes = [
        notee(m.eleves[0], "14"),
        notee(m.eleves[1], "14"),
        notee(m.eleves[2], "20"),
    ];
    noter(&pool, &m.ctx, ev, &notes).await;
    fermer_reouverture(&pool, &m.ctx, r.id)
        .await
        .expect("fermer");
    let e = voir(&pool, &m.ctx, &vue(&m, GroupeBulletins::AApprecier, "")).await;
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(
        e.lignes[0].a_faire.as_deref(),
        Some("Appréciation à revoir : la mention a changé")
    );
    let f = ouvrir(&pool, &m.ctx, e.lignes[0].bulletin).await;
    assert!(f.a_revoir.is_some() && f.proposition.is_some());
}

#[sqlx::test(migrations = false)]
async fn distinguer_un_eleve(pool: PgPool) {
    let m = preparer(&pool).await;
    trois_bulletins(&pool, &m).await;
    let b = de(&pool, &m, "Bah").await;
    let oui = Some(TypeDistinction::Felicitations);
    assert_eq!(
        code(distinguer(&pool, &m.prof, b, oui, None, LE).await),
        "INTERDIT"
    );
    // Même quand il n'y a rien à retirer.
    assert_eq!(
        code(distinguer(&pool, &m.prof, b, None, None, LE).await),
        "INTERDIT"
    );
    let f = distinguer(&pool, &m.ctx, b, oui, Some("Travail constant"), LE)
        .await
        .expect("accorder");
    assert_eq!(f.distinction, Some("Félicitations"));
    assert_eq!(f.distinction_motif.as_deref(), Some("Travail constant"));
    // Le motif reste à ceux qui accordent.
    assert_eq!(ouvrir(&pool, &m.prof, b).await.distinction_motif, None);
    let e = voir(&pool, &m.ctx, &vue(&m, GroupeBulletins::Distingues, "")).await;
    assert_eq!(e.lignes[0].distinction, Some("Félicitations"));
    assert_eq!(
        code(distinguer(&pool, &m.prof, b, None, None, LE).await),
        "INTERDIT"
    );
    for _ in 0..2 {
        let f = distinguer(&pool, &m.ctx, b, None, None, LE)
            .await
            .expect("retirer, même deux fois");
        assert_eq!((f.distinction, f.distinction_choisie), (None, None));
    }
}

/// Règle 73 : qui n'a que le droit d'accorder les distinctions ouvre l'écran et la feuille.
#[sqlx::test(migrations = false)]
async fn accorder_suppose_de_lire(pool: PgPool) {
    let m = preparer(&pool).await;
    trois_bulletins(&pool, &m).await;
    let c = membre(&pool, &m.ctx, "622000222", "comptable").await;
    let d = vue(&m, GroupeBulletins::Tous, "");
    assert_eq!(code(ecran_bulletins(&pool, &c, &d, LE).await), "INTERDIT");
    coeur::acces::ajuster_permission(&pool, &m.ctx, "comptable", "distinction.accorder", true)
        .await
        .expect("permission");
    let e = voir(&pool, &c, &d).await;
    assert_eq!(nombres(&e), [("Bulletins", "3"), ("Distinctions", "0")]);
    let f = ouvrir(&pool, &c, e.lignes[0].bulletin).await;
    assert!(f.peut_distinguer && !f.peut_apprecier);
    assert!(f.matieres.iter().all(|x| !x.modifiable));
}

/// D68 : la remise est bloquée, le bulletin se lit et s'imprime pour les archives.
#[sqlx::test(migrations = false)]
async fn remise_bloquee(pool: PgPool) {
    let m = preparer(&pool).await;
    trois_bulletins(&pool, &m).await;
    ouvrir_la_caisse(&pool, &m).await;
    for i in &m.eleves[1..] {
        let frais = compte(&pool, &m.ctx, *i, LE).await.expect("compte").frais[0].id;
        let d = DemandePaiement {
            annee: m.annee,
            date: Some(LE),
            montant: 200_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Un parent".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais,
                montant: 200_000,
            }],
        };
        encaisser(&pool, &m.ctx, &d).await.expect("encaissé");
    }
    let d = vue(&m, GroupeBulletins::Tous, "");
    // Une dette sans règle ne retient rien (D-032).
    let e = voir(&pool, &m.ctx, &d).await;
    assert!(e.lignes.iter().all(|l| !l.retenu) && e.cartes.len() == 3);
    let p = DemandePolitique {
        annee: m.annee,
        consequence: Consequence::BloquerDelivranceBulletin,
        type_frais: None,
        jours_apres_echeance: 5,
        montant_minimum: None,
    };
    poser_politique(&pool, &m.ctx, &p).await.expect("politique");
    let e = voir(&pool, &m.ctx, &vue(&m, GroupeBulletins::Retenus, "")).await;
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.lignes[0].nom_affiche, "BAH Aïssatou");
    let b = e.lignes[0].bulletin;
    let f = ouvrir(&pool, &m.ctx, b).await;
    assert!(f.retenu.expect("retenu").contains("200\u{a0}000\u{a0}GNF"));
    assert!(f.archives.is_some());
    // L'enseignant sait qu'il ne le remet pas, sans lire la dette.
    let r = ouvrir(&pool, &m.prof, b).await.retenu.expect("retenu");
    assert!(!r.contains("GNF") && r.contains("voir la direction"));
    let toutes = feuilles(&pool, &m.ctx, &d, LE).await.expect("feuilles");
    let marquees = toutes.iter().filter(|f| f.archives.is_some()).count();
    assert_eq!((toutes.len(), marquees), (3, 1));
    // Une dérogation, et la remise est permise.
    let derogation = DemandeDerogation {
        inscription: m.eleves[0],
        consequence: Consequence::BloquerDelivranceBulletin,
        motif: "Promesse du père".into(),
        date_fin: None,
    };
    accorder_derogation(&pool, &m.ctx, &derogation)
        .await
        .expect("dérogation");
    assert!(ouvrir(&pool, &m.ctx, b).await.retenu.is_none());
}
