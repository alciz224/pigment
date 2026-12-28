//! Phase 9 (D-056) : le catalogue des écrans du bureau, pour une interface **épurée**.
//!
//! Les 257 routes du bureau sont rangées en quelques **espaces** (le menu) et, dans chacun, en
//! quelques **écrans** (une tâche chacun). Le moteur dit à l'application quels espaces et quels
//! écrans montrer à la personne connectée (`/bureau/ecrans`) : elle n'a aucune règle de droits à
//! connaître, et un écran inutilisable n'apparaît pas (pas de bouton grisé).
//!
//! Un écran est visible si la personne a **au moins une** de ses permissions (aucune : tout le
//! monde). La vérification qui compte reste celle de chaque service, à chaque appel.
//! Contrat détaillé de chaque écran : `docs/ECRANS.md`.

use std::collections::BTreeSet;

use coeur::Erreur;
use coeur::contexte::Contexte;
use sqlx::PgPool;

/// Une entrée du menu.
#[derive(Debug)]
pub struct Espace {
    pub code: &'static str,
    pub titre: &'static str,
    pub ecrans: &'static [Ecran],
}

/// Une tâche : ce qu'on y fait en une phrase, qui la voit, les routes qu'elle appelle.
#[derive(Debug)]
pub struct Ecran {
    pub code: &'static str,
    pub titre: &'static str,
    pub but: &'static str,
    /// Au moins une suffit ; vide : tout le monde.
    pub permissions: &'static [&'static str],
    pub routes: &'static [&'static str],
}

const fn e(
    code: &'static str,
    titre: &'static str,
    but: &'static str,
    permissions: &'static [&'static str],
    routes: &'static [&'static str],
) -> Ecran {
    Ecran {
        code,
        titre,
        but,
        permissions,
        routes,
    }
}

/// Les routes qui ne sont pas d'un écran : l'activation d'un compte (avant toute session) et le
/// menu lui-même.
pub const HORS_ECRANS: &[&str] = &["/bureau/compte/activer", "/bureau/ecrans"];

