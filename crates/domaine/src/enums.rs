//! Énumérations métier. Chacune a exactement les valeurs du `CHECK` de sa colonne : un
//! test du cœur compare les deux, pour qu'une valeur ajoutée d'un côté seulement casse
//! la suite plutôt qu'une école.

use crate::ErreurValeur;

macro_rules! enumeration {
    ($(#[$doc:meta])* $nom:ident, $champ:literal, $table_colonne:literal { $($variante:ident => $texte:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $nom {
            $(#[serde(rename = $texte)] $variante),+
        }

        impl $nom {
            /// Toutes les valeurs, dans l'ordre de déclaration.
            pub const TOUTES: &'static [$nom] = &[$($nom::$variante),+];
            /// La table et la colonne de la base qui portent ces valeurs.
            pub const COLONNE: &'static str = $table_colonne;

            pub fn as_str(self) -> &'static str {
                match self { $($nom::$variante => $texte),+ }
            }
        }

        impl std::str::FromStr for $nom {
            type Err = ErreurValeur;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($texte => Ok($nom::$variante),)+
                    autre => Err(ErreurValeur::NonAutorisee { champ: $champ, valeur: autre.to_owned() }),
                }
            }
        }

        impl std::fmt::Display for $nom {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

enumeration!(Sexe, "sexe", "enseignant.sexe" { Masculin => "M", Feminin => "F" });

enumeration!(
    /// D162.
    StatutJuridique, "statut juridique", "ecole.statut_juridique" { Public => "public", Prive => "prive" }
);

enumeration!(
    /// Une école propose l'un ou l'autre, jamais les deux (D163).
    TypeEnseignement, "type d'enseignement", "ecole.type_enseignement" { General => "general", FrancoArabe => "franco_arabe" }
);

enumeration!(
    /// D102, D106.
    TypeSalle, "type de salle", "salle.type" {
        Ordinaire => "ordinaire", Informatique => "informatique", Laboratoire => "laboratoire",
        Sport => "sport", Bibliotheque => "bibliotheque", Autre => "autre",
    }
);

enumeration!(
    /// D89 : le serveur d'école est un ordinateur ; tablettes et téléphones sont des clients.
    TypeAppareil, "type d'appareil", "appareil.type" { ServeurEcole => "serveur_ecole", Poste => "poste", Mobile => "mobile" }
);

enumeration!(
    /// D90 : préparation, puis en cours, puis clôturée ; jamais en arrière.
    StatutAnnee, "statut de l'année", "annee_scolaire.statut" {
        Preparation => "preparation", EnCours => "en_cours", Cloturee => "cloturee",
    }
);

enumeration!(
    /// D22 : on ne revient pas d'un départ ; pour un retour, on réinscrit.
    StatutInscription, "statut d'inscription", "inscription.statut" {
        Inscrit => "inscrit", Transfere => "transfere", Abandon => "abandon", Exclu => "exclu",
    }
);

enumeration!(
    /// D23.
    LienTutelle, "lien", "tutelle.lien" {
        Pere => "pere", Mere => "mere", Oncle => "oncle", Tante => "tante",
        Frere => "frere", Soeur => "soeur", Tuteur => "tuteur", Autre => "autre",
    }
);

enumeration!(
    /// D95 : quasi certain (même date de naissance et un autre élément), ou possible.
    NiveauDoublon, "niveau de doublon", "doublon_potentiel.niveau" {
        QuasiCertain => "quasi_certain", Possible => "possible",
    }
);

enumeration!(
    /// D95 : une paire écartée ou fusionnée n'est jamais reproposée.
    StatutDoublon, "statut du doublon", "doublon_potentiel.statut" {
        AExaminer => "a_examiner", Fusionne => "fusionne", Ecarte => "ecarte",
    }
);

enumeration!(
    /// D31 : l'état d'une note ; seules « notée » et « absent » comptent (D32).
    StatutNote, "statut de la note", "note.statut" {
        NonSaisie => "non_saisie", Notee => "notee", Absent => "absent",
        AbsentJustifie => "absent_justifie", Dispense => "dispense",
    }
);

enumeration!(
    /// D43 : un bulletin annulé à la réouverture est gardé.
    StatutBulletin, "statut du bulletin", "bulletin.statut" { Valide => "valide", Annule => "annule" }
);

enumeration!(
    /// D160 : décidée par le conseil, jamais automatique.
    TypeDistinction, "distinction", "distinction.type" {
        Encouragements => "encouragements", Felicitations => "felicitations",
        TableauHonneur => "tableau_honneur",
    }
);

enumeration!(
    /// D34 : l'attente d'examen se tranche après la clôture de l'année.
    DecisionFinAnnee, "décision de fin d'année", "decision_fin_annee.decision" {
        Admis => "admis", Redouble => "redouble", EnAttenteExamen => "en_attente_examen",
    }
);

enumeration!(
    /// D55 : pour un enseignant, une absence ou un retard, par demi-journée.
    TypeAbsenceEnseignant, "type d'absence d'enseignant", "absence_enseignant.type" {
        Absence => "absence", Retard => "retard",
    }
);

enumeration!(
    /// D49, D59 : choisi par la direction ; il peut changer en cours d'année (D-030).
    /// `Journee` : un appel par jour, un second en fin de journée facultatif.
    ModeAppel, "mode d'appel", "annee_scolaire.mode_appel" {
        DemiJournee => "demi_journee", Cours => "cours", Journee => "journee",
    }
);

enumeration!(
    /// La journée entière n'existe qu'en mode début et fin de journée (D59).
    DemiJournee, "demi-journée", "absence.demi_journee" {
        Matin => "matin", ApresMidi => "apres_midi", Journee => "journee",
    }
);

enumeration!(
    /// La partie de journée qu'un jour sans cours ferme ; vide = la journée entière.
    DemiJourneeFermee, "demi-journée", "jour_sans_cours.demi_journee" {
        Matin => "matin", ApresMidi => "apres_midi",
    }
);

enumeration!(
    /// Lequel des deux appels du mode début et fin de journée (D59).
    MomentAppel, "moment de l'appel", "appel.moment" { Debut => "debut", Fin => "fin" }
);

enumeration!(
    /// D59 : un départ anticipé se signale dans tous les modes.
    TypeAbsence, "type d'absence", "absence.type" {
        Absence => "absence", Retard => "retard", DepartAnticipe => "depart_anticipe",
    }
);

enumeration!(
    /// D50 : « en attente » et « refusée » comptent comme non justifiées.
    StatutAbsence, "statut de l'absence", "absence.statut" {
        NonJustifiee => "non_justifiee", EnAttente => "en_attente", Justifiee => "justifiee",
        Refusee => "refusee",
    }
);

enumeration!(
    /// D50.
    Justificatif, "justificatif", "absence.justificatif" {
        CertificatMedical => "certificat_medical", MotTuteur => "mot_tuteur",
        Convocation => "convocation", Autre => "autre",
    }
);

enumeration!(
    /// D171.
    MotifJourSansCours, "motif", "jour_sans_cours.motif" {
        Ferie => "ferie", Vacances => "vacances", Examen => "examen", Evenement => "evenement",
        EmpechementPolitique => "empechement_politique", EmpechementNaturel => "empechement_naturel",
        Autre => "autre",
    }
);

enumeration!(PorteeRole, "portée", "role.portee" { Plateforme => "plateforme", Ecole => "ecole" });

enumeration!(
    /// D72.
    Portail, "portail", "role.portail" {
        Plateforme => "plateforme", Administration => "administration", Enseignant => "enseignant",
        Comptabilite => "comptabilite", Parent => "parent", Eleve => "eleve",
    }
);

enumeration!(
    /// D73 : le personnel par affectation, l'élève par l'inscription, le parent par la tutelle.
    ModeAcces, "mode d'accès", "role.mode_acces" { Affectation => "affectation", Inscription => "inscription", Tutelle => "tutelle" }
);

enumeration!(TypePrefecture, "type de préfecture", "prefecture.type" { Prefecture => "prefecture", Ville => "ville" });
enumeration!(TypeCommune, "type de commune", "commune.type" { Urbaine => "urbaine", Rurale => "rurale" });
enumeration!(TypeLocalite, "type de localité", "localite.type" { Quartier => "quartier", District => "district" });

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn aller_retour_texte() {
        for t in TypeSalle::TOUTES {
            assert_eq!(TypeSalle::from_str(t.as_str()), Ok(*t));
        }
        assert!(matches!(
            TypeAppareil::from_str("tablette"),
            Err(ErreurValeur::NonAutorisee { .. })
        ));
    }
}

