//! T7 D1 : la discipline (SERVICES.md « Tranche T7 » ; D112 à D117, D120, D122 ; D-042).
//! Le monde des notes : Bah, Camara, Diallo en CM2 A ; le professeur y enseigne les maths.

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::lecture::appel_du_jour;
use coeur::discipline::incidents::{
    DemandeIncident, Impliquer, classer_incident, signaler_incident,
};
use coeur::discipline::lecture::{incidents, sanctions};
use coeur::discipline::sanctions::{
    DemandeConseil, DemandeSanction, Information, annuler_sanction, informer_tuteur,
    prononcer_sanction, tenir_conseil,
};
use coeur::discipline::{
    DemandeTypeSanction, adopter_types_proposes, declarer_type_sanction, types_de_sanction,
};
use coeur::portail::demandes::{
    Decision, NouvelleDemande, Objet, envoyer_demande, traiter_demande,
};
use coeur::portail::dossier::page;
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use commun::notes::{Monde, code, eleve, preparer};
use commun::{compter, refus};
use domaine::discipline::{EtatSanction, Niveau};
use domaine::enums::{
    DemiJournee, MoyenInformation, NatureSanction, RoleImplication, StatutIncident, TypeAbsence,
};
use domaine::id::{DemandePortailId, InscriptionId, SanctionId, TuteurId};
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

async fn monde(pool: &PgPool) -> Monde {
    let m = preparer(pool).await;
    assert_eq!(
        adopter_types_proposes(pool, &m.ctx).await.expect("types"),
        15
    );
    m
}

fn info(le: OffsetDateTime) -> Information {
    Information {
        le,
        moyen: MoyenInformation::Convocation,
    }
}

fn demande(i: InscriptionId, type_sanction: &str) -> DemandeSanction {
    DemandeSanction {
        inscription: i,
        type_sanction: type_sanction.into(),
        incident: None,
        motif: "Comportement en classe".into(),
        date_decision: Some(date!(2026 - 11 - 02)),
        date_debut: None,
        date_fin: None,
        tuteur_informe: None,
        conseil: None,
    }
}

fn du(mut d: DemandeSanction, debut: Date, fin: Date) -> DemandeSanction {
    d.date_debut = Some(debut);
    d.date_fin = Some(fin);
    d
}

fn bagarre(m: &Monde, impliques: Vec<Impliquer>) -> DemandeIncident {
    DemandeIncident {
        annee: m.annee,
        type_faute: "BAGARRE".into(),
        date: date!(2026 - 11 - 02),
        heure: None,
        lieu: Some("Cour".into()),
        description: "Bah a frappé Camara à la récréation.".into(),
        impliques,
    }
}

fn implique(i: InscriptionId, role: RoleImplication) -> Impliquer {
    Impliquer {
        inscription: i,
        role,
        commentaire: None,
    }
}

fn aujourd_hui() -> Date {
    OffsetDateTime::now_utc().date()
}

async fn version(pool: &PgPool, table: &str, id: Uuid) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT version FROM {table} WHERE id = $1"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .expect("version")
}