/// Le menu, dans l'ordre d'affichage.
pub const ESPACES: &[Espace] = &[
    Espace {
        code: "aujourdhui",
        titre: "Aujourd'hui",
        ecrans: &[
            e(
                "aujourdhui",
                "Aujourd'hui",
                "Ce qui attend la personne connectée ce jour, un bouton par tâche.",
                &[],
                &["/bureau/moi", "/bureau/aujourdhui"],
            ),
            e(
                "aujourdhui.rentree",
                "Préparer l'année",
                "Les réglages de la rentrée dans l'ordre, cochés quand ils sont faits ; un bouton mène à chacun.",
                &[
                    "annee.gerer",
                    "classe.gerer",
                    "finance.parametrer",
                    "eleve.gerer",
                ],
                &["/bureau/rentree"],
            ),
        ],
    },
    Espace {
        code: "eleves",
        titre: "Élèves",
        ecrans: &[
            e(
                "eleves.trouver",
                "Liste des élèves",
                "Les élèves de l'année : cartes de filtre, recherche, classe, puis la fiche.",
                coeur::scolarite::lecture::CHERCHEURS,
                &[
                    "/bureau/liste_eleves",
                    "/bureau/trouver_eleves",
                    "/bureau/fiche_eleve",
                    "/bureau/scolarite/rechercher_eleves",
                    "/bureau/scolarite/inscriptions",
                    "/bureau/scolarite/effectifs",
                ],
            ),
            e(
                "eleves.fiche",
                "Fiche de l'élève",
                "Identité, tuteurs et contacts sur une page ; le reste (notes, absences, compte) en liens.",
                coeur::scolarite::lecture::CHERCHEURS,
                &[
                    "/bureau/fiche_eleve",
                    "/bureau/trouver_eleves",
                    "/bureau/scolarite/modifier_eleve",
                    "/bureau/scolarite/tuteurs",
                    "/bureau/scolarite/tutelles",
                    "/bureau/scolarite/creer_tuteur",
                    "/bureau/scolarite/modifier_tuteur",
                    "/bureau/scolarite/rattacher_tuteur",
                    "/bureau/scolarite/detacher_tuteur",
                    "/bureau/scolarite/designer_contact_principal",
                    "/bureau/scolarite/regler_acces_portail",
                    "/bureau/messages/modifier_coordonnees",
                ],
            ),
            e(
                "eleves.inscrire",
                "Inscrire un élève",
                "Nom, prénom, date de naissance, classe, un tuteur : en une fois, le reste est proposé.",
                &["eleve.gerer"],
                &[
                    "/bureau/inscription/formulaire",
                    "/bureau/inscription/semblables",
                    "/bureau/inscription/inscrire",
                    "/bureau/scolarite/inscrire",
                    "/bureau/scolarite/rechercher_doublons",
                ],
            ),
            e(
                "eleves.importer",
                "Importer une liste",
                "Un fichier de la classe, contrôlé ligne par ligne avant d'être enregistré.",
                &["eleve.gerer"],
                &[
                    "/bureau/scolarite/controler_import",
                    "/bureau/scolarite/importer_eleves",
                ],
            ),
            e(
                "eleves.classes",
                "Répartir dans les classes",
                "Niveau par niveau : les élèves qui attendent une classe, une proposition selon les critères choisis, ajustée puis confirmée.",
                &["repartition.gerer"],
                &[
                    "/bureau/repartir/tableau",
                    "/bureau/repartir/apercu",
                    "/bureau/repartir/confirmer",
                    "/bureau/scolarite/proposer_repartition",
                    "/bureau/scolarite/placer",
                    "/bureau/scolarite/placer_plusieurs",
                    "/bureau/scolarite/retirer_de_la_classe",
                    "/bureau/scolarite/changer_de_classe",
                ],
            ),
            e(
                "eleves.reinscrire",
                "Réinscriptions",
                "Les élèves de l'an passé, au niveau décidé, à cocher.",
                &["eleve.gerer"],
                &[
                    "/bureau/scolarite/proposer_reinscriptions",
                    "/bureau/scolarite/reinscrire",
                    "/bureau/reinscrire",
                    "/bureau/reinscrire/apercu",
                    "/bureau/reinscrire/confirmer",
                    "/bureau/reinscrire/annuler",
                ],
            ),
            e(
                "eleves.depart",
                "Départs et exeats",
                "Émettre un exeat, constater un départ, voir les absents de longue durée.",
                &["transfert.gerer"],
                &[
                    "/bureau/scolarite/emettre_transfert",
                    "/bureau/scolarite/annuler_transfert",
                    "/bureau/scolarite/transferts",
                    "/bureau/scolarite/dossier_de_transfert",
                    "/bureau/scolarite/dossier_de_fin_d_annee",
                    "/bureau/scolarite/quitter",
                    "/bureau/scolarite/partis_sans_exeat",
                ],
            ),
            e(
                "eleves.arrivee",
                "Recevoir un élève transféré",
                "Saisir le code de l'exeat : le dossier arrive, il reste à choisir la classe.",
                &["transfert.gerer"],
                &[
                    "/bureau/scolarite/recevoir_par_code",
                    "/bureau/scolarite/recevoir_transfert",
                    "/bureau/scolarite/recevoir_fin_d_annee",
                    "/bureau/scolarite/transfert_recu",
                ],
            ),
            e(
                "eleves.doublons",
                "Fiches en double",
                "Deux fiches pour le même enfant : les fusionner, ou dire qu'elles sont différentes.",
                &["eleve.fusionner_local"],
                &[
                    "/bureau/scolarite/ecarter_doublon",
                    "/bureau/scolarite/fusionner_eleves",
                ],
            ),
            e(
                "eleves.portail",
                "Comptes des parents",
                "Rattacher le compte d'un parent à son enfant, ou en créer un en secours.",
                &["compte_portail.gerer"],
                &[
                    "/bureau/portail/rattachements",
                    "/bureau/portail/rattacher_compte",
                    "/bureau/portail/detacher_compte",
                    "/bureau/portail/creer_compte",
                ],
            ),
        ],
    },
    Espace {
        code: "appel",
        titre: "Appel",
        ecrans: &[
            e(
                "appel.faire",
                "Faire l'appel",
                "La liste de la classe, tous présents : toucher seulement les absents et les retards.",
                &["absence.saisir_siennes", "absence.saisir"],
                &[
                    "/bureau/classes_a_appeler",
                    "/bureau/mes_cours",
                    "/bureau/feuille_d_appel",
                    "/bureau/assiduite/appel_du_jour",
                    "/bureau/assiduite/faire_l_appel",
                    "/bureau/assiduite/signaler_depart",
                ],
            ),
            e(
                "appel.suivi",
                "Absences à suivre",
                "Classes sans appel, élèves au-dessus du seuil, justificatifs à accepter.",
                &[
                    "absence.justifier",
                    "absence.justifier_hors_delai",
                    "absence.saisir",
                ],
                &[
                    "/bureau/absences_suivi",
                    "/bureau/absences_suivi/decider",
                    "/bureau/absences_suivi/ecrire",
                    "/bureau/assiduite/classes_sans_appel",
                    "/bureau/assiduite/eleves_au_dessus_du_seuil",
                    "/bureau/assiduite/compteurs_eleve",
                    "/bureau/assiduite/motifs_absence",
                    "/bureau/assiduite/justifier",
                ],
            ),
            e(
                "appel.dispenses",
                "Dispenses",
                "Dispenser un élève d'une matière (sport…) pour une période, et revoir ses notes.",
                &["dispense.gerer"],
                &[
                    "/bureau/dispenses",
                    "/bureau/dispenses/chercher",
                    "/bureau/dispenses/accorder",
                    "/bureau/dispenses/modifier",
                    "/bureau/dispenses/retirer",
                    "/bureau/dispenses/noter",
                    "/bureau/assiduite/dispenses",
                    "/bureau/assiduite/accorder_dispense",
                    "/bureau/assiduite/retirer_dispense",
                ],
            ),
            e(
                "appel.enseignants",
                "Absences des enseignants",
                "Signaler l'absence ou le retard d'un enseignant, examiner le motif ; chacun voit les siennes.",
                &["absence_enseignant.gerer", "absence.saisir_siennes"],
                &[
                    "/bureau/absences_enseignants",
                    "/bureau/absences_enseignants/signaler",
                    "/bureau/absences_enseignants/trancher",
                    "/bureau/absences_enseignants/retirer",
                    "/bureau/assiduite/absences_des_enseignants",
                    "/bureau/assiduite/signaler_absence_enseignant",
                    "/bureau/assiduite/trancher_absence_enseignant",
                ],
            ),
        ],
    },
    Espace {
        code: "notes",
        titre: "Notes",
        ecrans: &[
            e(
                "notes.saisir",
                "Saisir des notes",
                "Choisir l'évaluation (ou la créer en une ligne), puis taper les notes à la suite.",
                &["evaluation.gerer_siennes", "evaluation.gerer_toutes"],
                &[
                    "/bureau/cours_a_noter",
                    "/bureau/notes_du_cours",
                    "/bureau/feuille_de_notes",
                    "/bureau/mes_cours",
                    "/bureau/evaluation/evaluations",
                    "/bureau/evaluation/creer_evaluation",
                    "/bureau/evaluation/modifier_evaluation",
                    "/bureau/evaluation/supprimer_evaluation",
                    "/bureau/evaluation/feuille_de_notes",
                    "/bureau/evaluation/saisir_notes",
                ],
            ),
            e(
                "notes.moyennes",
                "Moyennes de la classe",
                "Les moyennes d'une classe pour une période, et les notes qui manquent encore.",
                &[
                    "evaluation.gerer_siennes",
                    "evaluation.gerer_toutes",
                    "periode.cloturer",
                ],
                &[
                    "/bureau/moyennes",
                    "/bureau/evaluation/moyennes_provisoires",
                ],
            ),
            e(
                "notes.cloturer",
                "Clôturer la période",
                "Ce qui manque encore, puis un bouton : les bulletins sont faits.",
                &[
                    "periode.cloturer",
                    "reouverture.ouvrir",
                    "reouverture.fermer",
                ],
                &[
                    "/bureau/cloture",
                    "/bureau/cloture/cloturer",
                    "/bureau/cloture/rouvrir",
                    "/bureau/cloture/terminer",
                    "/bureau/evaluation/preparer_cloture",
                    "/bureau/evaluation/cloturer_periode",
                    "/bureau/evaluation/rouvrir_periode",
                    "/bureau/evaluation/reouvertures",
                    "/bureau/evaluation/fermer_reouverture",
                ],
            ),
            e(
                "notes.bulletins",
                "Bulletins",
                "Lire, apprécier et imprimer les bulletins d'une classe.",
                &[
                    "bulletin.apprecier_siennes",
                    "bulletin.apprecier_toutes",
                    "distinction.accorder",
                    "periode.cloturer",
                ],
                &[
                    "/bureau/bulletins",
                    "/bureau/bulletins/feuille",
                    "/bureau/bulletins/feuilles",
                    "/bureau/bulletins/apprecier",
                    "/bureau/bulletins/phrases",
                    "/bureau/bulletins/distinguer",
                    "/bureau/evaluation/bulletins",
                    "/bureau/evaluation/bulletin",
                    "/bureau/evaluation/apprecier_bulletin",
                    "/bureau/evaluation/apprecier_matiere",
                    "/bureau/evaluation/accorder_distinction",
                    "/bureau/evaluation/retirer_distinction",
                ],
            ),
            e(
                "notes.fin_d_annee",
                "Décisions de fin d'année",
                "Admis, redouble : la décision est proposée, on confirme ou on corrige.",
                &["decision.gerer"],
                &[
                    "/bureau/evaluation/preparer_decisions",
                    "/bureau/evaluation/decider",
                    "/bureau/fin_annee",
                    "/bureau/fin_annee/confirmer",
                    "/bureau/fin_annee/choisir",
                ],
            ),
            e(
                "notes.examens_blancs",
                "Examens blancs",
                "Organiser une session, ses épreuves, publier les résultats.",
                &["examen_blanc.gerer", "examen_blanc.noter_siennes"],
                &[
                    "/bureau/examens/sessions",
                    "/bureau/examens/creer_session",
                    "/bureau/examens/retirer_session",
                    "/bureau/examens/ajouter_epreuve",
                    "/bureau/examens/retirer_epreuve",
                    "/bureau/examens/lancer_session",
                    "/bureau/examens/publier_session",
                    "/bureau/examens/rouvrir_session",
                    "/bureau/examens/resultats",
                ],
            ),
            e(
                "notes.examens_nationaux",
                "Résultats des examens nationaux",
                "Recopier les résultats officiels reçus (l'examen lui-même n'est pas de l'école).",
                &["examen_national.saisir"],
                &[
                    "/bureau/examens/candidats",
                    "/bureau/examens/releves",
                    "/bureau/examens/enregistrer_releves",
                    "/bureau/examens/corriger_releve",
                    "/bureau/examens/retirer_releve",
                ],
            ),
        ],
    },
    Espace {
        code: "argent",
        titre: "Argent",
        ecrans: &[
            e(
                "argent.encaisser",
                "Encaisser",
                "Chercher l'élève, voir ce qu'il doit, taper le montant : la répartition est proposée, le reçu sort.",
                &["paiement.encaisser"],
                &[
                    "/bureau/caisse/chercher",
                    "/bureau/caisse/encaissement",
                    "/bureau/caisse/recu",
                    "/bureau/finances/compte",
                    "/bureau/finances/repartition_proposee",
                    "/bureau/finances/encaisser",
                    "/bureau/finances/recu",
                    "/bureau/finances/imprimer_recu",
                    "/bureau/finances/modes_acceptes",
                ],
            ),
            e(
                "argent.caisse",
                "Ma caisse",
                "Les encaissements du jour, une annulation motivée, l'arrêté du soir.",
                &["paiement.encaisser", "caisse.arreter", "paiement.annuler"],
                &[
                    "/bureau/ma_caisse",
                    "/bureau/ma_caisse/arreter",
                    "/bureau/ma_caisse/annuler",
                    "/bureau/finances/caisse_du_jour",
                    "/bureau/finances/paiements",
                    "/bureau/finances/annuler_paiement",
                    "/bureau/finances/arreter_caisse",
                ],
            ),
            e(
                "argent.arretes",
                "Arrêtés à valider",
                "Les arrêtés de caisse remis, à valider (écart commenté s'il y en a un).",
                &["caisse.valider"],
                &[
                    "/bureau/arretes",
                    "/bureau/arretes/valider",
                    "/bureau/finances/arretes",
                    "/bureau/finances/valider_arrete",
                ],
            ),
            e(
                "argent.impayes",
                "Impayés",
                "Qui est en retard, de combien, et ce qui s'applique ; une dérogation si besoin.",
                &["impaye.consulter", "impaye.deroger"],
                &[
                    "/bureau/impayes",
                    "/bureau/impayes/deroger",
                    "/bureau/impayes/retirer",
                    "/bureau/impayes/ecrire",
                    "/bureau/finances/impayes",
                    "/bureau/finances/derogations",
                    "/bureau/finances/accorder_derogation",
                    "/bureau/finances/retirer_derogation",
                    "/bureau/finances/delivrance_autorisee",
                ],
            ),
            e(
                "argent.frais_eleve",
                "Frais d'un élève",
                "Ajouter ou annuler un frais, ajuster l'échéancier, accorder une réduction.",
                &["frais.gerer", "reduction.accorder"],
                &[
                    "/bureau/frais_eleve",
                    "/bureau/frais_eleve/chercher",
                    "/bureau/frais_eleve/ajouter",
                    "/bureau/frais_eleve/annuler",
                    "/bureau/frais_eleve/echeancier",
                    "/bureau/frais_eleve/reduire",
                    "/bureau/frais_eleve/retirer_reduction",
                    "/bureau/frais_eleve/rattraper",
                    "/bureau/finances/souscrire",
                    "/bureau/finances/annuler_frais",
                    "/bureau/finances/poser_echeancier_eleve",
                    "/bureau/finances/accorder_reduction",
                    "/bureau/finances/annuler_reduction",
                    "/bureau/finances/fratries",
                    "/bureau/finances/frais_manquants",
                    "/bureau/finances/rattraper_frais",
                ],
            ),
        ],
    },
    Espace {
        code: "conduite",
        titre: "Conduite",
        ecrans: &[
            e(
                "conduite.incidents",
                "Incidents",
                "Signaler ce qui s'est passé, qui était là ; prévenir le tuteur.",
                &[
                    "incident.signaler",
                    "discipline.consulter",
                    "discipline.consulter_siennes",
                ],
                &[
                    "/bureau/incidents",
                    "/bureau/incidents/chercher",
                    "/bureau/incidents/signaler",
                    "/bureau/incidents/ajouter",
                    "/bureau/incidents/retirer",
                    "/bureau/incidents/classer",
                    "/bureau/incidents/ecrire",
                    "/bureau/incidents/adopter",
                    "/bureau/discipline/incidents",
                    "/bureau/discipline/signaler_incident",
                    "/bureau/discipline/impliquer",
                    "/bureau/discipline/retirer_implication",
                    "/bureau/discipline/classer_incident",
                    "/bureau/discipline/informer_tuteur",
                ],
            ),
            e(
                "conduite.sanctions",
                "Sanctions",
                "Prononcer ou annuler une sanction ; les élèves qui atteignent un seuil.",
                &[
                    "sanction.prononcer_mineure_siennes",
                    "sanction.prononcer_mineure",
                    "sanction.prononcer_majeure",
                    "sanction.prononcer_exclusion_definitive",
                    "sanction.annuler",
                ],
                &[
                    "/bureau/sanctions",
                    "/bureau/sanctions/eleve",
                    "/bureau/sanctions/chercher",
                    "/bureau/sanctions/prononcer",
                    "/bureau/sanctions/informer",
                    "/bureau/sanctions/annuler",
                    "/bureau/sanctions/trancher",
                    "/bureau/sanctions/adopter",
                    "/bureau/discipline/sanctions",
                    "/bureau/discipline/prononcer_sanction",
                    "/bureau/discipline/annuler_sanction",
                    "/bureau/discipline/alertes",
                ],
            ),
            e(
                "conduite.conseils",
                "Conseils de discipline",
                "Convoquer, tenir le conseil, noter sa décision.",
                &["conseil_discipline.gerer"],
                &[
                    "/bureau/conseils",
                    "/bureau/conseils/chercher",
                    "/bureau/conseils/tenir",
                    "/bureau/discipline/conseils",
                    "/bureau/discipline/tenir_conseil",
                ],
            ),
            e(
                "conduite.notes",
                "Notes de conduite",
                "La note de conduite de chaque élève de la classe, avec ses incidents en rappel.",
                &["note_conduite.saisir", "note_conduite.saisir_siennes"],
                &[
                    "/bureau/conduite",
                    "/bureau/conduite/enregistrer",
                    "/bureau/conduite/activer",
                    "/bureau/discipline/feuille_de_conduite",
                    "/bureau/discipline/saisir_conduite",
                ],
            ),
        ],
    },
    Espace {
        code: "emploi_du_temps",
        titre: "Emploi du temps",
        ecrans: &[
            e(
                "edt.voir",
                "Voir l'emploi du temps",
                "La semaine d'une classe, d'un enseignant ou d'une salle, avec ses changements ; donner son avis sur une semaine proposée.",
                &[
                    "emploi_du_temps.consulter",
                    "emploi_du_temps.consulter_siennes",
                    "emploi_du_temps.gerer",
                ],
                &[
                    "/bureau/edt",
                    "/bureau/emploi_du_temps/semaine",
                    "/bureau/emploi_du_temps/jour",
                    "/bureau/emploi_du_temps/version_a_la_date",
                    "/bureau/emploi_du_temps/seances_faites",
                    "/bureau/emploi_du_temps/donner_avis",
                ],
            ),
            e(
                "edt.changements",
                "Changements du jour",
                "Annuler, déplacer ou faire remplacer une séance ; un remplaçant est proposé.",
                &["seance.modifier"],
                &[
                    "/bureau/changements",
                    "/bureau/changements/options",
                    "/bureau/changements/changer",
                    "/bureau/changements/retirer",
                    "/bureau/emploi_du_temps/a_decider",
                    "/bureau/emploi_du_temps/modifier_seance",
                    "/bureau/emploi_du_temps/retirer_modification",
                ],
            ),
            e(
                "edt.construire",
                "Construire l'emploi du temps",
                "Les horaires, qui enseigne, puis une semaine type : générée, retouchée, montrée aux enseignants, publiée.",
                &["emploi_du_temps.gerer"],
                &[
                    "/bureau/construire",
                    "/bureau/construire/agir",
                    "/bureau/emploi_du_temps/grilles",
                    "/bureau/emploi_du_temps/creer_grille",
                    "/bureau/emploi_du_temps/changer_cibles",
                    "/bureau/emploi_du_temps/retirer_grille",
                    "/bureau/emploi_du_temps/ajouter_creneaux",
                    "/bureau/emploi_du_temps/retirer_creneau",
                    "/bureau/emploi_du_temps/reconduire_grilles",
                    "/bureau/emploi_du_temps/versions",
                    "/bureau/emploi_du_temps/creer_version",
                    "/bureau/emploi_du_temps/modifier_version",
                    "/bureau/emploi_du_temps/generer",
                    "/bureau/emploi_du_temps/placer_seance",
                    "/bureau/emploi_du_temps/deplacer_seance",
                    "/bureau/emploi_du_temps/retirer_seance",
                    "/bureau/emploi_du_temps/verrouiller_seance",
                    "/bureau/emploi_du_temps/conflits",
                    "/bureau/emploi_du_temps/consulter_enseignants",
                    "/bureau/emploi_du_temps/avis",
                    "/bureau/emploi_du_temps/traiter_avis",
                    "/bureau/emploi_du_temps/publier_version",
                    "/bureau/emploi_du_temps/retirer_version",
                ],
            ),
            e(
                "edt.disponibilites",
                "Indisponibilités",
                "Dire quand on ne peut pas enseigner ; la direction règle les cours gênés.",
                &["disponibilite.declarer_siennes", "disponibilite.gerer"],
                &[
                    "/bureau/indisponibilites",
                    "/bureau/indisponibilites/declarer",
                    "/bureau/indisponibilites/retirer",
                    "/bureau/emploi_du_temps/indisponibilites",
                    "/bureau/emploi_du_temps/declarer_indisponibilite",
                    "/bureau/emploi_du_temps/retirer_indisponibilite",
                ],
            ),
        ],
    },
    Espace {
        code: "messages",
        titre: "Messages",
        ecrans: &[
            e(
                "messages.boite",
                "Ma boîte",
                "Les messages reçus, du plus récent au plus ancien.",
                &[],
                &["/bureau/messages/boite", "/bureau/messages/lire"],
            ),
            e(
                "messages.ecrire",
                "Écrire aux parents",
                "Choisir à qui (un tuteur, une classe), écrire ou prendre un modèle, voir l'aperçu, envoyer.",
                &["message.envoyer", "message.envoyer_siennes"],
                &[
                    "/bureau/ecrire_parents",
                    "/bureau/ecrire_parents/chercher",
                    "/bureau/ecrire_parents/apercu",
                    "/bureau/ecrire_parents/envoyer",
                    "/bureau/ecrire_parents/annuler",
                    "/bureau/messages/ecrire",
                    "/bureau/messages/apercu",
                    "/bureau/messages/modeles",
                    "/bureau/messages/propositions",
                    "/bureau/messages/ecrits",
                    "/bureau/messages/annuler",
                ],
            ),
            e(
                "messages.demandes",
                "Demandes des parents",
                "Les demandes reçues du portail : la prendre, répondre.",
                &["demande_portail.traiter"],
                &[
                    "/bureau/portail/demandes_recues",
                    "/bureau/portail/prendre_en_charge",
                    "/bureau/portail/traiter_demande",
                ],
            ),
            e(
                "messages.suivi",
                "Suivi des envois",
                "Ce qui est parti, ce qui a échoué, le crédit restant.",
                &["communication.consulter"],
                &["/bureau/messages/suivi_envois", "/bureau/messages/credits"],
            ),
        ],
    },
    Espace {
        code: "reglages",
        titre: "Réglages",
        ecrans: &[
            e(
                "reglages.annee",
                "Années scolaires",
                "Ouvrir l'année, ses périodes et ses règles, la démarrer, la clôturer.",
                &["annee.gerer", "calendrier.gerer"],
                &[
                    "/bureau/annees",
                    "/bureau/annees/ouvrir",
                    "/bureau/annees/annuler",
                    "/bureau/annees/dates",
                    "/bureau/annees/appel",
                    "/bureau/annees/demarrer",
                    "/bureau/annees/cloturer",
                    "/bureau/annees/calendrier",
                    "/bureau/annees/retirer_calendrier",
                    "/bureau/annee/annees",
                    "/bureau/annee/nom_propose",
                    "/bureau/annee/ouvrir_annee",
                    "/bureau/annee/parametrer_annee",
                    "/bureau/annee/demarrer_annee",
                    "/bureau/annee/cloturer_annee",
                    "/bureau/annee/calendriers",
                    "/bureau/annee/ouvrir_calendrier",
                    "/bureau/annee/poser_periode",
                    "/bureau/annee/supprimer_calendrier",
                    "/bureau/evaluation/ponderer",
                    "/bureau/evaluation/retirer_ponderation",
                    "/bureau/assiduite/regler_assiduite",
                ],
            ),
            e(
                "reglages.jours",
                "Jours sans cours",
                "Fêtes, vacances, empêchements : l'appel n'est pas attendu ces jours-là.",
                &["jour_sans_cours.gerer"],
                &[
                    "/bureau/jours",
                    "/bureau/jours/declarer",
                    "/bureau/jours/ajouter",
                    "/bureau/jours/modifier",
                    "/bureau/jours/retirer",
                    "/bureau/assiduite/declarer_jour_sans_cours",
                    "/bureau/assiduite/modifier_jour_sans_cours",
                    "/bureau/assiduite/retirer_jour_sans_cours",
                ],
            ),
            e(
                "reglages.classes",
                "Classes et programme",
                "Les classes de l'année, leur salle et leur titulaire, les matières et leurs coefficients.",
                &["classe.gerer", "programme.gerer"],
                &[
                    "/bureau/classes",
                    "/bureau/classes/ouvrir",
                    "/bureau/classes/reprendre",
                    "/bureau/classes/modifier",
                    "/bureau/classes/retirer",
                    "/bureau/classes/programme",
                    "/bureau/annee/classes",
                    "/bureau/annee/creer_classe",
                    "/bureau/annee/modifier_classe",
                    "/bureau/annee/programme",
                    "/bureau/annee/poser_programme",
                    "/bureau/annee/modifier_programme",
                    "/bureau/annee/retirer_programme",
                    "/bureau/annee/programme_de_la_classe",
                    "/bureau/annee/attribuer",
                    "/bureau/annee/confier_classe",
                    "/bureau/annee/organiser_par_matiere",
                    "/bureau/annee/retirer_attribution",
                ],
            ),
            e(
                "reglages.ecole",
                "L'école",
                "Son nom, où elle est, ses cycles, ses salles.",
                &["ecole.situer", "classe.gerer"],
                &[
                    "/bureau/ecole",
                    "/bureau/ecole/corriger",
                    "/bureau/ecole/situer",
                    "/bureau/ecole/ajouter_cycle",
                    "/bureau/ecole/retirer_cycle",
                    "/bureau/ecole/ajouter_salles",
                    "/bureau/ecole/modifier_salle",
                    "/bureau/ecole/retirer_salle",
                    "/bureau/etablissement/situer_ecole",
                    "/bureau/etablissement/ajouter_cycles",
                    "/bureau/etablissement/retirer_cycle",
                    "/bureau/etablissement/salles",
                    "/bureau/etablissement/creer_salle",
                    "/bureau/etablissement/modifier_salle",
                ],
            ),
            e(
                "reglages.personnel",
                "Personnel",
                "Les enseignants et le personnel, leurs comptes et leurs rôles.",
                &["utilisateur.affecter", "enseignant.gerer"],
                &[
                    "/bureau/personnel",
                    "/bureau/personnel/ajouter",
                    "/bureau/personnel/corriger",
                    "/bureau/personnel/roles",
                    "/bureau/personnel/ouvrir_compte",
                    "/bureau/personnel/code",
                    "/bureau/personnel/partir",
                    "/bureau/personnel/revenir",
                    "/bureau/acces/personnel",
                    "/bureau/acces/creer_compte",
                    "/bureau/acces/affecter",
                    "/bureau/acces/retirer_affectation",
                    "/bureau/etablissement/enseignants",
                    "/bureau/etablissement/creer_enseignant",
                    "/bureau/etablissement/modifier_enseignant",
                    "/bureau/etablissement/retirer_enseignant",
                ],
            ),
            e(
                "reglages.droits",
                "Droits particuliers",
                "Donner ou retirer une permission à un rôle, créer une fonction propre à l'école.",
                &["permission.configurer"],
                &[
                    "/bureau/droits",
                    "/bureau/droits/regler",
                    "/bureau/droits/habituel",
                    "/bureau/droits/creer",
                    "/bureau/droits/renommer",
                    "/bureau/droits/retirer",
                    "/bureau/acces/ajuster_permission",
                    "/bureau/acces/annuler_ajustement",
                    "/bureau/acces/creer_fonction",
                    "/bureau/acces/definir_permissions_fonction",
                    "/bureau/acces/desactiver_fonction",
                ],
            ),
            e(
                "reglages.appareils",
                "Postes et téléphones",
                "Inscrire un poste ou un téléphone, en retirer un perdu.",
                &["appareil.gerer"],
                &[
                    "/bureau/acces/appareils",
                    "/bureau/acces/inscrire_appareil",
                    "/bureau/acces/nouvelle_cle_appareil",
                    "/bureau/acces/revoquer_appareil",
                ],
            ),
            e(
                "reglages.frais",
                "Frais et tarifs",
                "Ce que l'école fait payer, combien, en combien de fois, les réductions, les modes de paiement, ce qui arrive en cas d'impayé.",
                &["finance.parametrer"],
                &[
                    "/bureau/finances/types_de_frais",
                    "/bureau/finances/declarer_type_frais",
                    "/bureau/finances/retirer_type_frais",
                    "/bureau/finances/tarifs",
                    "/bureau/finances/poser_tarif",
                    "/bureau/finances/retirer_tarif",
                    "/bureau/finances/proposer_echeancier",
                    "/bureau/finances/poser_echeancier",
                    "/bureau/finances/types_de_reduction",
                    "/bureau/finances/declarer_type_reduction",
                    "/bureau/finances/retirer_type_reduction",
                    "/bureau/finances/accepter_modes",
                    "/bureau/finances/politiques",
                    "/bureau/finances/poser_politique",
                    "/bureau/finances/retirer_politique",
                ],
            ),
            e(
                "reglages.discipline",
                "Règles de conduite",
                "Types de faute et de sanction (une liste est proposée), seuils d'alerte.",
                &["discipline.parametrer"],
                &[
                    "/bureau/discipline/types_de_faute",
                    "/bureau/discipline/declarer_type_faute",
                    "/bureau/discipline/types_de_sanction",
                    "/bureau/discipline/declarer_type_sanction",
                    "/bureau/discipline/retirer_type",
                    "/bureau/discipline/adopter_types_proposes",
                    "/bureau/discipline/seuils",
                    "/bureau/discipline/poser_seuil",
                    "/bureau/discipline/retirer_seuil",
                    "/bureau/discipline/reglages",
                    "/bureau/discipline/regler",
                ],
            ),
            e(
                "reglages.messages",
                "Messages automatiques",
                "Les canaux (SMS…), les modèles, quand prévenir les parents, les heures de silence.",
                &["communication.parametrer"],
                &[
                    "/bureau/messages/canaux",
                    "/bureau/messages/regler_canal",
                    "/bureau/messages/creer_modele",
                    "/bureau/messages/modifier_modele",
                    "/bureau/messages/regles",
                    "/bureau/messages/regler_notification",
                    "/bureau/messages/reconduire_regles",
                    "/bureau/messages/silence",
                    "/bureau/messages/regler_silence",
                ],
            ),
            e(
                "reglages.synchro",
                "Synchronisation",
                "Les désaccords avec le cloud, à trancher (rares).",
                &["conflit.consulter", "conflit.resoudre"],
                &[
                    "/bureau/synchro/conflits",
                    "/bureau/synchro/trancher_conflit",
                ],
            ),
        ],
    },
];

