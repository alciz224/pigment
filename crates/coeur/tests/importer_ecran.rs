//! « Importer une liste » (B48, D-108) : le fichier tel que l'école l'a, vérifié et corrigé sur
//! place, les élèves déjà connus repris, et le retour en arrière tant que rien ne s'est passé.

mod commun;

use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::ajouter_cycles;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::impayes::{DemandePolitique, poser_politique};
use coeur::scolarite::import::{DemandeImport, ReponseMeme, annuler_import, importer_eleves};
use coeur::vues::importer::{
    EcranControle, GroupeImport, LigneImport, VueImport, annuler, apercu_annulation, controler,
    ecran_import, enregistrer,
};
use commun::notes::{Monde, code, ouvrir_la_caisse, preparer};
use commun::{cloturer_d_office, compter, executer, installer, membre};
use domaine::enums::Consequence;
use domaine::finances::Ligne;
use domaine::id::{EleveId, ImportListeId};
use domaine::import::{Champ, Correction, Place, Precision};
use rust_xlsxwriter::Workbook;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 10 - 01);

fn csv(texte: &str) -> DemandeImport {
    DemandeImport {
        nom_fichier: "liste.csv".into(),
        contenu: texte.as_bytes().to_vec(),
        ..DemandeImport::default()
    }
}

async fn voir(pool: &PgPool, ctx: &Contexte, d: &DemandeImport) -> EcranControle {
    controler(pool, ctx, d, &VueImport::default(), LE)
        .await
        .expect("contrôle")
}

fn cartes(e: &EcranControle) -> Vec<(&str, &str)> {
    e.cartes
        .iter()
        .map(|c| (c.titre, c.nombre.as_str()))
        .collect()
}

fn de(e: &EcranControle, ligne: usize) -> &LigneImport {
    e.lignes
        .iter()
        .find(|l| l.ligne == ligne)
        .expect("la ligne")
}

fn corriger(ligne: usize, champ: Champ, valeur: &str) -> Correction {
    Correction {
        ligne,
        champ,
        valeur: valeur.into(),
    }
}

async fn nombre(pool: &PgPool, table: &str) -> i64 {
    compter(
        pool,
        &format!("SELECT count(*) FROM {table} WHERE deleted_at IS NULL"),
    )
    .await
}

async fn dernier_import(pool: &PgPool) -> ImportListeId {
    ImportListeId(
        sqlx::query_scalar("SELECT id FROM import_liste ORDER BY created_at DESC LIMIT 1")
            .fetch_one(pool)
            .await
            .expect("import"),
    )
}

/// La liste d'une école d'ici : un titre, un rang, le nom en une colonne, la classe à la main,
/// le père et son numéro.
const LISTE: &str = "GROUPE SCOLAIRE KALOUM;;;;;;\n\
    ;Année scolaire 2026-2027;;;;;\n\
    N°;Prénoms et nom;Sexe;Date et lieu de naissance;Classe;Père;Contact\n\
    1;Mamadou Aliou SOW;M;12 mars 2015 à Kindia;6ème année A;Ibrahima Sow;622 11 22 33 / 664 00 11 22\n\
    2;Fanta Barry;F;04/05/2015;CM2A;Alpha Barry;621000002\n\
    ;;;;;;\n\
    3;Kadiatou Keïta;;07/07/2015;6ème année B;;\n\
    4;Oumar Condé;M;31/02/2015;Les grands;Lansana Condé;621000004\n\
    ;Total : 4;;;;;\n";

