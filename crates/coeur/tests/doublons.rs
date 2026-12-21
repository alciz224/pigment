//! Tranche T1 scolarité, sous-étape S3 : doublons et fusion, portée école (D91 à D95bis).

mod commun;

use std::time::Duration;

use coeur::Erreur;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::classes::{DemandeClasse, creer_classe};
use coeur::annee::{DemandeAnnee, cloturer_annee, demarrer_annee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::scolarite::doublons::{
    DemandeFusion, ecarter_doublon, fusionner_eleves, rechercher_doublons,
};
use coeur::scolarite::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, Inscrit, inscrire, modifier_eleve, quitter,
};
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use commun::{compter, decider_d_office, executer, installer, membre, utilisateur};
use domaine::doublons::Choix;
use domaine::enums::{LienTutelle, NiveauDoublon, Sexe, StatutInscription};
use domaine::id::{AnneeScolaireId, ClasseId, DoublonId, EleveId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

const NAISSANCE: Date = date!(2015 - 03 - 02);

async fn ouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    annee: &str,
    debut: Date,
    fin: Date,
) -> AnneeScolaireId {
    let a = ouvrir_annee(
        pool,
        ctx,
        &DemandeAnnee {
            annee: annee.into(),
            date_debut: debut,
            date_fin: fin,
        },
    )
    .await
    .expect("ouvrir l'année")
    .id;
    ouvrir_calendrier(
        pool,
        ctx,
        a,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    a
}

async fn annee_2026(pool: &PgPool, ctx: &Contexte) -> AnneeScolaireId {
    ouvrir(
        pool,
        ctx,
        "2026-2027",
        date!(2026 - 10 - 01),
        date!(2027 - 06 - 30),
    )
    .await
}

fn etat_civil(nom: &str, prenom: &str, naissance: Option<Date>) -> EtatCivil {
    EtatCivil {
        nom: nom.into(),
        prenom: prenom.into(),
        sexe: Sexe::Feminin,
        date_naissance: naissance,
        lieu_naissance: Some("Conakry".into()),
        nom_pere: None,
        nom_mere: None,
    }
}

fn demande(annee: AnneeScolaireId, eleve: EleveAInscrire, niveau: &str) -> DemandeInscription {
    DemandeInscription {
        annee,
        eleve,
        niveau: niveau.into(),
        serie: None,
        date_entree: None,
        redoublant: false,
    }
}

async fn nouvel_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    nom: &str,
    naissance: Option<Date>,
    niveau: &str,
) -> Inscrit {
    inscrire(
        pool,
        ctx,
        &demande(
            annee,
            EleveAInscrire::Nouveau(etat_civil(nom, "Fanta", naissance)),
            niveau,
        ),
    )
    .await
    .expect("inscrire")
}

async fn reinscrire(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    eleve: EleveId,
    niveau: &str,
) -> Inscrit {
    inscrire(
        pool,
        ctx,
        &demande(annee, EleveAInscrire::Connu(eleve), niveau),
    )
    .await
    .expect("réinscrire")
}

