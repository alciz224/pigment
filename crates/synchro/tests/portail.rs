//! T6 P1 : comptes des portails, code de liaison, rattachement confirmé à la synchronisation
//! (D77, D84 ; D-034 ; SERVICES.md « Sous-étape P1 »). Le cloud tourne pour de vrai, sur un
//! port local ; l'école lui parle par HTTP.

mod bases;
#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::contexte::Contexte;
use coeur::portail::comptes::{self, CanalCode, DemandeInscription};
use coeur::portail::rattachement::{
    self, DemandeRattachement, FicheCompte, appliquer_confirmations, rattacher_compte,
    traiter_rattachements,
};
use coeur::scolarite::tuteurs::{FicheTuteur, creer_tuteur};
use domaine::enums::StatutRattachement;
use domaine::id::{EcoleId, EleveId, TuteurId, UtilisateurId};
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::{Bilan, liaison, preparer_paquet_pour};
use uuid::Uuid;

use bases::Cloud;
use commun::notes::{self, Monde};
use commun::{compter, executer};

fn code<T: std::fmt::Debug>(r: Result<T, coeur::Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

async fn lancer(cloud: &PgPool) -> String {
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let adresse = format!("http://{}", ecoute.local_addr().expect("adresse"));
    let routes = synchro::http::routeur_cloud(cloud.clone());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.expect("serveur") });
    adresse
}

/// Une école liée à un cloud en service.
struct Liee {
    m: Monde,
    cloud: Cloud,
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
    Liee { m, cloud }
}

/// Monter puis descendre, sans refus.
async fn sync(pool: &PgPool) -> (Bilan, Bilan) {
    let client = ClientCloud::de_la_liaison(pool).await.expect("client");
    let (m, d) = client.synchroniser(pool).await.expect("synchro");
    assert!(m.rapport.refus.is_empty(), "{:?}", m.rapport.refus);
    assert!(d.rapport.refus.is_empty(), "{:?}", d.rapport.refus);
    (m, d)
}

/// Une personne crée son compte au cloud (code vérifié).
async fn compte_au_cloud(cloud: &PgPool, telephone: &str) -> UtilisateurId {
    let emis = comptes::demander_compte(
        cloud,
        None,
        &DemandeInscription {
            nom: "Diallo".into(),
            prenom: "Aïssatou".into(),
            identifiant: telephone.into(),
            mot_de_passe: "motdepasse1".into(),
        },
    )
    .await
    .expect("demande");
    comptes::confirmer_compte(cloud, emis.demande, &emis.code)
        .await
        .expect("confirmation")
}

async fn tuteur(pool: &PgPool, ctx: &Contexte, prenom: &str) -> TuteurId {
    creer_tuteur(
        pool,
        ctx,
        &FicheTuteur {
            nom: "Diallo".into(),
            prenom: prenom.into(),
            telephone: None,
            profession: None,
        },
    )
    .await
    .expect("tuteur")
}

fn demande(fiche: FicheCompte, code: &str) -> DemandeRattachement {
    DemandeRattachement {
        fiche,
        code: code.into(),
        identite_verifiee: true,
    }
}

async fn compte_du_tuteur(pool: &PgPool, t: TuteurId) -> Option<Uuid> {
    sqlx::query_scalar("SELECT utilisateur_id FROM tuteur WHERE id = $1")
        .bind(t.0)
        .fetch_one(pool)
        .await
        .expect("tuteur")
}

async fn statut(pool: &PgPool, id: Uuid) -> (String, Option<String>) {
    sqlx::query_as("SELECT statut, motif_rejet FROM rattachement_compte WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("rattachement")
}

/// D84, de bout en bout : le parent crée son compte au cloud, présente son QR ; l'école le
/// rattache hors ligne ; la synchronisation le confirme ; la fiche reçoit son compte, et le
/// cloud le sait. Une autre école ne reçoit ni le compte ni la confirmation.
#[sqlx::test(migrations = false)]
async fn le_qr_d_un_parent_se_confirme_a_la_synchronisation(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let parent = compte_au_cloud(cloud, "622000001").await;
    assert_eq!(
        comptes::se_connecter_portail(cloud, "+224 622 00 00 01", "motdepasse1")
            .await
            .expect("connexion"),
        parent
    );
    let code_liaison = comptes::code_de_liaison(cloud, parent).await.expect("code");
    assert!(code_liaison.qr.starts_with("PGL1."));
    let t = tuteur(&pool, &l.m.ctx, "Mamadou").await;

    // La clé publique descend avec les référentiels.
    sync(&pool).await;
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM cle_plateforme").await,
        1
    );

    let r = rattacher_compte(
        &pool,
        &l.m.ctx,
        &demande(FicheCompte::Tuteur(t), &code_liaison.qr),
    )
    .await
    .expect("rattacher");
    assert_eq!(
        r.statut,
        StatutRattachement::EnAttente,
        "compte inconnu de l'école"
    );
    assert_eq!(compte_du_tuteur(&pool, t).await, None);

    let (montee, descente) = sync(&pool).await;
    assert_eq!(montee.rapport.rattachements, 1, "le cloud répond");
    assert_eq!(descente.rapport.rattachements, 1, "l'école applique");
    assert_eq!(compte_du_tuteur(&pool, t).await, Some(parent.0));
    assert_eq!(statut(&pool, r.id.0).await, ("confirme".into(), None));
    let vue = rattachement::rattachements(&pool, &l.m.ctx)
        .await
        .expect("vue");
    assert_eq!(vue.len(), 1);
    assert_eq!(vue[0].statut, StatutRattachement::Confirme);
    assert_eq!(vue[0].prenom, "Mamadou");

    // La fiche liée remonte ; rien ne se rejoue.
    let (montee, descente) = sync(&pool).await;
    assert_eq!(
        montee.rapport.rattachements + descente.rapport.rattachements,
        0
    );
    assert_eq!(compte_du_tuteur(cloud, t).await, Some(parent.0));
    assert_eq!(statut(cloud, r.id.0).await.0, "confirme");

    // Une autre école : ni le compte, ni la confirmation.
    let autre = preparer_paquet_pour(cloud, EcoleId(Uuid::now_v7()), 0, 100_000)
        .await
        .expect("paquet");
    assert!(
        autre
            .lignes
            .iter()
            .all(|x| x.table != "utilisateur" && x.table != "confirmation_rattachement"),
        "{:?}",
        autre.lignes.iter().map(|x| &x.table).collect::<Vec<_>>()
    );
    let la_notre = preparer_paquet_pour(cloud, l.m.ctx.ecole_id, 0, 100_000)
        .await
        .expect("paquet");
    assert!(
        la_notre
            .lignes
            .iter()
            .any(|x| x.table == "utilisateur" && x.id == parent.0)
    );
    // À l'école : une ligne d'école venue du cloud qui n'est pas la sienne est refusée.
    let mut etrangere = la_notre.clone();
    etrangere
        .lignes
        .retain(|x| x.table == "confirmation_rattachement");
    assert_eq!(etrangere.lignes.len(), 1);
    etrangere.lignes[0].colonnes["ecole_id"] = serde_json::json!(Uuid::now_v7().to_string());
    etrangere.lignes[0].colonnes["version"] = serde_json::json!(9);
    etrangere.lignes[0].version = 9;
    let rapport = synchro::appliquer(&pool, synchro::Partenaire::Cloud, &etrangere)
        .await
        .expect("appliquer");
    assert_eq!(rapport.refus.len(), 1, "{rapport:?}");
    assert_eq!(rapport.refus[0].motif, "sens");
    l.cloud.fermer().await;
}

