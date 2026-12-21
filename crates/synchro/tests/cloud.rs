//! T3 Y2 : liaison école ↔ cloud (T15), routes HTTP, fichier sur clé USB, restauration
//! (D-025). Le cloud tourne pour de vrai, sur un port local ; l'école lui parle par HTTP.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::contexte::Contexte;
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::fichier::{self, Fichier};
use synchro::liaison::{self, LiaisonCreee};
use synchro::{Paquet, Partenaire, Sens, preparer_paquet};
use time::macros::date;

use bases::{Base, Cloud, identiques, identiques_sauf};
use commun::notes::{self, Monde};
use commun::{compter, executer};

/// Le cloud en service sur un port local ; renvoie son adresse.
async fn lancer(cloud: &PgPool) -> String {
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_cloud(cloud.clone());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    adresse
}

fn code<T: std::fmt::Debug>(r: Result<T, coeur::Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

/// Une école préparée, un cloud en service, une clé déclarée et enregistrée à l'école.
struct Liee {
    m: Monde,
    cloud: Cloud,
    adresse: String,
    cle: LiaisonCreee,
}

async fn lier(pool: &PgPool) -> Liee {
    let m = notes::preparer(pool).await;
    let cloud = Cloud::ouvrir(pool).await;
    let adresse = lancer(&cloud.pool).await;
    let cle = liaison::declarer_ecole(&cloud.pool, "Groupe scolaire Kaloum")
        .await
        .expect("déclarer");
    liaison::lier_au_cloud(pool, &m.ctx, &adresse, &cle.cle)
        .await
        .expect("lier");
    Liee {
        m,
        cloud,
        adresse,
        cle,
    }
}

async fn quelques_ecritures(pool: &PgPool, m: &Monde) {
    for n in 0..5 {
        notes::eleve(pool, &m.ctx, m.annee, &format!("Sow{n}"), m.cm2b).await;
    }
    let e = notes::evaluation(pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    notes::noter(pool, &m.prof, e, &[notes::notee(m.eleves[0], "14")]).await;
}

/// T15 : la clé enregistrée, l'école monte tout par HTTP, sans session de personne ; la clé se
/// rattache à l'école ; la suite ne porte que le nouveau ; les référentiels descendent.
#[sqlx::test(migrations = false)]
async fn l_ecole_se_lie_puis_tout_monte_par_http(pool: PgPool) {
    let l = lier(&pool).await;
    quelques_ecritures(&pool, &l.m).await;
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    let (montee, descente) = client.synchroniser(&pool).await.expect("synchro");
    assert!(montee.lots > 0);
    assert!(
        montee.rapport.refus.is_empty(),
        "{:?}",
        montee.rapport.refus
    );
    assert!(
        descente.rapport.refus.is_empty(),
        "{:?}",
        descente.rapport.refus
    );
    assert_eq!(descente.rapport.tracees, 0, "{:?}", descente.rapport);
    identiques(&pool, &l.cloud.pool).await;
    assert_eq!(
        compter(
            &l.cloud.pool,
            &format!(
                "SELECT count(*) FROM liaison_ecole WHERE ecole_id = '{}' AND derniere_utilisation IS NOT NULL",
                l.m.ctx.ecole_id.0
            )
        )
        .await,
        1
    );
    let accuse = synchro::dernier_accuse(&pool, Partenaire::Cloud)
        .await
        .expect("accusé");
    assert_eq!(
        accuse,
        synchro::dernier_recu(&l.cloud.pool, Partenaire::Ecole(l.m.ctx.ecole_id))
            .await
            .expect("état")
    );

    // À jour : rien ne part. Le lendemain : une note corrigée, une matière renommée au cloud.
    let (montee, _) = client.synchroniser(&pool).await.expect("synchro");
    assert_eq!(montee.lots, 0);
    executer(&pool, "UPDATE note SET valeur = 18 WHERE statut = 'notee'").await;
    executer(
        &l.cloud.pool,
        "UPDATE matiere SET libelle = 'Calcul' WHERE code = 'MATH'",
    )
    .await;
    let (montee, descente) = client.synchroniser(&pool).await.expect("synchro");
    assert_eq!(montee.rapport.remplacees, 1, "{:?}", montee.rapport);
    assert_eq!(descente.rapport.remplacees, 1, "{:?}", descente.rapport);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM matiere WHERE libelle = 'Calcul'"
        )
        .await,
        1
    );
    identiques(&pool, &l.cloud.pool).await;
    l.cloud.fermer().await;
}

