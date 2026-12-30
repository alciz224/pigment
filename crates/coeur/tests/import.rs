//! Tranche T1, sous-étape S4 : import des élèves (Q5 ; référence P7 ; D-027). Les fichiers
//! sont tels qu'on les reçoit : points-virgules, accents en Windows-1252, colonnes nommées à
//! la façon de l'école, dates à la guinéenne, sexes notés « M » ou « Fille ».

mod commun;

use coeur::acces::ajuster_permission;
use coeur::contexte::Contexte;
use coeur::scolarite::import::{
    DemandeImport, ResultatImport, TAILLE_MAX, controler_import, importer_eleves,
};
use commun::notes::{self, Monde};
use commun::{compter, executer, membre};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use sqlx::PgPool;

fn code<T: std::fmt::Debug>(r: Result<T, coeur::Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

fn demande(m: &Monde, nom: &str, contenu: Vec<u8>) -> DemandeImport {
    DemandeImport {
        annee: Some(m.annee),
        nom_fichier: nom.into(),
        contenu,
        ..DemandeImport::default()
    }
}

/// Un CSV comme Excel français l'enregistre sous Windows.
fn csv_windows(texte: &str) -> Vec<u8> {
    encoding_rs::WINDOWS_1252.encode(texte).0.into_owned()
}

async fn importer(pool: &PgPool, ctx: &Contexte, d: &DemandeImport) -> ResultatImport {
    importer_eleves(pool, ctx, d, None).await.expect("import")
}

fn codes_de(r: &ResultatImport, numero: usize) -> Vec<String> {
    r.messages
        .iter()
        .filter(|m| m.numero == numero)
        .map(|m| m.code.clone())
        .collect()
}

const ELEVES: &str = "SELECT count(*) FROM eleve";

/// Le contrôle lit un CSV de Windows tel quel, juge chaque ligne, et n'écrit rien.
#[sqlx::test(migrations = false)]
async fn le_controle_lit_un_csv_de_windows_et_n_ecrit_rien(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let avant = compter(&pool, ELEVES).await;
    let fichier = csv_windows(
        "NOMS;Prénoms;Sexe;Né(e) le;Niveau;Classe;Père;Tél;Remarques\n\
         Sow;Fatoumata;Fille;12/05/2015;CM2;cm2 a;Ibrahima Sow;622 11 22 33;\n\
         ;Mamadou;M;;CM2;;;;\n\
         Keïta;Sékou;Garçon;hier;7E;;;;\n\
         Bah;Aïssatou;F;02/03/2015;CM2;CM2 A;;;\n\
         Barry;Oumou;F;01/01/2031;CM2;;;;\n\
         Sow;Fatoumata;F;12/05/2015;CM2;;;;\n",
    );
    let r = controler_import(&pool, &m.ctx, &demande(&m, "liste.csv", fichier))
        .await
        .expect("contrôle");
    assert_eq!(
        compter(&pool, ELEVES).await,
        avant,
        "le contrôle n'écrit rien"
    );
    assert_eq!(r.colonnes.ignorees, ["Remarques"]);
    assert_eq!(r.lignes.len(), 6);
    let erreurs = |i: usize| {
        r.lignes[i]
            .erreurs
            .iter()
            .map(|p| p.code)
            .collect::<Vec<_>>()
    };
    let avertis = |i: usize| {
        r.lignes[i]
            .avertissements
            .iter()
            .map(|p| p.code)
            .collect::<Vec<_>>()
    };
    assert!(r.lignes[0].importable(), "{:?}", r.lignes[0]);
    assert_eq!(r.lignes[0].nom, "Sow");
    assert_eq!(
        r.lignes[0].prenom, "Fatoumata",
        "accents de Windows-1252 relus"
    );
    assert_eq!(r.lignes[0].classe.as_deref(), Some("CM2 A"));
    assert_eq!(erreurs(1), ["NOM_MANQUANT"]);
    // 7E existe au référentiel, mais pas dans les cycles de l'école (primaire).
    assert_eq!(erreurs(2), ["NIVEAU_NON_PROPOSE"]);
    assert_eq!(avertis(2), ["DATE_ILLISIBLE", "SANS_TUTEUR"]);
    assert_eq!(erreurs(3), ["DEJA_INSCRIT"]);
    assert_eq!(erreurs(4), ["DATE_NAISSANCE_FUTURE"]);
    // Deux fois dans la liste, même date : inscrite une seule fois.
    assert_eq!(erreurs(5), ["DOUBLON_DANS_LE_FICHIER"]);
    assert_eq!(r.importables(), 1);
}

/// L'import inscrit, donne les matricules, crée les tuteurs (lien « père » d'après la
/// colonne), place en classe ; ce qui coince est dit ligne par ligne.
#[sqlx::test(migrations = false)]
async fn l_import_inscrit_les_eleves_et_les_place(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let fichier = csv_windows(
        "Nom;Prénom;Sexe;Date de naissance;Niveau;Classe;Père;Téléphone;Redoublant;Matricule\n\
         Sow;Fatoumata;F;12/05/2015;CM2;CM2 A;Ibrahima Sow;622112233;non;2019-0042\n\
         Sow;Alpha;M;03/09/2014;CM2;CM2 B;Ibrahima Sow;+224 622 11 22 33;oui;\n\
         Condé;Kadiatou;F;;CM2;CM2 Z;Lansana Condé;;;\n\
         Diallo;Thierno;M;07/07/2015;CM2;CM2 A;;;;\n\
         Barry;Oumou;F;01/01/2015;CP9;;;;;\n",
    );
    let r = importer(&pool, &m.ctx, &demande(&m, "liste.csv", fichier)).await;
    assert_eq!(r.inscrits.len(), 4, "{:?}", r.messages);
    assert_eq!(r.ignorees, 1);
    assert_eq!(codes_de(&r, 6), ["NIVEAU_INCONNU"]);
    assert_eq!(r.places(), 2, "{:?}", r.messages);
    let place = |n: usize| {
        r.inscrits
            .iter()
            .find(|l| l.numero == n)
            .and_then(|l| l.classe.clone())
    };
    assert_eq!(place(2).as_deref(), Some("CM2 A"));
    assert_eq!(place(3).as_deref(), Some("CM2 B"));
    // Classe inconnue : inscrit sans classe ; sans tuteur : inscrit, pas placé (contact
    // principal exigé par la répartition).
    assert_eq!(place(4), None);
    assert_eq!(place(5), None);
    assert!(
        codes_de(&r, 5).contains(&"SANS_TUTEUR".to_owned()),
        "{:?}",
        r.messages
    );
    assert!(
        codes_de(&r, 5).contains(&"CONTACT_PRINCIPAL_MANQUANT".to_owned()),
        "{:?}",
        r.messages
    );
    assert!(codes_de(&r, 2).contains(&"MATRICULE_NON_REPRIS".to_owned()));

    // Matricules donnés par l'école, tous différents.
    let mut matricules: Vec<&str> = r.inscrits.iter().map(|l| l.matricule.as_str()).collect();
    matricules.sort_unstable();
    matricules.dedup();
    assert_eq!(matricules.len(), 4);
    assert!(
        matricules.iter().all(|m| m.starts_with("2026")),
        "{matricules:?}"
    );

    // Les deux enfants Sow : un seul tuteur, père, contact principal, téléphone rangé.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE nom = 'Sow' AND prenom = 'Ibrahima'
                AND telephone = '+224622112233'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
              WHERE u.nom = 'Sow' AND t.lien = 'pere' AND t.contact_principal"
        )
        .await,
        2
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM inscription i JOIN eleve e ON e.id = i.eleve_id
              WHERE e.prenom = 'Alpha' AND i.redoublant AND e.sexe = 'M'
                AND e.date_naissance = '2014-09-03'"
        )
        .await,
        1
    );
    // Auteur et appareil.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE modifie_par = '{}' AND appareil_id = '{}'
                   AND eleve_id IN (SELECT id FROM eleve WHERE prenom IN ('Fatoumata', 'Alpha', 'Kadiatou', 'Thierno'))",
                m.ctx.utilisateur_id.0, m.ctx.appareil_id.0
            )
        )
        .await,
        4
    );
}