/// D113, D115 : les types de l'école ; proposés, jamais imposés ; une nature employée ne
/// change plus.
#[sqlx::test(migrations = false)]
async fn les_types_de_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let r = adopter_types_proposes(&pool, &m.prof).await;
    assert_eq!(r.expect_err("refus").famille(), Famille::Interdit);
    assert_eq!(
        adopter_types_proposes(&pool, &m.ctx).await.expect("types"),
        15
    );
    assert_eq!(
        adopter_types_proposes(&pool, &m.ctx).await.expect("types"),
        0
    );
    let t = types_de_sanction(&pool, &m.ctx).await.expect("types");
    assert_eq!(t.len(), 8);
    let oral = t.iter().find(|t| t.code == "AVERT_ORAL").expect("oral");
    assert!(
        !oral.visible_portail,
        "D120 : l'avertissement oral reste à l'école"
    );
    assert_eq!(
        t.iter().find(|t| t.code == "BLAME").expect("blâme").niveau,
        Niveau::Majeure
    );
    let faux = DemandeTypeSanction {
        code: "RETENUE".into(),
        libelle: "Retenue".into(),
        nature: NatureSanction::Retenue,
        duree_max_jours: Some(2),
        visible_portail: None,
    };
    assert_eq!(
        code(declarer_type_sanction(&pool, &m.ctx, &faux).await),
        "DUREE_INCOHERENTE"
    );
    // Une sanction prononcée fixe la nature de son type.
    prononcer_sanction(&pool, &m.ctx, &demande(m.eleves[0], "AVERT_ECRIT"))
        .await
        .expect("sanction");
    let autre = DemandeTypeSanction {
        code: "AVERT_ECRIT".into(),
        libelle: "Blâme écrit".into(),
        nature: NatureSanction::Blame,
        duree_max_jours: None,
        visible_portail: None,
    };
    assert_eq!(
        code(declarer_type_sanction(&pool, &m.ctx, &autre).await),
        "NATURE_EMPLOYEE"
    );
}

