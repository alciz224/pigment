//! B35 (D-094) : l'écran « Personnel ».

mod commun;

use coeur::acces::comptes::{activer_compte, se_connecter};
use coeur::acces::personnel as p;
use coeur::acces::personnel::{DemandeCorriger, DemandePersonne, Personne};
use coeur::acces::{CibleAffectation, DemandeFonction, creer_fonction};
use coeur::annee::classes::{DemandeConfier, confier_classe};
use coeur::annee::lecture::programme_de_la_classe_vue;
use coeur::contexte::Contexte;
use coeur::emploi_du_temps::generation::generer_version;
use coeur::emploi_du_temps::{DemandeVersion, creer_version};
use coeur::vues::classes::ecran_classes;
use coeur::vues::construire::{DemandeConstruire, ecran_construire};
use coeur::vues::personnel::{
    EcranPersonnel, Filtres, Groupe, LignePersonne, ajouter, changer_roles, corriger,
    ecran_personnel, nouveau_code, ouvrir_compte, partir, revenir,
};
use commun::notes::*;
use commun::{MOT_DE_PASSE, compter, executer, id, membre};
use domaine::enums::{Portail, Sexe};
use domaine::id::UtilisateurId;
use sqlx::PgPool;

const TOUS: Filtres = Filtres {
    texte: None,
    groupe: None,
    page: None,
};

fn role(r: &str) -> CibleAffectation {
    CibleAffectation::Role(r.into())
}

fn personne(nom: &str, roles: &[&str]) -> DemandePersonne {
    DemandePersonne {
        nom: nom.into(),
        prenom: "Binta".into(),
        roles: roles.iter().map(|r| role(r)).collect(),
        ..Default::default()
    }
}

fn avec_compte(nom: &str, roles: &[&str], telephone: &str) -> DemandePersonne {
    DemandePersonne {
        telephone: Some(telephone.into()),
        compte: true,
        ..personne(nom, roles)
    }
}

async fn voir(pool: &PgPool, ctx: &Contexte, groupe: Groupe, texte: &str) -> EcranPersonnel {
    let f = Filtres {
        texte: Some(texte.into()),
        groupe: Some(groupe),
        page: None,
    };
    ecran_personnel(pool, ctx, &f).await.expect("écran")
}

/// La seule ligne trouvée pour ce nom, partie ou non.
async fn ligne(pool: &PgPool, ctx: &Contexte, nom: &str) -> LignePersonne {
    let mut l = voir(pool, ctx, Groupe::Tous, nom).await.lignes;
    l.extend(voir(pool, ctx, Groupe::Partis, nom).await.lignes);
    assert_eq!(l.len(), 1, "{nom} : {l:?}");
    l.remove(0)
}

fn qui(l: &LignePersonne) -> Personne {
    Personne {
        compte: l.compte,
        enseignant: l.enseignant,
    }
}

async fn ecrit(pool: &PgPool) -> i64 {
    compter(
        pool,
        "SELECT (SELECT count(*) FROM utilisateur) + (SELECT count(*) FROM enseignant)
              + (SELECT count(*) FROM affectation) + (SELECT count(*) FROM historique_droit)",
    )
    .await
}

