//! Tranche T2, sous-étape E1 : pondérations, évaluations, notes, moyennes provisoires.

mod commun;

use coeur::Erreur;
use coeur::annee::calendrier::{
    DemandeCalendrier, DemandePeriode, ouvrir_calendrier, poser_periode,
};
use coeur::annee::classes::{DemandeClasse, attribuer, creer_classe, retirer_attribution};
use coeur::annee::programme::{DemandeProgramme, poser_programme};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::{DemandeEnseignant, creer_enseignant};
use coeur::evaluation::lecture::{evaluations, feuille_de_notes, moyennes_provisoires};
use coeur::evaluation::notes::{LigneNote, saisir_notes};
use coeur::evaluation::{
    DemandeEvaluation, DemandePonderation, ModificationEvaluation, creer_evaluation,
    modifier_evaluation, ponderer, retirer_ponderation, supprimer_evaluation,
};
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire, quitter};
use coeur::scolarite::repartition::{placer_plusieurs, retirer_de_la_classe};
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use commun::{compter, executer, installer, membre, refus};
use domaine::annee::Centiemes;
use domaine::enums::{LienTutelle, Sexe, StatutInscription, StatutNote};
use domaine::id::{
    AnneeScolaireId, AttributionId, CalendrierId, CalendrierPeriodeId, ClasseId, EnseignantId,
    EvaluationId, InscriptionId, UtilisateurId,
};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

fn c(n: i64) -> Centiemes {
    Centiemes::depuis_centiemes(n)
}

/// Une école primaire, l'année 2026-2027, deux trimestres, CM2 (maths coefficient 4, français
/// 2), devoir poids 1 et composition poids 2, deux classes de CM2, trois élèves en CM2 A.
/// Les maths de CM2 A sont à un enseignant qui a un compte (`prof`), le français à un autre.
struct Monde {
    ctx: Contexte,
    prof: Contexte,
    annee: AnneeScolaireId,
    calendrier: CalendrierId,
    t1: CalendrierPeriodeId,
    t2: CalendrierPeriodeId,
    cm2a: ClasseId,
    cm2b: ClasseId,
    maths: AttributionId,
    francais: AttributionId,
    fiche_prof: EnseignantId,
    eleves: Vec<InscriptionId>,
}

async fn enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    nom: &str,
    compte: Option<UtilisateurId>,
) -> EnseignantId {
    creer_enseignant(
        pool,
        ctx,
        &DemandeEnseignant {
            nom: nom.into(),
            prenom: "Fanta".into(),
            matricule: None,
            sexe: None,
            telephone: None,
            compte,
        },
    )
    .await
    .expect("enseignant")
}

