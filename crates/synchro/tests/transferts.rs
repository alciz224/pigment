//! T7 TR2a : recevoir un élève par le code de son exeat, par le cloud ; l'accusé de réception
//! qui descend à l'origine ; le contrôle du dossier reçu (D-044 points 5 à 7, D-046). Trois
//! bases : l'origine (celle du test), l'accueil et le cloud, qui parlent par HTTP.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::Famille;
use coeur::scolarite::transferts::{
    self, DemandeExeat, DemandeReception, Exeat, NatureEcart, annuler_transfert,
    controler_transferts, emettre_transfert, recevoir_transfert, recu_de,
};
use domaine::annee::Centiemes;
use domaine::id::InscriptionId;
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::liaison;
use synchro::transferts::{DemandeParCode, recevoir_par_code_avec};
use time::Date;
use time::macros::date;

use bases::{Base, Cloud};
use commun::notes::{self, Monde, evaluation, notee, noter};
use commun::{compter, executer};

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

/// Une école préparée et liée au cloud ; son client.
async fn ecole(pool: &PgPool, cloud: &PgPool, adresse: &str, nom: &str) -> (Monde, ClientCloud) {
    let m = notes::preparer(pool).await;
    // Les deux écoles du jeu d'essai ont les mêmes identifiants de connexion, uniques au
    // cloud : ceux de la seconde prennent un suffixe.
    if nom != "Groupe scolaire Kaloum" {
        executer(
            pool,
            "UPDATE utilisateur SET identifiant = identifiant || '.kankan', telephone = NULL",
        )
        .await;
    }
    let cle = liaison::declarer_ecole(cloud, nom).await.expect("déclarer");
    liaison::lier_au_cloud(pool, &m.ctx, adresse, &cle.cle)
        .await
        .expect("lier");
    let client = ClientCloud::de_la_liaison(pool).await.expect("client");
    (m, client)
}

/// Monte puis descend ; aucun refus du cloud.
async fn synchroniser(pool: &PgPool, client: &ClientCloud) {
    let (montee, descente) = client.synchroniser(pool).await.expect("synchro");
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
}

async fn exeat(pool: &PgPool, m: &Monde, i: InscriptionId, jour: Date) -> Exeat {
    emettre_transfert(
        pool,
        &m.ctx,
        &DemandeExeat {
            inscription: i,
            date: Some(jour),
            motif: None,
            destination: None,
        },
    )
    .await
    .expect("exeat")
}

fn par_code(m: &Monde, code: &str, nom: &str) -> DemandeParCode {
    DemandeParCode {
        annee: m.annee,
        code: code.into(),
        nom: nom.into(),
        niveau: None,
        serie: None,
        date_entree: None,
    }
}

