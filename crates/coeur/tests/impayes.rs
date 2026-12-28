//! Finances, sous-étape F4 : politiques d'impayés, dérogations, liste des impayés,
//! délivrance du bulletin, blocage de la réinscription, arriérés (SERVICES.md
//! « Sous-étape F4 »).

mod commun;

use coeur::Famille;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::finances::caisse::{
    DemandePaiement, annuler_paiement, arreter_caisse, caisse_du_jour, encaisser, recu,
    valider_arrete,
};
use coeur::finances::compte::compte;
use coeur::finances::eleves::{annuler_frais, rattraper_frais};
use coeur::finances::impayes::{
    DemandeDerogation, DemandePolitique, accorder_derogation, delivrance_autorisee, derogations,
    impayes, politiques, poser_politique, retirer_derogation, retirer_politique,
};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_echeancier,
    poser_tarif,
};
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, inscrire};
use coeur::scolarite::reinscription::proposer_reinscriptions;
use commun::notes::{Monde, code, preparer};
use commun::{cloturer_d_office, compter, membre, refus};
use domaine::enums::{CategorieFrais, Consequence, StatutDerogation};
use domaine::finances::{Echeance, Ligne};
use domaine::id::{AnneeScolaireId, EleveId, FraisId, InscriptionId};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};

/// Scolarité obligatoire de 600 000 en trois fois (31 octobre, 31 janvier, 30 avril) ;
/// cantine sans tarif ; l'école accepte les espèces.
async fn ouvrir(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    for (c, l, cat, o) in [
        ("SCOLARITE", "Scolarité", CategorieFrais::Scolarite, true),
        ("CANTINE", "Cantine", CategorieFrais::Cantine, false),
    ] {
        declarer_type_frais(
            pool,
            &m.ctx,
            &DemandeTypeFrais {
                code: c.into(),
                libelle: l.into(),
                categorie: cat,
                obligatoire: o,
            },
        )
        .await
        .expect("type");
    }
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
    accepter_modes(pool, &m.ctx, &["ESPECES".into()])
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

async fn payer(
    pool: &PgPool,
    m: &Monde,
    annee: AnneeScolaireId,
    date: Date,
    f: FraisId,
    montant: i64,
) -> Result<coeur::finances::caisse::Encaisse, coeur::Erreur> {
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee,
            date: Some(date),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mamadou Bah".into(),
            tuteur: None,
            lignes: vec![Ligne { frais: f, montant }],
        },
    )
    .await
}

fn politique(
    m: &Monde,
    c: Consequence,
    t: Option<&str>,
    jours: i32,
    min: Option<i64>,
) -> DemandePolitique {
    DemandePolitique {
        annee: m.annee,
        consequence: c,
        type_frais: t.map(str::to_owned),
        jours_apres_echeance: jours,
        montant_minimum: min,
    }
}

fn derogation(i: InscriptionId, c: Consequence, date_fin: Option<Date>) -> DemandeDerogation {
    DemandeDerogation {
        inscription: i,
        consequence: c,
        motif: "Le père a promis de payer en janvier".into(),
        date_fin,
    }
}

async fn eleve_de(pool: &PgPool, i: InscriptionId) -> EleveId {
    EleveId(
        sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("élève"),
    )
}