/// Un espace du menu de la personne : ses seuls écrans visibles.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EspaceVisible {
    pub code: &'static str,
    pub titre: &'static str,
    pub ecrans: Vec<EcranVisible>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranVisible {
    pub code: &'static str,
    pub titre: &'static str,
    pub but: &'static str,
}

/// Le menu d'une personne qui a ces permissions : un espace sans écran visible disparaît.
pub fn menu(permissions: &BTreeSet<String>) -> Vec<EspaceVisible> {
    ESPACES
        .iter()
        .filter_map(|espace| {
            let ecrans: Vec<EcranVisible> = espace
                .ecrans
                .iter()
                .filter(|e| {
                    e.permissions.is_empty()
                        || e.permissions.iter().any(|p| permissions.contains(*p))
                })
                .map(|e| EcranVisible {
                    code: e.code,
                    titre: e.titre,
                    but: e.but,
                })
                .collect();
            (!ecrans.is_empty()).then_some(EspaceVisible {
                code: espace.code,
                titre: espace.titre,
                ecrans,
            })
        })
        .collect()
}

/// Le menu de la personne connectée (`/bureau/ecrans`).
pub async fn menu_de(pool: &PgPool, ctx: &Contexte) -> Result<Vec<EspaceVisible>, Erreur> {
    let moi = coeur::acces::lecture::moi(pool, ctx).await?;
    Ok(menu(&moi.permissions.into_iter().collect()))
}
