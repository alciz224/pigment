//! B36 (D-095) : l'écran « Droits particuliers ».

mod commun;

use coeur::Erreur;
use coeur::acces::{
    CibleAffectation, affecter, ajuster_permission, definir_permissions_fonction, droits,
};
use coeur::contexte::Contexte;
use coeur::vues::droits_particuliers::{
    EcranDroits, FicheRole, VueDroits, creer, ecran_droits, regler, remettre_habituel, renommer,
    retirer,
};
use commun::notes::*;
use commun::{compter, membre};
use sqlx::PgPool;

fn role(r: &str) -> CibleAffectation {
    CibleAffectation::Role(r.into())
}
fn fonction(f: &str) -> CibleAffectation {
    CibleAffectation::Fonction(f.into())
}

async fn liste(pool: &PgPool, ctx: &Contexte) -> EcranDroits {
    ecran_droits(pool, ctx, &VueDroits::default())
        .await
        .expect("liste")
}
async fn fiche(pool: &PgPool, ctx: &Contexte, cible: &CibleAffectation) -> FicheRole {
    let v = VueDroits {
        cible: Some(cible.clone()),
    };
    ecran_droits(pool, ctx, &v)
        .await
        .expect("fiche")
        .fiche
        .expect("ouverte")
}
fn codes(f: &FicheRole) -> Vec<&str> {
    f.groupes
        .iter()
        .flat_map(|g| &g.droits)
        .map(|d| d.code.as_str())
        .collect()
}
/// Les droits lus, avec ceux-ci en plus et ceux-là en moins.
fn avec(f: &FicheRole, plus: &[&str], moins: &[&str]) -> Vec<String> {
    f.avant
        .iter()
        .filter(|p| !moins.contains(&p.as_str()))
        .cloned()
        .chain(plus.iter().map(|p| (*p).to_owned()))
        .collect()
}
async fn peut(pool: &PgPool, ctx: &Contexte, p: &str) -> bool {
    let mut cx = pool.acquire().await.expect("connexion");
    droits::de(&mut cx, ctx)
        .await
        .expect("droits")
        .permissions()
        .contains(p)
}
const ECARTS: &str = "SELECT count(*) FROM ajustement_permission WHERE deleted_at IS NULL";
const TRACES: &str = "SELECT count(*) FROM historique_droit";

#[sqlx::test(migrations = false)]
async fn une_carte_par_role_et_ce_qui_se_regle(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = liste(&pool, &m.ctx).await;
    assert_eq!(e.resume, "Réglage habituel pour tous");
    assert_eq!(e.roles[0].cible, role("directeur"));
    assert!(
        e.roles
            .iter()
            .all(|r| r.etat == "Réglage habituel" && !r.libelle.is_empty())
    );
    let parent = e
        .roles
        .iter()
        .find(|r| r.cible == role("parent"))
        .expect("parent");
    assert_eq!(parent.personnes, None);
    assert!(!e.roles.iter().any(|r| r.cible == role("admin_plateforme")));
    assert!(
        !e.modeles
            .iter()
            .any(|x| x.role == "parent" || x.role == "enseignant")
    );

    // Le directeur : tout, sans réglage.
    let f = fiche(&pool, &m.ctx, &role("directeur")).await;
    assert!(f.bloque.expect("bloqué").contains("tout faire"));
    assert!(!f.ecart && f.groupes.iter().flat_map(|g| &g.droits).all(|d| d.accorde));
    assert!(
        !codes(&f)
            .iter()
            .any(|p| p.starts_with("portail.") || p.ends_with("_siennes"))
    );

    // Le censeur : ce que le pays a fixé se voit, ce qu'il n'a pas de fixé ne se propose pas.
    let f = fiche(&pool, &m.ctx, &role("censeur")).await;
    assert_eq!(f.bloque, None);
    let c = codes(&f);
    assert!(c.contains(&"conflit.resoudre") && !c.contains(&"reouverture.ouvrir"));
    assert!(!f.avant.contains(&"conflit.resoudre".to_owned()));
    assert!(
        !c.iter()
            .any(|p| p.starts_with("portail.") || p.ends_with("_siennes"))
    );
    assert!(!c.contains(&"ecole.gerer"), "rien de la plateforme");

    let c = fiche(&pool, &m.ctx, &role("parent")).await;
    assert!(codes(&c).iter().all(|p| p.starts_with("portail.")));
    let c = fiche(&pool, &m.ctx, &role("eleve")).await;
    assert!(!codes(&c).contains(&"portail.demande_envoyer"));
    let c = fiche(&pool, &m.ctx, &role("enseignant")).await;
    assert!(codes(&c).contains(&"absence.saisir_siennes"));

    // Un rôle d'ailleurs ne s'ouvre pas.
    let v = VueDroits {
        cible: Some(role("inconnu")),
    };
    assert!(matches!(
        ecran_droits(&pool, &m.ctx, &v).await,
        Err(Erreur::Introuvable { .. })
    ));
}

