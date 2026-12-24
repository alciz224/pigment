//! Phase 10, B7 (D-065) : le guichet d'inscription — formulaire tout prêt, élèves semblables,
//! inscrire + tuteur + classe en une seule transaction.

mod commun;

use coeur::Famille;
use coeur::scolarite::eleves::EtatCivil;
use coeur::scolarite::guichet::{
    DemandeGuichet, TuteurSaisi, formulaire, inscrire_au_guichet, semblables,
};
use commun::notes::preparer;
use domaine::enums::{LienTutelle, Sexe};
use sqlx::PgPool;
use time::macros::date;

fn sow(classe: Option<domaine::id::ClasseId>, telephone: Option<&str>) -> DemandeGuichet {
    DemandeGuichet {
        nouveau: Some(EtatCivil {
            nom: "Sow".into(),
            prenom: "Mamadou".into(),
            sexe: Sexe::Masculin,
            date_naissance: Some(date!(2015 - 06 - 10)),
            lieu_naissance: Some("Labé".into()),
            nom_pere: None,
            nom_mere: None,
        }),
        connu: None,
        niveau: "CM2".into(),
        serie: None,
        classe,
        date_entree: None,
        redoublant: false,
        tuteur: Some(TuteurSaisi {
            nom: "Sow".into(),
            prenom: "Kadiatou".into(),
            telephone: telephone.map(Into::into),
            lien: LienTutelle::Mere,
        }),
    }
}

async fn nombre(pool: &PgPool, table: &str) -> i64 {
    // Noms de tables écrits dans ce test seulement.
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .expect("compte")
}

#[sqlx::test(migrations = false)]
async fn le_formulaire_se_lit_tout_pret(pool: PgPool) {
    let m = preparer(&pool).await;
    let f = formulaire(&pool, &m.ctx, date!(2026 - 12 - 24))
        .await
        .expect("formulaire");
    assert_eq!(f.titre, "Inscrire un élève · 2026-2027");
    assert!(f.bloque.is_none() && f.peut_placer);
    let cm2 = f.niveaux.iter().find(|n| n.code == "CM2").expect("CM2");
    let classes: Vec<_> = cm2.classes.iter().map(|c| c.libelle.as_str()).collect();
    assert_eq!(classes, ["CM2 A · 3 élèves", "CM2 B · 0 élève"]);
    assert_eq!(f.liens[0].libelle, "Mère");
    assert_eq!(f.date_entree, date!(2026 - 12 - 24));
    // Avant l'année : la date proposée est son début.
    let avant = formulaire(&pool, &m.ctx, date!(2026 - 08 - 01))
        .await
        .expect("avant");
    assert_eq!(avant.date_entree, date!(2026 - 10 - 01));
    // Le professeur n'inscrit pas.
    assert_eq!(
        formulaire(&pool, &m.prof, date!(2026 - 12 - 24))
            .await
            .map(|_| ())
            .expect_err("prof")
            .famille(),
        Famille::Interdit
    );
}