/// Un vrai classeur Excel : dates et téléphones en cellules numériques.
#[sqlx::test(migrations = false)]
async fn un_vrai_classeur_excel_se_lit_aussi(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let mut classeur = Workbook::new();
    let feuille = classeur.add_worksheet();
    let format_date = Format::new().set_num_format("dd/mm/yyyy");
    for (c, t) in [
        "Nom",
        "Prénom",
        "Sexe",
        "Date de naissance",
        "Classe",
        "Tuteur",
        "Tel",
    ]
    .iter()
    .enumerate()
    {
        feuille.write_string(0, c as u16, *t).expect("en-tête");
    }
    feuille.write_string(1, 0, "Camara").expect("cellule");
    feuille.write_string(1, 1, "Mariam").expect("cellule");
    feuille.write_string(1, 2, "f").expect("cellule");
    feuille
        .write_datetime_with_format(
            1,
            3,
            ExcelDateTime::from_ymd(2015, 11, 23).expect("date"),
            &format_date,
        )
        .expect("date");
    feuille.write_string(1, 4, "CM2 A").expect("cellule");
    feuille
        .write_string(1, 5, "Aminata Camara")
        .expect("cellule");
    feuille
        .write_number(1, 6, 628_445_566.0)
        .expect("téléphone");
    let contenu = classeur.save_to_buffer().expect("classeur");

    // Le nom du fichier ne compte pas : c'est le contenu qui dit que c'est un classeur.
    let mut d = demande(&m, "liste.csv", contenu);
    d.niveau_par_defaut = Some("CM2".into());
    let r = importer(&pool, &m.ctx, &d).await;
    assert_eq!(r.inscrits.len(), 1, "{:?}", r.messages);
    assert_eq!(r.places(), 1);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM eleve WHERE nom = 'Camara' AND prenom = 'Mariam'
                AND date_naissance = '2015-11-23' AND sexe = 'F'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE telephone = '+224628445566'"
        )
        .await,
        1
    );
}