async fn classe(pool: &PgPool, ctx: &Contexte, annee: AnneeScolaireId, nom: &str) -> ClasseId {
    creer_classe(
        pool,
        ctx,
        annee,
        &DemandeClasse {
            niveau: "CM2".into(),
            serie: None,
            nom: nom.into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("classe")
}

async fn eleve(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    nom: &str,
    classe: ClasseId,
) -> InscriptionId {
    let i = inscrire(
        pool,
        ctx,
        &DemandeInscription {
            annee,
            eleve: EleveAInscrire::Nouveau(EtatCivil {
                nom: nom.into(),
                prenom: "Aïssatou".into(),
                sexe: Sexe::Feminin,
                date_naissance: Some(date!(2015 - 03 - 02)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire")
    .inscription;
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
            inscription: i,
            tuteur: t,
            lien: LienTutelle::Mere,
            contact_principal: true,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
    let b = placer_plusieurs(pool, ctx, &[(i, classe)])
        .await
        .expect("placer");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    i
}

async fn preparer(pool: &PgPool) -> Monde {
    let ctx = installer(pool).await;
    let annee = ouvrir_annee(
        pool,
        &ctx,
        &DemandeAnnee {
            annee: "2026-2027".into(),
            date_debut: date!(2026 - 10 - 01),
            date_fin: date!(2027 - 06 - 30),
        },
    )
    .await
    .expect("année")
    .id;
    let calendrier = ouvrir_calendrier(
        pool,
        &ctx,
        annee,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    let periode = |code: &str, debut: Date, fin: Date| DemandePeriode {
        periode: code.into(),
        date_debut: debut,
        date_fin: fin,
        poids: None,
    };
    let t1 = poser_periode(
        pool,
        &ctx,
        calendrier,
        &periode("T1", date!(2026 - 10 - 01), date!(2026 - 12 - 20)),
    )
    .await
    .expect("T1");
    let t2 = poser_periode(
        pool,
        &ctx,
        calendrier,
        &periode("T2", date!(2027 - 01 - 05), date!(2027 - 03 - 31)),
    )
    .await
    .expect("T2");
    let ligne = |matiere: &str, coefficient: &str| DemandeProgramme {
        niveau: "CM2".into(),
        serie: None,
        matiere: matiere.into(),
        coefficient: coefficient.into(),
        heures_semaine: "4".into(),
        type_salle: None,
    };
    let p_maths = poser_programme(pool, &ctx, annee, &ligne("MATH", "4"))
        .await
        .expect("maths");
    let p_fr = poser_programme(pool, &ctx, annee, &ligne("FR", "2"))
        .await
        .expect("français");
    for (t, poids) in [("DEVOIR", "1"), ("COMPO", "2")] {
        ponderer(
            pool,
            &ctx,
            &DemandePonderation {
                annee,
                cycle: "PRIMAIRE".into(),
                type_evaluation: t.into(),
                poids: poids.into(),
            },
        )
        .await
        .expect("pondérer");
    }
    let cm2a = classe(pool, &ctx, annee, "CM2 A").await;
    let cm2b = classe(pool, &ctx, annee, "CM2 B").await;
    let prof = membre(pool, &ctx, "622000555", "enseignant").await;
    let fiche_prof = enseignant(pool, &ctx, "Sylla", Some(prof.utilisateur_id)).await;
    let autre = enseignant(pool, &ctx, "Touré", None).await;
    let maths = attribuer(pool, &ctx, cm2a, p_maths, fiche_prof)
        .await
        .expect("maths");
    let francais = attribuer(pool, &ctx, cm2a, p_fr, autre)
        .await
        .expect("français");
    let mut eleves = Vec::new();
    for nom in ["Bah", "Camara", "Diallo"] {
        eleves.push(eleve(pool, &ctx, annee, nom, cm2a).await);
    }
    Monde {
        ctx,
        prof,
        annee,
        calendrier,
        t1,
        t2,
        cm2a,
        cm2b,
        maths,
        francais,
        fiche_prof,
        eleves,
    }
}

fn demande(
    attribution: AttributionId,
    t: &str,
    libelle: &str,
    jour: Date,
    sur: &str,
) -> DemandeEvaluation {
    DemandeEvaluation {
        attribution,
        type_evaluation: t.into(),
        libelle: libelle.into(),
        date: jour,
        note_sur: sur.into(),
        compte_dans_moyenne: true,
    }
}

async fn evaluation(
    pool: &PgPool,
    ctx: &Contexte,
    attribution: AttributionId,
    t: &str,
    jour: Date,
) -> EvaluationId {
    creer_evaluation(pool, ctx, &demande(attribution, t, "Contrôle", jour, "20"))
        .await
        .expect("évaluation")
}

fn notee(i: InscriptionId, valeur: &str) -> LigneNote {
    LigneNote {
        inscription: i,
        statut: StatutNote::Notee,
        valeur: Some(valeur.into()),
        version: None,
    }
}

fn statut(i: InscriptionId, s: StatutNote) -> LigneNote {
    LigneNote {
        inscription: i,
        statut: s,
        valeur: None,
        version: None,
    }
}

async fn noter(pool: &PgPool, ctx: &Contexte, e: EvaluationId, lignes: &[LigneNote]) {
    let b = saisir_notes(pool, ctx, e, lignes).await.expect("saisie");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

// --- Pondérations et évaluations ------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn ponderations_et_evaluations(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    assert_eq!(
        ponderer(
            &pool,
            ctx,
            &DemandePonderation {
                annee: m.annee,
                cycle: "PRIMAIRE".into(),
                type_evaluation: "DEVOIR".into(),
                poids: "0".into(),
            },
        )
        .await
        .expect_err("refus")
        .famille(),
        coeur::Famille::Validation
    );
    // Hors période (vacances de Noël), type sans poids.
    assert_eq!(
        code(
            creer_evaluation(
                &pool,
                ctx,
                &demande(m.maths, "DEVOIR", "D1", date!(2026 - 12 - 25), "20")
            )
            .await
        ),
        "EVALUATION_HORS_PERIODE"
    );
    assert_eq!(
        code(
            creer_evaluation(
                &pool,
                ctx,
                &demande(m.maths, "INTERRO", "I1", date!(2026 - 11 - 02), "10")
            )
            .await
        ),
        "TYPE_NON_PONDERE"
    );
    assert_eq!(
        code(
            creer_evaluation(
                &pool,
                ctx,
                &demande(m.maths, "INCONNU", "I1", date!(2026 - 11 - 02), "10")
            )
            .await
        ),
        "TYPE_EVALUATION_INCONNU"
    );
    let mut hors_moyenne = demande(m.maths, "INTERRO", "I1", date!(2026 - 11 - 02), "10");
    hors_moyenne.compte_dans_moyenne = false;
    let i1 = creer_evaluation(&pool, ctx, &hors_moyenne)
        .await
        .expect("hors moyenne : sans poids");
    let d1 = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    // La période se déduit de la date ; l'auteur est l'enseignant de l'attribution.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM evaluation WHERE id = '{}' AND calendrier_periode_id = '{}'
                    AND enseignant_id = '{}' AND modifie_par = '{}' AND appareil_id = '{}'",
                d1.0, m.t1.0, m.fiche_prof.0, ctx.utilisateur_id.0, ctx.appareil_id.0
            )
        )
        .await,
        1
    );
    // Modifier : la date reste dans la période, la version est vérifiée.
    let modif = |jour: Date, sur: &str| ModificationEvaluation {
        libelle: "Devoir n° 1".into(),
        date: jour,
        note_sur: sur.into(),
        compte_dans_moyenne: true,
    };
    assert_eq!(
        code(modifier_evaluation(&pool, ctx, d1, 1, &modif(date!(2027 - 01 - 10), "20")).await),
        "EVALUATION_HORS_PERIODE"
    );
    let v = modifier_evaluation(&pool, ctx, d1, 1, &modif(date!(2026 - 11 - 06), "40"))
        .await
        .expect("modifier");
    assert_eq!(v, 2);
    assert_eq!(
        code(modifier_evaluation(&pool, ctx, d1, 1, &modif(date!(2026 - 11 - 06), "20")).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Le barème ne descend pas sous une note saisie.
    noter(&pool, ctx, d1, &[notee(m.eleves[0], "30")]).await;
    assert_eq!(
        code(modifier_evaluation(&pool, ctx, d1, v, &modif(date!(2026 - 11 - 06), "20")).await),
        "NOTE_HORS_BAREME"
    );
    // Supprimer : seulement sans note.
    assert_eq!(
        code(supprimer_evaluation(&pool, ctx, d1, v).await),
        "EVALUATION_NOTEE"
    );
    supprimer_evaluation(&pool, ctx, i1, 1)
        .await
        .expect("supprimer");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM evaluation WHERE id = '{}' AND deleted_at IS NOT NULL",
                i1.0
            )
        )
        .await,
        1
    );
    // Un poids utilisé ne se retire pas ; un poids libre, si.
    let devoir = compter(&pool, "SELECT count(*) FROM ponderation").await;
    assert_eq!(devoir, 2);
    assert_eq!(
        code(retirer_ponderation(&pool, ctx, poids_de(&pool, "DEVOIR").await).await),
        "PONDERATION_UTILISEE"
    );
    retirer_ponderation(&pool, ctx, poids_de(&pool, "COMPO").await)
        .await
        .expect("retirer");
    assert_eq!(
        code(
            creer_evaluation(
                &pool,
                ctx,
                &demande(m.maths, "COMPO", "C1", date!(2026 - 12 - 10), "20")
            )
            .await
        ),
        "TYPE_NON_PONDERE"
    );
    // Changer un poids : la même ligne.
    ponderer(
        &pool,
        ctx,
        &DemandePonderation {
            annee: m.annee,
            cycle: "PRIMAIRE".into(),
            type_evaluation: "DEVOIR".into(),
            poids: "1,5".into(),
        },
    )
    .await
    .expect("poids changé");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM ponderation WHERE deleted_at IS NULL AND poids = 1.5"
        )
        .await,
        1
    );
    let _ = m.calendrier;
}

async fn poids_de(pool: &PgPool, t: &str) -> domaine::id::PonderationId {
    sqlx::query_scalar::<_, uuid::Uuid>(
        "SELECT p.id FROM ponderation p JOIN type_evaluation t ON t.id = p.type_evaluation_id
          WHERE t.code = $1 AND p.deleted_at IS NULL",
    )
    .bind(t)
    .fetch_one(pool)
    .await
    .expect("poids")
    .into()
}

#[sqlx::test(migrations = false)]
async fn ponderations_reconduites(pool: PgPool) {
    let m = preparer(&pool).await;
    let suivante = ouvrir_annee(
        &pool,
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
    let k = ouvrir_calendrier(
        &pool,
        &m.ctx,
        suivante,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: None,
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM ponderation n JOIN ponderation o ON o.type_evaluation_id = n.type_evaluation_id
                  WHERE n.calendrier_id = '{}' AND o.calendrier_id = '{}' AND n.poids = o.poids
                    AND n.annee_scolaire_id = '{}' AND n.id <> o.id",
                k.0, m.calendrier.0, suivante.0
            )
        )
        .await,
        2
    );
}

