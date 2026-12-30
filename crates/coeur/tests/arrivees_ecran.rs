//! « Recevoir un élève transféré » (B50, D-110) : le fichier remis par l'ancienne école, l'aperçu
//! avant d'enregistrer, l'élève déjà inscrit que son dossier rejoint, le contrôle à regarder, et
//! revenir en arrière. Deux bases, comme deux serveurs d'école qui ne se voient pas.

mod commun;

use coeur::Famille;
use coeur::acces::ajuster_permission;
use coeur::accueil::aujourdhui;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::evaluation::lecture::moyennes_provisoires;
use coeur::evaluation::periodes::cloturer_periode;
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::scolarite::changement::changer_de_classe;
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, inscrire, quitter};
use coeur::scolarite::guichet::{TuteurSaisi, ajouter_contact};
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::scolarite::transferts::{
    DemandeExeat, DossierFinAnnee, DossierTransfert, Entree, Reception, dossier_de_fin_d_annee,
    dossier_de_transfert, emettre_transfert, noter_controle_vu, recevoir_exeat, remplacer_dossier,
    retirer_reception,
};
use coeur::vues::arrivees::{
    DemandeArrivees, DemandeRecevoir, EcranArrivees, FeuilleArrivee, FicheArrivee, GroupeArrivee,
    ecran_arrivees, noter_vu, preparer, recevoir, retirer, voir,
};
use commun::accueil::Accueil;
use commun::notes::{
    Monde, c, code, eleve, evaluation, notee, noter, ouvrir_la_caisse, preparer as monde,
};
use commun::{cloturer_d_office, compter, decider_d_office, executer, membre, refus};
use domaine::enums::{DemiJournee, LienTutelle, StatutInscription, TypeAbsence};
use domaine::finances::Ligne;
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, FraisId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

const LE: Date = date!(2026 - 11 - 20);

/// Deux écoles ; à l'origine, SOUMAH a une note, une absence et un exeat du 10/11.
struct Transfert {
    origine: Monde,
    accueil: Accueil,
    ici: Monde,
    soumah: InscriptionId,
    dossier: DossierTransfert,
}

impl Transfert {
    fn pool(&self) -> &PgPool {
        &self.accueil.pool
    }
}

