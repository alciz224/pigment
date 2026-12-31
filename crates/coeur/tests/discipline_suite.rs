//! T7 D2 : conduite, seuils, archivage, bulletin, message « sanction » (D118 à D122 ; D-043).
//! Le monde des notes : Bah, Camara, Diallo en CM2 A ; maths (coefficient 4) par le
//! professeur, français (coefficient 2) par un autre ; T1 du 1er octobre au 20 décembre.

mod commun;

use coeur::Famille;
use coeur::discipline::adopter_types_proposes;
use coeur::discipline::conduite::{
    LigneConduite, ReglesDiscipline, feuille_de_conduite, reglages_discipline, regler_discipline,
    saisir_conduite,
};
use coeur::discipline::incidents::{
    DemandeIncident, Impliquer, classer_incident, signaler_incident,
};
use coeur::discipline::lecture::{incidents, sanctions};
use coeur::discipline::sanctions::{DemandeSanction, Information, prononcer_sanction};
use coeur::discipline::seuils::{DemandeSeuil, alertes_discipline, poser_seuil, retirer_seuil};
use coeur::evaluation::bulletins::{BulletinVue, bulletins};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::messages::automatiques::passe_des_messages;
use coeur::messages::reglages::{FicheModele, creer_modele};
use coeur::messages::regles::{ReglageNotification, regler_notification};
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use commun::notes::{Monde, code, evaluation, notee, noter, preparer, statut};
use commun::{cloturer_d_office, compter, executer, membre, refus};
use domaine::annee::Centiemes;
use domaine::enums::{
    Canal, CategorieFaute, DestinatairesRegle, EvaluationPendantExclusion, Evenement,
    MoyenInformation, PorteeSeuil, Regroupement, RoleImplication, StatutIncident, StatutNote,
};
use domaine::id::{InscriptionId, TuteurId};
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

async fn monde(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    adopter_types_proposes(pool, &m.ctx).await.expect("types");
    m
}

async fn version_annee(pool: &PgPool, m: &Monde) -> i64 {
    reglages_discipline(pool, &m.ctx, m.annee)
        .await
        .expect("réglages")
        .version
}

fn regles(active: bool, compte: bool, coefficient: Option<&str>) -> ReglesDiscipline {
    ReglesDiscipline {
        note_conduite_active: active,
        note_conduite_compte_moyenne: compte,
        coefficient_conduite: coefficient.map(str::to_owned),
        evaluation_pendant_exclusion: EvaluationPendantExclusion::Exclue,
        afficher_sanctions_bulletin: false,
    }
}

async fn regler(pool: &PgPool, m: &Monde, r: &ReglesDiscipline) {
    let v = version_annee(pool, m).await;
    regler_discipline(pool, &m.ctx, m.annee, v, r)
        .await
        .expect("réglé");
}

fn conduite(i: InscriptionId, valeur: &str, version: Option<i64>) -> LigneConduite {
    LigneConduite {
        inscription: i,
        valeur: Some(valeur.into()),
        appreciation: Some("Calme et appliqué".into()),
        version,
    }
}

fn info() -> Information {
    Information {
        le: datetime!(2026-11-01 08:00 UTC),
        moyen: MoyenInformation::Convocation,
    }
}

fn sanction(i: InscriptionId, type_sanction: &str, dates: Option<(Date, Date)>) -> DemandeSanction {
    DemandeSanction {
        inscription: i,
        type_sanction: type_sanction.into(),
        incident: None,
        motif: "Comportement en classe".into(),
        date_decision: Some(date!(2026 - 11 - 02)),
        date_debut: dates.map(|d| d.0),
        date_fin: dates.map(|d| d.1),
        tuteur_informe: Some(info()),
        conseil: None,
    }
}

/// Une sanction déjà exécutée ne s'annule plus que par un recours : la base l'annule ici
/// directement, comme le ferait un recours accepté.
async fn annuler_par_la_base(pool: &PgPool, m: &Monde, s: domaine::id::SanctionId) {
    executer(
        pool,
        &format!(
            "UPDATE sanction SET statut = 'annulee', motif_annulation = 'Recours accepté',
                    annulee_par = '{u}', annulee_le = now(), modifie_par = '{u}'
              WHERE id = '{}'",
            s.0,
            u = m.ctx.utilisateur_id.0
        ),
    )
    .await;
}

