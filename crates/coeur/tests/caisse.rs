//! Finances, sous-étape F3 : paiements, reçus, annulation, arrêté de caisse (SERVICES.md
//! « Sous-étape F3 »).

mod commun;

use coeur::contexte::Contexte;
use coeur::finances::caisse::{
    DemandePaiement, annuler_paiement, arreter_caisse, arretes, caisse_du_jour, encaisser,
    imprimer_recu, paiements, recu, repartition_proposee, valider_arrete,
};
use coeur::finances::compte::compte;
use coeur::finances::eleves::{annuler_frais, rattraper_frais};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_echeancier,
    poser_tarif,
};
use coeur::{Erreur, Famille};
use commun::notes::{Monde, code, preparer};
use commun::{cloturer_d_office, compter, executer, membre, refus};
use domaine::enums::{CategorieFrais, StatutArrete, StatutPaiement};
use domaine::finances::{Echeance, Ligne};
use domaine::id::{AppareilId, FraisId, InscriptionId, PaiementId, TuteurId};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};

/// Scolarité obligatoire de 600 000 en trois fois (octobre, janvier, avril) ; l'école
/// accepte les espèces et Orange Money (avec numéro de transaction).
async fn ouvrir(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    declarer_type_frais(
        pool,
        &m.ctx,
        &DemandeTypeFrais {
            code: "SCOLARITE".into(),
            libelle: "Scolarité".into(),
            categorie: CategorieFrais::Scolarite,
            obligatoire: true,
        },
    )
    .await
    .expect("type");
    let t = poser_tarif(
        pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 600_000,
        },
    )
    .await
    .expect("tarif");
    let e = |libelle: &str, date_limite: Date| Echeance {
        libelle: libelle.into(),
        date_limite,
        montant: 200_000,
    };
    poser_echeancier(
        pool,
        &m.ctx,
        t.id,
        t.version,
        &[
            e("Octobre", date!(2026 - 10 - 31)),
            e("Janvier", date!(2027 - 01 - 31)),
            e("Avril", date!(2027 - 04 - 30)),
        ],
    )
    .await
    .expect("échéancier");
    rattraper_frais(pool, &m.ctx, m.annee)
        .await
        .expect("rattrapage");
    accepter_modes(pool, &m.ctx, &["ESPECES".into(), "ORANGE_MONEY".into()])
        .await
        .expect("modes");
    m
}

fn aujourd_hui() -> Date {
    OffsetDateTime::now_utc().date()
}

async fn scolarite(pool: &PgPool, m: &Monde, i: InscriptionId) -> FraisId {
    compte(pool, &m.ctx, i, date!(2026 - 12 - 01))
        .await
        .expect("compte")
        .frais[0]
        .id
}

async fn verse(pool: &PgPool, m: &Monde, i: InscriptionId) -> i64 {
    compte(pool, &m.ctx, i, date!(2026 - 12 - 01))
        .await
        .expect("compte")
        .verse
}

fn demande(m: &Monde, date: Date, mode: &str, lignes: &[(FraisId, i64)]) -> DemandePaiement {
    DemandePaiement {
        annee: m.annee,
        date: Some(date),
        montant: lignes.iter().map(|l| l.1).sum(),
        mode: mode.into(),
        reference: None,
        payeur: "Mamadou Bah".into(),
        tuteur: None,
        lignes: lignes
            .iter()
            .map(|&(frais, montant)| Ligne { frais, montant })
            .collect(),
    }
}

async fn appareil(pool: &PgPool, m: &Monde, code: &str, kind: &str) -> Contexte {
    let id = commun::id();
    executer(
        pool,
        &format!(
            "INSERT INTO appareil (id, ecole_id, nom, code, type)
             VALUES ('{id}', '{}', 'Appareil {code}', '{code}', '{kind}')",
            m.ctx.ecole_id.0
        ),
    )
    .await;
    Contexte {
        appareil_id: AppareilId(id),
        ..m.ctx
    }
}