enumeration!(
    /// D60 : regroupement des frais pour les rapports.
    CategorieFrais, "catégorie de frais", "type_frais.categorie" {
        Scolarite => "scolarite", Inscription => "inscription", Reinscription => "reinscription",
        Examen => "examen", Tenue => "tenue", Cantine => "cantine", Transport => "transport",
        Fournitures => "fournitures", Activite => "activite", Autre => "autre",
    }
);

enumeration!(
    /// D63 : un frais annulé reste lisible, avec son motif.
    StatutFrais, "statut de frais", "frais_du.statut" {
        Actif => "actif", Annule => "annule",
    }
);

enumeration!(
    /// D64 : une réduction en pourcentage du montant initial, ou un montant fixe.
    ModeReduction, "mode de réduction", "reduction.mode" {
        Pourcentage => "pourcentage", Montant => "montant",
    }
);

enumeration!(
    StatutReduction, "statut de réduction", "reduction.statut" {
        Active => "active", Annulee => "annulee",
    }
);

enumeration!(
    /// D66 : un paiement n'est jamais modifié ; seule l'annulation est permise.
    StatutPaiement, "statut de paiement", "paiement.statut" {
        Valide => "valide", Annule => "annule",
    }
);

enumeration!(
    /// D69 : un arrêté validé est figé.
    StatutArrete, "statut d'arrêté de caisse", "arrete_caisse.statut" {
        Brouillon => "brouillon", Valide => "valide",
    }
);

