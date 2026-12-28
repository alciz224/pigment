//! B38 (D-097) : « Postes et téléphones » — inscrire, relier avec un code court, renommer,
//! retirer, et trancher les notes d'un téléphone changées entre-temps ici.

#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::accueil::aujourdhui;
use coeur::contexte::Contexte;
use coeur::evaluation::notes::LigneNote;
use sqlx::PgPool;
use synchro::appareil::{AppareilInscrit, Horloge, ouvrir_session, reconnaitre_session};
use synchro::geste::{Action, Choix, Geste, Statut, recevoir_gestes};
use synchro::postes::{
    CodeDonne, EcranAppareils, Genre, LigneAppareil, ecran, inscrire, nouveau_code, relier,
    renommer, retirer, trancher,
};
use time::macros::date;
use time::{Duration, OffsetDateTime};

use commun::notes::{self, Monde};
use commun::{MOT_DE_PASSE, compter, executer, membre};

const DIRECTEUR: &str = "622000111";
const PROF: &str = "622000555";

fn code<T: std::fmt::Debug>(r: Result<T, coeur::Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

fn ligne<'a>(e: &'a EcranAppareils, nom: &str) -> &'a LigneAppareil {
    e.lignes.iter().find(|l| l.nom == nom).expect("ligne")
}

fn remis(e: &EcranAppareils) -> (String, String) {
    let r = e.remise.as_ref().expect("remise");
    (r.appareil.clone(), r.code.clone())
}

fn etat<'a>(e: &'a EcranAppareils, nom: &str) -> Option<&'a str> {
    ligne(e, nom).etat.as_ref().map(|p| p.texte.as_str())
}

async fn connecter(
    pool: &PgPool,
    a: &AppareilInscrit,
    qui: &str,
) -> Result<Contexte, coeur::Erreur> {
    let maintenant = OffsetDateTime::now_utc();
    let s = ouvrir_session(pool, &a.cle, qui, MOT_DE_PASSE, maintenant).await?;
    Ok(reconnaitre_session(pool, &s.jeton, maintenant).await?.0)
}

/// Du nom choisi à l'écran jusqu'à la personne connectée ; le code court ne sert qu'une fois,
/// et la clé n'est jamais montrée.
#[sqlx::test(migrations = false)]
async fn inscrire_puis_relier(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let e = inscrire(&pool, &m.ctx, Genre::Telephone, "Téléphone de M. Barry")
        .await
        .expect("inscrire");
    let (t, court) = remis(&e);
    assert_eq!((t.as_str(), court.len()), ("T01", 9));
    assert_eq!(etat(&e, "Téléphone de M. Barry"), Some("À relier"));
    assert!(ligne(&e, "Téléphone de M. Barry").note.is_some());
    let donne = |e: &EcranAppareils| ligne(e, "Téléphone de M. Barry").code_donne;
    assert_eq!(donne(&e), Some(CodeDonne::EnAttente));
    // Relu, l'écran ne redonne pas le code ; et rien de technique n'y paraît.
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert!(e.remise.is_none());
    let texte = serde_json::to_string(&e).expect("json");
    assert!(!texte.contains(&m.ctx.ecole_id.0.to_string()) && !texte.contains("ecole_id"));

    assert_eq!(
        code(relier(&pool, "ABCD EFGH").await),
        "CODE_APPAREIL_INCONNU"
    );
    // Recopié en minuscules, avec un tiret : il convient.
    let a = relier(&pool, &court.to_lowercase().replace(' ', "-"))
        .await
        .expect("relier");
    assert_eq!((a.code.as_str(), a.ecole), ("T01", m.ctx.ecole_id));
    assert_eq!(code(relier(&pool, &court).await), "CODE_APPAREIL_INCONNU");
    let prof = connecter(&pool, &a, PROF).await.expect("connexion");
    assert_eq!(prof.utilisateur_id, m.prof.utilisateur_id);
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert_eq!(etat(&e, "Téléphone de M. Barry"), None);
    assert_eq!(donne(&e), Some(CodeDonne::Servi));
    let usage = &ligne(&e, "Téléphone de M. Barry").usage;
    assert!(usage.contains("aujourd'hui à"), "{usage}");

    // Un nouveau code ne coupe rien tant qu'il n'a pas servi ; ensuite, l'ancienne clé est morte.
    let e = nouveau_code(&pool, &m.ctx, "T01").await.expect("code");
    let (_, second) = remis(&e);
    connecter(&pool, &a, PROF).await.expect("toujours relié");
    let e = nouveau_code(&pool, &m.ctx, "T01").await.expect("code");
    assert_eq!(
        code(relier(&pool, &second).await),
        "CODE_APPAREIL_INCONNU",
        "le code suivant remplace le précédent"
    );
    let b = relier(&pool, &remis(&e).1).await.expect("relier");
    assert_eq!(
        code(connecter(&pool, &a, PROF).await),
        "CLE_APPAREIL_INCONNUE"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM session_appareil WHERE fermee_le IS NULL"
        )
        .await,
        0
    );
    connecter(&pool, &b, PROF).await.expect("nouvelle clé");

    // Un code dure trente minutes.
    let e = nouveau_code(&pool, &m.ctx, "T01").await.expect("code");
    assert_eq!(donne(&e), Some(CodeDonne::EnAttente));
    executer(
        &pool,
        "UPDATE code_appareil SET donne_le = now() - interval '31 minutes', expire_le = now() - interval '1 minute'",
    )
    .await;
    assert_eq!(
        code(relier(&pool, &remis(&e).1).await),
        "CODE_APPAREIL_INCONNU"
    );
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    assert_eq!(donne(&e), Some(CodeDonne::Expire));
}

