//! Phase 10, B52 (D-113) : l'écran « Comptes des parents » — relier un compte par son code, en
//! ouvrir un en secours, remettre un nouveau code, le compte d'un parent qui travaille à l'école,
//! la réponse du cloud, et ce que chaque rôle peut y faire. Le cloud répond ici sur la même base.

mod commun;

use coeur::accueil::aujourdhui;
use coeur::contexte::Contexte;
use coeur::portail::rattachement::{DemandeRattachement, FicheCompte, appliquer_confirmations};
use coeur::vues::comptes_parents::{
    self as cp, Cote, EcranComptes, GroupeCompte, LigneCompte, VueComptes, ecran_comptes,
};
use commun::notes::{Monde, code, preparer};
use commun::{compter, executer, membre};
use domaine::id::{EleveId, InscriptionId, TuteurId, UtilisateurId};
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::date;
use uuid::Uuid;

fn maintenant() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

async fn uuid(pool: &PgPool, sql: &str) -> Uuid {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql} : {e}"))
}

async fn mere(pool: &PgPool, i: InscriptionId) -> TuteurId {
    TuteurId(
        uuid(
            pool,
            &format!(
                "SELECT tuteur_id FROM tutelle WHERE inscription_id = '{}'",
                i.0
            ),
        )
        .await,
    )
}

async fn eleve_de(pool: &PgPool, i: InscriptionId) -> EleveId {
    EleveId(
        uuid(
            pool,
            &format!("SELECT eleve_id FROM inscription WHERE id = '{}'", i.0),
        )
        .await,
    )
}

async fn ecran(pool: &PgPool, ctx: &Contexte, vue: VueComptes) -> EcranComptes {
    ecran_comptes(pool, ctx, &vue).await.expect("écran")
}

/// Titre et nombre de chaque carte.
fn cartes(e: &EcranComptes) -> Vec<String> {
    e.cartes
        .iter()
        .map(|c| format!("{} {}", c.titre, c.nombre))
        .collect()
}

fn noms(e: &EcranComptes) -> Vec<&str> {
    e.lignes.iter().map(|l| l.nom_affiche.as_str()).collect()
}

fn ouverte(e: &EcranComptes) -> &LigneCompte {
    e.ouverte.as_ref().expect("fiche ouverte")
}

fn etat(e: &EcranComptes) -> (&str, &str) {
    let p = &ouverte(e).etat;
    (p.texte.as_str(), p.ton)
}

/// Le cloud répond à la demande en attente de cette fiche.
async fn le_cloud_repond(pool: &PgPool, m: &Monde, t: TuteurId, compte: Option<Uuid>, motif: &str) {
    let (resultat, u, motif) = match compte {
        Some(u) => ("confirme", format!("'{u}'"), "NULL".to_owned()),
        None => ("rejete", "NULL".into(), format!("'{motif}'")),
    };
    executer(
        pool,
        &format!(
            "INSERT INTO confirmation_rattachement (id, ecole_id, rattachement_compte_id, utilisateur_id, resultat, motif)
             SELECT gen_random_uuid(), '{}', id, {u}, '{resultat}', {motif}
               FROM rattachement_compte WHERE tuteur_id = '{}' AND statut = 'en_attente'",
            m.ctx.ecole_id.0, t.0
        ),
    )
    .await;
    assert_eq!(appliquer_confirmations(pool).await.expect("appliquer"), 1);
}

fn par_code(t: TuteurId, c: &str) -> DemandeRattachement {
    DemandeRattachement {
        fiche: FicheCompte::Tuteur(t),
        code: c.into(),
        identite_verifiee: true,
    }
}