enumeration!(
    /// D68 : ce qu'une école applique en cas d'impayé. Aucune ne touche une note ni un
    /// bulletin figé ; l'exclusion n'est jamais automatique.
    Consequence, "conséquence d'impayé", "politique_impaye.consequence" {
        Alerte => "alerte",
        BloquerDelivranceBulletin => "bloquer_delivrance_bulletin",
        BloquerReinscription => "bloquer_reinscription",
        SignalerExclusion => "signaler_exclusion",
    }
);

enumeration!(
    /// Une dérogation retirée ne revient pas.
    StatutDerogation, "statut de dérogation", "derogation_impaye.statut" {
        Active => "active", Retiree => "retiree",
    }
);

enumeration!(
    /// D84 : la fiche de l'école à qui l'on rattache un compte.
    CibleRattachement, "cible du rattachement", "rattachement_compte.cible" {
        Tuteur => "tuteur", Eleve => "eleve",
    }
);

enumeration!(
    /// D84 : QR signé (vérifié sur place), code court (vérifié au cloud), ou compte créé par
    /// l'école en secours.
    FormeRattachement, "forme du rattachement", "rattachement_compte.forme" {
        Qr => "qr", Saisi => "saisi", Secours => "secours", Personnel => "personnel",
    }
);

enumeration!(
    /// Un rattachement attend la réponse du cloud, puis est confirmé ou rejeté ; détacher
    /// le clôt.
    StatutRattachement, "statut du rattachement", "rattachement_compte.statut" {
        EnAttente => "en_attente", Confirme => "confirme", Rejete => "rejete",
        Detache => "detache",
    }
);

enumeration!(
    /// D78 : ce qu'un parent peut demander depuis son portail.
    TypeDemande, "type de demande", "demande_portail.type" {
        JustificationAbsence => "justification_absence",
        ModificationContact => "modification_contact",
        RecoursSanction => "recours_sanction", Message => "message",
    }
);

enumeration!(
    /// La réponse de l'école : prise en charge (le parent sait qu'elle est lue), puis
    /// acceptée ou refusée, sans retour.
    StatutReponse, "statut de la réponse", "reponse_demande.statut" {
        PriseEnCharge => "prise_en_charge", Acceptee => "acceptee", Refusee => "refusee",
    }
);

enumeration!(
    /// D125 : les canaux externes. La boîte de réception n'en est pas un : elle sert toujours.
    CanalExterne, "canal externe", "configuration_canal.canal" {
        Sms => "sms", Whatsapp => "whatsapp", Email => "email",
    }
);