#[sqlx::test(migrations = false)]
async fn une_vraie_liste_se_lit_se_corrige_puis_s_inscrit(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let avant = nombre(&pool, "eleve").await;
    let mut d = csv(LISTE);
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(e.titre, "liste.csv");
    assert_eq!(e.resume, "4 élèves lus pour 2026-2027");
    assert!(e.feuilles.is_empty(), "un CSV n'a pas de feuilles");
    assert_eq!(e.ignorees.as_deref(), Some("N°"));
    assert_eq!(
        cartes(&e),
        [("Lus", "4"), ("À corriger", "2"), ("Prêts", "2")]
    );
    // Ce qui attend la personne d'abord, puis l'ordre du fichier, avec ses numéros de ligne.
    assert_eq!(
        e.lignes.iter().map(|l| l.ligne).collect::<Vec<_>>(),
        [7, 8, 4, 5]
    );
    let sow = de(&e, 4);
    assert_eq!(sow.nom_affiche, "SOW Mamadou Aliou");
    assert_eq!(sow.detail, "né le 12/03/2015 · CM2 A");
    assert_eq!(
        sow.contact.as_deref(),
        Some("Ibrahima Sow, père · 622\u{a0}11\u{a0}22\u{a0}33")
    );
    assert_eq!((sow.etat, sow.ton), ("Prêt", "bon"));
    let keita = de(&e, 7);
    assert_eq!(keita.etat, "À corriger");
    assert_eq!(
        keita.signaux,
        [
            "Sexe manquant.",
            "Sans contact : inscrit, mais pas placé en CM2 B tant qu'il n'en a pas."
        ]
    );
    let fausses: Vec<Champ> = keita
        .cases
        .iter()
        .filter(|c| c.faux)
        .map(|c| c.champ)
        .collect();
    assert_eq!(fausses, [Champ::Sexe]);
    let conde = de(&e, 8);
    assert_eq!(conde.etat, "Classe à choisir");
    assert_eq!(
        conde.signaux,
        ["Date de naissance illisible : « 31/02/2015 »."],
        "la classe se règle dans le tableau des classes"
    );
    // « 6ème année A » est le CM2 A ; « Les grands » se choisit.
    let reperes: Vec<(&str, &str, bool, &str)> = e
        .reperes
        .iter()
        .map(|r| {
            (
                r.texte.as_str(),
                r.nombre.as_str(),
                r.place.is_some(),
                r.ton,
            )
        })
        .collect();
    assert_eq!(
        reperes,
        [
            ("6ème année A", "1 élève", true, "bon"),
            ("CM2A", "1 élève", true, "bon"),
            ("6ème année B", "1 élève", true, "bon"),
            ("Les grands", "1 élève", false, "alerte"),
        ]
    );
    assert_eq!(e.reperes[0].place, Some(Place::Classe(m.cm2a)));
    let cm2 = e
        .places
        .iter()
        .find(|p| p.choix.iter().any(|c| c.libelle == "CM2 A"))
        .expect("CM2");
    assert!(
        cm2.choix
            .last()
            .expect("choix")
            .libelle
            .ends_with("sans classe")
    );
    let c = e.confirmation.expect("deux élèves prêts");
    assert_eq!(c.titre, "Inscrire 2 élèves en 2026-2027 ?");
    assert!(
        c.a_savoir
            .contains(&"2 élèves entrent en classe : CM2 A (2).".into()),
        "{:?}",
        c.a_savoir
    );
    assert!(c.arrivee.is_none(), "l'année n'a pas commencé");
    assert_eq!(nombre(&pool, "eleve").await, avant, "rien n'est écrit");

    // On corrige sur place : le fichier, lui, ne change pas.
    d.corrections = vec![
        corriger(7, Champ::Sexe, "F"),
        corriger(7, Champ::Tuteur, "Nana Keïta"),
        corriger(8, Champ::DateNaissance, "2015-09-09"),
    ];
    d.precisions = vec![Precision {
        repere: "Les grands".into(),
        place: Place::Classe(m.cm2b),
    }];
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(cartes(&e), [("Lus", "4"), ("Prêts", "4")]);
    assert_eq!(e.bilan, "4 élèves à inscrire sur 4");
    assert_eq!(de(&e, 8).detail, "né le 09/09/2015 · CM2 B");

    let f = enregistrer(&pool, &m.ctx, &d, None).await.expect("import");
    assert_eq!(f.titre, "4 élèves inscrits en 2026-2027.");
    assert_eq!(f.details[0], "Tous sont dans leur classe.");
    assert!(
        f.details.contains(&"4 frais à payer.".into()),
        "{:?}",
        f.details
    );
    assert!(f.refus.is_empty() && f.reste.is_none(), "{f:?}");
    assert_eq!(nombre(&pool, "eleve").await, avant + 4);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM eleve e JOIN inscription i ON i.eleve_id = e.id
               JOIN tutelle t ON t.inscription_id = i.id JOIN tuteur u ON u.id = t.tuteur_id
              WHERE e.nom = 'SOW' AND e.prenom = 'Mamadou Aliou' AND e.lieu_naissance = 'Kindia'
                AND e.nom_pere = 'Ibrahima Sow' AND t.lien = 'pere' AND t.contact_principal
                AND u.telephone = '+224622112233'"
        )
        .await,
        1,
        "le père reste dans l'état civil (D20) et devient le contact"
    );

    // La même liste, relue : chacun est déjà inscrit, personne n'est à corriger.
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(cartes(&e), [("Lus", "4"), ("Prêts", "0"), ("De côté", "4")]);
    assert_eq!(e.bilan, "Personne à inscrire pour l'instant");
    assert!(e.confirmation.is_none());
    assert_eq!(
        code(enregistrer(&pool, &m.ctx, &d, None).await),
        "RIEN_A_IMPORTER"
    );
}

