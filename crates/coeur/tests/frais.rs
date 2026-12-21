//! Finances, sous-étape F2 : frais des élèves, échéancier de l'élève, réductions, compte
//! (SERVICES.md « Sous-étape F2 »).

mod commun;

use coeur::Famille;
use coeur::contexte::Contexte;
use coeur::finances::compte::{Compte, compte, frais_manquants, fratries, types_de_reduction};
use coeur::finances::eleves::{
    DemandeReduction, DemandeSouscription, DemandeTypeReduction, accorder_reduction, annuler_frais,
    annuler_reduction, declarer_type_reduction, poser_echeancier_eleve, rattraper_frais,
    retirer_type_reduction, souscrire,
};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, declarer_type_frais, poser_echeancier, poser_tarif,
    retirer_tarif, retirer_type_frais,
};
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, Inscrit, inscrire, quitter,
};
use coeur::scolarite::tuteurs::{DemandeTutelle, rattacher_tuteur};
use commun::notes::{Monde, code, evaluation, notee, noter, preparer};
use commun::{compter, membre, refus};
use domaine::enums::{
    CategorieFrais, LienTutelle, ModeReduction, Sexe, StatutFrais, StatutInscription,
    StatutReduction,
};
use domaine::finances::{Echeance, EtatEcheance};
use domaine::id::{FraisId, InscriptionId, TuteurId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn e(libelle: &str, d: Date, montant: i64) -> Echeance {
    Echeance {
        libelle: libelle.into(),
        date_limite: d,
        montant,
    }
}

fn trois(montant: i64) -> Vec<Echeance> {
    vec![
        e("Octobre", date!(2026 - 10 - 31), montant),
        e("Janvier", date!(2027 - 01 - 31), montant),
        e("Avril", date!(2027 - 04 - 30), montant),
    ]
}

/// L'école : scolarité obligatoire (école 600 000 en trois fois ; CM2 750 000 sans
/// échéancier), cantine à la souscription (école 90 000 en trois fois), tenue sans tarif.
async fn tarifer(pool: &PgPool, m: &Monde) {
    for (c, l, cat, o) in [
        ("SCOLARITE", "Scolarité", CategorieFrais::Scolarite, true),
        ("CANTINE", "Cantine", CategorieFrais::Cantine, false),
        ("TENUE", "Tenue", CategorieFrais::Tenue, false),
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
    for (t, niveau, montant, ech) in [
        ("SCOLARITE", None, 600_000, Some(200_000)),
        ("SCOLARITE", Some("CM2"), 750_000, None),
        ("CANTINE", None, 90_000, Some(30_000)),
    ] {
        let p = poser_tarif(
            pool,
            &m.ctx,
            &DemandeTarif {
                annee: m.annee,
                type_frais: t.into(),
                cycle: None,
                niveau: niveau.map(str::to_owned),
                montant,
            },
        )
        .await
        .expect("tarif");
        if let Some(x) = ech {
            poser_echeancier(pool, &m.ctx, p.id, p.version, &trois(x))
                .await
                .expect("échéancier");
        }
    }
}

async fn inscrire_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    m: &Monde,
    nom: &str,
    niveau: &str,
    entree: Option<Date>,
) -> Inscrit {
    inscrire(
        pool,
        ctx,
        &DemandeInscription {
            annee: m.annee,
            eleve: EleveAInscrire::Nouveau(EtatCivil {
                nom: nom.into(),
                prenom: "Ibrahima".into(),
                sexe: Sexe::Masculin,
                date_naissance: Some(date!(2016 - 05 - 04)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            niveau: niveau.into(),
            serie: None,
            date_entree: entree,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire")
}

async fn lire(pool: &PgPool, m: &Monde, i: InscriptionId) -> Compte {
    compte(pool, &m.ctx, i, date!(2026 - 12 - 01))
        .await
        .expect("compte")
}

fn ligne<'a>(c: &'a Compte, type_frais: &str) -> &'a coeur::finances::compte::LigneCompte {
    c.frais
        .iter()
        .find(|l| l.type_frais == type_frais && l.statut == StatutFrais::Actif)
        .expect("frais actif")
}

fn montants(l: &coeur::finances::compte::LigneCompte) -> Vec<i64> {
    l.echeances.iter().map(|x| x.montant).collect()
}

// --- Création des frais -------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn les_frais_naissent_avec_l_inscription(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    // CM2 : le tarif du niveau, sans échéancier (dû en une fois à la fin de l'année).
    let a = inscrire_eleve(&pool, &m.ctx, &m, "Kaba", "CM2", None).await;
    assert_eq!(a.frais_crees, 1, "la cantine attend la souscription");
    let c = lire(&pool, &m, a.inscription).await;
    assert_eq!(c.frais.len(), 1);
    let s = ligne(&c, "SCOLARITE");
    assert_eq!(s.montant_initial, 750_000);
    assert!(s.sans_echeancier);
    assert_eq!(
        (
            s.echeances[0].date_limite,
            s.echeances[0].montant,
            s.echeances[0].etat
        ),
        (date!(2027 - 06 - 30), 750_000, EtatEcheance::AVenir)
    );
    assert_eq!((c.du, c.restant, c.impaye), (750_000, 750_000, 0));
    // CM1 : le tarif de l'école, échéancier copié ; l'échéance d'octobre est en retard.
    let b = inscrire_eleve(&pool, &m.ctx, &m, "Keita", "CM1", None).await;
    let c = lire(&pool, &m, b.inscription).await;
    let s = ligne(&c, "SCOLARITE");
    assert_eq!(s.montant_initial, 600_000);
    assert_eq!(montants(s), [200_000; 3]);
    assert_eq!(s.echeances[0].etat, EtatEcheance::EnRetard);
    assert_eq!(c.impaye, 200_000, "seule l'échéance passée est un impayé");
    // Arrivée en février : seule l'échéance d'avril ; en juin : la dernière quand même.
    let f = inscrire_eleve(
        &pool,
        &m.ctx,
        &m,
        "Kourouma",
        "CM1",
        Some(date!(2027 - 02 - 01)),
    )
    .await;
    let s = lire(&pool, &m, f.inscription).await;
    assert_eq!(
        (
            ligne(&s, "SCOLARITE").montant_initial,
            montants(ligne(&s, "SCOLARITE"))
        ),
        (200_000, vec![200_000])
    );
    let j = inscrire_eleve(
        &pool,
        &m.ctx,
        &m,
        "Kanté",
        "CM1",
        Some(date!(2027 - 06 - 01)),
    )
    .await;
    let s = lire(&pool, &m, j.inscription).await;
    assert_eq!(
        montants(ligne(&s, "SCOLARITE")),
        [200_000],
        "au moins la dernière"
    );
    // L'école modifie ensuite le tarif : les frais déjà créés gardent leur montant (D61).
    poser_tarif(
        &pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: Some("CM2".into()),
            montant: 800_000,
        },
    )
    .await
    .expect("nouveau montant");
    let c = lire(&pool, &m, a.inscription).await;
    assert_eq!(ligne(&c, "SCOLARITE").montant_initial, 750_000);
    // Auteur et appareil sur ce qui est écrit ; la base fige le montant.
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM frais_du WHERE modifie_par IS NULL OR appareil_id IS NULL"
        )
        .await
            + compter(
                &pool,
                "SELECT count(*) FROM echeance_eleve WHERE modifie_par IS NULL OR appareil_id IS NULL"
            )
            .await,
        0
    );
    assert_eq!(
        refus(&pool, "UPDATE frais_du SET montant_initial = 1")
            .await
            .code(),
        "MONTANT_FIGE"
    );
    // Un tarif sous des frais actifs ne se retire pas.
    let (tid, tv): (uuid::Uuid, i64) =
        sqlx::query_as("SELECT id, version FROM tarif WHERE niveau_id IS NOT NULL")
            .fetch_one(&pool)
            .await
            .expect("tarif");
    assert_eq!(
        code(retirer_tarif(&pool, &m.ctx, domaine::id::TarifId(tid), tv).await),
        "TARIF_UTILISE"
    );
}