async fn note_et_exeat(
    pool: &PgPool,
    o: &Monde,
    i: InscriptionId,
    valeur: &str,
) -> DossierTransfert {
    let devoir = evaluation(pool, &o.ctx, o.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(pool, &o.ctx, devoir, &[notee(i, valeur)]).await;
    exeat(pool, o, i).await
}

async fn exeat(pool: &PgPool, o: &Monde, i: InscriptionId) -> DossierTransfert {
    let x = emettre_transfert(
        pool,
        &o.ctx,
        &DemandeExeat {
            inscription: i,
            date: Some(date!(2026 - 11 - 10)),
            motif: Some("Mutation du père".into()),
            destination: None,
        },
    )
    .await
    .expect("exeat");
    dossier_de_transfert(pool, &o.ctx, x.id)
        .await
        .expect("dossier")
}

async fn deux_ecoles(pool: &PgPool) -> Transfert {
    let origine = monde(pool).await;
    executer(pool, "UPDATE ecole SET nom = 'École de Kankan'").await;
    let soumah = eleve(pool, &origine.ctx, origine.annee, "Soumah", origine.cm2a).await;
    let b = faire_l_appel(
        pool,
        &origine.ctx,
        Quand::Rattrapage(date!(2026 - 11 - 02)),
        &DemandeAppel {
            classe: origine.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: soumah,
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
    let dossier = note_et_exeat(pool, &origine, soumah, "14").await;
    let accueil = Accueil::ouvrir(pool).await;
    let ici = monde(&accueil.pool).await;
    Transfert {
        origine,
        accueil,
        ici,
        soumah,
        dossier,
    }
}

fn fichier<T: serde::Serialize>(d: &T) -> String {
    serde_json::to_string_pretty(d).expect("json")
}

async fn feuille<T: serde::Serialize>(pool: &PgPool, m: &Monde, d: &T) -> FeuilleArrivee {
    preparer(pool, &m.ctx, &fichier(d), None, LE)
        .await
        .expect("aperçu")
}

/// [`accepter`], avec la mère comme contact.
fn avec_mere(f: &FeuilleArrivee) -> DemandeRecevoir {
    DemandeRecevoir {
        tuteur: Some(mere()),
        ..accepter(f)
    }
}

/// Ce que l'écran envoie quand on enregistre sans rien changer.
fn accepter(f: &FeuilleArrivee) -> DemandeRecevoir {
    DemandeRecevoir {
        dossier: f.dossier.clone(),
        annee: f.annee.expect("année"),
        connu: None,
        niveau: Some(f.niveau.clone()),
        serie: Some(f.serie.clone()),
        date: Some(f.date),
        tuteur: None,
    }
}

async fn recu(pool: &PgPool, m: &Monde, d: &DemandeRecevoir) -> EcranArrivees {
    recevoir(pool, &m.ctx, &DemandeArrivees::default(), d)
        .await
        .expect("reçu")
}

async fn fiche(pool: &PgPool, m: &Monde, r: Reception) -> FicheArrivee {
    voir(pool, &m.ctx, r).await.expect("fiche")
}

async fn tout(pool: &PgPool, m: &Monde) -> EcranArrivees {
    ecran_arrivees(pool, &m.ctx, &DemandeArrivees::default())
        .await
        .expect("écran")
}

fn nombre(e: &EcranArrivees, g: GroupeArrivee) -> &str {
    &e.cartes
        .iter()
        .find(|c| c.groupe == g)
        .expect("carte")
        .nombre
}

fn ligne<'a>(l: &'a [coeur::vues::arrivees::LigneDossier], titre: &str) -> &'a str {
    &l.iter()
        .find(|l| l.titre == titre)
        .unwrap_or_else(|| panic!("{titre} : {l:?}"))
        .texte
}

fn mere() -> TuteurSaisi {
    TuteurSaisi {
        nom: "Soumah".into(),
        prenom: "Kadiatou".into(),
        telephone: Some("620 11 22 33".into()),
        lien: LienTutelle::Mere,
    }
}

async fn placer(pool: &PgPool, m: &Monde, i: InscriptionId, classe: ClasseId) {
    let b = placer_plusieurs(pool, &m.ctx, &[(i, classe)])
        .await
        .expect("placer");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

async fn inscriptions(pool: &PgPool) -> i64 {
    compter(
        pool,
        "SELECT count(*) FROM inscription WHERE deleted_at IS NULL",
    )
    .await
}

/// L'aperçu dit tout avant d'écrire ; l'élève entre avec sa fiche, son contact et ses notes ;
/// reçu par erreur, tout repart, et le même dossier se reçoit de nouveau.
#[sqlx::test(migrations = false)]
async fn un_nouvel_eleve_avec_son_dossier(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    ouvrir_la_caisse(p, m).await;
    let avant = inscriptions(p).await;
    let vide = tout(p, m).await;
    assert_eq!(
        vide.vide.as_deref(),
        Some("Aucun élève venu d'une autre école en 2026-2027.")
    );
    assert!(vide.peut_recevoir && vide.sans_code.is_some() && vide.bloque.is_none());

    let f = feuille(p, m, &t.dossier).await;
    assert_eq!(f.nom_affiche, "SOUMAH Aïssatou");
    assert_eq!(f.identite, "Fille, née le 02/03/2015");
    assert_eq!(ligne(&f.lignes, "Ancienne école"), "École de Kankan");
    assert_eq!(ligne(&f.lignes, "Motif"), "Mutation du père");
    assert!(ligne(&f.lignes, "Exeat").ends_with(", du 10/11/2026"));
    assert_eq!(
        f.contenu,
        [
            "Le dossier apporte sa fiche, 1 note et 1 absence ou retard.",
            "Ses notes comptent ici, avec les coefficients de l'école."
        ]
    );
    assert_eq!((f.niveau.as_str(), f.serie.as_str()), ("CM2", ""));
    // Le jour où l'élève est là ; jamais avant son exeat.
    assert_eq!(
        (f.date, f.date_min, f.date_max),
        (LE, date!(2026 - 11 - 10), date!(2027 - 06 - 30))
    );
    assert_eq!(f.annees.len(), 1);
    assert!(f.empeche.is_none() && f.semblables.is_empty() && f.signaux.is_empty());
    assert!(!f.liens.is_empty());
    assert_eq!(inscriptions(p).await, avant, "un aperçu n'écrit rien");

    let e = recu(
        p,
        m,
        &DemandeRecevoir {
            tuteur: Some(mere()),
            ..accepter(&f)
        },
    )
    .await;
    assert_eq!(
        e.fait.as_deref(),
        Some("SOUMAH Aïssatou est inscrite en CM2.")
    );
    let r = e.ouvrir.expect("sa fiche");
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(
        e.lignes[0].quand,
        "Arrivée le 20/11/2026 de l'École de Kankan"
    );
    assert_eq!(e.lignes[0].etat, "Classe à donner");
    assert_eq!(nombre(&e, GroupeArrivee::ACompleter), "1");

    let v = fiche(p, m, r).await;
    assert_eq!(v.eleve, t.dossier.eleve.id, "la même fiche (D17)");
    assert_eq!(
        ligne(&v.lignes, "Contact"),
        "SOUMAH Kadiatou (mère) · 620 11 22 33"
    );
    assert_eq!(v.reste.len(), 1);
    assert_eq!(v.reste[0].ecran, Some("eleves.classes"));
    assert!(v.liens.is_empty(), "elle a son contact");
    assert_eq!(v.matieres.len(), 1);
    assert_eq!(
        (v.matieres[0].titre.as_str(), v.matieres[0].hors),
        ("Mathématiques", false)
    );
    assert!(
        v.matieres[0].texte.ends_with(" : 14/20"),
        "{}",
        v.matieres[0].texte
    );
    assert_eq!(v.absences.as_deref(), Some("1 demi-journée d'absence"));
    assert!(v.controle.is_none());

    // Le même fichier, une seconde fois.
    let f2 = feuille(p, m, &t.dossier).await;
    assert_eq!(
        f2.empeche.as_deref(),
        Some("Ce dossier est déjà reçu : SOUMAH Aïssatou est arrivée le 20/11/2026.")
    );
    assert_eq!(f2.deja, Some(r));

    // Reçu par erreur : plus rien n'en reste, sauf au journal.
    assert!(v.retirer.expect("possible").contains("n'est plus inscrite"));
    let e = retirer(p, &m.ctx, &DemandeArrivees::default(), r)
        .await
        .expect("retirer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Le dossier de SOUMAH Aïssatou est retiré, et son inscription avec.")
    );
    assert!(e.lignes.is_empty());
    assert_eq!(inscriptions(p).await, avant);
    for table in ["note_recue", "absence_recue", "transfert_recu"] {
        assert_eq!(
            compter(
                p,
                &format!("SELECT count(*) FROM {table} WHERE deleted_at IS NULL")
            )
            .await,
            0,
            "{table}"
        );
    }
    assert_eq!(
        compter(
            p,
            &format!(
                "SELECT count(*) FROM frais_du f JOIN inscription i ON i.id = f.inscription_id
                  WHERE i.eleve_id = '{}' AND f.deleted_at IS NULL",
                t.dossier.eleve.id.0
            )
        )
        .await,
        0
    );
    assert_eq!(code(voir(p, &m.ctx, r).await), "INTROUVABLE");
    assert_eq!(
        code(retirer(p, &m.ctx, &DemandeArrivees::default(), r).await),
        "INTROUVABLE"
    );
    // Et il se reçoit de nouveau, avec le même matricule.
    let e = recu(p, m, &accepter(&feuille(p, m, &t.dossier).await)).await;
    assert_eq!(e.lignes.len(), 1);
    assert_eq!(e.lignes[0].etat, "Contact et classe à donner");
    let v = fiche(p, m, e.ouvrir.expect("fiche")).await;
    let reste: Vec<_> = v.reste.iter().map(|r| (r.texte, r.bouton)).collect();
    assert_eq!(
        reste,
        [
            (
                "Personne à appeler pour cet élève.",
                Some("Ajouter un contact")
            ),
            ("Ensuite, sa classe.", None),
        ],
        "le contact d'abord : sans lui, la répartition refuse"
    );
    assert!(!v.liens.is_empty(), "il s'ajoute sur la fiche");
    let contact = || async { ajouter_contact(p, &m.ctx, v.inscription, &mere()).await };
    assert_eq!(
        contact().await.expect("ajouté"),
        "Contact ajouté pour SOUMAH Aïssatou : SOUMAH Kadiatou, mère."
    );
    assert_eq!(code(contact().await), "TUTEUR_DEJA_RATTACHE");
    assert_eq!(
        ajouter_contact(p, &m.prof, v.inscription, &mere())
            .await
            .expect_err("prof")
            .famille(),
        Famille::Interdit
    );
    let v = fiche(p, m, v.reception).await;
    assert_eq!(v.reste[0].bouton, Some("Choisir sa classe"));
    placer(p, m, v.inscription, m.cm2a).await;
    assert!(fiche(p, m, v.reception).await.reste.is_empty());
    assert_eq!(
        compter(
            p,
            &format!(
                "SELECT count(*) FROM matricule_ecole WHERE eleve_id = '{}'",
                t.dossier.eleve.id.0
            )
        )
        .await,
        1
    );
    t.accueil.fermer().await;
}

/// D-044 point 5 : arrivé sans dossier, l'élève est inscrit tout de suite ; le dossier le
/// rejoint. Il garde sa place, sa classe et ses frais ; retirer le dossier la lui laisse.
#[sqlx::test(migrations = false)]
async fn le_dossier_rejoint_l_eleve_deja_la(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    // Ici, « Bah Aïssatou, née le 02/03/2015 » est déjà en classe, saisie sur papier.
    let bah = m.eleves[0];
    let dossier = note_et_exeat(&pool, &t.origine, t.origine.eleves[0], "16").await;
    let avant = inscriptions(p).await;
    let f = feuille(p, m, &dossier).await;
    assert_eq!(f.semblables.len(), 1, "{:?}", f.semblables);
    let s = &f.semblables[0];
    assert!(s.inscrit);
    assert!(
        s.detail.starts_with("née le 02/03/2015 · CM2 A"),
        "{}",
        s.detail
    );

    let d = DemandeRecevoir {
        connu: Some(s.eleve),
        ..accepter(&f)
    };
    let e = recu(p, m, &d).await;
    assert_eq!(
        e.fait.as_deref(),
        Some("Le dossier de BAH Aïssatou a rejoint son inscription.")
    );
    assert_eq!(inscriptions(p).await, avant, "pas de deuxième inscription");
    let r = e.ouvrir.expect("fiche");
    let v = fiche(p, m, r).await;
    assert_eq!(v.inscription, bah);
    assert!(v.reste.is_empty(), "elle a son contact et sa classe");
    // Sa note de l'ancienne école compte dans la moyenne d'ici.
    let moyenne = || async {
        moyennes_provisoires(p, &m.ctx, m.cm2a, m.t1)
            .await
            .expect("moyennes")
            .eleves
            .iter()
            .find(|x| x.inscription == bah)
            .expect("Bah")
            .moyenne_generale
    };
    assert_eq!(moyenne().await, Some(c(1600)));

    // Un autre exeat sur la même inscription : non ; et l'aperçu ne la propose plus.
    let mut autre = dossier.clone();
    autre.transfert = domaine::id::TransfertId::nouveau();
    let f2 = feuille(p, m, &autre).await;
    assert!(f2.semblables.is_empty(), "elle a déjà son dossier");
    assert_eq!(
        code(
            recevoir(
                p,
                &m.ctx,
                &DemandeArrivees::default(),
                &DemandeRecevoir {
                    dossier: f2.dossier.clone(),
                    ..d.clone()
                }
            )
            .await
        ),
        "AUTRE_DOSSIER_RECU"
    );

    // Même après un changement de classe (elle a des notes), le dossier se retire seul.
    let devoir = evaluation(p, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 12)).await;
    noter(p, &m.ctx, devoir, &[notee(bah, "10")]).await;
    changer_de_classe(p, &m.ctx, bah, m.cm2b, date!(2026 - 11 - 23))
        .await
        .expect("changer");
    let v = fiche(p, m, r).await;
    assert!(v.detail.starts_with("CM2 B"), "{}", v.detail);
    let e = retirer(p, &m.ctx, &DemandeArrivees::default(), r)
        .await
        .expect("retirer");
    assert_eq!(
        e.fait.as_deref(),
        Some("Le dossier de BAH Aïssatou est retiré ; elle reste inscrite.")
    );
    assert_eq!(
        compter(
            p,
            &format!(
                "SELECT count(*) FROM inscription WHERE eleve_id = '{}' AND statut = 'inscrit'
                    AND deleted_at IS NULL",
                s.eleve.0
            )
        )
        .await,
        1
    );
    t.accueil.fermer().await;
}