#[sqlx::test(migrations = false)]
async fn une_ligne_par_personne_et_ce_que_chacun_voit(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = ecran_personnel(&pool, &m.ctx, &TOUS).await.expect("écran");
    // Le directeur, l'enseignant avec compte (fiche et compte réunis), l'enseignante sans compte.
    assert_eq!(e.lignes.len(), 3);
    assert_eq!(e.resume, "3 personnes · 2 enseignants");
    let sylla = ligne(&pool, &m.ctx, "sylla").await;
    assert!(sylla.compte.is_some() && sylla.enseignant.is_some());
    assert_eq!(sylla.fait_quoi, "Enseignant");
    assert_eq!(sylla.cours.as_deref(), Some("Mathématiques · CM2 A"));
    assert_eq!(sylla.identifiant.as_deref(), Some("622 00 05 55"));
    let toure = ligne(&pool, &m.ctx, "TOURE").await;
    assert_eq!(toure.etat.expect("état").texte, "Sans compte");
    assert!(toure.peut.ouvrir_compte && !toure.peut.code);
    let soi = ligne(&pool, &m.ctx, "Bah").await;
    assert_eq!(soi.etat.expect("état").texte, "Vous");
    assert!(!soi.peut.partir && !soi.peut.roles && !soi.peut.code);
    // Chercher par téléphone, avec ses espaces ; un filtre sans résultat le dit.
    let t = voir(&pool, &m.ctx, Groupe::Tous, "622 00 05").await;
    assert_eq!(t.lignes.len(), 1);
    assert_eq!(
        voir(&pool, &m.ctx, Groupe::Partis, "").await.vide,
        Some("Personne ne correspond.")
    );

    // Le censeur tient les fiches : les enseignants, rien de leurs comptes.
    let censeur = membre(&pool, &m.ctx, "622000222", "censeur").await;
    let e = ecran_personnel(&pool, &censeur, &TOUS)
        .await
        .expect("censeur");
    assert_eq!(e.lignes.len(), 2);
    assert!(!e.peut_comptes);
    assert!(e.lignes.iter().all(|l| l.identifiant.is_none()
        && !l.peut.code
        && !l.peut.roles
        && !l.peut.ouvrir_compte
        && l.peut.corriger));
    assert_eq!(e.roles.len(), 1);
    // Il ne note pas le départ d'une personne qui a un compte.
    let l = ligne(&pool, &censeur, "Sylla").await;
    assert!(!l.peut.partir);
    assert_eq!(code(p::partir(&pool, &censeur, qui(&l)).await), "INTERDIT");
    let l = ligne(&pool, &censeur, "Toure").await;
    assert!(l.peut.partir);

    // L'administrateur tient les comptes, pas les fiches ; le directeur est hors de sa portée.
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    let e = ecran_personnel(&pool, &admin, &TOUS).await.expect("admin");
    assert!(!e.roles.iter().any(|r| r.cible == role("enseignant")
        || r.cible == role("directeur")
        || r.cible == role("administrateur")));
    let d = ligne(&pool, &admin, "Bah").await;
    assert!(!d.peut.code && !d.peut.partir && !d.peut.corriger);
    assert!(d.bloque.is_some());

    let sec = membre(&pool, &m.ctx, "622000444", "secretaire").await;
    assert_eq!(code(ecran_personnel(&pool, &sec, &TOUS).await), "INTERDIT");
}