#[sqlx::test(migrations = false)]
async fn le_rattrapage_cree_les_frais_oublies(pool: PgPool) {
    // Les trois élèves du monde sont inscrits avant que l'école fixe ses tarifs.
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    let manquants = frais_manquants(&pool, &m.ctx, m.annee)
        .await
        .expect("manquants");
    let noms: Vec<(&str, &str)> = manquants
        .iter()
        .map(|x| (x.nom.as_str(), x.type_frais.as_str()))
        .collect();
    assert_eq!(
        noms,
        [
            ("Bah", "SCOLARITE"),
            ("Camara", "SCOLARITE"),
            ("Diallo", "SCOLARITE")
        ]
    );
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(
        code(rattraper_frais(&pool, &secretaire, m.annee).await),
        "INTERDIT"
    );
    assert_eq!(
        rattraper_frais(&pool, &m.ctx, m.annee)
            .await
            .expect("rattraper"),
        3
    );
    assert_eq!(
        rattraper_frais(&pool, &m.ctx, m.annee)
            .await
            .expect("relancé"),
        0
    );
    // Un frais annulé par l'école n'est ni « manquant » ni recréé.
    let c = lire(&pool, &m, m.eleves[0]).await;
    let s = ligne(&c, "SCOLARITE");
    annuler_frais(&pool, &m.ctx, s.id, s.version, "Enfant du personnel")
        .await
        .expect("annuler");
    assert!(
        frais_manquants(&pool, &m.ctx, m.annee)
            .await
            .expect("manquants")
            .is_empty()
    );
    assert_eq!(
        rattraper_frais(&pool, &m.ctx, m.annee)
            .await
            .expect("encore"),
        0
    );
    // Un élève parti n'a plus de frais rattrapés : ses frais déjà créés restent dus.
    let d = inscrire_eleve(&pool, &m.ctx, &m, "Doumbouya", "CM1", None).await;
    quitter(
        &pool,
        &m.ctx,
        d.inscription,
        StatutInscription::Abandon,
        Some(date!(2026 - 11 - 15)),
    )
    .await
    .expect("quitter");
    let c = lire(&pool, &m, d.inscription).await;
    assert_eq!(c.restant, 600_000);
}