async fn classe(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    niveau: &str,
    nom: &str,
) -> ClasseId {
    creer_classe(
        pool,
        ctx,
        annee,
        &DemandeClasse {
            niveau: niveau.into(),
            serie: None,
            nom: nom.into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("classe")
}

async fn placer_sql(pool: &PgPool, inscription: InscriptionId, classe: ClasseId) {
    executer(
        pool,
        &format!(
            "UPDATE inscription SET classe_id = '{classe}', reparti_le = clock_timestamp() WHERE id = '{}'",
            inscription.0
        ),
    )
    .await;
}

async fn tutelle(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    nom: &str,
    contact: bool,
) {
    let t = creer_tuteur(
        pool,
        ctx,
        &FicheTuteur {
            nom: nom.into(),
            prenom: "Mariama".into(),
            telephone: None,
            profession: None,
        },
    )
    .await
    .expect("tuteur");
    rattacher_tuteur(
        pool,
        ctx,
        &DemandeTutelle {
            inscription,
            tuteur: t,
            lien: LienTutelle::Mere,
            contact_principal: contact,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
}

async fn la_paire(pool: &PgPool, ctx: &Contexte) -> DoublonId {
    let paires = rechercher_doublons(pool, ctx).await.expect("rechercher");
    assert_eq!(paires.len(), 1, "{paires:?}");
    paires[0].doublon
}

fn fusion(doublon: DoublonId) -> DemandeFusion {
    DemandeFusion {
        doublon,
        choix: Choix::default(),
    }
}

/// Aucune inscription ne vise une fiche fusionnée.
async fn sur_fiches_fusionnees(pool: &PgPool) -> i64 {
    compter(
        pool,
        "SELECT count(*) FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE e.fusionnee_dans_id IS NOT NULL",
    )
    .await
}

// --- Rechercher, écarter ---------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn recherche_puis_ecart(pool: PgPool) {
    let ctx = installer(&pool).await;
    let annee = annee_2026(&pool, &ctx).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Bah", Some(NAISSANCE), "CM2").await;
    assert!(a.avertissements.is_empty(), "{:?}", a.avertissements);
    let b = nouvel_eleve(&pool, &ctx, annee, "BAH", Some(NAISSANCE), "CM1").await;
    let doublon = b
        .avertissements
        .iter()
        .find(|w| w.code == "DOUBLON_POSSIBLE")
        .expect("avertissement");
    assert!(
        doublon.message.contains(&a.matricule),
        "{}",
        doublon.message
    );
    // Homonyme né un autre jour, élève d'un autre nom : rien.
    let c = nouvel_eleve(
        &pool,
        &ctx,
        annee,
        "Bah",
        Some(date!(2016 - 01 - 01)),
        "CM2",
    )
    .await;
    assert!(c.avertissements.is_empty());
    nouvel_eleve(&pool, &ctx, annee, "Sow", Some(NAISSANCE), "CM2").await;

    let paires = rechercher_doublons(&pool, &ctx).await.expect("rechercher");
    assert_eq!(paires.len(), 1);
    let p = &paires[0];
    assert_eq!(
        p.niveau,
        NiveauDoublon::QuasiCertain,
        "même date et même lieu"
    );
    assert_eq!(
        p.criteres,
        ["nom", "prenom", "date_naissance", "lieu_naissance"]
    );
    let (x, y) = if a.eleve.0 < b.eleve.0 {
        (a.eleve, b.eleve)
    } else {
        (b.eleve, a.eleve)
    };
    assert_eq!((p.eleve_a, p.eleve_b), (x, y), "paire ordonnée");
    // Une seconde recherche ne réécrit rien.
    let encore = rechercher_doublons(&pool, &ctx).await.expect("rechercher");
    assert_eq!(encore[0].doublon, p.doublon);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM doublon_potentiel").await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT version FROM doublon_potentiel").await,
        1
    );

    ecarter_doublon(&pool, &ctx, p.doublon)
        .await
        .expect("écarter");
    assert!(
        rechercher_doublons(&pool, &ctx)
            .await
            .expect("rechercher")
            .is_empty()
    );
    assert_eq!(
        code(ecarter_doublon(&pool, &ctx, p.doublon).await),
        "DOUBLON_DEJA_TRANCHE"
    );
    assert_eq!(
        code(fusionner_eleves(&pool, &ctx, &fusion(p.doublon)).await),
        "DOUBLON_DEJA_TRANCHE"
    );
    let examen = compter(
        &pool,
        &format!(
            "SELECT count(*) FROM doublon_potentiel WHERE statut = 'ecarte'
                AND examine_par = '{}' AND examine_le IS NOT NULL AND appareil_id = '{}'",
            ctx.utilisateur_id.0, ctx.appareil_id.0
        ),
    )
    .await;
    assert_eq!(examen, 1);
}

#[sqlx::test(migrations = false)]
async fn le_nom_seul_ne_propose_rien(pool: PgPool) {
    let ctx = installer(&pool).await;
    let annee = annee_2026(&pool, &ctx).await;
    let mut e = etat_civil("Bah", "Fanta", None);
    e.lieu_naissance = None;
    for _ in 0..2 {
        let i = inscrire(
            &pool,
            &ctx,
            &demande(annee, EleveAInscrire::Nouveau(e.clone()), "CM2"),
        )
        .await
        .expect("inscrire");
        assert!(
            i.avertissements
                .iter()
                .all(|w| w.code != "DOUBLON_POSSIBLE")
        );
    }
    assert!(
        rechercher_doublons(&pool, &ctx)
            .await
            .expect("rechercher")
            .is_empty()
    );
}

// --- Fusionner -------------------------------------------------------------------------

/// Deux fiches du même enfant, créées en 2026-2027 (année clôturée ensuite), réinscrites
/// toutes deux en 2027-2028.
#[sqlx::test(migrations = false)]
async fn fusion_rattache_tout(pool: PgPool) {
    let ctx = installer(&pool).await;
    let ancienne = annee_2026(&pool, &ctx).await;
    let x = nouvel_eleve(&pool, &ctx, ancienne, "Bah", Some(NAISSANCE), "CM1").await;
    let y = nouvel_eleve(&pool, &ctx, ancienne, "Bah", Some(NAISSANCE), "CM1").await;
    let cm1 = classe(&pool, &ctx, ancienne, "CM1", "CM1 A").await;
    placer_sql(&pool, x.inscription, cm1).await;
    placer_sql(&pool, y.inscription, cm1).await;
    let v = compter(
        &pool,
        &format!(
            "SELECT version FROM annee_scolaire WHERE id = '{}'",
            ancienne.0
        ),
    )
    .await;
    let v = demarrer_annee(&pool, &ctx, ancienne, v)
        .await
        .expect("démarrer");
    decider_d_office(&pool).await;
    cloturer_annee(&pool, &ctx, ancienne, v)
        .await
        .expect("clôturer");

    let annee = ouvrir(
        &pool,
        &ctx,
        "2027-2028",
        date!(2027 - 10 - 01),
        date!(2028 - 06 - 30),
    )
    .await;
    let x2 = reinscrire(&pool, &ctx, annee, x.eleve, "CM2").await;
    let y2 = reinscrire(&pool, &ctx, annee, y.eleve, "CM2").await;
    tutelle(&pool, &ctx, y2.inscription, "Diallo", true).await;
    tutelle(&pool, &ctx, x2.inscription, "Sow", true).await;
    let cm2 = classe(&pool, &ctx, annee, "CM2", "CM2 A").await;
    placer_sql(&pool, y2.inscription, cm2).await;
    // Un compte de portail sur la fiche qui disparaît.
    let compte = utilisateur(&pool).await;
    executer(
        &pool,
        &format!(
            "UPDATE eleve SET utilisateur_id = '{compte}' WHERE id = '{}'",
            y.eleve.0
        ),
    )
    .await;

    let doublon = la_paire(&pool, &ctx).await;
    let f = fusionner_eleves(
        &pool,
        &ctx,
        &DemandeFusion {
            doublon,
            choix: Choix {
                lieu_naissance: Some("  Kindia ".into()),
                prenom: Some("Fanta Binta".into()),
                ..Choix::default()
            },
        },
    )
    .await
    .expect("fusionner");
    assert_eq!(
        (f.eleve_garde, f.eleve_fusionne),
        (x.eleve, y.eleve),
        "la plus ancienne reste"
    );
    assert_eq!(
        (f.inscriptions_rattachees, f.inscriptions_ecartees),
        (2, 2),
        "une ligne en double par année, clôturée comprise"
    );

    let compte_de = |sql: String| {
        let pool = pool.clone();
        async move { compter(&pool, &sql).await }
    };
    // Toutes les inscriptions de Y, année clôturée comprise, sont sur X.
    assert_eq!(sur_fiches_fusionnees(&pool).await, 0);
    assert_eq!(
        compte_de(format!(
            "SELECT count(*) FROM inscription WHERE eleve_id = '{}' AND id = '{}'",
            x.eleve.0, y.inscription.0
        ))
        .await,
        1,
        "année clôturée"
    );
    // Une seule inscription en cours en 2027-2028 : celle qui a une classe.
    assert_eq!(
        compte_de(format!(
            "SELECT count(*) FROM inscription WHERE eleve_id = '{}' AND annee_scolaire_id = '{}'
                AND deleted_at IS NULL",
            x.eleve.0, annee.0
        ))
        .await,
        1
    );
    assert_eq!(
        compte_de(format!(
            "SELECT count(*) FROM inscription WHERE id = '{}' AND deleted_at IS NOT NULL",
            x2.inscription.0
        ))
        .await,
        1
    );
    // Les tuteurs de la ligne mise de côté sont recopiés ; un seul contact principal.
    let tutelles = format!(
        "SELECT count(*) FROM tutelle WHERE inscription_id = '{}' AND deleted_at IS NULL",
        y2.inscription.0
    );
    assert_eq!(compte_de(tutelles.clone()).await, 2);
    assert_eq!(
        compte_de(format!("{tutelles} AND contact_principal")).await,
        1
    );
    // Matricule et compte (D95).
    let matricule = compter(
        &pool,
        &format!(
            "SELECT count(*) FROM matricule_ecole WHERE eleve_id = '{}' AND matricule = '{}' AND deleted_at IS NULL",
            x.eleve.0, x.matricule
        ),
    )
    .await;
    assert_eq!(matricule, 1);
    assert_eq!(
        compte_de(format!(
            "SELECT count(*) FROM fusion_eleve WHERE id = '{}' AND realisee_par = '{}'
                AND elements_rattaches -> 'matricules_ecole' = '[\"{}\"]'
                AND valeurs_choisies ->> 'lieu_naissance' = 'Kindia'",
            f.fusion.0, ctx.utilisateur_id.0, y.matricule
        ))
        .await,
        1
    );
    assert_eq!(
        compte_de(format!(
            "SELECT count(*) FROM eleve WHERE id = '{}' AND utilisateur_id = '{compte}'
                AND lieu_naissance = 'Kindia' AND prenom = 'Fanta Binta' AND nom_recherche = 'bah fanta binta'",
            x.eleve.0
        ))
        .await,
        1
    );
    assert_eq!(
        compte_de(format!(
            "SELECT count(*) FROM eleve WHERE id = '{}' AND fusionnee_dans_id = '{}'
                AND utilisateur_id IS NULL AND deleted_at IS NULL",
            y.eleve.0, x.eleve.0
        ))
        .await,
        1,
        "la fiche fusionnée reste (D94)"
    );
    assert_eq!(
        compte_de("SELECT count(*) FROM doublon_potentiel WHERE statut = 'fusionne'".into()).await,
        1
    );
    // Plus rien à examiner ; la fiche fusionnée ne s'inscrit plus.
    assert!(
        rechercher_doublons(&pool, &ctx)
            .await
            .expect("rechercher")
            .is_empty()
    );
    assert_eq!(
        code(
            inscrire(
                &pool,
                &ctx,
                &demande(annee, EleveAInscrire::Connu(y.eleve), "CM2")
            )
            .await
        ),
        "ELEVE_FUSIONNE"
    );
    // La base le refuse aussi.
    let e = commun::refus(
        &pool,
        &format!(
            "UPDATE inscription SET eleve_id = '{}' WHERE id = '{}'",
            y.eleve.0, y2.inscription.0
        ),
    )
    .await;
    assert_eq!(e.code(), "ELEVE_FUSIONNE");
}

#[sqlx::test(migrations = false)]
async fn annee_cloturee_reste_fermee_hors_fusion(pool: PgPool) {
    let ctx = installer(&pool).await;
    let ancienne = annee_2026(&pool, &ctx).await;
    let x = nouvel_eleve(&pool, &ctx, ancienne, "Bah", Some(NAISSANCE), "CM1").await;
    let y = nouvel_eleve(&pool, &ctx, ancienne, "Sow", Some(NAISSANCE), "CM1").await;
    let cm1 = classe(&pool, &ctx, ancienne, "CM1", "CM1 A").await;
    placer_sql(&pool, x.inscription, cm1).await;
    placer_sql(&pool, y.inscription, cm1).await;
    let v = compter(
        &pool,
        &format!(
            "SELECT version FROM annee_scolaire WHERE id = '{}'",
            ancienne.0
        ),
    )
    .await;
    let v = demarrer_annee(&pool, &ctx, ancienne, v)
        .await
        .expect("démarrer");
    decider_d_office(&pool).await;
    cloturer_annee(&pool, &ctx, ancienne, v)
        .await
        .expect("clôturer");

    async fn essai(pool: &PgPool, fusion: bool, sql: &str) -> Result<(), Erreur> {
        let mut tx = pool.begin().await.expect("transaction");
        if fusion {
            sqlx::query("SELECT set_config('pigment.fusion', 'on', true)")
                .execute(&mut *tx)
                .await
                .expect("réglage");
        }
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut *tx)
            .await
            .map_err(Erreur::from)?;
        tx.commit().await.expect("commit");
        Ok(())
    }
    let changer_eleve = format!(
        "UPDATE inscription SET eleve_id = '{}' WHERE id = '{}'",
        x.eleve.0, y.inscription.0
    );
    assert_eq!(
        code(essai(&pool, false, &changer_eleve).await),
        "ANNEE_CLOTUREE"
    );
    let autre = format!(
        "UPDATE inscription SET redoublant = true WHERE id = '{}'",
        y.inscription.0
    );
    assert_eq!(code(essai(&pool, true, &autre).await), "ANNEE_CLOTUREE");
    let les_deux = format!(
        "UPDATE inscription SET eleve_id = '{}', classe_id = NULL, reparti_le = NULL WHERE id = '{}'",
        x.eleve.0, y.inscription.0
    );
    assert_eq!(code(essai(&pool, true, &les_deux).await), "ANNEE_CLOTUREE");
    let insertion = format!(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, gen_random_uuid(), 'mere'
           FROM inscription WHERE id = '{}'",
        y.inscription.0
    );
    assert_eq!(code(essai(&pool, true, &insertion).await), "ANNEE_CLOTUREE");
    // Le réglage ne dure que la transaction.
    essai(
        &pool,
        true,
        &format!(
            "UPDATE inscription SET deleted_at = now() WHERE id = '{}'",
            x.inscription.0
        ),
    )
    .await
    .expect("mise de côté pendant une fusion");
    assert_eq!(
        code(
            essai(
                &pool,
                false,
                &format!(
                    "UPDATE inscription SET deleted_at = NULL WHERE id = '{}'",
                    x.inscription.0
                )
            )
            .await
        ),
        "ANNEE_CLOTUREE"
    );
    essai(&pool, true, &changer_eleve)
        .await
        .expect("changement d'élève pendant une fusion");
}