/// L'année suivante, puis ses dates ramenées autour d'aujourd'hui : les essais de caisse vivent
/// à la date du jour, que le service refuserait pour « 2027-2028 » (D-090).
async fn annee_suivante(pool: &PgPool, m: &Monde, debut: Date, fin: Date) -> AnneeScolaireId {
    let a = ouvrir_annee(
        pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante");
    // Son échéancier ne tiendrait pas dans ces dates : il ne se reprend pas.
    commun::executer(
        pool,
        &format!(
            "UPDATE echeance_tarif SET deleted_at = now() WHERE annee_scolaire_id = '{}'",
            a.id.0
        ),
    )
    .await;
    commun::executer(
        pool,
        &format!(
            "UPDATE annee_scolaire SET date_debut = '{debut}', date_fin = '{fin}' WHERE id = '{}'",
            a.id.0
        ),
    )
    .await;
    a.id
}

fn reinscription(annee: AnneeScolaireId, eleve: EleveId) -> DemandeInscription {
    DemandeInscription {
        annee,
        eleve: EleveAInscrire::Connu(eleve),
        niveau: "CM2".into(),
        serie: None,
        date_entree: None,
        redoublant: true,
    }
}

// --- Politiques, liste, délivrance ----------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn les_politiques_et_la_liste_des_impayes(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let le = date!(2026 - 12 - 01);
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    // Sans politique, rien n'est bloqué ni signalé, même avec des échéances passées.
    assert!(
        impayes(&pool, &m.ctx, m.annee, le)
            .await
            .expect("liste")
            .is_empty()
    );
    assert!(
        delivrance_autorisee(&pool, &m.ctx, diallo, le)
            .await
            .expect("remise")
            .autorisee
    );
    // Les refus.
    for (d, c) in [
        (
            politique(&m, Consequence::Alerte, None, -1, None),
            "DELAI_NEGATIF",
        ),
        (
            politique(&m, Consequence::Alerte, None, 0, Some(0)),
            "MONTANT_NON_POSITIF",
        ),
        (
            politique(&m, Consequence::Alerte, Some("TENUE"), 0, None),
            "TYPE_FRAIS_INCONNU",
        ),
    ] {
        assert_eq!(code(poser_politique(&pool, &m.ctx, &d).await), c);
    }
    let secretaire = membre(&pool, &m.ctx, "622000201", "secretaire").await;
    assert_eq!(
        code(
            poser_politique(
                &pool,
                &secretaire,
                &politique(&m, Consequence::Alerte, None, 0, None)
            )
            .await
        ),
        "INTERDIT"
    );
    // Alerte dès le premier franc ; bulletin bloqué sur la scolarité, 15 jours après
    // l'échéance, à partir de 100 000.
    let alerte = poser_politique(
        &pool,
        &m.ctx,
        &politique(&m, Consequence::Alerte, None, 0, None),
    )
    .await
    .expect("alerte");
    let bloquer = poser_politique(
        &pool,
        &m.ctx,
        &politique(
            &m,
            Consequence::BloquerDelivranceBulletin,
            Some("scolarite"),
            15,
            Some(100_000),
        ),
    )
    .await
    .expect("blocage");
    // La reposer la corrige : la même ligne.
    let bis = poser_politique(
        &pool,
        &m.ctx,
        &politique(&m, Consequence::Alerte, None, 3, None),
    )
    .await
    .expect("corrigée");
    assert_eq!((bis.id, bis.version), (alerte.id, alerte.version + 1));
    poser_politique(
        &pool,
        &m.ctx,
        &politique(&m, Consequence::Alerte, None, 0, None),
    )
    .await
    .expect("remise à zéro");
    let l = politiques(&pool, &secretaire, m.annee)
        .await
        .expect("lecture");
    assert_eq!(l.len(), 2);
    // Bah a tout réglé d'octobre ; Camara doit 50 000 ; Diallo 200 000.
    payer(
        &pool,
        &m,
        m.annee,
        date!(2026 - 11 - 02),
        scolarite(&pool, &m, bah).await,
        200_000,
    )
    .await
    .expect("Bah");
    payer(
        &pool,
        &m,
        m.annee,
        date!(2026 - 11 - 02),
        scolarite(&pool, &m, camara).await,
        150_000,
    )
    .await
    .expect("Camara");
    let liste = impayes(&pool, &secretaire, m.annee, le)
        .await
        .expect("liste");
    assert_eq!(
        liste
            .iter()
            .map(|l| (l.inscription, l.impaye, l.consequences.clone()))
            .collect::<Vec<_>>(),
        [
            (
                diallo,
                200_000,
                vec![Consequence::Alerte, Consequence::BloquerDelivranceBulletin]
            ),
            (camara, 50_000, vec![Consequence::Alerte]),
        ],
        "le plus gros impayé d'abord ; le minimum épargne Camara"
    );
    assert_eq!(liste[0].restant, 600_000);
    // Le délai de l'école : le 10 novembre, la remise n'est pas encore bloquée.
    assert!(
        delivrance_autorisee(&pool, &m.ctx, diallo, date!(2026 - 11 - 10))
            .await
            .expect("remise")
            .autorisee
    );
    let d = delivrance_autorisee(&pool, &m.ctx, diallo, le)
        .await
        .expect("remise");
    assert!(!d.autorisee);
    assert_eq!(d.impaye, 200_000);
    assert!(d.message.expect("message").contains("200000 GNF en retard"));
    assert!(
        delivrance_autorisee(&pool, &m.ctx, camara, le)
            .await
            .expect("remise")
            .autorisee
    );
    assert_eq!(
        code(delivrance_autorisee(&pool, &m.prof, diallo, le).await),
        "INTERDIT"
    );
    // Rien n'est écrit par l'évaluation.
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM derogation_impaye").await,
        0
    );
    // Retirée, la politique ne bloque plus ; elle reste lisible.
    retirer_politique(&pool, &m.ctx, bloquer.id, bloquer.version + 1)
        .await
        .expect_err("version");
    retirer_politique(&pool, &m.ctx, bloquer.id, bloquer.version)
        .await
        .expect("retirée");
    assert!(
        delivrance_autorisee(&pool, &m.ctx, diallo, le)
            .await
            .expect("remise")
            .autorisee
    );
    assert!(
        politiques(&pool, &m.ctx, m.annee)
            .await
            .expect("lecture")
            .iter()
            .any(|p| !p.actif)
    );
    // Reposée, elle revient.
    poser_politique(
        &pool,
        &m.ctx,
        &politique(
            &m,
            Consequence::BloquerDelivranceBulletin,
            Some("SCOLARITE"),
            15,
            None,
        ),
    )
    .await
    .expect("reposée");
    assert!(
        !delivrance_autorisee(&pool, &m.ctx, diallo, le)
            .await
            .expect("remise")
            .autorisee
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM politique_impaye").await,
        2,
        "toujours une ligne par conséquence et type"
    );
}

