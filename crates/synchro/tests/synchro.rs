//! T3 Y1 : paquets et application, d'une base à l'autre (D-024).
//!
//! Chaque test a deux bases : celle de l'école (fournie par `sqlx::test`) et celle du cloud,
//! créée à côté sur le même serveur puis supprimée.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use sqlx::PgPool;
use synchro::{Ligne, Paquet, Partenaire, Sens, appliquer, preparer_paquet, synchroniser};
use time::macros::date;
use uuid::Uuid;

use commun::notes::{self, Monde};
use commun::{compter, executer, id};

use bases::{Base, Cloud, identiques};

fn de(m: &Monde) -> Partenaire {
    Partenaire::Ecole(m.ctx.ecole_id)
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
        r.refus.iter().map(|x| x.motif.as_str()).collect::<Vec<_>>(),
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

async fn diverger(pool: &PgPool, cloud: &PgPool, m: &Monde, ici_cloud: &str, ici_ecole: &str) {
    synchroniser(pool, de(m), cloud, 100)
        .await
        .expect("synchro");
    executer(
        cloud,
        &format!("UPDATE note SET valeur = {ici_cloud} WHERE statut = 'notee'"),
    )
    .await;
    executer(
        pool,
        &format!("UPDATE note SET valeur = {ici_ecole} WHERE statut = 'notee'"),
    )
    .await;
    synchroniser(pool, de(m), cloud, 100)
        .await
        .expect("synchro");
}

async fn vaut(p: &PgPool, v: &str) -> i64 {
    compter(p, &format!("SELECT count(*) FROM note WHERE valeur = {v}")).await
}

/// D-052 : un conflit en attente se lit (colonne par colonne) et se tranche ; une copie plus
/// récente de l'école le lève seule ; deux décisions simultanées ne passent pas toutes les deux.
#[sqlx::test(migrations = false)]
async fn trancher_les_conflits_au_cloud(pool: PgPool) {
    use synchro::conflits::{ChoixSync, conflits_de_l_ecole, conflits_en_attente, trancher};
    let m = notes::preparer(&pool).await;
    let e = notes::evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    notes::noter(&pool, &m.prof, e, &[notes::notee(m.eleves[0], "12")]).await;
    let cloud = Cloud::ouvrir(&pool).await;
    // 1. Prendre la copie de l'école : les deux bouts ont la même ligne.
    diverger(&pool, &cloud.pool, &m, "5", "15").await;
    let liste = conflits_en_attente(&cloud.pool, Some(m.ctx.ecole_id.0))
        .await
        .expect("liste");
    assert_eq!(liste.len(), 1);
    let c = &liste[0];
    assert_eq!((c.table.as_str(), c.motif.as_str()), ("note", "version"));
    let valeur = c
        .differences
        .iter()
        .find(|d| d.colonne == "valeur")
        .expect("valeur");
    assert_eq!(
        (valeur.ici.to_string(), valeur.recue.to_string()),
        ("5.0".into(), "15.0".into())
    );
    let journal = "SELECT count(*) FROM journal_modification WHERE table_nom = 'note'";
    let avant = compter(&cloud.pool, journal).await;
    trancher(&cloud.pool, c.id, ChoixSync::PrendreRecue, None)
        .await
        .expect("prendre");
    // Recopiée sans journal, comme à la réception : rien ne redescend à l'école.
    assert_eq!(compter(&cloud.pool, journal).await, avant);
    assert_eq!(vaut(&cloud.pool, "15").await, 1);
    identiques(&pool, &cloud.pool).await;
    let e = trancher(&cloud.pool, c.id, ChoixSync::GarderIci, None)
        .await
        .expect_err("déjà");
    assert_eq!(e.code(), "CONFLIT_DEJA_TRANCHE");
    // 2. Garder la copie d'ici : la ligne du cloud ne bouge pas ; la prochaine note de
    // l'école passe et lève le conflit suivant seule.
    diverger(&pool, &cloud.pool, &m, "6", "16").await;
    let c = conflits_en_attente(&cloud.pool, None).await.expect("liste")[0].id;
    trancher(&cloud.pool, c, ChoixSync::GarderIci, None)
        .await
        .expect("garder");
    assert_eq!(vaut(&cloud.pool, "6").await, 1);
    diverger(&pool, &cloud.pool, &m, "7", "17").await;
    assert_eq!(
        conflits_en_attente(&cloud.pool, None)
            .await
            .expect("liste")
            .len(),
        1
    );
    executer(&pool, "UPDATE note SET valeur = 18 WHERE statut = 'notee'").await;
    synchroniser(&pool, de(&m), &cloud.pool, 100)
        .await
        .expect("synchro");
    assert!(
        conflits_en_attente(&cloud.pool, None)
            .await
            .expect("liste")
            .is_empty()
    );
    assert_eq!(vaut(&cloud.pool, "18").await, 1);
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM conflit_sync WHERE statut = 'levee' AND motif = 'version'"
        )
        .await,
        1
    );

    // 3. Deux décisions en même temps : une seule passe.
    for k in 0..3 {
        diverger(
            &pool,
            &cloud.pool,
            &m,
            ["8", "9", "10"][k],
            ["13", "14", "11"][k],
        )
        .await;
        let c = conflits_en_attente(&cloud.pool, None).await.expect("liste")[0].id;
        let (a, b) = tokio::join!(
            trancher(&cloud.pool, c, ChoixSync::PrendreRecue, None),
            trancher(&cloud.pool, c, ChoixSync::GarderIci, None)
        );
        assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
        let perdant = if a.is_ok() { b } else { a };
        assert_eq!(perdant.expect_err("perdant").code(), "CONFLIT_DEJA_TRANCHE");
    }

    // À l'école : la direction lit les conflits venus du cloud ; un enseignant non.
    assert!(
        conflits_de_l_ecole(&pool, &m.ctx)
            .await
            .expect("école")
            .is_empty()
    );
    assert_eq!(
        conflits_de_l_ecole(&pool, &m.prof)
            .await
            .expect_err("prof")
            .code(),
        "INTERDIT"
    );
    cloud.fermer().await;
}

