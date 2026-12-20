# SERVICES — Spécification des services, écrite avant leur code

Forme commune (ARCHITECTURE.md § 3) : un service public = une transaction ; ordre
permission → validation → verrous → règles lues en base → écriture (+ trace) → résultat.

## Contexte et droits — précision apportée en phase 6

- Le **contexte** ne porte que l'identité : école (lue dans `installation`, jamais dans la
  requête), utilisateur, appareil. Il est refusé si le compte est désactivé, ou si l'appareil
  est inconnu de l'école ou révoqué.
- Les **droits sont recalculés dans la transaction de chaque service** (catalogue, affectations,
  fonctions, ajustements de l'école → `domaine::droits`). C'est plus strict que « calculés à la
  connexion » (ARCHITECTURE.md § 2) : un droit retiré cesse aussitôt, sans attendre une
  reconnexion. Coût : quelques lectures par service, négligeable à l'échelle d'une école.
- **Changements de droits sérialisés par école** : tout service qui modifie des droits prend
  d'abord un verrou consultatif de transaction propre à l'école, puis relit les droits de
  l'auteur. Sans cela, deux directeurs qui se retirent mutuellement leur rôle au même instant
  laisseraient l'école sans directeur (chacun vérifie les droits de l'autre avant que l'autre
  n'ait validé). Ces opérations sont rares : les sérialiser ne coûte rien.
- Toute écriture renseigne `modifie_par` et `appareil_id` depuis le contexte.

## Tranche 6a — installation, comptes, connexion, affectations, ajustements

### `etablissement::installer_ecole` (serveur d'école seulement)
Repris de `installer_ecole` de la référence (D81, D84, D89, D148).
- **Entrée :** nom de l'école, statut juridique, type d'enseignement, cycles proposés (codes),
  localité facultative (code, D166) ; nom, prénom, identifiant du premier directeur, mot de
  passe facultatif.
- **Permission :** aucune — il n'existe encore personne. Refus si le serveur est déjà installé
  (`DEJA_INSTALLE`) ; deux installations simultanées : une seule aboutit (ligne unique
  `installation`, BD).
- **Écrit :** référentiels nationaux s'ils manquent ; `ecole` ; `ecole_cycle` ; l'appareil
  serveur (code `SRV`, comme la référence) ; le compte du directeur ; son affectation
  `directeur` ; la trace `historique_droit` de cette affectation (auteur : le directeur
  lui-même, faute d'autre personne) ; la ligne `installation`.
- **Résultat :** identifiants de l'école, de l'appareil et du directeur ; le **code
  d'activation** en clair si aucun mot de passe n'a été donné (seule fois où il est lisible :
  la base n'en garde que l'empreinte).

### `acces::se_connecter`
Repris de `verifier_connexion` de la référence.
- Identifiant inconnu et mot de passe faux : **même message** (« Identifiant ou mot de passe
  incorrect »), et même durée (une empreinte factice est vérifiée quand le compte n'existe pas).
- Compte sans mot de passe : « pas encore activé ». Compte désactivé : « voir la direction ».
  Aucune affectation active dans l'école : « rattaché à aucune école ».
- Les jetons de session relèvent du serveur HTTP (phase suivante) : le service renvoie
  l'identifiant du compte accepté.

### `acces::activer_compte`
- Le code (insensible aux majuscules et aux espaces) devient un mot de passe ; le code est
  effacé et ne resservira pas. Mot de passe : 8 caractères au moins, rien d'autre (référence).

### `acces::creer_compte_secours`
Repris de `creer_compte_du_personnel` (D77, D84) : chemin de secours d'une école sans Internet.
- **Permission :** celle d'affecter le rôle visé (`peut_affecter`, D81, D145).
- Identifiant déjà pris : refus qui invite à rattacher le compte existant.
- **Écrit :** le compte (mot de passe ou code d'activation), l'affectation, la trace.

### `acces::affecter` / `acces::retirer_affectation`
- **Permission et garde-fous :** `peut_affecter` (D81, D145) — personne ne touche à ses propres
  affectations ; directeur et administrateur seulement par un directeur.
- Affecter un rôle déjà tenu puis retiré **réactive** l'affectation (référence) ; déjà actif :
  rien à faire. Retirer = désactiver, jamais effacer.
- **Trace** `historique_droit` (avant / après en JSON) dans la même transaction.

### `acces::ajuster_permission` / `acces::annuler_ajustement`
- **Garde-fous :** `peut_ajuster` (D47, D81) — jamais le directeur, jamais un rôle que l'on
  tient, jamais une permission verrouillée ni de plateforme.
- Accorder ou retirer une permission par défaut ; annuler l'ajustement revient au défaut
  national (suppression logique). **Trace** dans la même transaction.

## Hypothèses de cette tranche
- **[HYPOTHÈSE]** Un identifiant qui ressemble à un numéro guinéen est enregistré sous sa forme
  `+224…` et recopié dans `telephone` ; une adresse e-mail est mise en minuscules et recopiée
  dans `email`. Ainsi « 620 00 00 01 » et « +224620000001 » ouvrent le même compte. La
  référence garde l'identifiant tel quel.
- **[HYPOTHÈSE]** Réglages Argon2id de la référence (2 passes, 64 Mio, 2 fils) : tenables sur
  un PC d'entrée de gamme.

## Tranche 6b — structure de l'école, personnel, fonctions, appareils

Commun à la tranche : permission vérifiée dans la transaction ; `ecole_id` du contexte ;
**verrou optimiste** sur chaque modification de fiche (la demande porte la `version` lue ;
sinon `MODIFIEE_ENTRE_TEMPS`) ; jamais de suppression physique ; **rejeu automatique** (3 essais)
quand PostgreSQL signale un interblocage ou un échec de sérialisation (`40P01`, `40001`).

### `etablissement::situer_ecole` — `ecole.situer` (référence § 3, D166)
- Choisit (ou retire) la localité de l'école dans le référentiel national ; l'école ne crée
  jamais de localité. Code inconnu ou désactivé : `LOCALITE_INCONNUE`. Version exigée.

### `etablissement::ajouter_cycles` — `ecole.situer` **[HYPOTHÈSE sur la permission]**
- Reprend `declarer_cycles` : ajoute les cycles demandés, ignore ceux déjà proposés, **ne retire
  jamais** un cycle (un cycle retiré qui revient est réactivé, D-012). Cycle inconnu :
  `CYCLE_INCONNU`. La référence n'attache cette opération à aucune permission ; on retient celle
  qui règle l'identité de l'école (par défaut, le directeur). Le retrait d'un cycle viendra avec
  les calendriers (T1), seuls à pouvoir dire s'il est utilisé.

### `etablissement::creer_salle`, `modifier_salle` — `classe.gerer` (D102, référence `structure.py`)
- Nom obligatoire, unique dans l'école sans tenir compte des majuscules (`SALLE_NOM_DEJA_UTILISE`, BD) ;
  capacité facultative, > 0 ; type de salle ; partageable.

### `etablissement::creer_enseignant`, `modifier_enseignant`, `retirer_enseignant` — `enseignant.gerer` (D10, D152)
- Nom, prénom obligatoires ; matricule (unique dans l'école), sexe, téléphone facultatifs.
- **Compte lié** : le compte doit tenir une affectation active `enseignant` dans l'école, sinon
  `ENSEIGNANT_SANS_ROLE` (« sinon il se connectera sans voir ses classes ») ; une seule fiche
  par compte et par école (BD).
- Retirer = désactiver ; la fiche reste citée par les classes passées.

### `acces::creer_fonction`, `definir_permissions_fonction`, `desactiver_fonction` — `permission.configurer` (D82, D83, D81)
- Code unique dans l'école et **différent des codes des rôles nationaux** (`FONCTION_CODE_RESERVE`),
  libellé, portail `administration` | `enseignant` | `comptabilite`.
- Permissions **choisies directement** ; on peut partir d'un rôle national comme **modèle** : ses
  permissions effectives dans l'école sont copiées, sans lien ensuite (référence § 10). Jamais
  de permission verrouillée ni de plateforme (`PERMISSION_NON_ATTRIBUABLE`, BD et cœur) : les
  permissions verrouillées d'un modèle sont écartées.
- **Personne ne modifie une fonction qu'il occupe** (`FONCTION_OCCUPEE_PAR_SOI`, D81).
- Changements de droits : verrou de l'école, trace `historique_droit` de la fonction et de chaque
  permission ajoutée ou retirée. Désactiver : la fonction ne donne plus aucun droit, les
  affectations passées restent.

### `acces::enregistrer_appareil`, `revoquer_appareil` — `appareil.gerer` (D89, D148, D173, référence `appareils.py`)
- Code : 1 à 10 lettres majuscules, chiffres ou tirets, saisi en minuscules accepté ; **jamais
  réutilisé**, même révoqué (`APPAREIL_CODE_DEJA_UTILISE`, BD). Nom unique parmi les appareils
  **actifs**. Un seul serveur d'école actif (BD).
- Révoquer : un appareil déjà révoqué (`APPAREIL_DEJA_REVOQUE`) ; le seul serveur actif ne se
  révoque pas (`SERVEUR_SEUL`, « enregistrer d'abord la nouvelle machine »). Ce qu'il a envoyé reste.

### Lectures — `etablissement::lecture`, `acces::lecture`
- `salles` (`classe.gerer`), `enseignants` (`enseignant.gerer`), `appareils`, révoqués compris
  (`appareil.gerer`), `personnel` : comptes affectés à l'école, avec leurs rôles et fonctions
  actifs (`utilisateur.affecter`). Une requête par liste, filtrée sur l'école du contexte, triée.
  Aucune lecture n'expose `ecole_id`.

## Corrections apportées en 6b, alignées sur la référence
- **[CORRECTION de D-012]** Code d'appareil : 10 caractères au plus, tiret permis (référence
  `appareils.py`) au lieu de 8 sans tiret ; nom unique parmi les appareils actifs seulement.
- **[CORRECTION de DATA_MODEL]** Matricule et sexe de l'enseignant facultatifs, comme dans
  `creer_enseignant` de la référence (le tableau de la référence ne les dit pas obligatoires).
