//! Cœur métier : services (écritures) et lectures, sur PostgreSQL.
//!
//! Phase 4 : seulement l'infrastructure — migrations, portées des tables, erreur
//! centrale et journal des modifications. Les services arrivent en phase 6.

pub mod base;
pub mod erreur;
pub mod journal;
pub mod portee;

pub use erreur::{Erreur, Famille};