/// Exécute des instructions dans une même transaction : le refus vient à la fin, quand la
/// base vérifie les comptes (contraintes différées).
async fn refus_tx(pool: &PgPool, sqls: &[String]) -> Erreur {
    let mut tx = pool.begin().await.expect("tx");
    for s in sqls {
        if let Err(e) = sqlx::query(sqlx::AssertSqlSafe(s.clone()))
            .execute(&mut *tx)
            .await
        {
            return Erreur::from(e);
        }
    }
    match tx.commit().await {
        Ok(()) => panic!("la transaction aurait dû être refusée"),
        Err(e) => Erreur::from(e),
    }
}

async fn version(pool: &PgPool, m: &Monde, p: PaiementId) -> i64 {
    recu(pool, &m.ctx, p).await.expect("reçu").version
}

// --- Encaisser ---------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn encaisser_donne_un_recu_numerote(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let (fa, fb) = (scolarite(&pool, &m, a).await, scolarite(&pool, &m, b).await);
    // École sans code officiel : les lettres de son nom ; l'appareil ; l'année ; la séquence.
    let p1 = encaisser(
        &pool,
        &m.ctx,
        &demande(&m, date!(2026 - 11 - 02), "especes", &[(fa, 200_000)]),
    )
    .await
    .expect("premier");
    assert_eq!(p1.numero, "GROUPE-SRV-2026-0001");
    assert_eq!(p1.montant_en_lettres, "deux cent mille francs guinéens");
    // Un reçu pour deux enfants d'une même famille.
    let p2 = encaisser(
        &pool,
        &m.ctx,
        &demande(
            &m,
            date!(2026 - 11 - 03),
            "ESPECES",
            &[(fa, 100_000), (fb, 200_000)],
        ),
    )
    .await
    .expect("deux élèves");
    assert_eq!(p2.numero, "GROUPE-SRV-2026-0002");
    assert_eq!(
        (verse(&pool, &m, a).await, verse(&pool, &m, b).await),
        (300_000, 200_000)
    );
    let c = compte(&pool, &m.ctx, a, date!(2026 - 12 - 01))
        .await
        .expect("compte");
    assert_eq!((c.restant, c.impaye), (300_000, 0), "octobre est réglé");
    // Chaque appareil du bureau a sa propre séquence (D148).
    let poste = appareil(&pool, &m, "P01", "poste").await;
    let mut d = demande(&m, date!(2026 - 11 - 04), "ORANGE_MONEY", &[(fb, 50_000)]);
    d.reference = Some(" OM-123456 ".into());
    let p3 = encaisser(&pool, &poste, &d).await.expect("poste");
    assert_eq!(p3.numero, "GROUPE-P01-2026-0001");
    // Le reçu : ses lignes, qui a payé, qui a encaissé ; la deuxième impression est un duplicata.
    let r = recu(&pool, &m.ctx, p2.id).await.expect("reçu");
    assert_eq!(
        (
            r.montant,
            r.lignes.len(),
            r.payeur.as_str(),
            r.statut,
            r.impressions,
            r.duplicata
        ),
        (300_000, 2, "Mamadou Bah", StatutPaiement::Valide, 0, false)
    );
    assert_eq!(r.mode, "Espèces");
    assert_eq!(
        recu(&pool, &m.ctx, p3.id).await.expect("reçu").reference,
        Some("OM-123456".into())
    );
    let i1 = imprimer_recu(&pool, &m.ctx, p2.id)
        .await
        .expect("impression");
    assert_eq!((i1.impressions, i1.duplicata), (1, false));
    let i2 = imprimer_recu(&pool, &m.ctx, p2.id)
        .await
        .expect("réimpression");
    assert_eq!((i2.impressions, i2.duplicata), (2, true));
    // La liste, les plus récents d'abord.
    let l = paiements(
        &pool,
        &m.ctx,
        m.annee,
        date!(2026 - 11 - 01),
        date!(2026 - 11 - 30),
    )
    .await
    .expect("liste");
    assert_eq!(
        l.iter().map(|p| p.numero.as_str()).collect::<Vec<_>>(),
        [
            "GROUPE-P01-2026-0001",
            "GROUPE-SRV-2026-0002",
            "GROUPE-SRV-2026-0001"
        ]
    );
    // Auteur et appareil sur tout ce qui est écrit.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM paiement WHERE modifie_par IS NULL OR appareil_id IS NULL
                OR encaisse_par IS NULL"
        )
        .await
            + compter(
                &pool,
                "SELECT count(*) FROM paiement_ligne WHERE modifie_par IS NULL OR appareil_id IS NULL"
            )
            .await,
        0
    );
    // La base fige le paiement et ses lignes, et ne les efface jamais.
    for sql in [
        "UPDATE paiement SET montant = 1",
        "UPDATE paiement SET payeur_nom = 'Autre'",
        "UPDATE paiement SET impressions = 0",
        "UPDATE paiement_ligne SET montant = 1",
        "DELETE FROM paiement_ligne",
        "DELETE FROM paiement",
    ] {
        assert_eq!(refus(&pool, sql).await.code(), "PAIEMENT_FIGE", "{sql}");
    }
}

