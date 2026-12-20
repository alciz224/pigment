//! Accès : comptes, connexion, affectations, ajustements de permissions, traces.

pub mod affectations;
pub mod comptes;
pub mod droits;
pub mod trace;

pub use affectations::{
    CibleAffectation, affecter, ajuster_permission, annuler_ajustement, retirer_affectation,
};
pub use comptes::{CompteCree, DemandeCompte, activer_compte, creer_compte_secours, se_connecter};