/// F3 (relecture de sécurité) : une école ne réécrit pas au cloud une ligne globale qui n'est
/// pas à elle — le compte d'un parent créé au cloud (son mot de passe), un élève qu'elle n'a
/// jamais inscrit. Ses propres comptes et élèves, si.
#[sqlx::test(migrations = false)]
async fn une_ecole_ne_reecrit_pas_les_lignes_globales_des_autres(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    synchroniser(&pool, de(&m), &cloud.pool, 500)
        .await
        .expect("synchro");

    // Au cloud seulement : un compte de parent et un élève d'une autre école.
    let parent = id();
    let eleve = id();
    executer(
        &cloud.pool,
        &format!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, mot_de_passe_hash)
             VALUES ('{parent}', 'Condé', 'Hawa', '620999888', 'hash-du-parent')"
        ),
    )
    .await;
    executer(
        &cloud.pool,
        &format!(
            "INSERT INTO eleve (id, nom, prenom, nom_recherche, sexe) VALUES ('{eleve}', 'Kaba', 'Oumar', 'kaba oumar', 'M')"
        ),
    )
    .await;
    let mut compte = ligne_de(&cloud.pool, "utilisateur", &format!("id = '{parent}'")).await;
    compte.version += 1;
    compte.colonnes["version"] = compte.version.into();
    compte.colonnes["mot_de_passe_hash"] = "hash-de-l-intrus".into();
    let mut etranger = ligne_de(&cloud.pool, "eleve", &format!("id = '{eleve}'")).await;
    etranger.version += 1;
    etranger.colonnes["version"] = etranger.version.into();
    etranger.colonnes["nom"] = "Changé".into();
    // Les siens : le directeur et un élève inscrit chez elle.
    let mut directeur = ligne_de(
        &pool,
        "utilisateur",
        &format!("id = '{}'", m.ctx.utilisateur_id.0),
    )
    .await;
    directeur.version += 1;
    directeur.colonnes["version"] = directeur.version.into();
    directeur.colonnes["prenom"] = "Mamadou Saliou".into();
    let mut sien = ligne_de(
        &pool,
        "eleve",
        &format!(
            "id = (SELECT eleve_id FROM inscription WHERE id = '{}')",
            m.eleves[0].0
        ),
    )
    .await;
    sien.version += 1;
    sien.colonnes["version"] = sien.version.into();
    sien.colonnes["prenom"] = "Aïssatou Binta".into();

    let jusqu_a = synchro::dernier_recu(&cloud.pool, de(&m))
        .await
        .expect("état");
    let paquet = Paquet {
        emetteur: de(&m).id(),
        sens: Sens::Montant,
        depuis: jusqu_a,
        jusqu_a: jusqu_a + 4,
        lignes: vec![compte, etranger, directeur, sien],
    };
    let r = appliquer(&cloud.pool, de(&m), &paquet)
        .await
        .expect("paquet");
    assert_eq!(r.remplacees, 2, "{r:?}");
    assert_eq!(
        r.refus.iter().map(|x| x.motif.as_str()).collect::<Vec<_>>(),
        ["sens", "sens"],
        "{r:?}"
    );
    let hash: String =
        sqlx::query_scalar("SELECT mot_de_passe_hash FROM utilisateur WHERE id = $1")
            .bind(parent)
            .fetch_one(&cloud.pool)
            .await
            .expect("compte");
    assert_eq!(hash, "hash-du-parent");
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM eleve WHERE nom = 'Changé'"
        )
        .await,
        0
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM utilisateur WHERE prenom = 'Mamadou Saliou'"
        )
        .await,
        1
    );
    cloud.fermer().await;
}

