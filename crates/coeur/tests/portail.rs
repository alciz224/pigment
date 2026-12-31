//! T6 P2 : ce que le parent et l'élève lisent sur leur portail (SERVICES.md « Sous-étape
//! P2 » ; D72, D73, D75, D77, D79, D68). Lu ici sur la base de l'école ; la lecture au cloud,
//! après la synchronisation, est vérifiée dans `synchro/tests/portail.rs`.

mod commun;

use coeur::acces::affectations::ajuster_permission;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::compte::compte;
use coeur::finances::eleves::rattraper_frais;
use coeur::finances::impayes::{DemandePolitique, poser_politique};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_echeancier,
    poser_tarif,
};
use coeur::portail::lecture::{self, Lien};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::scolarite::tuteurs::regler_acces_portail;
use commun::executer;
use commun::notes::{Monde, c, code, evaluation, notee, noter, preparer, statut};
use domaine::enums::{
    CategorieFrais, Consequence, DemiJournee, StatutAbsence, StatutNote, TypeAbsence,
};
use domaine::finances::{Echeance, Ligne};
use domaine::id::{EleveId, FraisId, InscriptionId, TuteurId, UtilisateurId};
use sqlx::PgPool;
use time::macros::{date, datetime};
use uuid::Uuid;

const TOUT: [&str; 9] = [
    lecture::ABSENCES,
    lecture::BULLETINS,
    lecture::DEMANDER,
    lecture::DISCIPLINE,
    lecture::EMPLOI_DU_TEMPS,
    lecture::EXAMENS,
    lecture::FINANCES,
    lecture::MESSAGES,
    lecture::NOTES,
];

/// Le monde des notes (Bah, Camara, Diallo en CM2 A), une scolarité de 600 000 en trois
/// fois, des notes du premier trimestre, un appel et deux reçus.
async fn ouvrir(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    let ctx = &m.ctx;
    declarer_type_frais(
        pool,
        ctx,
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
        ctx,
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
    let e = |libelle: &str, date_limite| Echeance {
        libelle: libelle.into(),
        date_limite,
        montant: 200_000,
    };
    poser_echeancier(
        pool,
        ctx,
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
    rattraper_frais(pool, ctx, m.annee).await.expect("frais");
    accepter_modes(pool, ctx, &["ESPECES".into()])
        .await
        .expect("modes");

    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let m1 = evaluation(pool, ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    let f1 = evaluation(pool, ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    let m2 = evaluation(pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 25)).await;
    noter(pool, ctx, m1, &[notee(bah, "14"), notee(camara, "16")]).await;
    noter(
        pool,
        ctx,
        f1,
        &[notee(bah, "13"), statut(camara, StatutNote::Absent)],
    )
    .await;
    // Une note « non saisie » ne se montre pas.
    noter(pool, ctx, m2, &[statut(bah, StatutNote::NonSaisie)]).await;

    faire_l_appel(
        pool,
        ctx,
        Quand::Appareil {
            fait_le: datetime!(2026-11-02 08:00 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![
                ligne(bah, TypeAbsence::Absence, None),
                ligne(camara, TypeAbsence::Retard, Some(10)),
            ],
        },
    )
    .await
    .expect("appel");

    // Un reçu pour Bah seul, un reçu pour Bah et Camara.
    let (fb, fc) = (frais(pool, &m, bah).await, frais(pool, &m, camara).await);
    payer(pool, &m, &[(fb, 200_000)]).await;
    payer(pool, &m, &[(fb, 50_000), (fc, 300_000)]).await;
    m
}

fn ligne(i: InscriptionId, genre: TypeAbsence, minutes: Option<i16>) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre,
        minutes_retard: minutes,
        heure_depart: None,
        commentaire: None,
    }
}

async fn frais(pool: &PgPool, m: &Monde, i: InscriptionId) -> FraisId {
    compte(pool, &m.ctx, i, date!(2026 - 11 - 01))
        .await
        .expect("compte")
        .frais[0]
        .id
}

async fn payer(pool: &PgPool, m: &Monde, lignes: &[(FraisId, i64)]) {
    let montant = lignes.iter().map(|(_, x)| x).sum();
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(date!(2026 - 11 - 05)),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: lignes
                .iter()
                .map(|(frais, montant)| Ligne {
                    frais: *frais,
                    montant: *montant,
                })
                .collect(),
        },
    )
    .await
    .expect("paiement");
}