fn de(liste: &[BulletinVue], i: InscriptionId) -> BulletinVue {
    liste
        .iter()
        .find(|b| b.inscription == i)
        .expect("bulletin")
        .clone()
}

/// D118 : réglages de l'année (cohérence, droit, version, base).
#[sqlx::test(migrations = false)]
async fn les_reglages_de_l_annee(pool: PgPool) {
    let m = monde(&pool).await;
    let v = version_annee(&pool, &m).await;
    for (r, attendu) in [
        (regles(false, true, Some("1")), "CONDUITE_INCOHERENTE"),
        (regles(true, true, None), "COEFFICIENT_REQUIS"),
        (regles(true, false, Some("1")), "CONDUITE_INCOHERENTE"),
        (regles(true, true, Some("abc")), "VALEUR_INVALIDE"),
    ] {
        assert_eq!(
            code(regler_discipline(&pool, &m.ctx, m.annee, v, &r).await),
            attendu
        );
    }
    let bon = regles(true, true, Some("0,5"));
    assert_eq!(
        regler_discipline(&pool, &m.prof, m.annee, v, &bon)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    assert_eq!(
        code(regler_discipline(&pool, &m.ctx, m.annee, v + 3, &bon).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let v2 = regler_discipline(&pool, &m.ctx, m.annee, v, &bon)
        .await
        .expect("réglé");
    assert!(v2 > v);
    let lu = reglages_discipline(&pool, &m.prof, m.annee)
        .await
        .expect("lu");
    assert_eq!(lu.regles.coefficient_conduite.as_deref(), Some("0,5"));
    let e = refus(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET note_conduite_active = false WHERE id = '{}'",
            m.annee.0
        ),
    )
    .await;
    assert_eq!(e.code(), "CONDUITE_INCOHERENTE");
}

/// D118 : saisie par le censeur ou le titulaire seulement ; barème ; version ; retrait ;
/// la feuille rappelle les incidents de la période.
#[sqlx::test(migrations = false)]
async fn la_note_de_conduite(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    assert_eq!(
        code(saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[conduite(bah, "15", None)]).await),
        "CONDUITE_INACTIVE"
    );
    regler(&pool, &m, &regles(true, false, None)).await;
    assert_eq!(
        code(saisir_conduite(&pool, &m.prof, m.cm2a, m.t1, &[conduite(bah, "15", None)]).await),
        "PAS_TITULAIRE"
    );
    executer(
        &pool,
        &format!(
            "UPDATE classe SET titulaire_id = '{}' WHERE id = '{}'",
            m.fiche_prof.0, m.cm2a.0
        ),
    )
    .await;
    let autre = commun::notes::eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let b = saisir_conduite(
        &pool,
        &m.prof,
        m.cm2a,
        m.t1,
        &[
            conduite(bah, "15,5", None),
            conduite(camara, "21", None),
            conduite(autre, "12", None),
            conduite(bah, "14", None),
        ],
    )
    .await
    .expect("saisie");
    assert_eq!(b.enregistrees.len(), 1);
    let codes: Vec<&str> = b.refus.iter().map(|r| r.code).collect();
    assert_eq!(
        codes,
        [
            "NOTE_HORS_BAREME",
            "ELEVE_AUTRE_CLASSE",
            "DEMANDE_EN_DOUBLE"
        ]
    );
    let v = b.enregistrees[0].version;
    // Une seconde saisie sans la version lue est refusée ; avec, elle passe.
    let b = saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[conduite(bah, "16", None)])
        .await
        .expect("saisie");
    assert_eq!(b.refus[0].code, "MODIFIEE_ENTRE_TEMPS");
    let b = saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[conduite(bah, "16", v)])
        .await
        .expect("saisie");
    assert!(b.refus.is_empty());
    // Un incident de la période apparaît sur la feuille, sans calculer la note.
    signaler_incident(
        &pool,
        &m.ctx,
        &DemandeIncident {
            annee: m.annee,
            type_faute: "BAVARDAGE".into(),
            date: date!(2026 - 11 - 04),
            heure: None,
            lieu: None,
            description: "Bavardage pendant la dictée.".into(),
            impliques: vec![Impliquer {
                inscription: camara,
                role: RoleImplication::Auteur,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("incident");
    let f = feuille_de_conduite(&pool, &m.ctx, m.cm2a, m.t1)
        .await
        .expect("feuille");
    let ligne = |i: InscriptionId| f.eleves.iter().find(|e| e.inscription == i).expect("ligne");
    assert_eq!(ligne(bah).valeur, Some(Centiemes::depuis_centiemes(1600)));
    assert_eq!(
        (ligne(camara).valeur, ligne(camara).incidents_periode),
        (None, 1)
    );
    // Retirer : la note disparaît.
    let v = ligne(bah).version;
    let retrait = LigneConduite {
        inscription: bah,
        valeur: None,
        appreciation: None,
        version: v,
    };
    let b = saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[retrait])
        .await
        .expect("retrait");
    assert_eq!(b.enregistrees[0].version, None);
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM note_conduite WHERE deleted_at IS NULL"
        )
        .await,
        0
    );
    // La base : hors barème, conduite inactive.
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO note_conduite (id, ecole_id, annee_scolaire_id, inscription_id,
                                        calendrier_periode_id, valeur, saisie_par, modifie_par)
             SELECT '{}', ecole_id, annee_scolaire_id, id, '{}', 25, '{}', '{}'
               FROM inscription WHERE id = '{}'",
            Uuid::now_v7(),
            m.t1.0,
            m.ctx.utilisateur_id.0,
            m.ctx.utilisateur_id.0,
            bah.0
        ),
    )
    .await;
    assert_eq!(e.code(), "NOTE_HORS_BAREME");
}