#[sqlx::test(migrations = false)]
async fn un_telephone_n_encaisse_pas(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let fa = scolarite(&pool, &m, m.eleves[0]).await;
    let telephone = appareil(&pool, &m, "T01", "mobile").await;
    let r = encaisser(
        &pool,
        &telephone,
        &demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(fa, 1_000)]),
    )
    .await;
    assert_eq!(
        r.as_ref().map_err(|e| (e.famille(), e.code())).err(),
        Some((Famille::Metier, "ENCAISSEMENT_AU_BUREAU"))
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM paiement").await, 0);
    // La base aussi : un paiement venu d'un téléphone (par la synchronisation par exemple).
    encaisser(
        &pool,
        &m.ctx,
        &demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(fa, 1_000)]),
    )
    .await
    .expect("au bureau");
    assert_eq!(
        refus(
            &pool,
            &format!(
                "INSERT INTO paiement (id, ecole_id, annee_scolaire_id, numero_recu, appareil_code,
                                       sequence, date_paiement, montant, mode_paiement_id,
                                       payeur_nom, encaisse_par, modifie_par, appareil_id)
                 SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, 'X-T01-1', 'T01', 1,
                        date_paiement, montant, mode_paiement_id, payeur_nom, encaisse_par,
                        modifie_par, '{}'
                   FROM paiement",
                telephone.appareil_id.0
            )
        )
        .await
        .code(),
        "ENCAISSEMENT_AU_BUREAU"
    );
}