#[sqlx::test(migrations = false)]
async fn les_derogations(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let le = date!(2026 - 12 - 01);
    let diallo = m.eleves[2];
    for c in [Consequence::Alerte, Consequence::BloquerDelivranceBulletin] {
        poser_politique(&pool, &m.ctx, &politique(&m, c, None, 0, None))
            .await
            .expect("politique");
    }
    // Les refus.
    let mut d = derogation(diallo, Consequence::BloquerDelivranceBulletin, None);
    d.motif = " ".into();
    assert_eq!(
        code(accorder_derogation(&pool, &m.ctx, &d).await),
        "MOTIF_OBLIGATOIRE"
    );
    let hier = aujourd_hui() - Duration::days(1);
    assert_eq!(
        code(
            accorder_derogation(
                &pool,
                &m.ctx,
                &derogation(diallo, Consequence::Alerte, Some(hier))
            )
            .await
        ),
        "DATE_FIN_PASSEE"
    );
    assert_eq!(
        code(
            accorder_derogation(
                &pool,
                &m.ctx,
                &derogation(diallo, Consequence::Alerte, Some(date!(2027 - 07 - 01)))
            )
            .await
        ),
        "DATE_HORS_ANNEE"
    );
    let comptable = membre(&pool, &m.ctx, "622000202", "comptable").await;
    assert_eq!(
        code(
            accorder_derogation(
                &pool,
                &comptable,
                &derogation(diallo, Consequence::Alerte, None)
            )
            .await
        ),
        "INTERDIT"
    );
    // Accordée par le directeur : la remise est permise, l'alerte demeure.
    let a = accorder_derogation(
        &pool,
        &m.ctx,
        &derogation(
            diallo,
            Consequence::BloquerDelivranceBulletin,
            Some(date!(2027 - 01 - 31)),
        ),
    )
    .await
    .expect("accordée");
    assert!(
        delivrance_autorisee(&pool, &m.ctx, diallo, le)
            .await
            .expect("remise")
            .autorisee
    );
    let l = impayes(&pool, &comptable, m.annee, le)
        .await
        .expect("liste");
    let ligne = l
        .iter()
        .find(|x| x.inscription == diallo)
        .expect("toujours signalé");
    assert_eq!(ligne.consequences, [Consequence::Alerte]);
    // Terminée, elle ne vaut plus.
    assert!(
        !delivrance_autorisee(&pool, &m.ctx, diallo, date!(2027 - 02 - 01))
            .await
            .expect("remise")
            .autorisee
    );
    // Une nouvelle remplace l'ancienne, qui reste lisible, retirée.
    let b = accorder_derogation(
        &pool,
        &m.ctx,
        &derogation(diallo, Consequence::BloquerDelivranceBulletin, None),
    )
    .await
    .expect("remplacée");
    let v = derogations(&pool, &comptable, diallo)
        .await
        .expect("lecture");
    assert_eq!(
        v.iter().map(|x| (x.id, x.statut)).collect::<Vec<_>>(),
        [
            (a, StatutDerogation::Retiree),
            (b, StatutDerogation::Active)
        ]
    );
    assert_eq!(v[1].accordee_par, "Mamadou Bah");
    // Retirer : la conséquence revient ; une fois seulement.
    retirer_derogation(&pool, &m.ctx, b, v[1].version + 1)
        .await
        .expect_err("version");
    retirer_derogation(&pool, &m.ctx, b, v[1].version)
        .await
        .expect("retirée");
    assert!(
        !delivrance_autorisee(&pool, &m.ctx, diallo, le)
            .await
            .expect("remise")
            .autorisee
    );
    let v = derogations(&pool, &m.ctx, diallo).await.expect("lecture");
    assert_eq!(
        code(retirer_derogation(&pool, &m.ctx, b, v[1].version).await),
        "DEROGATION_RETIREE"
    );
    // La base : figée, une seule active par conséquence, retirée sans retour.
    assert_eq!(
        refus(&pool, "UPDATE derogation_impaye SET motif = 'autre'")
            .await
            .code(),
        "DEROGATION_FIGEE"
    );
    assert_eq!(
        refus(
            &pool,
            "UPDATE derogation_impaye SET statut = 'active', retiree_par = NULL, retiree_le = NULL"
        )
        .await
        .code(),
        "DEROGATION_FIGEE"
    );
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO derogation_impaye (id, ecole_id, annee_scolaire_id, inscription_id, eleve_id,
                                            consequence, motif, accordee_par)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, inscription_id, eleve_id,
                    consequence, motif, accordee_par
               FROM derogation_impaye WHERE id = '{}'
             UNION ALL
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, inscription_id, eleve_id,
                    consequence, motif, accordee_par
               FROM derogation_impaye WHERE id = '{}'",
            a.0, b.0
        ),
    )
    .await;
    assert_eq!(e.code(), "DEROGATION_EN_DOUBLE");
}