async fn tuteur_de(pool: &PgPool, i: InscriptionId) -> TuteurId {
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("tutelle");
    TuteurId(t)
}

async fn eleve_de(pool: &PgPool, i: InscriptionId) -> EleveId {
    let e: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("inscription");
    EleveId(e)
}

/// Un compte de secours rattaché d'office à la fiche (P1).
async fn compte_pour(pool: &PgPool, m: &Monde, fiche: FicheCompte, id: &str) -> UtilisateurId {
    creer_compte_portail_secours(pool, &m.ctx, fiche, "Bah", "Mariama", id)
        .await
        .expect("compte")
        .utilisateur_id
}

/// D72, D75, D79 : la mère de Bah voit son enfant — notes, absences, compte et reçus —, et
/// rien de Camara, même quand un reçu paie pour les deux.
#[sqlx::test(migrations = false)]
async fn ce_que_voit_un_parent(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let mere = compte_pour(
        &pool,
        &m,
        FicheCompte::Tuteur(tuteur_de(&pool, bah).await),
        "622000301",
    )
    .await;

    let vus = lecture::enfants(&pool, mere).await.expect("enfants");
    assert_eq!(vus.len(), 1);
    let v = &vus[0];
    assert_eq!(
        (v.inscription, v.nom.as_str(), v.lien),
        (bah, "Bah", Lien::Parent)
    );
    assert_eq!(v.classe.as_deref(), Some("CM2 A"));
    assert_eq!(v.niveau, "CM2");
    assert_eq!(v.lectures, TOUT);
    assert_eq!(v.a_jour_au, None, "sur la base de l'école");

    // Notes : saisies seulement, la plus récente d'abord.
    let n = lecture::notes(&pool, mere, bah).await.expect("notes");
    let lues: Vec<(&str, Option<_>)> = n
        .notes
        .iter()
        .map(|x| (x.matiere.as_str(), x.valeur))
        .collect();
    assert_eq!(
        lues,
        [
            ("Français", Some(c(1300))),
            ("Mathématiques", Some(c(1400)))
        ]
    );
    assert_eq!(n.notes[0].note_sur, c(2000));
    assert_eq!(n.notes[0].periode, "1er trimestre");
    assert_eq!(n.lien, Lien::Parent);

    // D79 : l'enfant d'un autre, ou une inscription qui n'existe pas, même réponse.
    for i in [camara, InscriptionId(Uuid::now_v7())] {
        assert_eq!(code(lecture::notes(&pool, mere, i).await), "INTROUVABLE");
        assert_eq!(
            code(lecture::finances(&pool, mere, i, date!(2026 - 12 - 01)).await),
            "INTROUVABLE"
        );
    }

    let a = lecture::assiduite(&pool, mere, bah)
        .await
        .expect("absences");
    assert_eq!(a.absences.len(), 1, "le retard de Camara n'y est pas");
    let x = &a.absences[0];
    assert_eq!(
        (x.date, x.demi_journee, x.type_absence, x.statut),
        (
            date!(2026 - 11 - 02),
            DemiJournee::Matin,
            TypeAbsence::Absence,
            StatutAbsence::NonJustifiee
        )
    );

    // Le compte et les reçus : la part de Bah seulement.
    let f = lecture::finances(&pool, mere, bah, date!(2026 - 12 - 01))
        .await
        .expect("finances");
    assert_eq!((f.compte.du, f.compte.verse), (600_000, 250_000));
    assert_eq!(f.compte.restant, 350_000);
    let recus: Vec<i64> = f.recus.iter().map(|r| r.montant_eleve).collect();
    assert_eq!(recus.len(), 2);
    assert!(
        recus.contains(&200_000) && recus.contains(&50_000),
        "{recus:?}"
    );
    assert!(f.recus.iter().all(|r| r.mode == "Espèces"));

    // Bulletins : aucun avant la clôture, puis celui du trimestre.
    let b = lecture::bulletins(&pool, mere, bah, date!(2027 - 01 - 10))
        .await
        .expect("bulletins");
    assert!(b.bulletins.is_empty() && b.blocage.is_none());
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let b = lecture::bulletins(&pool, mere, bah, date!(2027 - 01 - 10))
        .await
        .expect("bulletins");
    assert_eq!(b.bulletins.len(), 1);
    assert_eq!(b.bulletins[0].nom, "Bah");
    assert_eq!(b.bulletins[0].inscription, bah);

    // D68 : un impayé qui bloque la délivrance bloque aussi le portail, et dit pourquoi.
    poser_politique(
        &pool,
        &m.ctx,
        &DemandePolitique {
            annee: m.annee,
            consequence: Consequence::BloquerDelivranceBulletin,
            type_frais: Some("SCOLARITE".into()),
            jours_apres_echeance: 0,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    let b = lecture::bulletins(&pool, mere, bah, date!(2027 - 02 - 15))
        .await
        .expect("bulletins");
    assert!(b.bulletins.is_empty());
    assert!(
        b.blocage
            .as_deref()
            .is_some_and(|t| t.contains("150\u{a0}000\u{a0}GNF")),
        "{b:?}"
    );
    // Avant l'échéance de janvier, rien n'est en retard (octobre est payé).
    let b = lecture::bulletins(&pool, mere, bah, date!(2027 - 01 - 10))
        .await
        .expect("bulletins");
    assert_eq!((b.bulletins.len(), b.blocage), (1, None));

    // L'accès au portail retiré sur la tutelle : plus rien (D73).
    regler_acces_portail(&pool, &m.ctx, bah, tuteur_de(&pool, bah).await, false)
        .await
        .expect("accès");
    assert!(
        lecture::enfants(&pool, mere)
            .await
            .expect("enfants")
            .is_empty()
    );
    assert_eq!(code(lecture::notes(&pool, mere, bah).await), "INTROUVABLE");
}

/// L'élève lit ses notes, pas ses finances ; l'école retire une lecture au rôle parent ; un
/// compte désactivé ne lit plus rien.
#[sqlx::test(migrations = false)]
async fn ce_que_voit_un_eleve_et_ce_que_regle_l_ecole(pool: PgPool) {
    let m = ouvrir(&pool).await;
    let bah = m.eleves[0];
    let eleve = compte_pour(
        &pool,
        &m,
        FicheCompte::Eleve(eleve_de(&pool, bah).await),
        "622000302",
    )
    .await;
    let mere = compte_pour(
        &pool,
        &m,
        FicheCompte::Tuteur(tuteur_de(&pool, bah).await),
        "622000303",
    )
    .await;

    let vus = lecture::enfants(&pool, eleve).await.expect("enfants");
    assert_eq!(vus.len(), 1);
    assert_eq!(vus[0].lien, Lien::Eleve);
    assert_eq!(
        vus[0].lectures,
        [
            lecture::ABSENCES,
            lecture::BULLETINS,
            lecture::DISCIPLINE,
            lecture::EMPLOI_DU_TEMPS,
            lecture::EXAMENS,
            lecture::MESSAGES,
            lecture::NOTES
        ]
    );
    let n = lecture::notes(&pool, eleve, bah).await.expect("notes");
    assert_eq!((n.lien, n.notes.len()), (Lien::Eleve, 2));
    assert_eq!(
        code(lecture::finances(&pool, eleve, bah, date!(2026 - 12 - 01)).await),
        "INTERDIT"
    );
    lecture::assiduite(&pool, eleve, bah)
        .await
        .expect("absences");

    // L'école retire les notes au rôle parent : la mère ne les lit plus, l'élève si.
    ajuster_permission(&pool, &m.ctx, "parent", lecture::NOTES, false)
        .await
        .expect("ajuster");
    assert_eq!(code(lecture::notes(&pool, mere, bah).await), "INTERDIT");
    let vus = lecture::enfants(&pool, mere).await.expect("enfants");
    assert!(!vus[0].lectures.iter().any(|p| p == lecture::NOTES));
    lecture::notes(&pool, eleve, bah).await.expect("notes");

    // Un rôle d'école ne donne rien au portail : la direction ne lit pas par lui.
    assert_eq!(
        code(lecture::notes(&pool, m.ctx.utilisateur_id, bah).await),
        "INTROUVABLE"
    );

    executer(
        &pool,
        &format!(
            "UPDATE utilisateur SET actif = false WHERE id = '{}'",
            eleve.0
        ),
    )
    .await;
    assert_eq!(
        code(lecture::enfants(&pool, eleve).await),
        "COMPTE_DESACTIVE"
    );
    assert_eq!(
        code(lecture::notes(&pool, eleve, bah).await),
        "COMPTE_DESACTIVE"
    );
}
