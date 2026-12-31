//! B40 (D-099) : l'écran « Règles de conduite ».

mod commun;

use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::discipline::conduite::{LigneConduite, reglages_discipline, saisir_conduite};
use coeur::discipline::incidents::{DemandeIncident, Impliquer, signaler_incident};
use coeur::discipline::lecture::sanctions;
use coeur::discipline::reglages::{
    FicheFaute, FicheSanction, activer_faute, ajouter_faute, ajouter_sanction, modifier_faute,
    modifier_sanction,
};
use coeur::discipline::sanctions::{DemandeSanction, Information, prononcer_sanction};
use coeur::discipline::seuils::{DemandeSeuil, poser_seuil};
use coeur::evaluation::bulletins::bulletins;
use coeur::evaluation::periodes::cloturer_periode;
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::vues::incidents::{DemandeIncidents, ecran_incidents};
use coeur::vues::regles_conduite::{
    self as rc, Cible, EcranRegles, FauteVue, FicheNote, ModeNote, Onglet, SanctionVue, VueRegles,
    ecran_regles,
};
use coeur::vues::sanctions::{DemandeSanctions, ecran_sanctions};
use coeur::{Erreur, Famille};
use commun::notes::{Monde, evaluation, notee, noter, preparer};
use commun::{cloturer_d_office, compter, executer, membre};
use domaine::enums::{
    CategorieFaute, EvaluationPendantExclusion, GraviteFaute, MoyenInformation, NatureSanction,
    PorteeSeuil, RoleImplication,
};
use domaine::id::{AnneeScolaireId, InscriptionId, SanctionId, TuteurId};
use sqlx::PgPool;
use time::Date;
use time::macros::{date, datetime};
use uuid::Uuid;

const JOUR: Date = date!(2026 - 12 - 10);

fn faute(libelle: &str, categorie: CategorieFaute, gravite: GraviteFaute) -> FicheFaute {
    FicheFaute {
        libelle: libelle.into(),
        categorie,
        gravite,
    }
}

fn fiche(libelle: &str, nature: NatureSanction, visible: bool) -> FicheSanction {
    FicheSanction {
        libelle: libelle.into(),
        nature,
        duree_max_jours: None,
        visible,
    }
}

async fn voir(pool: &PgPool, m: &Monde, onglet: Onglet) -> EcranRegles {
    let vue = VueRegles {
        annee: None,
        onglet: Some(onglet),
    };
    ecran_regles(pool, &m.ctx, &vue, JOUR).await.expect("écran")
}

fn f<'a>(v: &'a EcranRegles, nom: &str) -> &'a FauteVue {
    v.fautes.iter().find(|x| x.libelle == nom).expect("faute")
}

fn s<'a>(v: &'a EcranRegles, nom: &str) -> &'a SanctionVue {
    let t = v.sanctions.iter().find(|x| x.libelle == nom);
    t.expect("sanction")
}

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

async fn code_de(pool: &PgPool, table: &str, libelle: &str) -> String {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT code FROM {table} WHERE libelle = $1"
    )))
    .bind(libelle)
    .fetch_one(pool)
    .await
    .expect("code")
}

async fn incident(pool: &PgPool, m: &Monde, libelle: &str, le: Date, auteur: InscriptionId) {
    let d = DemandeIncident {
        annee: m.annee,
        type_faute: code_de(pool, "type_faute", libelle).await,
        date: le,
        heure: None,
        lieu: None,
        description: "Dans la cour".into(),
        impliques: vec![Impliquer {
            inscription: auteur,
            role: RoleImplication::Auteur,
            commentaire: None,
        }],
    };
    signaler_incident(pool, &m.ctx, &d).await.expect("incident");
}

async fn prononcer(pool: &PgPool, m: &Monde, libelle: &str, i: InscriptionId) -> SanctionId {
    let d = DemandeSanction {
        inscription: i,
        type_sanction: code_de(pool, "type_sanction", libelle).await,
        incident: None,
        motif: "Écrit pour l'école".into(),
        date_decision: Some(date!(2026 - 11 - 02)),
        date_debut: None,
        date_fin: None,
        tuteur_informe: Some(Information {
            le: datetime!(2026-11-01 08:00 UTC),
            moyen: MoyenInformation::Convocation,
        }),
        conseil: None,
    };
    prononcer_sanction(pool, &m.ctx, &d)
        .await
        .expect("prononcée")
        .id
}