/// D114, D116 : l'incident et ses élèves ; l'enseignant sanctionne (mineur) les élèves de
/// ses classes, seulement un auteur ; il ne voit que ses incidents et les sanctions de ses
/// élèves.
#[sqlx::test(migrations = false)]
async fn incident_et_sanction_mineure(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let ailleurs = eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let mut futur = bagarre(&m, vec![]);
    futur.date = aujourd_hui() + Duration::days(1);
    assert_eq!(
        code(signaler_incident(&pool, &m.prof, &futur).await),
        "INCIDENT_FUTUR"
    );
    let inc = signaler_incident(
        &pool,
        &m.prof,
        &bagarre(
            &m,
            vec![
                implique(bah, RoleImplication::Auteur),
                implique(camara, RoleImplication::Victime),
            ],
        ),
    )
    .await
    .expect("incident");

    let mut retenue = du(
        demande(bah, "RETENUE"),
        date!(2026 - 11 - 07),
        date!(2026 - 11 - 07),
    );
    retenue.incident = Some(inc);
    let s = prononcer_sanction(&pool, &m.prof, &retenue)
        .await
        .expect("retenue");
    assert_eq!(
        (s.niveau, s.etat),
        (Niveau::Mineure, EtatSanction::Executee)
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM incident WHERE id = '{}' AND statut = 'traite'",
                inc.0
            )
        )
        .await,
        1
    );
    // La victime n'est pas sanctionnée pour l'incident (base).
    let mut victime = retenue.clone();
    victime.inscription = camara;
    assert_eq!(
        code(prononcer_sanction(&pool, &m.prof, &victime).await),
        "SANCTION_SANS_AUTEUR"
    );
    // Un élève d'une autre classe, un blâme : pas pour l'enseignant.
    let mut loin = demande(ailleurs, "AVERT_ECRIT");
    loin.motif = "Insolence".into();
    assert_eq!(
        code(prononcer_sanction(&pool, &m.prof, &loin).await),
        "PAS_SA_CLASSE"
    );
    let mut blame = demande(bah, "BLAME");
    blame.tuteur_informe = Some(info(datetime!(2026-11-02 08:00 UTC)));
    assert_eq!(
        prononcer_sanction(&pool, &m.prof, &blame)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    prononcer_sanction(&pool, &m.ctx, &loin)
        .await
        .expect("direction");
    // Ce que voit chacun.
    let mut autre = bagarre(&m, vec![implique(ailleurs, RoleImplication::Auteur)]);
    autre.description = "Dispute en CM2 B.".into();
    signaler_incident(&pool, &m.ctx, &autre)
        .await
        .expect("incident");
    assert_eq!(
        incidents(&pool, &m.ctx, m.annee).await.expect("tous").len(),
        2
    );
    let siens = incidents(&pool, &m.prof, m.annee).await.expect("siens");
    assert_eq!(siens.len(), 1);
    assert_eq!(siens[0].impliques.len(), 2);
    let vues = sanctions(&pool, &m.prof, m.annee, None)
        .await
        .expect("siennes");
    assert_eq!(vues.len(), 1, "seulement les élèves de ses classes");
    assert_eq!(vues[0].inscription, bah);
    assert_eq!(
        sanctions(&pool, &m.ctx, m.annee, None)
            .await
            .expect("toutes")
            .len(),
        2
    );
    // Classer : par qui sanctionne à tout niveau ; version attendue.
    let v = version(&pool, "incident", inc.0).await;
    assert_eq!(
        classer_incident(&pool, &m.prof, inc, v, StatutIncident::ClasseSansSuite)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    assert_eq!(
        code(classer_incident(&pool, &m.ctx, inc, v + 5, StatutIncident::Traite).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    classer_incident(&pool, &m.ctx, inc, v, StatutIncident::Traite)
        .await
        .expect("classer");
}

/// D117 : sanction majeure, tuteur informé avant ; exclusion comptée en jours de cours ;
/// jamais deux exclusions sur un même jour ; annulation motivée, impossible une fois
/// exécutée ; jamais effacée (base).
#[sqlx::test(migrations = false)]
async fn sanctions_majeures_et_annulation(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    let mut blame = demande(bah, "BLAME");
    assert_eq!(
        code(prononcer_sanction(&pool, &m.ctx, &blame).await),
        "TUTEUR_A_INFORMER"
    );
    blame.tuteur_informe = Some(info(datetime!(2026-11-02 08:00 UTC)));
    let b = prononcer_sanction(&pool, &m.ctx, &blame)
        .await
        .expect("blâme");
    assert!(!b.tuteur_a_informer);

    // Vendredi, samedi, dimanche (repos), lundi : trois jours de cours.
    let mut excl = du(
        demande(bah, "EXCL_3J"),
        date!(2026 - 11 - 06),
        date!(2026 - 11 - 09),
    );
    excl.tuteur_informe = Some(info(datetime!(2026-11-05 10:00 UTC)));
    prononcer_sanction(&pool, &m.ctx, &excl)
        .await
        .expect("exclusion");
    let mut longue = du(
        demande(bah, "EXCL_3J"),
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 20),
    );
    longue.tuteur_informe = excl.tuteur_informe.clone();
    assert_eq!(
        code(prononcer_sanction(&pool, &m.ctx, &longue).await),
        "EXCLUSION_TROP_LONGUE"
    );
    let mut double = du(
        demande(bah, "EXCL_3J"),
        date!(2026 - 11 - 09),
        date!(2026 - 11 - 10),
    );
    double.tuteur_informe = excl.tuteur_informe.clone();
    assert_eq!(
        code(prononcer_sanction(&pool, &m.ctx, &double).await),
        "EXCLUSIONS_CHEVAUCHEES"
    );

    // À venir : notée d'abord, le tuteur informé ensuite.
    let demain = aujourd_hui() + Duration::days(1);
    let mut plus_tard = du(demande(bah, "EXCL_3J"), demain, demain);
    plus_tard.date_decision = None;
    let p = prononcer_sanction(&pool, &m.ctx, &plus_tard)
        .await
        .expect("à venir");
    assert!(p.tuteur_a_informer);
    assert_eq!(p.etat, EtatSanction::AVenir);
    let vue = sanctions(&pool, &m.ctx, m.annee, Some(bah))
        .await
        .expect("vue");
    assert!(vue.iter().any(|s| s.id == p.id && s.tuteur_a_informer));
    let v = version(&pool, "sanction", p.id.0).await;
    let v = informer_tuteur(&pool, &m.ctx, p.id, v, &info(OffsetDateTime::now_utc()))
        .await
        .expect("informé");

    // Annuler : motif ; une sanction exécutée ne s'annule plus (hors recours).
    assert_eq!(
        code(annuler_sanction(&pool, &m.ctx, p.id, v, " ").await),
        "MOTIF_REQUIS"
    );
    assert_eq!(
        annuler_sanction(&pool, &m.prof, p.id, v, "Erreur")
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    let va = annuler_sanction(&pool, &m.ctx, p.id, v, "Erreur de date")
        .await
        .expect("annulée");
    assert_eq!(
        code(annuler_sanction(&pool, &m.ctx, p.id, va, "Encore").await),
        "SANCTION_DEJA_ANNULEE"
    );
    let vb = version(&pool, "sanction", b.id.0).await;
    assert_eq!(
        code(annuler_sanction(&pool, &m.ctx, b.id, vb, "Erreur").await),
        "SANCTION_EXECUTEE"
    );
    // La base : jamais effacée, une annulée ne change plus.
    let e = refus(
        &pool,
        &format!(
            "UPDATE sanction SET deleted_at = now() WHERE id = '{}'",
            b.id.0
        ),
    )
    .await;
    assert_eq!(e.code(), "SANCTION_JAMAIS_EFFACEE");
    let e = refus(
        &pool,
        &format!(
            "UPDATE sanction SET motif = 'autre' WHERE id = '{}'",
            p.id.0
        ),
    )
    .await;
    assert_eq!(e.code(), "SANCTION_ANNULEE_FIGEE");
}

async fn appel(pool: &PgPool, m: &Monde, jour: Date, manquants: &[InscriptionId]) -> Vec<String> {
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(jour),
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: manquants
                .iter()
                .map(|i| LigneAppel {
                    inscription: *i,
                    genre: TypeAbsence::Absence,
                    minutes_retard: None,
                    heure_depart: None,
                    commentaire: None,
                })
                .collect(),
        },
    )
    .await
    .expect("appel")
    .refus
    .into_iter()
    .map(|r| r.code.to_owned())
    .collect()
}

async fn absences(pool: &PgPool, i: InscriptionId, jour: Date) -> i64 {
    compter(
        pool,
        &format!(
            "SELECT count(*) FROM absence WHERE inscription_id = '{}' AND date = '{jour}'
               AND deleted_at IS NULL",
            i.0
        ),
    )
    .await
}

fn exclusion(i: InscriptionId, jour: Date) -> DemandeSanction {
    let mut d = du(demande(i, "EXCL_3J"), jour, jour);
    d.date_decision = Some(jour - Duration::days(1));
    d.tuteur_informe = Some(info(datetime!(2026-11-01 08:00 UTC)));
    d
}

/// D122 : l'exclu n'est pas noté absent ; une absence déjà notée est retirée ; l'appel
/// l'affiche « exclu ».
#[sqlx::test(migrations = false)]
async fn l_exclu_n_est_pas_absent(pool: PgPool) {
    let m = monde(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let mardi = date!(2026 - 11 - 10);
    let mercredi = date!(2026 - 11 - 11);
    assert!(appel(&pool, &m, mardi, &[bah]).await.is_empty());
    assert_eq!(absences(&pool, bah, mardi).await, 1);
    let mut d = du(demande(bah, "EXCL_3J"), mardi, mercredi);
    d.date_decision = Some(date!(2026 - 11 - 09));
    d.tuteur_informe = Some(info(datetime!(2026-11-09 16:00 UTC)));
    let s = prononcer_sanction(&pool, &m.ctx, &d)
        .await
        .expect("exclusion");
    assert_eq!(s.absences_retirees, 1);
    assert_eq!(absences(&pool, bah, mardi).await, 0);
    assert_eq!(
        appel(&pool, &m, mercredi, &[bah, camara]).await,
        ["ELEVE_EXCLU"]
    );
    assert_eq!(absences(&pool, bah, mercredi).await, 0);
    assert_eq!(absences(&pool, camara, mercredi).await, 1);
    let jour = appel_du_jour(&pool, &m.ctx, m.cm2a, mercredi)
        .await
        .expect("appel du jour");
    assert_eq!(jour.exclus, [bah]);
}

/// Concurrence : l'appel et l'exclusion du même jour, en même temps (5 tours) : jamais
/// d'absence notée pendant une exclusion.
#[sqlx::test(migrations = false)]
async fn appel_et_exclusion_en_meme_temps(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    for jour in [
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 17),
        date!(2026 - 11 - 18),
        date!(2026 - 11 - 19),
        date!(2026 - 11 - 20),
    ] {
        let d = exclusion(bah, jour);
        let seul = [bah];
        let (a, s) = tokio::join!(
            appel(&pool, &m, jour, &seul),
            prononcer_sanction(&pool, &m.ctx, &d)
        );
        s.expect("exclusion");
        assert!(a.is_empty() || a == ["ELEVE_EXCLU"], "{a:?}");
        assert_eq!(absences(&pool, bah, jour).await, 0, "{jour}");
    }
}

/// D117, D124 : l'exclusion définitive, après un conseil (tuteur convoqué la veille au
/// moins), par le directeur seul ; l'élève part ; annulée avant son jour, il revient.
#[sqlx::test(migrations = false)]
async fn exclusion_definitive(pool: PgPool) {
    let m = monde(&pool).await;
    let diallo = m.eleves[2];
    let conseil = |date: Date, convoque: OffsetDateTime| DemandeConseil {
        inscription: diallo,
        incident: None,
        date,
        membres: "M. Bah (directeur), Mme Sylla (titulaire)".into(),
        tuteur_convoque_le: convoque,
        tuteur_present: true,
        eleve_entendu: true,
        avis: "Violences répétées malgré deux exclusions.".into(),
        sanction_proposee: Some("EXCL_DEF".into()),
    };
    assert_eq!(
        code(
            tenir_conseil(
                &pool,
                &m.ctx,
                &conseil(date!(2026 - 11 - 20), datetime!(2026-11-20 08:00 UTC))
            )
            .await
        ),
        "CONVOCATION_TARDIVE"
    );
    assert_eq!(
        tenir_conseil(
            &pool,
            &m.prof,
            &conseil(date!(2026 - 11 - 20), datetime!(2026-11-18 08:00 UTC))
        )
        .await
        .expect_err("refus")
        .famille(),
        Famille::Interdit
    );
    let c = tenir_conseil(
        &pool,
        &m.ctx,
        &conseil(date!(2026 - 11 - 20), datetime!(2026-11-18 08:00 UTC)),
    )
    .await
    .expect("conseil");
    let mut d = du(
        demande(diallo, "EXCL_DEF"),
        date!(2026 - 11 - 23),
        date!(2026 - 11 - 30),
    );
    d.date_decision = Some(date!(2026 - 11 - 20));
    d.tuteur_informe = Some(info(datetime!(2026-11-20 12:00 UTC)));
    assert_eq!(
        code(prononcer_sanction(&pool, &m.ctx, &d).await),
        "CONSEIL_REQUIS"
    );
    d.conseil = Some(c);
    let s = prononcer_sanction(&pool, &m.ctx, &d)
        .await
        .expect("exclusion");
    assert_eq!(s.niveau, Niveau::Definitive);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE id = '{}' AND statut = 'exclu'
                   AND date_sortie = '2026-11-23'",
                diallo.0
            )
        )
        .await,
        1
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM sanction WHERE id = '{}' AND date_fin = '2026-11-23'",
                s.id.0
            )
        )
        .await,
        1,
        "elle finit le jour où elle commence"
    );
    // Exécutée : seul un recours l'annule ; l'élève parti ne reçoit plus de sanction.
    let v = version(&pool, "sanction", s.id.0).await;
    assert_eq!(
        code(annuler_sanction(&pool, &m.ctx, s.id, v, "Erreur").await),
        "SANCTION_EXECUTEE"
    );
    assert_eq!(
        code(prononcer_sanction(&pool, &m.ctx, &demande(diallo, "AVERT_ECRIT")).await),
        "INSCRIPTION_CLOSE"
    );

    // Une exclusion définitive à venir, annulée : l'élève revient.
    let camara = m.eleves[1];
    let mut cc = conseil(aujourd_hui(), OffsetDateTime::now_utc() - Duration::days(2));
    cc.inscription = camara;
    let c2 = tenir_conseil(&pool, &m.ctx, &cc).await.expect("conseil");
    let dans = aujourd_hui() + Duration::days(3);
    let mut d2 = du(demande(camara, "EXCL_DEF"), dans, dans);
    d2.date_decision = None;
    d2.conseil = Some(c2);
    d2.tuteur_informe = Some(info(OffsetDateTime::now_utc()));
    let s2 = prononcer_sanction(&pool, &m.ctx, &d2)
        .await
        .expect("à venir");
    let v2 = version(&pool, "sanction", s2.id.0).await;
    annuler_sanction(&pool, &m.ctx, s2.id, v2, "Le conseil a été mal convoqué")
        .await
        .expect("annulée");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE id = '{}' AND statut = 'inscrit'
                   AND date_sortie IS NULL",
                camara.0
            )
        )
        .await,
        1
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

