# Contrats des écrans (phase 9, D-056)

Ce que l'application du bureau (et plus tard le téléphone) montre, et comment elle parle au
moteur. Elle **ne contient aucune règle** : ce qu'elle montre, ce qui est permis, les calculs, les
refus viennent du moteur. Le catalogue est dans le code (`crates/synchro/src/ecrans.rs`) ; un
test vérifie que chaque route du bureau sert un écran et que chaque écran a sa ligne ici.

## 1. Une interface épurée : dix principes **[AMÉLIORATION]**
1. **On ouvre sur « Aujourd'hui »** : seulement ce qui attend la personne ce jour (l'appel de
   8 h, 12 notes à saisir, la caisse à arrêter), chacun avec un nombre et un bouton. Rien d'autre.
2. **Un menu court**, construit par le moteur (`/bureau/ecrans`) : au plus 9 entrées, et chacun
   ne voit que les siennes. Un enseignant voit Aujourd'hui, Appel, Notes, Conduite, Emploi du
   temps, Messages. Un écran interdit **n'apparaît pas** : pas de bouton grisé.
3. **Un écran = une tâche.** Pas d'onglets dans des onglets. Ce qui se règle une fois par an est
   rangé dans **Réglages**, loin du travail du jour.
4. **Une seule recherche** en haut, toujours la même : un élève par son nom ou son matricule.
   Tout part de sa fiche.
5. **Tout est déjà rempli** : date du jour, année en cours, classe de l'enseignant, répartition
   d'un paiement, décision de fin d'année, note de conduite. On confirme ou on corrige.
6. **Jamais de code technique à l'écran** : ni identifiant, ni `ecole_id`, ni nom de route
   (condition du porteur du projet). On montre des noms, des classes, des montants.
7. **Des mots simples, en français.** Un refus tient en une phrase et dit quoi faire ; c'est le
   message du moteur, montré tel quel.
8. **Confirmer seulement l'irréversible** (clôturer, annuler un paiement, exclure), avec le
   motif quand le moteur le demande. Tout le reste s'enregistre sans question.
9. **Saisir en liste, au clavier** : l'appel part de « tous présents », on ne touche que les
   absents ; les notes se tapent à la suite, Entrée passe à l'élève suivant.
10. **Les montants en GNF entiers**, avec des espaces entre les milliers (`900 000 GNF`) ;
    reçus et bulletins s'impriment tels que le moteur les donne.

Ce que chaque rôle voit avec ses permissions par défaut (calculé depuis le catalogue) :

| Rôle | Écrans | Espaces |
|---|---|---|
| Enseignant | 13 | Aujourd'hui, Appel, Notes, Conduite, Emploi du temps, Messages |
| Comptable | 9 | Aujourd'hui, Élèves (trouver), Argent, Messages, Réglages (frais) |
| Surveillant | 10 | Aujourd'hui, Élèves (trouver), Appel, Conduite, Emploi du temps, Messages |
| Secrétaire | 20 | Aujourd'hui, Élèves, Notes, Argent, Emploi du temps, Messages |
| Administrateur | 8 | Aujourd'hui, Élèves (trouver), Emploi du temps, Messages, Réglages |
| Censeur | 34 | tout sauf Argent |
| Directeur | 50 | tout |

## 2. Comment l'application parle au moteur
- **Où** : au serveur de l'école, sur le réseau local (pas besoin d'Internet). Le poste est un
  appareil inscrit (`reglages.appareils`) ; sa clé reste sur le poste.
- **Connexion** : `POST /appareil/session` (identifiant, mot de passe), puis chaque appel porte
  `Authorization: Bearer <jeton>` et l'heure du poste (`X-Heure-Appareil`). Première connexion
  d'un compte : `/bureau/compte/activer` (le code reçu devient un mot de passe).
- **Une seule forme d'appel** : `POST /bureau/<module>/<service>`, corps JSON, lectures
  comprises. Un champ inconnu est refusé (`CORPS_INVALIDE`) : une faute de frappe ne passe pas.
