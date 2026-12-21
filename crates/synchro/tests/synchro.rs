//! T3 Y1 : paquets et application, d'une base à l'autre (D-024).
//!
//! Chaque test a deux bases : celle de l'école (fournie par `sqlx::test`) et celle du cloud,
//! créée à côté sur le même serveur puis supprimée.

#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::base::Serveur;
use coeur::portee::{Portee, Presence, TABLES};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use synchro::{Ligne, Paquet, Partenaire, Sens, appliquer, preparer_paquet, synchroniser};
use time::macros::date;
use uuid::Uuid;

use commun::notes::{self, Monde};
use commun::{compter, executer, id};

/// La base du cloud, à côté de celle de l'école ; supprimée par `fermer`.
struct Cloud {
    pool: PgPool,
    nom: String,
    admin: PgPool,
}

impl Cloud {
    async fn ouvrir(ecole: &PgPool) -> Cloud {
        // Le préfixe des bases de sqlx::test : une base oubliée par un test en échec est
        // ramassée avec les autres.
        let nom = format!("_sqlx_test_cloud_{}", id().simple());
        executer(ecole, &format!("CREATE DATABASE {nom}")).await;
        let options = ecole.connect_options().as_ref().clone().database(&nom);
        let pool = PgPoolOptions::new()
            .max_connections(6)
            .connect_with(options)
            .await
            .expect("connexion au cloud");
        commun::migrer(&pool, Serveur::Cloud).await;
        let mut cx = pool.acquire().await.expect("connexion");
        coeur::referentiels::charger_embarques(&mut cx)
            .await
            .expect("référentiels du cloud");
        drop(cx);
        Cloud {
            pool,
            nom,
            admin: ecole.clone(),
        }
    }

    async fn fermer(self) {
        self.pool.close().await;
        executer(
            &self.admin,
            &format!("DROP DATABASE {} WITH (FORCE)", self.nom),
        )
        .await;
    }
}

fn de(m: &Monde) -> Partenaire {
    Partenaire::Ecole(m.ctx.ecole_id)
}

/// Les tables qui montent de l'école et existent des deux côtés.
fn montantes() -> impl Iterator<Item = &'static str> {
    TABLES
        .iter()
        .filter(|t| {
            matches!(
                t.portee,
                Portee::Ecole | Portee::EcoleAnnee | Portee::Globale
            ) && t.presence == Presence::Partout
        })
        .map(|t| t.nom)
}

async fn contenu(pool: &PgPool, table: &str) -> String {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY t.id), '[]')::text FROM \"{table}\" t"
    )))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("{table} : {e}"))
}

/// Toutes les tables montantes sont identiques, ligne pour ligne et colonne pour colonne.
async fn identiques(ecole: &PgPool, cloud: &PgPool) {
    for t in montantes() {
        assert_eq!(
            contenu(ecole, t).await,
            contenu(cloud, t).await,
            "la table {t} diffère"
        );
    }
}

/// Une semaine de travail : des élèves de plus, des évaluations, des notes, des fiches
/// corrigées, un élève changé de classe.
async fn une_semaine(pool: &PgPool, m: &Monde) {
    for n in 0..12 {
        let classe = if n % 2 == 0 { m.cm2a } else { m.cm2b };
        notes::eleve(pool, &m.ctx, m.annee, &format!("Sow{n}"), classe).await;
    }
    for jour in [date!(2026 - 10 - 12), date!(2026 - 10 - 14)] {
        let e = notes::evaluation(pool, &m.prof, m.maths, "DEVOIR", jour).await;
        let lignes: Vec<_> = m
            .eleves
            .iter()
            .enumerate()
            .map(|(k, i)| notes::notee(*i, &format!("{}.5", 10 + k)))
            .collect();
        notes::noter(pool, &m.prof, e, &lignes).await;
    }
    executer(pool, "UPDATE tuteur SET profession = 'Commerçante'").await;
    executer(
        pool,
        "UPDATE tuteur SET telephone = '+224622123456' WHERE nom = 'Bah'",
    )
    .await;
}

