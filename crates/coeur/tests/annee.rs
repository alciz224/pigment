//! Tranche T1 : année scolaire, calendriers, programme, classes, attributions.

mod commun;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use coeur::Erreur;
use coeur::acces::{self, CibleAffectation};
use coeur::annee::calendrier::{
    DemandeCalendrier, DemandePeriode, ouvrir_calendrier, poser_periode,
};
use coeur::annee::classes::{
    DemandeClasse, ModificationClasse, attribuer, creer_classe, modifier_classe,
    retirer_attribution,
};
use coeur::annee::programme::{
    DemandeProgramme, ModificationProgramme, modifier_programme, poser_programme, retirer_programme,
};
use coeur::annee::{
    DemandeAnnee, ParametresAnnee, cloturer_annee, demarrer_annee, lecture, ouvrir_annee,
    parametrer_annee,
};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::{
    DemandeEnseignant, ajouter_cycles, creer_enseignant, retirer_enseignant,
};
use commun::{compter, executer, installer, membre, refus};
use domaine::annee::Centiemes;
use domaine::enums::StatutAnnee;
use domaine::id::{AnneeScolaireId, CalendrierId, ClasseId, EnseignantId, ProgrammeId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

async fn ouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    annee: &str,
    debut: Date,
    fin: Date,
) -> AnneeScolaireId {
    ouvrir_annee(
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
    .id
}

async fn version(pool: &PgPool, table: &str, id: uuid::Uuid) -> i64 {
    compter(
        pool,
        &format!("SELECT version FROM {table} WHERE id = '{id}'"),
    )
    .await
}

fn calendrier(cycle: &str, type_periode: &str, base: Option<&str>) -> DemandeCalendrier {
    DemandeCalendrier {
        cycle: cycle.into(),
        type_periode: type_periode.into(),
        base_notation: base.map(str::to_owned),
        afficher_rang: true,
    }
}

fn periode(code: &str, debut: Date, fin: Date) -> DemandePeriode {
    DemandePeriode {
        periode: code.into(),
        date_debut: debut,
        date_fin: fin,
        poids: None,
    }
}

fn ligne(niveau: &str, serie: Option<&str>, matiere: &str, coefficient: &str) -> DemandeProgramme {
    DemandeProgramme {
        niveau: niveau.into(),
        serie: serie.map(str::to_owned),
        matiere: matiere.into(),
        coefficient: coefficient.into(),
        heures_semaine: "4".into(),
        type_salle: None,
    }
}

fn classe(niveau: &str, serie: Option<&str>, nom: &str) -> DemandeClasse {
    DemandeClasse {
        niveau: niveau.into(),
        serie: serie.map(str::to_owned),
        nom: nom.into(),
        salle: None,
        titulaire: None,
    }
}

async fn enseignant(pool: &PgPool, ctx: &Contexte, nom: &str) -> EnseignantId {
    creer_enseignant(
        pool,
        ctx,
        &DemandeEnseignant {
            nom: nom.into(),
            prenom: "Fanta".into(),
            matricule: None,
            sexe: None,
            telephone: None,
            compte: None,
        },
    )
    .await
    .expect("enseignant")
}

const DEBUT: Date = date!(2026 - 10 - 01);
const FIN: Date = date!(2027 - 06 - 30);

/// Une école installée, une année 2026-2027 en préparation, le lycée proposé, les calendriers
/// du primaire et du lycée ouverts.
async fn preparer(pool: &PgPool) -> (Contexte, AnneeScolaireId, CalendrierId) {
    let ctx = installer(pool).await;
    ajouter_cycles(pool, &ctx, &["LYCEE".into()])
        .await
        .expect("lycée");
    let annee = ouvrir(pool, &ctx, "2026-2027", DEBUT, FIN).await;
    let primaire = ouvrir_calendrier(
        pool,
        &ctx,
        annee,
        &calendrier("PRIMAIRE", "TRIMESTRIEL", Some("10")),
    )
    .await
    .expect("calendrier du primaire");
    ouvrir_calendrier(pool, &ctx, annee, &calendrier("LYCEE", "SEMESTRIEL", None))
        .await
        .expect("calendrier du lycée");
    (ctx, annee, primaire)
}

// --- Année -------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn une_annee_se_prepare_demarre_et_se_cloture(pool: PgPool) {
    let ctx = installer(&pool).await;
    assert_eq!(
        code(
            ouvrir_annee(
                &pool,
                &ctx,
                &DemandeAnnee {
                    annee: "2026-2027".into(),
                    date_debut: FIN,
                    date_fin: DEBUT
                }
            )
            .await
        ),
        "DATES_INVERSEES"
    );
    assert_eq!(
        code(
            ouvrir_annee(
                &pool,
                &ctx,
                &DemandeAnnee {
                    annee: "1990-1991".into(),
                    date_debut: DEBUT,
                    date_fin: FIN
                }
            )
            .await
        ),
        "ANNEE_INCONNUE"
    );
    let a1 = ouvrir(&pool, &ctx, "2026-2027", DEBUT, FIN).await;
    assert_eq!(
        code(
            ouvrir_annee(
                &pool,
                &ctx,
                &DemandeAnnee {
                    annee: "2026-2027".into(),
                    date_debut: DEBUT,
                    date_fin: FIN
                }
            )
            .await
        ),
        "ANNEE_DEJA_OUVERTE"
    );
    // Préparation → clôture directe : refusée.
    assert_eq!(
        code(cloturer_annee(&pool, &ctx, a1, 1).await),
        "PASSAGE_DE_STATUT_INTERDIT"
    );
    let v = demarrer_annee(&pool, &ctx, a1, 1).await.expect("démarrer");
    // L'année suivante se prépare pendant que la première est en cours (D90)…
    let a2 = ouvrir(
        &pool,
        &ctx,
        "2027-2028",
        date!(2027 - 10 - 01),
        date!(2028 - 06 - 30),
    )
    .await;
    // … mais ne démarre qu'après sa clôture.
    let refus_demarrage = demarrer_annee(&pool, &ctx, a2, 1).await.expect_err("refus");
    assert_eq!(refus_demarrage.code(), "ANNEE_DEJA_EN_COURS");
    assert!(
        refus_demarrage.to_string().contains("2026-2027"),
        "{refus_demarrage}"
    );
    assert_eq!(
        code(demarrer_annee(&pool, &ctx, a1, v).await),
        "PASSAGE_DE_STATUT_INTERDIT"
    );
    assert_eq!(
        code(cloturer_annee(&pool, &ctx, a1, v - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    cloturer_annee(&pool, &ctx, a1, v).await.expect("clôturer");
    demarrer_annee(&pool, &ctx, a2, 1)
        .await
        .expect("démarrer la suivante");

    // La clôture est datée et signée ; l'auteur et l'appareil sont sur la ligne.
    let signee = compter(
        &pool,
        &format!(
            "SELECT count(*) FROM annee_scolaire WHERE id = '{}' AND cloturee_le IS NOT NULL
               AND cloturee_par = '{}' AND modifie_par = '{}' AND appareil_id = '{}'",
            a1.0, ctx.utilisateur_id.0, ctx.utilisateur_id.0, ctx.appareil_id.0
        ),
    )
    .await;
    assert_eq!(signee, 1);

    // Une année clôturée ne se modifie plus, ni par le cœur ni directement en base.
    let v1 = version(&pool, "annee_scolaire", a1.0).await;
    let p = ParametresAnnee {
        date_debut: DEBUT,
        date_fin: FIN,
        jours_de_repos: vec![7],
        delai_abandon_jours: 30,
    };
    assert_eq!(
        code(parametrer_annee(&pool, &ctx, a1, v1, &p).await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        code(
            ouvrir_calendrier(
                &pool,
                &ctx,
                a1,
                &calendrier("PRIMAIRE", "TRIMESTRIEL", None)
            )
            .await
        ),
        "ANNEE_CLOTUREE"
    );
    let e = refus(&pool, &format!("UPDATE annee_scolaire SET statut = 'en_cours', cloturee_le = NULL, cloturee_par = NULL WHERE id = '{}'", a1.0)).await;
    assert_eq!(e.code(), "ANNEE_CLOTUREE");
    // Le statut n'avance que dans un sens, même en base.
    let e = refus(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'preparation' WHERE id = '{}'",
            a2.0
        ),
    )
    .await;
    assert_eq!(e.code(), "PASSAGE_DE_STATUT_INTERDIT");

    let vues = lecture::annees(&pool, &ctx).await.expect("années");
    assert_eq!(
        vues.iter()
            .map(|a| (a.annee.as_str(), a.statut))
            .collect::<Vec<_>>(),
        vec![
            ("2027-2028", StatutAnnee::EnCours),
            ("2026-2027", StatutAnnee::Cloturee)
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn parametres_de_l_annee(pool: PgPool) {
    let (ctx, annee, primaire) = preparer(&pool).await;
    poser_periode(
        &pool,
        &ctx,
        primaire,
        &periode("T1", date!(2026 - 10 - 01), date!(2026 - 12 - 20)),
    )
    .await
    .expect("T1");
    let v = version(&pool, "annee_scolaire", annee.0).await;
    // Une école franco-arabe se repose le vendredi (D175) ; jours triés, sans doublon.
    let p = ParametresAnnee {
        date_debut: DEBUT,
        date_fin: FIN,
        jours_de_repos: vec![5, 5],
        delai_abandon_jours: 45,
    };
    let v = parametrer_annee(&pool, &ctx, annee, v, &p)
        .await
        .expect("paramétrer");
    let vue = lecture::annees(&pool, &ctx)
        .await
        .expect("années")
        .remove(0);
    assert_eq!(
        (vue.jours_de_repos, vue.delai_abandon_jours, vue.version),
        (vec![5], 45, v)
    );

    let mauvais = ParametresAnnee {
        jours_de_repos: vec![1, 2, 3, 4, 5, 6, 7],
        ..p.clone()
    };
    assert_eq!(
        code(parametrer_annee(&pool, &ctx, annee, v, &mauvais).await),
        "JOURS_DE_REPOS_INVALIDES"
    );
    // Des dates qui laisseraient le premier trimestre hors de l'année : refusées par la base.
    let raccourcie = ParametresAnnee {
        date_debut: date!(2026 - 11 - 01),
        ..p.clone()
    };
    assert_eq!(
        code(parametrer_annee(&pool, &ctx, annee, v, &raccourcie).await),
        "PERIODE_HORS_ANNEE"
    );
    assert_eq!(
        code(parametrer_annee(&pool, &ctx, annee, v - 1, &p).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
}

#[sqlx::test(migrations = false)]
async fn seul_qui_a_la_permission_gere_l_annee(pool: PgPool) {
    let (ctx, annee, primaire) = preparer(&pool).await;
    let censeur = membre(&pool, &ctx, "censeur", "censeur").await;
    let secretaire = membre(&pool, &ctx, "secretaire", "secretaire").await;
    let refus = ouvrir_annee(
        &pool,
        &censeur,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: DEBUT,
            date_fin: FIN,
        },
    )
    .await
    .expect_err("refus");
    assert_eq!(
        (refus.code(), refus.to_string().contains("annee.gerer")),
        ("INTERDIT", true),
        "{refus}"
    );
    assert_eq!(
        code(demarrer_annee(&pool, &censeur, annee, 1).await),
        "INTERDIT"
    );
    // Le censeur découpe l'année, la secrétaire non ; tous deux lisent les classes.
    poser_periode(
        &pool,
        &censeur,
        primaire,
        &periode("T1", date!(2026 - 10 - 01), date!(2026 - 12 - 20)),
    )
    .await
    .expect("le censeur pose une période");
    assert_eq!(
        code(
            poser_periode(
                &pool,
                &secretaire,
                primaire,
                &periode("T2", date!(2027 - 01 - 04), date!(2027 - 03 - 31))
            )
            .await
        ),
        "INTERDIT"
    );
    assert_eq!(
        code(poser_programme(&pool, &secretaire, annee, &ligne("CM2", None, "MATH", "2")).await),
        "INTERDIT"
    );
    assert!(
        lecture::classes(&pool, &secretaire, annee)
            .await
            .expect("classes")
            .is_empty()
    );
    // Refusé = rien d'écrit.
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM annee_scolaire").await,
        1
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM programme").await, 0);
}

#[sqlx::test(migrations = false)]
async fn la_nouvelle_annee_reprend_reglages_programme_et_base_de_notation(pool: PgPool) {
    let (ctx, a1, _) = preparer(&pool).await;
    let v = version(&pool, "annee_scolaire", a1.0).await;
    let p = ParametresAnnee {
        date_debut: DEBUT,
        date_fin: FIN,
        jours_de_repos: vec![5],
        delai_abandon_jours: 15,
    };
    parametrer_annee(&pool, &ctx, a1, v, &p)
        .await
        .expect("paramétrer");
    poser_programme(&pool, &ctx, a1, &ligne("CM2", None, "MATH", "3"))
        .await
        .expect("math");
    let fr = poser_programme(&pool, &ctx, a1, &ligne("11E", Some("SM"), "FR", "2,5"))
        .await
        .expect("fr");
    let retiree = poser_programme(&pool, &ctx, a1, &ligne("CM2", None, "FR", "2"))
        .await
        .expect("fr cm2");
    retirer_programme(&pool, &ctx, retiree, 1)
        .await
        .expect("retirer");

    let ouverte = ouvrir_annee(
        &pool,
        &ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("ouvrir");
    // Les lignes retirées ne sont pas reconduites ; les autres, à l'identique, sous un nouvel id.
    assert_eq!(ouverte.programme_reconduit, 2);
    let a2 = ouverte.id;
    let lignes = lecture::programme(&pool, &ctx, a2)
        .await
        .expect("programme");
    assert_eq!(
        lignes
            .iter()
            .map(|l| (
                l.niveau.as_str(),
                l.serie.as_deref(),
                l.matiere.as_str(),
                l.coefficient
            ))
            .collect::<Vec<_>>(),
        vec![
            ("CM2", None, "MATH", Centiemes::entier(3)),
            ("11E", Some("SM"), "FR", Centiemes::depuis_centiemes(250))
        ]
    );
    assert!(
        lignes
            .iter()
            .all(|l| l.id != fr && l.id.0.get_version_num() == 7)
    );
    let vue = lecture::annees(&pool, &ctx)
        .await
        .expect("années")
        .remove(0);
    assert_eq!((vue.jours_de_repos, vue.delai_abandon_jours), (vec![5], 15));
    // La base de notation du primaire (10) est reprise ; un cycle sans passé reçoit 20.
    ouvrir_calendrier(
        &pool,
        &ctx,
        a2,
        &calendrier("PRIMAIRE", "TRIMESTRIEL", None),
    )
    .await
    .expect("primaire");
    ajouter_cycles(&pool, &ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    ouvrir_calendrier(&pool, &ctx, a2, &calendrier("COLLEGE", "TRIMESTRIEL", None))
        .await
        .expect("collège");
    let bases: Vec<(String, Centiemes)> = lecture::calendriers(&pool, &ctx, a2)
        .await
        .expect("calendriers")
        .into_iter()
        .map(|c| (c.cycle, c.base_notation))
        .collect();
    assert_eq!(
        bases,
        vec![
            ("PRIMAIRE".into(), Centiemes::entier(10)),
            ("COLLEGE".into(), Centiemes::entier(20))
        ]
    );
}

// --- Calendriers -----------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn calendriers_et_periodes(pool: PgPool) {
    let (ctx, annee, primaire) = preparer(&pool).await;
    assert_eq!(
        code(
            ouvrir_calendrier(
                &pool,
                &ctx,
                annee,
                &calendrier("COLLEGE", "TRIMESTRIEL", None)
            )
            .await
        ),
        "CYCLE_NON_PROPOSE"
    );
    assert_eq!(
        code(
            ouvrir_calendrier(
                &pool,
                &ctx,
                annee,
                &calendrier("PRIMAIRE", "TRIMESTRIEL", None)
            )
            .await
        ),
        "CALENDRIER_DEJA_OUVERT"
    );
    assert_eq!(
        code(
            ouvrir_calendrier(
                &pool,
                &ctx,
                annee,
                &calendrier("NULLE_PART", "TRIMESTRIEL", None)
            )
            .await
        ),
        "CYCLE_INCONNU"
    );
    ajouter_cycles(&pool, &ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    assert_eq!(
        code(
            ouvrir_calendrier(
                &pool,
                &ctx,
                annee,
                &calendrier("COLLEGE", "TRIMESTRIEL", Some("0"))
            )
            .await
        ),
        "VALEUR_NON_POSITIVE"
    );

    let t1 = periode("T1", date!(2026 - 10 - 01), date!(2026 - 12 - 20));
    let t3 = periode("T3", date!(2027 - 04 - 01), date!(2027 - 06 - 30));
    poser_periode(&pool, &ctx, primaire, &t1).await.expect("T1");
    poser_periode(
        &pool,
        &ctx,
        primaire,
        &DemandePeriode {
            poids: Some("2".into()),
            ..t3
        },
    )
    .await
    .expect("T3");
    assert_eq!(
        code(poser_periode(&pool, &ctx, primaire, &t1).await),
        "PERIODE_DEJA_POSEE"
    );
    // Pas de semestre dans un calendrier trimestriel.
    assert_eq!(
        code(
            poser_periode(
                &pool,
                &ctx,
                primaire,
                &periode("S1", date!(2027 - 01 - 04), date!(2027 - 02 - 01))
            )
            .await
        ),
        "PERIODE_AUTRE_DECOUPAGE"
    );
    assert_eq!(
        code(
            poser_periode(
                &pool,
                &ctx,
                primaire,
                &periode("T2", date!(2026 - 12 - 15), date!(2027 - 03 - 31))
            )
            .await
        ),
        "PERIODES_CHEVAUCHEES"
    );
    assert_eq!(
        code(
            poser_periode(
                &pool,
                &ctx,
                primaire,
                &periode("T2", date!(2026 - 09 - 01), date!(2026 - 09 - 20))
            )
            .await
        ),
        "PERIODE_HORS_ANNEE"
    );
    let lycee = lecture::calendriers(&pool, &ctx, annee)
        .await
        .expect("calendriers")[1]
        .id;
    poser_periode(
        &pool,
        &ctx,
        lycee,
        &periode("S2", date!(2026 - 10 - 01), date!(2027 - 01 - 31)),
    )
    .await
    .expect("S2");
    assert_eq!(
        code(
            poser_periode(
                &pool,
                &ctx,
                lycee,
                &periode("S1", date!(2027 - 02 - 01), date!(2027 - 06 - 30))
            )
            .await
        ),
        "PERIODES_DESORDONNEES"
    );
    poser_periode(
        &pool,
        &ctx,
        primaire,
        &periode("T2", date!(2027 - 01 - 04), date!(2027 - 03 - 31)),
    )
    .await
    .expect("T2");

    let vue = lecture::calendriers(&pool, &ctx, annee)
        .await
        .expect("calendriers")
        .remove(0);
    assert_eq!(vue.base_notation, Centiemes::entier(10));
    assert_eq!(
        vue.periodes
            .iter()
            .map(|p| (p.periode.as_str(), p.poids_moyenne_annuelle))
            .collect::<Vec<_>>(),
        vec![
            ("T1", Centiemes::entier(1)),
            ("T2", Centiemes::entier(1)),
            ("T3", Centiemes::entier(2))
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn la_base_refuse_les_periodes_incoherentes(pool: PgPool) {
    let (ctx, annee, primaire) = preparer(&pool).await;
    poser_periode(
        &pool,
        &ctx,
        primaire,
        &periode("T1", date!(2026 - 10 - 01), date!(2026 - 12 - 20)),
    )
    .await
    .expect("T1");
    let ligne_directe = |p: &str, debut: &str, fin: &str| {
        format!(
            "INSERT INTO calendrier_periode (id, ecole_id, annee_scolaire_id, calendrier_id, periode_id, type_periode_id, date_debut, date_fin)
             SELECT '{}', '{}', '{}', '{}', p.id, p.type_periode_id, '{debut}', '{fin}' FROM periode p WHERE p.code = '{p}'",
            commun::id(), ctx.ecole_id.0, annee.0, primaire.0
        )
    };
    assert_eq!(
        refus(&pool, &ligne_directe("T2", "2026-12-20", "2027-03-01"))
            .await
            .code(),
        "PERIODES_CHEVAUCHEES"
    );
    assert_eq!(
        refus(&pool, &ligne_directe("T2", "2027-05-01", "2027-07-15"))
            .await
            .code(),
        "PERIODE_HORS_ANNEE"
    );
    // Un semestre dans un calendrier trimestriel : le déclencheur du type l'interdit (D-090).
    let e = refus(&pool, &ligne_directe("S1", "2027-01-04", "2027-02-01")).await;
    assert_eq!(e.code(), "PERIODE_AUTRE_DECOUPAGE");
}

// --- Programme -------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn programme_par_niveau_et_par_serie(pool: PgPool) {
    let (ctx, annee, _) = preparer(&pool).await;
    poser_programme(&pool, &ctx, annee, &ligne("11E", None, "MATH", "4"))
        .await
        .expect("toutes séries");
    let sm = poser_programme(&pool, &ctx, annee, &ligne("11E", Some("SM"), "MATH", "7"))
        .await
        .expect("série SM");
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("11E", None, "MATH", "5")).await),
        "MATIERE_DEJA_AU_PROGRAMME"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("11E", Some("SM"), "MATH", "5")).await),
        "MATIERE_DEJA_AU_PROGRAMME"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("CM2", Some("SM"), "MATH", "2")).await),
        "NIVEAU_SANS_SERIE"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("11E", Some("XX"), "MATH", "2")).await),
        "SERIE_HORS_NIVEAU"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("7E", None, "MATH", "2")).await),
        "CYCLE_NON_PROPOSE"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("CM2", None, "LATIN", "2")).await),
        "MATIERE_INCONNUE"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("CM2", None, "MATH", "0")).await),
        "VALEUR_NON_POSITIVE"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("CM2", None, "MATH", "deux")).await),
        "NOMBRE_INVALIDE"
    );

    let m = ModificationProgramme {
        coefficient: "6,5".into(),
        heures_semaine: "5".into(),
        type_salle: None,
    };
    let v = modifier_programme(&pool, &ctx, sm, 1, &m)
        .await
        .expect("modifier");
    assert_eq!(
        code(modifier_programme(&pool, &ctx, sm, 1, &m).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let vue = lecture::programme(&pool, &ctx, annee)
        .await
        .expect("programme");
    let ligne_sm = vue.iter().find(|l| l.id == sm).expect("ligne SM");
    assert_eq!(
        (
            ligne_sm.coefficient,
            ligne_sm.heures_semaine,
            ligne_sm.version
        ),
        (Centiemes::depuis_centiemes(650), Centiemes::entier(5), v)
    );
}

// --- Classes et attributions -----------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn classes_de_l_annee(pool: PgPool) {
    let (ctx, annee, _) = preparer(&pool).await;
    ajouter_cycles(&pool, &ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
    assert_eq!(
        code(creer_classe(&pool, &ctx, annee, &classe("8E", None, "8ème Année A")).await),
        "CALENDRIER_MANQUANT"
    );
    assert_eq!(
        code(creer_classe(&pool, &ctx, annee, &classe("11E", None, "11ème Année A")).await),
        "SERIE_REQUISE"
    );
    assert_eq!(
        code(creer_classe(&pool, &ctx, annee, &classe("CM2", Some("SM"), "CM2 A")).await),
        "NIVEAU_SANS_SERIE"
    );
    let nom = lecture::nom_propose(&pool, &ctx, "11E", Some("SM"), "a")
        .await
        .expect("nom");
    assert_eq!(nom, "11ème Année SM A");
    let sm = creer_classe(&pool, &ctx, annee, &classe("11E", Some("SM"), &nom))
        .await
        .expect("classe SM");
    assert_eq!(
        code(
            creer_classe(
                &pool,
                &ctx,
                annee,
                &classe("11E", Some("SE"), "11ÈME année sm a")
            )
            .await
        ),
        "CLASSE_NOM_DEJA_UTILISE"
    );

    let parti = enseignant(&pool, &ctx, "Soumah").await;
    retirer_enseignant(&pool, &ctx, parti, 1)
        .await
        .expect("départ");
    let titulaire = enseignant(&pool, &ctx, "Diallo").await;
    let c = DemandeClasse {
        titulaire: Some(parti),
        ..classe("CM2", None, "CM2 A")
    };
    assert_eq!(
        code(creer_classe(&pool, &ctx, annee, &c).await),
        "ENSEIGNANT_INACTIF"
    );
    let cm2 = creer_classe(
        &pool,
        &ctx,
        annee,
        &DemandeClasse {
            titulaire: Some(titulaire),
            ..c
        },
    )
    .await
    .expect("CM2 A");

    // Renommer sans recréer : même ligne, nouvelle version.
    let m = ModificationClasse {
        nom: "CM2 Rouge".into(),
        salle: None,
        titulaire: Some(titulaire),
    };
    let v = modifier_classe(&pool, &ctx, cm2, 1, &m)
        .await
        .expect("renommer");
    assert_eq!(
        code(modifier_classe(&pool, &ctx, cm2, 1, &m).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let m = ModificationClasse {
        nom: "11ème Année SM A".into(),
        ..m
    };
    assert_eq!(
        code(modifier_classe(&pool, &ctx, cm2, v, &m).await),
        "CLASSE_NOM_DEJA_UTILISE"
    );

    let vues = lecture::classes(&pool, &ctx, annee).await.expect("classes");
    assert_eq!(
        vues.iter()
            .map(|c| (
                c.nom.as_str(),
                c.serie.as_deref(),
                c.titulaire_nom.as_deref()
            ))
            .collect::<Vec<_>>(),
        vec![
            ("CM2 Rouge", None, Some("Fanta Diallo")),
            ("11ème Année SM A", Some("SM"), None)
        ]
    );
    assert_eq!(vues[1].id, sm);

    // En base aussi : une classe d'un niveau à séries a toujours sa série (D16).
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO classe (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, nom)
             SELECT '{}', '{}', '{}', n.cycle_id, n.id, 'Sans série' FROM niveau n WHERE n.code = '11E'",
            commun::id(), ctx.ecole_id.0, annee.0
        ),
    )
    .await;
    assert_eq!(e.code(), "SERIE_REQUISE");
}

/// Le lycée avec deux classes (SM, SE) et un programme mêlant lignes générales et de série.
async fn lycee(
    pool: &PgPool,
) -> (
    Contexte,
    AnneeScolaireId,
    ClasseId,
    ClasseId,
    [ProgrammeId; 3],
) {
    let (ctx, annee, _) = preparer(pool).await;
    let general = poser_programme(pool, &ctx, annee, &ligne("11E", None, "MATH", "4"))
        .await
        .expect("math");
    let math_sm = poser_programme(pool, &ctx, annee, &ligne("11E", Some("SM"), "MATH", "7"))
        .await
        .expect("math SM");
    let fr = poser_programme(pool, &ctx, annee, &ligne("11E", None, "FR", "3"))
        .await
        .expect("fr");
    let sm = creer_classe(
        pool,
        &ctx,
        annee,
        &classe("11E", Some("SM"), "11ème Année SM A"),
    )
    .await
    .expect("SM");
    let se = creer_classe(
        pool,
        &ctx,
        annee,
        &classe("11E", Some("SE"), "11ème Année SE A"),
    )
    .await
    .expect("SE");
    (ctx, annee, sm, se, [general, math_sm, fr])
}

#[sqlx::test(migrations = false)]
async fn attributions_et_programme_de_la_classe(pool: PgPool) {
    let (ctx, _, sm, se, [general, math_sm, fr]) = lycee(&pool).await;
    // La ligne de la série l'emporte (D154).
    let vue = lecture::programme_de_la_classe_vue(&pool, &ctx, sm)
        .await
        .expect("programme SM");
    assert_eq!(
        vue.matieres
            .iter()
            .map(|m| (m.matiere.as_str(), m.coefficient))
            .collect::<Vec<_>>(),
        vec![("FR", Centiemes::entier(3)), ("MATH", Centiemes::entier(7))]
    );
    let vue_se = lecture::programme_de_la_classe_vue(&pool, &ctx, se)
        .await
        .expect("programme SE");
    assert!(vue_se.matieres.iter().any(|m| m.programme == general));

    let camara = enseignant(&pool, &ctx, "Camara").await;
    let barry = enseignant(&pool, &ctx, "Barry").await;
    assert_eq!(
        code(attribuer(&pool, &ctx, se, math_sm, camara).await),
        "PROGRAMME_AUTRE_SERIE"
    );
    let a = attribuer(&pool, &ctx, sm, math_sm, camara)
        .await
        .expect("attribuer");
    // Remplacement en cours d'année : même attribution, autre enseignant.
    assert_eq!(
        attribuer(&pool, &ctx, sm, math_sm, barry)
            .await
            .expect("remplacer"),
        a
    );
    let vue = lecture::programme_de_la_classe_vue(&pool, &ctx, sm)
        .await
        .expect("programme SM");
    let math = vue
        .matieres
        .iter()
        .find(|m| m.programme == math_sm)
        .expect("math");
    assert_eq!((math.attribution, math.enseignant), (Some(a), Some(barry)));
    assert_eq!(vue.sans_enseignant, vec![fr]);

    // En base : une ligne d'une autre série ne s'attribue pas.
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO attribution (id, ecole_id, annee_scolaire_id, niveau_id, classe_id, programme_id, enseignant_id)
             SELECT '{}', c.ecole_id, c.annee_scolaire_id, c.niveau_id, c.id, p.id, '{}'
               FROM classe c, programme p WHERE c.id = '{}' AND p.serie_id IS NOT NULL",
            commun::id(), barry.0, se.0
        ),
    )
    .await;
    assert_eq!(e.code(), "PROGRAMME_AUTRE_SERIE");

    // Une matière enseignée ne quitte pas le programme.
    let f = attribuer(&pool, &ctx, sm, fr, camara)
        .await
        .expect("français");
    assert_eq!(
        code(retirer_programme(&pool, &ctx, fr, 1).await),
        "MATIERE_ATTRIBUEE"
    );
    retirer_attribution(&pool, &ctx, f, 1)
        .await
        .expect("retirer l'attribution");
    // La ligne d'une série rend son enseignant à la ligne commune (D-091).
    retirer_programme(&pool, &ctx, math_sm, 1)
        .await
        .expect("retirer la ligne");
    let vue = lecture::programme_de_la_classe_vue(&pool, &ctx, sm)
        .await
        .expect("programme SM");
    let math = vue
        .matieres
        .iter()
        .find(|m| m.programme == general)
        .expect("math commune");
    assert_eq!((math.attribution, math.enseignant), (Some(a), Some(barry)));
    assert_eq!(
        code(attribuer(&pool, &ctx, sm, math_sm, camara).await),
        "INTROUVABLE"
    );

    retirer_enseignant(&pool, &ctx, camara, 1)
        .await
        .expect("départ");
    assert_eq!(
        code(attribuer(&pool, &ctx, sm, fr, camara).await),
        "ENSEIGNANT_INACTIF"
    );
}