#[sqlx::test(migrations = false)]
async fn fusion_refusee(pool: PgPool) {
    let ctx = installer(&pool).await;
    let annee = annee_2026(&pool, &ctx).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Bah", Some(NAISSANCE), "CM2").await;
    let b = nouvel_eleve(&pool, &ctx, annee, "Bah", Some(NAISSANCE), "CM2").await;
    let doublon = la_paire(&pool, &ctx).await;

    let comptable = membre(&pool, &ctx, "622000222", "comptable").await;
    assert_eq!(
        code(rechercher_doublons(&pool, &comptable).await),
        "INTERDIT"
    );
    assert_eq!(
        code(fusionner_eleves(&pool, &comptable, &fusion(doublon)).await),
        "INTERDIT"
    );
    assert_eq!(
        code(ecarter_doublon(&pool, &comptable, doublon).await),
        "INTERDIT"
    );

    // Un matricule national : l'administrateur de la plateforme (D91, D92).
    executer(
        &pool,
        &format!(
            "UPDATE eleve SET matricule_national = 'GN-1' WHERE id = '{}'",
            b.eleve.0
        ),
    )
    .await;
    assert_eq!(
        code(fusionner_eleves(&pool, &ctx, &fusion(doublon)).await),
        "MATRICULE_NATIONAL_PRESENT"
    );
    executer(
        &pool,
        &format!(
            "UPDATE eleve SET matricule_national = NULL WHERE id = '{}'",
            b.eleve.0
        ),
    )
    .await;

    // Une fiche corrigée depuis la recherche : plus de ressemblance.
    let v = compter(
        &pool,
        &format!("SELECT version FROM eleve WHERE id = '{}'", b.eleve.0),
    )
    .await;
    let mut corrige = etat_civil("Bah", "Fanta", Some(date!(2014 - 05 - 05)));
    corrige.sexe = Sexe::Feminin;
    modifier_eleve(&pool, &ctx, b.eleve, v, &corrige)
        .await
        .expect("corriger");
    assert_eq!(
        code(fusionner_eleves(&pool, &ctx, &fusion(doublon)).await),
        "FICHES_DIFFERENTES"
    );

    // Choix vide : refusé comme une saisie.
    modifier_eleve(
        &pool,
        &ctx,
        b.eleve,
        v + 1,
        &etat_civil("Bah", "Fanta", Some(NAISSANCE)),
    )
    .await
    .expect("corriger");
    let vide = DemandeFusion {
        doublon,
        choix: Choix {
            nom: Some("  ".into()),
            ..Choix::default()
        },
    };
    assert_eq!(
        fusionner_eleves(&pool, &ctx, &vide)
            .await
            .expect_err("refus")
            .famille(),
        coeur::Famille::Validation
    );

    // Rien d'écrit par ces refus.
    assert_eq!(compter(&pool, "SELECT count(*) FROM fusion_eleve").await, 0);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM eleve WHERE fusionnee_dans_id IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE eleve_id = '{}'",
                a.eleve.0
            )
        )
        .await,
        1
    );
    // Le secrétariat peut fusionner (D92).
    let secretaire = membre(&pool, &ctx, "622000444", "secretaire").await;
    let f = fusionner_eleves(&pool, &secretaire, &fusion(doublon))
        .await
        .expect("fusionner");
    assert_eq!(
        f.inscriptions_ecartees, 1,
        "deux inscriptions en cours sans classe : la plus ancienne reste"
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE id = '{}' AND deleted_at IS NULL",
                a.inscription.0
            )
        )
        .await,
        1
    );
    assert_eq!(
        code(fusionner_eleves(&pool, &ctx, &fusion(doublon)).await),
        "DOUBLON_DEJA_TRANCHE"
    );
}

