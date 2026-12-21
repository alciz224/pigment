//! Finances, sous-étape F1 : modes acceptés, types de frais, tarifs, échéanciers,
//! reconduction (SERVICES.md « Tranche T5 »).

mod commun;

use coeur::Famille;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::finances::lecture::{TarifVue, modes_acceptes, tarifs, types_de_frais};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, TarifPose, accepter_modes, declarer_type_frais,
    poser_echeancier, poser_tarif, proposer_echeancier, retirer_tarif, retirer_type_frais,
};
use commun::notes::{Monde, code, preparer};
use commun::{compter, membre, refus};
use domaine::enums::CategorieFrais;
use domaine::finances::{Echeance, Modele};
use domaine::id::AnneeScolaireId;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn codes(v: &[&str]) -> Vec<String> {
    v.iter().map(|c| (*c).to_owned()).collect()
}

fn type_frais(code: &str, libelle: &str, obligatoire: bool) -> DemandeTypeFrais {
    DemandeTypeFrais {
        code: code.into(),
        libelle: libelle.into(),
        categorie: CategorieFrais::Scolarite,
        obligatoire,
    }
}

fn tarif(
    annee: AnneeScolaireId,
    t: &str,
    portee: (Option<&str>, Option<&str>),
    montant: i64,
) -> DemandeTarif {
    DemandeTarif {
        annee,
        type_frais: t.into(),
        cycle: portee.0.map(str::to_owned),
        niveau: portee.1.map(str::to_owned),
        montant,
    }
}

const ECOLE: (Option<&str>, Option<&str>) = (None, None);
const PRIMAIRE: (Option<&str>, Option<&str>) = (Some("PRIMAIRE"), None);
const CM2: (Option<&str>, Option<&str>) = (None, Some("CM2"));

async fn poser(pool: &PgPool, ctx: &Contexte, d: &DemandeTarif) -> TarifPose {
    poser_tarif(pool, ctx, d).await.expect("tarif")
}

async fn scolarite(pool: &PgPool, m: &Monde) {
    declarer_type_frais(
        pool,
        &m.ctx,
        &type_frais("SCOLARITE", "Frais de scolarité", true),
    )
    .await
    .expect("type");
}

fn e(libelle: &str, d: Date, montant: i64) -> Echeance {
    Echeance {
        libelle: libelle.into(),
        date_limite: d,
        montant,
    }
}

async fn lire(pool: &PgPool, m: &Monde, annee: AnneeScolaireId) -> Vec<TarifVue> {
    tarifs(pool, &m.ctx, annee).await.expect("tarifs")
}

// --- Modes de paiement -------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn l_ecole_choisit_ses_modes_de_paiement(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = accepter_modes(
        &pool,
        &m.ctx,
        &codes(&["especes", "ORANGE_MONEY", "ESPECES"]),
    )
    .await
    .expect("modes");
    let vus: Vec<(&str, bool)> = v
        .iter()
        .map(|x| (x.code.as_str(), x.reference_obligatoire))
        .collect();
    assert_eq!(vus, [("ESPECES", false), ("ORANGE_MONEY", true)]);
    // Refus : liste vide, mode inconnu (rien ne change), droit.
    assert_eq!(
        code(accepter_modes(&pool, &m.ctx, &[]).await),
        "AU_MOINS_UN_MODE"
    );
    assert_eq!(
        code(accepter_modes(&pool, &m.ctx, &codes(&["ESPECES", "BITCOIN"])).await),
        "MODE_PAIEMENT_INCONNU"
    );
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(
        code(accepter_modes(&pool, &secretaire, &codes(&["ESPECES"])).await),
        "INTERDIT"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM ecole_mode_paiement WHERE deleted_at IS NULL"
        )
        .await,
        2
    );
    // Un mode retiré est marqué retiré, jamais effacé ; il revient si on le reprend.
    let v = accepter_modes(&pool, &m.ctx, &codes(&["ESPECES"]))
        .await
        .expect("modes");
    assert_eq!(v.len(), 1);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM ecole_mode_paiement WHERE deleted_at IS NOT NULL"
        )
        .await,
        1
    );
    accepter_modes(&pool, &m.ctx, &codes(&["ESPECES", "MTN_MOMO"]))
        .await
        .expect("modes");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM ecole_mode_paiement").await,
        3,
        "ESPECES gardé tel quel"
    );
    // Le secrétariat (qui encaisse) les lit ; l'enseignant non.
    assert_eq!(
        modes_acceptes(&pool, &secretaire)
            .await
            .expect("lecture")
            .len(),
        2
    );
    let r = modes_acceptes(&pool, &m.prof).await;
    assert_eq!(r.expect_err("enseignant").famille(), Famille::Interdit);
    // La base : deux fois le même mode.
    let e = refus(
        &pool,
        "INSERT INTO ecole_mode_paiement (id, ecole_id, mode_paiement_id)
         SELECT gen_random_uuid(), ecole_id, mode_paiement_id FROM ecole_mode_paiement
          WHERE deleted_at IS NULL LIMIT 1",
    )
    .await;
    assert_eq!(e.code(), "MODE_DEJA_ACCEPTE");
}