#[sqlx::test(migrations = false)]
async fn les_refus_de_l_encaissement(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let (fa, fc) = (
        scolarite(&pool, &m, m.eleves[0]).await,
        scolarite(&pool, &m, m.eleves[2]).await,
    );
    let jour = date!(2026 - 11 - 02);
    let ok = || demande(&m, jour, "ESPECES", &[(fa, 100_000)]);
    let essai = |d: DemandePaiement| {
        let pool = pool.clone();
        let ctx = m.ctx;
        async move {
            let e = encaisser(&pool, &ctx, &d).await.expect_err("refus");
            (e.famille(), e.code().to_owned())
        }
    };
    let v = |c: &str| (Famille::Validation, c.to_owned());
    let mut d = ok();
    d.mode = "VIREMENT".into();
    assert_eq!(essai(d).await, v("MODE_NON_ACCEPTE"));
    let mut d = ok();
    d.mode = "ORANGE_MONEY".into();
    d.reference = Some("  ".into());
    assert_eq!(essai(d).await, v("REFERENCE_OBLIGATOIRE"));
    let mut d = ok();
    d.montant = 0;
    assert_eq!(essai(d).await, v("MONTANT_NON_POSITIF"));
    let mut d = ok();
    d.payeur = " ".into();
    assert_eq!(essai(d).await, v("PAYEUR_OBLIGATOIRE"));
    let mut d = ok();
    d.date = Some(date!(2027 - 07 - 15));
    assert_eq!(essai(d).await, v("DATE_HORS_ANNEE"));
    let mut d = ok();
    d.lignes.clear();
    assert_eq!(essai(d).await, v("LIGNES_OBLIGATOIRES"));
    let mut d = ok();
    d.montant = 150_000;
    assert_eq!(essai(d).await, v("PAIEMENT_INCOMPLET"));
    assert_eq!(
        essai(demande(&m, jour, "ESPECES", &[(fa, 1_000), (fa, 1_000)])).await,
        v("LIGNE_EN_DOUBLE")
    );
    assert_eq!(
        essai(demande(
            &m,
            jour,
            "ESPECES",
            &[(FraisId(commun::id()), 1_000)]
        ))
        .await,
        v("FRAIS_INCONNU")
    );
    assert_eq!(
        essai(demande(&m, jour, "ESPECES", &[(fa, 600_001)])).await,
        v("TROP_PERCU")
    );
    let mut d = ok();
    d.tuteur = Some(TuteurId(commun::id()));
    assert_eq!(essai(d).await, v("TUTEUR_INCONNU"));
    // Un frais annulé n'a plus rien à payer.
    let c = compte(&pool, &m.ctx, m.eleves[2], date!(2026 - 12 - 01))
        .await
        .expect("compte");
    annuler_frais(&pool, &m.ctx, fc, c.frais[0].version, "Erreur de saisie")
        .await
        .expect("annuler");
    assert_eq!(
        essai(demande(&m, jour, "ESPECES", &[(fc, 1_000)])).await,
        (Famille::Metier, "FRAIS_ANNULE".to_owned())
    );
    // Sans le droit.
    assert_eq!(code(encaisser(&pool, &m.prof, &ok()).await), "INTERDIT");
    // Rien n'a été écrit.
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM paiement").await
            + compter(&pool, "SELECT count(*) FROM paiement_ligne").await,
        0
    );
    // La base refuse le trop-perçu et le reçu dont les lignes ne font pas le montant.
    encaisser(&pool, &m.ctx, &ok()).await.expect("encaissé");
    let copie = |montant: i64, sequence: i32| {
        format!(
            "INSERT INTO paiement (id, ecole_id, annee_scolaire_id, numero_recu, appareil_code,
                                   sequence, date_paiement, montant, mode_paiement_id,
                                   payeur_nom, encaisse_par, modifie_par, appareil_id)
             SELECT '{}', ecole_id, annee_scolaire_id, 'X-{sequence}', appareil_code, {sequence},
                    date_paiement, {montant}, mode_paiement_id, payeur_nom, encaisse_par,
                    modifie_par, appareil_id
               FROM paiement",
            uuid::Uuid::from_u128(sequence as u128)
        )
    };
    let ligne = |montant: i64, sequence: i32| {
        format!(
            "INSERT INTO paiement_ligne (id, ecole_id, annee_scolaire_id, paiement_id, frais_du_id,
                                         montant, modifie_par, appareil_id)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, '{}', '{}', {montant},
                    modifie_par, appareil_id
               FROM paiement WHERE sequence = 1",
            uuid::Uuid::from_u128(sequence as u128),
            fa.0
        )
    };
    assert_eq!(
        refus_tx(&pool, &[copie(500_001, 90), ligne(500_001, 90)])
            .await
            .code(),
        "TROP_PERCU"
    );
    assert_eq!(
        refus_tx(&pool, &[copie(5_000, 91), ligne(4_000, 91)])
            .await
            .code(),
        "PAIEMENT_INCOMPLET"
    );
    assert_eq!(
        refus_tx(&pool, &[copie(5_000, 92)]).await.code(),
        "PAIEMENT_INCOMPLET",
        "un reçu sans ligne"
    );
}

#[sqlx::test(migrations = false)]
async fn la_repartition_proposee_regle_le_plus_ancien_d_abord(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let (fa, fb) = (scolarite(&pool, &m, a).await, scolarite(&pool, &m, b).await);
    // A a réglé octobre : sa plus ancienne échéance ouverte est janvier ; B doit octobre.
    encaisser(
        &pool,
        &m.ctx,
        &demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(fa, 200_000)]),
    )
    .await
    .expect("octobre");
    let r = repartition_proposee(&pool, &m.ctx, &[a, b], 700_000)
        .await
        .expect("proposée");
    assert_eq!(
        r.lignes
            .iter()
            .map(|l| (l.frais, l.inscription, l.montant))
            .collect::<Vec<_>>(),
        [(fb, b, 600_000), (fa, a, 100_000)]
    );
    assert_eq!(r.reste_a_placer, 0);
    let r = repartition_proposee(&pool, &m.ctx, &[a, b], 1_200_000)
        .await
        .expect("trop");
    assert_eq!(r.reste_a_placer, 200_000, "le surplus ne se place pas");
    // Une proposition : rien n'est écrit, et elle s'encaisse telle quelle.
    assert_eq!(compter(&pool, "SELECT count(*) FROM paiement").await, 1);
    let lignes: Vec<(FraisId, i64)> = repartition_proposee(&pool, &m.ctx, &[a, b], 700_000)
        .await
        .expect("proposée")
        .lignes
        .iter()
        .map(|l| (l.frais, l.montant))
        .collect();
    encaisser(
        &pool,
        &m.ctx,
        &demande(&m, date!(2026 - 11 - 03), "ESPECES", &lignes),
    )
    .await
    .expect("encaissée");
    assert_eq!(
        (verse(&pool, &m, a).await, verse(&pool, &m, b).await),
        (300_000, 600_000)
    );
    assert_eq!(
        code(repartition_proposee(&pool, &m.prof, &[a], 1_000).await),
        "INTERDIT"
    );
}