/// Un classeur avec une feuille par classe : on lit la première liste, puis la suivante ; le nom
/// de la feuille dit la classe ; une feuille cachée ou sans élève ne compte pas.
#[sqlx::test(migrations = false)]
async fn une_feuille_par_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let mut classeur = Workbook::new();
    let mut feuille = |nom: &str, lignes: &[[&str; 3]], cachee: bool| {
        let f = classeur.add_worksheet().set_name(nom).expect("nom");
        f.set_hidden(cachee);
        // Le tableau commence à la ligne 3, colonne B.
        for (i, l) in lignes.iter().enumerate() {
            for (j, t) in l.iter().enumerate() {
                f.write_string(i as u32 + 2, j as u16 + 1, *t)
                    .expect("cellule");
            }
        }
    };
    let titres = ["Nom et prénoms", "Sexe", "Né(e) le"];
    feuille(
        "Notes",
        &[["Règlement", "", ""], ["À signer", "", ""]],
        false,
    );
    feuille("Ancienne", &[titres, ["Vieux Nom", "M", ""]], true);
    feuille(
        "CM2 A",
        &[
            titres,
            ["Sow Ali", "M", "01/02/2015"],
            ["Barry Awa", "F", "02/02/2015"],
        ],
        false,
    );
    feuille(
        "CM2 B",
        &[titres, ["Keita Binta", "F", "03/02/2015"]],
        false,
    );
    let mut d = DemandeImport {
        nom_fichier: "Toutes les classes.xlsx".into(),
        contenu: classeur.save_to_buffer().expect("classeur"),
        ..DemandeImport::default()
    };
    let e = voir(&pool, &m.ctx, &d).await;
    let feuilles: Vec<(&str, &str, bool, bool)> = e
        .feuilles
        .iter()
        .map(|f| (f.nom.as_str(), f.detail.as_str(), f.choisie, f.utilisable))
        .collect();
    assert_eq!(
        feuilles,
        [
            ("Notes", "pas une liste d'élèves", false, false),
            ("CM2 A", "2 élèves", true, true),
            ("CM2 B", "1 élève", false, true),
        ]
    );
    assert_eq!(e.titre, "Toutes les classes.xlsx");
    assert_eq!(e.feuille.as_deref(), Some("CM2 A"));
    assert_eq!(de(&e, 4).detail, "né le 01/02/2015 · CM2 A");
    assert_eq!(e.reperes[0].texte, "Sans classe dans le fichier");
    assert_eq!(
        e.reperes[0].note.as_deref(),
        Some("Comprise d'après le titre ou le nom du fichier.")
    );
    let f = enregistrer(&pool, &m.ctx, &d, None).await.expect("import");
    assert_eq!(f.liste, "Toutes les classes.xlsx · feuille CM2 A");
    assert_eq!(f.feuille_suivante.as_deref(), Some("CM2 B"));
    d.feuille = f.feuille_suivante;
    let f = enregistrer(&pool, &m.ctx, &d, None).await.expect("suite");
    assert_eq!(f.feuille_suivante, None);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM import_liste WHERE feuille IN ('CM2 A', 'CM2 B')"
        )
        .await,
        2
    );
    d.feuille = Some("CM2 C".into());
    assert_eq!(
        code(controler(&pool, &m.ctx, &d, &VueImport::default(), LE).await),
        "FEUILLE_INCONNUE"
    );
}

async fn eleve(pool: &PgPool, nom: &str) -> EleveId {
    EleveId(
        sqlx::query_scalar("SELECT id FROM eleve WHERE nom = $1 AND deleted_at IS NULL")
            .bind(nom)
            .fetch_one(pool)
            .await
            .expect("élève"),
    )
}