#[sqlx::test(migrations = false)]
async fn droits_des_enseignants(pool: PgPool) {
    let m = preparer(&pool).await;
    // L'enseignant gère ses maths, pas le français du collègue.
    let d = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    assert_eq!(
        code(
            creer_evaluation(
                &pool,
                &m.prof,
                &demande(m.francais, "DEVOIR", "F", date!(2026 - 11 - 05), "20")
            )
            .await
        ),
        "INTERDIT"
    );
    let f = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 06)).await;
    assert_eq!(
        code(saisir_notes(&pool, &m.prof, f, &[notee(m.eleves[0], "12")]).await),
        "INTERDIT"
    );
    assert_eq!(code(feuille_de_notes(&pool, &m.prof, f).await), "INTERDIT");
    noter(&pool, &m.prof, d, &[notee(m.eleves[0], "12")]).await;
    let siennes = evaluations(&pool, &m.prof, m.cm2a, None)
        .await
        .expect("lecture");
    assert_eq!(siennes.iter().map(|e| e.id).collect::<Vec<_>>(), [d]);
    assert_eq!(
        evaluations(&pool, &m.ctx, m.cm2a, Some(m.t1))
            .await
            .expect("lecture")
            .len(),
        2
    );
    // Comptable : rien ; censeur : tout.
    let comptable = membre(&pool, &m.ctx, "622000222", "comptable").await;
    assert_eq!(
        code(evaluations(&pool, &comptable, m.cm2a, None).await),
        "INTERDIT"
    );
    assert_eq!(
        code(saisir_notes(&pool, &comptable, d, &[notee(m.eleves[1], "12")]).await),
        "INTERDIT"
    );
    assert_eq!(
        code(moyennes_provisoires(&pool, &m.prof, m.cm2a, m.t1).await),
        "INTERDIT"
    );
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    noter(&pool, &censeur, f, &[notee(m.eleves[1], "11")]).await;
    // Remplacé, l'enseignant ne touche plus aux maths ; le devoir garde son auteur (D30).
    let remplacant = enseignant(&pool, &m.ctx, "Barry", None).await;
    let p_maths = compter(
        &pool,
        &format!(
            "SELECT count(*) FROM attribution WHERE id = '{}'",
            m.maths.0
        ),
    )
    .await;
    assert_eq!(p_maths, 1);
    let programme: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("programme");
    attribuer(&pool, &m.ctx, m.cm2a, programme.into(), remplacant)
        .await
        .expect("remplacer");
    assert_eq!(
        code(saisir_notes(&pool, &m.prof, d, &[notee(m.eleves[1], "13")]).await),
        "INTERDIT"
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM evaluation WHERE id = '{}' AND enseignant_id = '{}'",
                d.0, m.fiche_prof.0
            )
        )
        .await,
        1
    );
}