#[sqlx::test(migrations = false)]
async fn souscrire_et_annuler_un_frais(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    let a = inscrire_eleve(&pool, &m.ctx, &m, "Kaba", "CM1", None).await;
    let demande = |t: &str, montant: Option<i64>| DemandeSouscription {
        inscription: a.inscription,
        type_frais: t.into(),
        montant,
    };
    // Montant donné à la main : l'échéancier suit, en proportion.
    let cantine = souscrire(&pool, &m.ctx, &demande("cantine", Some(60_000)))
        .await
        .expect("cantine");
    let c = lire(&pool, &m, a.inscription).await;
    assert_eq!(ligne(&c, "CANTINE").id, cantine);
    assert_eq!(montants(ligne(&c, "CANTINE")), [20_000; 3]);
    // Refus, dans l'ordre des règles ; rien n'est écrit.
    assert_eq!(
        code(souscrire(&pool, &m.ctx, &demande("CANTINE", None)).await),
        "FRAIS_DEJA_DU"
    );
    assert_eq!(
        code(souscrire(&pool, &m.ctx, &demande("TENUE", None)).await),
        "TARIF_ABSENT"
    );
    assert_eq!(
        code(souscrire(&pool, &m.ctx, &demande("PISCINE", None)).await),
        "TYPE_FRAIS_INCONNU"
    );
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(
        code(souscrire(&pool, &secretaire, &demande("CANTINE", None)).await),
        "INTERDIT"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM frais_du").await, 2);
    // Annuler : motif, version, une seule fois ; il reste lisible, et se souscrit à nouveau.
    let l = ligne(&c, "CANTINE").clone();
    assert_eq!(
        code(annuler_frais(&pool, &comptable, cantine, l.version, "  ").await),
        "MOTIF_OBLIGATOIRE"
    );
    assert_eq!(
        code(annuler_frais(&pool, &comptable, cantine, l.version + 1, "Arrêt").await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    annuler_frais(&pool, &comptable, cantine, l.version, "Arrête la cantine")
        .await
        .expect("annuler");
    let v = l.version + 1;
    assert_eq!(
        code(annuler_frais(&pool, &comptable, cantine, v, "Encore").await),
        "FRAIS_DEJA_ANNULE"
    );
    let c = lire(&pool, &m, a.inscription).await;
    let annule = c.frais.iter().find(|x| x.id == cantine).expect("lisible");
    assert_eq!(
        (annule.statut, annule.motif_annulation.as_deref()),
        (StatutFrais::Annule, Some("Arrête la cantine"))
    );
    assert_eq!(c.du, 600_000, "un frais annulé n'est plus dû");
    assert_eq!(
        code(souscrire(&pool, &comptable, &demande("CANTINE", Some(0))).await),
        "MONTANT_NON_POSITIF"
    );
    souscrire(&pool, &comptable, &demande("CANTINE", None))
        .await
        .expect("souscrite à nouveau");
    // La base : un frais annulé ne revient pas ; un type inactif ne se souscrit pas.
    assert_eq!(
        refus(
            &pool,
            &format!("UPDATE frais_du SET statut = 'actif', motif_annulation = NULL, annule_le = NULL WHERE id = '{}'", cantine.0)
        )
        .await
        .code(),
        "FRAIS_ANNULE"
    );
    retirer_type_frais(&pool, &m.ctx, "CANTINE")
        .await
        .expect("retirer");
    let b = inscrire_eleve(&pool, &m.ctx, &m, "Keita", "CM1", None).await;
    assert_eq!(
        code(
            souscrire(
                &pool,
                &m.ctx,
                &DemandeSouscription {
                    inscription: b.inscription,
                    type_frais: "CANTINE".into(),
                    montant: None,
                }
            )
            .await
        ),
        "TYPE_FRAIS_INACTIF"
    );
    // Élève parti : plus de nouveau frais (service et base).
    quitter(
        &pool,
        &m.ctx,
        b.inscription,
        StatutInscription::Transfere,
        Some(date!(2026 - 11 - 15)),
    )
    .await
    .expect("quitter");
    declarer_type_frais(
        &pool,
        &m.ctx,
        &DemandeTypeFrais {
            code: "CANTINE".into(),
            libelle: "Cantine".into(),
            categorie: CategorieFrais::Cantine,
            obligatoire: false,
        },
    )
    .await
    .expect("réactiver");
    assert_eq!(
        code(
            souscrire(
                &pool,
                &m.ctx,
                &DemandeSouscription {
                    inscription: b.inscription,
                    type_frais: "CANTINE".into(),
                    montant: None,
                }
            )
            .await
        ),
        "INSCRIPTION_INACTIVE"
    );
}

#[sqlx::test(migrations = false)]
async fn un_changement_de_classe_ne_fait_pas_payer_deux_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    rattraper_frais(&pool, &m.ctx, m.annee)
        .await
        .expect("rattraper");
    // Une note, puis le changement de classe : une nouvelle inscription (D21).
    let ev = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 20)).await;
    noter(&pool, &m.prof, ev, &[notee(m.eleves[0], "12")]).await;
    let ch = changer_de_classe(&pool, &m.ctx, m.eleves[0], m.cm2b, date!(2027 - 01 - 10))
        .await
        .expect("changer");
    assert!(ch.nouvelle_inscription);
    // Le compte se lit sur la chaîne : le frais reste sur l'inscription d'origine.
    let c = lire(&pool, &m, ch.inscription).await;
    assert_eq!(c.frais.len(), 1);
    assert_eq!(ligne(&c, "SCOLARITE").inscription, m.eleves[0]);
    assert_eq!(c.du, 750_000);
    assert_eq!(
        code(
            souscrire(
                &pool,
                &m.ctx,
                &DemandeSouscription {
                    inscription: ch.inscription,
                    type_frais: "SCOLARITE".into(),
                    montant: None,
                }
            )
            .await
        ),
        "FRAIS_DEJA_DU"
    );
    assert_eq!(
        rattraper_frais(&pool, &m.ctx, m.annee).await.expect("rien"),
        0
    );
    // La base le garantit aussi : un second frais actif du même type est refusé.
    let sql = format!(
        "INSERT INTO frais_du (id, ecole_id, annee_scolaire_id, inscription_id, eleve_id, tarif_id,
                               type_frais_id, montant_initial)
         SELECT gen_random_uuid(), i.ecole_id, i.annee_scolaire_id, i.id, i.eleve_id, f.tarif_id,
                f.type_frais_id, 1
           FROM inscription i, frais_du f WHERE i.id = '{}' AND f.inscription_id = '{}'",
        ch.inscription.0, m.eleves[0].0
    );
    assert_eq!(refus(&pool, &sql).await.code(), "FRAIS_DEJA_DU");
}