// --- Concurrence -----------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_recherches_simultanees(pool: PgPool) {
    let ctx = installer(&pool).await;
    let annee = annee_2026(&pool, &ctx).await;
    for _ in 0..3 {
        nouvel_eleve(&pool, &ctx, annee, "Bah", Some(NAISSANCE), "CM2").await;
    }
    for _ in 0..3 {
        executer(&pool, "UPDATE doublon_potentiel SET deleted_at = now()").await;
        let (r1, r2) = tokio::join!(
            rechercher_doublons(&pool, &ctx),
            rechercher_doublons(&pool, &ctx)
        );
        let (r1, r2) = (r1.expect("première"), r2.expect("seconde"));
        assert_eq!(r1.len(), 3);
        let ids = |r: &[coeur::scolarite::doublons::PaireAExaminer]| {
            r.iter().map(|p| p.doublon).collect::<Vec<_>>()
        };
        assert_eq!(ids(&r1), ids(&r2));
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM doublon_potentiel WHERE deleted_at IS NULL"
            )
            .await,
            3
        );
    }
}

/// Une réinscription pendant la fusion : elle passe avant (et la fusion l'emporte avec elle),
/// ou elle attend et elle est refusée. Jamais d'inscription sur la fiche fusionnée.
#[sqlx::test(migrations = false)]
async fn fusion_pendant_une_reinscription(pool: PgPool) {
    let ctx = installer(&pool).await;
    let annee = annee_2026(&pool, &ctx).await;
    for delai in [0, 2, 5, 10, 20, 40] {
        let nom = format!("Bah{delai}");
        let x = nouvel_eleve(&pool, &ctx, annee, &nom, Some(NAISSANCE), "CM2").await;
        let y = nouvel_eleve(&pool, &ctx, annee, &nom, Some(NAISSANCE), "CM2").await;
        quitter(
            &pool,
            &ctx,
            y.inscription,
            StatutInscription::Abandon,
            Some(date!(2026 - 12 - 01)),
        )
        .await
        .expect("abandon");
        let doublon = rechercher_doublons(&pool, &ctx)
            .await
            .expect("rechercher")
            .into_iter()
            .find(|p| [p.eleve_a, p.eleve_b].contains(&y.eleve))
            .expect("paire")
            .doublon;
        let demande_fusion = fusion(doublon);
        let (f, i) = tokio::join!(fusionner_eleves(&pool, &ctx, &demande_fusion), async {
            tokio::time::sleep(Duration::from_millis(delai)).await;
            inscrire(
                &pool,
                &ctx,
                &demande(annee, EleveAInscrire::Connu(y.eleve), "CM2"),
            )
            .await
        });
        f.expect("la fusion passe");
        if let Err(e) = i {
            assert_eq!(e.code(), "ELEVE_FUSIONNE");
        }
        assert_eq!(sur_fiches_fusionnees(&pool).await, 0, "délai {delai}");
        assert_eq!(
            compter(
                &pool,
                &format!(
                    "SELECT count(*) FROM inscription WHERE eleve_id = '{}' AND statut = 'inscrit'
                        AND deleted_at IS NULL",
                    x.eleve.0
                )
            )
            .await,
            1
        );
    }
}

