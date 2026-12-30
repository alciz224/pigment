//! « Fiches en double » (B51, D-112) : réunir deux fiches qui ont déjà vécu — des frais, des
//! notes, des absences, des sanctions, un compte — sans rien perdre ni compter deux fois.

mod commun;

use coeur::Famille;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::evaluation::lecture::moyennes_provisoires;
use coeur::evaluation::periodes::cloturer_periode;
use coeur::examens::nationaux::{ContenuReleve, DemandeReleves, LigneReleve, enregistrer_releves};
use coeur::finances::caisse::{DemandePaiement, Encaisse, annuler_paiement, encaisser};
use coeur::finances::compte::compte;
use coeur::finances::eleves::{
    DemandeReduction, DemandeTypeReduction, accorder_reduction, declarer_type_reduction,
    rattraper_frais,
};
use coeur::finances::impayes::{DemandeDerogation, accorder_derogation};
use coeur::finances::{DemandeTarif, DemandeTypeFrais, declarer_type_frais, poser_tarif};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::doublons::{
    DemandeFusion, ecarter_doublon, fusionner_eleves, rechercher_doublons,
};
use coeur::scolarite::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, Inscrit, inscrire, modifier_eleve,
};
use coeur::scolarite::fusion::{DemandeReunion, essayer_reunion, reunir_fiches};
use coeur::scolarite::lecture::rechercher_eleves;
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use coeur::vues::doublons::comparer_fiches;
use commun::notes::{Monde, code, evaluation, notee, noter, ouvrir_la_caisse, preparer as monde};
use commun::{cloturer_d_office, compter, decider_d_office, executer, membre};
use domaine::doublons::Choix;
use domaine::enums::{
    CategorieFrais, Consequence, DemiJournee, LienTutelle, ModeReduction, Sexe, TypeAbsence,
};
use domaine::finances::Ligne;
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 12 - 10);

fn etat_civil(nom: &str, naissance: Option<Date>) -> EtatCivil {
    EtatCivil {
        nom: nom.into(),
        prenom: "Fanta".into(),
        sexe: Sexe::Feminin,
        date_naissance: naissance,
        lieu_naissance: Some("Labé".into()),
        nom_pere: None,
        nom_mere: None,
    }
}

fn demande(annee: AnneeScolaireId, eleve: EleveAInscrire) -> DemandeInscription {
    DemandeInscription {
        annee,
        eleve,
        niveau: "CM2".into(),
        serie: None,
        date_entree: None,
        redoublant: false,
    }
}

async fn nouvelle(pool: &PgPool, m: &Monde, nom: &str, naissance: Option<Date>) -> Inscrit {
    let d = demande(m.annee, EleveAInscrire::Nouveau(etat_civil(nom, naissance)));
    inscrire(pool, &m.ctx, &d).await.expect("inscrire")
}

async fn fanta(pool: &PgPool, m: &Monde) -> Inscrit {
    nouvelle(pool, m, "Sylla", Some(date!(2015 - 03 - 02))).await
}

/// En classe, avec sa mère comme contact : la même personne, saisie de nouveau à chaque fiche.
async fn placer(pool: &PgPool, m: &Monde, i: &Inscrit, c: ClasseId) {
    let t = creer_tuteur(
        pool,
        &m.ctx,
        &FicheTuteur {
            nom: "Sylla".into(),
            prenom: "Mariama".into(),
            telephone: Some("622 00 08 00".into()),
            profession: None,
        },
    )
    .await
    .expect("tuteur");
    rattacher_tuteur(
        pool,
        &m.ctx,
        &DemandeTutelle {
            inscription: i.inscription,
            tuteur: t,
            lien: LienTutelle::Mere,
            contact_principal: true,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
    let b = placer_plusieurs(pool, &m.ctx, &[(i.inscription, c)])
        .await
        .expect("placer");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

fn les_deux(x: &Inscrit, y: &Inscrit) -> DemandeReunion {
    DemandeReunion {
        eleves: [x.eleve, y.eleve],
        choix: Choix::default(),
        malgre_ecart: false,
    }
}

async fn payer(pool: &PgPool, m: &Monde, i: InscriptionId, montant: i64) -> Encaisse {
    payer_le(pool, m, i, montant, LE).await
}

async fn payer_le(pool: &PgPool, m: &Monde, i: InscriptionId, montant: i64, le: Date) -> Encaisse {
    let frais = compte(pool, &m.ctx, i, LE).await.expect("compte").frais[0].id;
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(le),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Sylla".into(),
            tuteur: None,
            lignes: vec![Ligne { frais, montant }],
        },
    )
    .await
    .expect("encaissé")
}

async fn absente(pool: &PgPool, m: &Monde, c: ClasseId, i: InscriptionId, jour: Date) {
    let b = faire_l_appel(
        pool,
        &m.ctx,
        Quand::Rattrapage(jour),
        &DemandeAppel {
            classe: c,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: i,
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

/// L'empreinte de toute la base (sauf le journal technique des séquences) : rien n'a bougé.
async fn empreinte(pool: &PgPool) -> Vec<(String, String)> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
          WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("tables");
    let mut v = Vec::new();
    for t in tables {
        let h: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT md5(string_agg(x::text, '|' ORDER BY x::text)) FROM {t} x"
        )))
        .fetch_one(pool)
        .await
        .expect("empreinte");
        v.push((t, h.unwrap_or_default()));
    }
    v
}