/// L'enregistrement de la clé : permission, format, adresse ; rien d'écrit sur refus.
#[sqlx::test(migrations = false)]
async fn lier_au_cloud_garde_ses_controles(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let bonne = "ab".repeat(32);
    let r = liaison::lier_au_cloud(&pool, &m.prof, "http://cloud.example", &bonne).await;
    assert_eq!(code(r), "INTERDIT");
    let r = liaison::lier_au_cloud(&pool, &m.ctx, "cloud.example", &bonne).await;
    assert_eq!(code(r), "ADRESSE_INVALIDE");
    let r = liaison::lier_au_cloud(&pool, &m.ctx, "http://cloud.example", "1234").await;
    assert_eq!(code(r), "CLE_MAL_FORMEE");
    let r = liaison::lier_au_cloud(&pool, &m.ctx, "http://cloud.example", &"g".repeat(64)).await;
    assert_eq!(code(r), "CLE_MAL_FORMEE");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM liaison_cloud").await,
        0
    );
    // Sans liaison, rien ne part.
    assert_eq!(
        code(ClientCloud::de_la_liaison(&pool).await),
        "PAS_DE_LIAISON"
    );
    // La clé se saisit en majuscules ou avec des espaces autour ; l'adresse sans « / » final.
    liaison::lier_au_cloud(
        &pool,
        &m.ctx,
        "https://cloud.example/",
        &format!(" {} ", bonne.to_uppercase()),
    )
    .await
    .expect("lier");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM liaison_cloud WHERE cle = '{bonne}' AND adresse = 'https://cloud.example'
                   AND liee_par = '{}'",
                m.ctx.utilisateur_id.0
            )
        )
        .await,
        1
    );
}

/// Une clé inconnue ou révoquée n'ouvre rien ; un jeton d'avant la révocation non plus ; sans
/// jeton, le cloud ne dit rien. Le cloud ne garde que des empreintes.
#[sqlx::test(migrations = false)]
async fn une_cle_inconnue_ou_revoquee_n_ouvre_rien(pool: PgPool) {
    let l = lier(&pool).await;
    let http = reqwest::Client::new();
    let jeton: liaison::Jeton = http
        .post(format!("{}/sync/jeton", l.adresse))
        .json(&serde_json::json!({ "cle": l.cle.cle }))
        .send()
        .await
        .expect("jeton")
        .json()
        .await
        .expect("jeton");
    let etat = |j: Option<String>| {
        let mut r = http.get(format!("{}/sync/etat", l.adresse));
        if let Some(j) = j {
            r = r.bearer_auth(j);
        }
        r.send()
    };
    assert_eq!(
        etat(Some(jeton.jeton.clone()))
            .await
            .expect("etat")
            .status(),
        200
    );
    assert_eq!(etat(None).await.expect("etat").status(), 401);
    assert_eq!(etat(Some("x".into())).await.expect("etat").status(), 401);
    assert_eq!(
        compter(
            &l.cloud.pool,
            &format!(
                "SELECT count(*) FROM liaison_ecole l JOIN jeton_liaison j ON j.liaison_id = l.id
                  WHERE l.empreinte_cle = '{}' AND j.empreinte = '{}'
                    AND position('{}' in l::text) = 0",
                liaison::empreinte(&l.cle.cle),
                liaison::empreinte(&jeton.jeton),
                l.cle.cle
            )
        )
        .await,
        1,
        "seules les empreintes sont gardées"
    );

    let inconnue = ClientCloud::nouveau(&l.adresse, &"cd".repeat(32)).expect("client");
    assert_eq!(code(inconnue.monter(&pool, 100).await), "CLE_INCONNUE");

    liaison::revoquer_liaison(&l.cloud.pool, l.cle.liaison)
        .await
        .expect("révoquer");
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    assert_eq!(code(client.monter(&pool, 100).await), "CLE_REVOQUEE");
    let r = etat(Some(jeton.jeton)).await.expect("etat");
    assert_eq!(r.status(), 401);
    let corps: synchro::http::CorpsErreur = r.json().await.expect("corps");
    assert_eq!(corps.code, "JETON_INVALIDE");
    assert_eq!(
        compter(&l.cloud.pool, "SELECT count(*) FROM ecole").await,
        0,
        "rien n'est monté"
    );
    l.cloud.fermer().await;
}