/// Le livrable de Y1 : une semaine hors ligne, puis des lots de sept modifications ; le cloud
/// a exactement les mêmes lignes. Puis plus rien à envoyer.
#[sqlx::test(migrations = false)]
async fn une_semaine_hors_ligne_arrive_entiere(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    une_semaine(&pool, &m).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let ecrites = compter(&pool, "SELECT count(*) FROM journal_modification").await;
    assert!(ecrites > 200, "une vraie semaine : {ecrites} écritures");

    let b = synchroniser(&pool, de(&m), &cloud.pool, 7)
        .await
        .expect("synchro");
    assert!(b.lots > 20, "{} lots", b.lots);
    assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    assert_eq!(b.rapport.tracees, 0);
    identiques(&pool, &cloud.pool).await;
    // La réception ne journalise pas : le cloud ne renverrait pas l'école à l'école.
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM journal_modification WHERE table_nom IN ('note', 'inscription', 'eleve')"
        )
        .await,
        0
    );
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );

    // À jour : aucun lot de plus.
    let encore = synchroniser(&pool, de(&m), &cloud.pool, 7)
        .await
        .expect("synchro");
    assert_eq!(encore.lots, 0);

    // Le lendemain : une note corrigée, une suite qui ne porte que cela.
    executer(&pool, "UPDATE note SET valeur = 19 WHERE valeur = 10.5").await;
    let lendemain = synchroniser(&pool, de(&m), &cloud.pool, 7)
        .await
        .expect("synchro");
    assert_eq!(lendemain.rapport.remplacees, 2);
    identiques(&pool, &cloud.pool).await;
    cloud.fermer().await;
}

/// Un lot reçu deux fois (la réponse s'est perdue, l'école renvoie) : rien de plus, ni ligne ni
/// conflit.
#[sqlx::test(migrations = false)]
async fn un_lot_renvoye_ne_change_rien(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let lot = preparer_paquet(&pool, de(&m).id(), Sens::Montant, 0, 5000)
        .await
        .expect("paquet");
    let premier = appliquer(&cloud.pool, de(&m), &lot).await.expect("premier");
    assert!(premier.creees > 0);
    let second = appliquer(&cloud.pool, de(&m), &lot).await.expect("second");
    assert_eq!(
        second.creees + second.remplacees + second.tracees,
        0,
        "{second:?}"
    );
    assert_eq!(second.ignorees, premier.creees + premier.remplacees);
    assert!(second.refus.is_empty());
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );
    // Puis tout le reste, et les deux bouts sont égaux.
    synchroniser(&pool, de(&m), &cloud.pool, 50)
        .await
        .expect("synchro");
    identiques(&pool, &cloud.pool).await;
    cloud.fermer().await;
}

/// Un envoi coupé (un lot préparé jamais reçu) reprend où la réception en est ; un lot qui
/// laisserait un trou est refusé entier.
#[sqlx::test(migrations = false)]
async fn un_envoi_coupe_reprend_ou_il_s_est_arrete(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let p = de(&m);
    let lot1 = preparer_paquet(&pool, p.id(), Sens::Montant, 0, 30)
        .await
        .expect("lot 1");
    appliquer(&cloud.pool, p, &lot1).await.expect("lot 1");
    assert_eq!(
        synchro::dernier_recu(&cloud.pool, p).await.expect("état"),
        lot1.jusqu_a
    );
    // Le lot 2 part et se perd.
    let lot2 = preparer_paquet(&pool, p.id(), Sens::Montant, lot1.jusqu_a, 30)
        .await
        .expect("lot 2");
    // Le lot 3, lui, arrive : il laisserait un trou.
    let lot3 = preparer_paquet(&pool, p.id(), Sens::Montant, lot2.jusqu_a, 30)
        .await
        .expect("lot 3");
    let trou = appliquer(&cloud.pool, p, &lot3).await.expect_err("trou");
    assert_eq!(trou.code(), "LOT_DISCONTINU");
    assert_eq!(
        synchro::dernier_recu(&cloud.pool, p).await.expect("état"),
        lot1.jusqu_a
    );
    // La reprise repart du lot 2.
    let b = synchroniser(&pool, p, &cloud.pool, 30)
        .await
        .expect("reprise");
    assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    identiques(&pool, &cloud.pool).await;
    cloud.fermer().await;
}

fn ligne(table: &str, colonnes: serde_json::Value) -> Ligne {
    let id = colonnes["id"].as_str().expect("id").parse().expect("uuid");
    Ligne {
        table: table.into(),
        id,
        version: colonnes["version"].as_i64().expect("version"),
        colonnes,
    }
}

async fn ligne_de(pool: &PgPool, table: &str, filtre: &str) -> Ligne {
    let v: serde_json::Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT to_jsonb(t) FROM \"{table}\" t WHERE {filtre} LIMIT 1"
    )))
    .fetch_one(pool)
    .await
    .expect("ligne");
    ligne(table, v)
}

