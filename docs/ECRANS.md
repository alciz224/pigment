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
| Comptable | 11 | Aujourd'hui (et la rentrée), Élèves (trouver, fiche), Argent, Messages, Réglages (frais) |
| Surveillant | 11 | Aujourd'hui, Élèves (trouver, fiche), Appel, Conduite, Emploi du temps, Messages |
| Secrétaire | 21 | Aujourd'hui, Élèves, Notes, Argent, Emploi du temps, Messages |
| Administrateur | 8 | Aujourd'hui, Élèves (trouver), Emploi du temps, Messages, Réglages |
| Censeur | 36 | tout sauf Argent |
| Directeur | 51 | tout |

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
relit. 51 écrans en tout, au lieu de 263 routes.

### Aujourd'hui (`aujourdhui`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `aujourdhui` Aujourd'hui | Ce qui attend la personne connectée ce jour, un bouton par tâche (§ 4.1). | tout le monde | moi, aujourdhui |
| `aujourdhui.rentree` Préparer l'année | Les réglages de la rentrée dans l'ordre, cochés quand ils sont faits ; un bouton mène à chacun (§ 4.7). | annee.gerer, classe.gerer, finance.parametrer, eleve.gerer | rentree |

### Élèves (`eleves`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `eleves.trouver` Trouver un élève | Une seule case de recherche (nom ou matricule), puis la fiche. | eleve.gerer, repartition.gerer, paiement.encaisser, impaye.consulter, absence.justifier, discipline.consulter, transfert.gerer | scolarite/rechercher_eleves, scolarite/inscriptions, scolarite/effectifs |
| `eleves.fiche` Fiche de l'élève | Identité, tuteurs et contacts sur une page ; le reste (notes, absences, compte) en liens (§ 5.4). | eleve.gerer, repartition.gerer, paiement.encaisser, impaye.consulter, absence.justifier, discipline.consulter, transfert.gerer | fiche_eleve, eleves/contact, scolarite/modifier_eleve, scolarite/tuteurs, scolarite/tutelles, scolarite/creer_tuteur, scolarite/modifier_tuteur, scolarite/rattacher_tuteur, scolarite/detacher_tuteur, scolarite/designer_contact_principal, scolarite/regler_acces_portail, messages/modifier_coordonnees |
| `eleves.inscrire` Inscrire un élève | Nom, prénom, date de naissance, classe, un tuteur : le reste est proposé. | eleve.gerer | scolarite/inscrire, scolarite/rechercher_doublons |
| `eleves.importer` Importer une liste | Un fichier de la classe, contrôlé ligne par ligne avant d'être enregistré. | eleve.gerer | scolarite/controler_import, scolarite/importer_eleves |
| `eleves.classes` Répartir dans les classes | Placer les inscrits (une proposition est faite), changer un élève de classe. | repartition.gerer | scolarite/proposer_repartition, scolarite/placer, scolarite/placer_plusieurs, scolarite/retirer_de_la_classe, scolarite/changer_de_classe |
| `eleves.reinscrire` Réinscriptions | Les élèves de l'an passé, au niveau décidé, à cocher. | eleve.gerer | scolarite/proposer_reinscriptions, scolarite/reinscrire, reinscrire, reinscrire/apercu, reinscrire/confirmer, reinscrire/annuler |
| `eleves.depart` Départs et exeats | Émettre un exeat, constater un départ, voir les absents de longue durée (§ 5.49). | transfert.gerer, eleve.gerer | departs, departs/chercher, departs/preparer, departs/partir, departs/voir, departs/annuler, departs/exeat, departs/dossier, scolarite/emettre_transfert, scolarite/annuler_transfert, scolarite/transferts, scolarite/dossier_de_transfert, scolarite/dossier_de_fin_d_annee, scolarite/quitter, scolarite/partis_sans_exeat |
| `eleves.arrivee` Recevoir un élève transféré | Le fichier ou le code de l'exeat : l'élève arrive avec son dossier ; sa classe vient à la répartition (§ 5.50). | transfert.gerer | arrivees, arrivees/preparer, arrivees/par_code, arrivees/recevoir, arrivees/voir, arrivees/retirer, arrivees/vu, arrivees/reprendre, eleves/contact, scolarite/recevoir_par_code, scolarite/recevoir_transfert, scolarite/recevoir_fin_d_annee, scolarite/transfert_recu |
| `eleves.doublons` Fiches en double | Deux fiches pour le même enfant : les réunir, ou dire que ce sont deux enfants (§ 5.51). | eleve.fusionner_local | doublons, doublons/comparer, doublons/reunir, doublons/separer, trouver_eleves, scolarite/ecarter_doublon, scolarite/fusionner_eleves |
| `eleves.portail` Comptes des parents | Rattacher le compte d'un parent à son enfant, ou en créer un en secours. | compte_portail.gerer | comptes_parents, comptes_parents/relier, comptes_parents/personnel, comptes_parents/ouvrir, comptes_parents/nouveau_code, comptes_parents/detacher, comptes_parents/classer, comptes_parents/montrer, portail/rattachements, portail/rattacher_compte, portail/detacher_compte, portail/creer_compte |

### Appel (`appel`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `appel.faire` Faire l'appel | La liste de la classe, tous présents : toucher seulement les absents et les retards (§ 5.1). | absence.saisir_siennes, absence.saisir | mes_cours, feuille_d_appel, assiduite/appel_du_jour, assiduite/faire_l_appel, assiduite/signaler_depart |
| `appel.suivi` Absences à suivre | Classes sans appel, élèves au-dessus du seuil, justificatifs à accepter. | absence.justifier, absence.justifier_hors_delai, absence.saisir | assiduite/classes_sans_appel, assiduite/eleves_au_dessus_du_seuil, assiduite/compteurs_eleve, assiduite/motifs_absence, assiduite/justifier |
| `appel.dispenses` Dispenses | Dispenser un élève d'une matière (sport…) pour une période, et revoir ses notes. | dispense.gerer | dispenses, dispenses/chercher, dispenses/accorder, dispenses/modifier, dispenses/retirer, dispenses/noter, assiduite/dispenses, assiduite/accorder_dispense, assiduite/retirer_dispense |
| `appel.enseignants` Absences des enseignants | Signaler l'absence ou le retard d'un enseignant, examiner le motif ; chacun voit les siennes. | absence_enseignant.gerer, absence.saisir_siennes | absences_enseignants, absences_enseignants/signaler, absences_enseignants/trancher, absences_enseignants/retirer, assiduite/absences_des_enseignants, assiduite/signaler_absence_enseignant, assiduite/trancher_absence_enseignant |