/// Une clé ne dépose que les données de son école ; une école n'a qu'une clé en service ; une
/// clé remplacée sert à nouveau la même école.
#[sqlx::test(migrations = false)]
async fn une_cle_ne_depose_que_son_ecole(pool: PgPool) {
    let l = lier(&pool).await;
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    client.monter(&pool, 200).await.expect("monter");

    // Une autre école, avec la clé de la première.
    let autre = Base::vide(&pool).await;
    let m2 = notes::preparer(&autre.pool).await;
    let empruntee = ClientCloud::nouveau(&l.adresse, &l.cle.cle).expect("client");
    assert_eq!(
        code(empruntee.monter(&autre.pool, 200).await),
        "AUTRE_ECOLE"
    );
    // Et si le client ne vérifiait pas : le cloud refuse le dépôt lui-même.
    let http = reqwest::Client::new();
    let jeton: liaison::Jeton = http
        .post(format!("{}/sync/jeton", l.adresse))
        .json(&serde_json::json!({ "cle": l.cle.cle }))
        .send()
        .await
        .expect("jeton")
        .json()
        .await
        .expect("jeton");
    let lot = preparer_paquet(&autre.pool, m2.ctx.ecole_id.0, Sens::Montant, 0, 200)
        .await
        .expect("lot");
    let r = http
        .post(format!("{}/sync/versement", l.adresse))
        .bearer_auth(&jeton.jeton)
        .json(&lot)
        .send()
        .await
        .expect("versement");
    assert_eq!(r.status(), 403);
    assert_eq!(
        compter(
            &l.cloud.pool,
            &format!(
                "SELECT count(*) FROM ecole WHERE id = '{}'",
                m2.ctx.ecole_id.0
            )
        )
        .await,
        0
    );

    // Une deuxième clé pour la première école, l'ancienne encore en service : refusée.
    let deuxieme = liaison::declarer_ecole(&l.cloud.pool, "Kaloum bis")
        .await
        .expect("déclarer");
    let c2 = ClientCloud::nouveau(&l.adresse, &deuxieme.cle).expect("client");
    executer(&pool, "UPDATE tuteur SET profession = 'Maçon'").await;
    assert_eq!(code(c2.monter(&pool, 200).await), "LIAISON_DEJA_ACTIVE");

    // La clé remplacée : l'ancienne ne sert plus, la nouvelle sert la même école.
    let nouvelle = liaison::remplacer_cle(&l.cloud.pool, l.cle.liaison)
        .await
        .expect("remplacer");
    assert_eq!(code(client.monter(&pool, 200).await), "CLE_REVOQUEE");
    let c3 = ClientCloud::nouveau(&l.adresse, &nouvelle.cle).expect("client");
    let b = c3.monter(&pool, 200).await.expect("monter");
    assert!(b.rapport.remplacees > 0, "{:?}", b.rapport);
    identiques(&pool, &l.cloud.pool).await;
    autre.fermer().await;
    l.cloud.fermer().await;
}