/// Le code d'un appareil se choisit seul, ne ressert jamais, même à deux postes à la fois.
#[sqlx::test(migrations = false)]
async fn les_codes_se_suivent(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let e = inscrire(&pool, &m.ctx, Genre::Poste, "Secrétariat").await;
    assert_eq!(remis(&e.expect("inscrire")).0, "P01");
    let r = inscrire(&pool, &m.ctx, Genre::Poste, " secrétariat ").await;
    assert_eq!(code(r), "APPAREIL_NOM_DEJA_UTILISE");
    retirer(&pool, &m.ctx, "P01").await.expect("retirer");
    let e = inscrire(&pool, &m.ctx, Genre::Poste, "Secrétariat").await;
    assert_eq!(remis(&e.expect("le nom resservi")).0, "P02");
    // Trois postes à la fois, plusieurs fois : chacun son numéro.
    let mut numeros = Vec::new();
    for i in 0..5 {
        let noms = [format!("A{i}"), format!("B{i}"), format!("C{i}")];
        let (a, b, c) = tokio::join!(
            inscrire(&pool, &m.ctx, Genre::Poste, &noms[0]),
            inscrire(&pool, &m.ctx, Genre::Poste, &noms[1]),
            inscrire(&pool, &m.ctx, Genre::Poste, &noms[2])
        );
        numeros.extend([a, b, c].map(|r| remis(&r.expect("inscrire")).0));
    }
    numeros.sort();
    let attendus: Vec<_> = (3..18).map(|n| format!("P{n:02}")).collect();
    assert_eq!(numeros, attendus);
    assert_eq!(
        code(inscrire(&pool, &m.ctx, Genre::Poste, "  ").await),
        code(inscrire(&pool, &m.ctx, Genre::Telephone, "").await)
    );
}

/// Un code échangé deux fois au même moment ne donne qu'une clé.
#[sqlx::test(migrations = false)]
async fn un_code_ne_donne_qu_une_cle(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    inscrire(&pool, &m.ctx, Genre::Poste, "Caisse")
        .await
        .expect("inscrire");
    for _ in 0..2 {
        let e = nouveau_code(&pool, &m.ctx, "P01").await.expect("code");
        let c = remis(&e).1;
        // Une main retient le code : les deux demandes attendent ensemble, puis partent.
        let mut main = pool.begin().await.expect("tx");
        sqlx::query("SELECT 1 FROM code_appareil FOR UPDATE")
            .execute(&mut *main)
            .await
            .expect("retenir");
        let (a, b, ()) = tokio::join!(relier(&pool, &c), relier(&pool, &c), async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            main.commit().await.expect("lâcher");
        });
        assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|x| **x).count(), 1);
    }
}