/// Le code court : vérifié au cloud, une seule fois. Le même code sur une deuxième fiche est
/// rejeté ; un code inconnu aussi ; le motif revient à l'école.
#[sqlx::test(migrations = false)]
async fn le_code_court_ne_sert_qu_une_fois(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let parent = compte_au_cloud(cloud, "622000002").await;
    let court = comptes::code_de_liaison(cloud, parent)
        .await
        .expect("code")
        .court;
    assert_eq!(court.len(), 9);
    let (a, b, c) = (
        tuteur(&pool, &l.m.ctx, "Alpha").await,
        tuteur(&pool, &l.m.ctx, "Binta").await,
        tuteur(&pool, &l.m.ctx, "Coumba").await,
    );
    let ra = rattacher_compte(
        &pool,
        &l.m.ctx,
        &demande(FicheCompte::Tuteur(a), &court.to_lowercase()),
    )
    .await
    .expect("a");
    let rb = rattacher_compte(&pool, &l.m.ctx, &demande(FicheCompte::Tuteur(b), &court))
        .await
        .expect("b");
    let rc = rattacher_compte(
        &pool,
        &l.m.ctx,
        &demande(FicheCompte::Tuteur(c), "ZZZZ-ZZZZ"),
    )
    .await
    .expect("c");
    assert_eq!(ra.statut, StatutRattachement::EnAttente);

    let (montee, descente) = sync(&pool).await;
    assert_eq!(montee.rapport.rattachements, 3);
    assert_eq!(descente.rapport.rattachements, 3);
    assert_eq!(compte_du_tuteur(&pool, a).await, Some(parent.0));
    assert_eq!(statut(&pool, ra.id.0).await.0, "confirme");
    let (sb, mb) = statut(&pool, rb.id.0).await;
    assert_eq!(sb, "rejete");
    assert!(mb.expect("motif").contains("déjà utilisé"));
    assert_eq!(compte_du_tuteur(&pool, b).await, None);
    assert_eq!(statut(&pool, rc.id.0).await.0, "rejete");
    // Rejeté : la fiche est libre, on peut réessayer avec un nouveau code.
    let neuf = comptes::code_de_liaison(cloud, parent)
        .await
        .expect("code")
        .court;
    let r = rattacher_compte(&pool, &l.m.ctx, &demande(FicheCompte::Tuteur(c), &neuf))
        .await
        .expect("nouvel essai");
    sync(&pool).await;
    // D74 : un compte par fiche tuteur d'une école ; ce parent est déjà le tuteur A.
    let (s, m) = statut(&pool, r.id.0).await;
    assert_eq!(s, "rejete");
    assert!(m.expect("motif").contains("autre fiche"));
    l.cloud.fermer().await;
}

/// Les refus à l'école : permission, identité, QR falsifié ou périmé, fiche occupée ;
/// rien n'est écrit. Un QR d'un compte déjà connu de l'école est confirmé tout de suite.
/// Détacher libère la fiche.
#[sqlx::test(migrations = false)]
async fn les_refus_du_rattachement_et_le_detachement(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ctx = &l.m.ctx;
    // Le compte du professeur monte au cloud ; il est aussi parent d'élève.
    sync(&pool).await;
    let qr = comptes::code_de_liaison(cloud, l.m.prof.utilisateur_id)
        .await
        .expect("code")
        .qr;
    sync(&pool).await;
    let t = tuteur(&pool, ctx, "Ibrahima").await;
    let fiche = FicheCompte::Tuteur(t);

    assert_eq!(
        code(rattacher_compte(&pool, &l.m.prof, &demande(fiche, &qr)).await),
        "INTERDIT"
    );
    let mut sans_identite = demande(fiche, &qr);
    sans_identite.identite_verifiee = false;
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &sans_identite).await),
        "IDENTITE_A_VERIFIER"
    );
    let dernier = qr.chars().last().expect("car");
    let faux = format!(
        "{}{}",
        &qr[..qr.len() - 1],
        if dernier == '0' { '1' } else { '0' }
    );
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &demande(fiche, &faux)).await),
        "CODE_LIAISON_INVALIDE"
    );
    // Un QR bien signé mais périmé.
    let graine: String = sqlx::query_scalar("SELECT graine FROM cle_privee_plateforme")
        .fetch_one(cloud)
        .await
        .expect("graine");
    let hier = time::OffsetDateTime::now_utc().unix_timestamp() - 86_400;
    let message = domaine::portail::message_qr(l.m.prof.utilisateur_id.0, hier);
    let signature = coeur::securite::signer(&graine, &message).expect("signer");
    let perime = domaine::portail::ecrire_qr(l.m.prof.utilisateur_id.0, hier, &signature);
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &demande(fiche, &perime)).await),
        "CODE_LIAISON_EXPIRE"
    );
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &demande(fiche, "ABC")).await),
        "CODE_LIAISON_INVALIDE"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM rattachement_compte").await,
        0
    );

    // Compte connu de l'école : confirmé sur place, sans attendre.
    let r = rattacher_compte(&pool, ctx, &demande(fiche, &qr))
        .await
        .expect("qr");
    assert_eq!(r.statut, StatutRattachement::Confirme);
    assert_eq!(
        compte_du_tuteur(&pool, t).await,
        Some(l.m.prof.utilisateur_id.0)
    );
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &demande(fiche, &qr)).await),
        "COMPTE_DEJA_RATTACHE"
    );
    // Le même compte sur un deuxième tuteur de l'école : refusé (D74).
    let t2 = tuteur(&pool, ctx, "Kadiatou").await;
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(t2), &qr)).await),
        "COMPTE_DEJA_LIE"
    );
    // Une fiche en attente n'en prend pas un second.
    rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(t2), "K7Q2M9XD"))
        .await
        .expect("en attente");
    assert_eq!(
        code(rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(t2), "K7Q2M9XE")).await),
        "RATTACHEMENT_EN_ATTENTE"
    );
    // Détacher : la fiche perd son compte, puis il n'y a plus rien à détacher.
    rattachement::detacher_compte(&pool, ctx, fiche)
        .await
        .expect("détacher");
    assert_eq!(compte_du_tuteur(&pool, t).await, None);
    assert_eq!(statut(&pool, r.id.0).await.0, "detache");
    assert_eq!(
        code(rattachement::detacher_compte(&pool, ctx, fiche).await),
        "AUCUN_COMPTE_RATTACHE"
    );
    rattachement::detacher_compte(&pool, ctx, FicheCompte::Tuteur(t2))
        .await
        .expect("détacher l'attente");
    // La fiche libérée se rattache de nouveau.
    rattacher_compte(&pool, ctx, &demande(fiche, &qr))
        .await
        .expect("de nouveau");
    let auteurs = compter(
        &pool,
        &format!(
            "SELECT count(*) FROM rattachement_compte
              WHERE identite_verifiee_par = '{}' AND modifie_par IS NOT NULL AND appareil_id IS NOT NULL",
            ctx.utilisateur_id.0
        ),
    )
    .await;
    assert_eq!(auteurs, 3);
    l.cloud.fermer().await;
}

