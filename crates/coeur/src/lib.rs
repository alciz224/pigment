//! Cœur métier : services (écritures) et lectures, sur PostgreSQL.
//!
//! Phase 4 : infrastructure (migrations, portées, erreur centrale, journal).
//! Phase 5 : référentiels nationaux. Phase 6 : services et lectures, tranche par tranche.

pub mod acces;
pub mod accueil;
pub mod annee;
pub mod assiduite;
pub mod base;
pub mod contexte;
pub mod dessin;
pub mod discipline;
pub mod emploi_du_temps;
pub mod erreur;
pub mod etablissement;
pub mod evaluation;
pub mod examens;
pub mod exploitation;
pub mod finances;
pub mod journal;
pub mod messages;
pub(crate) mod noms;
pub mod portail;
pub mod portee;
pub mod referentiels;
pub mod scolarite;
pub mod securite;
pub mod transaction;
pub mod vues;

pub use erreur::{Erreur, Famille};