/// 2026-2027 close, 2027-2028 ouverte avec le collège : l'école importe la liste de la rentrée.
async fn l_annee_d_apres(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    ajouter_cycles(pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    ouvrir_annee(
        pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année");
    cloturer_d_office(pool, m.annee.0).await;
    m
}

/// D85, D94 : un élève déjà connu garde sa fiche et son matricule ; le nom seul ne prouve rien,
/// la personne répond, et la ligne attend.
#[sqlx::test(migrations = false)]
async fn les_eleves_deja_connus_sont_repris(pool: PgPool) {
    let m = l_annee_d_apres(&pool).await;
    executer(
        &pool,
        "UPDATE eleve SET date_naissance = NULL WHERE nom = 'Diallo'",
    )
    .await;
    let [bah, camara, diallo] = [
        eleve(&pool, "Bah").await,
        eleve(&pool, "Camara").await,
        eleve(&pool, "Diallo").await,
    ];
    let matricule: String =
        sqlx::query_scalar("SELECT matricule FROM matricule_ecole WHERE eleve_id = $1")
            .bind(camara.0)
            .fetch_one(&pool)
            .await
            .expect("matricule");
    let mut d = csv(&format!(
        "Matricule;Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur;Tél;Père\n\
         ;Aïssatou;Bah;F;02/03/2015;7ème;Mariama Bah;622000101;Ibrahima Bah\n\
         {matricule};Camara;Aïssatou;;;CM2;;;\n\
         ;Diallo;Aïssatou;F;05/06/2015;7ème;;;\n\
         ;Bah;Aïssatou;F;09/09/2016;7ème;Autre Bah;622000102;\n\
         {matricule};Soumah;Lamine;M;01/01/2015;7ème;Nana Soumah;622000103;\n"
    ));
    let e = voir(&pool, &m.ctx, &d).await;
    // Le nom et le prénom inversés, la même date : c'est elle.
    let l = de(&e, 2);
    assert_eq!((l.etat, l.ton), ("Déjà connu", "bon"));
    assert_eq!(
        l.contact.as_deref(),
        Some("Mariama Bah, tuteur · 622\u{a0}00\u{a0}01\u{a0}01")
    );
    // Le même matricule et le même nom : la fiche dit le sexe et la date que le fichier oublie ;
    // au même niveau que l'an dernier, elle redouble (D34).
    let l = de(&e, 3);
    assert_eq!(l.etat, "Déjà connu");
    assert!(
        l.detail.starts_with("née le 02/03/2015") && l.detail.ends_with("redouble"),
        "{}",
        l.detail
    );
    // Sa fiche n'a pas de date : la personne le dit.
    let l = de(&e, 4);
    assert_eq!((l.etat, l.question), ("Déjà connu ?", true));
    assert_eq!(l.semblables.len(), 1);
    assert_eq!(l.semblables[0].eleve, diallo);
    assert!(
        l.semblables[0]
            .detail
            .starts_with("sans date de naissance · CM2 A · 2026-2027 · "),
        "{}",
        l.semblables[0].detail
    );
    // Même nom, autre date : un autre enfant, sans question.
    assert_eq!(de(&e, 5).etat, "Prêt");
    // Le matricule d'une autre : à dire.
    let l = de(&e, 6);
    assert!(l.question && l.semblables[0].eleve == camara);
    assert_eq!(
        cartes(&e),
        [("Lus", "5"), ("À corriger", "2"), ("Prêts", "3")]
    );
    let memes = e.memes.expect("deux questions d'un coup");
    assert_eq!(memes.reponses.len(), 2);

    // « C'est lui » pour Diallo, « un autre enfant » pour Soumah.
    d.memes = vec![
        ReponseMeme {
            ligne: 4,
            eleve: Some(diallo),
        },
        ReponseMeme {
            ligne: 6,
            eleve: None,
        },
    ];
    let e = voir(&pool, &m.ctx, &d).await;
    assert!(e.memes.is_none());
    assert_eq!(cartes(&e), [("Lus", "5"), ("Prêts", "5")]);
    let avant = nombre(&pool, "eleve").await;
    let f = enregistrer(&pool, &m.ctx, &d, None).await.expect("import");
    assert!(f.refus.is_empty(), "{:?}", f.refus);
    assert!(
        f.details
            .contains(&"3 élèves déjà connus ont gardé leur fiche et leur matricule.".into()),
        "{:?}",
        f.details
    );
    assert_eq!(nombre(&pool, "eleve").await, avant + 2, "deux nouveaux");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM matricule_ecole WHERE deleted_at IS NULL"
        )
        .await,
        5
    );
    let inscriptions = |e: EleveId| {
        let pool = pool.clone();
        async move {
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM inscription WHERE eleve_id = '{}' AND deleted_at IS NULL",
                    e.0
                ),
            )
            .await
        }
    };
    for e in [bah, camara, diallo] {
        assert_eq!(inscriptions(e).await, 2);
    }
    // La fiche se complète sans rien perdre : la date de Diallo, le père de Bah.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM eleve
              WHERE (nom = 'Diallo' AND date_naissance = '2015-06-05')
                 OR (nom = 'Bah' AND prenom = 'Aïssatou' AND nom_pere = 'Ibrahima Bah')"
        )
        .await,
        2
    );
    // Mariama Bah répondait déjà d'elle : la même fiche, son numéro en plus, un seul contact.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
                   JOIN inscription i ON i.id = t.inscription_id
                  WHERE i.eleve_id = '{}' AND i.annee_scolaire_id <> '{}'
                    AND u.telephone = '+224622000101' AND t.contact_principal AND t.lien = 'mere'",
                bah.0, m.annee.0
            )
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE nom = 'Bah' AND prenom = 'Mariama'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE eleve_id = '{}' AND redoublant",
                camara.0
            )
        )
        .await,
        1
    );
}