/// Un élève aussi : son compte se rattache à sa fiche ; seulement s'il est inscrit dans
/// l'école.
#[sqlx::test(migrations = false)]
async fn le_compte_d_un_eleve(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let eleve: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(l.m.eleves[0].0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    let compte = compte_au_cloud(cloud, "aissatou@example.org").await;
    let court = comptes::code_de_liaison(cloud, compte)
        .await
        .expect("code")
        .court;
    assert_eq!(
        code(
            rattacher_compte(
                &pool,
                &l.m.ctx,
                &demande(FicheCompte::Eleve(EleveId(Uuid::now_v7())), &court)
            )
            .await
        ),
        "INTROUVABLE"
    );
    rattacher_compte(
        &pool,
        &l.m.ctx,
        &demande(FicheCompte::Eleve(EleveId(eleve)), &court),
    )
    .await
    .expect("rattacher");
    sync(&pool).await;
    let lie: Option<Uuid> = sqlx::query_scalar("SELECT utilisateur_id FROM eleve WHERE id = $1")
        .bind(eleve)
        .fetch_one(&pool)
        .await
        .expect("élève");
    assert_eq!(lie, Some(compte.0));
    l.cloud.fermer().await;
}

/// D84 en secours : l'école crée le compte, rattaché d'office ; la personne l'active au
/// cloud avec son code, puis se connecte.
#[sqlx::test(migrations = false)]
async fn le_compte_de_secours_s_active_au_cloud(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let t = tuteur(&pool, &l.m.ctx, "Oumou").await;
    let cree = rattachement::creer_compte_portail_secours(
        &pool,
        &l.m.ctx,
        FicheCompte::Tuteur(t),
        "Diallo",
        "Oumou",
        "oumou.diallo",
    )
    .await
    .expect("secours");
    let activation = cree.code_activation.expect("code d'activation");
    assert_eq!(
        compte_du_tuteur(&pool, t).await,
        Some(cree.utilisateur_id.0)
    );
    assert_eq!(
        code(
            rattachement::creer_compte_portail_secours(
                &pool,
                &l.m.ctx,
                FicheCompte::Tuteur(t),
                "Diallo",
                "Oumou",
                "oumou.diallo2",
            )
            .await
        ),
        "COMPTE_DEJA_RATTACHE"
    );
    sync(&pool).await;
    assert_eq!(
        code(comptes::se_connecter_portail(cloud, "oumou.diallo", "nouveau-mdp").await),
        "COMPTE_NON_ACTIVE"
    );
    assert_eq!(
        code(
            comptes::activer_compte_portail(cloud, "oumou.diallo", "AAAAAAAA", "nouveau-mdp").await
        ),
        "CODE_ACTIVATION_INCORRECT"
    );
    comptes::activer_compte_portail(
        cloud,
        "oumou.diallo",
        &activation.to_lowercase(),
        "nouveau-mdp",
    )
    .await
    .expect("activer");
    assert_eq!(
        comptes::se_connecter_portail(cloud, "oumou.diallo", "nouveau-mdp")
            .await
            .expect("connexion"),
        cree.utilisateur_id
    );
    assert_eq!(
        code(
            comptes::activer_compte_portail(cloud, "oumou.diallo", &activation, "autre-mdp").await
        ),
        "AUCUN_COMPTE_A_ACTIVER"
    );
    l.cloud.fermer().await;
}

/// Au cloud : le compte n'existe qu'après le bon code ; essais comptés ; trop de codes ;
/// identifiant libre refusé ; mot de passe oublié par le contact vérifié.
#[sqlx::test(migrations = false)]
async fn la_creation_d_un_compte_et_le_mot_de_passe_oublie(pool: PgPool) {
    let cloud = Cloud::ouvrir(&pool).await;
    let c = &cloud.pool;
    let d = |identifiant: &str| DemandeInscription {
        nom: "Sow".into(),
        prenom: "Fatou".into(),
        identifiant: identifiant.into(),
        mot_de_passe: "motdepasse1".into(),
    };
    assert_eq!(
        code(comptes::demander_compte(c, None, &d("fatou.sow")).await),
        "CONTACT_REQUIS"
    );
    let mut court = d("622000009");
    court.mot_de_passe = "court".into();
    assert_eq!(
        code(comptes::demander_compte(c, None, &court).await),
        "MOT_DE_PASSE_TROP_COURT"
    );

    let emis = comptes::demander_compte(c, None, &d("622000009"))
        .await
        .expect("demande");
    assert_eq!(emis.canal, CanalCode::Sms);
    assert_eq!(emis.destination, "+224622000009");
    assert_eq!(emis.code.len(), 6);
    assert_eq!(
        compter(
            c,
            "SELECT count(*) FROM utilisateur WHERE identifiant = '+224622000009'"
        )
        .await,
        0
    );
    let faux = if emis.code == "000000" {
        "111111"
    } else {
        "000000"
    };
    for _ in 0..5 {
        assert_eq!(
            code(comptes::confirmer_compte(c, emis.demande, faux).await),
            "CODE_INCORRECT"
        );
    }
    assert_eq!(
        code(comptes::confirmer_compte(c, emis.demande, &emis.code).await),
        "TROP_D_ESSAIS"
    );
    // Quatre demandes de plus dans l'heure (cinq en tout), puis plus rien.
    let mut dernier = None;
    for _ in 0..4 {
        dernier = Some(
            comptes::demander_compte(c, None, &d("622000009"))
                .await
                .expect("demande"),
        );
    }
    assert_eq!(
        code(comptes::demander_compte(c, None, &d("622000009")).await),
        "TROP_DE_CODES"
    );
    let dernier = dernier.expect("code");
    let u = comptes::confirmer_compte(c, dernier.demande, &format!(" {} ", dernier.code))
        .await
        .expect("compte créé");
    assert_eq!(
        compter(
            c,
            "SELECT count(*) FROM utilisateur WHERE telephone_verifie AND NOT email_verifie"
        )
        .await,
        1
    );
    assert_eq!(
        code(comptes::confirmer_compte(c, dernier.demande, &dernier.code).await),
        "CODE_EXPIRE"
    );

    // Mot de passe oublié : un identifiant inconnu ne se trahit pas.
    assert!(
        comptes::demander_code_mot_de_passe(c, None, "622999999", None)
            .await
            .expect("rien")
            .is_none()
    );
    assert!(
        comptes::demander_code_mot_de_passe(c, None, "622000009", Some(CanalCode::Email))
            .await
            .expect("pas d'e-mail vérifié")
            .is_none()
    );
    for table in ["code_verification", "demande_de_code"] {
        executer(c, &format!("DELETE FROM {table}")).await;
    }
    let oubli = comptes::demander_code_mot_de_passe(c, None, "622000009", None)
        .await
        .expect("code")
        .expect("vers le téléphone vérifié");
    assert_eq!(oubli.canal, CanalCode::Sms);
    comptes::changer_mot_de_passe_par_code(c, oubli.demande, &oubli.code, "nouveau-mdp")
        .await
        .expect("changé");
    assert_eq!(
        code(comptes::se_connecter_portail(c, "622000009", "motdepasse1").await),
        "IDENTIFIANTS_INCORRECTS"
    );
    assert_eq!(
        comptes::se_connecter_portail(c, "622000009", "nouveau-mdp")
            .await
            .expect("ok"),
        u
    );
    assert_eq!(
        code(
            comptes::changer_mot_de_passe_par_code(c, oubli.demande, &oubli.code, "encore-un")
                .await
        ),
        "CODE_EXPIRE"
    );
    // L'identifiant est pris : une nouvelle demande est refusée.
    assert_eq!(
        code(comptes::demander_compte(c, None, &d("622000009")).await),
        "IDENTIFIANT_DEJA_UTILISE"
    );
    cloud.fermer().await;
}

/// Concurrence : la réponse du cloud est écrite une fois par rattachement, et un code court
/// ne sert qu'une fois, même quand deux réceptions se croisent ; à l'école, deux
/// applications simultanées ne lient la fiche qu'une fois.
#[sqlx::test(migrations = false)]
async fn deux_traitements_en_meme_temps(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ecole = l.m.ctx.ecole_id;
    // Un premier dépôt rattache la clé à l'école : la descente lui est ensuite propre.
    sync(&pool).await;
    for tour in 0..4 {
        let parent = compte_au_cloud(cloud, &format!("62200010{tour}")).await;
        let court = comptes::code_de_liaison(cloud, parent)
            .await
            .expect("code")
            .court;
        let a = tuteur(&pool, &l.m.ctx, &format!("A{tour}")).await;
        let b = tuteur(&pool, &l.m.ctx, &format!("B{tour}")).await;
        for t in [a, b] {
            rattacher_compte(&pool, &l.m.ctx, &demande(FicheCompte::Tuteur(t), &court))
                .await
                .expect("rattacher");
        }
        // Les lignes montent sans traitement (dépôt direct), puis deux traitements se croisent.
        let paquet = synchro::preparer_paquet(&pool, ecole.0, synchro::Sens::Montant, 0, 100_000)
            .await
            .expect("paquet");
        recopier_sans_traiter(cloud, ecole, &paquet).await;
        let (x, y) = tokio::join!(
            traiter_rattachements(cloud, ecole),
            traiter_rattachements(cloud, ecole)
        );
        assert_eq!(x.expect("x") + y.expect("y"), 2, "tour {tour}");
        assert_eq!(
            compter(
                cloud,
                &format!(
                    "SELECT count(*) FROM confirmation_rattachement c
                       JOIN rattachement_compte r ON r.id = c.rattachement_compte_id
                      WHERE r.tuteur_id IN ('{}', '{}') AND c.resultat = 'confirme'",
                    a.0, b.0
                )
            )
            .await,
            1,
            "tour {tour}"
        );
        let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
        client.descendre(&pool, 1000).await.expect("descendre");
        // La descente a déjà appliqué ; deux applications de plus ne changent rien.
        let (p, q) = tokio::join!(
            appliquer_confirmations(&pool),
            appliquer_confirmations(&pool)
        );
        assert_eq!(p.expect("p") + q.expect("q"), 0);
        let lies = compter(
            &pool,
            &format!(
                "SELECT count(*) FROM tuteur WHERE id IN ('{}', '{}') AND utilisateur_id = '{}'",
                a.0, b.0, parent.0
            ),
        )
        .await;
        assert_eq!(lies, 1, "tour {tour}");
        sync(&pool).await;
    }
    // Deux applications simultanées à l'école, sur des confirmations fraîches.
    let parent = compte_au_cloud(cloud, "622000200").await;
    let court = comptes::code_de_liaison(cloud, parent)
        .await
        .expect("code")
        .court;
    let t = tuteur(&pool, &l.m.ctx, "Z").await;
    rattacher_compte(&pool, &l.m.ctx, &demande(FicheCompte::Tuteur(t), &court))
        .await
        .expect("rattacher");
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    client.monter(&pool, 1000).await.expect("monter");
    let paquet = preparer_paquet_pour(
        cloud,
        ecole,
        synchro::dernier_recu(&pool, synchro::Partenaire::Cloud)
            .await
            .expect("état"),
        100_000,
    )
    .await
    .expect("paquet");
    recopier_sans_appliquer(&pool, &paquet).await;
    let (p, q) = tokio::join!(
        appliquer_confirmations(&pool),
        appliquer_confirmations(&pool)
    );
    assert_eq!(p.expect("p") + q.expect("q"), 1);
    assert_eq!(compte_du_tuteur(&pool, t).await, Some(parent.0));
    l.cloud.fermer().await;
}

/// Recopie au cloud un paquet d'école sans lancer le traitement des rattachements : les
/// lignes sont posées comme le ferait la réception, mode réplique compris.
async fn recopier_sans_traiter(cloud: &PgPool, ecole: EcoleId, paquet: &synchro::Paquet) {
    poser(cloud, paquet, Some(ecole)).await;
}

/// Recopie à l'école un paquet du cloud sans appliquer les confirmations.
async fn recopier_sans_appliquer(pool: &PgPool, paquet: &synchro::Paquet) {
    poser(pool, paquet, None).await;
}

async fn poser(base: &PgPool, paquet: &synchro::Paquet, _ecole: Option<EcoleId>) {
    let mut tx = base.begin().await.expect("tx");
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .expect("réplique");
    for l in &paquet.lignes {
        // Les colonnes écrivables seulement (une colonne générée se calcule).
        let cs: String = sqlx::query_scalar(
            "SELECT string_agg(quote_ident(column_name), ', ' ORDER BY ordinal_position)
               FROM information_schema.columns
              WHERE table_schema = 'public' AND table_name = $1 AND is_generated = 'NEVER'",
        )
        .bind(&l.table)
        .fetch_one(&mut *tx)
        .await
        .expect("colonnes");
        let sql = format!(
            "INSERT INTO \"{t}\" ({cs}) SELECT {cs} FROM jsonb_populate_record(NULL::\"{t}\", $1)
             ON CONFLICT (id) DO NOTHING",
            t = l.table
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&l.colonnes)
            .execute(&mut *tx)
            .await
            .unwrap_or_else(|e| panic!("{} : {e}", l.table));
    }
    tx.commit().await.expect("commit");
}

/// P2 au cloud : la mère lit les notes de son enfant sur les copies reçues de l'école, avec
/// la date de la dernière réception (D77) ; une note saisie ensuite attend la synchronisation.
#[sqlx::test(migrations = false)]
async fn le_portail_se_lit_au_cloud(pool: PgPool) {
    use coeur::portail::lecture;
    use time::macros::date;
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ctx = &l.m.ctx;
    let bah = l.m.eleves[0];
    let mere = compte_au_cloud(cloud, "622000401").await;
    let qr = comptes::code_de_liaison(cloud, mere)
        .await
        .expect("code")
        .qr;
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("tutelle");
    sync(&pool).await;
    rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(TuteurId(t)), &qr))
        .await
        .expect("rattacher");
    let e = notes::evaluation(&pool, ctx, l.m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    notes::noter(&pool, ctx, e, &[notes::notee(bah, "14")]).await;
    // Le rattachement se confirme ; la fiche liée remonte au tour suivant.
    sync(&pool).await;
    sync(&pool).await;

    let vus = lecture::enfants(cloud, mere).await.expect("enfants");
    assert_eq!(vus.len(), 1);
    assert_eq!(vus[0].inscription, bah);
    let a_jour = vus[0].a_jour_au.expect("date de synchronisation");
    let n = lecture::notes(cloud, mere, bah).await.expect("notes");
    assert_eq!(n.notes.len(), 1);
    assert_eq!(n.a_jour_au, Some(a_jour));

    let e2 = notes::evaluation(&pool, ctx, l.m.maths, "DEVOIR", date!(2026 - 11 - 15)).await;
    notes::noter(&pool, ctx, e2, &[notes::notee(bah, "12")]).await;
    assert_eq!(
        lecture::notes(cloud, mere, bah)
            .await
            .expect("notes")
            .notes
            .len(),
        1
    );
    sync(&pool).await;
    let n = lecture::notes(cloud, mere, bah).await.expect("notes");
    assert_eq!(n.notes.len(), 2);
    assert!(n.a_jour_au.expect("date") > a_jour);
    l.cloud.fermer().await;
}