// --- Types de frais ----------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn types_de_frais_de_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let id = declarer_type_frais(&pool, &m.ctx, &type_frais(" scolarite", "Scolarite", true))
        .await
        .expect("type");
    // Redéclarer le même code corrige la fiche, sans nouveau code.
    let id2 = declarer_type_frais(
        &pool,
        &m.ctx,
        &DemandeTypeFrais {
            categorie: CategorieFrais::Scolarite,
            ..type_frais("SCOLARITE", "Frais de scolarité", true)
        },
    )
    .await
    .expect("corrigé");
    assert_eq!(id, id2);
    declarer_type_frais(
        &pool,
        &m.ctx,
        &DemandeTypeFrais {
            categorie: CategorieFrais::Cantine,
            ..type_frais("CANTINE", "Cantine", false)
        },
    )
    .await
    .expect("cantine");
    assert_eq!(
        code(declarer_type_frais(&pool, &m.ctx, &type_frais("FRAIS-1", "X", true)).await),
        "FORMAT_INVALIDE"
    );
    assert_eq!(
        code(declarer_type_frais(&pool, &m.ctx, &type_frais("TENUE", " ", true)).await),
        "CHAMP_OBLIGATOIRE"
    );
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    declarer_type_frais(&pool, &comptable, &type_frais("TENUE", "Tenue", true))
        .await
        .expect("le comptable paramètre");
    assert_eq!(
        code(declarer_type_frais(&pool, &m.prof, &type_frais("X", "X", true)).await),
        "INTERDIT"
    );

    // Retiré : désactivé, jamais effacé ; plus de tarif tant qu'il n'est pas redéclaré.
    retirer_type_frais(&pool, &m.ctx, "tenue")
        .await
        .expect("retirer");
    assert_eq!(
        code(retirer_type_frais(&pool, &m.ctx, "INCONNU").await),
        "TYPE_FRAIS_INCONNU"
    );
    let vus: Vec<(String, bool, bool)> = types_de_frais(&pool, &m.ctx)
        .await
        .expect("lecture")
        .into_iter()
        .map(|t| (t.code, t.obligatoire, t.actif))
        .collect();
    assert_eq!(
        vus,
        [
            ("CANTINE".to_owned(), false, true),
            ("SCOLARITE".to_owned(), true, true),
            ("TENUE".to_owned(), true, false)
        ]
    );
    assert_eq!(
        code(poser_tarif(&pool, &m.ctx, &tarif(m.annee, "TENUE", ECOLE, 50_000)).await),
        "TYPE_FRAIS_INACTIF"
    );
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO tarif (id, ecole_id, annee_scolaire_id, type_frais_id, montant)
             SELECT gen_random_uuid(), ecole_id, '{}', id, 50000 FROM type_frais WHERE code = 'TENUE'",
            m.annee.0
        ),
    )
    .await;
    assert_eq!(e.code(), "TYPE_FRAIS_INACTIF");
    declarer_type_frais(&pool, &m.ctx, &type_frais("TENUE", "Tenue", true))
        .await
        .expect("réactivé");
    poser(&pool, &m.ctx, &tarif(m.annee, "TENUE", ECOLE, 50_000)).await;
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM type_frais").await,
        3,
        "rien d'effacé"
    );
}