// --- Notes -------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn saisie_des_notes(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (a, b, c3) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let ailleurs = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    let parti = eleve(&pool, ctx, m.annee, "Keita", m.cm2a).await;
    quitter(
        &pool,
        ctx,
        parti,
        StatutInscription::Abandon,
        Some(date!(2026 - 11 - 01)),
    )
    .await
    .expect("abandon");
    let d = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;

    let b1 = saisir_notes(
        &pool,
        ctx,
        d,
        &[
            notee(a, "14,5"),
            statut(b, StatutNote::Absent),
            notee(c3, "21"),
            notee(a, "15"),
            notee(ailleurs, "12"),
            notee(parti, "12"),
            LigneNote {
                valeur: None,
                ..notee(c3, "0")
            },
        ],
    )
    .await
    .expect("saisie");
    assert_eq!(b1.enregistrees.len(), 2);
    let codes: Vec<&str> = b1.refus.iter().map(|r| r.code).collect();
    assert_eq!(
        codes,
        [
            "NOTE_HORS_BAREME",
            "DEMANDE_EN_DOUBLE",
            "ELEVE_AUTRE_CLASSE",
            "NOTE_HORS_INSCRIPTION",
            "DEMANDE_EN_DOUBLE"
        ]
    );
    let b2 = saisir_notes(
        &pool,
        ctx,
        d,
        &[
            LigneNote {
                valeur: None,
                ..notee(c3, "0")
            },
            statut(c3, StatutNote::AbsentJustifie),
        ],
    )
    .await
    .expect("saisie");
    assert_eq!(
        b2.refus.iter().map(|r| r.code).collect::<Vec<_>>(),
        ["VALEUR_REQUISE", "DEMANDE_EN_DOUBLE"]
    );
    for (ligne, attendu) in [
        (
            statut(c3, StatutNote::AbsentJustifie),
            "JUSTIFICATION_INCONNUE",
        ),
        (statut(c3, StatutNote::Dispense), "DISPENSE_INCONNUE"),
        (
            LigneNote {
                valeur: Some("5".into()),
                ..statut(c3, StatutNote::Absent)
            },
            "VALEUR_INTERDITE",
        ),
        (notee(c3, "12,345"), "VALEUR_INVALIDE"),
        // Déjà notée : il faut la version lue.
        (notee(a, "16"), "MODIFIEE_ENTRE_TEMPS"),
    ] {
        let r = saisir_notes(&pool, ctx, d, &[ligne]).await.expect("saisie");
        assert_eq!(
            r.refus.iter().map(|r| r.code).collect::<Vec<_>>(),
            [attendu]
        );
    }
    // La feuille : alphabétique, versions, non saisie pour Diallo, Keita parti absent.
    let f = feuille_de_notes(&pool, ctx, d).await.expect("feuille");
    assert_eq!(
        f.iter().map(|l| l.nom.as_str()).collect::<Vec<_>>(),
        ["Bah", "Camara", "Diallo"]
    );
    assert_eq!(
        (f[0].statut, f[0].valeur, f[0].version),
        (StatutNote::Notee, Some(c(1450)), Some(1))
    );
    assert_eq!((f[1].statut, f[1].valeur), (StatutNote::Absent, None));
    assert_eq!((f[2].statut, f[2].version), (StatutNote::NonSaisie, None));
    // Corriger avec la version ; « non saisie » efface.
    let r = saisir_notes(
        &pool,
        ctx,
        d,
        &[
            LigneNote {
                version: Some(1),
                ..notee(a, "16")
            },
            LigneNote {
                version: Some(1),
                ..statut(b, StatutNote::NonSaisie)
            },
            statut(c3, StatutNote::NonSaisie),
        ],
    )
    .await
    .expect("saisie");
    assert!(r.refus.is_empty(), "{:?}", r.refus);
    assert_eq!(r.enregistrees[0].version, Some(2));
    assert_eq!(r.enregistrees[1].version, None);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM note WHERE deleted_at IS NULL").await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM note WHERE valeur = 16 AND modifie_par = '{}' AND appareil_id = '{}'",
                ctx.utilisateur_id.0, ctx.appareil_id.0
            )
        )
        .await,
        1
    );
    // Rien d'écrit pour une évaluation inconnue.
    assert_eq!(
        code(saisir_notes(&pool, ctx, EvaluationId::nouveau(), &[notee(a, "1")]).await),
        "INTROUVABLE"
    );
    let _ = m.t2;
}