/// D118, D120, D122 : le bulletin fige la conduite (hors moyenne, ou ligne « Conduite »
/// comptée), les jours d'exclusion de la période et, si l'école le veut, les sanctions.
#[sqlx::test(migrations = false)]
async fn le_bulletin(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let mut r = regles(true, true, Some("1"));
    r.afficher_sanctions_bulletin = true;
    regler(&pool, &m, &r).await;
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(
        &pool,
        &m.ctx,
        e,
        &[notee(bah, "12"), notee(camara, "16"), notee(diallo, "10")],
    )
    .await;
    saisir_conduite(
        &pool,
        &m.ctx,
        m.cm2a,
        m.t1,
        &[conduite(bah, "18", None), conduite(camara, "16", None)],
    )
    .await
    .expect("conduite");
    // Exclusion du vendredi 6 au lundi 9 novembre : 3 jours de cours ; un blâme, un
    // avertissement oral (invisible : pas sur le bulletin) ; une sanction annulée.
    prononcer_sanction(
        &pool,
        &m.ctx,
        &sanction(
            bah,
            "EXCL_3J",
            Some((date!(2026 - 11 - 06), date!(2026 - 11 - 09))),
        ),
    )
    .await
    .expect("exclusion");
    prononcer_sanction(&pool, &m.ctx, &sanction(bah, "AVERT_ORAL", None))
        .await
        .expect("oral");
    let annulee = prononcer_sanction(&pool, &m.ctx, &sanction(bah, "AVERT_ECRIT", None))
        .await
        .expect("écrit");
    annuler_par_la_base(&pool, &m, annulee.id).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let liste = bulletins(&pool, &m.ctx, m.cm2a, m.t1)
        .await
        .expect("bulletins");
    let b = de(&liste, bah);
    assert_eq!(b.note_conduite, Some(Centiemes::depuis_centiemes(1800)));
    // Maths 12 × 4 + conduite 18 × 1, sur 5 : 13,20.
    assert_eq!(b.moyenne_generale, Some(Centiemes::depuis_centiemes(1320)));
    let ligne = b
        .lignes
        .iter()
        .find(|l| l.conduite)
        .expect("ligne conduite");
    assert_eq!(ligne.matiere, "Conduite");
    assert_eq!(ligne.rang, Some(1));
    assert_eq!(
        ligne.moyenne_classe,
        Some(Centiemes::depuis_centiemes(1700))
    );
    assert_eq!(b.jours_exclusion, 3);
    let s = b.sanctions.as_ref().expect("sanctions affichées");
    assert_eq!(
        s.len(),
        1,
        "seule l'exclusion : oral invisible, écrit annulé"
    );
    // Diallo sans conduite : sa moyenne reste celle des matières, pas de ligne.
    let d = de(&liste, diallo);
    assert_eq!(d.moyenne_generale, Some(Centiemes::depuis_centiemes(1000)));
    assert!(d.lignes.iter().all(|l| !l.conduite));
    assert_eq!(
        (d.jours_exclusion, d.sanctions.as_deref().map(<[_]>::len)),
        (0, Some(0))
    );
    // Figé (base).
    let e = refus(
        &pool,
        &format!(
            "UPDATE bulletin SET jours_exclusion = 0 WHERE id = '{}'",
            b.id.0
        ),
    )
    .await;
    assert_eq!(e.code(), "BULLETIN_FIGE");
    // La période close, la conduite ne change plus.
    assert_eq!(
        code(saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[conduite(diallo, "12", None)]).await),
        "PERIODE_CLOTUREE"
    );
}