#[sqlx::test(migrations = false)]
async fn inscrire_au_guichet_fait_tout_en_une_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    let avant = (
        nombre(&pool, "eleve").await,
        nombre(&pool, "tuteur").await,
        nombre(&pool, "tutelle").await,
    );
    let r = inscrire_au_guichet(&pool, &m.ctx, &sow(Some(m.cm2b), Some("622 11 22 33")))
        .await
        .expect("inscrire");
    assert_eq!(r.titre, "SOW Mamadou est inscrit.");
    assert!(r.details[0].starts_with("Matricule "), "{:?}", r.details);
    assert!(
        r.details
            .contains(&"Contact : SOW Kadiatou, mère".to_owned()),
        "{:?}",
        r.details
    );
    assert!(
        r.details.contains(&"En CM2 B".to_owned()),
        "{:?}",
        r.details
    );
    let (classe, principal): (Option<uuid::Uuid>, bool) = sqlx::query_as(
        "SELECT i.classe_id, t.contact_principal FROM inscription i
           JOIN tutelle t ON t.inscription_id = i.id WHERE i.id = $1",
    )
    .bind(r.inscription.0)
    .fetch_one(&pool)
    .await
    .expect("lu");
    assert_eq!((classe, principal), (Some(m.cm2b.0), true));
    assert_eq!(
        (
            nombre(&pool, "eleve").await,
            nombre(&pool, "tuteur").await,
            nombre(&pool, "tutelle").await
        ),
        (avant.0 + 1, avant.1 + 1, avant.2 + 1)
    );

    // Son frère, même mère, même téléphone : la fiche du tuteur est reprise, pas doublée.
    let mut frere = sow(None, Some("+224622112233"));
    if let Some(e) = frere.nouveau.as_mut() {
        e.prenom = "Ibrahima".into();
    }
    let f = inscrire_au_guichet(&pool, &m.ctx, &frere)
        .await
        .expect("frère");
    assert!(
        f.details
            .contains(&"Sans classe : à placer à la répartition".to_owned())
    );
    assert_eq!(nombre(&pool, "tuteur").await, avant.1 + 1);

    // Les semblables : SOW Mamadou est connu, et déjà inscrit cette année.
    let s = semblables(&pool, &m.ctx, "sow", "mamadou")
        .await
        .expect("semblables");
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].nom_affiche, "SOW Mamadou");
    assert!(s[0].deja_inscrit);
    assert_eq!(s[0].deja.as_deref(), Some("Déjà inscrit cette année"));
    assert!(
        s[0].detail.starts_with("né le 10/06/2015 · CM2 B · "),
        "{}",
        s[0].detail
    );
    assert!(
        semblables(&pool, &m.ctx, "s", "")
            .await
            .expect("court")
            .is_empty()
    );
}

#[sqlx::test(migrations = false)]
async fn un_refus_ne_laisse_rien_a_moitie(pool: PgPool) {
    let m = preparer(&pool).await;
    let avant = (
        nombre(&pool, "eleve").await,
        nombre(&pool, "tuteur").await,
        nombre(&pool, "inscription").await,
    );
    // Une classe d'un autre niveau : le placement est refusé, et rien n'est écrit.
    let mut d = sow(Some(m.cm2a), Some("622 11 22 33"));
    d.niveau = "CP1".into();
    let e = inscrire_au_guichet(&pool, &m.ctx, &d)
        .await
        .expect_err("refus");
    assert_ne!(e.famille(), Famille::Interdit, "{e:?}");
    assert_eq!(
        (
            nombre(&pool, "eleve").await,
            nombre(&pool, "tuteur").await,
            nombre(&pool, "inscription").await
        ),
        avant
    );
    // Un téléphone mal tapé : refusé avant toute écriture.
    let e = inscrire_au_guichet(&pool, &m.ctx, &sow(None, Some("12")))
        .await
        .expect_err("téléphone");
    assert_eq!(e.famille(), Famille::Validation);
    // Ni nouveau ni connu.
    let mut vide = sow(None, None);
    vide.nouveau = None;
    assert_eq!(
        inscrire_au_guichet(&pool, &m.ctx, &vide)
            .await
            .expect_err("vide")
            .code(),
        "ELEVE_A_PRECISER"
    );
    assert_eq!(nombre(&pool, "eleve").await, avant.0);
    // Le professeur n'inscrit pas.
    assert_eq!(
        inscrire_au_guichet(&pool, &m.prof, &sow(None, None))
            .await
            .expect_err("prof")
            .famille(),
        Famille::Interdit
    );
}

#[sqlx::test(migrations = false)]
async fn un_ancien_eleve_se_reinscrit_sans_nouvelle_fiche(pool: PgPool) {
    let m = preparer(&pool).await;
    let eleve: uuid::Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(m.eleves[0].0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    // Déjà inscrite cette année : refus clair, rien d'écrit.
    let d = DemandeGuichet {
        nouveau: None,
        connu: Some(domaine::id::EleveId(eleve)),
        tuteur: None,
        classe: None,
        ..sow(None, None)
    };
    let e = inscrire_au_guichet(&pool, &m.ctx, &d)
        .await
        .expect_err("déjà");
    assert_eq!(e.famille(), Famille::Metier, "{e:?}");
}
