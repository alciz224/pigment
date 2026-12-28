//! B39 (D-098) : l'écran « Frais et tarifs ».

mod commun;

use coeur::finances::compte::compte;
use coeur::finances::reglages::{
    FicheFrais, FicheReduction, FicheRegle, Montant, Partir, Pour, ajouter_frais, ajouter_regle,
    poser_montants, proposer_dates,
};
use coeur::vues::frais_tarifs::{
    self as ft, EcranFrais, FraisVu, Onglet, VueFrais, ecran_frais, enregistrer,
};
use coeur::{Erreur, Famille};
use commun::notes::{Monde, ouvrir_la_caisse, preparer};
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::{CategorieFrais, Consequence, ModeReduction};
use domaine::finances::{Echeance, Modele};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const NB: &str = "\u{a0}";
const JOUR: Date = date!(2026 - 12 - 10);

fn g(n: &str) -> String {
    format!("{}{NB}GNF", n.replace(' ', NB))
}

fn fiche(libelle: &str, categorie: CategorieFrais, obligatoire: bool) -> FicheFrais {
    FicheFrais {
        libelle: libelle.into(),
        categorie,
        obligatoire,
    }
}

fn niveau(n: &str) -> Pour {
    Pour {
        cycle: None,
        niveau: Some(n.into()),
    }
}

fn sans_date(montant: i64) -> Montant {
    Montant {
        montant,
        echeances: vec![],
    }
}

fn e(libelle: &str, date_limite: Date, montant: i64) -> Echeance {
    Echeance {
        libelle: libelle.into(),
        date_limite,
        montant,
    }
}

async fn voir(pool: &PgPool, m: &Monde) -> EcranFrais {
    ecran_frais(pool, &m.ctx, &VueFrais::default())
        .await
        .expect("écran")
}

fn le<'a>(v: &'a EcranFrais, nom: &str) -> &'a FraisVu {
    v.frais.iter().find(|f| f.libelle == nom).expect("frais")
}

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

