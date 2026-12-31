//! D-114 : les familles de l'essai du portail web (`scripts/essai-portail.sh`). Hors de
//! `cargo test` : une petite école, **arrangée**, s'écrit dans `PIGMENT_BASE_ESSAI` (base vide
//! déjà créée), se relie au cloud `PIGMENT_CLOUD` avec la clé `PIGMENT_CLOUD_CLE`, et envoie tout.
//!
//! Mariama BAH suit Aïssatou (CM2 A : une note, une absence à expliquer, des frais en retard) et
//! Ibrahima (CM2 B : à jour). L'école lui a ouvert son compte ; le papier est écrit à l'écran.
//! La mère de DIALLO n'a rien : elle crée son compte elle-même et montre son code.

#[path = "../../coeur/tests/commun/mod.rs"]
mod commun;

use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::base::{self, Serveur};
use coeur::emploi_du_temps::seances::placer_seance;
use coeur::emploi_du_temps::{DemandeVersion, creer_version, publier_version};
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::portail::rattachement::{
    DemandeRattachement, FicheCompte, appliquer_confirmations, creer_compte_portail_secours,
    rattacher_compte,
};
use commun::notes::{Monde, eleve, evaluation, notee, noter, ouvrir_la_caisse, preparer};
use domaine::enums::{DemiJournee, TypeAbsence};
use domaine::finances::Ligne;
use domaine::id::{AppareilId, EcoleId, FraisId, InscriptionId, TuteurId, UtilisateurId};
use domaine::portail::{identifiant_de_secours, prefixe_de_secours};
use sqlx::PgPool;
use synchro::client::ClientCloud;
use synchro::liaison;
use time::macros::{date, datetime};
use uuid::Uuid;

fn reglage(nom: &str) -> String {
    std::env::var(nom).unwrap_or_else(|_| panic!("{nom}"))
}

async fn ecole() -> PgPool {
    base::ouvrir(&reglage("PIGMENT_BASE_ESSAI"), Serveur::Ecole)
        .await
        .expect("base")
}

async fn envoyer(pool: &PgPool) {
    let client = ClientCloud::de_la_liaison(pool).await.expect("client");
    let (m, d) = client.synchroniser(pool).await.expect("synchro");
    assert!(m.rapport.refus.is_empty() && d.rapport.refus.is_empty());
}

async fn tuteur(pool: &PgPool, i: InscriptionId) -> TuteurId {
    TuteurId(
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("tuteur"),
    )
}

/// Des cours aujourd'hui aussi : l'emploi du temps commun n'en a que le lundi.
async fn des_cours_aujourd_hui(pool: &PgPool, m: &Monde) {
    let p = commun::edt::publiee(pool, m).await;
    let aujourd_hui = time::OffsetDateTime::now_utc().date();
    let jour = i16::from(aujourd_hui.weekday().number_from_monday());
    if !(2..=5).contains(&jour) {
        return;
    }
    let v = creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Semaine type, suite".into(),
            date_debut: aujourd_hui,
            copier_de: Some(p.version),
            motif: Some("Des cours toute la semaine".into()),
        },
    )
    .await
    .expect("version")
    .id;
    for (a, debut) in [
        (m.maths, "08:00"),
        (m.francais, "09:00"),
        (p.attribution_maths_b, "10:15"),
    ] {
        let place = commun::edt::place(pool, jour, debut).await;
        placer_seance(pool, &m.ctx, v, a, &place)
            .await
            .expect("séance");
    }
    publier_version(pool, &m.ctx, v, commun::edt::numero(pool, v).await)
        .await
        .expect("publier");
}