/// D39 : une école n'écrit que ses lignes, et pas les référentiels ; le cloud ne descend que
/// les référentiels ; un paquet au nom d'un autre est refusé entier.
#[sqlx::test(migrations = false)]
async fn chaque_bout_n_ecrit_que_dans_son_sens(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");
    let jusqu_a = synchro::dernier_recu(&cloud.pool, de(&m))
        .await
        .expect("état");

    let mut autre = ligne_de(&pool, "classe", "nom = 'CM2 B'").await;
    autre.id = id();
    autre.colonnes["id"] = autre.id.to_string().into();
    autre.colonnes["nom"] = "CM2 Z".into();
    autre.colonnes["ecole_id"] = id().to_string().into();
    let mut matiere = ligne_de(&pool, "matiere", "code = 'MATH'").await;
    matiere.version += 1;
    matiere.colonnes["version"] = matiere.version.into();
    matiere.colonnes["libelle"] = "Calcul".into();
    let locale = ligne(
        "installation",
        serde_json::json!({"id": id().to_string(), "version": 1}),
    );
    let paquet = Paquet {
        emetteur: de(&m).id(),
        sens: Sens::Montant,
        depuis: jusqu_a,
        jusqu_a: jusqu_a + 3,
        lignes: vec![autre.clone(), matiere, locale],
    };
    let r = appliquer(&cloud.pool, de(&m), &paquet)
        .await
        .expect("paquet");
    assert_eq!(r.creees + r.remplacees, 0, "{r:?}");
    assert_eq!(
        r.refus.iter().map(|x| x.motif).collect::<Vec<_>>(),
        vec!["sens", "sens", "sens"]
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM classe WHERE nom = 'CM2 Z'"
        )
        .await,
        0
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM matiere WHERE libelle = 'Calcul'"
        )
        .await,
        0
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM conflit_sync WHERE motif = 'sens' AND statut = 'refusee'"
        )
        .await,
        3
    );

    // Une ligne d'école dans un paquet du cloud.
    let descendant = Paquet {
        emetteur: Uuid::nil(),
        sens: Sens::Descendant,
        depuis: 0,
        jusqu_a: 1,
        lignes: vec![autre],
    };
    let r = appliquer(&pool, Partenaire::Cloud, &descendant)
        .await
        .expect("paquet");
    assert_eq!(r.refus.len(), 1);
    assert_eq!(r.refus[0].motif, "sens");

    // Un paquet qui se dit d'une autre école, ou dans l'autre sens.
    let usurpe = Paquet {
        emetteur: id(),
        ..paquet.clone()
    };
    let e = appliquer(&cloud.pool, de(&m), &usurpe)
        .await
        .expect_err("usurpé");
    assert_eq!(e.code(), "PAQUET_D_UN_AUTRE");
    let e = appliquer(&cloud.pool, Partenaire::Cloud, &paquet)
        .await
        .expect_err("sens");
    assert_eq!(e.code(), "PAQUET_D_UN_AUTRE");
    cloud.fermer().await;
}

/// D38 : deux copies divergentes à la même version. Une note (table sensible) n'est pas
/// écrasée : le conflit attend un directeur. Une fiche de tuteur l'est, l'ancienne valeur
/// gardée.
#[sqlx::test(migrations = false)]
async fn une_divergence_sensible_attend_l_autre_est_tracee(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let e = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    notes::noter(&pool, &m.prof, e, &[notes::notee(m.eleves[0], "12")]).await;
    let cloud = Cloud::ouvrir(&pool).await;
    synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");

    // Les deux bouts changent la même note et le même tuteur, une fois chacun.
    executer(
        &cloud.pool,
        "UPDATE note SET valeur = 5 WHERE statut = 'notee'",
    )
    .await;
    executer(&pool, "UPDATE note SET valeur = 15 WHERE statut = 'notee'").await;
    executer(
        &cloud.pool,
        "UPDATE tuteur SET profession = 'Couturière' WHERE nom = 'Bah'",
    )
    .await;
    executer(
        &pool,
        "UPDATE tuteur SET profession = 'Médecin' WHERE nom = 'Bah'",
    )
    .await;

    let b = synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");
    assert_eq!(b.rapport.tracees, 1, "{:?}", b.rapport);
    assert_eq!(b.rapport.refus.len(), 1);
    assert_eq!(b.rapport.refus[0].table, "note");
    assert_eq!(b.rapport.refus[0].motif, "version");
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM note WHERE valeur = 5").await,
        1,
        "la note du cloud n'est pas écrasée"
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM conflit_sync WHERE table_nom = 'note' AND statut = 'en_attente'
               AND (donnees_locales->>'valeur')::numeric = 5
               AND (donnees_envoyees->>'valeur')::numeric = 15"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM tuteur WHERE profession = 'Médecin'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM conflit_sync WHERE table_nom = 'tuteur' AND statut = 'garde_recue'
               AND donnees_locales->>'profession' = 'Couturière'"
        )
        .await,
        1
    );

    // Une nouvelle version de la note, plus haute, passe ; le conflit reste à trancher.
    executer(&pool, "UPDATE note SET valeur = 16 WHERE statut = 'notee'").await;
    let b = synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");
    assert_eq!(b.rapport.remplacees, 1, "{:?}", b.rapport);
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM note WHERE valeur = 16").await,
        1
    );
    cloud.fermer().await;
}

