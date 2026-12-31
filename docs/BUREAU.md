# L'application du bureau (D-059)

Écrans seulement : le moteur décide de tout (`docs/ECRANS.md`). Dossier `bureau/`.

## Ce qu'il y a dedans
- `src-tauri/` : la coquille en Rust (Tauri 2). Elle garde la clé du poste (fichier
  `poste.json` dans le dossier de configuration de l'application) et le jeton de session (en
  mémoire), et transmet les appels `POST /bureau/...` au serveur de l'école. Ses commandes :
  `installation`, `creer_ecole`, `relier_ici`, `nouveau_code` (la première fois, D-117 ; toujours vers cet ordinateur),
  `poste`, `configurer_poste`, `connecter`, `appeler`, `deconnecter`, et `enregistrer_fichier`, qui ouvre la fenêtre
  « Enregistrer sous » du système (D-109).
- `src/` : les écrans (Svelte 5, TypeScript). `lib/moteur.ts` est le seul chemin vers le
  moteur : dans Tauri il passe par la coquille, dans un navigateur par le relais de Vite.
- `src/theme.css` : toutes les couleurs, en clair et en sombre (D-104), partagées avec le portail web (D-114) ; `src/style.css` : le style ; `lib/theme.ts` : le choix clair ou
  sombre du poste ; `lib/matieres.ts` : la couleur d'une matière.