// --- Tarifs ------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn tarifs_de_l_ecole_du_cycle_et_du_niveau(pool: PgPool) {
    let m = preparer(&pool).await;
    scolarite(&pool, &m).await;
    let ecole = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", ECOLE, 500_000)).await;
    poser(
        &pool,
        &m.ctx,
        &tarif(m.annee, "scolarite", PRIMAIRE, 450_000),
    )
    .await;
    poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", CM2, 600_000)).await;
    // La même portée reposée change le montant de la même ligne.
    let encore = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", ECOLE, 550_000)).await;
    assert_eq!(encore.id, ecole.id);
    assert_eq!(
        (encore.version, encore.echeances_ajustees),
        (ecole.version + 1, false)
    );

    let essai = async |d: DemandeTarif| code(poser_tarif(&pool, &m.ctx, &d).await);
    assert_eq!(
        essai(tarif(m.annee, "SCOLARITE", ECOLE, 0)).await,
        "MONTANT_NON_POSITIF"
    );
    assert_eq!(
        essai(tarif(
            m.annee,
            "SCOLARITE",
            (Some("PRIMAIRE"), Some("CM2")),
            5
        ))
        .await,
        "PORTEE_DOUBLE"
    );
    assert_eq!(
        essai(tarif(m.annee, "SCOLARITE", (Some("COLLEGE"), None), 5)).await,
        "CYCLE_NON_OFFERT"
    );
    assert_eq!(
        essai(tarif(m.annee, "SCOLARITE", (None, Some("7E")), 5)).await,
        "CYCLE_NON_OFFERT",
        "le cycle du niveau n'est pas offert"
    );
    assert_eq!(
        essai(tarif(m.annee, "SCOLARITE", (Some("XYZ"), None), 5)).await,
        "CYCLE_INCONNU"
    );
    assert_eq!(
        essai(tarif(m.annee, "SCOLARITE", (None, Some("XYZ")), 5)).await,
        "NIVEAU_INCONNU"
    );
    assert_eq!(
        essai(tarif(m.annee, "CANTINE", ECOLE, 5)).await,
        "TYPE_FRAIS_INCONNU"
    );
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(
        code(poser_tarif(&pool, &secretaire, &tarif(m.annee, "SCOLARITE", ECOLE, 5)).await),
        "INTERDIT"
    );

    // Lecture : de l'école au niveau, sans échéancier signalé ; le secrétariat lit.
    let vus: Vec<(Option<String>, Option<String>, i64, bool)> = lire(&pool, &m, m.annee)
        .await
        .into_iter()
        .map(|t| (t.cycle, t.niveau, t.montant, t.sans_echeancier))
        .collect();
    assert_eq!(
        vus,
        [
            (None, None, 550_000, true),
            (Some("PRIMAIRE".into()), None, 450_000, true),
            (None, Some("CM2".into()), 600_000, true)
        ]
    );
    tarifs(&pool, &secretaire, m.annee)
        .await
        .expect("le secrétariat lit");
    let r = tarifs(&pool, &m.prof, m.annee).await;
    assert_eq!(r.expect_err("enseignant").famille(), Famille::Interdit);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM tarif WHERE modifie_par = '{}' AND appareil_id = '{}'",
                m.ctx.utilisateur_id.0, m.ctx.appareil_id.0
            )
        )
        .await,
        3
    );

    // La base.
    let inserer = |cycle: &str, niveau: &str| {
        format!(
            "INSERT INTO tarif (id, ecole_id, annee_scolaire_id, type_frais_id, cycle_id, niveau_id, montant)
             SELECT gen_random_uuid(), ecole_id, '{}', id, {cycle}, {niveau}, 5 FROM type_frais",
            m.annee.0
        )
    };
    let primaire = "(SELECT id FROM cycle WHERE code = 'PRIMAIRE')";
    let college = "(SELECT id FROM cycle WHERE code = 'COLLEGE')";
    let cm2 = "(SELECT id FROM niveau WHERE code = 'CM2')";
    assert_eq!(
        refus(&pool, &inserer("NULL", "NULL")).await.code(),
        "TARIF_EN_DOUBLE"
    );
    assert_eq!(
        refus(&pool, &inserer(primaire, cm2)).await.code(),
        "PORTEE_DOUBLE"
    );
    assert_eq!(
        refus(&pool, &inserer(college, "NULL")).await.code(),
        "CYCLE_NON_OFFERT"
    );
    assert_eq!(
        refus(&pool, "UPDATE tarif SET montant = 0").await.code(),
        "VALEUR_NON_POSITIVE"
    );

    // Retiré : il ne compte plus ; version périmée refusée.
    assert_eq!(
        code(retirer_tarif(&pool, &m.ctx, ecole.id, 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    retirer_tarif(&pool, &m.ctx, ecole.id, encore.version)
        .await
        .expect("retirer");
    assert_eq!(lire(&pool, &m, m.annee).await.len(), 2);
    // La place est libre de nouveau.
    poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", ECOLE, 400_000)).await;
}

// --- Échéanciers -------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn echeanciers_proposes_puis_poses(pool: PgPool) {
    let m = preparer(&pool).await;
    scolarite(&pool, &m).await;
    let t = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", CM2, 900_000)).await;

    // Proposé : rien n'est écrit.
    let mensuel = proposer_echeancier(&pool, &m.ctx, t.id, &Modele::Mensuel { jour: 5 })
        .await
        .expect("mensuel");
    assert_eq!(mensuel.len(), 9);
    assert_eq!(
        (mensuel[0].date_limite, mensuel[8].date_limite),
        (date!(2026 - 10 - 05), date!(2027 - 06 - 05))
    );
    assert!(mensuel.iter().all(|x| x.montant == 100_000));
    let periodes = proposer_echeancier(
        &pool,
        &m.ctx,
        t.id,
        &Modele::ParPeriode {
            jours_apres_debut: 15,
        },
    )
    .await
    .expect("par période");
    let vus: Vec<(Date, i64)> = periodes
        .iter()
        .map(|x| (x.date_limite, x.montant))
        .collect();
    assert_eq!(
        vus,
        [
            (date!(2026 - 10 - 16), 450_000),
            (date!(2027 - 01 - 20), 450_000)
        ],
        "les deux trimestres du calendrier du primaire"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM echeance_tarif").await,
        0
    );

    // Posé ; refus sans rien écrire.
    let essai =
        async |v: i64, l: &[Echeance]| code(poser_echeancier(&pool, &m.ctx, t.id, v, l).await);
    assert_eq!(
        essai(t.version, &mensuel[..8]).await,
        "ECHEANCIER_INCOMPLET",
        "il manque juin"
    );
    assert_eq!(essai(t.version, &[]).await, "ECHEANCIER_VIDE");
    assert_eq!(
        essai(t.version, &[e("Juillet", date!(2027 - 07 - 05), 900_000)]).await,
        "ECHEANCE_HORS_ANNEE"
    );
    assert_eq!(essai(t.version + 1, &mensuel).await, "MODIFIEE_ENTRE_TEMPS");
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    let v = poser_echeancier(&pool, &comptable, t.id, t.version, &mensuel)
        .await
        .expect("posé");
    assert_eq!(v, t.version + 1);
    let lu = &lire(&pool, &m, m.annee).await[0];
    assert_eq!((lu.echeances.len(), lu.sans_echeancier), (9, false));
    // Reposé : l'ancien est marqué retiré.
    let v = poser_echeancier(&pool, &m.ctx, t.id, v, &periodes)
        .await
        .expect("reposé");
    assert_eq!(lire(&pool, &m, m.annee).await[0].echeances, periodes);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM echeance_tarif WHERE deleted_at IS NOT NULL"
        )
        .await,
        9
    );

    // Le montant change : l'échéancier suit en proportion.
    let r = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", CM2, 900_001)).await;
    assert!(r.echeances_ajustees);
    assert_eq!(r.version, v + 1);
    let lu = &lire(&pool, &m, m.annee).await[0];
    let montants: Vec<i64> = lu.echeances.iter().map(|x| x.montant).collect();
    assert_eq!(montants, [450_000, 450_001]);

    // La base garde la somme, les dates, et les dates de l'année.
    assert_eq!(
        refus(
            &pool,
            "UPDATE echeance_tarif SET montant = montant + 1
              WHERE deleted_at IS NULL AND date_limite = '2026-10-16'"
        )
        .await
        .code(),
        "ECHEANCIER_INCOMPLET"
    );
    assert_eq!(
        refus(&pool, "UPDATE tarif SET montant = 5").await.code(),
        "ECHEANCIER_INCOMPLET"
    );
    assert_eq!(
        refus(
            &pool,
            "UPDATE echeance_tarif SET date_limite = '2027-08-01' WHERE deleted_at IS NULL
               AND date_limite = '2027-01-20'"
        )
        .await
        .code(),
        "ECHEANCE_HORS_ANNEE"
    );
    assert_eq!(
        refus(
            &pool,
            "UPDATE echeance_tarif SET date_limite = '2026-10-16' WHERE deleted_at IS NULL
               AND date_limite = '2027-01-20'"
        )
        .await
        .code(),
        "ECHEANCES_MEME_JOUR"
    );
    // Retirer le tarif retire son échéancier.
    retirer_tarif(&pool, &m.ctx, r.id, r.version)
        .await
        .expect("retirer");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM echeance_tarif WHERE deleted_at IS NULL"
        )
        .await,
        0
    );
    assert_eq!(
        refus(&pool, "UPDATE echeance_tarif SET deleted_at = NULL WHERE id = (SELECT id FROM echeance_tarif WHERE date_limite = '2026-10-16' ORDER BY created_at DESC, id DESC LIMIT 1)").await.code(),
        "ECHEANCIER_INCOMPLET",
        "pas d'échéance vivante sur un tarif retiré"
    );
}