#[sqlx::test(migrations = false)]
async fn declarer_chiffrer_et_retirer(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = voir(&pool, &m).await;
    assert!(v.frais.is_empty() && v.peut_chiffrer && v.annees.is_empty());
    assert_eq!(v.onglets[0].detail, "Aucun frais");
    assert_eq!(v.onglets[2].detail, "Aucun mode accepté");
    assert_eq!(
        v.sans_regle,
        Some("Aucune règle : un retard de paiement ne bloque rien.")
    );
    assert_eq!(v.genres.len(), CategorieFrais::TOUTES.len());

    let v = enregistrer(
        &pool,
        &m.ctx,
        Some(m.annee),
        None,
        &fiche(" Scolarité ", CategorieFrais::Scolarite, true),
    )
    .await
    .expect("ajout");
    assert_eq!(
        v.fait.as_deref(),
        Some("Scolarité est ajouté. Il reste à fixer son montant.")
    );
    let s = le(&v, "Scolarité").clone();
    assert_eq!(
        s.alerte.as_deref(),
        Some("Aucun montant : personne ne le doit encore.")
    );
    assert_eq!(s.libres[0].libelle, "Toute l'école");

    // Le même nom, autrement écrit : refusé, et rien n'est écrit.
    let r = enregistrer(
        &pool,
        &m.ctx,
        None,
        None,
        &fiche("scolarite", CategorieFrais::Autre, true),
    )
    .await;
    assert_eq!(code(r), "FRAIS_MEME_NOM");
    assert_eq!(compter(&pool, "SELECT count(*) FROM type_frais").await, 1);

    // Le même montant pour deux niveaux, d'un coup ; les trois élèves sont en CM2.
    let v = ft::poser(
        &pool,
        &m.ctx,
        m.annee,
        s.frais,
        &[niveau("CM1"), niveau("CM2")],
        &Montant {
            montant: 500_000,
            echeances: vec![
                e("Rentrée", date!(2026 - 10 - 31), 300_000),
                e("Janvier", date!(2027 - 01 - 31), 200_000),
            ],
        },
    )
    .await
    .expect("montant");
    let s = le(&v, "Scolarité").clone();
    assert_eq!(s.tarifs.len(), 2);
    assert_eq!(s.tarifs[0].montant, g("500 000"));
    assert_eq!(s.tarifs[0].dates, "En 2 fois : 31/10/2026 et 31/01/2027");
    assert!(s.alerte.is_none());
    assert!(
        s.a_savoir
            .as_deref()
            .is_some_and(|p| p.starts_with("Pas demandé ici : "))
    );
    assert!(!s.libres.iter().any(|p| p.niveau.as_deref() == Some("CM2")));

    // Une portée déjà chiffrée : tout est refusé, même la portée libre.
    let r = poser_montants(
        &pool,
        &m.ctx,
        m.annee,
        s.frais,
        &[niveau("CE2"), niveau("CM2")],
        &sans_date(1),
    )
    .await;
    assert_eq!(code(r), "TARIF_EN_DOUBLE");
    assert_eq!(compter(&pool, "SELECT count(*) FROM tarif").await, 2);

    // Chiffré après les inscriptions : à rattraper en un geste.
    let geste = v.manquants.expect("manquants");
    assert_eq!(
        geste.phrase,
        "Des élèves déjà inscrits n'ont pas encore reçu ces frais : Scolarité (3 élèves)."
    );
    assert_eq!(geste.bouton, "Ajouter ces 3 frais");
    let v = ft::rattraper(&pool, &m.ctx, m.annee)
        .await
        .expect("rattrapé");
    assert_eq!(v.fait.as_deref(), Some("3 frais ajoutés."));
    assert!(v.manquants.is_none());
    let cm2 = le(&v, "Scolarité")
        .tarifs
        .iter()
        .find(|t| t.niveau.as_deref() == Some("CM2"))
        .expect("CM2")
        .clone();
    assert!(!cm2.peut_retirer);
    assert_eq!(
        cm2.deja.as_deref(),
        Some("3 élèves l'ont déjà : ils gardent leur montant et leurs dates.")
    );
    assert_eq!(
        code(ft::retirer_montant(&pool, &m.ctx, m.annee, cm2.tarif, cm2.version).await),
        "TARIF_UTILISE"
    );

    // Une hausse ne touche pas ce qui est déjà dû (D61).
    let v = ft::changer(
        &pool,
        &m.ctx,
        m.annee,
        cm2.tarif,
        cm2.version,
        &sans_date(550_000),
    )
    .await
    .expect("hausse");
    let t = le(&v, "Scolarité").tarifs[1].clone();
    assert_eq!((t.valeur, t.sans_date), (550_000, true));
    assert_eq!(t.dates, "Aucune date : à payer avant la fin de l'année");
    let c = compte(&pool, &m.ctx, m.eleves[0], JOUR)
        .await
        .expect("compte");
    assert_eq!(c.frais[0].montant_initial, 500_000);

    // Le second poste, resté sur l'ancienne version, relit.
    let r = ft::changer(
        &pool,
        &m.ctx,
        m.annee,
        cm2.tarif,
        cm2.version,
        &sans_date(1),
    )
    .await;
    assert_eq!(r.expect_err("périmé").code(), "MODIFIEE_ENTRE_TEMPS");

    // Retiré : plus demandé, toujours dû ; remis par son nom, avec ses montants.
    let s = le(&v, "Scolarité").clone();
    assert!(
        s.retirer.contains("3 élèves le doivent cette année"),
        "{}",
        s.retirer
    );
    let v = ft::activer(&pool, &m.ctx, Some(m.annee), s.frais, s.version, false)
        .await
        .expect("retiré");
    assert!(v.frais.is_empty());
    assert_eq!(v.retires[0].libelle, "Scolarité");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM frais_du WHERE statut = 'actif'"
        )
        .await,
        3
    );
    let r = poser_montants(
        &pool,
        &m.ctx,
        m.annee,
        s.frais,
        &[niveau("CE2")],
        &sans_date(1),
    )
    .await;
    assert_eq!(code(r), "MODIFIEE_ENTRE_TEMPS");
    let v = enregistrer(
        &pool,
        &m.ctx,
        Some(m.annee),
        None,
        &fiche("SCOLARITÉ", CategorieFrais::Scolarite, true),
    )
    .await
    .expect("remis");
    assert_eq!(
        v.fait.as_deref(),
        Some("SCOLARITÉ avait été retiré : il est remis.")
    );
    assert_eq!(v.frais[0].tarifs.len(), 2);
    assert_eq!(compter(&pool, "SELECT count(*) FROM type_frais").await, 1);
}