#[sqlx::test(migrations = false)]
async fn une_annee_cloturee_refuse_toute_ecriture(pool: PgPool) {
    let (ctx, annee, sm, _, [_, _, fr]) = lycee(&pool).await;
    let barry = enseignant(&pool, &ctx, "Barry").await;
    let v = demarrer_annee(&pool, &ctx, annee, 1)
        .await
        .expect("démarrer");
    cloturer_annee(&pool, &ctx, annee, v)
        .await
        .expect("clôturer");
    assert_eq!(
        code(attribuer(&pool, &ctx, sm, fr, barry).await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        code(poser_programme(&pool, &ctx, annee, &ligne("11E", None, "ANG", "2")).await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        code(
            creer_classe(
                &pool,
                &ctx,
                annee,
                &classe("11E", Some("SS"), "11ème Année SS A")
            )
            .await
        ),
        "ANNEE_CLOTUREE"
    );
    let m = ModificationClasse {
        nom: "Autre".into(),
        salle: None,
        titulaire: None,
    };
    assert_eq!(
        code(modifier_classe(&pool, &ctx, sm, 1, &m).await),
        "ANNEE_CLOTUREE"
    );
    let m = ModificationProgramme {
        coefficient: "1".into(),
        heures_semaine: "1".into(),
        type_salle: None,
    };
    assert_eq!(
        code(modifier_programme(&pool, &ctx, fr, 1, &m).await),
        "ANNEE_CLOTUREE"
    );
    // Directement en base aussi.
    let e = refus(
        &pool,
        &format!("UPDATE classe SET nom = 'Autre' WHERE id = '{}'", sm.0),
    )
    .await;
    assert_eq!(e.code(), "ANNEE_CLOTUREE");
}

// --- Concurrence -----------------------------------------------------------------------

/// Deux années démarrées au même instant : une seule passe en cours (D90), et c'est l'ancienne
/// (D-090) ; la base le garde aussi sans le service (index unique).
#[sqlx::test(migrations = false)]
async fn deux_demarrages_simultanes(pool: PgPool) {
    let ctx = installer(&pool).await;
    let a1 = ouvrir(&pool, &ctx, "2026-2027", DEBUT, FIN).await;
    let a2 = ouvrir(
        &pool,
        &ctx,
        "2027-2028",
        date!(2027 - 10 - 01),
        date!(2028 - 06 - 30),
    )
    .await;
    for _ in 0..5 {
        let v1 = version(&pool, "annee_scolaire", a1.0).await;
        let v2 = version(&pool, "annee_scolaire", a2.0).await;
        let (r1, r2) = tokio::join!(
            demarrer_annee(&pool, &ctx, a1, v1),
            demarrer_annee(&pool, &ctx, a2, v2)
        );
        r1.expect("l'ancienne");
        let c = code(r2);
        assert!(
            ["ANNEE_DEJA_EN_COURS", "ANNEE_PRECEDENTE_OUVERTE"].contains(&c.as_str()),
            "{c}"
        );
        let directe = format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{}'",
            a2.0
        );
        assert_eq!(refus(&pool, &directe).await.code(), "ANNEE_DEJA_EN_COURS");
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM annee_scolaire WHERE statut = 'en_cours'"
            )
            .await,
            1
        );
        // Remise en préparation pour le tour suivant (hors du cœur).
        executer(
            &pool,
            "ALTER TABLE annee_scolaire DISABLE TRIGGER annee_scolaire_controle",
        )
        .await;
        executer(&pool, "UPDATE annee_scolaire SET statut = 'preparation'").await;
        executer(
            &pool,
            "ALTER TABLE annee_scolaire ENABLE TRIGGER annee_scolaire_controle",
        )
        .await;
    }
}