#[sqlx::test(migrations = false)]
async fn regler_un_role(pool: PgPool) {
    let m = preparer(&pool).await;
    let sec = membre(&pool, &m.ctx, "sec", "secretaire").await;
    let s = role("secretaire");
    let f = fiche(&pool, &m.ctx, &s).await;
    let voulus = avec(&f, &["periode.cloturer"], &["paiement.encaisser"]);
    let e = regler(&pool, &m.ctx, &s, &f.avant, &voulus)
        .await
        .expect("réglé");
    assert!(
        e.fait
            .expect("dit")
            .starts_with("1 droit ajouté, 1 droit retiré.")
    );
    assert!(e.fiche.is_none());
    assert_eq!(
        e.roles.iter().find(|r| r.cible == s).expect("carte").etat,
        "2 changements"
    );
    assert!(peut(&pool, &sec, "periode.cloturer").await);
    assert!(!peut(&pool, &sec, "paiement.encaisser").await);
    assert_eq!(compter(&pool, ECARTS).await, 2);

    // L'histoire : un geste, une ligne, en mots de tous les jours.
    let h = &liste(&pool, &m.ctx).await.changements.expect("histoire")[0];
    assert_eq!(h.quoi.len(), 1, "{h:?}");
    assert!(
        h.quoi[0].contains("ajouté « Clôturer une période »"),
        "{h:?}"
    );
    assert!(
        h.quoi[0].contains("retiré « Encaisser et remettre un reçu »"),
        "{h:?}"
    );

    // La fiche lue avant ne vaut plus : rien n'est écrasé.
    let traces = compter(&pool, TRACES).await;
    let r = regler(&pool, &m.ctx, &s, &f.avant, &f.avant).await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
    assert_eq!(compter(&pool, TRACES).await, traces);

    // Revenir droit par droit efface l'écart au lieu d'en garder un inutile.
    let g = fiche(&pool, &m.ctx, &s).await;
    assert!(g.ecart);
    regler(
        &pool,
        &m.ctx,
        &s,
        &g.avant,
        &avec(&g, &["paiement.encaisser"], &[]),
    )
    .await
    .expect("rendu");
    assert_eq!(compter(&pool, ECARTS).await, 1);
    // Ou d'un seul geste.
    let g = fiche(&pool, &m.ctx, &s).await;
    remettre_habituel(&pool, &m.ctx, "secretaire", &g.avant)
        .await
        .expect("habituel");
    assert_eq!(compter(&pool, ECARTS).await, 0);
    let g = fiche(&pool, &m.ctx, &s).await;
    assert_eq!(g.avant, f.avant);
    assert!(!g.ecart);
    let r = regler(&pool, &m.ctx, &s, &g.avant, &g.avant)
        .await
        .expect("rien");
    assert_eq!(r.fait.as_deref(), Some("Rien n'a changé."));
}