/// D84 en secours : l'école ouvre le compte, remet un code montré une seule fois, puis en remet
/// un autre ; le compte détaché se reprend au lieu d'en ouvrir un second. D75 : sans accès pour
/// l'enfant, le compte ne montre rien, et l'écran le dit.
#[sqlx::test(migrations = false)]
async fn ouvrir_un_compte_puis_un_nouveau_code(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let t = mere(&pool, bah).await;
    let f = FicheCompte::Tuteur(t);
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = '+224622000211' WHERE id = '{}'",
            t.0
        ),
    )
    .await;
    executer(&pool, "UPDATE tutelle SET acces_portail = false").await;
    let v = VueComptes::default();

    let e = ecran(&pool, &m.ctx, v.clone()).await;
    assert_eq!(e.resume, "2026-2027 · aucun parent n'a encore de compte");
    assert_eq!(
        cartes(&e),
        [
            "Parents 3",
            "Avec un compte 0",
            "Sans compte 3",
            "En attente 0",
            "À recommencer 0"
        ]
    );
    assert_eq!(
        noms(&e),
        ["BAH Mariama", "CAMARA Mariama", "DIALLO Mariama"]
    );
    assert_eq!(e.lignes[0].detail, "622 00 02 11");
    assert_eq!(e.lignes[1].detail, "Pas de téléphone");
    assert_eq!(
        e.lignes[0].enfants_texte.as_deref(),
        Some("BAH Aïssatou (CM2 A)")
    );
    assert_eq!(
        e.lignes[0].enfants[0].detail,
        "CM2 A · mère, contact principal"
    );
    assert!(e.lignes[0].relier && !e.lignes[0].nouveau_code);
    // L'école n'est pas reliée : on le dit, sans rien empêcher.
    assert_eq!(
        e.hors_ligne.as_ref().map(|h| h.ecran),
        Some("reglages.synchro")
    );

    // Sans avoir vu la personne : refusé, rien d'écrit.
    let comptes = compter(&pool, "SELECT count(*) FROM utilisateur").await;
    assert_eq!(
        code(cp::ouvrir(&pool, &m.ctx, &v, f, false, maintenant()).await),
        "IDENTITE_A_VERIFIER"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM utilisateur").await,
        comptes
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM rattachement_compte").await,
        0
    );

    let e = cp::ouvrir(&pool, &m.ctx, &v, f, true, maintenant())
        .await
        .expect("ouvrir");
    assert_eq!(e.fait.as_deref(), Some("Compte ouvert pour BAH Mariama."));
    assert_eq!(etat(&e), ("Compte relié", "bon"));
    let r = e.remise.as_ref().expect("remise");
    let chiffres = m.ctx.ecole_id.0.as_u128() % 10_000;
    assert_eq!(r.identifiant, format!("kaloum{chiffres:04}-622000211"));
    assert_eq!(r.papier.ecole, "Groupe scolaire Kaloum");
    assert_eq!(r.papier.pour, None, "aucun enfant ouvert");
    assert_eq!(r.papier.portail, None, "pas encore d'adresse");
    assert_eq!(r.papier.etapes[0], "Ouvrir le portail des parents.");
    assert!(
        r.papier
            .remis
            .ends_with("Le portail n'est pas encore ouvert : l'école préviendra."),
        "le papier parle à la famille : {}",
        r.papier.remis
    );
    assert!(
        r.phrase.contains("quand l'école sera reliée au cloud"),
        "{}",
        r.phrase
    );
    let l = ouverte(&e);
    assert_eq!(
        l.attention.as_deref(),
        Some("Son compte ne lui montre encore aucun enfant.")
    );
    assert!(l.nouveau_code && !l.relier);
    assert_eq!(l.savoir[0], format!("Se connecte avec : {}", r.identifiant));
    assert!(l.savoir[1].starts_with("Ouvert par l'école le "), "{l:?}");
    assert_eq!(
        l.savoir[2],
        "Il marchera en ligne quand l'école sera reliée au cloud."
    );
    assert_eq!(e.resume, "2026-2027 · 1 parent sur 3 a un compte");
    // Relu : le code n'est plus montré.
    let relu = ecran(
        &pool,
        &m.ctx,
        VueComptes {
            fiche: Some(f),
            ..v.clone()
        },
    )
    .await;
    assert_eq!(relu.remise, None);
    let secret = r.code.replace([' ', '-'], "");
    let json = serde_json::to_string(&relu).expect("json");
    assert!(!json.contains(&r.code) && !json.contains(&secret));
    // Ouvrir une seconde fois : la fiche a déjà le sien.
    assert_eq!(
        code(cp::ouvrir(&pool, &m.ctx, &v, f, true, maintenant()).await),
        "COMPTE_DEJA_RATTACHE"
    );

    // L'enfant ouvert : le papier le nomme.
    let e = cp::montrer(&pool, &m.ctx, &v, bah, t, true)
        .await
        .expect("montrer");
    assert_eq!(
        e.fait.as_deref(),
        Some("BAH Mariama peut suivre BAH Aïssatou en ligne.")
    );
    assert_eq!(ouverte(&e).attention, None);
    assert!(ouverte(&e).enfants[0].visible);

    // Un nouveau code : l'ancien ne vaut plus rien, un mot de passe choisi non plus.
    let compte = uuid(
        &pool,
        &format!("SELECT utilisateur_id FROM tuteur WHERE id = '{}'", t.0),
    )
    .await;
    executer(
        &pool,
        &format!("UPDATE utilisateur SET mot_de_passe_hash = 'choisi', code_activation_hash = NULL WHERE id = '{compte}'"),
    )
    .await;
    assert_eq!(
        code(cp::nouveau_code(&pool, &m.ctx, &v, f, false, maintenant()).await),
        "IDENTITE_A_VERIFIER"
    );
    let e = cp::nouveau_code(&pool, &m.ctx, &v, f, true, maintenant())
        .await
        .expect("nouveau code");
    let r2 = e.remise.as_ref().expect("remise");
    assert_ne!(r2.code, r.code);
    assert_eq!(r2.identifiant, r.identifiant);
    assert_eq!(
        r2.papier.pour.as_deref(),
        Some("Pour suivre : BAH Aïssatou (CM2 A)")
    );
    assert_eq!(
        compter(
            &pool,
            &format!("SELECT count(*) FROM utilisateur WHERE id = '{compte}' AND mot_de_passe_hash IS NULL AND code_activation_hash IS NOT NULL")
        )
        .await,
        1
    );

    // Détaché puis repris : le même compte, un code neuf.
    let e = cp::detacher(&pool, &m.ctx, &v, f).await.expect("détacher");
    assert_eq!(etat(&e), ("Sans compte", "neutre"));
    let e = cp::ouvrir(&pool, &m.ctx, &v, f, true, maintenant())
        .await
        .expect("reprendre");
    assert_eq!(
        e.remise.as_ref().map(|x| x.identifiant.as_str()),
        Some(r.identifiant.as_str())
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM utilisateur").await,
        comptes + 1
    );
    // L'auteur et l'appareil sont notés.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM rattachement_compte WHERE modifie_par = '{}' AND appareil_id IS NOT NULL",
                m.ctx.utilisateur_id.0
            )
        )
        .await,
        2
    );
}