// --- Reconduction ------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn les_tarifs_se_reconduisent_a_l_annee_suivante(pool: PgPool) {
    let m = preparer(&pool).await;
    scolarite(&pool, &m).await;
    declarer_type_frais(&pool, &m.ctx, &type_frais("TENUE", "Tenue", true))
        .await
        .expect("tenue");
    declarer_type_frais(&pool, &m.ctx, &type_frais("EXAMEN", "Examen", true))
        .await
        .expect("examen");
    let s = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", ECOLE, 300_000)).await;
    let v = poser_echeancier(
        &pool,
        &m.ctx,
        s.id,
        s.version,
        &[
            e("Rentrée", date!(2026 - 10 - 05), 200_000),
            e("Février", date!(2027 - 02 - 28), 100_000),
        ],
    )
    .await
    .expect("échéancier");
    let c = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", CM2, 400_000)).await;
    // Une échéance au 30 juin : un an plus tard, hors d'une année qui finit le 15 juin.
    poser_echeancier(
        &pool,
        &m.ctx,
        c.id,
        c.version,
        &[e("Juin", date!(2027 - 06 - 30), 400_000)],
    )
    .await
    .expect("échéancier");
    poser(&pool, &m.ctx, &tarif(m.annee, "TENUE", ECOLE, 50_000)).await;
    let x = poser(&pool, &m.ctx, &tarif(m.annee, "EXAMEN", ECOLE, 20_000)).await;
    retirer_type_frais(&pool, &m.ctx, "TENUE")
        .await
        .expect("tenue retirée");
    retirer_tarif(&pool, &m.ctx, x.id, x.version)
        .await
        .expect("retiré");
    assert!(v > s.version);

    let suivante = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 15),
        },
    )
    .await
    .expect("année suivante");
    assert_eq!(
        suivante.tarifs_reconduits, 2,
        "ni le type retiré, ni le tarif retiré"
    );
    let lus = lire(&pool, &m, suivante.id).await;
    type Vu = (Option<String>, i64, Vec<(Date, i64)>);
    let vus: Vec<Vu> = lus
        .iter()
        .map(|t| {
            (
                t.niveau.clone(),
                t.montant,
                t.echeances
                    .iter()
                    .map(|x| (x.date_limite, x.montant))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        vus,
        [
            (
                None,
                300_000,
                vec![
                    (date!(2027 - 10 - 05), 200_000),
                    (date!(2028 - 02 - 28), 100_000)
                ]
            ),
            (Some("CM2".into()), 400_000, vec![])
        ]
    );
    assert!(
        lus[1].sans_echeancier,
        "repris sans échéancier, donc signalé"
    );
    // Les dates de l'année ne laissent pas une échéance dehors.
    let e = refus(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET date_debut = '2027-10-10' WHERE id = '{}'",
            suivante.id.0
        ),
    )
    .await;
    assert_eq!(e.code(), "ECHEANCE_HORS_ANNEE");
    // L'année d'avant n'a pas bougé (le tarif de la tenue y reste, son type est retiré).
    assert_eq!(lire(&pool, &m, m.annee).await.len(), 3);
}