/// Un homonyme d'une autre naissance, d'un autre sexe ou d'un autre prénom n'est pas proposé ;
/// un élève inscrit sans date de naissance l'est. Un élève d'une autre école reste refusé.
#[sqlx::test(migrations = false)]
async fn qui_est_propose(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let dossier = exeat(&pool, &t.origine, t.origine.eleves[0]).await;
    let propose = || async { feuille(p, m, &dossier).await.semblables.len() };
    let changer = |sql: &'static str| async move {
        executer(p, &format!("UPDATE eleve SET {sql} WHERE nom = 'Bah'")).await;
    };
    assert_eq!(propose().await, 1);
    changer("date_naissance = '2014-01-01'").await;
    assert_eq!(propose().await, 0, "deux dates : deux enfants (D94)");
    changer("date_naissance = NULL").await;
    assert_eq!(propose().await, 1, "saisie sur papier, sans date");
    changer("sexe = 'M'").await;
    assert_eq!(propose().await, 0);
    changer("sexe = 'F', prenom = 'Aïssatou Lamarana', nom_recherche = 'bah aissatou lamarana'")
        .await;
    assert_eq!(propose().await, 1, "un prénom de plus");
    changer("prenom = 'Fatoumata', nom_recherche = 'bah fatoumata'").await;
    assert_eq!(propose().await, 0);
    let f = feuille(p, m, &dossier).await;
    assert_eq!(
        code(
            recevoir(
                p,
                &m.ctx,
                &DemandeArrivees::default(),
                &DemandeRecevoir {
                    connu: Some(EleveId::nouveau()),
                    ..accepter(&f)
                }
            )
            .await
        ),
        "ELEVE_INCONNU"
    );
    t.accueil.fermer().await;
}

/// La même fiche, déjà inscrite ici cette année : le dossier la rejoint sans rien demander.
#[sqlx::test(migrations = false)]
async fn la_meme_fiche_est_reconnue(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    recu(p, m, &accepter(&feuille(p, m, &t.dossier).await)).await;
    // Comme une réinscription faite avant que le dossier n'arrive.
    executer(p, "UPDATE note_recue SET deleted_at = now()").await;
    executer(p, "UPDATE absence_recue SET deleted_at = now()").await;
    executer(p, "UPDATE transfert_recu SET deleted_at = now()").await;
    let avant = inscriptions(p).await;
    let f = feuille(p, m, &t.dossier).await;
    assert_eq!(
        f.rejoint.as_deref(),
        Some("SOUMAH Aïssatou est déjà inscrite ici (CM2) : le dossier la rejoint.")
    );
    assert!(f.semblables.is_empty());
    recu(p, m, &accepter(&f)).await;
    assert_eq!(inscriptions(p).await, avant);
    // Un autre exeat de la même fiche : le premier d'abord.
    let mut autre = t.dossier.clone();
    autre.transfert = domaine::id::TransfertId::nouveau();
    let f = feuille(p, m, &autre).await;
    assert!(
        f.empeche
            .as_deref()
            .is_some_and(|e| e.contains("retirer d'abord celui-là")),
        "{:?}",
        f.empeche
    );
    t.accueil.fermer().await;
}

/// Le fichier vient d'ailleurs : tout peut y être faux, et l'école lit pourquoi.
#[sqlx::test(migrations = false)]
async fn les_fichiers_refuses(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let lu = |texte: String| async move { preparer(p, &m.ctx, &texte, None, LE).await };
    for faux in [
        "",
        "bonjour",
        "[]",
        "{}",
        "null",
        r#"{"transfert":1}"#,
        "nom;prenom\nBah;Aïssatou",
    ] {
        assert_eq!(code(lu(faux.into()).await), "DOSSIER_ILLISIBLE", "{faux}");
    }
    let json = serde_json::to_value(&t.dossier).expect("json");
    let modifie = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut j = json.clone();
        f(&mut j);
        j.to_string()
    };
    assert_eq!(
        code(lu(modifie(&|j| j["format"] = 2.into())).await),
        "DOSSIER_FORMAT_INCONNU"
    );
    for (quoi, texte) in [
        (
            "note trop haute",
            modifie(&|j| j["notes"][0]["valeur"] = 2500.into()),
        ),
        (
            "note sans valeur",
            modifie(&|j| j["notes"][0]["valeur"] = serde_json::Value::Null),
        ),
        (
            "barème nul",
            modifie(&|j| j["notes"][0]["note_sur"] = 0.into()),
        ),
        (
            "statut inconnu",
            modifie(&|j| j["notes"][0]["statut"] = "x".into()),
        ),
        ("champ en plus", modifie(&|j| j["tuteurs"] = "x".into())),
        (
            "champ en moins",
            modifie(&|j| {
                j.as_object_mut().expect("objet").remove("eleve");
            }),
        ),
        (
            "champ en plus, plus bas",
            modifie(&|j| j["eleve"]["dette"] = 1.into()),
        ),
        ("code vide", modifie(&|j| j["code"] = " ".into())),
        (
            "école vide",
            modifie(&|j| j["ecole_origine_nom"] = "".into()),
        ),
    ] {
        assert_eq!(code(lu(texte).await), "DOSSIER_ABIME", "{quoi}");
    }
    // Un nom vide : la fiche elle-même est refusée à l'enregistrement, rien n'est écrit.
    let avant = inscriptions(p).await;
    let mut sans_nom = t.dossier.clone();
    sans_nom.eleve.nom = " ".into();
    let f = feuille(p, m, &sans_nom).await;
    assert_eq!(
        recevoir(p, &m.ctx, &DemandeArrivees::default(), &accepter(&f))
            .await
            .expect_err("nom vide")
            .famille(),
        Famille::Validation
    );
    assert_eq!(inscriptions(p).await, avant);
    // Le dossier de sa propre école.
    let e = preparer(&pool, &t.origine.ctx, &fichier(&t.dossier), None, LE)
        .await
        .expect_err("sa propre école");
    assert_eq!(e.code(), "TRANSFERT_MEME_ECOLE");
    assert!(
        e.message_utilisateur().contains("annuler son exeat"),
        "{}",
        e.message_utilisateur()
    );
    // Passé par le Bloc-notes de Windows : lu quand même.
    assert!(
        lu(format!("\u{feff}{}\r\n", fichier(&t.dossier)))
            .await
            .is_ok()
    );
    t.accueil.fermer().await;
}