/// D-114 : reliée au cloud, l'école dit où aller ; le dessin porte l'adresse et le nom, jamais
/// le code.
#[sqlx::test(migrations = false)]
async fn le_papier_dit_ou_aller(pool: PgPool) {
    let m = preparer(&pool).await;
    executer(
        &pool,
        &format!(
            "INSERT INTO liaison_cloud (adresse, cle, liee_par) VALUES ('https://familles.example/', '{}', '{}')",
            "a".repeat(64),
            m.ctx.utilisateur_id.0
        ),
    )
    .await;
    let f = mere(&pool, m.eleves[0]).await;
    let e = cp::ouvrir(
        &pool,
        &m.ctx,
        &VueComptes::default(),
        FicheCompte::Tuteur(f),
        true,
        maintenant(),
    )
    .await
    .expect("ouvrir");
    let r = e.remise.expect("remise");
    let p = r.papier.portail.expect("où aller");
    assert_eq!(p.adresse, "familles.example");
    assert_eq!(
        p.dessin,
        coeur::dessin::dessiner(&format!("https://familles.example/#nom={}", r.identifiant))
    );
    assert!(p.dessin.is_some());
    assert!(
        r.papier.etapes[0].contains("familles.example"),
        "{:?}",
        r.papier.etapes
    );
    assert!(
        r.papier.remis.ends_with("réessayer le lendemain."),
        "{}",
        r.papier.remis
    );
}