/// Plus rien ne pointe vers la fiche fusionnée, sauf la trace, sa propre ligne et son ancien
/// matricule, qui ne sert plus.
async fn rien_sur(pool: &PgPool, f: EleveId) {
    let matricule = "SELECT count(*) FROM matricule_ecole WHERE deleted_at IS NULL AND eleve_id";
    assert_eq!(compter(pool, &format!("{matricule} = '{}'", f.0)).await, 0);
    for t in [
        "inscription",
        "frais_du",
        "derogation_impaye",
        "releve_examen_national",
    ] {
        let n = compter(
            pool,
            &format!("SELECT count(*) FROM {t} WHERE eleve_id = '{}'", f.0),
        )
        .await;
        assert_eq!(n, 0, "{t}");
    }
}

/// E-239 : les frais suivent, payés une seule fois ; le reçu garde sa ligne.
#[sqlx::test(migrations = false)]
async fn deux_fiches_avec_des_frais(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    payer(&pool, &m, y.inscription, 100_000).await;
    let p = rechercher_doublons(&pool, &m.ctx).await.expect("recherche");
    let f = fusionner_eleves(
        &pool,
        &m.ctx,
        &DemandeFusion {
            doublon: p[0].doublon,
            choix: Choix::default(),
        },
    )
    .await
    .expect("réunir");
    assert_eq!((f.eleve_garde, f.eleve_fusionne), (x.eleve, y.eleve));
    let d = &f.bilan.frais_en_double;
    assert_eq!((d.len(), d[0].paye, d[0].autre_montant), (1, true, false));
    rien_sur(&pool, y.eleve).await;
    // La ligne gardée est la plus ancienne (aucune note) : elle porte le frais payé.
    let c = compte(&pool, &m.ctx, x.inscription, LE)
        .await
        .expect("compte");
    assert_eq!((c.frais.len(), c.verse), (1, 100_000));
    assert_eq!(c.frais[0].montant_initial, 600_000);
}

/// Ni payé ni l'un ni l'autre : le frais de la place qui reste, au bon tarif, même si l'autre est
/// plus ancien ; mais une réduction accordée d'un côté ne se perd pas. Une fiche sans matricule
/// prend celui de l'autre.
#[sqlx::test(migrations = false)]
async fn le_frais_qui_reste(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    poser_tarif(
        &pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: Some("CM1".into()),
            montant: 450_000,
        },
    )
    .await
    .expect("tarif");
    declarer_type_reduction(
        &pool,
        &m.ctx,
        &DemandeTypeReduction {
            code: "BOURSE".into(),
            libelle: "Bourse".into(),
            mode: ModeReduction::Pourcentage,
            valeur_defaut: Some(50),
        },
    )
    .await
    .expect("bourse");
    let nee = Some(date!(2015 - 03 - 02));
    for (nom, bourse, montant) in [("Sylla", false, 600_000), ("Camara", true, 450_000)] {
        let mut d = demande(m.annee, EleveAInscrire::Nouveau(etat_civil(nom, nee)));
        d.niveau = "CM1".into();
        let x = inscrire(&pool, &m.ctx, &d).await.expect("inscrire");
        let y = nouvelle(&pool, &m, nom, nee).await;
        placer(&pool, &m, &y, m.cm2a).await;
        if bourse {
            let f = &compte(&pool, &m.ctx, x.inscription, LE)
                .await
                .expect("compte")
                .frais[0];
            accorder_reduction(
                &pool,
                &m.ctx,
                &DemandeReduction {
                    frais: f.id,
                    version: f.version,
                    type_reduction: "BOURSE".into(),
                    valeur: None,
                    motif: "Boursière".into(),
                },
            )
            .await
            .expect("réduction");
            // Une fiche ancienne, faite sans matricule.
            sqlx::query("DELETE FROM matricule_ecole WHERE eleve_id = $1")
                .bind(x.eleve.0)
                .execute(&pool)
                .await
                .expect("sans matricule");
        }
        let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
            .await
            .expect("réunir");
        assert_eq!(f.eleve_garde, x.eleve);
        assert!(f.bilan.frais_en_double[0].autre_montant);
        let c = compte(&pool, &m.ctx, y.inscription, LE)
            .await
            .expect("compte");
        assert_eq!((c.frais.len(), c.frais[0].montant_initial), (1, montant));
        let matricule = if bourse { &y.matricule } else { &x.matricule };
        assert_eq!(f.bilan.matricule.as_ref(), Some(matricule));
        rien_sur(&pool, y.eleve).await;
    }
}