/// Relance de F3 (autres cas) : une école ne s'attribue pas une fiche globale en glissant dans
/// son paquet une affectation (le compte d'un parent) ou une inscription (l'élève d'une autre
/// école) fabriquées pour l'occasion.
#[sqlx::test(migrations = false)]
async fn une_ecole_ne_s_attribue_pas_une_fiche_par_une_ligne_fabriquee(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    synchroniser(&pool, de(&m), &cloud.pool, 500)
        .await
        .expect("synchro");
    // Une école voisine, montée au cloud : ses élèves y sont inscrits.
    let voisine = Base::vide(&pool).await;
    let m2 = notes::preparer(&voisine.pool).await;
    synchroniser(&voisine.pool, de(&m2), &cloud.pool, 500)
        .await
        .expect("synchro de la voisine");
    let eleve: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(m2.eleves[0].0)
        .fetch_one(&voisine.pool)
        .await
        .expect("élève de la voisine");
    let parent = id();
    executer(
        &cloud.pool,
        &format!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, mot_de_passe_hash)
             VALUES ('{parent}', 'Condé', 'Hawa', '620999888', 'hash-du-parent')"
        ),
    )
    .await;
    let fabriquee = |mut l: Ligne, cle: &str, cible: Uuid| {
        l.id = id();
        l.version = 1;
        l.colonnes["id"] = l.id.to_string().into();
        l.colonnes["version"] = 1.into();
        l.colonnes[cle] = cible.to_string().into();
        l
    };
    let affectation = fabriquee(
        ligne_de(
            &pool,
            "affectation",
            &format!("utilisateur_id = '{}'", m.ctx.utilisateur_id.0),
        )
        .await,
        "utilisateur_id",
        parent,
    );
    // Ou l'affectation du directeur, passée au compte du parent.
    let mut detournee = ligne_de(
        &pool,
        "affectation",
        &format!("utilisateur_id = '{}'", m.ctx.utilisateur_id.0),
    )
    .await;
    detournee.version += 1;
    detournee.colonnes["version"] = detournee.version.into();
    detournee.colonnes["utilisateur_id"] = parent.to_string().into();
    let inscription = fabriquee(
        ligne_de(&pool, "inscription", &format!("id = '{}'", m.eleves[0].0)).await,
        "eleve_id",
        eleve,
    );
    let mut compte = ligne_de(&cloud.pool, "utilisateur", &format!("id = '{parent}'")).await;
    compte.version += 1;
    compte.colonnes["version"] = compte.version.into();
    compte.colonnes["mot_de_passe_hash"] = "hash-de-l-intrus".into();
    let mut etranger = ligne_de(&cloud.pool, "eleve", &format!("id = '{eleve}'")).await;
    etranger.version += 1;
    etranger.colonnes["version"] = etranger.version.into();
    etranger.colonnes["nom"] = "Changé".into();

    let jusqu_a = synchro::dernier_recu(&cloud.pool, de(&m))
        .await
        .expect("état");
    let paquet = Paquet {
        emetteur: de(&m).id(),
        sens: Sens::Montant,
        depuis: jusqu_a,
        jusqu_a: jusqu_a + 5,
        lignes: vec![affectation, detournee, inscription, compte, etranger],
    };
    let r = appliquer(&cloud.pool, de(&m), &paquet)
        .await
        .expect("paquet");
    assert_eq!(r.creees, 1, "{r:?}"); // l'inscription, sans effet sur la fiche
    assert_eq!(
        r.refus
            .iter()
            .map(|x| (x.table.as_str(), x.motif.as_str()))
            .collect::<Vec<_>>(),
        [
            ("affectation", "sens"),
            ("affectation", "sens"),
            ("utilisateur", "sens"),
            ("eleve", "sens")
        ],
        "{r:?}"
    );
    let hash: String =
        sqlx::query_scalar("SELECT mot_de_passe_hash FROM utilisateur WHERE id = $1")
            .bind(parent)
            .fetch_one(&cloud.pool)
            .await
            .expect("compte");
    assert_eq!(hash, "hash-du-parent", "{r:?}");
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM eleve WHERE nom = 'Changé'"
        )
        .await,
        0,
        "{r:?}"
    );
    // L'affectation du directeur est restée la sienne.
    assert_eq!(
        compter(
            &cloud.pool,
            &format!("SELECT count(*) FROM affectation WHERE utilisateur_id = '{parent}'")
        )
        .await,
        0
    );
    voisine.fermer().await;
    cloud.fermer().await;
}

