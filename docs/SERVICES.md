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

## Tranche T1 — organisation de l'année (module `coeur::annee`)

Commun à la tranche : mêmes règles qu'en 6b (permission dans la transaction, `ecole_id` du
contexte, verrou optimiste, rejeu automatique). En plus :
- **Une année clôturée ne reçoit plus aucune écriture.** La base le garantit : chaque table
  annuelle a un déclencheur qui lit l'année **en la verrouillant en partage** et lève
  `ANNEE_CLOTUREE`. Une clôture attend donc la fin des écritures en cours, et une écriture
  lancée pendant une clôture échoue après elle. Les services lisent aussi l'année ainsi
  (`annee_ouverte`) pour rendre un message clair avant toute écriture.
- Nombres (coefficient, heures, base de notation, poids) : texte « 4 », « 2,5 » ou « 2.5 »,
  deux décimales au plus, 999,99 au plus, gardés en centièmes (`domaine::annee::Centiemes`),
  jamais en flottant (`NOMBRE_INVALIDE`, `VALEUR_NON_POSITIVE`).
- Référentiels désignés par leur code (`2026-2027`, `PRIMAIRE`, `11E`, `SM`, `MATH`, `T1`) ;
  code inconnu : `ANNEE_INCONNUE`, `CYCLE_INCONNU`, `NIVEAU_INCONNU`, `MATIERE_INCONNUE`,
  `TYPE_PERIODE_INCONNU`, `PERIODE_INCONNUE`.

### `ouvrir_annee` — `annee.gerer` (D90, référence `ouvrir_annee`)
- Ouvre une année du référentiel en **préparation**, même si une autre est en cours : les
  réinscriptions et les tarifs se préparent pendant que l'année courante se termine.
- Une année par code dans l'école (`ANNEE_DEJA_OUVERTE`, BD) ; dates dans l'ordre (`DATES_INVERSEES`).
- **Reconduction** depuis la dernière année de l'école (par date de début) : jours de repos et
  délai d'abandon ; **programme** recopié ligne à ligne (lignes retirées exclues), avec de
  nouveaux identifiants. Renvoie le nombre de lignes reconduites.

### `parametrer_annee` — `annee.gerer` (D156, D175)
- Dates, jours de repos (1 = lundi … 7 = dimanche, triés, sans doublon, au moins un jour de
  cours : `JOURS_DE_REPOS_INVALIDES`), délai d'abandon (≥ 0). Version exigée.
- Des dates qui laisseraient une période dehors : `PERIODE_HORS_ANNEE` (BD).

### `demarrer_annee`, `cloturer_annee` — `annee.gerer` (D90, référence `changer_statut_annee`)
- Statut : préparation → en cours → clôturée, jamais en arrière (`PASSAGE_DE_STATUT_INTERDIT`,
  BD et cœur). Ligne de l'année verrouillée, version exigée.
- Démarrer : aucune autre année en cours (`ANNEE_DEJA_EN_COURS`, avec le code de l'année à
  clôturer). Deux démarrages simultanés : l'index unique de la base n'en laisse passer qu'un.
- Clôturer : date et auteur de la clôture enregistrés. Les conditions sur les inscriptions
  (toutes réparties, avec une décision) viendront avec leurs tables.

### `calendrier::ouvrir_calendrier`, `poser_periode` — `calendrier.gerer` (D11, D12, D40, D42, D158)
- Un calendrier par cycle et par année (`CALENDRIER_DEJA_OUVERT`, BD) ; cycle proposé par
  l'école (`CYCLE_NON_PROPOSE`). Base de notation > 0 ; **vide : celle du même cycle l'année
  précédente, sinon 20** (D40). `afficher_rang` (D158).
- Période : du type du calendrier (`PERIODE_AUTRE_DECOUPAGE` ; BD par clés composites), dans
  l'année (`PERIODE_HORS_ANNEE`, BD), sans chevauchement (`PERIODES_CHEVAUCHEES`, BD par
  contrainte d'exclusion), une seule fois (`PERIODE_DEJA_POSEE`, BD), **dans l'ordre des
  périodes** (`PERIODES_DESORDONNEES`, cœur : le calendrier est verrouillé pendant le
  contrôle). Poids dans la moyenne annuelle > 0, 1 par défaut (D42).

### `programme::poser_programme`, `modifier_programme`, `retirer_programme` — `programme.gerer` (D13, D154, D164)
- Ligne = niveau, série facultative (vide : toutes les séries), matière du catalogue national,
  coefficient > 0, heures ≥ 0, type de salle exigé facultatif.
- Cycle du niveau proposé par l'école (BD par clé composite + cœur) ; série du niveau
  (`SERIE_HORS_NIVEAU`) ; niveau sans série (`NIVEAU_SANS_SERIE`). Une seule ligne par niveau,
  série et matière (`MATIERE_DEJA_AU_PROGRAMME`, BD).
- Retirer : refusé si la matière est attribuée dans une classe (`MATIERE_ATTRIBUEE`). La ligne
  est verrouillée pendant le contrôle ; une attribution simultanée attend puis la voit retirée.

### `classes::creer_classe`, `modifier_classe` — `classe.gerer` (D14, D16, D177)
- Niveau (cycle proposé), **calendrier du cycle déjà ouvert** (`CALENDRIER_MANQUANT` ; BD par
  clé composite), série obligatoire si le niveau en a (`SERIE_REQUISE`, BD par déclencheur),
  interdite sinon. Nom unique dans l'année sans tenir compte des majuscules
  (`CLASSE_NOM_DEJA_UTILISE`, BD). Salle de l'école (`SALLE_INCONNUE`), titulaire de l'école
  et actif (`ENSEIGNANT_INCONNU`, `ENSEIGNANT_INACTIF`).
- Modifier : nom, salle, titulaire, sans recréer la classe. Nom proposé : lecture `nom_propose`.

### `classes::attribuer`, `retirer_attribution` — `classe.gerer` (D15)
- La ligne de programme est de la même année et du même niveau que la classe
  (`PROGRAMME_AUTRE_ANNEE`, `PROGRAMME_AUTRE_NIVEAU` ; BD par clés composites), pour toutes les
  séries ou celle de la classe (`PROGRAMME_AUTRE_SERIE`, BD par déclencheur) ; enseignant actif.