// --- Réinscription (D143) -----------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn la_dette_d_une_annee_bloque_la_reinscription(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    poser_politique(
        &pool,
        &m.ctx,
        &politique(&m, Consequence::BloquerReinscription, None, 0, None),
    )
    .await
    .expect("politique");
    let suivante = annee_suivante(&pool, &m, date!(2027 - 10 - 01), date!(2028 - 06 - 30)).await;
    // Reconduite dans la nouvelle année.
    assert_eq!(
        politiques(&pool, &m.ctx, suivante)
            .await
            .expect("reconduite")
            .len(),
        1
    );
    // L'échéance d'octobre est passée : les trois sont bloqués, et la proposition le dit.
    let p = proposer_reinscriptions(&pool, &m.ctx, suivante)
        .await
        .expect("proposition");
    assert_eq!(p.len(), 3);
    assert!(p.iter().all(|r| {
        r.blocage
            .as_deref()
            .is_some_and(|b| b.contains("600000 GNF restent dus"))
    }));
    let e = inscrire(
        &pool,
        &m.ctx,
        &reinscription(suivante, eleve_de(&pool, bah).await),
    )
    .await
    .expect_err("bloquée");
    assert_eq!(
        (e.famille(), e.code()),
        (Famille::Metier, "REINSCRIPTION_BLOQUEE")
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE annee_scolaire_id = '{}'",
                suivante.0
            )
        )
        .await,
        0
    );
    // Bah règle tout : il passe.
    payer(
        &pool,
        &m,
        m.annee,
        aujourd_hui(),
        scolarite(&pool, &m, bah).await,
        600_000,
    )
    .await
    .expect("réglé");
    inscrire(
        &pool,
        &m.ctx,
        &reinscription(suivante, eleve_de(&pool, bah).await),
    )
    .await
    .expect("réinscrit");
    // Camara a une dérogation à la réinscription : il passe ; Diallo n'en a qu'une à
    // l'alerte : toujours bloqué.
    accorder_derogation(
        &pool,
        &m.ctx,
        &derogation(camara, Consequence::BloquerReinscription, None),
    )
    .await
    .expect("dérogation");
    accorder_derogation(
        &pool,
        &m.ctx,
        &derogation(diallo, Consequence::Alerte, None),
    )
    .await
    .expect("dérogation");
    let p = proposer_reinscriptions(&pool, &m.ctx, suivante)
        .await
        .expect("proposition");
    assert_eq!(
        p.iter()
            .map(|r| (r.inscription, r.blocage.is_some()))
            .collect::<Vec<_>>(),
        [(bah, false), (camara, false), (diallo, true)]
    );
    inscrire(
        &pool,
        &m.ctx,
        &reinscription(suivante, eleve_de(&pool, camara).await),
    )
    .await
    .expect("par dérogation");
    assert_eq!(
        code(
            inscrire(
                &pool,
                &m.ctx,
                &reinscription(suivante, eleve_de(&pool, diallo).await)
            )
            .await
        ),
        "REINSCRIPTION_BLOQUEE"
    );
}