/// Retiré, il n'ouvre plus rien et son code non plus ; on ne se coupe pas soi-même.
#[sqlx::test(migrations = false)]
async fn retirer_et_renommer(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let e = inscrire(&pool, &m.ctx, Genre::Poste, "Caisse").await;
    let a = relier(&pool, &remis(&e.expect("inscrire")).1)
        .await
        .expect("relier");
    let sur_poste = connecter(&pool, &a, DIRECTEUR).await.expect("connexion");
    let e = ecran(&pool, &sur_poste).await.expect("écran");
    assert_eq!(etat(&e, "Caisse"), Some("Vous êtes ici"));
    let l = ligne(&e, "Caisse");
    assert!(!l.peut_retirer && !l.peut_relier && l.peut_renommer);
    for r in [
        retirer(&pool, &sur_poste, "P01").await,
        nouveau_code(&pool, &sur_poste, "P01").await,
    ] {
        assert_eq!(code(r), "POSTE_OU_L_ON_EST");
    }

    let e = renommer(&pool, &m.ctx, "P01", "Caisse", "Caisse du bas")
        .await
        .expect("renommer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Il s'appelle maintenant « Caisse du bas ».")
    );
    let r = renommer(&pool, &m.ctx, "P01", "Caisse", "Autre").await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");

    let e = nouveau_code(&pool, &m.ctx, "P01").await.expect("code");
    let en_attente = remis(&e).1;
    let e = retirer(&pool, &m.ctx, "P01").await.expect("retirer");
    assert_eq!(ligne(&e, "Caisse du bas").groupes, ["retires"]);
    assert_eq!(
        code(connecter(&pool, &a, DIRECTEUR).await),
        "APPAREIL_NON_AUTORISE"
    );
    assert_eq!(
        code(relier(&pool, &en_attente).await),
        "CODE_APPAREIL_INCONNU"
    );
    for r in [
        retirer(&pool, &m.ctx, "P01").await,
        nouveau_code(&pool, &m.ctx, "P01").await,
        renommer(&pool, &m.ctx, "P01", "Caisse du bas", "X").await,
    ] {
        assert_eq!(code(r), "APPAREIL_DEJA_REVOQUE");
    }
    // Le serveur ne se retire pas, ne se relie pas.
    let serveur = e.lignes.iter().find(|l| l.genre == "serveur").expect("srv");
    assert!(!serveur.peut_retirer && !serveur.peut_relier);
    assert!(
        nouveau_code(&pool, &sur_serveur(&m), &serveur.code)
            .await
            .is_err()
    );
}

fn sur_serveur(m: &Monde) -> Contexte {
    m.ctx
}

/// L'heure d'un téléphone trop décalée se dit.
#[sqlx::test(migrations = false)]
async fn l_heure_a_regler(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let e = inscrire(&pool, &m.ctx, Genre::Telephone, "Tablette 6e").await;
    let a = relier(&pool, &remis(&e.expect("inscrire")).1)
        .await
        .expect("relier");
    for (minutes, dit) in [(4, false), (-12, true)] {
        let heure = OffsetDateTime::now_utc() + Duration::minutes(minutes);
        ouvrir_session(&pool, &a.cle, PROF, MOT_DE_PASSE, heure)
            .await
            .expect("session");
        let e = ecran(&pool, &m.ctx).await.expect("écran");
        assert_eq!(etat(&e, "Tablette 6e") == Some("Heure à régler"), dit);
        if dit {
            let n = ligne(&e, "Tablette 6e").note.clone().expect("note");
            assert!(n.contains("retard de 12 minutes"), "{n}");
        }
    }
}

/// Chacun selon ses droits : l'administrateur gère sans trancher (D80), l'enseignant n'entre pas.
#[sqlx::test(migrations = false)]
async fn chacun_selon_ses_droits(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    inscrire(&pool, &admin, Genre::Poste, "Caisse")
        .await
        .expect("l'administrateur inscrit");
    let empreinte = "SELECT count(*) FROM code_appareil c JOIN appareil a ON a.id = c.appareil_id
                      WHERE a.nom = 'Caisse' AND a.actif AND c.donne_le = a.created_at";
    assert_eq!(compter(&pool, empreinte).await, 1);
    for r in [
        ecran(&pool, &m.prof).await,
        inscrire(&pool, &m.prof, Genre::Poste, "X").await,
        nouveau_code(&pool, &m.prof, "P01").await,
        renommer(&pool, &m.prof, "P01", "Caisse", "X").await,
        retirer(&pool, &m.prof, "P01").await,
    ] {
        assert_eq!(code(r), "INTERDIT");
    }
    // Refusé, et rien n'a bougé : ni le nom, ni le code donné, ni l'état.
    assert_eq!(compter(&pool, empreinte).await, 1);
    // Consulter les désaccords sans gérer les appareils : on ne voit pas la liste.
    let p = "SELECT id FROM permission WHERE code = 'appareil.gerer'";
    executer(
        &pool,
        &format!("UPDATE role_permission SET deleted_at = now() WHERE permission_id = ({p})"),
    )
    .await;
    let e = ecran(&pool, &admin).await.expect("écran");
    assert!(!e.peut_gerer && e.lignes.is_empty() && e.vide.is_some());
}