/// D118 par défaut : la conduite est affichée, hors de la moyenne, sans ligne ; sans
/// réglage des sanctions, rien n'en paraît.
#[sqlx::test(migrations = false)]
async fn la_conduite_hors_moyenne(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    regler(&pool, &m, &regles(true, false, None)).await;
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &m.ctx, e, &[notee(bah, "12")]).await;
    saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[conduite(bah, "18", None)])
        .await
        .expect("conduite");
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let b = de(
        &bulletins(&pool, &m.ctx, m.cm2a, m.t1)
            .await
            .expect("bulletins"),
        bah,
    );
    assert_eq!(b.note_conduite, Some(Centiemes::depuis_centiemes(1800)));
    assert_eq!(b.moyenne_generale, Some(Centiemes::depuis_centiemes(1200)));
    assert!(b.lignes.iter().all(|l| !l.conduite));
    assert!(b.sanctions.is_none());
}

/// D122 : une évaluation manquée pendant l'exclusion est « absent justifié » si l'école
/// l'exclut de la moyenne ; si elle compte 0, « absent justifié » est refusé.
#[sqlx::test(migrations = false)]
async fn evaluation_pendant_l_exclusion(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    prononcer_sanction(
        &pool,
        &m.ctx,
        &sanction(
            bah,
            "EXCL_3J",
            Some((date!(2026 - 11 - 10), date!(2026 - 11 - 10))),
        ),
    )
    .await
    .expect("exclusion");
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 10)).await;
    let b = coeur::evaluation::notes::saisir_notes(
        &pool,
        &m.ctx,
        e,
        &[
            statut(bah, StatutNote::AbsentJustifie),
            statut(camara, StatutNote::AbsentJustifie),
        ],
    )
    .await
    .expect("saisie");
    assert_eq!(b.enregistrees.len(), 1, "Bah exclu ce jour-là : appuyé");
    assert_eq!(b.refus[0].code, "JUSTIFICATION_INCONNUE");
    let mut r = regles(false, false, None);
    r.evaluation_pendant_exclusion = EvaluationPendantExclusion::Absent;
    regler(&pool, &m, &r).await;
    let e2 = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 10)).await;
    let b = coeur::evaluation::notes::saisir_notes(
        &pool,
        &m.ctx,
        e2,
        &[statut(bah, StatutNote::AbsentJustifie)],
    )
    .await
    .expect("saisie");
    assert_eq!(b.refus[0].code, "JUSTIFICATION_INCONNUE");
    noter(&pool, &m.ctx, e2, &[statut(bah, StatutNote::Absent)]).await;
}

fn incident(m: &Monde, faute: &str, jour: Date, auteur: InscriptionId) -> DemandeIncident {
    DemandeIncident {
        annee: m.annee,
        type_faute: faute.into(),
        date: jour,
        heure: None,
        lieu: None,
        description: "Incident.".into(),
        impliques: vec![Impliquer {
            inscription: auteur,
            role: RoleImplication::Auteur,
            commentaire: None,
        }],
    }
}

