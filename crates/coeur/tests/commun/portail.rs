//! Les aides des essais du portail (D-114, D-115) : un compte, un appel, un paiement, l'année
//! suivante. L'heure de réception simule ce que le cloud a reçu de l'école.

use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use domaine::enums::{DemiJournee, LienTutelle, TypeAbsence};
use domaine::finances::Ligne;
use domaine::id::{FraisId, InscriptionId, TuteurId, UtilisateurId};
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::date;
use uuid::Uuid;

use super::id;
use super::notes::Monde;

pub async fn tuteur(pool: &PgPool, i: InscriptionId) -> TuteurId {
    TuteurId(
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1 LIMIT 1")
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("tuteur"),
    )
}

pub async fn compte(
    pool: &PgPool,
    m: &Monde,
    fiche: FicheCompte,
    prenom: &str,
    nom: &str,
) -> UtilisateurId {
    creer_compte_portail_secours(pool, &m.ctx, fiche, nom, prenom, &format!("{prenom}-{nom}"))
        .await
        .expect("compte")
        .utilisateur_id
}

pub async fn mere(pool: &PgPool, m: &Monde) -> UtilisateurId {
    compte(
        pool,
        m,
        FicheCompte::Tuteur(tuteur(pool, m.eleves[0]).await),
        "Mariama",
        "Bah",
    )
    .await
}

/// Ce que l'école a envoyé au cloud, et quand.
pub async fn recu(pool: &PgPool, m: &Monde, le: OffsetDateTime) {
    sqlx::query(
        "INSERT INTO etat_synchro (id, partenaire_id, recu_le) VALUES ($1, $2, $3)
         ON CONFLICT (partenaire_id) WHERE deleted_at IS NULL DO UPDATE SET recu_le = $3",
    )
    .bind(id())
    .bind(m.ctx.ecole_id.0)
    .bind(le)
    .execute(pool)
    .await
    .expect("synchro");
}

pub async fn appel(
    pool: &PgPool,
    m: &Monde,
    le: OffsetDateTime,
    d: DemiJournee,
    l: Vec<LigneAppel>,
) {
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: le,
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: d,
            attribution: None,
            moment: None,
            manquants: l,
        },
    )
    .await
    .expect("appel");
}

pub fn manque(i: InscriptionId, genre: TypeAbsence, minutes: Option<i16>) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre,
        minutes_retard: minutes,
        heure_depart: None,
        commentaire: None,
    }
}

pub async fn payer(pool: &PgPool, m: &Monde, i: InscriptionId, montant: i64) {
    let frais: Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("frais");
    payer_le_frais(pool, m, frais, montant).await;
}

pub async fn payer_le_frais(pool: &PgPool, m: &Monde, frais: Uuid, montant: i64) {
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(date!(2026 - 11 - 02)),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais: FraisId(frais),
                montant,
            }],
        },
    )
    .await
    .expect("paiement");
}

/// La place du même élève l'année suivante, encore sans classe.
pub async fn reinscrit(pool: &PgPool, i: InscriptionId, annee: Uuid) -> InscriptionId {
    let nouvelle = id();
    sqlx::query(
        "INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id, date_entree)
         SELECT $1, i.ecole_id, y.id, y.annee_id, i.eleve_id, i.cycle_id, i.niveau_id, y.date_debut
           FROM inscription i, annee_scolaire y WHERE i.id = $2 AND y.id = $3",
    )
    .bind(nouvelle)
    .bind(i.0)
    .bind(annee)
    .execute(pool)
    .await
    .expect("réinscription");
    sqlx::query(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien, contact_principal, acces_portail)
         SELECT $1, t.ecole_id, $3, $2, t.tuteur_id, t.lien, t.contact_principal, true
           FROM tutelle t WHERE t.inscription_id = $4",
    )
    .bind(id())
    .bind(nouvelle)
    .bind(annee)
    .bind(i.0)
    .execute(pool)
    .await
    .expect("tutelle");
    InscriptionId(nouvelle)
}

/// L'autre parent d'un élève, avec sa propre fiche et son propre compte.
pub async fn second_parent(
    pool: &PgPool,
    m: &Monde,
    i: InscriptionId,
    prenom: &str,
) -> UtilisateurId {
    let t = creer_tuteur(
        pool,
        &m.ctx,
        &FicheTuteur {
            nom: "Bah".into(),
            prenom: prenom.into(),
            telephone: None,
            profession: None,
        },
    )
    .await
    .expect("tuteur");
    rattacher_tuteur(
        pool,
        &m.ctx,
        &DemandeTutelle {
            inscription: i,
            tuteur: t,
            lien: LienTutelle::Pere,
            contact_principal: false,
            acces_portail: Some(true),
        },
    )
    .await
    .expect("tutelle");
    compte(pool, m, FicheCompte::Tuteur(t), prenom, "Bah").await
}