/// D77, D84 : la personne montre son code ; la demande attend le cloud, qui confirme ou refuse.
/// Un refus se voit ici et sur « Aujourd'hui », jusqu'à ce qu'on recommence ou qu'on le classe.
#[sqlx::test(migrations = false)]
async fn le_cloud_confirme_ou_refuse(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (
        mere(&pool, m.eleves[0]).await,
        mere(&pool, m.eleves[1]).await,
    );
    executer(
        &pool,
        &format!(
            "INSERT INTO liaison_cloud (adresse, cle, liee_par) VALUES ('https://cloud.example', '{}', '{}')",
            "a".repeat(64),
            m.ctx.utilisateur_id.0
        ),
    )
    .await;
    let v = VueComptes::default();
    let carte = async || {
        aujourdhui(&pool, &m.ctx, date!(2026 - 11 - 02))
            .await
            .expect("accueil")
            .cartes
            .into_iter()
            .find(|c| c.code == "comptes_parents")
            .map(|c| c.phrase)
    };

    // Un code recopié de travers : refusé tout de suite, rien n'attend.
    assert_eq!(
        code(cp::rattacher(&pool, &m.ctx, &v, &par_code(bah, "12")).await),
        "CODE_LIAISON_INVALIDE"
    );
    for t in [bah, camara] {
        let e = cp::rattacher(&pool, &m.ctx, &v, &par_code(t, "ABCD-2345"))
            .await
            .expect("demande");
        assert_eq!(etat(&e), ("En attente", "info"));
        assert!(
            e.fait
                .as_deref()
                .is_some_and(|f| f.starts_with("Demande gardée pour "))
        );
        let l = ouverte(&e);
        assert!(!l.relier && !l.classer && !l.nouveau_code);
        assert_eq!(
            l.detacher.as_ref().map(|d| d.bouton),
            Some("Annuler la demande")
        );
        assert!(l.savoir[0].ends_with("La réponse arrive avec la prochaine synchronisation."));
        assert_eq!(e.hors_ligne, None);
    }
    assert_eq!(carte().await, None);
    let e = ecran(&pool, &m.ctx, v.clone()).await;
    assert_eq!(e.cartes[3].nombre, "2");
    assert_eq!(
        e.cartes[2].nombre, "1",
        "une demande en cours n'est pas à relancer"
    );

    le_cloud_repond(&pool, &m, bah, None, "Code expiré.").await;
    le_cloud_repond(&pool, &m, camara, None, "Code inconnu.").await;
    assert_eq!(
        carte().await.as_deref(),
        Some("2 codes refusés : la famille montre un nouveau code.")
    );
    let refuses = VueComptes {
        groupe: Some(GroupeCompte::ARecommencer),
        fiche: Some(FicheCompte::Tuteur(bah)),
        ..v.clone()
    };
    let e = ecran(&pool, &m.ctx, refuses.clone()).await;
    assert_eq!(noms(&e), ["BAH Mariama", "CAMARA Mariama"]);
    assert_eq!(etat(&e), ("À recommencer", "alerte"));
    assert!(ouverte(&e).savoir[0].ends_with("Code expiré."), "{e:?}");
    assert!(ouverte(&e).relier && ouverte(&e).classer);

    // Classer l'un, recommencer l'autre : la carte tombe à zéro.
    let e = cp::classer(&pool, &m.ctx, &refuses, FicheCompte::Tuteur(camara))
        .await
        .expect("classer");
    assert_eq!(noms(&e), ["BAH Mariama"]);
    assert_eq!(
        etat(&e),
        ("Sans compte", "neutre"),
        "la fenêtre reste ouverte"
    );
    assert_eq!(
        code(cp::classer(&pool, &m.ctx, &refuses, FicheCompte::Tuteur(camara)).await),
        "RIEN_A_CLASSER"
    );
    assert_eq!(
        carte().await.as_deref(),
        Some("1 code refusé : la famille montre un nouveau code.")
    );
    cp::rattacher(&pool, &m.ctx, &v, &par_code(bah, "WXYZ-6789"))
        .await
        .expect("recommencer");
    assert_eq!(carte().await, None);

    // Confirmé, puis détaché : le vieux refus ne revient pas.
    let compte = commun::utilisateur(&pool).await;
    executer(&pool, &format!("UPDATE utilisateur SET telephone_verifie = true, telephone = '+224622000999' WHERE id = '{compte}'")).await;
    le_cloud_repond(&pool, &m, bah, Some(compte), "").await;
    let fiche = VueComptes {
        fiche: Some(FicheCompte::Tuteur(bah)),
        ..v.clone()
    };
    let e = ecran(&pool, &m.ctx, fiche.clone()).await;
    let l = ouverte(&e);
    assert_eq!(l.etat.texte, "Compte relié");
    assert_eq!(l.savoir[1], "Ce compte est au nom de CAMARA Aïssatou.");
    assert!(l.savoir[2].starts_with("La personne l'a créé elle-même"));
    // Son compte est à elle : l'école n'y remet pas de code.
    assert!(!l.nouveau_code);
    assert_eq!(
        code(
            cp::nouveau_code(
                &pool,
                &m.ctx,
                &v,
                FicheCompte::Tuteur(bah),
                true,
                maintenant()
            )
            .await
        ),
        "COMPTE_VERIFIE"
    );
    let e = cp::detacher(&pool, &m.ctx, &v, FicheCompte::Tuteur(bah))
        .await
        .expect("détacher");
    assert_eq!(etat(&e), ("Sans compte", "neutre"));
    assert_eq!(carte().await, None);
    // Une demande annulée ne laisse rien non plus.
    cp::rattacher(&pool, &m.ctx, &v, &par_code(bah, "WXYZ-6789"))
        .await
        .expect("demande");
    let e = cp::detacher(&pool, &m.ctx, &v, FicheCompte::Tuteur(bah))
        .await
        .expect("annuler");
    assert_eq!(etat(&e), ("Sans compte", "neutre"));
}