#[tokio::test]
#[ignore = "pour scripts/essai-portail.sh"]
async fn les_familles_de_l_essai() {
    let pool = ecole().await;
    let m = preparer(&pool).await;
    let aissatou = m.eleves[0];
    let ibrahima = eleve(&pool, &m.ctx, m.annee, "Bah", m.cm2b).await;
    let mere = tuteur(&pool, aissatou).await;
    sqlx::query(
        "UPDATE eleve SET prenom = 'Ibrahima', sexe = 'M'
          WHERE id = (SELECT eleve_id FROM inscription WHERE id = $1)",
    )
    .bind(ibrahima.0)
    .execute(&pool)
    .await
    .expect("Ibrahima");
    sqlx::query("UPDATE tutelle SET tuteur_id = $1 WHERE inscription_id = $2")
        .bind(mere.0)
        .bind(ibrahima.0)
        .execute(&pool)
        .await
        .expect("la même mère");
    ouvrir_la_caisse(&pool, &m).await;
    des_cours_aujourd_hui(&pool, &m).await;
    let e = evaluation(&pool, &m.ctx, m.maths, "COMPO", date!(2026 - 12 - 15)).await;
    noter(&pool, &m.ctx, e, &[notee(aissatou, "14,5")]).await;
    let bilan = faire_l_appel(
        &pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: datetime!(2026-12-14 08:10 UTC),
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: DemiJournee::Matin,
            attribution: None,
            moment: None,
            manquants: vec![LigneAppel {
                inscription: aissatou,
                genre: TypeAbsence::Absence,
                minutes_retard: None,
                heure_depart: None,
                commentaire: None,
            }],
        },
    )
    .await
    .expect("appel");
    assert!(bilan.refus.is_empty(), "{:?}", bilan.refus);
    // Ibrahima est à jour de toute l'année ; pour Aïssatou, une partie de la première tranche.
    let mut lignes = Vec::new();
    for (i, montant) in [(ibrahima, 600_000), (aissatou, 50_000)] {
        let frais: Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
            .bind(i.0)
            .fetch_one(&pool)
            .await
            .expect("frais");
        lignes.push(Ligne {
            frais: FraisId(frais),
            montant,
        });
    }
    encaisser(
        &pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(date!(2026 - 10 - 12)),
            montant: 650_000,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: Some(mere),
            lignes,
        },
    )
    .await
    .expect("paiement");

    let prefixe = prefixe_de_secours(None, "Groupe scolaire Kaloum", m.ctx.ecole_id.0);
    let nom = identifiant_de_secours(&prefixe, "622000211");
    let c = creer_compte_portail_secours(
        &pool,
        &m.ctx,
        FicheCompte::Tuteur(mere),
        "Bah",
        "Mariama",
        &nom,
    )
    .await
    .expect("compte");
    liaison::lier_au_cloud(
        &pool,
        &m.ctx,
        &reglage("PIGMENT_CLOUD"),
        &reglage("PIGMENT_CLOUD_CLE"),
    )
    .await
    .expect("lier");
    envoyer(&pool).await;
    println!("papier: {nom} {}", c.code_activation.expect("code"));
}

/// Au secrétariat : le code montré par la mère de DIALLO, le cloud confirme, l'école renvoie.
#[tokio::test]
#[ignore = "pour scripts/essai-portail.sh"]
async fn l_ecole_relie_la_famille_diallo() {
    let pool = ecole().await;
    let (ecole, direction, appareil, tuteur): (Uuid, Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT t.ecole_id, s.modifie_par, s.appareil_id, t.id FROM tuteur t
           JOIN annee_scolaire s ON s.ecole_id = t.ecole_id WHERE t.nom = 'Diallo'",
    )
    .fetch_one(&pool)
    .await
    .expect("la fiche de la mère");
    let ctx = coeur::contexte::Contexte {
        utilisateur_id: UtilisateurId(direction),
        ecole_id: EcoleId(ecole),
        appareil_id: AppareilId(appareil),
        geste: None,
    };
    rattacher_compte(
        &pool,
        &ctx,
        &DemandeRattachement {
            fiche: FicheCompte::Tuteur(TuteurId(tuteur)),
            code: reglage("PIGMENT_CODE"),
            identite_verifiee: true,
        },
    )
    .await
    .expect("rattacher");
    envoyer(&pool).await;
    appliquer_confirmations(&pool)
        .await
        .expect("réponse du cloud");
    envoyer(&pool).await;
}