/// Payé sur les deux fiches : un reçu ne bouge jamais (D66) ; le refus dit quoi faire, et le
/// faire suffit.
#[sqlx::test(migrations = false)]
async fn payes_des_deux_cotes(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    payer(&pool, &m, x.inscription, 50_000).await;
    let p = payer(&pool, &m, y.inscription, 100_000).await;
    let avant = empreinte(&pool).await;
    let e = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect_err("payés deux fois");
    assert_eq!(
        (e.code(), e.famille()),
        ("FRAIS_PAYES_DEUX_FOIS", Famille::Metier)
    );
    assert!(
        e.to_string().contains(&format!(
            "annuler le reçu {} (fiche {})",
            p.numero, y.matricule
        )),
        "{e}"
    );
    assert_eq!(empreinte(&pool).await, avant, "refusé : rien d'écrit");
    let v: i64 = sqlx::query_scalar("SELECT version FROM paiement WHERE id = $1")
        .bind(p.id.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_paiement(&pool, &m.ctx, p.id, v, "Fiche en double")
        .await
        .expect("annulé");
    payer(&pool, &m, x.inscription, 100_000).await;
    reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    let c = compte(&pool, &m.ctx, x.inscription, LE)
        .await
        .expect("compte");
    assert_eq!((c.frais.len(), c.verse), (1, 150_000));
}

async fn frais_de_l_annee(
    pool: &PgPool,
    m: &Monde,
    annee: AnneeScolaireId,
    code: &str,
    categorie: CategorieFrais,
    montant: i64,
    declarer: bool,
) {
    if declarer {
        declarer_type_frais(
            pool,
            &m.ctx,
            &DemandeTypeFrais {
                code: code.into(),
                libelle: code.into(),
                categorie,
                obligatoire: true,
            },
        )
        .await
        .expect("type");
    }
    poser_tarif(
        pool,
        &m.ctx,
        &DemandeTarif {
            annee,
            type_frais: code.into(),
            cycle: None,
            niveau: None,
            montant,
        },
    )
    .await
    .expect("tarif");
}

async fn annee_suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
    ouvrir_annee(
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
    .id
}

/// Revenue l'année d'après, elle a été inscrite comme une nouvelle : ses deux années se
/// rejoignent, la réinscription remplace l'inscription (D-098), et l'ancien matricule la trouve.
#[sqlx::test(migrations = false)]
async fn revenue_et_inscrite_comme_une_nouvelle(pool: PgPool) {
    let m = monde(&pool).await;
    let (i, r) = (CategorieFrais::Inscription, CategorieFrais::Reinscription);
    frais_de_l_annee(&pool, &m, m.annee, "INS", i, 80_000, true).await;
    let x = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    decider_d_office(&pool).await;
    cloturer_d_office(&pool, m.annee.0).await;
    let suivante = annee_suivante(&pool, &m).await;
    frais_de_l_annee(&pool, &m, suivante, "INS", i, 80_000, false).await;
    frais_de_l_annee(&pool, &m, suivante, "REINS", r, 50_000, true).await;
    let nee = Some(date!(2015 - 03 - 02));
    let d = demande(suivante, EleveAInscrire::Nouveau(etat_civil("Sylla", nee)));
    let y = inscrire(&pool, &m.ctx, &d).await.expect("inscrire");
    rattraper_frais(&pool, &m.ctx, suivante)
        .await
        .expect("rattrapé");
    let montants = |i: InscriptionId| {
        let (pool, ctx) = (pool.clone(), m.ctx);
        async move {
            let c = compte(&pool, &ctx, i, LE).await.expect("compte");
            c.frais
                .iter()
                .map(|f| f.montant_initial)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(montants(y.inscription).await, [80_000]);
    // Tout est dit avant, l'année qui n'est pas finie de payer comprise, sans montant.
    let dit = comparer_fiches(&pool, &m.ctx, [y.eleve, x.eleve])
        .await
        .expect("comparer");
    let dit: Vec<&str> = dit.suite.iter().map(|s| s.texte.as_str()).collect();
    assert_eq!(
        dit[1..],
        [
            "Ses années, ses notes et ses paiements se retrouvent sur une seule fiche.",
            "Déjà élève ici, elle doit la réinscription à la place de l'inscription.",
            "Il reste à payer de 2026-2027 : la caisse le montrera.",
        ]
    );
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert!(f.bilan.reinscription && f.bilan.annees_en_double.is_empty());
    assert_eq!(f.eleve_garde, x.eleve);
    assert_eq!(montants(y.inscription).await, [50_000]);
    // L'année finie garde sa dette : une réunion n'efface rien de dû.
    assert_eq!(montants(x.inscription).await, [80_000]);
    // Le matricule d'une carte déjà imprimée la retrouve encore.
    let t = rechercher_eleves(&pool, &m.ctx, &y.matricule)
        .await
        .expect("chercher");
    assert_eq!((t.len(), t[0].eleve), (1, x.eleve));
    assert_eq!(t[0].matricule.as_deref(), Some(x.matricule.as_str()));
}

/// La même, mais l'inscription est déjà payée : ce qui est payé reste, sans rien ajouter.
#[sqlx::test(migrations = false)]
async fn une_inscription_payee_reste(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let (i, r) = (CategorieFrais::Inscription, CategorieFrais::Reinscription);
    let x = fanta(&pool, &m).await;
    decider_d_office(&pool).await;
    cloturer_d_office(&pool, m.annee.0).await;
    let suivante = annee_suivante(&pool, &m).await;
    frais_de_l_annee(&pool, &m, suivante, "INS", i, 80_000, true).await;
    frais_de_l_annee(&pool, &m, suivante, "REINS", r, 50_000, true).await;
    let d = demande(
        suivante,
        EleveAInscrire::Nouveau(etat_civil("Sylla", Some(date!(2015 - 03 - 02)))),
    );
    let y = inscrire(&pool, &m.ctx, &d).await.expect("inscrire");
    let m2 = Monde {
        annee: suivante,
        ..monde_de(&m)
    };
    payer_le(&pool, &m2, y.inscription, 80_000, date!(2027 - 10 - 05)).await;
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert!(!f.bilan.reinscription);
    rattraper_frais(&pool, &m.ctx, suivante)
        .await
        .expect("rattrapé");
    let c = compte(&pool, &m.ctx, y.inscription, LE)
        .await
        .expect("compte");
    // La scolarité, reconduite de l'année d'avant, et l'inscription payée ; pas de réinscription.
    let mut types: Vec<&str> = c.frais.iter().map(|f| f.type_frais.as_str()).collect();
    types.sort_unstable();
    assert_eq!((types, c.verse), (vec!["INS", "SCOLARITE"], 80_000));
}

fn monde_de(m: &Monde) -> Monde {
    Monde {
        ctx: m.ctx,
        prof: m.prof,
        annee: m.annee,
        calendrier: m.calendrier,
        t1: m.t1,
        t2: m.t2,
        cm2a: m.cm2a,
        cm2b: m.cm2b,
        maths: m.maths,
        francais: m.francais,
        fiche_prof: m.fiche_prof,
        eleves: m.eleves.clone(),
    }
}

/// Inscrite deux fois la même année : la ligne qui a les notes reste, même la plus récente ;
/// celle de l'autre classe part avec ses absences, notes et bulletins d'une période close
/// compris ; la moyenne ne compte que les notes gardées.
#[sqlx::test(migrations = false)]
async fn deux_classes_la_meme_annee(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2b).await;
    placer(&pool, &m, &y, m.cm2a).await;
    absente(&pool, &m, m.cm2b, x.inscription, date!(2026 - 11 - 02)).await;
    absente(&pool, &m, m.cm2a, y.inscription, date!(2026 - 11 - 03)).await;
    let devoir = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &m.ctx, devoir, &[notee(y.inscription, "14")]).await;
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!(f.eleve_garde, x.eleve);
    assert_eq!((f.inscriptions_rattachees, f.inscriptions_ecartees), (1, 1));
    let d = &f.bilan.annees_en_double[0];
    assert_eq!(
        (d.gardee.classe.as_deref(), d.ecartee.classe.as_deref()),
        (Some("CM2 A"), Some("CM2 B"))
    );
    assert_eq!((d.notes, d.absences, d.bulletins), (0, 1, 0));
    // La même mère, saisie deux fois : elle n'est pas reprise une deuxième fois.
    assert!(f.bilan.tuteurs_repris.is_empty());
    let de = |i: InscriptionId| {
        format!(
            "SELECT count(*) FROM absence WHERE inscription_id = '{}' AND deleted_at IS NULL",
            i.0
        )
    };
    assert_eq!(compter(&pool, &de(x.inscription)).await, 0);
    assert_eq!(compter(&pool, &de(y.inscription)).await, 1);
    let moyennes = moyennes_provisoires(&pool, &m.ctx, m.cm2a, m.t1)
        .await
        .expect("moyennes");
    assert!(
        moyennes
            .eleves
            .iter()
            .any(|l| l.inscription == y.inscription)
    );
    let seule = "SELECT count(*) FROM inscription i JOIN eleve e ON e.id = i.eleve_id
                  WHERE e.nom = 'Sylla' AND i.deleted_at IS NULL";
    assert_eq!(compter(&pool, seule).await, 1);
}

/// Le même père saisi « Ba » puis « Bah », au même numéro : une seule fois. L'oncle qui partage ce
/// numéro est une autre personne : il rejoint les contacts.
#[sqlx::test(migrations = false)]
async fn le_meme_pere_ecrit_de_deux_facons(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    for (i, nom, lien) in [
        (&x, "Ba", LienTutelle::Pere),
        (&y, "Bah", LienTutelle::Pere),
        (&y, "Kaba", LienTutelle::Oncle),
    ] {
        let t = creer_tuteur(
            &pool,
            &m.ctx,
            &FicheTuteur {
                nom: nom.into(),
                prenom: "Alpha".into(),
                telephone: Some("622 00 08 31".into()),
                profession: None,
            },
        )
        .await
        .expect("tuteur");
        rattacher_tuteur(
            &pool,
            &m.ctx,
            &DemandeTutelle {
                inscription: i.inscription,
                tuteur: t,
                lien,
                contact_principal: lien == LienTutelle::Pere,
                acces_portail: None,
            },
        )
        .await
        .expect("tutelle");
    }
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!(f.bilan.tuteurs_repris, ["Alpha Kaba"]);
}

/// Deux écoles ont remis chacune un dossier pour le même enfant, un sur chaque fiche : un seul
/// peut compter. Le refus dit lequel des écrans permet d'en retirer un ; ensuite, elles se
/// réunissent et le dossier qui reste suit.
#[sqlx::test(migrations = false)]
async fn un_dossier_recu_sur_chaque_fiche(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    for i in [&x, &y] {
        sqlx::query(
            "INSERT INTO transfert_recu (id, ecole_id, annee_scolaire_id, inscription_id,
                                         transfert_id, code, ecole_origine_id, ecole_origine_nom,
                                         date_emission, inscription_origine_id, dossier, recu_par,
                                         modifie_par, rejoint)
             SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, gen_random_uuid(), 'ABC',
                    gen_random_uuid(), 'École de Dixinn', '2026-10-01', gen_random_uuid(),
                    jsonb_build_object('eleve', jsonb_build_object('id', gen_random_uuid())),
                    modifie_par, modifie_par, true
               FROM inscription WHERE id = $1",
        )
        .bind(i.inscription.0)
        .execute(&pool)
        .await
        .expect("dossier");
    }
    let e = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect_err("deux dossiers");
    assert_eq!(e.code(), "DEUX_DOSSIERS_RECUS");
    sqlx::query("UPDATE transfert_recu SET deleted_at = now() WHERE inscription_id = $1")
        .bind(x.inscription.0)
        .execute(&pool)
        .await
        .expect("retiré");
    reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    let reste =
        "SELECT count(*) FROM transfert_recu r JOIN inscription i ON i.id = r.inscription_id
                  WHERE r.deleted_at IS NULL AND i.deleted_at IS NULL";
    assert_eq!(compter(&pool, reste).await, 1);
}