// --- Arriérés ---------------------------------------------------------------------------

/// Ramène la fin de l'année à hier (déclencheurs suspendus : les échéances de janvier et
/// d'avril en sortiraient), puis la clôture.
async fn finir_hier(pool: &PgPool, m: &Monde) -> Date {
    let hier = aujourd_hui() - Duration::days(1);
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .expect("replica");
    sqlx::query("UPDATE annee_scolaire SET date_fin = $1 WHERE id = $2")
        .bind(hier)
        .bind(m.annee.0)
        .execute(&mut *tx)
        .await
        .expect("fin");
    tx.commit().await.expect("commit");
    cloturer_d_office(pool, m.annee.0).await;
    hier
}

#[sqlx::test(migrations = false)]
async fn un_arriere_se_paie_apres_la_fin_de_l_annee(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let fa = scolarite(&pool, &m, m.eleves[0]).await;
    let hier = finir_hier(&pool, &m).await;
    let jour = aujourd_hui();
    let nouvelle = annee_suivante(&pool, &m, jour, jour + Duration::days(200)).await;
    // L'année est close et finie : son reste dû se paie aujourd'hui, jamais demain.
    let p = payer(&pool, &m, m.annee, jour, fa, 200_000)
        .await
        .expect("arriéré");
    assert_eq!(p.numero, "GROUPE-SRV-2026-0001", "la séquence de son année");
    assert_eq!(
        code(payer(&pool, &m, m.annee, jour + Duration::days(1), fa, 1_000).await),
        "DATE_HORS_ANNEE"
    );
    assert_eq!(
        code(payer(&pool, &m, m.annee, hier, fa, 400_001).await),
        "TROP_PERCU"
    );
    // Base : jamais une date future.
    assert_eq!(
        refus(
            &pool,
            "INSERT INTO paiement (id, ecole_id, annee_scolaire_id, numero_recu, appareil_code,
                                   sequence, date_paiement, montant, mode_paiement_id,
                                   payeur_nom, encaisse_par, modifie_par, appareil_id)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, 'X-9', appareil_code, 9,
                    current_date + 1, montant, mode_paiement_id, payeur_nom, encaisse_par,
                    modifie_par, appareil_id
               FROM paiement"
        )
        .await
        .code(),
        "DATE_HORS_ANNEE"
    );
    // Le reste de l'année close reste figé.
    let c = compte(&pool, &m.ctx, m.eleves[0], jour)
        .await
        .expect("compte");
    assert_eq!((c.verse, c.restant), (200_000, 400_000));
    assert_eq!(
        code(annuler_frais(&pool, &m.ctx, fa, c.frais[0].version, "x").await),
        "ANNEE_CLOTUREE"
    );
    // L'arriéré entre dans l'arrêté du jour, celui de la nouvelle année.
    let caisse = caisse_du_jour(&pool, &m.ctx, nouvelle, jour)
        .await
        .expect("caisse");
    assert_eq!(
        (caisse.totaux.paiements, caisse.totaux.especes_recues),
        (1, 200_000)
    );
    let a = arreter_caisse(&pool, &m.ctx, nouvelle, jour, 200_000, None)
        .await
        .expect("arrêté");
    valider_arrete(&pool, &m.ctx, a.id, a.version)
        .await
        .expect("validé");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM paiement WHERE arrete_caisse_id = '{}'",
                a.id.0
            )
        )
        .await,
        1
    );
    // Une erreur sur un arriéré se corrige : l'annulation reste permise, comptée ensuite.
    let v = recu(&pool, &m.ctx, p.id).await.expect("reçu").version;
    annuler_paiement(&pool, &m.ctx, p.id, v, "Mauvais élève")
        .await
        .expect("annulé");
    let demain = jour + Duration::days(1);
    let c = caisse_du_jour(&pool, &m.ctx, nouvelle, demain)
        .await
        .expect("caisse");
    assert_eq!(c.totaux.especes_rendues, 200_000);
}