/// D143 : la dette de l'an dernier bloque le retour, et l'écran le dit avant.
#[sqlx::test(migrations = false)]
async fn une_dette_se_dit_avant(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    poser_politique(
        &pool,
        &m.ctx,
        &DemandePolitique {
            annee: m.annee,
            consequence: Consequence::BloquerReinscription,
            type_frais: None,
            jours_apres_echeance: 0,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année");
    cloturer_d_office(&pool, m.annee.0).await;
    let d = csv("Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur\n\
         Bah;Aïssatou;F;02/03/2015;CM2;\nSow;Ali;M;02/03/2015;CM2;Nana Sow\n");
    let e = voir(&pool, &m.ctx, &d).await;
    let l = de(&e, 2);
    assert_eq!((l.etat, l.ton), ("Dette à régler", "alerte"));
    assert!(l.signaux[0].contains("GNF"), "{:?}", l.signaux);
    assert_eq!(cartes(&e), [("Lus", "2"), ("Prêts", "1"), ("De côté", "1")]);
}

/// Sans date de naissance, la même liste relue n'inscrit personne deux fois ; un vrai homonyme
/// se dit.
#[sqlx::test(migrations = false)]
async fn une_liste_sans_dates_se_relit_sans_doubler(pool: PgPool) {
    let m = preparer(&pool).await;
    let mut d = csv("Nom et prénoms;Sexe;Classe;Tuteur\n\
         Sow Ali;M;CM2 A;Nana Sow\nBarry Awa;F;CM2 A;Nana Barry\n\
         Keita Ali;M;CM2 A;Nana Keita\nTouré Awa;F;CM2 A;Nana Touré\n");
    let e = voir(&pool, &m.ctx, &d).await;
    // Dit une fois pour toute la liste, pas sous chaque élève.
    assert_eq!(
        e.remarques,
        [
            "4 élèves sans date de naissance : à compléter avant les examens.",
            "4 contacts sans téléphone : aucun message ne les atteindra."
        ]
    );
    assert!(e.lignes.iter().all(|l| l.signaux.is_empty()));
    enregistrer(&pool, &m.ctx, &d, None).await.expect("import");
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(cartes(&e), [("Lus", "4"), ("Prêts", "0"), ("De côté", "4")]);
    let l = de(&e, 2);
    assert_eq!((l.etat, l.question), ("Déjà inscrit", false));
    assert_eq!(l.semblables.len(), 1, "« un autre enfant » reste possible");
    d.memes = vec![ReponseMeme {
        ligne: 2,
        eleve: None,
    }];
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(de(&e, 2).etat, "Prêt");
    let f = enregistrer(&pool, &m.ctx, &d, None)
        .await
        .expect("homonyme");
    assert_eq!(f.titre, "1 élève inscrit en 2026-2027.");
    assert!(f.refus.is_empty(), "la personne a déjà répondu : {f:?}");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM eleve WHERE nom = 'Sow'").await,
        2
    );
}

/// Laisser une ligne, chercher, filtrer, et ce que la date d'arrivée propose.
#[sqlx::test(migrations = false)]
async fn laisser_chercher_filtrer(pool: PgPool) {
    let m = preparer(&pool).await;
    let mut texte = String::from("Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur;Tél\n");
    for n in 0..90 {
        texte.push_str(&format!(
            "Sow{n:02};Ali;M;{:02}/03/2015;CM2;Nana Sow{n:02};6210001{n:02}\n",
            n % 28 + 1
        ));
    }
    let mut d = csv(&texte);
    d.laissees = vec![2, 3];
    let vue = |groupe, texte: Option<&str>, page| VueImport {
        groupe,
        texte: texte.map(str::to_owned),
        page,
    };
    let c = |v: VueImport| {
        let (pool, ctx, d) = (pool.clone(), m.ctx, d.clone());
        async move {
            controler(&pool, &ctx, &d, &v, date!(2026 - 11 - 15))
                .await
                .expect("contrôle")
        }
    };
    let e = c(vue(None, None, Some(3))).await;
    assert_eq!((e.page, e.pages, e.lignes.len()), (3, 3, 10));
    let dernier = e.lignes.last().expect("ligne");
    assert_eq!((dernier.ligne, dernier.etat), (3, "Laissé de côté"));
    assert!(dernier.laissee && dernier.cases.is_empty());
    let e = c(vue(Some(GroupeImport::DeCote), None, None)).await;
    assert_eq!((e.compte.as_str(), e.filtre), ("2 sur 90 élèves", true));
    let e = c(vue(None, Some("sow07 ali"), None)).await;
    assert_eq!(e.lignes.len(), 1);
    let e = c(vue(None, Some("personne"), None)).await;
    assert_eq!(
        e.vide.as_deref(),
        Some("Aucun élève à ce nom dans cette liste.")
    );
    // Une carte vide ramène à toute la liste.
    let e = c(vue(Some(GroupeImport::ACorriger), None, None)).await;
    assert!(!e.filtre && e.cartes[0].actif);
    let conf = e.confirmation.expect("88 prêts");
    assert_eq!(conf.bouton, "Inscrire 88 élèves");
    let a = conf.arrivee.expect("l'année a commencé");
    assert_eq!(a.date, date!(2026 - 10 - 01));
    assert!(
        conf.a_savoir
            .iter()
            .any(|s| s.starts_with("88 élèves inscrits sans classe")),
        "{:?}",
        conf.a_savoir
    );
    let f = enregistrer(&pool, &m.ctx, &d, Some(date!(2026 - 11 - 10)))
        .await
        .expect("import");
    assert_eq!(f.details[0], "88 élèves sont encore sans classe.");
    assert_eq!(f.suites[0].ecran, "eleves.classes");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM inscription WHERE date_entree = '2026-11-10'"
        )
        .await,
        88
    );
}

