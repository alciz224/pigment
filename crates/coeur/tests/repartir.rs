//! Phase 10, B8 (D-066) : « Répartir dans les classes » — le tableau par niveau, l'aperçu
//! (proposition du moteur, puis ajustements décrits), la confirmation. L'inscription et la
//! répartition sont deux étapes (D96) ; une proposition n'écrit rien (D-019).

mod commun;

use coeur::Famille;
use coeur::scolarite::eleves::EtatCivil;
use coeur::scolarite::guichet::{DemandeGuichet, TuteurSaisi, inscrire_au_guichet};
use coeur::vues::repartir::{DemandeApercu, apercu, confirmer, tableau};
use commun::notes::{Monde, preparer};
use domaine::enums::{LienTutelle, Sexe};
use domaine::id::InscriptionId;
use domaine::repartition::Critere;
use sqlx::PgPool;
use time::macros::date;

async fn inscrire(
    pool: &PgPool,
    m: &Monde,
    nom: &str,
    prenom: &str,
    sexe: Sexe,
    tuteur: bool,
) -> InscriptionId {
    inscrire_au_guichet(
        pool,
        &m.ctx,
        &DemandeGuichet {
            nouveau: Some(EtatCivil {
                nom: nom.into(),
                prenom: prenom.into(),
                sexe,
                date_naissance: Some(date!(2015 - 06 - 10)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            connu: None,
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
            tuteur: tuteur.then(|| TuteurSaisi {
                nom: nom.into(),
                prenom: format!("Parent {prenom}"),
                telephone: None,
                lien: LienTutelle::Mere,
            }),
        },
    )
    .await
    .expect("inscrit")
    .inscription
}

fn demande(
    affectations: Option<Vec<(InscriptionId, Option<domaine::id::ClasseId>)>>,
) -> DemandeApercu {
    DemandeApercu {
        niveau: "CM2".into(),
        serie: None,
        criteres: vec![Critere::FillesGarcons],
        effectif_max: None,
        affectations,
    }
}

async fn non_repartis(pool: &PgPool) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM inscription WHERE classe_id IS NULL AND deleted_at IS NULL"#
    )
    .fetch_one(pool)
    .await
    .expect("compte")
}

#[sqlx::test(migrations = false)]
async fn le_tableau_montre_qui_attend_une_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let t = tableau(&pool, &m.ctx).await.expect("tableau");
    assert_eq!(t.resume, "Tous les inscrits ont une classe.");
    inscrire(&pool, &m, "Sow", "Mamadou", Sexe::Masculin, true).await;
    inscrire(&pool, &m, "Barry", "Oumou", Sexe::Feminin, false).await;
    let t = tableau(&pool, &m.ctx).await.expect("tableau");
    assert_eq!(t.titre, "Répartir dans les classes · 2026-2027");
    assert_eq!(t.resume, "2 élèves attendent une classe.");
    let cm2 = t.niveaux.iter().find(|n| n.niveau == "CM2").expect("CM2");
    assert_eq!(cm2.detail, "2 à placer");
    assert_eq!(
        cm2.sans_contact.as_deref(),
        Some("1 élève sans contact principal : le désigner sur la fiche avant de placer.")
    );
    let classes: Vec<_> = cm2
        .classes
        .iter()
        .map(|c| (c.nom.as_str(), c.detail.as_str()))
        .collect();
    assert_eq!(
        classes,
        [
            ("CM2 A", "3 élèves · 3 F, 0 G"),
            ("CM2 B", "0 élève · 0 F, 0 G")
        ]
    );
    // Deux places dans la salle de CM2 A : trois élèves y sont déjà, c'est signalé (D97, D-104).
    let salle = uuid::Uuid::now_v7();
    sqlx::query("INSERT INTO salle (id, ecole_id, nom, capacite) VALUES ($1, $2, 'Salle 1', 2)")
        .bind(salle)
        .bind(m.ctx.ecole_id.0)
        .execute(&pool)
        .await
        .expect("salle");
    assert_eq!(
        cm2.classes[0].places, None,
        "sans salle, rien n'est inventé"
    );
    sqlx::query("UPDATE classe SET salle_id = $1 WHERE id = $2")
        .bind(salle)
        .bind(m.cm2a.0)
        .execute(&pool)
        .await
        .expect("salle de la classe");
    let t2 = tableau(&pool, &m.ctx).await.expect("tableau");
    let cm2 = t2.niveaux.iter().find(|n| n.niveau == "CM2").expect("CM2");
    let places = cm2.classes[0].places.as_ref().expect("places");
    assert_eq!(
        (places.part, places.libelle.as_str(), places.ton),
        (100, "1 élève de plus que de places", "attention")
    );
    // Les critères de D-019, avec leurs contraires ; l'équilibre filles-garçons coché d'office.
    assert_eq!(t.criteres.len(), Critere::TOUS.len());
    let fg = t
        .criteres
        .iter()
        .find(|c| c.code == "filles_garcons")
        .expect("fg");
    assert!(fg.propose);
    let fr = t
        .criteres
        .iter()
        .find(|c| c.code == "fratrie_separer")
        .expect("fratrie");
    assert_eq!(fr.contraire, Some("fratrie_regrouper"));
    // Réservé à qui répartit.
    let e = tableau(&pool, &m.prof).await.expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
}

