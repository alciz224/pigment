//! L'erreur centrale du moteur (ARCHITECTURE.md § 5).
//!
//! Sept familles. Ce que voit l'utilisateur ([`Erreur::message_utilisateur`]) est séparé
//! des détails techniques, qui ne vont que dans le journal, sous une référence que
//! l'utilisateur peut transmettre.

use std::borrow::Cow;
use std::fmt;

/// La famille d'une erreur : elle décide de ce que voit l'utilisateur et de ce qui est journalisé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Famille {
    Validation,
    Metier,
    Introuvable,
    Interdit,
    Conflit,
    Integrite,
    Technique,
}

/// Toute erreur que le cœur peut renvoyer.
#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    /// Une valeur saisie ne convient pas.
    #[error("{message}")]
    Validation {
        code: &'static str,
        message: Cow<'static, str>,
    },
    /// Une règle métier refuse l'opération.
    #[error("{message}")]
    Metier {
        code: &'static str,
        message: Cow<'static, str>,
    },
    /// La donnée demandée n'existe pas (ou n'est pas visible depuis cette école).
    #[error("introuvable : {entite}")]
    Introuvable { entite: &'static str },
    /// L'utilisateur n'a pas le droit de faire cette opération.
    #[error("interdit : {permission}")]
    Interdit { permission: String },
    /// La donnée a été modifiée entre-temps, ou une autre opération l'occupe.
    #[error("{message}")]
    Conflit {
        code: &'static str,
        message: Cow<'static, str>,
    },
    /// La base a refusé ce que le cœur aurait dû empêcher : un oubli à corriger.
    #[error("contrainte {contrainte} (référence {reference})")]
    Integrite {
        contrainte: String,
        reference: String,
    },
    /// Panne, configuration, transaction échouée.
    #[error("erreur technique (référence {reference})")]
    Technique {
        reference: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl Erreur {
    pub fn famille(&self) -> Famille {
        match self {
            Erreur::Validation { .. } => Famille::Validation,
            Erreur::Metier { .. } => Famille::Metier,
            Erreur::Introuvable { .. } => Famille::Introuvable,
            Erreur::Interdit { .. } => Famille::Interdit,
            Erreur::Conflit { .. } => Famille::Conflit,
            Erreur::Integrite { .. } => Famille::Integrite,
            Erreur::Technique { .. } => Famille::Technique,
        }
    }

    /// Code stable, pour les clients et les tests.
    pub fn code(&self) -> &str {
        match self {
            Erreur::Validation { code, .. }
            | Erreur::Metier { code, .. }
            | Erreur::Conflit { code, .. } => code,
            Erreur::Introuvable { .. } => "INTROUVABLE",
            Erreur::Interdit { .. } => "INTERDIT",
            Erreur::Integrite { .. } => "INTEGRITE",
            Erreur::Technique { .. } => "TECHNIQUE",
        }
    }

    /// Le message destiné à l'utilisateur. Jamais de détail technique.
    pub fn message_utilisateur(&self) -> String {
        match self {
            Erreur::Validation { message, .. }
            | Erreur::Metier { message, .. }
            | Erreur::Conflit { message, .. } => message.to_string(),
            Erreur::Introuvable { .. } => "Donnée introuvable.".to_owned(),
            Erreur::Interdit { .. } => {
                "Vous n'avez pas le droit de faire cette opération.".to_owned()
            }
            Erreur::Integrite { reference, .. } | Erreur::Technique { reference, .. } => {
                format!("Erreur technique. Référence à transmettre : {reference}.")
            }
        }
    }

    pub fn validation(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Erreur::Validation {
            code,
            message: message.into(),
        }
    }

    pub fn metier(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Erreur::Metier {
            code,
            message: message.into(),
        }
    }

    pub fn conflit(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Erreur::Conflit {
            code,
            message: message.into(),
        }
    }

    /// « Modifiée entre-temps » : la version lue n'est plus celle de la base (verrou optimiste).
    pub fn modifiee_entre_temps() -> Self {
        Erreur::conflit(
            "MODIFIEE_ENTRE_TEMPS",
            "Cette donnée a été modifiée entre-temps par quelqu'un d'autre : rechargez-la.",
        )
    }

    pub fn interdit(permission: &str) -> Self {
        Erreur::Interdit {
            permission: permission.to_owned(),
        }
    }

    /// Enveloppe une panne en erreur technique et la journalise avec sa référence.
    pub fn technique(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        let reference = nouvelle_reference();
        tracing::error!(%reference, erreur = %source, "erreur technique");
        Erreur::Technique {
            reference,
            source: Box::new(source),
        }
    }
}

/// Une référence courte, unique, que l'utilisateur peut lire au téléphone.
fn nouvelle_reference() -> String {
    let id = uuid::Uuid::now_v7().simple().to_string();
    id[id.len() - 8..].to_uppercase()
}

/// Vrai si PostgreSQL demande de rejouer la transaction (sérialisation, interblocage).
pub fn est_rejouable(erreur: &sqlx::Error) -> bool {
    matches!(
        erreur.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("40001" | "40P01")
    )
}

// ---------------------------------------------------------------------------
// Traduction des refus de PostgreSQL
// ---------------------------------------------------------------------------

/// Comment reconnaître une contrainte (ou un code levé par un déclencheur).
#[derive(Debug, Clone, Copy)]
pub enum Motif {
    Exact(&'static str),
    Suffixe(&'static str),
}

/// La traduction d'une contrainte nommée en erreur métier.
#[derive(Debug, Clone, Copy)]
pub struct Traduction {
    pub motif: Motif,
    pub famille: Famille,
    pub code: &'static str,
    pub message: &'static str,
}

const fn exact(
    nom: &'static str,
    famille: Famille,
    code: &'static str,
    message: &'static str,
) -> Traduction {
    Traduction {
        motif: Motif::Exact(nom),
        famille,
        code,
        message,
    }
}

const fn suffixe(
    fin: &'static str,
    famille: Famille,
    code: &'static str,
    message: &'static str,
) -> Traduction {
    Traduction {
        motif: Motif::Suffixe(fin),
        famille,
        code,
        message,
    }
}

use Famille::{Conflit, Integrite, Metier, Validation};

/// Toutes les contraintes nommées et tous les codes levés par les déclencheurs.
/// Un test échoue si une contrainte de la base n'est pas couverte ici.
pub const TRADUCTIONS: &[Traduction] = &[
    // --- Codes levés par les déclencheurs (ERRCODE P0001)
    exact(
        "IDENTIFIANT_IMMUABLE",
        Integrite,
        "IDENTIFIANT_IMMUABLE",
        "L'identifiant d'une donnée ne change jamais.",
    ),
    exact(
        "TRACE_IMMUABLE",
        Metier,
        "TRACE_IMMUABLE",
        "Une trace ne se modifie ni ne s'efface.",
    ),
    exact(
        "ROLE_PERMISSION_PORTEE_DIFFERENTE",
        Metier,
        "ROLE_PERMISSION_PORTEE_DIFFERENTE",
        "Un rôle ne reçoit que des permissions de sa portée.",
    ),
    exact(
        "AFFECTATION_ROLE_NON_AFFECTABLE",
        Metier,
        "AFFECTATION_ROLE_NON_AFFECTABLE",
        "Les rôles parent et élève ne s'attribuent pas : ils viennent de la tutelle ou de l'inscription.",
    ),
    exact(
        "AFFECTATION_PORTEE_ECOLE",
        Metier,
        "AFFECTATION_PORTEE_ECOLE",
        "Un rôle d'école s'attribue dans une école, un rôle de plateforme sans école.",
    ),
    exact(
        "PERMISSION_NON_ATTRIBUABLE",
        Metier,
        "PERMISSION_NON_ATTRIBUABLE",
        "Cette permission ne peut pas être attribuée ici (verrouillée ou hors de l'école).",
    ),
    exact(
        "AJUSTEMENT_ROLE_INTERDIT",
        Metier,
        "AJUSTEMENT_ROLE_INTERDIT",
        "Les permissions de ce rôle ne s'ajustent pas.",
    ),
    // --- Contraintes nommées une à une
    exact(
        "journal_modification_seq_unique",
        Integrite,
        "JOURNAL",
        "Numéro de journal en double.",
    ),
    exact(
        "niveau_id_cycle_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "periode_id_type_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "niveau_serie_unique",
        Metier,
        "NIVEAU_SERIE_DEJA_DECLAREE",
        "Cette série est déjà déclarée pour ce niveau.",
    ),
    exact(
        "appareil_code_jamais_reutilise",
        Metier,
        "APPAREIL_CODE_DEJA_UTILISE",
        "Ce code d'appareil a déjà servi dans l'école ; il ne peut pas être réutilisé.",
    ),
    exact(
        "appareil_un_serveur_actif",
        Metier,
        "SERVEUR_ECOLE_DEJA_ACTIF",
        "L'école a déjà un serveur actif.",
    ),
    exact(
        "appareil_nom_unique",
        Metier,
        "APPAREIL_NOM_DEJA_UTILISE",
        "Un appareil porte déjà ce nom dans l'école.",
    ),
    exact(
        "ecole_cycle_unique",
        Metier,
        "CYCLE_DEJA_OFFERT",
        "L'école propose déjà ce cycle.",
    ),
    exact(
        "salle_nom_unique",
        Metier,
        "SALLE_NOM_DEJA_UTILISE",
        "Une salle porte déjà ce nom dans l'école.",
    ),
    exact(
        "enseignant_matricule_unique",
        Metier,
        "ENSEIGNANT_MATRICULE_DEJA_UTILISE",
        "Un enseignant porte déjà ce matricule dans l'école.",
    ),
    exact(
        "fonction_code_unique",
        Metier,
        "FONCTION_CODE_DEJA_UTILISE",
        "Une fonction porte déjà ce code dans l'école.",
    ),
    exact(
        "enseignant_utilisateur_unique",
        Metier,
        "ENSEIGNANT_COMPTE_DEJA_LIE",
        "Ce compte est déjà lié à un enseignant de l'école.",
    ),
    exact(
        "fonction_permission_unique",
        Metier,
        "PERMISSION_DEJA_ATTRIBUEE",
        "Cette fonction a déjà cette permission.",
    ),
    exact(
        "role_permission_unique",
        Metier,
        "PERMISSION_DEJA_ATTRIBUEE",
        "Ce rôle a déjà cette permission.",
    ),
    exact(
        "affectation_unique",
        Metier,
        "AFFECTATION_DEJA_EXISTANTE",
        "Cette personne a déjà ce rôle dans l'école.",
    ),
    exact(
        "ajustement_permission_unique",
        Metier,
        "AJUSTEMENT_DEJA_EXISTANT",
        "Cet ajustement existe déjà.",
    ),
    exact(
        "utilisateur_identifiant_unique",
        Metier,
        "IDENTIFIANT_DEJA_UTILISE",
        "Cet identifiant de connexion est déjà utilisé.",
    ),
    exact(
        "utilisateur_telephone_unique",
        Metier,
        "TELEPHONE_DEJA_UTILISE",
        "Ce numéro de téléphone sert déjà à un autre compte.",
    ),
    exact(
        "utilisateur_email_unique",
        Metier,
        "EMAIL_DEJA_UTILISE",
        "Cette adresse e-mail sert déjà à un autre compte.",
    ),
    exact(
        "ecole_code_officiel_unique",
        Metier,
        "CODE_OFFICIEL_DEJA_UTILISE",
        "Une école porte déjà ce code officiel.",
    ),
    exact(
        "utilisateur_moyen_ouverture",
        Validation,
        "COMPTE_SANS_MOYEN_OUVERTURE",
        "Un compte doit avoir un mot de passe ou un code d'activation.",
    ),
    exact(
        "utilisateur_telephone_verifie_renseigne",
        Validation,
        "TELEPHONE_ABSENT",
        "Un téléphone vérifié doit être renseigné.",
    ),
    exact(
        "utilisateur_email_verifie_renseigne",
        Validation,
        "EMAIL_ABSENT",
        "Une adresse vérifiée doit être renseignée.",
    ),
    exact(
        "affectation_role_ou_fonction",
        Validation,
        "AFFECTATION_ROLE_OU_FONCTION",
        "Une affectation porte soit un rôle, soit une fonction d'école.",
    ),
    exact(
        "affectation_dates_ordonnees",
        Validation,
        "DATES_ORDONNEES",
        "La date de fin doit suivre la date de début.",
    ),
    exact(
        "affectation_fonction_avec_ecole",
        Validation,
        "FONCTION_SANS_ECOLE",
        "Une fonction d'école s'attribue dans une école.",
    ),
    exact(
        "installation_ligne_unique",
        Integrite,
        "INSTALLATION_UNIQUE",
        "Une seule installation par serveur.",
    ),
    // --- Organisation de l'année (tranche T1)
    exact(
        "ANNEE_CLOTUREE",
        Metier,
        "ANNEE_CLOTUREE",
        "Cette année scolaire est clôturée : elle ne se modifie plus.",
    ),
    exact(
        "PASSAGE_DE_STATUT_INTERDIT",
        Metier,
        "PASSAGE_DE_STATUT_INTERDIT",
        "Une année passe de la préparation à « en cours », puis à « clôturée », jamais en arrière.",
    ),
    exact(
        "PERIODE_HORS_ANNEE",
        Metier,
        "PERIODE_HORS_ANNEE",
        "Une période reste à l'intérieur des dates de l'année scolaire.",
    ),
    exact(
        "SERIE_REQUISE",
        Validation,
        "SERIE_REQUISE",
        "Ce niveau a des séries : en choisir une pour la classe.",
    ),
    exact(
        "CLASSE_UTILISEE",
        Metier,
        "CLASSE_UTILISEE",
        "Cette classe a déjà servi (élèves, évaluations, appels, emploi du temps ou messages) : elle ne se retire plus.",
    ),
    exact(
        "CYCLE_RETIRE",
        Metier,
        "CYCLE_RETIRE",
        "Ce cycle vient d'être retiré de l'école : l'ajouter d'abord.",
    ),
    exact(
        "SALLE_UTILISEE",
        Metier,
        "SALLE_UTILISEE",
        "Cette salle sert encore à une classe ou à l'emploi du temps : les changer de salle d'abord.",
    ),
    exact(
        "SALLE_RETIREE",
        Metier,
        "SALLE_RETIREE",
        "Cette salle vient d'être retirée.",
    ),
    exact(
        "CLASSE_RETIREE",
        Metier,
        "CLASSE_RETIREE",
        "Cette classe vient d'être retirée.",
    ),
    exact(
        "PROGRAMME_RETIRE",
        Metier,
        "PROGRAMME_RETIRE",
        "Cette matière vient d'être retirée du programme.",
    ),
    exact(
        "PROGRAMME_AUTRE_LIGNE",
        Metier,
        "PROGRAMME_AUTRE_LIGNE",
        "Le programme de cette série vient de changer : recommencer.",
    ),
    exact(
        "MATIERE_DEJA_ATTRIBUEE",
        Metier,
        "MATIERE_DEJA_ATTRIBUEE",
        "Cette matière a déjà un enseignant dans la classe.",
    ),
    exact(
        "MATIERE_ATTRIBUEE",
        Metier,
        "MATIERE_ATTRIBUEE",
        "Cette matière est confiée à un enseignant dans au moins une classe : retirer d'abord l'attribution.",
    ),
    exact(
        "PROGRAMME_AUTRE_SERIE",
        Metier,
        "PROGRAMME_AUTRE_SERIE",
        "Cette ligne de programme est celle d'une autre série.",
    ),
    exact(
        "annee_scolaire_dates_ordre",
        Validation,
        "DATES_INVERSEES",
        "La fin de l'année doit venir après son début.",
    ),
    exact(
        "annee_scolaire_jours_de_repos_valide",
        Validation,
        "JOURS_DE_REPOS_INVALIDES",
        "Jours de repos : de 1 (lundi) à 7 (dimanche), avec au moins un jour de cours.",
    ),
    exact(
        "annee_scolaire_cloture_coherente",
        Integrite,
        "CLOTURE_INCOHERENTE",
        "Clôture incohérente.",
    ),
    exact(
        "annee_scolaire_annee_unique",
        Metier,
        "ANNEE_DEJA_OUVERTE",
        "Cette année est déjà ouverte dans l'école.",
    ),
    exact(
        "annee_scolaire_en_cours_unique",
        Metier,
        "ANNEE_DEJA_EN_COURS",
        "Une autre année est encore en cours : la clôturer d'abord.",
    ),
    exact(
        "calendrier_cycle_unique",
        Metier,
        "CALENDRIER_DEJA_OUVERT",
        "Ce cycle a déjà son découpage pour cette année.",
    ),
    exact(
        "calendrier_id_type_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "calendrier_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "calendrier_periode_dates_ordre",
        Validation,
        "DATES_INVERSEES",
        "La fin d'une période vient après son début.",
    ),
    exact(
        "calendrier_periode_chevauchement",
        Metier,
        "PERIODES_CHEVAUCHEES",
        "Cette période chevauche une autre période du calendrier.",
    ),
    exact(
        "calendrier_periode_unique",
        Metier,
        "PERIODE_DEJA_POSEE",
        "Cette période est déjà posée dans ce calendrier.",
    ),
    exact(
        "programme_heures_positives",
        Validation,
        "VALEUR_NEGATIVE",
        "Un nombre d'heures par semaine ne peut pas être négatif.",
    ),
    exact(
        "programme_id_niveau_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "programme_matiere_unique",
        Metier,
        "MATIERE_DEJA_AU_PROGRAMME",
        "Cette matière est déjà au programme de ce niveau cette année : modifier la ligne existante.",
    ),
    exact(
        "classe_id_niveau_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "classe_maitre_requis",
        Metier,
        "MAITRE_REQUIS",
        "Une classe confiée à un maître a toujours un maître.",
    ),
    exact(
        "classe_nom_unique",
        Metier,
        "CLASSE_NOM_DEJA_UTILISE",
        "Une classe porte déjà ce nom cette année.",
    ),
    exact(
        "attribution_unique",
        Metier,
        "MATIERE_DEJA_ATTRIBUEE",
        "Cette matière a déjà un enseignant dans cette classe.",
    ),
    // --- Scolarité (tranche T1)
    exact(
        "DATE_HORS_ANNEE",
        Validation,
        "DATE_HORS_ANNEE",
        "Cette date est en dehors de l'année scolaire.",
    ),
    exact(
        "CLASSE_AUTRE_SERIE",
        Metier,
        "CLASSE_AUTRE_SERIE",
        "Cette classe est celle d'une autre série que l'élève.",
    ),
    exact(
        "INSCRIPTION_HORS_ANNEE",
        Metier,
        "INSCRIPTION_HORS_ANNEE",
        "Des inscriptions seraient en dehors des nouvelles dates de l'année.",
    ),
    exact(
        "CLASSE_NON_VIDE",
        Metier,
        "CLASSE_NON_VIDE",
        "Cette classe a des élèves : sa série ne change plus.",
    ),
    exact(
        "annee_scolaire_id_ecole_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "eleve_date_naissance_plausible",
        Validation,
        "DATE_NAISSANCE_INVALIDE",
        "Date de naissance invalide : vérifier l'année.",
    ),
    exact(
        "eleve_fusion_distincte",
        Integrite,
        "FUSION_INCOHERENTE",
        "Fusion incohérente.",
    ),
    exact(
        "eleve_matricule_national_unique",
        Metier,
        "MATRICULE_NATIONAL_DEJA_UTILISE",
        "Ce matricule national est déjà celui d'un autre élève.",
    ),
    exact(
        "eleve_utilisateur_unique",
        Metier,
        "COMPTE_DEJA_LIE",
        "Ce compte est déjà celui d'un autre élève.",
    ),
    exact(
        "matricule_ecole_eleve_unique",
        Integrite,
        "MATRICULE_EN_DOUBLE",
        "Cet élève a déjà un matricule dans l'école.",
    ),
    exact(
        "matricule_ecole_matricule_unique",
        Metier,
        "MATRICULE_DEJA_UTILISE",
        "Ce matricule est déjà utilisé dans l'école.",
    ),
    exact(
        "tuteur_utilisateur_unique",
        Metier,
        "COMPTE_DEJA_LIE",
        "Ce compte est déjà celui d'un autre tuteur de l'école.",
    ),
    exact(
        "inscription_sortie_coherente",
        Validation,
        "DATE_SORTIE_MANQUANTE",
        "Un départ a une date ; une inscription en cours n'en a pas.",
    ),
    exact(
        "inscription_dates_ordre",
        Validation,
        "SORTIE_AVANT_ENTREE",
        "La date de sortie vient après la date d'entrée.",
    ),
    exact(
        "inscription_repartition_coherente",
        Integrite,
        "REPARTITION_INCOHERENTE",
        "Répartition incohérente.",
    ),
    exact(
        "inscription_origine_distincte",
        Integrite,
        "ORIGINE_INCOHERENTE",
        "Inscription d'origine incohérente.",
    ),
    exact(
        "inscription_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "inscription_id_eleve_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "inscription_motif_sortie_court",
        Validation,
        "TEXTE_TROP_LONG",
        "Le motif du départ tient en 500 caractères.",
    ),
    exact(
        "inscription_motif_sortie_coherent",
        Integrite,
        "INTEGRITE",
        "Le motif du départ ne se garde que pour un élève qui a arrêté l'école.",
    ),
    exact(
        "inscription_active_unique",
        Metier,
        "ELEVE_DEJA_INSCRIT",
        "Cet élève est déjà inscrit cette année dans l'école.",
    ),
    exact(
        "inscription_origine_unique",
        Integrite,
        "ORIGINE_DEJA_SUIVIE",
        "Cette inscription a déjà une suivante.",
    ),
    exact(
        "tutelle_unique",
        Metier,
        "TUTEUR_DEJA_RATTACHE",
        "Ce tuteur est déjà rattaché à l'élève.",
    ),
    exact(
        "tutelle_contact_principal_unique",
        Metier,
        "CONTACT_PRINCIPAL_DEJA_DESIGNE",
        "L'élève a déjà un contact principal : le changer plutôt.",
    ),
    // --- Doublons et fusion (tranche T1)
    exact(
        "ELEVE_FUSIONNE",
        Metier,
        "ELEVE_FUSIONNE",
        "Cette fiche a été fusionnée dans une autre : utiliser la fiche gardée.",
    ),
    exact(
        "doublon_potentiel_paire_ordonnee",
        Integrite,
        "PAIRE_NON_ORDONNEE",
        "Paire non ordonnée.",
    ),
    exact(
        "doublon_potentiel_portee_coherente",
        Integrite,
        "PORTEE_INCOHERENTE",
        "Portée incohérente.",
    ),
    exact(
        "doublon_potentiel_examen_coherent",
        Integrite,
        "EXAMEN_INCOHERENT",
        "Examen incohérent.",
    ),
    exact(
        "doublon_potentiel_paire_unique",
        Metier,
        "DOUBLON_DEJA_CONNU",
        "Cette paire est déjà connue.",
    ),
    exact(
        "fusion_eleve_fiches_distinctes",
        Validation,
        "MEME_FICHE",
        "C'est deux fois la même fiche.",
    ),
    exact(
        "fusion_eleve_portee_coherente",
        Integrite,
        "PORTEE_INCOHERENTE",
        "Portée incohérente.",
    ),
    exact(
        "fusion_eleve_annulation_coherente",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Annulation incohérente.",
    ),
    exact(
        "fusion_eleve_fusionne_unique",
        Metier,
        "ELEVE_FUSIONNE",
        "Cette fiche a déjà été fusionnée dans une autre.",
    ),
    // --- Évaluations (T2, E1)
    exact(
        "classe_id_cycle_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "calendrier_id_cycle_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "calendrier_periode_id_calendrier_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "attribution_id_classe_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "evaluation_id_classe_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "mention_seuil_unique",
        Metier,
        "SEUIL_DEJA_UTILISE",
        "Une autre mention a déjà ce seuil.",
    ),
    exact(
        "ponderation_unique",
        Conflit,
        "MODIFIEE_ENTRE_TEMPS",
        "Ce poids vient d'être posé par quelqu'un d'autre : rechargez.",
    ),
    exact(
        "note_unique",
        Conflit,
        "MODIFIEE_ENTRE_TEMPS",
        "Cette note vient d'être saisie par quelqu'un d'autre : rechargez la feuille.",
    ),
    exact(
        "note_valeur_coherente",
        Integrite,
        "NOTE_INCOHERENTE",
        "Note incohérente.",
    ),
    exact(
        "PERIODE_CLOTUREE",
        Metier,
        "PERIODE_CLOTUREE",
        "Cette période est clôturée : les bulletins sont faits. Pour corriger, la rouvrir pour la classe.",
    ),
    exact(
        "EVALUATION_HORS_PERIODE",
        Validation,
        "EVALUATION_HORS_PERIODE",
        "La date de l'évaluation doit tomber dans une période du calendrier de la classe.",
    ),
    exact(
        "TYPE_NON_PONDERE",
        Metier,
        "TYPE_NON_PONDERE",
        "Ce type d'évaluation n'a pas de poids dans ce calendrier : lui en donner un, sinon la note ne compterait nulle part.",
    ),
    exact(
        "NOTE_HORS_BAREME",
        Validation,
        "NOTE_HORS_BAREME",
        "La note dépasse le barème de l'évaluation.",
    ),
    exact(
        "EVALUATION_NOTEE",
        Metier,
        "EVALUATION_NOTEE",
        "Cette évaluation a déjà des notes : les effacer d'abord, ou la garder.",
    ),
    exact(
        "EVALUATION_SUPPRIMEE",
        Metier,
        "EVALUATION_SUPPRIMEE",
        "Cette évaluation a été supprimée.",
    ),
    exact(
        "JUSTIFICATION_INCONNUE",
        Metier,
        "JUSTIFICATION_INCONNUE",
        "L'élève n'a pas d'absence justifiée ce jour-là : justifier d'abord son absence, ou laisser la note « absent » ou « non saisie ».",
    ),
    exact(
        "DISPENSE_INCONNUE",
        Metier,
        "DISPENSE_INCONNUE",
        "Aucune dispense ne couvre cette matière ce jour-là : l'accorder d'abord, ou laisser la note « non saisie ».",
    ),
    exact(
        "ELEVE_AUTRE_CLASSE",
        Metier,
        "ELEVE_AUTRE_CLASSE",
        "Cet élève n'est pas dans la classe qui a passé cette évaluation.",
    ),
    exact(
        "NOTE_HORS_INSCRIPTION",
        Metier,
        "NOTE_HORS_INSCRIPTION",
        "Cet élève n'était pas inscrit le jour de l'évaluation.",
    ),
    exact(
        "INSCRIPTION_NOTEE",
        Metier,
        "INSCRIPTION_NOTEE",
        "Cet élève a déjà des notes dans sa classe : il ne se déplace plus, un changement de classe crée une nouvelle inscription.",
    ),
    exact(
        "ATTRIBUTION_EVALUEE",
        Metier,
        "ATTRIBUTION_EVALUEE",
        "Cette matière a déjà des évaluations dans la classe : remplacer l'enseignant plutôt que retirer la matière.",
    ),
    exact(
        "PONDERATION_UTILISEE",
        Metier,
        "PONDERATION_UTILISEE",
        "Des évaluations de ce type comptent déjà dans les moyennes : changer le poids plutôt que le retirer.",
    ),
    exact(
        "reouverture_periode_en_cours",
        Metier,
        "REOUVERTURE_EN_COURS",
        "Cette période est déjà rouverte pour cette classe.",
    ),
    exact(
        "reouverture_periode_fermeture_coherente",
        Integrite,
        "REOUVERTURE_INCOHERENTE",
        "Réouverture incohérente.",
    ),
    exact(
        "bulletin_valide_unique",
        Conflit,
        "MODIFIEE_ENTRE_TEMPS",
        "Ce bulletin vient d'être fait par quelqu'un d'autre : rechargez.",
    ),
    exact(
        "bulletin_classement_coherent",
        Integrite,
        "BULLETIN_INCOHERENT",
        "Bulletin incohérent.",
    ),
    exact(
        "bulletin_ligne_classement_coherent",
        Integrite,
        "BULLETIN_INCOHERENT",
        "Bulletin incohérent.",
    ),
    exact(
        "bulletin_ligne_unique",
        Integrite,
        "BULLETIN_INCOHERENT",
        "Bulletin incohérent : une matière en double.",
    ),
    exact(
        "distinction_unique",
        Conflit,
        "MODIFIEE_ENTRE_TEMPS",
        "Cette distinction vient d'être accordée par quelqu'un d'autre : rechargez.",
    ),
    exact(
        "PERIODE_NON_CLOTUREE",
        Metier,
        "PERIODE_NON_CLOTUREE",
        "Cette période n'est pas clôturée : ses notes se corrigent directement.",
    ),
    exact(
        "BULLETINS_NON_ANNULES",
        Integrite,
        "BULLETINS_NON_ANNULES",
        "Les bulletins de la classe doivent être annulés avant la réouverture.",
    ),
    exact(
        "REOUVERTURE_FERMEE",
        Metier,
        "REOUVERTURE_FERMEE",
        "Cette réouverture est déjà fermée.",
    ),
    exact(
        "BULLETIN_ANNULE",
        Metier,
        "BULLETIN_ANNULE",
        "Ce bulletin est annulé : un nouveau sera fait à la fermeture de la réouverture.",
    ),
    exact(
        "BULLETIN_FIGE",
        Metier,
        "BULLETIN_FIGE",
        "Un bulletin est figé : seules les appréciations changent. Pour corriger une note, rouvrir la période pour la classe.",
    ),
    exact(
        "DISTINCTION_HORS_CLASSE",
        Metier,
        "DISTINCTION_HORS_CLASSE",
        "L'élève doit être dans une classe du cycle de cette période.",
    ),
    exact(
        "INSCRIPTIONS_NON_REPARTIES",
        Metier,
        "INSCRIPTIONS_NON_REPARTIES",
        "Des élèves inscrits ne sont dans aucune classe : les répartir avant de clôturer l'année.",
    ),
    exact(
        "PERIODES_NON_CLOTUREES",
        Metier,
        "PERIODES_NON_CLOTUREES",
        "Des périodes ou des réouvertures sont encore ouvertes : les clôturer d'abord.",
    ),
    exact(
        "DECISIONS_MANQUANTES",
        Metier,
        "DECISIONS_MANQUANTES",
        "Des élèves n'ont pas encore leur décision de fin d'année.",
    ),
    exact(
        "decision_fin_annee_unique",
        Conflit,
        "MODIFIEE_ENTRE_TEMPS",
        "La décision de cet élève vient d'être prise par quelqu'un d'autre : rechargez.",
    ),
    exact(
        "decision_fin_annee_classement_coherent",
        Integrite,
        "DECISION_INCOHERENTE",
        "Décision incohérente : un rang sans moyenne.",
    ),
    exact(
        "decision_fin_annee_niveau_coherent",
        Metier,
        "DECISION_INCOHERENTE",
        "Un redoublement indique le niveau ; une attente d'examen n'en indique pas encore.",
    ),
    exact(
        "DECISION_HORS_INSCRIPTION",
        Metier,
        "DECISION_HORS_INSCRIPTION",
        "Cet élève n'est plus inscrit dans l'école.",
    ),
    exact(
        "DECISION_INCOHERENTE",
        Metier,
        "DECISION_INCOHERENTE",
        "Un élève qui redouble reste dans son niveau.",
    ),
    exact(
        "SERIE_REQUISE",
        Metier,
        "SERIE_REQUISE",
        "Le niveau suivant a des séries : indiquer la série.",
    ),
    exact(
        "NIVEAU_SUIVANT_REQUIS",
        Metier,
        "NIVEAU_SUIVANT_REQUIS",
        "Un élève admis passe dans un niveau : l'indiquer.",
    ),
    exact(
        "origine_fiche_unique",
        Integrite,
        "ORIGINE_FICHE_EN_DOUBLE",
        "Origine de fiche notée deux fois.",
    ),
    exact(
        "etat_synchro_partenaire_unique",
        Integrite,
        "ETAT_SYNCHRO_EN_DOUBLE",
        "État de synchronisation en double.",
    ),
    exact(
        "conflit_sync_resolution_coherente",
        Integrite,
        "CONFLIT_INCOHERENT",
        "Conflit incohérent : un auteur sans date de résolution.",
    ),
    exact(
        "liaison_ecole_revocation_coherente",
        Integrite,
        "LIAISON_INCOHERENTE",
        "Liaison incohérente : une clé active ne porte pas de date de révocation.",
    ),
    exact(
        "liaison_ecole_empreinte_unique",
        Integrite,
        "CLE_EN_DOUBLE",
        "Cette clé de liaison existe déjà.",
    ),
    exact(
        "liaison_ecole_ecole_active_unique",
        Conflit,
        "LIAISON_DEJA_ACTIVE",
        "Cette école a déjà une clé de liaison en service : révoquer l'ancienne d'abord.",
    ),
    exact(
        "jeton_liaison_empreinte_unique",
        Integrite,
        "JETON_EN_DOUBLE",
        "Jeton en double.",
    ),
    exact(
        "liaison_cloud_ligne_unique",
        Integrite,
        "LIAISON_UNIQUE",
        "Une seule liaison au cloud par serveur d'école.",
    ),
    exact(
        "passe_synchro_ligne_unique",
        Integrite,
        "PASSE_UNIQUE",
        "Un seul état d'échange avec le cloud par serveur d'école.",
    ),
    exact(
        "code_appareil_empreinte_unique",
        Integrite,
        "CODE_APPAREIL_EN_DOUBLE",
        "Ce code vient d'être donné à un autre appareil : recommencer.",
    ),
    exact(
        "cle_appareil_empreinte_unique",
        Integrite,
        "CLE_EN_DOUBLE",
        "Cette clé d'appareil existe déjà.",
    ),
    exact(
        "session_appareil_empreinte_unique",
        Integrite,
        "JETON_EN_DOUBLE",
        "Jeton de session en double.",
    ),
    exact(
        "code_appareil_dates_coherentes",
        Integrite,
        "CODE_APPAREIL_INCOHERENT",
        "Code d'appareil incohérent : il expire avant d'être donné.",
    ),
    exact(
        "session_appareil_dates_coherentes",
        Integrite,
        "SESSION_INCOHERENTE",
        "Session incohérente : elle expire avant d'être ouverte.",
    ),
    exact(
        "geste_recu_resolution_coherente",
        Integrite,
        "GESTE_INCOHERENT",
        "Geste incohérent : un geste tranché porte son auteur et sa date, et seulement lui.",
    ),
    // --- Assiduité (T4, A2)
    exact(
        "ABSENCE_DEJA_DECIDEE",
        Metier,
        "ABSENCE_DEJA_DECIDEE",
        "Une absence ne redevient pas « non justifiée » : refuser le justificatif, ce qui reste tracé.",
    ),
    exact(
        "DISPENSE_UTILISEE",
        Metier,
        "DISPENSE_UTILISEE",
        "Des notes « dispensé » s'appuient sur cette dispense : les corriger d'abord.",
    ),
    exact(
        "DISPENSE_HORS_INSCRIPTION",
        Validation,
        "DISPENSE_HORS_INSCRIPTION",
        "La dispense déborde du temps passé par l'élève dans l'école cette année : revoir ses dates.",
    ),
    exact(
        "MATIERE_HORS_PROGRAMME",
        Validation,
        "MATIERE_HORS_PROGRAMME",
        "Cette matière n'est pas au programme de la classe de l'élève : il n'y a rien à dispenser.",
    ),
    exact(
        "dispense_dates_ordre",
        Validation,
        "DATES_INVERSEES",
        "La fin d'une dispense vient après son début.",
    ),
    exact(
        "absence_enseignant_unique",
        Conflit,
        "ABSENCE_EN_DOUBLE",
        "Cette demi-journée de l'enseignant est déjà notée : la corriger.",
    ),
    exact(
        "absence_enseignant_minutes_coherentes",
        Validation,
        "MINUTES_RETARD_INCOHERENTES",
        "Un retard se compte en minutes, une absence non.",
    ),
    exact(
        "absence_enseignant_motif_requis",
        Validation,
        "MOTIF_REQUIS",
        "Dire pourquoi l'enseignant était absent.",
    ),
    exact(
        "absence_enseignant_decision_coherente",
        Integrite,
        "DECISION_INCOHERENTE",
        "Une décision dit qui l'a prise et quand.",
    ),
    // --- Assiduité (T4, A1)
    exact(
        "JOUR_SANS_COURS_HORS_ANNEE",
        Validation,
        "JOUR_SANS_COURS_HORS_ANNEE",
        "Un jour sans cours se déclare dans les dates de l'année scolaire.",
    ),
    exact(
        "ABSENCE_HORS_ANNEE",
        Validation,
        "HORS_ANNEE",
        "Cette date ne tombe pas dans l'année scolaire.",
    ),
    exact(
        "MODE_APPEL_AUTRE",
        Metier,
        "MODE_APPEL_AUTRE",
        "Cet appel ne correspond pas au mode d'appel de l'année (demi-journée, cours, ou début et fin de journée).",
    ),
    exact(
        "PAS_DE_COURS",
        Metier,
        "PAS_DE_COURS",
        "Pas de cours ce jour-là pour cette classe : pas d'appel.",
    ),
    exact(
        "ABSENCE_AUTRE_CLASSE",
        Metier,
        "ELEVE_AUTRE_CLASSE",
        "Cet élève n'est pas dans la classe de cet appel.",
    ),
    exact(
        "ABSENCE_HORS_INSCRIPTION",
        Metier,
        "ABSENCE_HORS_INSCRIPTION",
        "Cet élève n'était pas inscrit ce jour-là : vérifier sa date d'entrée ou de départ.",
    ),
    exact(
        "INSCRIPTION_AVEC_ABSENCES",
        Metier,
        "INSCRIPTION_AVEC_ABSENCES",
        "Cet élève a des absences enregistrées : son inscription ne se supprime pas.",
    ),
    exact(
        "INSCRIPTION_ABSENCE_COURS",
        Metier,
        "INSCRIPTION_ABSENCE_COURS",
        "Cet élève a des absences à des cours de sa classe : pour changer de classe, faire un changement de classe (nouvelle inscription).",
    ),
    exact(
        "ATTRIBUTION_APPELEE",
        Metier,
        "ATTRIBUTION_APPELEE",
        "Des appels ont été faits pour ce cours : changer d'enseignant plutôt que retirer le cours.",
    ),
    exact(
        "classe_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "jour_sans_cours_dates_ordre",
        Validation,
        "DATES_INVERSEES",
        "La fin d'un jour sans cours vient après son début (le même jour pour un seul jour).",
    ),
    exact(
        "appel_moment_coherent",
        Validation,
        "APPEL_INCOHERENT",
        "Un appel de journée entière dit s'il est fait au début ou à la fin ; les autres non.",
    ),
    exact(
        "appel_attribution_coherente",
        Validation,
        "APPEL_INCOHERENT",
        "Un appel de cours porte sur une demi-journée, pas sur la journée entière.",
    ),
    exact(
        "changement_mode_appel_depuis_unique",
        Conflit,
        "MODE_APPEL_EN_DOUBLE",
        "Un changement du mode d'appel est déjà prévu à partir de ce jour.",
    ),
    exact(
        "appel_unique",
        Conflit,
        "APPEL_EN_DOUBLE",
        "Cet appel est déjà enregistré : il se refait, il ne se double pas.",
    ),
    exact(
        "absence_unique",
        Conflit,
        "ABSENCE_EN_DOUBLE",
        "Cet élève est déjà signalé pour ce moment : corriger la ligne existante.",
    ),
    exact(
        "absence_minutes_coherentes",
        Validation,
        "MINUTES_RETARD_INTERDITES",
        "Seul un retard se compte en minutes.",
    ),
    exact(
        "absence_retard_mesure",
        Validation,
        "MINUTES_RETARD_REQUISES",
        "Un retard se compte en minutes.",
    ),
    exact(
        "absence_heure_depart_coherente",
        Validation,
        "HEURE_DEPART_INTERDITE",
        "Seul un départ anticipé porte une heure de départ.",
    ),
    exact(
        "absence_attribution_coherente",
        Validation,
        "ABSENCE_INCOHERENTE",
        "Une absence de cours porte sur une demi-journée, pas sur la journée entière.",
    ),
    exact(
        "absence_motif_requis",
        Validation,
        "MOTIF_REQUIS",
        "Dire pourquoi l'élève était absent : maladie, décès, convocation…",
    ),
    exact(
        "absence_justificatif_requis",
        Validation,
        "JUSTIFICATIF_REQUIS",
        "Dire ce qui a été présenté : certificat, mot du tuteur, convocation…",
    ),
    exact(
        "absence_hors_appel_depart",
        Integrite,
        "DEPART_HORS_APPEL",
        "Seul un départ anticipé se signale hors de l'appel.",
    ),
    exact(
        "absence_decision_coherente",
        Integrite,
        "DECISION_INCOHERENTE",
        "Une absence justifiée ou refusée porte qui l'a décidé et quand, et seulement elle.",
    ),
    // --- Finances, F1 (D60 à D62, D65)
    exact(
        "ecole_mode_paiement_unique",
        Conflit,
        "MODE_DEJA_ACCEPTE",
        "Ce mode de paiement est déjà accepté par l'école.",
    ),
    exact(
        "tarif_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "tarif_portee_simple",
        Validation,
        "PORTEE_DOUBLE",
        "Un tarif porte sur un cycle ou sur un niveau, pas les deux.",
    ),
    exact(
        "tarif_portee_unique",
        Conflit,
        "TARIF_EN_DOUBLE",
        "Ce frais a déjà un tarif pour cette portée cette année : modifier celui-là.",
    ),
    exact(
        "echeance_tarif_date_unique",
        Validation,
        "ECHEANCES_MEME_JOUR",
        "Deux échéances tombent le même jour : les regrouper en une seule.",
    ),
    exact(
        "CYCLE_NON_OFFERT",
        Metier,
        "CYCLE_NON_OFFERT",
        "Ce cycle n'est pas proposé par l'école : aucun élève n'aurait ce tarif.",
    ),
    exact(
        "TYPE_FRAIS_INACTIF",
        Metier,
        "TYPE_FRAIS_INACTIF",
        "Ce type de frais n'est plus actif dans l'école : le redéclarer avant de lui donner un tarif.",
    ),
    exact(
        "ECHEANCE_HORS_ANNEE",
        Validation,
        "ECHEANCE_HORS_ANNEE",
        "Une échéance tombe hors des dates de l'année scolaire.",
    ),
    exact(
        "ECHEANCIER_INCOMPLET",
        Validation,
        "ECHEANCIER_INCOMPLET",
        "Les échéances ne font pas le montant dû.",
    ),
    // --- Finances, F2 (D62 à D64, D142)
    exact(
        "inscription_id_annee_eleve_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "tarif_id_type_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "frais_du_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "frais_du_actif_unique",
        Conflit,
        "FRAIS_DEJA_DU",
        "Cet élève doit déjà ce frais cette année : un changement de classe ne le fait pas payer deux fois.",
    ),
    exact(
        "frais_du_annulation_coherente",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Un frais annulé porte son motif et sa date, et seulement lui.",
    ),
    exact(
        "echeance_eleve_date_unique",
        Validation,
        "ECHEANCES_MEME_JOUR",
        "Deux échéances tombent le même jour : les regrouper en une seule.",
    ),
    exact(
        "type_reduction_valeur_valide",
        Validation,
        "VALEUR_INVALIDE",
        "Un pourcentage de réduction est un entier de 1 à 100 ; un montant est supérieur à zéro.",
    ),
    exact(
        "reduction_valeur_valide",
        Validation,
        "VALEUR_INVALIDE",
        "Un pourcentage de réduction est un entier de 1 à 100 ; un montant est supérieur à zéro.",
    ),
    exact(
        "reduction_motif_non_vide",
        Validation,
        "MOTIF_OBLIGATOIRE",
        "Dire pourquoi cette réduction est accordée.",
    ),
    exact(
        "reduction_annulation_coherente",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Une réduction annulée porte son motif, son auteur et sa date, et seulement elle.",
    ),
    exact(
        "INSCRIPTION_INACTIVE",
        Metier,
        "INSCRIPTION_INACTIVE",
        "Cette inscription n'est plus en cours : un frais dessus serait dû par un élève parti.",
    ),
    exact(
        "FRAIS_ANNULE",
        Metier,
        "FRAIS_ANNULE",
        "Ce frais est annulé : il n'y a plus rien à y changer.",
    ),
    exact(
        "MONTANT_FIGE",
        Metier,
        "MONTANT_FIGE",
        "Le montant d'un frais est figé à sa création : accorder une réduction, ou annuler le frais.",
    ),
    exact(
        "TARIF_UTILISE",
        Metier,
        "TARIF_UTILISE",
        "Des élèves doivent ce tarif : annuler leurs frais avant de le retirer, ou changer son montant.",
    ),
    exact(
        "REDUCTION_FIGEE",
        Metier,
        "REDUCTION_FIGEE",
        "Une réduction ne change pas : l'annuler et en accorder une autre.",
    ),
    exact(
        "REDUCTION_TROP_ELEVEE",
        Metier,
        "REDUCTION_TROP_ELEVEE",
        "Les réductions dépassent ce qu'il reste à payer : elles créeraient un trop-perçu.",
    ),
    // --- Finances, F3 (D65, D66, D69, D148, D150)
    exact(
        "arrete_caisse_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "paiement_id_annee_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    exact(
        "arrete_caisse_jour_unique",
        Conflit,
        "ARRETE_EN_DOUBLE",
        "Cette personne a déjà un arrêté de caisse pour ce jour : le corriger.",
    ),
    exact(
        "arrete_caisse_ecart_calcule",
        Integrite,
        "ECART_FAUX",
        "L'écart d'un arrêté est l'argent compté moins les espèces attendues.",
    ),
    exact(
        "arrete_caisse_ecart_commente",
        Validation,
        "COMMENTAIRE_OBLIGATOIRE",
        "Un écart de caisse doit être expliqué.",
    ),
    exact(
        "arrete_caisse_validation_coherente",
        Integrite,
        "VALIDATION_INCOHERENTE",
        "Un arrêté validé porte qui l'a validé et quand, et seulement lui.",
    ),
    exact(
        "paiement_payeur_non_vide",
        Validation,
        "PAYEUR_OBLIGATOIRE",
        "Écrire le nom de la personne qui paie.",
    ),
    exact(
        "paiement_annulation_coherente",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Un paiement annulé porte son motif, son auteur et sa date, et seulement lui.",
    ),
    exact(
        "paiement_annulation_arretee",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Seule l'annulation d'un paiement déjà arrêté entre dans un arrêté.",
    ),
    exact(
        "paiement_numero_unique",
        Conflit,
        "RECU_EN_DOUBLE",
        "Ce numéro de reçu existe déjà dans l'école.",
    ),
    exact(
        "paiement_sequence_unique",
        Conflit,
        "RECU_EN_DOUBLE",
        "Ce numéro de reçu existe déjà dans l'école.",
    ),
    exact(
        "paiement_ligne_unique",
        Validation,
        "LIGNE_EN_DOUBLE",
        "Deux lignes règlent le même frais : les regrouper.",
    ),
    exact(
        "ARRETE_VALIDE",
        Metier,
        "ARRETE_VALIDE",
        "Cet arrêté est validé : il ne se modifie plus.",
    ),
    exact(
        "MODE_NON_ACCEPTE",
        Validation,
        "MODE_NON_ACCEPTE",
        "Ce mode de paiement n'est pas accepté par l'école.",
    ),
    exact(
        "REFERENCE_OBLIGATOIRE",
        Validation,
        "REFERENCE_OBLIGATOIRE",
        "Ce mode de paiement demande un numéro de transaction.",
    ),
    exact(
        "DATE_HORS_ANNEE",
        Validation,
        "DATE_HORS_ANNEE",
        "Cette date ne tombe pas dans l'année scolaire.",
    ),
    exact(
        "ENCAISSEMENT_AU_BUREAU",
        Metier,
        "ENCAISSEMENT_AU_BUREAU",
        "Les paiements s'encaissent au bureau de l'école, pas sur un téléphone.",
    ),
    exact(
        "PAIEMENT_FIGE",
        Metier,
        "PAIEMENT_FIGE",
        "Un paiement ne se modifie jamais : l'annuler avec un motif, puis faire un nouveau reçu.",
    ),
    exact(
        "PAIEMENT_INCOMPLET",
        Validation,
        "PAIEMENT_INCOMPLET",
        "Les lignes ne font pas le montant du reçu.",
    ),
    exact(
        "TROP_PERCU",
        Metier,
        "TROP_PERCU",
        "Ce versement dépasse ce qu'il reste à payer : l'école devrait rembourser la différence.",
    ),
    exact(
        "FRAIS_PAYE",
        Metier,
        "FRAIS_PAYE",
        "Ce frais a reçu des paiements : les annuler avant d'annuler le frais.",
    ),
    // --- Finances, F4 (D68, D143)
    exact(
        "politique_impaye_unique",
        Conflit,
        "POLITIQUE_EN_DOUBLE",
        "Cette conséquence est déjà posée pour ce type de frais : la corriger plutôt que d'en ajouter une.",
    ),
    exact(
        "politique_impaye_delai_positif",
        Validation,
        "DELAI_NEGATIF",
        "Un délai après échéance se compte en jours, à partir de 0.",
    ),
    exact(
        "derogation_impaye_active_unique",
        Conflit,
        "DEROGATION_EN_DOUBLE",
        "Cet élève a déjà une dérogation active pour cette conséquence.",
    ),
    exact(
        "derogation_impaye_retrait_coherent",
        Integrite,
        "RETRAIT_INCOHERENT",
        "Une dérogation retirée dit par qui et quand.",
    ),
    exact(
        "DEROGATION_FIGEE",
        Metier,
        "DEROGATION_FIGEE",
        "Une dérogation ne se modifie pas : la retirer, puis en accorder une nouvelle.",
    ),
    // --- Portails, P1 (D77, D84, D-034)
    exact(
        "cle_plateforme_active_unique",
        Conflit,
        "CLE_PLATEFORME_EN_DOUBLE",
        "La plateforme n'a qu'une clé en service.",
    ),
    exact(
        "rattachement_compte_cible_coherente",
        Integrite,
        "CIBLE_INCOHERENTE",
        "Un rattachement vise un tuteur ou un élève, un seul des deux.",
    ),
    exact(
        "rattachement_compte_forme_coherente",
        Integrite,
        "FORME_INCOHERENTE",
        "Un rattachement par QR ou par code garde le code ; un compte de secours ou du personnel est connu d'emblée.",
    ),
    exact(
        "rattachement_compte_statut_coherent",
        Integrite,
        "STATUT_INCOHERENT",
        "Un rattachement confirmé a son compte ; un rejet a son motif ; un rattachement traité a sa date.",
    ),
    exact(
        "rattachement_compte_tuteur_unique",
        Conflit,
        "RATTACHEMENT_EN_ATTENTE",
        "Ce tuteur a déjà un compte rattaché ou un rattachement en attente.",
    ),
    exact(
        "rattachement_compte_eleve_unique",
        Conflit,
        "RATTACHEMENT_EN_ATTENTE",
        "Cet élève a déjà un compte rattaché ou un rattachement en attente.",
    ),
    exact(
        "confirmation_rattachement_coherente",
        Integrite,
        "CONFIRMATION_INCOHERENTE",
        "Une confirmation donne le compte ; un rejet donne son motif.",
    ),
    exact(
        "confirmation_rattachement_unique",
        Conflit,
        "DEJA_CONFIRME",
        "Ce rattachement a déjà reçu sa réponse du cloud.",
    ),
    exact(
        "cle_privee_plateforme_unique",
        Conflit,
        "CLE_PLATEFORME_EN_DOUBLE",
        "La plateforme n'a qu'une clé en service.",
    ),
    exact(
        "code_verification_but_coherent",
        Integrite,
        "CODE_INCOHERENT",
        "Un code de création porte la demande ; un code de mot de passe porte le compte.",
    ),
    exact(
        "code_liaison_empreinte_unique",
        Conflit,
        "CODE_LIAISON_EN_DOUBLE",
        "Ce code de liaison existe déjà ; en produire un autre.",
    ),
    // --- Examens nationaux, M11b (D111, D-048)
    exact(
        "examen_national_niveau_unique",
        Conflit,
        "EXAMEN_EXISTANT",
        "Ce niveau a déjà son examen national.",
    ),
    exact(
        "releve_examen_national_moyenne_bareme",
        Validation,
        "NOTE_HORS_BAREME",
        "La moyenne du relevé dépasse sa note maximale.",
    ),
    exact(
        "releve_examen_national_unique",
        Conflit,
        "RELEVE_EXISTANT",
        "Le relevé de cet élève pour cet examen est déjà enregistré.",
    ),
    exact(
        "RELEVE_IDENTITE_FIGEE",
        Metier,
        "RELEVE_IDENTITE_FIGEE",
        "L'élève et l'examen d'un relevé ne changent pas : le retirer et le saisir de nouveau.",
    ),
    exact(
        "RELEVE_AUTRE_ELEVE",
        Integrite,
        "INTEGRITE",
        "Le relevé appartient à l'élève de l'inscription.",
    ),
    exact(
        "RELEVE_AUTRE_NIVEAU",
        Validation,
        "RELEVE_AUTRE_NIVEAU",
        "Cet élève n'est pas dans la classe de cet examen.",
    ),
    exact(
        "note_examen_national_bareme",
        Validation,
        "NOTE_HORS_BAREME",
        "Une note du relevé dépasse sa note maximale.",
    ),
    // --- Examens blancs, M11a (D110, D-047)
    exact(
        "session_examen_blanc_dates_ordre",
        Validation,
        "DATES_INCOHERENTES",
        "La session finit le jour où elle commence ou après.",
    ),
    exact(
        "SESSION_AUTRE_CYCLE",
        Validation,
        "SESSION_AUTRE_CYCLE",
        "La période choisie n'est pas celle du cycle de ce niveau cette année.",
    ),
    exact(
        "SESSION_HORS_PERIODE",
        Validation,
        "SESSION_HORS_PERIODE",
        "Les dates de la session doivent tenir dans une période du calendrier du niveau.",
    ),
    exact(
        "SESSION_LANCEE",
        Metier,
        "SESSION_LANCEE",
        "La session est lancée : ses épreuves, son niveau et ses dates ne changent plus.",
    ),
    exact(
        "SESSION_STATUT_INVALIDE",
        Metier,
        "SESSION_STATUT_INVALIDE",
        "Une session se prépare, se lance, se publie, puis se rouvre seulement pour corriger.",
    ),
    exact(
        "SESSION_NOTEE",
        Metier,
        "SESSION_NOTEE",
        "Des notes sont déjà saisies pour cet examen : il ne revient plus en préparation.",
    ),
    exact(
        "epreuve_examen_blanc_heures_ordre",
        Validation,
        "HEURES_INCOHERENTES",
        "L'épreuve finit après l'heure où elle commence.",
    ),
    exact(
        "epreuve_examen_blanc_matiere_unique",
        Conflit,
        "EPREUVE_EXISTANTE",
        "Cette matière a déjà son épreuve dans la session.",
    ),
    exact(
        "EPREUVE_HORS_SESSION",
        Validation,
        "EPREUVE_HORS_SESSION",
        "L'épreuve a lieu pendant la session.",
    ),
    exact(
        "EPREUVE_HORS_PROGRAMME",
        Validation,
        "EPREUVE_HORS_PROGRAMME",
        "Cette matière n'est pas au programme de ce niveau.",
    ),
    exact(
        "evaluation_epreuve_classe_unique",
        Integrite,
        "INTEGRITE",
        "Une épreuve n'a qu'une évaluation par classe.",
    ),
    exact(
        "EVALUATION_D_EXAMEN_BLANC",
        Metier,
        "EVALUATION_D_EXAMEN_BLANC",
        "Cette évaluation est une épreuve d'examen blanc : elle suit sa session et ne se change pas à la main.",
    ),
    exact(
        "resultat_examen_blanc_rang_sans_moyenne",
        Integrite,
        "INTEGRITE",
        "Un élève sans moyenne n'a pas de rang.",
    ),
    exact(
        "resultat_examen_blanc_unique",
        Integrite,
        "INTEGRITE",
        "Un élève n'a qu'un résultat valide par session.",
    ),
    exact(
        "RESULTAT_FIGE",
        Metier,
        "RESULTAT_FIGE",
        "Un résultat publié ne se modifie pas : rouvrir la session et la republier.",
    ),
    // --- Transferts entre écoles, T7 TR2b (D-046)
    exact(
        "admission_recue_autre_ecole",
        Validation,
        "TRANSFERT_MEME_ECOLE",
        "Ce dossier vient de cette école : l'élève se réinscrit ici.",
    ),
    exact(
        "admission_recue_unique",
        Conflit,
        "DOSSIER_DEJA_RECU",
        "Ce dossier de fin d'année a déjà été reçu.",
    ),
    exact(
        "admission_recue_inscription_unique",
        Integrite,
        "INTEGRITE",
        "Une inscription n'a qu'un dossier de fin d'année reçu.",
    ),
    // --- Transferts entre écoles, T7 TR2a (D-046)
    exact(
        "TRANSFERT_DEJA_RECU",
        Metier,
        "TRANSFERT_DEJA_RECU",
        "L'élève a été reçu dans une autre école : l'exeat ne s'annule plus.",
    ),
    exact(
        "accuse_transfert_unique",
        Integrite,
        "INTEGRITE",
        "Un exeat n'a qu'un accusé de réception.",
    ),
    exact(
        "controle_transfert_unique",
        Integrite,
        "INTEGRITE",
        "Un dossier reçu n'est contrôlé qu'une fois.",
    ),
    // --- Transferts entre écoles, T7 TR1 (D26, D33, D-044)
    exact(
        "transfert_motif_court",
        Validation,
        "TEXTE_TROP_LONG",
        "Le motif du transfert tient en 500 caractères.",
    ),
    exact(
        "transfert_destination_courte",
        Validation,
        "TEXTE_TROP_LONG",
        "Le nom de l'école d'accueil tient en 200 caractères.",
    ),
    exact(
        "transfert_annulation_coherente",
        Integrite,
        "INTEGRITE",
        "Un exeat annulé porte son motif, son auteur et sa date ; un exeat émis n'en a pas.",
    ),
    exact(
        "transfert_code_unique",
        Conflit,
        "CODE_TRANSFERT_EXISTANT",
        "Ce code d'exeat existe déjà.",
    ),
    exact(
        "transfert_inscription_unique",
        Conflit,
        "EXEAT_DEJA_EMIS",
        "Un exeat est déjà émis pour cette inscription.",
    ),
    exact(
        "TRANSFERT_FIGE",
        Metier,
        "TRANSFERT_FIGE",
        "Un exeat émis ne change plus : on l'annule, puis on en émet un autre.",
    ),
    exact(
        "TRANSFERT_ANNULE",
        Metier,
        "TRANSFERT_ANNULE",
        "Cet exeat est annulé : il ne change plus.",
    ),
    exact(
        "EXEAT_SANS_DEPART",
        Metier,
        "EXEAT_SANS_DEPART",
        "Un exeat accompagne le départ de l'élève, à la même date.",
    ),
    exact(
        "EXEAT_EMIS",
        Metier,
        "EXEAT_EMIS",
        "Un exeat est émis pour cet élève : il faut l'annuler avant de changer son départ.",
    ),
    exact(
        "transfert_recu_autre_ecole",
        Validation,
        "TRANSFERT_MEME_ECOLE",
        "Ce dossier vient de cette école : un changement de classe ne passe pas par un transfert.",
    ),
    exact(
        "transfert_recu_unique",
        Conflit,
        "TRANSFERT_DEJA_RECU",
        "Ce dossier de transfert a déjà été reçu.",
    ),
    exact(
        "transfert_recu_inscription_unique",
        Integrite,
        "INTEGRITE",
        "Une inscription ne reçoit qu'un dossier de transfert.",
    ),
    exact(
        "transfert_recu_id_inscription_unique",
        Integrite,
        "INTEGRITE",
        "Le dossier reçu et son inscription vont ensemble.",
    ),
    exact(
        "note_recue_valeur_coherente",
        Validation,
        "DOSSIER_INVALIDE",
        "Une note reçue a une valeur si elle est notée, aucune sinon.",
    ),
    exact(
        "note_recue_valeur_bareme",
        Validation,
        "DOSSIER_INVALIDE",
        "Une note reçue dépasse son barème.",
    ),
    exact(
        "RECU_FIGE",
        Metier,
        "RECU_FIGE",
        "Ce qui a été reçu d'une autre école ne se modifie pas.",
    ),
    // --- Discipline, T7 D2 (D118 à D122, D-043)
    exact(
        "annee_scolaire_conduite_coherente",
        Validation,
        "CONDUITE_INCOHERENTE",
        "Une note de conduite comptée dans la moyenne doit être active et avoir un coefficient positif ; sans elle, pas de coefficient.",
    ),
    exact(
        "note_conduite_appreciation_courte",
        Validation,
        "TEXTE_TROP_LONG",
        "L'appréciation de conduite tient en 500 caractères au plus.",
    ),
    exact(
        "note_conduite_unique",
        Conflit,
        "CONDUITE_DEJA_SAISIE",
        "La note de conduite de cet élève pour cette période est déjà saisie : la modifier.",
    ),
    exact(
        "seuil_alerte_discipline_cible_coherente",
        Validation,
        "SEUIL_CIBLE_INCOHERENTE",
        "Un seuil vise un type de faute, ou une catégorie, ou toutes les fautes : pas les deux.",
    ),
    exact(
        "seuil_alerte_discipline_unique",
        Conflit,
        "SEUIL_EXISTANT",
        "Un seuil existe déjà pour ces fautes sur cette durée : le modifier.",
    ),
    exact(
        "bulletin_ligne_conduite_coherente",
        Integrite,
        "LIGNE_CONDUITE_INCOHERENTE",
        "La ligne de conduite du bulletin n'a pas de matière, et elle seule.",
    ),
    exact(
        "bulletin_ligne_conduite_unique",
        Integrite,
        "LIGNE_CONDUITE_EN_DOUBLE",
        "Un bulletin a une seule ligne de conduite.",
    ),
    exact(
        "CONDUITE_INACTIVE",
        Metier,
        "CONDUITE_INACTIVE",
        "L'école n'a pas activé la note de conduite pour cette année.",
    ),
    exact(
        "ELEVE_NON_REPARTI",
        Metier,
        "ELEVE_NON_REPARTI",
        "Cet élève n'est dans aucune classe : le répartir d'abord.",
    ),
    exact(
        "PERIODE_AUTRE_CALENDRIER",
        Validation,
        "PERIODE_AUTRE_CALENDRIER",
        "Cette période n'est pas celle du calendrier de la classe de l'élève.",
    ),
    // --- Discipline, T7 D1 (D112 à D117, D122, D-042)
    exact(
        "type_sanction_duree_coherente",
        Validation,
        "DUREE_INCOHERENTE",
        "Une durée maximale ne se donne qu'à une exclusion temporaire, et elle est d'au moins un jour.",
    ),
    exact(
        "implication_unique",
        Conflit,
        "ELEVE_DEJA_IMPLIQUE",
        "Cet élève est déjà impliqué dans l'incident.",
    ),
    exact(
        "conseil_discipline_convocation_avant",
        Validation,
        "CONVOCATION_TARDIVE",
        "Le tuteur doit être convoqué au moins la veille du conseil.",
    ),
    exact(
        "sanction_dates_coherentes",
        Validation,
        "DATES_INCOHERENTES",
        "Une sanction a ses deux dates ou aucune ; elle finit après son début, qui suit la décision.",
    ),
    exact(
        "sanction_information_coherente",
        Validation,
        "INFORMATION_INCOHERENTE",
        "Dire quand et comment le tuteur a été informé, au plus tard le premier jour de la sanction.",
    ),
    exact(
        "sanction_annulation_coherente",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Une sanction annulée porte son motif, son auteur et sa date.",
    ),
    exact(
        "INCIDENT_HORS_ANNEE",
        Validation,
        "INCIDENT_HORS_ANNEE",
        "La date de l'incident est hors de l'année scolaire.",
    ),
    exact(
        "SANCTION_JAMAIS_EFFACEE",
        Metier,
        "SANCTION_JAMAIS_EFFACEE",
        "Une sanction ne s'efface pas : l'annuler avec un motif.",
    ),
    exact(
        "SANCTION_ANNULEE_FIGEE",
        Metier,
        "SANCTION_ANNULEE_FIGEE",
        "Une sanction annulée ne change plus.",
    ),
    exact(
        "SANCTION_DATES_REQUISES",
        Validation,
        "SANCTION_DATES_REQUISES",
        "Cette sanction a une date de début et une date de fin.",
    ),
    exact(
        "CONSEIL_REQUIS",
        Metier,
        "CONSEIL_REQUIS",
        "Une exclusion définitive se prononce après un conseil de discipline.",
    ),
    exact(
        "CONSEIL_AUTRE_ELEVE",
        Metier,
        "CONSEIL_AUTRE_ELEVE",
        "Ce conseil de discipline concerne un autre élève, ou s'est tenu après la décision.",
    ),
    exact(
        "SANCTION_SANS_AUTEUR",
        Metier,
        "SANCTION_SANS_AUTEUR",
        "Seul un auteur de l'incident peut être sanctionné pour lui.",
    ),
    exact(
        "SANCTION_HORS_ANNEE",
        Validation,
        "SANCTION_HORS_ANNEE",
        "Les dates de la sanction sont hors de l'année scolaire.",
    ),
    exact(
        "EXCLUSION_TROP_LONGUE",
        Metier,
        "EXCLUSION_TROP_LONGUE",
        "Cette exclusion dépasse la durée maximale de son type (jours de cours).",
    ),
    exact(
        "ELEVE_EXCLU",
        Metier,
        "ELEVE_EXCLU",
        "Cet élève est exclu temporairement ce jour-là : aucune absence n'est notée.",
    ),
    // --- Envois dehors, P5 (D130, D136, D-040)
    exact(
        "reglage_messages_silence_coherent",
        Validation,
        "SILENCE_INVALIDE",
        "La plage de silence commence et finit à deux heures différentes.",
    ),
    exact(
        "reglage_messages_unique",
        Conflit,
        "REGLAGE_EN_DOUBLE",
        "L'école a déjà son réglage des messages.",
    ),
    exact(
        "envoi_message_parti_coherent",
        Integrite,
        "ENVOI_INCOHERENT",
        "Un envoi parti porte ses unités, et lui seul.",
    ),
    exact(
        "envoi_message_unique",
        Conflit,
        "ENVOI_EN_DOUBLE",
        "Ce canal a déjà son envoi pour ce destinataire.",
    ),
    exact(
        "envoi_message_un_seul_vivant",
        Conflit,
        "ENVOI_EN_COURS",
        "Un envoi est déjà en route pour ce destinataire.",
    ),
    exact(
        "ENVOI_CLOS",
        Metier,
        "ENVOI_CLOS",
        "Un envoi en échec ou abandonné ne change plus.",
    ),
    exact(
        "ENVOI_DEJA_PARTI",
        Metier,
        "ENVOI_DEJA_PARTI",
        "Un envoi parti ne revient pas en arrière.",
    ),
    exact(
        "ENVOI_FIGE",
        Metier,
        "ENVOI_FIGE",
        "Le canal, le destinataire et les unités d'un envoi ne changent pas.",
    ),
    exact(
        "mouvement_credit_sens_coherent",
        Validation,
        "MOUVEMENT_INCOHERENT",
        "Un achat ajoute des unités, une consommation en retire pour un envoi, un ajustement corrige.",
    ),
    exact(
        "mouvement_credit_envoi_unique",
        Conflit,
        "ENVOI_DEJA_DEBITE",
        "Cet envoi est déjà débité.",
    ),
    // --- Messages automatiques, P4b (D127, D131, D-039)
    exact(
        "regle_notification_heure_coherente",
        Validation,
        "HEURE_REQUISE",
        "Un résumé quotidien a son heure d'envoi ; un message immédiat n'en a pas.",
    ),
    exact(
        "regle_notification_activation_coherente",
        Integrite,
        "ACTIVATION_INCOHERENTE",
        "Une règle active a sa date d'activation.",
    ),
    exact(
        "regle_notification_unique",
        Conflit,
        "REGLE_EN_DOUBLE",
        "Cet événement a déjà sa règle pour l'année.",
    ),
    exact(
        "regle_notification_modele_unique",
        Conflit,
        "MODELE_EN_DOUBLE",
        "Ce canal a déjà son modèle dans la règle.",
    ),
    exact(
        "MODELE_INCOMPATIBLE",
        Validation,
        "MODELE_INCOMPATIBLE",
        "Le modèle doit être du même canal et du même événement que la règle.",
    ),
    exact(
        "relecture_comptes_unique",
        Conflit,
        "RELECTURE_EN_DOUBLE",
        "La relecture des comptes est déjà notée pour l'année.",
    ),
    // --- Messages, P4a (D125 à D132, D-038)
    exact(
        "configuration_canal_expediteur_requis",
        Validation,
        "EXPEDITEUR_REQUIS",
        "Donner le nom qui s'affichera à la réception : un SMS venu d'un numéro inconnu ne se lit pas.",
    ),
    exact(
        "configuration_canal_expediteur_sms_format",
        Validation,
        "EXPEDITEUR_SMS_INVALIDE",
        "Le nom d'expéditeur d'un SMS tient en 11 lettres ou chiffres, sans accent.",
    ),
    exact(
        "configuration_canal_unique",
        Conflit,
        "CANAL_DEJA_REGLE",
        "Ce canal est déjà réglé pour l'école.",
    ),
    exact(
        "modele_message_contenu_longueur",
        Validation,
        "CONTENU_TROP_LONG",
        "Le texte dépasse 2000 caractères.",
    ),
    exact(
        "modele_message_objet_requis",
        Validation,
        "OBJET_REQUIS",
        "Un message du portail ou un e-mail porte un objet.",
    ),
    exact(
        "modele_message_nom_unique",
        Conflit,
        "MODELE_EN_DOUBLE",
        "Un modèle de ce nom existe déjà pour ce canal.",
    ),
    exact(
        "message_contenu_longueur",
        Validation,
        "CONTENU_TROP_LONG",
        "Le texte dépasse 2000 caractères.",
    ),
    exact(
        "message_cible_coherente",
        Integrite,
        "CIBLE_INCOHERENTE",
        "Le public du message et sa cible ne vont pas ensemble.",
    ),
    exact(
        "message_origine_coherente",
        Integrite,
        "ORIGINE_INCOHERENTE",
        "Un message manuel a un auteur ; un message automatique, un événement et ses faits.",
    ),
    exact(
        "message_annulation_coherente",
        Integrite,
        "ANNULATION_INCOHERENTE",
        "Un message annulé a sa date d'annulation, et elle seule.",
    ),
    exact(
        "destinataire_message_un_seul",
        Integrite,
        "DESTINATAIRE_INCOHERENT",
        "Un destinataire est un tuteur, un enseignant ou un compte, un seul.",
    ),
    exact(
        "destinataire_message_lecture_personnel",
        Integrite,
        "LECTURE_INCOHERENTE",
        "La lecture d'une famille se note au cloud.",
    ),
    exact(
        "destinataire_message_unique",
        Conflit,
        "DESTINATAIRE_EN_DOUBLE",
        "Ce destinataire a déjà ce message.",
    ),
    exact(
        "lecture_message_unique",
        Conflit,
        "DEJA_LU",
        "Ce message est déjà noté comme lu.",
    ),
    exact(
        "MESSAGE_ANNULE",
        Metier,
        "MESSAGE_ANNULE",
        "Ce message est annulé : il ne change plus.",
    ),
    exact(
        "MESSAGE_FIGE",
        Metier,
        "MESSAGE_FIGE",
        "Un message écrit ne se modifie pas : l'annuler et en écrire un autre.",
    ),
    exact(
        "DESTINATAIRE_FIGE",
        Metier,
        "DESTINATAIRE_FIGE",
        "Les destinataires d'un message sont figés à l'écriture.",
    ),
    // --- Portails, sessions (D-037)
    exact(
        "session_portail_dates_coherentes",
        Integrite,
        "SESSION_INCOHERENTE",
        "Une session expire après son ouverture.",
    ),
    exact(
        "session_portail_empreinte_unique",
        Conflit,
        "SESSION_EN_DOUBLE",
        "Ce jeton existe déjà ; se reconnecter.",
    ),
    exact(
        "code_activation_perime_unique",
        Integrite,
        "CODE_PERIME_EN_DOUBLE",
        "Ce code est déjà noté comme périmé.",
    ),
    // --- Portails, P3 (D78, D-036)
    exact(
        "demande_portail_type_coherent",
        Integrite,
        "DEMANDE_INCOHERENTE",
        "Une demande porte ce que son type exige : l'absence, la sanction, le téléphone ou le message.",
    ),
    exact(
        "reponse_demande_refus_motive",
        Validation,
        "REPONSE_REQUISE",
        "Dire au parent pourquoi la demande est refusée.",
    ),
    exact(
        "reponse_demande_application_coherente",
        Integrite,
        "APPLICATION_INCOHERENTE",
        "Seule une demande acceptée s'applique.",
    ),
    exact(
        "reponse_demande_unique",
        Conflit,
        "DEMANDE_DEJA_TRAITEE",
        "Cette demande a déjà sa réponse.",
    ),
    exact(
        "DEMANDE_DEJA_TRAITEE",
        Metier,
        "DEMANDE_DEJA_TRAITEE",
        "Cette demande a déjà été acceptée ou refusée : sa réponse ne change plus.",
    ),
    // --- Règles par suffixe (conventions de nommage des migrations)
    exact(
        "grille_horaire_unique",
        Conflit,
        "GRILLE_EXISTANTE",
        "Ces horaires existent déjà pour cette année : les modifier plutôt.",
    ),
    exact(
        "grille_cible_cycle_unique",
        Conflit,
        "HORAIRE_DEJA_SUIVI",
        "Ce cycle vient de recevoir d'autres horaires : relire, puis recommencer.",
    ),
    exact(
        "grille_cible_niveau_unique",
        Conflit,
        "HORAIRE_DEJA_SUIVI",
        "Ce niveau vient de recevoir d'autres horaires : relire, puis recommencer.",
    ),
    exact(
        "grille_cible_classe_unique",
        Conflit,
        "HORAIRE_DEJA_SUIVI",
        "Cette classe vient de recevoir d'autres horaires : relire, puis recommencer.",
    ),
    exact(
        "creneau_heures_ordre",
        Validation,
        "HEURES_INCOHERENTES",
        "Un créneau finit après l'heure où il commence.",
    ),
    exact(
        "creneau_chevauchement",
        Metier,
        "CRENEAUX_CHEVAUCHES",
        "Ce créneau chevauche un autre créneau du même jour.",
    ),
    exact(
        "CRENEAU_UTILISE",
        Metier,
        "CRENEAU_UTILISE",
        "Une séance occupe ce créneau : il ne change plus ; en poser un autre.",
    ),
    exact(
        "JOUR_DE_REPOS",
        Metier,
        "JOUR_DE_REPOS",
        "Ce jour est un jour de repos de l'école cette année.",
    ),
    exact(
        "version_emploi_du_temps_dates_ordre",
        Validation,
        "DATES_INCOHERENTES",
        "La version finit après le jour où elle commence.",
    ),
    exact(
        "version_emploi_du_temps_publication_coherente",
        Integrite,
        "PUBLICATION_INCOHERENTE",
        "Une version publiée dit qui l'a publiée et quand.",
    ),
    exact(
        "version_emploi_du_temps_remplacee_datee",
        Integrite,
        "REMPLACEMENT_SANS_DATE",
        "Une version remplacée a sa date de fin.",
    ),
    exact(
        "version_emploi_du_temps_chevauchement",
        Metier,
        "VERSIONS_CHEVAUCHEES",
        "Une autre version publiée vaut déjà sur ces dates.",
    ),
    exact(
        "VERSION_FIGEE",
        Metier,
        "VERSION_FIGEE",
        "Cette version est publiée : elle ne change plus. Créer une nouvelle version à partir d'elle.",
    ),
    exact(
        "VERSION_HORS_ANNEE",
        Validation,
        "VERSION_HORS_ANNEE",
        "Les dates de la version sortent de l'année scolaire.",
    ),
    exact(
        "VERSION_STATUT_INVALIDE",
        Metier,
        "VERSION_STATUT_INVALIDE",
        "Ce passage d'état n'est pas possible pour cette version.",
    ),
    exact(
        "CONFLITS_BLOQUANTS",
        Metier,
        "CONFLITS_BLOQUANTS",
        "Il reste des conflits à régler avant de publier.",
    ),
    exact(
        "seance_heures_ordre",
        Validation,
        "HEURES_INCOHERENTES",
        "Une séance finit après l'heure où elle commence.",
    ),
    exact(
        "CRENEAU_HORS_GRILLE",
        Validation,
        "CRENEAU_HORS_GRILLE",
        "Ce créneau n'est pas dans les horaires de la classe.",
    ),
    exact(
        "CRENEAUX_INCOHERENTS",
        Validation,
        "CRENEAUX_INCOHERENTS",
        "Les créneaux de début et de fin sont du jour choisi, le début avant la fin.",
    ),
    exact(
        "SEANCE_SUR_PAUSE",
        Metier,
        "SEANCE_SUR_PAUSE",
        "Une séance ne passe pas sur une pause ou une récréation.",
    ),
    exact(
        "indisponibilite_enseignant_heures_ordre",
        Validation,
        "HEURES_INCOHERENTES",
        "Une indisponibilité finit après l'heure où elle commence.",
    ),
    exact(
        "indisponibilite_enseignant_dates_ordre",
        Validation,
        "DATES_INCOHERENTES",
        "L'indisponibilité finit après le jour où elle commence.",
    ),
    exact(
        "avis_enseignant_traitement_coherent",
        Integrite,
        "TRAITEMENT_INCOHERENT",
        "Un avis traité dit qui l'a traité et quand.",
    ),
    exact(
        "VERSION_HORS_CONSULTATION",
        Metier,
        "VERSION_HORS_CONSULTATION",
        "Cette version n'est pas soumise aux enseignants : l'avis ne s'envoie pas.",
    ),
    exact(
        "AVIS_FIGE",
        Metier,
        "AVIS_FIGE",
        "Un avis envoyé ne change plus : en envoyer un autre.",
    ),
    exact(
        "modification_seance_remplacant_coherent",
        Validation,
        "CHANGEMENT_INCOMPLET",
        "Un remplacement dit qui remplace ; l'activité ne se dit que pour un remplacement.",
    ),
    exact(
        "modification_seance_deplacement_coherent",
        Validation,
        "CHANGEMENT_INCOMPLET",
        "Un déplacement dit la nouvelle date et les créneaux.",
    ),
    exact(
        "modification_seance_salle_coherente",
        Validation,
        "CHANGEMENT_INCOMPLET",
        "Un changement de salle dit la salle ; seul un déplacement peut aussi en changer.",
    ),
    exact(
        "modification_seance_unique",
        Conflit,
        "MODIFICATION_EXISTANTE",
        "Cette séance a déjà un changement ce jour-là : le retirer d'abord.",
    ),
    exact(
        "MODIFICATION_FIGEE",
        Metier,
        "MODIFICATION_FIGEE",
        "La séance et la date d'un changement ne changent pas : le retirer et en poser un autre.",
    ),
    exact(
        "VERSION_NON_PUBLIEE",
        Metier,
        "VERSION_NON_PUBLIEE",
        "On ne change pour une date qu'une séance d'un emploi du temps publié.",
    ),
    exact(
        "SEANCE_PAS_CE_JOUR",
        Validation,
        "SEANCE_PAS_CE_JOUR",
        "Cette séance n'a pas lieu ce jour-là.",
    ),
    exact(
        "JOUR_SANS_COURS_EDT",
        Metier,
        "JOUR_SANS_COURS",
        "La classe n'a pas cours ce jour-là.",
    ),
    exact(
        "DEPLACEMENT_HORS_ANNEE",
        Validation,
        "HORS_ANNEE",
        "Cette date ne tombe pas dans l'année scolaire.",
    ),
    exact(
        "REMPLACANT_TITULAIRE",
        Validation,
        "REMPLACANT_TITULAIRE",
        "Le remplaçant est un autre enseignant que celui de la séance.",
    ),
    exact(
        "ABSENCE_AUTRE",
        Validation,
        "ABSENCE_AUTRE",
        "Cette absence n'est pas celle de l'enseignant de la séance ce jour-là.",
    ),
    exact(
        "DEPLACEMENT_SUR_PLACE",
        Validation,
        "DEPLACEMENT_SUR_PLACE",
        "La séance est déplacée vers un autre moment que le sien.",
    ),
    exact(
        "CONFLIT_CE_JOUR",
        Metier,
        "CONFLIT_CE_JOUR",
        "Ce changement crée un conflit ce jour-là (classe, enseignant ou salle déjà pris).",
    ),
    exact(
        "CALENDRIER_MANQUANT",
        Metier,
        "CALENDRIER_MANQUANT",
        "Le découpage de l'année manque pour ce cycle : sans périodes, il n'y aurait ni notes ni bulletins pour cette classe.",
    ),
    exact(
        "CYCLE_UTILISE",
        Metier,
        "CYCLE_UTILISE",
        "Ce cycle est organisé dans une année en cours ou en préparation (calendrier ou programme) : le retirer d'abord de cette année.",
    ),
    exact(
        "annee_scolaire_chevauchement",
        Metier,
        "ANNEES_CHEVAUCHEES",
        "Ces dates chevauchent une autre année de l'école : une année commence après la fin de la précédente.",
    ),
    exact(
        "ANNEE_RETRECIE",
        Metier,
        "ANNEE_RETRECIE",
        "Des appels, des absences, des jours sans cours ou d'autres jours déjà remplis se trouveraient hors de l'année : garder ces jours dedans.",
    ),
    exact(
        "ANNEE_ANNULEE",
        Metier,
        "ANNEE_ANNULEE",
        "L'ouverture de cette année vient d'être annulée : la rouvrir d'abord.",
    ),
    exact(
        "ANNEE_UTILISEE",
        Metier,
        "ANNEE_UTILISEE",
        "L'école travaille déjà dans cette année (classes, élèves, caisse…) : son ouverture ne s'annule plus.",
    ),
    exact(
        "PERIODE_UTILISEE",
        Metier,
        "PERIODE_UTILISEE",
        "Cette période a déjà des évaluations, des notes de conduite ou des bulletins : le découpage ne change plus, seulement les dates.",
    ),
    exact(
        "PERIODE_RETRECIE",
        Metier,
        "PERIODE_RETRECIE",
        "Des évaluations ou un examen blanc se trouveraient hors de leur période : les garder dans ses dates, ou changer leur date d'abord.",
    ),
    exact(
        "PERIODE_AUTRE_DECOUPAGE",
        Metier,
        "PERIODE_AUTRE_DECOUPAGE",
        "Cette période n'appartient pas au découpage choisi : pas de semestre dans un calendrier trimestriel.",
    ),
    exact(
        "POIDS_FIGES",
        Metier,
        "POIDS_FIGES",
        "Des décisions de fin d'année reposent déjà sur ces poids : ils ne changent plus.",
    ),
    exact(
        "BASE_UTILISEE",
        Metier,
        "BASE_UTILISEE",
        "Des bulletins ou des notes de conduite sont déjà faits sur cette base : elle changera l'année prochaine.",
    ),
    exact(
        "CALENDRIER_UTILISE",
        Metier,
        "CALENDRIER_UTILISE",
        "Ce calendrier porte des classes, des évaluations ou des bulletins : il ne se supprime pas.",
    ),
    suffixe(
        "_version_positive",
        Integrite,
        "VERSION",
        "Version invalide.",
    ),
    suffixe(
        "_id_ecole_unique",
        Integrite,
        "CLE_COMPOSITE",
        "Clé composite.",
    ),
    suffixe(
        "_code_unique",
        Metier,
        "CODE_DEJA_UTILISE",
        "Ce code est déjà utilisé.",
    ),
    suffixe(
        "_libelle_unique",
        Metier,
        "LIBELLE_DEJA_UTILISE",
        "Ce libellé est déjà utilisé.",
    ),
    suffixe(
        "_ordre_unique",
        Metier,
        "ORDRE_DEJA_UTILISE",
        "Ce rang d'ordre est déjà utilisé.",
    ),
    suffixe(
        "_non_vide",
        Validation,
        "CHAMP_OBLIGATOIRE",
        "Un champ obligatoire est vide.",
    ),
    suffixe(
        "_valide",
        Validation,
        "VALEUR_NON_AUTORISEE",
        "Cette valeur n'est pas autorisée.",
    ),
    suffixe(
        "_format",
        Validation,
        "FORMAT_INVALIDE",
        "Le format n'est pas valide.",
    ),
    suffixe(
        "_positif",
        Validation,
        "VALEUR_NON_POSITIVE",
        "La valeur doit être positive.",
    ),
    suffixe(
        "_positive",
        Validation,
        "VALEUR_NON_POSITIVE",
        "La valeur doit être positive.",
    ),
];

/// La traduction d'un nom de contrainte (ou d'un code de déclencheur), s'il y en a une.
pub fn traduction(nom: &str) -> Option<&'static Traduction> {
    TRADUCTIONS
        .iter()
        .find(|t| matches!(t.motif, Motif::Exact(n) if n == nom))
        .or_else(|| {
            TRADUCTIONS
                .iter()
                .find(|t| matches!(t.motif, Motif::Suffixe(fin) if nom.ends_with(fin)))
        })
}

fn depuis_traduction(t: &Traduction, nom: &str) -> Erreur {
    match t.famille {
        Famille::Validation => Erreur::Validation {
            code: t.code,
            message: Cow::Borrowed(t.message),
        },
        Famille::Metier => Erreur::Metier {
            code: t.code,
            message: Cow::Borrowed(t.message),
        },
        Famille::Conflit => Erreur::Conflit {
            code: t.code,
            message: Cow::Borrowed(t.message),
        },
        _ => integrite(nom),
    }
}

fn integrite(nom: &str) -> Erreur {
    let reference = nouvelle_reference();
    tracing::error!(%reference, contrainte = nom, "contrainte refusée par la base : oubli dans le cœur");
    Erreur::Integrite {
        contrainte: nom.to_owned(),
        reference,
    }
}

impl From<sqlx::Error> for Erreur {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::RowNotFound = e {
            return Erreur::Introuvable { entite: "donnée" };
        }
        let Some(base) = e.as_database_error() else {
            return Erreur::technique(e);
        };
        let code = base.code().map(|c| c.into_owned()).unwrap_or_default();
        match code.as_str() {
            "23505" | "23514" | "23P01" => {
                let nom = base.constraint().unwrap_or_default().to_owned();
                match traduction(&nom) {
                    Some(t) => depuis_traduction(t, &nom),
                    None => integrite(&nom),
                }
            }
            "23503" | "23502" => integrite(base.constraint().unwrap_or("non_nommee")),
            "P0001" => {
                let message = base.message().to_owned();
                match traduction(&message) {
                    Some(t) => depuis_traduction(t, &message),
                    None => integrite(&message),
                }
            }
            _ => Erreur::technique(e),
        }
    }
}

impl fmt::Display for Famille {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Une valeur refusée par le domaine devient une erreur de validation, avec son message précis.
impl From<domaine::ErreurValeur> for Erreur {
    fn from(e: domaine::ErreurValeur) -> Self {
        Erreur::validation(e.code(), e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_passe_avant_suffixe() {
        // « appareil_nom_unique » a sa traduction propre, pas une règle générique.
        assert_eq!(
            traduction("appareil_nom_unique").map(|t| t.code),
            Some("APPAREIL_NOM_DEJA_UTILISE")
        );
        assert_eq!(
            traduction("cycle_code_unique").map(|t| t.code),
            Some("CODE_DEJA_UTILISE")
        );
        assert!(traduction("inconnue").is_none());
    }

    #[test]
    fn message_technique_sans_detail() {
        let e = Erreur::technique(std::io::Error::other("mot de passe = secret"));
        let message = e.message_utilisateur();
        assert!(message.starts_with("Erreur technique. Référence"));
        assert!(!message.contains("secret"));
    }

    #[test]
    fn familles_et_codes() {
        let e = Erreur::Metier {
            code: "X",
            message: "m".into(),
        };
        assert_eq!(e.famille(), Famille::Metier);
        assert_eq!(e.code(), "X");
    }
}