/// Un trimestre clos, un bulletin fait et une année fermée ne l'empêchent pas : la base n'accepte
/// de retirer ces lignes que pendant la réunion, et seulement les retirer.
#[sqlx::test(migrations = false)]
async fn notes_closes_et_annee_fermee(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    placer(&pool, &m, &y, m.cm2a).await;
    let un = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    let deux = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 10 - 16)).await;
    noter(
        &pool,
        &m.ctx,
        un,
        &[notee(x.inscription, "14"), notee(y.inscription, "9")],
    )
    .await;
    noter(&pool, &m.ctx, deux, &[notee(x.inscription, "12")]).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clore T1");
    decider_d_office(&pool).await;
    cloturer_d_office(&pool, m.annee.0).await;
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    let d = &f.bilan.annees_en_double[0];
    assert_eq!((d.notes, d.bulletins), (1, 1));
    for (t, reste) in [
        ("note", 2),
        ("bulletin", 1),
        ("decision_fin_annee", 1),
        ("inscription", 1),
    ] {
        let n = compter(
            &pool,
            &format!(
                "SELECT count(*) FROM {t} WHERE deleted_at IS NULL AND inscription_id_de({t}) IN ('{}', '{}')",
                x.inscription.0, y.inscription.0
            )
            .replace(
                &format!("inscription_id_de({t})"),
                if t == "inscription" { "id" } else { "inscription_id" },
            ),
        )
        .await;
        assert_eq!(n, reste, "{t}");
    }
    // Hors réunion, la base refuse toujours.
    let e = sqlx::query("UPDATE note SET deleted_at = now() WHERE deleted_at IS NULL")
        .execute(&pool)
        .await
        .expect_err("année fermée");
    assert!(e.to_string().contains("ANNEE_CLOTUREE"), "{e}");
}