/// Une écriture annuelle en cours retient la clôture ; une clôture en cours fait échouer
/// l'écriture qui l'attendait (verrou partagé du déclencheur, même sans le cœur).
#[sqlx::test(migrations = false)]
async fn cloture_et_ecriture_simultanees(pool: PgPool) {
    let (ctx, annee, _) = preparer(&pool).await;
    let v = demarrer_annee(&pool, &ctx, annee, 1)
        .await
        .expect("démarrer");
    let insertion = |matiere: &str| {
        format!(
            "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, matiere_id, coefficient)
             SELECT '{}', '{}', '{}', n.cycle_id, n.id, m.id, 1 FROM niveau n, matiere m
              WHERE n.code = 'CM2' AND m.code = '{matiere}'",
            commun::id(), ctx.ecole_id.0, annee.0
        )
    };

    // 1. Une écriture non validée : la clôture attend, puis passe ; l'écriture est gardée.
    let mut ecriture = pool.begin().await.expect("transaction");
    sqlx::query(sqlx::AssertSqlSafe(insertion("MATH")))
        .execute(&mut *ecriture)
        .await
        .expect("écrire");
    let fini = AtomicBool::new(false);
    let (cloture, ()) = tokio::join!(
        async {
            let r = cloturer_annee(&pool, &ctx, annee, v).await;
            fini.store(true, Ordering::SeqCst);
            r
        },
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(
                !fini.load(Ordering::SeqCst),
                "la clôture doit attendre l'écriture en cours"
            );
            ecriture.commit().await.expect("valider");
        }
    );
    cloture.expect("clôturer");
    assert_eq!(compter(&pool, "SELECT count(*) FROM programme").await, 1);

    // 2. Une clôture non validée : l'écriture attend, puis est refusée.
    executer(
        &pool,
        "ALTER TABLE annee_scolaire DISABLE TRIGGER annee_scolaire_controle",
    )
    .await;
    executer(
        &pool,
        "UPDATE annee_scolaire SET statut = 'en_cours', cloturee_le = NULL, cloturee_par = NULL",
    )
    .await;
    executer(
        &pool,
        "ALTER TABLE annee_scolaire ENABLE TRIGGER annee_scolaire_controle",
    )
    .await;
    let mut cloture = pool.begin().await.expect("transaction");
    sqlx::query("UPDATE annee_scolaire SET statut = 'cloturee', cloturee_le = now(), cloturee_par = modifie_par")
        .execute(&mut *cloture)
        .await
        .expect("clôturer");
    let fini = AtomicBool::new(false);
    let sql = insertion("FR");
    let (ecriture, ()) = tokio::join!(
        async {
            let r = sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&pool)
                .await
                .map_err(Erreur::from);
            fini.store(true, Ordering::SeqCst);
            r
        },
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(
                !fini.load(Ordering::SeqCst),
                "l'écriture doit attendre la clôture en cours"
            );
            cloture.commit().await.expect("valider");
        }
    );
    assert_eq!(ecriture.expect_err("refus").code(), "ANNEE_CLOTUREE");
    assert_eq!(compter(&pool, "SELECT count(*) FROM programme").await, 1);
}

