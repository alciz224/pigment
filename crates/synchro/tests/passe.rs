//! B37 (D-096) : l'échange avec le cloud, tout seul et à la demande, et son écran. Le cloud
//! tourne pour de vrai, sur un port local.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use std::time::Duration;

use coeur::accueil::aujourdhui;
use sqlx::PgPool;
use synchro::conflits::ChoixSync;
use synchro::liaison;
use synchro::passe::{self, EcranSynchro, Passe, Resultat, boucle, ecran, lancer, passer, relier};
use time::OffsetDateTime;

use bases::Cloud;
use commun::notes::{self, Monde};
use commun::{compter, executer, membre};

fn code<T: std::fmt::Debug>(r: Result<T, coeur::Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

async fn servir(cloud: &PgPool, adresse: &str) -> (String, tokio::task::JoinHandle<()>) {
    let ecoute = tokio::net::TcpListener::bind(adresse).await.expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_cloud(cloud.clone());
    let t = tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    (adresse, t)
}

/// Un port où personne n'écoute.
async fn port_libre() -> String {
    let e = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    e.local_addr().expect("adresse").to_string()
}

async fn cle(cloud: &PgPool) -> liaison::LiaisonCreee {
    liaison::declarer_ecole(cloud, "Groupe scolaire Kaloum")
        .await
        .expect("déclarer")
}

fn sans_secret(e: &EcranSynchro, m: &Monde, cle: &str) {
    let texte = serde_json::to_string(e).expect("json");
    assert!(!texte.contains(cle), "la clé n'est jamais rendue");
    assert!(!texte.contains("ecole_id") && !texte.contains(&m.ctx.ecole_id.0.to_string()));
}

fn fait<'a>(e: &'a EcranSynchro, libelle: &str) -> Option<&'a str> {
    e.faits
        .iter()
        .find(|f| f.libelle == libelle)
        .map(|f| f.valeur.as_str())
}