/// Une classe changée en cours d'année laisse deux lignes (D33) : la ligne d'avant part avec.
#[sqlx::test(migrations = false)]
async fn un_changement_de_classe_suit(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    placer(&pool, &m, &y, m.cm2a).await;
    let un = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    let deux = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 10 - 16)).await;
    noter(
        &pool,
        &m.ctx,
        un,
        &[notee(x.inscription, "14"), notee(y.inscription, "9")],
    )
    .await;
    noter(&pool, &m.ctx, deux, &[notee(x.inscription, "12")]).await;
    changer_de_classe(&pool, &m.ctx, y.inscription, m.cm2b, date!(2026 - 11 - 16))
        .await
        .expect("changer");
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!((f.inscriptions_rattachees, f.inscriptions_ecartees), (2, 2));
    assert_eq!(f.bilan.annees_en_double[0].notes, 1);
    rien_sur(&pool, y.eleve).await;
    let restent = "SELECT count(*) FROM inscription i JOIN eleve e ON e.id = i.eleve_id
                    WHERE e.nom = 'Sylla' AND i.deleted_at IS NULL";
    assert_eq!(compter(&pool, restent).await, 1);
}

/// La sanction est à l'enfant, pas à la ligne : elle reste. Le même incident ne compte qu'une fois.
#[sqlx::test(migrations = false)]
async fn sanctions_et_incidents_suivent(pool: PgPool) {
    use coeur::discipline::adopter_types_proposes;
    use coeur::discipline::incidents::{DemandeIncident, Impliquer, signaler_incident};
    use coeur::discipline::sanctions::{DemandeSanction, prononcer_sanction};
    use domaine::enums::RoleImplication;
    let m = monde(&pool).await;
    adopter_types_proposes(&pool, &m.ctx).await.expect("types");
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    placer(&pool, &m, &y, m.cm2b).await;
    let implique = |i: &Inscrit| Impliquer {
        inscription: i.inscription,
        role: RoleImplication::Auteur,
        commentaire: None,
    };
    signaler_incident(
        &pool,
        &m.ctx,
        &DemandeIncident {
            annee: m.annee,
            type_faute: "BAGARRE".into(),
            date: date!(2026 - 11 - 02),
            heure: None,
            lieu: None,
            description: "Bagarre à la récréation.".into(),
            impliques: vec![implique(&x), implique(&y)],
        },
    )
    .await
    .expect("incident");
    let s = prononcer_sanction(
        &pool,
        &m.ctx,
        &DemandeSanction {
            inscription: y.inscription,
            type_sanction: "AVERT_ORAL".into(),
            incident: None,
            motif: "Comportement en classe".into(),
            date_decision: Some(date!(2026 - 11 - 02)),
            date_debut: None,
            date_fin: None,
            tuteur_informe: None,
            conseil: None,
        },
    )
    .await
    .expect("sanction");
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!(f.bilan.annees_en_double[0].sanctions, 1);
    let sur = |t: &str| {
        format!(
            "SELECT count(*) FROM {t} WHERE inscription_id = '{}' AND deleted_at IS NULL",
            x.inscription.0
        )
    };
    assert_eq!(compter(&pool, &sur("implication")).await, 1);
    assert_eq!(compter(&pool, &sur("sanction")).await, 1);
    let _ = s;
}