async fn inscrire_en(
    pool: &PgPool,
    m: &Monde,
    annee: AnneeScolaireId,
    eleve: EleveId,
    niveau: &str,
) {
    inscrire(
        pool,
        &m.ctx,
        &DemandeInscription {
            annee,
            eleve: EleveAInscrire::Connu(eleve),
            niveau: niveau.into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrite");
}

async fn annee_d_apres(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
    ajouter_cycles(pool, &m.ctx, &["COLLEGE".into()])
        .await
        .expect("collège");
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

/// Parti en juin avec son exeat, l'élève arrive en octobre : le dossier se reçoit dans la nouvelle
/// année, sans que ses notes y comptent.
#[sqlx::test(migrations = false)]
async fn l_exeat_de_l_an_passe(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let apres = annee_d_apres(p, m).await;
    let texte = fichier(&t.dossier);
    let lu = |le: Date, annee| {
        let texte = &texte;
        async move { preparer(p, &m.ctx, texte, annee, le).await.expect("aperçu") }
    };
    // Deux années ouvertes : celle du jour est proposée, l'autre au choix.
    let f = lu(LE, None).await;
    assert_eq!((f.annees.len(), f.annee), (2, Some(m.annee)));
    assert_eq!(f.annees[0].detail, "l'année de l'exeat");
    assert_eq!(f.annees[1].detail, "sans ses notes");
    let f = lu(date!(2027 - 09 - 15), None).await;
    assert_eq!(f.annee, Some(apres));
    assert_eq!(f.niveau, "", "le niveau est à choisir");
    assert_eq!(f.date, date!(2027 - 10 - 01));
    assert_eq!(f.signaux.len(), 1, "{:?}", f.signaux);
    assert_eq!(
        code(recevoir(p, &m.ctx, &DemandeArrivees::default(), &accepter(&f)).await),
        "NIVEAU_A_CHOISIR"
    );
    // Connue ici, sans être inscrite dans cette année : jamais au niveau de l'an passé d'office.
    let connue = DemandeRecevoir {
        connu: Some(EleveId(
            sqlx::query_scalar::<_, uuid::Uuid>("SELECT eleve_id FROM inscription WHERE id = $1")
                .bind(m.eleves[0].0)
                .fetch_one(p)
                .await
                .expect("élève"),
        )),
        niveau: None,
        serie: None,
        ..accepter(&f)
    };
    assert_eq!(
        code(recevoir(p, &m.ctx, &DemandeArrivees::default(), &connue).await),
        "NIVEAU_A_CHOISIR"
    );
    let e = recu(
        p,
        m,
        &DemandeRecevoir {
            niveau: Some("7E".into()),
            ..accepter(&f)
        },
    )
    .await;
    // Les deux années ouvertes se voient ; la ligne dit la sienne.
    assert_eq!(e.lignes.len(), 1);
    assert!(
        e.lignes[0].detail.ends_with("2027-2028"),
        "{}",
        e.lignes[0].detail
    );
    let r = e.ouvrir.expect("fiche");
    let v = fiche(p, m, r).await;
    assert_eq!(
        v.aide_notes.as_deref(),
        Some("Notes d'une année passée : elles ne comptent pas cette année.")
    );
    assert_eq!(v.matieres.len(), 1, "elles se lisent");
    assert_eq!(compter(p, "SELECT count(*) FROM note_recue").await, 0);
    // Le même niveau que l'an passé : il redouble.
    retirer(p, &m.ctx, &DemandeArrivees::default(), r)
        .await
        .expect("retirer");
    recu(
        p,
        m,
        &DemandeRecevoir {
            niveau: Some("CM2".into()),
            ..accepter(&f)
        },
    )
    .await;
    assert_eq!(
        compter(
            p,
            "SELECT count(*) FROM inscription WHERE redoublant AND deleted_at IS NULL"
        )
        .await,
        1
    );
    t.accueil.fermer().await;
}

/// Pas d'année où recevoir : l'aperçu dit laquelle ouvrir.
#[sqlx::test(migrations = false)]
async fn l_annee_a_ouvrir(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let dit = |d: DossierTransfert| async move {
        let f = feuille(p, m, &d).await;
        assert!(f.annee.is_none());
        f.empeche.expect("empêché")
    };
    let mut futur = t.dossier.clone();
    futur.annee = "2027-2028".into();
    assert_eq!(
        dit(futur).await,
        "Cet exeat est de l'année 2027-2028 : ouvrir d'abord cette année-là."
    );
    decider_d_office(p).await;
    cloturer_d_office(p, m.annee.0).await;
    assert_eq!(
        dit(t.dossier.clone()).await,
        "L'année de cet exeat est finie ici : ouvrir d'abord la suivante."
    );
    let e = tout(p, m).await;
    assert!(!e.peut_recevoir && e.bloque.is_none());
    t.accueil.fermer().await;
}

/// Entre deux années : la décision du dossier donne le niveau (D-046 point 5).
#[sqlx::test(migrations = false)]
async fn le_dossier_de_fin_d_annee(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    decider_d_office(&pool).await;
    let bah = t.origine.eleves[0];
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = 'admis', moyenne_annuelle = 12.5,
                    niveau_suivant_id = (SELECT id FROM niveau WHERE code = '7E')
              WHERE inscription_id = '{}'",
            bah.0
        ),
    )
    .await;
    cloturer_d_office(&pool, t.origine.annee.0).await;
    let d: DossierFinAnnee = dossier_de_fin_d_annee(&pool, &t.origine.ctx, bah)
        .await
        .expect("dossier");
    let f = feuille(p, m, &d).await;
    assert_eq!(
        f.empeche.as_deref(),
        Some("Ce dossier est pour l'année 2027-2028 : ouvrir d'abord cette année-là.")
    );
    let apres = annee_d_apres(p, m).await;
    let le = date!(2027 - 10 - 04);
    let f = preparer(p, &m.ctx, &fichier(&d), None, le)
        .await
        .expect("aperçu");
    assert_eq!(
        (f.annee, f.niveau.as_str(), f.date),
        (Some(apres), "7E", le)
    );
    assert_eq!(ligne(&f.lignes, "Moyenne de l'année"), "12,50");
    assert_eq!(ligne(&f.lignes, "Décision"), "CM2 : admise en 7ème Année");
    // Bah est déjà connue ici, sans être inscrite dans la nouvelle année.
    assert_eq!(f.semblables.len(), 1);
    assert!(!f.semblables[0].inscrit);
    let e = recu(
        p,
        m,
        &DemandeRecevoir {
            connu: Some(f.semblables[0].eleve),
            ..accepter(&f)
        },
    )
    .await;
    let r = e.ouvrir.expect("fiche");
    let v = fiche(p, m, r).await;
    assert_eq!(v.eleve, f.semblables[0].eleve, "la fiche d'ici");
    assert_eq!(ligne(&v.lignes, "Année d'avant"), "2026-2027, CM2 : admise");
    assert!(
        v.lignes.iter().any(|l| l.titre == "Contact"),
        "D25 : repris"
    );
    assert_eq!(
        feuille(p, m, &d).await.deja,
        Some(r),
        "déjà reçu, son dossier s'ouvre"
    );
    let avant = inscriptions(p).await;
    retirer(p, &m.ctx, &DemandeArrivees::default(), r)
        .await
        .expect("retirer");
    assert_eq!(inscriptions(p).await, avant - 1);
    // Sans niveau suivant : il se choisit, sauf pour l'élève déjà inscrite, qui garde le sien.
    let mut muet = d.clone();
    muet.niveau_suivant = None;
    let f = preparer(p, &m.ctx, &fichier(&muet), None, le)
        .await
        .expect("aperçu");
    let connue = f.semblables[0].eleve;
    let demande = DemandeRecevoir {
        connu: Some(connue),
        niveau: None,
        serie: None,
        ..accepter(&f)
    };
    let vue = DemandeArrivees::default();
    let essai = || recevoir(p, &m.ctx, &vue, &demande);
    assert_eq!(code(essai().await), "NIVEAU_A_CHOISIR");
    assert_eq!(inscriptions(p).await, avant - 1, "rien d'écrit");
    inscrire_en(p, m, apres, connue, "7E").await;
    let v = fiche(p, m, essai().await.expect("rejoint").ouvrir.expect("fiche")).await;
    assert_eq!(v.eleve, connue);
    assert_eq!(inscriptions(p).await, avant, "aucune autre inscription");
    // En attente de son examen : l'ancienne école refera le dossier.
    let mut attente = serde_json::to_value(&d).expect("json");
    attente["decision"] = "en_attente_examen".into();
    assert_eq!(
        code(preparer(p, &m.ctx, &attente.to_string(), None, le).await),
        "DECISION_EN_ATTENTE"
    );
    t.accueil.fermer().await;
}

/// Chacun ses droits : le contact demande « gérer les élèves ».
#[sqlx::test(migrations = false)]
async fn les_droits(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let f = feuille(p, m, &t.dossier).await;
    let vue = DemandeArrivees::default();
    let interdit = |x: Famille| assert_eq!(x, Famille::Interdit);
    interdit(
        ecran_arrivees(p, &m.prof, &vue)
            .await
            .expect_err("prof")
            .famille(),
    );
    interdit(
        preparer(p, &m.prof, &f.dossier, None, LE)
            .await
            .expect_err("prof")
            .famille(),
    );
    interdit(
        recevoir(p, &m.prof, &vue, &accepter(&f))
            .await
            .expect_err("prof")
            .famille(),
    );
    // Une personne des transferts qui ne gère pas les élèves.
    let clerc = membre(p, &m.ctx, "622000777", "secretaire").await;
    ajuster_permission(p, &m.ctx, "secretaire", "eleve.gerer", false)
        .await
        .expect("retirer un droit");
    let g = preparer(p, &clerc, &f.dossier, None, LE)
        .await
        .expect("aperçu");
    assert!(g.liens.is_empty(), "pas de contact à noter");
    let avant = inscriptions(p).await;
    let e = recevoir(
        p,
        &clerc,
        &vue,
        &DemandeRecevoir {
            tuteur: Some(mere()),
            ..accepter(&f)
        },
    )
    .await
    .expect_err("contact");
    interdit(e.famille());
    assert_eq!(inscriptions(p).await, avant, "refusé = rien d'écrit");
    // Le service garde lui-même ses droits, sans compter sur l'écran.
    interdit(
        recevoir_exeat(p, &m.prof, m.annee, &t.dossier, &Entree::default())
            .await
            .expect_err("prof")
            .famille(),
    );
    assert_eq!(inscriptions(p).await, avant);
    let e = recevoir(p, &clerc, &vue, &accepter(&f))
        .await
        .expect("reçu");
    let r = e.ouvrir.expect("fiche");
    interdit(voir(p, &m.prof, r).await.expect_err("prof").famille());
    interdit(
        retirer(p, &m.prof, &vue, r)
            .await
            .expect_err("prof")
            .famille(),
    );
    interdit(
        retirer_reception(p, &m.prof, r)
            .await
            .expect_err("prof")
            .famille(),
    );
    let Reception::Exeat(id) = r else {
        panic!("exeat")
    };
    interdit(
        noter_vu(p, &m.prof, &vue, id, true)
            .await
            .expect_err("prof")
            .famille(),
    );
    interdit(
        remplacer_dossier(p, &m.prof, id, &t.dossier)
            .await
            .expect_err("prof")
            .famille(),
    );
    assert_eq!(
        compter(
            p,
            "SELECT count(*) FROM transfert_recu WHERE deleted_at IS NULL AND vu_le IS NULL"
        )
        .await,
        1,
        "ni vu, ni retiré, ni remplacé"
    );
    t.accueil.fermer().await;
}

/// L'inscription qu'un dossier a créée ne disparaît plus une fois l'année commencée.
#[sqlx::test(migrations = false)]
async fn ce_qui_retient_l_eleve(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    ouvrir_la_caisse(p, m).await;
    let vue = DemandeArrivees::default();
    let r = recu(p, m, &avec_mere(&feuille(p, m, &t.dossier).await))
        .await
        .ouvrir
        .expect("fiche");
    let i = fiche(p, m, r).await.inscription;
    let essai = || async { code(retirer(p, &m.ctx, &vue, r).await) };

    // Payé : le reçu d'abord.
    let frais: uuid::Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(p)
        .await
        .expect("frais");
    let paye = encaisser(
        p,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(LE),
            montant: 50_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Soumah Kadiatou".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais: FraisId(frais),
                montant: 50_000,
            }],
        },
    )
    .await
    .expect("encaissé");
    assert_eq!(essai().await, "RECEPTION_PAYEE");
    let version: i64 = sqlx::query_scalar("SELECT version FROM paiement WHERE id = $1")
        .bind(paye.id.0)
        .fetch_one(p)
        .await
        .expect("version");
    coeur::finances::caisse::annuler_paiement(p, &m.ctx, paye.id, version, "Erreur")
        .await
        .expect("annuler le reçu");

    // Noté ici : c'est un départ.
    placer(p, m, i, m.cm2a).await;
    let devoir = evaluation(p, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 25)).await;
    noter(p, &m.ctx, devoir, &[notee(i, "10")]).await;
    assert_eq!(essai().await, "RECEPTION_COMMENCEE");
    assert!(
        fiche(p, m, r).await.retirer.is_some(),
        "le refus dit pourquoi, le bouton reste"
    );
    // Parti : plus rien à défaire, et la liste le dit.
    quitter(
        p,
        &m.ctx,
        i,
        StatutInscription::Abandon,
        Some(date!(2026 - 12 - 01)),
    )
    .await
    .expect("départ");
    assert_eq!(essai().await, "ELEVE_PARTI");
    let e = tout(p, m).await;
    assert_eq!(e.lignes[0].etat, "Repartie");
    assert_eq!(nombre(&e, GroupeArrivee::ACompleter), "0");
    assert!(fiche(p, m, r).await.retirer.is_none());
    // Reparti avant d'avoir une classe : plus rien à compléter pour lui.
    let dossier = note_et_exeat(&pool, &t.origine, t.origine.eleves[0], "16").await;
    let r = recu(p, m, &accepter(&feuille(p, m, &dossier).await))
        .await
        .ouvrir
        .expect("fiche");
    assert_eq!(nombre(&tout(p, m).await, GroupeArrivee::ACompleter), "1");
    quitter(
        p,
        &m.ctx,
        fiche(p, m, r).await.inscription,
        StatutInscription::Abandon,
        Some(date!(2026 - 12 - 01)),
    )
    .await
    .expect("départ");
    assert_eq!(nombre(&tout(p, m).await, GroupeArrivee::ACompleter), "0");
    // Et la base garde ce qui a été reçu.
    for sql in [
        "UPDATE note_recue SET valeur = 20",
        "UPDATE transfert_recu SET code = 'x'",
        "UPDATE transfert_recu SET rejoint = true",
        "UPDATE absence_recue SET justifiee = true, deleted_at = now()",
    ] {
        assert_eq!(refus(p, sql).await.code(), "RECU_FIGE", "{sql}");
    }
    t.accueil.fermer().await;
}