#[sqlx::test(migrations = false)]
async fn une_facilite_de_paiement(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    let a = inscrire_eleve(&pool, &m.ctx, &m, "Kaba", "CM1", None).await;
    let l = ligne(&lire(&pool, &m, a.inscription).await, "SCOLARITE").clone();
    let quatre = vec![
        e("Novembre", date!(2026 - 11 - 30), 150_000),
        e("Janvier", date!(2027 - 01 - 31), 150_000),
        e("Mars", date!(2027 - 03 - 31), 150_000),
        e("Mai", date!(2027 - 05 - 31), 150_000),
    ];
    // Refus : un échéancier qui fait cadeau, hors de l'année, version, droit.
    let mut cadeau = quatre.clone();
    cadeau[3].montant = 50_000;
    let r = poser_echeancier_eleve(&pool, &m.ctx, l.id, l.version, &cadeau).await;
    assert_eq!(code(r), "ECHEANCIER_INCOMPLET");
    let mut hors = quatre.clone();
    hors[3].date_limite = date!(2027 - 07 - 15);
    assert_eq!(
        code(poser_echeancier_eleve(&pool, &m.ctx, l.id, l.version, &hors).await),
        "ECHEANCE_HORS_ANNEE"
    );
    assert_eq!(
        code(poser_echeancier_eleve(&pool, &m.ctx, l.id, l.version + 1, &quatre).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let secretaire = membre(&pool, &m.ctx, "622000888", "secretaire").await;
    assert_eq!(
        code(poser_echeancier_eleve(&pool, &secretaire, l.id, l.version, &quatre).await),
        "INTERDIT"
    );
    let v = poser_echeancier_eleve(&pool, &m.ctx, l.id, l.version, &quatre)
        .await
        .expect("facilité");
    assert!(v > l.version);
    let c = lire(&pool, &m, a.inscription).await;
    assert_eq!(montants(ligne(&c, "SCOLARITE")), [150_000; 4]);
    assert_eq!(
        c.impaye, 150_000,
        "seule novembre est échue au 1er décembre"
    );
    // L'échéancier du tarif n'a pas changé (copié, pas partagé).
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM echeance_tarif WHERE deleted_at IS NULL AND montant = 200000"
        )
        .await,
        3
    );
    // La base revérifie la somme en fin de transaction.
    assert_eq!(
        refus(
            &pool,
            "UPDATE echeance_eleve SET montant = 1 WHERE date_limite = '2027-05-31'"
        )
        .await
        .code(),
        "ECHEANCIER_INCOMPLET"
    );
    // Frais annulé : plus d'échéancier.
    annuler_frais(&pool, &m.ctx, l.id, v, "Parti")
        .await
        .expect("annuler");
    assert_eq!(
        code(poser_echeancier_eleve(&pool, &m.ctx, l.id, v + 1, &quatre).await),
        "FRAIS_ANNULE"
    );
}