/// D35 : un parent qui travaille à l'école garde son compte. Le même numéro le désigne ; un
/// homonyme qui a un autre numéro est quelqu'un d'autre. L'école n'y remet pas de code d'ici.
#[sqlx::test(migrations = false)]
async fn un_parent_qui_travaille_a_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara, diallo) = (
        mere(&pool, m.eleves[0]).await,
        mere(&pool, m.eleves[1]).await,
        mere(&pool, m.eleves[2]).await,
    );
    // Le professeur (622000555, « Camara 622000555 ») est le parent de Bah.
    let v = VueComptes::default();
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = '+224622000555' WHERE id = '{}'",
            bah.0
        ),
    )
    .await;
    // Un homonyme du directeur (« Bah Mamadou », 622000111), avec un autre numéro.
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET nom = 'BAH', prenom = 'mamadou', telephone = '+224622000777' WHERE id = '{}'",
            camara.0
        ),
    )
    .await;
    let e = ecran(&pool, &m.ctx, v.clone()).await;
    let de = |t: TuteurId| {
        e.lignes
            .iter()
            .find(|l| l.fiche == FicheCompte::Tuteur(t))
            .expect("ligne")
    };
    let p = &de(bah).personnel;
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0].compte, m.prof.utilisateur_id);
    assert_eq!(p[0].pourquoi, "Même numéro de téléphone.");
    assert!(p[0].nom.ends_with("622 00 05 55"), "{}", p[0].nom);
    assert!(de(camara).personnel.is_empty(), "un autre numéro");
    assert!(de(diallo).personnel.is_empty());
    // Le même homonyme sans numéro : proposé, avec la réserve.
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = NULL WHERE id = '{}'",
            camara.0
        ),
    )
    .await;
    let e = ecran(&pool, &m.ctx, v.clone()).await;
    let l = e
        .lignes
        .iter()
        .find(|l| l.fiche == FicheCompte::Tuteur(camara))
        .expect("ligne");
    assert_eq!(l.personnel.len(), 1);
    assert!(l.personnel[0].pourquoi.starts_with("Même nom."));

    let relier = async |t: TuteurId, u: UtilisateurId, vu: bool| {
        cp::relier_le_personnel(&pool, &m.ctx, &v, t, u, vu).await
    };
    assert_eq!(
        code(relier(bah, m.prof.utilisateur_id, false).await),
        "IDENTITE_A_VERIFIER"
    );
    // Le compte d'une famille n'est pas celui du personnel ; un compte désactivé non plus.
    let famille = commun::utilisateur(&pool).await;
    assert_eq!(
        code(relier(bah, UtilisateurId(famille), true).await),
        "PAS_DU_PERSONNEL"
    );
    let e = relier(bah, m.prof.utilisateur_id, true)
        .await
        .expect("relier");
    assert_eq!(etat(&e), ("Compte relié", "bon"));
    let l = ouverte(&e);
    assert!(
        l.savoir.iter().any(|s| s.contains("l'écran Personnel")),
        "{l:?}"
    );
    assert!(!l.nouveau_code);
    // Un secrétariat ne prend pas la main sur un compte de l'école en passant par ici.
    let avant = uuid(
        &pool,
        &format!(
            "SELECT md5(coalesce(mot_de_passe_hash, ''))::uuid FROM utilisateur WHERE id = '{}'",
            m.prof.utilisateur_id.0
        ),
    )
    .await;
    assert_eq!(
        code(
            cp::nouveau_code(
                &pool,
                &m.ctx,
                &v,
                FicheCompte::Tuteur(bah),
                true,
                maintenant()
            )
            .await
        ),
        "COMPTE_DU_PERSONNEL"
    );
    assert_eq!(
        uuid(
            &pool,
            &format!(
                "SELECT md5(coalesce(mot_de_passe_hash, ''))::uuid FROM utilisateur WHERE id = '{}'",
                m.prof.utilisateur_id.0
            )
        )
        .await,
        avant
    );
    // Le même compte pour un second parent : refusé, et plus proposé.
    assert_eq!(
        code(relier(diallo, m.prof.utilisateur_id, true).await),
        "COMPTE_DEJA_LIE"
    );
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = '+224622000555' WHERE id = '{}'",
            diallo.0
        ),
    )
    .await;
    let e = ecran(&pool, &m.ctx, v.clone()).await;
    assert!(
        e.lignes
            .iter()
            .find(|l| l.fiche == FicheCompte::Tuteur(diallo))
            .expect("ligne")
            .personnel
            .is_empty()
    );
}