#[sqlx::test(migrations = false)]
async fn les_dates_font_le_montant(pool: PgPool) {
    let m = preparer(&pool).await;
    let id = ajouter_frais(
        &pool,
        &m.ctx,
        &fiche("Scolarité", CategorieFrais::Scolarite, true),
    )
    .await
    .expect("frais")
    .id;
    let dates = |partir| {
        let (pool, ctx, a) = (pool.clone(), m.ctx, m.annee);
        async move { proposer_dates(&pool, &ctx, a, &Pour::default(), 600_000, &partir).await }
    };
    let v = dates(Partir::Modele(Modele::Tranches { nombre: 3 }))
        .await
        .expect("trois fois");
    assert_eq!(v.iter().map(|x| x.montant).sum::<i64>(), 600_000);
    let v = dates(Partir::Dates(vec![
        e("Un", date!(2026 - 10 - 31), 100),
        e("Deux", date!(2027 - 01 - 31), 200),
    ]))
    .await
    .expect("au nouveau montant");
    assert_eq!(
        v.iter().map(|x| x.montant).collect::<Vec<_>>(),
        [200_000, 400_000]
    );
    // 250 000 en trois, porté à 600 000 : des parts rondes, pas 199 999 (E-149).
    let v = dates(Partir::Dates(vec![
        e("Un", date!(2026 - 10 - 31), 83_333),
        e("Deux", date!(2027 - 01 - 31), 83_333),
        e("Trois", date!(2027 - 04 - 30), 83_334),
    ]))
    .await
    .expect("parts rondes");
    assert_eq!(
        v.iter().map(|x| x.montant).collect::<Vec<_>>(),
        [200_000, 200_000, 200_000]
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM tarif").await, 0);

    let poser = |echeances| {
        let (pool, ctx, a) = (pool.clone(), m.ctx, m.annee);
        async move {
            poser_montants(
                &pool,
                &ctx,
                a,
                id,
                &[Pour::default()],
                &Montant {
                    montant: 600_000,
                    echeances,
                },
            )
            .await
        }
    };
    let r = poser(vec![e("Un", date!(2026 - 10 - 31), 500_000)])
        .await
        .expect_err("incomplet");
    assert_eq!(r.famille(), Famille::Validation);
    assert_eq!(
        r.to_string(),
        format!(
            "Les dates font {} au lieu de {} : il y a {} à ajouter.",
            g("500 000"),
            g("600 000"),
            g("100 000")
        )
    );
    assert_eq!(
        code(poser(vec![e("Un", date!(2029 - 10 - 31), 600_000)]).await),
        "ECHEANCE_HORS_ANNEE"
    );
    let r = poser_montants(&pool, &m.ctx, m.annee, id, &[], &sans_date(5)).await;
    assert_eq!(code(r), "PORTEE_VIDE");
    let r = poser_montants(
        &pool,
        &m.ctx,
        m.annee,
        id,
        &[Pour::default()],
        &sans_date(0),
    )
    .await;
    assert_eq!(code(r), "MONTANT_NON_POSITIF");
    assert_eq!(compter(&pool, "SELECT count(*) FROM tarif").await, 0);
}

/// D-098 : inscription pour qui arrive, réinscription pour qui était là ; jamais les deux.
#[sqlx::test(migrations = false)]
async fn inscription_ou_reinscription(pool: PgPool) {
    let m = preparer(&pool).await;
    let frais = |nom: &'static str, c, montant| {
        let (pool, ctx, a) = (pool.clone(), m.ctx, m.annee);
        async move {
            let id = ajouter_frais(&pool, &ctx, &fiche(nom, c, true))
                .await
                .expect("frais")
                .id;
            if montant > 0 {
                poser_montants(&pool, &ctx, a, id, &[Pour::default()], &sans_date(montant))
                    .await
                    .expect("montant");
            }
        }
    };
    frais("Inscription", CategorieFrais::Inscription, 80_000).await;
    frais("Réinscription", CategorieFrais::Reinscription, 0).await;
    // Bah était dans l'école l'année d'avant.
    executer(
        &pool,
        &format!(
            "WITH a AS (INSERT INTO annee_scolaire (id, ecole_id, annee_id, statut, date_debut, date_fin)
                 SELECT gen_random_uuid(), s.ecole_id, n.id, 'preparation', '2025-10-01', '2026-06-30'
                   FROM annee_scolaire s, annee n WHERE s.id = '{}' AND n.code = '2025-2026'
                 RETURNING id, ecole_id, annee_id)
             INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id, date_entree)
             SELECT gen_random_uuid(), a.ecole_id, a.id, a.annee_id, i.eleve_id, i.cycle_id, i.niveau_id, '2025-10-01'
               FROM a, inscription i WHERE i.id = '{}'",
            m.annee.0, m.eleves[0].0
        ),
    )
    .await;
    let vue = VueFrais {
        annee: Some(m.annee),
        onglet: None,
    };
    let v = ecran_frais(&pool, &m.ctx, &vue).await.expect("écran");
    // La réinscription n'est pas chiffrée : l'inscription reste demandée à tous.
    assert_eq!(le(&v, "Inscription").qui, "Pour tous les élèves");
    assert!(
        v.manquants
            .as_ref()
            .is_some_and(|x| x.phrase.contains("Inscription (3 élèves)"))
    );
    let r = le(&v, "Réinscription");
    poser_montants(
        &pool,
        &m.ctx,
        m.annee,
        r.frais,
        &[Pour::default()],
        &sans_date(50_000),
    )
    .await
    .expect("chiffrée");
    let v = ecran_frais(&pool, &m.ctx, &vue).await.expect("écran");
    assert_eq!(le(&v, "Inscription").qui, "Pour les nouveaux élèves");
    assert_eq!(
        v.manquants.expect("manquants").phrase,
        "Des élèves déjà inscrits n'ont pas encore reçu ces frais : Inscription (2 élèves) et Réinscription (1 élève)."
    );
    ft::rattraper(&pool, &m.ctx, m.annee)
        .await
        .expect("rattrapé");
    let c = compte(&pool, &m.ctx, m.eleves[0], JOUR).await.expect("Bah");
    assert_eq!((c.frais.len(), c.frais[0].montant_initial), (1, 50_000));
    let c = compte(&pool, &m.ctx, m.eleves[1], JOUR)
        .await
        .expect("Camara");
    assert_eq!((c.frais.len(), c.frais[0].montant_initial), (1, 80_000));
}