/// D-095 : une case décochée à l'école pour les parents agit au cloud, à la synchronisation
/// suivante et pas avant ; elle ne touche pas les autres lectures. Recochée, la lecture revient
/// de la même façon.
#[sqlx::test(migrations = false)]
async fn ce_que_voient_les_parents_se_regle_a_l_ecole(pool: PgPool) {
    use coeur::acces::{CibleAffectation, particuliers};
    use coeur::portail::lecture;
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ctx = &l.m.ctx;
    let bah = l.m.eleves[0];
    let mere = compte_au_cloud(cloud, "622000402").await;
    let qr = comptes::code_de_liaison(cloud, mere)
        .await
        .expect("code")
        .qr;
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("tutelle");
    sync(&pool).await;
    rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(TuteurId(t)), &qr))
        .await
        .expect("rattacher");
    sync(&pool).await;
    sync(&pool).await;
    lecture::notes(cloud, mere, bah).await.expect("notes");

    let parent = CibleAffectation::Role("parent".into());
    let toutes: Vec<String> = sqlx::query_scalar(
        "SELECT p.code FROM role_permission rp JOIN role r ON r.id = rp.role_id
           JOIN permission p ON p.id = rp.permission_id WHERE r.code = 'parent'",
    )
    .fetch_all(&pool)
    .await
    .expect("droits");
    let sans_notes: Vec<String> = toutes
        .iter()
        .filter(|p| *p != lecture::NOTES)
        .cloned()
        .collect();
    assert_eq!(sans_notes.len() + 1, toutes.len());
    particuliers::regler(&pool, ctx, &parent, &toutes, &sans_notes)
        .await
        .expect("décocher");
    // Le cloud ne le sait pas encore.
    lecture::notes(cloud, mere, bah).await.expect("notes");
    sync(&pool).await;
    assert_eq!(code(lecture::notes(cloud, mere, bah).await), "INTERDIT");
    lecture::bulletins(cloud, mere, bah, time::macros::date!(2026 - 10 - 20))
        .await
        .expect("bulletins");

    particuliers::regler(&pool, ctx, &parent, &sans_notes, &toutes)
        .await
        .expect("recocher");
    assert_eq!(code(lecture::notes(cloud, mere, bah).await), "INTERDIT");
    sync(&pool).await;
    lecture::notes(cloud, mere, bah).await.expect("notes");
    l.cloud.fermer().await;
}