/// Règle 140 : une liste importée par erreur s'annule ; ceux pour qui quelque chose s'est passé
/// restent, et sont nommés.
#[sqlx::test(migrations = false)]
async fn une_liste_s_annule_tant_que_rien_ne_s_est_passe(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let tables = [
        "eleve",
        "inscription",
        "tutelle",
        "frais_du",
        "echeance_eleve",
    ];
    let mut avant = Vec::new();
    for t in tables {
        avant.push(nombre(&pool, t).await);
    }
    // Bah Aïssatou est déjà en CM2 A : sa nouvelle homonyme prend un numéro.
    let d = csv("Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur;Tél\n\
         Bah;Aïssatou;F;09/09/2016;CM2 A;Autre Bah;621000101\n\
         Sow;Ali;M;02/03/2015;CM2 A;Nana Sow;621000102\n\
         Barry;Oumou;F;02/03/2015;CM2 B;Nana Barry;621000103\n");
    enregistrer(&pool, &m.ctx, &d, None).await.expect("import");
    let suffixes = "SELECT count(*) FROM inscription
                     WHERE suffixe_homonyme IS NOT NULL AND deleted_at IS NULL";
    assert_eq!(compter(&pool, suffixes).await, 2);
    let e = ecran_import(&pool, &m.ctx, false).await.expect("écran");
    assert_eq!(e.titre, "Importer une liste · 2026-2027");
    assert_eq!(e.listes.len(), 1);
    assert_eq!(
        (e.listes[0].titre.as_str(), e.listes[0].etat.as_str()),
        ("liste.csv", "3 élèves")
    );
    assert!(e.listes[0].annulable && e.listes[0].detail.contains(" à "));
    let import = e.listes[0].import;
    let a = apercu_annulation(&pool, &m.ctx, import)
        .await
        .expect("aperçu");
    assert_eq!(a.titre, "Annuler liste.csv ?");
    assert_eq!(a.bouton.as_deref(), Some("Retirer 3 élèves"));

    let e = annuler(&pool, &m.ctx, import, false)
        .await
        .expect("annuler");
    assert_eq!(e.fait.as_deref(), Some("3 élèves retirés."));
    assert_eq!(e.listes[0].etat, "Annulée");
    assert!(!e.listes[0].annulable);
    for (t, n) in tables.iter().zip(&avant) {
        assert_eq!(nombre(&pool, t).await, *n, "{t}");
    }
    assert_eq!(compter(&pool, suffixes).await, 0, "renumérotés");
    let e = annuler_import(&pool, &m.ctx, import)
        .await
        .expect_err("déjà");
    assert_eq!(e.code(), "IMPORT_COMMENCE");
    assert!(e.message_utilisateur().contains("déjà annulée"));

    // Le fichier corrigé revient : de nouvelles fiches, de nouveaux matricules.
    enregistrer(&pool, &m.ctx, &d, None).await.expect("reprise");
    let import = dernier_import(&pool).await;
    // Sow paie, Barry a une note.
    let sow = eleve(&pool, "Sow").await;
    let frais: uuid::Uuid = sqlx::query_scalar(
        "SELECT f.id FROM inscription i JOIN frais_du f ON f.inscription_id = i.id
          WHERE i.eleve_id = $1 AND i.deleted_at IS NULL",
    )
    .bind(sow.0)
    .fetch_one(&pool)
    .await
    .expect("frais");
    encaisser(&pool, &m.ctx, &paiement(&m, frais))
        .await
        .expect("encaisser");
    let barry: uuid::Uuid = sqlx::query_scalar(
        "SELECT i.id FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE e.nom = 'Barry' AND i.deleted_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("Barry");
    executer(
        &pool,
        &format!("UPDATE inscription SET statut = 'abandon', date_sortie = '2026-11-01' WHERE id = '{barry}'"),
    )
    .await;
    let a = apercu_annulation(&pool, &m.ctx, import)
        .await
        .expect("aperçu");
    assert_eq!(a.bouton.as_deref(), Some("Retirer 1 élève"));
    assert!(
        a.a_savoir
            .contains(&"1 élève reste, avec un paiement : SOW Ali.".into()),
        "{:?}",
        a.a_savoir
    );
    assert!(
        a.a_savoir
            .contains(&"1 élève reste, avec un départ : BARRY Oumou.".into()),
        "{:?}",
        a.a_savoir
    );
    let e = annuler(&pool, &m.ctx, import, false)
        .await
        .expect("annuler");
    assert_eq!(
        e.fait.as_deref(),
        Some("1 élève retiré. Restent : BARRY Oumou, SOW Ali.")
    );
    assert_eq!(e.listes[0].etat, "2 élèves sur 3");
    assert!(!e.listes[0].annulable);
    let a = apercu_annulation(&pool, &m.ctx, import)
        .await
        .expect("aperçu");
    assert_eq!(a.bouton, None);
}

fn paiement(m: &Monde, frais: uuid::Uuid) -> DemandePaiement {
    DemandePaiement {
        annee: m.annee,
        date: Some(LE),
        montant: 50_000,
        mode: "ESPECES".into(),
        reference: None,
        payeur: "Nana Sow".into(),
        tuteur: None,
        lignes: vec![Ligne {
            frais: frais.into(),
            montant: 50_000,
        }],
    }
}

/// Un élève connu avant l'import garde sa fiche quand la liste s'annule.
#[sqlx::test(migrations = false)]
async fn annuler_ne_touche_pas_la_fiche_d_un_ancien(pool: PgPool) {
    let m = l_annee_d_apres(&pool).await;
    let bah = eleve(&pool, "Bah").await;
    let d = csv("Nom;Prénom;Sexe;Date de naissance;Classe\n\
         Bah;Aïssatou;F;02/03/2015;7ème\nSow;Ali;M;02/03/2015;7ème\n");
    let r = importer_eleves(&pool, &m.ctx, &d, None)
        .await
        .expect("import");
    let r = annuler_import(&pool, &m.ctx, r.import.expect("import"))
        .await
        .expect("annuler");
    assert_eq!((r.retires, r.gardes.len()), (2, 0));
    assert_eq!(eleve(&pool, "Bah").await, bah);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM eleve WHERE nom = 'Sow' AND deleted_at IS NOT NULL"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM tutelle t JOIN inscription i ON i.id = t.inscription_id
                  WHERE i.eleve_id = '{}' AND t.deleted_at IS NULL",
                bah.0
            )
        )
        .await,
        1,
        "la tutelle de l'an dernier reste"
    );
}

