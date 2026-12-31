//! Tranche T6 : portails et communication (D-034 ; SERVICES.md « Tranche T6 »).
//!
//! P1 : [`comptes`] des personnes (au cloud) et [`rattachement`] de ces comptes aux fiches
//! de l'école, confirmé à la synchronisation. P2 : [`lecture`] des portails parent et élève.
//! P3 : [`demandes`] du portail, écrites au cloud et traitées par l'école. [`accueil`] : le
//! premier écran du portail web, déjà écrit en phrases (D-114). [`dossier`] : le détail d'un
//! élève, page par page (D-115). [`courrier`] : les messages reçus et les demandes envoyées ;
//! [`ecrire`] : le formulaire d'une demande (D-116).

pub mod accueil;
pub mod comptes;
pub mod courrier;
pub mod demandes;
pub mod dossier;
pub mod ecrire;
pub mod lecture;
pub mod rattachement;
pub mod session;