/// P3 de bout en bout : la mère envoie au cloud ; la demande descend à l'école seule ;
/// l'école accepte en justifiant l'absence ; la réponse et l'absence justifiée remontent.
/// Retrait au cloud pendant que l'école, hors ligne, accepte : la réponse l'emporte.
#[sqlx::test(migrations = false)]
async fn une_demande_fait_l_aller_retour(pool: PgPool) {
    use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
    use coeur::portail::demandes::{
        Decision, NouvelleDemande, Objet, demandes_envoyees, demandes_recues, envoyer_demande,
        retirer_demande, traiter_demande,
    };
    use domaine::enums::{DemiJournee, TypeAbsence};
    use domaine::id::AbsenceId;
    use domaine::portail::EtatDemande;
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ctx = &l.m.ctx;
    let bah = l.m.eleves[0];
    faire_l_appel(
        &pool,
        ctx,
        Quand::Appareil {
            fait_le: time::macros::datetime!(2026-11-02 08:00 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: l.m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: bah,
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    let absence: Uuid = sqlx::query_scalar("SELECT id FROM absence WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("absence");
    let mere = compte_au_cloud(cloud, "622000601").await;
    let qr = comptes::code_de_liaison(cloud, mere)
        .await
        .expect("code")
        .qr;
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("tutelle");
    sync(&pool).await;
    rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(TuteurId(t)), &qr))
        .await
        .expect("rattacher");
    sync(&pool).await;
    sync(&pool).await;

    // Au cloud, la mère envoie deux demandes.
    let j = envoyer_demande(
        cloud,
        mere,
        &NouvelleDemande {
            inscription: bah,
            objet: Objet::JustificationAbsence {
                absence: AbsenceId(absence),
                motif: Some("MALADIE".into()),
            },
            contenu: "Fièvre.".into(),
            cle: None,
        },
    )
    .await
    .expect("justification");
    let m = envoyer_demande(
        cloud,
        mere,
        &NouvelleDemande {
            inscription: bah,
            objet: Objet::Message,
            contenu: "Merci de me rappeler.".into(),
            cle: None,
        },
    )
    .await
    .expect("message");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM demande_portail").await,
        0
    );
    sync(&pool).await;
    assert_eq!(
        demandes_recues(&pool, ctx, false)
            .await
            .expect("reçues")
            .len(),
        2
    );
    // Une autre école ne reçoit rien.
    let autre = preparer_paquet_pour(cloud, EcoleId(Uuid::now_v7()), 0, 100_000)
        .await
        .expect("paquet");
    assert!(autre.lignes.iter().all(|x| x.table != "demande_portail"));

    // L'école, hors ligne, accepte les deux ; au même moment la mère retire le message.
    let oui = Decision {
        accepter: true,
        reponse: Some("C'est noté.".into()),
        appliquer: true,
        motif: None,
    };
    traiter_demande(&pool, ctx, j.id, &oui)
        .await
        .expect("justification");
    let oui_simple = Decision {
        appliquer: false,
        motif: None,
        ..oui
    };
    traiter_demande(&pool, ctx, m.id, &oui_simple)
        .await
        .expect("message");
    retirer_demande(cloud, mere, m.id)
        .await
        .expect("retrait au cloud");

    sync(&pool).await;
    let vues = demandes_envoyees(cloud, mere, bah)
        .await
        .expect("vues")
        .demandes;
    let etat = |id| vues.iter().find(|d| d.id == id).expect("demande").etat;
    assert_eq!(etat(j.id), EtatDemande::Acceptee);
    assert_eq!(
        etat(m.id),
        EtatDemande::Acceptee,
        "la réponse l'emporte sur le retrait"
    );
    let au_cloud: String = sqlx::query_scalar("SELECT statut FROM absence WHERE id = $1")
        .bind(absence)
        .fetch_one(cloud)
        .await
        .expect("absence");
    assert_eq!(au_cloud, "justifiee");
    sync(&pool).await;
    let retiree: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT retiree_le FROM demande_portail WHERE id = $1")
            .bind(m.id.0)
            .fetch_one(&pool)
            .await
            .expect("demande");
    assert!(retiree.is_some(), "le retrait est descendu");
    assert!(
        demandes_recues(&pool, ctx, false)
            .await
            .expect("reçues")
            .is_empty()
    );
    l.cloud.fermer().await;
}

/// P4b : la synchronisation fait naître le message automatique de l'absence, qui monte dans
/// la boîte de la mère au cloud ; l'absence décochée, il en sort au tour suivant.
#[sqlx::test(migrations = false)]
async fn l_absence_arrive_dans_la_boite_a_la_synchronisation(pool: PgPool) {
    use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
    use coeur::messages::boites::boite_portail;
    use coeur::messages::reglages::{FicheModele, creer_modele};
    use coeur::messages::regles::{ReglageNotification, regler_notification};
    use domaine::enums::{
        Canal, DemiJournee, DestinatairesRegle, Evenement, Regroupement, TypeAbsence,
    };
    use time::macros::datetime;
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ctx = &l.m.ctx;
    let bah = l.m.eleves[0];
    let mere = compte_au_cloud(cloud, "622000402").await;
    let qr = comptes::code_de_liaison(cloud, mere)
        .await
        .expect("code")
        .qr;
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("tutelle");
    sync(&pool).await;
    rattacher_compte(&pool, ctx, &demande(FicheCompte::Tuteur(TuteurId(t)), &qr))
        .await
        .expect("rattacher");
    let (objet, texte) = Evenement::Absence.texte_propose();
    let modele = creer_modele(
        &pool,
        ctx,
        &FicheModele {
            nom: "Absence".into(),
            evenement: Some(Evenement::Absence),
            canal: Canal::Portail,
            objet: Some(objet.into()),
            contenu: texte.into(),
            actif: true,
        },
    )
    .await
    .expect("modèle");
    regler_notification(
        &pool,
        ctx,
        &ReglageNotification {
            annee: l.m.annee,
            evenement: Evenement::Absence,
            destinataires: DestinatairesRegle::ContactPrincipal,
            canaux_externes: Vec::new(),
            forme_externe: None,
            regroupement: Regroupement::Immediat,
            heure_envoi: None,
            validite_heures: None,
            actif: true,
            modeles: vec![modele],
        },
    )
    .await
    .expect("règle");
    sync(&pool).await;
    sync(&pool).await;

    let appel = |manquants: Vec<LigneAppel>| DemandeAppel {
        classe: l.m.cm2a,
        demi_journee: DemiJournee::Matin,
        attribution: None,
        moment: None,
        manquants,
    };
    let quand = Quand::Appareil {
        fait_le: datetime!(2026-11-02 08:00 UTC),
        ecart_secondes: None,
    };
    faire_l_appel(
        &pool,
        ctx,
        quand,
        &appel(vec![LigneAppel {
            inscription: bah,
            genre: TypeAbsence::Absence,
            minutes_retard: None,
            heure_depart: None,
            commentaire: None,
        }]),
    )
    .await
    .expect("appel");
    assert!(
        boite_portail(cloud, mere)
            .await
            .expect("boîte")
            .messages
            .is_empty()
    );
    sync(&pool).await;
    let boite = boite_portail(cloud, mere).await.expect("boîte");
    assert_eq!((boite.non_lus, boite.messages.len()), (1, 1));
    assert!(
        boite.messages[0]
            .contenu
            .starts_with("Absence de Aïssatou le 02/11/2026"),
        "{}",
        boite.messages[0].contenu
    );
    sync(&pool).await;
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM message").await,
        1,
        "dit une fois"
    );

    faire_l_appel(&pool, ctx, quand, &appel(Vec::new()))
        .await
        .expect("correction");
    sync(&pool).await;
    assert!(
        boite_portail(cloud, mere)
            .await
            .expect("boîte")
            .messages
            .is_empty()
    );
    l.cloud.fermer().await;
}

