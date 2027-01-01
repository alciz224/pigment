//! La portée de chaque table : dans quel sens elle circule (reprend la section 1.2 de
//! la référence et `server/data/portees.py` de scolaire-guinee).
//!
//! Un test vérifie que **toutes** les tables de chaque base sont déclarées ici, et
//! seulement elles : une table oubliée ne circulerait nulle part.

/// Sens de circulation d'une table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Portee {
    /// Référentiel écrit au cloud, copié dans les écoles.
    Nationale,
    /// Commune à la plateforme, visible par liens explicites (élève, utilisateur).
    Globale,
    /// Propre à une école, stable d'une année à l'autre.
    Ecole,
    /// Propre à une école et à une année scolaire.
    EcoleAnnee,
    /// N'a de sens que sur sa machine ; ne circule jamais.
    Locale,
}

/// Dans quelles bases la table existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Partout,
    EcoleSeulement,
    CloudSeulement,
}

/// Une table déclarée.
#[derive(Debug, Clone, Copy)]
pub struct Table {
    pub nom: &'static str,
    pub portee: Portee,
    pub presence: Presence,
}

const fn t(nom: &'static str, portee: Portee, presence: Presence) -> Table {
    Table {
        nom,
        portee,
        presence,
    }
}

use Portee::*;
use Presence::*;