/// Relancer le même fichier n'inscrit personne deux fois ; deux imports simultanés non plus.
#[sqlx::test(migrations = false)]
async fn relancer_le_meme_fichier_n_inscrit_personne_deux_fois(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let fichier = csv_windows(
        "Nom;Prénom;Sexe;Date de naissance;Niveau\n\
         Sow;Fatoumata;F;12/05/2015;CM2\n\
         Kourouma;Moussa;M;14/02/2015;CM2\n",
    );
    let d = demande(&m, "liste.csv", fichier);
    let r = importer(&pool, &m.ctx, &d).await;
    assert_eq!(r.inscrits.len(), 2);
    let r = importer(&pool, &m.ctx, &d).await;
    assert!(r.inscrits.is_empty());
    assert_eq!(r.ignorees, 2);
    assert_eq!(codes_de(&r, 2), ["DEJA_INSCRIT"]);

    for n in 0..3 {
        let fichier = csv_windows(&format!(
            "Nom;Prénom;Sexe;Date de naissance;Niveau\nSylla{n};Awa;F;01/02/2015;CM2\n"
        ));
        let d = demande(&m, "liste.csv", fichier);
        let (a, b) = tokio::join!(
            importer_eleves(&pool, &m.ctx, &d, None),
            importer_eleves(&pool, &m.ctx, &d, None)
        );
        let (a, b) = (a.expect("a"), b.expect("b"));
        assert_eq!(a.inscrits.len() + b.inscrits.len(), 1, "essai {n}");
        assert_eq!(
            compter(
                &pool,
                &format!("SELECT count(*) FROM eleve WHERE nom = 'Sylla{n}'")
            )
            .await,
            1
        );
    }
}

/// La même personne (même nom, même téléphone) répond de ses enfants sous une seule fiche,
/// dans le fichier comme dans l'école ; autre téléphone, ou pas de téléphone : une autre fiche.
#[sqlx::test(migrations = false)]
async fn la_meme_personne_garde_une_seule_fiche_de_tuteur(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let premier = csv_windows(
        "Nom;Prénom;Sexe;Niveau;Tuteur;Téléphone\nTraoré;Ali;M;CM2;Hawa Traoré;622000901\n",
    );
    importer(&pool, &m.ctx, &demande(&m, "a.csv", premier)).await;
    let second = csv_windows(
        "Nom;Prénom;Sexe;Niveau;Tuteur;Téléphone\n\
         Traoré;Binta;F;CM2;HAWA TRAORE;622 000 901\n\
         Traoré;Cheick;M;CM2;Hawa Traoré;622000902\n\
         Traoré;Djénab;F;CM2;Moussa Traoré;\n\
         Traoré;Fanta;F;CM2;Moussa Traoré;\n",
    );
    let r = importer(&pool, &m.ctx, &demande(&m, "b.csv", second)).await;
    assert_eq!(r.inscrits.len(), 4);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE upper(nom) IN ('TRAORÉ', 'TRAORE')"
        )
        .await,
        4,
        "Ali et Binta : une fiche ; Cheick (autre téléphone) : une autre ; sans téléphone, \
         deux homonymes ne sont pas confondus"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
              WHERE u.telephone = '+224622000901' AND t.lien = 'tuteur'"
        )
        .await,
        2
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM tuteur WHERE telephone = '+224622000901'"
        )
        .await,
        1
    );
}