/// Les élèves, les filtres, la recherche et les pages ; le lien depuis la fiche d'un élève.
#[sqlx::test(migrations = false)]
async fn les_eleves_les_filtres_et_la_recherche(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = VueComptes {
        cote: Some(Cote::Eleves),
        ..VueComptes::default()
    };
    let e = ecran(&pool, &m.ctx, v.clone()).await;
    assert_eq!(e.resume, "2026-2027 · aucun élève n'a encore de compte");
    assert_eq!(cartes(&e)[0], "Élèves 3");
    assert!(
        e.lignes[0].detail.starts_with("CM2 A · "),
        "{:?}",
        e.lignes[0]
    );
    assert!(e.lignes[0].enfants.is_empty() && e.lignes[0].enfants_texte.is_none());
    let x = eleve_de(&pool, m.eleves[0]).await;
    let f = FicheCompte::Eleve(x);
    let e = cp::ouvrir(&pool, &m.ctx, &v, f, true, maintenant())
        .await
        .expect("ouvrir");
    let r = e.remise.as_ref().expect("remise");
    let matricule: String =
        sqlx::query_scalar("SELECT matricule FROM matricule_ecole WHERE eleve_id = $1")
            .bind(x.0)
            .fetch_one(&pool)
            .await
            .expect("matricule");
    let fin: String = matricule
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    assert!(r.identifiant.ends_with(&fin), "{} / {fin}", r.identifiant);
    assert_eq!(r.papier.titre, "Ton compte d'élève");
    assert_eq!(ouverte(&e).attention, None);
    assert_eq!(e.onglets[1].detail, "1 compte sur 3");
    assert_eq!(e.onglets[0].detail, "0 compte sur 3");

    // Recherche : le nom sans accent et dans le désordre, le nom de l'enfant, le téléphone, le
    // matricule.
    let t = mere(&pool, m.eleves[1]).await;
    executer(
        &pool,
        &format!(
            "UPDATE tuteur SET telephone = '+224622334455' WHERE id = '{}'",
            t.0
        ),
    )
    .await;
    let cherche = |cote, texte: &str| VueComptes {
        cote: Some(cote),
        texte: Some(texte.into()),
        ..VueComptes::default()
    };
    for (cote, texte, attendus) in [
        (Cote::Parents, "mariama camara", vec!["CAMARA Mariama"]),
        (Cote::Parents, "Aissatou diallo", vec!["DIALLO Mariama"]),
        (Cote::Parents, "622 33 44", vec!["CAMARA Mariama"]),
        (Cote::Parents, "+224 622 33 44 55", vec!["CAMARA Mariama"]),
        (Cote::Parents, "zzz", vec![]),
        (Cote::Eleves, matricule.as_str(), vec!["BAH Aïssatou"]),
    ] {
        let e = ecran(&pool, &m.ctx, cherche(cote, texte)).await;
        assert_eq!(noms(&e), attendus, "{texte}");
        assert!(e.filtre);
        assert_eq!(
            e.vide,
            attendus.is_empty().then_some("Personne ne correspond.")
        );
        assert_eq!(e.cartes[0].nombre, attendus.len().to_string());
    }
    // Une classe, un élève.
    let e = ecran(
        &pool,
        &m.ctx,
        VueComptes {
            classe: Some(m.cm2b),
            ..VueComptes::default()
        },
    )
    .await;
    assert!(e.lignes.is_empty());
    let e = ecran(
        &pool,
        &m.ctx,
        VueComptes {
            inscription: Some(m.eleves[2]),
            ..VueComptes::default()
        },
    )
    .await;
    assert_eq!(noms(&e), ["DIALLO Mariama"]);
    // Un parent de deux enfants : une seule ligne.
    let bah = mere(&pool, m.eleves[0]).await;
    executer(
        &pool,
        &format!(
            "UPDATE tutelle SET tuteur_id = '{}' WHERE inscription_id = '{}'",
            bah.0, m.eleves[1].0
        ),
    )
    .await;
    let e = ecran(&pool, &m.ctx, VueComptes::default()).await;
    assert_eq!(noms(&e), ["BAH Mariama", "DIALLO Mariama"]);
    assert_eq!(
        e.lignes[0].enfants_texte.as_deref(),
        Some("BAH Aïssatou (CM2 A), CAMARA Aïssatou (CM2 A)")
    );
    // Un élève parti : ni lui, ni sa famille.
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET statut = 'abandon', date_sortie = '2026-11-01' WHERE id = '{}'",
            m.eleves[2].0
        ),
    )
    .await;
    let e = ecran(&pool, &m.ctx, VueComptes::default()).await;
    assert_eq!(noms(&e), ["BAH Mariama"]);
}