// --- Annuler -------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn annuler_un_paiement(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let a = m.eleves[0];
    let fa = scolarite(&pool, &m, a).await;
    let secretaire = membre(&pool, &m.ctx, "622000201", "secretaire").await;
    let comptable = membre(&pool, &m.ctx, "622000202", "comptable").await;
    let p = encaisser(
        &pool,
        &secretaire,
        &demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(fa, 200_000)]),
    )
    .await
    .expect("encaissé")
    .id;
    let v = version(&pool, &m, p).await;
    // Un frais payé ne s'annule pas : annuler d'abord le paiement.
    let c = compte(&pool, &m.ctx, a, date!(2026 - 12 - 01))
        .await
        .expect("compte");
    assert_eq!(
        code(annuler_frais(&pool, &m.ctx, fa, c.frais[0].version, "Erreur").await),
        "FRAIS_PAYE"
    );
    assert_eq!(
        refus(
            &pool,
            &format!(
                "UPDATE frais_du SET statut = 'annule', motif_annulation = 'x', annule_le = now()
                  WHERE id = '{}'",
                fa.0
            )
        )
        .await
        .code(),
        "FRAIS_PAYE",
        "la base aussi"
    );
    assert_eq!(
        code(annuler_paiement(&pool, &secretaire, p, v, "  ").await),
        "MOTIF_OBLIGATOIRE"
    );
    // Le paiement d'un autre demande `paiement.annuler`, que le comptable n'a pas.
    assert_eq!(
        code(annuler_paiement(&pool, &comptable, p, v, "Erreur de montant").await),
        "INTERDIT"
    );
    assert_eq!(
        code(annuler_paiement(&pool, &secretaire, p, v + 1, "Erreur de montant").await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Le sien, pas encore arrêté : la secrétaire l'annule elle-même.
    annuler_paiement(&pool, &secretaire, p, v, "Erreur de montant")
        .await
        .expect("annulé");
    let r = recu(&pool, &m.ctx, p).await.expect("toujours lisible");
    assert_eq!(
        (r.statut, r.motif_annulation.as_deref()),
        (StatutPaiement::Annule, Some("Erreur de montant"))
    );
    assert_eq!(verse(&pool, &m, a).await, 0, "le frais redevient dû");
    assert_eq!(
        code(annuler_paiement(&pool, &m.ctx, p, r.version, "Encore").await),
        "PAIEMENT_DEJA_ANNULE"
    );
    // Annulé, il ne revient pas ; il ne compte plus dans la caisse.
    assert_eq!(
        refus(&pool, "UPDATE paiement SET statut = 'valide'")
            .await
            .code(),
        "PAIEMENT_FIGE"
    );
    let caisse = caisse_du_jour(&pool, &secretaire, m.annee, date!(2026 - 11 - 02))
        .await
        .expect("caisse");
    assert_eq!(caisse.totaux.paiements, 0);
    // Le frais n'a plus de paiement valide : il s'annule.
    let c = compte(&pool, &m.ctx, a, date!(2026 - 12 - 01))
        .await
        .expect("compte");
    annuler_frais(&pool, &m.ctx, fa, c.frais[0].version, "Erreur")
        .await
        .expect("frais annulé");
}

#[sqlx::test(migrations = false)]
async fn apres_la_cloture_le_recu_et_les_arrieres(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let fa = scolarite(&pool, &m, m.eleves[0]).await;
    let p = encaisser(
        &pool,
        &m.ctx,
        &demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(fa, 200_000)]),
    )
    .await
    .expect("encaissé")
    .id;
    cloturer_d_office(&pool, m.annee.0).await;
    let r = imprimer_recu(&pool, &m.ctx, p).await.expect("réimpression");
    assert_eq!(r.impressions, 1);
    // F4 : une année close reste payable (arriérés, D143) et ses paiements s'annulent ;
    // ses frais, eux, restent figés.
    encaisser(
        &pool,
        &m.ctx,
        &demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(fa, 1_000)]),
    )
    .await
    .expect("payé après la clôture");
    let v = version(&pool, &m, p).await;
    annuler_paiement(&pool, &m.ctx, p, v, "Erreur")
        .await
        .expect("annulé après la clôture");
    let c = compte(&pool, &m.ctx, m.eleves[0], date!(2026 - 12 - 01))
        .await
        .expect("compte");
    assert_eq!(c.verse, 1_000);
    assert_eq!(
        code(annuler_frais(&pool, &m.ctx, fa, c.frais[0].version, "Erreur").await),
        "ANNEE_CLOTUREE"
    );
}