/// Ce que le cloud a trouvé : une carte, des phrases, « c'est vu », ou le dossier d'origine.
#[sqlx::test(migrations = false)]
async fn le_controle_du_cloud(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let vue = DemandeArrivees::default();
    // 14 devenu 19 en route.
    let mut change = t.dossier.clone();
    change.notes[0].valeur = Some(c(1900));
    let r = recu(p, m, &avec_mere(&feuille(p, m, &change).await))
        .await
        .ouvrir
        .expect("fiche");
    let Reception::Exeat(id) = r else {
        panic!("exeat")
    };
    let ecarts =
        serde_json::to_string(&coeur::scolarite::transferts::comparer(&change, &t.dossier))
            .expect("json");
    let controler = |recu: uuid::Uuid, conforme: bool, ecarts: String, annule: bool| async move {
        executer(
            p,
            &format!(
                "INSERT INTO controle_transfert (id, ecole_id, annee_scolaire_id, transfert_recu_id,
                                                 conforme, ecarts, annule_a_l_origine)
                 SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, id, {conforme}, '{}', {annule}
                   FROM transfert_recu WHERE id = '{recu}'",
                ecarts.replace('\'', "''")
            ),
        )
        .await;
    };
    controler(id.0, false, ecarts, false).await;
    let e = tout(p, m).await;
    assert_eq!(nombre(&e, GroupeArrivee::AVerifier), "1");
    assert_eq!(
        (e.lignes[0].etat.as_str(), e.lignes[0].ton),
        ("À vérifier", "alerte")
    );
    let carte = |a: coeur::accueil::Aujourdhui| {
        a.cartes
            .into_iter()
            .find(|c| c.code == "dossiers_a_verifier")
            .map(|c| (c.nombre, c.ecran))
    };
    let jour = || async { aujourdhui(p, &m.ctx, LE).await.expect("aujourd'hui") };
    assert_eq!(carte(jour().await), Some((1, "eleves.arrivee")));
    let controle = fiche(p, m, r).await.controle.expect("contrôle");
    assert_eq!(
        controle.titre,
        "Ce dossier n'est pas celui de l'ancienne école"
    );
    assert_eq!(
        controle.lignes,
        ["Mathématiques, 15/10/2026 : 19 dans ce dossier, 14 à l'ancienne école."]
    );
    assert!(!controle.vu);
    assert!(
        !controle.peut_reprendre,
        "sans liaison, rien à demander au cloud"
    );
    // Vu : plus à vérifier, l'écart reste écrit ; et cela se reprend.
    let e = noter_vu(p, &m.ctx, &vue, id, true).await.expect("vu");
    assert_eq!(nombre(&e, GroupeArrivee::AVerifier), "0");
    assert_eq!(carte(jour().await), None);
    assert!(fiche(p, m, r).await.controle.expect("contrôle").vu);
    noter_controle_vu(p, &m.ctx, id, false)
        .await
        .expect("à revoir");
    assert_eq!(carte(jour().await), Some((1, "eleves.arrivee")));

    // Le dossier d'origine le remplace : même inscription, bonne note, plus rien à vérifier.
    let i = fiche(p, m, r).await.inscription;
    let mut autre = t.dossier.clone();
    autre.transfert = domaine::id::TransfertId::nouveau();
    assert_eq!(
        code(remplacer_dossier(p, &m.ctx, id, &autre).await),
        "AUTRE_EXEAT"
    );
    let nouveau = remplacer_dossier(p, &m.ctx, id, &t.dossier)
        .await
        .expect("remplacé");
    let r = Reception::Exeat(nouveau);
    let v = fiche(p, m, r).await;
    assert_eq!(v.inscription, i);
    assert!(v.controle.is_none() && v.matieres[0].texte.ends_with("14/20"));
    let valeurs: Vec<i64> =
        sqlx::query_scalar("SELECT (valeur * 100)::int8 FROM note_recue WHERE deleted_at IS NULL")
            .fetch_all(p)
            .await
            .expect("notes");
    assert_eq!(valeurs, [1400]);

    // Conforme, mais annulé à l'origine ; puis une note ajoutée depuis.
    controler(nouveau.0, true, "[]".into(), true).await;
    let controle = fiche(p, m, r).await.controle.expect("contrôle");
    assert_eq!(controle.titre, "Exeat annulé par l'ancienne école");
    assert_eq!(controle.ton, "alerte");
    executer(
        p,
        "UPDATE controle_transfert SET annule_a_l_origine = false WHERE conforme",
    )
    .await;
    assert!(fiche(p, m, r).await.controle.is_none());
    placer(p, m, i, m.cm2a).await;
    executer(
        p,
        r#"UPDATE controle_transfert SET ecarts = '[{"nature":"ajoutee_a_l_origine","matiere":"Français","date":"2026-11-05","valeur":900}]' WHERE conforme"#,
    )
    .await;
    let controle = fiche(p, m, r).await.controle.expect("contrôle");
    assert_eq!(
        (controle.titre, controle.ton),
        ("L'ancienne école a noté depuis", "attention")
    );
    assert_eq!(
        controle.lignes,
        ["Français, 05/11/2026 : 9 à l'ancienne école, pas dans ce dossier."]
    );
    t.accueil.fermer().await;
}