/// Qui peut quoi : `compte_portail.gerer` pour l'écran, `eleve.gerer` pour ouvrir un enfant à un
/// parent ; et les comptes où l'école ne remet pas de code.
#[sqlx::test(migrations = false)]
async fn les_droits_et_les_comptes_des_autres(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let t = mere(&pool, bah).await;
    let f = FicheCompte::Tuteur(t);
    let v = VueComptes::default();
    // Sans la permission, aucun geste ne passe, et rien ne s'écrit : le service refuse lui-même,
    // avant que l'écran ne se relise.
    use coeur::portail::rattachement as r;
    assert!(ecran_comptes(&pool, &m.prof, &v).await.is_err());
    let journal = "SELECT count(*) FROM journal_modification";
    let avant = compter(&pool, journal).await;
    for refuse in [
        r::ouvrir_compte(&pool, &m.prof, f, true).await.map(|_| ()),
        r::remettre_un_code(&pool, &m.prof, f, true)
            .await
            .map(|_| ()),
        r::rattacher_le_personnel(&pool, &m.prof, t, m.prof.utilisateur_id, true).await,
        r::classer_refus(&pool, &m.prof, f).await,
    ] {
        assert_eq!(
            refuse.expect_err("refus").famille(),
            coeur::Famille::Interdit
        );
    }
    assert_eq!(compter(&pool, journal).await, avant);
    let admin = membre(&pool, &m.ctx, "622000666", "administrateur").await;
    let e = ecran(&pool, &admin, v.clone()).await;
    assert!(!e.peut_ouvrir);
    assert!(cp::montrer(&pool, &admin, &v, bah, t, true).await.is_err());
    let secretaire = membre(&pool, &m.ctx, "622000667", "secretaire").await;
    assert!(ecran(&pool, &secretaire, v.clone()).await.peut_ouvrir);

    assert_eq!(
        code(cp::nouveau_code(&pool, &m.ctx, &v, f, true, maintenant()).await),
        "AUCUN_COMPTE_RATTACHE"
    );
    cp::ouvrir(&pool, &secretaire, &v, f, true, maintenant())
        .await
        .expect("ouvrir");
    let compte = uuid(
        &pool,
        &format!("SELECT utilisateur_id FROM tuteur WHERE id = '{}'", t.0),
    )
    .await;
    // Ouvert par une autre école (rien ne dit ici qu'elle l'a ouvert), puis fermé.
    executer(
        &pool,
        "UPDATE rattachement_compte SET forme = 'qr', code = 'x'",
    )
    .await;
    let vue = VueComptes {
        fiche: Some(f),
        ..v.clone()
    };
    assert!(!ouverte(&ecran(&pool, &m.ctx, vue.clone()).await).nouveau_code);
    assert_eq!(
        code(cp::nouveau_code(&pool, &m.ctx, &v, f, true, maintenant()).await),
        "COMPTE_OUVERT_AILLEURS"
    );
    executer(
        &pool,
        &format!("UPDATE utilisateur SET actif = false WHERE id = '{compte}'"),
    )
    .await;
    let e = ecran(&pool, &m.ctx, vue).await;
    assert_eq!(etat(&e), ("Compte fermé", "alerte"));
    assert_eq!(
        code(cp::nouveau_code(&pool, &m.ctx, &v, f, true, maintenant()).await),
        "COMPTE_DESACTIVE"
    );
    // Détaché, ce compte fermé ne se reprend pas : la personne en reçoit un autre.
    executer(
        &pool,
        "UPDATE rattachement_compte SET forme = 'secours', code = NULL",
    )
    .await;
    cp::detacher(&pool, &m.ctx, &v, f).await.expect("détacher");
    cp::ouvrir(&pool, &m.ctx, &v, f, true, maintenant())
        .await
        .expect("un autre compte");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM tuteur WHERE id = '{}' AND utilisateur_id <> '{compte}'",
                t.0
            )
        )
        .await,
        1
    );
}

