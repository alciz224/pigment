//! T7 TR1 : transferts entre écoles (D26, D33, D-044). Deux bases : l'école d'origine (celle
//! du test) et l'école d'accueil, à côté, comme deux serveurs d'école qui ne se voient pas.

mod commun;

use coeur::Famille;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::etablissement::structure::ajouter_cycles;
use coeur::evaluation::bulletins::{BulletinVue, bulletins};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::scolarite::eleves::quitter;
use coeur::scolarite::reinscription::reinscrire;
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::scolarite::transferts::{
    DemandeAdmission, DemandeExeat, DemandeReception, DossierTransfert, annuler_transfert,
    dossier_de_fin_d_annee, dossier_de_transfert, emettre_transfert, partis_sans_exeat,
    recevoir_fin_d_annee, recevoir_transfert, recu_de, transferts,
};
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use commun::notes::{Monde, c, code, eleve, evaluation, notee, noter, preparer};
use commun::{cloturer_d_office, compter, decider_d_office, executer, id, refus};
use domaine::enums::{DecisionFinAnnee, DemiJournee, LienTutelle, StatutInscription, TypeAbsence};
use domaine::id::{AnneeScolaireId, InscriptionId};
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

    /// Le nettoyage automatique de PostgreSQL (compte superutilisateur) peut être connecté un
    /// instant à la base : le rôle de test ne peut pas le couper, on réessaie (E-070).
    async fn fermer(self) {
        self.pool.close().await;
        let sql = format!("DROP DATABASE {} WITH (FORCE)", self.nom);
        for essai in 1..=10 {
            match sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&self.admin)
                .await
            {
                Ok(_) => return,
                Err(e)
                    if essai < 10 && e.to_string().contains("permission denied to terminate") =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                Err(e) => panic!("{sql} : {e}"),
            }
        }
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