#[sqlx::test(migrations = false)]
async fn l_apercu_propose_sans_rien_ecrire_puis_decrit_les_ajustements(pool: PgPool) {
    let m = preparer(&pool).await;
    let sow = inscrire(&pool, &m, "Sow", "Mamadou", Sexe::Masculin, true).await;
    let diallo = inscrire(&pool, &m, "Diallo", "Alpha", Sexe::Masculin, true).await;
    let kaba = inscrire(&pool, &m, "Kaba", "Fanta", Sexe::Feminin, true).await;
    inscrire(&pool, &m, "Barry", "Oumou", Sexe::Feminin, false).await;
    let avant = non_repartis(&pool).await;

    let a = apercu(&pool, &m.ctx, &demande(None), date!(2026 - 12 - 24))
        .await
        .expect("aperçu");
    assert_eq!(
        non_repartis(&pool).await,
        avant,
        "une proposition n'écrit rien"
    );
    assert_eq!(a.a_placer, 3);
    assert_eq!(a.lignes.len(), 3);
    assert!(a.lignes.iter().all(|l| l.classe.is_some()));
    let sow_l = a.lignes.iter().find(|l| l.inscription == sow).expect("sow");
    assert_eq!(sow_l.nom_affiche, "SOW Mamadou");
    assert_eq!(sow_l.detail, "Garçon · 11 ans");
    // CM2 A a 3 filles : les classes les moins remplies d'abord, les garçons vont en CM2 B.
    let b = a.classes.iter().find(|c| c.nom == "CM2 B").expect("B");
    assert_eq!(
        (b.avant.as_str(), b.ajout.as_str()),
        ("Aujourd'hui : 0 élève", "+3")
    );
    assert_eq!(b.apres, "Après : 3 élèves · 1 F, 2 G");
    assert_eq!(
        a.resume,
        "3 élèves placés dans 1 classe : ajuster si besoin, puis confirmer."
    );
    assert_eq!(
        a.a_part,
        ["BARRY Oumou : Pas de contact principal : le désigner sur sa fiche avant de placer."]
    );

    // Ajusté à la main : Kaba en CM2 A, Diallo laissé sans classe ; le moteur décrit.
    let ajuste = vec![(sow, Some(m.cm2b)), (diallo, None), (kaba, Some(m.cm2a))];
    let a = apercu(&pool, &m.ctx, &demande(Some(ajuste)), date!(2026 - 12 - 24))
        .await
        .expect("aperçu");
    assert_eq!(a.a_placer, 2);
    let ca = a.classes.iter().find(|c| c.nom == "CM2 A").expect("A");
    assert_eq!(
        (ca.ajout.as_str(), ca.apres.as_str()),
        ("+1", "Après : 4 élèves · 4 F, 0 G")
    );
    assert!(
        a.lignes
            .iter()
            .any(|l| l.inscription == diallo && l.classe.is_none())
    );
    assert_eq!(
        a.resume,
        "2 élèves placés dans 2 classes : ajuster si besoin, puis confirmer."
    );

    // Confirmer : placés, comptés par classe ; le reste attend toujours.
    let f = confirmer(&pool, &m.ctx, &[(sow, m.cm2b), (kaba, m.cm2a)])
        .await
        .expect("confirmé");
    assert_eq!(f.titre, "2 élèves placés.");
    assert_eq!(
        f.details,
        ["CM2 A : 1 élève de plus", "CM2 B : 1 élève de plus"]
    );
    assert!(f.refus.is_empty());
    assert_eq!(non_repartis(&pool).await, avant - 2);
    let t = tableau(&pool, &m.ctx).await.expect("tableau");
    assert_eq!(t.resume, "2 élèves attendent une classe.");
}

#[sqlx::test(migrations = false)]
async fn confirmer_dit_chaque_refus_par_son_nom(pool: PgPool) {
    let m = preparer(&pool).await;
    let sow = inscrire(&pool, &m, "Sow", "Mamadou", Sexe::Masculin, true).await;
    let barry = inscrire(&pool, &m, "Barry", "Oumou", Sexe::Feminin, false).await;
    let f = confirmer(&pool, &m.ctx, &[(sow, m.cm2b), (barry, m.cm2b)])
        .await
        .expect("bilan");
    assert_eq!(f.titre, "1 élève placé.");
    assert_eq!(f.refus.len(), 1, "{:?}", f.refus);
    assert!(f.refus[0].starts_with("BARRY Oumou : "), "{:?}", f.refus);
    // Effectif maximum : plus de place, dit dans l'aperçu.
    let kaba = inscrire(&pool, &m, "Kaba", "Fanta", Sexe::Feminin, true).await;
    let a = apercu(
        &pool,
        &m.ctx,
        &DemandeApercu {
            effectif_max: Some(1),
            ..demande(None)
        },
        date!(2026 - 12 - 24),
    )
    .await
    .expect("aperçu");
    let l = a
        .lignes
        .iter()
        .find(|l| l.inscription == kaba)
        .expect("kaba");
    assert_eq!(l.classe, None);
    assert_eq!(
        l.raison.as_deref(),
        Some("Plus de place : les classes ont atteint l'effectif maximum.")
    );
    // Réservé à qui répartit.
    let e = confirmer(&pool, &m.prof, &[(kaba, m.cm2b)])
        .await
        .expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
}
