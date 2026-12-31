//! T7 TR2a : recevoir un élève par le code de son exeat, par le cloud ; l'accusé de réception
//! qui descend à l'origine ; le contrôle du dossier reçu (D-044 points 5 à 7, D-046). Trois
//! bases : l'origine (celle du test), l'accueil et le cloud, qui parlent par HTTP.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::Famille;
use coeur::scolarite::transferts::{
    self, DemandeExeat, DemandeReception, Exeat, NatureEcart, Reception, annuler_transfert,
    controler_transferts, emettre_transfert, recevoir_transfert, recu_de,
};
use coeur::vues::arrivees::{self, DemandeArrivees, DemandeRecevoir, FeuilleArrivee};
use domaine::annee::Centiemes;
use domaine::id::InscriptionId;
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::liaison;
use synchro::transferts::{
    DemandeParCode, preparer_par_code, recevoir_par_code_avec, reprendre_dossier,
};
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

/// D-110 : l'accueil revient sur ce qu'elle a fait, et le cloud comme l'origine le suivent. Un
/// dossier qui rejoint un élève déjà inscrit ; un dossier retiré, dont l'accusé est repris ; le
/// même reçu de nouveau ; un dossier modifié en route, remplacé par celui de l'origine. Rien de
/// tout cela ne laisse de conflit au cloud.
#[sqlx::test(migrations = false)]
async fn revenir_sur_une_reception(pool: PgPool) {
    let cloud = Cloud::ouvrir(&pool).await;
    let adresse = lancer(&cloud.pool).await;
    let (o, co) = ecole(&pool, &cloud.pool, &adresse, "Groupe scolaire Kaloum").await;
    let voisine = Base::vide(&pool).await;
    let v = &voisine.pool;
    let (a, ca) = ecole(v, &cloud.pool, &adresse, "École de Kankan").await;
    let (bah, camara) = (o.eleves[0], o.eleves[1]);
    let devoir = evaluation(&pool, &o.ctx, o.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(
        &pool,
        &o.ctx,
        devoir,
        &[notee(bah, "14"), notee(camara, "9")],
    )
    .await;
    let e_bah = exeat(&pool, &o, bah, date!(2026 - 11 - 10)).await;
    let e_camara = exeat(&pool, &o, camara, date!(2026 - 11 - 10)).await;
    synchroniser(&pool, &co).await;
    synchroniser(v, &ca).await;
    let le = date!(2026 - 11 - 20);
    let vue = DemandeArrivees::default();
    // L'accusé de Bah, tel que l'origine le lit.
    let accuse = || async {
        transferts::transferts(&pool, &o.ctx, o.annee)
            .await
            .expect("liste")
            .iter()
            .find(|x| x.id == e_bah.id)
            .expect("exeat")
            .recu_le
            .is_some()
    };
    let tour = || async {
        synchroniser(v, &ca).await;
        synchroniser(&pool, &co).await;
        let r = controler_transferts(&cloud.pool).await.expect("contrôle");
        synchroniser(&pool, &co).await;
        synchroniser(v, &ca).await;
        r
    };

    // Rien de saisi, un mauvais nom : dit avant, ou par le cloud.
    assert_eq!(
        code(preparer_par_code(v, &a.ctx, " ", "Bah", le).await),
        "CODE_ET_NOM"
    );
    assert_eq!(
        code(preparer_par_code(v, &a.ctx, &e_bah.code, "Sow", le).await),
        "EXEAT_INCONNU"
    );
    let f = preparer_par_code(v, &a.ctx, &e_bah.code.to_lowercase(), " bah ", le)
        .await
        .expect("aperçu");
    // Bah a été inscrite ici sur papier : le dossier la rejoint.
    assert_eq!(f.semblables.len(), 1);
    let demande = |f: &FeuilleArrivee, connu| DemandeRecevoir {
        dossier: f.dossier.clone(),
        annee: f.annee.expect("année"),
        connu,
        niveau: Some(f.niveau.clone()),
        serie: None,
        date: Some(f.date),
        tuteur: None,
    };
    let rejoindre = demande(&f, Some(f.semblables[0].eleve));
    let r = arrivees::recevoir(v, &a.ctx, &vue, &rejoindre)
        .await
        .expect("reçu")
        .ouvrir
        .expect("fiche");
    let bilan = tour().await;
    assert_eq!((bilan.controles, bilan.non_conformes), (1, 0));
    assert!(accuse().await);

    // Retiré : l'origine ne le croit plus reçu, son exeat redevient annulable.
    arrivees::retirer(v, &a.ctx, &vue, r)
        .await
        .expect("retirer");
    let bilan = tour().await;
    assert_eq!((bilan.controles, bilan.retires), (0, 1));
    assert!(!accuse().await, "l'accusé est repris");
    assert_eq!(
        controler_transferts(&cloud.pool).await.expect("contrôle"),
        Default::default(),
        "rejoué : rien de plus"
    );
    // Reçu de nouveau : de nouveau accusé.
    arrivees::recevoir(v, &a.ctx, &vue, &rejoindre)
        .await
        .expect("reçu de nouveau");
    assert_eq!(tour().await.controles, 1);
    assert!(accuse().await);

    // Camara : 9 devenu 19 en route ; le contrôle le dit, l'école reprend le vrai dossier.
    let f = preparer_par_code(v, &a.ctx, &e_camara.code, "Camara", le)
        .await
        .expect("aperçu");
    let faux = f.dossier.replace("\"valeur\":900", "\"valeur\":1900");
    assert_ne!(faux, f.dossier);
    let f = arrivees::preparer(v, &a.ctx, &faux, None, le)
        .await
        .expect("aperçu");
    let r = arrivees::recevoir(v, &a.ctx, &vue, &demande(&f, None))
        .await
        .expect("reçu")
        .ouvrir
        .expect("fiche");
    let bilan = tour().await;
    assert_eq!((bilan.controles, bilan.non_conformes), (1, 1));
    let fiche = arrivees::voir(v, &a.ctx, r).await.expect("fiche");
    let c = fiche.controle.expect("contrôle");
    assert!(c.peut_reprendre && !c.vu, "{c:?}");
    assert!(c.lignes[0].contains("19 dans ce dossier, 9 à l'ancienne école"));
    let Reception::Exeat(recu) = r else {
        panic!("exeat")
    };
    let e = reprendre_dossier(v, &a.ctx, &vue, recu)
        .await
        .expect("repris");
    let r = e.ouvrir.expect("fiche");
    let bilan = tour().await;
    assert_eq!((bilan.controles, bilan.non_conformes), (1, 0), "{bilan:?}");
    let fiche = arrivees::voir(v, &a.ctx, r).await.expect("fiche");
    assert!(fiche.controle.is_none());
    assert_eq!(fiche.etat, "Contact et classe à donner");
    assert_eq!(
        compter(&cloud.pool, "SELECT count(*) FROM conflit_sync").await,
        0
    );
    // Le cloud tient les mêmes notes reçues que l'école.
    let sql = "SELECT count(*) FROM note_recue WHERE deleted_at IS NULL AND valeur IN (14, 9)";
    assert_eq!(
        (compter(v, sql).await, compter(&cloud.pool, sql).await),
        (2, 2)
    );

    // Sans Internet : l'école sait quoi faire en attendant.
    executer(v, "UPDATE liaison_cloud SET adresse = 'http://127.0.0.1:9'").await;
    let e = preparer_par_code(v, &a.ctx, &e_bah.code, "Bah", le)
        .await
        .expect_err("hors ligne");
    assert_eq!(e.code(), "PAS_D_INTERNET");
    assert!(
        e.message_utilisateur()
            .contains("inscrire l'élève maintenant")
    );
    let Reception::Exeat(recu) = r else {
        panic!("exeat")
    };
    assert_eq!(
        code(reprendre_dossier(v, &a.ctx, &vue, recu).await),
        "PAS_D_INTERNET"
    );

    voisine.fermer().await;
    cloud.fermer().await;
}

/// B52 (D-113), D35 : le compte d'un élève suit sa fiche. L'école d'accueil ne connaît pas le
/// compte que l'ancienne y a rattaché : sa copie, sans compte, ne le lui retire pas au cloud. L'école
/// qui l'avait rattaché, elle, le détache.
#[sqlx::test(migrations = false)]
async fn le_compte_d_un_eleve_suit_sa_fiche(pool: PgPool) {
    use coeur::portail::rattachement::{FicheCompte, detacher_compte, ouvrir_compte};
    use domaine::id::EleveId;
    let cloud = Cloud::ouvrir(&pool).await;
    let adresse = lancer(&cloud.pool).await;
    let (o, co) = ecole(&pool, &cloud.pool, &adresse, "Groupe scolaire Kaloum").await;
    let voisine = Base::vide(&pool).await;
    let (a, ca) = ecole(&voisine.pool, &cloud.pool, &adresse, "École de Kankan").await;
    let bah = o.eleves[0];
    let e = bah_eleve(&pool, bah).await;
    let f = FicheCompte::Eleve(EleveId(e));
    ouvrir_compte(&pool, &o.ctx, f, true).await.expect("ouvrir");
    let au_cloud = async || {
        compter(
            &cloud.pool,
            &format!("SELECT count(*) FROM eleve WHERE id = '{e}' AND utilisateur_id IS NOT NULL"),
        )
        .await
    };
    let x = exeat(&pool, &o, bah, date!(2026 - 11 - 10)).await;
    synchroniser(&pool, &co).await;
    synchroniser(&voisine.pool, &ca).await;
    assert_eq!(au_cloud().await, 1);
    recevoir_par_code_avec(&voisine.pool, &a.ctx, &ca, &par_code(&a, &x.code, "Bah"))
        .await
        .expect("reçu");
    synchroniser(&voisine.pool, &ca).await;
    assert_eq!(au_cloud().await, 1, "l'accueil ne retire pas le compte");
    // L'accueil corrige la fiche : le nom passe, le compte reste.
    for lieu in ["Kankan", "Siguiri"] {
        executer(
            &voisine.pool,
            &format!("UPDATE eleve SET lieu_naissance = '{lieu}' WHERE id = '{e}'"),
        )
        .await;
        synchroniser(&voisine.pool, &ca).await;
        assert_eq!(
            compter(
                &cloud.pool,
                &format!("SELECT count(*) FROM eleve WHERE id = '{e}' AND lieu_naissance = '{lieu}' AND utilisateur_id IS NOT NULL"),
            )
            .await,
            1,
            "{lieu}"
        );
    }
    voisine.fermer().await;
    cloud.fermer().await;

    // Sans transfert : l'école qui l'a rattaché le détache, et le cloud le suit.
    let camara = bah_eleve(&pool, o.eleves[1]).await;
    let cloud = Cloud::ouvrir(&pool).await;
    let g = FicheCompte::Eleve(EleveId(camara));
    ouvrir_compte(&pool, &o.ctx, g, true).await.expect("ouvrir");
    let envoyer = async |depuis: i64| {
        let p = synchro::preparer_paquet(
            &pool,
            o.ctx.ecole_id.0,
            synchro::Sens::Montant,
            depuis,
            100_000,
        )
        .await
        .expect("paquet");
        let r = synchro::appliquer(&cloud.pool, synchro::Partenaire::Ecole(o.ctx.ecole_id), &p)
            .await
            .expect("appliquer");
        assert!(r.refus.is_empty(), "{:?}", r.refus);
        p.jusqu_a
    };
    let relie =
        format!("SELECT count(*) FROM eleve WHERE id = '{camara}' AND utilisateur_id IS NOT NULL");
    let jusqu_a = envoyer(0).await;
    assert_eq!(compter(&cloud.pool, &relie).await, 1);
    detacher_compte(&pool, &o.ctx, g).await.expect("détacher");
    envoyer(jusqu_a).await;
    assert_eq!(compter(&cloud.pool, &relie).await, 0);
    cloud.fermer().await;
}