/// P5 : le message monte, le cloud l'expédie et débite le crédit ; la ligne d'envoi et le
/// crédit descendent ; l'école voit le sort du message et le clôt, et la clôture remonte.
#[sqlx::test(migrations = false)]
async fn le_sms_part_du_cloud_et_son_sort_redescend(pool: PgPool) {
    use coeur::messages::ecriture::{NouveauMessage, ecrire_message};
    use coeur::messages::envois::{crediter, credits, expedier, suivi_envois};
    use coeur::messages::reglages::{ReglageCanal, regler_canal};
    use domaine::enums::{CanalExterne, ModeCanal, PublicMessage, StatutEnvoi, TypeMouvement};
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ctx = &l.m.ctx;
    regler_canal(
        &pool,
        ctx,
        &ReglageCanal {
            canal: CanalExterne::Sms,
            mode: ModeCanal::Plateforme,
            nom_expediteur: Some("GS KALOUM".into()),
            actif: true,
        },
    )
    .await
    .expect("sms");
    executer(
        &pool,
        "UPDATE tuteur SET telephone = '+224622000111' WHERE nom = 'Bah'",
    )
    .await;
    let message = ecrire_message(
        &pool,
        ctx,
        &NouveauMessage {
            annee: l.m.annee,
            public: PublicMessage::TuteursEleve,
            inscription: Some(l.m.eleves[0]),
            classe: None,
            niveau: None,
            cycle: None,
            objet: Some("Réunion".into()),
            contenu: "Réunion des parents samedi à 9 h.".into(),
            canaux_externes: vec![CanalExterne::Sms],
            forme_externe: None,
            contact_principal_seulement: false,
        },
    )
    .await
    .expect("message")
    .id
    .expect("écrit");
    sync(&pool).await;
    crediter(
        cloud,
        ctx.ecole_id,
        CanalExterne::Sms,
        TypeMouvement::Achat,
        20,
        Some(6_000),
        None,
    )
    .await
    .expect("achat");
    let demain = (time::OffsetDateTime::now_utc().date() + time::Duration::days(1))
        .with_time(time::macros::time!(12:00))
        .assume_utc();
    let r = expedier(cloud, &synchro::portail::fournisseur_simule(), demain)
        .await
        .expect("expédition");
    assert_eq!((r.envoyes, r.unites), (1, 1));

    sync(&pool).await;
    let suivi = suivi_envois(&pool, ctx, message).await.expect("suivi");
    assert_eq!(suivi[0].essais[0].statut, StatutEnvoi::Envoye);
    let c = credits(&pool, ctx).await.expect("crédits");
    assert_eq!(c[0].solde, Some(19));
    // La clôture se fait à la synchronisation suivante, et remonte.
    sync(&pool).await;
    let statut: String = sqlx::query_scalar("SELECT statut FROM message WHERE id = $1")
        .bind(message.0)
        .fetch_one(cloud)
        .await
        .expect("au cloud");
    assert_eq!(statut, "traite");
    l.cloud.fermer().await;
}