/// Toutes les tables du moteur.
pub const TABLES: &[Table] = &[
    // Infrastructure
    t("journal_modification", Locale, Partout),
    t("etat_synchro", Locale, Partout),
    t("conflit_sync", Locale, Partout),
    t("installation", Locale, EcoleSeulement),
    t("liaison_cloud", Locale, EcoleSeulement),
    t("passe_synchro", Locale, EcoleSeulement),
    t("cle_appareil", Locale, EcoleSeulement),
    t("code_appareil", Locale, EcoleSeulement),
    t("session_appareil", Locale, EcoleSeulement),
    t("tentative_session", Locale, EcoleSeulement),
    t("etat_appareil", Locale, EcoleSeulement),
    t("geste_marque", Locale, EcoleSeulement),
    t("geste_recu", Locale, EcoleSeulement),
    t("liaison_ecole", Locale, CloudSeulement),
    t("jeton_liaison", Locale, CloudSeulement),
    t("cle_privee_plateforme", Locale, CloudSeulement),
    t("code_verification", Locale, CloudSeulement),
    t("origine_fiche", Locale, CloudSeulement),
    t("code_liaison", Locale, CloudSeulement),
    t("session_portail", Locale, CloudSeulement),
    t("code_activation_perime", Locale, CloudSeulement),
    t("tentative_connexion", Locale, CloudSeulement),
    t("demande_de_code", Locale, CloudSeulement),
    // Référentiels nationaux
    t("region", Nationale, Partout),
    t("prefecture", Nationale, Partout),
    t("commune", Nationale, Partout),
    t("localite", Nationale, Partout),
    t("cycle", Nationale, Partout),
    t("niveau", Nationale, Partout),
    t("serie", Nationale, Partout),
    t("niveau_serie", Nationale, Partout),
    t("matiere", Nationale, Partout),
    t("annee", Nationale, Partout),
    t("type_periode", Nationale, Partout),
    t("periode", Nationale, Partout),
    t("role", Nationale, Partout),
    t("permission", Nationale, Partout),
    t("role_permission", Nationale, Partout),
    // Globale
    t("utilisateur", Globale, Partout),
    // École
    t("ecole", Ecole, Partout),
    t("appareil", Ecole, Partout),
    t("ecole_cycle", Ecole, Partout),
    t("salle", Ecole, Partout),
    t("enseignant", Ecole, Partout),
    t("fonction", Ecole, Partout),
    t("fonction_permission", Ecole, Partout),
    t("affectation", Ecole, Partout),
    t("ajustement_permission", Ecole, Partout),
    t("historique_droit", Ecole, Partout),
    // École et année (tranche T1)
    t("annee_scolaire", EcoleAnnee, Partout),
    t("calendrier", EcoleAnnee, Partout),
    t("calendrier_periode", EcoleAnnee, Partout),
    t("programme", EcoleAnnee, Partout),
    t("classe", EcoleAnnee, Partout),
    t("attribution", EcoleAnnee, Partout),
    // Scolarité (tranche T1)
    t("eleve", Globale, Partout),
    t("matricule_ecole", Ecole, Partout),
    t("compteur_matricule", Locale, EcoleSeulement),
    t("import_liste", Locale, EcoleSeulement),
    t("import_liste_eleve", Locale, EcoleSeulement),
    t("tuteur", Ecole, Partout),
    t("inscription", EcoleAnnee, Partout),
    t("tutelle", EcoleAnnee, Partout),
    // Doublons et fusions : suivent la fiche élève (référence `portees.py`).
    t("doublon_potentiel", Globale, Partout),
    t("fusion_eleve", Globale, Partout),
    // Évaluations (tranche T2)
    t("type_evaluation", Nationale, Partout),
    t("mention", Nationale, Partout),
    t("examen_national", Nationale, Partout),
    t("ponderation", EcoleAnnee, Partout),
    t("evaluation", EcoleAnnee, Partout),
    t("note", EcoleAnnee, Partout),
    t("reouverture_periode", EcoleAnnee, Partout),
    t("bulletin", EcoleAnnee, Partout),
    t("bulletin_ligne", EcoleAnnee, Partout),
    t("distinction", EcoleAnnee, Partout),
    t("decision_fin_annee", EcoleAnnee, Partout),
    // Assiduité (tranche T4)
    t("motif_absence", Nationale, Partout),
    t("jour_sans_cours", EcoleAnnee, Partout),
    t("changement_mode_appel", EcoleAnnee, Partout),
    t("dispense", EcoleAnnee, Partout),
    t("type_faute", Ecole, Partout),
    t("type_sanction", Ecole, Partout),
    t("incident", EcoleAnnee, Partout),
    t("implication", EcoleAnnee, Partout),
    t("conseil_discipline", EcoleAnnee, Partout),
    t("sanction", EcoleAnnee, Partout),
    t("note_conduite", EcoleAnnee, Partout),
    t("seuil_alerte_discipline", EcoleAnnee, Partout),
    // Transferts entre écoles (T7 TR1)
    t("transfert", EcoleAnnee, Partout),
    t("transfert_recu", EcoleAnnee, Partout),
    t("note_recue", EcoleAnnee, Partout),
    t("absence_recue", EcoleAnnee, Partout),
    t("accuse_transfert", EcoleAnnee, Partout),
    t("controle_transfert", EcoleAnnee, Partout),
    t("admission_recue", EcoleAnnee, Partout),
    t("session_examen_blanc", EcoleAnnee, Partout),
    t("epreuve_examen_blanc", EcoleAnnee, Partout),
    t("resultat_examen_blanc", EcoleAnnee, Partout),
    t("releve_examen_national", EcoleAnnee, Partout),
    t("note_examen_national", EcoleAnnee, Partout),
    t("grille_horaire", EcoleAnnee, Partout),
    t("grille_cible", EcoleAnnee, Partout),
    t("creneau", EcoleAnnee, Partout),
    t("version_emploi_du_temps", EcoleAnnee, Partout),
    t("seance", EcoleAnnee, Partout),
    t("indisponibilite_enseignant", EcoleAnnee, Partout),
    t("avis_enseignant", EcoleAnnee, Partout),
    t("modification_seance", EcoleAnnee, Partout),
    t("absence_enseignant", EcoleAnnee, Partout),
    // Finances (T5) : jamais vers une autre école ; le cloud n'en garde qu'une sauvegarde (D39).
    t("mode_paiement", Nationale, Partout),
    t("ecole_mode_paiement", Ecole, Partout),
    t("type_frais", Ecole, Partout),
    t("tarif", EcoleAnnee, Partout),
    t("echeance_tarif", EcoleAnnee, Partout),
    t("frais_du", EcoleAnnee, Partout),
    t("echeance_eleve", EcoleAnnee, Partout),
    t("type_reduction", Ecole, Partout),
    t("reduction", EcoleAnnee, Partout),
    t("arrete_caisse", EcoleAnnee, Partout),
    t("paiement", EcoleAnnee, Partout),
    t("paiement_ligne", EcoleAnnee, Partout),
    t("politique_impaye", EcoleAnnee, Partout),
    t("derogation_impaye", EcoleAnnee, Partout),
    t("appel", EcoleAnnee, Partout),
    t("absence", EcoleAnnee, Partout),
    // Portails (T6, D-034)
    t("cle_plateforme", Nationale, Partout),
    t("rattachement_compte", Ecole, Partout),
    t("confirmation_rattachement", Ecole, Partout),
    t("demande_portail", EcoleAnnee, Partout),
    t("reponse_demande", EcoleAnnee, Partout),
    // Messages (T6 P4, D-038)
    t("configuration_canal", Ecole, Partout),
    t("modele_message", Ecole, Partout),
    t("message", EcoleAnnee, Partout),
    t("destinataire_message", EcoleAnnee, Partout),
    t("lecture_message", EcoleAnnee, Partout),
    t("regle_notification", EcoleAnnee, Partout),
    t("regle_notification_modele", EcoleAnnee, Partout),
    t("relecture_comptes", Locale, EcoleSeulement),
    t("reglage_messages", Ecole, Partout),
    t("envoi_message", EcoleAnnee, Partout),
    t("mouvement_credit", Ecole, Partout),
];

/// Tables d'école **écrites au cloud** (D-006, T18 ; D-034 point 4) : elles descendent vers
/// leur école et ne montent jamais.
pub const ECRITES_AU_CLOUD: &[&str] = &[
    "confirmation_rattachement",
    "demande_portail",
    "lecture_message",
    "envoi_message",
    "mouvement_credit",
    "accuse_transfert",
    "controle_transfert",
];

/// Vrai si la table est écrite au cloud.
pub fn ecrite_au_cloud(nom: &str) -> bool {
    ECRITES_AU_CLOUD.contains(&nom)
}

/// La déclaration d'une table, si elle existe.
pub fn table(nom: &str) -> Option<&'static Table> {
    TABLES.iter().find(|t| t.nom == nom)
}

/// Les tables attendues dans la base d'un serveur.
pub fn tables_de(serveur: crate::base::Serveur) -> impl Iterator<Item = &'static Table> {
    use crate::base::Serveur as S;
    TABLES.iter().filter(move |t| {
        matches!(
            (t.presence, serveur),
            (Partout, _) | (EcoleSeulement, S::Ecole) | (CloudSeulement, S::Cloud)
        )
    })
}