/// D-080 : des horaires de classe et une classe confiée, plusieurs fois changés, arrivent au
/// cloud à l'identique, même par petits lots.
#[sqlx::test(migrations = false)]
async fn horaires_partages_et_maitre_arrivent_au_cloud(pool: PgPool) {
    use coeur::annee::classes::{DemandeConfier, confier_classe};
    use coeur::emploi_du_temps::{CibleGrille, DemandeGrille, changer_cibles, creer_grille};
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let classe = |classe| CibleGrille::Classe { classe };
    let grille = |cibles, libelle: &str| DemandeGrille {
        annee: m.annee,
        cibles,
        libelle: libelle.into(),
        creneaux: vec![],
    };
    let a = creer_grille(&pool, &m.ctx, &grille(vec![classe(m.cm2a)], "A"))
        .await
        .expect("A")
        .id;
    synchroniser(&pool, de(&m), &cloud.pool, 3)
        .await
        .expect("synchro");
    let b = creer_grille(&pool, &m.ctx, &grille(vec![classe(m.cm2a)], "B"))
        .await
        .expect("B")
        .id;
    for g in [a, b, a] {
        changer_cibles(&pool, &m.ctx, g, &[classe(m.cm2b), classe(m.cm2a)])
            .await
            .expect("changer");
    }
    let maitre = notes::enseignant(&pool, &m.ctx, "Kaba", None).await;
    let version = compter(
        &pool,
        &format!("SELECT version FROM classe WHERE id = '{}'", m.cm2b.0),
    )
    .await;
    confier_classe(
        &pool,
        &m.ctx,
        &DemandeConfier {
            classe: m.cm2b,
            version,
            maitre,
            malgre_autre_classe: false,
        },
    )
    .await
    .expect("confier");
    let r = synchroniser(&pool, de(&m), &cloud.pool, 3)
        .await
        .expect("synchro");
    assert!(r.rapport.refus.is_empty(), "{:?}", r.rapport.refus);
    identiques(&pool, &cloud.pool).await;
    for p in [&pool, &cloud.pool] {
        let n = compter(
            p,
            "SELECT count(*) FROM grille_cible WHERE deleted_at IS NULL",
        )
        .await;
        assert_eq!(n, 2);
    }
    cloud.fermer().await;
}

/// Une école pas encore mise à jour envoie une sanction sans dire ce que la famille en voit
/// (T12, D-099) : le cloud prend la règle du type ce jour-là, et n'y revient pas.
#[sqlx::test(migrations = false)]
async fn une_sanction_d_une_ecole_pas_a_jour(pool: PgPool) {
    use coeur::discipline::adopter_types_proposes;
    use coeur::discipline::sanctions::{DemandeSanction, prononcer_sanction};
    let m = notes::preparer(&pool).await;
    adopter_types_proposes(&pool, &m.ctx).await.expect("types");
    for t in ["AVERT_ORAL", "AVERT_ECRIT"] {
        let d = DemandeSanction {
            inscription: m.eleves[0],
            type_sanction: t.into(),
            incident: None,
            motif: "Écrit pour l'école".into(),
            date_decision: Some(date!(2026 - 11 - 02)),
            date_debut: None,
            date_fin: None,
            tuteur_informe: None,
            conseil: None,
        };
        prononcer_sanction(&pool, &m.ctx, &d)
            .await
            .expect("prononcée");
    }
    let cloud = Cloud::ouvrir(&pool).await;
    let mut lot = preparer_paquet(&pool, de(&m).id(), Sens::Montant, 0, 5000)
        .await
        .expect("paquet");
    let mut n = 0;
    for l in lot.lignes.iter_mut().filter(|l| l.table == "sanction") {
        let o = l.colonnes.as_object_mut().expect("objet");
        n += i32::from(o.remove("visible_famille").is_some());
    }
    assert_eq!(n, 2);
    let r = appliquer(&cloud.pool, de(&m), &lot).await.expect("reçu");
    assert!(r.refus.is_empty(), "{:?}", r.refus);
    let vues = "SELECT count(*) FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
                 WHERE s.visible_famille = (t.code = 'AVERT_ECRIT')";
    assert_eq!(compter(&cloud.pool, vues).await, 2);

    // L'école change sa règle, puis renvoie les sanctions : le passé tient des deux côtés.
    executer(&pool, "UPDATE type_sanction SET visible_portail = true").await;
    executer(&pool, "UPDATE sanction SET motif = motif || '.'").await;
    synchroniser(&pool, de(&m), &cloud.pool, 50)
        .await
        .expect("synchro");
    assert_eq!(compter(&cloud.pool, vues).await, 2);
    identiques(&pool, &cloud.pool).await;
    cloud.fermer().await;
}