async fn annee_suivante(pool: &PgPool, m: &Monde) -> AnneeScolaireId {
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

async fn decision(pool: &PgPool, i: InscriptionId, d: &str, suivant: Option<&str>) {
    let suivant = suivant.map_or("NULL".into(), |c| {
        format!("(SELECT id FROM niveau WHERE code = '{c}')")
    });
    executer(
        pool,
        &format!(
            "UPDATE decision_fin_annee SET decision = '{d}', niveau_suivant_id = {suivant},
                    moyenne_annuelle = 12.5
              WHERE inscription_id = '{}'",
            i.0
        ),
    )
    .await;
}

fn admission(
    annee: AnneeScolaireId,
    d: &coeur::scolarite::transferts::DossierFinAnnee,
) -> DemandeAdmission {
    DemandeAdmission {
        annee,
        dossier: d.clone(),
        niveau: None,
        serie: None,
        date_entree: None,
    }
}

/// D-044 point 8 : entre deux années, la fiche et la décision ; l'accueil inscrit au niveau
/// décidé, sans doublon ; l'origine n'écrit rien.
#[sqlx::test(migrations = false)]
async fn entre_deux_annees(pool: PgPool) {
    let o = preparer(&pool).await;
    let (bah, camara, diallo) = (o.eleves[0], o.eleves[1], o.eleves[2]);
    let sow = eleve(&pool, &o.ctx, o.annee, "Sow", o.cm2b).await;
    decider_d_office(&pool).await;
    executer(
        &pool,
        &format!(
            "UPDATE decision_fin_annee SET deleted_at = now() WHERE inscription_id = '{}'",
            sow.0
        ),
    )
    .await;
    decision(&pool, bah, "admis", Some("7E")).await;
    decision(&pool, diallo, "en_attente_examen", None).await;
    cloturer_d_office(&pool, o.annee.0).await;

    let e = dossier_de_fin_d_annee(&pool, &o.prof, bah)
        .await
        .expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
    assert_eq!(
        code(dossier_de_fin_d_annee(&pool, &o.ctx, sow).await),
        "DECISION_MANQUANTE"
    );
    assert_eq!(
        code(dossier_de_fin_d_annee(&pool, &o.ctx, diallo).await),
        "DECISION_EN_ATTENTE"
    );
    let d_bah = dossier_de_fin_d_annee(&pool, &o.ctx, bah)
        .await
        .expect("dossier");
    assert_eq!(d_bah.decision, DecisionFinAnnee::Admis);
    assert_eq!(d_bah.niveau, "CM2");
    assert_eq!(d_bah.niveau_suivant.as_deref(), Some("7E"));
    assert_eq!(d_bah.moyenne_annuelle.as_deref(), Some("12.50"));
    let texte = serde_json::to_string(&d_bah).expect("json");
    assert!(!texte.contains("Mariama"), "{texte}");
    let d_camara = dossier_de_fin_d_annee(&pool, &o.ctx, camara)
        .await
        .expect("dossier");
    assert_eq!(d_camara.decision, DecisionFinAnnee::Redouble);
    // Camara réinscrit ici : plus de dossier pour une autre école.
    let suivante = annee_suivante(&pool, &o).await;
    reinscrire(&pool, &o.ctx, suivante, &[camara])
        .await
        .expect("réinscrire");
    assert_eq!(
        code(dossier_de_fin_d_annee(&pool, &o.ctx, camara).await),
        "REINSCRIT_ICI"
    );
    // L'origine elle-même ne le reçoit pas.
    assert_eq!(
        code(recevoir_fin_d_annee(&pool, &o.ctx, &admission(suivante, &d_bah)).await),
        "TRANSFERT_MEME_ECOLE"
    );

    let accueil = Accueil::ouvrir(&pool).await;
    let a = preparer(&accueil.pool).await;
    let ap = &accueil.pool;
    let nouvelle = annee_suivante(ap, &a).await;
    let avant = compter(ap, "SELECT count(*) FROM inscription").await;
    // Dans l'année qui finit, ou par un prof, ou dans un autre format : refusé.
    assert_eq!(
        code(recevoir_fin_d_annee(ap, &a.ctx, &admission(a.annee, &d_bah)).await),
        "ANNEE_NON_SUIVANTE"
    );
    let e = recevoir_fin_d_annee(ap, &a.prof, &admission(nouvelle, &d_bah))
        .await
        .expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
    let mut autre = d_bah.clone();
    autre.format = 2;
    assert_eq!(
        code(recevoir_fin_d_annee(ap, &a.ctx, &admission(nouvelle, &autre)).await),
        "DOSSIER_FORMAT_INCONNU"
    );
    let mut sans_suivant = d_bah.clone();
    sans_suivant.niveau_suivant = None;
    assert_eq!(
        code(recevoir_fin_d_annee(ap, &a.ctx, &admission(nouvelle, &sans_suivant)).await),
        "NIVEAU_A_CHOISIR"
    );
    assert_eq!(compter(ap, "SELECT count(*) FROM inscription").await, avant);

    // Admis : au niveau suivant, même fiche.
    let r = recevoir_fin_d_annee(ap, &a.ctx, &admission(nouvelle, &d_bah))
        .await
        .expect("admis");
    assert_eq!(
        (r.niveau.as_str(), r.redoublant, r.fiche_connue),
        ("7E", false, false)
    );
    assert_eq!(r.eleve, d_bah.eleve.id);
    assert_eq!(
        statut_de(ap, r.inscription).await,
        ("inscrit".to_owned(), None)
    );
    assert_eq!(
        code(recevoir_fin_d_annee(ap, &a.ctx, &admission(nouvelle, &d_bah)).await),
        "DOSSIER_DEJA_RECU"
    );
    assert_eq!(
        refus(ap, "UPDATE admission_recue SET ecole_origine_nom = 'x'")
            .await
            .code(),
        "RECU_FIGE"
    );
    // Redouble : au même niveau, redoublant (dossier pris avant sa réinscription à l'origine).
    let r = recevoir_fin_d_annee(ap, &a.ctx, &admission(nouvelle, &d_camara))
        .await
        .expect("redouble");
    assert_eq!((r.niveau.as_str(), r.redoublant), ("CM2", true));
    let redoublant: bool = sqlx::query_scalar("SELECT redoublant FROM inscription WHERE id = $1")
        .bind(r.inscription.0)
        .fetch_one(ap)
        .await
        .expect("inscription");
    assert!(redoublant);
    // L'origine n'a rien écrit pour ces dossiers.
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM admission_recue").await,
        0
    );
    accueil.fermer().await;
}

