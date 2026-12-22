//! T7 TR1 : transferts entre écoles (D26, D33, D-044). Deux bases : l'école d'origine (celle
//! du test) et l'école d'accueil, à côté, comme deux serveurs d'école qui ne se voient pas.

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::evaluation::bulletins::{BulletinVue, bulletins};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::scolarite::eleves::quitter;
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::scolarite::transferts::{
    DemandeExeat, DemandeReception, DossierTransfert, annuler_transfert, dossier_de_transfert,
    emettre_transfert, recevoir_transfert, recu_de, transferts,
};
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use commun::notes::{Monde, c, code, eleve, evaluation, notee, noter, preparer};
use commun::{compter, executer, id, refus};
use domaine::enums::{DemiJournee, LienTutelle, StatutInscription, TypeAbsence};
use domaine::id::InscriptionId;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use time::Date;
use time::macros::date;

/// Une seconde base d'école, à côté de celle du test : supprimée par `fermer`.
struct Accueil {
    pool: PgPool,
    nom: String,
    admin: PgPool,
}

impl Accueil {
    async fn ouvrir(voisine: &PgPool) -> Accueil {
        let nom = format!("_sqlx_test_annexe_{}", id().simple());
        executer(voisine, &format!("CREATE DATABASE {nom}")).await;
        let options = voisine.connect_options().as_ref().clone().database(&nom);
        let pool = PgPoolOptions::new()
            .max_connections(6)
            .connect_with(options)
            .await
            .expect("connexion à la base d'accueil");
        Accueil {
            pool,
            nom,
            admin: voisine.clone(),
        }
    }

    async fn fermer(self) {
        self.pool.close().await;
        executer(
            &self.admin,
            &format!("DROP DATABASE {} WITH (FORCE)", self.nom),
        )
        .await;
    }
}

async fn exeat(
    pool: &PgPool,
    m: &Monde,
    i: InscriptionId,
    jour: Date,
) -> coeur::scolarite::transferts::Exeat {
    emettre_transfert(
        pool,
        &m.ctx,
        &DemandeExeat {
            inscription: i,
            date: Some(jour),
            motif: Some("Mutation du père à Kankan".into()),
            destination: Some("École de Kankan".into()),
        },
    )
    .await
    .expect("exeat")
}

fn reception(m: &Monde, dossier: &DossierTransfert) -> DemandeReception {
    DemandeReception {
        annee: m.annee,
        dossier: dossier.clone(),
        niveau: None,
        serie: None,
        date_entree: None,
    }
}

fn absent(i: InscriptionId) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre: TypeAbsence::Absence,
        minutes_retard: None,
        heure_depart: None,
        commentaire: None,
    }
}

fn de(liste: &[BulletinVue], i: InscriptionId) -> BulletinVue {
    liste
        .iter()
        .find(|b| b.inscription == i)
        .expect("bulletin")
        .clone()
}