/// Une matière que l'école n'enseigne pas, ou que son référentiel ne connaît pas encore : elle se
/// lit, sans compter. Un trimestre déjà clôturé ici est dit.
#[sqlx::test(migrations = false)]
async fn ce_qui_ne_compte_pas(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let ailleurs: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM matiere WHERE code NOT IN ('MATH', 'FR') ORDER BY code LIMIT 1",
    )
    .fetch_one(p)
    .await
    .expect("matière");
    let mut d = t.dossier.clone();
    let mut hors = d.notes[0].clone();
    hors.matiere = ailleurs;
    hors.matiere_libelle = "Poterie".into();
    let mut inconnue = d.notes[0].clone();
    inconnue.matiere = uuid::Uuid::now_v7();
    inconnue.matiere_libelle = "Tissage".into();
    d.notes.extend([hors, inconnue]);
    let f = feuille(p, m, &d).await;
    assert_eq!(
        f.signaux,
        [
            "Pas au programme de ce niveau ici : Poterie, Tissage. Ces notes se lisent dans le dossier, sans compter."
        ]
    );
    let comptent = "Ses notes comptent ici, avec les coefficients de l'école.";
    assert!(f.contenu.iter().any(|c| c == comptent));
    // Sans aucune matière d'ici, l'aperçu ne promet rien.
    let mut poterie = d.clone();
    poterie.notes.retain(|n| n.matiere_libelle == "Poterie");
    let g = feuille(p, m, &poterie).await;
    assert!(!g.contenu.iter().any(|c| c == comptent), "{:?}", g.contenu);
    cloturer_periode(p, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let f = feuille(p, m, &d).await;
    assert!(
        !f.contenu.iter().any(|c| c == comptent),
        "toutes ses notes sont d'un trimestre clos : {:?}",
        f.contenu
    );
    assert_eq!(f.signaux.len(), 2, "{:?}", f.signaux);
    assert!(
        f.signaux[1].starts_with("Déjà fini ici : 1er trimestre."),
        "{}",
        f.signaux[1]
    );
    let r = recu(p, m, &accepter(&f)).await.ouvrir.expect("fiche");
    assert_eq!(
        compter(p, "SELECT count(*) FROM note_recue").await,
        2,
        "celle du référentiel inconnu reste au dossier"
    );
    let v = fiche(p, m, r).await;
    assert_eq!(
        v.aide_notes.as_deref(),
        Some(
            "Elles se lisent ici, sans bulletin de l'école : 1er trimestre déjà fini à son arrivée."
        )
    );
    let hors: Vec<_> = v
        .matieres
        .iter()
        .map(|l| (l.titre.as_str(), l.hors))
        .collect();
    assert_eq!(
        hors,
        [
            ("Mathématiques", false),
            ("Poterie", true),
            ("Tissage", true)
        ]
    );
    t.accueil.fermer().await;
}