/// D-044 point 9 : un élève absent depuis plus du délai d'abandon (en jours d'appel de sa
/// classe) est listé ; une seule demi-journée de présence remet le compte à zéro ; rien ne
/// change seul.
#[sqlx::test(migrations = false)]
async fn partis_sans_exeat_listes(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    executer(&pool, "UPDATE annee_scolaire SET delai_abandon_jours = 2").await;
    let appel = |jour: Date, demi: DemiJournee, absents: Vec<InscriptionId>| {
        let p = pool.clone();
        let ctx = m.ctx;
        let classe = m.cm2a;
        async move {
            let b = faire_l_appel(
                &p,
                &ctx,
                Quand::Rattrapage(jour),
                &DemandeAppel {
                    classe,
                    demi_journee: demi,
                    attribution: None,
                    moment: None,
                    manquants: absents.into_iter().map(absent).collect(),
                },
            )
            .await
            .expect("appel");
            assert!(b.refus.is_empty(), "{:?}", b.refus);
        }
    };
    use DemiJournee::{ApresMidi, Matin};
    appel(date!(2026 - 11 - 02), Matin, vec![bah]).await;
    appel(date!(2026 - 11 - 03), Matin, vec![bah, camara]).await;
    appel(date!(2026 - 11 - 04), Matin, vec![bah, diallo]).await;
    appel(date!(2026 - 11 - 05), Matin, vec![bah, diallo]).await;

    let e = partis_sans_exeat(&pool, &m.prof, m.annee, date!(2026 - 11 - 05))
        .await
        .expect_err("prof");
    assert_eq!(e.famille(), Famille::Interdit);
    let au_3 = partis_sans_exeat(&pool, &m.ctx, m.annee, date!(2026 - 11 - 03))
        .await
        .expect("liste");
    assert!(au_3.is_empty(), "{au_3:?}");
    let liste = partis_sans_exeat(&pool, &m.ctx, m.annee, date!(2026 - 11 - 05))
        .await
        .expect("liste");
    // Bah : jamais vu depuis son entrée, 4 jours ; Diallo : 2 jours, pas plus que le délai.
    assert_eq!(liste.len(), 1, "{liste:?}");
    assert_eq!(liste[0].inscription, bah);
    assert_eq!(
        (liste[0].derniere_presence, liste[0].jours_d_absence),
        (None, 4)
    );
    assert_eq!(statut_de(&pool, bah).await.0, "inscrit");

    // Présent l'après-midi du 5 : le compte repart.
    appel(date!(2026 - 11 - 05), ApresMidi, vec![diallo]).await;
    let liste = partis_sans_exeat(&pool, &m.ctx, m.annee, date!(2026 - 11 - 05))
        .await
        .expect("liste");
    assert!(liste.is_empty(), "{liste:?}");

    // Toujours absent les jours suivants : la direction statue (abandon), il sort de la liste.
    for jour in [
        date!(2026 - 11 - 06),
        date!(2026 - 11 - 09),
        date!(2026 - 11 - 10),
    ] {
        appel(jour, Matin, vec![bah]).await;
    }
    let liste = partis_sans_exeat(&pool, &m.ctx, m.annee, date!(2026 - 11 - 10))
        .await
        .expect("liste");
    assert_eq!(liste.len(), 1, "{liste:?}");
    assert_eq!(
        (liste[0].derniere_presence, liste[0].jours_d_absence),
        (Some(date!(2026 - 11 - 05)), 3)
    );
    quitter(
        &pool,
        &m.ctx,
        bah,
        StatutInscription::Abandon,
        Some(date!(2026 - 11 - 11)),
    )
    .await
    .expect("abandon");
    assert!(
        partis_sans_exeat(&pool, &m.ctx, m.annee, date!(2026 - 11 - 10))
            .await
            .expect("liste")
            .is_empty()
    );
}