enumeration!(
    /// D126 : le compte et le crédit de la plateforme, ou le fournisseur propre de l'école.
    ModeCanal, "mode du canal", "configuration_canal.mode" {
        Plateforme => "plateforme", CompteEcole => "compte_ecole",
    }
);

enumeration!(
    /// Le canal d'un modèle : la boîte de réception (`portail`) ou un canal externe.
    Canal, "canal", "modele_message.canal" {
        Portail => "portail", Sms => "sms", Whatsapp => "whatsapp", Email => "email",
    }
);

enumeration!(
    /// D127 : ce qui peut déclencher un message automatique.
    Evenement, "événement", "modele_message.evenement" {
        Absence => "absence", Retard => "retard", DepartAnticipe => "depart_anticipe",
        SeuilAbsences => "seuil_absences", RecuPaiement => "recu_paiement",
        EcheanceProche => "echeance_proche", Impaye => "impaye",
        BulletinDisponible => "bulletin_disponible",
        ResultatExamenBlanc => "resultat_examen_blanc", SeanceModifiee => "seance_modifiee",
        Sanction => "sanction", DemandeTraitee => "demande_traitee",
    }
);

enumeration!(
    /// D128 : à qui un message s'adresse.
    PublicMessage, "public du message", "message.public" {
        TuteursEleve => "tuteurs_eleve", Classe => "classe", Niveau => "niveau",
        Cycle => "cycle", Ecole => "ecole", Enseignants => "enseignants",
        Personnel => "personnel",
    }
);

enumeration!(
    OrigineMessage, "origine du message", "message.origine" {
        Manuel => "manuel", Automatique => "automatique",
    }
);

enumeration!(
    /// Ce qui part dehors : le texte (`copie`), ou seulement l'avis qu'il existe.
    FormeExterne, "forme externe", "message.forme_externe" { Copie => "copie", Avis => "avis" }
);

enumeration!(
    /// En file jusqu'à ce que plus rien ne parte dehors ; annulé, il quitte les boîtes.
    StatutMessage, "statut du message", "message.statut" {
        EnFile => "en_file", Traite => "traite", Annule => "annule",
    }
);

enumeration!(
    /// À qui une règle de notification écrit (section 17).
    DestinatairesRegle, "destinataires de la règle", "regle_notification.destinataires" {
        ContactPrincipal => "contact_principal",
        TuteursAvecAccesPortail => "tuteurs_avec_acces_portail",
    }
);

enumeration!(
    /// Un message par fait, ou un résumé par élève et par jour à l'heure dite.
    Regroupement, "regroupement", "regle_notification.regroupement" {
        Immediat => "immediat", ResumeQuotidien => "resume_quotidien",
    }
);

enumeration!(
    /// Où en est un envoi dehors (D136) ; `envoye`, `delivre` et `lu` sont partis.
    StatutEnvoi, "statut de l'envoi", "envoi_message.statut" {
        EnAttente => "en_attente", Envoye => "envoye", Delivre => "delivre", Lu => "lu",
        Echec => "echec", Abandonne => "abandonne",
    }
);

impl StatutEnvoi {
    /// Le message a quitté la plateforme : c'est là que le crédit se débite.
    pub fn parti(self) -> bool {
        matches!(
            self,
            StatutEnvoi::Envoye | StatutEnvoi::Delivre | StatutEnvoi::Lu
        )
    }
}

enumeration!(
    /// Un mouvement du crédit de messages (D130).
    TypeMouvement, "type de mouvement", "mouvement_credit.type" {
        Achat => "achat", Consommation => "consommation", Ajustement => "ajustement",
    }
);

// --- Discipline (T7 D1, D112 à D117) ------------------------------------------------------

enumeration!(
    /// D113 : catégories communes à toutes les écoles, pour les rapports.
    CategorieFaute, "catégorie de faute", "type_faute.categorie" {
        Retard => "retard", Absence => "absence", Comportement => "comportement",
        Tricherie => "tricherie", Violence => "violence", Degradation => "degradation",
        Autre => "autre",
    }
);

enumeration!(
    GraviteFaute, "gravité de faute", "type_faute.gravite" {
        Legere => "legere", Moyenne => "moyenne", Grave => "grave",
    }
);