#[sqlx::test(migrations = false)]
async fn ajouter_une_personne(pool: PgPool) {
    let m = preparer(&pool).await;
    // Sans compte : seulement un enseignant.
    let e = ajouter(&pool, &m.ctx, &TOUS, &personne("Keita", &["enseignant"]))
        .await
        .expect("fiche");
    assert!(e.remise.is_none());
    assert_eq!(e.ensuite.expect("suite").ecran, "edt.construire");
    let avant = ecrit(&pool).await;
    for (d, attendu) in [
        (personne("Sow", &["secretaire"]), "COMPTE_NECESSAIRE"),
        (personne("Sow", &[]), "ROLE_MANQUANT"),
        (personne("KEÏTA", &["enseignant"]), "PERSONNE_MEME_NOM"),
        (
            DemandePersonne {
                compte: true,
                ..personne("Sow", &["secretaire"])
            },
            "IDENTIFIANT_MANQUANT",
        ),
        (
            avec_compte("Sow", &["parent"], "622000901"),
            "AFFECTATION_ROLE_NON_AFFECTABLE",
        ),
    ] {
        assert_eq!(code(p::ajouter(&pool, &m.ctx, &d).await), attendu);
    }
    assert_eq!(ecrit(&pool).await, avant, "refusé = rien d'écrit");
    // Une autre personne du même nom : on confirme.
    let d = DemandePersonne {
        meme_nom: true,
        ..personne("Keita", &["enseignant"])
    };
    p::ajouter(&pool, &m.ctx, &d).await.expect("homonyme");

    // Avec un compte : un code, montré une fois, et qui ouvre.
    let d = avec_compte("Sow", &["enseignant", "secretaire"], "622 00 09 01");
    let e = ajouter(&pool, &m.ctx, &TOUS, &d).await.expect("compte");
    let r = e.remise.expect("code");
    assert_eq!(r.identifiant, "622 00 09 01");
    let l = ligne(&pool, &m.ctx, "Sow").await;
    assert_eq!(l.fait_quoi, "Enseignant · Secrétaire");
    assert_eq!(l.etat.as_ref().expect("état").texte, "Code à utiliser");
    assert!(l.enseignant.is_some(), "la fiche va avec le rôle");
    let u = activer_compte(&pool, "622000901", &r.code, "motdepasse1")
        .await
        .expect("le code tel qu'il est montré, espace compris");
    assert_eq!(
        se_connecter(&pool, "622000901", "motdepasse1")
            .await
            .expect("entrer"),
        u
    );
    assert!(
        ecran_personnel(&pool, &m.ctx, &TOUS)
            .await
            .expect("écran")
            .remise
            .is_none(),
        "montré une seule fois"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM affectation WHERE actif AND modifie_par IS NULL"
        )
        .await,
        0
    );

    // Les droits : l'administrateur ne fait ni directeur ni enseignant.
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    for (r, attendu) in [
        ("directeur", "RESERVE_AU_DIRECTEUR"),
        ("administrateur", "RESERVE_AU_DIRECTEUR"),
        ("enseignant", "INTERDIT"),
    ] {
        let d = avec_compte("Diaby", &[r], "622000902");
        assert_eq!(code(p::ajouter(&pool, &admin, &d).await), attendu, "{r}");
    }
    p::ajouter(
        &pool,
        &admin,
        &avec_compte("Diaby", &["comptable"], "622000902"),
    )
    .await
    .expect("comptable");
    // Le censeur : une fiche oui, un compte non.
    let censeur = membre(&pool, &m.ctx, "622000222", "censeur").await;
    p::ajouter(&pool, &censeur, &personne("Barry", &["enseignant"]))
        .await
        .expect("fiche");
    assert_eq!(
        code(
            p::ajouter(
                &pool,
                &censeur,
                &avec_compte("Balde", &["enseignant"], "622000903")
            )
            .await
        ),
        "INTERDIT"
    );
}