/// D-044 point 5 à 7 : l'accueil reçoit par le code et le nom, sans dossier en main ; le cloud
/// contrôle le dossier et l'origine apprend la réception (rien d'autre) ; l'exeat ne s'annule
/// plus. Un dossier modifié en route est signalé ; une annulation croisée aussi.
#[sqlx::test(migrations = false)]
async fn recevoir_par_le_code_puis_accuse_et_controle(pool: PgPool) {
    let cloud = Cloud::ouvrir(&pool).await;
    let adresse = lancer(&cloud.pool).await;
    let (o, co) = ecole(&pool, &cloud.pool, &adresse, "Groupe scolaire Kaloum").await;
    let voisine = Base::vide(&pool).await;
    let (a, ca) = ecole(&voisine.pool, &cloud.pool, &adresse, "École de Kankan").await;
    let (bah, camara, diallo) = (o.eleves[0], o.eleves[1], o.eleves[2]);
    let devoir = evaluation(&pool, &o.ctx, o.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(
        &pool,
        &o.ctx,
        devoir,
        &[notee(bah, "14"), notee(camara, "9"), notee(diallo, "11")],
    )
    .await;
    let e_bah = exeat(&pool, &o, bah, date!(2026 - 11 - 10)).await;
    let e_camara = exeat(&pool, &o, camara, date!(2026 - 11 - 10)).await;
    let e_diallo = exeat(&pool, &o, diallo, date!(2026 - 11 - 10)).await;

    // L'accueil n'a encore rien déposé : le cloud ne la connaît pas.
    synchroniser(&pool, &co).await;
    let neuve = liaison::declarer_ecole(&cloud.pool, "Pas encore")
        .await
        .expect("déclarer");
    assert_eq!(
        code(
            ClientCloud::nouveau(&adresse, &neuve.cle)
                .expect("client")
                .dossier_de_transfert(&e_bah.code, "Bah")
                .await
        ),
        "ECOLE_PAS_ENCORE_SYNCHRONISEE"
    );
    synchroniser(&voisine.pool, &ca).await;

    // Code inconnu, nom faux : la même réponse (on n'apprend pas qu'un code existe).
    assert_eq!(
        code(
            ca.dossier_de_transfert("TR-00000000-2026-0001", "Bah")
                .await
        ),
        "EXEAT_INCONNU"
    );
    assert_eq!(
        code(ca.dossier_de_transfert(&e_bah.code, "Camara").await),
        "EXEAT_INCONNU"
    );
    // L'origine elle-même : ce n'est pas un transfert.
    assert_eq!(
        code(co.dossier_de_transfert(&e_bah.code, "Bah").await),
        "TRANSFERT_MEME_ECOLE"
    );
    // Sans la permission : refusé avant tout appel au cloud.
    let e = recevoir_par_code_avec(
        &voisine.pool,
        &a.prof,
        &ca,
        &par_code(&a, &e_bah.code, "Bah"),
    )
    .await
    .expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);

    // Le code saisi en minuscules, le nom sans majuscule ni espace exacts.
    let recu = recevoir_par_code_avec(
        &voisine.pool,
        &a.ctx,
        &ca,
        &par_code(&a, &e_bah.code.to_lowercase(), "  bah "),
    )
    .await
    .expect("reçu par le code");
    assert_eq!(recu.eleve.0, bah_eleve(&pool, bah).await);
    assert_eq!(recu.notes, 1);
    assert_eq!(
        code(
            recevoir_par_code_avec(
                &voisine.pool,
                &a.ctx,
                &ca,
                &par_code(&a, &e_bah.code, "Bah")
            )
            .await
        ),
        "TRANSFERT_DEJA_RECU"
    );

    // Camara : un dossier modifié en route (9 devenu 19).
    let mut falsifie = ca
        .dossier_de_transfert(&e_camara.code, "Camara")
        .await
        .expect("dossier");
    falsifie.notes[0].valeur = Some(Centiemes::depuis_centiemes(1900));
    let recu_camara = recevoir_transfert(
        &voisine.pool,
        &a.ctx,
        &DemandeReception {
            annee: a.annee,
            dossier: falsifie,
            niveau: None,
            serie: None,
            date_entree: None,
        },
    )
    .await
    .expect("reçu");

    // Diallo : l'accueil a le dossier ; l'origine annule hors ligne, avant de savoir.
    let dossier_diallo = ca
        .dossier_de_transfert(&e_diallo.code, "Diallo")
        .await
        .expect("dossier");
    let liste = transferts::transferts(&pool, &o.ctx, o.annee)
        .await
        .expect("liste");
    let v = liste
        .iter()
        .find(|x| x.id == e_diallo.id)
        .expect("exeat")
        .version;
    annuler_transfert(&pool, &o.ctx, e_diallo.id, v, "La famille reste à Conakry")
        .await
        .expect("annuler");
    let recu_diallo = recevoir_transfert(
        &voisine.pool,
        &a.ctx,
        &DemandeReception {
            annee: a.annee,
            dossier: dossier_diallo,
            niveau: None,
            serie: None,
            date_entree: None,
        },
    )
    .await
    .expect("reçu hors ligne");

    // Rien n'est contrôlé tant que l'accueil n'a pas monté ses réceptions.
    assert_eq!(
        controler_transferts(&cloud.pool)
            .await
            .expect("contrôle")
            .controles,
        0
    );
    synchroniser(&voisine.pool, &ca).await;
    synchroniser(&pool, &co).await;
    let r = controler_transferts(&cloud.pool).await.expect("contrôle");
    assert_eq!(
        (r.controles, r.non_conformes, r.malgre_annulation),
        (3, 1, 1)
    );
    // Rejouée : rien de plus.
    assert_eq!(
        controler_transferts(&cloud.pool).await.expect("contrôle"),
        Default::default()
    );

    // L'origine apprend la réception, et rien d'autre de l'accueil.
    synchroniser(&pool, &co).await;
    let liste = transferts::transferts(&pool, &o.ctx, o.annee)
        .await
        .expect("liste");
    let vue = |id| liste.iter().find(|x| x.id == id).expect("exeat").clone();
    assert!(vue(e_bah.id).recu_le.is_some());
    assert!(!vue(e_bah.id).recu_malgre_annulation);
    assert!(vue(e_diallo.id).recu_malgre_annulation);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM transfert_recu").await,
        0
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM controle_transfert").await,
        0
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM ecole WHERE id = '{}'",
                a.ctx.ecole_id.0
            )
        )
        .await,
        0
    );
    // Reçu ailleurs : l'exeat ne s'annule plus (service, puis base).
    let b = vue(e_bah.id);
    assert_eq!(
        code(annuler_transfert(&pool, &o.ctx, b.id, b.version, "Erreur").await),
        "TRANSFERT_DEJA_RECU"
    );
    let e = commun::refus(
        &pool,
        &format!(
            "UPDATE transfert SET statut = 'annule', motif_annulation = 'x', annule_le = now(),
                   annule_par = modifie_par
              WHERE id = '{}'",
            b.id.0
        ),
    )
    .await;
    assert_eq!(e.code(), "TRANSFERT_DEJA_RECU");

    // L'accueil voit le contrôle de chaque dossier.
    synchroniser(&voisine.pool, &ca).await;
    let controle = |i| {
        let p = voisine.pool.clone();
        let ctx = a.ctx;
        async move {
            recu_de(&p, &ctx, i)
                .await
                .expect("reçu")
                .expect("dossier")
                .controle
                .expect("contrôlé")
        }
    };
    let c = controle(recu.inscription).await;
    assert!(c.conforme && c.ecarts.is_empty() && !c.annule_a_l_origine);
    let c = controle(recu_camara.inscription).await;
    assert!(!c.conforme);
    let natures: Vec<_> = c.ecarts.iter().map(|e| (e.nature, e.valeur)).collect();
    assert!(natures.contains(&(
        NatureEcart::AbsenteALOrigine,
        Some(Centiemes::depuis_centiemes(1900))
    )));
    assert!(natures.contains(&(
        NatureEcart::AjouteeALOrigine,
        Some(Centiemes::depuis_centiemes(900))
    )));
    let c = controle(recu_diallo.inscription).await;
    assert!(c.conforme && c.annule_a_l_origine);
    // Un exeat annulé ne se demande plus par son code.
    assert_eq!(
        code(ca.dossier_de_transfert(&e_diallo.code, "Diallo").await),
        "TRANSFERT_ANNULE"
    );
    // La fiche reprise par l'accueil n'est pas une nouvelle version au cloud : pas de conflit.
    let lignes: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT table_nom, motif, version_envoyee, version_locale FROM conflit_sync",
    )
    .fetch_all(&cloud.pool)
    .await
    .expect("conflits");
    assert!(lignes.is_empty(), "{lignes:?}");

    voisine.fermer().await;
    cloud.fermer().await;
}

/// L'élève d'une inscription (pour comparer les fiches des deux côtés).
async fn bah_eleve(pool: &PgPool, i: InscriptionId) -> uuid::Uuid {
    sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("élève")
}