// --- Concurrence ------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_accords_ou_deux_politiques_en_meme_temps(pool: PgPool) {
    let m = ouvrir(&pool).await;
    for (n, &i) in m.eleves.iter().enumerate() {
        let d = derogation(i, Consequence::BloquerReinscription, None);
        let (a, b) = tokio::join!(
            accorder_derogation(&pool, &m.ctx, &d),
            accorder_derogation(&pool, &m.ctx, &d)
        );
        a.expect("premier");
        b.expect("second");
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM derogation_impaye WHERE statut = 'active'"
            )
            .await,
            n as i64 + 1,
            "une seule active par élève"
        );
    }
    for _ in 0..3 {
        let d = politique(&m, Consequence::Alerte, Some("CANTINE"), 0, None);
        let (a, b) = tokio::join!(
            poser_politique(&pool, &m.ctx, &d),
            poser_politique(&pool, &m.ctx, &d)
        );
        assert_eq!(a.expect("premier").id, b.expect("second").id);
    }
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM politique_impaye").await,
        1
    );
}

/// D-089 : l'ancienne année finie (pas encore clôturée) et la nouvelle ouverte, la caisse
/// encaisse et s'arrête le soir ; jamais avant l'ouverture de l'année, ni à une date future.
#[sqlx::test(migrations = false)]
async fn la_caisse_entre_deux_annees(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let fa = scolarite(&pool, &m, m.eleves[0]).await;
    let jour = aujourd_hui();
    let hier = finir_hier(&pool, &m).await;
    let nouvelle = annee_suivante(
        &pool,
        &m,
        jour + Duration::days(40),
        jour + Duration::days(240),
    )
    .await;
    payer(&pool, &m, m.annee, jour, fa, 100_000)
        .await
        .expect("arriéré");
    let i = inscrire(
        &pool,
        &m.ctx,
        &reinscription(nouvelle, eleve_de(&pool, m.eleves[1]).await),
    )
    .await
    .expect("réinscrit")
    .inscription;
    let f = scolarite(&pool, &m, i).await;
    payer(&pool, &m, nouvelle, jour, f, 50_000)
        .await
        .expect("avant la rentrée");
    for d in [hier, jour + Duration::days(1)] {
        assert_eq!(
            code(payer(&pool, &m, nouvelle, d, f, 1_000).await),
            "DATE_HORS_ANNEE"
        );
    }
    let base = |quand: &str| {
        format!(
            "INSERT INTO paiement (id, ecole_id, annee_scolaire_id, numero_recu, appareil_code,
                                   sequence, date_paiement, montant, mode_paiement_id,
                                   payeur_nom, encaisse_par, modifie_par, appareil_id)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, 'X-9', appareil_code, 9,
                    {quand}, montant, mode_paiement_id, payeur_nom, encaisse_par,
                    modifie_par, appareil_id
               FROM paiement WHERE annee_scolaire_id = '{}'",
            nouvelle.0
        )
    };
    for quand in ["current_date - 1", "current_date + 1"] {
        assert_eq!(refus(&pool, &base(quand)).await.code(), "DATE_HORS_ANNEE");
    }
    // Le soir : l'arrêté compte les deux reçus, avant la rentrée comme après la fin.
    let a = arreter_caisse(&pool, &m.ctx, nouvelle, jour, 150_000, None)
        .await
        .expect("arrêté avant la rentrée");
    assert_eq!(a.ecart, 0);
    assert_eq!(
        code(arreter_caisse(&pool, &m.ctx, nouvelle, hier, 0, None).await),
        "DATE_HORS_ANNEE"
    );
    assert_eq!(
        code(arreter_caisse(&pool, &m.ctx, nouvelle, jour + Duration::days(1), 0, None).await),
        "DATE_HORS_ANNEE"
    );
}