// --- Réductions ------------------------------------------------------------------------------

async fn types_reduction(pool: &PgPool, m: &Monde) {
    for (c, l, mode, v) in [
        (
            "fratrie",
            "Réduction fratrie",
            ModeReduction::Pourcentage,
            Some(10),
        ),
        ("BOURSE", "Bourse", ModeReduction::Montant, None),
    ] {
        declarer_type_reduction(
            pool,
            &m.ctx,
            &DemandeTypeReduction {
                code: c.into(),
                libelle: l.into(),
                mode,
                valeur_defaut: v,
            },
        )
        .await
        .expect("type de réduction");
    }
}

fn reduction(
    frais: FraisId,
    version: i64,
    t: &str,
    valeur: Option<i64>,
    motif: &str,
) -> DemandeReduction {
    DemandeReduction {
        frais,
        version,
        type_reduction: t.into(),
        valeur,
        motif: motif.into(),
    }
}

#[sqlx::test(migrations = false)]
async fn les_types_de_reduction(pool: PgPool) {
    let m = preparer(&pool).await;
    types_reduction(&pool, &m).await;
    let r = declarer_type_reduction(
        &pool,
        &m.ctx,
        &DemandeTypeReduction {
            code: "X".into(),
            libelle: "X".into(),
            mode: ModeReduction::Pourcentage,
            valeur_defaut: Some(120),
        },
    )
    .await;
    assert_eq!(code(r), "VALEUR_INVALIDE");
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    retirer_type_reduction(&pool, &comptable, "BOURSE")
        .await
        .expect("retirer");
    assert_eq!(
        code(retirer_type_reduction(&pool, &comptable, "AUCUNE").await),
        "TYPE_REDUCTION_INCONNU"
    );
    let v: Vec<(String, ModeReduction, Option<i64>, bool)> = types_de_reduction(&pool, &m.ctx)
        .await
        .expect("types")
        .into_iter()
        .map(|t| (t.code, t.mode, t.valeur_defaut, t.actif))
        .collect();
    assert_eq!(
        v,
        [
            (
                "FRATRIE".to_owned(),
                ModeReduction::Pourcentage,
                Some(10),
                true
            ),
            ("BOURSE".to_owned(), ModeReduction::Montant, None, false),
        ]
    );
    assert_eq!(
        refus(
            &pool,
            "UPDATE type_reduction SET valeur_defaut = 101 WHERE code = 'FRATRIE'"
        )
        .await
        .code(),
        "VALEUR_INVALIDE"
    );
}