/// Le même élève connu, écrit deux fois sans date, ne s'inscrit qu'une fois ; celui dont on a dit
/// « un autre enfant » ne se signale plus ; et le contact principal ne change pas de main parce
/// qu'une liste donne un autre nom.
#[sqlx::test(migrations = false)]
async fn deux_lignes_pour_un_eleve_et_un_seul_contact_principal(pool: PgPool) {
    let m = l_annee_d_apres(&pool).await;
    executer(
        &pool,
        "UPDATE eleve SET date_naissance = NULL,
                nom_pere = CASE nom WHEN 'Camara' THEN 'Alpha Camara' ELSE nom_pere END
          WHERE nom IN ('Diallo', 'Camara')",
    )
    .await;
    let (bah, diallo) = (eleve(&pool, "Bah").await, eleve(&pool, "Diallo").await);
    let mut d = csv("Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur;Tél;Père\n\
         Diallo;Aïssatou;F;;7ème;;;\nDiallo;Aïssatou;F;;7ème;;;\n\
         Bah;Aïssatou;F;02/03/2015;7ème;Lamine Camara;622000109;\n\
         Camara;Aïssatou;F;;7ème;;;Alpha Camara\n");
    let memes = voir(&pool, &m.ctx, &d)
        .await
        .memes
        .expect("trois questions");
    d.memes = memes.reponses;
    assert_eq!(d.memes.len(), 3);
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(de(&e, 2).etat, "Déjà connu");
    assert!(
        de(&e, 3)
            .signaux
            .contains(&"Même élève que la ligne 2 : inscrit une seule fois.".into()),
        "{:?}",
        de(&e, 3).signaux
    );

    // La seconde ligne, et la dernière, sont d'autres enfants du même nom.
    d.memes[1].eleve = None;
    d.memes[2].eleve = None;
    let r = importer_eleves(&pool, &m.ctx, &d, None)
        .await
        .expect("import");
    assert_eq!((r.inscrits.len(), r.ignorees), (4, 0));
    assert!(
        r.messages.iter().all(|x| x.code != "DOUBLON_POSSIBLE"),
        "{:?}",
        r.messages
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE eleve_id = '{}'",
                diallo.0
            )
        )
        .await,
        2
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
                   JOIN inscription i ON i.id = t.inscription_id
                  WHERE i.eleve_id = '{}' AND i.annee_scolaire_id <> '{}'
                    AND t.contact_principal = (u.prenom = 'Mariama')",
                bah.0, m.annee.0
            )
        )
        .await,
        2,
        "sa mère reste le contact principal, l'autre s'ajoute"
    );
}