#[sqlx::test(migrations = false)]
async fn premiere_annee_et_reinscription(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = enregistrer(
        &pool,
        &m.ctx,
        None,
        None,
        &fiche("Réinscription", CategorieFrais::Reinscription, true),
    )
    .await
    .expect("ajout");
    assert!(
        v.frais[0]
            .a_savoir
            .as_deref()
            .is_some_and(|p| p.starts_with("Première année dans l'application"))
    );
}

#[sqlx::test(migrations = false)]
async fn reductions_modes_et_regles(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let a = Some(m.annee);
    let f = |libelle: &str, mode, valeur| FicheReduction {
        libelle: libelle.into(),
        mode,
        valeur,
    };
    let v = ft::reduction(
        &pool,
        &m.ctx,
        a,
        None,
        &f("Fratrie", ModeReduction::Pourcentage, Some(10)),
    )
    .await
    .expect("réduction");
    let r = v.reductions[0].clone();
    assert_eq!(
        (v.onglet, r.detail.as_str()),
        (Onglet::Reductions, "10 % du frais")
    );
    for (nom, valeur, attendu) in [
        ("fratrie", Some(5), "REDUCTION_MEME_NOM"),
        ("Bourse", Some(101), "VALEUR_INVALIDE"),
    ] {
        let x = f(nom, ModeReduction::Pourcentage, valeur);
        assert_eq!(
            code(ft::reduction(&pool, &m.ctx, a, None, &x).await),
            attendu
        );
    }
    let v = ft::reduction(
        &pool,
        &m.ctx,
        a,
        Some((r.reduction, r.version)),
        &f("Fratrie", ModeReduction::Montant, Some(50_000)),
    )
    .await
    .expect("corrigée");
    assert_eq!(v.reductions[0].detail, format!("{} en moins", g("50 000")));
    assert_eq!(
        code(ft::retirer_reduction(&pool, &m.ctx, a, r.reduction, r.version).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let v = ft::retirer_reduction(&pool, &m.ctx, a, r.reduction, v.reductions[0].version)
        .await
        .expect("retirée");
    assert!(v.reductions.is_empty());
    let v = ft::reduction(
        &pool,
        &m.ctx,
        a,
        None,
        &f("Fratrie", ModeReduction::Pourcentage, None),
    )
    .await
    .expect("remise");
    assert_eq!(v.reductions[0].reduction, r.reduction);
    assert_eq!(
        v.reductions[0].detail,
        "Le pourcentage se décide pour chaque élève"
    );

    // Les modes : la liste du pays, ceux de l'école cochés.
    assert_eq!(v.modes.len(), 6);
    assert_eq!(v.modes.iter().filter(|x| x.accepte).count(), 2);
    assert_eq!(
        code(ft::modes(&pool, &m.ctx, a, &[]).await),
        "AU_MOINS_UN_MODE"
    );
    let v = ft::modes(&pool, &m.ctx, a, &["CHEQUE".into()])
        .await
        .expect("modes");
    assert_eq!(v.onglets[2].detail, "1 mode accepté");

    // Les règles.
    let scolarite = v.frais[0].frais;
    let x = |jours, minimum| FicheRegle { jours, minimum };
    let v = ft::regle(
        &pool,
        &m.ctx,
        m.annee,
        Consequence::BloquerDelivranceBulletin,
        Some(scolarite),
        &x(30, Some(50_000)),
    )
    .await
    .expect("règle");
    let r = v.regles[0].clone();
    assert_eq!(r.titre, "Retenir le bulletin");
    assert_eq!(
        r.detail,
        format!(
            "Après 30 jours de retard · Scolarité · à partir de {}",
            g("50 000")
        )
    );
    assert!(v.sans_regle.is_none());
    let deux = ajouter_regle(
        &pool,
        &m.ctx,
        m.annee,
        Consequence::BloquerDelivranceBulletin,
        Some(scolarite),
        &x(1, None),
    )
    .await;
    assert_eq!(code(deux), "REGLE_DEJA_POSEE");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM politique_impaye WHERE jours_apres_echeance = 30"
        )
        .await,
        1
    );
    let v = ft::changer_regle(&pool, &m.ctx, m.annee, r.regle, r.version, &x(0, None))
        .await
        .expect("changée");
    assert_eq!(
        v.regles[0].detail,
        "Dès le premier jour de retard · Scolarité"
    );
    assert_eq!(
        code(ft::changer_regle(&pool, &m.ctx, m.annee, r.regle, r.version, &x(9, None)).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let v = ft::retirer_regle(&pool, &m.ctx, m.annee, r.regle, v.regles[0].version)
        .await
        .expect("retirée");
    assert!(v.regles.is_empty() && v.sans_regle.is_some());
    let v = ft::regle(
        &pool,
        &m.ctx,
        m.annee,
        Consequence::BloquerDelivranceBulletin,
        Some(scolarite),
        &x(7, None),
    )
    .await
    .expect("remise");
    assert_eq!(v.regles[0].jours, 7);
}

#[sqlx::test(migrations = false)]
async fn sans_droit_rien_et_annee_close_figee(pool: PgPool) {
    let m = preparer(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let v = voir(&pool, &m).await;
    let s = v.frais[0].clone();
    let t = s.tarifs[0].clone();
    let prof = membre(&pool, &m.ctx, "+224620000077", "enseignant").await;
    assert_eq!(
        ecran_frais(&pool, &prof, &VueFrais::default())
            .await
            .expect_err("droit")
            .famille(),
        Famille::Interdit
    );
    let avant = "SELECT (SELECT count(*) FROM type_frais) + (SELECT count(*) FROM tarif)
                      + (SELECT count(*) FROM politique_impaye) + (SELECT count(*) FROM type_reduction)
                      + (SELECT coalesce(sum(version), 0) FROM tarif)::bigint
                      + (SELECT coalesce(sum(version), 0) FROM type_frais)::bigint";
    let n = compter(&pool, avant).await;
    let a = m.annee;
    let regle = FicheRegle {
        jours: 1,
        minimum: None,
    };
    let reduction = FicheReduction {
        libelle: "Bourse".into(),
        mode: ModeReduction::Montant,
        valeur: None,
    };
    let tenue = fiche("Tenue", CategorieFrais::Tenue, true);
    for r in [
        ft::enregistrer(&pool, &prof, None, None, &tenue).await,
        ft::enregistrer(&pool, &prof, None, Some((s.frais, s.version)), &tenue).await,
        ft::activer(&pool, &prof, None, s.frais, s.version, false).await,
        ft::poser(&pool, &prof, a, s.frais, &[niveau("CM2")], &sans_date(1)).await,
        ft::changer(&pool, &prof, a, t.tarif, t.version, &sans_date(1)).await,
        ft::retirer_montant(&pool, &prof, a, t.tarif, t.version).await,
        ft::rattraper(&pool, &prof, a).await,
        ft::reduction(&pool, &prof, None, None, &reduction).await,
        ft::modes(&pool, &prof, None, &["CHEQUE".into()]).await,
        ft::regle(&pool, &prof, a, Consequence::Alerte, None, &regle).await,
    ] {
        assert_eq!(r.expect_err("droit").famille(), Famille::Interdit);
    }
    assert_eq!(compter(&pool, avant).await, n);

    cloturer_d_office(&pool, m.annee.0).await;
    let vue = VueFrais {
        annee: Some(a),
        onglet: None,
    };
    let v = ecran_frais(&pool, &m.ctx, &vue).await.expect("lecture");
    assert!(v.ferme.is_some() && !v.peut_chiffrer && v.manquants.is_none());
    for r in [
        ft::poser(&pool, &m.ctx, a, s.frais, &[niveau("CM2")], &sans_date(1)).await,
        ft::changer(&pool, &m.ctx, a, t.tarif, t.version, &sans_date(1)).await,
        ft::regle(&pool, &m.ctx, a, Consequence::Alerte, None, &regle).await,
    ] {
        assert_eq!(code(r), "ANNEE_CLOTUREE");
    }
    assert_eq!(compter(&pool, avant).await, n);
}

/// Deux postes au même instant : un seul frais de ce nom, une seule règle, un seul montant.
#[sqlx::test(migrations = false)]
async fn deux_postes_a_la_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    for i in 0..4 {
        let nom = format!("Tenue {i}");
        let f = fiche(&nom, CategorieFrais::Tenue, true);
        let (a, b) = tokio::join!(
            ajouter_frais(&pool, &m.ctx, &f),
            ajouter_frais(&pool, &m.ctx, &f)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let id = a.as_ref().or(b.as_ref()).expect("un").id;
        assert_eq!(code(a.and(b)), "FRAIS_MEME_NOM");
        let (p, x) = ([Pour::default()], sans_date(10));
        let (a, b) = tokio::join!(
            poser_montants(&pool, &m.ctx, m.annee, id, &p, &x),
            poser_montants(&pool, &m.ctx, m.annee, id, &p, &x)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(code(a.and(b)), "TARIF_EN_DOUBLE");
        let r = FicheRegle {
            jours: 3,
            minimum: None,
        };
        let (a, b) = tokio::join!(
            ajouter_regle(&pool, &m.ctx, m.annee, Consequence::Alerte, Some(id), &r),
            ajouter_regle(&pool, &m.ctx, m.annee, Consequence::Alerte, Some(id), &r)
        );
        assert_ne!(a.is_ok(), b.is_ok());
    }

    // Un autre poste déclare un frais, sans avoir fini : le suivant attend son tour (E-151).
    let mut autre = pool.begin().await.expect("tx");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('types_frais:' || $1::text, 0))")
        .bind(m.ctx.ecole_id.0)
        .execute(&mut *autre)
        .await
        .expect("verrou");
    let f = fiche("Badge", CategorieFrais::Autre, false);
    let attente = std::time::Duration::from_millis(400);
    assert!(
        tokio::time::timeout(attente, ajouter_frais(&pool, &m.ctx, &f))
            .await
            .is_err()
    );
    autre.rollback().await.expect("fin");
    ajouter_frais(&pool, &m.ctx, &f).await.expect("à son tour");
}