fn recours(i: InscriptionId, s: SanctionId) -> NouvelleDemande {
    NouvelleDemande {
        inscription: i,
        objet: Objet::RecoursSanction { sanction: s.0 },
        contenu: "Mon fils n'était pas à l'école ce jour-là.".into(),
        cle: None,
    }
}

/// D120, D117 : la famille voit les sanctions visibles, sans l'incident ni les autres
/// élèves ; un recours par sanction ; refusé, la sanction reste ; accepté, elle est annulée,
/// même exécutée.
#[sqlx::test(migrations = false)]
async fn le_recours_par_le_portail(pool: PgPool) {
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
    let oral = prononcer_sanction(&pool, &m.ctx, &demande(bah, "AVERT_ORAL"))
        .await
        .expect("oral");
    let ecrit = prononcer_sanction(&pool, &m.ctx, &demande(bah, "AVERT_ECRIT"))
        .await
        .expect("écrit");
    let retenue = prononcer_sanction(
        &pool,
        &m.ctx,
        &du(
            demande(bah, "RETENUE"),
            date!(2026 - 11 - 07),
            date!(2026 - 11 - 07),
        ),
    )
    .await
    .expect("retenue");
    let vue = lecture::discipline(&pool, mere, bah, date!(2026 - 11 - 08))
        .await
        .expect("portail");
    assert_eq!(
        vue.sanctions.len(),
        2,
        "l'avertissement oral reste à l'école"
    );
    assert!(vue.sanctions.iter().all(|s| s.sanction != oral.id.0));
    // La page de la famille (D-115) : la nature, le motif, les dates ; jamais l'oral.
    let dites = async |quand: OffsetDateTime| -> Vec<String> {
        let p = page(&pool, mere, bah, "discipline", None, quand)
            .await
            .expect("page");
        p.groupes
            .iter()
            .flat_map(|g| &g.lignes)
            .map(|l| {
                format!(
                    "{} | {} | {} | {}",
                    l.titre,
                    l.detail.as_deref().unwrap_or("-"),
                    l.mot.as_deref().unwrap_or("-"),
                    l.etat.as_deref().unwrap_or("-")
                )
            })
            .collect()
    };
    let nom = |code: &str| format!("SELECT libelle FROM type_sanction WHERE code = '{code}'");
    let (n_retenue, n_ecrit): (String, String) = (
        sqlx::query_scalar(sqlx::AssertSqlSafe(nom("RETENUE")))
            .fetch_one(&pool)
            .await
            .expect("retenue"),
        sqlx::query_scalar(sqlx::AssertSqlSafe(nom("AVERT_ECRIT")))
            .fetch_one(&pool)
            .await
            .expect("écrit"),
    );
    let mut attendu = vec![
        format!("{n_retenue} | Le samedi 07/11/2026 | Comportement en classe | En cours"),
        format!("{n_ecrit} | Décidée le lundi 02/11/2026 | Comportement en classe | -"),
    ];
    let mut lues = dites(datetime!(2026-11-07 09:00 UTC)).await;
    attendu.sort();
    lues.sort();
    assert_eq!(lues, attendu);

    assert_eq!(
        envoyer_demande(&pool, mere, &recours(bah, oral.id))
            .await
            .expect_err("refus")
            .famille(),
        Famille::Introuvable
    );
    let r1 = envoyer_demande(&pool, mere, &recours(bah, ecrit.id))
        .await
        .expect("recours");
    assert_eq!(
        code(envoyer_demande(&pool, mere, &recours(bah, ecrit.id)).await),
        "DEMANDE_DEJA_ENVOYEE"
    );
    let vue = lecture::discipline(&pool, mere, bah, date!(2026 - 11 - 08))
        .await
        .expect("portail");
    let e = vue
        .sanctions
        .iter()
        .find(|s| s.sanction == ecrit.id.0)
        .expect("écrit");
    assert_eq!(e.recours.as_deref(), Some("envoyee"));
    let lues = dites(datetime!(2026-11-07 09:00 UTC)).await;
    assert!(
        lues.contains(&format!(
            "{n_ecrit} | Décidée le lundi 02/11/2026 · Recours envoyé | Comportement en classe | -"
        )),
        "{lues:?}"
    );

    let refuser = Decision {
        accepter: false,
        reponse: Some("Plusieurs témoins l'ont vu.".into()),
        appliquer: false,
        motif: None,
    };
    traiter_demande(&pool, &m.ctx, DemandePortailId(r1.id.0), &refuser)
        .await
        .expect("refusé");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM sanction WHERE id = '{}' AND statut = 'prononcee'",
                ecrit.id.0
            )
        )
        .await,
        1
    );
    assert_eq!(
        code(envoyer_demande(&pool, mere, &recours(bah, ecrit.id)).await),
        "DEMANDE_DEJA_ENVOYEE",
        "un recours par sanction"
    );

    // La retenue est exécutée : le recours accepté l'annule quand même.
    let r2 = envoyer_demande(&pool, mere, &recours(bah, retenue.id))
        .await
        .expect("recours");
    let accepter = Decision {
        accepter: true,
        reponse: Some("Vérifié : il était absent, justifié.".into()),
        appliquer: false,
        motif: None,
    };
    let t = traiter_demande(&pool, &m.ctx, DemandePortailId(r2.id.0), &accepter)
        .await
        .expect("accepté");
    assert!(t.appliquee);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM sanction WHERE id = '{}' AND statut = 'annulee'
                   AND motif_annulation LIKE 'Recours accepté : %'",
                retenue.id.0
            )
        )
        .await,
        1
    );
    let vue = lecture::discipline(&pool, mere, bah, date!(2026 - 11 - 08))
        .await
        .expect("portail");
    assert_eq!(
        vue.sanctions.len(),
        1,
        "une sanction annulée disparaît du portail"
    );
}