#[sqlx::test(migrations = false)]
async fn moyennes_provisoires_calculees_a_la_main(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let (a, b, c3) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let m1 = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    let m2 = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 15)).await;
    let m3 = evaluation(&pool, ctx, m.maths, "COMPO", date!(2026 - 12 - 10)).await;
    let f1 = evaluation(&pool, ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    // Au deuxième trimestre : ne compte pas au premier.
    let m4 = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2027 - 01 - 15)).await;
    noter(&pool, ctx, m1, &[notee(a, "14"), notee(b, "16")]).await;
    noter(&pool, ctx, m2, &[notee(a, "10")]).await;
    noter(&pool, ctx, m3, &[notee(a, "9")]).await;
    noter(
        &pool,
        ctx,
        f1,
        &[notee(a, "13"), statut(b, StatutNote::Absent)],
    )
    .await;
    noter(&pool, ctx, m4, &[notee(a, "0"), notee(b, "0")]).await;

    let r = moyennes_provisoires(&pool, ctx, m.cm2a, m.t1)
        .await
        .expect("moyennes");
    let par = |i: InscriptionId| r.eleves.iter().find(|e| e.inscription == i).expect("élève");
    // Bah : maths (1 × 12 + 2 × 9) / 3 = 10 ; français 13 ; générale (4 × 10 + 2 × 13) / 6 = 11.
    let ra = par(a);
    assert_eq!(
        ra.matieres.iter().map(|x| x.moyenne).collect::<Vec<_>>(),
        [Some(c(1300)), Some(c(1000))],
        "FR puis MATH"
    );
    assert_eq!(ra.moyenne_generale, Some(c(1100)));
    assert_eq!(ra.rang, Some(1));
    assert_eq!(ra.mention.as_deref(), Some("Passable"));
    assert_eq!(ra.notes_non_saisies, 0);
    // Camara : maths 16 (pas de composition) ; français absent = 0 ; (64 + 0) / 6 = 10,666… → 10,67.
    let rb = par(b);
    assert_eq!(rb.moyenne_generale, Some(c(1067)));
    assert_eq!(rb.rang, Some(2));
    assert_eq!(rb.notes_non_saisies, 2);
    assert_eq!(rb.matieres[1].rang, Some(1), "premier en maths");
    // Diallo : rien, non classé, quatre notes manquantes.
    let rc = par(c3);
    assert_eq!(
        (rc.moyenne_generale, rc.rang, rc.mention.clone()),
        (None, None, None)
    );
    assert_eq!(rc.notes_non_saisies, 4);
    // La classe : deux classés, (11 + 10,666…) / 2 = 10,833… → 10,83.
    assert_eq!(r.effectif_classe, 2);
    assert_eq!(
        (r.moyenne_classe, r.moyenne_max, r.moyenne_min),
        (Some(c(1083)), Some(c(1100)), Some(c(1067)))
    );
    assert_eq!(r.base_notation, Centiemes::entier(20));
}