/// La caisse passe juste avant : l'annulation attend, garde l'élève qui vient de payer, et
/// retire les autres.
#[sqlx::test(migrations = false)]
async fn annuler_attend_la_caisse_et_garde_qui_a_paye(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let d = csv("Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur\n\
         Sow;Ali;M;02/03/2015;CM2 A;Nana Sow\nKeita;Awa;F;04/03/2015;CM2 A;Nana Keita\n");
    let r = importer_eleves(&pool, &m.ctx, &d, None)
        .await
        .expect("import");
    let frais: uuid::Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
        .bind(r.inscrits[0].inscription.0)
        .fetch_one(&pool)
        .await
        .expect("frais");
    // Une main posée sur ses frais retient les deux, dans l'ordre où ils arrivent.
    let mut main = pool.begin().await.expect("transaction");
    sqlx::query("SELECT 1 FROM frais_du WHERE id = $1 FOR UPDATE")
        .bind(frais)
        .execute(&mut *main)
        .await
        .expect("verrou");
    let en_attente = async |combien: i64| {
        for _ in 0..200 {
            let n = compter(
                &pool,
                "SELECT count(*) FROM pg_stat_activity
                  WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .await;
            if n >= combien {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("personne n'attend");
    };
    let demande = paiement(&m, frais);
    let (paye, annule, ()) = tokio::join!(
        encaisser(&pool, &m.ctx, &demande),
        async {
            en_attente(1).await;
            annuler_import(&pool, &m.ctx, r.import.expect("import")).await
        },
        async {
            en_attente(2).await;
            main.rollback().await.expect("lâcher");
        }
    );
    paye.expect("le paiement passe");
    let a = annule.expect("l'annulation aussi");
    assert_eq!((a.retires, a.gardes), (1, vec!["SOW Ali".to_owned()]));
}

/// Un paiement et l'annulation en même temps : l'un des deux passe, jamais les deux.
#[sqlx::test(migrations = false)]
async fn payer_pendant_qu_on_annule(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    for n in 0..4 {
        let d = csv(&format!(
            "Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur\nSow{n};Ali;M;02/03/2015;CM2 A;Nana Sow{n}\n"
        ));
        let r = importer_eleves(&pool, &m.ctx, &d, None)
            .await
            .expect("import");
        let i = r.inscrits[0].inscription;
        let frais: uuid::Uuid =
            sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
                .bind(i.0)
                .fetch_one(&pool)
                .await
                .expect("frais");
        let demande = paiement(&m, frais);
        let (paye, annule) = tokio::join!(
            encaisser(&pool, &m.ctx, &demande),
            annuler_import(&pool, &m.ctx, r.import.expect("import"))
        );
        assert!(
            paye.is_ok() != annule.is_ok(),
            "essai {n} : {paye:?} {annule:?}"
        );
        let vivants = compter(
            &pool,
            &format!(
                "SELECT count(*) FROM frais_du WHERE inscription_id = '{}' AND deleted_at IS NULL",
                i.0
            ),
        )
        .await;
        assert_eq!(vivants == 1, paye.is_ok(), "essai {n}");
    }
}

/// Ce qui empêche d'importer se dit, avec où aller ; et qui n'a pas le droit ne voit rien.
#[sqlx::test(migrations = false)]
async fn avant_l_annee_et_sans_le_droit(pool: PgPool) {
    let ctx = installer(&pool).await;
    let e = ecran_import(&pool, &ctx, false).await.expect("écran");
    assert!(e.bloque.is_some());
    assert_eq!(e.ouvrir.expect("où").ecran, "reglages.annee");
    let d = csv("Nom;Sexe\nBah Awa;F\n");
    assert_eq!(
        code(controler(&pool, &ctx, &d, &VueImport::default(), LE).await),
        "ANNEE_A_OUVRIR"
    );
    let comptable = membre(&pool, &ctx, "622000778", "comptable").await;
    assert_eq!(
        code(ecran_import(&pool, &comptable, false).await),
        "INTERDIT"
    );
    assert_eq!(
        code(controler(&pool, &comptable, &d, &VueImport::default(), LE).await),
        "INTERDIT"
    );
    assert_eq!(
        code(enregistrer(&pool, &comptable, &d, None).await),
        "INTERDIT"
    );
    let rien = ImportListeId(uuid::Uuid::now_v7());
    assert_eq!(
        code(apercu_annulation(&pool, &comptable, rien).await),
        "INTERDIT"
    );
    assert_eq!(
        code(annuler_import(&pool, &comptable, rien).await),
        "INTERDIT"
    );
    assert_eq!(code(annuler_import(&pool, &ctx, rien).await), "INTROUVABLE");
}

/// La liste entre dans l'année de travail ; l'année suivante ouverte, l'écran le rappelle. Les
/// listes de l'année, la dernière d'abord, cinq puis toutes.
#[sqlx::test(migrations = false)]
async fn l_annee_et_les_listes_passees(pool: PgPool) {
    let m = preparer(&pool).await;
    for n in 0..6 {
        let mut d = csv(&format!("Nom;Prénom;Sexe;Classe\nSow{n};Ali;M;CM2\n"));
        d.nom_fichier = format!("liste {n}.csv");
        importer_eleves(&pool, &m.ctx, &d, None)
            .await
            .expect("import");
    }
    ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année");
    let e = ecran_import(&pool, &m.ctx, false).await.expect("écran");
    assert_eq!(
        e.a_savoir.as_deref(),
        Some(
            "La liste entre dans 2026-2027. Pour 2027-2028, les élèves se réinscrivent sans fichier."
        )
    );
    assert_eq!(e.listes.len(), 5);
    assert_eq!(e.listes[0].titre, "liste 5.csv");
    assert_eq!(e.toutes.as_deref(), Some("Voir les 6 listes"));
    let e = ecran_import(&pool, &m.ctx, true).await.expect("écran");
    assert_eq!((e.listes.len(), e.toutes), (6, None));
    // Un fichier qui n'est pas une liste d'élèves.
    assert_eq!(
        code(
            controler(
                &pool,
                &m.ctx,
                &csv("Article;Prix\nCraie;500\n"),
                &VueImport::default(),
                LE
            )
            .await
        ),
        "COLONNES_ESSENTIELLES"
    );
}

/// Un refus au dernier moment dit pourquoi, et rien n'est écrit.
#[sqlx::test(migrations = false)]
async fn un_refus_au_dernier_moment_dit_pourquoi(pool: PgPool) {
    let m = preparer(&pool).await;
    let avant = nombre(&pool, "eleve").await;
    let d = csv("Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur;Tél\n\
         Sow;Ali;M;02/03/2015;CM2 A;Nana Sow;622 11 22 33 / 664001122\n");
    let e = voir(&pool, &m.ctx, &d).await;
    assert_eq!(
        de(&e, 2).signaux,
        ["Second numéro non repris : 664 00 11 22."]
    );
    let e = enregistrer(&pool, &m.ctx, &d, Some(date!(2025 - 01 - 01)))
        .await
        .expect_err("avant l'année");
    assert_eq!(e.code(), "RIEN_A_IMPORTER");
    let dit = e.message_utilisateur();
    assert!(
        dit.starts_with("Aucun élève n'est inscrit. Ligne 2, SOW Ali : "),
        "{dit}"
    );
    assert_eq!(nombre(&pool, "eleve").await, avant);
    assert!(
        ecran_import(&pool, &m.ctx, true)
            .await
            .expect("écran")
            .listes
            .is_empty(),
        "un import vide ne laisse pas de liste"
    );
}
