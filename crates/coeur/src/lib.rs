//! Cœur métier : services (écritures) et lectures, sur PostgreSQL.
//!
//! Phase 4 : infrastructure (migrations, portées, erreur centrale, journal).
//! Phase 5 : chargement des référentiels nationaux. Les services arrivent en phase 6.

pub mod base;
pub mod erreur;
pub mod journal;
pub mod portee;
pub mod referentiels;

pub use erreur::{Erreur, Famille};