/// Retirer une ligne du programme pendant qu'on l'attribue : jamais d'attribution active sur
/// une ligne retirée.
#[sqlx::test(migrations = false)]
async fn retrait_du_programme_et_attribution_simultanes(pool: PgPool) {
    let (ctx, annee, sm, _, _) = lycee(&pool).await;
    let barry = enseignant(&pool, &ctx, "Barry").await;
    for i in 0..5 {
        let matiere = ["ANG", "PC", "SVT", "HIST", "GEO"][i];
        let l = poser_programme(&pool, &ctx, annee, &ligne("11E", None, matiere, "2"))
            .await
            .expect("ligne");
        let (r, a) = tokio::join!(
            retirer_programme(&pool, &ctx, l, 1),
            attribuer(&pool, &ctx, sm, l, barry)
        );
        assert_eq!(u8::from(r.is_ok()) + u8::from(a.is_ok()), 1, "{r:?} {a:?}");
        let incoherent = compter(
            &pool,
            "SELECT count(*) FROM attribution a JOIN programme p ON p.id = a.programme_id
              WHERE a.deleted_at IS NULL AND p.deleted_at IS NOT NULL",
        )
        .await;
        assert_eq!(incoherent, 0);
    }
}

/// Deux attributions simultanées de la même matière : une seule ligne active.
#[sqlx::test(migrations = false)]
async fn deux_attributions_simultanees(pool: PgPool) {
    let (ctx, _, sm, _, [_, _, fr]) = lycee(&pool).await;
    let camara = enseignant(&pool, &ctx, "Camara").await;
    let barry = enseignant(&pool, &ctx, "Barry").await;
    for _ in 0..5 {
        let (a, b) = tokio::join!(
            attribuer(&pool, &ctx, sm, fr, camara),
            attribuer(&pool, &ctx, sm, fr, barry)
        );
        assert_eq!(a.expect("a"), b.expect("b"));
        assert_eq!(
            compter(
                &pool,
                "SELECT count(*) FROM attribution WHERE deleted_at IS NULL"
            )
            .await,
            1
        );
    }
}