/// D95 : un seul compte d'élève. Celui de la fiche gardée ; sinon l'autre le suit. Le code qui a
/// rattaché l'ancien ne reste pas accroché à une fiche disparue.
#[sqlx::test(migrations = false)]
async fn un_seul_compte(pool: PgPool) {
    let m = monde(&pool).await;
    let ouvrir = |e: EleveId, tel: &'static str| {
        let (pool, ctx) = (pool.clone(), m.ctx);
        async move {
            creer_compte_portail_secours(&pool, &ctx, FicheCompte::Eleve(e), "Sylla", "Fanta", tel)
                .await
                .expect("compte");
        }
    };
    let vivants = |e: EleveId| {
        format!(
            "SELECT count(*) FROM rattachement_compte WHERE eleve_id = '{}'
                AND statut IN ('en_attente', 'confirme') AND deleted_at IS NULL",
            e.0
        )
    };
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    ouvrir(y.eleve, "622000801").await;
    let suivi = compter(&pool, &vivants(y.eleve)).await;
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert!(!f.bilan.compte_detache);
    let compte_de = format!(
        "SELECT count(*) FROM eleve WHERE id = '{}' AND utilisateur_id IS NOT NULL",
        x.eleve.0
    );
    assert_eq!(compter(&pool, &compte_de).await, 1);
    assert_eq!(compter(&pool, &vivants(x.eleve)).await, suivi);
    assert_eq!(compter(&pool, &vivants(y.eleve)).await, 0);
    // Une troisième fiche, avec son compte : celui de la fiche gardée reste.
    let z = fanta(&pool, &m).await;
    ouvrir(z.eleve, "622000802").await;
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &z))
        .await
        .expect("réunir");
    assert!(f.bilan.compte_detache);
    assert_eq!(compter(&pool, &vivants(z.eleve)).await, 0);
    assert_eq!(compter(&pool, &vivants(x.eleve)).await, suivi);
    let deux = format!(
        "SELECT count(*) FROM eleve WHERE id = '{}' AND utilisateur_id IS NOT NULL",
        z.eleve.0
    );
    assert_eq!(compter(&pool, &deux).await, 0);
}

/// Le même examen national et la même dérogation des deux côtés : une fois.
#[sqlx::test(migrations = false)]
async fn releve_et_derogation_en_double(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    placer(&pool, &m, &y, m.cm2b).await;
    for i in [&x, &y] {
        accorder_derogation(
            &pool,
            &m.ctx,
            &DemandeDerogation {
                inscription: i.inscription,
                consequence: Consequence::Alerte,
                motif: "Le père a promis de payer".into(),
                date_fin: None,
            },
        )
        .await
        .expect("dérogation");
    }
    let ligne = |i: &Inscrit| LigneReleve {
        inscription: i.inscription,
        serie_suivante: None,
        contenu: ContenuReleve::default(),
    };
    let b = enregistrer_releves(
        &pool,
        &m.ctx,
        &DemandeReleves {
            annee: m.annee,
            examen: "CEE".into(),
            date: date!(2026 - 12 - 20),
            lignes: vec![ligne(&x), ligne(&y)],
        },
    )
    .await
    .expect("relevés");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!(f.bilan.releves_en_double.len(), 1);
    rien_sur(&pool, y.eleve).await;
    for sql in [
        "SELECT count(*) FROM releve_examen_national WHERE deleted_at IS NULL",
        "SELECT count(*) FROM derogation_impaye WHERE statut = 'active' AND deleted_at IS NULL",
    ] {
        assert_eq!(compter(&pool, sql).await, 1, "{sql}");
    }
}

/// Deux fiches que la recherche ne propose pas (« Bah » et « Ba ») : la personne les choisit.
#[sqlx::test(migrations = false)]
async fn reunir_a_la_main(pool: PgPool) {
    let m = monde(&pool).await;
    let nee = Some(date!(2015 - 03 - 02));
    let x = nouvelle(&pool, &m, "Ba", nee).await;
    let y = nouvelle(&pool, &m, "Bah", nee).await;
    let autre = nouvelle(&pool, &m, "Barry", Some(date!(2014 - 01 - 05))).await;
    assert!(
        rechercher_doublons(&pool, &m.ctx)
            .await
            .expect("recherche")
            .is_empty()
    );
    let refus =
        async |a: &Inscrit, b: &Inscrit| code(reunir_fiches(&pool, &m.ctx, &les_deux(a, b)).await);
    assert_eq!(refus(&x, &x).await, "MEME_FICHE");
    assert_eq!(refus(&x, &autre).await, "FICHES_DIFFERENTES");
    let mut d = les_deux(&x, &y);
    d.choix.nom = Some(" Bah ".into());
    let prof = reunir_fiches(&pool, &m.prof, &d).await.expect_err("prof");
    assert_eq!(prof.famille(), Famille::Interdit);
    let f = reunir_fiches(&pool, &m.ctx, &d).await.expect("réunir");
    assert_eq!(f.eleve_garde, x.eleve);
    let t = "SELECT count(*) FROM fusion_eleve r JOIN eleve e ON e.id = r.eleve_garde_id
              WHERE r.doublon_potentiel_id IS NULL AND e.nom = 'Bah'";
    assert_eq!(compter(&pool, t).await, 1);
    assert_eq!(refus(&x, &y).await, "ELEVE_FUSIONNE");
}