/// Une unicité qui ne tient qu'à l'ordre des lots : la classe « CM2 B » est renommée, puis une
/// nouvelle « CM2 B » est créée, puis l'ancienne retouchée (elle part donc après la nouvelle).
/// La nouvelle attend, puis passe dès que le nom est libre.
#[sqlx::test(migrations = false)]
async fn une_unicite_d_ordre_se_leve_seule(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");

    executer(&pool, "UPDATE classe SET nom = 'CM2 C' WHERE nom = 'CM2 B'").await;
    notes::classe(&pool, &m.ctx, m.annee, "CM2 B").await;
    executer(&pool, "UPDATE classe SET nom = 'CM2 D' WHERE nom = 'CM2 C'").await;

    // Chaque ligne part telle qu'elle est maintenant, à la place de sa dernière modification :
    // la nouvelle « CM2 B » passe avant l'ancienne, qui porte encore ce nom au cloud.
    let b = synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");
    assert_eq!(b.rapport.levees, 1, "{:?}", b.rapport);
    assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM conflit_sync WHERE motif = 'unicite' AND statut = 'levee'"
        )
        .await,
        1
    );
    identiques(&pool, &cloud.pool).await;
    cloud.fermer().await;
}

/// D39 : le cloud descend les référentiels. Ceux que l'école a chargés elle-même, identiques,
/// ne font ni écriture ni trace ; une matière renommée et une région nouvelle arrivent.
#[sqlx::test(migrations = false)]
async fn les_referentiels_descendent(pool: PgPool) {
    let _m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    executer(
        &cloud.pool,
        "UPDATE matiere SET libelle = 'Calcul' WHERE code = 'MATH'",
    )
    .await;
    executer(
        &cloud.pool,
        "INSERT INTO region (id, code, libelle) VALUES (gen_random_uuid(), 'ZZ', 'Région nouvelle')",
    )
    .await;
    let b = synchroniser(&cloud.pool, Partenaire::Cloud, &pool, 200)
        .await
        .expect("descente");
    assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    assert_eq!(b.rapport.tracees, 0, "{:?}", b.rapport);
    assert_eq!(b.rapport.creees, 1);
    assert_eq!(b.rapport.remplacees, 1);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM matiere WHERE libelle = 'Calcul'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM region WHERE code = 'ZZ'").await,
        1
    );
    cloud.fermer().await;
}

/// L'école continue d'écrire pendant la synchronisation : rien n'est perdu (K12), la suivante
/// apporte le reste.
#[sqlx::test(migrations = false)]
async fn ecrire_pendant_la_synchro_ne_perd_rien(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    for essai in 0..3u64 {
        let ecrire = async {
            for n in 0..4 {
                tokio::time::sleep(std::time::Duration::from_millis((n + essai) % 3)).await;
                notes::eleve(&pool, &m.ctx, m.annee, &format!("Kaba{essai}{n}"), m.cm2b).await;
            }
        };
        let (b, ()) = tokio::join!(synchroniser(&pool, de(&m), &cloud.pool, 5), ecrire);
        let b = b.expect("synchro");
        assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    }
    synchroniser(&pool, de(&m), &cloud.pool, 5)
        .await
        .expect("synchro");
    identiques(&pool, &cloud.pool).await;
    cloud.fermer().await;
}