/// Trois fiches du même enfant, deux fusions en même temps : quel que soit l'ordre, aucune
/// inscription ne reste sur une fiche fusionnée, et chaque fiche n'est fusionnée qu'une fois.
#[sqlx::test(migrations = false)]
async fn deux_fusions_simultanees(pool: PgPool) {
    let ctx = installer(&pool).await;
    let annee = annee_2026(&pool, &ctx).await;
    for tour in 0..3 {
        let nom = format!("Bah{tour}");
        let mut eleves = Vec::new();
        for _ in 0..3 {
            eleves.push(
                nouvel_eleve(&pool, &ctx, annee, &nom, Some(NAISSANCE), "CM2")
                    .await
                    .eleve,
            );
        }
        let paires: Vec<_> = rechercher_doublons(&pool, &ctx)
            .await
            .expect("rechercher")
            .into_iter()
            .filter(|p| eleves.contains(&p.eleve_a))
            .collect();
        assert_eq!(paires.len(), 3);
        let (d1, d2) = (fusion(paires[0].doublon), fusion(paires[2].doublon));
        let (r1, r2) = tokio::join!(
            fusionner_eleves(&pool, &ctx, &d1),
            fusionner_eleves(&pool, &ctx, &d2)
        );
        for r in [r1, r2] {
            if let Err(e) = r {
                assert!(
                    ["ELEVE_FUSIONNE", "DOUBLON_DEJA_TRANCHE"].contains(&e.code()),
                    "{e:?}"
                );
            }
        }
        assert_eq!(sur_fiches_fusionnees(&pool).await, 0, "tour {tour}");
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM eleve WHERE fusionnee_dans_id = id"
            )
            .await,
            0
        );
        // Une fiche fusionnée pointe vers une fiche active.
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM eleve e JOIN eleve g ON g.id = e.fusionnee_dans_id
                  WHERE g.fusionnee_dans_id IS NOT NULL"
            )
            .await,
            0
        );
    }
}
