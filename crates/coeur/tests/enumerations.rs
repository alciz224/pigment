//! Chaque énumération du domaine a exactement les valeurs du CHECK de sa colonne.

mod commun;

use coeur::base::Serveur;
use domaine::enums::*;
use sqlx::PgPool;
use std::collections::BTreeSet;

async fn valeurs_du_check(pool: &PgPool, colonne: &str) -> BTreeSet<String> {
    let (table, champ) = colonne.split_once('.').expect("table.colonne");
    let nom = format!("{table}_{champ}_valide");
    let definition: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname = $1",
    )
    .bind(&nom)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("contrainte {nom} : {e}"));
    // « CHECK ((type = ANY (ARRAY['a'::text, 'b'::text]))) » : les valeurs sont entre apostrophes.
    definition
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

macro_rules! verifier {
    ($pool:expr, $($t:ty),+) => {$(
        let domaine: BTreeSet<String> = <$t>::TOUTES.iter().map(|v| v.as_str().to_owned()).collect();
        assert_eq!(domaine, valeurs_du_check($pool, <$t>::COLONNE).await, "{}", stringify!($t));
    )+};
}

#[sqlx::test(migrations = false)]
async fn enumerations_alignees_sur_la_base(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    verifier!(
        &pool,
        Sexe,
        CategorieFaute,
        GraviteFaute,
        NatureSanction,
        StatutIncident,
        RoleImplication,
        MoyenInformation,
        StatutSanction,
        StatutTransfert,
        StatutSessionExamen,
        StatutResultatExamen,
        StatutVersionEdt,
        TypeCreneau,
        StatutAvis,
        TypeModificationSeance,
        PorteeSeuil,
        EvaluationPendantExclusion,
        StatutJuridique,
        TypeEnseignement,
        TypeSalle,
        StatutAnnee,
        StatutInscription,
        LienTutelle,
        NiveauDoublon,
        StatutDoublon,
        StatutNote,
        StatutBulletin,
        TypeDistinction,
        DecisionFinAnnee,
        TypeAppareil,
        PorteeRole,
        Portail,
        ModeAcces,
        TypePrefecture,
        TypeCommune,
        TypeLocalite,
        ModeAppel,
        DemiJournee,
        DemiJourneeFermee,
        MomentAppel,
        TypeAbsence,
        StatutAbsence,
        Justificatif,
        MotifJourSansCours,
        TypeAbsenceEnseignant,
        CategorieFrais,
        StatutFrais,
        ModeReduction,
        StatutReduction,
        StatutPaiement,
        StatutArrete,
        Consequence,
        StatutDerogation,
        CibleRattachement,
        FormeRattachement,
        StatutRattachement,
        TypeDemande,
        StatutReponse,
        CanalExterne,
        ModeCanal,
        Canal,
        Evenement,
        PublicMessage,
        OrigineMessage,
        FormeExterne,
        StatutMessage,
        DestinatairesRegle,
        Regroupement,
        StatutEnvoi,
        TypeMouvement
    );
}

/// Le type de salle exigé par une matière a les mêmes valeurs que celui des salles.
#[sqlx::test(migrations = false)]
async fn type_de_salle_du_programme_aligne(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let domaine: BTreeSet<String> = TypeSalle::TOUTES
        .iter()
        .map(|v| v.as_str().to_owned())
        .collect();
    assert_eq!(
        domaine,
        valeurs_du_check(&pool, "programme.type_salle").await
    );
}

/// Le sexe d'un élève a les mêmes valeurs que celui d'un enseignant.
#[sqlx::test(migrations = false)]
async fn sexe_de_l_eleve_aligne(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let domaine: BTreeSet<String> = Sexe::TOUTES.iter().map(|v| v.as_str().to_owned()).collect();
    assert_eq!(domaine, valeurs_du_check(&pool, "eleve.sexe").await);
}

/// Le mode d'un type de réduction a les mêmes valeurs que celui d'une réduction.
#[sqlx::test(migrations = false)]
async fn mode_de_reduction_aligne(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let domaine: BTreeSet<String> = ModeReduction::TOUTES
        .iter()
        .map(|v| v.as_str().to_owned())
        .collect();
    assert_eq!(
        domaine,
        valeurs_du_check(&pool, "type_reduction.mode").await
    );
}

/// Le canal préféré d'un tuteur, les canaux demandés d'un message et l'événement d'un message
/// ont les valeurs de leurs énumérations.
#[sqlx::test(migrations = false)]
async fn canaux_et_evenements_alignes(pool: PgPool) {
    commun::migrer(&pool, Serveur::Ecole).await;
    let externes: BTreeSet<String> = CanalExterne::TOUTES
        .iter()
        .map(|v| v.as_str().to_owned())
        .collect();
    assert_eq!(
        externes,
        valeurs_du_check(&pool, "tuteur.canal_prefere").await
    );
    let evenements: BTreeSet<String> = Evenement::TOUTES
        .iter()
        .map(|v| v.as_str().to_owned())
        .collect();
    assert_eq!(
        evenements,
        valeurs_du_check(&pool, "message.evenement").await
    );
}