/// Un lot parti dont la réponse s'est perdue (coupure) : l'envoi suivant repart de ce que le
/// cloud dit avoir reçu, sans doublon ni conflit.
#[sqlx::test(migrations = false)]
async fn une_coupure_en_plein_envoi_ne_perd_rien(pool: PgPool) {
    let l = lier(&pool).await;
    quelques_ecritures(&pool, &l.m).await;
    let http = reqwest::Client::new();
    let jeton: liaison::Jeton = http
        .post(format!("{}/sync/jeton", l.adresse))
        .json(&serde_json::json!({ "cle": l.cle.cle }))
        .send()
        .await
        .expect("jeton")
        .json()
        .await
        .expect("jeton");
    let lot = preparer_paquet(&pool, l.m.ctx.ecole_id.0, Sens::Montant, 0, 300)
        .await
        .expect("lot");
    let r = http
        .post(format!("{}/sync/versement", l.adresse))
        .bearer_auth(&jeton.jeton)
        .json(&lot)
        .send()
        .await
        .expect("versement");
    assert_eq!(r.status(), 200);
    // La réponse ne revient pas : l'école ne sait rien de ce lot.
    assert_eq!(
        synchro::dernier_accuse(&pool, Partenaire::Cloud)
            .await
            .expect("accusé"),
        0
    );
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    let b = client.monter(&pool, 300).await.expect("reprise");
    assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    assert_eq!(
        compter(&l.cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );
    identiques(&pool, &l.cloud.pool).await;
    l.cloud.fermer().await;
}

/// D36 : sans Internet, un fichier sur clé USB fait l'aller et le retour. Un fichier renvoyé
/// ne change rien ; un fichier modifié, signé par une clé révoquée ou à contresens est refusé.
#[sqlx::test(migrations = false)]
async fn le_fichier_usb_fait_l_aller_et_le_retour(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    quelques_ecritures(&pool, &m).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let cle = liaison::declarer_ecole(&cloud.pool, "Kaloum")
        .await
        .expect("déclarer");
    // L'école n'a jamais vu le cloud : l'adresse ne sert pas.
    liaison::lier_au_cloud(&pool, &m.ctx, "https://cloud.invalid", &cle.cle)
        .await
        .expect("lier");

    let aller = fichier::exporter_vers_le_cloud(&pool, 50)
        .await
        .expect("export");
    let sur_la_cle = aller.en_json().expect("json");
    let lu = Fichier::depuis_json(&sur_la_cle).expect("lecture");
    let d = fichier::deposer_fichier(&cloud.pool, &lu)
        .await
        .expect("dépôt");
    assert!(d.rapport.refus.is_empty(), "{:?}", d.rapport.refus);
    identiques(&pool, &cloud.pool).await;
    let renvoye = fichier::deposer_fichier(&cloud.pool, &lu)
        .await
        .expect("dépôt");
    assert_eq!(renvoye.rapport.creees + renvoye.rapport.remplacees, 0);
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );

    // Le retour : référentiels et accusé.
    executer(
        &cloud.pool,
        "UPDATE matiere SET libelle = 'Calcul' WHERE code = 'MATH'",
    )
    .await;
    let retour = fichier::exporter_vers_l_ecole(&cloud.pool, m.ctx.ecole_id, 200)
        .await
        .expect("export");
    let r = fichier::importer_du_cloud(&pool, &retour)
        .await
        .expect("import");
    assert!(r.refus.is_empty(), "{:?}", r.refus);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM matiere WHERE libelle = 'Calcul'"
        )
        .await,
        1
    );
    assert_eq!(
        synchro::dernier_accuse(&pool, Partenaire::Cloud)
            .await
            .expect("accusé"),
        d.dernier_recu
    );

    // Le fichier suivant part de l'accusé : il ne porte que la note corrigée.
    executer(&pool, "UPDATE note SET valeur = 9 WHERE statut = 'notee'").await;
    let suivant = fichier::exporter_vers_le_cloud(&pool, 50)
        .await
        .expect("export");
    let paquets: Vec<Paquet> = serde_json::from_str(&suivant.contenu).expect("paquets");
    assert_eq!(paquets.iter().map(|p| p.lignes.len()).sum::<usize>(), 1);
    fichier::deposer_fichier(&cloud.pool, &suivant)
        .await
        .expect("dépôt");
    identiques(&pool, &cloud.pool).await;

    // Modifié en route : aucune clé ne le signe.
    let mut falsifie = suivant.clone();
    falsifie.contenu = falsifie.contenu.replace("\"valeur\":9", "\"valeur\":20");
    assert_ne!(falsifie.contenu, suivant.contenu);
    assert_eq!(
        code(fichier::deposer_fichier(&cloud.pool, &falsifie).await),
        "FICHIER_INCONNU"
    );
    let mut retour_falsifie = retour.clone();
    retour_falsifie.accuse += 1000;
    assert_eq!(
        code(fichier::importer_du_cloud(&pool, &retour_falsifie).await),
        "FICHIER_ALTERE"
    );
    // À contresens.
    assert_eq!(
        code(fichier::deposer_fichier(&cloud.pool, &retour).await),
        "PAQUET_D_UN_AUTRE"
    );
    // Clé révoquée.
    liaison::revoquer_liaison(&cloud.pool, cle.liaison)
        .await
        .expect("révoquer");
    assert_eq!(
        code(fichier::deposer_fichier(&cloud.pool, &suivant).await),
        "FICHIER_INCONNU"
    );
    cloud.fermer().await;
}