/// Concurrence sans passer par l'appel (une absence arrivée par la synchronisation d'une
/// tablette) : l'absence est écrite mais pas encore validée quand l'exclusion est prononcée.
/// L'exclusion attend (verrou partagé du déclencheur), la voit, et la retire.
#[sqlx::test(migrations = false)]
async fn absence_synchronisee_pendant_l_exclusion(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    assert!(
        appel(&pool, &m, date!(2026 - 11 - 23), &[bah])
            .await
            .is_empty()
    );
    let modele: Uuid = sqlx::query_scalar("SELECT id FROM absence WHERE inscription_id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("absence");
    let jour = date!(2026 - 11 - 24);
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query(
        "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id, date,
                              demi_journee, type, statut, signalee_par, modifie_par)
         SELECT $1, ecole_id, annee_scolaire_id, classe_id, inscription_id, $2, demi_journee,
                type, statut, signalee_par, modifie_par
           FROM absence WHERE id = $3",
    )
    .bind(Uuid::now_v7())
    .bind(jour)
    .bind(modele)
    .execute(&mut *tx)
    .await
    .expect("absence en cours");
    let d = exclusion(bah, jour);
    let (p, m2) = (pool.clone(), m.ctx);
    let sanction = tokio::spawn(async move { prononcer_sanction(&p, &m2, &d).await });
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    tx.commit().await.expect("validée");
    let s = sanction.await.expect("tâche").expect("exclusion");
    assert_eq!(s.absences_retirees, 1);
    assert_eq!(absences(&pool, bah, jour).await, 0);
}