/// Une ligne refusée à l'écriture est défaite seule, sans rien laisser ; les autres passent.
#[sqlx::test(migrations = false)]
async fn une_ligne_refusee_a_l_ecriture_ne_laisse_rien(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let trop_long = "X".repeat(150);
    let fichier = csv_windows(&format!(
        "Nom;Prénom;Sexe;Niveau;Tuteur\n\
         Bangoura;Ismaël;M;CM2;Fodé Bangoura\n\
         Soumah;Aïcha;F;CM2;{trop_long}\n\
         Fofana;Lamine;M;CM2;Nana Fofana\n"
    ));
    let r = importer(&pool, &m.ctx, &demande(&m, "liste.csv", fichier)).await;
    assert_eq!(r.inscrits.len(), 2, "{:?}", r.messages);
    assert_eq!(r.ignorees, 1);
    assert_eq!(codes_de(&r, 3), ["CHAMP_TROP_LONG"]);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM eleve WHERE nom = 'Soumah'").await,
        0,
        "l'élève de la ligne refusée n'est pas resté"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM eleve WHERE nom IN ('Bangoura', 'Fofana')"
        )
        .await,
        2
    );
}

/// Une panne défait tout l'import : pas d'import à moitié fait.
#[sqlx::test(migrations = false)]
async fn une_panne_defait_tout_l_import(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let avant = compter(&pool, ELEVES).await;
    let fichier = csv_windows(
        "Nom;Prénom;Sexe;Niveau;Tuteur\n\
         Bangoura;Ismaël;M;CM2;\n\
         Fofana;Lamine;M;CM2;Nana Fofana\n",
    );
    executer(&pool, "ALTER TABLE tutelle RENAME TO tutelle_en_panne").await;
    let r = importer_eleves(&pool, &m.ctx, &demande(&m, "liste.csv", fichier), None).await;
    executer(&pool, "ALTER TABLE tutelle_en_panne RENAME TO tutelle").await;
    assert_eq!(code(r), "TECHNIQUE");
    assert_eq!(
        compter(&pool, ELEVES).await,
        avant,
        "rien n'est resté de la première ligne"
    );
}

/// Qui peut importer, qui peut placer ; les fichiers refusés.
#[sqlx::test(migrations = false)]
async fn les_droits_et_les_fichiers_refuses(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let fichier = csv_windows("Nom;Prénom;Sexe;Niveau;Classe\nSow;Awa;F;CM2;CM2 A\n");
    let d = demande(&m, "liste.csv", fichier);
    let comptable = membre(&pool, &m.ctx, "622000777", "comptable").await;
    assert_eq!(
        code(controler_import(&pool, &comptable, &d).await),
        "INTERDIT"
    );
    assert_eq!(
        code(importer_eleves(&pool, &comptable, &d, None).await),
        "INTERDIT"
    );
    assert_eq!(
        code(importer_eleves(&pool, &m.prof, &d, None).await),
        "INTERDIT"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM eleve WHERE nom = 'Sow'").await,
        0
    );

    // La secrétaire importe ; sans le droit de répartir, personne n'est placé.
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    ajuster_permission(&pool, &m.ctx, "secretaire", "repartition.gerer", false)
        .await
        .expect("retirer la répartition");
    let r = importer(&pool, &secretaire, &d).await;
    assert_eq!(r.inscrits.len(), 1);
    assert_eq!(r.places(), 0);
    assert_eq!(
        codes_de(&r, 2),
        [
            "SANS_DATE_DE_NAISSANCE",
            "SANS_TUTEUR",
            "PLACEMENT_NON_AUTORISE"
        ]
    );

    let refus = async |nom: &str, contenu: Vec<u8>| {
        code(controler_import(&pool, &m.ctx, &demande(&m, nom, contenu)).await)
    };
    assert_eq!(refus("liste.csv", Vec::new()).await, "FICHIER_VIDE");
    assert_eq!(refus("liste.csv", b"\n;;\n".to_vec()).await, "FICHIER_VIDE");
    assert_eq!(
        refus("liste.csv", vec![b'a'; TAILLE_MAX + 1]).await,
        "FICHIER_TROP_GROS"
    );
    assert_eq!(
        refus("liste.csv", b"Article;Prix\nCahier;5000\n".to_vec()).await,
        "COLONNES_ESSENTIELLES"
    );
    assert_eq!(
        refus("liste.xlsx", b"ceci n'est pas un classeur".to_vec()).await,
        "FICHIER_ILLISIBLE"
    );
    assert_eq!(
        refus("liste.xlsx", b"PK\x03\x04 abime".to_vec()).await,
        "FICHIER_ILLISIBLE"
    );
}
