//! Tranche T2, sous-étape E3 : réinscription guidée, changement de classe d'un élève noté,
//! critère « niveau scolaire » de la répartition.

mod commun;

use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::classes::{DemandeClasse, creer_classe};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::evaluation::decisions::{DemandeDecisions, LigneDecision, decider};
use coeur::evaluation::notes::saisir_notes;
use coeur::evaluation::periodes::cloturer_periode;
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::eleves::quitter;
use coeur::scolarite::reinscription::{proposer_reinscriptions, reinscrire};
use coeur::scolarite::repartition::{DemandeProposition, proposer_repartition};
use commun::notes::*;
use commun::{cloturer_d_office, compter, decider_d_office, executer};
use domaine::enums::{DecisionFinAnnee, StatutInscription};
use domaine::id::{AnneeScolaireId, ClasseId, InscriptionId};
use domaine::repartition::Critere;
use sqlx::PgPool;
use time::macros::date;

async fn annee_suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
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
    .expect("année suivante")
    .id;
    ouvrir_calendrier(
        pool,
        &m.ctx,
        a,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    a
}

async fn decision(pool: &PgPool, i: InscriptionId, d: DecisionFinAnnee) {
    executer(
        pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = '{}',
                    niveau_suivant_id = CASE '{}' WHEN 'admis' THEN (SELECT id FROM niveau WHERE code = '7E')
                                                  WHEN 'redouble' THEN niveau_suivant_id END
              WHERE inscription_id = '{}'",
            d.as_str(),
            d.as_str(),
            i.0
        ),
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn reinscription_guidee(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let sow = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    let keita = eleve(&pool, ctx, m.annee, "Keita", m.cm2b).await;
    quitter(
        &pool,
        ctx,
        keita,
        StatutInscription::Abandon,
        Some(date!(2027 - 02 - 01)),
    )
    .await
    .expect("départ");
    // Décisions de l'année (CM2 A seulement) ; Sow reste sans décision.
    decider_d_office(&pool).await;
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET deleted_at = now() WHERE inscription_id = '{}'",
            sow.0
        ),
    )
    .await;
    decision(&pool, bah, DecisionFinAnnee::Admis).await;
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'en_attente_examen', niveau_suivant_id = NULL
              WHERE inscription_id = '{}'",
            diallo.0
        ),
    )
    .await;
    cloturer_d_office(&pool, m.annee.0).await;
    ajouter_cycles(&pool, ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    let nouvelle = annee_suivante(&pool, &m).await;

    let p = proposer_reinscriptions(&pool, ctx, nouvelle)
        .await
        .expect("proposer");
    let lu: Vec<_> = p
        .iter()
        .map(|r| {
            (
                r.nom.as_str(),
                r.decision,
                r.niveau.as_deref(),
                r.redoublant,
                r.deja_reinscrit,
            )
        })
        .collect();
    use DecisionFinAnnee::*;
    assert_eq!(
        lu,
        [
            ("Bah", Some(Admis), Some("7E"), false, false),
            ("Camara", Some(Redouble), Some("CM2"), true, false),
            ("Diallo", Some(EnAttenteExamen), None, false, false),
            ("Sow", None, None, false, false),
        ]
    );
    assert_eq!(
        code(proposer_reinscriptions(&pool, &m.prof, nouvelle).await),
        "INTERDIT"
    );

    let b = reinscrire(
        &pool,
        ctx,
        nouvelle,
        &[bah, camara, diallo, sow, bah, keita],
    )
    .await
    .expect("réinscrire");
    let faits: Vec<_> = b
        .reinscrits
        .iter()
        .map(|(p, i)| (*p, i.tutelles_reconduites))
        .collect();
    assert_eq!(faits, [(bah, 1), (camara, 1)]);
    let refus: Vec<_> = b
        .refus
        .iter()
        .map(|r| (r.inscription, r.code.as_str()))
        .collect();
    assert_eq!(
        refus,
        [
            (diallo, "EN_ATTENTE_EXAMEN"),
            (sow, "SANS_DECISION"),
            (bah, "DEMANDE_EN_DOUBLE"),
            (keita, "INTROUVABLE"),
        ]
    );
    // Même élève, même matricule ; niveau et redoublement de la décision.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription i JOIN niveau n ON n.id = i.niveau_id
                  WHERE i.annee_scolaire_id = '{}' AND i.classe_id IS NULL
                    AND ((n.code = '7E' AND NOT i.redoublant) OR (n.code = 'CM2' AND i.redoublant))",
                nouvelle.0
            )
        )
        .await,
        2
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM matricule_ecole").await,
        5
    );

    // Déjà réinscrit : signalé, et refusé par `inscrire`.
    let p = proposer_reinscriptions(&pool, ctx, nouvelle)
        .await
        .expect("proposer");
    assert!(p[0].deja_reinscrit && p[1].deja_reinscrit && !p[2].deja_reinscrit);
    let b = reinscrire(&pool, ctx, nouvelle, &[camara])
        .await
        .expect("réinscrire");
    assert_eq!(b.refus[0].code, "ELEVE_DEJA_INSCRIT");

    // Le résultat de l'examen tombe : Diallo admis, puis réinscrit en 7e.
    let v: i64 =
        sqlx::query_scalar("SELECT version FROM decision_fin_annee WHERE inscription_id = $1")
            .bind(diallo.0)
            .fetch_one(&pool)
            .await
            .expect("version");
    let d = decider(
        &pool,
        ctx,
        &DemandeDecisions {
            classe: m.cm2a,
            date: date!(2027 - 07 - 20),
            lignes: vec![LigneDecision {
                inscription: diallo,
                decision: Admis,
                niveau_suivant: None,
                serie_suivante: None,
                observation: Some("Admis au CEE".into()),
                version: Some(v),
            }],
        },
    )
    .await
    .expect("décider");
    assert!(d.refus.is_empty(), "{:?}", d.refus);
    let b = reinscrire(&pool, ctx, nouvelle, &[diallo])
        .await
        .expect("réinscrire");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