/// D119 : seuils par type, catégorie ou toutes fautes, sur la période ou l'année ; alerte
/// sans sanction ; sans suite ne compte pas.
#[sqlx::test(migrations = false)]
async fn les_seuils_d_alerte(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let seuil = |type_faute: Option<&str>, categorie, nombre, portee| DemandeSeuil {
        annee: m.annee,
        type_faute: type_faute.map(str::to_owned),
        categorie,
        nombre,
        portee,
    };
    assert_eq!(
        code(poser_seuil(&pool, &m.ctx, &seuil(None, None, 0, PorteeSeuil::Annee)).await),
        "VALEUR_NON_POSITIVE"
    );
    assert_eq!(
        code(
            poser_seuil(
                &pool,
                &m.ctx,
                &seuil(
                    Some("BAGARRE"),
                    Some(CategorieFaute::Violence),
                    2,
                    PorteeSeuil::Annee
                )
            )
            .await
        ),
        "SEUIL_CIBLE_INCOHERENTE"
    );
    assert_eq!(
        code(
            poser_seuil(
                &pool,
                &m.ctx,
                &seuil(Some("XYZ"), None, 2, PorteeSeuil::Annee)
            )
            .await
        ),
        "TYPE_FAUTE_INCONNU"
    );
    assert_eq!(
        poser_seuil(&pool, &m.prof, &seuil(None, None, 2, PorteeSeuil::Annee))
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    let bagarres = poser_seuil(
        &pool,
        &m.ctx,
        &seuil(Some("BAGARRE"), None, 2, PorteeSeuil::Annee),
    )
    .await
    .expect("seuil");
    poser_seuil(
        &pool,
        &m.ctx,
        &seuil(
            None,
            Some(CategorieFaute::Comportement),
            2,
            PorteeSeuil::Periode,
        ),
    )
    .await
    .expect("seuil");
    assert_eq!(
        code(
            poser_seuil(
                &pool,
                &m.ctx,
                &seuil(Some("BAGARRE"), None, 3, PorteeSeuil::Annee)
            )
            .await
        ),
        "SEUIL_EXISTANT"
    );
    // Bah : deux bagarres (octobre et novembre). Camara : un bavardage en octobre et une
    // insolence classée sans suite en novembre (T1).
    for (faute, jour, qui) in [
        ("BAGARRE", date!(2026 - 10 - 12), bah),
        ("BAGARRE", date!(2026 - 11 - 12), bah),
        ("BAVARDAGE", date!(2026 - 10 - 13), camara),
    ] {
        signaler_incident(&pool, &m.ctx, &incident(&m, faute, jour, qui))
            .await
            .expect("incident");
    }
    let sans_suite = signaler_incident(
        &pool,
        &m.ctx,
        &incident(&m, "INSOLENCE", date!(2026 - 11 - 20), camara),
    )
    .await
    .expect("incident");
    let v: i64 = sqlx::query_scalar("SELECT version FROM incident WHERE id = $1")
        .bind(sans_suite.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    classer_incident(
        &pool,
        &m.ctx,
        sans_suite,
        v,
        StatutIncident::ClasseSansSuite,
    )
    .await
    .expect("classé");
    let le = date!(2026 - 12 - 01);
    let a = alertes_discipline(&pool, &m.ctx, m.annee, Some(le))
        .await
        .expect("alertes");
    assert_eq!(a.len(), 1, "l'insolence sans suite ne compte pas : {a:?}");
    assert_eq!((a[0].inscription, a[0].incidents), (bah, 2));
    assert_eq!(a[0].seuil.fautes, "Bagarre");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM sanction").await,
        0,
        "jamais de sanction"
    );
    signaler_incident(
        &pool,
        &m.ctx,
        &incident(&m, "BAVARDAGE", date!(2026 - 11 - 25), camara),
    )
    .await
    .expect("incident");
    let a = alertes_discipline(&pool, &m.ctx, m.annee, Some(le))
        .await
        .expect("alertes");
    let siennes: Vec<_> = a.iter().filter(|x| x.inscription == camara).collect();
    assert_eq!(siennes.len(), 1);
    assert_eq!(
        (siennes[0].incidents, siennes[0].seuil.fautes.as_str()),
        (2, "Comportement")
    );
    // En T2 : le seuil de la période repart de zéro ; celui de l'année tient toujours.
    let a = alertes_discipline(&pool, &m.ctx, m.annee, Some(date!(2027 - 01 - 20)))
        .await
        .expect("alertes");
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].inscription, bah);
    // Le seuil retiré n'alerte plus.
    retirer_seuil(&pool, &m.ctx, bagarres, 1)
        .await
        .expect("retiré");
    let a = alertes_discipline(&pool, &m.ctx, m.annee, Some(le))
        .await
        .expect("alertes");
    assert!(a.iter().all(|x| x.inscription == camara), "{a:?}");
    assert_eq!(
        alertes_discipline(&pool, &m.prof, m.annee, None)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
}

async fn tuteur_de(pool: &PgPool, i: InscriptionId) -> TuteurId {
    let t: Uuid = sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("tutelle");
    TuteurId(t)
}