/// « Importer une liste » (D-108) : la liste part au cloud ; annulée, ses élèves s'en vont aussi
/// là-bas, sans conflit, et la liste corrigée peut revenir. L'import lui-même reste à l'école.
#[sqlx::test(migrations = false)]
async fn une_liste_importee_puis_annulee(pool: PgPool) {
    use coeur::scolarite::import::{DemandeImport, annuler_import, importer_eleves};
    let m = notes::preparer(&pool).await;
    notes::ouvrir_la_caisse(&pool, &m).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let liste = DemandeImport {
        nom_fichier: "cm2.csv".into(),
        contenu: "Nom;Prénom;Sexe;Date de naissance;Classe;Tuteur;Tél\n\
                  Bah;Aïssatou;F;09/09/2016;CM2 A;Autre Bah;621000101\n\
                  Sow;Ali;M;02/03/2015;CM2 B;Nana Sow;621000102\n"
            .as_bytes()
            .to_vec(),
        ..DemandeImport::default()
    };
    let vivants = "SELECT count(*) FROM inscription WHERE deleted_at IS NULL";
    let passer = || async {
        let b = synchroniser(&pool, de(&m), &cloud.pool, 7)
            .await
            .expect("synchro");
        assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
        identiques(&pool, &cloud.pool).await;
        compter(&cloud.pool, vivants).await
    };
    let r = importer_eleves(&pool, &m.ctx, &liste, None)
        .await
        .expect("import");
    assert_eq!(passer().await, 5);
    annuler_import(&pool, &m.ctx, r.import.expect("import"))
        .await
        .expect("annuler");
    assert_eq!(passer().await, 3);
    importer_eleves(&pool, &m.ctx, &liste, None)
        .await
        .expect("la liste revient");
    assert_eq!(passer().await, 5);
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );
    assert_eq!(
        compter(
            &cloud.pool,
            "SELECT count(*) FROM information_schema.tables WHERE table_name = 'import_liste'"
        )
        .await,
        0
    );
    cloud.fermer().await;
}

/// B51, D-112 : deux fiches réunies à l'école, des frais et une note déjà partis au cloud. Le
/// cloud a les mêmes lignes à la fin, même reçues par petits lots : les clés qui vont par deux
/// n'arrivent pas toujours dans le même.
#[sqlx::test(migrations = false)]
async fn une_reunion_de_fiches_arrive_entiere(pool: PgPool) {
    use coeur::scolarite::fusion::{DemandeReunion, reunir_fiches};
    use domaine::id::EleveId;
    let m = notes::preparer(&pool).await;
    notes::ouvrir_la_caisse(&pool, &m).await;
    let a = notes::eleve(&pool, &m.ctx, m.annee, "Sylla", m.cm2a).await;
    let b = notes::eleve(&pool, &m.ctx, m.annee, "Sylla", m.cm2b).await;
    let e = notes::evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    notes::noter(&pool, &m.ctx, e, &[notes::notee(a, "12")]).await;
    let cloud = Cloud::ouvrir(&pool).await;
    synchroniser(&pool, de(&m), &cloud.pool, 50)
        .await
        .expect("synchro");
    let eleve = |i: domaine::id::InscriptionId| {
        let pool = pool.clone();
        async move {
            let id: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
                .bind(i.0)
                .fetch_one(&pool)
                .await
                .expect("élève");
            EleveId(id)
        }
    };
    let d = DemandeReunion {
        eleves: [eleve(a).await, eleve(b).await],
        choix: Default::default(),
        malgre_ecart: false,
    };
    reunir_fiches(&pool, &m.ctx, &d).await.expect("réunir");
    let s = synchroniser(&pool, de(&m), &cloud.pool, 3)
        .await
        .expect("synchro");
    assert!(s.rapport.refus.is_empty(), "{:?}", s.rapport.refus);
    assert!(s.lots > 3, "{} lots", s.lots);
    identiques(&pool, &cloud.pool).await;
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );
    cloud.fermer().await;
}

