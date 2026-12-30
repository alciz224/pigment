//! Identifiants typés : une `EcoleId` ne peut pas être passée là où une `SalleId` est
//! attendue. Tous sont des UUID v7, créés hors ligne sans collision (D02), sauf ceux des
//! référentiels nationaux, déduits de leur code (voir [`id_referentiel`]).

use uuid::Uuid;

macro_rules! identifiant {
    ($($nom:ident),* $(,)?) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        pub struct $nom(pub Uuid);

        impl $nom {
            /// Un nouvel identifiant, triable dans le temps.
            pub fn nouveau() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl From<Uuid> for $nom {
            fn from(id: Uuid) -> Self {
                Self(id)
            }
        }

        impl std::fmt::Display for $nom {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    )*};
}

identifiant!(
    UtilisateurId,
    EcoleId,
    AppareilId,
    SalleId,
    EnseignantId,
    FonctionId,
    AffectationId,
    RoleId,
    PermissionId,
    AnneeScolaireId,
    CalendrierId,
    CalendrierPeriodeId,
    ProgrammeId,
    ClasseId,
    AttributionId,
    EleveId,
    TuteurId,
    InscriptionId,
    TutelleId,
    DoublonId,
    FusionId,
    PonderationId,
    EvaluationId,
    NoteId,
    BulletinId,
    BulletinLigneId,
    ReouvertureId,
    DistinctionId,
    DecisionId,
    JourSansCoursId,
    AppelId,
    AbsenceId,
    DispenseId,
    AbsenceEnseignantId,
    TypeFraisId,
    TarifId,
    FraisId,
    TypeReductionId,
    ReductionId,
    PaiementId,
    ArreteId,
    PolitiqueId,
    DerogationId,
    RattachementId,
    DemandeCodeId,
    DemandePortailId,
    ConfigurationCanalId,
    ModeleMessageId,
    MessageId,
    DestinataireMessageId,
    RegleNotificationId,
    TypeFauteId,
    TypeSanctionId,
    IncidentId,
    ImplicationId,
    ConseilDisciplineId,
    SanctionId,
    TransfertId,
    TransfertRecuId,
    AdmissionRecueId,
    SessionExamenBlancId,
    EpreuveExamenBlancId,
    ResultatExamenBlancId,
    ExamenNationalId,
    ReleveExamenNationalId,
    GrilleHoraireId,
    CreneauId,
    VersionEmploiDuTempsId,
    SeanceId,
    IndisponibiliteId,
    AvisEnseignantId,
    ModificationSeanceId,
    ImportListeId,
);

/// Espace de noms des identifiants de référentiels (UUID v5). Ne jamais le changer :
/// tous les identifiants nationaux en dépendent.
const ESPACE_REFERENTIELS: Uuid = Uuid::from_u128(0x6a0f_3c2e_8d41_4b7a_9e55_2f1c_7b30_d9a4);

/// L'identifiant d'une ligne de référentiel, déduit de sa table et de son code.
///
/// Le cloud et chaque école obtiennent le même identifiant sans s'être parlé : une école
/// installée hors ligne peut charger le référentiel elle-même, et ses lignes
/// correspondront à celles du cloud à la première synchronisation (D-013).
pub fn id_referentiel(table: &str, code: &str) -> Uuid {
    Uuid::new_v5(&ESPACE_REFERENTIELS, format!("{table}:{code}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_referentiel_stable_et_distinct() {
        assert_eq!(
            id_referentiel("region", "GN-C"),
            id_referentiel("region", "GN-C")
        );
        assert_ne!(
            id_referentiel("region", "GN-C"),
            id_referentiel("prefecture", "GN-C")
        );
        // Valeur figée, calculée hors de Rust (Python `uuid.uuid5`) : si ce test casse,
        // tous les identifiants nationaux ont changé.
        assert_eq!(
            id_referentiel("region", "GN-C").to_string(),
            "cd99edbf-6719-5f2b-9be7-6fb990e2265b"
        );
    }

    #[test]
    fn identifiants_v7_croissants() {
        let a = EcoleId::nouveau();
        let b = EcoleId::nouveau();
        assert!(a < b);
    }
}