#[sqlx::test(migrations = false)]
async fn inscription_notee_ne_bouge_plus(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let a = m.eleves[0];
    let d = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    noter(&pool, ctx, d, &[notee(a, "12")]).await;
    let b = placer_plusieurs(&pool, ctx, &[(a, m.cm2b), (m.eleves[1], m.cm2b)])
        .await
        .expect("placer");
    assert_eq!(
        b.refus.iter().map(|r| r.code).collect::<Vec<_>>(),
        ["INSCRIPTION_NOTEE"]
    );
    assert_eq!(b.places, [m.eleves[1]], "succès partiel");
    assert_eq!(
        code(retirer_de_la_classe(&pool, ctx, a).await),
        "INSCRIPTION_NOTEE"
    );
    // La base le garantit aussi.
    let e = refus(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = '{}' WHERE id = '{}'",
            m.cm2b.0, a.0
        ),
    )
    .await;
    assert_eq!(e.code(), "INSCRIPTION_NOTEE");
    let e = refus(
        &pool,
        &format!(
            "UPDATE inscription SET deleted_at = now() WHERE id = '{}'",
            a.0
        ),
    )
    .await;
    assert_eq!(e.code(), "INSCRIPTION_NOTEE");
    // Une matière évaluée ne se retire pas.
    assert_eq!(
        code(retirer_attribution(&pool, ctx, m.maths, 1).await),
        "ATTRIBUTION_EVALUEE"
    );
    // Note effacée : l'élève se déplace de nouveau.
    noter(
        &pool,
        ctx,
        d,
        &[LigneNote {
            version: Some(1),
            ..statut(a, StatutNote::NonSaisie)
        }],
    )
    .await;
    let b = placer_plusieurs(&pool, ctx, &[(a, m.cm2b)])
        .await
        .expect("placer");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