/// Le prof saisit 16 sur son téléphone, hors réseau, pendant que la direction met 12 ici.
async fn conflit(pool: &PgPool, m: &Monde, tel: &Contexte) -> domaine::id::EvaluationId {
    let ev = notes::evaluation(pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 12)).await;
    notes::noter(pool, &m.ctx, ev, &[notes::notee(m.eleves[0], "12")]).await;
    let g = Geste {
        cle: commun::id(),
        fait_le: OffsetDateTime::now_utc(),
        action: Action::SaisirNotes {
            evaluation: ev,
            lignes: vec![LigneNote {
                version: None,
                ..notes::notee(m.eleves[0], "16,5")
            }],
        },
    };
    let h = Horloge {
        ecart_secondes: 0,
        a_regler: false,
    };
    let acc = recevoir_gestes(pool, tel, h, &[g]).await.expect("geste");
    assert_eq!(acc[0].statut, Statut::Conflit, "{acc:?}");
    ev
}

/// Les deux valeurs côte à côte, celle d'ici relue ; on n'écrase pas ce qu'on n'a pas vu.
#[sqlx::test(migrations = false)]
async fn trancher_ce_qu_on_a_vu(pool: PgPool) {
    let m = notes::preparer(&pool).await;
    let e = inscrire(&pool, &m.ctx, Genre::Telephone, "Tél. prof").await;
    let a = relier(&pool, &remis(&e.expect("inscrire")).1)
        .await
        .expect("relier");
    let tel = connecter(&pool, &a, PROF).await.expect("connexion");
    let ev = conflit(&pool, &m, &tel).await;
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;

    let auj = OffsetDateTime::now_utc().date();
    let c = aujourdhui(&pool, &m.ctx, auj).await.expect("accueil");
    let c = c
        .cartes
        .iter()
        .find(|c| c.code == "saisies")
        .expect("carte");
    assert_eq!((c.nombre, c.ecran), (1, "reglages.appareils"));

    let e = ecran(&pool, &m.ctx).await.expect("écran");
    let s = &e.conflits[0];
    assert!(s.peut_trancher && s.titre.contains("CM2 A"), "{s:?}");
    assert_eq!(
        (s.notes[0].telephone.as_str(), s.notes[0].ici.as_str()),
        ("16,5", "12")
    );
    // L'administrateur voit, sans choisir ; l'auteur non plus.
    let vue = ecran(&pool, &admin).await.expect("écran");
    assert!(!vue.conflits[0].peut_trancher && vue.conflits[0].pourquoi.is_some());
    let r = trancher(&pool, &admin, s.saisie, Choix::AppliquerAppareil, &s.vu).await;
    assert_eq!(code(r), "INTERDIT");

    // La note d'ici change encore pendant qu'on regarde : on relit d'abord.
    executer(
        &pool,
        &format!(
            "UPDATE note SET valeur = 13 WHERE evaluation_id = '{}'",
            ev.0
        ),
    )
    .await;
    let r = trancher(&pool, &m.ctx, s.saisie, Choix::AppliquerAppareil, &s.vu).await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
    let e = ecran(&pool, &m.ctx).await.expect("écran");
    let s = &e.conflits[0];
    assert_eq!(s.notes[0].ici, "13");
    let e = trancher(&pool, &m.ctx, s.saisie, Choix::AppliquerAppareil, &s.vu)
        .await
        .expect("trancher");
    assert_eq!(
        e.fait.as_deref(),
        Some("Les notes du téléphone sont prises.")
    );
    assert!(e.conflits.is_empty());
    let q = format!(
        "SELECT count(*) FROM note WHERE evaluation_id = '{}' AND valeur = 16.5",
        ev.0
    );
    assert_eq!(compter(&pool, &q).await, 1);
}