#[sqlx::test(migrations = false)]
async fn la_liste_proposee_puis_les_siennes(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = voir(&pool, &m, Onglet::Fautes).await;
    assert_eq!(v.resume, "2026-2027");
    assert_eq!(
        v.onglets
            .iter()
            .map(|o| (o.libelle, o.detail.as_str(), o.ton))
            .collect::<Vec<_>>(),
        [
            ("Fautes", "Aucune faute", "attention"),
            ("Sanctions", "Aucune sanction", "attention"),
            ("Prévenir la direction", "Aucune alerte", "bon"),
            ("Note de conduite", "Non utilisée", "bon"),
        ]
    );
    assert!(v.proposes.is_some());

    // La liste des fautes ne prend pas celle des sanctions.
    let v = rc::prendre(&pool, &m.ctx, None, Onglet::Fautes, JOUR)
        .await
        .expect("pris");
    assert_eq!(v.fait.as_deref(), Some("7 fautes dans la liste."));
    assert_eq!((v.fautes.len(), v.sanctions.len()), (7, 0));
    assert!(v.proposes.is_none());
    let v = rc::prendre(&pool, &m.ctx, None, Onglet::Fautes, JOUR)
        .await
        .expect("rien");
    assert_eq!(
        v.fait.as_deref(),
        Some("L'école a déjà sa liste : rien n'a changé.")
    );

    // Une faute par son nom ; le même nom, écrit autrement, est refusé.
    let v = rc::enregistrer_faute(
        &pool,
        &m.ctx,
        None,
        None,
        &faute(
            " Téléphone  en classe ",
            CategorieFaute::Comportement,
            GraviteFaute::Legere,
        ),
        JOUR,
    )
    .await
    .expect("ajoutée");
    let t = f(&v, "Téléphone en classe");
    assert_eq!((t.genre, t.gravite_dite), ("Comportement", "Légère"));
    assert_eq!((&t.notee, &t.a_savoir), (&None, &None));
    assert_eq!(
        code(
            ajouter_faute(
                &pool,
                &m.ctx,
                &faute(
                    "telephone EN classe",
                    CategorieFaute::Autre,
                    GraviteFaute::Grave
                )
            )
            .await
        ),
        "FAUTE_MEME_NOM"
    );

    // Notée : une modification prévient que les incidents suivent.
    incident(
        &pool,
        &m,
        "Téléphone en classe",
        date!(2026 - 11 - 03),
        m.eleves[0],
    )
    .await;
    let v = voir(&pool, &m, Onglet::Fautes).await;
    let t = f(&v, "Téléphone en classe");
    assert_eq!(t.notee.as_deref(), Some("notée 1 fois cette année"));
    assert!(
        t.a_savoir
            .as_deref()
            .is_some_and(|x| x.contains("nouvelle gravité"))
    );
    assert!(t.retirer.contains("restent"));

    // Deux postes : la version d'avant est refusée, sans rien changer.
    let (id, version) = (t.faute, t.version);
    let grave = faute(
        "Téléphone",
        CategorieFaute::Comportement,
        GraviteFaute::Grave,
    );
    modifier_faute(&pool, &m.ctx, id, version, &grave)
        .await
        .expect("modifiée");
    let autre = faute("Portable", CategorieFaute::Autre, GraviteFaute::Legere);
    assert_eq!(
        code(modifier_faute(&pool, &m.ctx, id, version, &autre).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(activer_faute(&pool, &m.ctx, id, version, false).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let v = voir(&pool, &m, Onglet::Fautes).await;
    assert_eq!(f(&v, "Téléphone").gravite, GraviteFaute::Grave);
    // Renommer vers un nom pris.
    let bagarre = faute("Bagarre", CategorieFaute::Autre, GraviteFaute::Legere);
    assert_eq!(
        code(modifier_faute(&pool, &m.ctx, id, version + 1, &bagarre).await),
        "FAUTE_MEME_NOM"
    );

    // Retirée, puis déclarée de nouveau : c'est la même, avec ses incidents.
    let v = rc::activer_faute(&pool, &m.ctx, None, id, version + 1, false, JOUR)
        .await
        .expect("retirée");
    assert_eq!(v.fautes_retirees.len(), 1);
    let remise = ajouter_faute(&pool, &m.ctx, &grave).await.expect("remise");
    assert!(remise.remis);
    assert_eq!(remise.id, id);

    // Tout retiré : la liste proposée revient sous les noms de l'école, sans doublon.
    executer(
        &pool,
        "UPDATE type_faute SET libelle = 'Bagarre dans la cour' WHERE code = 'BAGARRE'",
    )
    .await;
    executer(&pool, "UPDATE type_faute SET actif = false").await;
    let v = voir(&pool, &m, Onglet::Fautes).await;
    assert!(v.proposes.is_some());
    let v = rc::prendre(&pool, &m.ctx, None, Onglet::Fautes, JOUR)
        .await
        .expect("repris");
    assert_eq!(v.fautes.len(), 7);
    assert_eq!(v.fautes_retirees.len(), 1, "Téléphone n'est pas proposé");
    f(&v, "Bagarre dans la cour");
    assert_eq!(compter(&pool, "SELECT count(*) FROM type_faute").await, 8);
}

#[sqlx::test(migrations = false)]
async fn les_sanctions_et_ce_que_voit_la_famille(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let v = rc::prendre(&pool, &m.ctx, None, Onglet::Sanctions, JOUR)
        .await
        .expect("pris");
    assert_eq!((v.fautes.len(), v.sanctions.len()), (0, 8));
    let oral = s(&v, "Avertissement oral");
    assert_eq!((oral.niveau, oral.visible), ("Mineure", false));
    assert_eq!(oral.detail, "", "le nom dit déjà tout");
    let trois = s(&v, "Exclusion de 3 jours");
    assert_eq!(
        trois.detail,
        "Exclusion temporaire · 3 jours de cours au plus"
    );
    // D116 : qui prononce, par niveau, lu dans les droits.
    let par = |n: NatureSanction| {
        let x = v.natures.iter().find(|x| x.nature == n).expect("nature");
        x.aide.clone()
    };
    assert!(
        par(NatureSanction::ExclusionDefinitive).ends_with("Prononcée par : directeur."),
        "{}",
        par(NatureSanction::ExclusionDefinitive)
    );
    assert!(
        par(NatureSanction::Blame).contains("censeur"),
        "{}",
        par(NatureSanction::Blame)
    );

    // La durée : seulement pour une exclusion temporaire, et raisonnable.
    let mut x = fiche("Une journée", NatureSanction::ExclusionTemporaire, true);
    for n in [0, 101, 70_000] {
        x.duree_max_jours = Some(n);
        assert_eq!(
            code(ajouter_sanction(&pool, &m.ctx, &x).await),
            "DUREE_INCOHERENTE"
        );
    }
    x.nature = NatureSanction::Retenue;
    let v = rc::enregistrer_sanction(&pool, &m.ctx, None, None, &x, JOUR)
        .await
        .expect("la durée est oubliée");
    assert_eq!(s(&v, "Une journée").duree, None);
    assert_eq!(
        code(
            ajouter_sanction(
                &pool,
                &m.ctx,
                &fiche("BLAME", NatureSanction::Retenue, true)
            )
            .await
        ),
        "SANCTION_MEME_NOM"
    );

    // Prononcées : un avertissement oral (à l'école), un écrit (vu par la famille).
    let interne = prononcer(&pool, &m, "Avertissement oral", bah).await;
    let connue = prononcer(&pool, &m, "Avertissement écrit", bah).await;
    let tuteur: Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(bah.0)
            .fetch_one(&pool)
            .await
            .expect("tuteur");
    let mere = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(TuteurId(tuteur)),
        "Bah",
        "Mariama",
        "622000501",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let famille = || async {
        let d = lecture::discipline(&pool, mere, bah, date!(2026 - 11 - 08))
            .await
            .expect("portail");
        let mut v: Vec<Uuid> = d.sanctions.iter().map(|x| x.sanction).collect();
        v.sort();
        v
    };
    assert_eq!(famille().await, [connue.0]);

    // L'école inverse les deux règles : ce qui est prononcé ne bouge pas.
    let v = voir(&pool, &m, Onglet::Sanctions).await;
    let (o, e) = (s(&v, "Avertissement oral"), s(&v, "Avertissement écrit"));
    assert!(o.nature_figee.is_some() && o.a_savoir.is_some());
    modifier_sanction(
        &pool,
        &m.ctx,
        o.sanction,
        o.version,
        &fiche("Avertissement oral", o.nature, true),
    )
    .await
    .expect("montré désormais");
    modifier_sanction(
        &pool,
        &m.ctx,
        e.sanction,
        e.version,
        &fiche("Avertissement écrit", e.nature, false),
    )
    .await
    .expect("caché désormais");
    assert_eq!(famille().await, [connue.0], "le passé ne change pas");
    let nouvelle = prononcer(&pool, &m, "Avertissement oral", bah).await;
    let mut attendu = vec![connue.0, nouvelle.0];
    attendu.sort();
    assert_eq!(famille().await, attendu);
    let lues = sanctions(&pool, &m.ctx, m.annee, None).await.expect("lues");
    let vue = |id| lues.iter().find(|x| x.id == id).expect("sanction").visible;
    assert_eq!(
        (vue(interne), vue(connue), vue(nouvelle)),
        (false, true, true)
    );
    // Même écrite directement, la visibilité d'une sanction prononcée ne change pas.
    executer(&pool, "UPDATE sanction SET visible_famille = true").await;
    assert_eq!(famille().await, attendu);

    // Le bulletin suit la même règle.
    let v = voir(&pool, &m, Onglet::Note).await;
    let n = v.note.expect("note");
    let r = FicheNote {
        mode: ModeNote::Aucune,
        coefficient: String::new(),
        exclusion: EvaluationPendantExclusion::Exclue,
        sanctions_bulletin: true,
    };
    rc::regler_note(&pool, &m.ctx, m.annee, n.version, &r, JOUR)
        .await
        .expect("réglé");
    for a in [m.maths, m.francais] {
        let e = evaluation(&pool, &m.ctx, a, "COMPO", date!(2026 - 11 - 20)).await;
        let lignes: Vec<_> = m.eleves.iter().map(|i| notee(*i, "12")).collect();
        noter(&pool, &m.ctx, e, &lignes).await;
    }
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôturée");
    let b = bulletins(&pool, &m.ctx, m.cm2a, m.t1).await.expect("lus");
    let sien = b.iter().find(|x| x.inscription == bah).expect("bulletin");
    let sur = serde_json::to_value(&sien.sanctions).expect("json");
    // Lesquelles, pas seulement combien : l'ancienne règle en donnerait deux aussi.
    let mut noms: Vec<_> = sur
        .as_array()
        .expect("liste")
        .iter()
        .map(|x| x["type_sanction"].as_str().expect("nom"))
        .collect();
    noms.sort_unstable();
    assert_eq!(noms, ["Avertissement oral", "Avertissement écrit"], "{sur}");

    // La nature d'une sanction prononcée est figée ; le nom, non.
    let v = voir(&pool, &m, Onglet::Sanctions).await;
    let o = s(&v, "Avertissement oral");
    assert_eq!(
        code(
            modifier_sanction(
                &pool,
                &m.ctx,
                o.sanction,
                o.version,
                &fiche("Rappel", NatureSanction::Blame, true)
            )
            .await
        ),
        "NATURE_EMPLOYEE"
    );
    let v = rc::activer_sanction(&pool, &m.ctx, None, o.sanction, o.version, false, JOUR)
        .await
        .expect("retirée");
    assert_eq!(v.sanctions_retirees.len(), 1);
    // Le même nom pour autre chose : refusé, la retirée garde son histoire.
    assert_eq!(
        code(
            ajouter_sanction(
                &pool,
                &m.ctx,
                &fiche("Avertissement oral", NatureSanction::Blame, true)
            )
            .await
        ),
        "NATURE_EMPLOYEE"
    );
    let r = ajouter_sanction(
        &pool,
        &m.ctx,
        &fiche(
            "Avertissement oral",
            NatureSanction::AvertissementOral,
            false,
        ),
    )
    .await
    .expect("remise");
    assert!(r.remis && r.id == o.sanction);
}

#[sqlx::test(migrations = false)]
async fn prevenir_la_direction(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = rc::prendre(&pool, &m.ctx, None, Onglet::Fautes, JOUR)
        .await
        .expect("pris");
    let bagarre = f(&v, "Bagarre").faute;
    assert_eq!(v.cibles[0].cibles[0].libelle, "Toutes les fautes");
    assert_eq!(v.cibles[1].cibles.len(), 7);
    let v = voir(&pool, &m, Onglet::Alertes).await;
    assert!(v.sans_alerte.is_some() && v.principe.is_some());

    let precise = Cible {
        faute: Some(bagarre),
        categorie: None,
    };
    let poser = |cible: Cible, n: i64, p| {
        let (pool, ctx, annee) = (pool.clone(), m.ctx, m.annee);
        async move { rc::ajouter_alerte(&pool, &ctx, annee, &cible, n, p, JOUR).await }
    };
    for n in [0, 101, 70_000, -1] {
        assert_eq!(
            code(poser(precise.clone(), n, PorteeSeuil::Annee).await),
            "NOMBRE_HORS_LIMITES"
        );
    }
    poser(precise.clone(), 2, PorteeSeuil::Periode)
        .await
        .expect("posée");
    assert_eq!(
        code(poser(precise.clone(), 3, PorteeSeuil::Periode).await),
        "SEUIL_EXISTANT"
    );
    for jour in [date!(2026 - 11 - 03), date!(2026 - 11 - 05)] {
        incident(&pool, &m, "Bagarre", jour, m.eleves[1]).await;
    }
    let v = poser(Cible::default(), 1, PorteeSeuil::Annee)
        .await
        .expect("posée");
    assert_eq!(
        v.alertes
            .iter()
            .map(|a| (
                a.fautes.as_str(),
                a.detail.as_str(),
                a.aujourdhui.as_deref()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "Toutes les fautes",
                "Dès la 1re fois dans l'année",
                Some("1 élève y est aujourd'hui")
            ),
            (
                "Bagarre",
                "Dès la 2e fois dans la période",
                Some("1 élève y est aujourd'hui")
            ),
        ]
    );
    // Deux seuils atteints : l'élève n'a qu'une ligne, dans « Sanctions » comme « Incidents »
    // (E-156 : en double, l'écran des sanctions ne s'ouvrait plus).
    let x = ecran_sanctions(&pool, &m.ctx, &DemandeSanctions::default(), JOUR)
        .await
        .expect("lu");
    assert_eq!(x.alertes.len(), 1, "{:?}", x.alertes);
    assert!(
        x.alertes[0].texte.contains(
            "2 incidents · seuil de 1 atteint (toutes les fautes) ; 2 incidents · seuil de 2 \
             atteint (bagarre). Une alerte"
        ),
        "{}",
        x.alertes[0].texte
    );
    assert_eq!(x.alertes_suite, None);
    let y = ecran_incidents(&pool, &m.ctx, &DemandeIncidents::default(), JOUR)
        .await
        .expect("lu");
    assert_eq!(y.alertes, x.alertes);
    // Aucune sanction n'est née de l'alerte (D112, D119).
    assert_eq!(compter(&pool, "SELECT count(*) FROM sanction").await, 0);

    // Changer, puis la version d'avant est refusée.
    let a = v.alertes[1].clone();
    let v = rc::changer_alerte(
        &pool,
        &m.ctx,
        m.annee,
        a.alerte,
        a.version,
        3,
        PorteeSeuil::Periode,
        JOUR,
    )
    .await
    .expect("changée");
    assert_eq!(
        v.alertes[1].aujourdhui.as_deref(),
        Some("Aucun élève aujourd'hui")
    );
    assert_eq!(
        code(
            rc::changer_alerte(
                &pool,
                &m.ctx,
                m.annee,
                a.alerte,
                a.version,
                9,
                PorteeSeuil::Annee,
                JOUR
            )
            .await
        ),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(rc::retirer_alerte(&pool, &m.ctx, m.annee, a.alerte, a.version, JOUR).await),
        "MODIFIEE_ENTRE_TEMPS"
    );

    // Une faute retirée : l'alerte le dit, une nouvelle est refusée.
    let v = voir(&pool, &m, Onglet::Fautes).await;
    let b = f(&v, "Bagarre");
    assert!(b.retirer.contains("alerte"), "{}", b.retirer);
    activer_faute(&pool, &m.ctx, bagarre, b.version, false)
        .await
        .expect("retirée");
    let v = voir(&pool, &m, Onglet::Alertes).await;
    assert!(v.alertes[1].a_savoir.is_some() && v.alertes[0].a_savoir.is_none());
    assert_eq!(
        code(poser(precise, 5, PorteeSeuil::Annee).await),
        "TYPE_FAUTE_INCONNU"
    );
    let v = rc::retirer_alerte(&pool, &m.ctx, m.annee, a.alerte, a.version + 1, JOUR)
        .await
        .expect("retirée");
    assert_eq!(v.alertes.len(), 1);

    // Hors de l'année, aucun compte d'élèves : on ne dit pas « aucun ».
    let vue = VueRegles {
        annee: None,
        onglet: Some(Onglet::Alertes),
    };
    let v = ecran_regles(&pool, &m.ctx, &vue, date!(2026 - 09 - 01))
        .await
        .expect("avant la rentrée");
    assert_eq!(v.alertes[0].aujourdhui, None);
}

fn note(mode: ModeNote, coefficient: &str) -> FicheNote {
    FicheNote {
        mode,
        coefficient: coefficient.into(),
        exclusion: EvaluationPendantExclusion::Absent,
        sanctions_bulletin: true,
    }
}

async fn suivante(pool: &PgPool, ctx: &Contexte) -> coeur::annee::AnneeOuverte {
    let d = DemandeAnnee {
        annee: "2027-2028".into(),
        date_debut: date!(2027 - 10 - 01),
        date_fin: date!(2028 - 06 - 30),
    };
    ouvrir_annee(pool, ctx, &d).await.expect("suivante")
}

#[sqlx::test(migrations = false)]
async fn la_note_de_conduite_et_l_annee_suivante(pool: PgPool) {
    let m = preparer(&pool).await;
    let v = voir(&pool, &m, Onglet::Note).await;
    let n = v.note.expect("note");
    assert_eq!((n.mode, n.coefficient.as_str()), (ModeNote::Aucune, "1"));
    assert_eq!((&n.a_savoir, &n.si_aucune), (&None, &None));

    let regler = |f: FicheNote, version| {
        let (pool, ctx, annee) = (pool.clone(), m.ctx, m.annee);
        async move { rc::regler_note(&pool, &ctx, annee, version, &f, JOUR).await }
    };
    for mauvais in ["", "0", "deux", "-1", "1000"] {
        assert_eq!(
            code(regler(note(ModeNote::Comptee, mauvais), n.version).await),
            "VALEUR_INVALIDE",
            "{mauvais}"
        );
    }
    let v = regler(note(ModeNote::Comptee, "0,5"), n.version)
        .await
        .expect("comptée");
    assert_eq!(v.onglets[3].detail, "Coefficient 0,5");
    let n = v.note.expect("note");
    assert!(n.sanctions_bulletin && n.exclusion == EvaluationPendantExclusion::Absent);
    assert_eq!(
        code(regler(note(ModeNote::Aucune, ""), n.version - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Des notes saisies : l'écran prévient avant de les cacher ; rien ne s'efface.
    let l = LigneConduite {
        inscription: m.eleves[0],
        valeur: Some("15".into()),
        appreciation: None,
        version: None,
    };
    let r = saisir_conduite(&pool, &m.ctx, m.cm2a, m.t1, &[l]).await;
    r.expect("saisie");
    let v = voir(&pool, &m, Onglet::Note).await;
    let n = v.note.expect("note");
    assert!(n.si_aucune.as_deref().is_some_and(|x| x.starts_with("1 ")));

    // Deux alertes, dont une sur une faute retirée ensuite.
    rc::prendre(&pool, &m.ctx, None, Onglet::Fautes, JOUR)
        .await
        .expect("fautes");
    let seuil = |type_faute: Option<&str>, categorie, nombre| DemandeSeuil {
        annee: m.annee,
        type_faute: type_faute.map(str::to_owned),
        categorie,
        nombre,
        portee: PorteeSeuil::Annee,
    };
    for d in [
        seuil(Some("BAGARRE"), None, 2),
        seuil(Some("INSOLENCE"), None, 4),
        seuil(None, Some(CategorieFaute::Retard), 5),
    ] {
        poser_seuil(&pool, &m.ctx, &d).await.expect("seuil");
    }
    executer(
        &pool,
        "UPDATE type_faute SET actif = false WHERE code = 'INSOLENCE'",
    )
    .await;

    // L'année suivante reprend tout, sauf l'alerte de la faute retirée.
    let apres = suivante(&pool, &m.ctx).await;
    assert_eq!(apres.alertes_reconduites, 2);
    let r = reglages_discipline(&pool, &m.ctx, apres.id)
        .await
        .expect("réglages")
        .regles;
    assert!(r.note_conduite_active && r.note_conduite_compte_moyenne);
    assert_eq!(r.coefficient_conduite.as_deref(), Some("0,5"));
    assert_eq!(
        (
            r.evaluation_pendant_exclusion,
            r.afficher_sanctions_bulletin
        ),
        (EvaluationPendantExclusion::Absent, true)
    );
    let vue = |annee, onglet| VueRegles {
        annee: Some(annee),
        onglet: Some(onglet),
    };
    let v = ecran_regles(&pool, &m.ctx, &vue(apres.id, Onglet::Alertes), JOUR)
        .await
        .expect("suivante");
    assert_eq!(v.annees.len(), 2);
    let vues: Vec<_> = v.alertes.iter().map(|a| a.fautes.as_str()).collect();
    assert_eq!(vues, ["Retards", "Bagarre"]);

    // Changer l'une ne touche pas l'autre ; close, elle se lit seulement.
    let n = v.note.expect("note");
    rc::regler_note(
        &pool,
        &m.ctx,
        apres.id,
        n.version,
        &note(ModeNote::Aucune, "3"),
        JOUR,
    )
    .await
    .expect("désactivée");
    let v = voir(&pool, &m, Onglet::Note).await;
    let ici = v.note.expect("note");
    assert_eq!(ici.mode, ModeNote::Comptee);
    let alerte = v.alertes[0].clone();
    cloturer_d_office(&pool, m.annee.0).await;
    let v = ecran_regles(&pool, &m.ctx, &vue(m.annee, Onglet::Note), JOUR)
        .await
        .expect("close");
    assert!(v.ferme.is_some() && !v.peut_regler);
    let ici = v.note.expect("note").version;
    assert_eq!(
        code(regler(note(ModeNote::Aucune, ""), ici).await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        code(rc::retirer_alerte(&pool, &m.ctx, m.annee, alerte.alerte, alerte.version, JOUR).await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        code(
            rc::ajouter_alerte(
                &pool,
                &m.ctx,
                m.annee,
                &Cible::default(),
                1,
                PorteeSeuil::Annee,
                JOUR
            )
            .await
        ),
        "ANNEE_CLOTUREE"
    );
}

#[sqlx::test(migrations = false)]
async fn sans_annee_et_sans_droit(pool: PgPool) {
    let ctx = commun::installer(&pool).await;
    let v = ecran_regles(&pool, &ctx, &VueRegles::default(), JOUR)
        .await
        .expect("sans année");
    assert_eq!(v.resume, "Aucune année ouverte");
    assert!(v.sans_annee.is_some() && !v.peut_regler && v.note.is_none());
    // Les fautes et les sanctions n'attendent pas l'année.
    let v = rc::prendre(&pool, &ctx, None, Onglet::Sanctions, JOUR)
        .await
        .expect("pris");
    assert_eq!(v.sanctions.len(), 8);
    let inconnue = VueRegles {
        annee: Some(AnneeScolaireId(Uuid::now_v7())),
        onglet: None,
    };
    assert_eq!(
        ecran_regles(&pool, &ctx, &inconnue, JOUR)
            .await
            .expect_err("inconnue")
            .famille(),
        Famille::Introuvable
    );

    let censeur = membre(&pool, &ctx, "622000333", "censeur").await;
    let avant = compter(&pool, "SELECT count(*) FROM type_faute").await;
    let r = ajouter_faute(
        &pool,
        &censeur,
        &faute("X", CategorieFaute::Autre, GraviteFaute::Legere),
    )
    .await;
    let peut = r.is_ok();
    let ecran = ecran_regles(&pool, &censeur, &VueRegles::default(), JOUR).await;
    assert_eq!(peut, ecran.is_ok(), "lire et régler : la même permission");
    let prof = membre(&pool, &ctx, "622000334", "enseignant").await;
    assert_eq!(
        ecran_regles(&pool, &prof, &VueRegles::default(), JOUR)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    let blame = fiche("Y", NatureSanction::Blame, true);
    assert_eq!(
        ajouter_sanction(&pool, &prof, &blame)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    let apres = compter(&pool, "SELECT count(*) FROM type_faute").await;
    assert_eq!(apres, avant + i64::from(peut));
}

#[sqlx::test(migrations = false)]
async fn deux_postes_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    for k in 0..4 {
        let x = faute(
            &format!("Faute {k}"),
            CategorieFaute::Autre,
            GraviteFaute::Legere,
        );
        let (a, b) = tokio::join!(
            ajouter_faute(&pool, &m.ctx, &x),
            ajouter_faute(&pool, &m.ctx, &x)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let y = fiche(&format!("Sanction {k}"), NatureSanction::Retenue, true);
        let (a, b) = tokio::join!(
            ajouter_sanction(&pool, &m.ctx, &y),
            ajouter_sanction(&pool, &m.ctx, &y)
        );
        assert_ne!(a.is_ok(), b.is_ok());
    }
    // Un autre poste n'a pas fini : le suivant attend son tour (E-151).
    let attente = std::time::Duration::from_millis(400);
    for cle in ["types_faute", "types_sanction"] {
        let mut autre = pool.begin().await.expect("tx");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($2 || ':' || $1::text, 0))")
            .bind(m.ctx.ecole_id.0)
            .bind(cle)
            .execute(&mut *autre)
            .await
            .expect("verrou");
        let fini = if cle == "types_faute" {
            let x = faute("Badge", CategorieFaute::Autre, GraviteFaute::Legere);
            tokio::time::timeout(attente, ajouter_faute(&pool, &m.ctx, &x))
                .await
                .is_ok()
        } else {
            let y = fiche("Badge", NatureSanction::Retenue, true);
            tokio::time::timeout(attente, ajouter_sanction(&pool, &m.ctx, &y))
                .await
                .is_ok()
        };
        assert!(!fini, "{cle}");
        autre.rollback().await.expect("fin");
    }
    // On change ce que voit la famille pendant qu'un autre poste prononce : il attend la règle.
    let y = fiche("Rappel", NatureSanction::AvertissementOral, false);
    ajouter_sanction(&pool, &m.ctx, &y).await.expect("ajoutée");
    let mut autre = pool.begin().await.expect("tx");
    sqlx::query("UPDATE type_sanction SET visible_portail = true WHERE libelle = 'Rappel'")
        .execute(&mut *autre)
        .await
        .expect("en cours");
    let (id, ()) = tokio::join!(prononcer(&pool, &m, "Rappel", m.eleves[0]), async {
        tokio::time::sleep(attente).await;
        autre.commit().await.expect("fini");
    });
    let vue: bool = sqlx::query_scalar("SELECT visible_famille FROM sanction WHERE id = $1")
        .bind(id.0)
        .fetch_one(&pool)
        .await
        .expect("sanction");
    assert!(vue, "la règle au moment où elle est prononcée");
}