#[sqlx::test(migrations = false)]
async fn refus_de_la_base(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let a = m.eleves[0];
    let d = evaluation(&pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    noter(&pool, ctx, d, &[notee(a, "12")]).await;
    let insertion = |statut: &str, valeur: &str, i: InscriptionId| {
        format!(
            "INSERT INTO note (id, ecole_id, annee_scolaire_id, classe_id, evaluation_id, inscription_id, statut, valeur)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, classe_id, id, '{}', '{statut}', {valeur}
               FROM evaluation WHERE id = '{}'",
            i.0, d.0
        )
    };
    let b = m.eleves[1];
    for (sql, attendu) in [
        (
            insertion("absent_justifie", "NULL", b),
            "JUSTIFICATION_INCONNUE",
        ),
        (insertion("dispense", "NULL", b), "DISPENSE_INCONNUE"),
        (insertion("notee", "20.5", b), "NOTE_HORS_BAREME"),
        (insertion("notee", "NULL", b), "INTEGRITE"),
        (insertion("notee", "12", a), "MODIFIEE_ENTRE_TEMPS"),
        (
            format!(
                "UPDATE evaluation SET deleted_at = now() WHERE id = '{}'",
                d.0
            ),
            "EVALUATION_NOTEE",
        ),
        (
            format!(
                "UPDATE evaluation SET date = '2027-01-10' WHERE id = '{}'",
                d.0
            ),
            "EVALUATION_HORS_PERIODE",
        ),
        (
            format!("UPDATE evaluation SET note_sur = 10 WHERE id = '{}'", d.0),
            "NOTE_HORS_BAREME",
        ),
        (
            String::from(
                "UPDATE ponderation SET deleted_at = now() WHERE type_evaluation_id = (SELECT id FROM type_evaluation WHERE code = 'DEVOIR')",
            ),
            "PONDERATION_UTILISEE",
        ),
    ] {
        assert_eq!(refus(&pool, &sql).await.code(), attendu, "{sql}");
    }
    // Un élève d'une autre classe : refusé par la base.
    let ailleurs = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    assert_eq!(
        refus(&pool, &insertion("notee", "12", ailleurs))
            .await
            .code(),
        "ELEVE_AUTRE_CLASSE"
    );
    // Période clôturée : plus rien ne s'écrit.
    executer(
        &pool,
        &format!(
            "UPDATE calendrier_periode SET cloturee = true WHERE id = '{}'",
            m.t1.0
        ),
    )
    .await;
    assert_eq!(
        refus(
            &pool,
            &format!(
                "UPDATE note SET valeur = 13 WHERE inscription_id = '{}'",
                a.0
            )
        )
        .await
        .code(),
        "PERIODE_CLOTUREE"
    );
    assert_eq!(
        code(saisir_notes(&pool, ctx, d, &[notee(b, "12")]).await),
        "PERIODE_CLOTUREE"
    );
    assert_eq!(
        code(evaluation_result(&pool, ctx, m.maths).await),
        "PERIODE_CLOTUREE"
    );
}

async fn evaluation_result(
    pool: &PgPool,
    ctx: &Contexte,
    a: AttributionId,
) -> Result<EvaluationId, Erreur> {
    creer_evaluation(
        pool,
        ctx,
        &demande(a, "DEVOIR", "D", date!(2026 - 12 - 01), "20"),
    )
    .await
}

// --- Concurrence -------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_saisies_de_la_meme_note(pool: PgPool) {
    let m = preparer(&pool).await;
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    for tour in 0..5 {
        let d = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
        let (l1, l2) = ([notee(m.eleves[0], "12")], [notee(m.eleves[0], "15")]);
        let (r1, r2) = tokio::join!(
            saisir_notes(&pool, &m.prof, d, &l1),
            saisir_notes(&pool, &censeur, d, &l2)
        );
        let (r1, r2) = (r1.expect("première"), r2.expect("seconde"));
        assert_eq!(
            r1.enregistrees.len() + r2.enregistrees.len(),
            1,
            "tour {tour}"
        );
        let refus: Vec<&str> = r1.refus.iter().chain(&r2.refus).map(|r| r.code).collect();
        assert_eq!(refus, ["MODIFIEE_ENTRE_TEMPS"]);
        assert_eq!(
            compter(
                &pool,
                &format!("SELECT count(*) FROM note WHERE evaluation_id = '{}'", d.0)
            )
            .await,
            1
        );
    }
}

