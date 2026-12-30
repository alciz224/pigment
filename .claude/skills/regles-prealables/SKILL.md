---
name: regles-prealables
description: Rassembler, avant de coder, toutes les règles déjà décidées qui touchent la tâche (décisions D-0xx validées, décisions D… de la référence scolaire-guinee, fiches d'écran, remarques du porteur du projet) et vérifier que le plan les respecte ; tenir le mémo des oublis. À utiliser au début de tout écran, formulaire, service ou lecture, et dès que le porteur du projet signale un détail oublié.
---

# Ne pas oublier les règles préalables

Le projet a des centaines de décisions validées. Une tâche nouvelle en touche toujours
d'anciennes : les retrouver **avant** d'écrire le plan, pas après la remarque du porteur du
projet. Un détail oublié est une décision contredite sans le dire (CLAUDE.md, règle 4).

## 1. Les mots du métier de la tâche
Écrire la liste des notions en jeu, avec leurs synonymes. Exemple pour « Inscrire un élève » :
inscription, réinscription, préinscription, répartition, affectation, classe, niveau, série,
option, matricule, tuteur, tutelle, contact principal, frais, doublon, homonyme.

## 2. Chercher partout, pas seulement dans sa mémoire
Pour chaque mot (insensible à la casse et aux accents : `grep -rniE`) :
- `docs/DECISIONS.md` : les décisions **VALIDÉES** et leurs points numérotés (une remarque
  du porteur du projet devient souvent un « point 6 ») ;
- `docs/ECRANS.md`, `docs/SERVICES.md`, `docs/BUREAU.md` : fiche de l'écran, contrat du service ;
- la référence `alciz224/scolaire-guinee`, `docs/modele-donnees.md` : sections et table des
  décisions D01…D178 (colonne « Validée ») — skill `/reference` ;
- `docs/ERREURS.md` : « Règles tirées » ;
- le **mémo des oublis** ci-dessous.

## 3. La fiche des règles préalables
Avant le code, écrire dans le scratchpad une fiche courte :

| Règle (numéro) | Ce qu'elle impose | Comment le plan la respecte |
|---|---|---|

- Une règle que le plan ne respecte pas : changer le plan, ou **le dire au porteur du
  projet** avec la règle citée, avant de coder (jamais de contradiction silencieuse).
- Une règle absente que le plan invente : la marquer **[HYPOTHÈSE]** ou **[AMÉLIORATION]**.
- La décision proposée à la fin (D-0xx) cite les règles reprises.

## 4. Après la tâche
- Le compte rendu nomme les règles vérifiées qui comptent pour le porteur du projet.
- Si le porteur du projet signale un oubli : le corriger, l'inscrire dans `docs/ERREURS.md`
  (`/registre-erreurs`) **et** l'ajouter au mémo ci-dessous.

## Mémo des oublis (à relire à chaque tâche ; compléter à chaque remarque)
- **Inscription ≠ répartition (D96, D-018)** : l'inscription fixe le niveau (et la série) ; la
  classe se choisit ensuite, à la répartition (`repartition.gerer`). Aucun formulaire
  d'inscription ne place en classe. (Oublié en B7, E-103.)
- **Évaluations : type et période toujours visibles** (D-061, point 6). (Oublié en B3.)
- **Caisse : plusieurs types de frais, on choisit ceux qu'on règle** (D-062, point 6).
  (Oublié en B4.)
- **Listes : cartes de filtre, recherche, filtre de classe, pages, états vides** (D-064).
  (Oublié en B5.)
- **Jamais d'identifiant ni de clé composite visible** à l'école (`ecole_id`, UUID).
- **Indulgence** : ne pas être trop strict ; exiger le minimum, signaler plutôt que refuser.
- **Les examens nationaux ne relèvent pas du système** : on attend leurs résultats.
- **Aller au-delà de la référence**, marqué **[AMÉLIORATION]**.
- **Tout le texte vient du moteur, en français** ; l'écran ne calcule rien.
- **Argent** : sans règle d'impayé rien n'est bloqué (D-032) ; une dette d'une année passée se
  paie toujours (arriérés, D-033) et bloque la réinscription (D143) ; dérogation motivée (D68) ;
  un reçu ne se modifie jamais (D66) ; un arrêté validé est figé (D69).
- **Agir depuis une liste** : chaque ligne mène à ce qu'on fait ensuite (encaisser, fiche,
  écrire au tuteur), selon les permissions de la personne.
- **Horaires et récréations : pas toujours communs** (D-080) : une classe, un niveau ou un cycle
  peut avoir les siens, et les partager. Ne jamais supposer une seule grille.
- **Primaire : un maître pour une classe toute l'année, plus des spécialistes** (EPS, anglais) ;
  ailleurs, un enseignant par matière (D-080). Prévoir les deux.
- **Une donnée sensible ajoutée à une table** (motif, commentaire) : vérifier qui la reçoit, surtout les téléphones (E-221).
- **La 13ème année est toujours la Terminale, et s'écrit « Tle »** (D-108, point 11) ; « 1ère » à « 6ème année » = CP1 à CM2.
- **Deux systèmes d'exploitation** pour le serveur d'école (Windows et Linux).