#[sqlx::test(migrations = false)]
async fn un_numero_deja_connu_reste_un_seul_compte(pool: PgPool) {
    let m = preparer(&pool).await;
    // Un parent, avec son compte et son mot de passe, sans rôle ici.
    let parent = id();
    executer(
        &pool,
        &format!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, telephone, mot_de_passe_hash, telephone_verifie)
             SELECT '{parent}', 'Condé', 'Hawa', '+224622000801', '+224622000801', mot_de_passe_hash, true
               FROM utilisateur WHERE id = '{}'",
            m.ctx.utilisateur_id.0
        ),
    )
    .await;
    executer(
        &pool,
        &format!("UPDATE utilisateur SET identifiant = (SELECT regexp_replace(identifiant::text, '[0-9]{{9}}$', '622000801') FROM utilisateur WHERE id = '{}') WHERE id = '{parent}'", m.ctx.utilisateur_id.0),
    )
    .await;
    assert!(
        voir(&pool, &m.ctx, Groupe::Tous, "Condé")
            .await
            .lignes
            .is_empty()
    );
    let mut d = avec_compte("Condé", &["surveillant"], "622000801");
    assert_eq!(
        code(p::ajouter(&pool, &m.ctx, &d).await),
        "COMPTE_DEJA_CONNU"
    );
    d.meme_compte = true;
    let a = p::ajouter(&pool, &m.ctx, &d).await.expect("même compte");
    assert!(a.compte_connu && a.code.is_none());
    assert_eq!(
        se_connecter(&pool, "622000801", MOT_DE_PASSE)
            .await
            .expect("son mot de passe habituel"),
        UtilisateurId(parent)
    );
    assert_eq!(
        code(p::ajouter(&pool, &m.ctx, &d).await),
        "PERSONNE_DEJA_LA"
    );
    // Son compte est à elle : ni code, ni identifiant changés par l'école.
    let l = ligne(&pool, &m.ctx, "Condé").await;
    assert!(!l.peut.code && !l.peut.corriger);
    assert_eq!(
        code(p::nouveau_code(&pool, &m.ctx, UtilisateurId(parent)).await),
        "COMPTE_VERIFIE"
    );
    let c = DemandeCorriger {
        identifiant: Some("622000999".into()),
        ..demande(&l)
    };
    assert_eq!(
        code(p::corriger(&pool, &m.ctx, qui(&l), &c).await),
        "COMPTE_VERIFIE"
    );
    // Un compte désactivé par la plateforme ne revient pas par ce chemin.
    executer(
        &pool,
        &format!("UPDATE utilisateur SET actif = false WHERE id = '{parent}'"),
    )
    .await;
    assert_eq!(
        code(p::ajouter(&pool, &m.ctx, &d).await),
        "COMPTE_DESACTIVE"
    );
}

fn demande(l: &LignePersonne) -> DemandeCorriger {
    DemandeCorriger {
        nom: l.nom.clone(),
        prenom: l.prenom.clone(),
        sexe: l.sexe,
        telephone: l.telephone.clone(),
        matricule: l.matricule.clone(),
        identifiant: l.identifiant.clone(),
        version_fiche: l.version_fiche,
        version_compte: l.version_compte,
    }
}