async fn classe_de(
    pool: &PgPool,
    ctx: &coeur::contexte::Contexte,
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

/// D-019 : le niveau scolaire vient de la dernière décision (moyenne annuelle sur la base).
#[sqlx::test(migrations = false)]
async fn repartition_par_niveau_scolaire(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let keita = eleve(&pool, ctx, m.annee, "Keita", m.cm2a).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    decider_d_office(&pool).await;
    // Bah et Diallo forts (15 et 16 sur 20), Camara et Keita faibles.
    for (i, moyenne) in [(bah, 15), (camara, 5), (diallo, 16), (keita, 6)] {
        executer(
            &pool,
            &format!(
                "UPDATE decision_fin_annee SET moyenne_annuelle = {moyenne} WHERE inscription_id = '{}'",
                i.0
            ),
        )
        .await;
    }
    cloturer_d_office(&pool, m.annee.0).await;
    let nouvelle = annee_suivante(&pool, &m).await;
    let b = reinscrire(&pool, ctx, nouvelle, &[bah, camara, diallo, keita])
        .await
        .expect("réinscrire");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    let nouveau: Vec<InscriptionId> = b.reinscrits.iter().map(|(_, i)| i.inscription).collect();
    let x = classe_de(&pool, ctx, nouvelle, "CM2", "CM2 X").await;
    let y = classe_de(&pool, ctx, nouvelle, "CM2", "CM2 Y").await;
    let classe = |criteres: Vec<Critere>| {
        let pool = &pool;
        async move {
            let p = proposer_repartition(
                pool,
                ctx,
                &DemandeProposition {
                    annee: nouvelle,
                    niveau: "CM2".into(),
                    serie: None,
                    classes: vec![x, y],
                    criteres,
                    contraintes: Vec::new(),
                    effectif_max: None,
                },
            )
            .await
            .expect("proposer");
            move |i: InscriptionId| {
                p.affectations
                    .iter()
                    .find(|(e, _)| *e == i)
                    .map(|(_, c)| *c)
                    .expect("placé")
            }
        }
    };
    // Sans critère, l'alphabétique alterne : Bah et Diallo (les forts) ensemble.
    let sans = classe(Vec::new()).await;
    assert_eq!(sans(nouveau[0]), sans(nouveau[2]));
    let melanger = classe(vec![Critere::NiveauMelanger]).await;
    assert_ne!(melanger(nouveau[0]), melanger(nouveau[2]));
    assert_ne!(melanger(nouveau[1]), melanger(nouveau[3]));
    let regrouper = classe(vec![Critere::NiveauRegrouper]).await;
    assert_eq!(regrouper(nouveau[0]), regrouper(nouveau[2]));
    assert_eq!(regrouper(nouveau[1]), regrouper(nouveau[3]));
}

#[sqlx::test(migrations = false)]
async fn changement_de_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let e = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, ctx, e, &[notee(bah, "14"), notee(diallo, "12")]).await;
    let cm1 = classe_de(&pool, ctx, m.annee, "CM1", "CM1 A").await;

    // Sans note : un simple déplacement.
    let c = changer_de_classe(&pool, ctx, camara, m.cm2b, date!(2026 - 11 - 01))
        .await
        .expect("changer");
    assert!(!c.nouvelle_inscription && c.inscription == camara);
    assert_eq!(
        code(changer_de_classe(&pool, ctx, camara, m.cm2b, date!(2026 - 11 - 02)).await),
        "DEJA_DANS_LA_CLASSE"
    );
    assert_eq!(
        code(changer_de_classe(&pool, ctx, camara, cm1, date!(2026 - 11 - 02)).await),
        "CLASSE_AUTRE_NIVEAU"
    );
    assert_eq!(
        code(changer_de_classe(&pool, &m.prof, bah, m.cm2b, date!(2026 - 11 - 02)).await),
        "INTERDIT"
    );

    // Avec des notes : refus, puis une nouvelle inscription reliée.
    for (jour, attendu) in [
        (date!(2026 - 10 - 15), "NOTES_APRES_CHANGEMENT"),
        (date!(2026 - 10 - 01), "DATE_INVALIDE"),
        (date!(2027 - 07 - 01), "DATE_INVALIDE"),
    ] {
        assert_eq!(
            code(changer_de_classe(&pool, ctx, bah, m.cm2b, jour).await),
            attendu,
            "{jour}"
        );
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM inscription WHERE statut = 'transfere'"
        )
        .await,
        0
    );
    let c = changer_de_classe(&pool, ctx, bah, m.cm2b, date!(2026 - 11 - 01))
        .await
        .expect("changer");
    assert!(c.nouvelle_inscription);
    assert_eq!(c.tutelles_reconduites, 1);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription a JOIN inscription n ON n.inscription_origine_id = a.id
                  WHERE a.id = '{}' AND a.statut = 'transfere' AND a.date_sortie = '2026-10-31'
                    AND a.classe_id = '{}' AND n.id = '{}' AND n.statut = 'inscrit'
                    AND n.classe_id = '{}' AND n.date_entree = '2026-11-01' AND n.eleve_id = a.eleve_id
                    AND n.modifie_par IS NOT NULL",
                bah.0, m.cm2a.0, c.inscription.0, m.cm2b.0
            )
        )
        .await,
        1
    );
    // La note reste sur l'ancienne inscription.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM note WHERE inscription_id = '{}'",
                bah.0
            )
        )
        .await,
        1
    );
    assert_eq!(
        code(changer_de_classe(&pool, ctx, bah, m.cm2a, date!(2026 - 11 - 05)).await),
        "ELEVE_PARTI"
    );

    // Une période clôturée qui couvre la date : ses bulletins supposent l'ancienne classe.
    cloturer_periode(&pool, ctx, m.t1, true).await.expect("T1");
    assert_eq!(
        code(changer_de_classe(&pool, ctx, diallo, m.cm2b, date!(2026 - 12 - 15)).await),
        "PERIODE_CLOTUREE"
    );
    let c = changer_de_classe(&pool, ctx, diallo, m.cm2b, date!(2027 - 01 - 05))
        .await
        .expect("après le trimestre");
    assert!(c.nouvelle_inscription);
}