/// Le cloud sait que l'enfant est aussi dans une autre école, et l'école ne le sait pas encore :
/// sa fiche ne se ferme pas, que les années déplacées arrivent avant elle ou dans le même lot. Le
/// reste de la réunion passe.
#[sqlx::test(migrations = false)]
async fn une_fiche_inscrite_ailleurs_ne_se_reunit_pas_au_cloud(pool: PgPool) {
    use coeur::scolarite::fusion::{DemandeReunion, reunir_fiches};
    use domaine::id::EleveId;
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    for (nom, lot) in [("Sylla", 50), ("Camara", 1)] {
        let a = notes::eleve(&pool, &m.ctx, m.annee, nom, m.cm2a).await;
        let b = notes::eleve(&pool, &m.ctx, m.annee, nom, m.cm2b).await;
        synchroniser(&pool, de(&m), &cloud.pool, 50)
            .await
            .expect("synchro");
        let mut tx = cloud.pool.begin().await.expect("transaction");
        for sql in [
            "SET LOCAL session_replication_role = replica".to_owned(),
            format!(
                "INSERT INTO inscription SELECT (jsonb_populate_record(i, jsonb_build_object(
                    'id', gen_random_uuid(), 'ecole_id', gen_random_uuid()))).*
                   FROM inscription i WHERE i.id = '{}'",
                b.0
            ),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&mut *tx)
                .await
                .expect("inscrit ailleurs");
        }
        tx.commit().await.expect("commit");
        let mut eleves = Vec::new();
        for i in [a, b] {
            let id: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
                .bind(i.0)
                .fetch_one(&pool)
                .await
                .expect("élève");
            eleves.push(EleveId(id));
        }
        let d = DemandeReunion {
            eleves: [eleves[0], eleves[1]],
            choix: Default::default(),
            malgre_ecart: false,
        };
        let f = reunir_fiches(&pool, &m.ctx, &d).await.expect("réunir");
        assert_eq!(f.eleve_garde, eleves[0], "la plus ancienne");
        let s = synchroniser(&pool, de(&m), &cloud.pool, lot)
            .await
            .expect("synchro");
        // Par petits lots, la fiche accompagne plusieurs lignes : refusée à chaque fois.
        let mut refus: Vec<_> = s.rapport.refus.iter().map(|r| (&*r.table, r.id)).collect();
        refus.dedup();
        assert_eq!(refus, [("eleve", eleves[1].0)], "{:?}", s.rapport.refus);
        let vivante = format!(
            "SELECT count(*) FROM eleve WHERE id = '{}' AND fusionnee_dans_id IS NULL",
            eleves[1].0
        );
        assert_eq!(compter(&cloud.pool, &vivante).await, 1);
        let ici = format!(
            "SELECT count(*) FROM inscription WHERE ecole_id = '{}' AND eleve_id = ",
            m.ctx.ecole_id.0
        );
        for (e, n) in [(eleves[0], 2), (eleves[1], 0)] {
            assert_eq!(compter(&cloud.pool, &format!("{ici}'{}'", e.0)).await, n);
        }
        // Elle n'y a plus d'année : elle ne la renomme plus non plus, même si elle l'a fait naître.
        let mut l = ligne_de(&cloud.pool, "eleve", &format!("id = '{}'", eleves[1].0)).await;
        l.version += 9;
        l.colonnes["version"] = l.version.into();
        l.colonnes["nom"] = "Changé".into();
        let depuis = synchro::dernier_recu(&cloud.pool, de(&m))
            .await
            .expect("état");
        let paquet = Paquet {
            emetteur: de(&m).id(),
            sens: Sens::Montant,
            depuis,
            jusqu_a: depuis,
            lignes: vec![l],
        };
        let r = appliquer(&cloud.pool, de(&m), &paquet)
            .await
            .expect("paquet");
        assert_eq!((r.refus.len(), r.remplacees), (1, 0), "{r:?}");
    }
    cloud.fermer().await;
}