/// D121 : après la clôture de l'année suivante, la discipline n'est lue qu'avec la
/// permission des archives (directeur) ; la famille ne la voit plus.
#[sqlx::test(migrations = false)]
async fn l_archivage(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(tuteur_de(&pool, bah).await),
        "Bah",
        "Mariama",
        "622000501",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    signaler_incident(
        &pool,
        &m.ctx,
        &incident(&m, "BAGARRE", date!(2026 - 10 - 12), bah),
    )
    .await
    .expect("incident");
    prononcer_sanction(&pool, &m.ctx, &sanction(bah, "AVERT_ECRIT", None))
        .await
        .expect("sanction");
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    let voir = |ctx| {
        let pool = pool.clone();
        async move { sanctions(&pool, &ctx, m.annee, None).await }
    };
    assert_eq!(voir(censeur).await.expect("lu").len(), 1);
    assert_eq!(
        lecture::discipline(&pool, mere, bah, date!(2026 - 11 - 08))
            .await
            .expect("portail")
            .sanctions
            .len(),
        1
    );
    // L'année suivante, ouverte puis clôturée : rien ne change tant qu'elle est ouverte.
    let suivante = coeur::annee::ouvrir_annee(
        &pool,
        &m.ctx,
        &coeur::annee::DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("suivante");
    cloturer_d_office(&pool, m.annee.0).await;
    assert_eq!(voir(censeur).await.expect("pas encore archivée").len(), 1);
    cloturer_d_office(&pool, suivante.id.0).await;
    assert_eq!(
        voir(censeur).await.expect_err("archivée").famille(),
        Famille::Interdit
    );
    assert_eq!(
        incidents(&pool, &censeur, m.annee)
            .await
            .expect_err("archivée")
            .famille(),
        Famille::Interdit
    );
    assert_eq!(voir(m.ctx).await.expect("directeur").len(), 1);
    assert!(
        lecture::discipline(&pool, mere, bah, date!(2026 - 11 - 08))
            .await
            .expect("portail")
            .sanctions
            .is_empty()
    );
}

/// L'événement « sanction » : une sanction visible est annoncée une fois (type et date,
/// jamais le motif écrit) ; invisible, rien ; annulée, le message se retire.
#[sqlx::test(migrations = false)]
async fn le_message_de_sanction(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let (objet, texte) = Evenement::Sanction.texte_propose();
    let modele = creer_modele(
        &pool,
        &m.ctx,
        &FicheModele {
            nom: "sanction".into(),
            evenement: Some(Evenement::Sanction),
            canal: Canal::Portail,
            objet: Some(objet.into()),
            contenu: texte.into(),
            actif: true,
        },
    )
    .await
    .expect("modèle");
    regler_notification(
        &pool,
        &m.ctx,
        &ReglageNotification {
            annee: m.annee,
            evenement: Evenement::Sanction,
            destinataires: DestinatairesRegle::ContactPrincipal,
            canaux_externes: Vec::new(),
            forme_externe: None,
            regroupement: Regroupement::Immediat,
            heure_envoi: None,
            validite_heures: None,
            actif: true,
            modeles: vec![modele],
        },
    )
    .await
    .expect("règle");
    prononcer_sanction(&pool, &m.ctx, &sanction(bah, "AVERT_ORAL", None))
        .await
        .expect("oral");
    let s = prononcer_sanction(&pool, &m.ctx, &sanction(bah, "AVERT_ECRIT", None))
        .await
        .expect("écrit");
    let maintenant = OffsetDateTime::now_utc();
    let r = passe_des_messages(&pool, maintenant).await.expect("passe");
    assert_eq!(r.crees, 1, "l'avertissement oral n'est pas annoncé");
    let contenu: String = sqlx::query_scalar(
        "SELECT contenu FROM message WHERE origine = 'automatique' AND statut <> 'annule'",
    )
    .fetch_one(&pool)
    .await
    .expect("message");
    assert!(contenu.contains("Avertissement écrit"), "{contenu}");
    assert!(!contenu.contains("Comportement en classe"), "{contenu}");
    assert_eq!(
        passe_des_messages(&pool, maintenant)
            .await
            .expect("passe")
            .crees,
        0
    );
    annuler_par_la_base(&pool, &m, s.id).await;
    let r = passe_des_messages(&pool, maintenant).await.expect("passe");
    assert_eq!((r.crees, r.annules), (0, 1));
}