/// Une note saisie pendant le changement de classe : jamais de note sur une inscription d'une
/// autre classe que l'évaluation.
#[sqlx::test(migrations = false)]
async fn note_pendant_le_changement_de_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let e = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 10 - 20)).await;
    let (mut nouvelles, mut refusees) = (0, 0);
    for tour in 0..8 {
        let i = eleve(&pool, ctx, m.annee, &format!("Tour{tour}"), m.cm2a).await;
        let (attente_n, attente_c) = [
            (0, 0),
            (0, 2),
            (2, 0),
            (0, 5),
            (5, 0),
            (0, 1),
            (1, 0),
            (0, 0),
        ][tour];
        let (n, c) = tokio::join!(
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_n)).await;
                saisir_notes(&pool, &m.prof, e, &[notee(i, "11")]).await
            },
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_c)).await;
                changer_de_classe(&pool, ctx, i, m.cm2b, date!(2026 - 11 - 05)).await
            }
        );
        let n = n.expect("saisie");
        let c = c.expect("changement");
        if c.nouvelle_inscription {
            nouvelles += 1;
            assert!(n.refus.is_empty(), "tour {tour}");
        } else {
            refusees += 1;
            assert_eq!(n.refus[0].code, "ELEVE_AUTRE_CLASSE", "tour {tour}");
        }
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM note n JOIN inscription i ON i.id = n.inscription_id
               JOIN evaluation e ON e.id = n.evaluation_id
              WHERE i.classe_id IS DISTINCT FROM e.classe_id"
        )
        .await,
        0
    );
    assert!(nouvelles >= 1 && refusees >= 1, "{nouvelles} / {refusees}");
}
