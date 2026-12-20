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