#[sqlx::test(migrations = false)]
async fn ouvrir_un_compte_a_un_enseignant(pool: PgPool) {
    let m = preparer(&pool).await;
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    let l = ligne(&pool, &admin, "Touré").await;
    let f = l.enseignant.expect("fiche");
    assert_eq!(
        code(p::ouvrir_compte(&pool, &admin, f, "  ", false).await),
        "IDENTIFIANT_MANQUANT"
    );
    let e = ouvrir_compte(&pool, &admin, &TOUS, f, "622000910", false)
        .await
        .expect("compte");
    assert_eq!(e.remise.expect("code").nom_affiche, l.nom_affiche);
    let apres = ligne(&pool, &admin, "Touré").await;
    assert_eq!(apres.enseignant, Some(f), "la même fiche");
    assert_eq!(apres.cours, l.cours);
    assert_eq!(apres.roles, vec![role("enseignant")]);
    // Un second clic ne fait pas un second compte.
    assert_eq!(
        code(p::ouvrir_compte(&pool, &admin, f, "622000911", false).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Le compte d'un autre enseignant ne se partage pas.
    p::ajouter(&pool, &m.ctx, &personne("Sow", &["enseignant"]))
        .await
        .expect("sow");
    let sow = ligne(&pool, &admin, "Sow").await.enseignant.expect("fiche");
    let avant = ecrit(&pool).await;
    assert!(
        p::ouvrir_compte(&pool, &admin, sow, "622000910", true)
            .await
            .is_err()
    );
    assert_eq!(ecrit(&pool).await, avant);
}

#[sqlx::test(migrations = false)]
async fn changer_les_roles(pool: PgPool) {
    let m = preparer(&pool).await;
    p::ajouter(
        &pool,
        &m.ctx,
        &avec_compte("Sow", &["secretaire"], "622000901"),
    )
    .await
    .expect("sow");
    let l = ligne(&pool, &m.ctx, "Sow").await;
    let c = l.compte.expect("compte");
    let sec = l.roles.clone();
    assert!(l.enseignant.is_none());
    // Elle enseigne aussi : sa fiche naît avec le rôle.
    let e = changer_roles(&pool, &m.ctx, &TOUS, c, &sec, &[role("enseignant")], &[])
        .await
        .expect("enseignant");
    assert_eq!(e.fait.as_deref(), Some("C'est changé, dès maintenant."));
    let l = ligne(&pool, &m.ctx, "Sow").await;
    let fiche = l.enseignant.expect("fiche");
    // Deux postes : le second voit que cela a changé.
    assert_eq!(
        code(p::changer_roles(&pool, &m.ctx, c, &sec, &[role("comptable")], &[]).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(p::changer_roles(&pool, &m.ctx, c, &l.roles, &[], &l.roles).await),
        "ROLE_MANQUANT"
    );
    // Elle n'enseigne plus, puis de nouveau : la même fiche revient.
    p::changer_roles(&pool, &m.ctx, c, &l.roles, &[], &[role("enseignant")])
        .await
        .expect("retrait");
    assert_eq!(ligne(&pool, &m.ctx, "Sow").await.fait_quoi, "Secrétaire");
    p::changer_roles(&pool, &m.ctx, c, &sec, &[role("enseignant")], &[])
        .await
        .expect("retour");
    assert_eq!(ligne(&pool, &m.ctx, "Sow").await.enseignant, Some(fiche));
    assert!(
        compter(&pool, "SELECT count(*) FROM historique_droit").await >= 4,
        "tracé"
    );

    // Les garde-fous : pas soi-même ; l'administrateur ne touche ni au directeur ni à l'enseignant.
    let moi = ligne(&pool, &m.ctx, "Bah").await;
    assert_eq!(
        code(
            p::changer_roles(
                &pool,
                &m.ctx,
                moi.compte.expect("moi"),
                &moi.roles,
                &[role("comptable")],
                &[]
            )
            .await
        ),
        "AFFECTATION_SOI_MEME"
    );
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    for (ajout, retrait, attendu) in [
        (
            vec![role("comptable")],
            vec![role("directeur")],
            "RESERVE_AU_DIRECTEUR",
        ),
        (vec![role("enseignant")], vec![], "INTERDIT"),
    ] {
        let avant = ecrit(&pool).await;
        let r = p::changer_roles(
            &pool,
            &admin,
            moi.compte.expect("moi"),
            &moi.roles,
            &ajout,
            &retrait,
        )
        .await;
        assert_eq!(code(r), attendu);
        assert_eq!(ecrit(&pool).await, avant, "tout ou rien");
    }

    // Une fonction de l'école se donne comme un rôle.
    creer_fonction(
        &pool,
        &m.ctx,
        &DemandeFonction {
            code: "econome".into(),
            libelle: "Économe".into(),
            portail: Portail::Comptabilite,
            permissions: vec!["frais.gerer".into()],
            modele: None,
        },
    )
    .await
    .expect("fonction");
    let l = ligne(&pool, &m.ctx, "Sow").await;
    p::changer_roles(
        &pool,
        &m.ctx,
        c,
        &l.roles,
        &[CibleAffectation::Fonction("econome".into())],
        &[],
    )
    .await
    .expect("fonction");
    assert_eq!(
        ligne(&pool, &m.ctx, "Sow").await.fait_quoi,
        "Enseignant · Secrétaire · Économe"
    );
}

#[sqlx::test(migrations = false)]
async fn un_nouveau_code(pool: PgPool) {
    let m = preparer(&pool).await;
    let compte = m.prof.utilisateur_id;
    executer(
        &pool,
        &format!(
            "INSERT INTO session_appareil (id, appareil_id, utilisateur_id, empreinte, expire_le)
         VALUES ('{}', '{}', '{}', repeat('a', 64), now() + interval '1 day')",
            id(),
            m.ctx.appareil_id.0,
            compte.0
        ),
    )
    .await;
    let e = nouveau_code(&pool, &m.ctx, &TOUS, compte)
        .await
        .expect("code");
    assert!(
        se_connecter(&pool, "622000555", MOT_DE_PASSE)
            .await
            .is_err(),
        "l'ancien mot de passe ne marche plus"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM session_appareil WHERE fermee_le IS NULL"
        )
        .await,
        0
    );
    activer_compte(
        &pool,
        "622000555",
        &e.remise.expect("code").code,
        "motdepasse2",
    )
    .await
    .expect("activer");
    // L'administrateur n'entre pas à la place du directeur (D81) ; personne ne le fait pour soi.
    let admin = membre(&pool, &m.ctx, "622000333", "administrateur").await;
    assert_eq!(
        code(p::nouveau_code(&pool, &admin, m.ctx.utilisateur_id).await),
        "RESERVE_AU_DIRECTEUR"
    );
    assert_eq!(
        code(p::nouveau_code(&pool, &m.ctx, m.ctx.utilisateur_id).await),
        "CODE_POUR_SOI"
    );
    // Ni par le détour de l'identifiant.
    let d = ligne(&pool, &admin, "Bah").await;
    let c = DemandeCorriger {
        identifiant: Some("622000999".into()),
        ..demande(&d)
    };
    assert_eq!(
        code(p::corriger(&pool, &admin, qui(&d), &c).await),
        "RESERVE_AU_DIRECTEUR"
    );
    se_connecter(&pool, "622000111", MOT_DE_PASSE)
        .await
        .expect("le directeur entre toujours");
    // Quelqu'un sans rôle ici n'est pas « du personnel ».
    let inconnu = commun::utilisateur(&pool).await;
    assert!(
        p::nouveau_code(&pool, &m.ctx, UtilisateurId(inconnu))
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = false)]
async fn corriger_une_personne(pool: PgPool) {
    let m = preparer(&pool).await;
    let l = ligne(&pool, &m.ctx, "Sylla").await;
    let c = DemandeCorriger {
        nom: "Syllah".into(),
        sexe: Some(Sexe::Feminin),
        telephone: Some("622 00 07 77".into()),
        identifiant: Some("622000777".into()),
        ..demande(&l)
    };
    corriger(&pool, &m.ctx, &TOUS, qui(&l), &c)
        .await
        .expect("corriger");
    let a = ligne(&pool, &m.ctx, "Syllah").await;
    assert_eq!(a.fait_quoi, "Enseignante");
    assert_eq!(a.telephone.as_deref(), Some("622 00 07 77"));
    assert_eq!(a.identifiant.as_deref(), Some("622 00 07 77"));
    se_connecter(&pool, "622000777", MOT_DE_PASSE)
        .await
        .expect("le même mot de passe");
    assert_eq!(
        code(p::corriger(&pool, &m.ctx, qui(&l), &c).await),
        "MODIFIEE_ENTRE_TEMPS",
        "l'écran d'avant"
    );
    let pris = DemandeCorriger {
        identifiant: Some("622000111".into()),
        ..demande(&a)
    };
    assert_eq!(
        code(p::corriger(&pool, &m.ctx, qui(&a), &pris).await),
        "IDENTIFIANT_DEJA_UTILISE"
    );
    // Le censeur corrige la fiche ; le compte ne bouge pas.
    let censeur = membre(&pool, &m.ctx, "622000222", "censeur").await;
    let vu = ligne(&pool, &censeur, "Syllah").await;
    let c = DemandeCorriger {
        nom: "Sylla".into(),
        identifiant: Some("622000888".into()),
        ..demande(&vu)
    };
    p::corriger(&pool, &censeur, qui(&vu), &c)
        .await
        .expect("fiche");
    assert_eq!(
        ligne(&pool, &m.ctx, "Sylla").await.identifiant.as_deref(),
        Some("622 00 07 77")
    );
}

#[sqlx::test(migrations = false)]
async fn partir_et_revenir(pool: PgPool) {
    let m = preparer(&pool).await;
    let l = ligne(&pool, &m.ctx, "Sylla").await;
    assert_eq!(
        l.a_confier.as_deref(),
        Some("Ses cours resteront à confier à quelqu'un d'autre : CM2 A.")
    );
    let sans = |e: &coeur::vues::classes::EcranClasses| serde_json::to_string(e).expect("json");
    let classes = ecran_classes(&pool, &m.ctx, &Default::default())
        .await
        .expect("classes");
    assert!(!sans(&classes).contains("1 matière sans enseignant"));
    let e = partir(&pool, &m.ctx, &TOUS, qui(&l)).await.expect("départ");
    assert_eq!(e.ensuite.expect("suite").phrase, "Cours à confier : CM2 A.");
    assert!(
        se_connecter(&pool, "622000555", MOT_DE_PASSE)
            .await
            .is_err()
    );
    let parti = ligne(&pool, &m.ctx, "Sylla").await;
    assert!(parti.parti && parti.peut.revenir && !parti.peut.partir);
    assert_eq!(parti.cours.as_deref(), Some("À confier : CM2 A"));
    // E-140 : sa matière est comptée sans enseignant, et va au maître à qui l'on confie la classe.
    let classes = ecran_classes(&pool, &m.ctx, &Default::default())
        .await
        .expect("classes");
    assert!(sans(&classes).contains("1 matière sans enseignant"));
    assert_eq!(
        code(p::partir(&pool, &m.ctx, qui(&l)).await),
        "MODIFIEE_ENTRE_TEMPS",
    );

    let r = revenir(&pool, &m.ctx, &TOUS, qui(&parti))
        .await
        .expect("retour");
    assert!(r.fait.is_some());
    let l = ligne(&pool, &m.ctx, "Sylla").await;
    assert_eq!(l.cours.as_deref(), Some("Mathématiques · CM2 A"));
    se_connecter(&pool, "622000555", MOT_DE_PASSE)
        .await
        .expect("son mot de passe");

    p::partir(&pool, &m.ctx, qui(&l)).await.expect("départ");
    let toure = ligne(&pool, &m.ctx, "Touré").await;
    let version = compter(
        &pool,
        &format!("SELECT version FROM classe WHERE id = '{}'", m.cm2a.0),
    )
    .await;
    confier_classe(
        &pool,
        &m.ctx,
        &DemandeConfier {
            classe: m.cm2a,
            version,
            maitre: toure.enseignant.expect("fiche"),
            malgre_autre_classe: false,
        },
    )
    .await
    .expect("confier");
    assert_eq!(ligne(&pool, &m.ctx, "Sylla").await.cours, None);
    // Quelqu'un qui reste à l'école mais n'enseigne plus : ses cours sont annoncés aussi.
    let t = ligne(&pool, &m.ctx, "Touré").await;
    ouvrir_compte(
        &pool,
        &m.ctx,
        &TOUS,
        t.enseignant.expect("fiche"),
        "622000910",
        false,
    )
    .await
    .expect("compte");
    let t = ligne(&pool, &m.ctx, "Touré").await;
    let e = changer_roles(
        &pool,
        &m.ctx,
        &TOUS,
        t.compte.expect("compte"),
        &t.roles,
        &[role("secretaire")],
        &[role("enseignant")],
    )
    .await
    .expect("secrétaire");
    assert_eq!(e.ensuite.expect("suite").phrase, "Cours à confier : CM2 A.");
    let t = ligne(&pool, &m.ctx, "Touré").await;
    assert_eq!(t.fait_quoi, "Secrétaire");
    assert_eq!(t.cours.as_deref(), Some("À confier : CM2 A"));
    // Soi-même : jamais.
    let moi = ligne(&pool, &m.ctx, "Bah").await;
    assert_eq!(
        code(p::partir(&pool, &m.ctx, qui(&moi)).await),
        "AFFECTATION_SOI_MEME"
    );
}

/// E-140 : un enseignant parti n'enseigne plus — partout où l'on compte ou place des cours.
#[sqlx::test(migrations = false)]
async fn les_cours_d_un_parti_sont_a_confier(pool: PgPool) {
    let m = preparer(&pool).await;
    commun::edt::publiee(&pool, &m).await;
    let le = time::macros::date!(2026 - 11 - 05);
    let vue = DemandeConstruire {
        classe: Some(m.cm2a),
        ..Default::default()
    };
    let a_faire = async || {
        let e = ecran_construire(&pool, &m.ctx, &vue, le)
            .await
            .expect("construire");
        let r = coeur::vues::rentree::rentree(&pool, &m.ctx, Default::default(), le)
            .await
            .expect("rentrée");
        let sans = r
            .etapes()
            .find(|e| e.detail.contains("sans enseignant"))
            .map(|e| e.detail.clone());
        let p = programme_de_la_classe_vue(&pool, &m.ctx, m.cm2a)
            .await
            .expect("programme");
        (
            e.enseignants.manque,
            sans,
            serde_json::to_string(&p).expect("json"),
            e.enseignants.matieres,
        )
    };
    let avant = a_faire().await;
    for nom in ["Sylla", "Touré"] {
        let l = ligne(&pool, &m.ctx, nom).await;
        p::partir(&pool, &m.ctx, qui(&l)).await.expect("départ");
    }
    let apres = a_faire().await;
    assert_eq!(avant.0.as_deref(), Some("1 matière sans enseignant"));
    assert_eq!(apres.0.as_deref(), Some("4 matières sans enseignant"));
    assert_ne!(avant.1, apres.1);
    assert_ne!(avant.2, apres.2);
    assert!(
        apres
            .3
            .iter()
            .all(|x| x.role == "A quitté l'école" && x.ton == "attention")
    );
    // Une nouvelle semaine ne se génère pas avec eux.
    let n = creer_version(
        &pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Après".into(),
            date_debut: time::macros::date!(2026 - 12 - 07),
            copier_de: None,
            motif: Some("Départs".into()),
        },
    )
    .await
    .expect("version")
    .id;
    let g = generer_version(&pool, &m.ctx, n, commun::edt::numero(&pool, n).await)
        .await
        .expect("générer");
    assert_eq!(g.placees, 0);
}

#[sqlx::test(migrations = false)]
async fn deux_postes_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    for i in 0..4 {
        // Sans compte, rien d'autre que le verrou n'arrête le second : un seul passe sans confirmer.
        let f = personne(&format!("Barry{i}"), &["enseignant"]);
        let (a, b) = tokio::join!(p::ajouter(&pool, &m.ctx, &f), p::ajouter(&pool, &m.ctx, &f));
        assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1, "{a:?} {b:?}");
        let d = avec_compte(&format!("Sow{i}"), &["enseignant"], &format!("62200092{i}"));
        let (a, b) = tokio::join!(p::ajouter(&pool, &m.ctx, &d), p::ajouter(&pool, &m.ctx, &d));
        assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1, "{a:?} {b:?}");
        let l = ligne(&pool, &m.ctx, &format!("Sow{i}")).await;
        let c = l.compte.expect("compte");
        // Départ et changement de rôles croisés : la fiche et le rôle restent d'accord.
        let ajouts = [role("secretaire")];
        let (_, _) = tokio::join!(
            p::partir(&pool, &m.ctx, qui(&l)),
            p::changer_roles(&pool, &m.ctx, c, &l.roles, &ajouts, &[])
        );
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM enseignant e WHERE e.utilisateur_id IS NOT NULL AND e.actif <>
                   EXISTS (SELECT 1 FROM affectation a JOIN role r ON r.id = a.role_id
                            WHERE a.utilisateur_id = e.utilisateur_id AND a.actif AND r.code = 'enseignant')"
            )
            .await,
            0
        );
    }
}