### Notes (`notes`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `notes.saisir` Saisir des notes | Choisir l'évaluation (ou la créer en une ligne), puis taper les notes à la suite (§ 5.2). | evaluation.gerer_siennes, evaluation.gerer_toutes | mes_cours, evaluation/evaluations, evaluation/creer_evaluation, evaluation/modifier_evaluation, evaluation/supprimer_evaluation, evaluation/feuille_de_notes, evaluation/saisir_notes |
| `notes.moyennes` Moyennes de la classe | Les moyennes d'une classe pour une période, et les notes qui manquent encore. | evaluation.gerer_siennes, evaluation.gerer_toutes, periode.cloturer | moyennes, evaluation/moyennes_provisoires |
| `notes.cloturer` Clôturer la période | Ce qui manque encore, puis un bouton : les bulletins sont faits. | periode.cloturer, reouverture.ouvrir, reouverture.fermer | cloture, cloture/cloturer, cloture/rouvrir, cloture/terminer, evaluation/preparer_cloture, evaluation/cloturer_periode, evaluation/rouvrir_periode, evaluation/reouvertures, evaluation/fermer_reouverture |
| `notes.bulletins` Bulletins | Lire, apprécier et imprimer les bulletins d'une classe. | bulletin.apprecier_siennes, bulletin.apprecier_toutes, distinction.accorder, periode.cloturer | bulletins, bulletins/feuille, bulletins/feuilles, bulletins/apprecier, bulletins/phrases, bulletins/distinguer, evaluation/bulletins, evaluation/bulletin, evaluation/apprecier_bulletin, evaluation/apprecier_matiere, evaluation/accorder_distinction, evaluation/retirer_distinction |
| `notes.fin_d_annee` Décisions de fin d'année | Admis, redouble : la décision est proposée, on confirme ou on corrige. | decision.gerer | evaluation/preparer_decisions, evaluation/decider, fin_annee, fin_annee/confirmer, fin_annee/choisir |
| `notes.examens_blancs` Examens blancs | Organiser une session, ses épreuves, publier les résultats. | examen_blanc.gerer, examen_blanc.noter_siennes | examens_blancs, examens_blancs/creer, examens_blancs/modifier, examens_blancs/retirer, examens_blancs/epreuve, examens_blancs/completer, examens_blancs/retirer_epreuve, examens_blancs/avancer, examens_blancs/liste, examens/sessions, examens/creer_session, examens/retirer_session, examens/ajouter_epreuve, examens/retirer_epreuve, examens/lancer_session, examens/annuler_lancement, examens/publier_session, examens/rouvrir_session, examens/resultats |
| `notes.examens_nationaux` Résultats des examens nationaux | Recopier les résultats officiels reçus (l'examen lui-même n'est pas de l'école). | examen_national.saisir | examens_nationaux, examens_nationaux/apercu, examens_nationaux/confirmer, examens_nationaux/releve, examens_nationaux/enregistrer, examens_nationaux/defaire, examens_nationaux/liste, examens/candidats, examens/releves, examens/enregistrer_releves, examens/corriger_releve, examens/retirer_releve |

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
| `conduite.notes` Notes de conduite | La note de conduite de chaque élève de la classe, avec ses incidents en rappel. | note_conduite.saisir, note_conduite.saisir_siennes | conduite, conduite/enregistrer, conduite/activer, discipline/feuille_de_conduite, discipline/saisir_conduite |

### Emploi du temps (`emploi_du_temps`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `edt.voir` Voir l'emploi du temps | La semaine d'une classe, d'un enseignant ou d'une salle, avec ses changements ; donner son avis sur une semaine proposée. | emploi_du_temps.consulter, emploi_du_temps.consulter_siennes, emploi_du_temps.gerer | edt, emploi_du_temps/semaine, emploi_du_temps/jour, emploi_du_temps/version_a_la_date, emploi_du_temps/seances_faites, emploi_du_temps/donner_avis |
| `edt.changements` Changements du jour | Annuler, déplacer ou faire remplacer une séance ; un remplaçant est proposé. | seance.modifier | changements, changements/options, changements/changer, changements/retirer, emploi_du_temps/a_decider, emploi_du_temps/modifier_seance, emploi_du_temps/retirer_modification |
| `edt.construire` Construire l'emploi du temps | Les horaires, qui enseigne, puis une semaine type : générée, retouchée, montrée aux enseignants, publiée. | emploi_du_temps.gerer | construire, construire/agir, emploi_du_temps/grilles, emploi_du_temps/creer_grille, emploi_du_temps/changer_cibles, emploi_du_temps/retirer_grille, emploi_du_temps/ajouter_creneaux, emploi_du_temps/retirer_creneau, emploi_du_temps/reconduire_grilles, emploi_du_temps/versions, emploi_du_temps/creer_version, emploi_du_temps/modifier_version, emploi_du_temps/generer, emploi_du_temps/placer_seance, emploi_du_temps/deplacer_seance, emploi_du_temps/retirer_seance, emploi_du_temps/verrouiller_seance, emploi_du_temps/conflits, emploi_du_temps/consulter_enseignants, emploi_du_temps/avis, emploi_du_temps/traiter_avis, emploi_du_temps/publier_version, emploi_du_temps/retirer_version |
| `edt.disponibilites` Indisponibilités | Dire quand on ne peut pas enseigner ; la direction règle les cours gênés. | disponibilite.declarer_siennes, disponibilite.gerer | indisponibilites, indisponibilites/declarer, indisponibilites/retirer, emploi_du_temps/indisponibilites, emploi_du_temps/declarer_indisponibilite, emploi_du_temps/retirer_indisponibilite |

### Messages (`messages`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `messages.boite` Ma boîte | Les messages reçus, du plus récent au plus ancien. | tout le monde | ma_boite, ma_boite/ouvrir, messages/boite, messages/lire |
| `messages.ecrire` Écrire aux parents | Choisir à qui (un tuteur, une classe), écrire ou prendre un modèle, voir l'aperçu, envoyer. | message.envoyer, message.envoyer_siennes | messages/ecrire, messages/apercu, messages/modeles, messages/propositions, messages/ecrits, messages/annuler |
| `messages.demandes` Demandes des parents | Les demandes reçues du portail : la prendre, répondre. | demande_portail.traiter | demandes, demandes/prendre, demandes/repondre, portail/demandes_recues, portail/prendre_en_charge, portail/traiter_demande |
| `messages.suivi` Suivi des envois | Ce qui est parti, ce qui a échoué, le crédit restant. | communication.consulter | suivi_envois, suivi_envois/detail, suivi_envois/annuler, messages/suivi_envois, messages/credits |

### Réglages (`reglages`)

| Écran | Ce qu'on y fait | Pour qui (une permission suffit) | Routes |
|---|---|---|---|
| `reglages.annee` Années scolaires | Ouvrir l'année, ses périodes et ses règles, la démarrer, la clôturer. | annee.gerer, calendrier.gerer | annees, annees/ouvrir, annees/annuler, annees/dates, annees/appel, annees/demarrer, annees/cloturer, annees/calendrier, annees/retirer_calendrier, annee/annees, annee/nom_propose, annee/ouvrir_annee, annee/parametrer_annee, annee/demarrer_annee, annee/cloturer_annee, annee/calendriers, annee/ouvrir_calendrier, annee/poser_periode, annee/supprimer_calendrier, evaluation/ponderer, evaluation/retirer_ponderation, assiduite/regler_assiduite |
| `reglages.jours` Jours sans cours | Fêtes, vacances, empêchements : l'appel n'est pas attendu ces jours-là. | jour_sans_cours.gerer | jours, jours/declarer, jours/ajouter, jours/modifier, jours/retirer, assiduite/declarer_jour_sans_cours, assiduite/modifier_jour_sans_cours, assiduite/retirer_jour_sans_cours |
| `reglages.classes` Classes et programme | Les classes de l'année, leur salle et leur titulaire, les matières et leurs coefficients. | classe.gerer, programme.gerer | classes, classes/ouvrir, classes/reprendre, classes/modifier, classes/retirer, classes/programme, annee/classes, annee/creer_classe, annee/modifier_classe, annee/programme, annee/poser_programme, annee/modifier_programme, annee/retirer_programme, annee/programme_de_la_classe, annee/attribuer, annee/confier_classe, annee/organiser_par_matiere, annee/retirer_attribution |
| `reglages.ecole` L'école | Son nom, où elle est, ses cycles, ses salles. | ecole.situer, classe.gerer | ecole, ecole/corriger, ecole/situer, ecole/ajouter_cycle, ecole/retirer_cycle, ecole/ajouter_salles, ecole/modifier_salle, ecole/retirer_salle, etablissement/situer_ecole, etablissement/ajouter_cycles, etablissement/retirer_cycle, etablissement/salles, etablissement/creer_salle, etablissement/modifier_salle |
| `reglages.personnel` Personnel | Les enseignants et le personnel, leurs comptes et leurs rôles. | utilisateur.affecter, enseignant.gerer | personnel, personnel/ajouter, personnel/corriger, personnel/roles, personnel/ouvrir_compte, personnel/code, personnel/partir, personnel/revenir, acces/personnel, acces/creer_compte, acces/affecter, acces/retirer_affectation, etablissement/enseignants, etablissement/creer_enseignant, etablissement/modifier_enseignant, etablissement/retirer_enseignant |
| `reglages.droits` Droits particuliers | Donner ou retirer une permission à un rôle, créer une fonction propre à l'école. | permission.configurer | droits, droits/regler, droits/habituel, droits/creer, droits/renommer, droits/retirer, acces/ajuster_permission, acces/annuler_ajustement, acces/creer_fonction, acces/definir_permissions_fonction, acces/desactiver_fonction |
| `reglages.appareils` Postes et téléphones | Inscrire un poste ou un téléphone, en retirer un perdu ; les notes saisies sur un téléphone à trancher (rares). | appareil.gerer, conflit.consulter, conflit.resoudre | appareils, appareils/inscrire, appareils/code, appareils/renommer, appareils/retirer, appareils/trancher, acces/appareils, acces/inscrire_appareil, acces/nouvelle_cle_appareil, acces/revoquer_appareil |
| `reglages.frais` Frais et tarifs | Ce que l'école fait payer, combien, en combien de fois, les réductions, les modes de paiement, ce qui arrive en cas d'impayé. | finance.parametrer | tarifs, tarifs/frais, tarifs/activer, tarifs/dates, tarifs/poser, tarifs/changer, tarifs/retirer, tarifs/rattraper, tarifs/reduction, tarifs/retirer_reduction, tarifs/modes, tarifs/regle, tarifs/changer_regle, tarifs/retirer_regle, finances/types_de_frais, finances/declarer_type_frais, finances/retirer_type_frais, finances/tarifs, finances/poser_tarif, finances/retirer_tarif, finances/proposer_echeancier, finances/poser_echeancier, finances/types_de_reduction, finances/declarer_type_reduction, finances/retirer_type_reduction, finances/accepter_modes, finances/politiques, finances/poser_politique, finances/retirer_politique |
| `reglages.discipline` Règles de conduite | Les fautes qu'on note, les sanctions possibles, quand prévenir la direction, la note de conduite. | discipline.parametrer | regles_conduite, regles_conduite/faute, regles_conduite/activer_faute, regles_conduite/sanction, regles_conduite/activer_sanction, regles_conduite/prendre, regles_conduite/alerte, regles_conduite/changer_alerte, regles_conduite/retirer_alerte, regles_conduite/note, discipline/types_de_faute, discipline/declarer_type_faute, discipline/types_de_sanction, discipline/declarer_type_sanction, discipline/retirer_type, discipline/adopter_types_proposes, discipline/seuils, discipline/poser_seuil, discipline/retirer_seuil, discipline/reglages, discipline/regler |
| `reglages.messages` Messages automatiques | Quand prévenir les familles et avec quel texte ; les SMS, les heures calmes, les textes prêts. | communication.parametrer | messages_automatiques, messages_automatiques/commencer, messages_automatiques/activer, messages_automatiques/regler, messages_automatiques/apercu, messages_automatiques/canal, messages_automatiques/heures, messages_automatiques/texte, messages_automatiques/activer_texte, messages/canaux, messages/regler_canal, messages/creer_modele, messages/modifier_modele, messages/regles, messages/regler_notification, messages/reconduire_regles, messages/silence, messages/regler_silence |
| `reglages.synchro` Synchronisation | L'échange avec le cloud : où il en est, le lancer, relier l'école ; les désaccords (rares). | appareil.gerer, conflit.consulter, conflit.resoudre | synchro, synchro/lancer, synchro/relier, synchro/trancher, synchro/conflits, synchro/trancher_conflit |

## 4. Les composants : ce que chacun montre (P9b, D-057) **[AMÉLIORATION]**

Sept composants servent à tous les écrans. Pour chacun : ce qu'il montre, **dans cet ordre**,
d'où vient chaque champ, et ses trois états (vide, erreur, hors ligne). Le moteur rédige les
phrases et les montants : l'application les montre tels quels, sans rien calculer.

**Règles communes.**
- Jamais d'identifiant technique à l'écran (UUID, `ecole_id`, code d'écran, code d'erreur).
  Les identifiants servent aux boutons, pas aux yeux.
- Une date se montre `12/10/2026`, comme dans les phrases du moteur ; « aujourd'hui » et
  « hier » en tête de liste.
- Un montant se montre `900 000 GNF` (espaces insécables, jamais de virgule ni de décimales) :
  `coeur::accueil::gnf` est la règle, testée.
- Un nombre de 0 ne se montre pas : la carte, la ligne ou le badge disparaît.
- **Vide** : une seule phrase calme, pas d'image ni de bouton inutile.
- **Erreur** : le `message` du refus, tel quel (§ 4.6).
- **Hors ligne** (le poste ne joint plus le serveur de l'école) : la dernière lecture reste
  affichée, grisée, avec « Pas de liaison avec le serveur de l'école depuis 10 h 42. » ; les
  boutons qui écrivent sont désactivés, sauf au téléphone où les gestes attendent (Y3, D-026).

### 4.1 Carte de tâche (`aujourdhui`, route `/bureau/aujourdhui`)
L'écran d'accueil : « Bonjour Fanta », la date, l'année, puis les cartes. **Une carte n'existe
que s'il y a quelque chose à faire, et seulement pour qui a le droit de le faire.**

| Ordre | Champ | Montré | Source |
|---|---|---|---|
| 1 | `titre` | en gras, une ligne | « Faire l'appel » |
| 2 | `nombre` | gros chiffre à droite du titre | toujours ≥ 1 |
| 3 | `phrase` | une ligne sous le titre, telle quelle | « Appel à faire : CM2 A. » |
| 4 | `montant` | s'il existe, sous la phrase (déjà dans la phrase, en GNF) | entier GNF |
| — | `importance` | `importante` : bord coloré, en haut ; `normale` : neutre | |
| — | `ecran` | toute la carte est le bouton : ouvre cet écran | code du catalogue |
| — | `code` | jamais montré (icône, tests) | |

Les importantes passent d'abord ; sinon l'ordre du moteur. Aucune carte : la phrase `rien`
(« Rien ne vous attend aujourd'hui. »). Au plus une dizaine de cartes : on ne fait pas défiler.

| Carte (`code`) | Pour qui (permission) | Compte | Écran | Importance |
|---|---|---|---|---|
| `rentree` | `annee.gerer` | étapes que la personne peut faire maintenant ; l'année démarrée, sans les facultatives (§ 4.7) | `aujourdhui.rentree` | importante si l'année n'a pas démarré et que celle d'avant est finie |
| `edt_absents` | `seance.modifier` | cours du jour dont l'enseignant est absent, sans décision (D105) | `edt.changements` | importante |
| `edt_genes` | `disponibilite.gerer` | cours prévus à une heure où l'enseignant ne peut pas venir (D144) | `edt.disponibilites` | importante |
| `appel` | `absence.saisir_siennes` seul (enseignant) | ses classes sans appel aujourd'hui | `appel.faire` | importante |
| `classes_sans_appel` | `absence.saisir` ou `absence.justifier` | classes sans appel (information, D-030) | `appel.suivi` | normale |
| `notes` | `evaluation.gerer_siennes` | ses évaluations passées, période ouverte, où un élève présent n'a pas de note | `notes.saisir` | importante |
| `periode` | `periode.cloturer` | périodes finies et pas clôturées | `notes.cloturer` | importante |
| `reouvertures` | `reouverture.fermer` | classes rouvertes, réouverture pas terminée (D46) | `notes.cloturer` | importante |
| `caisse` | `caisse.arreter` | ses reçus valides pas encore arrêtés, avec leur total | `argent.caisse` | normale |
| `arretes` | `caisse.valider` | arrêtés de caisse en brouillon | `argent.arretes` | importante |
| `impayes` | `impaye.consulter` | élèves en retard (la liste des impayés, D-054), avec le total | `argent.impayes` | normale |
| `demandes` | `demande_portail.traiter` | demandes des parents sans réponse définitive | `messages.demandes` | importante |
| `incidents` | `discipline.consulter` | incidents encore « signalés » | `conduite.incidents` | normale |
| `synchro` | `appareil.gerer`, `conflit.consulter` ou `conflit.resoudre` | rien n'est parti au cloud depuis 3 jours, ou le cloud refuse la clé (école reliée seulement) | `reglages.synchro` | importante |
| `saisies` | `conflit.consulter` ou `conflit.resoudre` | saisies de téléphone dont une note a changé entre-temps ici | `reglages.appareils` | normale |
| `conflits` | `conflit.consulter` ou `conflit.resoudre` | désaccords de synchronisation à trancher | `reglages.synchro` | normale |
| `credit` | `communication.consulter` | envois qui attendent, crédit épuisé (D130) | `messages.suivi` | importante |
| `messages` | tout le personnel | ses messages non lus | `messages.boite` | normale |

### 4.2 Ligne d'élève (Trouver, listes de classe, impayés, appel)
1. **Nom Prénom** (le nom en capitales), puis le matricule en petit et gris.
2. La classe (« CM2 A ») ; « sans classe » en orange s'il n'est pas placé.
3. À droite, **un seul** signe utile à l'écran courant : le montant restant (Impayés), le
   statut d'appel (Appel), l'année de la dernière inscription (Trouver).
- Toute la ligne ouvre la fiche (`eleves.fiche`). Deux homonymes : le suffixe (« Bah Aïssatou
  (2) ») et la date de naissance départagent.
- Vide : « Aucun élève ne correspond. » ; pour une recherche, « Essayez le nom seul. ».
- Sources : `EleveTrouve` (`/bureau/scolarite/rechercher_eleves`), `Impaye`
  (`/bureau/finances/impayes`), la feuille d'appel.

### 4.3 En-tête de la fiche élève
1. **Nom Prénom**, sexe et âge (« fille, 11 ans »), matricule.
2. Classe et année ; statut s'il n'est pas « inscrit » (« parti le 3 février », « transféré »).
3. Trois pastilles, chacune un bouton, montrées seulement si elles ne sont pas à zéro :
   absences non justifiées, reste à payer (GNF), incidents de l'année.
4. Le tuteur principal et son téléphone (bouton « Appeler » au téléphone).
- Puis des onglets courts : Scolarité, Notes, Argent, Conduite, Documents. Un onglet sans
  permission n'est pas montré (comme les écrans, D-056).

### 4.4 Liste à saisir (appel, notes)
Une ligne par élève, dans l'ordre de la classe ; **la valeur la plus fréquente est déjà mise**
(présent, ou rien pour une note), on ne touche que les exceptions.
- Appel : Présent (par défaut) / Absent / Retard, un seul toucher par élève.
- Notes : un champ chiffré ; « Abs. » et « Disp. » à côté ; la note hors bornes est refusée
  sur la ligne, pas pour toute la feuille.
- En bas, un seul bouton : « Enregistrer (3 changements) ». Après l'envoi, les lignes refusées
  restent en rouge avec leur phrase ; les autres sont enregistrées (le moteur rend les refus
  ligne à ligne, `refus`).
- Vide : « Aucun élève dans cette classe aujourd'hui. »
- Modifiée entre-temps (409, verrou par version) : « Quelqu'un a changé cette feuille.
  Rechargez-la : vos changements restent affichés. »

### 4.5 Montant
- Toujours `gnf(montant)` ; un montant dû en noir, un reste à payer en orange, un trop-perçu en
  vert ; jamais de rouge pour de l'argent (pas d'alarme).
- Une saisie de montant n'accepte que des chiffres et met les espaces seule ; « 0 » refusé.

### 4.6 Message de refus
- Le moteur répond `{code, message}` ; **on montre `message` seul**, sous le bouton qui l'a
  provoqué, en phrase française (« Cette période est clôturée. »).
- 401 : retour à l'écran de connexion (« Votre session a pris fin. »). 403 : « Vous n'avez pas
  ce droit. » (le menu ne devrait pas l'avoir proposé). 409/422 : le `message`.
- Pas de fenêtre surgissante pour un refus : la phrase reste visible jusqu'au changement suivant.

### 4.7 Étape d'assistant (`aujourdhui.rentree`, route `/bureau/rentree`)
Des étapes dans l'ordre, rangées par chapitres ; la page dit « 9 étapes faites sur 16 » et propose **un seul** bouton,
« Continuer », qui ouvre l'étape `suivante` (D-107 ; § 5.47).

| Ordre | Champ | Montré |
|---|---|---|
| 1 | `etat` | une coche verte (faite), un cercle vide (à faire), un sablier (en attente) ; un point bleu pour la suivante |
| 2 | `titre` | « Créer les classes » |
| 3 | `detail` | une ligne grise : ce qui est déjà là, ce qui manque, ou ce qui vient avant (« Après les périodes. ») |
| 4 | `facultative`, `autre_compte` | une pastille : « Facultatif », ou « Autre compte » si la personne n'a pas le droit |
| — | `ecran`, `annee`, `rubrique` | toucher l'étape ouvre cet écran, sur cette année et cette rubrique, si `ouvrable` |

L'assistant ne fait rien lui-même : il **lit** ce qui existe et se coche seul. Une école peut sauter une étape (on n'est pas
strict) : rien n'est bloqué par l'assistant.

## 5. Les quatre écrans de tous les jours (P9c, D-058) **[AMÉLIORATION]**

Chaque écran s'ouvre sur **une** lecture qui donne tout ce qu'il montre, valeurs par défaut
choisies. Les maquettes ci-dessous sont des schémas en texte (ce qui est montré et où), pas un
dessin : couleurs et polices viendront avec l'application.

### 5.1 Faire l'appel (`appel.faire`) — 3 touchers pour une classe sans absent

**Entrée.** `/bureau/classes_a_appeler` (D-060) : pour l'enseignant ses classes, pour la
direction et la vie scolaire toutes ; en mode par cours, une ligne par cours ; celles à faire en
tête. Une seule ligne → la feuille s'ouvre directement.

**Lecture.** `/bureau/feuille_d_appel {classe, date?, demi_journee?, attribution?}` :
`classe`, `moments` (onglets Matin / Après-midi, ou Journée ; chacun « Fait par … à 08:12 »
ou fermé avec sa raison), `demi_journee` (le premier moment ouvert pas encore fait),
`lignes` (une par élève présent à la date, **état `present` par défaut**), `resume`.

```
┌ CM2 A · lundi 02/11/2026 ─────────── [Matin ✓] [Après-midi] ┐
│ 32 élèves : 30 présents, 2 absents.                          │
│ BAH Aïssatou                  (Présent) Absent  Retard       │
│ CAMARA Aïssatou                Présent (Absent) Retard       │
│ DIALLO Mamadou (2)            (Présent) Absent  Retard       │
│ KEITA Fanta                    — exclu ce jour —             │
│                                     [ Enregistrer l'appel ]  │
└──────────────────────────────────────────────────────────────┘
```
- Un toucher change l'état ; « Retard » demande les minutes (5, 10, 15, autre).
- **Enregistrer** envoie `faire_l_appel` : l'`envoi` de la feuille (D-060) et les seuls
  manquants, départs déjà signalés compris (renvoyés tels quels) ; la feuille se relit.
  Classe sans absent : on enregistre la liste telle quelle (« Tout le monde est là »).
- Ligne `exclu` : grisée, intouchable (D122). Ligne déjà justifiée : un petit « justifiée ».
- Fermé (repos, jour sans cours) : la phrase `resume` seule, pas de bouton.
- Refus courants : « Vous n'enseignez pas dans cette classe… », « Un appel plus récent de ce
  moment est déjà arrivé… » ; au téléphone hors ligne, l'appel part en geste (Y3).

### 5.2 Saisir des notes (`notes.saisir`)

**Entrée (B3, D-061).** `/bureau/cours_a_noter` : les cours de la personne (tous pour la
direction), regroupés par classe, « 1 évaluation attend ses notes » ou « À jour ». Puis
`/bureau/notes_du_cours` : la liste du cours, regroupée par période, le type en étiquette, avec « 18 notes
sur 32 », et la ligne de création pré-remplie (période, types pondérés, base, date acceptable
bornée à la période). La feuille
se lit par `/bureau/feuille_de_notes` (texte prêt, droits « justifié » et « dispensé » par
ligne).

**Créer.** Une ligne : type (Devoir par défaut), date (aujourd'hui), sur 20 (par défaut),
libellé facultatif → `creer_evaluation`, puis la feuille s'ouvre.

**Lecture.** `/bureau/evaluation/feuille_de_notes` : une ligne par élève inscrit le jour de
l'évaluation, ordre alphabétique, note et version.

```
┌ CM2 A · Mathématiques · Devoir du 30/10/2026 · sur 20 ───────┐
│ BAH Aïssatou                 [ 14,5 ]                         │
│ CAMARA Aïssatou              [  Abs ]                         │
│ DIALLO Mamadou (2)           [      ]   ← le curseur          │
│ 18 notes sur 32                     [ Enregistrer (3) ]       │
└──────────────────────────────────────────────────────────────┘
```
- Clavier : on tape la note, **Entrée** passe à l'élève suivant ; `a` = absent, `j` = absent
  justifié, `d` = dispensé (seulement avec une dispense, D54). Virgule ou point acceptés.
- `saisir_notes` rend les refus ligne à ligne : la ligne refusée reste en rouge avec sa phrase
  (« La note dépasse 20. »), les autres sont enregistrées.
- Période clôturée : la feuille se lit, sans champ ni bouton (« Période clôturée. »).
- **Sur le téléphone** (D-121, `docs/TELEPHONE.md`) : les mêmes cours, limités à ceux de la personne ; une case par élève et « Absent » ; l'évaluation se crée avec
  ses premières notes. Tout vient de `carnet.notes`, préparé par le moteur.

### 5.3 Encaisser (`argent.encaisser`) — chercher, taper, imprimer

Lectures toutes prêtes (B4, D-062) : `/bureau/caisse/chercher`, `/bureau/caisse/encaissement`
(compte, modes, payeur, répartition, refus d'une avance, `envoi`), `/bureau/caisse/recu`.

1. **Chercher** : la case unique (`rechercher_eleves`) ; chaque ligne montre la classe.
2. **Voir** : `/bureau/finances/compte {inscription}` — les frais en lignes (libellé, dû,
   versé, reste), puis le total « Reste à payer 450 000 GNF », l'impayé en orange.
3. **Taper le montant** : la répartition proposée (`repartition_proposee`, les échéances les
   plus anciennes d'abord) s'affiche sous le montant, modifiable ligne par ligne. Un frère ou
   une sœur s'ajoute au même reçu (« + un autre élève », D66).
4. **Mode** : Espèces par défaut (`modes_acceptes`) ; une référence seulement pour les autres.
   **Payeur** : le contact principal de la fiche, prérempli.
5. **Encaisser** → `encaisser`, puis le reçu (`recu`, `imprimer_recu`).

```
┌ Encaisser · CAMARA Aïssatou · CM2 A ─────────────────────────┐
│ Scolarité 1er trimestre     300 000   versé 150 000   reste 150 000 │
│ Frais d'inscription          50 000   versé  50 000   réglé         │
│ Reste à payer : 150 000 GNF                                    │
│ Montant  [ 100 000 ] GNF  → Scolarité 1er trimestre : 100 000  │
│ Mode (Espèces)   Payeur [ CAMARA Mariama ]                     │
│                                         [ Encaisser ]          │
└──────────────────────────────────────────────────────────────┘
```
- Un montant au-delà du reste est refusé avant l'envoi (pas d'avance, D161) : « Il ne reste
  que 150 000 GNF à payer. »
- Après l'envoi : le reçu à l'écran, un bouton « Imprimer », un bouton « Élève suivant ».

### 5.4 Fiche de l'élève (`eleves.fiche`)

**Lecture.** `/bureau/fiche_eleve {eleve, le?}` : `nom_affiche`, `identite` (« fille,
11 ans »), `matricule`, `annee`, `classe`, `situation` (vide si inscrit), `pastilles`
(absences non justifiées, reste à payer, incidents : chacune selon la permission, absente à
zéro, chacune ouvre son écran), `contact` (le contact principal, son lien, son téléphone),
`peut_modifier`, les versions.

```
┌ BAH Aïssatou · fille, 11 ans · 2026-0002 ────────────────────┐
│ CM2 A · 2026-2027                                             │
│ (1 absence non justifiée) (150 000 GNF à payer) (1 incident)  │
│ Contact : BAH Mariama, mère · 622 00 00 00   [Appeler]        │
│ [Scolarité] [Notes] [Argent] [Conduite]                       │
└──────────────────────────────────────────────────────────────┘
```
- Ouverte à qui peut chercher un élève (secrétariat, caisse, vie scolaire, direction) : le
  comptable voit l'argent, pas les absences ; le surveillant l'inverse.
- `peut_modifier` faux : pas de bouton « Modifier », pas de gestion des tuteurs.
- Un onglet n'est montré que si son écran est dans le menu de la personne (D-056).
- B6 (D-064) : « Liste des élèves » (`/bureau/liste_eleves`) : cartes de filtre, recherche,
  classe, pages, états ; une ligne ouvre la fiche.
- B5 (D-063) : `/bureau/trouver_eleves` puis la fiche complétée (naissance, parents, tous les
  tuteurs, années dans l'école) ; « Encaisser pour cet élève » ouvre la caisse sur son compte.

### 5.5 Inscrire un élève (`eleves.inscrire`, B7, D-065)
Trois cartes avec leur en-tête : l'élève (nom, prénom, « Déjà connu de l'école ? », sexe,
naissance), le niveau (niveau et son effectif, série, date d'entrée, redoublant ; **pas de
classe** : elle vient à la répartition, D96), le tuteur (lien, nom, prénom, téléphone) ; un
bouton « Inscrire » ; le compte rendu avec « Répartir dans les classes ».

### 5.6 Répartir dans les classes (`eleves.classes`, B8, D-066)
À gauche les niveaux (« 4 à placer ») ; à droite les classes du niveau, « Comment répartir »
(critères numérotés par priorité, effectif maximum), puis « La proposition » (une liste de
classe par élève) et « Confirmer la répartition ».

### 5.7 Ma caisse (`argent.caisse`, B9, D-067)
Quatre cartes (espèces attendues, autres modes, reçus, arrêté) ; à gauche les reçus du jour
(voir, annuler avec un motif) ; à droite l'arrêté du soir (espèces comptées, commentaire).

### 5.8 Arrêtés à valider (`argent.arretes`, B10, D-068)
Quatre cartes ; une carte par arrêté remis (attendues, comptées, écart, commentaire, à refaire) ;
« Valider l'arrêté » ; les derniers validés.

### 5.9 Impayés (`argent.impayes`, B11, D-069)
Cinq cartes de filtre ; recherche et classe ; une ligne par élève en retard (montant, depuis,
reste, pastilles, dérogations) ; Encaisser, Écrire au tuteur, Accorder une dérogation, Fiche ;
le choix de l'année montre les arriérés.

### 5.51 La première fois (hors du menu, D-117)
Sur l'ordinateur du serveur, l'application s'ouvre sur « Créer votre école ». Temps 1 : le nom, publique ou privée, l'enseignement, les cycles en
cartes à cocher. Temps 2 : prénom, nom, téléphone, mot de passe deux fois ; ou « Cette personne n'est pas là », puis le code en grand et « C'est
noté ». Revenir ne perd rien. L'école créée, la personne est déjà dans « Aujourd'hui ». L'application réinstallée ouvre la connexion, avec « Première
fois sur cet ordinateur : une personne de la direction se connecte d'abord ». Ailleurs, « Relier ce poste » demande l'adresse et le code court.

### 5.36 Postes et téléphones (`reglages.appareils`, B38, D-097)
S'il y en a, d'abord les notes à trancher : sur le téléphone, ici, deux boutons et une confirmation. « Ajouter un
poste ou un téléphone… » : la sorte et le nom ; puis l'adresse et le code en grand, avec l'image à scanner pour un
téléphone ; l'écran se relit seul et dit « est relié ». Pour un téléphone, deux étapes numérotées (installer
l'application, puis la relier : la même image) et quoi faire si la page ne s'ouvre pas (D-120). Cartes Tous, Postes, Téléphones, À relier, Retirés ;
recherche ; une ligne par appareil (qui, quand, état, numéro), qui s'ouvre : nouveau code, nom, retirer. En bas,
repliées, les saisies refusées des trente derniers jours.

### 5.35 Synchronisation (`reglages.synchro`, B37, D-096)
Un seul état, avec son icône (« Tout est à jour », « Le cloud n'est pas joignable »…), ce qui attend de partir, le
rythme, puis « Synchroniser maintenant » et « Changer la clé… ». Une école pas encore reliée ne voit que « Relier au
cloud… » (adresse et clé). En dessous, seulement s'il y en a, les désaccords : ici, au cloud, deux boutons.

### 5.34 Droits particuliers (`reglages.droits`, B36, D-095)
Une carte par rôle, puis « Fonctions de l'école » et « Créer une fonction… », puis les derniers changements.
La fiche d'un rôle : un pli par sujet (« Argent, 6 sur 9 »), les droits à cocher ; « Ajouté » ou « Retiré » quand l'école s'écarte de l'habitude,
un cadenas quand le pays l'a fixé. « Enregistrer » n'apparaît que s'il y a un changement.

### 5.33 Personnel (`reglages.personnel`, B35, D-094)
« Ajouter une personne… » ; les cartes Tous, Enseignants, Bureau, Sans compte, À activer, Partis ; la recherche
(nom, téléphone, matricule) ; puis une ligne par personne, qui s'ouvre sur place : ses rôles, un compte, un
nouveau code, corriger, noter son départ ou son retour. Seuls les gestes permis sont montrés, et l'écran dit
pourquoi quand ils ne le sont pas. Le code à remettre s'affiche en grand, une seule fois.
À la connexion : « J'ai un code : première connexion » (code, nouveau mot de passe deux fois).

### 5.32 L'école (`reglages.ecole`, B34, D-093)
Le nom et le lieu, à corriger sur place ; les quatre cycles, ceux de l'école cochés, avec classes et élèves de
l'année ; « Ajouter des salles… » ; puis les salles par sorte : qui s'en sert, places, ce qu'il faut savoir.
La corbeille dit d'abord pourquoi un cycle ou une salle ne se retire pas maintenant.

### 5.31 Jours sans cours (`reglages.jours`, B33, D-092)
L'année (s'il y en a plusieurs) et les jours de classe en moins ; le repos de la semaine, avec son lien ; ce qui
n'est pas encore noté, avec « Les voir et les ajouter » (cases et dates) ; « Déclarer un jour sans cours… ».
Puis Aujourd'hui, À venir, Passés (repliés) : nom, dates en toutes lettres, pour qui, et ce qu'il faut savoir.
Modifier et Retirer s'ouvrent sur place.

### 5.30 Classes et programme (`reglages.classes`, B32, D-091)
L'année (s'il y en a plusieurs), deux cartes : Classes et Programme. **Classes** : reprendre celles de l'année
d'avant, en ouvrir plusieurs, puis cycle par cycle et niveau par niveau : élèves, salle, titulaire,
matières sans enseignant ; Modifier et Retirer s'ouvrent sur place. **Programme** : un bouton par niveau
(« À remplir »), les séries au lycée, la feuille des matières. Quitter une feuille modifiée demande d'abord.

### 5.29 Années scolaires (`reglages.annee`, B31, D-090)
Une carte par année et une pour ouvrir la suivante. L'année choisie : une phrase, « Démarrer… » ou
« Clôturer… » (ce qui manque avec un bouton pour y aller, sinon ce que cela change) ; deux blocs, dates
et jours, appel et absences ; une fiche par cycle avec ses périodes. « Modifier » ouvre un seul
formulaire à la fois ; ce qui est figé est grisé et expliqué. En bas : annuler une ouverture.

### 5.28 Réinscriptions (`eleves.reinscrire`, B30, D-089)
Année (s'il y en a plusieurs), cartes (élèves, à réinscrire, réinscrits, puis s'il y en a : bloqués,
pas encore, quittent) ; recherche et classe ; une case par élève à réinscrire, avec « Passe en CM2 ».
La barre du bas compte les cochés ; « Réinscrire… » dit ce que cela fera. Les autres lignes s'ouvrent :
fiche, encaisser, impayés, annuler. Sans année suivante : la phrase et un bouton pour l'ouvrir.

### 5.27 Décisions de fin d'année (`notes.fin_d_annee`, B29, D-088)
Classe (ce qu'il lui reste à décider) et année ; « Confirmer les N propositions », avec ce que cela
fera ; cartes (élèves, à décider, admis, redoublent, en attente, à revoir) ; une ligne par élève :
rang, proposition en pointillé ou décision pleine, moyenne. Au clic : périodes, trois boutons, niveau,
série, observation. Avant la dernière clôture : la phrase et un bouton vers la clôture.

### 5.26 Bulletins (`notes.bulletins`, B28, D-087)
Classe (avec son cycle et son niveau) et période ; cartes (bulletins, à apprécier, distinctions, à
ne pas remettre) ; une ligne par élève ; « Phrases proposées » et « Imprimer ». Au clic, la feuille :
on y écrit, on accorde une distinction, on passe à l'élève suivant. Pas encore de bulletin : on dit
pourquoi, avec un bouton vers la clôture ou les moyennes.

### 5.25 Clôturer la période (`notes.cloturer`, B27, D-086)
La période et son état ; trois cartes (classes, à compléter, prêtes) ; une ligne par classe avec ce
qui manque et « Voir les moyennes ». « Clôturer… » ouvre une confirmation qui dit ce qui va se
passer. Ensuite : bulletins par classe, « Rouvrir » (motif), « Terminer et refaire les bulletins ».

### 5.24 Moyennes de la classe (`notes.moyennes`, B26, D-085)
Classe et période toujours visibles ; provisoires ou définitives, dit en une phrase ; quatre cartes
(élèves, moyenne atteinte, sous la moyenne, notes manquantes) ; les matières sur deux colonnes avec
ce qui leur manque et « Saisir » ; les élèves par rang ou par nom, le détail par matière au clic.

### 5.23 Dispenses (`appel.dispenses`, B25, D-084)
Quatre cartes (en cours, notes à revoir, à venir, terminées), recherche et classe ; une ligne par
dispense : élève, matière, dates et jours restants, motif, justificatif, notes à passer en
« dispensé » ; actions : passer les notes, modifier, retirer. « Dispenser un élève » ouvre le
formulaire (élève, matière, dates avec deux fins proposées, motif, justificatif à choisir).

### 5.22 Absences des enseignants (`appel.enseignants`, B24, D-083)
Quatre cartes (aujourd'hui, à examiner, à venir, toutes), « Signaler une absence » (enseignant,
absence ou retard, jour ou période, moment, motif facultatif), une ligne par absence avec son état,
ses cours à régler et ses actions (régler, justifier, refuser, retirer). L'enseignant n'a que sa
liste, en lecture.

### 5.21 Indisponibilités (`edt.disponibilites`, B23, D-082)
Un bouton « Noter une indisponibilité » ouvre le formulaire (jours, moment, période, commentaire).
La direction choisit l'enseignant et a trois cartes (à régler, en cours, terminées) ; un bloc par
enseignant, les cours gênés en orange, « Régler ce jour » ouvre « Changements du jour » à la date.
L'enseignant n'a que sa liste.

### 5.20 Publication de l'emploi du temps (`edt.construire`, `edt.voir`, B22, D-081)
Quatrième étape de « Construire » : la semaine et son état ; à gauche les enseignants (montrer,
reprendre, avis et réponse), à droite les contrôles (vert, orange, rouge) ; « Publier » confirme
en disant ce qui va se passer. Côté enseignant : un bandeau « semaine proposée » dans « Voir
l'emploi du temps », puis ses cours, puis « Votre avis ».

### 5.19 Construire l'emploi du temps, étape 1 (`edt.construire`, B21, D-079)
Horaires (journée type, jours par heure ; horaires propres à des niveaux ou des classes, en
partant de la journée montrée), enseignants (maître de la classe et spécialistes, ou un
enseignant par matière ; D-080), puis semaine type : placer, déplacer, fixer, générer.

### 5.18 Changements du jour (`edt.changements`, B20, D-078)
Les séances d'un jour, celles à décider ; remplaçants et moments proposés ; motif.

### 5.17 Voir l'emploi du temps (`edt.voir`, B19, D-077)
Une semaine datée par classe, enseignant, salle ou soi ; changements et jours sans cours.

### 5.16 Notes de conduite (`conduite.notes`, B18, D-076)
Feuille d'une classe par période ; rappel des incidents et sanctions ; activer si besoin.

### 5.15 Conseils de discipline (`conduite.conseils`, B17, D-075)
Noter un conseil tenu ; suivre la sanction proposée ; « Prononcer » ouvre « Sanctions ».

### 5.14 Sanctions (`conduite.sanctions`, B16, D-074)
Prononcer selon son niveau ; tuteur informé ; annuler avec motif ; trancher un recours ;
alertes de seuil.

### 5.13 Incidents (`conduite.incidents`, B15, D-073)
Signaler (faute, date, lieu, récit, qui était là) ; registre en cartes ; compléter ; classer ;
écrire au tuteur sans le récit.

### 5.12 Écrire aux parents (`messages.ecrire`, B14, D-072)
À qui (sept publics) ; modèle, objet, message, champs à insérer ; canaux ; aperçu ; envoyer ;
derniers messages à annuler.

### 5.11 Absences à suivre (`appel.suivi`, B13, D-071)
Cartes (à traiter, déposés, seuil, décidées) ; une ligne par élève et jour ; justifier,
justificatif déposé, refuser, écrire au tuteur ; classes sans appel en information.

### 5.10 Frais d'un élève (`argent.frais_eleve`, B12, D-070)
Recherche ; quatre cartes ; une carte par frais (réductions, échéances) ; réduction,
échéancier, annulation, ajout ; fratrie proposée ; frais manquants à rattraper.

### 5.37 Frais et tarifs (`reglages.frais`, B39, D-098)
Quatre onglets. « Frais demandés » : une carte par frais (à qui il est demandé, ses montants, leurs dates, à qui
il n'est pas demandé) ; le montant s'ouvre dans la carte : pour qui, combien, quand, puis les dates modifiables. Un
bandeau propose d'ajouter les frais qui manquent aux élèves déjà inscrits. En bas, repliés, les frais retirés.
« Réductions », « Modes de paiement » (cases à cocher), « En cas d'impayé » (quatre conséquences expliquées, délai,
frais, montant minimum).

### 5.38 Règles de conduite (`reglages.discipline`, B40, D-099)
Quatre onglets. « Fautes » et « Sanctions » : une ligne chacune (nom, pastille de gravité ou de niveau, genre
ou ce que voit la famille), modifier, retirer, et en bas ce qui a été retiré ; liste vide : un bouton prend la liste
proposée. Le formulaire d'une sanction dit ce qu'elle est et qui la prononce. « Prévenir la direction » : les alertes
et combien d'élèves y sont. « Note de conduite » : trois choix, le coefficient seulement s'il sert, l'évaluation
manquée, le bulletin ; le bouton n'apparaît que si quelque chose a changé.

### 5.39 Messages automatiques (`reglages.messages`, B41, D-100)
Trois onglets. « Quand prévenir » : les événements par famille (présence, argent, scolarité…), un interrupteur
chacun, et sous l'allumé : à qui, quand, par où. Rien d'allumé : un bouton allume les quatre plus utiles. « Régler »
ouvre le titre et le message, les champs à insérer, à qui, quand, par où ; à droite, l'aperçu suit la frappe et compte
les SMS. « SMS et heures » : SMS, WhatsApp, e-mail avec leur crédit, puis les heures calmes. « Textes prêts » : ceux
d'« Écrire aux parents », ajouter, modifier, retirer, remettre.

### 5.40 Suivi des envois (`messages.suivi`, B42, D-101)
En haut, ce qui empêche d'envoyer (école pas reliée, canaux éteints), puis le crédit de chaque canal. Trois cartes : tous,
en attente, pas joints. Une ligne par message : titre, élève ou public, date, auteur, et des pastilles comptées. « Voir qui
l'a reçu » ouvre le texte et les personnes, les pas jointes d'abord, avec la raison et « Fiche ». « Annuler » pose une question.

### 5.41 Demandes des parents (`messages.demandes`, B43, D-102)
Trois cartes : à traiter, en retard, terminées. Une ligne par demande : ce qui est demandé, l'élève, le parent et son
numéro, les mots du parent, depuis quand elle attend, ce qu'il faut savoir avant de répondre. Un bouton principal par
type : « Justifier l'absence » (avec le motif), « Changer le numéro », « Accepter » un recours, « Répondre » à un message.
« Refuser » demande pourquoi. « Absences à suivre » ouvre la demande de l'élève.

### 5.42 Ma boîte (`messages.boite`, B44, D-103)
Deux cartes : tous, à lire. Une ligne par message : objet, auteur et public, premiers mots, jour. Ce qui est à lire a une
enveloppe fermée et bleue. Un clic ouvre le texte sous la ligne et le marque lu ; un autre clic le referme.

### 5.43 Le cadre (D-104)
À gauche, l'école et le menu ; l'écran ouvert est en bleu plein, son espace en bleu. En haut, une barre fine : l'espace et
l'écran où l'on est, le bouton clair ou sombre, le profil (nom, identifiant, « Se déconnecter »). Échap ou un clic à côté
ferme le profil. Rien de tout cela ne s'imprime.

### 5.44 Les composants communs (D-104, points 12 à 14)
| Composant | Quand | Règle |
|---|---|---|
| Bouton en haut à droite | L'action principale de l'écran | Bleu plein, un « + », un verbe ; à côté du choix de l'année. |
| `Fenetre` | Créer ou modifier une fiche | En-tête bleu ; Échap et la croix ferment, un clic à côté non ; le refus s'écrit dedans. |
| `Onglets` | Les rubriques d'un écran de réglage | Le nom et une phrase ; les cartes de filtre (D-064), elles, comptent une liste. |
| Choix en une pièce (`.segments`) | Deux à quatre choix courts qui s'excluent | Au-delà, des boutons séparés. |
| `Jauge` | Places, part payée, moyenne d'une matière | Part et phrase du moteur (`vues/jauge.rs`) ; vide ou pleine seulement si c'est vrai. |
| Couleur de matière (`lib/matieres.ts`) | Une séance de l'emploi du temps | Cinq familles et un gris ; le nom toujours écrit. |
| `Fait` | Après une action | Sous la barre du haut, toujours visible, se ferme. |
| `Avatar` | Une personne dans une liste | Deux initiales. |

### 5.45 Examens blancs (`notes.examens_blancs`, B45, D-105)
La liste, par état, ce qui attend d'abord. Une carte : nom, niveau, dates, période, compte ou non dans les moyennes, notes
saisies. Ouvert, un examen a sa rangée de pastilles et ses rubriques :
| Temps | Ce qu'on voit | Ce qu'on fait |
|---|---|---|
| En préparation | Les épreuves par jour, celles en même temps signalées, puis « Avant de lancer » ou « Tout est prêt » | Modifier, retirer, compléter le programme, lancer |
| Notes à saisir | Une carte par épreuve : qui corrige, la barre, une classe par bouton | Ouvrir une feuille, revenir en préparation (sans note), publier |
| Publié | Moyenne générale, combien ont la moyenne, par classe, puis les élèves par rang | Chercher, choisir une classe, imprimer la liste, rouvrir |
Créer et modifier se font dans une fenêtre ; lancer, revenir, publier et rouvrir se confirment dans la page, avec ce que cela
fait. L'enseignant voit les mêmes rubriques, sans les gestes. La feuille est celle de « Saisir des notes » (`FeuilleNotes`).

### 5.46 Résultats des examens nationaux (`notes.examens_nationaux`, B46, D-106)
Un onglet par examen (CEE, BEPC, BAC) si l'école en a plusieurs. Des cartes : tous, sans résultat, à compléter, admis, non
admis. Une ligne par élève : nom, classe, moyenne et mention si on les a recopiées, une pastille d'état.
| Geste | Où | Ce qu'il fait |
|---|---|---|
| Cocher, puis « Admis au CEE… » | La barre du bas | Une fenêtre dit ce qui va se passer et demande la date (et la série après le BEPC). |
| Cocher, puis « Non admis… » | La même barre, avec le droit de décider | Les élèves cochés redoublent. |
| « Recopier son relevé », « Compléter », « Corriger » | Sur la ligne | Une fenêtre : moyenne, mention, puis « Plus de détails » et les épreuves déjà écrites. |
| Retirer, remettre en attente | En dépliant la ligne ou dans le relevé | Se confirme ; refusé si l'élève est déjà réinscrit. |
| « Liste des admis » | En haut à droite de la liste | Une feuille à imprimer : nom, classe, mention. |

### 5.47 Préparer l'année (`aujourdhui.rentree`, B47, D-107)
| Chapitre | Étapes |
|---|---|
| L'école | Situer l'école ; choisir les cycles |
| L'année | Ouvrir l'année ; poser les périodes ; dire les jours sans cours (facultatif) |
| Les classes | Créer les classes ; poser le programme |
| Les enseignants | Les enregistrer ; dire qui enseigne quoi ; faire l'emploi du temps (facultatif) |
| Les frais | Fixer les frais ; choisir les modes de paiement (facultatifs) |
| Les élèves | Inscrire, ou réinscrire ceux de l'an dernier ; les placer dans les classes |
| La rentrée | Relier postes et téléphones (facultatif) ; clôturer l'année d'avant, s'il y en a une ; démarrer |

En haut, un choix d'année s'il y en a deux : celle qui court, celle qu'on prépare. Ouvrir, clôturer et démarrer arrivent sur
leur fenêtre, dans « Années scolaires ». En haut de l'écran ouvert, « ← Préparer l'année » ramène à la liste, sur la même année ;
le menu, lui, n'emporte pas ce retour. Une fois l'essentiel fait : « L'essentiel est fait. Le reste est facultatif. »

### 5.48 Importer une liste (`eleves.importer`, B48, D-108)
Trois temps, dans le même écran :
1. **Choisir** : un bouton, les titres de colonnes attendus avec un exemple (en gras, l'essentiel ; « Copier les titres »), les
   listes déjà importées avec « Annuler… ».
2. **Vérifier** : le nom du fichier, la feuille, puis
   - les classes du fichier qui demandent un choix, ouvertes ; celles qui sont reconnues et les colonnes lues, repliées ;
   - les cartes Lus, À corriger, À vérifier, Prêts, De côté : elles filtrent, et une carte vide ne se montre pas ;
   - les lignes, celles à corriger d'abord : numéro de ligne du fichier, nom, naissance et classe, contact, ce qui manque. « Fille »
     et « Garçon » directement sur la ligne ; la ligne s'ouvre pour corriger, répondre à « Est-ce le même élève ? », laisser de côté ;
   - en bas, toujours visible : « 9 élèves à inscrire sur 12 » et « Inscrire… ».
3. **Confirmer**, puis lire ce qui est fait et la suite : feuille suivante, répartition, liste des élèves, une autre liste.

Une correction refusée remet la case comme elle était. Aller voir un autre écran (créer la
classe qui manque) ne perd rien : la liste est là au retour, jusqu'à la déconnexion. « Fermer » prévient s'il y a des corrections.

### 5.49 Départs et exeats (`eleves.depart`, B49, D-109)
| Geste | Où | Ce qu'il fait |
|---|---|---|
| « Noter un départ » | En haut ; ou « Noter son départ » sur la fiche de l'élève | On cherche l'élève, puis « Que se passe-t-il ? » : une autre école, il arrête, ou l'an prochain. |
| Ouvrir une ligne « À décider » | La première carte | La même fenêtre, avec le dernier jour de présence proposé et le numéro à appeler. |
| Ouvrir un départ | Les autres cartes | Dernier jour, nouvelle école, motif, code, ce que contient le dossier. |
| « Imprimer l'exeat », « Enregistrer le dossier » | Dans le départ | Une page à signer ; un fichier, là où la personne le choisit. |
| « Faire son exeat » | Le départ d'un élève qui a arrêté, ou exclu | L'exeat, à la date où il est parti. |
| « Annuler l'exeat », « Annuler ce départ » | En bas à gauche du départ | Se confirme ; l'exeat demande pourquoi. Absent si l'élève est reçu ailleurs ou si l'année est close. |

Rien n'est choisi d'avance quand il y a deux réponses. Après une décision, on reste sur la liste de ceux qui attendent. Entre deux
années, l'écran montre la dernière année close.

### 5.50 Recevoir un élève transféré (`eleves.arrivee`, B50, D-110)
| Geste | Où | Ce qu'il fait |
|---|---|---|
| « Recevoir un élève » | En haut | « Que remet la famille ? » : le fichier, le code et le nom, ou un papier (renvoi vers « Inscrire un élève »). |
| L'aperçu | Dans la fenêtre | Qui, d'où, ce que le dossier apporte, ce qui ne comptera pas ; année, niveau, premier jour, contact. |
| « C'est cet élève » | « Déjà dans l'école ? » | Le dossier rejoint l'élève déjà inscrit ; ni niveau ni date à donner. Une croix pour revenir. |
| « Inscrire l'élève », « Ajouter le dossier » | En bas | Enregistre, puis ouvre sa fiche. |
| « Ajouter un contact », « Choisir sa classe » | La fiche, dans l'ordre | Ce qui reste à faire. Le contact d'abord, sans lui pas de classe. |
| « C'est vu », « Prendre le dossier de l'ancienne école » | La fiche, quand le contrôle a trouvé quelque chose | Quitte « À vérifier », ou remplace le dossier. « À revoir » le remet. |
| « Retirer le dossier » | En bas à gauche de la fiche | Se confirme, et dit d'avance ce qui part. |

Trois cartes : toutes les arrivées, à compléter, à vérifier. Le code est grisé, avec la raison, si l'école n'est pas reliée au cloud.
Un même fichier choisi deux fois ouvre la fiche déjà reçue. La « Fiche de l'élève » gagne « Ajouter un contact » (section Tuteurs).

### 5.51 Fiches en double (`eleves.doublons`, B51, D-112)
| Geste | Où | Ce qu'il fait |
|---|---|---|
| Une ligne | La liste | « Est-ce le même enfant ? » : les deux fiches côte à côte, puis « Si vous les réunissez ». |
| Choisir une valeur | Sur une ligne orange du tableau | Quand les deux fiches ne disent pas la même chose. |
| « C'est le même enfant » | En bas | Demande confirmation, puis réunit. Absent si l'école ne peut pas, avec la raison. |
| « Ce sont deux enfants » | En bas | La paire quitte la liste et va sous sa carte. |
| « Comparer deux fiches » | En haut | On cherche les deux élèves soi-même : un nom écrit de deux façons. |

Trois cartes : à regarder, réunies, deux enfants. La recherche accepte aussi un ancien matricule. Une ligne « Réunies » ouvre la fiche de
l'élève. Après une réunion, ce qui reste à faire à la main (un compte à prévenir, des montants à vérifier) s'affiche sous le message.

### 5.52 Comptes des parents (`eleves.portail`, B52, D-113)
| Geste | Où | Ce qu'il fait |
|---|---|---|
| Une ligne | La liste | La fiche : où en est le compte, ses enfants, ce qu'on peut faire. |
| « Son compte de l'école » | Dans la fiche, en premier s'il y a lieu | Le parent travaille à l'école : le même compte. |
| « Le parent a déjà un compte » | Dans la fiche | Le code de son téléphone, tapé ou lu par un lecteur. |
| « Lui ouvrir un compte » | Dans la fiche | Le nom de connexion et le code, une seule fois ; « Imprimer ». Sur le papier : l'adresse du portail et un dessin à scanner, si l'école est reliée (D-114). |
| L'interrupteur d'un enfant | Dans la fiche | Le parent peut le suivre en ligne, ou non. |
| « Remettre un nouveau code » | Compte ouvert par l'école | L'ancien mot de passe ne marche plus. |
| « Détacher ce compte », « Annuler la demande », « Ne pas recommencer » | En bas | Avec une question quand quelque chose se perd. |

Deux rubriques (parents, élèves), cinq cartes. On y vient aussi de la fiche d'un élève (« Comptes de ses parents ») et de la carte
« Comptes des parents » d'« Aujourd'hui ».

## 6. Après la phase 9
Le moteur est prêt à être branché : l'application desktop n'a qu'à suivre ce document. Les
maquettes dessinées (couleurs, polices, icônes) se feront avec l'application elle-même.