/// Le contexte du directeur sur la machine restaurée.
async fn directeur_restaure(pool: &PgPool) -> Contexte {
    let id = coeur::acces::se_connecter(pool, "622000111", commun::MOT_DE_PASSE)
        .await
        .expect("le directeur se reconnecte");
    let (ecole, appareil) = coeur::contexte::installation(&mut pool.acquire().await.expect("cx"))
        .await
        .expect("installation");
    Contexte {
        ecole_id: ecole,
        utilisateur_id: id,
        appareil_id: appareil,
        geste: None,
    }
}

/// Le PC de l'école a disparu : une machine neuve retrouve tout, le directeur se reconnecte,
/// le matricule suivant ne double pas, et seul le nouveau repart au cloud.
#[sqlx::test(migrations = false)]
async fn une_ecole_se_restaure_sur_une_machine_neuve(pool: PgPool) {
    let l = lier(&pool).await;
    quelques_ecritures(&pool, &l.m).await;
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    client.synchroniser(&pool).await.expect("synchro");

    let neuve = Base::vierge(&pool).await;
    let r = ClientCloud::nouveau(&l.adresse, &l.cle.cle)
        .expect("client")
        .restaurer(&neuve.pool, 10)
        .await
        .expect("restaurer");
    assert!(r.refus.is_empty(), "{:?}", r.refus);
    // De petites pages : la reprise d'une table à l'autre et au milieu d'une table est jouée.
    assert!(r.pages > 5, "{} pages", r.pages);
    assert_eq!(r.ecole, l.m.ctx.ecole_id);
    identiques_sauf(&pool, &neuve.pool, &["appareil"]).await;
    // L'ancien serveur désactivé, le nouveau à un code jamais servi.
    assert_eq!(
        compter(
            &neuve.pool,
            "SELECT count(*) FROM appareil WHERE type = 'serveur_ecole' AND actif AND code = 'SRV2'"
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &neuve.pool,
            "SELECT count(*) FROM appareil WHERE code = 'SRV' AND NOT actif"
        )
        .await,
        1
    );
    assert_eq!(
        bases::contenu(&pool, "compteur_matricule").await,
        bases::contenu(&neuve.pool, "compteur_matricule").await
    );
    // Rien de restauré ne repart : seuls les deux appareils (ancien désactivé, nouveau).
    let ctx = directeur_restaure(&neuve.pool).await;
    let neuf = ClientCloud::de_la_liaison(&neuve.pool)
        .await
        .expect("client");
    let b = neuf.monter(&neuve.pool, 500).await.expect("monter");
    assert_eq!(
        (b.rapport.creees, b.rapport.remplacees),
        (1, 1),
        "{:?}",
        b.rapport
    );

    // Le travail reprend : un élève de plus, matricule suivant, qui monte.
    let monde = Monde { ctx, ..l.m };
    notes::eleve(&neuve.pool, &monde.ctx, monde.annee, "Keita", monde.cm2a).await;
    assert_eq!(
        compter(
            &neuve.pool,
            "SELECT count(*) FROM (SELECT lower(matricule) FROM matricule_ecole GROUP BY 1 HAVING count(*) > 1) d"
        )
        .await,
        0
    );
    let b = neuf.monter(&neuve.pool, 500).await.expect("monter");
    assert!(b.rapport.refus.is_empty(), "{:?}", b.rapport.refus);
    identiques(&neuve.pool, &l.cloud.pool).await;

    // Une seconde restauration sur cette machine : refusée.
    assert_eq!(code(neuf.restaurer(&neuve.pool, 25).await), "DEJA_INSTALLE");
    neuve.fermer().await;
    l.cloud.fermer().await;
}