/// Une note saisie pendant que l'élève change de classe : la note passe et l'élève reste, ou
/// l'élève part et la note est refusée. Jamais une note dans une classe que l'élève a quittée.
#[sqlx::test(migrations = false)]
async fn note_et_deplacement_simultanes(pool: PgPool) {
    let m = preparer(&pool).await;
    let d = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
    for tour in 0..6 {
        let i = eleve(&pool, &m.ctx, m.annee, &format!("Barry{tour}"), m.cm2a).await;
        let ligne = [notee(i, "12")];
        let deplacement = [(i, m.cm2b)];
        let (n, p) = tokio::join!(saisir_notes(&pool, &m.prof, d, &ligne), async {
            tokio::time::sleep(std::time::Duration::from_millis(tour * 3)).await;
            placer_plusieurs(&pool, &m.ctx, &deplacement).await
        });
        let (n, p) = (n.expect("saisie"), p.expect("placer"));
        assert_eq!(
            n.enregistrees.len() + p.places.len(),
            1,
            "tour {tour} : {n:?} {p:?}"
        );
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM note n JOIN inscription i ON i.id = n.inscription_id
                  WHERE n.deleted_at IS NULL AND i.classe_id IS DISTINCT FROM n.classe_id"
            )
            .await,
            0,
            "tour {tour}"
        );
    }
}