// --- Concurrence -------------------------------------------------------------------------

/// Deux échéanciers posés en même temps sur le même tarif : un seul passe, en entier.
#[sqlx::test(migrations = false)]
async fn deux_echeanciers_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    scolarite(&pool, &m).await;
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    let t = poser(&pool, &m.ctx, &tarif(m.annee, "SCOLARITE", ECOLE, 300_000)).await;
    let mut version = t.version;
    for tour in 0..5u8 {
        let un = vec![
            e("Octobre", date!(2026 - 10 - 05), 100_000),
            e("Janvier", date!(2027 - 01 - 05), 200_000),
        ];
        let deux = vec![e("Rentrée", date!(2026 - 10 - 10), 300_000)];
        let (a, b) = tokio::join!(
            poser_echeancier(&pool, &m.ctx, t.id, version, &un),
            poser_echeancier(&pool, &comptable, t.id, version, &deux)
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|x| **x).count(),
            1,
            "tour {tour}"
        );
        let gagnant = if a.is_ok() { &un } else { &deux };
        let perdant = if a.is_ok() { b } else { a };
        assert_eq!(code(perdant), "MODIFIEE_ENTRE_TEMPS", "tour {tour}");
        let lu = lire(&pool, &m, m.annee).await.remove(0);
        assert_eq!(&lu.echeances, gagnant, "tour {tour} : jamais de mélange");
        version = lu.version;
    }
}

/// Deux tarifs posés en même temps sur la même portée neuve : une seule ligne.
#[sqlx::test(migrations = false)]
async fn deux_tarifs_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    scolarite(&pool, &m).await;
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    for (tour, niveau) in ["CP1", "CP2", "CE1", "CE2", "CM1"].iter().enumerate() {
        let (un, deux) = (
            tarif(m.annee, "SCOLARITE", (None, Some(niveau)), 100),
            tarif(m.annee, "SCOLARITE", (None, Some(niveau)), 200),
        );
        let (a, b) = tokio::join!(
            poser_tarif(&pool, &m.ctx, &un),
            poser_tarif(&pool, &comptable, &deux)
        );
        let (a, b) = (a.expect("premier"), b.expect("second"));
        assert_eq!(a.id, b.id, "tour {tour}");
        assert_eq!(
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM tarif t JOIN niveau n ON n.id = t.niveau_id
                      WHERE n.code = '{niveau}'"
                )
            )
            .await,
            1,
            "tour {tour}"
        );
    }
}