#[sqlx::test(migrations = false)]
async fn les_garde_fous(pool: PgPool) {
    let m = preparer(&pool).await;
    let admin = membre(&pool, &m.ctx, "admin", "administrateur").await;
    let sec = membre(&pool, &m.ctx, "sec", "secretaire").await;
    let traces = compter(&pool, TRACES).await;

    assert!(matches!(
        ecran_droits(&pool, &sec, &VueDroits::default()).await,
        Err(Erreur::Interdit { .. })
    ));
    let s = role("secretaire");
    let f = fiche(&pool, &admin, &s).await;
    let r = regler(&pool, &sec, &s, &f.avant, &f.avant).await;
    assert!(matches!(r, Err(Erreur::Interdit { .. })));
    // Son propre rôle, le directeur : montrés, jamais réglés.
    let a = fiche(&pool, &admin, &role("administrateur")).await;
    assert!(a.bloque.expect("bloqué").contains("votre rôle"));
    let r = regler(
        &pool,
        &admin,
        &a.cible,
        &a.avant,
        &avec(&a, &["paiement.annuler"], &[]),
    )
    .await;
    assert_eq!(code(r), "AJUSTEMENT_ROLE_TENU");
    let r = remettre_habituel(&pool, &admin, "administrateur", &a.avant).await;
    assert_eq!(code(r), "AJUSTEMENT_ROLE_TENU");
    let d = fiche(&pool, &admin, &role("directeur")).await;
    let r = regler(&pool, &admin, &d.cible, &d.avant, &[]).await;
    assert_eq!(code(r), "AJUSTEMENT_ROLE_INTERDIT");
    // Ni un droit fixé par le pays, ni un droit de la plateforme, ni un droit sans effet.
    for (p, attendu) in [
        ("reouverture.ouvrir", "PERMISSION_NON_ATTRIBUABLE"),
        ("ecole.gerer", "HORS_ECOLE"),
        ("rien.du_tout", "PERMISSION_INCONNUE"),
        ("portail.notes_consulter", "DROIT_SANS_EFFET"),
        ("absence.saisir_siennes", "DROIT_SANS_EFFET"),
    ] {
        let r = regler(
            &pool,
            &admin,
            &s,
            &f.avant,
            &avec(&f, &[p, "periode.cloturer"], &[]),
        )
        .await;
        assert_eq!(code(r), attendu, "{p}");
    }
    assert_eq!(
        compter(&pool, TRACES).await,
        traces,
        "refusé : rien d'écrit"
    );

    // Sans le droit de voir l'histoire, elle ne se montre pas.
    assert!(liste(&pool, &admin).await.changements.is_some());
    ajuster_permission(
        &pool,
        &m.ctx,
        "administrateur",
        "droits.historique_consulter",
        false,
    )
    .await
    .expect("retiré");
    assert_eq!(liste(&pool, &admin).await.changements, None);
}