- **Réponses** : 200 et le résultat en JSON ; sinon `{ "code": "…", "message": "…" }`, en
  français. 401 : la session est finie, revenir à la connexion. 403 : la personne n'a pas le
  droit (ne devrait pas arriver : l'écran ne lui est pas montré). 409 : quelqu'un a modifié la
  fiche entre-temps, la relire et recommencer. 422 : une valeur à corriger, le message dit
  laquelle.
- **Modifier une fiche** : envoyer la `version` lue ; le moteur refuse si elle a changé
  (verrou optimiste). L'application relit la fiche et la remontre, sans rien perdre de ce qui
  a été tapé.
- **Le menu** : `/bureau/ecrans` au démarrage et après chaque connexion ; `/bureau/moi` pour le
  nom et l'école de la personne.
- **Le téléphone** (appel, notes) passe par les gestes et le tirage (Y3), hors ligne ; ses
  écrans reprennent les mêmes contrats (`appel.faire`, `notes.saisir`).
- **Les parents et les élèves** ont leur portail au cloud (20 routes, `/portail/…`), hors de ce
  catalogue.

## 3. Les écrans
Chaque ligne est un contrat : ce qu'on y fait, qui le voit, les routes qu'il appelle (sans le
préfixe `/bureau/`). Le détail de chaque route (champs, refus, codes) est dans `SERVICES.md`.

**Comment se lit un écran** : il s'ouvre sur sa lecture (la liste, la fiche), avec la valeur
par défaut déjà choisie ; chaque action est un bouton qui appelle une route, puis l'écran se
relit. 50 écrans en tout, au lieu de 257 routes.

### Aujourd'hui (`aujourdhui`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `aujourdhui` Aujourd'hui | Ce qui attend la personne connectée ce jour, un bouton par tâche. | tout le monde | moi |

### Élèves (`eleves`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `eleves.trouver` Trouver un élève | Une seule case de recherche (nom ou matricule), puis la fiche. | eleve.gerer, impaye.consulter, absence.justifier, discipline.consulter, repartition.gerer, transfert.gerer | scolarite/rechercher_eleves, scolarite/inscriptions, scolarite/effectifs |
| `eleves.fiche` Fiche de l'élève | Identité, tuteurs et contacts sur une page ; le reste (notes, absences, compte) en liens. | eleve.gerer | scolarite/modifier_eleve, scolarite/tuteurs, scolarite/tutelles, scolarite/creer_tuteur, scolarite/modifier_tuteur, scolarite/rattacher_tuteur, scolarite/detacher_tuteur, scolarite/designer_contact_principal, scolarite/regler_acces_portail, messages/modifier_coordonnees |
| `eleves.inscrire` Inscrire un élève | Nom, prénom, date de naissance, classe, un tuteur : le reste est proposé. | eleve.gerer | scolarite/inscrire, scolarite/rechercher_doublons |
| `eleves.importer` Importer une liste | Un fichier de la classe, contrôlé ligne par ligne avant d'être enregistré. | eleve.gerer | scolarite/controler_import, scolarite/importer_eleves |
| `eleves.classes` Répartir dans les classes | Placer les inscrits (une proposition est faite), changer un élève de classe. | repartition.gerer | scolarite/proposer_repartition, scolarite/placer, scolarite/placer_plusieurs, scolarite/retirer_de_la_classe, scolarite/changer_de_classe |
| `eleves.reinscrire` Réinscriptions | Les élèves de l'an passé, au niveau décidé, à cocher. | eleve.gerer | scolarite/proposer_reinscriptions, scolarite/reinscrire |
| `eleves.depart` Départs et exeats | Émettre un exeat, constater un départ, voir les absents de longue durée. | transfert.gerer | scolarite/emettre_transfert, scolarite/annuler_transfert, scolarite/transferts, scolarite/dossier_de_transfert, scolarite/dossier_de_fin_d_annee, scolarite/quitter, scolarite/partis_sans_exeat |
| `eleves.arrivee` Recevoir un élève transféré | Saisir le code de l'exeat : le dossier arrive, il reste à choisir la classe. | transfert.gerer | scolarite/recevoir_par_code, scolarite/recevoir_transfert, scolarite/recevoir_fin_d_annee, scolarite/transfert_recu |
| `eleves.doublons` Fiches en double | Deux fiches pour le même enfant : les fusionner, ou dire qu'elles sont différentes. | eleve.fusionner_local | scolarite/ecarter_doublon, scolarite/fusionner_eleves |
| `eleves.portail` Comptes des parents | Rattacher le compte d'un parent à son enfant, ou en créer un en secours. | compte_portail.gerer | portail/rattachements, portail/rattacher_compte, portail/detacher_compte, portail/creer_compte |

### Appel (`appel`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `appel.faire` Faire l'appel | La liste de la classe, tous présents : toucher seulement les absents et les retards. | absence.saisir_siennes, absence.saisir | assiduite/appel_du_jour, assiduite/faire_l_appel, assiduite/signaler_depart |
| `appel.suivi` Absences à suivre | Classes sans appel, élèves au-dessus du seuil, justificatifs à accepter. | absence.justifier, absence.justifier_hors_delai, absence.saisir | assiduite/classes_sans_appel, assiduite/eleves_au_dessus_du_seuil, assiduite/compteurs_eleve, assiduite/motifs_absence, assiduite/justifier |
| `appel.dispenses` Dispenses | Un élève dispensé d'une matière (sport…) pour une période. | dispense.gerer | assiduite/dispenses, assiduite/accorder_dispense, assiduite/retirer_dispense |
| `appel.enseignants` Absences des enseignants | Signaler l'absence d'un enseignant et la justifier. | absence_enseignant.gerer | assiduite/absences_des_enseignants, assiduite/signaler_absence_enseignant, assiduite/trancher_absence_enseignant |

### Notes (`notes`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `notes.saisir` Saisir des notes | Choisir l'évaluation (ou la créer en une ligne), puis taper les notes à la suite. | evaluation.gerer_siennes, evaluation.gerer_toutes | evaluation/evaluations, evaluation/creer_evaluation, evaluation/modifier_evaluation, evaluation/supprimer_evaluation, evaluation/feuille_de_notes, evaluation/saisir_notes |
| `notes.moyennes` Moyennes de la classe | Les moyennes provisoires, avant la clôture. | evaluation.gerer_siennes, evaluation.gerer_toutes, periode.cloturer | evaluation/moyennes_provisoires |
| `notes.cloturer` Clôturer la période | Ce qui manque encore, puis un bouton : les bulletins sont faits. | periode.cloturer, reouverture.ouvrir, reouverture.fermer | evaluation/preparer_cloture, evaluation/cloturer_periode, evaluation/rouvrir_periode, evaluation/reouvertures, evaluation/fermer_reouverture |
| `notes.bulletins` Bulletins | Lire, apprécier et imprimer les bulletins d'une classe. | bulletin.apprecier_siennes, bulletin.apprecier_toutes, distinction.accorder, periode.cloturer | evaluation/bulletins, evaluation/bulletin, evaluation/apprecier_bulletin, evaluation/apprecier_matiere, evaluation/accorder_distinction, evaluation/retirer_distinction |
| `notes.fin_d_annee` Décisions de fin d'année | Admis, redouble : la décision est proposée, on confirme ou on corrige. | decision.gerer | evaluation/preparer_decisions, evaluation/decider |
| `notes.examens_blancs` Examens blancs | Organiser une session, ses épreuves, publier les résultats. | examen_blanc.gerer, examen_blanc.noter_siennes | examens/sessions, examens/creer_session, examens/retirer_session, examens/ajouter_epreuve, examens/retirer_epreuve, examens/lancer_session, examens/publier_session, examens/rouvrir_session, examens/resultats |
| `notes.examens_nationaux` Résultats des examens nationaux | Recopier les résultats officiels reçus (l'examen lui-même n'est pas de l'école). | examen_national.saisir | examens/candidats, examens/releves, examens/enregistrer_releves, examens/corriger_releve, examens/retirer_releve |

### Argent (`argent`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `argent.encaisser` Encaisser | Chercher l'élève, voir ce qu'il doit, taper le montant : la répartition est proposée, le reçu sort. | paiement.encaisser | finances/compte, finances/repartition_proposee, finances/encaisser, finances/recu, finances/imprimer_recu, finances/modes_acceptes |
| `argent.caisse` Ma caisse | Les encaissements du jour, une annulation motivée, l'arrêté du soir. | paiement.encaisser, caisse.arreter, paiement.annuler | finances/caisse_du_jour, finances/paiements, finances/annuler_paiement, finances/arreter_caisse |
| `argent.arretes` Arrêtés à valider | Les arrêtés de caisse remis, à valider (écart commenté s'il y en a un). | caisse.valider | finances/arretes, finances/valider_arrete |
| `argent.impayes` Impayés | Qui est en retard, de combien, et ce qui s'applique ; une dérogation si besoin. | impaye.consulter, impaye.deroger | finances/impayes, finances/derogations, finances/accorder_derogation, finances/retirer_derogation, finances/delivrance_autorisee |
| `argent.frais_eleve` Frais d'un élève | Ajouter ou annuler un frais, ajuster l'échéancier, accorder une réduction. | frais.gerer, reduction.accorder | finances/souscrire, finances/annuler_frais, finances/poser_echeancier_eleve, finances/accorder_reduction, finances/annuler_reduction, finances/fratries, finances/frais_manquants, finances/rattraper_frais |

### Conduite (`conduite`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `conduite.incidents` Incidents | Signaler ce qui s'est passé, qui était là ; prévenir le tuteur. | incident.signaler, discipline.consulter, discipline.consulter_siennes | discipline/incidents, discipline/signaler_incident, discipline/impliquer, discipline/retirer_implication, discipline/classer_incident, discipline/informer_tuteur |
| `conduite.sanctions` Sanctions | Prononcer ou annuler une sanction ; les élèves qui atteignent un seuil. | sanction.prononcer_mineure_siennes, sanction.prononcer_mineure, sanction.prononcer_majeure, sanction.prononcer_exclusion_definitive, sanction.annuler | discipline/sanctions, discipline/prononcer_sanction, discipline/annuler_sanction, discipline/alertes |
| `conduite.conseils` Conseils de discipline | Convoquer, tenir le conseil, noter sa décision. | conseil_discipline.gerer | discipline/conseils, discipline/tenir_conseil |
| `conduite.notes` Notes de conduite | La note de conduite de chaque élève de la classe, proposée d'après les sanctions. | note_conduite.saisir, note_conduite.saisir_siennes | discipline/feuille_de_conduite, discipline/saisir_conduite |

### Emploi du temps (`emploi_du_temps`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `edt.voir` Voir l'emploi du temps | La semaine d'une classe, d'un enseignant ou d'une salle ; le jour avec ses changements. | emploi_du_temps.consulter, emploi_du_temps.consulter_siennes, emploi_du_temps.gerer | emploi_du_temps/semaine, emploi_du_temps/jour, emploi_du_temps/version_a_la_date, emploi_du_temps/seances_faites |
| `edt.changements` Changements du jour | Annuler, déplacer ou faire remplacer une séance ; un remplaçant est proposé. | seance.modifier | emploi_du_temps/a_decider, emploi_du_temps/modifier_seance, emploi_du_temps/retirer_modification |
| `edt.construire` Construire l'emploi du temps | Les horaires, puis une version : générée, retouchée à la main, publiée. | emploi_du_temps.gerer | emploi_du_temps/grilles, emploi_du_temps/creer_grille, emploi_du_temps/ajouter_creneaux, emploi_du_temps/retirer_creneau, emploi_du_temps/reconduire_grilles, emploi_du_temps/versions, emploi_du_temps/creer_version, emploi_du_temps/generer, emploi_du_temps/placer_seance, emploi_du_temps/deplacer_seance, emploi_du_temps/retirer_seance, emploi_du_temps/verrouiller_seance, emploi_du_temps/conflits, emploi_du_temps/consulter_enseignants, emploi_du_temps/avis, emploi_du_temps/traiter_avis, emploi_du_temps/publier_version, emploi_du_temps/retirer_version |
| `edt.disponibilites` Indisponibilités | Dire quand on ne peut pas enseigner ; donner son avis sur une version. | disponibilite.declarer_siennes, disponibilite.gerer | emploi_du_temps/indisponibilites, emploi_du_temps/declarer_indisponibilite, emploi_du_temps/retirer_indisponibilite, emploi_du_temps/donner_avis |

### Messages (`messages`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `messages.boite` Ma boîte | Les messages reçus, du plus récent au plus ancien. | tout le monde | messages/boite, messages/lire |
| `messages.ecrire` Écrire aux parents | Choisir à qui (un tuteur, une classe), écrire ou prendre un modèle, voir l'aperçu, envoyer. | message.envoyer, message.envoyer_siennes | messages/ecrire, messages/apercu, messages/modeles, messages/propositions, messages/ecrits, messages/annuler |
| `messages.demandes` Demandes des parents | Les demandes reçues du portail : la prendre, répondre. | demande_portail.traiter | portail/demandes_recues, portail/prendre_en_charge, portail/traiter_demande |
| `messages.suivi` Suivi des envois | Ce qui est parti, ce qui a échoué, le crédit restant. | communication.consulter | messages/suivi_envois, messages/credits |

### Réglages (`reglages`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `reglages.annee` Année scolaire | Ouvrir l'année, ses périodes et ses règles, la démarrer, la clôturer. | annee.gerer, calendrier.gerer | annee/annees, annee/nom_propose, annee/ouvrir_annee, annee/parametrer_annee, annee/demarrer_annee, annee/cloturer_annee, annee/calendriers, annee/ouvrir_calendrier, annee/poser_periode, annee/supprimer_calendrier, evaluation/ponderer, evaluation/retirer_ponderation, assiduite/regler_assiduite |
| `reglages.jours` Jours sans cours | Fêtes, vacances, empêchements : l'appel n'est pas attendu ces jours-là. | jour_sans_cours.gerer | assiduite/declarer_jour_sans_cours, assiduite/modifier_jour_sans_cours, assiduite/retirer_jour_sans_cours |
| `reglages.classes` Classes et programme | Les classes de l'année, les matières et coefficients, qui enseigne quoi. | classe.gerer, programme.gerer | annee/classes, annee/creer_classe, annee/modifier_classe, annee/programme, annee/poser_programme, annee/modifier_programme, annee/retirer_programme, annee/programme_de_la_classe, annee/attribuer, annee/retirer_attribution |
| `reglages.ecole` L'école | Où elle est, ses cycles, ses salles. | ecole.situer, classe.gerer | etablissement/situer_ecole, etablissement/ajouter_cycles, etablissement/retirer_cycle, etablissement/salles, etablissement/creer_salle, etablissement/modifier_salle |
| `reglages.personnel` Personnel | Les enseignants et le personnel, leurs comptes et leurs rôles. | utilisateur.affecter, enseignant.gerer | acces/personnel, acces/creer_compte, acces/affecter, acces/retirer_affectation, etablissement/enseignants, etablissement/creer_enseignant, etablissement/modifier_enseignant, etablissement/retirer_enseignant |
| `reglages.droits` Droits particuliers | Donner ou retirer une permission à un rôle, créer une fonction propre à l'école. | permission.configurer | acces/ajuster_permission, acces/annuler_ajustement, acces/creer_fonction, acces/definir_permissions_fonction, acces/desactiver_fonction |
| `reglages.appareils` Postes et téléphones | Inscrire un poste ou un téléphone, en retirer un perdu. | appareil.gerer | acces/appareils, acces/inscrire_appareil, acces/nouvelle_cle_appareil, acces/revoquer_appareil |
| `reglages.frais` Frais et tarifs | Ce que l'école fait payer, combien, en combien de fois, les réductions, les modes de paiement, ce qui arrive en cas d'impayé. | finance.parametrer | finances/types_de_frais, finances/declarer_type_frais, finances/retirer_type_frais, finances/tarifs, finances/poser_tarif, finances/retirer_tarif, finances/proposer_echeancier, finances/poser_echeancier, finances/types_de_reduction, finances/declarer_type_reduction, finances/retirer_type_reduction, finances/accepter_modes, finances/politiques, finances/poser_politique, finances/retirer_politique |
| `reglages.discipline` Règles de conduite | Types de faute et de sanction (une liste est proposée), seuils d'alerte. | discipline.parametrer | discipline/types_de_faute, discipline/declarer_type_faute, discipline/types_de_sanction, discipline/declarer_type_sanction, discipline/retirer_type, discipline/adopter_types_proposes, discipline/seuils, discipline/poser_seuil, discipline/retirer_seuil, discipline/reglages, discipline/regler |
| `reglages.messages` Messages automatiques | Les canaux (SMS…), les modèles, quand prévenir les parents, les heures de silence. | communication.parametrer | messages/canaux, messages/regler_canal, messages/creer_modele, messages/modifier_modele, messages/regles, messages/regler_notification, messages/reconduire_regles, messages/silence, messages/regler_silence |
| `reglages.synchro` Synchronisation | Les désaccords avec le cloud, à trancher (rares). | conflit.consulter, conflit.resoudre | synchro/conflits, synchro/trancher_conflit |

## 4. La suite de la phase 9
- **P9b** : la lecture « Aujourd'hui » (les tâches du jour de chacun, d'après ses permissions)
  et un **assistant de rentrée** (les réglages à faire dans l'ordre, cochés quand ils sont
  faits), pour que personne n'ait à chercher dans Réglages.
- **P9c** : les contrats détaillés des écrans les plus fréquents (appel, notes, encaisser, fiche
  de l'élève) : les champs montrés, dans l'ordre, et les messages ; puis des maquettes.