/// L'ordre inverse : l'exclusion est écrite mais pas encore validée quand l'absence arrive.
/// Le déclencheur attend (verrou partagé), relit, et refuse l'absence.
#[sqlx::test(migrations = false)]
async fn absence_arrivee_pendant_une_exclusion_non_validee(pool: PgPool) {
    let m = monde(&pool).await;
    let bah = m.eleves[0];
    assert!(
        appel(&pool, &m, date!(2026 - 11 - 23), &[bah])
            .await
            .is_empty()
    );
    let modele_absence: Uuid =
        sqlx::query_scalar("SELECT id FROM absence WHERE inscription_id = $1")
            .bind(bah.0)
            .fetch_one(&pool)
            .await
            .expect("absence");
    let modele = prononcer_sanction(&pool, &m.ctx, &exclusion(bah, date!(2026 - 11 - 25)))
        .await
        .expect("exclusion modèle");
    let jour = date!(2026 - 11 - 26);
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SELECT 1 FROM inscription WHERE id = $1 FOR UPDATE")
        .bind(bah.0)
        .execute(&mut *tx)
        .await
        .expect("verrou");
    sqlx::query(
        "INSERT INTO sanction (id, ecole_id, annee_scolaire_id, inscription_id, type_sanction_id,
                               motif, date_decision, date_debut, date_fin, decidee_par,
                               tuteur_informe_le, moyen_information, modifie_par)
         SELECT $1, ecole_id, annee_scolaire_id, inscription_id, type_sanction_id, motif,
                date_decision, $2, $2, decidee_par, tuteur_informe_le, moyen_information,
                modifie_par
           FROM sanction WHERE id = $3",
    )
    .bind(Uuid::now_v7())
    .bind(jour)
    .bind(modele.id.0)
    .execute(&mut *tx)
    .await
    .expect("exclusion en cours");
    let p = pool.clone();
    let absence = tokio::spawn(async move {
        sqlx::query(
            "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id,
                                  date, demi_journee, type, statut, signalee_par, modifie_par)
             SELECT $1, ecole_id, annee_scolaire_id, classe_id, inscription_id, $2,
                    demi_journee, type, statut, signalee_par, modifie_par
               FROM absence WHERE id = $3",
        )
        .bind(Uuid::now_v7())
        .bind(jour)
        .bind(modele_absence)
        .execute(&p)
        .await
        .map_err(coeur::Erreur::from)
    });
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    tx.commit().await.expect("validée");
    let e = absence.await.expect("tâche").expect_err("refus attendu");
    assert_eq!(e.code(), "ELEVE_EXCLU");
    assert_eq!(absences(&pool, bah, jour).await, 0);
}