/// Relier depuis l'écran : la clé est essayée avant d'être gardée, tout part aussitôt, et
/// l'écran dit où en est l'échange.
#[sqlx::test(migrations = false)]
async fn relier_puis_echanger(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let (adresse, _t) = servir(&cloud.pool, "127.0.0.1:0").await;
    let liaisons = "SELECT count(*) FROM liaison_cloud";

    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert!(!e.relie && e.peut_relier && e.faits.is_empty());
    assert_eq!(e.etat.titre, "Pas encore relié au cloud");
    assert_eq!(code(lancer(&pool, &m.ctx).await), "PAS_DE_LIAISON");

    // Refusés, sans rien garder : clé inconnue, clé d'une autre école, autre chose que le cloud.
    let r = relier(&pool, &m.ctx, &adresse, &"a".repeat(64)).await;
    assert_eq!(code(r), "CLE_INCONNUE");
    let autre = cle(&cloud.pool).await;
    executer(
        &cloud.pool,
        &format!(
            "UPDATE liaison_ecole SET ecole_id = '{}' WHERE id = '{}'",
            commun::id(),
            autre.liaison
        ),
    )
    .await;
    let r = relier(&pool, &m.ctx, &adresse, &autre.cle).await;
    assert_eq!(code(r), "AUTRE_ECOLE");
    let page = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let ailleurs = format!("http://{}", page.local_addr().expect("adresse"));
    tokio::spawn(async move {
        let r = axum::Router::new().fallback(|| async { "<html>Bienvenue</html>" });
        axum::serve(page, r).await.expect("serveur")
    });
    let r = relier(&pool, &m.ctx, &ailleurs, &"a".repeat(64)).await;
    assert_eq!(code(r), "PAS_LE_CLOUD");
    assert_eq!(compter(&pool, liaisons).await, 0, "rien n'est gardé");

    // Une clé recopiée avec des espaces et en majuscules convient.
    let bonne = cle(&cloud.pool).await;
    let recopiee = format!(" {} {}\n", bonne.cle[..32].to_uppercase(), &bonne.cle[32..]);
    let e = relier(&pool, &m.ctx, &adresse, &recopiee)
        .await
        .expect("relier");
    assert_eq!(e.fait.as_deref(), Some("L'école est reliée au cloud."));
    assert_eq!(e.etat.titre, "Tout est à jour", "{e:?}");
    assert_eq!(fait(&e, "À envoyer"), Some("Rien, tout est parti"));
    assert!(e.resume.contains("aujourd'hui à"), "{}", e.resume);
    sans_secret(&e, &m, &bonne.cle);
    bases::identiques(&pool, &cloud.pool).await;

    // Une fiche de plus : elle attend, puis part.
    notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert_eq!(e.etat.titre, "L'échange se passe bien");
    assert!(
        fait(&e, "À envoyer").expect("reste").contains("changement"),
        "{e:?}"
    );
    let e = lancer(&pool, &m.ctx).await.expect("lancer");
    assert_eq!(e.fait.as_deref(), Some("L'échange avec le cloud est fait."));
    assert_eq!(e.etat.titre, "Tout est à jour");
    bases::identiques(&pool, &cloud.pool).await;

    // La clé révoquée : l'écran le dit avec la phrase du cloud, « Aujourd'hui » aussi.
    liaison::revoquer_liaison(&cloud.pool, bonne.liaison)
        .await
        .expect("révoquer");
    let e = lancer(&pool, &m.ctx).await.expect("lancer");
    assert_eq!((e.etat.ton, e.fait.as_deref()), ("alerte", None));
    assert!(e.etat.detail.contains("révoquée"), "{e:?}");
    assert!(
        e.resume.starts_with("Dernier échange réussi"),
        "la dernière réussite reste dite : {}",
        e.resume
    );
    assert!(
        fait(&e, "Dernier essai").is_some(),
        "le dernier essai a échoué"
    );
    let auj = OffsetDateTime::now_utc().date();
    let a = aujourdhui(&pool, &m.ctx, auj).await.expect("accueil");
    let c = a
        .cartes
        .iter()
        .find(|c| c.code == "synchro")
        .expect("carte");
    assert_eq!(c.ecran, "reglages.synchro");
    assert!(c.phrase.contains("refuse"), "{c:?}");
    // Une nouvelle clé répare tout.
    let neuve = cle(&cloud.pool).await;
    executer(
        &cloud.pool,
        &format!(
            "UPDATE liaison_ecole SET ecole_id = '{}' WHERE id = '{}'",
            m.ctx.ecole_id.0, neuve.liaison
        ),
    )
    .await;
    let e = relier(&pool, &m.ctx, &adresse, &neuve.cle)
        .await
        .expect("relier");
    assert_eq!(e.etat.ton, "bon", "{e:?}");
    cloud.fermer().await;
}

/// Sans Internet : la liaison se garde, rien ne bloque ; au retour, la boucle envoie seule, et
/// tout ce qui change ensuite part sans que personne ne le demande.
#[sqlx::test(migrations = false)]
async fn la_boucle_reprend_toute_seule(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let c = cle(&cloud.pool).await;
    let port = port_libre().await;
    let e = relier(&pool, &m.ctx, &format!("http://{port}"), &c.cle)
        .await
        .expect("relier");
    assert!(
        e.fait.as_deref().expect("fait").contains("pas répondu"),
        "{e:?}"
    );
    assert_eq!(e.etat.titre, "Le cloud n'est pas joignable");
    assert_eq!(e.etat.ton, "neutre", "une coupure n'est pas une alerte");
    assert_eq!(
        passer(&pool).await.expect("passe"),
        Passe::Faite(Resultat::SansInternet)
    );

    // Cadence d'une heure, reprise courte : seule la reprise peut trouver le cloud revenu.
    let b = tokio::spawn(boucle(
        pool.clone(),
        Duration::from_secs(3600),
        Duration::from_millis(100),
    ));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (_, _t) = servir(&cloud.pool, &port).await;
    let reussie = "SELECT count(*) FROM passe_synchro WHERE resultat = 'reussie'";
    attendre(&pool, reussie).await;
    bases::identiques(&pool, &cloud.pool).await;
    b.abort();

    // Le rythme ordinaire : une fiche de plus arrive au cloud sans rien demander.
    let b = tokio::spawn(boucle(
        pool.clone(),
        Duration::from_millis(100),
        Duration::from_millis(100),
    ));
    notes::eleve(&pool, &m.ctx, m.annee, "Barry", m.cm2b).await;
    attendre(
        &cloud.pool,
        "SELECT count(*) FROM eleve WHERE nom = 'BARRY' OR nom = 'Barry'",
    )
    .await;
    b.abort();
    let _ = b.await;
    // Coupée par la configuration : la boucle s'arrête d'elle-même.
    boucle(pool.clone(), Duration::ZERO, Duration::from_millis(100)).await;
    cloud.fermer().await;
}