#[sqlx::test(migrations = false)]
async fn une_fonction_de_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = creer(&pool, &m.ctx, " Économe  adjoint ", Some("comptable"))
        .await
        .expect("créée");
    let f = e.fiche.expect("ouverte");
    assert_eq!(
        (f.libelle.as_str(), f.fonction, f.ecart),
        ("Économe adjoint", true, false)
    );
    assert_eq!(f.cible, fonction("econome_adjoint"));
    assert_eq!(
        f.avant,
        fiche(&pool, &m.ctx, &role("comptable")).await.avant
    );
    assert_eq!(e.ensuite.expect("suite").ecran, "reglages.personnel");

    // Un nom qui se confond avec un autre est refusé, celui d'un rôle aussi.
    for nom in ["econome ADJOINT", "Secrétaire", "   "] {
        assert!(creer(&pool, &m.ctx, nom, None).await.is_err(), "{nom}");
    }
    // Deux noms différents, un même code possible : l'école n'en sait rien.
    let e = creer(&pool, &m.ctx, "Économe (adjoint)", None)
        .await
        .expect("autre");
    let vide = e.fiche.expect("ouverte");
    assert_eq!(vide.cible, fonction("econome_adjoint_2"));
    assert!(vide.avant.is_empty());

    // Du directeur, elle prend tout sauf ce qui est fixé, le portail et « ses classes ».
    let e = creer(&pool, &m.ctx, "Proviseur", Some("directeur"))
        .await
        .expect("proviseur");
    let p = e.fiche.expect("ouverte");
    assert!(p.avant.contains(&"annee.gerer".to_owned()));
    assert!(!p.avant.iter().any(|x| x == "reouverture.ouvrir"
        || x.starts_with("portail.")
        || x.ends_with("_siennes")));

    // Donnée à quelqu'un, elle agit ; réglée, elle change.
    let sec = membre(&pool, &m.ctx, "sec", "secretaire").await;
    affecter(&pool, &m.ctx, sec.utilisateur_id, &f.cible)
        .await
        .expect("donnée");
    assert!(peut(&pool, &sec, "caisse.valider").await);
    regler(
        &pool,
        &m.ctx,
        &f.cible,
        &f.avant,
        &avec(&f, &["reduction.accorder"], &["caisse.valider"]),
    )
    .await
    .expect("réglée");
    assert!(peut(&pool, &sec, "reduction.accorder").await);
    assert!(!peut(&pool, &sec, "caisse.valider").await);
    definir_permissions_fonction(&pool, &m.ctx, "econome_adjoint", &[])
        .await
        .expect("ailleurs");
    let r = regler(&pool, &m.ctx, &f.cible, &f.avant, &f.avant).await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");

    let e = renommer(
        &pool,
        &m.ctx,
        "econome_adjoint",
        "Économe adjoint",
        "Intendant",
    )
    .await
    .expect("nom");
    assert_eq!(e.fiche.expect("ouverte").libelle, "Intendant");
    let r = renommer(&pool, &m.ctx, "econome_adjoint", "Économe adjoint", "Autre").await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
    let r = renommer(&pool, &m.ctx, "econome_adjoint", "Intendant", "proviseur").await;
    assert_eq!(code(r), "FONCTION_MEME_NOM");
    // Changer seulement la casse de son propre nom reste possible.
    renommer(&pool, &m.ctx, "econome_adjoint", "Intendant", "INTENDANT")
        .await
        .expect("casse");
    let h = liste(&pool, &m.ctx).await.changements.expect("histoire");
    assert_eq!(
        h[0].quoi,
        ["« Intendant » s'appelle maintenant « INTENDANT »"]
    );
    assert!(
        h.iter().any(|c| c.quoi == ["Fonction « Proviseur » créée"]),
        "{h:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn retirer_une_fonction(pool: PgPool) {
    let m = preparer(&pool).await;
    let admin = membre(&pool, &m.ctx, "admin", "administrateur").await;
    let f = creer(&pool, &m.ctx, "Intendant", Some("comptable"))
        .await
        .expect("créée")
        .fiche
        .expect("ouverte");
    affecter(&pool, &m.ctx, admin.utilisateur_id, &f.cible)
        .await
        .expect("donnée");
    // Celle qu'on occupe ne se touche pas.
    let vue = fiche(&pool, &admin, &f.cible).await;
    assert!(vue.bloque.expect("bloqué").contains("votre fonction") && vue.retirer.is_none());
    assert_eq!(
        code(regler(&pool, &admin, &f.cible, &f.avant, &[]).await),
        "FONCTION_OCCUPEE_PAR_SOI"
    );
    assert_eq!(
        code(renommer(&pool, &admin, "intendant", "Intendant", "X").await),
        "FONCTION_OCCUPEE_PAR_SOI"
    );
    assert_eq!(
        code(retirer(&pool, &admin, "intendant").await),
        "FONCTION_OCCUPEE_PAR_SOI"
    );

    // Qui a un autre rôle ne perd pas l'accès ; qui n'a que celle-là est nommé.
    assert!(
        fiche(&pool, &m.ctx, &f.cible)
            .await
            .retirer
            .expect("dit")
            .contains("ne se donnera plus")
    );
    coeur::acces::retirer_affectation(&pool, &m.ctx, admin.utilisateur_id, &role("administrateur"))
        .await
        .expect("retiré");
    let dit = fiche(&pool, &m.ctx, &f.cible).await.retirer.expect("dit");
    assert!(dit.contains("CAMARA admin n'entrera plus"), "{dit}");
    let e = retirer(&pool, &m.ctx, "intendant").await.expect("retirée");
    assert!(e.fonctions.is_empty());
    assert!(
        e.ensuite
            .expect("suite")
            .phrase
            .starts_with("CAMARA admin n'a plus de rôle")
    );
    assert!(!peut(&pool, &admin, "caisse.valider").await);
    assert_eq!(
        e.changements.expect("histoire")[0].quoi,
        ["Fonction « Intendant » retirée"]
    );

    // Le même nom resservi est une fonction neuve : personne ne retrouve d'anciens droits.
    let g = creer(&pool, &m.ctx, "Intendant", Some("comptable"))
        .await
        .expect("neuve")
        .fiche
        .expect("ouverte");
    assert_ne!(g.cible, f.cible);
    assert!(!peut(&pool, &admin, "caisse.valider").await);
}

#[sqlx::test(migrations = false)]
async fn deux_postes_a_la_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    let s = role("secretaire");
    for i in 0..4 {
        let f = fiche(&pool, &m.ctx, &s).await;
        let (x, y) = (
            avec(&f, &["periode.cloturer"], &[]),
            avec(&f, &["dispense.gerer"], &[]),
        );
        let (a, b) = tokio::join!(
            regler(&pool, &m.ctx, &s, &f.avant, &x),
            regler(&pool, &m.ctx, &s, &f.avant, &y)
        );
        assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1, "{a:?} {b:?}");
        let g = fiche(&pool, &m.ctx, &s).await;
        remettre_habituel(&pool, &m.ctx, "secretaire", &g.avant)
            .await
            .expect("habituel");
        let nom = format!("Surveillant {i}");
        let (a, b) = tokio::join!(
            creer(&pool, &m.ctx, &nom, None),
            creer(&pool, &m.ctx, &nom, None)
        );
        assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1, "{a:?} {b:?}");
    }
}