- `src/composants/` : ce qui sert à plusieurs écrans (fenêtre, onglets, barre, « c'est fait », initiales), décrit dans
  `docs/ECRANS.md` § 5.44.
- `essais/parcours.mjs` : le parcours dans un vrai navigateur (Playwright de la machine).
- `essais/premiere.mjs` : la première installation, puis chaque écran dans une école vide ; le même essai pilote la vraie application sous Windows.

## Écrans faits
| Écran | Ce qu'il fait |
|---|---|
| Créer votre école | La première fois, sur l'ordinateur du serveur : l'école, puis la personne qui dirige, présente ou non (D-117). |
| Relier le poste | Une fois par poste : adresse du serveur, code du poste. L'ordinateur du serveur se relie seul (D-117). |
| Connexion | Identifiant et mot de passe ; le refus du moteur tel quel ; première connexion avec un code. |
| Cadre | Le menu donné par le moteur (`/bureau/ecrans`) et le nom de l'école ; en haut, où l'on est, clair ou sombre, le profil avec « Se déconnecter » (D-104). |
| Aujourd'hui | Les cartes du moteur (`/bureau/aujourdhui`) ; une carte ouvre son écran. |
| Faire l'appel | Les classes du jour (`/bureau/classes_a_appeler`), puis la feuille : tous présents, toucher les absents et les retards, enregistrer (D-060). |
| Saisir des notes | Les cours (`/bureau/cours_a_noter`), le cours et sa ligne de création, puis la feuille au clavier : Entrée descend, `a` absent, refus par ligne (D-061). |
| Encaisser | Chercher l'élève, son compte (frais, reste, retard), le montant réparti par le moteur, une avance refusée, le reçu à imprimer (D-062) ; une case par frais, « Tout régler ». |
| Liste des élèves | Cartes de filtre (inscrits, filles, garçons, sans classe, en retard, partis), recherche, classe, 25 par page, états vides (D-064). |
| Inscrire un élève | L'élève, son niveau, son tuteur en une fois (la classe vient à la répartition, D96) ; « Déjà connu de l'école ? » ; compte rendu, « Répartir », « Encaisser » (D-065). |
| Répartir dans les classes | Niveau par niveau : qui attend, critères par priorité, proposition ajustée puis confirmée (D-066). |
| Construire l'emploi du temps | Horaires (communs, par niveau, par classe, plusieurs pauses), maître et spécialistes, semaine type, conflits, génération (D-079, D-080) ; montrer aux enseignants, répondre aux avis, publier (D-081). |
| Décisions de fin d'année | Confirmer les propositions, choisir élève par élève, revoir après une réouverture, trancher les attentes d'examen (D-088). |
| Réinscriptions | Cocher ceux qui reviennent, vérifier, réinscrire ; régler une dette ; annuler une erreur (D-089). |
| Années scolaires | Ouvrir l'année suivante, poser les périodes de chaque cycle, régler l'appel, démarrer, clôturer (D-090). |
| Jours sans cours | Fêtes, vacances et empêchements ; propositions de l'année d'avant et du pays ; absences, évaluations et cours touchés (D-092). |
| Droits particuliers | Ce que chaque rôle peut faire, à cocher ; fonctions de l'école ; derniers changements (D-095). |
| Personnel | Une ligne par personne : ajouter, rôles, compte et code à remettre, corriger, départ et retour (D-094). |
| L'école | Nom, lieu, cycles proposés, salles ajoutées par lot, places et usage (D-093). |
| Classes et programme | Ouvrir des classes ou reprendre celles d'avant, salle et titulaire, coefficients et heures par niveau et par série (D-091). |
| Bulletins | Lire, apprécier sur la feuille, phrases proposées, distinctions, remise bloquée, imprimer un élève ou la classe (D-087). |
| Clôturer la période | Ce qui manque par classe, clôture confirmée, rouvrir une classe, terminer (D-086). |
| Moyennes de la classe | Moyennes, rangs, mentions, notes manquantes, « Saisir » ; celles des bulletins après clôture (D-085). |
| Dispenses | Dispenser un élève d'une matière, passer ses notes en « dispensé », modifier, retirer (D-084). |
| Absences des enseignants | Signaler une absence ou un retard, examiner le motif, aux cours à régler ; l'enseignant lit les siennes (D-083). |
| Indisponibilités | Noter les siennes, ou celles de tous pour la direction ; cours gênés et jour à régler (D-082). |
| Changements du jour | Séances à décider, remplaçants et moments libres proposés, retirer (D-078). |
| Voir l'emploi du temps | Semaine datée, changements, jours sans cours, regard par classe, enseignant, salle, soi (D-077) ; semaine proposée et avis de l'enseignant (D-081). |
| Notes de conduite | Activer, feuille par classe et période, rappel, refus par ligne (D-076). |
| Postes et téléphones | Ajouter un appareil et le relier avec un code court, nom, nouveau code, retirer ; notes des téléphones à trancher (D-097). |
| Frais et tarifs | Ce que l'école demande, à qui, combien et quand ; réductions, modes de paiement, règles d'impayé (D-098). |
| Règles de conduite | Fautes, sanctions et ce que la famille en voit, quand prévenir la direction, note de conduite (D-099). |
| Messages automatiques | Quand prévenir les familles, le texte et son aperçu, SMS et heures calmes, textes prêts (D-100). |
| Ma boîte | Ce que l'école écrit au personnel : à lire, lu, chercher ; ouvrir marque lu (D-103). |
| Demandes des parents | Demandes du portail, la plus ancienne d'abord : justifier, changer un numéro, trancher un recours, répondre (D-102). |
| Suivi des envois | Messages partis, en attente, personnes pas jointes et pourquoi, crédit restant, annuler (D-101). |
| Synchronisation | État de l'échange avec le cloud, le lancer, relier l'école, désaccords (D-096). |
| Conseils de discipline | Noter un conseil, sanction proposée, prononcer depuis Sanctions (D-075). |
| Sanctions | Prononcer, tuteur informé, annuler, recours, alertes, types proposés (D-074). |
| Incidents | Signaler, registre, élèves et rôles, classer, écrire au tuteur, types proposés (D-073). |
| Écrire aux parents | Public, modèle, champs, canaux, aperçu, envoi, annulation (D-072). |
| Absences à suivre | Justifier, refuser, justificatif déposé, seuil, classes sans appel, message au tuteur (D-071). |
| Frais d'un élève | Frais, réductions, échéancier, ajout et annulation, fratrie proposée, rattrapage (D-070). |
| Impayés | Élèves en retard, règles qui s'appliquent, dérogations, message au tuteur, arriérés (D-069). |
| Arrêtés à valider | Arrêtés remis, écart et commentaire, à refaire signalé, validation (D-068). |
| Ma caisse | Reçus du jour, annulation motivée, arrêté du soir avec son écart (D-067). |
| Fiche de l'élève | Depuis la liste : ce qui demande attention, tuteurs, état civil, années dans l'école, « Encaisser pour cet élève » (D-063) ; « Ajouter un contact » (D-110). |
| Examens blancs | Un examen par niveau : épreuves, lancement, feuilles, résultats, liste à afficher (D-105). |
| Résultats des examens nationaux | Cocher les noms de la liste officielle, non admis, relevé recopié, liste des admis (D-106). |
| Préparer l'année | Les étapes de la rentrée par chapitres, « Continuer », le retour à la liste depuis chaque écran (D-107). |
| Importer une liste | Un fichier Excel ou CSV lu, corrigé sur place, puis inscrit ; annuler une liste (D-108). |
| Départs et exeats | Ceux qui ne viennent plus, noter un départ, exeat à imprimer, dossier à enregistrer, annuler (D-109). |
| Recevoir un élève transféré | Fichier, code ou papier, aperçu avant d'enregistrer, dossier qui rejoint l'élève déjà là, contrôle, retrait (D-110). |
| Fiches en double | Deux fiches côte à côte, ce qui va se passer, réunir ou séparer, comparer deux fiches choisies (D-112). |
| Comptes des parents | Relier le compte d'un parent, en ouvrir un et imprimer son code, nouveau code, enfants qu'il suit (D-113). |
| (un écran que l'application ne connaît pas) | Le serveur est plus récent qu'elle : elle dit de mettre l'application à jour sur ce poste. |

## Lancer
- Sur la machine de développement, dans un navigateur, contre un serveur d'école :
  `cd bureau && npm ci && PIGMENT_SERVEUR=http://127.0.0.1:8080 npm run dev`.
- L'application elle-même : `cd bureau && npm run tauri dev` (Linux : paquets
  `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev librsvg2-dev`).
- Installateur : `npm run tauri build` (Windows : `.exe` NSIS ; Linux : `.deb`).

## Vérifier
- `scripts/essai-bureau.sh` : petite école (`crates/coeur/tests/ecole_d_essai.rs`), poste inscrit,
  serveur, interface, parcours (dont un vrai appel).
  Deuxième argument facultatif : un dossier où écrire les captures.
- `scripts/essai-premiere.sh` : un ordinateur neuf, l'école créée depuis l'application (D-117).
- `.github/workflows/installation.yml` : l'installation et l'application sur un Windows neuf et un Linux neuf.
- `npm run verifier` (types et avertissements Svelte, aucun toléré).
- Coquille : `cd bureau/src-tauri && cargo clippy --all-targets -- -D warnings && cargo test`.