/// Chercher par nom, par matricule ou par ancienne école ; par classe.
#[sqlx::test(migrations = false)]
async fn chercher_une_arrivee(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let e = recu(p, m, &avec_mere(&feuille(p, m, &t.dossier).await)).await;
    let i = fiche(p, m, e.ouvrir.expect("fiche")).await.inscription;
    let keita = eleve(
        &pool,
        &t.origine.ctx,
        t.origine.annee,
        "Keita",
        t.origine.cm2b,
    )
    .await;
    let d = exeat(&pool, &t.origine, keita).await;
    recu(p, m, &accepter(&feuille(p, m, &d).await)).await;
    placer(p, m, i, m.cm2b).await;
    let combien = |texte: &'static str, classe| async move {
        let e = ecran_arrivees(
            p,
            &m.ctx,
            &DemandeArrivees {
                texte: Some(texte.into()),
                classe,
                ..DemandeArrivees::default()
            },
        )
        .await
        .expect("écran");
        (e.lignes.len(), e.vide.is_some())
    };
    assert_eq!(combien("", None).await, (2, false));
    assert_eq!(combien("SOUMAH aïs", None).await, (1, false));
    assert_eq!(combien("kankan", None).await, (2, false));
    assert_eq!(combien("personne", None).await, (0, true));
    assert_eq!(combien("", Some(m.cm2b)).await, (1, false));
    let e = tout(p, m).await;
    assert_eq!(e.classes.len(), 1, "les classes des élèves reçus");
    assert!(
        e.lignes[0].nom_affiche.starts_with("KEITA"),
        "le dernier reçu d'abord"
    );
    let matricule = e.lignes[1]
        .detail
        .rsplit(" · ")
        .next()
        .expect("matricule")
        .to_owned();
    let e = ecran_arrivees(
        p,
        &m.ctx,
        &DemandeArrivees {
            texte: Some(matricule),
            ..DemandeArrivees::default()
        },
    )
    .await
    .expect("écran");
    assert_eq!(e.lignes.len(), 1);
    t.accueil.fermer().await;
}

/// Deux postes à la fois : un dossier se reçoit une fois, se retire une fois, et une caisse qui
/// encaisse au même moment gagne ou attend.
#[sqlx::test(migrations = false)]
async fn deux_postes_a_la_fois(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let vue = DemandeArrivees::default();
    let avant = inscriptions(p).await;
    for tour in 0..4 {
        let d = accepter(&feuille(p, m, &t.dossier).await);
        let (a, b) = tokio::join!(recevoir(p, &m.ctx, &vue, &d), recevoir(p, &m.ctx, &vue, &d));
        let (oui, non) = match (a, b) {
            (Ok(x), Err(e)) | (Err(e), Ok(x)) => (x, e),
            (a, b) => panic!("tour {tour} : {a:?} / {b:?}"),
        };
        assert_eq!(non.code(), "TRANSFERT_DEJA_RECU", "tour {tour}");
        assert_eq!(inscriptions(p).await, avant + 1);
        let r = oui.ouvrir.expect("fiche");
        let (a, b) = tokio::join!(
            retirer_reception(p, &m.ctx, r),
            retirer_reception(p, &m.ctx, r)
        );
        assert_eq!(
            (a.is_ok() as u8) + (b.is_ok() as u8),
            1,
            "tour {tour} : {a:?} / {b:?}"
        );
        assert_eq!(inscriptions(p).await, avant, "tour {tour}");
    }
    // Un dossier qui a rejoint une élève déjà là : le second retrait attend, puis ne trouve plus rien.
    let dossier = note_et_exeat(&pool, &t.origine, t.origine.eleves[0], "16").await;
    let f = feuille(p, m, &dossier).await;
    let d = DemandeRecevoir {
        connu: Some(f.semblables[0].eleve),
        ..accepter(&f)
    };
    let r = recu(p, m, &d).await.ouvrir.expect("fiche");
    let mut verrou = p.begin().await.expect("transaction");
    sqlx::query("SELECT 1 FROM inscription WHERE id = $1 FOR UPDATE")
        .bind(m.eleves[0].0)
        .execute(&mut *verrou)
        .await
        .expect("verrou");
    let (a, b, ()) = tokio::join!(
        retirer_reception(p, &m.ctx, r),
        retirer_reception(p, &m.ctx, r),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            verrou.commit().await.expect("lâcher");
        }
    );
    assert_eq!(
        (a.is_ok() as u8) + (b.is_ok() as u8),
        1,
        "une seule personne le retire : {a:?} / {b:?}"
    );
    t.accueil.fermer().await;
}