async fn attendre(pool: &PgPool, requete: &str) {
    for _ in 0..200 {
        if compter(pool, requete).await > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("jamais arrivé : {requete}");
}

/// Une passe à la fois ; l'écran dit qu'elle est en cours ; abandonnée, elle ne bloque rien.
#[sqlx::test(migrations = false)]
async fn une_seule_passe_a_la_fois(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    // Un cloud qui accepte la connexion et ne répond jamais.
    let muet = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", muet.local_addr().expect("adresse"));
    let c = cle(&cloud.pool).await;
    liaison::lier_au_cloud(&pool, &m.ctx, &adresse, &c.cle)
        .await
        .expect("lier");
    let p = pool.clone();
    let longue = tokio::spawn(async move { passer(&p).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(passer(&pool).await.expect("seconde"), Passe::DejaEnCours);
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert!(e.en_cours);
    assert_eq!(e.etat.titre, "Échange en cours…");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM passe_synchro").await,
        0
    );

    // Coupée en route : le verrou tombe, la suivante passe.
    longue.abort();
    let _ = longue.await;
    let (vrai, _t) = servir(&cloud.pool, "127.0.0.1:0").await;
    liaison::lier_au_cloud(&pool, &m.ctx, &vrai, &c.cle)
        .await
        .expect("lier");
    let mut fini = Passe::DejaEnCours;
    for _ in 0..50 {
        fini = passer(&pool).await.expect("passe");
        if fini != Passe::DejaEnCours {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(fini, Passe::Faite(Resultat::Reussie));
    assert!(!ecran(&pool, &m.ctx).await.expect("écran").en_cours);
    cloud.fermer().await;
}

/// Qui ouvre l'écran, et ce que chacun peut y faire (D80 : le responsable informatique
/// s'occupe des appareils et de la synchronisation, sans trancher les désaccords).
#[sqlx::test(migrations = false)]
async fn chacun_selon_ses_droits(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    let secretaire = membre(&pool, &m.ctx, "622000334", "secretaire").await;
    for c in [&m.prof, &secretaire] {
        assert_eq!(code(ecran(&pool, c).await), "INTERDIT");
        assert_eq!(code(lancer(&pool, c).await), "INTERDIT");
        // Le droit d'abord : rien n'est essayé, ni même relu, pour qui ne peut pas relier.
        let r = relier(&pool, c, "", "").await;
        assert_eq!(code(r), "INTERDIT");
    }
    assert!(ecran(&pool, &admin).await.expect("écran").peut_relier);

    // Un désaccord : vu par l'administrateur, tranché par la direction seule.
    let conflit = commun::id();
    let voisin = commun::id();
    let ligne = "SELECT id FROM matiere WHERE code = 'MATH'";
    for (id, motif) in [(conflit, "version"), (voisin, "unicite")] {
        executer(
            &pool,
            &format!(
                "INSERT INTO conflit_sync (id, partenaire_id, table_nom, ligne_id, motif, statut, version_envoyee,
                                           version_locale, donnees_envoyees, donnees_locales)
                 SELECT '{id}', '00000000-0000-0000-0000-000000000000', 'matiere', m.id, '{motif}', 'en_attente',
                        m.version, m.version, to_jsonb(m) || '{{\"libelle\": \"Calcul\"}}', to_jsonb(m)
                   FROM matiere m WHERE m.id = ({ligne})"
            ),
        )
        .await;
    }
    let e = ecran(&pool, &admin).await.expect("écran");
    assert_eq!(e.conflits.len(), 2);
    assert!(e.conflits.iter().all(|c| !c.a_trancher), "{:?}", e.conflits);
    let d = &e.conflits[0].differences;
    assert_eq!((d.len(), d[0].quoi.as_str()), (1, "Libelle"));
    assert_eq!(d[0].cloud, "Calcul");
    let r = passe::trancher(&pool, &admin, conflit, ChoixSync::PrendreRecue).await;
    assert_eq!(code(r), "INTERDIT");

    let e = ecran(&pool, &m.ctx).await.expect("écran");
    let a_trancher: Vec<_> = e.conflits.iter().filter(|c| c.a_trancher).collect();
    assert_eq!(a_trancher.len(), 1, "une place prise ne se force pas");
    assert_eq!(a_trancher[0].id, conflit);
    let e = passe::trancher(&pool, &m.ctx, conflit, ChoixSync::PrendreRecue)
        .await
        .expect("trancher");
    assert_eq!(e.conflits.len(), 1);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM matiere WHERE libelle = 'Calcul'"
        )
        .await,
        1
    );
}

/// Trois jours sans que rien ne parte : l'écran et « Aujourd'hui » le disent, pas avant.
#[sqlx::test(migrations = false)]
async fn trop_longtemps_sans_cloud(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let port = port_libre().await;
    liaison::lier_au_cloud(&pool, &m.ctx, &format!("http://{port}"), &"a".repeat(64))
        .await
        .expect("lier");
    passer(&pool).await.expect("passe");
    let auj = OffsetDateTime::now_utc().date();
    for (jours, dit) in [(2, false), (3, true)] {
        executer(
            &pool,
            &format!("UPDATE passe_synchro SET reussie_le = now() - interval '{jours} days'"),
        )
        .await;
        let e = ecran(&pool, &m.ctx).await.expect("écran");
        assert_eq!(e.etat.ton == "attention", dit, "{jours} : {e:?}");
        let a = aujourdhui(&pool, &m.ctx, auj).await.expect("accueil");
        assert_eq!(a.cartes.iter().any(|c| c.code == "synchro"), dit);
        let a = aujourdhui(&pool, &m.prof, auj).await.expect("accueil");
        assert!(a.cartes.iter().all(|c| c.code != "synchro"));
    }
    // Jamais réussi : on compte depuis le jour où l'école a été reliée.
    executer(&pool, "UPDATE passe_synchro SET reussie_le = NULL").await;
    executer(
        &pool,
        "UPDATE liaison_cloud SET liee_le = now() - interval '5 days'",
    )
    .await;
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert_eq!(e.etat.titre, "Rien n'est parti depuis 5 jours");
}

/// Une ligne que le cloud n'accepte pas se voit, et le reste passe ; elle reste dite après un
/// échange sans refus.
#[sqlx::test(migrations = false)]
async fn ce_que_le_cloud_n_accepte_pas(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let (adresse, _t) = servir(&cloud.pool, "127.0.0.1:0").await;
    let c = cle(&cloud.pool).await;
    let e = notes::evaluation(
        &pool,
        &m.prof,
        m.maths,
        "DEVOIR",
        time::macros::date!(2026 - 10 - 12),
    )
    .await;
    notes::noter(&pool, &m.prof, e, &[notes::notee(m.eleves[0], "14")]).await;
    relier(&pool, &m.ctx, &adresse, &c.cle)
        .await
        .expect("relier");
    for v in [3, 4] {
        executer(&cloud.pool, &format!("UPDATE note SET valeur = {v}")).await;
    }
    executer(&pool, "UPDATE note SET valeur = 15 WHERE statut = 'notee'").await;
    let dit = "Pas accepté par le cloud";
    let e = lancer(&pool, &m.ctx).await.expect("lancer");
    assert!(
        fait(&e, dit)
            .expect("refus dit")
            .starts_with("1 changement"),
        "{e:?}"
    );
    let e = lancer(&pool, &m.ctx).await.expect("lancer");
    assert!(fait(&e, dit).is_some());
    cloud.fermer().await;
}