/// D94 : « ce sont deux enfants » est retenu ; la paire ne revient que si la fiche a changé et
/// qu'un élément de plus concorde. Une paire qui ne se ressemble plus s'en va.
#[sqlx::test(migrations = false)]
async fn une_paire_ecartee_revient_si_la_fiche_change(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    let p = rechercher_doublons(&pool, &m.ctx).await.expect("recherche");
    ecarter_doublon(&pool, &m.ctx, p[0].doublon)
        .await
        .expect("écarter");
    let combien = async || {
        rechercher_doublons(&pool, &m.ctx)
            .await
            .expect("recherche")
            .len()
    };
    assert_eq!(combien().await, 0);
    let e = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y)).await;
    assert_eq!(code(e), "DOUBLON_DEJA_TRANCHE");
    let corriger = async |i: &Inscrit, e: EtatCivil| {
        let v: i64 = sqlx::query_scalar("SELECT version FROM eleve WHERE id = $1")
            .bind(i.eleve.0)
            .fetch_one(&pool)
            .await
            .expect("version");
        modifier_eleve(&pool, &m.ctx, i.eleve, v, &e)
            .await
            .expect("corriger");
    };
    let nee = Some(date!(2015 - 03 - 02));
    let avec_pere = |p: &str| EtatCivil {
        nom_pere: Some(p.into()),
        ..etat_civil("Sylla", nee)
    };
    corriger(&x, avec_pere("Alpha Sylla")).await;
    assert_eq!(combien().await, 0, "rien de plus ne concorde");
    corriger(&y, avec_pere("Alpha SYLLA")).await;
    let p2 = rechercher_doublons(&pool, &m.ctx).await.expect("recherche");
    assert_eq!((p2.len(), p2[0].doublon), (1, p[0].doublon));
    assert!(p2[0].criteres.iter().any(|c| c == "nom_pere"));
    // La date de l'une était fausse : ce sont deux enfants, la paire s'en va d'elle-même.
    corriger(&y, etat_civil("Sylla", Some(date!(2014 - 03 - 02)))).await;
    assert_eq!(combien().await, 0);
    let a_examiner = "SELECT count(*) FROM doublon_potentiel
                       WHERE statut = 'a_examiner' AND deleted_at IS NULL";
    assert_eq!(compter(&pool, a_examiner).await, 0);
    assert_eq!(
        code(reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y)).await),
        "FICHES_DIFFERENTES"
    );
}

/// L'écran montrait « dites différentes par… » : la personne revient dessus en le sachant.
#[sqlx::test(migrations = false)]
async fn revenir_sur_deux_enfants(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    let p = rechercher_doublons(&pool, &m.ctx).await.expect("recherche");
    ecarter_doublon(&pool, &m.ctx, p[0].doublon)
        .await
        .expect("écarter");
    let mut d = les_deux(&x, &y);
    d.malgre_ecart = true;
    reunir_fiches(&pool, &m.ctx, &d).await.expect("réunir");
    let fusionnee = "SELECT count(*) FROM doublon_potentiel WHERE statut = 'fusionne'";
    assert_eq!(compter(&pool, fusionnee).await, 1);
}

/// Inscrit dans une autre école : l'école ne tranche pas seule (D92), et rien n'est écrit.
#[sqlx::test(migrations = false)]
async fn inscrite_dans_une_autre_ecole(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    // Ce que la synchronisation apporterait : une inscription ailleurs, reçue sans déclencheurs.
    let mut tx = pool.begin().await.expect("transaction");
    for sql in [
        "SET LOCAL session_replication_role = replica".to_owned(),
        format!(
            "INSERT INTO inscription SELECT (jsonb_populate_record(i, jsonb_build_object(
                'id', gen_random_uuid(), 'ecole_id', gen_random_uuid()))).*
               FROM inscription i WHERE i.id = '{}'",
            y.inscription.0
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .expect("inscrite ailleurs");
    }
    tx.commit().await.expect("commit");
    let e = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y)).await;
    assert_eq!(code(e), "INSCRIT_AILLEURS");
    assert_eq!(compter(&pool, "SELECT count(*) FROM fusion_eleve").await, 0);
}

/// Trois fiches du même enfant, réunies deux fois : jamais de chaîne, et le matricule de la
/// première disparue mène encore à celle qui reste.
#[sqlx::test(migrations = false)]
async fn trois_fiches_du_meme_enfant(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    let z = fanta(&pool, &m).await;
    for (a, b, garde) in [(&y, &z, &y), (&x, &y, &x)] {
        let f = reunir_fiches(&pool, &m.ctx, &les_deux(a, b))
            .await
            .expect("réunir");
        assert_eq!(f.eleve_garde, garde.eleve);
    }
    let vers_x = format!(
        "SELECT count(*) FROM eleve WHERE fusionnee_dans_id = '{}'",
        x.eleve.0
    );
    assert_eq!(compter(&pool, &vers_x).await, 2);
    for ancien in [&y.matricule, &z.matricule] {
        let l = rechercher_eleves(&pool, &m.ctx, ancien)
            .await
            .expect("chercher");
        assert_eq!((l.len(), l[0].eleve), (1, x.eleve), "{ancien}");
    }
}

