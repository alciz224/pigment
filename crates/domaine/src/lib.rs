//! Domaine : types, valeurs validées, invariants et calculs purs.
//!
//! Aucune dépendance à la base, au réseau ou à une interface : tout ici se teste en
//! quelques millisecondes et n'existe qu'à un seul endroit.

pub mod annee;
pub mod assiduite;
pub mod connexion;
pub mod discipline;
pub mod doublons;
pub mod droits;
pub mod emploi_du_temps;
pub mod enums;
pub mod evaluation;
pub mod finances;
pub mod id;
pub mod import;
pub mod jours;
pub mod messages;
pub mod niveau;
pub mod portail;
pub mod repartition;
pub mod scolarite;
pub mod synchro;
pub mod texte;
pub mod valeurs;

pub use valeurs::ErreurValeur;