async fn statut_de(pool: &PgPool, i: InscriptionId) -> (String, Option<Date>) {
    sqlx::query_as("SELECT statut, date_sortie FROM inscription WHERE id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("inscription")
}

/// D26, D33 : l'origine émet l'exeat et le dossier ; l'accueil le reçoit sans se connecter
/// à l'origine. L'élève garde sa fiche ; ses notes et absences comptent à l'accueil, avec
/// ses coefficients ; rien des tuteurs ne part.
#[sqlx::test(migrations = false)]
async fn exeat_dossier_et_reception(pool: PgPool) {
    let a = preparer(&pool).await;
    let bah = a.eleves[0];
    let devoir = evaluation(&pool, &a.ctx, a.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &a.ctx, devoir, &[notee(bah, "14")]).await;
    let b = faire_l_appel(
        &pool,
        &a.ctx,
        Quand::Rattrapage(date!(2026 - 11 - 02)),
        &DemandeAppel {
            classe: a.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![absent(bah)],
        },
    )
    .await
    .expect("appel");
    assert!(b.refus.is_empty(), "{:?}", b.refus);

    let x = exeat(&pool, &a, bah, date!(2026 - 11 - 10)).await;
    assert!(
        x.code.starts_with("TR-") && x.code.ends_with("-2026-0001"),
        "{}",
        x.code
    );
    assert_eq!(
        statut_de(&pool, bah).await,
        ("transfere".to_owned(), Some(date!(2026 - 11 - 10)))
    );
    let dossier = dossier_de_transfert(&pool, &a.ctx, x.id)
        .await
        .expect("dossier");
    assert_eq!((dossier.notes.len(), dossier.niveau.as_str()), (1, "CM2"));
    assert_eq!(dossier.absences.as_ref().map(Vec::len), Some(1));
    // Jamais les tuteurs (ni leur nom ni leur prénom) dans le dossier.
    let texte = serde_json::to_string(&dossier).expect("json");
    assert!(!texte.contains("Mariama"), "{texte}");
    assert_eq!(
        dossier_de_transfert(&pool, &a.prof, x.id)
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );
    // L'origine ne reçoit pas son propre dossier.
    assert_eq!(
        code(recevoir_transfert(&pool, &a.ctx, &reception(&a, &dossier)).await),
        "TRANSFERT_MEME_ECOLE"
    );

    let accueil = Accueil::ouvrir(&pool).await;
    let b = preparer(&accueil.pool).await;
    let mut mauvais = dossier.clone();
    mauvais.format = 2;
    assert_eq!(
        code(recevoir_transfert(&accueil.pool, &b.ctx, &reception(&b, &mauvais)).await),
        "DOSSIER_FORMAT_INCONNU"
    );
    let mut mauvais = dossier.clone();
    mauvais.annee = "2025-2026".into();
    assert_eq!(
        code(recevoir_transfert(&accueil.pool, &b.ctx, &reception(&b, &mauvais)).await),
        "ANNEE_DIFFERENTE"
    );
    let mut tot = reception(&b, &dossier);
    tot.date_entree = Some(date!(2026 - 11 - 09));
    assert_eq!(
        code(recevoir_transfert(&accueil.pool, &b.ctx, &tot).await),
        "ENTREE_AVANT_EXEAT"
    );
    let mut faux = dossier.clone();
    faux.notes[0].valeur = Some(c(2500));
    assert_eq!(
        code(recevoir_transfert(&accueil.pool, &b.ctx, &reception(&b, &faux)).await),
        "DOSSIER_INVALIDE"
    );
    assert_eq!(
        compter(&accueil.pool, "SELECT count(*) FROM transfert_recu").await,
        0,
        "refusé = rien d'écrit"
    );
    assert_eq!(
        recevoir_transfert(&accueil.pool, &b.prof, &reception(&b, &dossier))
            .await
            .expect_err("refus")
            .famille(),
        Famille::Interdit
    );

    let r = recevoir_transfert(&accueil.pool, &b.ctx, &reception(&b, &dossier))
        .await
        .expect("reçu");
    assert!(!r.fiche_connue);
    assert_eq!(r.eleve, dossier.eleve.id, "même fiche : pas de doublon");
    assert_eq!((r.notes, r.absences), (1, 1));
    let entree: Date = sqlx::query_scalar("SELECT date_entree FROM inscription WHERE id = $1")
        .bind(r.inscription.0)
        .fetch_one(&accueil.pool)
        .await
        .expect("entrée");
    assert_eq!(entree, date!(2026 - 11 - 10));
    assert_eq!(
        compter(
            &accueil.pool,
            &format!(
                "SELECT count(*) FROM tutelle WHERE inscription_id = '{}'",
                r.inscription.0
            )
        )
        .await,
        0,
        "les tuteurs se saisissent ici (D25)"
    );
    assert_eq!(
        code(recevoir_transfert(&accueil.pool, &b.ctx, &reception(&b, &dossier)).await),
        "TRANSFERT_DEJA_RECU"
    );
    let vu = recu_de(&accueil.pool, &b.ctx, r.inscription)
        .await
        .expect("lu")
        .expect("dossier reçu");
    assert_eq!(vu.dossier, dossier);

    // Le tuteur se saisit ici, puis l'élève se place dans une classe.
    let tuteur = creer_tuteur(
        &accueil.pool,
        &b.ctx,
        &FicheTuteur {
            nom: "Bah".into(),
            prenom: "Kadiatou".into(),
            telephone: None,
            profession: None,
        },
    )
    .await
    .expect("tuteur");
    rattacher_tuteur(
        &accueil.pool,
        &b.ctx,
        &DemandeTutelle {
            inscription: r.inscription,
            tuteur,
            lien: LienTutelle::Mere,
            contact_principal: true,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
    // À l'accueil : un devoir de maths à 10 ; avec le 14 reçu, 12 en maths au T1.
    let placer = placer_plusieurs(&accueil.pool, &b.ctx, &[(r.inscription, b.cm2a)])
        .await
        .expect("placer");
    assert!(placer.refus.is_empty(), "{:?}", placer.refus);
    let ici = evaluation(
        &accueil.pool,
        &b.ctx,
        b.maths,
        "DEVOIR",
        date!(2026 - 11 - 20),
    )
    .await;
    noter(&accueil.pool, &b.ctx, ici, &[notee(r.inscription, "10")]).await;
    cloturer_periode(&accueil.pool, &b.ctx, b.t1, true)
        .await
        .expect("clôture");
    let bulletin = de(
        &bulletins(&accueil.pool, &b.ctx, b.cm2a, b.t1)
            .await
            .expect("bulletins"),
        r.inscription,
    );
    let maths = bulletin
        .lignes
        .iter()
        .find(|l| l.matiere == "Mathématiques")
        .expect("maths");
    assert_eq!(maths.moyenne, Some(c(1200)));
    assert_eq!(
        bulletin.absences_non_justifiees, 1,
        "l'absence reçue compte"
    );
    // Ce qui a été reçu ne se retouche pas.
    let e = refus(&accueil.pool, "UPDATE note_recue SET valeur = 20").await;
    assert_eq!(e.code(), "RECU_FIGE");
    // L'élève repart en janvier : le nouveau dossier emporte la note reçue, celle d'ici et
    // le bulletin du T1 fait ici.
    let x2 = exeat(&accueil.pool, &b, r.inscription, date!(2027 - 01 - 15)).await;
    let suite = dossier_de_transfert(&accueil.pool, &b.ctx, x2.id)
        .await
        .expect("dossier");
    assert_eq!((suite.notes.len(), suite.bulletins.len()), (2, 1));
    assert_eq!(suite.absences.as_ref().map(Vec::len), Some(1));
    assert_eq!(suite.eleve.id, dossier.eleve.id);
    accueil.fermer().await;
}

/// D26 : annuler tant que l'élève n'est pas reçu ; le code ne revient jamais ; la base garde
/// le lien entre l'exeat et le départ.
#[sqlx::test(migrations = false)]
async fn annuler_un_exeat(pool: PgPool) {
    let a = preparer(&pool).await;
    let (bah, camara) = (a.eleves[0], a.eleves[1]);
    assert_eq!(
        emettre_transfert(
            &pool,
            &a.prof,
            &DemandeExeat {
                inscription: bah,
                date: Some(date!(2026 - 11 - 10)),
                motif: None,
                destination: None,
            }
        )
        .await
        .expect_err("refus")
        .famille(),
        Famille::Interdit
    );
    let x = exeat(&pool, &a, bah, date!(2026 - 11 - 10)).await;
    let liste = transferts(&pool, &a.ctx, a.annee).await.expect("liste");
    let v = liste[0].version;
    assert_eq!(
        code(annuler_transfert(&pool, &a.ctx, x.id, v, "  ").await),
        "MOTIF_REQUIS"
    );
    assert_eq!(
        code(annuler_transfert(&pool, &a.ctx, x.id, v + 1, "Erreur de saisie").await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // La base : l'élève ne revient pas tant que l'exeat est émis ; l'exeat ne change pas.
    let e = refus(
        &pool,
        &format!(
            "UPDATE inscription SET statut = 'inscrit', date_sortie = NULL WHERE id = '{}'",
            bah.0
        ),
    )
    .await;
    assert_eq!(e.code(), "EXEAT_EMIS");
    let e = refus(&pool, "UPDATE transfert SET code = 'TR-AUTRE'").await;
    assert_eq!(e.code(), "TRANSFERT_FIGE");
    annuler_transfert(&pool, &a.ctx, x.id, v, "Erreur de saisie")
        .await
        .expect("annulé");
    assert_eq!(statut_de(&pool, bah).await, ("inscrit".to_owned(), None));
    let v2 = transferts(&pool, &a.ctx, a.annee).await.expect("liste")[0].version;
    assert_eq!(
        code(annuler_transfert(&pool, &a.ctx, x.id, v2, "Encore").await),
        "TRANSFERT_ANNULE"
    );
    assert_eq!(
        code(dossier_de_transfert(&pool, &a.ctx, x.id).await),
        "TRANSFERT_ANNULE"
    );
    // Un nouvel exeat prend le numéro suivant : un code imprimé ne sert qu'une fois.
    let y = exeat(&pool, &a, bah, date!(2026 - 11 - 12)).await;
    assert!(y.code.ends_with("-0002"), "{}", y.code);
    // Le départ « transféré » ordinaire emporte aussi son exeat.
    quitter(
        &pool,
        &a.ctx,
        camara,
        StatutInscription::Transfere,
        Some(date!(2026 - 11 - 13)),
    )
    .await
    .expect("départ");
    let liste = transferts(&pool, &a.ctx, a.annee).await.expect("liste");
    assert_eq!(liste.len(), 3);
    assert!(
        liste
            .iter()
            .any(|t| t.inscription == camara && t.code.ends_with("-0003"))
    );
    // Un exeat sans départ est refusé par la base.
    let diallo = a.eleves[2];
    let e = refus(
        &pool,
        &format!(
            "INSERT INTO transfert (id, ecole_id, annee_scolaire_id, inscription_id, code,
                                    date_emission, modifie_par)
             SELECT '{}', ecole_id, annee_scolaire_id, id, 'TR-X', '2026-11-10', '{}'
               FROM inscription WHERE id = '{}'",
            id(),
            a.ctx.utilisateur_id.0,
            diallo.0
        ),
    )
    .await;
    assert_eq!(e.code(), "EXEAT_SANS_DEPART");
}

/// Deux exeats émis au même moment ont deux numéros (verrou de l'école), cinq fois.
#[sqlx::test(migrations = false)]
async fn deux_exeats_en_meme_temps(pool: PgPool) {
    let a = preparer(&pool).await;
    for tour in 0..5 {
        let un = eleve(&pool, &a.ctx, a.annee, &format!("Sow{tour}"), a.cm2b).await;
        let deux = eleve(&pool, &a.ctx, a.annee, &format!("Touré{tour}"), a.cm2a).await;
        let demande = |i| DemandeExeat {
            inscription: i,
            date: Some(date!(2026 - 11 - 10)),
            motif: None,
            destination: None,
        };
        let (d1, d2) = (demande(un), demande(deux));
        let (x, y) = tokio::join!(
            emettre_transfert(&pool, &a.ctx, &d1),
            emettre_transfert(&pool, &a.ctx, &d2)
        );
        let (x, y) = (x.expect("premier"), y.expect("second"));
        assert_ne!(x.code, y.code);
    }
    assert_eq!(
        compter(&pool, "SELECT count(DISTINCT code) FROM transfert").await,
        10
    );
}