#[sqlx::test(migrations = false)]
async fn une_reduction_baisse_ce_que_la_famille_doit(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    types_reduction(&pool, &m).await;
    let a = inscrire_eleve(&pool, &m.ctx, &m, "Kaba", "CM1", None).await;
    let l = ligne(&lire(&pool, &m, a.inscription).await, "SCOLARITE").clone();
    // 10 % du montant initial, retirés des trois échéances en proportion.
    let r = accorder_reduction(
        &pool,
        &m.ctx,
        &reduction(l.id, l.version, "FRATRIE", None, "Deux frères"),
    )
    .await
    .expect("fratrie");
    assert_eq!(r.montant, 60_000);
    let c = lire(&pool, &m, a.inscription).await;
    let s = ligne(&c, "SCOLARITE");
    assert_eq!(montants(s), [180_000; 3]);
    assert_eq!(
        (s.total_reductions, s.restant, c.restant),
        (60_000, 540_000, 540_000)
    );
    assert_eq!(s.version, r.version);
    // Refus : version, droit (le comptable n'accorde pas), motif, valeur, plafond, type.
    let ancien = reduction(l.id, l.version, "BOURSE", Some(1_000), "Bourse");
    assert_eq!(
        code(accorder_reduction(&pool, &m.ctx, &ancien).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let comptable = membre(&pool, &m.ctx, "622000999", "comptable").await;
    let d = |t: &str, v: Option<i64>, motif: &str| reduction(l.id, r.version, t, v, motif);
    assert_eq!(
        code(accorder_reduction(&pool, &comptable, &d("BOURSE", Some(1), "x")).await),
        "INTERDIT"
    );
    assert_eq!(
        code(accorder_reduction(&pool, &m.ctx, &d("BOURSE", Some(1), " ")).await),
        "MOTIF_OBLIGATOIRE"
    );
    assert_eq!(
        code(accorder_reduction(&pool, &m.ctx, &d("BOURSE", None, "Bourse")).await),
        "VALEUR_INVALIDE"
    );
    // Refusé par le service, avant la base (famille Validation, pas Métier).
    let trop = accorder_reduction(&pool, &m.ctx, &d("BOURSE", Some(540_001), "Bourse"))
        .await
        .expect_err("trop");
    assert_eq!(
        (trop.code(), trop.famille()),
        ("REDUCTION_TROP_ELEVEE", Famille::Validation)
    );
    assert_eq!(
        code(accorder_reduction(&pool, &m.ctx, &d("AUCUNE", Some(1), "x")).await),
        "TYPE_REDUCTION_INCONNU"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM reduction").await, 1);
    // Une bourse du reste : toutes les échéances disparaissent, il ne doit plus rien.
    let b = accorder_reduction(&pool, &m.ctx, &d("BOURSE", Some(540_000), "Bourse d'État"))
        .await
        .expect("bourse");
    let c = lire(&pool, &m, a.inscription).await;
    let s = ligne(&c, "SCOLARITE");
    assert!(s.echeances.is_empty());
    assert_eq!((s.restant, c.impaye), (0, 0));
    // Annuler la bourse : elle reste lisible ; sans échéancier vivant, rien n'est remis
    // dessus (dû en une fois à la fin de l'année).
    let bourse = s
        .reductions
        .iter()
        .find(|x| x.montant == 540_000)
        .expect("bourse")
        .clone();
    assert_eq!(
        code(annuler_reduction(&pool, &m.ctx, bourse.id, bourse.version, "").await),
        "MOTIF_OBLIGATOIRE"
    );
    annuler_reduction(
        &pool,
        &m.ctx,
        bourse.id,
        bourse.version,
        "Erreur de dossier",
    )
    .await
    .expect("annuler");
    assert_eq!(
        code(annuler_reduction(&pool, &m.ctx, bourse.id, bourse.version + 1, "Encore").await),
        "REDUCTION_DEJA_ANNULEE"
    );
    let c = lire(&pool, &m, a.inscription).await;
    let s = ligne(&c, "SCOLARITE");
    let vue = s
        .reductions
        .iter()
        .find(|x| x.id == bourse.id)
        .expect("lisible");
    assert_eq!(
        (vue.statut, vue.motif_annulation.as_deref()),
        (StatutReduction::Annulee, Some("Erreur de dossier"))
    );
    assert_eq!((s.total_reductions, s.restant), (60_000, 540_000));
    assert!(s.sans_echeancier);
    assert_eq!(s.version, b.version + 1);
    // La base : une réduction ne change pas ; jamais au-delà du montant initial.
    assert_eq!(
        refus(&pool, "UPDATE reduction SET montant = 1")
            .await
            .code(),
        "REDUCTION_FIGEE"
    );
    let sql = format!(
        "INSERT INTO reduction (id, ecole_id, annee_scolaire_id, frais_du_id, type_reduction_id, mode,
                                valeur, montant, motif, accordee_par)
         SELECT gen_random_uuid(), r.ecole_id, r.annee_scolaire_id, r.frais_du_id, r.type_reduction_id,
                'montant', 600000, 600000, 'x', r.accordee_par
           FROM reduction r WHERE r.id = '{}'",
        bourse.id.0
    );
    assert_eq!(refus(&pool, &sql).await.code(), "REDUCTION_TROP_ELEVEE");
    // Frais annulé, type retiré.
    retirer_type_reduction(&pool, &m.ctx, "FRATRIE")
        .await
        .expect("retirer");
    assert_eq!(
        code(
            accorder_reduction(
                &pool,
                &m.ctx,
                &reduction(l.id, s.version, "FRATRIE", None, "x")
            )
            .await
        ),
        "TYPE_REDUCTION_INACTIF"
    );
    annuler_frais(&pool, &m.ctx, l.id, s.version, "Parti")
        .await
        .expect("annuler le frais");
    let r = reduction(l.id, s.version + 1, "BOURSE", Some(1), "x");
    assert_eq!(
        code(accorder_reduction(&pool, &m.ctx, &r).await),
        "FRAIS_ANNULE"
    );
}

#[sqlx::test(migrations = false)]
async fn une_reduction_annulee_revient_sur_la_derniere_echeance(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    types_reduction(&pool, &m).await;
    let a = inscrire_eleve(&pool, &m.ctx, &m, "Kaba", "CM1", None).await;
    let l = ligne(&lire(&pool, &m, a.inscription).await, "SCOLARITE").clone();
    // 100 001 : 33 333, 33 333, le reste sur la dernière.
    accorder_reduction(
        &pool,
        &m.ctx,
        &reduction(l.id, l.version, "BOURSE", Some(100_001), "Bourse"),
    )
    .await
    .expect("bourse");
    let c = lire(&pool, &m, a.inscription).await;
    let s = ligne(&c, "SCOLARITE");
    assert_eq!(montants(s), [166_667, 166_667, 166_665]);
    let r = s.reductions[0].clone();
    annuler_reduction(&pool, &m.ctx, r.id, r.version, "Retirée")
        .await
        .expect("annuler");
    let c = lire(&pool, &m, a.inscription).await;
    assert_eq!(
        montants(ligne(&c, "SCOLARITE")),
        [166_667, 166_667, 266_666],
        "le montant revient sur la dernière échéance"
    );
    assert_eq!(ligne(&c, "SCOLARITE").restant, 600_000);
}

#[sqlx::test(migrations = false)]
async fn la_fratrie_se_propose_sans_s_appliquer(pool: PgPool) {
    let m = preparer(&pool).await;
    // La mère des Bah est aussi la tutrice de Camara.
    let tuteur: uuid::Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(m.eleves[0].0)
            .fetch_one(&pool)
            .await
            .expect("tuteur");
    rattacher_tuteur(
        &pool,
        &m.ctx,
        &DemandeTutelle {
            inscription: m.eleves[1],
            tuteur: TuteurId(tuteur),
            lien: LienTutelle::Tante,
            contact_principal: false,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
    let f = fratries(&pool, &m.ctx, m.annee).await.expect("fratries");
    assert_eq!(f.len(), 1, "un enfant seul n'est pas une fratrie");
    let enfants: Vec<&str> = f[0].enfants.iter().map(|x| x.nom.as_str()).collect();
    assert_eq!(
        (f[0].tuteur.0, f[0].nom.as_str(), enfants),
        (tuteur, "Bah", vec!["Bah", "Camara"])
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM reduction").await, 0);
    let prof = m.prof;
    assert_eq!(code(fratries(&pool, &prof, m.annee).await), "INTERDIT");
    // Un élève parti n'y compte plus.
    quitter(
        &pool,
        &m.ctx,
        m.eleves[1],
        StatutInscription::Abandon,
        Some(date!(2026 - 11 - 15)),
    )
    .await
    .expect("quitter");
    assert!(
        fratries(&pool, &m.ctx, m.annee)
            .await
            .expect("fratries")
            .is_empty()
    );
}

// --- Concurrence ---------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_reductions_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    types_reduction(&pool, &m).await;
    for tour in 0..5 {
        let a = inscrire_eleve(&pool, &m.ctx, &m, &format!("Kaba{tour}"), "CM1", None).await;
        let l = ligne(&lire(&pool, &m, a.inscription).await, "SCOLARITE").clone();
        let d1 = reduction(l.id, l.version, "BOURSE", Some(400_000), "Bourse A");
        let d2 = reduction(l.id, l.version, "BOURSE", Some(400_000), "Bourse B");
        let (r1, r2) = tokio::join!(
            accorder_reduction(&pool, &m.ctx, &d1),
            accorder_reduction(&pool, &m.ctx, &d2)
        );
        assert_eq!(
            usize::from(r1.is_ok()) + usize::from(r2.is_ok()),
            1,
            "tour {tour} : {r1:?} {r2:?}"
        );
        let refus = r1.err().or(r2.err()).expect("un refus");
        assert_eq!(refus.famille(), Famille::Conflit, "tour {tour}");
        let c = lire(&pool, &m, a.inscription).await;
        assert_eq!(ligne(&c, "SCOLARITE").restant, 200_000, "tour {tour}");
    }
}

#[sqlx::test(migrations = false)]
async fn deux_rattrapages_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    tarifer(&pool, &m).await;
    for tour in 0..5 {
        for k in 0..3 {
            inscrire_eleve(&pool, &m.ctx, &m, &format!("Sow{tour}{k}"), "CM1", None).await;
        }
        // Les nouveaux ont leurs frais ; on retire la scolarité des anciens à la main pour
        // que les deux rattrapages aient du travail.
        sqlx::query("UPDATE frais_du SET deleted_at = now()")
            .execute(&pool)
            .await
            .expect("retirer");
        let (a, b) = tokio::join!(
            rattraper_frais(&pool, &m.ctx, m.annee),
            rattraper_frais(&pool, &m.ctx, m.annee)
        );
        let total = a.expect("a") + b.expect("b");
        let attendu = 3 + 3 * (tour + 1);
        assert_eq!(total, attendu, "tour {tour}");
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM frais_du WHERE deleted_at IS NULL AND statut = 'actif'"
            )
            .await,
            i64::try_from(attendu).expect("petit"),
            "tour {tour}"
        );
    }
}