/// Une école restaurée ne reçoit rien de la voisine ; une clé qui n'a rien déposé ne rend rien.
#[sqlx::test(migrations = false)]
async fn une_restauration_ne_rend_rien_de_la_voisine(pool: PgPool) {
    let l = lier(&pool).await;
    ClientCloud::de_la_liaison(&pool)
        .await
        .expect("client")
        .monter(&pool, 500)
        .await
        .expect("monter");
    let voisine = Base::vide(&pool).await;
    let m2 = notes::preparer(&voisine.pool).await;
    let cle2 = liaison::declarer_ecole(&l.cloud.pool, "Voisine")
        .await
        .expect("déclarer");
    liaison::lier_au_cloud(&voisine.pool, &m2.ctx, &l.adresse, &cle2.cle)
        .await
        .expect("lier");
    ClientCloud::de_la_liaison(&voisine.pool)
        .await
        .expect("client")
        .monter(&voisine.pool, 500)
        .await
        .expect("monter");
    assert_eq!(
        compter(&l.cloud.pool, "SELECT count(*) FROM ecole").await,
        2
    );

    let neuve = Base::vierge(&pool).await;
    ClientCloud::nouveau(&l.adresse, &l.cle.cle)
        .expect("client")
        .restaurer(&neuve.pool, 100)
        .await
        .expect("restaurer");
    identiques_sauf(&pool, &neuve.pool, &["appareil"]).await;
    let ecole2 = m2.ctx.ecole_id.0;
    assert_eq!(
        compter(
            &neuve.pool,
            &format!("SELECT count(*) FROM ecole WHERE id = '{ecole2}'")
        )
        .await,
        0
    );
    assert_eq!(
        compter(
            &neuve.pool,
            &format!("SELECT count(*) FROM inscription WHERE ecole_id = '{ecole2}'")
        )
        .await,
        0
    );
    assert_eq!(
        compter(&neuve.pool, "SELECT count(*) FROM eleve").await,
        compter(&pool, "SELECT count(*) FROM eleve").await
    );

    // Une clé sans dépôt.
    let vide = liaison::declarer_ecole(&l.cloud.pool, "Pas encore")
        .await
        .expect("déclarer");
    let encore = Base::vierge(&pool).await;
    assert_eq!(
        code(
            ClientCloud::nouveau(&l.adresse, &vide.cle)
                .expect("client")
                .restaurer(&encore.pool, 100)
                .await
        ),
        "RIEN_A_RESTAURER"
    );
    encore.fermer().await;
    neuve.fermer().await;
    voisine.fermer().await;
    l.cloud.fermer().await;
}

/// La restauration suppose que chaque table d'école porte `ecole_id` (sauf `ecole`) : la
/// règle est vérifiée sur le schéma du cloud.
#[sqlx::test(migrations = false)]
async fn chaque_table_d_ecole_dit_a_quelle_ecole_est_une_ligne(pool: PgPool) {
    let cloud = Cloud::ouvrir(&pool).await;
    for t in coeur::portee::TABLES.iter().filter(|t| {
        matches!(
            t.portee,
            coeur::portee::Portee::Ecole | coeur::portee::Portee::EcoleAnnee
        ) && t.nom != "ecole"
            && t.presence == coeur::portee::Presence::Partout
    }) {
        assert_eq!(
            compter(
                &cloud.pool,
                &format!(
                    "SELECT count(*) FROM information_schema.columns
                      WHERE table_schema = 'public' AND table_name = '{}' AND column_name = 'ecole_id'",
                    t.nom
                )
            )
            .await,
            1,
            "{} sans ecole_id",
            t.nom
        );
    }
    cloud.fermer().await;
}

/// Une table locale n'est pas journalisée : sinon noter un accusé crée une modification de
/// plus à envoyer, sans fin (E-057).
#[sqlx::test(migrations = false)]
async fn aucune_table_locale_n_est_journalisee(pool: PgPool) {
    let cloud = Cloud::ouvrir(&pool).await;
    commun::migrer(&pool, coeur::base::Serveur::Ecole).await;
    for base in [&pool, &cloud.pool] {
        let journalisees: Vec<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_trigger g JOIN pg_class c ON c.oid = g.tgrelid
              WHERE g.tgname = c.relname || '_journal' AND NOT g.tgisinternal",
        )
        .fetch_all(base)
        .await
        .expect("déclencheurs");
        for t in coeur::portee::TABLES
            .iter()
            .filter(|t| t.portee == coeur::portee::Portee::Locale)
        {
            assert!(
                !journalisees.iter().any(|j| j == t.nom),
                "{} est journalisée",
                t.nom
            );
        }
    }
    cloud.fermer().await;
}