/// Deux homonymes numérotés dans la même classe (D88) : réunis, le numéro n'a plus lieu d'être.
/// Et la ligne de l'examen national reste, même sans note, même sans classe.
#[sqlx::test(migrations = false)]
async fn plus_d_homonyme_et_l_examen_d_abord(pool: PgPool) {
    let m = monde(&pool).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    placer(&pool, &m, &y, m.cm2a).await;
    let numerotes = "SELECT count(*) FROM inscription
                      WHERE suffixe_homonyme IS NOT NULL AND deleted_at IS NULL";
    assert!(compter(&pool, numerotes).await > 0);
    let devoir = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &m.ctx, devoir, &[notee(x.inscription, "14")]).await;
    let b = enregistrer_releves(
        &pool,
        &m.ctx,
        &DemandeReleves {
            annee: m.annee,
            examen: "CEE".into(),
            date: date!(2026 - 12 - 20),
            lignes: vec![LigneReleve {
                inscription: y.inscription,
                serie_suivante: None,
                contenu: ContenuReleve::default(),
            }],
        },
    )
    .await
    .expect("relevé");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!(compter(&pool, numerotes).await, 0);
    let reste = format!(
        "SELECT count(*) FROM inscription WHERE id = '{}' AND deleted_at IS NULL",
        y.inscription.0
    );
    assert_eq!(compter(&pool, &reste).await, 1, "celle de l'examen");
}

/// L'aperçu fait tout puis défait tout : même bilan, et pas une ligne n'a bougé.
#[sqlx::test(migrations = false)]
async fn l_apercu_dit_vrai_et_n_ecrit_rien(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let x = fanta(&pool, &m).await;
    let y = fanta(&pool, &m).await;
    placer(&pool, &m, &x, m.cm2a).await;
    placer(&pool, &m, &y, m.cm2b).await;
    absente(&pool, &m, m.cm2b, y.inscription, date!(2026 - 11 - 02)).await;
    payer(&pool, &m, y.inscription, 50_000).await;
    rechercher_doublons(&pool, &m.ctx).await.expect("recherche");
    let avant = empreinte(&pool).await;
    let essai = essayer_reunion(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("aperçu");
    assert_eq!(empreinte(&pool).await, avant);
    let f = reunir_fiches(&pool, &m.ctx, &les_deux(&x, &y))
        .await
        .expect("réunir");
    assert_eq!(essai.bilan, f.bilan);
    assert_eq!(essai.eleve_garde, f.eleve_garde);
}

/// Une réunion pendant qu'on encaisse, qu'on note ou qu'une autre personne tranche : l'un après
/// l'autre, jamais de reçu ni de note perdus.
#[sqlx::test(migrations = false)]
async fn en_meme_temps(pool: PgPool) {
    let m = monde(&pool).await;
    ouvrir_la_caisse(&pool, &m).await;
    let comptable = membre(&pool, &m.ctx, "622000811", "directeur").await;
    for tour in 0..6 {
        let nee = Some(date!(2015 - 03 - 02));
        let nom = format!("Sylla{tour}");
        let x = nouvelle(&pool, &m, &nom, nee).await;
        let y = nouvelle(&pool, &m, &nom, nee).await;
        placer(&pool, &m, &x, m.cm2a).await;
        placer(&pool, &m, &y, m.cm2a).await;
        let p = rechercher_doublons(&pool, &m.ctx).await.expect("recherche");
        let frais = compte(&pool, &m.ctx, y.inscription, LE)
            .await
            .expect("compte")
            .frais[0]
            .id;
        let paiement = DemandePaiement {
            annee: m.annee,
            date: Some(LE),
            montant: 10_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais,
                montant: 10_000,
            }],
        };
        let devoir = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
        let d = les_deux(&x, &y);
        let notes = coeur::evaluation::notes::saisir_notes;
        let quinze = [notee(y.inscription, "15")];
        let (r1, r2, paye, note, ecart) = tokio::join!(
            reunir_fiches(&pool, &m.ctx, &d),
            reunir_fiches(&pool, &comptable, &d),
            encaisser(&pool, &comptable, &paiement),
            notes(&pool, &m.prof, devoir, &quinze),
            ecarter_doublon(&pool, &comptable, p[0].doublon),
        );
        let reunies = [&r1, &r2].iter().filter(|r| r.is_ok()).count();
        assert_eq!(
            reunies + usize::from(ecart.is_ok()),
            1,
            "une seule décision : {r1:?} {r2:?} {ecart:?}"
        );
        for r in [&r1, &r2] {
            if let Err(e) = r {
                assert_eq!(e.famille(), Famille::Metier, "{e:?}");
            }
        }
        if let Err(e) = &paye {
            assert_ne!(e.famille(), Famille::Technique, "{e:?}");
        }
        // Un reçu donné est toujours compté, sur un frais vivant.
        let perdus = "SELECT count(*) FROM paiement_ligne l JOIN paiement p ON p.id = l.paiement_id
                        JOIN frais_du d ON d.id = l.frais_du_id
                       WHERE p.statut = 'valide' AND (d.deleted_at IS NOT NULL OR d.statut <> 'actif')";
        assert_eq!(compter(&pool, perdus).await, 0, "tour {tour}");
        // Une note acceptée est sur une ligne vivante, ou partie avec elle : jamais orpheline.
        let orphelines = "SELECT count(*) FROM note n JOIN inscription i ON i.id = n.inscription_id
                           WHERE n.deleted_at IS NULL AND i.deleted_at IS NOT NULL";
        assert_eq!(compter(&pool, orphelines).await, 0, "tour {tour} {note:?}");
    }
    executer(&pool, "SET CONSTRAINTS ALL IMMEDIATE").await;
}