// --- Arrêté de caisse ------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn l_arrete_de_caisse(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let (fa, fb) = (scolarite(&pool, &m, a).await, scolarite(&pool, &m, b).await);
    let secretaire = membre(&pool, &m.ctx, "622000201", "secretaire").await;
    let comptable = membre(&pool, &m.ctx, "622000202", "comptable").await;
    let jour = aujourd_hui();
    let paye = |ctx: Contexte, date: Date, mode: &str, f: FraisId, montant: i64| {
        let pool = pool.clone();
        let mut d = demande(&m, date, mode, &[(f, montant)]);
        if mode == "ORANGE_MONEY" {
            d.reference = Some("OM-1".into());
        }
        async move { encaisser(&pool, &ctx, &d).await.expect("encaissé").id }
    };
    let p1 = paye(secretaire, jour, "ESPECES", fa, 200_000).await;
    paye(secretaire, jour, "ORANGE_MONEY", fb, 100_000).await;
    // Saisi avec la date d'un reçu papier de la semaine : il entre dans cet arrêté.
    paye(secretaire, jour - Duration::days(3), "ESPECES", fb, 50_000).await;
    paye(comptable, jour, "ESPECES", fb, 7_000).await;
    let c = caisse_du_jour(&pool, &secretaire, m.annee, jour)
        .await
        .expect("caisse");
    assert_eq!(
        (
            c.totaux.especes_recues,
            c.totaux.autres_modes,
            c.totaux.paiements,
            c.totaux.retardataires,
            c.especes_attendues
        ),
        (250_000, 100_000, 3, 1, 250_000),
        "ses propres reçus seulement"
    );
    assert!(c.arrete.is_none());
    // Un écart s'explique.
    assert_eq!(
        code(arreter_caisse(&pool, &secretaire, m.annee, jour, 240_000, Some(" ")).await),
        "COMMENTAIRE_OBLIGATOIRE"
    );
    let f = arreter_caisse(
        &pool,
        &secretaire,
        m.annee,
        jour,
        240_000,
        Some("Billet de 10 000 manquant"),
    )
    .await
    .expect("arrêté");
    assert_eq!(f.ecart, -10_000);
    assert!(
        f.message.starts_with("Manque de 10000 GNF."),
        "{}",
        f.message
    );
    assert!(f.message.contains("1 encaissement(s) d'un jour précédent"));
    // Le brouillon se corrige : le même arrêté.
    let g = arreter_caisse(&pool, &secretaire, m.annee, jour, 250_000, None)
        .await
        .expect("corrigé");
    assert_eq!((g.id, g.ecart), (f.id, 0));
    assert_eq!(
        g.message,
        "La caisse tombe juste. 1 encaissement(s) d'un jour précédent entrent dans cet arrêté."
    );
    // Un encaissement arrive avant la validation : l'arrêté est à refaire.
    paye(secretaire, jour, "ESPECES", fa, 30_000).await;
    let r = valider_arrete(&pool, &comptable, g.id, g.version).await;
    assert_eq!(
        r.map_err(|e| (e.famille(), e.code().to_owned())).err(),
        Some((Famille::Conflit, "ARRETE_A_REFAIRE".to_owned()))
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM paiement WHERE arrete_caisse_id IS NOT NULL"
        )
        .await,
        0,
        "rien n'est rattaché"
    );
    // La secrétaire arrête, mais ne valide pas.
    let g = arreter_caisse(&pool, &secretaire, m.annee, jour, 280_000, None)
        .await
        .expect("refait");
    assert_eq!(
        code(valider_arrete(&pool, &secretaire, g.id, g.version).await),
        "INTERDIT"
    );
    valider_arrete(&pool, &comptable, g.id, g.version)
        .await
        .expect("validé");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM paiement WHERE arrete_caisse_id = '{}'",
                g.id.0
            )
        )
        .await,
        4
    );
    assert_eq!(
        code(valider_arrete(&pool, &comptable, g.id, g.version + 1).await),
        "ARRETE_VALIDE"
    );
    let c = caisse_du_jour(&pool, &secretaire, m.annee, jour)
        .await
        .expect("caisse");
    let vu = c.arrete.expect("son arrêté");
    assert_eq!(
        (vu.statut, vu.especes_comptees, c.totaux.paiements),
        (StatutArrete::Valide, 280_000, 0)
    );
    // Validé : il ne bouge plus, ni par le service ni en base.
    assert_eq!(
        code(arreter_caisse(&pool, &secretaire, m.annee, jour, 1, Some("x")).await),
        "ARRETE_VALIDE"
    );
    assert_eq!(
        refus(&pool, "UPDATE arrete_caisse SET commentaire = 'x'")
            .await
            .code(),
        "ARRETE_VALIDE"
    );
    // Un paiement arrêté ne s'annule plus par son auteur ; le directeur le fait, et rend
    // l'argent : c'est sa caisse qui le compte.
    let v1 = version(&pool, &m, p1).await;
    assert_eq!(
        code(annuler_paiement(&pool, &secretaire, p1, v1, "Doublon").await),
        "INTERDIT"
    );
    annuler_paiement(&pool, &m.ctx, p1, v1, "Doublon")
        .await
        .expect("annulé par le directeur");
    assert_eq!(
        refus(
            &pool,
            "UPDATE paiement SET arrete_caisse_id = NULL WHERE arrete_caisse_id IS NOT NULL"
        )
        .await
        .code(),
        "PAIEMENT_FIGE"
    );
    let demain = jour + Duration::days(1);
    let d = caisse_du_jour(&pool, &m.ctx, m.annee, demain)
        .await
        .expect("caisse du directeur");
    assert_eq!(
        (d.totaux.especes_rendues, d.especes_attendues),
        (200_000, -200_000)
    );
    let h = arreter_caisse(
        &pool,
        &m.ctx,
        m.annee,
        demain,
        0,
        Some("Rendu 200 000 au parent, reçu en double"),
    )
    .await
    .expect("arrêté du directeur");
    assert_eq!(h.ecart, 200_000);
    // Son propre arrêté : le directeur le valide lui-même [ADAPTATION].
    valider_arrete(&pool, &m.ctx, h.id, h.version)
        .await
        .expect("validé");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM paiement WHERE arrete_annulation_id = '{}'",
                h.id.0
            )
        )
        .await,
        1
    );
    // Un encaissement saisi en retard (daté d'un jour déjà arrêté) entre dans l'arrêté suivant.
    paye(secretaire, jour, "ESPECES", fb, 10_000).await;
    let c = caisse_du_jour(&pool, &secretaire, m.annee, demain)
        .await
        .expect("caisse");
    assert_eq!((c.totaux.paiements, c.totaux.retardataires), (1, 1));
    // Qui valide voit tous les arrêtés ; la secrétaire, les siens.
    assert_eq!(
        arretes(&pool, &comptable, m.annee)
            .await
            .expect("tous")
            .len(),
        2
    );
    assert_eq!(
        arretes(&pool, &secretaire, m.annee)
            .await
            .expect("les siens")
            .len(),
        1
    );
}