/// **[VALIDÉE le 2026-12-20]** Le rôle enseignant ne se retire pas à un compte lié à une fiche active ;
/// lier la fiche et retirer le rôle au même instant ne laisse jamais une fiche active liée à
/// un compte sans le rôle.
#[sqlx::test(migrations = false)]
async fn role_enseignant_et_fiche_liee(pool: PgPool) {
    let ctx = installer(&pool).await;
    let prof = membre(&pool, &ctx, "prof", "enseignant").await;
    let d = DemandeEnseignant {
        nom: "Kouyaté".into(),
        prenom: "Sory".into(),
        matricule: None,
        sexe: None,
        telephone: None,
        compte: Some(prof.utilisateur_id),
    };
    let fiche = creer_enseignant(&pool, &ctx, &d).await.expect("fiche liée");
    let role = CibleAffectation::Role("enseignant".into());
    assert_eq!(
        code(acces::retirer_affectation(&pool, &ctx, prof.utilisateur_id, &role).await),
        "ROLE_ENSEIGNANT_LIE"
    );
    retirer_enseignant(&pool, &ctx, fiche, 1)
        .await
        .expect("départ");
    acces::retirer_affectation(&pool, &ctx, prof.utilisateur_id, &role)
        .await
        .expect("retirer le rôle");

    for _ in 0..5 {
        executer(&pool, "UPDATE enseignant SET utilisateur_id = NULL").await;
        acces::affecter(&pool, &ctx, prof.utilisateur_id, &role)
            .await
            .expect("rendre le rôle");
        let (c, r) = tokio::join!(
            creer_enseignant(&pool, &ctx, &d),
            acces::retirer_affectation(&pool, &ctx, prof.utilisateur_id, &role)
        );
        assert_eq!(u8::from(c.is_ok()) + u8::from(r.is_ok()), 1, "{c:?} {r:?}");
        let incoherent = compter(
            &pool,
            "SELECT count(*) FROM enseignant e
              WHERE e.actif AND e.deleted_at IS NULL AND e.utilisateur_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM affectation a JOIN role r ON r.id = a.role_id
                                 WHERE a.utilisateur_id = e.utilisateur_id AND r.code = 'enseignant'
                                   AND a.actif AND a.deleted_at IS NULL)",
        )
        .await;
        assert_eq!(incoherent, 0);
        executer(&pool, "UPDATE enseignant SET actif = false").await;
        let _ = acces::retirer_affectation(&pool, &ctx, prof.utilisateur_id, &role).await;
    }
}

/// Deux périodes posées au même instant, chacune correcte seule mais contradictoires
/// ensemble (T1 après T2) : le verrou du calendrier n'en laisse passer qu'une.
#[sqlx::test(migrations = false)]
async fn deux_periodes_simultanees(pool: PgPool) {
    let (ctx, _, primaire) = preparer(&pool).await;
    let t1_tard = periode("T1", date!(2027 - 04 - 01), date!(2027 - 06 - 30));
    let t2_tot = periode("T2", date!(2026 - 10 - 01), date!(2026 - 12 - 20));
    for _ in 0..5 {
        let (a, b) = tokio::join!(
            poser_periode(&pool, &ctx, primaire, &t1_tard),
            poser_periode(&pool, &ctx, primaire, &t2_tot)
        );
        assert_eq!(u8::from(a.is_ok()) + u8::from(b.is_ok()), 1, "{a:?} {b:?}");
        assert_eq!(
            a.err().or(b.err()).expect("refus").code(),
            "PERIODES_DESORDONNEES"
        );
        executer(&pool, "UPDATE calendrier_periode SET deleted_at = now()").await;
    }
}