/// Deux secrétaires au même moment : une fiche ne reçoit qu'un compte ; deux parents qui
/// partagent un téléphone reçoivent chacun leur identifiant.
#[sqlx::test(migrations = false)]
async fn deux_secretaires_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let (a, b, c) = (
        FicheCompte::Tuteur(mere(&pool, m.eleves[0]).await),
        FicheCompte::Tuteur(mere(&pool, m.eleves[1]).await),
        FicheCompte::Tuteur(mere(&pool, m.eleves[2]).await),
    );
    executer(&pool, "UPDATE tuteur SET telephone = '+224622000300'").await;
    let v = VueComptes::default();
    let ouvrir = async |f| cp::ouvrir(&pool, &m.ctx, &v, f, true, maintenant()).await;
    for _ in 0..3 {
        let (x, y) = tokio::join!(ouvrir(a), ouvrir(a));
        assert!(x.is_ok() ^ y.is_ok(), "un seul compte");
        assert_eq!(code(if x.is_ok() { y } else { x }), "COMPTE_DEJA_RATTACHE");
        cp::detacher(&pool, &m.ctx, &v, a).await.expect("détacher");
    }
    // Plusieurs tours, chaque fois un autre téléphone : l'ordre des deux gestes varie.
    for tour in 1..=6 {
        executer(
            &pool,
            &format!("UPDATE tuteur SET telephone = '+22462200030{tour}'"),
        )
        .await;
        // Un compte détaché ne se reprend pas ici : chaque tour en ouvre deux.
        executer(&pool, "UPDATE rattachement_compte SET forme = 'saisi', code = 'x', statut = 'detache', traite_le = now()").await;
        executer(&pool, "UPDATE tuteur SET utilisateur_id = NULL").await;
        let (x, y) = tokio::join!(ouvrir(b), ouvrir(c));
        let mut ids: Vec<String> = [x, y]
            .into_iter()
            .map(|e| {
                e.expect("ouvert")
                    .remise
                    .expect("remise")
                    .identifiant
                    .rsplit_once("62200030")
                    .expect("téléphone")
                    .1
                    .to_owned()
            })
            .collect();
        ids.sort();
        assert_eq!(ids, [format!("{tour}"), format!("{tour}-2")]);
    }
}