/// Parti en novembre, revenu en janvier : le dossier du retour rapporte ses notes d'ici avec
/// celles de l'autre école. Elles comptent une fois, et l'élève retrouve son matricule.
#[sqlx::test(migrations = false)]
async fn l_eleve_qui_revient(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m, o) = (t.pool(), &t.ici, &t.origine);
    let r = recu(p, m, &avec_mere(&feuille(p, m, &t.dossier).await))
        .await
        .ouvrir
        .expect("fiche");
    let i = fiche(p, m, r).await.inscription;
    placer(p, m, i, m.cm2a).await;
    let devoir = evaluation(p, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 25)).await;
    noter(p, &m.ctx, devoir, &[notee(i, "10")]).await;
    let x = emettre_transfert(
        p,
        &m.ctx,
        &DemandeExeat {
            inscription: i,
            date: Some(date!(2027 - 01 - 10)),
            motif: None,
            destination: None,
        },
    )
    .await
    .expect("exeat du retour");
    let retour = dossier_de_transfert(p, &m.ctx, x.id)
        .await
        .expect("dossier");
    assert_eq!(retour.notes.len(), 2);

    let matricule = |i: InscriptionId| {
        let pool = &pool;
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT m.matricule FROM matricule_ecole m
                   JOIN inscription i ON i.eleve_id = m.eleve_id AND i.ecole_id = m.ecole_id
                  WHERE i.id = $1",
            )
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("matricule")
        }
    };
    let avant = matricule(t.soumah).await;
    let f = preparer(
        &pool,
        &o.ctx,
        &fichier(&retour),
        None,
        date!(2027 - 01 - 12),
    )
    .await
    .expect("aperçu");
    assert_eq!(
        f.signaux,
        [
            "SOUMAH Aïssatou est déjà passée par l'école (CM2 A, 2026-2027) : elle retrouve son matricule.",
            // Le trimestre finit le 20 décembre : revenue en janvier, elle n'aura pas ce bulletin ici.
            "Déjà fini ici : 1er trimestre. Ses notes d'alors se lisent dans le dossier, sans bulletin de l'école."
        ]
    );
    assert!(f.semblables.is_empty() && f.rejoint.is_none());
    let r = recu(&pool, o, &avec_mere(&f)).await.ouvrir.expect("fiche");
    let i = fiche(&pool, o, r).await.inscription;
    assert_ne!(i, t.soumah, "une nouvelle inscription, l'ancienne reste");
    assert_eq!(matricule(i).await, avant);
    placer(&pool, o, i, o.cm2a).await;
    let moyennes = moyennes_provisoires(&pool, &o.ctx, o.cm2a, o.t1)
        .await
        .expect("moyennes");
    let elle = moyennes
        .eleves
        .iter()
        .find(|e| e.inscription == i)
        .expect("Soumah");
    assert_eq!(
        elle.moyenne_generale,
        Some(c(1200)),
        "14 et 10, une fois chacune"
    );
    let dit = fiche(&pool, o, r).await.aide_notes.expect("ses notes");
    assert_eq!(
        dit,
        "Elles se lisent ici, sans bulletin de l'école : 1er trimestre déjà fini à son arrivée."
    );
    t.accueil.fermer().await;
}

/// Un bulletin fait avant le dossier ne contient pas ses notes ; fait après, il les contient, et
/// retirer le dossier ne le change pas.
#[sqlx::test(migrations = false)]
async fn le_bulletin_avant_ou_apres_le_dossier(pool: PgPool) {
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let dossier = note_et_exeat(&pool, &t.origine, t.origine.eleves[0], "16").await;
    let rejoindre = || async {
        let f = feuille(p, m, &dossier).await;
        let d = DemandeRecevoir {
            connu: Some(f.semblables[0].eleve),
            ..accepter(&f)
        };
        (f, recu(p, m, &d).await.ouvrir.expect("fiche"))
    };
    let compte = "Elles comptent dans ses moyennes, avec les coefficients de l'école.";
    // Elle est peut-être là depuis la rentrée : en janvier, l'aperçu ne dit pas le trimestre fini.
    let janvier = preparer(p, &m.ctx, &fichier(&dossier), None, date!(2027 - 01 - 12))
        .await
        .expect("aperçu");
    assert!(janvier.semblables[0].inscrit);
    assert!(janvier.signaux.is_empty(), "{:?}", janvier.signaux);
    let (_, r) = rejoindre().await;
    let v = fiche(p, m, r).await;
    assert_eq!(v.aide_notes.as_deref(), Some(compte));
    assert!(!v.retirer.expect("retirer").contains("bulletin"));
    cloturer_periode(p, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let v = fiche(p, m, r).await;
    assert_eq!(v.aide_notes.as_deref(), Some(compte), "il les contient");
    assert!(
        v.retirer
            .expect("retirer")
            .ends_with("Un bulletin déjà fait ne change pas : rouvrir la période pour le refaire.")
    );
    retirer(p, &m.ctx, &DemandeArrivees::default(), r)
        .await
        .expect("retiré");
    // Le même dossier, reçu cette fois après la clôture.
    let (f, r) = rejoindre().await;
    assert!(
        f.signaux
            .iter()
            .any(|s| s.starts_with("Déjà fini ici : 1er trimestre.")),
        "{:?}",
        f.signaux
    );
    assert_eq!(
        fiche(p, m, r).await.aide_notes.as_deref(),
        Some(
            "Elles se lisent ici, sans bulletin de l'école : 1er trimestre déjà fini quand ce dossier est arrivé."
        )
    );
    t.accueil.fermer().await;
}

/// B51, D-112 : reçue avec son dossier alors qu'elle était déjà inscrite ici. La fiche que
/// l'autre école connaît reste, même plus récente ; la ligne d'ici, avec sa classe, garde le
/// dossier et ses notes. Retirer ensuite le dossier ne la fait plus partir.
#[sqlx::test(migrations = false)]
async fn son_dossier_rejoint_sa_fiche_d_ici(pool: PgPool) {
    use coeur::scolarite::fusion::{DemandeReunion, reunir_fiches};
    let t = deux_ecoles(&pool).await;
    let (p, m) = (t.pool(), &t.ici);
    let locale = eleve(p, &m.ctx, m.annee, "Soumah", m.cm2a).await;
    let f = feuille(p, m, &t.dossier).await;
    let r = recu(p, m, &avec_mere(&f)).await.ouvrir.expect("sa fiche");
    let eleve_de = |i: InscriptionId| {
        let p = p.clone();
        async move {
            EleveId(
                sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
                    .bind(i.0)
                    .fetch_one(&p)
                    .await
                    .expect("élève"),
            )
        }
    };
    let locale_eleve = eleve_de(locale).await;
    let d = DemandeReunion {
        eleves: [locale_eleve, t.dossier.eleve.id],
        choix: Default::default(),
        malgre_ecart: false,
    };
    let x = reunir_fiches(p, &m.ctx, &d).await.expect("réunir");
    assert_eq!(
        x.eleve_garde, t.dossier.eleve.id,
        "celle que Kankan connaît"
    );
    assert_eq!(
        x.bilan.annees_en_double[0].gardee.classe.as_deref(),
        Some("CM2 A")
    );
    assert_eq!(x.bilan.tuteurs_repris, ["Kadiatou Soumah"]);
    assert_eq!(eleve_de(locale).await, t.dossier.eleve.id);
    for table in ["note_recue", "absence_recue", "transfert_recu"] {
        let n = compter(
            p,
            &format!(
                "SELECT count(*) FROM {table} WHERE deleted_at IS NULL AND inscription_id = '{}'",
                locale.0
            ),
        )
        .await;
        assert_eq!(n, 1, "{table}");
    }
    let v = fiche(p, m, r).await;
    assert_eq!(v.matieres.len(), 1);
    retirer(p, &m.ctx, &DemandeArrivees::default(), r)
        .await
        .expect("retirer");
    let encore = format!(
        "SELECT count(*) FROM inscription WHERE id = '{}' AND deleted_at IS NULL AND statut = 'inscrit'",
        locale.0
    );
    assert_eq!(compter(p, &encore).await, 1);
    t.accueil.fermer().await;
}
