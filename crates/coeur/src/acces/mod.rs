//! Accès : comptes, connexion, affectations, ajustements, fonctions, appareils, traces.

pub mod affectations;
pub mod appareils;
pub mod comptes;
pub mod droits;
pub mod fonctions;
pub mod lecture;
pub mod particuliers;
pub mod personnel;
pub mod trace;

pub use affectations::{
    CibleAffectation, affecter, ajuster_permission, annuler_ajustement, retirer_affectation,
};
pub use appareils::{DemandeAppareil, enregistrer_appareil, revoquer_appareil};
pub use comptes::{CompteCree, DemandeCompte, activer_compte, creer_compte_secours, se_connecter};
pub use fonctions::{
    DemandeFonction, creer_fonction, definir_permissions_fonction, desactiver_fonction,
};