/// Le compte au cloud, et combien de conflits la réception y a laissés pour des comptes.
async fn au_cloud(cloud: &PgPool, u: Uuid) -> (String, i64) {
    let nom: String = sqlx::query_scalar("SELECT prenom FROM utilisateur WHERE id = $1")
        .bind(u)
        .fetch_one(cloud)
        .await
        .expect("compte au cloud");
    let traces = compter(
        cloud,
        "SELECT count(*) FROM conflit_sync WHERE table_nom = 'utilisateur'",
    )
    .await;
    (nom, traces)
}

/// Ce que l'école envoie d'un compte, posé tel quel devant le cloud.
async fn copie_du_compte(pool: &PgPool, ecole: EcoleId, u: Uuid) -> synchro::Paquet {
    let mut p = synchro::preparer_paquet(pool, ecole.0, synchro::Sens::Montant, 0, 100_000)
        .await
        .expect("paquet");
    p.lignes.retain(|l| l.table == "utilisateur" && l.id == u);
    assert_eq!(p.lignes.len(), 1, "l'école envoie ce compte");
    p
}

/// B52 (D-113), T19 de la référence : le compte qu'une école ouvre a deux mains. La famille
/// choisit son mot de passe au cloud ; l'école, qui n'en sait rien, garde le vieux code dans sa
/// copie. Un nom corrigé ou un vieux fichier renvoyé ne rend pas ce code valable et n'efface pas
/// le mot de passe ; un code neuf remis par l'école l'emporte, et ferme les téléphones.
#[sqlx::test(migrations = false)]
async fn le_code_remis_par_l_ecole_et_le_mot_de_passe_de_la_famille(pool: PgPool) {
    use coeur::portail::session::{ouvrir_session as se_connecter, reconnaitre};
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ecole = l.m.ctx.ecole_id;
    let t = tuteur(&pool, &l.m.ctx, "Oumou").await;
    let f = FicheCompte::Tuteur(t);
    let remis = rattachement::ouvrir_compte(&pool, &l.m.ctx, f, true)
        .await
        .expect("ouvrir");
    let u = compte_du_tuteur(&pool, t).await.expect("compte");
    sync(&pool).await;
    let vieille = copie_du_compte(&pool, ecole, u).await;
    comptes::activer_compte_portail(cloud, &remis.identifiant, &remis.code, "motdepasse1")
        .await
        .expect("activer");
    let session = se_connecter(cloud, None, &remis.identifiant, "motdepasse1", false)
        .await
        .expect("session");

    // La vieille copie revient (clé USB, lot renvoyé) : rien ne bouge.
    let r = synchro::appliquer(cloud, synchro::Partenaire::Ecole(ecole), &vieille)
        .await
        .expect("vieille copie");
    assert_eq!((r.ignorees, r.refus.len()), (1, 0), "{r:?}");
    comptes::se_connecter_portail(cloud, &remis.identifiant, "motdepasse1")
        .await
        .expect("le mot de passe tient");

    // L'école corrige le prénom : il passe, le mot de passe tient, l'ancien code reste mort.
    // Plusieurs fois : le numéro de version de l'école rattrape celui du cloud.
    for prenom in ["Oumou Hawa", "Oumou H.", "Oumou Awa"] {
        executer(
            &pool,
            &format!("UPDATE utilisateur SET prenom = '{prenom}' WHERE id = '{u}'"),
        )
        .await;
        sync(&pool).await;
        assert_eq!(au_cloud(cloud, u).await, (prenom.to_owned(), 0));
        comptes::se_connecter_portail(cloud, &remis.identifiant, "motdepasse1")
            .await
            .expect("le mot de passe tient");
        assert_eq!(
            code(
                comptes::activer_compte_portail(
                    cloud,
                    &remis.identifiant,
                    &remis.code,
                    "volé-par-un-autre"
                )
                .await
            ),
            "AUCUN_COMPTE_A_ACTIVER"
        );
        reconnaitre(cloud, &session.jeton)
            .await
            .expect("le téléphone reste connecté");
    }

    // Le papier est perdu : un code neuf. L'ancien mot de passe meurt, les téléphones se ferment.
    let neuf = rattachement::remettre_un_code(&pool, &l.m.ctx, f, true)
        .await
        .expect("nouveau code");
    assert_eq!(neuf.identifiant, remis.identifiant);
    sync(&pool).await;
    assert_eq!(au_cloud(cloud, u).await.1, 0, "aucun conflit à trancher");
    assert!(
        comptes::se_connecter_portail(cloud, &remis.identifiant, "motdepasse1")
            .await
            .is_err()
    );
    assert_eq!(
        code(reconnaitre(cloud, &session.jeton).await),
        "SESSION_EXPIREE"
    );
    assert_eq!(
        code(
            comptes::activer_compte_portail(cloud, &remis.identifiant, &remis.code, "motdepasse2")
                .await
        ),
        "CODE_ACTIVATION_INCORRECT"
    );
    // Le vieux fichier revient avant même que la famille active : le code neuf reste.
    let r = synchro::appliquer(cloud, synchro::Partenaire::Ecole(ecole), &vieille)
        .await
        .expect("vieille copie");
    assert!(r.refus.is_empty(), "{r:?}");
    comptes::activer_compte_portail(cloud, &remis.identifiant, &neuf.code, "motdepasse2")
        .await
        .expect("le code neuf ouvre");
    // Et après : le mot de passe tient encore.
    synchro::appliquer(cloud, synchro::Partenaire::Ecole(ecole), &vieille)
        .await
        .expect("vieille copie");
    comptes::se_connecter_portail(cloud, &remis.identifiant, "motdepasse2")
        .await
        .expect("le nouveau mot de passe tient");
    assert_eq!(au_cloud(cloud, u).await.1, 0);

    // Deux papiers de suite, sans que la famille ait rien activé : seul le second vaut, même
    // quand la copie qui porte le premier revient.
    let t = tuteur(&pool, &l.m.ctx, "Binta").await;
    let f = FicheCompte::Tuteur(t);
    let premier = rattachement::ouvrir_compte(&pool, &l.m.ctx, f, true)
        .await
        .expect("ouvrir");
    let u = compte_du_tuteur(&pool, t).await.expect("compte");
    sync(&pool).await;
    let vieille = copie_du_compte(&pool, ecole, u).await;
    let second = rattachement::remettre_un_code(&pool, &l.m.ctx, f, true)
        .await
        .expect("nouveau code");
    sync(&pool).await;
    synchro::appliquer(cloud, synchro::Partenaire::Ecole(ecole), &vieille)
        .await
        .expect("vieille copie");
    assert_eq!(
        code(
            comptes::activer_compte_portail(
                cloud,
                &premier.identifiant,
                &premier.code,
                "motdepasse1"
            )
            .await
        ),
        "CODE_ACTIVATION_INCORRECT"
    );
    comptes::activer_compte_portail(cloud, &second.identifiant, &second.code, "motdepasse1")
        .await
        .expect("le second code ouvre");
    l.cloud.fermer().await;
}