// --- Concurrence -------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_encaissements_ne_depassent_pas_le_du(pool: PgPool) {
    let m = ouvrir(&pool).await;
    for i in m.eleves.clone() {
        let f = scolarite(&pool, &m, i).await;
        let d = demande(&m, date!(2026 - 11 - 02), "ESPECES", &[(f, 400_000)]);
        let (x, y) = tokio::join!(encaisser(&pool, &m.ctx, &d), encaisser(&pool, &m.ctx, &d));
        let codes = [&x, &y]
            .iter()
            .filter_map(|r| r.as_ref().err().map(|e| (e.famille(), e.code().to_owned())))
            .collect::<Vec<_>>();
        // Refusé par le service, sous verrou (la base, elle, dirait Metier).
        assert_eq!(
            codes,
            [(Famille::Validation, "TROP_PERCU".to_owned())],
            "un seul passe"
        );
        assert_eq!(verse(&pool, &m, i).await, 400_000);
    }
    // Le même appareil, en même temps, sur des frais différents (donc sans verrou commun) :
    // des séquences distinctes, sans trou.
    let mut f = Vec::new();
    for i in m.eleves.clone() {
        f.push(scolarite(&pool, &m, i).await);
    }
    let jour = date!(2026 - 11 - 03);
    let d: Vec<DemandePaiement> = f
        .iter()
        .map(|&x| demande(&m, jour, "ESPECES", &[(x, 1_000)]))
        .collect();
    let (a, b, c) = tokio::join!(
        encaisser(&pool, &m.ctx, &d[0]),
        encaisser(&pool, &m.ctx, &d[1]),
        encaisser(&pool, &m.ctx, &d[2])
    );
    for r in [a, b, c] {
        r.expect("encaissé");
    }
    let sequences: Vec<i32> = sqlx::query_scalar("SELECT sequence FROM paiement ORDER BY sequence")
        .fetch_all(&pool)
        .await
        .expect("séquences");
    assert_eq!(sequences, (1..=6).collect::<Vec<_>>());
}