enumeration!(
    /// D115 : la nature fixe le niveau et la permission requise. Les châtiments corporels
    /// ne sont pas une nature (D112).
    NatureSanction, "nature de sanction", "type_sanction.nature" {
        AvertissementOral => "avertissement_oral",
        AvertissementEcrit => "avertissement_ecrit",
        Retenue => "retenue",
        TravailEducatif => "travail_educatif",
        ExclusionCours => "exclusion_cours",
        Blame => "blame",
        ExclusionTemporaire => "exclusion_temporaire",
        ExclusionDefinitive => "exclusion_definitive",
    }
);

enumeration!(
    StatutIncident, "statut d'incident", "incident.statut" {
        Signale => "signale", Traite => "traite", ClasseSansSuite => "classe_sans_suite",
    }
);

enumeration!(
    /// D114 : seul un auteur peut être sanctionné ; une victime ou un témoin n'est jamais
    /// nommé à la famille d'un autre élève.
    RoleImplication, "rôle dans l'incident", "implication.role" {
        Auteur => "auteur", Victime => "victime", Temoin => "temoin",
    }
);

enumeration!(
    MoyenInformation, "moyen d'information du tuteur", "sanction.moyen_information" {
        Convocation => "convocation", Appel => "appel", Courrier => "courrier",
        Portail => "portail", Autre => "autre",
    }
);

enumeration!(
    /// « Exécutée » se lit aux dates (`domaine::discipline::etat_sanction`).
    StatutSanction, "statut de sanction", "sanction.statut" {
        Prononcee => "prononcee", Annulee => "annulee",
    }
);

enumeration!(
    /// D26 : un exeat émis, ou annulé par l'école d'origine. « Reçu » vient avec TR2.
    StatutTransfert, "statut d'exeat", "transfert.statut" {
        Emis => "emis", Annule => "annule",
    }
);

enumeration!(
    /// D110 : une session d'examen blanc se prépare, se passe, puis se publie (et se rouvre
    /// pour une correction).
    StatutSessionExamen, "statut de session d'examen blanc", "session_examen_blanc.statut" {
        Preparation => "preparation", EnCours => "en_cours", Publiee => "publiee",
    }
);

enumeration!(
    /// D101, D104 : une semaine type se prépare, se soumet aux enseignants, se publie, puis
    /// est remplacée par la suivante ; publiée, elle ne change plus.
    StatutVersionEdt, "statut de version d'emploi du temps", "version_emploi_du_temps.statut" {
        Brouillon => "brouillon", EnConsultation => "en_consultation", Publiee => "publiee",
        Remplacee => "remplacee",
    }
);

enumeration!(
    TypeCreneau, "type de créneau", "creneau.type" { Cours => "cours", Pause => "pause" }
);

enumeration!(
    /// D105 : le changement d'une séance pour une date précise.
    TypeModificationSeance, "type de modification de séance", "modification_seance.type" {
        Annulation => "annulation", Remplacement => "remplacement", Deplacement => "deplacement",
        ChangementSalle => "changement_salle",
    }
);

enumeration!(
    StatutAvis, "statut d'avis", "avis_enseignant.statut" {
        Envoye => "envoye", PrisEnCompte => "pris_en_compte", NonRetenu => "non_retenu",
    }
);

enumeration!(
    /// D110 : un résultat figé, annulé (et gardé) quand la session est corrigée.
    StatutResultatExamen, "statut de résultat d'examen blanc", "resultat_examen_blanc.statut" {
        Valide => "valide", Annule => "annule",
    }
);

enumeration!(
    /// D119 : un seuil compte les incidents de la période en cours, ou de toute l'année.
    PorteeSeuil, "portée du seuil", "seuil_alerte_discipline.portee" {
        Periode => "periode", Annee => "annee",
    }
);

enumeration!(
    /// D122 : une évaluation manquée pendant une exclusion temporaire est exclue de la
    /// moyenne (« absent justifié », rattrapage possible) ou compte 0 (« absent »).
    EvaluationPendantExclusion, "évaluation pendant une exclusion",
    "annee_scolaire.evaluation_pendant_exclusion" {
        Exclue => "exclue", Absent => "absent",
    }
);