/// B52 (D-113) : ce qu'une école ne commande pas au cloud. Un contact vérifié met le compte aux
/// mains de la personne seule ; un compte qui ouvre aussi une autre école ne reçoit pas de code
/// d'ici ; une école qui n'a pas ouvert le compte n'y touche pas.
#[sqlx::test(migrations = false)]
async fn une_ecole_ne_prend_pas_la_main_sur_un_compte(pool: PgPool) {
    let l = lier(&pool).await;
    let cloud = &l.cloud.pool;
    let ecole = l.m.ctx.ecole_id;
    let ouvrir = async |prenom: &str| {
        let t = tuteur(&pool, &l.m.ctx, prenom).await;
        let f = FicheCompte::Tuteur(t);
        let remis = rattachement::ouvrir_compte(&pool, &l.m.ctx, f, true)
            .await
            .expect("ouvrir");
        let u = compte_du_tuteur(&pool, t).await.expect("compte");
        (f, remis, u)
    };
    let (verifie, a, ua) = ouvrir("Aïcha").await;
    let (ailleurs, b, ub) = ouvrir("Binta").await;
    sync(&pool).await;
    for r in [&a, &b] {
        comptes::activer_compte_portail(cloud, &r.identifiant, &r.code, "motdepasse1")
            .await
            .expect("activer");
    }
    // La première a vérifié son téléphone en ligne ; l'école ne le sait pas encore.
    executer(cloud, &format!("UPDATE utilisateur SET telephone = '+224622000801', telephone_verifie = true WHERE id = '{ua}'")).await;
    // La seconde enseigne maintenant dans une autre école.
    executer(cloud, "INSERT INTO ecole SELECT (jsonb_populate_record(e, jsonb_build_object('id', gen_random_uuid(), 'nom', 'École voisine', 'code_officiel', NULL))).* FROM ecole e LIMIT 1").await;
    executer(
        cloud,
        &format!(
            "INSERT INTO affectation (id, utilisateur_id, ecole_id, role_id, date_debut)
             SELECT gen_random_uuid(), '{ub}', (SELECT id FROM ecole WHERE nom = 'École voisine'),
                    (SELECT id FROM role WHERE code = 'enseignant' LIMIT 1), current_date"
        ),
    )
    .await;
    for f in [verifie, ailleurs] {
        rattachement::remettre_un_code(&pool, &l.m.ctx, f, true)
            .await
            .expect("l'école ne sait rien");
    }
    let client = ClientCloud::de_la_liaison(&pool).await.expect("client");
    let (montee, _) = client.synchroniser(&pool).await.expect("synchro");
    let refus: Vec<_> = montee
        .rapport
        .refus
        .iter()
        .map(|r| (r.table.as_str(), r.id))
        .collect();
    assert_eq!(refus, [("utilisateur", ub)]);
    for r in [&a, &b] {
        comptes::se_connecter_portail(cloud, &r.identifiant, "motdepasse1")
            .await
            .expect("le mot de passe de la personne tient");
    }

    // Une école qui n'a pas ouvert ce compte : refusée.
    let (_, c, uc) = ouvrir("Coumba").await;
    client.monter(&pool, 1000).await.expect("monter");
    let voisine = EcoleId(
        sqlx::query_scalar("SELECT id FROM ecole WHERE nom = 'École voisine'")
            .fetch_one(cloud)
            .await
            .expect("voisine"),
    );
    let mut p = copie_du_compte(&pool, ecole, uc).await;
    p.emetteur = voisine.0;
    p.depuis = 0;
    p.lignes[0].version += 5;
    p.lignes[0].colonnes["version"] = p.lignes[0].version.into();
    p.lignes[0].colonnes["code_activation_hash"] = "un autre code".into();
    let r = synchro::appliquer(cloud, synchro::Partenaire::Ecole(voisine), &p)
        .await
        .expect("paquet");
    assert_eq!((r.refus.len(), r.remplacees), (1, 0), "{r:?}");
    comptes::activer_compte_portail(cloud, &c.identifiant, &c.code, "motdepasse1")
        .await
        .expect("le code de son école marche");
    l.cloud.fermer().await;
}