#[sqlx::test(migrations = false)]
async fn valider_pendant_un_encaissement(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let f = scolarite(&pool, &m, m.eleves[0]).await;
    for n in 0..3 {
        let jour = aujourd_hui() + Duration::days(n);
        let d = demande(&m, jour, "ESPECES", &[(f, 1_000)]);
        encaisser(&pool, &m.ctx, &d).await.expect("encaissé");
        let a = arreter_caisse(&pool, &m.ctx, m.annee, jour, 0, Some("Compté plus tard"))
            .await
            .expect("arrêté");
        let (v, _) = tokio::join!(
            valider_arrete(&pool, &m.ctx, a.id, a.version),
            encaisser(&pool, &m.ctx, &d)
        );
        let (paiements, especes): (i64, i64) = sqlx::query_as(
            "SELECT count(*), coalesce(sum(montant), 0)::int8 FROM paiement
              WHERE arrete_caisse_id = $1",
        )
        .bind(a.id.0)
        .fetch_one(&pool)
        .await
        .expect("rattachés");
        let (statut, p, e): (String, i32, i64) = sqlx::query_as(
            "SELECT statut, paiements, especes_recues FROM arrete_caisse WHERE id = $1",
        )
        .bind(a.id.0)
        .fetch_one(&pool)
        .await
        .expect("arrêté");
        match v {
            // Validé : il a rattaché exactement ce qu'il compte.
            Ok(()) => assert_eq!(
                (statut.as_str(), paiements, especes),
                ("valide", i64::from(p), e)
            ),
            Err(e) => {
                assert_eq!(e.code(), "ARRETE_A_REFAIRE");
                assert_eq!((statut.as_str(), paiements), ("brouillon", 0));
                let a = arreter_caisse(&pool, &m.ctx, m.annee, jour, 0, Some("Compté plus tard"))
                    .await
                    .expect("refait");
                valider_arrete(&pool, &m.ctx, a.id, a.version)
                    .await
                    .expect("validé");
            }
        }
    }
    // Chaque paiement est compté dans un arrêté au plus.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM paiement p JOIN arrete_caisse a ON a.id = p.arrete_caisse_id
              WHERE a.statut <> 'valide'"
        )
        .await,
        0
    );
}