- Matière déjà attribuée : **remplacement** (même attribution, autre enseignant ; l'historique
  reste dans l'auteur de chaque évaluation). Deux attributions simultanées n'en créent qu'une.
- Retirer : suppression logique, version exigée.

### Lectures — `annee::lecture`
- `annees`, `calendriers` (avec leurs périodes, dans l'ordre), `programme`, `classes`,
  `nom_propose` (« 11ème Année SM A », D177), `programme_de_la_classe_vue` : une ligne par
  matière (celle de la série l'emporte, D154), avec l'enseignant attribué, et **les matières
  sans enseignant**.
- **[VALIDÉE le 2026-12-20]** Lisibles par tout membre de l'école (au moins une permission).

### Retrait du rôle enseignant — `acces::retirer_affectation` (point laissé ouvert en 6b)
- **[VALIDÉE le 2026-12-20]** Refusé quand le compte est lié à une fiche enseignant active
  (`ROLE_ENSEIGNANT_LIE`) : il se connecterait sans voir ses classes. Règle de la référence
  (`verifier_enseignant`) appliquée dans l'autre sens ; retirer ou délier la fiche d'abord.

## Hypothèses et adaptations de T1 (hypothèses validées par le porteur du projet le 2026-12-20)
- **[VALIDÉE le 2026-12-20]** Lectures de l'année ouvertes à tout membre de l'école.
- **[VALIDÉE le 2026-12-20]** Rôle enseignant non retirable d'un compte lié à une fiche active.
- **[VALIDÉE le 2026-12-20]** Au moins un jour de cours par semaine (6 jours de repos au plus).
- **[ADAPTATION]** `heures_semaine` en `numeric(5,2)` comme les autres nombres (DATA_MODEL
  disait `numeric(4,1)`) : un seul type de nombre décimal, sans arrondi silencieux.
- **[ADAPTATION]** Le cycle est recopié dans le programme et la classe pour que la base
  garantisse elle-même « cycle proposé par l'école » et « calendrier du cycle ouvert »
  (clés composites) au lieu d'un déclencheur.

## Tranche T1 — scolarité (module `coeur::scolarite`)

Commun : mêmes règles que l'organisation de l'année (année lue et verrouillée en partage,
`ANNEE_CLOTUREE` en base, rejeu, `ecole_id` du contexte). **Une école ne voit un élève que par
une inscription chez elle, et jamais les tuteurs d'une autre école** (D19, D24) : toutes les
lectures et recherches partent des inscriptions de l'école.

### `inscrire` — `eleve.gerer` (D17, D85, D86, D96, D97, D25 ; référence `inscrire`)
- Élève **nouveau** (état civil : nom, prénom, sexe obligatoires ; date et lieu de naissance,
  noms du père et de la mère facultatifs, D20) ou **déjà connu de l'école** (une inscription
  chez elle, toute année : `ELEVE_INCONNU` sinon ; fiche fusionnée : `ELEVE_FUSIONNE`).
- Sans date de naissance : inscrit quand même, avec l'avertissement « à compléter pour les
  examens ». Date dans le futur : `DATE_NAISSANCE_FUTURE` ; avant 1950 : refusée (point 5 validé).
- Niveau (cycle proposé par l'école), série obligatoire si le niveau en a (D16), date d'entrée
  dans l'année (début de l'année par défaut ; `DATE_HORS_ANNEE`, BD), redoublant.
- **Une seule inscription en cours par élève et par année dans l'école** (`ELEVE_DEJA_INSCRIT`,
  BD). Entre deux écoles, ce sera détecté par le cloud (T3), pas refusé (D-009).
- **Matricule d'école** (D85, D86) : celui que l'élève a déjà dans l'école, sinon
  `<année d'entrée>-<numéro sur 4 chiffres>` (`2026-0451`), pris par un compteur que la base
  verrouille : deux secrétariats n'obtiennent jamais le même numéro. Jamais réutilisé.
- Élève connu : ses **tutelles de la dernière inscription dans l'école sont reconduites** (D25).
- Pas de classe : elle vient à la répartition (D96).

### `modifier_eleve` — `eleve.gerer`
- État civil corrigé (version exigée), clé de recherche recalculée. Élève connu de l'école seulement.

### `quitter` — `eleve.gerer` (D22 ; référence `changer_le_statut`)
- Inscription en cours → `transfere` (départ vers une autre école), `abandon` ou `exclu`, **daté**
  (`DATE_SORTIE_MANQUANTE`), dans l'année et pas avant l'entrée. Rien ne s'efface : la classe et
  les notes restent. Une inscription close ne change plus (`INSCRIPTION_CLOSE` : « pour un retour,
  réinscrire l'élève »). Les numéros d'homonymes de sa classe sont recalculés.
- **Sans version attendue** [ADAPTATION] : le recalcul des homonymes change la version des autres
  élèves de la classe ; exiger la version ferait refuser à tort le second de deux départs
  simultanés. L'état suffit (seule une inscription en cours part).
- Verrous : la classe (`FOR UPDATE`), puis l'inscription, puis l'année en partage. Cet ordre est
  le même partout ; sans le verrou de classe, deux départs simultanés laissent un numéro faux
  (contre-épreuve).

### Tuteurs et tutelles — `eleve.gerer` (D23, D24, D25, D75, D146)
- `creer_tuteur`, `modifier_tuteur` : nom, prénom, téléphone guinéen, profession ; propre à l'école.
- `rattacher_tuteur` (inscription, tuteur, lien, contact principal, accès au portail) : un tuteur
  une fois par inscription (`TUTEUR_DEJA_RATTACHE`, BD) ; **un seul contact principal**
  (`CONTACT_PRINCIPAL_DEJA_DESIGNE`, BD). Accès au portail : par défaut, celui du contact principal.
- `designer_contact_principal` : change le contact principal en une opération.
- `regler_acces_portail` : ouvre ou ferme le portail à un tuteur pour cette inscription (D75).
- `detacher_tuteur` **[VALIDÉE le 2026-12-20]** : retire un tuteur rattaché par erreur (marqué supprimé) ; le
  contact principal d'un élève déjà placé ne se retire pas (`CONTACT_PRINCIPAL_REQUIS`, D146).
- Toutes : inscription verrouillée, année ouverte, élève encore inscrit (`ELEVE_PARTI`) ; tuteur
  de l'école (`INTROUVABLE` sinon) ; tutelle existante (`TUTELLE_INCONNUE`).

### Répartition — `repartition.gerer` (D87, D88, D96, D97, D146 ; référence `repartition.py`) — sous-étape S2

#### `placer` et `placer_plusieurs`
- `placer` (une inscription, une classe) ; `placer_plusieurs` (une liste de couples inscription →
  classe, par exemple une proposition confirmée) : **une transaction, succès partiel** : ce qui
  peut être placé l'est, les autres reviennent avec leur refus, élève par élève.
- Garde-fous : inscription de l'école, en cours (`ELEVE_PARTI`) ; classe de l'école
  (`INTROUVABLE`), de la même année (`CLASSE_AUTRE_ANNEE`), du même niveau
  (`CLASSE_AUTRE_NIVEAU`), de la même série (`CLASSE_AUTRE_SERIE`) — la base les tient aussi ;
  **contact principal désigné** (`CONTACT_PRINCIPAL_MANQUANT`, D146) ; pas déjà dans cette classe
  (`DEJA_DANS_LA_CLASSE`). Placer ailleurs un élève déjà réparti le déplace (D97 : tant qu'il n'y
  a ni note ni absence ; ce contrôle viendra avec T2 et T4).
- Salle trop petite pour l'effectif : **avertissement**, jamais un refus (D97).
- Numéros d'homonymes recalculés dans la nouvelle classe et dans l'ancienne (D87, D88).
- Verrous : toutes les classes touchées (nouvelles et anciennes), dans l'ordre des identifiants,
  puis les inscriptions, puis l'année en partage. Un élève déplacé entre la lecture et le verrou : sa
  nouvelle classe est verrouillée à son tour et l'opération continue (pas de refus « modifiée
  entre-temps » ; un interblocage éventuel est rejoué). De même pour `quitter`.
- L'ordre de la demande fixe l'ordre de répartition (numéros d'homonymes, D88).

#### `retirer_de_la_classe`
- L'inscription redevient non répartie ; numéros de l'ancienne classe recalculés.

#### `proposer_repartition` (lecture : n'écrit rien) — **règles du porteur du projet, 2026-12-20**
- Pour un niveau (et une série) : les inscrits non répartis, vers les classes de ce niveau (toutes,
  ou celles choisies). Les élèves déjà placés comptent dans les classes.
- **Effectifs égaux à un près** : aucune classe ne dépasse sa part égale (élèves déjà placés et
  à placer, divisés par le nombre de classes, arrondi au-dessus). Dans cette limite, les critères
  choisissent la classe ; à égalité, la moins remplie, puis l'ordre des classes.
  **[ADAPTATION]** la référence prend toujours la moins remplie d'abord : les critères qui
  regroupent n'auraient presque jamais d'effet.
- **Critères combinables, classés par priorité** par la direction :
  1. `filles_garcons` : autant de filles que de garçons ;
  2. `redoublants` : redoublants répartis entre les classes ;
  3. `age_melanger` ou `age_regrouper` (année de naissance ; sans date : non compté) ;
  4. `ancienne_classe_melanger` ou `ancienne_classe_garder` (classe de l'année précédente dans
     l'école) ;
  5. `fratrie_separer` ou `fratrie_regrouper` (frères et sœurs : un tuteur en commun cette année).
- **Alphabétique** : toujours **en dernier**. Les élèves sont pris par ordre alphabétique et
  distribués **un par ci, un par là** (comme des cartes) : sans autre critère, A va en classe 1,
  B en 2, C en 3, D en 1…
- **Choix imposés** (appliqués avant tout) : tel élève dans telle classe ; deux élèves ensemble ;
  deux élèves jamais ensemble.
- **Effectif maximum** facultatif par classe : un élève qui ne trouve plus de place reste non
  réparti, avec la raison (`PLUS_DE_PLACE`). Un « jamais ensemble » impossible à tenir : la raison
  `SEPARATION_IMPOSSIBLE`.
- Élèves sans contact principal : non proposés (`CONTACT_PRINCIPAL_MANQUANT`, D146).
- Aucune classe du niveau (ou une classe choisie d'un autre niveau) : `AUCUNE_CLASSE`.
- Résultat : les couples proposés, et les élèves non placés avec leur raison. La direction
  ajuste, puis confirme avec `placer_plusieurs`.
- Plus tard (T2) : `niveau_scolaire` (moyennes de l'année précédente).

#### `effectifs` (lecture)
- Par année : inscrits, répartis, non répartis, filles, garçons ; par classe (effectif, filles,
  garçons, capacité de la salle, dépassement) ; départs par motif.

### Doublons et fusion, portée école — `eleve.fusionner_local` (D91 à D95bis ; référence `core/doublons.py`, `data/doublons.py`) — sous-étape S3

Le logiciel **propose**, une personne décide : jamais de fusion automatique (D94).

#### Ressemblance (domaine, D94, D95bis)
- Nom **et** prénom identiques (sans accents ni majuscules), **plus** au moins un autre élément
  concordant : date de naissance, lieu de naissance, nom du père, nom de la mère. Le nom seul ne
  propose rien (homonymes, D87).
- Deux dates de naissance renseignées et **différentes** : deux enfants, la paire n'est jamais
  proposée. Une fiche sans date reste comparable.
- `quasi_certain` : même date **et** un autre élément ; sinon `possible`.
- Une paire s'écrit toujours dans le même ordre (plus petit identifiant d'abord).

#### `inscrire` (complément)
- Un nouvel élève qui ressemble à un élève de l'école : avertissement `DOUBLON_POSSIBLE` avec le
  matricule de l'autre fiche. L'inscription passe : c'est l'école qui juge.

#### `rechercher_doublons`
- Compare les élèves de l'école (toutes années), écrit les paires nouvelles `a_examiner`, met à
  jour le niveau d'une paire encore à examiner. Une paire **fusionnée** ne revient jamais ; une
  paire **écartée**, seulement si l'état civil a changé et qu'un élément **de plus** concorde
  (B51, D-112) : elle redevient `a_examiner`. Une paire à examiner qui ne se ressemble plus (date
  corrigée, inscription annulée) est retirée. Deux recherches simultanées n'écrivent pas deux fois
  la même paire (index unique, `ON CONFLICT`). Rend les paires à examiner, les quasi certaines
  d'abord. Seules les fiches qui partagent leur nom complet sont lues (D-054).
- `paires_a_trancher` : la même comparaison sans rien écrire, pour la carte d'« Aujourd'hui ».

#### `ecarter_doublon`
- Deux enfants différents : `ecarte`, avec qui et quand. Déjà tranchée : `DOUBLON_DEJA_TRANCHE`.

#### `fusionner_eleves`, `reunir_fiches`, `essayer_reunion` (D92, D94, D95, D-020, D-112) — `scolarite::fusion`
- `fusionner_eleves` part d'une paire proposée (`doublon`) ; `reunir_fiches` de deux fiches, proposées
  ou **choisies à la main** **[ADAPTATION de D-020]** ; `essayer_reunion` fait tout, vérifie les
  contraintes, puis défait tout : l'écran dit ce qui se passera, refus compris, sans rien écrire.
- Possible sur place seulement si **aucune des deux fiches n'a de matricule national**
  (`MATRICULE_NATIONAL_PRESENT`, l'administrateur de la plateforme, D91) ni d'inscription dans
  une autre école (`INSCRIT_AILLEURS`) ; pas les deux connues d'une autre école, par un dossier reçu
  ou un exeat remis (`INSCRIT_AILLEURS`) **[ADAPTATION de D92]** ; dates de naissance pas
  différentes, et fiches qui se ressemblent (`FICHES_DIFFERENTES`) : à la main, un élément commun
  suffit, sauf le lieu seul ; pas déjà fusionnées (`ELEVE_FUSIONNE`) ; deux fiches distinctes
  (`MEME_FICHE`). Une paire écartée ne se réunit qu'en le sachant (`malgre_ecart`).
- Fiche gardée : celle qui a le matricule national, sinon celle qu'une autre école connaît sous cet
  identifiant, sinon la plus ancienne.
- État civil : ce que la personne choisit l'emporte ; sinon la valeur de la fiche gardée ; sinon
  celle de l'autre (un trou rempli vaut mieux qu'un trou).
- Les inscriptions de la fiche fusionnée passent sur la fiche gardée (toutes les années). Deux
  inscriptions **en cours** la même année (année clôturée comprise) : une seule reste, celle du
  relevé d'examen national, sinon **celle qui a le plus de notes** **[ADAPTATION de D-020]**, sinon
  celle qui a une classe, sinon la plus ancienne. L'autre est mise de côté (suppression logique)
  avec toute sa chaîne de changements de classe (D33), ses notes, dispenses, absences, bulletins,
  distinctions, conduite, décision, résultats d'examen blanc et tutelles.
- Ce qui est **à l'enfant** passe sur la ligne gardée : incidents (une fois chacun), conseils,
  sanctions, dossiers reçus avec leurs notes et absences, relevés, dérogations, frais ; et les tuteurs
  qu'elle n'a pas (la même personne n'est pas reprise deux fois : même téléphone et même nom, ou
  deux fois le père, deux fois la mère ; le contact principal seulement si la gardée n'en a pas).
  Un dossier reçu sur chacune des deux lignes de la même année : `DEUX_DOSSIERS_RECUS`, retirer celui
  qui est en trop dans « Recevoir un élève transféré », puis revenir.
- **Frais** : un seul de chaque type par an (D61) : celui qui est payé, sinon celui qui a une
  réduction, sinon celui de la ligne gardée, sinon le plus ancien. Payés tous les deux :
  `FRAIS_PAYES_DEUX_FOIS`, avec le reçu à annuler et la fiche où l'encaisser de nouveau (un reçu ne
  bouge jamais, D66). Un élève revenu qu'on avait inscrit comme un nouveau : son frais d'inscription,
  ni payé ni réduit, laisse la place à la réinscription (D-098) ; payé, il reste et la
  réinscription n'est pas demandée.
- Même examen national, même dérogation des deux côtés : une fois. Matricule : celui de la fiche
  gardée reste ; sans matricule, elle prend celui de l'autre ; le second est marqué supprimé, mais
  `rechercher_eleves` trouve encore l'élève avec lui (D95). Compte élève : celui de la fiche gardée,
  sinon l'autre, avec son rattachement ; l'écarté est détaché et nommé dans la trace (D95).
- **[VALIDÉE le 2026-12-20]** Années clôturées : la base n'y accepte ces mouvements que pendant une
  fusion (`pigment.fusion`, local à la transaction) : changer d'élève ou de ligne, ou **seulement**
  mettre de côté (`outil_mis_de_cote` : rien d'autre que `deleted_at` ne change).
- La fiche fusionnée n'est jamais effacée : `fusionnee_dans_id` (D94) ; celles déjà fusionnées dans
  elle sont redirigées vers la fiche gardée : jamais de chaîne. Trace `fusion_eleve` : valeurs
  choisies, tout ce qui a bougé table par table, et l'état civil des deux fiches juste avant, pour que
  l'administrateur de la plateforme puisse défaire (D93, avec le cloud).
- Verrous : les deux fiches (ordre des identifiants), la paire, les classes, les inscriptions, les
  frais (ordre de la caisse). `inscrire` un élève connu verrouille sa fiche en partage : une
  inscription simultanée attend la fusion, puis est refusée (`ELEVE_FUSIONNE`).
- **Au cloud** : la fiche fusionnée, qui n'a plus d'inscription, reste modifiable par l'école qui l'a
  fait naître tant qu'aucune autre n'y a inscrit l'élève (`a_l_ecole`, D-055).
  Si l'élève est inscrit dans une autre école, que celle-ci ne connaît pas encore, le cloud refuse de
  fermer sa fiche (`inscrit_ailleurs`) : les années de l'école passent, l'autre école garde son élève.

#### L'écran « Fiches en double » (B51, D-112) — `vues::doublons`, `eleve.fusionner_local`
- `ecran_doublons(vue)` : cherche, puis trois cartes (`a_trancher`, `reunies`, `differents`), classe,
  texte (matricule, même ancien), pages. `comparer_fiches([a, b])` : les deux fiches, la gardée
  d'abord, élément par élément (`pareil`, `a_choisir`, `complete`), leurs années, leurs contacts, et
  la suite en phrases ou le refus. `reunir(vue, demande)`, `separer(vue, [a, b])` : le geste, puis la
  liste relue.
- `EleveTrouve` s'ouvre aussi à `eleve.fusionner_local` (`CHERCHEURS`).

### Clôture de l'année (complément de `cloturer_annee`)
- Refusée tant qu'une inscription en cours n'est dans aucune classe (`INSCRIPTIONS_NON_REPARTIES`,
  avec le nombre). La condition sur les décisions de fin d'année viendra avec T2.

### Lectures — `scolarite::lecture`
- `inscriptions` (année ; toutes, non réparties, ou une classe ; liste de classe par ordre
  alphabétique), `rechercher_eleves` (nom sans accents ni majuscules, ou matricule ; élèves de
  l'école seulement), `tuteurs` (recherche dans l'école), `tutelles` (d'une inscription),
  `effectifs` (inscrits, répartis, non répartis, filles, garçons, par classe avec dépassement,
  départs par motif sans compter les changements de classe) — `effectifs` avec S2.
- **[VALIDÉE le 2026-12-20]** Lectures nominatives réservées à `eleve.gerer` ou `repartition.gerer` ; les
  listes des enseignants (classes de leurs attributions) viendront avec T2.

## Hypothèses et adaptations de la scolarité
- **[VALIDÉE le 2026-12-20]** Un élève « connu » s'inscrit s'il a déjà une inscription dans l'école ; un élève
  venu d'une autre école arrivera par la synchronisation (T3) ou est saisi comme nouveau, puis
  rapproché par la détection des doublons.
- **[VALIDÉE le 2026-12-20]** Lectures nominatives : `eleve.gerer` ou `repartition.gerer`.
- **[ADAPTATION]** `inscription.reparti_le` (date de répartition, à la microseconde) fixe l'ordre
  des numéros d'homonymes « dans l'ordre de répartition » (D88) ; la référence prenait la date
  d'inscription.
- **[ADAPTATION]** `inscription.cycle_id` recopié, pour que « cycle proposé » soit une clé composite.
- **[ADAPTATION]** Changement de classe après des notes : en T2.
- **[ADAPTATION]** `quitter` sans version attendue (voir plus haut).
- **[VALIDÉE le 2026-12-20]** `detacher_tuteur` (absent de la référence).
- **[VALIDÉE le 2026-12-20]** `designer_contact_principal` en une opération (la référence dit « le changer
  d'abord » sans service dédié).

### Sous-étape S4 — import des élèves (Q5, D-009 ; référence P7 `core/import_eleves.py`, `data/imports.py` ; D-027)

> Repris et élargi en B48 (D-108, en fin de document) : fichiers acceptés, corrections, élèves déjà connus, annulation.

Deux temps, **le même fichier envoyé deux fois** : le contrôle lit et juge sans rien écrire ;
l'import relit et rejuge le fichier reçu (c'est lui qui fait foi), puis écrit.

#### `controler_import(ctx, demande) -> RapportImport` — `eleve.gerer` (lecture)
- Demande : `annee`, `nom_fichier`, `contenu` (octets), `niveau_par_defaut`.
- Fichier : `.xlsx`/`.xlsm` (première feuille) ou CSV (UTF-8 avec ou sans BOM, sinon
  Windows-1252 ; séparateur `;` ou `,` deviné sur la première ligne). Au plus **5 Mio**.
  Refus : `FICHIER_TROP_GROS`, `FICHIER_ILLISIBLE`, `FICHIER_VIDE`, `COLONNES_ESSENTIELLES`
  (ni nom ni prénom reconnus).
- Colonnes reconnues quelle que soit leur orthographe (accents, majuscules, apostrophes) :
  nom, prénom, sexe, date de naissance, lieu, niveau, classe, option (série), tuteur (ou père,
  mère, parent…), téléphone, matricule, redoublant. Les autres sont listées comme ignorées.
- Par ligne : erreurs (la ligne ne sera pas importée) et avertissements (elle le sera) ;
  **toutes** les lignes sont lues, une erreur n'arrête pas la lecture.
  - Erreurs : nom ou prénom manquant ; niveau manquant ou inconnu ; niveau d'un cycle que
    l'école ne propose pas ; option inconnue ; **sexe manquant ou illisible**
    **[ADAPTATION]** (le sexe est obligatoire chez nous, facultatif dans la référence) ;
    élève **déjà inscrit cette année** (même nom, prénom et date de naissance)
    **[HYPOTHÈSE]** : relancer le même fichier n'inscrit personne deux fois.
  - Avertissements : date illisible ou absente ; même enfant déjà plus haut dans le fichier ;
    tuteur sans téléphone ; téléphone illisible (le tuteur est créé sans) ; classe inconnue
    cette année (inscrit sans classe) ; un élève du même nom déjà inscrit cette année sans date
    pour trancher ; matricule de l'ancien fichier non repris (l'école numérote) **[HYPOTHÈSE]**.
- Dates : `jj/mm/aaaa`, `jj-mm-aaaa`, `aaaa-mm-jj`, `jj/mm/aa`, `jj.mm.aaaa`, et les dates
  d'Excel. Sexe : F, fille, féminin, femme… ; M, G, garçon, masculin, homme…

#### `importer_eleves(ctx, demande, date_entree) -> ResultatImport` — `eleve.gerer`, et `repartition.gerer` pour placer
- Rejuge le fichier ; écrit les lignes sans erreur, en **une seule transaction**, chaque ligne
  sous un point de reprise (`SAVEPOINT`) : une ligne refusée à l'écriture (ex. date de
  naissance impossible) est défaite seule et rapportée ; une panne défait tout
  **[ADAPTATION]** (la référence écrit ligne par ligne : une coupure laissait un import à
  moitié fait, et le relancer créait des doublons).
- Par ligne : `inscrire` (matricule, doublon potentiel signalé, D85, D95) ; tuteur : une fiche
  et une tutelle, contact principal ; le lien est « père » ou « mère » si la colonne s'appelle
  ainsi, « tuteur » sinon ; **la même personne** (même nom et même téléphone) dans le fichier
  ou déjà dans l'école répond de ses enfants sous **une seule fiche** ; sans téléphone, deux
  homonymes ne sont jamais confondus (nouvelle fiche) **[HYPOTHÈSE]** ; nom en une colonne :
  le dernier mot est le nom, le reste le prénom (comme la référence).
- Deux imports de la même année passent l'un après l'autre (verrou consultatif de l'année) :
  le second voit les élèves du premier comme déjà inscrits.
- Placement en classe à la fin, en une fois (`placer_plusieurs`, mêmes règles : contact
  principal exigé, niveau et série de la classe) ; un refus de placement laisse l'élève inscrit
  sans classe, avec le motif. Sans `repartition.gerer`, personne n'est placé (message).
- Résultat : inscrits, placés, ignorés, et un message par ligne laissée ou incomplète.

#### Hypothèses de S4

> **Validées par le porteur du projet le 2026-12-21.**

Déjà inscrit = erreur ; même personne = une seule fiche de tuteur ; matricule de l'ancien
fichier non repris ; sexe obligatoire **[ADAPTATION]** ; une transaction **[ADAPTATION]**.

## Tranche T2 — évaluations (module `coeur::evaluation`)

Modèle : `DATA_MODEL.md` § 9 (D-021). Référence : `core/evaluation.py`, `core/moyennes.py`,
`data/evaluation.py`.

### Sous-étape E1 — pondérations, évaluations, notes

#### `ponderer` — `calendrier.gerer` (D28)
- Entrée : année, cycle (code), type d'évaluation (code), poids (« 2 », « 1,5 »).
- Pose ou change le poids (une ligne par calendrier et type) ; année ouverte.
- `retirer_ponderation` : refusé si une évaluation qui compte utilise ce type dans ce
  calendrier (`PONDERATION_UTILISEE`).
- Reconduction : `ouvrir_calendrier` recopie les poids du même cycle l'année précédente (D-021).

#### `creer_evaluation` — `evaluation.gerer_siennes` ou `evaluation.gerer_toutes` (D30)
- Entrée : attribution, type (code), libellé, date, note sur (« 20 »), compte dans la moyenne.
- La **période se déduit de la date** (période du calendrier du cycle de la classe qui la
  contient) **[ADAPTATION]** : la référence la demande en plus de la date, puis vérifie
  qu'elles concordent. Sans période : `EVALUATION_HORS_PERIODE`.
- Refus : période clôturée (`PERIODE_CLOTUREE`), type sans poids si l'évaluation compte
  (`TYPE_NON_PONDERE`), « siennes » sur l'attribution d'un collègue (`INTERDIT`).
- `enseignant_id` = enseignant **actuel** de l'attribution ; il ne change plus (D30).
- **[ADAPTATION]** Aucune ligne « non saisie » n'est créée d'avance (la référence en crée une
  par élève) : la feuille de notes liste les élèves de la classe, une note absente est « non
  saisie ». Ainsi seule une vraie note empêche de refaire la répartition (D97).

#### `modifier_evaluation`, `supprimer_evaluation`
- Modifier (version) : libellé, date (dans la **même** période), note sur (pas en dessous
  d'une note déjà saisie : `NOTE_HORS_BAREME`), compte dans la moyenne.
- Supprimer : seulement sans note saisie (`EVALUATION_NOTEE`) ; suppression logique.

#### `saisir_notes` — mêmes droits (D31, D32, D53, D54)
- Entrée : évaluation, lignes `(inscription, statut, valeur, version attendue)`.
- **Succès partiel** (référence : « on écrit ce qui est bon, et on rend les autres avec leur
  motif ») : `Bilan { enregistrees, refus: [(inscription, code, message)] }`.
- Par ligne : élève de la classe de l'évaluation (`ELEVE_AUTRE_CLASSE`), inscrit à la date
  (`NOTE_HORS_INSCRIPTION`), valeur seulement si « notée », entre 0 et note sur
  (`NOTE_HORS_BAREME`, `VALEUR_REQUISE`, `VALEUR_INTERDITE`) ; `absent_justifie` et
  `dispense` refusés jusqu'à T4 (`JUSTIFICATION_INCONNUE`, `DISPENSE_INCONNUE`, D-021) ;
  version différente (`MODIFIEE_ENTRE_TEMPS`) ; demande en double (`DEMANDE_EN_DOUBLE`).
- « Non saisie » efface la note (suppression logique).
- Période clôturée : tout est refusé (`PERIODE_CLOTUREE`), la réouverture viendra en E2.
- Garanti par la base : valeur et statut cohérents, barème, classe, dates, période ouverte,
  une seule note par élève et évaluation, justifications refusées.

#### Répartition (complément)
- Un élève qui a des notes dans sa classe ne se déplace plus ni ne se retire
  (`INSCRIPTION_NOTEE`, D97) : le changement de classe avec notes viendra en E3. La base le
  garantit (une inscription notée ne change ni de classe ni ne se supprime).
- Une attribution qui a des évaluations ne se retire pas (`ATTRIBUTION_EVALUEE`) ; le
  remplacement de l'enseignant reste permis.

#### Lectures
- `evaluations` (classe, période facultative) ; `feuille_de_notes` (élèves de la classe à
  la date, notes et versions, ordre alphabétique) ; mêmes droits.
- `moyennes_provisoires` (classe, période ; droits : D-085 point 1) : par élève, moyenne
  de chaque matière, moyenne générale, rang, mention, et notes non saisies — calculées à la
  demande, jamais stockées (D29). Les notes comptées sont celles de la chaîne d'inscriptions
  de l'élève dans l'année (D33).

#### Hypothèses E1
- `moyennes_provisoires` étaient réservées à `evaluation.gerer_toutes` **[HYPOTHÈSE]** ;
  remplacé en B26 par la règle des bulletins (D-085 point 1).

### Sous-étape E2 — clôture, bulletins, appréciations, distinctions, réouverture

Verrou commun : tout ce qui change l'état d'une période (clôture, réouverture ouverte ou
fermée) verrouille la ligne `calendrier_periode` en écriture (`FOR NO KEY UPDATE`) ; toute
écriture d'évaluation, de note ou de distinction la verrouille en partage. Une clôture attend
donc les saisies en cours, et les saisies suivantes voient la période clôturée.

#### `preparer_cloture` — `periode.cloturer` (lecture)
- Entrée : période (du calendrier). Rend les notes « non saisie » par classe et matière, et le
  nombre d'élèves qui recevront un bulletin. N'écrit rien.

#### `cloturer_periode` — `periode.cloturer` (D43, D44, D45, D-021)
- Entrée : période, `confirmer` (booléen).
- Refus : année clôturée (`ANNEE_CLOTUREE`), période déjà clôturée (`PERIODE_CLOTUREE`) ;
  notes non saisies sans confirmation (`NOTES_NON_SAISIES`, avec le nombre) — la référence
  demande de « confirmer pour clôturer malgré tout ».
- Écrit : `cloturee = vrai`, puis pour **chaque classe du cycle** un bulletin par élève
  présent dans la classe **à la date de fin de la période** (entré au plus tard ce jour, sorti
  au plus tôt ce jour), avec ses lignes par matière ; valeurs **copiées** (base, moyennes
  arrondies, rangs, effectif classé, moyennes de classe, mention, distinction, nom de
  l'enseignant actuel de chaque matière). Même calcul que les moyennes provisoires.
- Résultat : nombre de bulletins, notes non saisies signalées.
- **[HYPOTHÈSE]** La clôture est permise avant la date de fin (conseil de classe quelques
  jours avant) ; l'ordre des périodes n'est pas imposé.
- **[ADAPTATION]** Les compteurs d'absences, retards, conduite et exclusion du bulletin de la
  référence viendront avec T4 et T7 (colonnes ajoutées alors, pas d'avance).

#### `apprecier_bulletin`, `apprecier_matiere` — `bulletin.apprecier_siennes` ou `_toutes`
- Générale : le **titulaire** de la classe du bulletin ; matière : l'enseignant **actuel** de
  la matière dans cette classe. Texte vide = effacé. Version vérifiée.
- Refus : bulletin annulé (`BULLETIN_ANNULE`), année clôturée (`ANNEE_CLOTUREE`).
- Base : seules les appréciations (et la copie de la distinction, le statut valide → annulé)
  changent sur un bulletin (`BULLETIN_FIGE`).
- Appréciation **proposée** d'après la mention (champ de lecture), jamais écrite d'office.
  **[HYPOTHÈSE]** Les phrases sont dans le référentiel national `evaluation.json`.

#### `accorder_distinction`, `retirer_distinction` — `distinction.accorder` (D160)
- Entrée : inscription, période, type (`encouragements`, `felicitations`,
  `tableau_honneur`), motif facultatif. Une par élève et période : accorder de nouveau
  change le type.
- Élève réparti dans une classe du cycle de la période (`DISTINCTION_HORS_CLASSE`).
- **[HYPOTHÈSE]** Permise avant ou après la clôture, tant que l'année est ouverte : si un
  bulletin valide existe, sa copie est mise à jour ; jamais automatique.

#### `rouvrir_periode` — `reouverture.ouvrir`, verrouillée au directeur (D43, D46)
- Entrée : période, classe, motif (obligatoire).
- Refus : période non clôturée (`PERIODE_NON_CLOTUREE`), classe d'un autre cycle ou d'une
  autre année (`CLASSE_AUTRE_CYCLE`), réouverture déjà en cours (`REOUVERTURE_EN_COURS`),
  année clôturée.
- Écrit : bulletins valides de la classe pour cette période **annulés** (et ceux des élèves
  venus de cette classe vers une autre classe de l'école, D46 (2)), puis la réouverture.
- Pendant la réouverture : évaluations et notes de **cette classe** de nouveau permises.

#### `fermer_reouverture` — `reouverture.fermer` (D46)
- Refus : déjà fermée (`REOUVERTURE_FERMEE`).
- Écrit : fermeture, puis **nouveaux bulletins** pour les élèves dont le bulletin a été
  annulé (rangs recalculés dans leur classe ; les autres classes ne bougent pas).
- **[HYPOTHÈSE]** Les appréciations du bulletin annulé sont reprises sur le nouveau.
- Décisions de fin d'année à revoir : signalées en E3 (elles n'existent pas encore).

#### Lectures
- `bulletins(classe, periode)` : bulletins valides de la classe, ordre alphabétique ;
  `bulletin(id)` : détail avec lignes et appréciation proposée. **[HYPOTHÈSE]** Lisibles avec
  `bulletin.apprecier_toutes` ou `periode.cloturer`, ou `bulletin.apprecier_siennes` pour une
  classe où l'on enseigne ou dont on est titulaire.
- `reouvertures(periode)` : réouvertures de la période, en cours d'abord.

### Sous-étape E3 — fin d'année

#### `preparer_decisions` — `decision.gerer` (lecture ; D34, D42, D44)
- Entrée : classe. Pour chaque élève inscrit dans la classe : moyenne annuelle (point 5 de la
  référence : `Σ poids × moyenne générale / Σ poids` sur ses bulletins **valides** avec une
  moyenne, de toute la chaîne d'inscriptions de l'année, rapprochés par période nationale ;
  poids du calendrier de la classe), rang annuel (ex æquo, non classés exclus), décision
  existante, et une **proposition** :
  - niveau suivant : le niveau d'ordre suivant dans le cycle, sinon le premier niveau du cycle
    suivant ; aucun après la terminale ;
  - **[HYPOTHÈSE]** décision proposée : `en_attente_examen` pour le dernier niveau du primaire,
    du collège et du lycée (CEE, BEPC, BAC) ; ailleurs `admis` si la moyenne annuelle atteint
    la moitié de la base, `redouble` sinon ; rien sans moyenne. Jamais écrite d'office.

#### `decider` — `decision.gerer` (D34)
- Entrée : classe, date de décision, lignes `(inscription, décision, niveau suivant, série
  suivante, observation, version attendue)`. **Succès partiel** par ligne.
- Avant tout : toutes les périodes du calendrier de la classe clôturées et aucune réouverture
  en cours pour la classe (`PERIODES_NON_CLOTUREES`) **[HYPOTHÈSE]** : la moyenne annuelle
  serait incomplète.
- Par ligne : élève inscrit dans la classe (`ELEVE_AUTRE_CLASSE`) ; niveau suivant vide =
  proposé ; `redouble` = même niveau (`DECISION_INCOHERENTE` sinon) ; `en_attente_examen` =
  pas de niveau ; `admis` sans niveau seulement après la terminale (`NIVEAU_SUIVANT_REQUIS`) ;
  série obligatoire si le niveau suivant en a (`SERIE_REQUISE`, orientation) ; version
  (`MODIFIEE_ENTRE_TEMPS`) ; doublon (`DEMANDE_EN_DOUBLE`).
- Moyenne annuelle, rang annuel et base de notation **figés** à la décision.
- **Année clôturée** : seule une décision `en_attente_examen` passe à `admis` ou `redouble`
  (référence : « seule exception au verrouillage d'une année clôturée ») ; autre chose :
  `ANNEE_CLOTUREE`. Garanti aussi par la base.
- Permission : `decision.gerer` (directeur, censeur).

#### `fermer_reouverture` (complément, D46 (4))
- Rend aussi les **décisions à revoir** : celles des élèves des classes dont les bulletins
  ont été refaits (moyenne et rang annuels ont pu changer). Rien n'est changé d'office.

#### `cloturer_annee` (complément, D34, D97)
- Refus en plus : périodes non clôturées ou réouverture en cours
  (`PERIODES_NON_CLOTUREES`), inscription en cours sans décision (`DECISIONS_MANQUANTES`),
  avec le nombre. Garanti aussi par la base (déclencheur de l'année).

#### `proposer_reinscriptions`, `reinscrire` — `eleve.gerer` (D34, D25)
- Entrée : la nouvelle année. Les élèves inscrits en fin d'année précédente dans l'école
  (l'année d'avant par ses dates), avec la décision : niveau et série proposés (le niveau
  suivant), `redoublant` si la décision est `redouble`, déjà réinscrit ou non.
- `reinscrire(annee, inscriptions précédentes)` : une inscription par élève (le service
  `inscrire`, élève connu : même matricule, tutelles reconduites), **succès partiel**.
- Refus : sans décision (`SANS_DECISION`), en attente d'examen (`EN_ATTENTE_EXAMEN`), fin de
  scolarité (`FIN_DE_SCOLARITE`), plus les refus d'`inscrire` (déjà inscrit, cycle non proposé…).

#### `changer_de_classe` — `repartition.gerer` (D97, D21, R11)
- Entrée : inscription, classe, date du changement.
- Même année, même niveau, même série (`CLASSE_AUTRE_NIVEAU`, `CLASSE_AUTRE_SERIE`)
  **[HYPOTHÈSE]** : un changement de niveau est une autre opération.
- **Sans note** : simple déplacement (comme `placer`).
- **Avec des notes** : l'ancienne inscription passe à `transfere` avec la sortie la veille du
  changement ; une nouvelle inscription, reliée (`inscription_origine_id`), entre ce jour-là
  dans la nouvelle classe ; tutelles reconduites, matricule inchangé. Les notes restent sur
  l'ancienne ; le bulletin de la nouvelle classe compte celles de toute la chaîne (D33).
- Refus : note sur une évaluation datée du jour du changement ou après
  (`NOTES_APRES_CHANGEMENT`) ; une période clôturée finit ce jour-là ou après
  (`PERIODE_CLOTUREE`) **[HYPOTHÈSE]** : ses bulletins supposent l'ancienne classe ; date hors
  de l'année ou avant l'entrée (`DATE_INVALIDE`).

#### Répartition : critère « niveau scolaire » (D-019)
- `niveau_melanger` (forts et faibles répartis) et `niveau_regrouper` (classes de niveau).
- Niveau d'un élève : la moyenne annuelle de sa **dernière décision** dans l'école, en
  pourcentage de la base ; **[HYPOTHÈSE]** trois groupes : moins de 50 %, de 50 à 70 %, 70 %
  et plus (seuils des mentions « passable » et « bien ») ; sans décision, le critère ne joue
  pas pour lui.

#### Précisions de la mise en œuvre de E3 (hypothèses : D-023)
- `decider` : refus en plus `NIVEAU_INCONNU`, `SERIE_INCONNUE` (série d'un autre niveau),
  `DATE_INVALIDE` (date hors de l'année ; après la clôture, le résultat d'examen peut tomber
  après la fin de l'année). Un admis va au niveau indiqué s'il est donné (saut de classe),
  jamais au sien. Verrous : année, périodes du calendrier et inscriptions de la classe en
  partage, décisions pour modification.
- `fermer_reouverture` rend `Fermeture { bulletins, decisions_a_revoir }`.
- `changer_de_classe` : refus en plus `NON_REPARTI`, `ELEVE_PARTI`, `DEJA_DANS_LA_CLASSE`,
  `CLASSE_AUTRE_ANNEE` ; un élève noté change au plus tôt le lendemain de son entrée
  (`DATE_INVALIDE`). Verrous : les classes, puis l'inscription (une saisie de note attend),
  puis l'année et les périodes du cycle en partage.
- `reinscrire` : chaque élève dans sa propre transaction (celle d'`inscrire`) ; refus en plus
  `DEMANDE_EN_DOUBLE`, `INTROUVABLE` (pas inscrit en fin d'année précédente).

## Tranche T3 — synchronisation (crate `synchro`, D-024)

### Sous-étape Y1 — paquets et application (d'une base à l'autre)
Reprend D36, D37, D38, D39, la section 11 et T12 de la référence. Pas de permission : Y1 est le
moteur seul ; la liaison authentifiée (qui est le partenaire) vient en Y2 (T15).

**`preparer_paquet(source, emetteur, sens, depuis, limite) -> Paquet`** (lecture seule,
transaction `REPEATABLE READ` : une image cohérente).
- Lit au plus `limite` modifications du journal après `depuis` (numéro donné à la validation,
  K12) ; `jusqu_a` = le dernier numéro lu.
- Garde les tables qui circulent dans ce sens (portée : école, école-année et globales vers le
  haut ; nationales vers le bas) ; une ligne modifiée plusieurs fois part une fois, **telle
  qu'elle est maintenant**, à la place de sa dernière modification.
- Ajoute les parents pas encore partis (modifiés après `jusqu_a`) ; ordre : parents d'abord
  (tri topologique des clés étrangères lu dans le catalogue), puis numéro.

**`appliquer(cible, partenaire, paquet) -> Rapport`** (une transaction par lot).
- Refus du lot entier : `PAQUET_D_UN_AUTRE` (émetteur ou sens différent du partenaire),
  `LOT_DISCONTINU` (le lot commence après `dernier_recu` : il manque un lot).
- Mode réplique (`SET LOCAL session_replication_role = replica`) : ni déclencheurs (métier,
  colonnes communes, journal) ni clés étrangères ; restent CHECK, unicités, exclusions.
- Par ligne, dans un point de reprise : table qui circule dans ce sens, sinon refus `sens` ;
  venant d'une école, ligne à elle (`ecole.id` ou `ecole_id`), sinon refus `sens` ; identifiant
  et version cohérents, sinon `invalide`. Puis `domaine::synchro::decider` : créer, ignorer
  (même contenu, version pas plus haute), remplacer (version plus haute, même par saut),
  remplacer avec trace (`garde_recue`, l'ancienne copie gardée), refuser (table sensible :
  `version`, `en_attente`).
- Écriture par `jsonb_populate_record`, sur les colonnes connues des deux côtés (T12).
- Unicité ou exclusion violée : `unicite`, `en_attente`, réessayée à chaque lot jusqu'à ce
  qu'un tour ne lève plus rien (`levee`) ; une copie plus récente qui passe lève l'attente.
  Autre valeur refusée par la base : `invalide`, `refusee`.
- Un refus déjà tracé (même ligne, motif, statut, non tranché) est mis à jour, pas dédoublé.
- `dernier_recu` = max(ancien, `jusqu_a`) ; ne recule jamais.

**`synchroniser(source, emetteur, cible, limite) -> Bilan`** : demande à la cible où elle en
est, prépare, applique, recommence jusqu'au paquet vide.

Hypothèses et adaptations : **[ADAPTATION]** mode réplique (D-024, point 4) ; version plus
haute acceptée par saut (point 5). **[HYPOTHÈSE]** état du récepteur qui fait foi ; unicités
en attente ; dates de tenue hors de la comparaison du contenu (point 8). Limite connue : deux
lignes qui échangent une valeur unique restent en attente (résolution en Y3).

### Sous-étape Y2 — liaison, transport, restauration (D-025)
**Au cloud** (opérateur de la plateforme, hors permission d'école : **[HYPOTHÈSE]** l'outil
d'administration de la plateforme n'existe pas encore ; sous-commandes de `serveur-cloud`).
- `declarer_ecole(nom) -> {liaison, cle}` : clé de 64 caractères montrée une fois ; empreinte
  SHA-256 gardée. `revoquer_liaison(liaison)` : la clé et ses jetons ne servent plus.
- `ouvrir_jeton(cle) -> {jeton, valable_secondes}` (une heure). Refus : `CLE_INCONNUE`,
  `CLE_REVOQUEE`. `reconnaitre_jeton(jeton)` : `JETON_INVALIDE` (inconnu, expiré, clé révoquée).
- `rattacher(liaison, ecole)` au premier dépôt ; ensuite `AUTRE_ECOLE` pour toute autre ;
  `LIAISON_DEJA_ACTIVE` si l'école a encore une autre clé en service.
- Routes : `POST /sync/jeton`, `GET /sync/etat`, `POST /sync/versement`,
  `GET /sync/modifications`, `GET /sync/restauration`, `POST /sync/fichier`.

**À l'école.**
- `lier_au_cloud(ctx, adresse, cle)` — permission `appareil.gerer` **[HYPOTHÈSE]** ; adresse
  `http(s)://…`, clé de 64 caractères hexadécimaux (`CLE_MAL_FORMEE`, `ADRESSE_INVALIDE`) ;
  remplace la liaison précédente.
- `ClientCloud::monter` / `descendre` / `synchroniser` : par lots, sans session de personne ;
  `PAS_DE_LIAISON` si l'école n'est pas liée ; panne réseau = erreur technique, rien de perdu
  (la reprise part de l'état du cloud).
- Fichier : `exporter_vers_le_cloud` (depuis `dernier_accuse`), `deposer_fichier` (au cloud),
  `exporter_vers_l_ecole` (au cloud), `importer_du_cloud` (à l'école). `FICHIER_ALTERE` si la
  signature ne correspond pas ; `FICHIER_INCONNU` si aucune clé du cloud ne le signe.
- `restaurer(base vierge, adresse, cle)` : `DEJA_INSTALLE` si la machine sert déjà une école ;
  `RIEN_A_RESTAURER` si la clé n'a encore rien déposé. Pages de lignes recopiées (mode réplique,
  lignes de cette école seulement), puis en une transaction : ancien serveur désactivé, nouvel
  appareil serveur (code `SRV2`, `SRV3`… : D148, un code n'est jamais réutilisé), installation,
  compteurs de matricule recalculés, numéro du journal porté après celui du cloud, liaison
  enregistrée. Enfin, descente des référentiels.

### Sous-étape Y3 — appareils, gestes, conflits (D-026 ; moteur seulement)
- `inscrire_appareil(ctx, nom, code, type) -> {appareil, code, cle, ecole}` — `appareil.gerer` ;
  refus de `enregistrer_appareil` (code déjà pris, nom, second serveur). `nouvelle_cle_appareil(ctx,
  code)` : `APPAREIL_DEJA_REVOQUE`, `INTROUVABLE`.
- `ouvrir_session(cle_appareil, identifiant, mot_de_passe, heure_appareil) -> {jeton,
  valable_jours, contexte, horloge}` : `CLE_APPAREIL_INCONNUE`, `APPAREIL_NON_AUTORISE` (révoqué),
  refus de `se_connecter` (mot de passe, compte, accès). `reconnaitre_session(jeton,
  heure_appareil) -> (Contexte, Horloge)` : `SESSION_EXPIREE` (inconnue, expirée, fermée),
  `APPAREIL_NON_AUTORISE`, `COMPTE_DESACTIVE`. `fermer_session(jeton)`.
- `tirer(ctx, depuis, perimetre_connu, limite) -> {paquet, perimetre, reinitialiser}` : lignes
  du périmètre du rôle (D-026, point 3), empreintes de mot de passe retirées.
- `recevoir_gestes(ctx, horloge, gestes) -> Vec<Accuse>` : dans l'ordre ; accusé `applique`,
  `refuse` (code, message), `conflit`, `deja_recu`, `a_reessayer` (panne). Un geste déjà reçu
  rend son accusé d'origine.
- `gestes_en_conflit(ctx)` — `conflit.consulter`. `trancher_geste(ctx, cle, choix)` —
  `conflit.resoudre` ; `GESTE_PAS_EN_CONFLIT` ; `garder_serveur` → `abandonne`,
  `appliquer_appareil` → les lignes en conflit sont réécrites sur la version actuelle, `force`.
- Routes du serveur d'école : `POST /appareil/session`, `DELETE /appareil/session`,
  `GET /appareil/tirage`, `POST /appareil/gestes` (jeton de session, en-tête
  `X-Heure-Appareil` ; sans lui `HEURE_APPAREIL_MANQUANTE`). 401 : `CLE_APPAREIL_INCONNUE`,
  `SESSION_EXPIREE` ; 403 : `APPAREIL_NON_AUTORISE`.
- Précisions de la mise en œuvre :
  - une nouvelle clé ferme les sessions de l'appareil **[HYPOTHÈSE]** ;
  - seule une erreur technique est une panne ; toute règle qui refuse (validation, métier,
    droit, conflit) est un refus gardé ; à la première panne, le reste de la file attend ;
  - une clé de geste déjà reçue d'un autre appareil ou d'une autre personne :
    `GESTE_D_UN_AUTRE` (rien n'est gardé) ;
  - l'auteur du geste ne tranche pas son propre conflit : `AUTEUR_DU_GESTE` ;
  - « appliquer l'appareil » : si la note a encore changé, le geste reste en conflit avec les
    nouvelles valeurs ;
  - le tirage de l'enseignant suit ses attributions et ses classes de titulaire (toutes années).


## Tranche T4 — assiduité (module `coeur::assiduite`, D-028)

Référence : section 12 et `JourSansCours` (section 14) de `modele-donnees.md`,
`server/core/assiduite.py`, `server/data/assiduite.py`, tests `test_assiduite.py` et
`test_trace_des_appels.py`. Décisions D49 à D59, D97, D171, D172, D174 à D176.

### Sous-étape A1 — réglages, jours sans cours, appel

Assouplie le 2026-12-21 (D-030) : aucun appel n'est obligatoire, le mode « journée » prend
un ou deux appels, le mode change en cours d'année.

#### `regler_assiduite(ctx, annee, version, reglages) -> {version, mode_appel_depuis}` — `annee.gerer`
- Mode d'appel, délai de justification (≥ 0, `VALEUR_NON_POSITIVE`), seuil d'alerte (vide ou
  > 0), impression au bulletin, envoi au transfert. Verrou optimiste sur l'année
  (`MODIFIEE_ENTRE_TEMPS`) ; année clôturée : `ANNEE_CLOTUREE`.
- Mode d'appel : `demi_journee`, `journee` (un appel par jour, un second en fin de journée
  facultatif) ou `cours`. Il change quand l'école le veut (D-030, **écart à D58**) : sans
  appel encore dans l'année, pour toute l'année ; sinon à partir du lendemain du dernier jour
  appelé (`changement_mode_appel`), rendu dans `mode_appel_depuis`. Les jours déjà appelés
  gardent leur mode ; un changement prévu et pas encore utilisé est remplacé ; redemander le
  mode en vigueur ne change rien.
- Reconduits par `ouvrir_annee` depuis l'année précédente (le dernier mode en vigueur).

#### `declarer_jour_sans_cours(ctx, annee, demande)`, `modifier_jour_sans_cours(ctx, id, version, demande)`, `retirer_jour_sans_cours(ctx, id, version)` — `jour_sans_cours.gerer`
- Demande : dates (fin ≥ début, `DATES_INVERSEES` ; dans l'année, `JOUR_SANS_COURS_HORS_ANNEE`),
  demi-journée (vide = journées entières), code de cycle (vide = toute l'école ; cycle non
  offert : `CYCLE_NON_OFFERT`), motif (D171), libellé obligatoire.
- Rend le nombre d'absences déjà saisies que la déclaration couvre : elles restent et ne
  comptent plus (D172). Retirer rend le nombre d'absences qui comptent de nouveau.

#### `faire_l_appel(ctx, quand, demande) -> BilanAppel` — `absence.saisir`, ou `absence.saisir_siennes`
- `quand` : `Maintenant` (bureau), `Appareil {fait_le, ecart}` (geste rejoué : la date est celle
  de l'horloge de l'appareil, D174), `Rattrapage(date)` (bureau, `absence.saisir` seulement,
  jamais un jour futur : `DATE_FUTURE`) — D-028 point 4.
- Demande : classe, demi-journée, cours (mode par cours), moment (`debut` | `fin`, mode
  journée ; vide = `debut`), élèves qui manquent (type, minutes de retard, heure de départ, commentaire).
- Droits : `absence.saisir` partout ; `absence.saisir_siennes` dans une classe où l'on a un
  cours (`PAS_SA_CLASSE`), et en mode par cours pour son propre cours (`PAS_SON_COURS`).
- Refus de tout l'appel : classe inconnue ; année clôturée ; moment qui n'est pas celui du
  mode (`MODE_APPEL_AUTRE`) ; cours d'une autre classe (`COURS_AUTRE_CLASSE`) ; date hors
  année (`HORS_ANNEE`) ; jour sans cours ou de repos (`PAS_DE_COURS`, avec le libellé) ; appel
  plus récent du même moment déjà reçu (`APPEL_PLUS_RECENT`, D-028 point 3). Le mode est celui
  du jour appelé.
- Refus d'une ligne (le reste passe ; ce qui existe pour cet élève ne bouge pas) :
  `DEMANDE_EN_DOUBLE`, `ELEVE_AUTRE_CLASSE`, `ABSENCE_HORS_INSCRIPTION`,
  `MINUTES_RETARD_REQUISES`, `MINUTES_RETARD_INTERDITES`, `HEURE_DEPART_INTERDITE`,
  `TYPE_DEDUIT` (mode journée : on ne coche que des absents).
- Écritures : l'appel est l'état complet du moment ; un élève qui n'y figure plus voit sa
  ligne retirée si elle est encore `non_justifiee`. Mode journée (D-030) : un appel seul, du
  début ou de la fin, est définitif (ses absents le sont pour la journée) ; quand les deux
  sont faits, dans n'importe quel ordre, chacun relit l'autre dans les lignes laissées et en
  déduit retard, absence de la journée, départ anticipé (D59). Seul, un appel ne retire que
  des lignes `absence` (un départ signalé dans la journée reste). Trace `appel`
  créée ou mise à jour (auteur, heure de l'appareil, heure du serveur, écart, signalés).
- Verrous : année en partage ; verrou consultatif du moment (classe, date, demi-journée,
  cours) ; traces d'appel du moment ; inscriptions de la classe en partage ; absences du
  moment pour modification. La base revérifie tout (`absence_controle`, `appel_controle`).
- Geste d'appareil `faire_l_appel` (Y3) : même service, `Quand::Appareil`.

#### Lectures — `assiduite::lecture`
- `appel_du_jour(ctx, classe, date)` : mode, demi-journées fermées (motif), appels faits (qui,
  heure de l'appareil, heure de réception, signalés), élèves signalés. Droits : `absence.saisir`
  ou `absence.justifier`, ou `absence.saisir_siennes` dans une classe où l'on enseigne.
- `classes_sans_appel(ctx, annee, date)` : simple information demandée par la direction,
  jamais une alerte (D-030). Par classe ayant des élèves ce jour-là, hors jours sans cours et
  de repos : les demi-journées sans appel (mode demi-journée), la journée sans aucun des deux
  appels (mode journée), la demi-journée sans aucun appel de cours (mode par cours,
  **[HYPOTHÈSE]**).
- `journees_a_confirmer` : retirée (D-030 : un appel seul est définitif).

#### Hypothèses et adaptations de A1
- Points 1 à 5 de D-028 (validés), D-030 (validée). En plus **[HYPOTHÈSE]** : une ligne refusée ne retire
  pas la ligne existante de l'élève (la référence la retirait) ; un appel de fin refait
  relit les absents du début dans les lignes `absence` et `retard` (la référence ne relisait
  que `absence`, ce qui changeait un absent de la journée en départ anticipé) ; de même un
  appel du début refait relit les absents de la fin dans `absence` et `depart_anticipe`.
- **[ADAPTATION]** la classe est recopiée dans l'absence (clé composite vers le cours).
- Horloge de l'appareil au-delà de 5 minutes : l'appel garde l'heure de l'appareil et l'écart
  mesuré est enregistré sur la trace, visible de la direction **[HYPOTHÈSE]**.

### Sous-étape A2 — justifications, départs, dispenses, enseignants, compteurs

Migration `commun/20261222110000_assiduite_justification.sql`. Décisions D50 à D59, D172,
D-028, D-030, D-031.

#### `justifier(ctx, absence, version, demande) -> {version, absences, notes_a_requalifier}` — `absence.justifier` (+ `absence.justifier_hors_delai` après le délai)
- Demande : statut (`en_attente` | `justifiee` | `refusee`), code de motif national (vide =
  celui déjà noté ; inconnu : `MOTIF_INCONNU`), justificatif, commentaire.
- Refus, dans l'ordre (domaine `verifier_justification`) : retour à `non_justifiee`
  (`ABSENCE_DEJA_DECIDEE`, D50 : refuser reste tracé) ; `en_attente` ou `justifiee` sans
  motif (`MOTIF_REQUIS`) ; `justifiee` sans justificatif (`JUSTIFICATIF_REQUIS`) ; jours
  écoulés depuis l'absence > délai de l'école sans `absence.justifier_hors_delai`
  (`DELAI_DEPASSE`, D51 ; le jour limite passe encore ; pour une demande du portail, jusqu'à son envoi, D-102) ; même statut (`DEJA_DECIDEE`).
  Version périmée : `MODIFIEE_ENTRE_TEMPS` ; année clôturée : `ANNEE_CLOTUREE` ; période
  clôturée pour la classe, sans réouverture : `PERIODE_CLOTUREE` (base).
- Écritures : **toutes** les lignes du même élève, du même jour et du même type sont tranchées
  ensemble (D58 : une journée en une action) ; auteur et heure de la décision (`justifiee`,
  `refusee`) ; motif et justificatif gardés s'ils ne sont pas redonnés.
- Notes à requalifier (D53), **proposées, jamais changées d'office** : justifiée → les notes
  `absent` de ce jour-là (toute la chaîne d'inscriptions de l'élève) proposées
  `absent_justifie` ; refusée → les notes `absent_justifie` proposées `absent`. Un retard
  est sans effet sur les notes.
- Verrous : l'absence et les lignes du jour pour modification ; année en partage.

#### `signaler_depart(ctx, quand, demande) -> {absence, date, demi_journee, statut}` — `absence.saisir`, ou `absence.saisir_siennes`
- Demande : inscription, heure de départ, cours (mode par cours seulement), motif,
  justificatif, commentaire. Mêmes droits et même datation que l'appel (`quand`).
- Demi-journée : `journee` en mode journée ; sinon matin avant 12 h, après-midi ensuite
  **[HYPOTHÈSE]**. Mode par cours : le cours est requis (`COURS_REQUIS`) ; hors mode par
  cours, pas de cours (`MODE_APPEL_AUTRE`).
- Statut (D-028 point 5) : motif + justificatif et l'auteur a `absence.justifier` →
  `justifiee` ; motif seul (ou auteur sans ce droit) → `en_attente` ; sans motif →
  `non_justifiee`. Justificatif sans motif : `MOTIF_REQUIS`.
- Refus : `ELEVE_NON_REPARTI`, `HORS_ANNEE`, `ABSENCE_HORS_INSCRIPTION`, `PAS_DE_COURS`,
  `ELEVE_DEJA_SIGNALE` (l'élève est noté absent ou en retard à ce moment : corriger
  l'appel) **[HYPOTHÈSE]**.
- Un départ déjà signalé au même moment est précisé (heure, commentaire ; statut seulement
  s'il était encore `non_justifiee`). La ligne est marquée `signale_hors_appel` : **aucun
  appel ne la retire**, même refait ou arrivé plus tard d'un téléphone hors ligne
  (D59 ; un appel qui note l'élève absent la remplace).
- Verrou consultatif du moment, le même que l'appel.

#### `accorder_dispense(ctx, demande)`, `retirer_dispense(ctx, id, version)`, `dispenses_de(ctx, inscription)` — `dispense.gerer` (lecture aussi avec `evaluation.gerer_toutes` ou `evaluation.gerer_siennes`)
- Demande : inscription, code de matière (`MATIERE_INCONNUE`), dates (`DATES_INVERSEES`),
  motif (`MOTIF_REQUIS`), justificatif (D54).
- `modifier_dispense(ctx, id, version, {dates, motif, justificatif})` (B25) : mêmes contrôles.
- Une seule dispense à la fois par élève et matière (`DISPENSE_DEJA_ACCORDEE`, élève verrouillé).
- Base : dans le temps passé par l'élève à l'école cette année, changements de classe compris
  (`DISPENSE_HORS_INSCRIPTION`), matière au programme d'une de ses classes
  (`MATIERE_HORS_PROGRAMME`) ; retirée ou raccourcie alors qu'une note
  « dispensé » s'appuie dessus : `DISPENSE_UTILISEE`.
- La dispense suit l'élève dans ses changements de classe de l'année (chaîne
  d'inscriptions) **[ADAPTATION]**.

#### `signaler_absence_enseignant(ctx, enseignant, demande)`, `trancher_absence_enseignant(ctx, id, version, statut, motif, note)`, `absences_des_enseignants(ctx, annee, enseignant?)` — `absence_enseignant.gerer`
- Demande : date, demi-journée (`matin` | `apres_midi`), type (`absence` | `retard` avec
  minutes), motif, commentaire (D55). Enseignant inactif : `ENSEIGNANT_INACTIF` ; date dans
  aucune année : `HORS_ANNEE`.
- Une seule ligne par enseignant et demi-journée : signaler de nouveau la précise, sans
  toucher à une décision prise. Un motif donné met la ligne `en_attente` **[HYPOTHÈSE]**.
- Trancher : mêmes règles que pour un élève, sans délai (`MOTIF_REQUIS`,
  `ABSENCE_DEJA_DECIDEE`, `DEJA_DECIDEE`, `MODIFIEE_ENTRE_TEMPS`).
- Lecture : toute l'école avec le droit ; sinon les siennes seulement (sa fiche liée à son
  compte), et `INTERDIT` pour celles d'un autre ou sans fiche.

#### Notes appuyées sur l'assiduité (complète `saisir_notes`, lève la réserve de D-021)
- `absent_justifie` seulement si une absence (ou un départ) de l'élève est `justifiee` ce
  jour-là (`JUSTIFICATION_INCONNUE`) ; vérifié quand le statut est écrit : un justificatif
  refusé ensuite ne défait pas la note (proposée à la requalification).
- `dispense` seulement si une dispense couvre la matière ce jour-là (`DISPENSE_INCONNUE`),
  vérifié à chaque écriture. Le service refuse la ligne ; la base revérifie (`note_controler`).

#### Compteurs, alertes, motifs — `assiduite::lecture` et bulletins
- `compteurs_absences(inscription, du, au)` (fonction SQL) : en demi-journées (D58) —
  `journee` vaut 2 ; en mode par cours, une demi-journée compte dès qu'un cours est manqué et
  n'est justifiée que si toutes ses absences le sont ; `en_attente` et `refusee` comptent
  comme non justifiées (D50) ; retards et départs à l'unité ; jours déclarés sans cours après
  coup exclus (D172) ; toute la chaîne d'inscriptions.
- `compteurs_eleve(ctx, inscription, du, au)` — `absence.saisir` ou `absence.justifier`.
- `eleves_au_dessus_du_seuil(ctx, annee, du, au)` — idem : élèves dont les demi-journées non
  justifiées atteignent le seuil de l'école (D52) ; liste vide sans seuil.
- `motifs_absence()` : le référentiel national.
- Bulletin : les quatre compteurs de la période sont calculés à la clôture et **figés** avec
  le reste (`BULLETIN_FIGE`) ; `afficher_absences` dit si l'école les imprime (D56).

#### Hypothèses et adaptations de A2 (D-031)
- **[HYPOTHÈSE]** départ : avant 12 h = matin ; élève déjà noté absent ou en retard =
  `ELEVE_DEJA_SIGNALE` ; un départ signalé hors appel n'est jamais retiré par un appel.
- **[HYPOTHÈSE]** enseignants : un motif donné met l'absence en attente ; la direction tranche
  sans délai.
- **[ADAPTATION]** dispense et justification suivent la chaîne d'inscriptions de l'année.
- **[HYPOTHÈSE]** le délai se compte en jours civils depuis l'absence, le jour limite inclus.

## Tranche T5 — finances (module `coeur::finances`, D-032)

Référence : section 13 de `modele-donnees.md`, `server/core/finances.py`,
`server/data/finances.py`, tests `test_finances.py`. Décisions D60 à D71, D142, D143, D148,
D150, D161. D-032 : points 1 à 4, 6 et 7 validés ; le point 5 (où l'on encaisse) reste
ouvert jusqu'à F3.

### Sous-étape F1 — modes acceptés, types de frais, tarifs, échéanciers

#### `accepter_modes(ctx, codes) -> Vec<ModeAccepte>` — `finance.parametrer`
- La liste complète des modes que l'école accepte (D65) ; vide : `AU_MOINS_UN_MODE` ; code
  inconnu ou inactif : `MODE_PAIEMENT_INCONNU`. Un mode retiré est marqué retiré (jamais
  effacé) ; les reçus déjà faits avec lui restent lisibles.
- Verrou consultatif de l'école ; rend la liste, avec `reference_obligatoire`.
- Lecture `modes_acceptes(ctx)` : `finance.parametrer`, `paiement.encaisser` ou
  `impaye.consulter`.

#### `declarer_type_frais(ctx, demande) -> TypeFraisId`, `retirer_type_frais(ctx, code)` — `finance.parametrer`
- Demande : code (majuscules, chiffres, `_`, 1 à 20 ; `FORMAT_INVALIDE`), libellé,
  catégorie (D60), obligatoire. Redéclarer un code corrige la fiche et la réactive
  (référence). Retirer = désactiver, jamais effacer (code inconnu : `TYPE_FRAIS_INCONNU`).
- Lecture `types_de_frais(ctx)`.

#### `poser_tarif(ctx, demande) -> TarifPose{id, version, echeances_ajustees}` — `finance.parametrer`
- Demande : année, code du type de frais, code de cycle **ou** de niveau (ou aucun : toute
  l'école ; les deux : `PORTEE_DOUBLE`), montant > 0 (`MONTANT_NON_POSITIF`).
- Refus : type inconnu ou inactif (`TYPE_FRAIS_INCONNU`, `TYPE_FRAIS_INACTIF`) ; cycle ou
  niveau inconnu (`CYCLE_INCONNU`, `NIVEAU_INCONNU`) ou cycle non offert par l'école
  (`CYCLE_NON_OFFERT`, base aussi) ; année clôturée.
- La même portée reposée change le montant (référence). Les frais déjà créés gardent le
  leur (D61, F2). Si le tarif a un échéancier, ses montants sont recalculés en proportion,
  dates et libellés gardés, le reste de l'arrondi sur la dernière **[HYPOTHÈSE]** (la
  référence laissait un échéancier qui ne faisait plus le montant).
- Verrou consultatif de la portée (année, type, cycle, niveau) ; unicité en base
  (`TARIF_EN_DOUBLE`).

#### `retirer_tarif(ctx, id, version)` — `finance.parametrer`
- Marque le tarif et son échéancier retirés ; version périmée : `MODIFIEE_ENTRE_TEMPS`.
  Refusé quand des frais d'élèves s'appuient dessus (avec F2).

#### `proposer_echeancier(ctx, tarif, modele) -> Vec<Echeance>` — lecture, `finance.parametrer`
- Modèles (D62) : `unique {date}` (vide = début d'année) ; `par_periode {jours_apres_debut}`
  (une échéance par période du calendrier du cycle du tarif, à N jours du début, jamais
  après sa fin ; tarif d'école : le premier calendrier découpé ; aucun :
  `CALENDRIER_NON_DECOUPE`) ; `mensuel {jour}` (un jour par mois de l'année, ramené à la fin
  du mois s'il manque) ; `tranches {nombre}` (dates réparties à intervalles égaux sur
  l'année **[HYPOTHÈSE]** : la référence les mettait toutes au même jour, refusé ensuite).
- Parts égales arrondies au franc, le reste sur la dernière ; montant trop petit :
  `MONTANT_TROP_PETIT`. Rien n'est écrit.

#### `poser_echeancier(ctx, tarif, version, echeances) -> version` — `finance.parametrer`
- Remplace l'échéancier (l'ancien est marqué retiré). Refus (domaine, dans l'ordre) :
  `ECHEANCIER_VIDE`, `MONTANT_NON_POSITIF`, `ECHEANCE_HORS_ANNEE`, `ECHEANCES_MEME_JOUR`,
  `ECHEANCIER_INCOMPLET` (la somme ne fait pas le montant, écart dit). La base revérifie
  la somme en fin de transaction et les dates.
- Verrou optimiste sur le tarif (sa version passe) : deux échéanciers posés en même temps
  ne se mélangent jamais.

#### Lectures
- `tarifs(ctx, annee)` : chaque tarif (type, catégorie, portée, montant, version) avec son
  échéancier, et `sans_echeancier` vrai s'il n'en a pas (D-032 point 1 : dû en une fois à la
  fin de l'année, signalé). Droits : `finance.parametrer`, `frais.gerer`,
  `paiement.encaisser` ou `impaye.consulter`.
- Domaine `tarif_applicable(tarifs, niveau, cycle)` : le plus précis l'emporte (servira en F2).

#### Reconduction (complète `ouvrir_annee`)
- Les tarifs vivants de l'année précédente dont le type est actif et le cycle encore offert,
  avec leur échéancier décalé d'un an (29 février → 28). Si une date décalée tombe hors de
  la nouvelle année, le tarif est repris **sans** échéancier, donc signalé **[HYPOTHÈSE]**.
  `AnneeOuverte.tarifs_reconduits` le compte. Les modes acceptés et les types de frais sont
  de l'école : rien à reconduire.
- La base refuse de changer les dates d'une année en laissant une échéance dehors
  (`ECHEANCE_HORS_ANNEE`).

#### Hypothèses et adaptations de F1
- **[HYPOTHÈSE]** échéancier recalculé en proportion quand le montant change ; tranches
  réparties sur l'année ; tarif reconduit sans échéancier quand ses dates sortent de l'année.
- **[ADAPTATION]** un mode retiré est marqué retiré (la référence effaçait la liaison).

### Sous-étape F2 — frais des élèves, échéancier de l'élève, réductions, compte

Reprend D62, D63, D64, D142 ; D-032 points 1 à 3. « Chaîne de l'année » : les inscriptions
du même élève, la même année scolaire, dans l'école (changement de classe, D21). Les
paiements viennent en F3 : d'ici là, « versé » vaut zéro, et chaque règle qui en dépend est
écrite pour le recevoir.

#### Création des frais (étape commune, sans droit propre)
- Pour un type de frais actif, le tarif applicable à l'inscription (le plus précis : niveau,
  puis cycle, puis école ; D61, D-032 point 2) ; aucun : rien n'est créé (on ne devine pas
  un montant).
- Échéancier **copié** du tarif (D62). Arrivée en cours d'année (date d'entrée après le
  début de l'année) : seules les échéances à venir (date limite ≥ entrée), au moins la
  dernière (D63) ; le montant initial est alors leur somme. Montant donné à la main
  (souscription) : l'échéancier est recalculé en proportion **[HYPOTHÈSE]**.
- Un seul frais actif par élève, année et type de frais, **en base** (index partiel) : un
  changement de classe ne fait pas payer deux fois. Écrit par `INSERT … ON CONFLICT DO
  NOTHING` : deux créations simultanées n'en font qu'une, sans faire échouer l'inscription.
- Le tarif est lu `FOR SHARE` : son échéancier ne change pas pendant la copie.

#### Dans `inscrire` (et donc l'import et la réinscription guidée)
- Crée les frais des types **obligatoires** dans la transaction de l'inscription (D-032
  point 3) ; `Inscrit.frais_crees` les compte. Un tarif manquant ne fait jamais échouer
  l'inscription.

#### `rattraper_frais(ctx, annee) -> u64` — `frais.gerer`
- Crée les frais obligatoires qui manquent aux inscriptions actives de l'année (tarif posé
  après les inscriptions) ; relancé, ne crée rien deux fois. Lecture `frais_manquants(ctx,
  annee)` : inscription, élève, type de frais.

#### `souscrire(ctx, inscription, type_frais, montant?) -> FraisId` — `frais.gerer`
- Ajoute un frais (cantine, transport ; tout type actif). Refus : inscription inconnue
  (`INSCRIPTION_INCONNUE`) ou plus active (`INSCRIPTION_INACTIVE`), type inconnu ou
  inactif, aucun tarif (`TARIF_ABSENT`), déjà dû sur la chaîne (`FRAIS_DEJA_DU`), montant
  ≤ 0, année clôturée.

#### `annuler_frais(ctx, frais, version, motif)` — `frais.gerer`
- Statut `annule`, motif obligatoire (`MOTIF_OBLIGATOIRE`), auteur et date ; déjà annulé :
  `FRAIS_DEJA_ANNULE` ; version : `MODIFIEE_ENTRE_TEMPS`. Le type peut ensuite être
  souscrit à nouveau. En F3 : refusé tant qu'un paiement valide s'y trouve (D63).
- Départ de l'élève : ses frais restent dus ; l'école décide de les annuler.

#### `poser_echeancier_eleve(ctx, frais, version, echeances) -> version` — `frais.gerer`
- Facilité de paiement (D62) : remplace l'échéancier de l'élève ; la somme fait le montant
  initial moins les réductions actives, ni plus ni moins (mêmes refus que F1 :
  `ECHEANCIER_VIDE`, `ECHEANCE_HORS_ANNEE`, `ECHEANCES_MEME_JOUR`, `ECHEANCIER_INCOMPLET`…).
  Frais annulé : `FRAIS_ANNULE`. Version du frais vérifiée puis augmentée.

#### Types de réduction — `declarer_type_reduction`, `retirer_type_reduction` — `finance.parametrer`
- Code (format des types de frais), libellé, mode `pourcentage` | `montant`, valeur par
  défaut facultative (pourcentage entier de 1 à 100, montant > 0 ; `VALEUR_INVALIDE`).
  Retirer = désactiver. Aucune n'est imposée (D64).

#### `accorder_reduction(ctx, demande) -> ReductionAccordee` — `reduction.accorder`
- Demande : frais, version, code du type, valeur facultative (défaut du type ; aucune :
  `VALEUR_INVALIDE`), motif obligatoire. Mode du type.
- Montant figé à l'octroi : pourcentage du **montant initial**, arrondi vers le bas ;
  montant ≤ 0 : `REDUCTION_NULLE`. Jamais au-delà du restant dû (D142,
  `REDUCTION_TROP_ELEVEE`, base aussi). Frais annulé : `FRAIS_ANNULE` ; type inactif :
  `TYPE_REDUCTION_INACTIF`.
- Répartie sur les échéances **non payées**, en proportion de leur reste, le reste de
  l'arrondi sur la dernière qui doit encore ; une échéance ramenée à zéro est retirée (D64).
- Verrou : le frais `FOR UPDATE` et sa version (deux réductions simultanées ne dépassent
  jamais le restant dû).

#### `annuler_reduction(ctx, reduction, version, motif)` — `reduction.accorder`
- Statut `annulee`, motif, auteur et date ; elle reste lisible. Son montant revient sur la
  **dernière** échéance de l'élève **[ADAPTATION]** (la référence laissait un échéancier
  qui ne faisait plus le compte ; la dernière échéance ne met personne en retard du jour au
  lendemain) ; sans échéancier, rien à faire.

#### Lectures
- `fratries(ctx, annee)` : les tuteurs qui ont au moins deux enfants inscrits cette année,
  avec leurs enfants — **proposé, jamais appliqué** (D64). Droits : `reduction.accorder`
  ou `frais.gerer`.
- `compte(ctx, inscription, le)` : sur toute la chaîne, chaque frais (type, catégorie,
  statut, montant initial, réductions avec leur statut et motif, versé, restant dû,
  échéances remplies dans l'ordre des dates avec leur état `payee` | `partielle` |
  `en_retard` | `a_venir`, impayé à la date) et les totaux des frais actifs. Un frais sans
  échéancier a une échéance unique à la fin de l'année (D-032 point 1). Rien n'est stocké.
  Droits : `frais.gerer`, `reduction.accorder`, `paiement.encaisser` ou `impaye.consulter`.
- Types de réduction : `types_de_reduction(ctx)`.

#### Garanties en base
- Frais : montant initial > 0 ; tarif de la même année et du même type ; inscription de la
  même année et du même élève (clés composites) ; statut cohérent avec le motif.
- Vérifié en fin de transaction pour un frais actif : réductions actives ≤ montant initial
  (`REDUCTION_TROP_ELEVEE`) ; échéances vivantes = montant initial − réductions, ou aucune
  (`ECHEANCIER_INCOMPLET`).
- Échéances de l'élève dans l'année (et quand l'année change de dates) ; une par date.
- Un tarif ne se retire pas tant qu'un frais actif s'appuie dessus (`TARIF_UTILISE`).

#### Hypothèses et adaptations de F2
- **[HYPOTHÈSE]** montant donné à la souscription : échéancier recalculé en proportion.
- **[HYPOTHÈSE]** un frais obligatoire annulé par l'école n'est ni « manquant » ni recréé
  par le rattrapage (sinon une exonération serait défaite au prochain rattrapage).
- **[ADAPTATION]** réduction annulée : son montant revient sur la dernière échéance.
- **[ADAPTATION]** pourcentage de réduction entier (la référence gardait deux décimales) :
  les montants restent des entiers, sans flottant.
- **[ADAPTATION]** un seul frais actif par élève, année et type (la référence : par
  inscription et tarif, la chaîne vérifiée par le code seulement).

### Sous-étape F3 — encaissement, reçus, annulation, arrêté de caisse

Reprend D65, D66, D69, D70, D148, D150, D161 ; D-032 point 5 validé : **au bureau
seulement** (serveur ou poste de l'école ; un appareil `mobile` est refusé :
`ENCAISSEMENT_AU_BUREAU`, service et base).

#### `encaisser(ctx, demande) -> Encaisse{id, numero, montant_en_lettres}` — `paiement.encaisser`
- Demande : année, date du paiement (vide : aujourd'hui), montant, code du mode, référence,
  nom du payeur, tuteur connu (facultatif), lignes `(frais, montant)` — un même reçu peut
  régler plusieurs élèves (D66).
- Refus, dans l'ordre (référence) : montant ≤ 0 (`MONTANT_NON_POSITIF`) ; payeur vide
  (`PAYEUR_OBLIGATOIRE`) ; mode inconnu ou non accepté (`MODE_NON_ACCEPTE`) ; référence
  manquante pour un mode qui l'exige (`REFERENCE_OBLIGATOIRE`) ; date hors de l'année
  (`DATE_HORS_ANNEE`) ; aucune ligne (`LIGNES_OBLIGATOIRES`) ; lignes qui ne font pas le
  montant (`PAIEMENT_INCOMPLET`) ; ligne ≤ 0 ; frais inconnu, d'une autre année ou annulé
  (`FRAIS_INCONNU`, `FRAIS_ANNULE`) ; ligne au-delà du restant dû (`TROP_PERCU`, D66 : pas
  d'avance, D161) ; deux lignes sur le même frais (`LIGNE_EN_DOUBLE`) ; tuteur inconnu.
- Verrous : les frais réglés `FOR UPDATE` (ordre des identifiants) ; le numéro sous verrou
  consultatif de l'appareil.
- Numéro du reçu (D66, D148) : `<école>-<appareil>-<année>-<séquence>` ; école = code
  officiel, sinon les six premières lettres de son nom ; année = année civile de la
  rentrée ; séquence sur 4 chiffres au moins, par école, année et appareil, la suivante de
  la plus grande déjà donnée (annulés compris : jamais réutilisée). **[ADAPTATION]** pas de
  table de compteur : la séquence se lit sur les paiements, ce qui survit à une restauration
  depuis le cloud. Unique en base (numéro, et appareil + séquence).
- Le montant en toutes lettres est rendu pour le reçu.

#### `repartition_proposee(ctx, inscriptions, montant) -> Repartition` — lecture, `paiement.encaisser`
- Sur les frais actifs des élèves donnés (chaîne comprise), ceux dont l'échéance impayée
  est la plus ancienne d'abord (sans échéancier : la fin d'année) ; `reste_a_placer` = ce
  qui dépasse tout le restant dû (refusé à l'encaissement). Une proposition : le comptable
  peut changer les lignes.

#### `annuler_paiement(ctx, paiement, version, motif)` — `paiement.annuler`, ou `paiement.encaisser` pour le sien
- Jamais modifié, jamais supprimé (D66) : statut `annule`, motif obligatoire, par, quand ;
  lisible ensuite. Déjà annulé : `PAIEMENT_DEJA_ANNULE` ; version.
- Son propre paiement, pas encore dans un arrêté validé : `paiement.encaisser` suffit
  (référence) ; sinon `paiement.annuler`. Après un arrêté validé, l'annulation entre dans
  l'arrêté suivant de qui l'annule, en moins **[HYPOTHÈSE]** (la référence le disait sans
  le calculer).
- Les frais redeviennent dus ; un frais annulable une fois ses paiements annulés.

#### Données du reçu — `recu(ctx, paiement)` (lecture) et `imprimer_recu(ctx, paiement)` — `paiement.encaisser` ou `impaye.consulter`
- École, numéro, date, montant en chiffres et **en lettres**, mode, référence, payeur,
  encaissé par, lignes (élève, matricule, classe, frais, montant), statut et motif
  d'annulation. `imprimer_recu` compte l'impression : au-delà de la première, `duplicata`
  (D66). Le PDF vient avec l'étape des documents (Q6).
- Lecture `paiements(ctx, annee, filtre)` : par date ou par élève.

#### Arrêté de caisse (D69, D150)
- `caisse_du_jour(ctx, annee, jour)` — `caisse.arreter`, sa propre caisse : ses paiements
  valides pas encore arrêtés jusqu'à ce jour (espèces / autres modes), les retardataires
  (d'un jour précédent), ses annulations de paiements déjà arrêtés (en moins).
- `arreter_caisse(ctx, annee, jour, especes_comptees, commentaire) -> ArreteId` —
  `caisse.arreter` : crée ou corrige son brouillon du jour (unique par année, utilisateur,
  date) avec les totaux figés à cet instant ; écart = compté − espèces attendues ; écart non
  nul sans commentaire : `COMMENTAIRE_OBLIGATOIRE` ; compté < 0 ; arrêté validé :
  `ARRETE_VALIDE`.
- `valider_arrete(ctx, arrete, version)` — `caisse.valider` (y compris le sien
  **[ADAPTATION]** : la référence le permet pour les petites écoles où le directeur tient la
  caisse ; § 11 disait « pas le sien »). Rattache les paiements et annulations comptés ; si
  la caisse a bougé depuis le brouillon : `ARRETE_A_REFAIRE` **[HYPOTHÈSE]** (les totaux
  validés sont toujours ceux des paiements rattachés). Validé : figé (base).
- Lecture `arretes(ctx, annee)` : les siens (`caisse.arreter`), tous (`caisse.valider`).

#### Garanties en base
- Paiement : montant > 0, payeur non vide, mode accepté par l'école, référence si exigée,
  date dans l'année, pas d'un appareil mobile ; **jamais modifié** sauf l'annulation, le
  compteur d'impressions et le rattachement à un arrêté (`PAIEMENT_FIGE`) ; jamais supprimé.
- Lignes : jamais modifiées ; somme = montant du paiement (fin de transaction).
- Frais (fin de transaction) : réductions + paiements valides ≤ montant initial
  (`TROP_PERCU`) ; un frais annulé n'a pas de paiement valide (`FRAIS_PAYE`).
- Arrêté : écart = compté − attendu ; commentaire si écart ; validé figé.

#### Hypothèses et adaptations de F3
- **[ADAPTATION]** séquence des reçus lue sur les paiements, sans table de compteur.
- **[ADAPTATION]** un arrêté se valide aussi par son auteur (référence).
- **[HYPOTHÈSE]** annulation d'un paiement déjà arrêté : comptée en moins dans l'arrêté
  suivant de qui l'annule.
- **[HYPOTHÈSE]** validation refusée si la caisse a changé depuis le brouillon.

### Sous-étape F4 — politiques d'impayés, dérogations, liste, blocages, arriérés

Reprend D68, D143 (référence `core/finances.py` : `politique_declenchee`,
`consequences_applicables`, `peut_deroger`, `message_de_blocage` ; `data/finances.py` :
`impayes_de_l_ecole`, `delivrance_du_bulletin_bloquee`, `reinscription_bloquee`). Esprit de
D-032 point 1 : **sans politique, rien n'est bloqué**. Rien n'est écrit quand une
conséquence s'évalue : elle se calcule au moment de l'action (un blocage stocké survivrait
au paiement qui l'a levé).

#### Règle (domaine) : une politique se déclenche-t-elle ?
- Retards d'un élève, par type de frais : pour chaque frais actif de sa chaîne de l'année,
  les échéances dont la date est passée (`date_limite < le`) et qui ne sont pas réglées ;
  montant = ce qui en reste ; depuis = la plus ancienne.
- Une politique (conséquence, type de frais ou tous, délai en jours, montant minimum) se
  déclenche si, sur les types qu'elle vise, les retards dont le délai est écoulé
  (`le − plus ancienne ≥ délai`) font au moins un franc et au moins le minimum.
- Une dérogation active (date de fin vide ou ≥ `le`) retire **sa** conséquence seulement.
- L'exclusion n'est **jamais** automatique : `signaler_exclusion` ne fait que signaler.

#### `poser_politique(ctx, demande) -> PolitiquePosee{id, version}` — `finance.parametrer`
- Demande : année, conséquence, code du type de frais (vide : tous), délai ≥ 0, montant
  minimum (vide, ou > 0). Une seule politique par (année, conséquence, type) : la reposer
  la corrige et la réactive (référence), sans refus. Refus : `DELAI_NEGATIF`,
  `MONTANT_NON_POSITIF`, `TYPE_FRAIS_INCONNU`, année close.
#### `retirer_politique(ctx, id, version)` — `finance.parametrer`
- La rend inactive (elle reste lisible) ; verrou optimiste.
#### `politiques(ctx, annee)` — lecture (`finance.parametrer` ou `impaye.consulter`).
- Reconduction : `ouvrir_annee` reprend les politiques actives de l'année précédente
  (`AnneeOuverte.politiques_reconduites`).

#### `accorder_derogation(ctx, demande) -> DerogationId` — `impaye.deroger`
- Demande : inscription, conséquence, motif (obligatoire), date de fin (vide : sans fin).
- Refus : `MOTIF_OBLIGATOIRE` ; `DATE_FIN_PASSEE` (avant aujourd'hui) ;
  `DATE_HORS_ANNEE` (au-delà de la fin de l'année, tant que l'année n'est pas finie).
- **[ADAPTATION]** permise sur une année close ou finie (c'est là qu'une dette bloque la
  réinscription, D143) ; la date de fin n'y est pas bornée par la fin de l'année.
- Une seule dérogation active par (élève, année, conséquence) : une nouvelle **remplace**
  l'ancienne, qui passe `retiree` (par qui, quand) dans la même transaction.
#### `retirer_derogation(ctx, id, version)` — `impaye.deroger` : `retiree`, tracée.
#### `derogations(ctx, inscription)` — lecture `impaye.consulter`.

#### `impayes(ctx, annee, le) -> Vec<Impaye>` — lecture `impaye.consulter`
- Les élèves inscrits de l'année sur qui une conséquence se déclenche, le plus gros
  impayé d'abord : nom, prénom, matricule, classe, impayé, restant, conséquences.
  Sans politique : liste vide (c'est l'école qui décide de ce qu'elle poursuit).

#### `delivrance_autorisee(ctx, inscription, le) -> Delivrance{autorisee, impaye, message}`
- Lecture (`impaye.consulter`, `bulletin.apprecier_toutes` ou `periode.cloturer`
  **[HYPOTHÈSE]**). Le bulletin reste calculé, figé et imprimable pour les archives : seule
  sa **remise** est conditionnée (D68). L'étape des documents la consultera (D-032 point 6).

#### Blocage de la réinscription (D143) — dans `inscrire` (donc `reinscrire`)
- Un élève **déjà connu** inscrit dans une année de l'école : pour chaque année
  précédente de la même école, si `bloquer_reinscription` de **cette année-là** se
  déclenche aujourd'hui (dérogations de cette année-là comprises) →
  `REINSCRIPTION_BLOQUEE` (Métier), message avec le reste dû. La dette de l'année en
  cours ne bloque pas.
- `proposer_reinscriptions` montre le blocage sur chaque ligne (`blocage`).

#### Arriérés (choix du porteur du projet, 2026-12-21)
- **Le reste dû d'une année passée se paie après sa fin, même close** : `encaisser`
  accepte une date postérieure à la fin de l'année si elle n'est pas dans le futur ;
  `annuler_paiement` reste permis sur une année close. Rien d'autre ne change dans une
  année close (frais, réductions, échéanciers restent figés). Base : `paiement`,
  `paiement_ligne` et `derogation_impaye` échappent au verrou de clôture (le déclencheur
  du paiement garde ses propres règles).
- Le reçu garde la séquence de **son** année (numéro `…-2026-0153` pour une dette de
  2026-2027 payée en 2027).
- Arrêté de caisse : il compte les reçus de la personne **toutes années confondues**
  (un arriéré payé en septembre entre dans l'arrêté du jour de la nouvelle année) ; le lien
  de l'arrêté ne porte donc plus l'année.

#### Hypothèses de F4
- **[HYPOTHÈSE]** délivrance lisible par `impaye.consulter`, `bulletin.apprecier_toutes`
  ou `periode.cloturer`.
- **[HYPOTHÈSE]** une dérogation nouvelle remplace l'active de même conséquence.
- **[HYPOTHÈSE]** la liste des impayés calcule le compte de chaque élève (pas de cache) ;
  à revoir si une grande école la trouve lente.
- Pas de geste téléphone en F4 : l'encaissement est au bureau (D-032 point 5).

## Tranche T6 — portails et communication (module `coeur::portail`, D-034)

### Sous-étape P1 — comptes, code de liaison, rattachement
Règles reprises : D72 à D77, D84 ; D39 et D-006 (écritures du cloud) ; D-024 point 3 (sens).

**Au cloud (comptes des personnes).** Ces services tournent sur la base du cloud, sans
`Contexte` d'école : la personne n'appartient à aucune école.

| Service | Entrée → résultat | Règles | Erreurs |
|---|---|---|---|
| `demander_compte` | nom, prénom, identifiant (téléphone ou e-mail), mot de passe → `CodeEmis` (demande, canal, destination, code) | Le compte n'existe **qu'après** la vérification : la demande garde nom, prénom, identifiant et l'empreinte du mot de passe, 30 min **[HYPOTHÈSE]**. Code à 6 chiffres, gardé haché. Le code part par le fournisseur (P5) : en P1 il est rendu à l'appelant | `IDENTIFIANT_DEJA_UTILISE`, `CONTACT_REQUIS` (identifiant libre refusé : D84 exige un téléphone ou un e-mail), `MOT_DE_PASSE_TROP_COURT`, `TROP_DE_CODES` |
| `confirmer_compte` | demande, code → `UtilisateurId` | Crée le compte, contact vérifié. 5 essais **[HYPOTHÈSE]** | `CODE_INCORRECT`, `CODE_EXPIRE`, `IDENTIFIANT_DEJA_UTILISE` |
| `demander_code_mot_de_passe` | identifiant → `Option<CodeEmis>` | Seulement vers un contact **vérifié** ; un identifiant inconnu ne se trahit pas (rien, sans erreur) | `TROP_DE_CODES` |
| `changer_mot_de_passe_par_code` | demande, code, nouveau → () | Le code ne resert pas | `CODE_INCORRECT`, `CODE_EXPIRE` |
| `activer_compte_portail` | identifiant, code d'activation, mot de passe → `UtilisateurId` | Compte créé en secours par une école (D84), activé au cloud | `AUCUN_COMPTE_A_ACTIVER`, `CODE_ACTIVATION_INCORRECT` |
| `se_connecter_portail` | identifiant, mot de passe → `UtilisateurId` | Compte actif, mot de passe juste ; aucune affectation demandée (l'accès aux données vient des rattachements, P2) | `IDENTIFIANTS_INCORRECTS`, `COMPTE_DESACTIVE`, `COMPTE_A_ACTIVER` |
| `code_de_liaison` | compte → `CodeLiaison` (QR, code court, expire le) | QR : `PGL1.<compte>.<expiration>.<signature>` signé Ed25519 par la clé de la plateforme. Code court : 8 caractères, empreinte seule gardée. 7 jours **[HYPOTHÈSE]**. Un nouveau code remplace l'ancien | — |

Trop de codes : plus de 5 en une heure pour une même destination **[HYPOTHÈSE]**.

**Depuis un même réseau (D-118).** `demander_compte`, `demander_code_mot_de_passe`, `ouvrir_session` et `activer_et_ouvrir` reçoivent `reseau:
Option<&Reseau>`, d'où vient la demande (`synchro::portail` : l'adresse de la connexion ou, si elle vient du relais de la même machine, la
dernière de `X-Forwarded-For`).
- Chaque demande de code est comptée **avant** de regarder si le compte existe : 5 par heure pour un même identifiant et un même but, 60 par heure
  pour un même réseau **[HYPOTHÈSE]** → `TROP_DE_CODES` (429). La réponse est donc la même pour un compte vrai ou inventé (D79). Un verrou par
  identifiant puis par réseau : des demandes simultanées comptent l'une après l'autre.
- Mot de passe oublié, quand le contact a déjà reçu ses 5 codes par un autre chemin : rien ne part, et la réponse ne le dit pas.
- 100 échecs en 15 minutes depuis un même réseau, tous comptes confondus **[HYPOTHÈSE]** → `TROP_D_ESSAIS` (429), même avec le bon mot de passe. Un
  compte pas encore activé (`COMPTE_NON_ACTIVE`) compte pour le réseau, pas pour la personne.
La clé de la plateforme : la graine reste au cloud (`cle_privee_plateforme`, locale) ; la clé
publique est un référentiel national (`cle_plateforme`) qui descend vers les écoles avec les
autres.

**À l'école (rattachement, `compte_portail.gerer`).**

| Service | Entrée → résultat | Règles | Erreurs |
|---|---|---|---|
| `rattacher_compte` | fiche (tuteur ou élève), code (QR ou court), identité vérifiée (oui) → `Rattachement` (id, statut) | Identité vue en personne obligatoire, auteur noté. Fiche de l'école (élève : inscrit dans l'école), sans compte ni rattachement en attente. **QR** : signature vérifiée avec la clé publique reçue, expiration à l'horloge du serveur ; si le compte est déjà connu de l'école, confirmé **tout de suite**, sinon en attente. Sans clé publique encore reçue : en attente, le cloud vérifiera **[HYPOTHÈSE]**. **Code court** : en attente | `IDENTITE_A_VERIFIER`, `CODE_LIAISON_INVALIDE`, `CODE_LIAISON_EXPIRE`, `COMPTE_DEJA_RATTACHE`, `RATTACHEMENT_EN_ATTENTE`, `COMPTE_DEJA_LIE` |
| `detacher_compte` | fiche → () | La fiche perd son compte ; le rattachement (confirmé ou en attente) passe à `detache` | `AUCUN_COMPTE_RATTACHE` |
| `creer_compte_portail_secours` | fiche, nom, prénom, identifiant → `CompteCree` (compte, code d'activation) | D84 : personne sans Internet ni téléphone ; compte créé, rattaché d'office (`forme = secours`) | `IDENTIFIANT_DEJA_UTILISE`, `COMPTE_DEJA_RATTACHE`, `RATTACHEMENT_EN_ATTENTE` |
| `rattachements` | — → liste (fiche, nom, forme, statut, motif, date) | Lecture pour le bureau : en attente, confirmés, rejetés | — |

**Confirmation à la synchronisation.**
1. Le rattachement en attente monte avec le reste.
2. Au cloud, après chaque réception d'une école, `traiter_rattachements` : QR, signature
   revérifiée ; code court, retrouvé par son empreinte, pas encore utilisé, utilisé une
   fois. Expiration : celle du code **plus 14 jours** de délai de synchronisation, l'horloge
   de l'école ne faisant pas foi **[HYPOTHÈSE]**. Compte actif ; un tuteur de la même école
   n'a pas déjà ce compte. Le cloud écrit une `confirmation_rattachement` (confirmé avec le
   compte, ou rejeté avec le motif) **[ADAPTATION]** : une quatrième table écrite au cloud,
   seule façon de dire à l'école à quel compte renvoie un code court.
3. La confirmation descend vers **cette école seulement**, avec la ligne du compte (parent
   de la confirmation). À l'école, après la réception, `appliquer_confirmations` : la fiche
   reçoit son compte et le rattachement passe à `confirme`, ou à `rejete` avec le motif (fiche
   liée entre-temps, compte déjà lié à une autre fiche). Ces écritures montent ensuite.

**Sens de la synchronisation (D-034 point 4).** Le cloud descend vers une école : les
référentiels nationaux (dont `cle_plateforme`), ses `confirmation_rattachement`, et les
comptes qu'elles confirment (pas les autres). Une ligne d'école reçue du cloud qui n'est pas
de l'école est refusée.

**Hypothèses et adaptations de P1** : durées (demande 30 min, code de liaison 7 jours,
tolérance 14 jours), 5 essais, 5 codes par heure, compte créé après vérification, code
rendu à l'appelant tant que l'envoi (P5) n'existe pas, QR confirmé sur place pour un compte
connu de l'école, table `confirmation_rattachement` écrite au cloud. Pas encore fait : ajouter
un second contact à un compte. Le nouveau code d'activation est fait (B52, ci-dessous).

#### L'écran « Comptes des parents » (B52, D-113) — `portail::rattachement`, `vues::comptes_parents`
| Service | Règles | Erreurs |
|---|---|---|
| `ouvrir_compte(fiche, identité vérifiée)` → `CodeRemis` | D84. Identifiant donné par le moteur : code officiel de l'école, sinon un mot de son nom et quatre chiffres, puis téléphone ou matricule, puis « -2 » s'il est pris (verrou sur l'identifiant). Un compte de secours détaché de la même fiche se reprend avec un code neuf, s'il est encore à remettre | `IDENTITE_A_VERIFIER`, `COMPTE_DEJA_RATTACHE`, `RATTACHEMENT_EN_ATTENTE` |
| `remettre_un_code(fiche, identité vérifiée)` → `CodeRemis` | Mot de passe et ancien code remplacés. Règle pure `peut_remettre_un_code` : compte ouvert par cette école, actif, sans contact vérifié, qui n'est pas du personnel | `COMPTE_VERIFIE`, `COMPTE_DU_PERSONNEL`, `COMPTE_OUVERT_AILLEURS`, `COMPTE_DESACTIVE`, `AUCUN_COMPTE_RATTACHE` |
| `rattacher_le_personnel(tuteur, compte, identité vérifiée)` | D35 : forme `personnel`, confirmée d'office | `PAS_DU_PERSONNEL`, `COMPTE_DEJA_LIE` |
| `classer_refus(fiche)` | Les demandes rejetées de la fiche quittent les listes (`deleted_at`) | `RIEN_A_CLASSER` |

`ecran_comptes(vue)` (`compte_portail.gerer`) : deux rubriques, cinq cartes, recherche (parent, enfant, téléphone, matricule), classe,
pages, fiche ouverte. L'état vient du compte de la fiche, sinon du dernier rattachement : un vieux refus ne revient pas après un
détachement. `a_recommencer` compte les mêmes demandes pour « Aujourd'hui ». Le code remis n'est rendu qu'une fois (`remise`).
Permission de `montrer` : `compte_portail.gerer` et `eleve.gerer`.

**Au cloud (`synchro::reception`).** Une copie de compte venue d'une école : contact vérifié → rien ne change ; code déjà servi ou
remplacé (`code_activation_perime`) → le reste passe, mot de passe et code du cloud gardés ; code neuf → il remplace, l'ancien est
périmé, les sessions se ferment. Une école écrit un compte qu'elle a fait naître (`origine_fiche`), sauf s'il a une affectation dans
une autre. Fiche d'élève reçue sans compte : celui du cloud reste, sauf si cette école l'avait rattaché.

### Sous-étape P2 — lectures des portails parent et élève
Règles reprises : D72, D73, D75, D77, D79, D68 (bulletin délivrable). Module
`coeur::portail::lecture`. Elles tournent **au cloud** sur les copies reçues des écoles
(elles marchent aussi sur une base d'école) ; elles prennent le compte de la personne
(`UtilisateurId`), pas de `Contexte` d'école : la personne voit ses enfants dans toutes
ses écoles.

**Accès à une inscription** (toutes les lectures sauf `enfants`) :
- parent : une tutelle de cette inscription, **ouverte au portail** (`acces_portail`), dont
  la fiche tuteur est liée à son compte (D75 : seulement les années où il était tuteur) ;
- élève : la fiche élève de l'inscription est liée à son compte ;
- sinon : `INTROUVABLE` — la réponse ne dit pas si l'élève existe (D79) ;
- puis la permission `portail.*` du rôle `parent` ou `eleve` **dans cette école**, ajustements
  de l'école compris (`domaine::droits`, `est_parent` / `est_eleve`) : sinon `INTERDIT` ;
- compte désactivé : `COMPTE_DESACTIVE`.

| Lecture | Permission | Contenu |
|---|---|---|
| `enfants` | — | Les inscriptions visibles, de la plus récente à la plus ancienne : élève, école (nom), année, niveau, classe, lien (parent ou élève), ce que la personne peut y voir, date de la dernière synchronisation de l'école |
| `notes` | `portail.notes_consulter` | Notes saisies (pas les « non saisie ») : date, matière, évaluation, sur combien, statut, valeur, période |
| `bulletins` | `portail.bulletins_consulter` | Bulletins valides (pas les annulés) **seulement si la délivrance est permise** (D68, `impayes::situation`) ; sinon aucun bulletin et le message de blocage. Rang et moyennes de classe imprimés sur le bulletin : les seules données d'autres élèves (D79) |
| `assiduite` | `portail.absences_consulter` | Absences, retards et départs (date, demi-journée, type, statut, motif), dispenses (matière, dates) |
| `finances` | `portail.finances_consulter` | Le compte de l'élève (`compte_de`, à la date demandée) et ses reçus (numéro, date, montant, mode, statut) |

Chaque lecture rend aussi `a_jour_au` : la dernière réception de l'école par le cloud
(`etat_synchro`), vide sur une base d'école (D77 : « notes à jour au 12/11 à 17 h »).

**[HYPOTHÈSE]** Les notes d'une période encore ouverte se voient dès leur saisie (la
référence ne prévoit pas de publication). Les routes HTTP des portails (sessions des
parents et élèves) viendront avec P3, qui y ajoute l'envoi des demandes.

### Sous-étape P3 — demandes du portail
Règles reprises : D78, D79, D51 (délai), D53 (notes à requalifier). Module
`coeur::portail::demandes`. Tables `demande_portail` (écrite au cloud) et
`reponse_demande` (écrite à l'école), D-036.

| Service | Où | Permission | Refus (codes) |
|---|---|---|---|
| `envoyer_demande` | cloud | `portail.demande_envoyer` du rôle parent, tutelle ouverte au portail | `MESSAGE_VIDE`, `CONTENU_TROP_LONG`, téléphone invalide, `FONCTION_A_VENIR` (recours, T7), `INTROUVABLE` (enfant ou absence d'un autre, D79), `INTERDIT` (élève, permission retirée), `ANNEE_CLOTUREE`, `TROP_DE_DEMANDES`, `ABSENCE_DEJA_JUSTIFIEE`, `DEMANDE_DEJA_ENVOYEE`, `MOTIF_INCONNU` |
| `retirer_demande` | cloud | l'auteur seul | `INTROUVABLE`, `DEMANDE_RETIREE`, `DEMANDE_DEJA_TRAITEE`, `COMPTE_DESACTIVE` |
| `demandes_envoyees` | cloud | `portail.demande_envoyer` | les demandes de l'auteur pour cet enfant, état, réponse, « à jour au » |
| `demandes_recues` | école | `demande_portail.traiter` | la plus ancienne d'abord ; ouvertes, ou toutes |
| `prendre_en_charge` | école | `demande_portail.traiter` | `DEMANDE_RETIREE`, `DEMANDE_DEJA_TRAITEE` ; sans effet si déjà prise |
| `traiter_demande` | école | `demande_portail.traiter` (+ `absence.justifier` ou `eleve.gerer` pour appliquer) | `REPONSE_REQUISE`, `APPLICATION_IMPOSSIBLE`, `DEMANDE_RETIREE`, `DEMANDE_DEJA_TRAITEE`, refus de la justification (motif, délai) |

Verrous : au cloud, un verrou par compte (limite du jour) puis par absence (une seule
justification ouverte) ; à l'école, la demande `FOR UPDATE`, et la base refuse de changer une
réponse définitive (`DEMANDE_DEJA_TRAITEE`). Une transaction par service ; l'application
(justification, téléphone) est dans la même transaction que la réponse.

État vu par le parent : `envoyee`, `prise_en_charge`, `acceptee`, `refusee`, `retiree` ;
une réponse définitive l'emporte sur un retrait croisé.

### Routes HTTP des portails (cloud, D-037)
Sans session : `POST /portail/compte` (demande de compte → `{demande, canal, destination}`
masquée), `POST /portail/compte/confirmation` (`{demande, code, identifiant, mot_de_passe}`
→ session), `POST /portail/compte/activation` (compte de secours → session),
`POST /portail/mot-de-passe/code` (même réponse pour un inconnu), `POST /portail/mot-de-passe`
(ferme toutes les sessions), `POST /portail/session` (connexion, garde des 5 essais).

Avec `Authorization: Bearer <jeton>` : `DELETE /portail/session`, `GET /portail/code-liaison`,
`GET /portail/enfants`, `GET /portail/inscriptions/{id}/notes`, `…/bulletins?le=AAAA-MM-JJ`,
`…/assiduite`, `…/finances?le=…`, `…/demandes`, `POST /portail/demandes`
(`{inscription, objet: {type, …}, contenu}`), `DELETE /portail/demandes/{id}`.
Les erreurs rendent `{code, message}` (D-037 point 8).

**Depuis D-114** : `GET /portail/ouverture` (sans session : `{codes}`, vrai si le cloud envoie de vrais codes ; sinon les deux demandes de code
répondent `CODES_NON_ENVOYES`) ; `GET /portail/accueil` ; `garder` (faux par défaut) dans la connexion, la confirmation et l'activation ; la session rend
`gardee` et `repos_minutes` ; un code envoyé rend aussi `phrase` ; le code de liaison rend `phrase` et `dessin`. Toutes les réponses de
`/portail/…` sont `no-store`. À la racine, le portail web lui-même (`PORTAIL_DOSSIER`, `synchro::site`).

- `accueil(utilisateur, maintenant)` (`portail::accueil`) : la personne et une carte par élève suivi, tout en phrases. Mêmes droits que les
  lectures de P2, revérifiés par chacune (D75, D79). Une carte par élève, celle de l'année qui court à cette date ; sinon la dernière finie ;
  sinon la prochaine. Un élève parti ou une année finie ne gardent que les frais (D-033). Une demi-journée manquée compte une fois, même
  avec un appel à chaque cours.
- `ouvrir_session(…, garder)`, `activer_et_ouvrir` : session gardée 30 jours, ou de passage (12 heures, 30 minutes sans rien faire). Un code
  d'activation faux compte dans les 5 essais. Le nom de connexion se retrouve sans tenir compte des majuscules, espaces et tirets, si un seul
  compte lui ressemble.

**Depuis D-115** (`portail::dossier`) : `GET /portail/inscriptions/{id}/dossier` et `GET /portail/inscriptions/{id}/page/{page}?choix=…`.

- `dossier(utilisateur, inscription, maintenant)` : l'élève, sa situation, une ligne par rubrique permise (son `genre` est la page à ouvrir), ses autres
  années (D75) avec, pour une année finie, ce qui y reste à payer (D-033 ; seulement pour qui lit les frais). Examens et discipline : seulement s'il y a quelque
  chose. Un changement de classe laisse deux inscriptions la même année (D63) : une seule année.
- `page(utilisateur, inscription, page, choix, maintenant)` : une seule forme pour toutes (`PagePortail` : titre, choix, phrase, grands chiffres, groupes
  de lignes, vide, remarque, fraîcheur), écrite en phrases.

| Page | Permission | Ce qu'elle dit |
|---|---|---|
| `note` | `portail.notes_consulter` | Les notes d'une période (la dernière d'abord) : type, nom, date, note sur son barème ; ce qui ne compte pas dans la moyenne. Aucune moyenne. |
| `bulletins`, `bulletin` | `portail.bulletins_consulter` | Un bulletin par période ; puis la feuille imprimée par l'école, mot pour mot (`vues::bulletins::feuille_de_famille`). Retenu (D68) ou en correction (D43) : c'est dit. |
| `absences` | `portail.absences_consulter` | Trois nombres, les jours un par un avec leur état, les dispenses sans leur motif. |
| `frais` | `portail.finances_consulter` | En retard, reste à payer, déjà payé ; les échéances par date ; à part, ce qui reste des années passées (D-033) ; les frais de l'année ; les reçus, annulés compris (D66). |
| `cours` | `portail.emploi_du_temps_consulter` | Trois semaines au choix ; les changements, jamais leur motif ; les jours fermés, avec leur raison. |
| `examens` | `portail.examens_consulter` | Examens blancs publiés, relevés nationaux recopiés. |
| `discipline` | `portail.discipline_consulter` | Sanctions visibles : nature, motif, dates, recours (D120). |

`choix` : le code d'une période ou d'une semaine rendu par la page, ou l'identifiant d'un bulletin rendu par la liste ; inconnu, il est ignoré (la
page par défaut), jamais une erreur. Refus : `DOSSIER_FERME` (422, le même pour l'enfant d'un autre et pour un dossier inconnu, D79),
`RUBRIQUE_FERMEE` (422), page inconnue `INTROUVABLE` (404).

Les lectures de P2 rendent aussi : `periode_du`, `type_evaluation`, `compte_dans_moyenne` (notes), `en_correction` (bulletins), `ex_aequo` (examens
blancs). Elles **ne rendent plus** ce que l'école n'imprime pas ou garde pour elle (E-262) : le rang caché, l'appréciation proposée, les absences et les
jours d'exclusion quand le bulletin ne les montre pas, le motif d'un changement de cours. `discipline` prend la date du jour en paramètre.

**Depuis D-116** (`portail::courrier`, `portail::ecrire`) : `GET /portail/page/{page}?choix=…` et
`GET /portail/ecrire?inscription=…&objet=…&cible=…`.

- `courrier::page(utilisateur, page, choix, maintenant)` : même forme que le dossier (`PagePortail`), sans inscription. `choix` : l'identifiant donné par
  une ligne, ou le nombre donné par « Voir les plus anciens » (de trente en trente).

| Page | Permission | Ce qu'elle dit |
|---|---|---|
| `messages` | `portail.messages_consulter` | À lire (tous), puis déjà lus ; l'élève concerné, l'école s'il y en a plusieurs, la date. |
| `message` | la même | Le texte entier ; `a_lire` : l'écran appelle alors `POST /portail/messages/{id}/lu`. Retiré : `MESSAGE_RETIRE` (422). |
| `demandes` | `portail.demande_envoyer` | En attente de l'école, puis terminées. Une demande d'une année close n'attend plus : « Sans réponse ». |
| `demande` | la même | Ce qui a été écrit, où elle en est aujourd'hui, la réponse ; « Retirer », ou « Expliquer autrement » après un refus. Jamais qui a répondu. |

- `ecrire::ecran(utilisateur, inscription?, objet?, cible?, maintenant)` : des choix (l'enfant, ce qu'on veut dire, quelle absence), un formulaire tout fait,
  ou pourquoi il n'y a rien à écrire. Le formulaire rend `cle`, `inscription`, `objet`, ses champs, et l'écran les renvoie remplis. `objet` : les types
  de demande, ou `retrait`.
- `envoyer_demande` reçoit `cle` (facultative) : c'est l'identifiant de la demande. Renvoyée avec le même contenu, même réponse et une seule demande ;
  avec un autre contenu, ou déjà retirée : `DEMANDE_DEJA_PARTIE`. Rend `{id, hors_delai, phrase}`.
- Refus nouveaux (422) : `EXPLICATION_VIDE` (ni raison ni mot), `NUMERO_DEJA_CONNU`, `DEMANDE_DEJA_ENVOYEE` étendu au même numéro et à toute explication
  ouverte de la même journée (D58), quelle que soit la demi-journée et le parent.
- `retirer_demande` rend `{phrase}`. `PagePortail` gagne `gestes` (les boutons, et ce qu'ils ouvrent), `suite` et `a_lire` ; `accueil` gagne `courrier`.
- `assiduite` rend l'absence à expliquer, l'état de la dernière explication envoyée, et la demande de la personne si elle est d'elle ; `discipline`,
  le recours de la même façon.

### Routes du bureau (serveur d'école, D-041)
Le poste du bureau est un appareil inscrit (`type = poste`) : `POST /appareil/session`
(`{cle, identifiant, mot_de_passe}`, en-tête `X-Heure-Appareil`), puis chaque appel avec
`Authorization: Bearer <jeton>` et `X-Heure-Appareil`. Garde : 5 mots de passe faux en
15 minutes → `TROP_D_ESSAIS` (429), remis à zéro par une connexion réussie.

Forme : `POST /bureau/<module>/<service>`, corps JSON aux noms des paramètres du service ;
la réponse est le résultat du service. Une date absente (`le`, `jour`, `date`) vaut
aujourd'hui. Champ inconnu, à toute profondeur → `CORPS_INVALIDE` (422). Session vérifiée
avant le corps. Erreurs `{code, message}` : 422 règle, 403 permission, 404, 409 version,
401 session.

| Module | Routes (le nom du service, sauf mention) |
|---|---|
| — | `moi` (compte, école, poste, permissions) ; `compte/activer` sans session (`{identifiant, code, mot_de_passe}`) |
| `acces` | `personnel`, `appareils`, `affecter`, `retirer_affectation`, `ajuster_permission`, `annuler_ajustement`, `creer_compte` (`creer_compte_secours`), `creer_fonction`, `definir_permissions_fonction`, `desactiver_fonction`, `inscrire_appareil`, `nouvelle_cle_appareil`, `revoquer_appareil` |
| `etablissement` | `salles`, `enseignants`, `situer_ecole`, `ajouter_cycles`, `creer_salle`, `modifier_salle`, `creer_enseignant`, `modifier_enseignant`, `retirer_enseignant` |
| `annee` | `annees`, `calendriers`, `programme`, `classes`, `nom_propose` (`{niveau, serie, section}`), `programme_de_la_classe`, `ouvrir_annee`, `parametrer_annee`, `demarrer_annee`, `cloturer_annee`, `ouvrir_calendrier`, `poser_periode`, `creer_classe`, `modifier_classe`, `attribuer`, `retirer_attribution`, `poser_programme`, `modifier_programme`, `retirer_programme` |
| `assiduite` | `faire_l_appel` (`rattrapage` facultatif = jour passé), `accorder_dispense`, `retirer_dispense`, `dispenses`, `signaler_absence_enseignant`, `trancher_absence_enseignant`, `absences_des_enseignants`, `justifier`, `signaler_depart`, `appel_du_jour`, `classes_sans_appel`, `compteurs_eleve`, `eleves_au_dessus_du_seuil`, `motifs_absence`, `regler_assiduite`, `declarer_jour_sans_cours`, `modifier_jour_sans_cours`, `retirer_jour_sans_cours` |
| `discipline` | `types_de_faute`, `types_de_sanction`, `declarer_type_faute`, `declarer_type_sanction`, `retirer_type` (`{sanction, code}`), `adopter_types_proposes`, `reglages`, `regler`, `feuille_de_conduite`, `saisir_conduite`, `seuils`, `poser_seuil`, `retirer_seuil`, `alertes` (`le` facultatif), `signaler_incident`, `impliquer`, `retirer_implication`, `classer_incident`, `tenir_conseil`, `prononcer_sanction`, `informer_tuteur`, `annuler_sanction`, `incidents`, `sanctions` (`inscription` facultatif), `conseils` |
| `evaluation` | `evaluations`, `feuille_de_notes`, `moyennes_provisoires`, `ponderer`, `retirer_ponderation`, `creer_evaluation`, `modifier_evaluation`, `supprimer_evaluation`, `saisir_notes`, `preparer_cloture`, `cloturer_periode`, `rouvrir_periode`, `fermer_reouverture`, `bulletins`, `bulletin`, `reouvertures`, `apprecier_bulletin`, `apprecier_matiere`, `accorder_distinction`, `retirer_distinction`, `preparer_decisions`, `decider` |
| `finances` | `modes_acceptes`, `types_de_frais`, `tarifs`, `accepter_modes`, `declarer_type_frais`, `retirer_type_frais`, `poser_tarif`, `retirer_tarif`, `proposer_echeancier`, `poser_echeancier`, `compte`, `frais_manquants`, `fratries`, `types_de_reduction`, `rattraper_frais`, `souscrire`, `annuler_frais`, `poser_echeancier_eleve`, `declarer_type_reduction`, `retirer_type_reduction`, `accorder_reduction`, `annuler_reduction`, `encaisser`, `repartition_proposee`, `annuler_paiement`, `recu`, `imprimer_recu`, `paiements`, `caisse_du_jour`, `arreter_caisse`, `valider_arrete`, `arretes`, `poser_politique`, `retirer_politique`, `politiques`, `accorder_derogation`, `retirer_derogation`, `derogations`, `impayes`, `delivrance_autorisee` |
| `messages` | `boite`, `lire`, `ecrire`, `apercu`, `annuler`, `ecrits`, `suivi_envois`, `credits`, `canaux`, `regler_canal`, `silence`, `regler_silence`, `modeles`, `creer_modele`, `modifier_modele`, `modifier_coordonnees`, `propositions`, `regles`, `regler_notification`, `reconduire_regles` |
| `portail` | `demandes_recues` (`toutes` facultatif), `prendre_en_charge`, `traiter_demande`, `rattachements`, `rattacher_compte`, `detacher_compte`, `creer_compte` (`creer_compte_portail_secours`) |
| `scolarite` | `inscriptions` (`classe` ou `non_reparties` facultatifs), `rechercher_eleves`, `tuteurs`, `tutelles`, `inscrire`, `modifier_eleve`, `quitter`, `changer_de_classe`, `rechercher_doublons`, `ecarter_doublon`, `fusionner_eleves`, `controler_import`, `importer_eleves`, `proposer_reinscriptions`, `reinscrire`, `placer`, `placer_plusieurs` (`placements: [[inscription, classe]]`), `retirer_de_la_classe`, `proposer_repartition`, `effectifs`, `creer_tuteur`, `modifier_tuteur`, `rattacher_tuteur`, `designer_contact_principal`, `regler_acces_portail`, `detacher_tuteur` |

**Première installation (D-117, `synchro::installation`, `coeur::vues::premiere`)** : quatre routes sans session, `/bureau/installation` et
`/creer`, `/relier`, `/nouveau_code` dessous. Elles ne répondent qu'à l'ordinateur du serveur : adresse de l'appelant en boucle locale, nom demandé
(`Host`) `127.0.0.1`, `localhost` ou `[::1]`, en-tête `X-Heure-Appareil` ; sinon `SUR_LE_SERVEUR_SEULEMENT` (422).

| Route | Fait | Refus |
|---|---|---|
| `installation` | l'état (`a_creer`, `directeur_attendu`, `installe`), les choix de l'écran, la personne attendue | — |
| `installation/creer` | `DemandeInstallation` : école, directeur, appareil serveur, poste « Poste du serveur » et sa clé, une transaction ; rend `{cle, phrase, remise}` | `CYCLE_MANQUANT`, `CYCLE_INCONNU`, `FORMAT_INVALIDE`, `MOT_DE_PASSE_TROP_COURT`, `DEJA_INSTALLE` |
| `installation/relier` | `{identifiant, mot_de_passe}` d'une personne qui a `appareil.gerer` : un poste de plus, prochain numéro (D148), premier nom libre | `IDENTIFIANTS_INCORRECTS`, `TROP_D_ESSAIS` (429), `INTERDIT` (403) |
| `installation/nouveau_code` | un autre code pour le premier directeur, tant qu'aucun compte n'a de mot de passe | `CODE_DEJA_SERVI` |

Commandes du serveur : `serveur-ecole installer <fichier.json>` (première installation,
code d'activation du directeur s'il n'a pas de mot de passe) et
`serveur-ecole inscrire-poste <identifiant> <code> <nom>` (mot de passe sur l'entrée
standard, `appareil.gerer`, affiche la clé du poste une fois).

### Sous-étape P4a — messages écrits à la main et boîtes de réception (`coeur::messages`, D-038)
Repris : D125 à D132, D168, D170 (référence `core/communication.py`, `data/communication.py`).

| Service | Permission | Garde-fous | Résultat / erreurs |
|---|---|---|---|
| `regler_canal` | `communication.parametrer` | expéditeur SMS requis en mode plateforme, ≤ 11 caractères ; une ligne par canal (`ON CONFLICT`) | id ; `EXPEDITEUR_REQUIS`, `EXPEDITEUR_SMS_INVALIDE` |
| `canaux` | `communication.consulter` ou `parametrer` | — | réglages |
| `creer_modele`, `modifier_modele` (version) | `communication.parametrer` | objet pour portail et e-mail ; champs connus ; nom unique par canal | `OBJET_REQUIS`, `CHAMP_INCONNU`, `MODELE_EN_DOUBLE` |
| `modeles` | qui écrit ou règle | — | modèles, avec leur coût en SMS |
| `modifier_coordonnees` (version) | `eleve.gerer` | e-mail valide, WhatsApp au format, canal préféré joignable | version ; `EMAIL_INVALIDE`, `PREFERENCE_SANS_ADRESSE`, `WHATSAPP_SANS_ACCORD` |
| `ecrire_message` | `message.envoyer`, ou `message.envoyer_siennes` (familles de ses classes) | cible du public ; année ouverte ; canaux allumés, aucun pour le personnel ; pas de champ individuel en collectif ; champs remplis ; au moins un destinataire | `MessageEcrit` ; `CIBLE_REQUISE`, `CIBLE_INCOHERENTE`, `CANAL_ETEINT`, `CANAL_INUTILE`, `MESSAGE_COLLECTIF_INDIVIDUEL`, `CHAMP_NON_REMPLI`, `AUCUN_DESTINATAIRE`, `PAS_SA_CLASSE`, `PUBLIC_NON_PERMIS` |
| `apercu_message` | idem | la même préparation, annulée | `MessageEcrit` sans id |
| `annuler_message` (version) | `message.envoyer`, ou l'auteur | `FOR UPDATE` ; déjà annulé ; année ouverte | version ; `MESSAGE_DEJA_ANNULE`, `PAS_SON_MESSAGE` |
| `messages_ecrits` | `communication.consulter` (tous), sinon les siens | — | suivi : destinataires, sans compte, lus |
| `boite_personnel`, `lire_message_personnel` | aucune (sa boîte) | annulé invisible ; année clôturée : rien | boîte (`non_lus`) |
| `boite_portail`, `lire_message_portail` (cloud) | `portail.messages_consulter` ; tutelle avec accès au portail l'année du message (D75) | message d'un autre : `INTROUVABLE` | boîte ; la lecture descend vers l'école |

Destinataires : familles = tuteurs (tutelles en cours) des élèves inscrits que le public
désigne, éventuellement les seuls contacts principaux ; adresse figée = celle du premier
canal externe retenu. Personnel = comptes ayant une affectation en cours hors rôle de
portail, et enseignants actifs (par leur fiche s'ils n'ont pas de compte). Base : message et
destinataires figés (`MESSAGE_FIGE`, `DESTINATAIRE_FIGE`), un annulé ne revit pas
(`MESSAGE_ANNULE`). Routes : `GET /portail/messages`, `POST /portail/messages/{id}/lu`.


### Sous-étape P4b — messages automatiques (`coeur::messages::{regles, automatiques}`, D-039)

**`regler_notification(ctx, ReglageNotification)`** — permission `message.parametrer`.
Une règle par (année, événement), réglée de nouveau par la même action (upsert).
- Refus : `HEURE_REQUISE` (résumé sans heure, ou heure sans résumé), `VALIDITE_INVALIDE`,
  `Introuvable`,
  `MODELE_INCOMPATIBLE` (autre événement ; aussi en base), `MODELE_EN_DOUBLE`,
  `MODELE_INACTIF`, `MODELE_MANQUANT` (boîte ou canal demandé sans modèle),
  `CANAL_ETEINT`, `ANNEE_CLOTUREE`, `INTERDIT`.
- `actif_depuis` posé à l'activation, gardé si la règle reste active, effacé à l'extinction.
- Les modèles de la règle sont remplacés (anciens retirés en douceur).

**`regles(ctx, annee)`** (consulter ou paramétrer), **`propositions()`** (textes de D170,
champs remplis), **`reconduire_regles(ctx, de, vers)`** (rend le nombre
reconduit ; événement déjà réglé laissé tel quel).

**`passe_des_messages(pool, maintenant) → RapportPasse { crees, annules }`** — sans
contexte (le moteur écrit, `auteur_id` vide) ; appelée par `ClientCloud::synchroniser`
avant la montée. Pour chaque année non clôturée ayant une règle, dans une transaction et
sous verrou consultatif :
1. retirer les messages dont un fait n'a plus lieu (absence absente ou de type changé,
   paiement non valide, bulletin non valide) ;
2. relever les faits nés après `actif_depuis` et non encore dits (clés `absence:<id>:<type>`,
   `paiement:<id>:<inscription>`, `demande:<réponse>`, `bulletin:<id>`,
   `echeance:<frais>:<date>`, `impaye:<frais>:<date>`) ; les échéances, une fois par jour
   (`relecture_comptes`, table locale) ;
3. écrire un message par fait (immédiat), ou un résumé par élève à partir de l'heure dite
   (clé `resume:<événement>:<inscription>:<jour>`) ; contenu du modèle de la boîte,
   textes externes des modèles des canaux allumés, envoi externe différé hors silence de
   nuit, `perime_le` = maintenant + validité ; destinataires selon la règle (la demandeuse
   seule pour une réponse), adresse selon le canal préféré et le refus des messages
   automatiques.

Tests : `coeur/tests/notifications.rs` (8) ; `synchro/tests/portail.rs`
`l_absence_arrive_dans_la_boite_a_la_synchronisation`.

### Sous-étape P5 — envoi dehors par le cloud (`coeur::messages::envois`, D-040)

**`regler_silence(ctx, Silence{debut, fin})`** — `communication.parametrer` ; refus
`SILENCE_INVALIDE`. **`silence(ctx)`** lit la plage (défaut 20 h – 7 h). La plage sert à
l'écriture (`programme_pour`) et au départ (cloud).

**`expedier(pool, fournisseur, maintenant) → Expedition`** — au cloud, sans contexte,
chaque minute (`serveur-cloud`). Par école, sous verrou consultatif (une école déjà en
cours est laissée) :
1. abandonner les envois en attente d'un message annulé, retiré ou périmé ;
2. ouvrir le prochain canal de chaque destinataire tuteur sans envoi en route (ordre
   recalculé sur la fiche du jour et les canaux allumés) ;
3. hors plage de silence, et `programme_pour` passé : remettre au fournisseur ; crédit
   compté sur la passe (mode plateforme) ; remis → `envoye`, unités, débit dans la même
   transaction ; panne → tentative + 1, échec à 3 ; refus → échec, et retour en 2 (trois
   tours au plus).

**`noter_accuse(pool, envoi, delivre|lu, le)`** — n'avance jamais en arrière ; refus
`ACCUSE_INVALIDE`. **`crediter(pool, ecole, canal, achat|ajustement, unites, montant,
reference)`** — refus `MOUVEMENT_INCOHERENT`, `MONTANT_INVALIDE`.

À l'école : **`credits(ctx)`** (consulter ou paramétrer), **`suivi_envois(ctx, message)`**
(consulter, ou l'auteur), **`clore_les_messages(pool)`** (avant chaque synchronisation).

Tests : `coeur/tests/envois.rs` (3) ; `synchro/tests/portail.rs`
`le_sms_part_du_cloud_et_son_sort_redescend`.

## Tranche T7 — discipline (`coeur::discipline`, D-042)

### Sous-étape D1 — incidents, sanctions, conseil, recours (D112 à D117, D120, D122, D123, D124)
Permissions (`domaine::discipline`) : `incident.signaler`, `sanction.prononcer_mineure`,
`sanction.prononcer_mineure_siennes`, `sanction.prononcer_majeure`,
`sanction.prononcer_definitive`, `sanction.annuler`, `conseil_discipline.gerer`,
`discipline.consulter`, `discipline.consulter_siennes`, `discipline.parametrer`,
`portail.discipline_consulter`.

| Service | Permission | Règles et refus |
|---|---|---|
| `declarer_type_faute`, `declarer_type_sanction`, `retirer_type`, `adopter_types_proposes` | `discipline.parametrer` | code `^[A-Z0-9_]{1,20}$` ; durée maximale seulement pour une exclusion temporaire (`DUREE_INCOHERENTE`) ; nature d'un type employé figée (`NATURE_EMPLOYEE`) ; types proposés pris seulement par une liste vide, ceux retirés reviennent (D-099) |
| `signaler_incident` | `incident.signaler` | date pas dans le futur (`INCIDENT_FUTUR`), dans l'année (`INCIDENT_HORS_ANNEE`) ; type connu et actif (`TYPE_FAUTE_INCONNU`) ; élèves impliqués facultatifs, un rôle chacun (`ELEVE_DEJA_IMPLIQUE`) |
| `impliquer`, `retirer_implication` | celui qui a signalé, ou `discipline.consulter` | un élève sanctionné pour cet incident ne se retire pas (`ELEVE_SANCTIONNE`) |
| `classer_incident` | sanction mineure ou majeure | version attendue (`MODIFIEE_ENTRE_TEMPS`) |
| `tenir_conseil` | `conseil_discipline.gerer` | pas dans le futur (`CONSEIL_FUTUR`) ; tuteur convoqué au moins la veille (`CONVOCATION_TARDIVE`) |
| `prononcer_sanction` | selon le niveau de la nature | inscription en cours (`INSCRIPTION_CLOSE`, verrou exclusif) ; enseignant : ses classes (`PAS_SA_CLASSE`) ; décision pas dans le futur (`DECISION_FUTURE`) ; dates exigées ou interdites selon la nature (`SANCTION_DATES_REQUISES`, `SANCTION_SANS_DATES`) ; majeure commencée : tuteur informé (`TUTEUR_A_INFORMER`), jamais après le début (`TUTEUR_INFORME_TROP_TARD`) ; définitive : conseil du même élève tenu avant (`CONSEIL_REQUIS`, `CONSEIL_AUTRE_ELEVE`) ; sanction d'un incident : l'élève en est l'auteur (`SANCTION_SANS_AUTEUR`) ; exclusion : jours de cours ≤ durée du type (`EXCLUSION_TROP_LONGUE`), jamais deux le même jour (`EXCLUSIONS_CHEVAUCHEES`). Effets : incident `traite` ; exclusion temporaire : absences de ces jours retirées (`absences_retirees`) ; définitive : l'inscription part (`exclu`, au premier jour) |
| `informer_tuteur` | le niveau de la sanction | pas dans le futur (`INFORMATION_FUTURE`) ; version attendue |
| `annuler_sanction` | `sanction.annuler` | motif (`MOTIF_REQUIS`) ; pas déjà annulée (`SANCTION_DEJA_ANNULEE`) ; pas exécutée (`SANCTION_EXECUTEE`) ; définitive annulée : l'élève revient |
| Recours (portail, `envoyer_demande` type `recours_sanction`) | le compte famille, `portail.demander` | sanction de l'élève, visible, non annulée (sinon `Introuvable`) ; motif (`MOTIF_RECOURS_REQUIS`) ; un seul par sanction (`DEMANDE_DEJA_ENVOYEE`, verrou consultatif) |
| `traiter_demande` d'un recours | `sanction.annuler` | accepté → sanction annulée « Recours accepté : … », même exécutée (`appliquee = true`) ; refusé → elle reste |

Lectures : `incidents(annee)` (avec les élèves impliqués), `sanctions(annee, inscription?)`
(état, niveau, `tuteur_a_informer`), `conseils(annee)` ; `discipline.consulter` voit tout,
`discipline.consulter_siennes` ses incidents et les sanctions des élèves de ses classes.
Portail : `discipline(inscription)` → sanctions visibles non annulées (type, nature, motif,
dates, état, recours), jamais l'incident ; route `GET /portail/inscriptions/{id}/discipline`.
Appel : un exclu ce jour-là → ligne refusée `ELEVE_EXCLU` ; `appel_du_jour.exclus`.
La base refuse : effacer une sanction (`SANCTION_JAMAIS_EFFACEE`), changer une annulée
(`SANCTION_ANNULEE_FIGEE`), une absence pendant une exclusion (`ELEVE_EXCLU`, verrou partagé
sur l'inscription contre la course avec la sanction).

### Sous-étape D2 — conduite, seuils, archivage, bulletin, message (D118 à D122, D-043)

| Service | Permission | Règles et refus |
|---|---|---|
| `regler_discipline(annee, version, regles)` | `discipline.parametrer` | conduite comptée ⇒ active et coefficient > 0 (`CONDUITE_INCOHERENTE`, `COEFFICIENT_REQUIS`, base aussi) ; coefficient lisible (`VALEUR_INVALIDE`) ; année ouverte ; version |
| `saisir_conduite(classe, periode, lignes)` | `note_conduite.saisir`, ou `…_siennes` pour le titulaire (`PAS_TITULAIRE`) | conduite active (`CONDUITE_INACTIVE`) ; période du calendrier de la classe ; période ouverte (`PERIODE_CLOTUREE`) ; par ligne : doublon, autre classe, valeur, barème (`NOTE_HORS_BAREME`), appréciation ≤ 500, version lue (`MODIFIEE_ENTRE_TEMPS`) ; valeur vide = retrait. Une ligne fautive n'empêche pas les autres |
| `poser_seuil`, `changer_seuil`, `retirer_seuil` | `discipline.parametrer` | nombre ≥ 1 ; type **ou** catégorie (`SEUIL_CIBLE_INCOHERENTE`) ; type connu et actif (`TYPE_FAUTE_INCONNU`) ; changer et retirer portent la version lue ; un par cible et portée (`SEUIL_EXISTANT`) |

Lectures : `reglages_discipline(annee)` (avec la version de l'année) ;
`feuille_de_conduite(classe, periode)` (note, appréciation, version, incidents de la
période) ; `seuils(annee)` ; `alertes_discipline(annee, le?)` (`discipline.consulter` :
élève, classe, seuil, incidents comptés ; sans suite exclus). Archivage : les lectures de
discipline d'une année archivée exigent `discipline.archives_consulter` ; le portail et le
tirage ne la montrent plus. Bulletin : `note_conduite`, `jours_exclusion`, `sanctions` (si
affichées), ligne `conduite`. Notes : « absent justifié » appuyé sur une exclusion en mode
`exclue`. Message automatique `sanction` (champs `date`, `motif` = type de sanction).

## Tranche T7 — transferts entre écoles, TR1 (D26, D33, D-044, D-045)

Module `coeur::scolarite::transferts`. Permission : `transfert.gerer` (directeur, secrétaire).

| Service | Règles et refus |
|---|---|
| `emettre_transfert({inscription, date?, motif?, destination?})` → `Exeat{id, code, date_emission}` | comme un départ (`INSCRIPTION_CLOSE`, dates de l'année) ; l'inscription passe à `transfere` à la date ; code unique, numéroté sous verrou de l'école ; textes ≤ 500 et 200 |
| `annuler_transfert(id, version, motif)` | motif (`MOTIF_REQUIS`), année ouverte, déjà annulé (`TRANSFERT_ANNULE`), version (`MODIFIEE_ENTRE_TEMPS`) ; l'élève revient (`inscrit`), homonymes recalculés |
| `recevoir_transfert({annee, dossier, niveau?, serie?, date_entree?})` → `Recu` | format (`DOSSIER_FORMAT_INCONNU`), autre école (`TRANSFERT_MEME_ECOLE`), même année nationale (`ANNEE_DIFFERENTE`), une fois (`TRANSFERT_DEJA_RECU`), entrée ≥ exeat (`ENTREE_AVANT_EXEAT`), notes dans leur barème (`DOSSIER_INVALIDE`) ; fiche reprise avec son identifiant, matricule d'ici, inscription sans classe ; notes et absences reçues à part |

Lectures : `transferts(annee)` (les exeats) ; `dossier_de_transfert(id)` (le dossier à
remettre, refusé s'il est annulé) ; `recu_de(inscription)` (le dossier reçu, pour le
parcours ; `transfert.gerer` ou `eleve.gerer`). Moyennes (D33) : les notes reçues comptent
avec celles de la chaîne. Compteurs d'absences du bulletin : les absences reçues aussi.
Routes du bureau : `/bureau/scolarite/{emettre_transfert, annuler_transfert, transferts,
dossier_de_transfert, recevoir_transfert, transfert_recu}`.

## Tranche T7 — transferts entre écoles, TR2a (D-044 points 5 à 7, D-046)

| Service | Où | Règles et refus |
|---|---|---|
| `synchro::transferts::recevoir_par_code({annee, code, nom, niveau?, serie?, date_entree?})` → `Recu` | école | `transfert.gerer` vérifiée avant d'appeler le cloud ; puis le dossier du cloud, reçu comme en TR1 (mêmes refus) |
| `transferts::dossier_par_code(ecole, code, nom)` (route `POST /sync/dossier_transfert`, clé de liaison) | cloud | `ECOLE_PAS_ENCORE_SYNCHRONISEE` ; code (casse ignorée) et nom (accents et casse ignorés) : `EXEAT_INCONNU` ; `TRANSFERT_MEME_ECOLE`, `TRANSFERT_ANNULE`, `TRANSFERT_DEJA_RECU` (reçu dans une autre école) |
| `transferts::controler_transferts()` → `{controles, non_conformes, malgre_annulation}` | cloud, chaque minute | une fois par dossier reçu dont l'exeat est connu ; écrit `controle_transfert` (descend à l'accueil) et `accuse_transfert` (descend à l'origine), dans une transaction ; rejouable |
| `annuler_transfert` | école d'origine | en plus : `TRANSFERT_DEJA_RECU` après l'accusé (et la base) |

Lectures : `transferts(annee)` montre `recu_le` et `recu_malgre_annulation` ; `recu_de` montre
le `controle` (conforme, écarts, annulé à l'origine). Route du bureau :
`/bureau/scolarite/recevoir_par_code`.

## Tranche T7 — transferts entre écoles, TR2b (D-044 points 8 et 9, D-046)

| Service | Règles et refus |
|---|---|
| `dossier_de_fin_d_annee(inscription)` → `DossierFinAnnee` (lecture, `transfert.gerer`) | `DECISION_MANQUANTE`, `DECISION_EN_ATTENTE`, `REINSCRIT_ICI` ; rien n'est écrit |
| `recevoir_fin_d_annee({annee, dossier, niveau?, serie?, date_entree?})` → `Admis{inscription, eleve, matricule, fiche_connue, niveau, redoublant}` | `transfert.gerer` ; `DOSSIER_FORMAT_INCONNU`, `TRANSFERT_MEME_ECOLE`, `DECISION_EN_ATTENTE`, `NIVEAU_A_CHOISIR`, `ANNEE_NON_SUIVANTE`, `DOSSIER_DEJA_RECU` ; fiche reprise, inscription au niveau de la décision, `admission_recue` figée |
| `partis_sans_exeat(annee, au)` → `[PartiSansExeat{inscription, nom, prenom, classe, derniere_presence, jours_d_absence}]` (lecture, `eleve.gerer`) | inscrits d'une classe, absents à chaque appel depuis plus du délai d'abandon ; les plus longs d'abord |

Routes du bureau : `/bureau/scolarite/{dossier_de_fin_d_annee, recevoir_fin_d_annee,
partis_sans_exeat}`.

## Tranche M11a — examens blancs (`coeur::examens::blancs`, D109, D110, D-047)

| Service | Règles et refus |
|---|---|
| `creer_session({annee, libelle, niveau, serie?, date_debut, date_fin, compte_dans_moyennes})` → `SessionExamenBlancId` | `examen_blanc.gerer` ; période déduite des dates ; `NIVEAU_INCONNU`, `SERIE_INCONNUE`, `SERIE_REQUISE`, `DATES_INCOHERENTES`, `SESSION_HORS_PERIODE`, `PERIODE_CLOTUREE`, `EXAMEN_BLANC_NON_PONDERE`, `LIBELLE_DEJA_UTILISE` |
| `retirer_session(session, version)` | en préparation seulement ; épreuves retirées avec (suppression logique) |
| `ajouter_epreuve(session, {matiere, coefficient?, date, heure_debut?, heure_fin?, note_sur?, correcteur?})` → `EpreuveExamenBlancId` | `EPREUVE_HORS_PROGRAMME`, `EPREUVE_HORS_SESSION`, `EPREUVE_EXISTANTE`, `HEURES_INCOHERENTES`, `SESSION_LANCEE` |
| `retirer_epreuve(epreuve)` | `SESSION_LANCEE` |
| `lancer_session(session, version)` → `Lancement{version, classes, evaluations}` | `MODIFIEE_ENTRE_TEMPS`, `SESSION_SANS_EPREUVE`, `SESSION_SANS_CLASSE`, `ATTRIBUTIONS_MANQUANTES` (liste), `PERIODE_CLOTUREE`, `EXAMEN_BLANC_NON_PONDERE` ; une évaluation `EXAMEN_BLANC` par classe et par épreuve |
| `saisir_notes` (inchangé pour l'appelant) | sur une épreuve : correcteur (`examen_blanc.noter_siennes`) ou gestionnaire ; `SESSION_PUBLIEE` hors réouverture de la période |
| `publier_session(session, version)` → `Publication{version, resultats, sans_moyenne}` | statut `en_cours` ; résultats figés (moyenne, base, rang sur la session, mention) ; verrou de la session : deux publications simultanées → une seule série |
| `creer_session_prete(demande, avec_epreuves)` → session et nombre d'épreuves (D-105) | `creer_session`, puis une épreuve par matière du programme, sur les jours ouverts |
| `modifier_session(session, version, demande)`, `modifier_epreuve(epreuve, version, demande)`, `ajouter_programme(session)` (D-105) | en préparation seulement ; mêmes refus que la création ; `MODIFIEE_ENTRE_TEMPS` ; les épreuves suivent les dates |
| `annuler_lancement(session, version)` (D-105) | en cours → préparation, feuilles vides retirées ; `SESSION_NOTEE` dès une note (en base) ; verrou de la session, que la saisie des notes prend aussi |
| `droit_de_feuille(epreuve, enseignant)` (interne, D-105) | lire et noter : une seule règle pour la feuille, la saisie et les listes |
| `rouvrir_session(session, version)` → version | publiée → en cours ; résultats annulés (gardés) |
| `fermer_reouverture` (D43) | refait les sessions publiées de la période dont un résultat a changé |
| `sessions(annee)` → `[SessionVue]` ; `resultats(session, historique)` → `[ResultatVue]` (lectures) | `examen_blanc.gerer` ou `examen_blanc.noter_siennes` |
| portail `examens(utilisateur, inscription)` → `ExamensPortail` | `portail.examens_consulter` ; sessions publiées seulement |

Routes du bureau : `/bureau/examens/{creer_session, retirer_session, ajouter_epreuve,
retirer_epreuve, lancer_session, annuler_lancement, publier_session, rouvrir_session, sessions, resultats}` ;
portail : `GET /portail/inscriptions/{id}/examens`.

## Tranche M11b — examens nationaux (`coeur::examens::nationaux`, D111, D-048)

| Service | Règles et refus |
|---|---|
| `enregistrer_releves({annee, examen, date, lignes: [{inscription, serie_suivante?, moyenne?, moyenne_sur?, mention?, numero_candidat?, centre?, reference_releve?, notes: [{epreuve, matiere?, note?, note_sur?, coefficient?}]}]})` → `BilanReleves{enregistres, admis, a_completer, refus}` | `examen_national.saisir` ; `EXAMEN_INCONNU`, `DATE_INVALIDE` ; par ligne : `DEMANDE_EN_DOUBLE`, `INTROUVABLE`, `ELEVE_PARTI`, `RELEVE_AUTRE_NIVEAU`, `RELEVE_EXISTANT`, `SERIE_INCONNUE`, `NOTE_HORS_BAREME`, `MATIERE_INCONNUE`, `EPREUVE_SANS_INTITULE` ; à compléter : `SERIE_A_CHOISIR`, `DECISION_A_PRENDRE`, `DEJA_REINSCRIT` ; décision → admis au niveau suivant, même l'année close |
| `corriger_releve(releve, version, contenu)` → version | `MODIFIEE_ENTRE_TEMPS`, `NOTE_HORS_BAREME` ; contenu et notes remplacés |
| `retirer_releve(releve, version)` → `Retrait{decision_remise_en_attente}` | `DEJA_REINSCRIT` ; admis → en attente d'examen |
| `candidats(annee)` → `[CandidatVue{…, etat: admis / en_attente / decide / sans_decision, releve}]` ; `releves(inscription)` → `[ReleveVue]` (lectures) | `examen_national.saisir` |
| portail `examens` | ajoute `examens_nationaux` (les relevés de l'élève) |
| `dossier_de_fin_d_annee` (TR2b) | emporte `examens_nationaux` |
| passe des messages | `ResultatExamenBlanc` : un message par résultat publié, retiré à la réouverture |

| `declarer_admis(demande)` → `BilanReleves` (D-106) | comme `enregistrer_releves`, mais complète le relevé déjà là de la même inscription (série donnée plus tard, liste recopiée à deux) |
| `declarer_non_admis(annee, examen, inscriptions, date)` → `{redoublent, refus}` (D-106) | `decision.gerer` ; en attente → redouble, même l'année close ; par élève : `INTROUVABLE`, `RELEVE_AUTRE_NIVEAU`, `RELEVE_EXISTANT`, `DECISION_A_PRENDRE`, `DEJA_DECIDE` |
| `remettre_en_attente(inscription)` (D-106) | `decision.gerer` ; décision d'une classe d'examen, sans relevé ; `DEJA_REINSCRIT`, `MODIFIEE_ENTRE_TEMPS` |

Les écritures verrouillent les inscriptions dans le même ordre : deux personnes qui recopient la même liste s'attendent, aucune
ne perd son lot.

Routes du bureau : `/bureau/examens/{enregistrer_releves, corriger_releve, retirer_releve,
candidats, releves}`.

## Tranche M9a — emploi du temps (`coeur::emploi_du_temps`, D98 à D104, D106, D-049)

| Service | Règles et refus |
|---|---|
| `creer_grille({annee, cycle?, libelle, creneaux})`, `ajouter_creneaux(grille, creneaux)` (`{jours, heure_debut, heure_fin, type_creneau, libelle?}`), `retirer_creneau`, `reconduire_grilles(annee)` → nombre | `emploi_du_temps.gerer` ; `CYCLE_INCONNU`, `GRILLE_EXISTANTE`, `JOUR_INVALIDE`, `HEURES_INCOHERENTES`, `CRENEAUX_CHEVAUCHES`, `JOUR_DE_REPOS`, `CRENEAU_UTILISE`, `ANNEE_CLOTUREE` |
| `creer_version({annee, libelle, date_debut, copier_de?, motif?})` → `{id, seances_copiees, seances_ecartees}` | `MOTIF_REQUIS` (copie sans motif), `LIBELLE_DEJA_UTILISE`, `VERSION_HORS_ANNEE` |
| `modifier_version(id, version, libelle, date_debut)`, `consulter_enseignants(id, version, oui/non)`, `retirer_version(id, version)` | `MODIFIEE_ENTRE_TEMPS`, `VERSION_FIGEE` ; modifier : `LIBELLE_DEJA_UTILISE`, `VERSION_HORS_ANNEE` ; montrer : `VERSION_VIDE` (D-081) |
| `publier_version(id, version)` → `{version, remplacee, alertes, changements_retires}` | `VERSION_VIDE`, `CONFLITS_BLOQUANTS` (nombre et premier conflit en clair), `VERSION_AVANT_PRECEDENTE`, `VERSION_FIGEE` ; la précédente → remplacée la veille ; année verrouillée |
| `seances::{placer_seance(version, attribution, place), deplacer_seance(seance, place)}` → `{seance, conflits}` ; `retirer_seance`, `verrouiller_seance` | `CRENEAU_HORS_GRILLE`, `CRENEAUX_INCOHERENTS`, `SEANCE_SUR_PAUSE`, `VERSION_FIGEE` ; le conflit n'empêche pas de placer |
| `seances::conflits(version)` → `{bloquants, alertes}` | gestion ou consultation |
| `enseignants::{declarer_indisponibilite → {ids, seances_genees}, retirer_indisponibilite, indisponibilites(annee)}` | soi : `disponibilite.declarer_siennes` ; autrui : `disponibilite.gerer` ; `ENSEIGNANT_REQUIS` |
| `enseignants::{donner_avis(version, texte), traiter_avis(avis, retenu, reponse?), avis(version)}` | `VERSION_HORS_CONSULTATION`, `ENSEIGNANT_REQUIS`, `AVIS_DEJA_TRAITE`, `AVIS_FIGE` |
| `lecture::{versions(annee), version_a_la_date(annee, date), semaine(version, vue: tout / classe / enseignant / salle / moi), grilles(annee)}` | tout : gestion ou consultation ; enseignant : ses séances et ses classes, jamais un brouillon |

Routes du bureau : `/bureau/emploi_du_temps/{creer_grille, ajouter_creneaux, retirer_creneau,
reconduire_grilles, grilles, creer_version, consulter_enseignants, publier_version,
retirer_version, versions, version_a_la_date, semaine, conflits, placer_seance,
deplacer_seance, retirer_seance, verrouiller_seance, declarer_indisponibilite,
retirer_indisponibilite, indisponibilites, donner_avis, traiter_avis, avis}`.

## Tranche M9b — emploi du temps au jour le jour (`coeur::emploi_du_temps::jour`, D105, D-050)

| Service | Règles et refus |
|---|---|
| `modifier_seance({seance, date, changement: annulation / remplacement{enseignant, activite?} / deplacement{nouvelle_date, creneau_debut, creneau_fin?, salle?} / changement_salle{salle}, motif, absence?})` → id | `seance.modifier` ; `CHAMP_OBLIGATOIRE`, `MODIFICATION_EXISTANTE`, `VERSION_NON_PUBLIEE`, `SEANCE_PAS_CE_JOUR`, `JOUR_SANS_COURS`, `REMPLACANT_TITULAIRE`, `ABSENCE_AUTRE`, `CRENEAU_HORS_GRILLE`, `CRENEAUX_INCOHERENTS`, `SEANCE_SUR_PAUSE`, `HORS_ANNEE`, `DEPLACEMENT_SUR_PLACE`, `CONFLIT_CE_JOUR` (en clair) ; séance verrouillée |
| `retirer_modification(id)` | `seance.modifier` |
| `emploi_du_temps_du_jour(annee, date, vue)` → `[SeanceDuJour{etat, heures, classe, matiere, enseignant, enseignant_remplace, salle, activite, motif}]` | gestion, consultation ; enseignant : ses séances et ses classes |
| `a_decider(annee, date)` → `[{absence, séance}]` | `seance.modifier` ou gestion |
| `seances_faites(annee, du, au)` → `[{prevues, annulees, remplacees, remplacements, faites, minutes_faites}]` | `DATES_INCOHERENTES` (un an au plus) ; enseignant : les siennes |
| appel et départ anticipé | le remplaçant du jour a le droit de l'enseignant de la classe |
| portail `emploi_du_temps(inscription, le)` → `SemainePortail{du, au, jours: [{date, sans_cours, seances}]}` | `portail.emploi_du_temps_consulter` |
| passe des messages | `SeanceModifiee` : cours annulé ou déplacé à venir, un message par élève de la classe ; retiré avec le changement |

Routes du bureau : `/bureau/emploi_du_temps/{modifier_seance, retirer_modification, jour,
a_decider, seances_faites}` ; portail : `GET /portail/inscriptions/{id}/emploi_du_temps?le=`.

## Tranche M9c — génération de la semaine type (`coeur::emploi_du_temps::generation`, D106, D-051)

| Service | Règles et refus |
|---|---|
| `generer_version(id, version)` → `Generation{version, retirees, gardees, placees, non_placees: [{attribution, classe, matiere, enseignant, minutes_manquantes, libelle}]}` | `emploi_du_temps.gerer` ; `INTROUVABLE`, `MODIFIEE_ENTRE_TEMPS`, `VERSION_FIGEE`, année close ; version verrouillée ; règle pure `domaine::emploi_du_temps::generer` |

Route du bureau : `/bureau/emploi_du_temps/generer`.

## Phase 8, F1 — ce qui restait ouvert (D-052)

| Service | Règles et refus |
|---|---|
| `synchro::conflits::conflits_en_attente(partenaire?)` → `[ConflitSync{table, ligne, motif, versions, message, recu_le, differences: [{colonne, ici, recue}]}]` | au cloud (commande) |
| `synchro::conflits::trancher(id, prendre_recue / garder_ici, auteur?)` | `CONFLIT_DEJA_TRANCHE`, `CONFLIT_D_UNICITE` (prendre une unicité), `MODIFIEE_ENTRE_TEMPS` (ligne changée depuis) ; conflit verrouillé |
| `conflits_de_l_ecole`, `trancher_a_l_ecole` | `conflit.resoudre` ; seulement ceux venus du cloud |
| `etablissement::structure::retirer_cycle(code)` → retiré ? | `ecole.situer` ; `CYCLE_INCONNU`, `CYCLE_UTILISE` (base) |
| `annee::calendrier::supprimer_calendrier(id, version)` | `calendrier.gerer` ; année ouverte ; `MODIFIEE_ENTRE_TEMPS`, `CALENDRIER_UTILISE` (base) |
| `scolarite::lecture::tuteurs(texte)` | sans accents ni majuscules |

Routes du bureau : `/bureau/synchro/{conflits, trancher_conflit}`,
`/bureau/etablissement/retirer_cycle`, `/bureau/annee/supprimer_calendrier`.
Commandes du cloud : `conflits [école]`, `trancher-conflit <id> recue|ici`.

## Phase 8, F2 — exploitation (D-053)

| Fonction | Rôle |
|---|---|
| `coeur::exploitation::verifier_droit_replique(pool)` | au démarrage des deux serveurs ; `DROIT_REPLIQUE_MANQUANT` avec la commande à lancer |
| `coeur::exploitation::menage(pool, serveur, maintenant)` → `Menage{jetons, codes, sessions, tentatives}` | chaque heure ; idempotent ; marque, n'efface pas |
| `coeur::journal::depuis` | saute les entrées dépassées par une plus récente de la même ligne |

| `coeur::exploitation::Configuration` | configuration des serveurs : environnement, puis fichier `--config` (ou `PIGMENT_CONFIG`) ; `JOURNAL_FICHIER`, `RUST_LOG` |

Scripts : école sous Windows, `scripts/windows/` (`construire.sh`, `installer.ps1`, `lancer.ps1`,
`sauvegarder.ps1`, `restaurer.ps1`, `essai-windows.sh`) ; cloud sous Linux, `installer.sh`,
`sauvegarder.sh`, `restaurer.sh`, `essai-exploitation.sh`. Guide `docs/EXPLOITATION.md`.

### Refus de lecture des demandes HTTP (D-053, point 8)
`synchro::extraction::{Json, Path, Query, Corps}` remplacent ceux d'Axum dans les
gestionnaires ; `completer(routes)` ajoute les réponses `ROUTE_INCONNUE` et
`METHODE_NON_PERMISE` (appelé par les deux serveurs). `en_francais(message)` dit en français
un message de Serde (champ manquant, inconnu, en double ; valeur non permise avec les valeurs
possibles ; mauvais type ; JSON incomplet ou mal formé), position comprise.

## Phase 8, F3 — grosse école et relecture de sécurité (D-054)
- `impayes(ctx, annee, le)` : même résultat ; un tri préalable en SQL écarte les élèves dont
  aucun frais n'a d'échéance passée au-delà du versé (le versé remplit les échéances les plus
  anciennes, les réductions ne font que baisser le dû : le tri garde tous les élèves en retard).
- Réception d'un paquet d'école (`synchro::reception`) : une fiche globale **déjà connue**
  (élève, compte) n'est réécrite que si l'école y a un lien — inscription de l'élève, affectation
  du compte — au cloud ou dans le même paquet. Sinon : refus tracé, motif « sens ». Les fiches
  nouvelles passent comme avant.

## Phase 9, P9b — l'accueil (`coeur::accueil`, D-057)

### `aujourdhui(ctx, le)` — lecture, route `/bureau/aujourdhui` `{le?}`
- Permission : aucune pour lire ; **chaque carte** a la sienne (tableau de `ECRANS.md` § 4.1).
- Résultat : `{salutation, date, annee?, cartes: [{code, titre, nombre, phrase, ecran,
  importance, montant?}], rien}`. Seules les cartes de nombre > 0 ; `importante` d'abord.
- Année de travail : celle en cours, sinon la plus récente en préparation ; sans année, seules
  restent les cartes rentrée, synchronisation et messages.
- Reprend les lectures existantes sans leur contrôle de droits quand la carte a déjà le sien :
  `assiduite::lecture::sans_appel` (sorti de `classes_sans_appel`), `finances::impayes::impayes`.
- Notes à saisir : évaluations de l'enseignant datées au plus tard `le`, dans une période non
  clôturée, où un élève inscrit à la date n'a pas de note saisie **[HYPOTHÈSE]**.
- Caisse : reçus valides de la personne pas encore dans un arrêté, jusqu'à `le`.
- Demandes : demandes non retirées sans réponse définitive (une « prise en charge » compte).

### `rentree(ctx)` — lecture, route `/bureau/rentree`
Remplacée en phase 10 par `vues::rentree` (D-107, plus bas).

## Phase 9, P9c — les lectures d'écran (`coeur::vues`, D-058)

### `feuille_d_appel(ctx, classe, date, demi_journee?, attribution?)` — `/bureau/feuille_d_appel`
- Droits : ceux d'`appel_du_jour` (`absence.saisir` ou `absence.justifier` partout ;
  `absence.saisir_siennes` dans une classe où l'on a un cours) ; sinon `INTERDIT`.
- Élèves : inscrits dans la classe à la date (`date_entree ≤ date ≤ date_sortie`), ordre de la
  liste de classe. État par défaut `present` ; `absent`, `retard`, `depart` d'après l'absence
  notée pour le moment affiché ; `exclu` si `exclu_ce_jour_la` (D122).
- Moment affiché : celui demandé s'il est ouvert ce jour (mode D-030), sinon le premier ni
  fermé ni fait, sinon le premier. `ouvert` faux si le moment est fermé ; `resume` en donne la
  raison.

### `mes_cours(ctx, le)` — `/bureau/mes_cours`
- Droits : membre de l'école ; ne rend que les cours de la personne (vide sinon).
- Par attribution de l'année de travail : classe, matière, `notes_a_saisir` (même règle que la
  carte « Notes à saisir », D-057), `appel_a_faire` (la classe est dans `sans_appel` à `le`).

### `fiche_eleve(ctx, eleve, le)` — `/bureau/fiche_eleve`
- Droits : `CHERCHEURS` (voir `rechercher_eleves`) ; élève sans inscription dans l'école :
  `INTROUVABLE`.
- Inscription montrée : celle de l'année de travail, sinon la plus récente.
- Pastilles (absentes à zéro) : absences non justifiées de l'année (`absence.justifier` ou
  `absence.saisir`) ; reste à payer, avec l'impayé (`impaye.consulter`, `paiement.encaisser`,
  `frais.gerer` ou `finance.parametrer`, par `compte`) ; incidents où l'élève est auteur, hors
  classés sans suite (`discipline.consulter`).
- `peut_modifier` = `eleve.gerer`.

### `rechercher_eleves` — changement (D-058)
- Ouverte à `CHERCHEURS` (au lieu de `eleve.gerer` ou `repartition.gerer`) ; chaque résultat
  porte aussi `inscription` (la dernière dans l'école) et `classe`.

## Phase 10, B7 — le guichet d'inscription (`coeur::scolarite::guichet`, D-065)
L'inscription fixe le niveau ; la classe vient à la répartition (D96) : aucun placement ici.

### `formulaire(ctx, le)` — `/bureau/inscription/formulaire`
- Permission `eleve.gerer`. Lecture seule.
- Niveaux des cycles de `ecole_cycle`, séries de `niveau_serie`, effectif du niveau dans l'année
  de travail (« 3 inscrits · 2 classes »).

### `semblables(ctx, nom, prenom)` — `/bureau/inscription/semblables`
- Permission `eleve.gerer`. Moins de deux lettres : rien. `rechercher_eleves(nom)` filtré sur le
  prénom (clé sans accents, l'un contient l'autre) ; `deja_inscrit` dans l'année de travail.

### `inscrire_au_guichet(ctx, demande)` — `/bureau/inscription/inscrire`
- Entrée : `nouveau` (état civil) **ou** `connu` (élève), `niveau`, `serie?`, `date_entree?`,
  `redoublant`, `tuteur? {nom, prenom, telephone?, lien}`. Pas de classe.
- Permission : `eleve.gerer`.
- Valeurs vérifiées avant la transaction (état civil, fiche du tuteur, téléphone).
- Une transaction : `inscrire_dans`, `trouver_ou_creer_tuteur_dans` (même nom et même téléphone),
  `rattacher_tuteur_dans` (contact principal s'il n'y en a pas ; rien si déjà rattaché).
- Erreurs : `ELEVE_A_PRECISER`, `ANNEE_A_OUVRIR`, celles d'`inscrire`.
- [HYPOTHÈSE] sans téléphone, deux tuteurs homonymes ne sont jamais confondus (comme l'import).

## Phase 10, B8 — répartir dans les classes (`coeur::vues::repartir`, D-066)
Trois lectures-écritures, toutes `repartition.gerer`, sur l'année de travail.
- `tableau(ctx)` : niveaux (et séries) ayant des inscrits, attente, élèves sans contact
  principal, classes (effectif, filles, garçons, capacité) ; les critères de D-019 rédigés.
- `apercu(ctx, {niveau, serie?, criteres, effectif_max?, affectations?}, le)` : sans
  `affectations`, `proposer_repartition` ; avec, la description des choix donnés (une classe
  hors du niveau est ignorée). Lignes (nom, « Garçon · 11 ans · redoublant », classe, raison du
  non-placement), classes avant/après, élèves mis à part (D146). N'écrit rien.
- `confirmer(ctx, affectations)` : `placer_plusieurs` (succès partiel), compte rendu par classe,
  refus nommés. Erreurs : `ANNEE_A_OUVRIR`, celles de la répartition.

## Phase 10, B9 — ma caisse (`coeur::vues::ma_caisse`, D-067)
- `ma_caisse(ctx, jour)` — `paiement.encaisser` ou `caisse.arreter` : ses reçus du jour et
  ceux d'un jour précédent pas encore arrêtés ; cartes ; avec `caisse.arreter`, les totaux de
  `caisse_du_jour` (rendus compris) et l'état de l'arrêté (à faire, remis, à refaire, validé).
- `arreter(ctx, jour, especes_comptees, commentaire?)` — `arreter_caisse` sur l'année de
  travail, puis relecture. Erreurs : celles d'`arreter_caisse`, `ANNEE_A_OUVRIR`.
- `annuler(ctx, jour, paiement, version, motif)` — `annuler_paiement`, puis relecture.

## Phase 10, B10 — arrêtés à valider (`coeur::vues::arretes`, D-068)
- `arretes_a_valider(ctx)` — `caisse.valider` : les arrêtés remis (brouillon) de l'année de
  travail, chacun comparé à la caisse d'aujourd'hui (`recus_a_arreter`) pour dire s'il est à
  refaire ; les dix derniers validés ; cartes. Sans année : « Ouvrir l'année scolaire d'abord. »
- `valider(ctx, arrete, version)` — `valider_arrete`, puis relecture avec le message « fait ».
  Erreurs : celles de `valider_arrete` (`ARRETE_A_REFAIRE`, `ARRETE_VALIDE`, version).

## Phase 10, B11 — impayés (`coeur::vues::impayes`, D-069)
- `ecran_impayes(ctx, DemandeImpayes{annee?, groupe?, classe?, texte?, page?}, le)` —
  `impaye.consulter` : les élèves inscrits de l'année dont le compte a un impayé (même tri
  préalable que D-054, puis `situation`), conséquences et dérogations actives, cartes, choix de
  l'année (l'année de travail et les précédentes), droits d'agir (`paiement.encaisser`,
  `impaye.deroger`, `message.envoyer`).
- `deroger(ctx, vue, DemandeDerogation, le)` — `accorder_derogation`, puis relecture (« fait »).
- `retirer(ctx, vue, derogation, version, le)` — `retirer_derogation`, puis relecture.
- `ecrire(ctx, vue, inscription, contenu, le)` — `ecrire_message` aux tuteurs de l'élève
  (objet « Paiement en retard », canaux allumés), puis relecture avec le compte rendu.

## Phase 10, B12 — frais d'un élève (`coeur::vues::frais_eleve`, D-070)
- `chercher(ctx, texte)` — les élèves inscrits de l'année de travail (nom sans accents ou
  matricule exact), huit au plus. `frais.gerer` ou `reduction.accorder`.
- `frais_eleve(ctx, inscription?, le)` — le compte de la chaîne (`compte`), mis en cartes et
  en lignes ; les frais à ajouter (types actifs non dus avec un tarif) ; les types de
  réduction ; la fratrie (`fratries`, proposée) ; les frais manquants (`frais_manquants`).
- Actions, chacune suivie d'une relecture avec son message : `ajouter` (`souscrire`),
  `annuler` (`annuler_frais`), `echeancier` (`poser_echeancier_eleve`), `reduire`
  (`accorder_reduction`), `retirer_reduction` (`annuler_reduction`), `rattraper`
  (`rattraper_frais`). Erreurs : celles des services repris.

## Phase 10, B13 — absences à suivre (`coeur::vues::absences_suivi`, D-071)
- `ecran_suivi(ctx, demande{groupe, classe, texte, page}, le)` — `absence.justifier` ou
  `absence.saisir`. Les absences de l'année de travail, groupées par élève, jour et type
  (hors jours déclarés sans cours, D172) ; cartes, seuil (`compteurs_absences` sur la période
  du jour), classes sans appel (`classes_sans_appel`), motifs (« Autre » en dernier),
  justificatifs ; droits par ligne (délai D51, `absence.justifier_hors_delai`).
- `decider(ctx, vue, absence, version, DemandeJustification, le)` — `justifier` puis relecture
  avec ce qui a été fait et les notes à revoir (D53). Erreurs : celles de `justifier`.
- `ecrire(ctx, vue, inscription, contenu, le)` — `message.envoyer` ; le dépôt est commun avec
  les impayés (`impayes::ecrire_aux_tuteurs`).

## Phase 10, B14 — écrire aux parents (`coeur::vues::ecrire_parents`, D-072)
- `ecran_ecrire(ctx)` — `message.envoyer` (sept publics) ou `message.envoyer_siennes` (un
  élève, une classe ; ses classes seulement). Classes, niveaux, cycles, modèles sans
  événement et actifs, canaux allumés, ses cinq derniers messages écrits à la main.
- `chercher(ctx, texte)` — huit élèves inscrits au plus (nom sans accents ou matricule) ;
  ceux de ses classes avec `envoyer_siennes`.
- `apercu(ctx, demande)` — `apercu_message`, rédigé en phrases. `envoyer(ctx, demande)` —
  `ecrire_message` puis relecture. `annuler(ctx, message, version)` — `annuler_message` puis
  relecture. Erreurs : celles des services de messages (`CIBLE_REQUISE`,
  `MESSAGE_COLLECTIF_INDIVIDUEL`, `CHAMP_NON_REMPLI`, `PUBLIC_NON_PERMIS`, `PAS_SA_CLASSE`…).

## Phase 10, B15 — incidents (`coeur::vues::incidents`, D-073)
- `ecran_incidents(ctx, demande, le)` — `incident.signaler`, `discipline.consulter` ou
  `…_siennes`. Cartes, filtres, pages ; incidents (`discipline::lecture::incidents`) avec
  élèves, rôles, sanctions liées ; droits par ligne (classer, compléter, retirer, écrire) ;
  alertes de seuil (`alertes_discipline`, avec `discipline.consulter`) ; types actifs.
- `chercher(ctx, texte)` — huit élèves inscrits au plus (nom sans accents ou matricule).
- `signaler`, `ajouter`, `retirer`, `classer`, `ecrire`, `adopter` — les services de
  discipline et de messages (`signaler_incident`, `impliquer`, `retirer_implication`,
  `classer_incident`, `ecrire_aux_tuteurs`, `adopter_types_proposes`), puis relecture avec
  la phrase de ce qui est fait. Erreurs : celles de ces services (`INCIDENT_FUTUR`,
  `TYPE_FAUTE_INCONNU`, `ELEVE_SANCTIONNE`, version périmée, `INTERDIT`…).

## Phase 10, B16 — sanctions (`coeur::vues::sanctions`, D-074)
- `ecran_sanctions(ctx, demande, le)` — une permission de prononcer, d'annuler ou de
  consulter. Cartes, filtres, pages ; sanctions (`discipline::lecture::sanctions`) avec
  incident, tuteur, recours ouvert (`demande_portail` sans réponse finale) ; droits par ligne ;
  types que la personne peut prononcer, avec leur aide ; alertes de seuil.
- `chercher(ctx, texte)` — huit élèves, avec leurs incidents à traiter (auteur) et leurs
  conseils sans sanction.
- `prononcer`, `informer`, `annuler`, `trancher`, `adopter` — `prononcer_sanction`,
  `informer_tuteur`, `annuler_sanction`, `traiter_demande`, `adopter_types_proposes`, puis
  relecture avec la phrase de ce qui est fait. `MOYEN_REQUIS` si la date d'information vient
  sans moyen ; sinon les erreurs de ces services (`TUTEUR_A_INFORMER`, `CONSEIL_REQUIS`,
  `EXCLUSIONS_CHEVAUCHEES`, `MOTIF_REQUIS`, `REPONSE_REQUISE`, `PAS_SA_CLASSE`…).

## Phase 10, B17 — conseils de discipline (`coeur::vues::conseils`, D-075)
- `ecran_conseils(ctx, demande, le)` — `conseil_discipline.gerer` ou `discipline.consulter`.
  Cartes, filtres, pages ; chaque conseil avec sa sanction liée (la prononcée d'abord) ; droit
  de prononcer selon le niveau de la sanction proposée ; types à proposer.
- `chercher(ctx, texte)` — huit élèves, avec leurs incidents de l'année (auteur).
- `tenir(ctx, demande, le)` — `tenir_conseil` (convocation le jour donné, à midi UTC), puis
  relecture ; erreurs `CONSEIL_FUTUR`, `CONVOCATION_TARDIVE`, `INTERDIT`.
- `vues::sanctions::pour_eleve(ctx, inscription)` — l'élève ouvert depuis un conseil.

## Phase 10, B18 — notes de conduite (`coeur::vues::conduite`, D-076)
- `ecran_conduite(ctx, demande, le)` — `note_conduite.saisir` ou `…_siennes` (classes du
  titulaire). Réglages de l'année ; si active : classes, périodes (`outil_periode_fermee`),
  `feuille_de_conduite`, sanctions non annulées décidées dans la période ; cartes, recherche.
- `enregistrer(ctx, envoi, le)` — `saisir_conduite`, puis relecture ; refus par ligne nommés.
- `activer(ctx, le)` — `regler_discipline` avec `note_conduite_active` (version lue).

## Phase 10, B19 — voir l'emploi du temps (`coeur::vues::edt`, D-077)
- `ecran_edt(ctx, demande, le)` — `emploi_du_temps.gerer`, `…consulter` ou `…consulter_siennes`
  (regard de `lecture::regard`). Classes (toutes, ou celles de l'enseignant), enseignants et
  salles (direction) ; jours de la semaine sans les jours de repos ; jours sans cours (école ou
  cycle de la classe) ; versions publiées ou remplacées qui touchent la semaine ; chaque jour
  `emploi_du_temps_du_jour` ; rangées par horaire ; état de chaque séance rédigé.

## Phase 10, B20 — changements du jour (`coeur::vues::changements`, D-078)
- `ecran_changements(ctx, demande, le)` — `seance.modifier`. Séances du jour
  (`emploi_du_temps_du_jour`, tout), à décider (`a_decider`), cartes, filtres, pages.
- `options(ctx, seance, date)` — remplaçants libres classés, moments libres (grille de la
  classe, quinze jours, `pas_de_cours`, absences et indisponibilités), salles libres.
- `changer(ctx, vue, demande, le)` — `modifier_seance` puis relit l'écran (« Changées »).
- `retirer(ctx, vue, modification, le)` — `retirer_modification` puis relit l'écran.

## Phase 10, B21 — construire l'emploi du temps, étape 1 (`coeur::vues::construire`, D-079)
- `ecran_construire(ctx, demande, le)` — `emploi_du_temps.gerer`. Étapes, horaires (lignes par
  heure, jours), semaine type (version, classes avec heures placées, matières avec reste,
  rangées et cases, durées possibles, conflits, remarques).
- `agir(ctx, vue, action, le)` — une action (`ActionConstruire`), par les services de M9a et
  M9c, puis relit l'écran avec `fait` et `a_regler`.
- `creneaux_de_la_journee(journee)` — règle pure ; `JOURNEE_INCOHERENTE` (durées, minuit).
- Déplacer garde le nombre de créneaux ; `PAS_ASSEZ_DE_PLACE` s'il n'y en a pas assez à la suite.
- `emploi_du_temps::retirer_creneaux(creneaux)` — plusieurs créneaux, tous ou aucun.

## Horaires partagés et classe confiée à un maître (D-080)
**`emploi_du_temps` — `emploi_du_temps.gerer`, année ouverte**
- `creer_grille(demande {annee, cibles, libelle, creneaux})` → `{id, suite}`. `cibles` vide : toute
  l'école (`GRILLE_EXISTANTE` si elle en a déjà un). Cible : `{genre: cycle|niveau, code}` ou
  `{genre: classe, classe}` ; elle quitte l'horaire qu'elle suivait.
- `changer_cibles(grille, cibles)` → `suite` : la liste entière. `HORAIRE_DE_L_ECOLE`,
  `CYCLE_INCONNU`, `NIVEAU_INCONNU`, `HORAIRE_DEJA_SUIVI` (deux changements simultanés).
- `retirer_grille(grille)` → `suite`. `HORAIRE_DE_L_ECOLE` pour l'horaire commun.
- `suite` = `{deplacees, sans_place, publiees}` : séances en préparation passées aux nouvelles
  heures, sans équivalent, et séances publiées restées aux anciennes.
- `reconduire_grilles` reprend aussi les cibles. `creer_version` à partir d'une autre prend les
  heures actuelles (`seances_sans_horaire` : non reprises). Alerte `horaires` : séance hors des
  horaires de sa classe.
- Base : `edt_grille_de(classe)`, `edt_creneaux_equivalents(debut, fin, classe)`.

**`annee::classes` — `classe.gerer`, année ouverte**
- `confier_classe({classe, version, maitre, malgre_autre_classe})` → `{version, confiees, gardees,
  semaine_a_refaire}`. Verrous : l'enseignant, puis la classe. `MAITRE_AUTRE_CLASSE` (à confirmer),
  `ENSEIGNANT_INACTIF`, `MODIFIEE_ENTRE_TEMPS`.
- `organiser_par_matiere(classe, version)` : titulaire et attributions restent.
- `modifier_classe` : `CLASSE_CONFIEE` si le titulaire d'une classe confiée change par là.
- `attribuer` : les séances des versions en préparation suivent le nouvel enseignant.
- Lectures : `classes` (`maitre_unique`), `programme_de_la_classe` (`maitre`, `specialiste`).

**`vues::construire`** : `horaires.cibles`, `modele`, `manque` ; `enseignants` ; `semaine.horaire`,
`matieres[].specialiste`. Actions : `changer_cibles`, `retirer_horaires`, `confier`,
`par_matiere`, `attribuer`.

## Phase 10, B22 — montrer, écouter, publier (`coeur::vues::publication`, D-081)
- `ecran_construire` rend `publication` : état, consultation, enseignants sans compte, avis (sans
  réponse d'abord), contrôles (`bon`, `attention`, `alerte`), `empeche`, `avant_publier`. Une seule
  analyse des conflits pour les étapes « Semaine type » et « Publication ».
- `emploi_du_temps::obstacle` : la règle de publication, lue par le service et par l'écran.
- Actions : `modifier_version`, `consulter {montrer}`, `traiter_avis`, `publier`.
- `ecran_edt` : `propositions` (versions en consultation, pour qui a une fiche d'enseignant et
  `emploi_du_temps.consulter_siennes`), `proposition` (la semaine type regardée, sans dates),
  `avis` (les siens, avec la réponse). L'avis part par `emploi_du_temps/donner_avis`.
- « Aujourd'hui » : `avis_edt` (avis à lire, `emploi_du_temps.gerer`), `edt_propose` (semaine
  proposée sur laquelle l'enseignant n'a rien dit).
- `JourneeType.pauses` : `[{apres, duree}]`, remplace `pause_apres` et `duree_pause`.

## Phase 10, B23 — indisponibilités (`coeur::vues::indisponibilites`, D-082)
- `ecran_indisponibilites(ctx, demande {groupe, texte, page}, le)` — `disponibilite.gerer` (tous)
  ou `disponibilite.declarer_siennes` (les siennes, sans cartes). Blocs par enseignant ; `genes`,
  `a_regler_le`, `conseil` ; choix du formulaire (`enseignants`, `jours`, `moments`).
- `declarer(ctx, vue, {enseignant, jours, moment, heures, dates, commentaire}, le)` — `fait`,
  `a_savoir` (cours gênés) ; `HEURES_REQUISES`. `retirer(ctx, vue, id, le)`.
- `declarer_indisponibilite` : dates calées sur le jour, `deja` (jours déjà couverts), verrou de
  l'enseignant ; `DATES_SANS_CE_JOUR`, `DATES_INCOHERENTES`, `DATES_HORS_ANNEE`,
  `ENSEIGNANT_INACTIF`.
- `emploi_du_temps::enseignants::cours_genes(annee, enseignant?, le)` : la lecture commune à
  l'écran et à la carte `edt_genes` d'« Aujourd'hui » (`disponibilite.gerer`).
- `ecran_changements` : « À décider » compte aussi les enseignants indisponibles (sans `absence`).

## Phase 10, B24 — absences des enseignants (`coeur::vues::absences_enseignants`, D-083)
- `ecran_absences(ctx, demande {groupe, texte, page}, le)` — `absence_enseignant.gerer` (toutes)
  ou `absence.saisir_siennes` (les siennes, lecture seule). Lignes réunies, `cours`,
  `a_regler_le`, `bilan` d'un enseignant seul, `date_proposee` (prochain jour de classe).
- `signaler` (`MOMENT_REQUIS` pour un retard), `trancher {absences, accepte, motif}`,
  `retirer(absences, des?)` (`RIEN_A_RETIRER`) ; `fait`, `a_savoir`, `a_savoir_le`.
- `assiduite::enseignants` : `signaler_periode_enseignant` (`DATES_INCOHERENTES`, `HORS_ANNEE`,
  `AUCUN_JOUR_DE_CLASSE`), `trancher_absences_enseignant`, `retirer_absences_enseignant` (tout ou
  rien, version vérifiée), `cours_des_absences`.
- `emploi_du_temps::jour::a_decider` : les séances que l'absent devait **faire** (remplaçant,
  salle changée et séance déplacée compris). Carte `edt_absents` d'« Aujourd'hui »
  (`seance.modifier`), le jour même.

## Phase 10, B25 — dispenses (`coeur::vues::dispenses`, D-084)
- `ecran_dispenses(ctx, vue {groupe, texte, classe, page}, le)` — `dispense.gerer`. Groupes
  `en_cours`, `a_noter`, `a_venir`, `terminees` ; sans groupe demandé, le premier non vide. L'élève
  est montré dans sa classe d'aujourd'hui.
- `chercher(texte)` : matières du programme, bornes et fins proposées, `empeche` si l'élève n'a pas
  de classe. `accorder`, `modifier` (l'écran s'ouvre là où est la dispense), `retirer`, `noter`.
- `assiduite::dispenses::notes_a_dispenser` : notes « absent » ou non saisies dans les dates ; ni
  chiffrées, ni en période clôturée (sauf réouverte), ni en examen blanc publié.
  `noter_dispense` passe par `saisir_notes` (mêmes droits, `evaluation.gerer_toutes`).
- La dispense est rattachée à l'inscription où elle **commence** : elle couvre ainsi l'ancienne et
  la nouvelle classe.
- Tirage : l'enseignant reçoit aussi l'inscription d'avant et les dispenses des élèves arrivés dans
  sa classe (`Perimetre::anciennes`).

## Phase 10, B26 — moyennes de la classe (`coeur::vues::moyennes`, D-085)
- `ecran_moyennes(ctx, vue {classe, periode, groupe, ordre, texte}, le)` — `evaluation.gerer_toutes`
  ou `periode.cloturer` : toutes les classes ; `evaluation.gerer_siennes` : les siennes (cours ou
  titulaire). Groupes `tous`, `atteinte`, `en_dessous`, `a_completer` ; ordre `rang` ou `nom`. Sans
  période demandée : la dernière commencée.
- Période ouverte : `resultats_de_la_classe` ; après sa fin, élèves présents le dernier jour.
  Période fermée (`outil_periode_fermee`) : les bulletins figés.
- Notes attendues : évaluations datées d'aujourd'hui ou avant, élève présent ce jour, rien de
  saisi, chaîne d'inscriptions comprise. `preparer_cloture` les compte toutes (D-021).

## Phase 10, B27 — clôturer la période (`coeur::vues::cloture`, D-086)
- `ecran_cloture(ctx, vue {periode, groupe}, le)` — `periode.cloturer`, `reouverture.ouvrir` ou
  `reouverture.fermer`. Groupes `toutes`, `a_completer`, `pretes`, `rouvertes`, `sans_bulletin`.
  Sans période demandée : la première commencée et pas clôturée, sinon la dernière clôturée.
- `cloturer(periode, manquantes_vues, le)` : refus `PERIODE_PAS_COMMENCEE`, `NOTES_NON_SAISIES`
  s'il manque plus de notes que `manquantes_vues`. `rouvrir(periode, classe, motif)`,
  `terminer(periode, reouverture)` : mêmes services qu'en E2, bilan en phrases.
- `notes_manquantes` ne compte que les élèves présents à la fin de la période ou passés dans une
  autre classe (E-127).
- Carte `reouvertures` d'« Aujourd'hui » (`reouverture.fermer`).

## Phase 10, B28 — les bulletins (`coeur::vues::bulletins`, D-087)
- Lecture : `bulletin.apprecier_toutes`, `periode.cloturer` ou `distinction.accorder`, toutes les
  classes ; `bulletin.apprecier_siennes`, celles où l'on enseigne ou dont on est titulaire.
- `ecran_bulletins(ctx, vue {classe, periode, groupe, texte}, le)` : groupes `tous`, `a_apprecier`,
  `distingues`, `retenus`. Par défaut : sa classe de titulaire, la dernière période clôturée.
- `feuille(bulletin, le)`, `feuilles(vue, le)` (mêmes filtres que l'écran). Refus `BULLETIN_ANNULE`.
- `apprecier(envoi {bulletin, generale, matieres}, le)` : tout ou rien, avec la version de chaque
  texte ; `LIGNE_D_UN_AUTRE_BULLETIN`, `MODIFIEE_ENTRE_TEMPS`, `INTERDIT`.
- `reprendre_les_phrases(vue, le)` : remplit les appréciations générales vides ;
  `distinguer(bulletin, distinction ou rien, motif, le)`.
- `finances::impayes::bulletins_retenus` : les élèves dont la remise est bloquée ce jour-là.

## Phase 10, B29 — décisions de fin d'année (`coeur::vues::fin_annee`, D-088)
- Tout demande `decision.gerer`. `ecran_fin_annee(ctx, vue {annee, classe, groupe, texte})` : groupes
  `tous`, `a_decider`, `admis`, `redoublent`, `en_attente`, `a_revoir`. Par défaut : l'année de
  travail (sinon la dernière), la première classe où il reste à décider.
- `confirmer(classe, vues [{inscription, decision}], le)` : n'écrit que les propositions encore
  identiques. `choisir(vue, classe, envoi, le)` : une décision par `decider`, son refus rendu tel quel.
- `preparer_decisions` rend aussi la moyenne de chaque période ; `proposer_decision` propose le
  passage en maternelle sans moyenne ; `tout_pres_de_la_moyenne` (un vingtième de la base).
- Carte `decisions` d'« Aujourd'hui » : élèves sans décision des classes entièrement clôturées.

## Phase 10, B30 — réinscriptions (`coeur::vues::reinscrire`, D-089)
- Tout demande `eleve.gerer`. `ecran_reinscription(ctx, vue {annee, classe, groupe, texte, page})` :
  groupes `tous`, `a_reinscrire`, `reinscrits`, `bloques`, `pas_encore`, `quittent`. Par défaut : la
  dernière année non clôturée qui en suit une autre. Une classe entière sur une page.
- `apercu(annee, choix [{inscription, niveau, serie}], le)` : refus `ANNEE_FERMEE`,
  `RIEN_A_REINSCRIRE`, `SERIE_REQUISE`. `confirmer(vue, annee, choix, arrivee)` :
  `scolarite::reinscription::reinscrire_choix`, un refus par élève (`DECISION_CHANGEE`…).
- `annuler_reinscription(inscription)` : refus `ELEVE_PARTI`, `PAS_UNE_REINSCRIPTION`,
  `REINSCRIPTION_PAYEE`, `REINSCRIPTION_COMMENCEE`. Retire échéances, réductions, frais, tutelles et
  inscription ; frais verrouillés dans l'ordre de la caisse. La base refuse aussi de retirer un frais
  payé (`FRAIS_PAYE`).
- `finances::impayes::reinscriptions_bloquees` : les dettes de beaucoup d'élèves en une lecture.
- `encaisser`, `arreter_caisse` : dès l'ouverture de l'année (`domaine::finances::premier_jour_de_caisse`).
  `vues::caisse::encaissement` rend `autres_annees` et prend le frère dans l'année du reçu.
- `annee_de_travail` : celle en cours, sinon la première en préparation (D90).
- Carte `reinscriptions` d'« Aujourd'hui ».

## Phase 10, B31 — années scolaires (`coeur::vues::annee`, D-090)
- `ecran_annees(ctx, annee?, le)` : `annee.gerer` ou `calendrier.gerer`. Les actions `ouvrir`,
  `annuler`, `regler_dates`, `regler_appel`, `demarrer`, `cloturer` (`annee.gerer`), `regler_cycle`,
  `retirer_cycle` (`calendrier.gerer`) rendent l'écran relu et une phrase `fait`.
- `annee::annuler_ouverture(annee, version)` : refus `ANNEE_DEMARREE`, `ANNEE_UTILISEE`. L'année, puis
  ses calendriers, périodes, poids, programme, tarifs, politiques et règles reprises.
- `annee::regler_calendrier(annee, reglage {cycle, version, type_periode, base_notation, afficher_rang,
  periodes, types})` : crée ou corrige tout le calendrier d'un cycle en une transaction. Refus
  `PERIODES_INCOMPLETES`, version dépassée, et ceux de la base : `PERIODE_UTILISEE`,
  `PERIODE_RETRECIE`, `PERIODE_AUTRE_DECOUPAGE`, `POIDS_FIGES`, `BASE_UTILISEE`.
- `annee::reste_avant_cloture` : le même compte sert au service et à l'écran.
- `ouvrir_annee`, `parametrer_annee` : `DATES_AUTRE_ANNEE`, `ANNEES_CHEVAUCHEES`, `ANNEE_RETRECIE`.
- `demarrer_annee` : refus `ANNEE_PRECEDENTE_OUVERTE` si une année plus ancienne est encore en
  préparation.
- Base : `ANNEE_ANNULEE`, rien ne naît dans une année annulée, même pendant l'annulation.

## Phase 10, B32 — classes et programme (`coeur::vues::classes`, D-091)
- `ecran_classes(ctx, vue {annee?, onglet?, niveau?, serie?})` : `classe.gerer` ou `programme.gerer`, chacun
  son onglet. Les actions `creer`, `reprendre`, `modifier`, `retirer`, `enregistrer` rendent l'écran relu et
  une phrase `fait`.
- `annee::classes::creer_classes(annee, demandes)` (`classe.gerer`) : toutes ou aucune ; refus
  `AUCUNE_CLASSE` et ceux de `creer_classe`, qui passe par elle.
- `annee::classes::retirer_classe(classe, version)` (`classe.gerer`) : la classe, ses attributions et ses
  horaires particuliers ; refus `CLASSE_UTILISEE`, version dépassée.
- `annee::programme::enregistrer_programme(annee, feuille {niveau, serie, lignes})` (`programme.gerer`) : en une
  transaction, ajoute, modifie, retire ; `vu` porte la ligne et la version montrées ; une ligne changée
  entre-temps refuse toute la feuille. Refus `MATIERE_EN_DOUBLE`, `MATIERE_ATTRIBUEE`.
- `poser_programme`, `retirer_programme` : l'attribution passe de la ligne commune à celle de la série, et
  retour. `attribuer` prend la ligne de la série même si l'écran montrait la ligne commune.
- Base : `CLASSE_UTILISEE`, `CLASSE_RETIREE`, `PROGRAMME_RETIRE`, `MATIERE_DEJA_ATTRIBUEE`,
  `MATIERE_ATTRIBUEE` ; `PROGRAMME_AUTRE_LIGNE` (40001) fait rejouer une attribution dépassée.

## Phase 10, B33 — jours sans cours (`coeur::vues::jours`, D-092)
Permission : `jour_sans_cours.gerer`. Chaque action rend l'écran relu, avec `fait` et parfois `ensuite`.
| Route | Ce qu'elle fait |
|---|---|
| `/bureau/jours {annee?, le?}` | L'écran ; sans année, l'année de travail. |
| `/bureau/jours/declarer {annee, demande}` | `declarer_jour_sans_cours`. |
| `/bureau/jours/ajouter {annee, demandes}` | `declarer_jours_sans_cours` : tout ou rien ; ce qui est déjà là est laissé. |
| `/bureau/jours/modifier {annee, jour, version, demande}` | `modifier_jour_sans_cours`. |
| `/bureau/jours/retirer {annee, jour, version}` | `retirer_jour_sans_cours`. |
- Les écritures réservent l'année (`FOR NO KEY UPDATE`) avant la ligne : deux postes passent l'un après l'autre,
  et un appel en cours d'écriture est fini avant que l'on compte ses absences.
- Même année, dates, moment, cycle et nom (sans accents ni majuscules) : `JOUR_DEJA_DECLARE`.
- `retirer_jour_sans_cours` rend les absences qui recomptent vraiment (ni repos, ni autre déclaration).
- Propositions : `domaine::jours` (fêtes, Pâques, même fête écrite autrement). Jamais ce qui est passé, déjà
  déclaré, un jour de repos, ou pendant des vacances déclarées ou proposées.

## Phase 10, B34 — l'école (`coeur::vues::ecole`, D-093)
Lecture : `ecole.situer` ou `classe.gerer`. Chaque action rend l'écran relu, avec `fait` et parfois `ensuite`.
| Route | Permission | Ce qu'elle fait |
|---|---|---|
| `/bureau/ecole` | l'une des deux | L'écran. |
| `/bureau/ecole/corriger {demande, version}` | `ecole.situer` | `corriger_ecole` : nom, statut, enseignement. |
| `/bureau/ecole/situer {localite?, version}` | `ecole.situer` | `situer_ecole`. |
| `/bureau/ecole/ajouter_cycle {cycle}`, `retirer_cycle {cycle}` | `ecole.situer` | `ajouter_cycles`, `retirer_cycle`. |
| `/bureau/ecole/ajouter_salles {demandes}` | `classe.gerer` | `creer_salles` : toutes ou aucune ; le refus nomme la salle. |
| `/bureau/ecole/modifier_salle {salle, version, demande}` | `classe.gerer` | `modifier_salle`. |
| `/bureau/ecole/retirer_salle {salle, version}` | `classe.gerer` | `retirer_salle` ; `SALLE_UTILISEE` gardé par la base. |
- `ouvrir_annee` ne reconduit plus le programme d'un cycle retiré (E-139).
- Copier un emploi du temps où une salle a été retirée depuis : le cours revient dans la salle de sa classe.
- En même temps : la naissance (classe, séance, changement ; calendrier, programme, inscription) verrouille en
  partage la salle ou le cycle ; le retrait attend, puis voit. `SALLE_RETIREE`, `CYCLE_RETIRE`.

## Phase 10, B35 — le personnel (`coeur::acces::personnel`, `coeur::vues::personnel`, D-094)
Lecture : `enseignant.gerer` ou `utilisateur.affecter`. Chaque écriture : une transaction, `droits::verrouiller`,
droits relus, rôles tracés (`historique_droit`) ; elle rend l'écran relu.
| Route | Permission | Ce qu'elle fait |
|---|---|---|
| `/bureau/personnel {vue?}` | l'une des deux | Liste, cartes, pages, rôles à donner, gestes permis par ligne. |
| `/bureau/personnel/ajouter {vue, personne}` | `enseignant.gerer` si elle enseigne ; `utilisateur.affecter` et `peut_affecter` si compte | Fiche, compte et rôles ; rend le code une fois. |
| `/bureau/personnel/ouvrir_compte {vue, enseignant, identifiant, meme_compte}` | `utilisateur.affecter` | Compte et rôle d'un enseignant sans compte. |
| `/bureau/personnel/roles {vue, compte, avant, ajouter, retirer}` | `utilisateur.affecter`, plus `enseignant.gerer` pour le rôle d'enseignant | Tout ou rien. |
| `/bureau/personnel/corriger {vue, qui, demande}` | la fiche, le compte, selon les droits | Versions de la fiche et du compte vérifiées. |
| `/bureau/personnel/code {vue, compte}` | pouvoir donner tous ses rôles | Nouveau code ; ancien mot de passe et sessions finis. |
| `/bureau/personnel/partir`, `revenir {vue, qui}` | selon la fiche et le compte | Rôles et fiche désactivés, ou rendus à un enseignant. |
- Refus à confirmer : `PERSONNE_MEME_NOM` (`meme_nom`), `COMPTE_DEJA_CONNU` (`meme_compte`).
- Autres refus : `ROLE_MANQUANT`, `COMPTE_NECESSAIRE`, `IDENTIFIANT_MANQUANT`, `PERSONNE_DEJA_LA`, `COMPTE_DESACTIVE`,
  `COMPTE_VERIFIE`, `CODE_POUR_SOI`, `IDENTIFIANT_DEJA_UTILISE`, `RESERVE_AU_DIRECTEUR`, `MODIFIEE_ENTRE_TEMPS`.
- Téléphone, matricule et sexe vont sur la fiche d'enseignant : pour les autres, seul l'identifiant est gardé.
- L'application de bureau laisse passer `/bureau/compte/activer` sans session, et elle seule.

## Phase 10, B36 — droits particuliers (`coeur::acces::particuliers`, `coeur::vues::droits_particuliers`, D-095)
Permission : `permission.configurer`. Chaque écriture : une transaction, `droits::verrouiller`, droits relus,
garde-fous de D81, `historique_droit` ; elle rend l'écran relu.
| Route | Ce qu'elle fait |
|---|---|
| `/bureau/droits {vue: {cible?}}` | Les cartes et les derniers changements, ou la fiche d'un rôle ou d'une fonction. |
| `/bureau/droits/regler {cible, avant, voulus}` | Remplace les droits réglables. `avant` : ceux de l'écran. |
| `/bureau/droits/habituel {role, avant}` | Ôte tous les écarts de l'école pour ce rôle. |
| `/bureau/droits/creer {nom, modele?}` | Crée la fonction ; son code vient du nom. |
| `/bureau/droits/renommer {fonction, avant, nom}` | Change son nom. |
| `/bureau/droits/retirer {fonction}` | La désactive ; nomme qui n'a plus de rôle. |
- Refus : `DROIT_SANS_EFFET`, `FONCTION_MEME_NOM`, `MODIFIEE_ENTRE_TEMPS`, `AJUSTEMENT_ROLE_TENU`,
  `AJUSTEMENT_ROLE_INTERDIT`, `FONCTION_OCCUPEE_PAR_SOI`, `PERMISSION_NON_ATTRIBUABLE`, `HORS_ECOLE`.
- Un droit remis à sa valeur habituelle supprime (logiquement) l'ajustement au lieu d'en garder un sans effet.

## Phase 10, B37 — synchronisation (`synchro::passe`, D-096)
- `passer(pool)` : verrou consultatif de transaction (un seul échange à la fois ; il tombe si la tâche meurt), puis
  `ClientCloud::synchroniser`, puis la ligne unique de `passe_synchro` (table locale) : dernier essai, dernière
  réussite, résultat (`reussie`, `sans_internet`, `refusee`, `panne`), phrase du cloud, lignes non acceptées.
- `boucle(pool, cadence, reprise)` : lancée par `serveur-ecole`. `SYNCHRO_MINUTES` : 10 par défaut ; 0 = coupée ;
  illisible = 10, avec un avertissement au journal.
- La commande `serveur-ecole synchroniser` appelle la même passe.
| Route | Permission | Ce qu'elle fait |
|---|---|---|
| `/bureau/synchro` | `appareil.gerer`, `conflit.consulter` ou `conflit.resoudre` | L'écran. |
| `/bureau/synchro/lancer` | les mêmes | Lance une passe ; attend 8 s au plus, puis rend `en_cours`. |
| `/bureau/synchro/relier {adresse, cle}` | `appareil.gerer` | Essaie la clé, l'enregistre, lance une passe. |
| `/bureau/synchro/trancher {conflit, choix}` | `conflit.resoudre` | `trancher_a_l_ecole`, puis l'écran relu. |
- Refus : `PAS_DE_LIAISON`, `ADRESSE_INVALIDE`, `CLE_MAL_FORMEE`, `CLE_INCONNUE`, `CLE_REVOQUEE`, `AUTRE_ECOLE`,
  `PAS_LE_CLOUD` (l'adresse répond, mais ce n'est pas le cloud).
- Routes du bureau : un refus de service n'est jamais un 401, réservé à la session (E-146).

## Phase 10, B38 — postes et téléphones (`synchro::postes`, D-097)
| Route | Permission | Ce qu'elle fait |
|---|---|---|
| `/bureau/appareils` | `appareil.gerer`, `conflit.consulter` ou `conflit.resoudre` | L'écran ; chacun n'y voit que sa partie. |
| `/bureau/appareils/inscrire {genre, nom}` | `appareil.gerer` | Numéro suivant (`P..`, `T..`, sous le verrou de l'école), appareil, code court. |
| `/bureau/appareils/code {appareil}` | `appareil.gerer` | Un nouveau code remplace le précédent ; l'accès actuel tient jusqu'à l'échange. |
| `/bureau/appareils/renommer {appareil, avant, nom}` | `appareil.gerer` | Change le nom. |
| `/bureau/appareils/retirer {appareil}` | `appareil.gerer` | `revoquer_appareil`, jamais le poste où l'on est. |
| `/bureau/appareils/trancher {saisie, choix, vu}` | `conflit.resoudre` | `trancher_geste`, si les notes d'ici sont encore celles que l'écran montrait. |
| `POST /appareil/relier {code}` | aucune (pas encore de session) | Échange le code contre la clé, une seule fois : clé neuve, anciennes sessions fermées. |
- Un appareil se désigne par son numéro (« T03 »). L'empreinte seule du code est gardée (`code_appareil`).
- L'adresse montrée vient de `noter_ecoute` (le programme dit où il écoute) et de la carte réseau, relue à chaque
  fois ; rien si le serveur n'écoute que lui-même.
- Refus : `CODE_APPAREIL_INCONNU` (422 : faux, servi, expiré ou appareil retiré, sans dire lequel),
  `POSTE_OU_L_ON_EST`, `SERVEUR_SANS_CODE`, `APPAREIL_DEJA_REVOQUE`, `APPAREIL_NOM_DEJA_UTILISE`,
  `MODIFIEE_ENTRE_TEMPS`, `AUTEUR_DU_GESTE`.

## Phase 10, B39 — frais et tarifs (`vues::frais_tarifs`, `finances::reglages`, D-098)
Toutes demandent `finance.parametrer` ; `rattraper` demande `frais.gerer`. Chacune rend l'écran à jour.
| Route `/bureau/tarifs…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : l'année choisie, les quatre cartes. |
| `/frais`, `/activer` | Déclarer ou corriger un frais ; le retirer ou le remettre. |
| `/dates` | Propose les dates, d'un modèle ou des dates actuelles ramenées au nouveau montant. N'écrit rien. |
| `/poser` | Un montant et ses dates pour plusieurs cycles ou niveaux : tout, ou rien. |
| `/changer`, `/retirer` | Corriger ou retirer un montant. |
| `/rattraper` | `rattraper_frais` : ajoute les frais demandés à tous qui manquent. |
| `/reduction`, `/retirer_reduction` | Les réductions. |
| `/modes` | Les modes de paiement acceptés. |
| `/regle`, `/changer_regle`, `/retirer_regle` | Ce qui arrive en cas d'impayé. |
- `frais_demande_a` (fonction SQL) dit si un frais d'inscription ou de réinscription concerne un élève. La création
  des frais et la liste des manquants passent toutes deux par elle.
- Modifier porte la version lue (`MODIFIEE_ENTRE_TEMPS`). Refus : `FRAIS_MEME_NOM`, `REDUCTION_MEME_NOM`,
  `PORTEE_VIDE`, `ECHEANCIER_INCOMPLET`, `REGLE_DEJA_POSEE`, `TARIF_EN_DOUBLE`, `ANNEE_CLOTUREE`.

## Phase 10, B40 — règles de conduite (`vues::regles_conduite`, `discipline::reglages`, D-099)
Toutes demandent `discipline.parametrer` et rendent l'écran à jour (`le` facultatif : le jour de l'appareil).
| Route `/bureau/regles_conduite…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : l'année choisie, les quatre cartes. Le nombre d'élèves par alerte demande aussi `discipline.consulter`. |
| `/faute`, `/activer_faute` | Déclarer ou corriger une faute ; la retirer ou la remettre. |
| `/sanction`, `/activer_sanction` | De même pour une sanction. |
| `/prendre` | La liste proposée de l'onglet, si l'école n'a pas encore la sienne. |
| `/alerte`, `/changer_alerte`, `/retirer_alerte` | Les seuils d'alerte. |
| `/note` | `regler_discipline` : note de conduite, évaluation manquée, sanctions sur le bulletin. |
- `sanction.visible_famille` est posé par la base à l'écriture et ne change plus ; le portail, le bulletin, le message
  et le recours le lisent. Une école pas encore mise à jour ne l'envoie pas : le cloud le pose en la recevant.
- Prononcer ou signaler verrouille le type en partage : la règle ne change pas pendant qu'on écrit.
- Refus : `FAUTE_MEME_NOM`, `SANCTION_MEME_NOM`, `NATURE_EMPLOYEE`, `DUREE_INCOHERENTE`, `NOMBRE_HORS_LIMITES`,
  `SEUIL_EXISTANT`, `VALEUR_INVALIDE`, `MODIFIEE_ENTRE_TEMPS`, `ANNEE_CLOTUREE`.
- « Incidents » et « Sanctions » : `alertes` porte une ligne par élève ; `alertes_suite` `{visibles, libelle}` dit
  combien restent à déplier.

## Phase 10, B41 — messages automatiques (`vues::messages_automatiques`, `messages::{regles, reglages}`, D-100)
Toutes demandent `communication.parametrer` et rendent l'écran à jour ; `/apercu` ne rend que l'aperçu et n'écrit rien.
| Route `/bureau/messages_automatiques…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : l'année et la carte choisies. |
| `/commencer` | Allumer les quatre messages proposés, si aucun n'est allumé. |
| `/activer`, `/regler` | Allumer ou éteindre un message ; enregistrer son texte, à qui, quand, par où (et l'allumer). |
| `/apercu` | Le message rempli avec un élève inventé, le SMS et son coût. |
| `/canal`, `/heures` | Allumer, éteindre ou nommer un canal ; les heures calmes. |
| `/texte`, `/activer_texte` | Un texte prêt : ajouter, modifier, retirer, remettre. |
- Une règle garde ses modèles ; un modèle partagé avec une autre règle est copié avant d'être changé.
- `ouvrir_annee` reprend les règles (`messages_reconduits`) ; `annuler_ouverture` les retire avec leurs modèles.
- Relève : `seuil:<inscription>:<période>` ; les échéances d'un résumé attendent son heure.
- Refus ajoutés : `OBJET_TROP_LONG`, `MODELE_UTILISE`, `MODIFIEE_ENTRE_TEMPS` ; un champ inconnu du titre aussi.

## Phase 10, B42 — suivi des envois (`vues::suivi_envois`, D-101)
Toutes demandent `communication.consulter`.
| Route `/bureau/suivi_envois…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : année, période, origine, groupe, texte, page ; crédit de chaque canal. |
| `/detail` `{message, combien}` | Les destinataires, les pas joints d'abord : état, canaux essayés, raisons. 30, puis la suite. |
| `/annuler` `{message, version, vue}` | `annuler_message` (ses droits s'ajoutent), puis l'écran à jour. |
- Vue `suivi_destinataire` : seule règle des états. `joignable` y reprend `Joignable::canaux` ; un essai compare les deux
  dans 64 situations.
- `expedier` fait échouer ce qui attend un canal éteint, puis ouvre le canal suivant.
- `clore_les_messages` clôt un message périmé dont rien n'est en route.
- « Aujourd'hui » : carte `credit`, envois qui attendent un canal sans crédit.

## Phase 10, B43 — demandes des parents (`vues::demandes_parents`, D-102)
Toutes demandent `demande_portail.traiter`.
| Route `/bureau/demandes…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : année, groupe, type, classe, texte, élève, page ; ce que la personne peut faire de chaque ligne. |
| `/prendre` `{demande, vue}` | `prendre_en_charge`, puis l'écran à jour. |
| `/repondre` `{demande, reponse: {accepter, motif, reponse}, vue}` | `traiter_demande` ; accepter applique toujours le changement (sauf un message). |
- `Decision.motif` : le motif d'absence retenu par l'école ; vide, celui du parent. Aucun des deux : `MOTIF_REQUIS`.
- `justifier_dans(recue_le)` : le délai (D51) se compte jusqu'à l'envoi du parent. `justifier` compte jusqu'à aujourd'hui.
- `Traitement.deja_fait` : le changement était déjà en place, rien n'est réécrit et aucun droit de plus n'est demandé.
  `Traitement.sans_objet` : plus d'absence ce jour-là ; acceptée, `appliquee` reste faux.
- `absence_visee(demande)` (base) : l'absence désignée ; si l'appel l'a retirée, celle du même jour qui reste à justifier.
  Employée par le service, cet écran, « Absences à suivre » et le portail.
- L'écran lit d'abord une liste légère de toutes les demandes (compter, chercher, trier), puis le détail d'une page.

## Phase 10, B44 — ma boîte (`vues::ma_boite`, D-103)
Aucune permission : chacun lit le sien.
| Route `/bureau/ma_boite…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : groupe, texte, page ; `ouverts` garde dans « À lire » ce qu'on vient d'ouvrir. |
| `/ouvrir` `{message, vue}` | `lire_recu`, puis l'écran à jour. |
- `messages_recus(ecole, utilisateur)` (base) : seule règle de ce qu'une personne a reçu (son compte ou sa fiche
  d'enseignant), une ligne par message, avec `a_lire`. Employée par l'écran, « Aujourd'hui », `boite_personnel` et la lecture.
- `lire_recu` : marque toutes les lignes de la personne, garde la première date. `MESSAGE_RETIRE` si l'auteur l'a retiré ;
  `INTROUVABLE` si elle ne l'a jamais reçu.
- `ecrire_message` au personnel : la ligne de l'auteur naît lue.
- `lu` des deux boîtes (personnel, portail) est vrai pour une année clôturée.

## Phase 10, B45 — examens blancs (`vues::examens_blancs`, D-105)
`examen_blanc.gerer` ; avec `examen_blanc.noter_siennes`, lire et ouvrir ses feuilles, sans aucun geste d'organisation.
| Route `/bureau/examens_blancs…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : les sessions par état, ou une session ouverte (épreuves, notes, résultats), avec les seuls gestes permis. |
| `/creer`, `/modifier`, `/retirer` | La session ; la création pose les épreuves du programme si on le demande. |
| `/epreuve` `{session, modifie?, demande}`, `/completer`, `/retirer_epreuve` | Les épreuves. |
| `/avancer` `{session, version, etape}` | `lancer`, `revenir`, `publier`, `rouvrir`. |
| `/liste` `{session, classe?}` | La liste des résultats à imprimer. |
- Chaque geste rend l'écran à jour et la phrase qui dit ce qui est fait.
- Ce qui empêche de lancer vient de `attributions_manquantes`, que `lancer_session` emploie aussi : même liste avant et après.
- `cours_a_noter` ajoute `examens` : les feuilles du correcteur désigné, sessions en cours, épreuves passées, classes avec
  élèves. « Aujourd'hui » compte de même : le correcteur, sinon l'enseignant actuel ; une session publiée n'attend plus rien.
- `feuille.fermee` : pourquoi une feuille ne se remplit pas (publiée, corrigée par un autre). La feuille le dit avant de saisir.
- Notes manquantes de « Moyennes de la classe », de la clôture et des bulletins : une session publiée n'en réclame plus. « Sans
  évaluation », à ces mêmes endroits : aucune évaluation **qui compte dans la moyenne**.
- `portail::notes` : la note d'une épreuve ne paraît qu'une fois sa session publiée.

## Phase 10, B46 — résultats des examens nationaux (`vues::examens_nationaux`, D-106)
`examen_national.saisir` ; « Non admis » et « Remettre en attente » demandent aussi `decision.gerer`.
| Route `/bureau/examens_nationaux…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue}` | L'écran : un onglet par examen, les cartes, les élèves, avec les seuls gestes permis. |
| `/apercu` `{geste}` | Ce que fera « Admis » ou « Non admis » pour les cochés ; la date, la série s'il en faut une. |
| `/confirmer` `{vue, geste, date, serie?}` | Le geste ; chaque élève est jugé seul, ceux qui restent sont nommés. |
| `/releve` `{inscription}`, `/enregistrer` | Le relevé d'un élève, prêt à remplir ; le recopier ou le corriger (version). |
| `/defaire` `{vue, inscription}` | Retire le relevé, ou remet la décision en attente. |
| `/liste` `{annee, examen, classe?}` | La liste des admis à imprimer (`AUCUN_ADMIS`). |
- `EleveADecider::proposer` (`evaluation::decisions`) : un relevé reçu fait proposer « admis ». Une seule règle pour l'écran des
  décisions et pour le service.
- `AnneeDeParcours.examen` : le résultat dans la fiche de l'élève, sans la moyenne.
- « Aujourd'hui », carte `resultats_examens` : élèves en attente d'une année finie.
- « Décisions de fin d'année » et « Réinscriptions » mènent à cet écran quand seul l'examen manque.
- Une date à venir est refusée ici (`DATE_INVALIDE`) ; la route `/bureau/examens/enregistrer_releves` ne le vérifie pas.

## Phase 10, B47 — préparer l'année (`vues::rentree`, D-107)
L'une de `annee.gerer`, `classe.gerer`, `finance.parametrer`, `eleve.gerer` ; sinon `INTERDIT`. Lecture seule.
| Route | Ce qu'elle rend |
|---|---|
| `/bureau/rentree` `{annee?, le?}` ; `annee` : `{celle: id}` ou `"a_ouvrir"` | `resume`, `annees` (le choix, s'il y en a deux), `avancement`, `suivante?`, `phrase?`, `pret`, `chapitres[{etapes}]`. |
- Sans `annee` : celle en préparation dont les cours ne sont pas finis ; sinon la suivante à ouvrir (la même qu'« Années
  scolaires » propose, `annee::prochaine`), dès 60 jours avant la fin de la dernière ouverte ; sinon la dernière ouverte. Une
  année clôturée ne se prépare plus. Année inconnue : `INTROUVABLE`.
- `etat` : `faite`, `a_faire`, `attend`. Ce qui dépend de l'année de travail (qui enseigne quoi, emploi du temps, placement,
  nouvelles inscriptions) attend la clôture de l'année d'avant ; les réinscriptions attendent les décisions (D34).
- `ouvrable` : la personne a le droit du **geste** (et pas seulement celui de l'écran), et rien ne la retient.
- `rubrique` : l'onglet à ouvrir ; `ouvrir` ou `passage` dans « Années scolaires », seulement si l'étape est à faire.
- `restent_a_reinscrire(avant, annee)` : élèves prêts, et élèves qui attendent encore. Même compte pour l'étape et pour la carte
  « Réinscriptions ».
- La carte `rentree` d'« Aujourd'hui » lit la même chose : une seule règle.

## Phase 10, B48 — importer une liste (`vues::importer`, `scolarite::import`, D-108)
`eleve.gerer` ; placer en classe demande `repartition.gerer`. La demande porte le fichier **et** tout ce que la personne a dit ; le
moteur relit et rejuge tout à chaque fois, et ne garde rien entre deux appels.
| Route `/bureau/importer_eleves…` | Ce qu'elle fait |
|---|---|
| (rien) `{toutes?}` | L'écran d'accueil : colonnes attendues, `bloque?` et où aller, les listes de l'année et celles qu'on peut annuler. |
| `/controler` `{demande, vue?, le?}` | Lit, juge, n'écrit rien : feuilles, classes du fichier, colonnes, cartes, lignes, questions, confirmation. |
| `/enregistrer` `{demande, arrivee?}` | Inscrit les lignes prêtes ; dit ce qui est fait, ce qui reste, la feuille suivante. |
| `/apercu_annulation`, `/annuler` `{import}` | Qui serait retiré, qui reste et pourquoi ; puis le geste. |

`DemandeImport` : `annee?`, `nom_fichier`, `contenu`, `feuille?`, `precisions [{repere, place}]` (une classe du fichier → une classe,
ou un niveau sans classe), `corrections [{ligne, champ, valeur}]`, `laissees [ligne]`, `memes [{ligne, eleve?}]` (« c'est lui », ou
vide : un autre enfant).
- **Lire** : xlsx, xls, ods reconnus à leur contenu, CSV (UTF-8 ou Windows-1252). Feuilles cachées et vides sautées. La ligne des
  titres se cherche dans les premières lignes. Refus : `FICHIER_TROP_GROS`, `FICHIER_ILLISIBLE`, `FICHIER_VIDE`,
  `COLONNES_ESSENTIELLES`, `FEUILLE_INCONNUE`, `LISTE_TROP_LONGUE` (5 000 élèves).
- **Comprendre une classe** (`domaine::niveau`) : le niveau, la série, la lettre ; la 13ème est toujours la Terminale ; sinon le titre, la feuille ou le nom du fichier.
- **Reconnaître** un élève qui a déjà une inscription dans l'école (D19) : `DEJA_INSCRIT`, `PARTI_CETTE_ANNEE`, `DEJA_CONNU` (la
  question), `REINSCRIPTION_BLOQUEE`. Deux lignes pour le même : `DOUBLON_DANS_LE_FICHIER`.
- **Écrire** (`importer_eleves`) : une transaction, un point de reprise par ligne ; deux imports de la même année passent l'un après
  l'autre. `import_liste` retient qui est venu avec.
- **Annuler** (`annuler_import`) : verrous dans l'ordre classes, inscriptions, année, frais ; `scolarite::annulation` dit qui ne se
  défait plus (la même règle que pour une réinscription, D-089). `IMPORT_COMMENCE` si personne ne peut être retiré.
- `vues::rentree` : l'étape « Inscrire les élèves » ouvre cet écran quand l'école n'a pas d'année d'avant.

## Phase 10, B49 — départs et exeats (`vues::departs`, D-109)
`transfert.gerer` ou `eleve.gerer` ; sinon `INTERDIT`.
| Route `/bureau/departs…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue?, le?}` ; `vue` : `{groupe?, classe?, texte?, page?}` | Les cartes (`a_decider`, `exeats`, `arrets`, `tous`), les lignes, 25 par page. Sans groupe : ceux à décider s'il y en a. |
| `/chercher` `{texte}` | Huit élèves au plus : l'année de travail, puis la dernière close pour qui peut faire un dossier. |
| `/preparer` `{inscription, le?}` | Ce qu'on peut noter, la date proposée et ses bornes, le contact, ce qu'il faut savoir ; `empeche` si rien n'est possible. |
| `/partir` `{demande, vue?, le?}` | Exeat ou arrêt ; rend la liste, et `ouvrir` pour montrer l'exeat. |
| `/voir` `{inscription, transfert?}` | La fiche du départ : lignes, contenu du dossier, `annulable`, `peut_imprimer`, `peut_exeat`. |
| `/annuler` `{demande, vue?, le?}` | L'exeat (motif exigé) ou l'arrêt, avec la version lue. |
| `/exeat` `{transfert, le?}` | Le papier à imprimer ; `TRANSFERT_ANNULE` sinon. |
| `/dossier` `{dossier}` : `{transfert}` ou `{fin_annee}` | `{nom, contenu}`, un fichier que le poste enregistre. |

- `scolarite::eleves::noter_arret`, `annuler_arret` (`eleve.gerer`, année ouverte, version exigée pour annuler) : `EXEAT_EMIS`,
  `ELEVE_EXCLU`, `ELEVE_DEJA_INSCRIT` si ce n'est pas un arrêt.
- `scolarite::transferts::exeat_apres_depart` (`transfert.gerer`) : l'arrêt devient un transfert, l'exclusion reste. Refusé si l'élève est
  de nouveau inscrit (`ELEVE_DEJA_INSCRIT`) ou déjà transféré (`EXEAT_DEJA_EMIS`).
- `dossier_de_transfert` (et l'envoi par le cloud) s'arrête à la date de l'exeat : ni note ni absence d'après.
- Changement de classe (D21) : jamais dans la liste. Un élève revenu ne compte plus comme parti ; son ancien exeat reste visible.
- `accueil` : la carte `partis_sans_exeat` compte les mêmes élèves que « À décider ».
- `synchro::tirage` : `inscription.motif_sortie` retiré pour qui n'a pas la scolarité.
## Phase 10, B50 — recevoir un élève transféré (`vues::arrivees`, D-110)
`transfert.gerer` ; sinon `INTERDIT`. Noter un contact demande aussi `eleve.gerer`.
| Route `/bureau/arrivees…` | Ce qu'elle fait |
|---|---|
| (rien) `{vue?}` ; `vue` : `{groupe?, classe?, texte?, page?}` | Les cartes (`toutes`, `a_completer`, `a_verifier`), les lignes, 25 par page ; `sans_code` dit pourquoi le code ne sert pas. |
| `/preparer` `{dossier, annee?, le?}` | Le fichier lu (2 Mo au plus) : `FeuilleArrivee`, `empeche` s'il ne se reçoit pas, `deja` s'il l'est. Rien n'est écrit. |
| `/par_code` `{code, nom, le?}` | Le dossier demandé au cloud, puis le même aperçu : `CODE_ET_NOM`, `PAS_D_INTERNET`, `EXEAT_INCONNU`. |
| `/recevoir` `{demande, vue?}` | Inscrit, ou rejoint l'élève déjà là (`connu`) ; rend la liste, et `ouvrir`. |
| `/voir` `{reception}` : `{exeat}` ou `{fin_annee}` | La fiche : ce qui reste à faire, notes, bulletins, absences, contrôle, `retirer`. |
| `/retirer` `{reception, vue?}` | Le dossier part ; l'inscription aussi s'il l'avait créée. |
| `/vu` `{exeat, vu, vue?}` ; `/reprendre` `{exeat, vue?}` | Le contrôle est vu ; ou le dossier de l'ancienne école, redemandé au cloud, remplace celui-ci. |
| `/bureau/eleves/contact` `{inscription, tuteur}` | Une personne à appeler de plus (`eleve.gerer`) : la phrase à montrer ; `TUTEUR_DEJA_RATTACHE`. |

- Fichier refusé : `DOSSIER_ILLISIBLE`, `DOSSIER_FORMAT_INCONNU` (logiciel plus récent), `DOSSIER_ABIME` (note au-dessus du barème, école
  vide…), `TRANSFERT_MEME_ECOLE`, `DECISION_EN_ATTENTE`.
- `scolarite::transferts::recevoir_exeat`, `recevoir_admission` (`Entree` : niveau, série, date, élève connu, contact) : un verrou par
  dossier avant de chercher s'il est déjà reçu (`TRANSFERT_DEJA_RECU` pour le second poste). Exeat d'une année passée : `NIVEAU_A_CHOISIR`
  sans niveau (sauf pour l'élève déjà inscrit cette année, qui garde le sien), notes non comptées ; d'une année à venir : `ANNEE_DIFFERENTE`. `ENTREE_AVANT_EXEAT`, `AUTRE_DOSSIER_RECU`.
- `retirer_reception` : `RECEPTION_PAYEE`, `RECEPTION_COMMENCEE`, `ELEVE_PARTI` ; relu sous le verrou de l'inscription.
- `remplacer_dossier` : `AUTRE_EXEAT` si ce n'est pas le même ; `noter_controle_vu`.
- Notes d'une période, d'une matière ou d'un type que ce serveur ne connaît pas : gardées dans le dossier, pas comptées.
- « Déjà fini ici » : un trimestre clos avant le dossier, ou terminé avant le premier jour de l'élève. Ses notes se lisent, sans bulletin
  d'ici ; un bulletin fait après l'arrivée du dossier les contient. L'aperçu et la fiche le disent.
- `controler_transferts` (cloud) : reprend l'accusé d'une réception retirée (`retires`).
- `accueil` : la carte `dossiers_a_verifier`, « Dossiers à vérifier ».

## Phase 11 — le téléphone de l'enseignant (`vues::{carnet, carnet_notes}`, `synchro::{appareil, http}`, D-119 à D-121)
Le téléphone montre et renvoie, il ne décide rien (D-008) : tout ce qu'il affiche sans réseau est écrit d'avance par le moteur.

| Route du serveur d'école | Ce qu'elle fait |
|---|---|
| `GET /appareil/ecole` (sans session) | `{ecole, nom}` : quelle école répond à cette adresse. Demandé **avant** tout envoi (D173) : deux écoles peuvent avoir la même adresse sur deux réseaux. |
| `GET /appareil/carnet` (session, `X-Heure-Appareil`) | Le carnet : aujourd'hui (heure du serveur) et les 14 jours qui suivent **[HYPOTHÈSE]**. |
| `POST /appareil/relier`, `/appareil/session`, `/appareil/gestes`, `DELETE /appareil/session` | Inchangées (D-026). `conseil` s'ajoute à `horloge` : la phrase à montrer quand l'heure du téléphone est à régler (D174). |
| `POST /bureau/compte/activer` | Première connexion avec le code de l'école ; servie aussi au téléphone. |

- `carnet(pool, ctx, le)` : une seule image de l'école (`REPEATABLE READ`, lecture seule). `absence.saisir` : toutes les classes ;
  `absence.saisir_siennes` : celles de la personne, et celles où elle remplace ce jour-là (D-050, point 5). Sans ces droits : `rien` dit
  pourquoi, aucune classe.
- Contenu : `ecole`, `personne`, `prepare_le`, `minutes_proposees`, `classes` (nom, élèves dans l'ordre de la feuille), `jours` (`titre`,
  `rien`, `groupes` : « Vos cours du jour » avec leurs heures si un emploi du temps est publié **[AMÉLIORATION]**, puis « Vos autres classes »).
  Chaque feuille : `choix`, `exclus` (D122), `pas_inscrits`, `moments` (`nom`, `des`, `ferme`, `fait`, `facultatif`, `envoi` prêt, `signales`).
- Jamais dedans : tuteur, téléphone, date de naissance, moyenne, motif d'absence, identifiant de l'école.
- `classes_a_appeler` et `feuille_d_appel` restent la référence : un essai compare chaque classe, chaque jour et chaque moment.

**Corrigé en même temps, pour le bureau aussi** :
- `appel_du_jour`, `feuille_d_appel`, `classes_a_appeler` : le remplaçant du jour voit la classe (il pouvait déjà l'appeler).
- `feuille_d_appel(…, moment)` : en mode journée, deux moments (« Premier appel », « Fin de journée », facultatif) ; `choix` = présent ou
  absent (les retards et départs se déduisent, D59) ; l'état montré suit le moment ; `detail` dit le reste ; `a_renvoyer` = la ligne à redire.
- `faire_l_appel` d'un appareil : `DATE_FUTURE` quand son horloge date l'appel d'un jour à venir (D-028, point 4).

**Les notes du carnet** (`vues::carnet_notes`, D-121) : `notes`, absent pour qui ne note pas, et pour une direction qui n'enseigne pas. Permission
`evaluation.gerer_siennes` ou `gerer_toutes` ; dans les deux cas, **ses** cours seulement (enseignant actuel de l'attribution, D30 ; D-121, point 4). Un enseignant
sans cours lit pourquoi dans `resume`.
- `resume`, puis `cours` : `nom`, `phrase` et `a_jour` (ceux de `cours_a_noter`), `evaluations` des périodes ouvertes ou rouvertes pour la classe (D-121, point 5),
  `closes` (les autres, dites en une phrase), `types` pondérés, `periodes` avec leurs bornes, `note_sur`, `creation_impossible`.
- `examens` : les feuilles d'examen blanc dont la personne est correctrice (D134) ; publiées, elles se lisent avec la raison (`fermee`).
- `classes` : les élèves dans l'ordre de la feuille, `du` / `au` dans la classe, les jours où « absent justifié » est permis (D53), les dispenses par matière (D54).
- Une évaluation : `type_evaluation`, `periode`, `date`, `libelle`, `note_sur`, `compte` (« 18 notes sur 32 »), et chaque note avec sa `version`.
- `notes_du_cours`, `cours_a_noter` et `feuille_de_notes` restent la référence : un essai compare ligne à ligne, et propose au moteur chaque choix du carnet.

**`saisir_notes` d'un appareil** : une note écrite pareil des deux côtés (16 et 16,00) n'est plus un conflit ; elle est rendue dans `enregistrees` avec la version de
l'école **[AMÉLIORATION]**. Les autres conflits attendent la direction, comme avant (D-026, point 5).

**Donner l'application et sa mise à jour** (`synchro::application`, D-120). Le dossier est dit par `TELEPHONE_DOSSIER` ; relu à chaque demande, le fichier
`pigment-telephone-<numéro>.apk` au plus grand numéro est donné ; tout autre nom (à moitié copié, d'essai, renommé) est ignoré.

| Route du serveur d'école, sans session | Ce qu'elle fait |
|---|---|
| `GET /telephone` | La page à ouvrir sur le téléphone : télécharger, ouvrir, scanner. Aucun script ; sans application posée, elle le dit. |
| `GET /telephone/pigment.apk` | Le fichier, lu au fur et à mesure. `Range: bytes=N-` avec `If-Range` : la suite, si c'est encore le même ; sinon tout. |
| `GET /appareil/ecole?application=N` | Ajoute `mise_a_jour {numero, taille, phrase}` si l'école a plus récent que N. N illisible ou absent : rien, et l'école répond quand même (T12). |

`remise` d'un téléphone (`inscrire`, `nouveau_code`) : l'image devient `http://<adresse>/telephone#<code>` ; `etapes` et `secours` s'ajoutent quand l'application
est là. Un poste n'en a pas.

| Dans l'application (`telephone/`) | Règle |
|---|---|
| Une saisie enregistrée | Un geste avec sa clé ; remplacé tant qu'il n'a jamais été envoyé, sinon un nouveau geste suit. |
| Ordre | Les gestes partent **avant** la lecture du carnet ; celui d'une personne ne part que sous son compte. |
| Une évaluation créée ici | `creer_evaluation` puis `saisir_notes`, deux clés ; la création passée ne se redit pas. |
| Deux saisies d'une même évaluation | Jamais dans le même paquet : la seconde porte la version rendue par la première. |
| `conflit` | Redemandé à chaque passage avec la même clé : la réponse change quand la direction a choisi. |
| `SESSION_EXPIREE` | Rien n'est perdu : on se reconnecte, les gestes partent ensuite. |
| `APPAREIL_NON_AUTORISE`, `CLE_APPAREIL_INCONNUE` | Le carnet est effacé du téléphone ; les appels non partis sont montrés, pas envoyés. |
| Une autre école répond à l'adresse | Rien n'est envoyé. |
