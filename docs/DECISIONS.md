# DECISIONS — Journal des décisions

Format : ID · date · statut (PROPOSÉE / VALIDÉE / REMPLACÉE) · décision · raison.

## D-001 · 2026-12-20 · VALIDÉE
Développement dans Claude Code (cloud) : Rust et PostgreSQL 16 disponibles
dans le conteneur, donc compilation et tests réels possibles depuis le téléphone.

## D-002 · 2026-12-20 · PROPOSÉE
Documentation réduite à 7 fichiers dans `docs/` (fusion REQUIREMENTS→DOMAIN,
DATABASE→DATA_MODEL, SERVICES+SELECTORS→ARCHITECTURE) + `CLAUDE.md`.
Raison : moins de duplication, documentation réellement maintenue.

## D-003 · 2026-12-20 · PROPOSÉE
Développement par tranches de modules plutôt qu'en cascade stricte sur les 10 modules.

## D-004 · 2026-12-20 · VALIDÉE
**Déploiement en trois niveaux :**
- **Cloud** : un serveur central commun à toutes les écoles.
- **Système local par école** : il pilote les opérations de l'école.
- **Téléphones** : saisie des données quotidiennes.

## D-005 · 2026-12-20 · PROPOSÉE — conséquences techniques de D-004
1. **Le même moteur Rust + PostgreSQL** tourne dans le cloud et dans chaque école
   (pas de SQLite) : un seul code, un seul schéma, une seule suite de tests.
2. **Identifiants UUID v7**, générés n'importe où (école, téléphone, cloud) sans collision,
   et triables dans le temps.
3. **Un seul écrivain par donnée** : les données opérationnelles d'une école sont écrites
   par son système local ; le cloud les reçoit (consolidation, sauvegarde, statistiques).
   Les référentiels communs (géographie, nomenclatures) sont écrits par le cloud et
   redescendent vers les écoles. Évite l'essentiel des conflits de synchronisation.
4. **Synchronisation par journal de changements (outbox)** : chaque écriture produit,
   dans la même transaction, une entrée de journal envoyée au cloud quand Internet
   est disponible. Pas de suppression physique (marqueur de suppression), colonne
   `version` pour le contrôle de concurrence.
5. **Téléphones** : clients de l'API Axum ; chaque saisie porte une clé d'idempotence
   pour qu'un envoi répété (réseau instable) ne crée pas de doublon.
6. **Connexion hors ligne** : les comptes d'une école sont disponibles localement
   pour qu'on puisse se connecter sans Internet.

Inconvénient : la synchronisation est un sous-système à part entière. Elle sera
conçue dès la modélisation (colonnes, journal), mais implémentée après le socle.

## D-006 · 2026-12-20 · VALIDÉE (reprise du projet `alciz224/scolaire-guinee`)
Réponses tirées de `docs/architecture-technique.md` de scolaire-guinee :
- **Hors ligne d'abord** : une école travaille une semaine sans Internet.
- **Téléphones** : l'application enseignant (notes, appel, appréciations) parle au
  **serveur d'école** par le réseau local, ou par clé USB. Elle garde une base locale et une
  file d'attente de « gestes » rejoués sur l'API (T9, T17).
- **Cloud** : il reçoit, sauvegarde et consolide ; il **n'écrit jamais** dans les données
  d'école (D39), sauf trois tables tracées (`DemandePortail`, `StatutEnvoi`,
  `MouvementCreditMessage`, T18). Portails parents et élèves : en ligne, lecture seule (T10).
- Synchronisation par numéros de séquence ; « le dernier reçu gagne » sur les tables
  ordinaires ; refus et résolution humaine sur les tables sensibles (notes, inscriptions,
  paiements…). Aucune synchronisation n'est jamais refusée pour une question de version (T12).
- Le serveur d'école tourne sur un PC Windows modeste (T4).

## D-007 · 2026-12-20 · VALIDÉE
**scolaire-guinee est la référence métier, pas la référence technique.** Ce projet Rust
est un projet distinct. On reprend de scolaire-guinee les règles métier et le contexte
guinéen (`docs/modele-donnees.md`, décisions D1…D163), en citant le numéro d'origine
(ex. « reprend D21 »). Toute adaptation est signalée. Sa pile (FastAPI, SQLite, PySide6,
Flutter) n'est pas reprise : la pile reste celle de `CLAUDE.md`.

## D-005 § 1 · mise à jour · VALIDÉE le 2026-12-20
PostgreSQL aussi dans chaque école (scolaire-guinee avait choisi SQLite, T5).
- Pour : un seul schéma et un seul jeu de migrations ; les vraies contraintes PostgreSQL
  (EXCLUDE, NULLS NOT DISTINCT, index partiels) partout ; tests identiques ; exigence du prompt.
- Contre : il faut installer et faire tourner un service PostgreSQL sur un PC d'école modeste
  (installeur Windows, mises à jour, sauvegardes locales).
- **Validé : PostgreSQL partout**, au cloud et dans chaque école. À revoir seulement si un PC d'école de référence ne le supporte pas.

## D-008 · 2026-12-20 · VALIDÉE
**Deux serveurs distincts, un cœur métier commun.**
- `serveur-cloud` : **global**, toutes les écoles. Il reçoit, sauvegarde et consolide, sans
  écrire dans les données d'école (reprend D39, sauf les exceptions de T18). Il tient les
  référentiels nationaux, les portails, les fournisseurs de SMS et la vue sur toutes les écoles.
- `serveur-ecole` : **un par école**, une seule école. Il pilote les opérations, fonctionne
  hors ligne et sert le bureau et les téléphones.
- Les crates partagées (`domain`, `core`, `sync`) portent les règles métier, écrites une seule fois.
- Les tables communes ont la même structure des deux côtés ; chaque serveur a en plus ses
  tables propres. Le détail sera fixé en phase 3.
- Diffère de scolaire-guinee (D36 : un seul programme à deux modes), ce qui est un choix technique (D-007).

## D-009 · 2026-12-20 · VALIDÉE — réponses aux questions de `DOMAIN.md` § 8
- **Q1** : aucune synchronisation n'est refusée pour une question de version.
- **Q2** : l'échange par clé USB est gardé en plus du réseau, avec le même contenu.
- **Q3** : dans le cloud, chaque ligne porte la colonne de son école, et le cœur métier contrôle
  l'accès. Le Row-Level Security sera étudié en phase 3.
- **Q4** : le cloud expose une API seulement dans cette phase ; les portails viendront avec l'interface.
- **Q5** : l'import Excel/CSV des élèves fait partie du moteur (tranche T1).
- **Q7** : technologie du bureau et du mobile : hors de cette phase.
- **Q8** : mêmes sujets écartés pour la v1 que la référence (D161).
- **Q6** (impressions) : **option C**. Les documents (listes, fiches, bulletins, reçus) sont
  fabriqués **par le serveur**, pour être identiques partout. En T1 et T2, le moteur fournit
  seulement les données des documents, testées. La fabrication des PDF vient dans une étape
  à part, une fois les calculs justes ; la bibliothèque PDF sera justifiée à ce moment-là.

## D-010 · 2026-12-20 · VALIDÉE — conventions du schéma (détail : `DATA_MODEL.md` § 1)
- Tables et colonnes en français, au singulier ; UUID v7 générés par l'application.
- Valeurs énumérées en `text` + `CHECK`, pas en `ENUM` PostgreSQL (évolution entre versions).
- `ON DELETE RESTRICT` partout ; suppression logique ; unicités en index partiels.
- `ecole_id` sur toutes les tables d'école, avec clés étrangères composites (contre D06).
- `option` renommée `serie` (collision avec le type `Option` de Rust).
- Code d'activation stocké haché.
- **Validés le 2026-12-20 :** `serie`, code d'activation haché, téléphone `+224` + 9 chiffres,
  date de naissance postérieure à 1950. `ecole_id` partout (interne, jamais visible dans les
  interfaces de l'école). Élève actif dans deux écoles en même temps : signalé, jamais refusé.

## D-011 · 2026-12-20 · VALIDÉE — architecture technique (détail : `ARCHITECTURE.md`)
- Crates `domaine`, `coeur`, `synchro`, `serveur-ecole`, `serveur-cloud` ; noms en français.
- Pas de trait de repository ; un service public = une transaction ; `READ COMMITTED` + verrous.
- Erreur centrale en sept familles ; contraintes nommées et traduites, vérifié par un test.
- Chaque serveur n'a que ses tables : migrations `commun/` + `ecole/` ou `cloud/`, numérotées par date.
- Parade K12 : journal des modifications numéroté à la validation (remplace `seq` par table).
- `validator` écartée.

## D-012 · 2026-12-20 · VALIDÉE (choix technique, phase 4)
- Versions retenues : Rust 1.97 (édition 2024), sqlx 0.9.1, axum 0.8, tokio 1.54, thiserror 2,
  uuid 1.29 (v7). Aucune dépendance hors de la liste d'`ARCHITECTURE.md` § 8.
- Colonnes communes posées par une fonction SQL (`outil_preparer_table`) plutôt que recopiées
  dans chaque `CREATE TABLE` : une seule définition, impossible d'en oublier une.
- Codes d'appareil : majuscules et chiffres, 8 caractères au plus **[HYPOTHÈSE]** (« T03 »).
- Une ligne `ecole_cycle` retirée se réactive au lieu d'être recréée (contrainte d'unicité
  pleine, car elle sert de cible à une clé composite).

## D-013 · 2026-12-20 · PRISE (choix technique, phase 5)
- Identifiant d'une ligne de référentiel national = UUID v5 de « table:code » (lien :
  « table:codeA/codeB ») dans un espace fixe. Le cloud et chaque école obtiennent les mêmes
  identifiants sans s'être parlé ; la valeur est figée par un test, calculée hors de Rust.
- Chargement idempotent et atomique : une ligne n'est récrite que si une valeur diffère, donc
  rien n'est journalisé au rechargement. Code retiré : désactivé (D05). Lien retiré : supprimé
  logiquement, et revit s'il revient.
- Le cloud recharge les fichiers embarqués à chaque démarrage. L'école ne les charge qu'à la
  première installation : ensuite la synchronisation apporte la version du cloud, pour qu'un
  exécutable d'école plus ancien ne fasse pas reculer les listes.
- **[ADAPTATION]** Les rôles de `contracts/permissions.json` n'ont pas de libellé : il est déduit
  du code (« Directeur », « Élève »…), un libellé du fichier l'emportant s'il apparaît.
- Dépendances ajoutées : `serde_json` (lecture des fichiers de référentiel, dans `coeur`),
  `unicode-normalization` (comparaison de noms sans accents, D-010, dans `domaine`), fonction
  `v5` d'`uuid`.
- Calcul des droits repris de `server/core/droits.py` (D47, D81, D83, D145) en fonctions pures
  dans `domaine::droits`. Longueur maximale d'un texte : 100 caractères **[HYPOTHÈSE]**.

## D-014 · 2026-12-20 · PRISE (choix technique, phase 6, tranche 6a ; détail : `SERVICES.md`)
- Droits **recalculés dans la transaction de chaque service**, au lieu d'être figés à la
  connexion (précise ARCHITECTURE.md § 2) : un droit retiré cesse aussitôt.
- **Changements de droits sérialisés par école** (verrou consultatif de transaction). Sans lui,
  deux directeurs qui se destituent au même instant réussissent tous deux : le test de
  concurrence échoue 3 fois sur 3 quand on retire le verrou.
- Dépendances ajoutées : `argon2` (empreintes Argon2id, exigées par la référence T13 et
  DATA_MODEL.md), `getrandom` (tirage des codes d'activation ; déjà présent par `uuid` et
  `argon2`). `argon2` est compilé optimisé même en développement, sinon chaque test paierait
  plusieurs secondes par empreinte.
- Le code d'activation est haché avec Argon2id comme un mot de passe : c'est un secret qui
  ouvre un compte ([ADAPTATION] déjà actée en phase 2).
- Messages d'erreur : `Cow<'static, str>` pour qu'une erreur du domaine garde le nom du champ.

## D-015 · 2026-12-20 · PRISE (phase 6, tranche 6b ; détail : `SERVICES.md`)
- **Correction de D-012**, alignée sur la référence (`server/core/appareils.py`) : code d'appareil
  de 1 à 10 lettres majuscules, chiffres ou tirets ; le nom d'un appareil révoqué peut resservir
  (son code, jamais : D148). Migration `20261220090400_corrections_t0.sql`.
- **Correction du modèle** : matricule et sexe de l'enseignant facultatifs, comme dans
  `creer_enseignant` de la référence.
- **[HYPOTHÈSE]** Ajouter des cycles à l'école exige `ecole.situer` (par défaut le directeur) :
  la référence ne rattache cette opération à aucune permission.
- Rejeu automatique de chaque service (3 essais) sur interblocage ou échec de sérialisation,
  appliqué aussi aux services de 6a.
- Unicités (nom de salle, matricule, code et nom d'appareil, code de fonction, serveur actif) :
  laissées à la base, sans vérification préalable en Rust, pour qu'aucune course entre deux postes
  ne passe ; la base rend un code et un message précis.

## D-016 · 2026-12-20 · PRISE (requêtes vérifiées à la compilation)
- Les requêtes du cœur sont écrites avec `query!`, `query_scalar!` et `query_as!` : une colonne
  mal nommée ou un type faux arrête la compilation au lieu d'échouer en production.
- La compilation lit le cache `.sqlx/` (commité) : `.cargo/config.toml` fixe `SQLX_OFFLINE=true`,
  aucune base n'est nécessaire pour compiler.
- Le cache se régénère par `./scripts/sqlx-prepare.sh` : il recrée la base `school_compile` à partir
  de **tous** les dossiers de migrations (commun, école, cloud, triés par nom), car le cœur sert les
  deux serveurs. `./scripts/test.sh` vérifie que le cache est à jour (`--check`).
- Exceptions, restées en SQL dynamique (`AssertSqlSafe`, noms de tables pris dans des listes
  fermées) : chargement des référentiels, photographies des traces, contrôle de version générique.
  Les tests d'intégration restent aussi en SQL dynamique (certains envoient exprès du SQL invalide).
- Aucune dépendance nouvelle (macros de `sqlx`, outil `sqlx-cli` déjà prévu par la pile).

## D-017 · 2026-12-20 · PRISE (tranche T1 ; détail : `SERVICES.md`, `DATA_MODEL.md` § 4)
- **Dépendance `time`** ajoutée à `domaine` et `coeur` : c'est le type que SQLx associe à `date`
  (fonction `time` de sqlx, déjà présente) ; aucune nouvelle bibliothèque dans l'arbre.
- **Nombres décimaux sans dépendance** : coefficients, heures, base de notation et poids gardés
  en centièmes (`Centiemes`, entier `i64`) ; SQL `$n::int8 / 100.0` à l'écriture,
  `(x * 100)::int8` à la lecture. Évite `rust_decimal`/`bigdecimal` et tout flottant.
- **Année clôturée figée par la base**, avec verrou partagé sur la ligne de l'année à chaque
  écriture annuelle (DATA_MODEL § 6, « clôture pendant une inscription »).
- D90 repris de la référence : une année démarre si aucune autre n'est en cours (au lieu de
  « si l'année précédente est clôturée », formulation de DATA_MODEL corrigée).
- **[VALIDÉE le 2026-12-20]** Lectures de l'année ouvertes à tout membre de l'école ; rôle `enseignant`
  non retirable d'un compte lié à une fiche active (`ROLE_ENSEIGNANT_LIE`) ; au moins un jour
  de cours par semaine.
- **[ADAPTATION]** `heures_semaine` en `numeric(5,2)` ; `cycle_id` recopié dans programme et
  classe pour des clés composites (BD plutôt que déclencheur).

## D-018 · 2026-12-20 · PRISE (tranche T1 scolarité, sous-étape S1 ; détail : `SERVICES.md`, `DATA_MODEL.md` § 5)
- **Aucune nouvelle dépendance.** La clé de recherche des noms vient de `domaine::texte`
  (déjà là) ; `pg_trgm` était déjà installée (outils).
- **Matricule** : compteur local par année d'entrée, incrémenté en une instruction (verrou de
  ligne) ; contre-épreuve : un compteur lu puis écrit donne deux fois le même numéro.
- **Ordre des verrous** de la scolarité : classe, puis inscription, puis année en partage.
  Raison : le recalcul des homonymes (D87, D88) écrit les inscriptions des autres élèves.
- **`quitter` sans version attendue** [ADAPTATION] (même raison) ; l'état « inscrit » protège.
- Reprises de la référence : D17, D19, D20, D22, D23, D24, D25, D75, D85, D86, D87, D88, D96, D146.
- **Hypothèses validées le 2026-12-20** par le porteur du projet : élève « connu » = déjà
  inscrit dans l'école ; lectures nominatives réservées à `eleve.gerer` ou `repartition.gerer` ;
  `detacher_tuteur` ; `designer_contact_principal` en une opération.
- Rappel du parcours (D96) : on inscrit **sans classe**, puis la répartition (S2) place les
  élèves selon les besoins de l'école.
- Clôture de l'année : refusée tant qu'un élève inscrit n'a pas de classe
  (`INSCRIPTIONS_NON_REPARTIES`).

## D-019 · 2026-12-20 · VALIDÉE (porteur du projet) — options de répartition
- Le porteur du projet veut **plus d'options** que la référence (alphabétique, filles-garçons) :
  redoublants, âge, ancienne classe, fratrie, choix imposés (élève dans une classe, ensemble,
  jamais ensemble), effectif maximum ; niveau scolaire avec les notes (T2).
- **Plusieurs critères à la fois**, classés par priorité par la direction.
- **Alphabétique = distribution « un par ci, un par là »** (comme des cartes), pas remplissage
  d'une classe après l'autre ; avec d'autres critères, **l'alphabétique passe en dernier**.
- Repris de la référence : la classe la moins remplie d'abord, puis les critères départagent.
- Une proposition n'écrit rien : la direction ajuste puis confirme.

## D-020 · 2026-12-20 · VALIDÉE (porteur du projet) — doublons et fusion, portée école (S3)
Repris de la référence : D91 à D95bis (ressemblance, paire ordonnée, fiche gardée, choix de
l'état civil, matricule et compte, trace, fiche jamais effacée ; `eleve.fusionner_local`).
Adaptations validées le 2026-12-20 :
- **[ADAPTATION]** Deux inscriptions en cours la même année (année clôturée comprise) : une
  seule reste, celle qui a une classe, sinon la plus ancienne ; l'autre est marquée supprimée.
  Dans une année ouverte, ses tuteurs manquants sont recopiés (contact principal seulement si
  l'inscription gardée n'en a pas).
- **[ADAPTATION]** Années clôturées : pendant une fusion seulement, la base accepte le
  changement d'élève et la suppression logique d'une inscription ; rien d'autre.
- **[ADAPTATION]** Pas de chaîne de fusions : les fiches déjà fusionnées dans la fiche qui
  disparaît sont redirigées vers la fiche gardée.
- **[HYPOTHÈSE]** Une fusion part toujours d'une paire proposée par la recherche (pas de fusion
  « à la main » de deux fiches quelconques).

## D-021 · 2026-12-20 · VALIDÉE (porteur du projet) — modèle de T2 (évaluations, bulletins, fin d'année)
- Modèle de `DATA_MODEL.md` § 9 validé, découpé en E1 (notes), E2 (bulletins), E3 (fin d'année).
- `absent_justifie` et `dispense` **refusés jusqu'à T4** (D53, D54 respectées) : l'élève reste
  « non saisie », exclu de la moyenne et signalé à la clôture.
- Notes non saisies **signalées** à la clôture de la période, sans la bloquer.
- Pondérations **reconduites** à l'ouverture de l'année suivante, comme le programme.
- Distinctions (D160) en T2 ; note de conduite en T7.

## D-022 · 2026-12-20 · VALIDÉE (porteur du projet) — hypothèses de E2 (clôture et bulletins)
Règles reprises : D43, D44, D45, D46, D160 (référence). Choix faits faute de règle :
1. La clôture est permise **avant la date de fin** de la période (conseil de classe quelques
   jours avant) ; l'ordre des périodes n'est pas imposé.
2. Le bulletin va aux élèves **présents dans la classe le dernier jour** de la période (entrés
   au plus tard ce jour, sortis au plus tôt ce jour), même s'ils sont partis depuis.
3. Une distinction s'accorde **avant ou après** la clôture, tant que l'année est ouverte ; le
   bulletin valide reçoit la copie.
4. Après une réouverture, les **appréciations** du bulletin annulé sont **reprises** sur le
   nouveau.
5. Lecture des bulletins : direction et censeur (`bulletin.apprecier_toutes`,
   `periode.cloturer`), l'enseignant pour une classe où il enseigne ou dont il est titulaire.
6. Phrases d'appréciation proposées par mention dans `referentiels/evaluation.json`
   (modifiables, jamais imposées).
7. Compteurs d'absences, retards, conduite et exclusion du bulletin : ajoutés avec T4 et T7.

## D-023 · 2026-12-20 · VALIDÉE (porteur du projet, 2026-12-21) — hypothèses de E3 (fin d'année)
Règles reprises : D34 (décision, seule exception de l'année clôturée), D42 (moyenne annuelle),
D44 (rang), D97 (clôture), D25 (tutelles reconduites), D33 (chaîne d'inscriptions), D-019.
Choix faits faute de règle :
1. **Proposition** (jamais écrite d'office) : « en attente d'examen » au dernier niveau du
   primaire, du collège et du lycée (CM2, 10e, terminale) ; ailleurs admis si la moyenne
   annuelle atteint la moitié de la base, sinon redouble.
2. Les décisions d'une classe se prennent quand **toutes les périodes** du calendrier sont
   clôturées et qu'aucune n'est rouverte pour la classe.
3. Niveau suivant : le suivant du cycle, sinon le premier du cycle suivant ; un admis peut être
   envoyé à un autre niveau (saut) s'il est indiqué ; série obligatoire si le niveau en a (la
   sienne est proposée).
4. Après une réouverture, les décisions déjà prises sont **signalées à revoir**, pas changées.
5. Réinscription : refusée sans décision, en attente d'examen, ou en fin de scolarité.
6. Changement de classe : même niveau et même série ; un élève noté ne change pas de classe
   à une date où une **période clôturée** court encore, ni avant sa dernière note.
7. Niveau scolaire (répartition) : trois groupes, moins de 50 %, 50 à 70 %, 70 % et plus de
   la base, sur la dernière décision de l'élève dans l'école.

## D-024 · 2026-12-21 · VALIDÉE (2026-12-21) — modèle de T3 (synchronisation)
Règles reprises : D36, D37, D38, D39, D173, D174 ; section 11 du modèle ; T12, T15, T17, T18 de
l'architecture de la référence ; nos D-004, D-005, D-006, D-009 (Q1, Q2) et le journal K12.
1. **Trois sous-étapes.** **Y1** : paquets et application (le moteur seul, d'une base à
   l'autre). **Y2** : liaison école ↔ cloud (clé de liaison, T15), routes HTTP, fichier sur
   clé USB, restauration d'une école depuis le cloud. **Y3** : appareils et téléphones
   (gestes rejoués avec clé d'idempotence, T17 ; tirage par appareil ; heure du téléphone,
   D174 ; résolution des conflits, D38).
2. **Ce qui voyage** : des lignes entières, lues dans le journal (numéro donné à la
   validation, K12), par lots, parents d'abord, avec les parents pas encore partis (reprend
   la 0.1.9 de la référence). Le numéro du récepteur ne voyage pas (D37).
3. **Sens** (D39, T18) : l'école envoie ses tables d'école, d'école-année et globales ; le
   cloud envoie les référentiels nationaux. Une ligne d'une autre école, ou d'une table qui
   ne circule pas dans ce sens, est refusée et tracée.
4. **Recevoir = recopier.** **[ADAPTATION]** La ligne est écrite telle quelle (même version,
   mêmes dates) sans rejouer les règles de l'émetteur : les déclencheurs métier et les clés
   étrangères sont suspendus le temps de l'application (mode « réplique » de PostgreSQL).
   Raison : l'émetteur, seul écrivain, a déjà appliqué les règles ; sans cela, une note
   arrivée avec la clôture de sa période dans le même lot serait refusée. Coût : un droit à
   donner une fois au rôle de la base à l'installation.
5. **Décision par ligne** (section 11, D37, D38, 0.1.8 de la référence) : ligne inconnue,
   créée ; même version et même contenu, ignorée (lot renvoyé) ; version plus haute, appliquée.
   Version plus basse ou égale avec un autre contenu : table ordinaire, la reçue gagne et
   l'ancienne valeur est gardée dans `conflit_sync` ; **table sensible** (note, évaluation,
   inscription, décision, puis paiement et sanction), refusée et mise en attente d'un
   directeur ou d'un censeur. **[ADAPTATION]** Venant de l'école propriétaire, une version
   plus haute est toujours acceptée, même par saut (plusieurs modifications entre deux envois) ;
   la référence n'acceptait que la suivante immédiate.
6. **Aucun refus pour une question de version du logiciel** (T12, Q1) : une colonne inconnue
   est ignorée, une colonne absente garde sa valeur (ou son défaut).
7. **Livrable de Y1** : une école travaille une semaine hors ligne (des centaines
   d'écritures), puis se synchronise par lots : le cloud a exactement les mêmes lignes ; un
   lot renvoyé ne crée ni doublon ni conflit ; un envoi coupé reprend où il s'est arrêté.
8. **Précisions de mise en œuvre (Y1, 2026-12-21).** **[HYPOTHÈSE]** L'état du **récepteur**
   (`etat_synchro.dernier_recu`) fait foi : l'émetteur lui demande où il en est et part de là ;
   un lot qui laisserait un trou est refusé entier (`LOT_DISCONTINU`). Chaque ligne part telle
   qu'elle est au moment de l'envoi, à la place de sa dernière modification. Une ligne bloquée
   par une unicité (l'obstacle part peut-être dans un lot suivant) est mise en attente et
   réessayée à chaque lot, puis levée seule. Deux copies qui ne diffèrent que par leurs dates
   de tenue (`created_at`, `updated_at`) ont le même contenu (deux chargements d'un même
   référentiel).

## D-025 · 2026-12-21 · PRISE (choix techniques délégués, D-024 point 1) — Y2 : liaison, transport, restauration
Règles reprises : T15 (clé de liaison, validée dans la référence), D36 (transport indifférent :
réseau ou clé USB), D39, 0.1.9 de la référence (à quelle école est une ligne, restauration).
1. **Clé de liaison** (T15) : l'opérateur de la plateforme déclare l'école au cloud
   (`serveur-cloud declarer-ecole "<nom>"`) ; une clé de 32 octets tirés au sort (64 caractères
   hexadécimaux) est montrée **une seule fois** ; le cloud n'en garde que l'empreinte SHA-256
   (secret tiré au sort : pas besoin d'Argon2). Le directeur (ou le censeur, permission
   `appareil.gerer` **[HYPOTHÈSE]**) l'enregistre au serveur d'école (`lier_au_cloud`). La clé
   s'échange contre un **jeton d'une heure** (empreinte seule gardée), présenté à chaque appel.
   Révocable ; une nouvelle clé se donne sans réinstaller. La clé se rattache à l'école de son
   premier dépôt et ne vaut ensuite que pour elle.
2. **Routes** (cloud, Axum, frontière mince) : `POST /sync/jeton`, `GET /sync/etat`,
   `POST /sync/versement`, `GET /sync/modifications` (référentiels), `GET /sync/restauration`,
   `POST /sync/fichier`. Erreurs en JSON `{code, message}` : Interdit → 403, Introuvable → 404,
   Validation et Métier → 422, Conflit → 409, Intégrité → 409, Technique → 500.
3. **Client** (école → cloud) : `reqwest`, sans fournisseur cryptographique par défaut (qui
   demanderait un compilateur C), avec celui de `ring`, déjà présent par SQLx. Monter puis
   descendre ; chaque réponse dit où en est le cloud (`dernier_accuse`, gardé par l'école).
4. **Fichier sur clé USB** (D36) : le même paquet, en JSON, avec une signature HMAC-SHA256 dont
   la clé est l'empreinte de la clé de liaison (le cloud peut vérifier sans connaître la clé ;
   seul un accès à la base du cloud permettrait d'en fabriquer un) **[HYPOTHÈSE]**. Dans le sens
   montant, le fichier part de ce que le cloud a déjà accusé (l'école, hors ligne, ne peut pas
   le lui demander) ; un recouvrement est ignoré, un trou refusé.
5. **Restauration** : le cloud rend toutes les lignes de l'école (tables d'école et
   d'école-année par `ecole_id`, l'école elle-même, puis les lignes globales qu'elles désignent :
   élèves, comptes), par pages. La machine neuve s'installe à partir d'elles : nouvel appareil
   serveur, l'ancien désactivé **[HYPOTHÈSE]**, compteurs de matricule recalculés, numéro du
   journal porté après le dernier numéro reçu par le cloud (sinon ses nouvelles écritures
   seraient prises pour déjà reçues). Rien de restauré ne repart au cloud.
6. **Dépendances** : `reqwest` (client HTTP), `rustls` (choix du fournisseur `ring`), `sha2`,
   `hmac`, `hex` ; `axum` dans `synchro` pour que les routes se testent sans lancer
   l'exécutable. `sha2`, `hmac`, `hex` et `ring` étaient déjà dans `Cargo.lock`.

## D-026 · 2026-12-21 · VALIDÉE (point 3 par le porteur du projet ; hypothèses validées le 2026-12-21 : session de 30 jours, écart d'horloge de 5 minutes, remise à zéro quand le périmètre change, nouvelle clé qui ferme les sessions) — Y3 : appareils, gestes, conflits
Règles reprises : T17 (lignes et gestes ; la file part avant le tirage ; un refus est gardé
avec son motif), D38 (conflits des tables sensibles tranchés par `conflit.resoudre`), D173 (un
téléphone, une école à la fois ; l'identité de l'école, pas son adresse), D174 (heure de
l'appareil vérifiée à chaque synchronisation, auteur de chaque saisie). **Moteur seulement** :
l'application mobile n'est pas développée ici ; elle appellera ces services.
1. **Inscrire un appareil** : la direction (`appareil.gerer`) enregistre l'appareil ; une clé
   d'appareil (64 caractères, montrée une fois, à mettre dans le code à scanner avec
   l'identité de l'école) est produite ; le serveur n'en garde que l'empreinte. Nouvelle clé
   possible sans changer de code ; un appareil révoqué n'ouvre plus rien.
2. **Session sur l'appareil** : clé de l'appareil + identifiant et mot de passe de la personne,
   sur le réseau de l'école → jeton de **30 jours** **[HYPOTHÈSE]**, pour travailler hors
   réseau. Expiré : la personne se reconnecte, rien n'est perdu (T17). Les empreintes de mot de
   passe ne quittent jamais le serveur.
3. **Ce que reçoit un appareil : selon le rôle** (choix du porteur du projet, 2026-12-21). Pour
   tous : les référentiels et la structure de l'école (année, calendrier, classes, salles,
   programme, attributions, enseignants). **Direction et secrétariat** (`eleve.gerer`,
   `repartition.gerer` ou `transfert.gerer`) : toute la scolarité, tuteurs compris.
   **Direction pédagogique** (`evaluation.gerer_toutes`) : toutes les évaluations et notes,
   bulletins et décisions. **Enseignant** (`evaluation.gerer_siennes`) : les élèves de ses
   classes (attribution ou titulaire), les évaluations et notes de ses attributions ; ni
   tuteurs, ni bulletins, ni finances. Personnel et droits : `utilisateur.affecter` seulement ;
   sinon, sa propre affectation et son propre compte. Quand ce périmètre change (nouvelle
   classe, élève arrivé), l'appareil **recommence depuis zéro** : rien ne manque, rien ne reste
   de ce qui n'est plus à lui **[HYPOTHÈSE]**.
4. **Gestes** (T17) : tout ce qu'une personne saisit sur l'appareil part comme un geste (pour
   commencer : créer une évaluation, saisir des notes), avec une **clé** tirée par l'appareil
   et l'heure de l'appareil. Le serveur rejoue le service : toutes les règles s'appliquent au
   moment de l'arrivée. La clé est marquée **dans la transaction du service** : un geste
   renvoyé (réponse perdue) ne s'applique jamais deux fois. Un refus est gardé avec son motif ;
   une panne ou une session expirée ne sont pas des refus. Une évaluation créée hors réseau
   garde l'identifiant donné par l'appareil, pour que les notes qui la suivent la retrouvent.
   **[ADAPTATION]** Y3 ne reçoit pas de lignes d'un appareil, seulement des gestes : les
   règles ne sont jamais contournées.
5. **Conflit (D38)** : une note changée entre-temps par quelqu'un d'autre ne s'écrase pas ; le
   geste passe en `conflit`, avec les deux valeurs. Un directeur ou un censeur
   (`conflit.resoudre`) garde la valeur du serveur ou applique celle de l'appareil ; la
   décision est tracée. L'auteur ne tranche pas.
6. **Horloge (D174)** : chaque appel de l'appareil donne son heure ; l'écart avec le serveur est
   noté sur l'appareil et sur chaque geste ; au-delà de **5 minutes** **[HYPOTHÈSE]**, la
   réponse demande de régler l'heure.

## D-027 · 2026-12-21 · VALIDÉE (porteur du projet, 2026-12-21 ; choix techniques ; règles métier : Q5, référence P7) — import des élèves
1. **Dépendances** (crate `coeur`) :
   - `calamine` 0.40 : lecture des classeurs `.xlsx` en Rust pur (pas de LibreOffice, pas de
     compilateur C), dates d'Excel comprises ;
   - `csv` 1.4 : guillemets, séparateurs et retours à la ligne dans les champs, sans les réécrire ;
   - `encoding_rs` 0.8 : les CSV enregistrés par Excel sous Windows (Windows-1252).
   Inconvénient : quelques dizaines de milliers de lignes de dépendances en plus ; c'est le prix
   d'un fichier lu tel que l'école l'a, sans conversion (règle de la référence).
2. **Analyse pure dans `domaine::import`** (colonnes, dates, sexes, contrôles d'une ligne,
   doublons du fichier), sans base ni fichier : testée unitairement. Lecture du fichier et
   écritures dans `coeur::scolarite::import`.
3. **Une transaction pour tout l'import**, un point de reprise par ligne (voir SERVICES S4) :
   écart assumé avec la référence **[ADAPTATION]**.
4. Les services d'écriture réutilisés (`inscrire`, `creer_tuteur`, `rattacher_tuteur`,
   `placer_plusieurs`) gagnent une forme « dans une transaction ouverte » ; les droits sont
   recalculés une fois pour tout l'import.

## D-028 · 2026-12-21 · VALIDÉE (porteur du projet, 2026-12-21, points 1 à 7 ; assouplie par D-030) — modèle de T4 (assiduité)
Détail : `DATA_MODEL.md` § 10. Règles reprises : D49 à D59, D97, D171, D172, D174 à D176.
Points propres à ce projet :
1. **Séances** (emploi du temps, M9) pas encore là : l'absence en mode `cours` désigne
   l'attribution ; `seance_id` viendra avec M9 **[ADAPTATION]**.
2. **Exclusion temporaire** (discipline, T7) : personne n'est exclu avant T7 ; la question est
   posée à un seul endroit pour que T7 la remplisse (comme la référence) **[ADAPTATION]**.
3. **Deux appels du même créneau arrivés dans le désordre** (deux téléphones hors ligne) :
   l'appel le plus récent selon l'heure de l'appareil l'emporte ; un appel plus ancien qui
   arrive ensuite est refusé (« un appel plus récent existe ») et ne touche à rien
   **[HYPOTHÈSE]**. La référence garde le dernier reçu, ce qui peut effacer un appel plus
   juste fait après.
4. **Date de l'appel** : celle de l'horloge de l'appareil (D174), contrôlée à 5 minutes près
   (D-026) ; Conakry est à l'heure UTC. Au bureau, `absence.saisir` peut rattraper un jour
   passé de l'année, jamais un jour futur ; le téléphone ne choisit pas la date **[HYPOTHÈSE]**.
5. **Départ anticipé signalé pendant la journée** avec un justificatif : il est `justifiee`
   tout de suite seulement si l'auteur a aussi `absence.justifier` ; sinon `en_attente`
   **[HYPOTHÈSE]**.
6. **Absences des enseignants** : jamais envoyées aux téléphones, sauf celles de l'enseignant
   lui-même **[HYPOTHÈSE]** (confidentialité, D55).
7. Messages aux familles (M12) et justification depuis le portail parent (D78) : plus tard,
   avec T6 ; les services exposent ce qu'il faut pour les brancher.

## D-029 · 2026-12-21 · PRISE (choix technique) — dates lisibles en JSON
Fonction `serde-human-readable` du crate `time` (déjà utilisé) activée dans `domaine` : les
`Date` se sérialisent en « 2026-11-02 » au lieu de `[2026, 306]` (E-064). Pas de nouvelle
dépendance : une fonction du même crate, nécessaire dès que des dates partent vers un
téléphone (résultat des gestes, T4).

## D-030 · 2026-12-21 · VALIDÉE (porteur du projet, 2026-12-21) — assiduité souple
Le porteur du projet : chaque école guinéenne a ses habitudes d'appel (une fois par jour, deux
fois, parfois pas d'appel du tout) ; le moteur ne doit pas être strict.
1. Trois modes : `demi_journee`, `journee` (un appel ; un second en fin de journée facultatif,
   qui permet de déduire retards et départs), `cours`. Le mode `debut_fin_journee` devient
   `journee` **[ADAPTATION de D59]** : l'appel de fin n'est plus attendu ni signalé.
2. Aucun appel n'est obligatoire : un jour sans appel n'est jamais une faute ; « classes sans
   appel » est une information que la direction demande, pas une alerte. Un appel seul est
   définitif (plus de « journée à confirmer »).
3. Le mode change en cours d'année **[ÉCART à D58, signalé et accepté]** : il vaut à partir du
   lendemain du dernier jour appelé ; les absences déjà notées gardent leur forme. Les
   compteurs restent en demi-journées (D58), ce qui garde les totaux cohérents.
4. L'appel du début se corrige même après celui de fin : la journée est recalculée.
5. Gardé : un appel plus ancien arrivé après un plus récent est refusé (D-028 point 3).
6. **[VALIDÉE le 2026-12-21]** en appel unique, un absent compte pour la journée entière (2 demi-journées).
7. **[VALIDÉE le 2026-12-21]** en mode par cours, une demi-journée sans aucun appel de cours est
   « sans appel » dans `classes_sans_appel`.

## D-031 · 2026-12-21 · VALIDÉE (porteur du projet, 2026-12-21) — assiduité, sous-étape A2
Repris : D50 (statuts, « non justifiée » ne revient pas), D51 (délai, hors délai, période
clôturée), D52 (seuil), D53 (notes « absent justifié » proposées, jamais d'office), D54
(dispenses), D55 (absences des enseignants), D56 (compteurs au bulletin), D58 (une journée en
une action, compteurs en demi-journées), D59 (départ anticipé), D172.
1. **[HYPOTHÈSE]** un départ signalé avant 12 h tombe le matin, après sur l'après-midi.
2. **[HYPOTHÈSE]** un élève déjà noté absent ou en retard à ce moment ne « part » pas
   (`ELEVE_DEJA_SIGNALE`) : on corrige l'appel.
3. **[HYPOTHÈSE]** un départ signalé hors appel n'est jamais retiré par un appel, même refait ou
   reçu plus tard d'un téléphone hors ligne (colonne `absence.signale_hors_appel`).
4. **[HYPOTHÈSE]** statut d'un départ : motif + justificatif et droit de justifier → justifié ;
   motif seul → en attente ; sans motif → non justifié.
5. **[HYPOTHÈSE]** enseignants : un motif donné met l'absence en attente ; la direction tranche
   sans délai ; chacun ne voit que les siennes sans `absence_enseignant.gerer`.
6. **[ADAPTATION]** une dispense et une justification suivent l'élève dans ses changements de
   classe de l'année (chaîne d'inscriptions, D21, D33).
7. **[HYPOTHÈSE]** le délai se compte en jours civils depuis l'absence, le jour limite inclus.

## D-032 · 2026-12-21 · VALIDÉE (points 1 à 4, 6, 7 ; point 5 validé le 2026-12-21 : au bureau seulement) — modèle de T5 (finances)
Détail : `DATA_MODEL.md` § 11. Règles reprises : D60 à D71, D142, D143, D148, D150, D161.
Points propres à ce projet :
1. **Rien n'est imposé** (esprit de D-030) : sans tarif, l'élève ne doit rien ; sans
   politique d'impayé, rien n'est bloqué ; aucun échéancier n'est obligatoire (un tarif sans
   échéancier est dû en une fois, à la date de fin d'année **[HYPOTHÈSE]**, et signalé à
   l'école).
2. **Tarif selon le niveau de l'inscription**, connu dès l'inscription même sans classe
   **[ADAPTATION]** : la référence prenait le tarif de l'école pour un élève sans classe.
3. **Frais créés dans la transaction de l'inscription** ; un tarif posé après coup se
   rattrape par un service qui crée les frais manquants, sans doublon.
4. **Trop-perçu refusé** (D66) : pas d'avance ni de remboursement en v1 (D161).
5. **Où l'on encaisse** — question au porteur du projet : au bureau seulement (serveur
   d'école) en v1, ou aussi sur téléphone hors ligne ? Recommandation : **au bureau en v1** ;
   le numéro de reçu garde le code d'appareil (`<école>-SRV-<année>-<séquence>`), si bien
   que l'encaissement sur téléphone pourra s'ajouter plus tard sans changer de format.
   Avantages : une seule caisse à arrêter par personne, moins de conflits, l'argent reste
   au bureau. Inconvénient : un paiement reçu hors du bureau attend d'y être saisi.
   **Validé : au bureau seulement en v1** (serveur ou poste de l'école ; un téléphone est
   refusé, service et base). Le format du reçu garde le code de l'appareil.
6. **Délivrance du bulletin** : le moteur dit si elle est permise (`delivrance_autorisee`) ;
   l'impression et l'envoi la consulteront avec l'étape des documents (Q6) **[ADAPTATION]**.
7. **Téléphones** : aucune donnée financière sans permission financière **[HYPOTHÈSE]**.

## D-033 · 2026-12-21 · VALIDÉE (choix du porteur du projet) — arriérés payables après la fin de l'année
Contexte : D143 bloque la réinscription « jusqu'au règlement » de la dette d'une année
précédente ; or un paiement devait être daté dans l'année (la référence a le même trou).
Options : (A) payer l'ancienne année après sa fin ; (B) reporter le reste dû en frais
« Arriéré » de la nouvelle année ; (C) dérogation seulement.
**Retenu : A.** Le reste dû d'une année passée se paie après sa fin, même close (date pas
dans le futur) ; son annulation reste permise ; frais, réductions et échéanciers restent
figés. Le reçu garde la séquence de son année ; il entre dans l'arrêté du jour (celui de
l'année en cours), qui compte les reçus de la personne toutes années confondues. Les
dérogations s'accordent aussi sur une année close. Avantage : le compte de l'ancienne année
reste juste et montre la dette réglée. Détail : SERVICES.md « Sous-étape F4 ».

## D-034 · 2026-12-21 · VALIDÉE (porteur du projet, 2026-12-21) — modèle de T6 (portails et communication)
Détail : `DATA_MODEL.md` § 12. Règles reprises : D72 à D79, D84, D125 à D132, D168 à D170,
D39, D68. Toujours sans interface : services, lectures, et routes JSON au cloud (Q4).
Points à valider :
1. **Cinq sous-étapes** : P1 comptes et rattachement ; P2 lectures des portails ; P3 demandes
   du portail ; P4 messages et boîte de réception ; P5 envoi externe par le cloud.
2. **Rattachement** (D84 : hors ligne, confirmé à la synchronisation). Recommandé : **QR
   signé** par le cloud, vérifié sur place sans Internet (refus immédiat d'un faux ou d'un
   périmé), et **code court saisi** (8 caractères, 7 jours **[HYPOTHÈSE]**) pour qui n'a pas
   de QR, vérifié par le cloud à la synchronisation. Avantage : le cas courant se règle au
   guichet. Inconvénient : le code saisi n'est confirmé qu'après la synchronisation.
   L'identité vue en personne est notée (qui l'a vérifiée).
3. **Envoi réel des SMS, WhatsApp et e-mails** : en v1 le moteur fait tout (file, repli,
   silence de nuit 20 h – 7 h, validité, crédit, statuts) avec des **fournisseurs
   simulés** ; le branchement d'un vrai fournisseur viendra avec le déploiement (choix du
   fournisseur, contrat, clés) **[ADAPTATION]**. Les codes de vérification des comptes
   passent par le même chemin.
4. **Sens de la synchronisation élargi** (complète D-024 point 3, conforme à D-006/T18) :
   le cloud envoie à l'école les comptes rattachés chez elle (sans mot de passe ni code),
   les demandes du portail, ses statuts d'envoi et les mouvements de crédit.
   *Mise en œuvre (P1)* : s'y ajoutent les réponses aux rattachements
   (`confirmation_rattachement`, écrite au cloud) **[ADAPTATION]**, seul moyen de dire à
   l'école à quel compte renvoie un code court.
5. **Rien n'est imposé** (esprit de D-030) : messages automatiques désactivés au départ ;
   portail ouvert seulement au contact principal par défaut (D75, déjà en place) ; un
   tuteur peut refuser les messages automatiques externes (il les garde dans sa boîte).
6. `recours_sanction` attend les sanctions de T7 **[ADAPTATION]**.
7. **Dépendance** : signature Ed25519 par `ring`, déjà présent par `rustls` (aucune
   bibliothèque nouvelle à télécharger).

## D-035 · 2026-12-21 · VALIDÉE (choix du porteur du projet) — Flutter pour les applications mobiles
Les applications des téléphones (enseignants, appel, saisie du quotidien) seront écrites
avec **Flutter**. Elles parlent au serveur d'école par son API (D-026), sans règle métier.
Le bureau reste à trancher en phase 9 (Tauri recommandé). Rien ne change dans le moteur.

## D-036 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — demandes du portail : la réponse dans sa propre table ; ajouts au-delà de la référence
**Écart signalé à D-034** (« l'école ne les modifie pas, sauf le traitement d'une demande ») :
la réponse de l'école n'est pas écrite dans `demande_portail`, mais dans `reponse_demande`,
écrite par l'école seule, qui remonte. Raison : la synchronisation recopie une ligne entière ;
une ligne écrite des deux côtés ferait perdre la réponse ou le retrait. Ainsi chaque ligne a
un seul auteur (`demande_portail` : le parent au cloud ; `reponse_demande` : l'école).
Rien ne change pour le parent ni pour l'école.

Ajouts **[AMÉLIORATION]**, absents de la référence, à valider :
1. **Accepter et appliquer** d'un seul geste (justifier l'absence avec le motif proposé et
   « mot du tuteur » ; mettre le nouveau téléphone sur la fiche), avec les permissions de qui
   traite (`absence.justifier`, `eleve.gerer`). Sans ce choix, accepter ne change rien (D78).
2. **Prise en charge** : le parent voit que l'école a lu sa demande.
3. **Retrait** par le parent tant que l'école n'a pas répondu ; si les deux se croisent
   hors ligne, la réponse l'emporte.
4. **Refus motivé** obligatoire (service et base).
5. **Justification hors délai signalée** au secrétariat (jamais refusée : l'école décide,
   D51) ; une seule justification ouverte par absence ; absence déjà justifiée refusée.
6. **Limite** de 10 demandes par compte en 24 heures **[HYPOTHÈSE]** ; textes de 2 000
   caractères au plus ; année close refusée.
7. **Vue de l'école** triée de la plus ancienne, avec l'élève, le tuteur, son téléphone
   actuel et le nombre de jours d'attente.
8. Le téléphone proposé est vérifié au format guinéen dès l'envoi.

## D-037 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — routes des portails au cloud, sessions, garde des mots de passe
1. Les portails parent et élève parlent au **cloud** par `/portail/…` (JSON), servies par
   `serveur-cloud` ; frontière mince (`synchro::portail`), règles dans `coeur::portail`.
2. **Session** : jeton tiré au hasard, montré une seule fois, gardé en empreinte SHA-256
   (`session_portail`, table locale du cloud) ; 30 jours **[HYPOTHÈSE]**, comme un appareil
   (D-026) ; fermée à la déconnexion.
3. **[AMÉLIORATION]** 5 mots de passe faux en 15 minutes sur un même identifiant ferment la
   porte jusqu'à la fin de la fenêtre (429 `TROP_D_ESSAIS`) ; une connexion réussie remet à
   zéro ; un identifiant inconnu compte de même (rien ne dit qu'il n'existe pas).
4. **[AMÉLIORATION]** Un mot de passe changé (oubli) ferme toutes les sessions du compte.
5. **[AMÉLIORATION]** Compte confirmé ou activé : la personne est connectée d'emblée.
6. Une réponse ne contient **jamais** un code de vérification ; la destination n'y paraît
   que masquée (`+224 6•• •• •• 01`) ; le mot de passe oublié répond pareil, que
   l'identifiant existe ou non (D79).
7. Les codes passent par un **expéditeur** remplaçable : simulé jusqu'à P5 (écrit dans le
   journal du serveur seulement si `PORTAIL_CODES_JOURNAL=1`, pour un poste de développement).
8. Statuts : 401 session absente, expirée ou identifiants faux ; 403 interdit ; 404
   introuvable (y compris l'enfant d'un autre, D79) ; 422 refus métier ; 429 trop d'essais,
   de codes ou de demandes.

## D-038 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — messages de l'école, première partie (T6 P4a)
1. **Découpage** : P4a = canaux, coordonnées du tuteur, modèles, messages écrits à la main,
   boîtes de réception ; P4b = règles de notification et messages automatiques (nés des
   faits, retirés quand le fait disparaît, passe pour les échéances et le résumé du jour).
2. Repris de la référence : boîte de réception toujours servie (D132) ; pas de brouillon,
   un message écrit est déposé (statuts `en_file`, `traite`, `annule`) ; destinataires
   figés à l'écriture ; un tuteur de deux enfants reçoit un message collectif une fois ;
   un message collectif ou au personnel ne contient aucun champ individuel ; un enseignant
   n'écrit qu'aux familles de ses classes (`message.envoyer_siennes`) ; annulé, un message
   quitte les boîtes même lu ; WhatsApp seulement avec accord ; silence de nuit 20 h – 7 h
   pour les seuls canaux externes (l'heure de Guinée est l'heure UTC).
3. **[ADAPTATION]** Les lectures : celle du personnel est notée à l'école
   (`destinataire_message.lu_le`), celle d'une famille au cloud (`lecture_message`, table
   écrite au cloud qui descend vers l'école) ; une ligne n'est jamais écrite des deux côtés
   (D39). Les statuts d'envoi externes viendront en P5.
4. **[HYPOTHÈSE]** Pas de message aux élèves en P4a (la référence n'a aucun public
   « élèves ») ; plage de silence fixe jusqu'à P5.
5. **[AMÉLIORATION]** Aperçu avant envoi (destinataires, sans compte, joints dehors, SMS à
   payer tels quels et sans accents, envoi différé), rien d'écrit ; un message sans
   destinataire est refusé ; les champs d'un message écrit à la main sont remplis
   (`{prenom_eleve}`, `{classe}`, `{ecole}`, `{date}`) et un champ qu'on ne sait pas remplir
   est refusé plutôt que laissé en trou ; nom d'expéditeur SMS de 11 caractères au plus ;
   canal préféré vérifié (adresse, accord WhatsApp) ; nombre de lectures par message ;
   nombre de non lus dans chaque boîte ; un enseignant suit ses propres messages.

## D-039 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — messages automatiques (T6 P4b)
1. **Règles de notification** (D127, D170) : une règle par événement et par année, éteinte
   au départ ; destinataires (contact principal, ou tuteurs avec accès au portail), canaux
   externes, forme, immédiat ou résumé du jour à une heure dite, durée de validité ; un
   modèle par canal, du même canal et du même événement (vérifié aussi en base).
   Activée, une règle exige le modèle de la boîte et de chaque canal demandé, et des
   canaux allumés. Reconduction vers l'année suivante.
2. **[ADAPTATION]** **Où naît le message** : la référence le fait naître à la saisie du fait.
   Ici, une passe unique (`passe_des_messages`), lancée avant chaque synchronisation, relève
   les faits et écrit les messages. Une famille ne voit rien avant la synchronisation de
   toute façon ; l'appel, la caisse et la clôture n'ont rien à savoir des messages.
3. Un fait n'est dit **qu'une fois** (le message garde ses `sources`). Un fait qui n'a plus
   lieu **se retire** : absence décochée ou requalifiée, reçu annulé, bulletin annulé →
   message annulé (sans auteur), il quitte les boîtes. Deux passes simultanées se suivent
   (verrou consultatif par année).
4. Événements annoncés : absence, retard, départ anticipé (non justifiés), reçu de paiement,
   échéance proche (7 jours, D169), retard de paiement, bulletin disponible (pas tant que
   sa délivrance est bloquée par un impayé, D68), réponse à une demande. **[HYPOTHÈSE]** Le
   seuil d'absences, l'examen blanc, la séance modifiée et la sanction viendront avec leur
   module (refus `EVENEMENT_PAS_ENCORE`). *Tous sont venus ; ce refus n'existe plus (D-100).*
5. **[HYPOTHÈSE]** Les faits d'avant l'activation ne sont pas annoncés (pas de rafale le
   premier jour) ; pas de rappel pour une échéance passée avant l'activation. Les comptes
   ne sont relus qu'une fois par jour. Un résumé par élève et par jour **[ADAPTATION]** ; ce
   qui arrive après le résumé du jour attend celui du lendemain.
6. **[AMÉLIORATION]** Textes proposés pour chaque événement (D170), écrits sans accord de
   genre ; un modèle d'événement ne peut demander un champ que l'événement ne remplit pas
   (`CHAMP_NON_REMPLI`) ; montants écrits « 150 000 GNF » ; la réponse à une demande va au
   seul tuteur qui l'a faite ; la passe ne prend aucune année clôturée ; une passe en échec
   n'empêche pas la synchronisation.

## D-040 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — envoi dehors par le cloud (T6 P5)
1. Repris de la référence (D130, D131, D136) : le cloud seul parle aux fournisseurs ; une
   ligne d'envoi par destinataire et par canal essayé (`envoi_message`), écrite au cloud,
   qui descend vers l'école ; **un canal à la fois**, le préféré d'abord, le suivant après
   un échec, dans la même passe ; WhatsApp seulement avec accord ; refus des messages
   automatiques respecté ; adresse figée pour le premier canal, celle du jour pour un
   repli ; annulé ou périmé avant de partir → abandonné ; accusés « délivré » puis « lu ».
2. **Crédit** (D130) : livre de mouvements écrit au cloud (`mouvement_credit` : achat,
   consommation, ajustement), solde jamais stocké ; débit une seule fois par envoi, au
   départ, jamais sur un échec (garanti en base) ; compté sur toute la passe, jamais en
   négatif ; crédit épuisé → l'envoi attend un achat, la boîte de réception a déjà servi.
   En mode « compte de l'école », pas de crédit de la plateforme. Achat et ajustement :
   commande de l'opérateur `serveur-cloud crediter`.
3. **Clôture** : l'école pose « traité » sur ses messages quand plus rien n'attend dehors,
   à chaque synchronisation (D39 : le cloud n'écrit pas dans ses messages).
4. **[ADAPTATION]** La ligne « portail » de la référence n'existe pas : la lecture d'une
   famille est déjà `lecture_message` (D-038).
5. **[HYPOTHÈSE]** Pas encore de vrai fournisseur : un fournisseur simulé journalise
   l'envoi (destination masquée). Les identifiants d'un compte de l'école (mode
   `compte_ecole`) seront gardés au cloud seul quand un vrai fournisseur sera branché.
   L'expédition tourne chaque minute au cloud. Alerte de crédit bas sous 100 unités.
6. **[AMÉLIORATION]** Plage de silence **réglable** par l'école (`reglage_messages`, peut
   ne pas passer minuit, ex. 12 h – 14 h) et **vérifiée au départ** : un message écrit à
   15 h et monté à 23 h attend le matin ; panne passagère du fournisseur réessayée, échec
   au troisième refus ; deux expéditions simultanées ne remettent jamais deux fois le même
   envoi (verrou par école) ; suivi d'un message destinataire par destinataire (canaux
   essayés, statut, erreur), lisible aussi par son auteur ; crédit par canal avec « bas »
   et « épuisé » ; un envoi parti ne revient pas en arrière, un échec est définitif (base).

## D-041 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — routes du bureau au serveur d'école
1. **Le poste du bureau est un appareil inscrit** (`type = poste`), comme une tablette
   (D-026) : même clé, même session de 30 jours, même heure de l'appareil exigée. Une seule
   façon d'entrer, une seule garde. Le premier poste est inscrit **depuis le serveur**
   (commande `serveur-ecole inscrire-poste <identifiant> <code> <nom>`, mot de passe lu sur
   l'entrée standard, `appareil.gerer` exigé) ; les suivants depuis le bureau
   (`/bureau/acces/inscrire_appareil`). Commande `serveur-ecole installer <fichier.json>`
   pour la première installation (D81 : elle crée le premier directeur).
2. **Une route par service**, `POST /bureau/<module>/<service>`, corps JSON aux noms des
   paramètres du service (176 routes). La route ne contient ni règle ni SQL : chaque
   service vérifie ses permissions et ses règles, l'erreur garde son code et son statut
   (422 règle, 403 permission, 404, 409 version, 401 session). `ecole_id` n'apparaît
   jamais : il vient de l'installation.
3. **[ADAPTATION]** Lectures comprises en `POST` avec un corps : une seule forme pour toutes,
   les dates, listes et énumérations s'écrivent comme dans les services, rien à coder dans
   l'adresse. Une date absente (`le`, `jour`, `date`) vaut aujourd'hui (heure de Guinée = UTC).
4. **[AMÉLIORATION]** Garde des mots de passe sur le serveur d'école, comme au portail
   (D-037) : 5 faux en 15 minutes bloquent l'identifiant (429), une connexion réussie remet
   à zéro, les autres comptes ne sont pas touchés (table locale `tentative_session`).
5. **[AMÉLIORATION]** `POST /bureau/moi` : qui est connecté et la liste de ses permissions,
   pour que l'application montre seulement les écrans utiles (la vérification reste celle
   du service).
6. **[AMÉLIORATION]** Un champ inconnu, à toute profondeur, est refusé (`CORPS_INVALIDE`) :
   une faute de frappe de l'application ne devient pas un champ vide en silence. La session
   est vérifiée **avant** de lire le corps : sans session, on n'apprend rien de la route.
   Dépendance ajoutée : **`serde_ignored`** (crate minuscule de l'auteur de serde, sans
   autre dépendance) pour noter les champs ignorés à toute profondeur sans toucher aux
   types du cœur ; l'autre option (`deny_unknown_fields` sur ~40 types du cœur) aurait
   aussi durci les gestes des téléphones déjà en service.
7. **[HYPOTHÈSE]** Pas de route de synchronisation au bureau : la commande
   `serveur-ecole synchroniser` reste celle de l'administrateur ; à revoir avec l'application.

## D-042 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — discipline, première partie (T7 D1)
Reprend D112 à D117, D120, D122 (en partie), D123, D124 de scolaire-guinee.
1. **Découpage.** D1 (ici) : types de faute et de sanction, incidents et élèves impliqués,
   conseil de discipline, sanctions, information du tuteur, annulation, recours par le
   portail, effet de l'exclusion sur l'appel, exclusion définitive, lecture du portail,
   tirage, routes du bureau. D2 (plus tard) : note de conduite (D118), seuils d'alerte (D119),
   archivage (D121), bulletin (`jours_exclusion`, D122), message automatique « sanction ».
2. **Trois niveaux** (D116) : mineure (avertissements, retenue, travail éducatif, exclusion
   de cours) par `sanction.prononcer_mineure` ou, pour l'enseignant, `…_mineure_siennes`
   (élèves de ses classes, sinon `PAS_SA_CLASSE`) ; majeure (blâme, exclusion temporaire) ;
   définitive (directeur seul, conseil de discipline obligatoire, D124).
3. **Tuteur informé** (D117) : une sanction majeure qui commence aujourd'hui ou avant exige
   l'information (date, moyen) ; si elle commence plus tard, elle s'enregistre et reste
   « tuteur à informer » jusqu'à `informer_tuteur` **[HYPOTHÈSE]**. **[AMÉLIORATION]**
   L'indicateur `tuteur_a_informer` dans les lectures.
4. **Exclusion temporaire comptée en jours de cours** (repos et fermetures exclus), plafonnée
   par le type ; deux exclusions ne se chevauchent jamais **[HYPOTHÈSE]**. Pendant
   l'exclusion, l'élève n'est pas noté absent (D122) : la ligne de l'appel est refusée
   `ELEVE_EXCLU`, le reste passe ; une absence déjà notée sur ces jours est retirée (comptée
   dans la réponse) **[HYPOTHÈSE]** ; la base refuse toute absence d'un exclu, et le
   déclencheur se sérialise avec la sanction (verrou partagé sur l'inscription).
5. **Exclusion définitive** : l'inscription passe à `exclu` au premier jour (départ
   ordinaire) ; annulée, l'élève revient (`inscrit`, suffixes recalculés) **[HYPOTHÈSE]**.
   Conseil : le tuteur est convoqué au moins la veille **[HYPOTHÈSE]**.
6. **Jamais effacée** (D123) : une sanction ne se supprime pas ; on l'annule avec un motif
   (`sanction.annuler`). **[ADAPTATION]** « exécutée » n'est pas un statut écrit : il se lit
   des dates (fin passée) ; une sanction exécutée ne s'annule plus, **sauf par un recours
   accepté**.
7. **Recours** (D117) : **[ADAPTATION]** il passe par les demandes du portail (D78) au lieu
   de colonnes `recours_*` sur la sanction : un seul par sanction visible et non annulée,
   motif obligatoire, tranché par qui peut annuler ; accepté, la sanction est annulée
   (« Recours accepté : … ») ; refusé, elle reste.
8. **Portail** (D120) : la famille voit les sanctions dont le type est visible (pas
   l'avertissement oral par défaut), non annulées : nature, motif, dates, état, recours.
   Jamais la description de l'incident ni les autres élèves. Permission
   `portail.discipline_consulter`.
9. **Incidents** : un incident peut être signalé sans élève, puis compléter **[HYPOTHÈSE]** ;
   une sanction liée à un incident vise un **auteur** de cet incident (base). Le classer
   (`traite`, `classe_sans_suite`) : qui sanctionne en mineur ou majeur **[HYPOTHÈSE]**.
   L'enseignant voit les incidents qu'il a signalés et les sanctions des élèves de ses classes.
10. **[AMÉLIORATION]** Types proposés (7 fautes, 8 sanctions) adoptés d'un geste, jamais
    imposés ; la nature d'un type employé ne change plus.

## D-043 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — discipline, deuxième partie (T7 D2)
Reprend D118, D119, D120 (bulletin), D121, D122 de scolaire-guinee.
1. **Réglages de l'année** (`regler_discipline`, `discipline.parametrer` **[HYPOTHÈSE]**) :
   note de conduite active ou non (défaut non) ; comptée dans la moyenne ou seulement affichée
   (défaut affichée), avec un coefficient ; évaluations pendant une exclusion `exclue`
   (défaut) ou `absent` ; sanctions sur le bulletin (défaut non). Les bulletins déjà faits
   ne changent pas (D43).
2. **Note de conduite** (D118) : une par élève et par période, saisie par
   `note_conduite.saisir` (direction, censeur, surveillant) ou par le **titulaire** de la
   classe (`…_siennes`, sinon `PAS_TITULAIRE`) ; de 0 à la base de notation ; version lue
   exigée ; retirable tant que la période est ouverte, figée ensuite. **[AMÉLIORATION]** La
   feuille rappelle le nombre d'incidents de la période où l'élève est auteur, pour aider,
   jamais pour calculer la note.
3. **Sur le bulletin** : la note figée ; comptée, une ligne « Conduite » sans matière, avec
   son coefficient, son rang et la moyenne de la classe ; un élève sans note de conduite
   n'est pas pénalisé (pas de 0 d'office) **[HYPOTHÈSE]**.
4. **Jours d'exclusion** (D122) : jours de cours d'exclusion temporaire de la période,
   comptés à part, jamais comme absences.
5. **Sanctions sur le bulletin** (D120), si l'école le choisit : celles visibles sur le
   portail, non annulées, décidées dans la période (type, nature, dates) **[HYPOTHÈSE]**. Figées
   avec le bulletin : une annulation postérieure demande de rouvrir la période.
6. **Évaluation manquée pendant une exclusion** (D122) : en `exclue`, « absent justifié »
   s'appuie sur l'exclusion de ce jour-là (comme sur une absence justifiée) ; en `absent`,
   l'enseignant note « absent » (compte 0).
7. **Seuils d'alerte** (D119) : par type de faute, catégorie ou toutes les fautes, sur la
   période en cours ou l'année ; un seul seuil par cible et portée. **[ADAPTATION]** L'alerte
   est une lecture (`alertes_discipline`, `discipline.consulter`), comme le seuil d'absences
   (D52) ; **jamais de sanction automatique**. Les incidents classés sans suite ne comptent
   pas **[HYPOTHÈSE]**.
8. **Archivage** (D121) : la discipline d'une année est archivée dès qu'une année suivante
   de l'école est clôturée : lisible seulement avec `discipline.archives_consulter`
   (directeur), plus envoyée aux appareils, plus visible des familles. Jamais transmise à une
   autre école (rien n'est copié d'une école à l'autre).
9. **Message « sanction »** : l'événement est désormais pris en charge. Une sanction visible
   sur le portail est annoncée une fois ; le texte dit le type et la date, jamais le motif
   écrit ni l'incident **[HYPOTHÈSE]** ; annulée, le message se retire.

## D-044 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-22) — modèle des transferts entre écoles (T7, D17, D21, D25, D26, D33)
Aujourd'hui, un départ « transféré » ferme l'inscription, et l'école d'accueil crée une
nouvelle fiche : un doublon, que le cloud devra fusionner. Le modèle proposé :
1. **Exeat** (`transfert`, école d'origine + année, `transfert.gerer`) : émis par l'école
   d'origine seulement (D26), avec un **code national** imprimé (code de l'école + numéro),
   la date et un motif ; l'inscription passe à `transfere` à cette date. Annulable tant que
   l'élève n'est pas reçu ailleurs : l'inscription redevient `inscrit`. Le départ
   « transféré » actuel passe par lui **[ADAPTATION]**.
2. **Dossier de transfert** produit par l'origine (fichier pour clé USB, ou servi par le
   cloud) : la fiche de l'élève (même `id`, matricule national s'il existe, jamais le
   matricule de l'école), le code, les **notes de l'année** (matière, type, période, date,
   valeur, barème, statut), ses **bulletins** déjà délivrés, et ses absences et dispenses si
   l'école l'a choisi (`transmettre_absences_transfert`). **Jamais** les tuteurs, l'argent, la
   discipline ni les appréciations internes.
3. **Réception avec dossier**, même hors ligne : l'école d'accueil importe le fichier ; l'élève
   garde sa fiche (pas de doublon), reçoit le matricule de l'accueil, et ses tuteurs y sont
   saisis à nouveau (D25). Les notes reçues sont gardées **telles quelles, à part**, dans
   l'école d'accueil (`note_recue`), au lieu de copier les évaluations, classes et
   enseignants de l'autre école **[ADAPTATION]** : chaque serveur ne tient que ses données.
4. **Moyennes** (D33) : pour la période en cours, l'accueil calcule avec **ses**
   coefficients et pondérations, notes reçues comprises, rangées par matière et par type
   d'évaluation. Une matière que l'accueil n'enseigne pas est affichée mais ne compte pas
   **[HYPOTHÈSE]**. Les périodes déjà closes gardent le bulletin de l'origine, lisible dans
   le parcours.
5. **Réception par code seul** : l'accueil saisit le code. Avec Internet, son serveur demande
   le dossier au cloud, qui le fabrique à partir de sa copie de l'origine **sans rien y
   écrire** (D39). Hors ligne, l'élève est inscrit tout de suite, et le dossier est
   rattaché à la prochaine connexion.
6. **« Reçu »** : l'accueil enregistre la réception chez elle ; le cloud en fait un accusé
   qui descend vers l'origine. Ce qui part vers l'origine se limite à l'accusé : l'origine ne
   voit rien de l'accueil, pas même sa classe. Si l'origine, hors ligne, annule un exeat
   déjà reçu, le cloud le signale aux deux écoles au lieu de trancher **[HYPOTHÈSE]**.
7. **Contrôle du dossier** **[AMÉLIORATION]** : le cloud compare chaque dossier reçu à sa
   copie de l'origine ; une note modifiée à la main dans le fichier est signalée à l'accueil.
8. **Entre deux années** **[AMÉLIORATION]** : la référence n'y prévoit pas d'exeat (simple
   nouvelle inscription). Je propose le même dossier, sans notes : la fiche et la
   **décision de fin d'année** (admis, redouble, niveau suivant). L'accueil inscrit au bon
   niveau, sans doublon.
9. **Parti sans exeat** : un élève absent depuis plus de `delai_abandon_jours` jours de cours
   est listé pour la direction, qui statue (abandon) ; jamais de changement automatique.

Découpage : **TR1** exeat, dossier, réception avec dossier, notes reçues dans les moyennes ;
**TR2** code seul par le cloud, accusé, contrôle, entre deux années, partis sans exeat.

## D-045 · 2026-12-22 · VALIDÉE (porteur du projet, 2026-12-23) — transferts, première partie (TR1, mise en œuvre de D-044)
1. **Code de l'exeat** : `TR-<8 derniers caractères de l'identifiant de l'école>-<année>-<numéro>`
   (ex. `TR-3FA2C1D9-2026-0001`), unique sur la plateforme, jamais rendu même annulé
   **[HYPOTHÈSE]** ; la fin de l'identifiant, car son début est l'heure de création de
   l'école, le même pour deux écoles installées le même jour.
2. **École d'accueil** sur l'exeat : un nom libre, facultatif ; l'origine ne connaît pas les
   autres écoles **[ADAPTATION]** de `ecole_destination_id`.
3. **Départ « transféré »** (`quitter`) : il émet l'exeat lui-même (sans motif). Un changement
   de classe n'en émet pas (D21).
4. **Annuler** : motif exigé ; l'élève revient dans sa classe ; refusé si l'année est close.
   La base refuse qu'un élève revienne tant que son exeat est émis.
5. **Dossier** : les notes saisies de la chaîne (une note jamais saisie ne part pas
   **[HYPOTHÈSE]**), celles reçues d'une école précédente, les bulletins valides avec leurs
   appréciations (déjà remises à la famille), les absences si l'école les transmet (défaut
   oui). Pas de note de conduite ni de dispense **[HYPOTHÈSE]** ; les dispenses viendront avec
   TR2 si besoin.
6. **Réception** : `transfert.gerer` ; même année nationale (`ANNEE_DIFFERENTE` sinon) ; entrée
   le jour de l'exeat au plus tôt (défaut : ce jour-là) ; même niveau et série que l'origine
   par défaut ; une fiche déjà connue ici n'est pas réécrite **[HYPOTHÈSE]** ; l'élève n'est
   pas placé dans une classe : il lui faut d'abord son contact principal, saisi ici (D25).
7. **Ce qui est reçu ne se modifie pas** (base) ; il compte dans les moyennes (avec les
   coefficients et pondérations d'ici) et dans les compteurs d'absences du bulletin.

## D-046 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — transferts, deuxième partie (TR2, D-044 points 5 à 9)
**TR2a — par le cloud**
1. **Recevoir par le code** : l'accueil saisit le code de l'exeat **et le nom de l'élève** ; le
   cloud rend le dossier, lu dans sa copie de l'origine **[AMÉLIORATION]** (un code seul se
   devine : il est numéroté). Code inconnu ou nom faux : la même réponse (`EXEAT_INCONNU`), on
   n'apprend pas qu'un code existe. Il faut que l'origine se soit synchronisée depuis l'exeat,
   et l'accueil au moins une fois. Sans Internet : le dossier remis en main (TR1) reste la voie.
2. **Accusé et contrôle** : à chaque passe (chaque minute), le cloud compare chaque dossier
   reçu à la copie de l'origine **ce jour-là**. Il écrit un accusé pour l'origine (le jour de
   la réception, rien d'autre de l'accueil) et un contrôle pour l'accueil : **conforme** si
   chaque note du dossier est à l'origine ; une note de l'origine qui manque au dossier est
   signalée sans rendre le dossier non conforme. Seules les notes et la fiche sont comparées
   **[HYPOTHÈSE]** (les absences et bulletins ne changent pas une moyenne d'ici).
3. **Un exeat reçu ailleurs ne s'annule plus** (service et base). Une annulation faite hors
   ligne pendant que l'élève était reçu : l'origine voit « reçu malgré l'annulation »,
   l'accueil « annulé à l'origine » ; rien n'est défait, les deux directions s'entendent
   **[HYPOTHÈSE]**.
4. **Fiche reprise** : la copie d'une fiche par l'accueil n'est pas une nouvelle version au
   cloud (pas de conflit, E-089). Le compte du portail de l'élève se rattache de nouveau à
   l'accueil, comme ses tuteurs (D25) **[HYPOTHÈSE]**.

**TR2b — entre deux années, partis sans exeat**
5. **Dossier de fin d'année** **[AMÉLIORATION]** : la fiche, la décision (admis ou redouble),
   le niveau et la série suivants, la moyenne annuelle ; ni notes ni tuteurs. Refusé sans
   décision (`DECISION_MANQUANTE`), pendant l'attente d'un examen (`DECISION_EN_ATTENTE`, D34) et
   si l'élève est déjà réinscrit dans l'école (`REINSCRIT_ICI`). L'origine n'écrit rien : son
   année est close, et l'élève non réinscrit y est simplement parti **[HYPOTHÈSE]**. Remis en
   main (pas de code ni de passage par le cloud) **[HYPOTHÈSE]**.
6. **Réception** : dans l'année qui suit celle du dossier seulement (`ANNEE_NON_SUIVANTE`) ;
   admis : au niveau suivant de la décision ; redouble : au même niveau, redoublant ; l'école
   peut choisir un autre niveau, et doit le faire si le dossier n'en donne pas
   (`NIVEAU_A_CHOISIR`, fin de cycle). Même fiche, une fois par dossier, figé.
7. **Partis sans exeat** : la liste des inscrits absents à **chaque appel de leur classe**
   depuis plus de `delai_abandon_jours` jours d'appel (30 par défaut). Un jour sans appel ne
   compte pas : on ne sait pas **[HYPOTHÈSE]**. Une seule demi-journée de présence remet le
   compte à zéro. Permission `eleve.gerer` ; la direction statue par un départ « abandon »,
   jamais seul.

## D-047 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — examens blancs (M11a, D109, D110)
Reprise de D110 telle quelle : une session par niveau (et série), liée à une période ; des
épreuves avec coefficient et correcteur ; au lancement, **une évaluation par classe et par
épreuve** (pas de double saisie, les règles des notes restent celles des évaluations) ; option
« ne pas compter dans les moyennes » ; à la publication, un résultat figé par élève (moyenne
avec les coefficients des épreuves, rang sur toute la session, mention) ; permissions
`examen_blanc.gerer` et `examen_blanc.noter_siennes`.

Précisions de mise en œuvre :
1. **Période déduite des dates** **[AMÉLIORATION]** : l'école donne le niveau et les dates ; la
   période est celle du calendrier du cycle qui les contient. Refus `SESSION_HORS_PERIODE`
   (dates à cheval sur deux périodes ou hors du calendrier), `PERIODE_CLOTUREE`.
2. **Poids exigé** : une session qui compte dans les moyennes exige un poids pour le type
   `EXAMEN_BLANC` dans le calendrier du cycle (`EXAMEN_BLANC_NON_PONDERE`, vérifié à la
   création et au lancement) **[HYPOTHÈSE]** — sinon les notes ne pèseraient rien sans le dire.
3. **Épreuve** : une par matière, matière au programme du niveau (`EPREUVE_HORS_PROGRAMME`),
   date dans la session (`EPREUVE_HORS_SESSION`) ; coefficient du programme et note sur la base
   du calendrier par défaut **[AMÉLIORATION]**.
4. **Lancement** : refusé tant qu'une classe n'a pas d'enseignant pour une matière d'épreuve ;
   le refus `ATTRIBUTIONS_MANQUANTES` liste « classe : matière » **[AMÉLIORATION]**. Lancée,
   la session ne change plus (épreuves, niveau, dates, option) et ses évaluations ne se
   modifient pas à la main (`SESSION_LANCEE`, `EVALUATION_D_EXAMEN_BLANC`, en base).
5. **Qui note** : `examen_blanc.gerer` ou `evaluation.gerer_toutes` ; le correcteur désigné
   avec `examen_blanc.noter_siennes` ; sans correcteur, l'enseignant de la classe comme pour une
   évaluation ordinaire **[HYPOTHÈSE]**.
6. **Calcul** : absent = 0, dispensé et non noté hors calcul (règles des notes) ; une épreuve
   compte dans le résultat de l'examen même si la session ne compte pas dans les moyennes ;
   élève sans aucune note : ni moyenne ni rang ; ex aequo au même rang (D44). Candidats : les
   élèves inscrits à la publication dans les classes du niveau (et de la série)
   **[HYPOTHÈSE]**.
7. **Correction** **[AMÉLIORATION]** : une session publiée ne se note plus (`SESSION_PUBLIEE`) ;
   la **rouvrir** annule ses résultats (gardés, statut `annule`) et la republication en écrit
   de nouveaux. Pendant une réouverture de la période (D43) pour une classe, ses notes se
   corrigent et, à la fermeture, les sessions publiées de la période dont un résultat a changé
   sont refaites (`Fermeture.examens_blancs_refaits`).
8. **Portail** : nouvelle lecture `portail.examens_consulter` (parent, élève) ; seules les
   sessions publiées y paraissent, avec le rang sur le nombre de candidats.
9. **Synchro** : sessions et épreuves suivent tout le monde (le calendrier des épreuves est
   public dans l'école) ; résultats avec les bulletins.

Hypothèses à valider : 2, 5, 6 (candidats). Pas encore fait : message automatique aux familles
à la publication (`ResultatExamenBlanc`), qui viendra avec les examens nationaux.

## D-048 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — examens nationaux (M11b, D107, D108, D111)
Rappel du porteur du projet (2026-12-23) : « les examens nationaux ne relèvent pas de notre
système ; on attend les résultats régionaux ou nationaux pour faire l'admission des élèves des
classes d'examen ». Reprise de D111 dans cet esprit : **pas de candidatures, pas d'épreuves à
organiser** ; l'école recopie le relevé des **admis** (l'État ne donne que ceux-là) et le
relevé fait l'admission.

1. **Référentiel** `examen_national` : CEE (CM2), BEPC (10e), BAC (Terminale), un par niveau de
   fin de cycle (`referentiels/evaluation.json`, à confirmer). Les épreuves de référence de la
   référence ne sont pas reprises **[ADAPTATION]** : un relevé porte ses intitulés tels quels.
2. **Saisie en lot** **[AMÉLIORATION]** : l'école recopie la liste officielle ; chaque ligne est
   jugée seule (une ligne refusée n'arrête pas les autres) : élève de l'école cette année-là,
   resté inscrit, dans la classe de l'examen, pas déjà enregistré. Tout le contenu du relevé est
   facultatif (moyenne et « sur combien », mention, numéro, centre, référence, notes par
   épreuve) : un nom sur la liste suffit. Rien n'est recalculé.
3. **L'admission** : le relevé fait passer la décision « en attente d'examen » à **admis**, au
   niveau suivant (7e après le CEE, 11e après le BEPC, aucun après le BAC), même l'année close.
   **[HYPOTHÈSE]** Une décision « redouble » prise trop tôt passe aussi à admis (le relevé
   prouve l'admission), sauf si l'élève est déjà réinscrit comme redoublant : relevé gardé,
   l'école est prévenue (`DEJA_REINSCRIT`). Après le BEPC, la série d'orientation se donne avec
   la ligne ; sans elle, le relevé est gardé et la décision attend la série
   (`SERIE_A_CHOISIR`). Sans décision prise : relevé gardé, `DECISION_A_PRENDRE`.
4. **Sans relevé** : l'élève reste « en attente d'examen » ; la liste des candidats le montre,
   et l'école tranche elle-même par les décisions de fin d'année (déjà permis l'année close).
5. **Correction** : seule l'école qui a saisi corrige (contenu remplacé, version et auteur
   tracés). **Retrait** d'un relevé saisi par erreur : la décision « admis » revient en attente ;
   refusé si l'élève est déjà réinscrit au niveau suivant (`DEJA_REINSCRIT`).
6. **Visibilité** : l'élève et ses parents au portail (lecture `portail.examens_consulter`) ;
   les écoles suivantes par le **dossier de fin d'année** (TR2b), qui emporte les relevés.
   **[ADAPTATION]** La saisie par l'école d'accueil d'un élève venu d'une école hors de la
   plateforme n'est pas faite : le relevé papier suffit à l'inscrire.
7. **Base** : relevé unique par élève et par examen ; élève, inscription et examen figés ;
   relevés **non protégés par la clôture de l'année** (les résultats tombent après) ; le
   déclencheur de l'année close n'accepte les deux nouveaux passages de décision (redouble →
   admis, admis → en attente) que depuis le service des relevés.
8. **Message aux familles** du résultat d'examen blanc publié (D-047) : fait ; retiré si la
   session est rouverte. Pas de message automatique pour les relevés nationaux : l'année est
   souvent close et les familles connaissent déjà le résultat **[HYPOTHÈSE]**.

Hypothèses à valider : 3 (redouble → admis), 8 ; codes et niveaux du point 1.

## En attente
- **Opérateur du cloud** : réseau d'écoles d'un même promoteur, ou service ouvert à
  des écoles indépendantes ? (impacte l'isolation entre écoles)
- Technologie desktop du système local (Tauri envisagé ; mobiles : Flutter, D-035).
- Règles guinéennes : cycles, notation (/10, /20), trimestres/semestres, compositions, examens.
- Comptes élèves : existent-ils ? Parents/tuteurs : comptes ou simples contacts ?

## D-049 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — emploi du temps, première partie (M9a, D98 à D104, D106)
Reprise de la section 14 de la référence ; M9a pose le socle, M9b les changements au jour le
jour, M9c la génération automatique.
1. **Horaires (D98, D99, D100).** Une grille par année pour l'école, et au besoin une par cycle
   (celle du cycle prend le pas). Créneaux de durée libre, « cours » ou « pause », sans
   chevauchement dans un jour (contrainte EXCLUDE), jamais un jour de repos de l'année (D175).
   Un créneau occupé par une séance ne change plus ni ne se retire : on en pose un autre.
   **[AMÉLIORATION]** un créneau se pose sur plusieurs jours d'un coup ; les grilles se
   reconduisent d'une année à l'autre (sans les jours devenus jours de repos).
2. **Versions datées (D101, D104).** La semaine type vit en versions : brouillon ⇄ en
   consultation des enseignants → publiée → remplacée. **Une version publiée ne change jamais**
   (déclencheur) ; pour changer, on crée une version « à partir de » la publiée (séances
   recopiées avec l'enseignant actuel de chaque attribution ; **motif exigé**), et sa
   publication clôt la précédente la veille de sa date de début. Deux versions publiées ne se
   chevauchent pas (EXCLUDE) ; deux publications simultanées sont sérialisées par l'année.
3. **Séances (D100, D102).** Une attribution, un jour, un créneau de début et de fin (un bloc
   de deux heures se pose d'un coup), dans la grille de la classe, sans passer sur une pause.
   Les heures réelles sont recopiées des créneaux. Salle facultative : vide = salle habituelle
   de la classe. Une séance placée à la main est verrouillée (contre la génération de M9c).
4. **Conflits (D106).** Bloquants : même classe, même enseignant, même salle non partageable
   au même moment, séance pendant une indisponibilité de l'enseignant (sur les dates de la
   version). Ils **n'empêchent pas de placer** **[AMÉLIORATION]** (on arrange à la main ; le
   conflit est rendu tout de suite, en clair) mais **empêchent de publier**, en Rust et en
   base. Alertes, sans blocage : heures placées ≠ heures du programme, salle d'un autre type
   que celui de la matière, plus d'élèves que de places.
5. **Indisponibilités (D103).** Déclarées par l'enseignant lui-même ou par la direction ;
   plusieurs jours d'un coup, dates facultatives, commentaire facultatif (il n'a pas à dire où
   il travaille). Déclarée après publication, la version ne change pas : les séances gênées
   sont signalées **[AMÉLIORATION]** (à régler par M9b ou une nouvelle version).
6. **Avis des enseignants (D106).** Sur une version en consultation ; l'enseignant y voit ses
   séances et celles de ses classes, jamais un brouillon. La direction répond : pris en compte
   ou non retenu. Un avis envoyé ne change plus.
7. **Reporté.** M9b : modifications de séance datées (annulation, remplacement, déplacement,
   changement de salle), emploi du temps d'une date (moins les jours sans cours), appel par le
   remplaçant, portail des parents et élèves, message `SeanceModifiee`, lien absence ↔ séance.
   M9c : génération automatique. Le conflit d'horaires d'un enseignant **entre deux écoles**
   (D106) demande le cloud : plus tard **[HYPOTHÈSE]**.

## D-050 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — emploi du temps au jour le jour (M9b, D105, D106)
1. **Changement d'une date (D105).** Une séance d'une version publiée est annulée, remplacée
   (par un autre enseignant, avec une activité facultative, ex. étude surveillée), déplacée
   (vers une autre date et d'autres créneaux de la grille de la classe, salle facultative) ou
   changée de salle, **pour une date précise** ; la version publiée ne bouge pas. Un changement
   par séance et par date ; motif exigé ; l'absence d'enseignant à l'origine peut être notée
   (elle doit être la sienne, ce jour-là). Retirer un changement rend la séance de la semaine
   type. Pas de changement un jour sans cours, ni vers un jour sans cours.
2. **Conflits du jour.** Un remplacement, un déplacement ou un changement de salle qui crée un
   conflit **ce jour-là** est refusé, le conflit dit en clair (classe, enseignant ou salle non
   partageable déjà pris ; pour un remplacement ou un déplacement : enseignant indisponible ou
   absent). La base le vérifie aussi, à la validation de la transaction (contrainte différée).
   Le calcul tient compte des autres changements du jour : un enseignant remplacé à 8 h est
   libre à 8 h **[AMÉLIORATION]**.
3. **Emploi du temps d'une date** = séances de la version qui vaut ce jour-là, moins les jours
   sans cours (et les jours de repos), avec les changements du jour, plus les séances déplacées
   vers ce jour. Chaque séance dit son état (prévue, annulée, remplacée, salle changée, partie
   ailleurs, venue d'ailleurs). Vue par classe, enseignant, salle, soi ou tout ; un enseignant
   voit ses séances (dont ses remplacements) et ses classes.
4. **Absences d'enseignant.** Les séances d'un enseignant absent ce jour-là (la demi-journée de
   l'absence), sans changement décidé, sont listées pour la direction (« à décider »). La
   demi-journée d'une séance : le matin si elle commence avant midi **[HYPOTHÈSE]**.
5. **Le remplaçant fait l'appel** de la classe ce jour-là (sans enseigner dans la classe), et
   l'enseignant de la classe le garde. Une évaluation reste à l'attribution (inchangé).
6. **Séances faites** par enseignant sur une période : prévues, annulées, remplacées,
   remplacements faits, faites (et minutes) ; un déplacement compte une fois, au nouveau
   moment. Un enseignant voit les siennes **[AMÉLIORATION]**.
7. **Portail.** Parents et élèves voient la semaine (lundi à dimanche) de la classe avec les
   changements et les jours sans cours (`portail.emploi_du_temps_consulter`).
8. **Message `SeanceModifiee`.** Un cours **annulé ou déplacé**, à venir, est dit aux familles
   des élèves de la classe (selon la règle de notification de l'école) ; un remplacement ou un
   changement de salle se lit au portail sans message **[HYPOTHÈSE]**. Le changement retiré, le
   message se retire.
9. **[ADAPTATION]** Pas de `seance_id` sur l'absence d'un élève (annoncé avec M9) : l'appel par
   cours porte l'attribution et la date, ce qui désigne la séance ; rien à recopier.
10. **Reste (M9c)** : la génération automatique de la semaine type.

## D-051 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — génération automatique de la semaine type (M9c, D106)
1. **Ce qui est généré.** Pour une version en préparation (brouillon ou en consultation), la
   direction lance la génération : les séances **non verrouillées** sont retirées, puis les heures
   du programme de chaque attribution sont placées dans les créneaux de cours de la grille de sa
   classe. Les séances **verrouillées** (posées ou fixées à la main) restent et comptent : leurs
   heures sont déduites et leurs moments sont pris. On peut donc fixer à la main ce qui importe
   (ex. l'EPS le jeudi), puis générer le reste, et regénérer autant qu'on veut.
2. **Contraintes respectées** : une classe, un enseignant, une salle non partageable (la salle
   de la classe) à un seul endroit à la fois ; les indisponibilités déclarées des enseignants
   (sur la période de la version) ; une séance par créneau, sans dépasser les heures du programme
   (une demi-heure restante dans des créneaux d'une heure n'est pas placée).
3. **Méthode [HYPOTHÈSE]** : gloutonne et déterministe (même entrée, même résultat), règle pure
   dans `domaine` : les enseignants les plus chargés d'abord ; une matière est **étalée** sur
   la semaine (le jour où elle a le moins de séances d'abord), puis les jours les moins chargés
   pour la classe, puis le plus tôt. Pas de recherche exhaustive : rapide sur un téléphone ou un
   petit serveur, résultat explicable. Une méthode plus fine pourra venir sans changer le service.
4. **Ce qui ne se place pas** est dit en clair, par attribution : « CM2 B — Mathématiques
   (Sylla Fanta) : 3 h sans créneau libre ». La version reste un brouillon : on corrige à la main
   (placer, déplacer, verrouiller), on regénère, puis on publie comme avant (D-049).
5. La génération change le numéro de la version : deux générations parties du même numéro, la
   seconde est refusée (`MODIFIEE_ENTRE_TEMPS`). Une version publiée ne se génère pas
   (`VERSION_FIGEE`).
6. **Reporté [HYPOTHÈSE]** : préférences fines (matières lourdes le matin, pas deux heures de
   suite, blocs de deux heures) ; elles se règlent aujourd'hui en verrouillant à la main.

## D-052 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-23) — phase 8 : plan, et F1 (ce qui restait ouvert)
**Plan de la phase 8 (finalisation du moteur).**
- **F1 — ce qui restait ouvert** (fait ici) : conflits école ↔ cloud, recherche des tuteurs,
  retrait d'un cycle, suppression d'un calendrier.
- **F2 — exploitation** : script d'installation d'un serveur d'école et du cloud (base, rôle et
  son droit de mode réplique, migrations, service), sauvegardes et restauration vérifiée,
  ménage des jetons expirés, tirage plus rapide d'un téléphone après remise à zéro.
- **F3 — vérification d'ensemble** : une grosse école simulée (milliers d'élèves, une année
  de notes, d'appels et de paiements) pour mesurer les lectures lourdes et poser les index
  qui manquent ; relecture de sécurité (droits recalculés, `ecole_id` jamais reçu) ; bilan.

**F1.**
1. **Conflits école ↔ cloud (D38).** Un conflit en attente se lit colonne par colonne (ici /
   reçue) et se tranche : **prendre la copie reçue** (recopiée telle quelle, même version,
   comme à la réception : les deux bouts ont la même ligne) ou **garder celle d'ici**. Un
   conflit d'unicité ne se force pas (il passe seul quand la place se libère). Une décision
   par conflit (verrou). Au cloud : commandes `serveur-cloud conflits [école]` et
   `trancher-conflit <id> recue|ici` (l'opérateur ; l'école reste la référence de ses
   lignes). À l'école : routes du bureau, `conflit.resoudre`.
   **[AMÉLIORATION]** Une copie plus récente de la ligne, envoyée ensuite par l'école, lève
   le conflit seule (jusqu'ici seulement pour les unicités) : la prochaine modification faite
   à l'école règle le conflit sans personne. Cela précise D-024 point 5 sans le contredire
   (la copie en retard reste refusée).
2. **Tuteurs.** La recherche ignore accents et majuscules (« aissatou » trouve « Aïssatou »)
   : clé calculée par la base (colonne générée, rien ne voyage).
3. **Retrait d'un cycle** (`ecole.situer`) : refusé tant qu'une année non clôturée
   l'organise (calendrier ou programme) ; repris, il est réactivé ; l'histoire des années
   clôturées reste.
4. **Suppression d'un calendrier** ouvert par erreur (`calendrier.gerer`, année ouverte,
   verrou optimiste) : avec ses périodes et ses pondérations ; refusée s'il porte des classes,
   des évaluations ou des bulletins. Un nouveau calendrier peut alors être ouvert pour le cycle.
   **[ADAPTATION technique]** L'unicité « un calendrier par cycle et par année » devient
   partielle (calendriers vivants) ; « pas de classe sans calendrier » passe d'une clé
   étrangère à un déclencheur, même règle et même message.

## D-053 · 2026-12-23 · VALIDÉE (porteur du projet, 2026-12-24) — phase 8, F2 : exploitation
1. **Machine du serveur** — révisée après la réponse du porteur (2026-12-23 : « C'est
   windows ») : le serveur de l'école est un **PC sous Windows 10 ou 11** (64 bits), avec
   PostgreSQL 16 (installateur officiel). Le cloud reste sous Linux.
   - `serveur-ecole.exe` se construit depuis Linux (`scripts/windows/construire.sh`, cible
     `x86_64-pc-windows-gnu`) ; il ne dépend que de bibliothèques livrées avec Windows.
     *(Révisé par D-117, point 13 : construit sous Windows.)*
   - Pas de service Windows : une **tâche planifiée** (au démarrage du PC, sans session ouverte,
     compte SYSTEM) lance `lancer.ps1`, qui relance le serveur s'il s'arrête (PostgreSQL pas
     encore prêt au démarrage, panne). Un vrai service Windows demanderait une dépendance de
     plus (crate `windows-service`) ou un outil tiers (NSSM) pour le même résultat.
   - Le serveur lit sa configuration dans un fichier (`--config`), son journal va dans un
     fichier (`JOURNAL_FICHIER`) : une tâche planifiée n'a ni environnement ni écran.
   - L'installateur ouvre le pare-feu sur le **réseau privé** seulement (le Wi-Fi de l'école doit
     être déclaré « privé » dans Windows) et coupe la mise en veille sur secteur
     **[HYPOTHÈSE]** (un PC en veille laisse les téléphones sans serveur).
   - **Les deux systèmes sont maintenus** (porteur du projet, 2026-12-24 : « Faut maintenir les
     deux ») : le serveur de l'école s'installe sous Windows (`scripts/windows/`) **ou** sous
     Linux (`scripts/installer.sh ecole`, Ubuntu 24.04 ou Debian 12) ; le cloud sous Linux.
     Tout changement d'exploitation (configuration, sauvegarde, restauration, démarrage) se fait
     des deux côtés, et les deux essais (`essai-exploitation.sh`, `essai-windows.sh`) sont dans
     `test.sh`.
2. **Installation** : à l'école, `scripts/windows/installer.ps1` (PowerShell administrateur) ;
   au cloud, `scripts/installer.sh cloud <binaire>`. Relançables sans rien écraser : rôle
   `pigment` au mot de passe tiré au hasard et son droit de mode réplique, base, configuration
   lisible par l'administrateur seul (`C:\ProgramData\Pigment\ecole.env`), démarrage
   automatique (migrations appliquées au démarrage) et sauvegardes planifiées.
3. **Droit vérifié au démarrage** : sans le droit de mode réplique, le serveur refuse de
   démarrer et dit la commande à lancer (`DROIT_REPLIQUE_MANQUANT`), au lieu d'échouer à la
   première synchronisation.
4. **Sauvegardes** : deux fois par jour **[HYPOTHÈSE]** (13 h 30, pause de midi ; 19 h, après
   les cours), `pg_dump` compressé, relu avant d'être gardé, les 30 plus récentes gardées
   (deux semaines) ; copie facultative sur une clé USB montée. Le cloud reste la sauvegarde hors
   de l'école (restauration D-025). **Restauration** dans une base neuve, jamais par-dessus
   celle en service ; elle est comptée table par table, puis on bascule.
5. **Ménage chaque heure** : jetons de liaison, codes de vérification et de liaison, sessions
   du portail expirés, tentatives de connexion de plus de 30 jours (cloud) ; sessions
   d'appareil expirées (école). Marqués, jamais effacés.
6. **Journal sans entrées dépassées** : un paquet (synchronisation, tirage d'un téléphone,
   restauration) ne lit plus que la dernière entrée de chaque ligne ; une ligne modifiée
   cinquante fois part une fois. La remise à zéro d'un téléphone et la première
   synchronisation d'une école deviennent proportionnelles au nombre de lignes, plus au nombre
   de modifications. Le contenu reçu est le même (l'état actuel de la ligne partait déjà).
7. **Essai de bout en bout** (`scripts/essai-exploitation.sh` et `scripts/windows/essai-windows.sh`,
   ce dernier avec PowerShell 7 sous Linux, dans la vérification complète) :
   installation dans un dossier vide, refus sans le droit, démarrage, sauvegarde et rotation,
   restauration comparée table par table, redémarrage sur la base restaurée.
8. **Refus de lecture en français** (demande du porteur, 2026-12-23 : « Le texte en
   français ») : un corps illisible, un champ manquant ou de mauvais type, un identifiant
   d'adresse ou un paramètre invalide, une route inconnue, une méthode non permise répondent
   `{code, message}` en français, comme tout refus du moteur, au lieu du texte anglais d'Axum.
   Codes : `CORPS_INVALIDE`, `CORPS_TROP_GRAND`, `ADRESSE_INVALIDE`, `PARAMETRES_INVALIDES`,
   `ROUTE_INCONNUE` (404), `METHODE_NON_PERMISE` (405). Module `synchro::extraction` ; aucune
   dépendance nouvelle. **[AMÉLIORATION]** l'en-tête `Content-Type` n'est plus exigé (un
   client mal réglé est servi au lieu d'être refusé).

## D-054 · 2026-12-24 · VALIDÉE (porteur du projet, 2026-12-24) — phase 8, F3 : grosse école, lenteurs, relecture de sécurité
1. **Taille simulée** **[HYPOTHÈSE]** : une grosse école de primaire, 3 000 élèves, 60 classes
   (6 niveaux × 10), 8 matières, un trimestre entier (2 évaluations par matière, appels de chaque
   jour ouvré, paiements). Construite par les vrais services (`crates/coeur/tests/grosse_ecole.rs`,
   ignoré par `cargo test`, lancé par `scripts/mesurer.sh` ; `PIGMENT_CLASSES`, `PIGMENT_ELEVES`
   pour une autre taille). 127 000 entrées de journal, 48 000 notes.
2. **Seuils** **[HYPOTHÈSE]** : environ trois fois ce qui est mesuré ici, pour un PC d'école plus
   lent : une lecture d'écran sous 300 ms à 1,5 s, la clôture d'un trimestre sous 20 s, la
   première synchronisation (journal entier) sous 15 s.
3. **Trois lenteurs trouvées et corrigées** (migration `20270108090000_performances.sql`) :
   - le numérotage du journal à la validation coûtait le carré des lignes écrites par la
     transaction : la clôture du trimestre (27 000 lignes) prenait **47 s → 5,8 s**. Chaque appel
     numérote maintenant sa propre ligne ; même verrou, même ordre ;
   - la chaîne d'inscriptions (fonction SQL) était estimée à 1 000 lignes : seuil d'absences
     **2,5 s → 0,15 s** (`ROWS 2`) ;
   - les impayés appelaient le calcul complet du compte pour chaque élève : un tri préalable en
     SQL ne garde que les élèves qui ont une échéance passée non couverte : **3,4 s → 0,45 s**,
     mêmes élèves.
4. **Faille corrigée (synchronisation)** : une école pouvait réécrire une fiche globale déjà
   connue du cloud — renommer l'élève d'une autre école, changer le mot de passe du compte d'un
   parent créé au portail. Désormais une école ne réécrit un élève que s'il a une inscription
   chez elle, un compte que s'il a une affectation chez elle (au cloud, ou dans le même lot :
   l'élève reçu par transfert arrive avec son inscription). Les fiches nouvelles passent. Refus
   tracé (motif « sens »).
5. **Relecture des routes** : bureau (la session est exigée avant de lire le corps, les droits
   sont recalculés par chaque service), portail (sans lien, même réponse qu'une inscription
   inconnue, D79 ; demandes et messages filtrés par leur auteur ou destinataire), synchronisation
   (liaison exigée, école de la liaison et non du paquet). Rien d'autre trouvé.

## D-055 · 2026-12-24 · VALIDÉE (porteur du projet, 2026-12-24) — relance de F3 avec d'autres tailles et d'autres attaques
1. **Autres tailles** : petite école (240 élèves, 12 classes) et très grande école (5 400 élèves,
   90 classes), en plus des 3 000 de D-054. La petite est loin de tous les seuils (clôture 0,4 s).
   La très grande a montré deux lenteurs qui croissaient plus vite que le nombre d'élèves.
2. **Lenteurs corrigées** :
   - **plans gardés** : un déclencheur PL/pgSQL, et le contrôle de clé étrangère de PostgreSQL,
     gardent leur plan pour la session ; fait quand la table des bulletins était vide, ce plan la
     parcourait pour chacune des 43 000 lignes de bulletin. Chaque déclencheur qui lit une table
     refait son plan à chaque appel (migration `20270109090100`, vérifié par le test de schéma) ;
     les opérations de masse (clôture de période et d'année, rattrapage des frais, réinscription)
     aussi, pour leur transaction (`base::operation_de_masse`). L'import, une classe à la fois,
     n'en a pas besoin (il ralentissait). Clôture à 5 400 élèves : **19,3 s → 10,6 s**,
     désormais proportionnelle au nombre d'élèves ;
   - **index des frais d'un élève** (frais annulés compris, que l'index partiel des frais actifs
     ne couvre pas) : impayés à 5 400 élèves **1,3 s → 0,7 s**.
3. **Faille corrigée (synchronisation)** : le contrôle de D-054 (point 4) croyait le lien envoyé
   par l'école. Une école pouvait glisser dans son paquet une **affectation fabriquée** (vers le
   compte d'un parent) ou une **inscription fabriquée** (de l'élève d'une autre école), puis
   réécrire la fiche. Désormais :
   - le cloud note quelle école fait naître chaque fiche d'élève et de compte (`origine_fiche`,
     table locale du cloud) ; c'est un fait que l'école ne peut pas fabriquer ;
   - une affectation (créée, ou passée à un autre compte) n'est acceptée que vers un compte
     **connu** de l'école : né chez elle, déjà affecté chez elle, ou rattaché chez elle comme
     parent (confirmé) ;
   - un élève n'est réécrit que s'il est inscrit chez elle **et** lui est connu : né chez elle,
     inscrit dans aucune autre école, ou arrivé chez elle par un exeat ou une admission dont
     l'origine est bien une inscription de cet élève ;
   - une fiche reçue sans changement (élève repris par transfert) est ignorée avant ce contrôle.
   L'inscription fabriquée elle-même est reçue, mais elle ne donne aucun droit sur la fiche.
4. **[HYPOTHÈSE] à valider** : une école où un parent est rattaché (confirmé) peut l'affecter
   (le service le permet : un parent qui devient secrétaire), puis gérer ce compte. C'est
   gardé, pour ne pas être trop strict ; l'autre choix serait de laisser au seul cloud le mot de
   passe d'un compte de portail.

## D-056 · 2026-12-24 · VALIDÉE (porteur du projet, 2026-12-24) — phase 9 : une interface épurée, décrite par le moteur
Demande du porteur du projet : « une UX très épurée, moins difficile ».
1. **Dix principes** (`docs/ECRANS.md` § 1) **[AMÉLIORATION]** : on ouvre sur « Aujourd'hui » ;
   menu court ; un écran = une tâche ; une seule recherche (l'élève) ; tout pré-rempli ; aucun
   code technique visible ; refus en une phrase ; confirmer seulement l'irréversible ; saisie en
   liste au clavier ; montants en GNF entiers.
2. **Les 257 routes du bureau rangées en 9 espaces et 50 écrans** (Aujourd'hui, Élèves, Appel,
   Notes, Argent, Conduite, Emploi du temps, Messages, Réglages). Le catalogue est dans le moteur
   (`synchro::ecrans`), pas dans l'application ; un test vérifie que chaque route sert un écran
   et que chaque écran a son contrat écrit.
3. **Le menu vient du moteur** (`/bureau/ecrans`) : un écran est montré si la personne a au moins
   une de ses permissions ; un écran interdit n'apparaît pas. Un enseignant voit 13 écrans, un
   comptable 9, le directeur les 50. La vérification qui compte reste celle de chaque service.
4. **L'application parle au serveur de l'école sur le réseau local** (§ 2) : poste inscrit,
   session, une seule forme d'appel, refus en français, verrou par version. Elle ne contient
   aucune règle (CLAUDE.md, D-008).
5. **Suite** : P9b, la lecture « Aujourd'hui » et un assistant de rentrée ; P9c, le détail des
   écrans les plus fréquents (appel, notes, encaisser, fiche de l'élève), puis des maquettes.

## D-057 · 2026-12-24 · VALIDÉE (porteur du projet, 2026-12-24) — phase 9, P9b : ce que chaque composant montre, « Aujourd'hui » et l'assistant de rentrée
Question du porteur du projet : « est-ce que les informations sur chacune des composants des
cards, et autres sont pensées ». Réponse : oui désormais, dans `docs/ECRANS.md` § 4.
1. **Sept composants communs** décrits champ par champ, dans l'ordre, avec leurs états vide,
   erreur et hors ligne : carte de tâche, ligne d'élève, en-tête de fiche, liste à saisir,
   montant, message de refus, étape d'assistant **[AMÉLIORATION]**. Le moteur rédige les phrases
   et les montants (`900 000 GNF`) ; l'application ne calcule rien.
2. **« Aujourd'hui » vient du moteur** (`/bureau/aujourdhui`, `coeur::accueil::aujourdhui`) :
   12 cartes possibles (appel, notes, période à clôturer, caisse, arrêtés, impayés, demandes
   des parents, incidents, synchronisation, messages, préparation de l'année, classes sans
   appel). **Une carte n'existe que s'il y a quelque chose à faire et que la personne a le
   droit de le faire** ; les importantes d'abord ; chaque carte ouvre un écran de son menu
   (testé). Les classes sans appel restent une information pour la direction (D-030), une
   tâche pour l'enseignant (ses classes seulement) **[HYPOTHÈSE]**.
3. **Assistant de rentrée** (`/bureau/rentree`, écran `aujourdhui.rentree` « Préparer
   l'année ») : 14 étapes dans l'ordre (école située, cycles, année, périodes, classes,
   programme, enseignants, attributions, frais, modes de paiement, élèves inscrits, placés,
   appareils, année démarrée), **cochées d'après ce qui existe**, un seul bouton
   « Continuer ». Il ne fait rien lui-même et ne bloque rien (pas de rigidité) **[AMÉLIORATION]**.
   Rangé dans l'espace Aujourd'hui (Réglages garde ses 11 écrans) : 51 écrans.
4. **Ce que P9b ne fait pas** : aucun écran n'est dessiné ; les contrats détaillés des écrans
   fréquents viennent en P9c.

## D-058 · 2026-12-24 · VALIDÉE (porteur du projet, 2026-12-24) — phase 9, P9c : les quatre écrans de tous les jours
1. **Contrats et maquettes en texte** (`docs/ECRANS.md` § 5) de Faire l'appel, Saisir des
   notes, Encaisser et la fiche de l'élève : entrée, lecture, ce qui est montré et où, clavier,
   refus courants **[AMÉLIORATION]**.
2. **Trois lectures d'écran** (`coeur::vues`), chacune donnant tout ce que l'écran montre :
   - `/bureau/feuille_d_appel` : la classe entière, **présents par défaut**, le moment à faire
     déjà choisi, l'appel fait (« Fait par … à 08:12 »), exclus grisés, une phrase de résumé ;
     mêmes droits que `appel_du_jour` ;
   - `/bureau/mes_cours` : les cours de l'enseignant avec « appel à faire » et « notes à
     saisir » : son point d'entrée vers l'appel et les notes (il ne pouvait pas lister ses
     classes) ;
   - `/bureau/fiche_eleve` : l'en-tête de la fiche (§ 4.3), pastilles selon les permissions,
     contact principal, `peut_modifier`.
3. **Trouver un élève est ouvert à qui doit le trouver** : `eleve.gerer`, `repartition.gerer`,
   `paiement.encaisser`, `impaye.consulter`, `absence.justifier`, `discipline.consulter`,
   `transfert.gerer` (`CHERCHEURS`). **[ADAPTATION] de la règle validée le 2026-12-20**
   (« listes nominatives lues avec `eleve.gerer` ou `repartition.gerer` ») : sans cela, le
   comptable ne pouvait pas trouver l'élève à encaisser (E-099). La recherche ne rend que
   l'identité, la classe et l'inscription ; les listes de classe gardent la règle de 2026-12-20,
   et la fiche montre à chacun ce que ses permissions permettent (le comptable voit l'argent,
   pas les absences) **[HYPOTHÈSE]**. Le contact principal (nom, lien, téléphone) est montré à
   tous ceux qui ouvrent la fiche, pour pouvoir appeler la famille **[HYPOTHÈSE]**.
4. Une date se montre `12/10/2026`, comme dans les phrases du moteur (§ 4 corrigé).
5. **Après P9c, la phase 9 est terminée** : l'application peut être branchée sur ce document.

## D-059 · 2026-12-24 · VALIDÉE (le porteur du projet, design compris) — l'application du bureau : Tauri 2 et Svelte 5
Les neuf phases faites, l'application du bureau commence (phase 10). D-035 laissait le bureau à
trancher (Tauri recommandé) ; les téléphones restent en Flutter.
1. **Options comparées.**
   - **Tauri 2 + Svelte 5 (retenu)** : coquille en Rust comme le moteur, écrans en HTML et
     TypeScript ; installateur Windows petit (quelques Mo, il utilise le navigateur intégré de
     Windows, WebView2) ; les écrans s'essaient ici dans un vrai navigateur, contre un vrai
     serveur, avec des captures. Inconvénient : WebView2 doit être présent sous Windows (il
     l'est sur Windows 10 et 11 à jour ; l'installateur sait l'ajouter).
   - Flutter pour le bureau aussi : un seul outil avec les téléphones (D-035). Mais l'exécutable
     Windows se fabrique sur Windows, et les écrans ne s'essaient pas ici aussi facilement.
   - Electron : simple, mais un installateur de plus de 80 Mo et beaucoup de mémoire sur les
     petits postes.
   - React au lieu de Svelte : plus répandu, mais plus de code pour chaque écran ; Svelte reste
     lisible pour quelqu'un qui reprend le projet.
2. **Aucune règle métier dans l'application** (CLAUDE.md, D-008) : elle montre ce que rend le
   moteur (cartes, phrases, montants déjà rédigés, menu d'après les droits, D-056 à D-058) et
   ses refus tels quels. Elle ne calcule rien ; elle met seulement en page (date en toutes
   lettres en tête d'« Aujourd'hui » **[ADAPTATION]** de D-058 point 4, nombres groupés).
3. **La coquille Rust garde les secrets** : la clé du poste sur le disque du poste (jamais
   montrée), le jeton de session en mémoire ; l'écran ne joint que `POST /bureau/...` de son
   serveur (chemin vérifié). Premier lancement : adresse du serveur et clé du poste
   (`serveur-ecole inscrire-poste`), une seule fois.
4. **Dépendances** (justifiées ici, CLAUDE.md) : `tauri` 2, `tauri-build`, `reqwest` (TLS en
   Rust, sans OpenSSL), `serde`, `serde_json`, `time`, `tokio` pour la coquille ; `svelte` 5,
   `vite`, `typescript`, `svelte-check`, `@tauri-apps/api` et `@tauri-apps/cli` pour les écrans
   (versions figées dans `bureau/package.json`). La coquille est hors de l'espace de travail du
   moteur : `cargo test` du moteur ne demande pas les bibliothèques graphiques.
5. **Essai de bout en bout** (`scripts/essai-bureau.sh`, dans `scripts/test.sh`) : école neuve,
   poste inscrit, vrai serveur, interface construite, parcours dans Chromium (relier le poste,
   refus en français, connexion, « Aujourd'hui », menu, déconnexion) ; il prend aussi les
   captures envoyées au porteur du projet. La coquille Tauri est compilée et vérifiée (clippy,
   test) quand les bibliothèques graphiques sont installées.
6. **Charte** (remplacée par D-104 ; demande du porteur du projet, 2026-12-24) : bleu académique `#14306b` et bleu
   éducatif `#2563eb`, dégradé bleu sur les en-têtes de formulaire, le menu, le bandeau
   d'accueil et l'action principale ; icônes `@lucide/svelte` (licence ISC, SVG intégrés,
   marche sans Internet) sur le menu, les cartes et les champs. Règles dans le skill
   `/design-ecran`. Les teintes exactes sont **[HYPOTHÈSE]** tant que le porteur n'a pas donné
   ses codes couleur.
7. **Windows** : l'installateur (`.exe` NSIS) est fabriqué par GitHub Actions sur une machine
   Windows (`.github/workflows/bureau-windows.yml`, à chaque changement de `bureau/`) et
   déposé en artefact ; reste un essai sur un vrai poste de l'école (clavier, imprimante, réseau).

## D-060 · 2026-12-24 · VALIDÉE (le porteur du projet) — « Faire l'appel » dans le bureau (B2)
Premier écran de tous les jours (ECRANS.md § 5.1). Ce que l'écran a dû demander au moteur,
pour ne rien décider lui-même (skill `/design-ecran`) :
1. **`/bureau/classes_a_appeler`** (`coeur::vues::classes_a_appeler`) : l'entrée de l'écran.
   La direction et la vie scolaire (`absence.saisir`) voient toutes les classes de l'année qui
   ont des élèves ce jour-là ; l'enseignant (`absence.saisir_siennes`) les siennes. En mode par
   cours (D-030), une ligne par cours. Celles dont un moment ouvert n'a pas encore d'appel en
   tête, « Appel à faire », les autres « À jour », et un résumé (« 12 classes à appeler sur
   60. »). Une seule ligne : la feuille s'ouvre directement. **[HYPOTHÈSE]** en mode par cours,
   « à faire » se juge à la classe (un appel du moment par n'importe quel cours suffit) — la
   même règle que la carte « Classes sans appel » (D-057).
2. **`envoi`** dans la feuille d'appel (D-058) : la classe, le moment, le cours et, en mode
   journée, le premier appel ou celui de fin de journée (D59) — l'écran le renvoie tel quel avec
   les manquants. En mode par cours sans cours choisi, pas d'envoi : « choisissez le cours ».
3. **`heure_depart` et `commentaire`** sur chaque ligne : réenregistrer un appel retire ce qui
   n'est pas renvoyé (T4) ; un départ déjà signalé repart donc tel quel, et la ligne « Parti à
   10:30 » ne se touche pas, comme « Exclu ce jour » (D122).
4. **L'écran** : tout le monde présent par défaut ; un toucher par élève (Présent, Absent,
   Retard) ; un retard demande ses minutes (5, 10, 15, 30 ; 5 d'abord **[HYPOTHÈSE]**) ; le
   bouton dit « Tout le monde est là », « Enregistrer l'appel » ou, pour un moment déjà fait,
   « Corriger l'appel » ; après l'envoi, la feuille se relit et passe au moment suivant ; les
   refus d'une ligne (élève exclu…) s'affichent sous son nom.
5. **Essai** : `scripts/essai-bureau.sh` bâtit la petite école des tests du moteur
   (`tests/ecole_d_essai.rs`, ignoré hors de l'essai) et fait un vrai appel dans le navigateur ;
   un jour sans classe, le parcours vérifie la phrase de fermeture.

## D-061 · 2026-12-24 · VALIDÉE (le porteur du projet) — « Saisir des notes » dans le bureau (B3)
Suite de D-059 et D-060 ; écran `notes.saisir` (ECRANS.md § 5.2). Aucune règle dans l'écran :
le moteur juge chaque note (D45, D53, D54) et donne tout le texte.
1. **Entrée** : `/bureau/cours_a_noter` — avec `evaluation.gerer_toutes`, tous les cours de
   l'année de travail ; avec `evaluation.gerer_siennes`, ceux dont la personne est l'enseignant
   actuel (mêmes droits que la saisie, D30). Par cours : « 2 évaluations attendent leurs
   notes » ou « À jour ». **[HYPOTHÈSE]** une évaluation « attend » quand sa date est passée,
   sa période ouverte et qu'un élève inscrit ce jour-là n'a pas encore de note.
2. **Le cours** : `/bureau/notes_du_cours` — ses évaluations (la plus récente en haut,
   « 18 notes sur 32 », fermée si la période est clôturée) et la ligne de création toute
   prête : les types qui ont un poids dans le calendrier (Devoir en premier), la base de
   notation (« 20 »), et une date acceptable. **[AMÉLIORATION]** pendant les vacances, la date
   proposée est le dernier jour de la dernière période ouverte (sinon le premier jour de la
   suivante), au lieu d'aujourd'hui qui serait refusé. Sans calendrier ni type pondéré : une
   phrase dit quoi régler, sans formulaire.
3. **La feuille** : `/bureau/feuille_de_notes` — titre, « Devoir du 20/12/2026 · sur 20 »,
   « 3 notes sur 3 », nom affiché, note en texte (« 14,5 »), et par ligne si « absent
   justifié » (D53) et « dispensé » (D54) sont permis ; lecture seule si la période est
   clôturée.
4. **Clavier** : on tape la note, Entrée descend ; `a` = absent, `j` = justifié, `d` = dispensé
   (seulement là où c'est permis) ; des boutons « Abs », « Just. », « Disp. » pour la souris.
   « Enregistrer (n) » n'envoie que les lignes changées ; une ligne refusée garde ce qui a été
   tapé, en rouge avec la phrase du moteur ; les autres sont enregistrées.
5. **Essai** : le parcours crée une évaluation, tape trois notes au clavier (dont un absent),
   les relit, puis une note de 25 est refusée sur sa ligne.
6. **Type et période visibles** (remarque du porteur du projet, à la validation) : la liste du
   cours est regroupée par période, le type en étiquette (« Devoir du 20/12/2026 ») ; la feuille
   porte les étiquettes type, période, date, « sur 20 » ; la création commence par la
   **période** (les périodes du calendrier, clôturées grisées), qui propose sa date et borne le
   champ date (`du`, `au` donnés par le moteur), avec « 1er trimestre : du 01/10/2026 au
   20/12/2026 » dessous.

## D-062 · 2026-12-24 · VALIDÉE (le porteur du projet) — « Encaisser » dans le bureau (B4)
Suite de D-059 à D-061 ; écran `argent.encaisser` (ECRANS.md § 5.3). Les règles restent celles
des finances (D63, D66, D143, D161) ; trois lectures les montrent toutes prêtes
(`crates/coeur/src/vues/caisse.rs`), réservées à `paiement.encaisser`.
1. **Chercher** : `/bureau/caisse/chercher` — la recherche des élèves (D-058) : nom affiché,
   « CM2 A · 2026-2027 », matricule ; la dernière inscription (les arriérés restent payables,
   D143).
2. **Le compte** : `/bureau/caisse/encaissement {inscriptions, montant?}` — par élève les frais
   actifs (libellé, dû après réductions, versé, reste, « Réglé » / « En retard » / « À payer »),
   « Reste à payer : 600 000 GNF », « dont 200 000 GNF en retard » ; les modes acceptés
   (Espèces d'abord), le payeur proposé (contact principal, sinon un tuteur). Plusieurs élèves
   sur le même reçu (D66), d'une même année : sinon « encaisser les arriérés à part ».
3. **Le montant** : avec `montant`, la répartition du moteur (les échéances les plus anciennes
   d'abord), le bouton « Encaisser 100 000 GNF » et l'`envoi` à rendre tel quel à
   `finances/encaisser` ; au-delà du reste, « Il ne reste que 600 000 GNF à payer. » et pas
   d'envoi (pas d'avance, D161). **[ADAPTATION]** la répartition ne se modifie pas encore ligne
   par ligne à l'écran (ECRANS.md le prévoyait) : le moteur la propose, la caisse la suit.
4. **Le reçu** : `/bureau/caisse/recu {paiement, imprimer?}` — numéro, date, lignes (élève ·
   classe, frais, montant), total, en lettres, mode (· réf.), payé par, encaissé par ; imprimer
   compte l'impression (la deuxième porte « DUPLICATA », D66), puis la fenêtre d'impression
   n'imprime que le reçu.
5. **Essai** : le parcours cherche « ba », ouvre le compte, une avance est refusée (bouton
   fermé), la tenue seule est cochée et réglée en entier, le reçu s'affiche et s'imprime.
6. **Choisir les frais** (remarque du porteur du projet, à la validation : il y a plusieurs
   types de frais) : chaque frais à régler a sa case, cochée par défaut ; `encaissement {frais}`
   et `finances::caisse::repartition_parmi` ne répartissent que sur les frais cochés ; « Tout
   régler : 50 000 GNF » remplit le montant avec le reste des frais cochés ; au-delà, « Il ne
   reste que 50 000 GNF à payer sur les frais cochés. » ; rien de coché : « Cocher au moins un
   frais à régler. ». Les frais décochés restent visibles, barrés.

## D-063 · 2026-12-24 · VALIDÉE (le porteur du projet) — « Fiche de l'élève » dans le bureau (B5)
Suite de D-059 à D-062 ; écrans `eleves.trouver` et `eleves.fiche` (ECRANS.md § 5.4), un seul
écran : la case, puis la fiche. Ouverts à qui peut chercher un élève (`CHERCHEURS`).
1. **Trouver** : `/bureau/trouver_eleves {texte}` — nom affiché, « CM2 A · 2026-2027 »,
   matricule ; l'identifiant de l'élève sert à ouvrir la fiche, jamais montré.
2. **La fiche** (`/bureau/fiche_eleve`, P9c, complétée) : identité (« fille, 11 ans »,
   matricule, classe et année, situation), ce qui demande attention (reste à payer, absences
   non justifiées, incidents : chacun selon la permission, absent à zéro), puis
   **[AMÉLIORATION]** : `naissance` (« née le 02/03/2015 à Conakry »), `parents` (« Père : … ·
   Mère : … »), `tuteurs` (tous, le contact principal en premier, lien en toutes lettres,
   téléphone lisible « 622 00 00 00 », accès au portail) et `parcours` (ses années dans l'école,
   la plus récente en haut : classe, « Inscrite », « Redouble », « Transféré le … »).
3. Une pastille ouvre son écran s'il est dans le menu de la personne (D-056) ; « Encaisser pour
   cet élève » ouvre la caisse sur son compte (si la personne encaisse).
4. **[ADAPTATION]** lecture seule : modifier l'identité et gérer les tuteurs (routes déjà
   prêtes) viendront avec un écran à eux ; les onglets Notes / Argent / Conduite de la maquette
   attendent leurs écrans.

## D-064 · 2026-12-24 · VALIDÉE (le porteur du projet) — « Liste des élèves » dans le bureau (B6)
Remarque du porteur du projet à la validation de D-063 : il manquait la liste des élèves, ses
cartes de filtre et les composants d'une liste. L'écran `eleves.trouver` devient « Liste des
élèves » ; un clic sur une ligne ouvre la fiche (D-063), « Retour à la liste » garde les filtres.
1. **Lecture** `/bureau/liste_eleves {texte?, groupe?, classe?, page?}` (`vues/liste.rs`),
   ouverte à qui peut chercher un élève : l'année de travail, toute prête.
2. **Cartes de filtre** : Inscrits, Filles, Garçons (« 52 % des inscrits »), Sans classe (« à
   placer » / « tous placés »), En retard de paiement (seulement à qui voit l'argent), Partis
   (transferts, départs). Elles comptent dans la classe et la recherche choisies ; un clic filtre
   la liste, la carte active est en dégradé bleu (bord bleu et fond très clair depuis D-104).
3. **Outils** : recherche sans accents ni majuscules (nom, ou matricule exact), filtre par classe
   (« CM2 A · 32 », classes rangées par cycle et niveau), « Effacer les filtres ».
4. **Lignes** : nom affiché, matricule, classe, « F · 11 ans », contact principal et téléphone,
   état en pastille (« Paiement en retard », « Sans classe », « Redouble », « Transférée le … »).
   25 par page, « 1 à 25 sur 120 élèves », pages précédente et suivante.
5. **États** : liste vide (« Aucun élève ne correspond à ces filtres. » avec « Effacer les
   filtres », ou « Aucun élève inscrit cette année. »), chargement (la liste pâlit).
6. **En retard de paiement** : le tri des impayés (D-054), puis le compte exact des seuls
   candidats sur une connexion ; 251 ms pour 3 000 élèves (grosse école simulée).
**[AMÉLIORATION]** l'écran de référence n'a pas de liste à cartes de filtre.

## D-065 · 2026-12-24 · VALIDÉE (porteur du projet) — « Inscrire un élève » dans le bureau (B7)
Écran `eleves.inscrire` : l'élève, son niveau, son tuteur, en une fois (`scolarite/guichet.rs`).
**L'inscription et la répartition restent deux étapes (D96, D97, D-018)** : on inscrit à un
niveau (et une série), la classe se choisit ensuite à la répartition (`repartition.gerer`).
Les règles restent celles de l'inscription (D20, D25, D63, D85, D86, D96, D146).
1. **Le formulaire** `/bureau/inscription/formulaire` (`eleve.gerer`) : les niveaux des cycles de
   l'école (groupés par cycle) avec « 32 inscrits · 2 classes » cette année, leurs séries, les
   liens (« Mère » d'abord), la date d'entrée proposée (aujourd'hui ramené dans l'année), un
   message quand l'école ne peut pas encore inscrire. **Pas de choix de classe.**
2. **Déjà connu ?** `/bureau/inscription/semblables {nom, prenom}` : les élèves de l'école au
   nom proche et au prénom ressemblant, « née le … · classe · année · matricule » ; « Réinscrire »
   reprend la fiche et le matricule (D85), « Déjà inscrite cette année » sinon.
   **[AMÉLIORATION]** : signalé avant d'enregistrer, pas seulement après (D-021).
3. **Une seule opération** `/bureau/inscription/inscrire` : inscrire au niveau, retrouver ou
   créer le tuteur (même nom **et** même téléphone : fiche reprise, comme l'import D-027), le
   rattacher comme contact principal s'il n'y en a pas ; une transaction. Matricule et frais dès
   l'inscription (D97). L'année est celle de travail, jamais dans la demande.
4. **Le compte rendu** : « SOW Mamadou est inscrit. », matricule, niveau, contact, « La classe se
   choisit à la répartition », frais à payer, avertissements ; puis « Répartir dans les classes »
   (si permis), « Encaisser » ou « Inscrire un autre élève ».
5. **Indulgence** : seuls nom, prénom, sexe et niveau sont exigés (et la série si le niveau en a) ;
   date et lieu de naissance, tuteur, téléphone peuvent attendre.
**[ADAPTATION]** les noms du père et de la mère (D20) ne sont pas au formulaire : la fiche les
reçoit plus tard ; le tuteur suffit pour joindre la famille.
Correction du 2026-12-24 (E-103) : la première version plaçait en classe à l'inscription,
contre D96 ; signalé par le porteur du projet.

## D-066 · 2026-12-25 · VALIDÉE (porteur du projet) — « Répartir dans les classes » dans le bureau (B8)
Écran `eleves.classes` (`vues/repartir.rs`), `repartition.gerer`. Règles préalables retrouvées
(`/regles-prealables`) : D96 et D97 (deux étapes ; individuelle ou massive ; proposition
ajustée puis confirmée ; salle trop petite signalée, jamais refusée ; refaisable tant qu'il n'y
a ni note ni absence), D87/D88 (homonymes à la répartition), D146 (sans contact principal, pas
proposé), D-019 (critères par priorité, alphabétique en dernier, effectif maximum, rien d'écrit
avant de confirmer), D-018.
1. **Le tableau** `/bureau/repartir/tableau` : « 4 élèves attendent une classe. » ; niveau par
   niveau (et série) « 4 à placer » ou « tous placés », les élèves sans contact principal à
   compléter d'abord, les classes (« 32 élèves · 16 F, 16 G », « Salle de 40 places »).
2. **Comment répartir** : les dix critères de D-019 en pastilles, cochées par ordre
   d'importance (numérotées) ; cocher un critère décoche son contraire ; « Filles et garçons
   équilibrés » coché d'office (repris de la référence) ; effectif maximum facultatif.
3. **L'aperçu** `/bureau/repartir/apercu` : le moteur propose ; chaque élève a sa classe dans
   une liste (« Sans classe pour l'instant » possible) ; un changement à la main est redécrit
   par le moteur (« Après : 5 élèves · 4 F, 1 G », « Aujourd'hui : 3 élèves », « +2 », salle
   dépassée). Rien n'est écrit.
4. **Confirmer** `/bureau/repartir/confirmer` : succès partiel ; « 4 élèves placés. »,
   « CM2 A : 2 élèves de plus », chaque refus avec le nom de l'élève, avertissements.
**[ADAPTATION]** les choix « ensemble » et « jamais ensemble » (D-019, déjà au moteur) ne sont
pas encore à l'écran ; un choix imposé se fait en changeant la classe de l'élève dans la liste.
Le changement de classe après des notes (D21) et le retrait d'une classe restent à venir (fiche
de l'élève).

## D-067 · 2026-12-25 · VALIDÉE (porteur du projet) — « Ma caisse » dans le bureau (B9)
Écran `argent.caisse` (`vues/ma_caisse.rs`). Règles préalables retrouvées (`/regles-prealables`) :
D66 (un reçu n'est jamais modifié ni effacé ; l'annulation est motivée et reste lisible ; un
duplicata à la réimpression), D69 et D150 (un arrêté par personne et par jour, écart enregistré
et commenté, validé par `caisse.valider`, figé ensuite), D143 (annulation permise sur une année
close), D-032 point 5 (au bureau seulement), D-062 (montants écrits « 50 000 GNF »).
1. **Les cartes** : espèces attendues (« dont 10 000 GNF rendus » s'il y a lieu), autres modes
   (lesquels), reçus (« dont 1 d'un jour précédent », « et 1 annulé »), arrêté du soir (« À
   faire », « Remis », « Validé », « à refaire : la caisse a changé »).
2. **Les reçus du jour** de la personne connectée, et ceux d'un jour précédent pas encore
   arrêtés : heure (ou date), élèves, numéro, mode, payeur, montant ; voir le reçu (imprimer =
   duplicata) ; « Annuler » avec un motif obligatoire, le reçu reste barré et lisible. Annuler
   n'est proposé que si c'est permis (le sien pas encore arrêté, ou `paiement.annuler`).
3. **L'arrêté du soir** (`caisse.arreter`) : « Compter les espèces : 150 000 GNF attendus » ;
   espèces comptées et commentaire (exigé par le moteur s'il y a un écart) ; le message
   « Manque de 5 000 GNF. » ou « La caisse tombe juste. » ; refaisable tant qu'il n'est pas
   validé ; validé, il est figé.
4. **[AMÉLIORATION]** un encaissement ou une annulation après l'arrêté remis est signalé tout de
   suite (« recompter, puis le refaire »), au lieu d'attendre le refus à la validation.
5. Les messages d'arrêté écrivent les montants comme partout (« 5 000 GNF ») ; l'ancien message
   du domaine (« 5000 GNF ») reste celui de l'API.

## D-068 · 2026-12-25 · VALIDÉE (porteur du projet) — « Arrêtés à valider » dans le bureau (B10)
Écran `argent.arretes` (`vues/arretes.rs`, `caisse.valider`). Règles préalables retrouvées
(`/regles-prealables`) : D69 et D150 (arrêté par personne et par jour, écart commenté, validé
par un responsable puis figé), `ARRETE_A_REFAIRE` (la caisse a changé depuis l'arrêté), D-067.
1. **Les cartes** : à valider, avec un écart, à refaire, espèces remises (total compté).
2. **Une carte par arrêté remis** : caissier, jour, nombre de reçus (dont retardataires),
   espèces attendues et comptées, autres modes, l'écart écrit (« Manque de 5 000 GNF. ») et le
   commentaire du caissier. « Valider l'arrêté » le fige.
3. **[AMÉLIORATION]** un arrêté dont la caisse a changé est signalé « à refaire » et son bouton
   est inactif : le responsable sait qui doit recompter, au lieu d'un refus après le clic.
4. **Déjà validés** : les dix derniers, « Validé le 25/12/2026 par … », pour mémoire.
5. Après une validation : « Arrêté de Mamadou Bah du vendredi 25/12/2026 validé. »

## D-069 · 2026-12-25 · VALIDÉE (porteur du projet) — « Impayés » dans le bureau (B11)
Écran `argent.impayes` (`vues/impayes.rs`, `impaye.consulter`). Règles préalables retrouvées
(`/regles-prealables`, fiche écrite avant le code) : D68 (conséquences choisies par l'école,
jamais d'effet sur les notes, exclusion jamais automatique, dérogation par élève), D143 et
D-033 (la dette d'une année passée bloque la réinscription et se paie après sa fin), D-032
point 1 (sans règle, rien n'est bloqué), dérogations de F4 (motif obligatoire, date de fin
facultative, une nouvelle remplace l'active), D71 (permissions), D-064 (cartes de filtre,
recherche, classe, pages, états vides), D-034 (messages aux tuteurs).
1. **Tous les élèves en retard sont montrés**, chacun avec ce qui s'applique en pastille
   (« Bulletin retenu », « Réinscription bloquée », « Exclusion à examiner », « Alerte »).
   **[ADAPTATION]** de F4 (`impayes` ne listait que les élèves sous une règle, vide sans
   règle) : l'écran reste cohérent avec la carte « En retard » de la liste des élèves (D-064).
   Le sens de F4 est gardé par la carte « Sous une règle » ; la carte « Impayés » d'Aujourd'hui
   ne change pas. Sans règle, un bandeau dit « rien n'est bloqué » et renvoie aux Réglages.
2. **Cartes de filtre** : en retard (avec le total), sous une règle, bulletin retenu,
   réinscription bloquée, avec dérogation ; recherche, classe, 25 par page, états vides.
3. **Chaque ligne** : élève, classe, matricule, contact principal ; « 200 000 GNF en retard »,
   « depuis le 31/10/2026 · 55 jours », « reste 650 000 GNF sur l'année » ; dérogations actives
   (« Bulletin remis malgré l'impayé, jusqu'au … (qui) : motif », « Retirer »).
4. **Agir sur la ligne** : « Encaisser » (la caisse s'ouvre sur l'élève), « Fiche », « Écrire
   au tuteur » (texte proposé par le moteur, modifiable ; boîte de réception et canaux allumés
   de l'école), « Accorder une dérogation » (seulement aux règles fixées ; motif exigé, date de
   fin facultative). Chaque bouton n'apparaît qu'avec sa permission.
5. **[AMÉLIORATION] Arriérés** : le choix de l'année montre les années passées
   (« 2025-2026 · arriérés ») ; leur dette s'encaisse (D-033) et le message part par
   l'inscription de l'année en cours.
6. **[HYPOTHÈSE]** le message au tuteur part aussi par les canaux externes allumés par l'école
   (SMS, WhatsApp) : un retard de paiement vaut d'être su ; l'école peut éteindre ses canaux.

## D-070 · 2026-12-25 · VALIDÉE (porteur du projet) — « Frais d'un élève » dans le bureau (B12)
Écran `argent.frais_eleve` (`vues/frais_eleve.rs`, `frais.gerer` ou `reduction.accorder`).
Règles préalables retrouvées (`/regles-prealables`, fiche écrite avant le code) : D61 (tarif
le plus précis, montant figé), D62 (échéancier copié du tarif, ajustable par élève), D63
(frais sur toute la chaîne de l'année ; annulation refusée s'il est payé), D64 (réductions
facultatives, motivées, réparties sur les échéances non payées ; fratrie proposée, jamais
automatique), D142 (réduction ≤ restant), D-032 points 1 à 3 (rien d'imposé ; sans échéancier,
dû en fin d'année ; rattrapage des frais manquants), F2 (un frais obligatoire annulé n'est
pas recréé), D71.
1. **Ouvrir** : chercher l'élève (nom sans accents ou matricule), ou venir de sa fiche
   (« Frais de l'élève ») ou des impayés (« Frais »).
2. **Quatre cartes** : dû, réductions, versé, reste à payer (« dont 180 000 GNF en retard »).
3. **Une carte par frais** : libellé et montant, versé et reste, réductions (« Fratrie 10 % :
   −60 000 GNF · motif », « Retirer »), échéances (date, montant, « Réglée », « En retard »,
   « À venir »), ou « Dû en une fois, le 30/06/2027 ». Un frais annulé reste lisible, barré.
4. **Agir** : « Accorder une réduction » (type, valeur facultative, motif) ; « Ajuster
   l'échéancier » (lignes libellé, date, montant ; ajouter, retirer ; le moteur dit la somme
   attendue et refuse un compte faux) ; « Annuler ce frais » (motif ; pas proposé s'il est déjà
   payé : « annuler d'abord ses reçus ») ; « Ajouter un frais » (les types actifs que l'élève
   ne doit pas encore, avec le montant de son tarif) ; « Encaisser ».
5. **Fratrie** : « BAH Mariama a 2 enfants inscrits (aussi CAMARA Aïssatou) : une réduction
   peut être accordée ; rien n'est appliqué d'office » (D64).
6. **[AMÉLIORATION]** les frais obligatoires manquants de l'école sont signalés en haut, avec
   « Créer les frais manquants ».

## D-071 · 2026-12-25 · VALIDÉE (porteur du projet) — « Absences à suivre » dans le bureau (B13)
Écran `appel.suivi` (`vues/absences_suivi.rs`, `absence.justifier` ou `absence.saisir`).
Règles préalables retrouvées (`/regles-prealables`, fiche écrite avant le code) : D50 (quatre
statuts ; motif et pièce pour justifier ; en attente et refusée comptent comme non
justifiées), D51 (délai de l'école ; au-delà `absence.justifier_hors_delai`), D52 (seuil
facultatif, demi-journées non justifiées, par période), D53 (notes requalifiées proposées,
jamais changées d'office), D58 (une journée en une action), D172 (jour déclaré sans cours :
ne compte plus), D-028 point 5, D-030 point 2 (classes sans appel : une information), D78.
1. **Quatre cartes de filtre** : à traiter (non justifiées et justificatifs déposés),
   justificatif déposé, au-dessus du seuil, décidées. Recherche, classe, pages (D-064).
2. **Une ligne par élève, jour et type** (« lundi 02/11/2026 · matin et après-midi »,
   « Retard de 15 min »), avec l'état, le motif et la pièce, le délai (« Encore 4 jours pour
   justifier », « Délai dépassé depuis 3 jours »), « Au-dessus du seuil ».
3. **Agir** : « Justifier » (motif national, pièce), « Justificatif déposé » (motif, pièce
   facultative), « Refuser » (commentaire facultatif), « Écrire au tuteur » (message proposé),
   « Fiche ». Hors délai sans le droit : les boutons disparaissent et la ligne dit pourquoi.
4. **Classes sans appel du jour** en bandeau neutre : « C'est une information, pas une faute. »
5. Après une décision, les notes de ce jour à revoir sont nommées ; rien n'est changé (D53).
6. **[HYPOTHÈSE]** le seuil se compte sur la période qui contient la date (sinon depuis la
   rentrée).
7. **[AMÉLIORATION]** une justification envoyée par le parent depuis le portail, pas encore
   tranchée, est signalée sur la ligne (« à traiter dans Demandes des parents »).

## D-072 · 2026-12-25 · VALIDÉE (porteur du projet) — « Écrire aux parents » dans le bureau (B14)
Écran `messages.ecrire` (`vues/ecrire_parents.rs`, `message.envoyer` ou
`message.envoyer_siennes`). Règles préalables retrouvées (`/regles-prealables`, fiche écrite
avant le code) : D128 (tous les publics), D129 (sens unique : les parents répondent par
leurs demandes du portail), D130 et D132 (toujours la boîte de réception ; SMS, WhatsApp,
e-mail ne font que prévenir ; l'école paie), D131 (message de groupe sans donnée
individuelle, silence de nuit, enseignant vers les familles de ses classes), D-038 points 2
et 5 (pas de brouillon, annulation, aperçu, champ inconnu refusé).
1. **À qui** : les tuteurs d'un élève (recherche par nom ou matricule), une classe, un
   niveau, un cycle, toute l'école, les enseignants, tout le personnel ; un enseignant ne
   voit que « un élève » et « une classe », limités à ses classes.
2. **Le texte** : objet facultatif, message, modèle à reprendre ; les champs que ce public
   sait remplir s'insèrent d'un clic (« Classe », « École », « Date du jour » pour une classe ;
   le prénom de l'élève seulement pour un élève).
3. **Prévenir aussi par** les canaux allumés de l'école (cochés au départ, comme les messages
   des impayés et des absences) **[HYPOTHÈSE]** ; « seulement le contact principal ».
4. **Aperçu** du moteur, rien d'écrit : le texte rempli, combien le recevront, combien n'ont
   pas de compte, le coût en SMS, l'envoi différé par le silence de nuit.
5. **Mes derniers messages** (cinq) avec « Annuler » : le message quitte les boîtes.
6. **[AMÉLIORATION]** les champs en pastilles à insérer, l'aperçu en bulle à côté du
   formulaire.

## D-073 · 2026-12-25 · VALIDÉE (porteur du projet) — « Incidents » dans le bureau (B15)
Écran `conduite.incidents` (`vues/incidents.rs`). Règles préalables retrouvées
(`/regles-prealables`, fiche écrite avant le code) : D114 (le fait est signalé, une personne
décide ensuite), D-042 points 9 et 10 (incident sans élève possible ; qui sanctionne classe ;
l'enseignant voit ce qu'il a signalé ; types proposés pris d'un geste, jamais imposés), D120
(jamais le récit ni les autres élèves vers une famille), D-043 points 7 et 8 (alerte de seuil
= lecture, jamais sanction automatique ; archivage), D-064 (listes).
1. **Registre** : cartes À traiter, Traités, Classés sans suite, Tous ; recherche (élève ou
   faute), filtre de classe, pages, états vides. Chaque incident : faute, gravité, quand et
   où, récit, qui l'a signalé, les élèves avec leur rôle et leurs sanctions liées.
2. **Signaler** (`incident.signaler`) : type de faute, date (jamais d'avance), heure et lieu
   facultatifs, ce qui s'est passé, qui était là (auteur, victime, témoin) facultatif.
3. **Compléter** tant que l'incident est à traiter : ajouter un élève, retirer celui nommé
   par erreur (pas s'il est sanctionné pour l'incident).
4. **Classer** (qui sanctionne en mineur ou majeur) : « Marquer traité », « Classer sans suite ».
5. **Écrire au tuteur** d'un auteur ou d'une victime (pas d'un témoin) **[HYPOTHÈSE]** : le
   message proposé dit le type et la date, demande de passer voir la direction, jamais le
   récit ni les autres élèves (D120). Avec `message.envoyer_siennes`, seulement les élèves de
   ses classes.
6. **Sans type de faute** : « Prendre la liste proposée » (`discipline.parametrer`), sinon
   une phrase qui renvoie à la direction.
7. **[AMÉLIORATION]** Les alertes de seuil en bandeau (« une alerte, pas une sanction »),
   les rôles en pastilles de couleur, les sanctions liées à côté de chaque élève.

## D-074 · 2026-12-25 · VALIDÉE (porteur du projet) — « Sanctions » dans le bureau (B16)
Écran `conduite.sanctions` (`vues/sanctions.rs`). Règles préalables retrouvées
(`/regles-prealables`, fiche écrite avant le code) : D116 et D-042 point 2 (trois niveaux, une
permission par niveau, l'enseignant en mineure pour ses classes), D117 et D-042 point 3
(tuteur informé avant le début d'une sanction majeure ; plus tard : « à informer »), D122 et
D-042 point 4 (exclusion en jours de cours, absences retirées), D124 et D-042 point 5
(définitive après un conseil, l'élève part), D123 et D-042 point 6 (jamais effacée ; annulée
avec motif ; exécutée : seul un recours), D-042 point 7 (recours par le portail, tranché par
qui annule), D-042 point 9 (sanction liée à un incident dont l'élève est auteur), D120 et
D-043 point 9 (visible selon le type ; message automatique), D119 (alerte = lecture).
1. **Registre** : cartes À suivre (tuteur à informer, recours ouverts), En cours ou à venir,
   Exécutées, Annulées, Toutes ; recherche, filtre de classe, pages, états vides. Chaque
   sanction : élève, niveau, état, dates, motif, qui l'a décidée, l'incident, visible ou non
   par la famille, le tuteur informé, l'annulation.
2. **Prononcer** : l'élève (recherche), la sanction parmi celles de son niveau, l'aide du
   moteur (visible ou non, durée maximale, conseil), l'incident à traiter dont il est
   l'auteur, le conseil tenu (définitive), les dates, le motif, « le tuteur est déjà informé »
   (date et moyen) pour une sanction majeure.
3. **Tuteur informé** sur la ligne (date, moyen) ; **Annuler** avec un motif tant qu'elle
   n'est pas exécutée.
4. **Recours** : le texte du parent sur la sanction ; « Accepter (annule la sanction) »,
   « Refuser » avec une réponse obligatoire, par qui peut annuler et traiter les demandes.
5. **Alertes de seuil** en bandeau, avec « Prononcer » prérempli pour l'élève **[AMÉLIORATION]**.
6. **Sans type** : « Prendre la liste proposée » (`discipline.parametrer`).
7. **[HYPOTHÈSE]** Pas de message manuel au tuteur ici : le message automatique « sanction »
   (D-043, point 9) le prévient déjà.

## D-075 · 2026-12-25 · VALIDÉE (porteur du projet) — « Conseils de discipline » dans le bureau (B17)
Écran `conduite.conseils` (`vues/conseils.rs`). Règles préalables (`/regles-prealables`, fiche
écrite avant le code) : D117 (tuteur convoqué, élève entendu), D124 et D-042 point 5 (conseil
obligatoire avant une exclusion définitive ; tuteur convoqué au moins la veille), table
ConseilDiscipline de la référence (membres, avis motivé obligatoires ; sanction proposée
facultative ; « le conseil propose, une personne habilitée prononce » ; possible pour toute
sanction), service `tenir_conseil` (jamais d'avance), D-074 (l'écran « Sanctions »).
1. **Registre** : cartes « Sanction à prononcer » (proposée, pas encore prononcée), « Suivis »,
   « Tous » ; recherche, classe, pages, états vides. Chaque conseil : élève, date, incident,
   membres, tuteur convoqué (présent ou absent), élève entendu ou non, avis, sanction
   proposée, suite (prononcée, annulée, pas encore).
2. **Noter un conseil** : élève, incident (facultatif), tenu le (aujourd'hui), tuteur convoqué
   le (la veille par défaut), membres, présent et entendu (cochés), avis, sanction proposée
   (la plus lourde d'abord).
3. **Prononcer** sur la ligne, pour qui a le droit du niveau proposé : ouvre « Sanctions » avec
   l'élève et le conseil déjà choisis **[AMÉLIORATION]** (`/bureau/sanctions/eleve`).
4. **[ADAPTATION]** Pas d'étape « convoquer » séparée : le jour de la convocation se note avec
   le conseil (le moteur n'a qu'un fait, le conseil tenu).
5. Dans « Sanctions », le conseil se choisit aussi pour une sanction non définitive (facultatif),
   comme le permet la référence.

## D-076 · 2026-12-25 · VALIDÉE (porteur du projet) — « Notes de conduite » dans le bureau (B18)
Écran `conduite.notes` (`vues/conduite.rs`). Règles préalables (`/regles-prealables`, fiche
écrite avant le code) : D118 et D-043 points 1 à 3 (facultative, affichée ou comptée ; une
par élève et par période ; saisie par la direction, le censeur, le surveillant, ou le
titulaire de la classe ; de 0 à la base ; version lue ; retirable période ouverte, figée
ensuite ; sans note, pas de 0 d'office), D-043 point 2 [AMÉLIORATION] (rappel des incidents,
jamais un calcul).
1. **Pas activée** : la phrase ; « Activer la note de conduite » pour `discipline.parametrer`,
   affichée hors de la moyenne (les autres réglages restent) **[AMÉLIORATION]**.
2. **Feuille** : la classe (toutes, ou celles dont on est titulaire), la période (celle en
   cours par défaut, toujours visible), le barème, la règle de l'année ; cartes Élèves,
   À noter, Notés, Incidents ; recherche ; états vides.
3. **Chaque élève** : la note, l'appréciation facultative, le rappel « 1 incident · 1 sanction
   cette période » **[AMÉLIORATION]** (les sanctions s'ajoutent aux incidents) ; aucune note
   n'est proposée.
4. **Enregistrer** les lignes changées ; une ligne refusée (hors barème, changée entre-temps)
   n'empêche pas les autres et reste tapée, avec le nom de l'élève et la phrase du moteur.
   Vider une note la retire.
5. **Période clôturée** : lecture seule, avec la phrase.
6. **[ADAPTATION]** Pas de pages : une classe se saisit d'un coup, comme les notes (B3).
7. **Écart signalé** : le catalogue annonçait une note « proposée d'après les sanctions » ; cela
   contredisait D-043 point 2 (validé). La phrase devient « avec ses incidents en rappel ».

## D-077 · 2026-12-25 · VALIDÉE (porteur du projet) — « Voir l'emploi du temps » dans le bureau (B19)
Écran `edt.voir` (`vues/edt.rs`). Règles préalables (`/regles-prealables`, fiche écrite avant le
code) : D-049 points 2 et 6 (versions datées ; l'enseignant voit ses séances et ses classes,
jamais un brouillon), D-050 points 1 et 3 (l'emploi du temps d'une date : version du jour,
moins les jours sans cours, avec les changements et les séances déplacées ici ; motif), D175
(jours de repos de l'année).
1. **Une semaine datée** (pas la semaine type abstraite) **[AMÉLIORATION]** : du lundi au
   dernier jour de cours de l'année ; chaque jour est l'emploi du temps de cette date. On
   navigue d'une semaine à l'autre ; « Cette semaine » revient à aujourd'hui, mis en avant.
2. **Regarder** : son emploi du temps (si on a une fiche d'enseignant, par défaut), une
   classe, un enseignant, une salle (s'il y en a). Un enseignant : soi et ses classes.
3. **Chaque séance** : matière, enseignant ou classe selon le regard, salle ; son état en clair
   (annulée et barrée, remplacée par qui, salle changée, déplacée au…, déplacée ici depuis…)
   et le motif ou l'activité.
4. **En tête** : la version en vigueur (nom, depuis quand) et le nombre de changements de la
   semaine ; les jours sans cours (motif) et hors de l'année sont dits dans leur colonne.
5. **[ADAPTATION]** Pas de cartes de filtre ni de pages : ce n'est pas une liste, c'est la
   grille d'une semaine ; une ligne par horaire où il y a cours (les pauses ne sont pas
   montrées).

## D-078 · 2026-12-25 · VALIDÉE (porteur du projet) — « Changements du jour » dans le bureau (B20)
Écran `edt.changements` (`vues/changements.rs`). Règles préalables (fiche écrite avant le code) :
D105 et D-050 point 1 (annuler, remplacer avec activité facultative, déplacer sur les créneaux de
la grille, changer de salle ; un changement par séance et par date ; motif ; retirer rend la
séance), D-050 point 2 (conflit du jour refusé, en clair), point 4 (séances d'un enseignant
absent « à décider »), point 8 (message aux familles pour une annulation ou un déplacement).
1. **Un jour** (aujourd'hui par défaut ; veille, lendemain, date au choix). Cartes de filtre
   « À décider » (par défaut), « Changées », « Toutes » ; recherche, classe, pages (D-064).
2. **Chaque séance** : horaire, matière, classe, enseignant, salle ; l'alerte « X est absent(e)
   ce matin : à décider » ; l'état rédigé et le motif (comme « Voir l'emploi du temps »).
3. **Décider** ouvre un panneau : faire remplacer, déplacer, changer de salle (s'il y a des
   salles libres), annuler ; motif obligatoire. L'absence d'origine est jointe d'elle-même.
4. **[AMÉLIORATION]** Le moteur **propose** : les remplaçants libres à cette heure (ni pris,
   ni indisponibles, ni absents), la même matière d'abord, puis ceux de la classe, puis les
   autres, les moins chargés ce jour-là d'abord, avec la raison ; les moments libres des quinze
   jours qui suivent (même durée, classe et enseignant libres, jamais un jour sans cours) ;
   les salles libres. Le moteur garde le dernier mot : un conflit reste refusé, en clair.
5. Après un changement : la carte « Changées » et une phrase (« Remplaçant noté : il fait
   aussi l'appel de la classe. » ; annulation et déplacement : « Les familles sont prévenues
   selon les règles de l'école. » **[HYPOTHÈSE de texte]**).
6. Un enseignant n'a pas accès à cet écran (`seance.modifier`).

## D-079 · 2026-12-25 · VALIDÉE (porteur du projet, 2026-12-25 ; points 1 et 2 étendus par D-080) — « Construire l'emploi du temps » dans le bureau, étape 1 (B21)
Écran `edt.construire` (`vues/construire.rs`). Règles préalables (fiche écrite avant le code) :
D98 à D104, D106, D175 ; D-049 points 1 à 4 ; D-051. **Étape 1** : les horaires et la semaine
type en brouillon. **Étape 2 (à faire)** : consultation des enseignants, avis, publication ;
l'écran n'a pas encore ces boutons.
1. **Horaires.** Ceux de l'école, et au besoin ceux d'un cycle (qui prennent le pas).
   **[AMÉLIORATION]** *journée type* : premier cours, durée, nombre de cours, récréation, jours ;
   tous les créneaux d'un coup. Ensuite, toucher un jour l'ajoute ou le retire pour cette heure.
   Reprise de l'an dernier. Jamais un jour de repos ; une heure occupée par un cours ne se
   retire pas (refus en clair) ; retirer une heure sur toute la semaine : tous les jours ou aucun.
2. **Horaires d'un cycle alors que des cours sont déjà placés** : ces séances restent aux
   anciens horaires ; l'écran le dit et conseille de créer une semaine type vide
   **[HYPOTHÈSE : avertir, ne pas refuser]**.
3. **Semaine type.** Brouillon vide ou repris de la version publiée (motif exigé) ; nom et date
   (lundi prochain) proposés. Une version publiée se regarde, sans aucun bouton d'action.
4. **Placer** : choisir une matière (heures restantes du programme), puis toucher une case
   libre ; un, deux ou trois cours à la suite, jamais sur une pause. Toucher une séance :
   déplacer (même durée), fixer ou libérer, changer de salle, retirer.
5. **Conflits** : placés quand même, dits aussitôt et en rouge ; ils empêcheront de publier.
6. **Générer** : confirmation qui dit combien de séances fixées restent ; ce qui ne se place pas
   est listé (huit au plus, puis « et N autres »).
7. **[ADAPTATION]** Pas de cartes de filtre ni de pages : c'est une grille, classe par classe.

## D-080 · 2026-12-25 · VALIDÉE (porteur du projet, 2026-12-26, « s'il n'y a aucune faille ou bug » : relue, E-107 à E-110 corrigées) — horaires propres à des niveaux ou des classes ; maître de classe et enseignants spécialisés
Demande du porteur du projet : « des classes ou niveaux ne partagent pas les mêmes créneaux ou
les mêmes heures de récréation » ; « les enseignants du primaire sont affectés uniquement à une
seule classe pour toute l'année, et d'autres enseignants spéciaux (EPS, anglais…) dans la même
classe ». Étend D98 et D-049 (point 1), D15 et D-051 (point 3) ; **remplace le point 2 de D-079**.
1. **Un horaire, et qui le suit.** Celui de l'école vaut pour tous ; les autres sont suivis par
   des cycles, des niveaux ou des classes, qui peuvent le **partager** (« Après-midi » pour six
   classes : double vacation). Le plus précis l'emporte : classe, niveau, cycle, école. Un
   niveau ou une classe ne suit qu'un horaire ; lui en donner un autre l'enlève au premier.
2. **Changer d'horaires ne perd pas ce qui est placé.** Dans les semaines en préparation, **le
   premier cours reste le premier cours** **[HYPOTHÈSE]** : les séances prennent les nouvelles
   heures. Une séance sans équivalent (journée plus courte, bloc que la récréation couperait)
   reste où elle est et c'est dit. La semaine publiée ne change jamais ; en repartir donne les
   nouvelles heures.
3. **Reconduction** : l'horaire revient l'année suivante avec ceux qui le suivent (les classes
   par leur nom).
4. **Classe confiée à un maître.** Le maître est le titulaire de la classe (`maitre_unique`). La
   confier lui donne d'un coup toutes les matières sans enseignant, ou qu'enseignait le maître
   d'avant. **Les matières données à un autre enseignant lui restent** : ce sont les
   spécialistes. L'attribution (D15) reste la seule vérité : notes, appel, bulletins inchangés.
5. **Un maître, une classe** : déjà pris ailleurs, on prévient et on demande de confirmer, sans
   interdire **[HYPOTHÈSE : double vacation, classe sans maître]**. Deux classes confiées en
   même temps au même maître : la seconde est prévenue (verrou).
6. **Au choix, classe par classe** : « un enseignant par matière » reste possible partout.
7. **Changer d'enseignant** : les séances en préparation suivent ; si la semaine publiée montre
   encore l'ancien, c'est dit.
8. **Génération** : les enseignants de plusieurs classes d'abord (EPS, anglais), puis ceux d'une
   seule (les maîtres), qui prennent les créneaux restants.
9. **Écran** : trois étapes, Horaires, Enseignants, Semaine type.
10. **Plus tard [AMÉLIORATION possible]** : remplacer un maître absent pour toute la journée en
    un seul geste (aujourd'hui, séance par séance).

## D-081 · 2026-12-27 · VALIDÉE — « Construire l'emploi du temps », étape 2 : montrer, écouter, publier (B22)
Suite de D-079 ; règles préalables (fiche écrite avant le code) : D106, section 14 de la
référence ; D-049 points 2, 4, 5 et 6 ; D-050. Aucune règle validée n'est contredite.
1. **Quatrième étape, « Publication »** : à gauche les enseignants (montrer la semaine, la
   reprendre en brouillon, leurs avis), à droite ce qu'on vérifie avant de publier.
2. **Ce qui empêche de publier** : un conflit (D-049), une date de début qui n'est pas après celle
   de la semaine publiée, et une semaine **sans aucun cours** **[HYPOTHÈSE]** (elle ne se montre
   pas non plus). L'écran le dit d'avance, avec la règle même du service.
3. **Ce qui prévient sans empêcher** **[AMÉLIORATION]** : heures différentes du programme, matières
   sans enseignant, salles, avis sans réponse, semaine jamais montrée, date déjà passée.
4. **Avis.** L'enseignant est prévenu sur « Aujourd'hui », regarde la semaine proposée dans « Voir
   l'emploi du temps » et y écrit son avis **[ADAPTATION : ECRANS le plaçait dans
   « Indisponibilités »]**. La direction répond « pris en compte » ou « non retenu » (un mot
   facultatif) ; il lit la réponse, même une fois la semaine publiée. Les enseignants sans compte
   sont nommés, pour leur montrer la semaine sur le poste.
5. **Nom et date** d'une semaine en préparation se changent **[AMÉLIORATION]**.
6. **Publier** dit d'abord ce qui va se passer (dès quand, quelle semaine s'arrête et quel jour).
   Les changements du jour déjà notés sur l'ancienne semaine après cette date sont **retirés**
   (tracés) et comptés : leur séance n'existe plus. Une séance avancée avant cette date reste
   **[AMÉLIORATION]**. La semaine remplacée se dit « en vigueur jusqu'au … » tant qu'elle vaut.
7. **Plusieurs pauses** dans la journée type, jusqu'à quatre à l'écran ; une pause d'au moins
   45 minutes entre 11 h et 14 h s'appelle « Pause de midi » **[HYPOTHÈSE]**.
8. **Pas de message envoyé** aux enseignants ni aux parents à la publication : aucune règle ne le
   prévoit encore. Les parents et les élèves voient la semaine une fois publiée (D106).

## D-082 · 2026-12-27 · VALIDÉE — l'écran « Indisponibilités » (B23)
Règles préalables (fiche écrite avant le code) : D103, D144, D-049 points 4 et 5, D-064. Aucune
règle validée n'est contredite.
1. **Noter.** Un ou plusieurs jours, un moment (toute la journée, le matin, l'après-midi, ou des
   heures précises), toute l'année ou entre deux dates, un commentaire facultatif. L'enseignant
   n'a pas à dire pourquoi (D103). Le matin finit à midi, comme pour les absences.
2. **Qui voit quoi.** L'enseignant ne voit et ne note que les siennes ; la direction
   (`disponibilite.gerer`) celles de tous, avec cartes, recherche et pages (D-064).
3. **La direction est prévenue (D144).** La semaine publiée ne change pas. Une carte
   « Aujourd'hui » compte les cours prévus à une heure où l'enseignant ne peut pas venir ;
   jusqu'ici seul celui qui déclarait le savait (E-113). L'écran nomme ces cours, dit combien de
   fois ils reviennent et ouvre le premier jour à régler **[AMÉLIORATION]**.
4. **Régler.** Dans « Changements du jour », un cours dont l'enseignant est indisponible est « à
   décider », comme pour un absent **[AMÉLIORATION]**. Un cours annulé, remplacé ou déplacé ne
   compte plus ; un remplaçant qui se dit ensuite indisponible est signalé aussi. À partir de
   quatre fois, l'écran conseille une nouvelle semaine **[HYPOTHÈSE : le seuil]**.
5. **Dates calées sur le jour** **[ADAPTATION]** : « le lundi, jusqu'au mercredi 11 » est noté
   jusqu'au lundi 9 ; sans cela la semaine suivante était bloquée pour rien (E-114).
6. **Pas de doublon** **[AMÉLIORATION]** : ce qui est déjà couvert n'est pas ajouté, et c'est dit.
7. Corriger une indisponibilité : la retirer (tracé) et la noter de nouveau.

## D-083 · 2026-12-27 · VALIDÉE — l'écran « Absences des enseignants » (B24)
Règles préalables (fiche écrite avant le code) : D55, D50, D58, D105, D-031 point 5, D-050
point 4, D-064, D-082 point 4. Aucune règle validée n'est contredite.
1. **Signaler.** Une absence (journée, matin ou après-midi) d'un seul geste pour un ou plusieurs
   jours **[AMÉLIORATION, esprit de D58]**, ou un retard en minutes. Les jours de repos et les
   jours sans cours de toute l'école ne sont pas notés. Motif et commentaire facultatifs.
2. **Une absence = une ligne.** Les demi-journées restent la donnée (D55) ; l'écran réunit les
   jours de classe qui se suivent, même statut, même motif **[AMÉLIORATION]**.
3. **Le motif s'examine** : un motif donné est « à examiner », puis justifié ou refusé pour toute
   l'absence (D-031). Une décision prise garde le motif sur lequel elle a été prise.
4. **Les cours sans enseignant.** L'écran dit combien restent à régler et ouvre « Changements du
   jour » à la bonne date. Le jour même, une carte d'« Aujourd'hui » prévient qui peut modifier
   les séances (D105 ; elle manquait, E-116).
5. **Un remplaçant absent à son tour** laisse le cours « à décider » **[AMÉLIORATION]** (E-117) :
   on retire le remplacement, puis on décide de nouveau.
6. **Retirer** une absence notée par erreur, ou seulement la fin si l'enseignant est revenu plus
   tôt **[AMÉLIORATION]** ; la suppression est tracée. Les changements déjà décidés restent, et
   l'écran le dit.
7. **L'enseignant** ouvre le même écran (« Mes absences ») et n'y lit que les siennes, sans rien
   pouvoir changer (D55).
8. Ni message aux parents, ni retenue sur salaire : aucune règle n'est décidée.

## D-084 · 2026-12-27 · VALIDÉE — l'écran « Dispenses » (B25)
Règles préalables (fiche écrite avant le code) : D54, D53, D32, D96, D-018, D-028 point 6, D-061
point 4, D-064. Aucune règle validée n'est contredite.
1. **Accorder** (direction et censeur, D54) : l'élève, une matière de son programme, les dates, le
   motif et le justificatif présenté. Le justificatif n'est jamais rempli d'avance. Deux fins sont
   proposées : la période en cours et l'année.
2. **Les notes déjà là sont proposées, jamais changées d'office** : une note « absent » (qui compte
   zéro) ou pas encore saisie, dans les dates de la dispense, passe en « dispensé » d'un geste. Une
   note chiffrée et une période clôturée ne sont pas touchées.
3. **Modifier** : prolonger, écourter, corriger le motif ou le justificatif (la référence le
   prévoit ; il manquait, E-121).
4. **Une seule dispense à la fois** par élève et matière : la seconde est refusée en nommant la
   première **[AMÉLIORATION]**.
5. **Un changement de classe ne coupe pas la dispense** : elle suit l'élève (D-028), et peut
   commencer avant le changement (E-120) ; l'enseignant de la nouvelle classe la reçoit sur son
   téléphone (E-122).
6. **Retirer** sert à une erreur ; refusé tant qu'une note « dispensé » s'appuie dessus (D54).
7. Aucun message n'est envoyé aux parents : aucune règle ne le demande ; le portail montre déjà les
   dispenses.

## D-085 · 2026-12-27 · VALIDÉE — l'écran « Moyennes de la classe » (B26)
Règles préalables (fiche écrite avant le code) : D29, D32, D33, D40 à D46, D118, D-021, D-022,
D-023, D-061 points 1 et 6, D-064, D-076 point 6. Aucune décision validée n'est contredite ; une
**hypothèse** de E1 est remplacée (point 1).
1. **Qui les lit** : la direction et le censeur, toutes les classes ; l'enseignant, celles où il
   enseigne ou dont il est titulaire, toutes matières comprises — la règle déjà validée pour les
   bulletins (D-022 point 5). Avant, E1 supposait **[HYPOTHÈSE]** qu'il n'en voyait aucune, alors
   que le menu (D-056) lui montrait l'écran.
2. **Provisoires, puis définitives** : période ouverte, calculées à la demande (D29) ; période
   clôturée, celles des bulletins, sans recalcul (D43) ; classe rouverte, de nouveau provisoires
   (D46).
3. **Moyenne atteinte** : la moitié de la base ou plus (10 sur 20, 5 sur 10), le seuil d'admission
   de D-023.
4. **Le rang se voit toujours à l'écran**, « ex æquo » compris (D44) ; le réglage « afficher le
   rang » ne concerne que le bulletin imprimé. Un élève sans moyenne n'est pas classé.
5. **Ce qui manque se voit avant la clôture** **[AMÉLIORATION]** : par matière et par élève, les
   évaluations déjà passées et non saisies, les matières sans évaluation ou sans enseignant ;
   « Saisir » ouvre le cours, pour qui peut y noter. Une note oubliée dans l'ancienne classe suit
   l'élève (E-125).
6. **Période finie, pas encore clôturée** : on montre les élèves présents le dernier jour, ceux
   qui auront un bulletin (D-022 point 2) **[AMÉLIORATION]**.

## D-086 · 2026-12-27 · VALIDÉE — l'écran « Clôturer la période » (B27)
Règles préalables (fiche écrite avant le code) : D43, D44, D46, D51, D68, D-021, D-022, D-056,
D-061 point 6, D-064, D-085. Aucune décision validée n'est contredite.
1. **Avant** : les classes, avec leurs notes manquantes par matière et les matières jamais évaluées
   (information). Une classe est « à compléter » s'il lui manque une note ou toute évaluation. Rien
   de cela ne bloque (D-021).
2. **La confirmation dit tout** : bulletins faits, notes et matières qui ne compteront pas,
   absences et sanctions d'ici la fin si l'on clôture en avance (D-022 point 1), ce qui ne se
   corrigera plus, et que les parents verront les bulletins.
3. **On accepte ce que l'on a vu** **[AMÉLIORATION]** : s'il manque plus de notes qu'affiché, rien
   n'est fait et l'écran se met à jour.
4. **Une période pas commencée ne se clôture pas** depuis l'écran **[AMÉLIORATION]**.
5. **Un élève parti avant la fin n'a pas de bulletin** (D-022 point 2) : ses notes ne sont plus
   réclamées **[AMÉLIORATION]** ; passé dans une autre classe, elles le restent (E-127).
6. **Corriger** : le directeur rouvre une classe avec un motif (D43) ; la direction ou le censeur
   termine, et les bulletins sont refaits (D46). Décisions de fin d'année à revoir signalées.
   L'historique des réouvertures se lit sur la classe.
7. **« Aujourd'hui » rappelle une réouverture pas terminée** **[AMÉLIORATION]** : pendant ce
   temps, les parents n'ont plus de bulletin.

## D-087 · 2026-12-28 · VALIDÉE — l'écran « Bulletins » (B28)
Règles préalables (fiche écrite avant le code) : D43, D44, D45, D46, D56, D68, D118, D120, D122,
D160, D-022, D-032, D-061 point 6, D-064, D-069, D-076 point 6, D-085, D-086. Aucune décision
validée n'est contredite ; D-022 point 5 est complétée (point 5).
1. **On écrit sur la feuille elle-même** : le bulletin s'affiche tel qu'il s'imprime ; seules les
   appréciations et la distinction changent (D43). Passer à l'élève suivant enregistre.
2. **Phrases proposées** : une par une, ou pour toute la classe après confirmation
   **[AMÉLIORATION]** ; jamais sur un texte déjà écrit. Après une réouverture, une phrase qui était
   celle d'une autre mention est signalée **[AMÉLIORATION]**.
3. **« À apprécier »** : l'appréciation générale pour le titulaire et la direction, sa matière pour
   un autre enseignant **[HYPOTHÈSE]**. Rien n'est obligatoire.
4. **Remise bloquée par un impayé** (D68) : relue au moment d'imprimer ; la feuille porte
   « Exemplaire pour les archives de l'école, à ne pas remettre » **[AMÉLIORATION]**. L'enseignant
   le sait sans voir le montant. Sans règle d'impayé, rien n'est bloqué (D-032).
5. **Qui accorde les distinctions lit les bulletins** : sinon le menu lui ouvrait un écran refusé.
   Par défaut ce sont déjà la direction et le censeur.
6. **Imprimer** : un bulletin, ou ceux que la liste montre, une page A4 par élève, peu d'encre. Les
   rangs et les absences suivent les réglages de l'école (D44, D56). Les jours d'exclusion ne
   s'impriment que si l'école imprime les sanctions **[HYPOTHÈSE]**.
7. **Cycle et niveau visibles** (question du porteur du projet) : les classes sont groupées
   « Primaire · CM2 » dans Bulletins, Moyennes et Notes de conduite **[AMÉLIORATION]**.

## D-088 · 2026-12-28 · VALIDÉE — l'écran « Décisions de fin d'année » (B29)
Règles préalables (fiche écrite avant le code) : D33, D34, D42, D44, D46 (4), D111, D133, D-023,
D-061 point 6, D-064, D-087 point 7. Aucune décision validée n'est contredite ; D-023 point 1 est
complétée (points 2 et 3).
1. **Proposer, puis confirmer en un geste** : la confirmation dit combien passent, redoublent,
   attendent l'examen, et combien restent à regarder. N'est enregistré que ce que la personne a vu ;
   ce qui a changé entre-temps est écarté et signalé **[AMÉLIORATION]**.
2. **Tout près de la moyenne** (de 9 à 9,99 sur 20) : le redoublement reste proposé, mais jamais
   dans le geste d'ensemble ; le conseil regarde l'élève **[HYPOTHÈSE]**. De même sans moyenne, ou
   si une série est à choisir.
3. **La maternelle n'a pas de notes** : le passage est proposé **[HYPOTHÈSE]**.
4. **Élève par élève** : moyenne de chaque période, « Redouble déjà cette année », la décision, le
   niveau (saut de classe possible), la série, l'avis du conseil ; enregistrer ouvre l'élève suivant
   à décider **[AMÉLIORATION]**.
5. **Après une réouverture** (D46) : « À revoir » seulement si la nouvelle moyenne propose autre
   chose que la décision prise ; sinon la moyenne et le rang se mettent à jour, sur confirmation
   **[AMÉLIORATION]**.
6. **Année clôturée** (D34) : seuls ceux qui attendaient l'examen se décident, une fois, et l'écran
   le dit avant. L'année suivante rappelle les résultats encore attendus **[AMÉLIORATION]**.
7. **Déjà réinscrit ailleurs que la décision ne le dit** : signalé, pas refusé **[AMÉLIORATION]**.
8. **Avancer dans l'école** : la première classe à décider s'ouvre, puis la suivante est proposée ;
   carte sur « Aujourd'hui » **[AMÉLIORATION]**. La décision porte la date du jour, ramenée au
   dernier jour de l'année si on décide après **[HYPOTHÈSE]**.

## D-089 · 2026-12-28 · VALIDÉE — l'écran « Réinscriptions » (B30)
Règles préalables (fiche écrite avant le code) : D25, D34, D63, D66, D68, D85, D90, D96, D143,
D-018, D-023 (5), D-033, D-054, D-062, D-064, D-065, D-088. Aucune décision validée n'est
contredite ; D-033 et D-062 sont complétées (points 5 et 6).
1. **On coche ceux dont la famille revient**, au niveau que donne la décision ; personne n'est coché
   d'avance. Les cochés le restent d'une recherche à l'autre (une famille vient avec plusieurs
   enfants) ; « Tout cocher » prend la liste montrée **[AMÉLIORATION]**. La classe vient ensuite, à la
   répartition (D96).
2. **La confirmation dit ce qui va se passer** : combien passent, redoublent, les frais ajoutés. Si
   la décision a changé entre-temps, rien n'est écrit pour cet élève. Une fois l'année commencée, on
   donne la date d'arrivée ; la série se choisit là où le niveau en a **[AMÉLIORATION]**.
3. **Une dette ne bloque que si l'école a posé cette règle** (D143, D-032) ; la ligne mène à la
   caisse ou aux impayés (dérogation, D68).
4. **Annuler une réinscription faite par erreur** **[AMÉLIORATION]** : elle disparaît avec ses frais
   et reste au journal. Refusé si un frais est payé (annuler d'abord le reçu), ou si l'élève a déjà
   des notes, des absences ou un dossier : c'est alors un départ.
5. **Payer avant la rentrée** : un paiement est accepté dès que l'année est ouverte dans l'école,
   jamais à une date future ; la caisse s'arrête le soir aussi entre deux années **[HYPOTHÈSE]**.
6. **À la caisse, deux années** : l'élève se retrouve dans l'année en cours même s'il est déjà
   réinscrit ; son compte dit ce qu'il doit pour l'autre année et y mène. Un reçu ne règle toujours
   qu'une année (D66) ; un frère ajouté est pris dans l'année du reçu **[AMÉLIORATION]**.
7. **L'année de travail reste l'ancienne jusqu'à sa clôture** (D90), même si l'école n'a pas appuyé
   sur « démarrer ».
8. **Carte sur « Aujourd'hui »** jusqu'à 30 jours après la rentrée ; ensuite, ceux qui ne sont pas
   revenus sont simplement partis **[HYPOTHÈSE]**.

## D-090 · 2026-12-28 · VALIDÉE — l'écran « Années scolaires » (B31)
Règles préalables (fiche écrite avant le code) : D11, D12, D13, D28, D34, D40, D42, D43, D49, D51,
D52, D56, D58, D61, D68, D90, D97, D156, D158, D175, D-021, D-030, D-052, D-089. Aucune décision
validée n'est contredite ; D-052 (retirer un calendrier vide) est étendue (points 3 et 4).
1. **Ouvrir la suivante en deux dates**. L'école retrouve le programme, les tarifs et les règles de
   l'année d'avant ; les dates proposées sont celles d'avant, un an plus tard. Pour une école neuve :
   1er octobre au 30 juin **[HYPOTHÈSE]**. Une date qui ne va pas avec le nom de l'année est refusée,
   et deux années de l'école ne se chevauchent pas **[AMÉLIORATION]**. La liste nationale des années
   va désormais jusqu'à 2039-2040 : elle s'arrêtait à 2027-2028 **[ADAPTATION]**.
2. **Un calendrier par cycle, sur une seule fiche** : découpage (trimestres, semestres…), dates, base
   des moyennes, poids, rang. Tout est proposé d'avance ; parts égales sans année d'avant
   **[HYPOTHÈSE]**. Un cycle sans calendrier est signalé.
3. **Une erreur se corrige** **[AMÉLIORATION]** : dates, poids et découpage se changent tant que cela ne
   touche rien de déjà fait. Une période clôturée est figée (D12) ; une période ne laisse pas une
   évaluation dehors ; le découpage se fige dès que ses périodes servent, la base dès le premier
   bulletin, les poids dès la clôture. L'écran dit ce qui est figé et pourquoi.
4. **Une année ouverte par erreur s'annule** tant qu'elle n'a ni classe, ni élève, ni paiement
   **[AMÉLIORATION]**. Rien n'est effacé en base.
5. **Démarrer et clôturer disent d'abord ce qui manque**, avec un bouton vers l'écran où le faire
   (D34, D97, D43) ; sinon, ce que cela change. Une année clôturée ne se rouvre pas.
6. **On ne saute pas une année** : si l'ancienne n'a jamais été démarrée, on la démarre et on la clôture
   avant la nouvelle, sinon elle ne pourrait plus se clôturer **[AMÉLIORATION]**. Une seule année
   se prépare à la fois **[HYPOTHÈSE]**.
7. **Dates, jours sans cours de la semaine, appel et absences** se règlent ici (D156, D175, D-030). L'année
   ne se raccourcit pas en laissant dehors un appel, une absence ou un emploi du temps.

## D-091 · 2026-12-28 · VALIDÉE — l'écran « Classes et programme » (B32)
Règles préalables (fiche écrite avant le code) : D13, D14, D15, D16, D43, D96, D102, D154, D164, D177,
D-018, D-020, D-052, D-064, D-080, D-090. Aucune décision validée n'est contredite.
1. **Plusieurs classes d'un coup** **[AMÉLIORATION]** : le niveau, combien ; les prochains noms libres sont
   proposés en toutes lettres (D177) et se changent. Toutes s'ouvrent, ou aucune.
2. **Reprendre les classes de l'année d'avant** en un geste **[AMÉLIORATION]** : nom, série, salle. Le
   titulaire se choisit chaque année **[HYPOTHÈSE]**.
3. **Une classe ouverte par erreur se retire** tant qu'elle n'a servi à rien (élève, évaluation, appel,
   bulletin, emploi du temps, message) **[AMÉLIORATION]**. Rien n'est effacé en base.
4. **Le programme est une feuille par niveau** avec toutes les matières nationales (D164) : coefficient,
   heures, type de salle. Sans coefficient, la matière n'est pas enseignée. Tout s'enregistre ensemble.
   Une feuille vide peut partir du programme d'un autre niveau **[AMÉLIORATION]**.
5. **Au lycée**, une feuille pour toutes les séries, puis ce qui change dans chacune (D154). L'enseignant,
   les notes et les appels d'un cours suivent la ligne de la série, dans les deux sens (E-137).
6. **Une matière enseignée ne se retire pas** (D13) ; les bulletins faits gardent leurs coefficients (D43),
   et l'écran le dit avant d'enregistrer.
7. **Qui enseigne quoi** reste dans « Construire l'emploi du temps » (D-080) : ici, le nombre de matières
   sans enseignant et le bouton pour y aller. Le maître d'une classe se change là-bas aussi.
8. **Pas trop strict** : deux classes peuvent avoir la même salle, un enseignant deux classes ; c'est
   écrit dans la liste, pas refusé.

## D-092 · 2026-12-28 · VALIDÉE — l'écran « Jours sans cours » (B33)
Règles préalables (fiche écrite avant le code) : D90, D171, D172, D175, D-018, D-030, D-052, D-061, D-064,
D-077, D-090, référence § 14. Aucune décision validée n'est contredite.
1. **Déclarer** à l'avance, le jour même ou après coup : pourquoi (sept motifs, D171), un nom, des dates, la
   journée ou une moitié, toute l'école ou un cycle.
2. **Après coup, rien n'est effacé** (D172) : les absences notées restent et ne comptent pas ; l'écran dit
   combien, et combien recomptent quand on retire la déclaration (seulement celles que rien d'autre ne couvre).
3. **Fêtes et vacances proposées** : celles de l'année d'avant, dates à vérifier (référence § 14 ; les
   empêchements ne reviennent pas), puis les fêtes du pays **[AMÉLIORATION]**. On coche, on corrige, on ajoute
   tout d'un coup. Rien n'est ajouté sans l'école.
4. **[HYPOTHÈSE]** liste des fêtes du pays : indépendance (2 octobre), Noël, jour de l'an, lundi de Pâques
   (calculé), travail (1er mai), Afrique (25 mai), Assomption (15 août) ; Maouloud, Nuit du destin, fête du
   Ramadan et Tabaski sans date : l'école la met quand elle est annoncée.
5. **La déclaration la plus précise explique le jour** (référence § 14) : une inondation pendant les vacances
   se lit « Inondations ». Le moteur rendait la première commencée ; corrigé (E-138).
6. **Pas trop strict** : les chevauchements passent ; seule la même déclaration en double est refusée
   (double clic, deux postes) **[AMÉLIORATION]**. Une évaluation prévue ou un cours déplacé ce jour-là est
   signalé, pas refusé **[AMÉLIORATION]**.
7. **Les familles ne sont pas prévenues automatiquement** : un bouton mène à « Écrire aux parents ».
8. Le repos de chaque semaine se règle dans « Années scolaires » (D175, D-090) : dit ici, avec le lien.

## D-093 · 2026-12-28 · VALIDÉE — l'écran « L'école » (B34)
Règles préalables (fiche écrite avant le code) : D13, D61, D66, D97, D102, D106, D162, D163, D166, D-010, D-012,
D-024, D-052, D-091. Une décision de la référence est adaptée : point 1.
1. **L'école corrige son nom, son statut (publique, privée) et son enseignement** **[ADAPTATION]**, avec la
   permission `ecole.situer` (le directeur). La référence réserve cela à la plateforme (`ecole.gerer`), mais chez
   nous l'école tient sa propre fiche (D-024) et la plateforme n'a aucun moyen de la corriger : une faute écrite
   à l'installation serait restée. Le nouveau nom paraît partout, réimpressions comprises ; les numéros de reçu
   déjà donnés ne changent pas (D66).
2. **Le lieu se choisit dans la liste nationale** (D166) : région, commune, quartier ; un choix unique se fait tout
   seul. Il reste facultatif.
3. **Les cycles** : les quatre sont montrés ; on ajoute celui qu'on ouvre, et l'écran mène à ses périodes. Un cycle
   se retire tant qu'il ne sert pas (D-052) ; sinon, l'écran dit pourquoi. **[AMÉLIORATION]** il ne se retire pas
   non plus quand des élèves y sont déjà inscrits, même sans périodes (E-139).
4. **Plusieurs salles d'un coup** **[AMÉLIORATION]** : la sorte, combien, les places ; les prochains noms libres sont
   proposés et se changent.
5. **Une salle se retire** quand ni une classe d'une année ouverte ni l'emploi du temps ne s'en sert
   **[AMÉLIORATION]**. Rien n'est effacé en base ; les années passées la citent encore.
6. **Pas trop strict** (D102, D106) : trop d'élèves pour les places, ou deux classes en même temps dans une salle
   qui n'en accueille qu'une : c'est écrit, jamais refusé.
7. **[HYPOTHÈSE]** un terrain de sport accueille d'ordinaire plusieurs classes à la fois : coché d'avance.
8. **Deux classes dans une salle** (remarque du porteur du projet, 2026-12-28) : l'écran le dit, « 2 classes ont
   cette salle : à des heures différentes, ou à corriger. » Rien n'est bloqué ; rien n'est dit pour une salle
   partagée, ni quand l'emploi du temps montre déjà les deux classes à la même heure (phrase plus précise).

## D-094 · 2026-12-28 · VALIDÉE — l'écran « Personnel » (B35)
Règles préalables (fiche écrite avant le code) : D10, D35, D77, D81, D82, D83, D84, D145, D152, D-010 à D-015,
D-034, D-055, D-064, D-080.
1. **Une ligne par personne** **[AMÉLIORATION]** : sa fiche d'enseignant et son compte sont réunis ; ce qu'elle fait,
   ce qu'elle enseigne, si elle se connecte. Le censeur ne voit que les enseignants, rien de leurs comptes.
2. **Un seul geste pour ajouter** : nom, prénom, rôles. La fiche, le compte et les rôles naissent ensemble ou pas du
   tout. Un enseignant peut ne pas avoir de compte (D10) ; les autres rôles se tiennent dans l'application, donc
   avec un compte.
3. **Une personne, un seul compte** (D35) : un numéro déjà connu (un parent, par exemple) est signalé ; on confirme
   que c'est la même personne et elle garde son mot de passe. Un nom déjà présent est signalé, jamais bloqué.
4. **Le code s'affiche une fois** (D84), à remettre en main propre. **[AMÉLIORATION]** la page de connexion a
   « J'ai un code : première connexion » : rien ne permettait encore de s'en servir au bureau.
5. **Le rôle d'enseignant et la fiche vont ensemble** : donner le rôle crée ou retrouve la fiche, le retirer la met de
   côté. Deux postes à la fois : le second relit avant d'écrire.
6. **Prendre la main sur un compte, c'est avoir ses droits** **[AMÉLIORATION]** : un nouveau code, un autre identifiant
   ou un départ demande de pouvoir donner chacun des rôles de la personne. Un administrateur n'entre donc pas à la
   place du directeur (D81). Personne ne le fait pour soi. Un compte au contact vérifié n'est qu'à la personne :
   « Mot de passe oublié » sur le portail.
7. **Départ et retour** : plus de rôle, sessions fermées, rien d'effacé ; les cours laissés sont annoncés avec le
   bouton pour les confier. Un enseignant parti ne compte plus comme enseignant de ses matières (E-140).
8. **[HYPOTHÈSE]** l'administrateur, qui tient les comptes, peut en ouvrir un à un enseignant déjà noté, sans tenir
   les fiches.
9. **Pas fait** : une personne sans compte qui n'enseigne pas (gardien, cuisinière) n'a pas de fiche, la référence
   n'en prévoit pas ; pas d'import d'une liste d'enseignants ; pas de « changer mon mot de passe » une fois entré.

## D-095 · 2026-12-28 · VALIDÉE (2026-12-28, porteur du projet) — l'écran « Droits particuliers » (B36)
Règles préalables (fiche écrite avant le code) : D47, D79, D80, D81, D82, D83, D145, D-008, D-064, D-094.
1. **Une carte par rôle** : combien de personnes, réglage habituel ou nombre de changements. On l'ouvre, on coche,
   on enregistre : tout ou rien.
2. **Des mots de tous les jours** **[AMÉLIORATION]** : chaque droit a une phrase courte (« Encaisser et remettre un
   reçu »), rangée par sujet. Un essai vérifie qu'aucun droit de l'école n'en manque.
3. **Seulement ce qui sert** **[AMÉLIORATION]** : aux parents et aux élèves, ce qu'ils voient sur le portail (D79) ;
   « ses classes » aux seuls enseignants. Le moteur refuse un droit qui n'aurait aucun effet.
4. **Ce qui ne se règle pas** (D47, D81) : le directeur, qui peut tout ; un droit fixé par le pays (cadenas) ; son
   propre rôle et la fonction qu'on occupe. L'écran le montre et dit pourquoi.
5. **Revenir au réglage habituel** en un geste **[AMÉLIORATION]** ; revenir droit par droit n'en laisse pas de trace
   inutile, l'histoire garde tout.
6. **Fonctions de l'école** (D82, D83) : un nom, et si l'on veut les droits d'un rôle pour partir, copiés sans lien.
   **[AMÉLIORATION]** ni code ni portail à choisir : le portail vient du rôle copié. Deux noms qui se confondent
   sont refusés. On la renomme, on la retire ; qui n'a plus d'autre rôle est nommé.
7. Une fonction retirée ne se rallume pas : le même nom en crée une neuve, et personne ne retrouve d'anciens droits
   sans qu'on les lui donne.
8. **Derniers changements** (D81) : les dix derniers gestes, qui et quand, si `droits.historique_consulter`.
9. Deux postes à la fois : le second relit avant d'écrire.
10. **Pas fait** : toute l'histoire des droits, page par page ; un droit donné à une seule personne (la référence
    ne le prévoit pas : on crée une fonction).

## D-096 · 2026-12-28 · VALIDÉE (2026-12-28, porteur du projet) — l'écran « Synchronisation » (B37)
Règles préalables (fiche écrite avant le code) : D80, D-008, D-025, D-026, D-039, D-053, D-056, D-095.
1. **L'échange part tout seul** : au démarrage du serveur d'école, puis toutes les 10 minutes **[HYPOTHÈSE]** ; sans
   Internet, nouvel essai toutes les 2 minutes **[HYPOTHÈSE]**. La boucle est dans le programme : elle vaut pour
   Windows et pour Linux. Le réglage `SYNCHRO_MINUTES` change le rythme ; 0 coupe l'envoi automatique.
2. **« Synchroniser maintenant »** : l'échange se fait au serveur et continue si l'on quitte l'écran.
3. **Un seul échange à la fois**, qu'il vienne de la boucle, du bouton ou de la commande `synchroniser`.
4. **Un état en mots simples** **[AMÉLIORATION]** : tout est à jour, tant de changements à envoyer, pas d'Internet
   (« rien n'est perdu »), clé refusée. Une coupure n'est pas une alerte.
5. **Trois jours sans envoi** **[HYPOTHÈSE]**, ou clé refusée : l'écran le signale, et une carte sur « Aujourd'hui »
   pour ceux que cela concerne. Une école qui n'est pas reliée n'est jamais relancée.
6. **Relier l'école depuis l'écran** **[AMÉLIORATION]** : l'adresse et la clé. La clé est essayée d'abord ; inconnue,
   révoquée ou d'une autre école, elle n'est pas gardée. Sans Internet elle est gardée, et c'est dit. Elle ne se
   revoit jamais. `https://` s'ajoute seul.
7. **Désaccords** : l'écran s'ouvre aussi à `conflit.consulter` ; trancher demande `conflit.resoudre`.
8. **Rôle administrateur** : il reçoit par défaut `appareil.gerer` et `conflit.consulter`, comme D80 le prévoit et
   comme nos données l'avaient oublié (E-145). Une école déjà reliée le reçoit au prochain échange ; une école
   jamais reliée, non.
9. **Conséquence à connaître** (D-039) : les messages automatiques partent désormais au rythme de l'échange. Une
   absence notée par erreur puis corrigée après une dizaine de minutes peut avoir déjà été annoncée.
10. **Pas fait** : l'échange par clé USB depuis l'écran (les commandes existent) ; les gestes des téléphones à
    trancher (avec « Postes et téléphones », fait : D-097).

## D-097 · 2026-12-28 · VALIDÉE (2026-12-28, porteur du projet) — l'écran « Postes et téléphones » (B38)
Règles préalables (fiche écrite avant le code) : D38, D80, D89, D148, D173, D174, D-008, D-026, D-053, D-064, D-096.
1. **Un code court au lieu de la longue clé** **[AMÉLIORATION]** : huit lettres et chiffres faciles à recopier, bons
   30 minutes **[HYPOTHÈSE]** et une seule fois. **Écart avec D-026, point 1**, qui montrait la clé une fois à
   l'écran : désormais l'appareil échange le code contre sa clé, et personne ne la voit. La commande
   d'installation `inscrire-poste` garde sa longue clé, pour le premier poste ; l'écran du poste accepte les deux.
2. **Ajouter** : un poste, ou un téléphone (ou une tablette), et son nom. Le numéro (P02, T14) se choisit seul et ne
   ressert jamais (D148). Pour un poste : l'adresse du serveur et le code. Pour un téléphone : une image à scanner,
   qui contient l'adresse et le code, rien d'autre ; l'école se présente d'elle-même à l'échange (D173).
3. **L'adresse à recopier est trouvée par le serveur**, sous Windows comme sous Linux. S'il n'est pas ouvert au
   réseau, l'écran le dit au lieu de donner une adresse injoignable. L'écran annonce quand l'appareil est relié.
4. **La liste** : qui s'en est servi en dernier et quand, ce qui reste à relier, l'heure à régler au-delà de cinq
   minutes (D174). Cartes de filtre et recherche (D-064). Le serveur s'y voit, sans s'ajouter ni se retirer (D89).
5. **Nouveau code** : l'ancien accès vaut jusqu'à ce que le nouveau code serve ; alors les sessions se ferment.
6. **Perdu ou volé** : retiré, il n'ouvre plus rien, tout de suite ; ce qui est arrivé reste. Retrouvé, il s'inscrit
   de nouveau. **[AMÉLIORATION]** on ne retire pas le poste où l'on est : on ne se coupe pas soi-même.
7. **Changer le nom** **[AMÉLIORATION]**.
8. **Notes à trancher** (D38, D-026, point 5) : une note saisie sur un téléphone pendant qu'elle changeait ici. Les
   deux valeurs côte à côte, avec qui a noté ici ; l'auteur de la saisie ne choisit pas. **[AMÉLIORATION]** si la
   note d'ici a encore changé depuis l'affichage, on relit avant d'écraser. Une carte le dit sur « Aujourd'hui ».
9. **Saisies refusées** des trente derniers jours, repliées, avec la raison **[AMÉLIORATION]** : pour aider
   l'enseignant dont le téléphone a dit non.
10. **Qui** : les appareils avec `appareil.gerer` ; les notes à trancher se voient avec `conflit.consulter` et se
    tranchent avec `conflit.resoudre` (l'administrateur voit, la direction choisit, D80).
11. **Dépendance** : `qrcode` 0.15 (sans ses options d'image), pour l'image à scanner. L'écrire soi-même serait long
    et risqué ; elle n'en tire aucune autre. Le code n'a pas de limite d'essais : mille milliards de possibilités
    pour trente minutes, sur le réseau de l'école.
12. **Pas fait** : l'application du téléphone (Flutter, D-035) n'existe pas encore ; l'image attend son lecteur.

## D-098 · 2026-12-28 · VALIDÉE (2026-12-28, porteur du projet) — l'écran « Frais et tarifs » (B39)
Règles préalables (fiche écrite avant le code) : D60 à D68, D143, D-008, D-032, D-033, D-064, D-091.
1. **Quatre cartes** : ce que l'école demande, les réductions, les modes de paiement, ce qui arrive en cas d'impayé.
   L'année se choisit ; une année close se lit seulement (D143).
2. **Un frais se déclare par son nom**, demandé à tous ou sur demande (D60). Son code se déduit et ne se voit pas.
   Un frais retiré reste chez les élèves qui le doivent ; reprendre son nom le remet.
3. **Le même montant pour plusieurs niveaux d'un coup** **[AMÉLIORATION]** ; le plus précis l'emporte (D61). L'écran
   dit à qui le frais n'est pas demandé, faute de montant.
4. **Le montant et ses dates s'enregistrent ensemble** : modèles proposés, lignes modifiables, somme exacte (D62). Si
   le montant change, les dates suivent, et des parts égales restent égales. Sans date : permis, et signalé (D-032).
5. **Un élève déjà inscrit garde son montant** (D61) : l'écran le dit. S'il lui manque un frais demandé à tous, un
   bouton l'ajoute à tous ceux qui ne l'ont pas (D63) ; il faut aussi `frais.gerer`.
6. **Inscription ou réinscription, pas les deux** **[AMÉLIORATION]**. La référence ne le précise pas : une école qui
   demandait les deux à tous les réclamait tous les deux au même élève. Désormais la réinscription est pour qui était
   déjà inscrit dans l'école une année précédente ; l'inscription pour les autres. Sans frais de réinscription chiffré
   cette année-là, l'inscription se demande à tous **[HYPOTHÈSE]**.
7. **La première année**, le moteur ne connaît pas les anciens élèves : tous sont nouveaux. L'écran prévient.
8. **Réductions** : en pourcentage ou en francs, valeur facultative ; en retirer une garde celles accordées (D64).
9. **Modes de paiement** : au moins un ; l'écran dit lesquels demandent un numéro (D65).
10. **En cas d'impayé** : sans règle, rien n'est bloqué ; l'application n'exclut jamais d'elle-même (D68, D-032).
11. **Deux postes à la fois** : ce qui a changé entre-temps se relit avant d'être écrasé ; rien n'est posé deux fois.
12. **Pas fait** : corriger d'un coup le montant des élèves déjà inscrits ; il se corrige élève par élève
    (« Frais de l'élève »).

## D-099 · 2026-12-28 · VALIDÉE (2026-12-29, porteur du projet) — l'écran « Règles de conduite » (B40)
Règles préalables (fiche écrite avant le code) : D112 à D122, D-008, D-042, D-043, D-064, D-076, D-091, D-098.
1. **Quatre cartes** : les fautes, les sanctions, quand prévenir la direction, la note de conduite. L'année se
   choisit pour les deux dernières ; une année close se lit seulement. Sans année, fautes et sanctions se préparent.
2. **Une liste proposée**, jamais imposée (D-042, point 10), fautes et sanctions chacune par son bouton. Elle ne se
   propose qu'à une liste vide ; ce que l'école avait retiré revient sous le nom qu'elle lui avait donné.
3. **Tout se déclare par son nom** ; le code se déduit et ne se voit pas. Le même nom deux fois : refusé ; retiré, il
   est remis.
4. **Une faute** a un genre et une gravité (D113). Les incidents déjà notés prennent les nouveaux : l'écran le dit.
5. **Une sanction** a une des huit formes de D115, qui fixe qui la prononce (D116) ; l'écran nomme ces fonctions. Les
   châtiments corporels restent impossibles (D112). Déjà prononcée, sa forme ne change plus.
6. **Ce que la famille voit d'une sanction est fixé le jour où on la prononce** **[AMÉLIORATION]**. Avant, rendre
   visible un type montrait aussi les anciennes sanctions, dont le motif était écrit pour l'école ; le cacher faisait
   disparaître celles que la famille connaissait. Portail, bulletin, message et recours suivent tous cette règle.
7. **Prévenir la direction** (D119) : pour un genre, une faute précise ou toutes, dans la période ou l'année, de 1 à
   100 fois **[HYPOTHÈSE]** ; l'écran dit combien d'élèves y sont aujourd'hui **[AMÉLIORATION]**. L'application
   signale, elle ne sanctionne jamais (D112).
8. **Note de conduite** (D118) : aucune, écrite sur le bulletin, ou comptée avec un coefficient. Évaluation manquée
   pendant une exclusion : ne compte pas, ou absence (D122). Sanctions sur le bulletin : oui ou non (D120). Les
   bulletins déjà faits ne changent pas (D43) ; des notes déjà saisies sont gardées, et l'écran prévient.
9. **L'année suivante reprend ces réglages** (référence, `_reprendre_les_reglages` : oublié chez nous, E-153) et les
   alertes **[AMÉLIORATION]**, sauf celles d'une faute retirée.
10. **Deux postes à la fois** : ce qui a changé entre-temps se relit avant d'être écrasé.
11. **Les élèves signalés** dans « Incidents » et « Sanctions » : une ligne par élève, même pour plusieurs alertes ;
    cinq visibles, les autres à la demande **[AMÉLIORATION]**.

## D-100 · 2026-12-29 · VALIDÉE (2026-12-29, porteur du projet) — l'écran « Messages automatiques » (B41)
Règles préalables (fiche écrite avant le code) : D52, D68, D120, D127, D130 à D132, D138, D168 à D170, D-008, D-034,
D-038, D-039, D-040, D-064, D-098, D-099.
1. **Trois cartes** : quand prévenir, SMS et heures, textes prêts. L'année se choisit ; une année close se lit seulement.
2. **Tout est éteint au départ** (D131). Un bouton allume les quatre messages les plus utiles **[AMÉLIORATION]** ; ensuite
   un interrupteur par message. Seul ce qui arrive après l'allumage est annoncé (D-039).
3. **L'école n'écrit qu'un texte par message** ; le moteur tient les modèles par canal (D138). Un texte plus court pour le
   SMS est possible. Changer un texte ne change pas celui d'une autre année.
4. **L'aperçu** montre ce que la famille lira et le nombre de SMS, avec un élève inventé **[AMÉLIORATION]**.
5. **La boîte de réception est toujours servie** (D132) ; SMS, WhatsApp et e-mail s'ajoutent. L'écran dit quand il manque
   du crédit (D130). **Aucun fournisseur réel n'est encore branché** (D-040, point 5) : rien ne part vraiment dehors.
6. **Le SMS part tel que l'école l'a écrit** (D168), sauf les accents que l'alphabet des SMS n'a pas, retirés quand cela
   économise un SMS (« Aïssatou » → « Aissatou ») **[ADAPTATION]**. Cela remplace le double coût « tel quel et sans
   accents » de D-038 dans « Écrire aux parents ».
7. **Le seuil d'absences s'annonce** (D52), une fois par élève et par période ; il manquait. Le message n'est pas retiré si
   des absences sont justifiées ensuite **[HYPOTHÈSE]**.
8. **Durée de validité proposée** : 48 heures pour absence, retard, départ et séance, 7 jours pour le reste
   **[HYPOTHÈSE]**. Passé ce délai, l'envoi dehors est abandonné ; la boîte de réception garde le message.
9. **L'année suivante reprend les messages allumés** (référence) : c'était à faire à la main.
10. **Éteindre un canal** dit combien de messages s'en servaient ; ils restent dans la boîte de réception.
11. **Deux postes à la fois** : ce qui a changé entre-temps se relit avant d'être écrasé.
12. **Pas fait** : brancher un vrai fournisseur de SMS (choix et contrat à venir) ; le compte propre d'une école.

## D-101 · 2026-12-29 · VALIDÉE (2026-12-29, porteur du projet) — l'écran « Suivi des envois » (B42)
Règles préalables (fiche écrite avant le code) : D129 à D132, D136, D168, D-008, D-038, D-039, D-040, D-064, D-072, D-100.
1. **Un état par destinataire**, calculé par la base (vue `suivi_destinataire`) : lu, parti, en attente, dans sa boîte,
   n'en veut pas, pas joint, annulé. Rien de nouveau n'est stocké.
2. **« Lu » l'emporte** (D132) : qui a ouvert le message dans sa boîte est informé, même si le SMS a échoué. Sans compte, la
   boîte ne compte pas : « ne peut pas encore le lire » (référence, 0.26).
3. **Un refus des messages automatiques n'est pas un échec** (D131) : il se montre à part.
4. **La raison est dite** pour chaque canal essayé, et un bouton ouvre la fiche de l'élève pour corriger le numéro
   **[AMÉLIORATION]**. Rien ne repart tout seul après la correction : on écrit de nouveau.
5. **Trois cartes** (tous, en attente, pas joints), recherche par mots, écrits ou automatiques, période, pages (D-064).
   Les 30 derniers jours d'abord **[HYPOTHÈSE]**.
6. **Le crédit** de chaque canal : reste, partis en 30 jours, dernier achat. Épuisé, « Aujourd'hui » alerte la direction
   (D130) : cette alerte manquait. Le crédit d'un canal éteint reste montré.
7. **Annuler** un message écrit à la main se fait d'ici, avec une question ; un SMS parti ne se rattrape pas (D-038). Un
   message automatique se retire quand son fait disparaît (D-039).
8. **Corrigé en route** : un canal éteint emportait encore ce qui l'attendait (contraire à D-100, point 10 ; E-164) ; un
   message périmé avant de partir restait ouvert pour toujours (E-165).
9. **Pas fait** : renvoyer un message en un geste ; brancher un vrai fournisseur (D-040, point 5). Les essais utilisent un
   fournisseur simulé.

## D-102 · 2026-12-29 · VALIDÉE (2026-12-29, porteur du projet) — l'écran « Demandes des parents » (B43)
Règles préalables (fiche écrite avant le code) : D51, D53, D58, D77, D78, D79, D117, D120, D129, D-008, D-034, D-036, D-039,
D-042 (point 7), D-064, D-071, D-074.
1. **La plus ancienne d'abord** (D-036), avec l'élève, qui demande et son numéro d'aujourd'hui. Trois cartes : à traiter,
   en retard (3 jours ou plus **[HYPOTHÈSE]**), terminées.
2. **Répondre et appliquer en un geste** (D78, D-036), avec les droits de la personne. Qui n'a pas le droit d'appliquer lit
   qui peut le faire, et ne refuse pas non plus à sa place **[HYPOTHÈSE]** ; il peut dire « Je m'en occupe ».
3. **Un message** ne s'accepte pas et ne se refuse pas : on y répond, ou « Lu, rien à répondre ». Le message automatique
   ne dit plus « Demande acceptée » à qui posait une question.
4. **L'école choisit le motif de l'absence** quand le parent ne l'a pas donné, ou le corrige.
5. **Le délai se compte jusqu'au jour où le parent envoie**, pas jusqu'au jour où l'école lit **[ADAPTATION de D51,
   cohérente avec D-036, point 5]** : une réponse tardive de l'école ne pénalise plus la famille. Ce que l'école décide
   elle-même dans « Absences à suivre » ne change pas.
6. **Déjà fait** : absence déjà justifiée, numéro déjà noté, sanction déjà annulée. On le dit à la famille, rien n'est
   réécrit. **Appel corrigé** : la demande suit l'absence du même jour s'il en reste une, sinon elle est sans objet
   (`absence_visee`).
7. **Numéro changé** : un WhatsApp noté au même ancien numéro suit **[AMÉLIORATION]**.
8. **Période clôturée** : l'écran le dit avant, on rouvre la période (D51) ou on explique le refus.
9. **Deux années ouvertes** : les demandes de l'année suivante se voient aussi, ici et sur « Aujourd'hui ». Avant de
   clôturer une année, l'école est prévenue des demandes encore sans réponse ; après, on n'y répond plus.
10. **Une réponse longue** ne part pas en plusieurs SMS : le SMS prévient, le texte est au portail.
11. **« Absences à suivre »** ouvre la demande de l'élève.
12. **Pas fait** : le portail des parents n'a pas encore d'application (D-035) ; les essais utilisent des demandes
    simulées.

## D-103 · 2026-12-29 · VALIDÉE (2026-12-29, porteur du projet) — l'écran « Ma boîte » (B44)
Validée « si c'était prévu comme ça », condition vérifiée dans la référence : les points 1, 2, 3, 4 et 7 y étaient prévus ; le point 8 suit D-064, déjà
validée ; les points 5 et 6 sont des ajouts, confirmés ensuite.
Règles préalables (fiche écrite avant le code) : D129, D132, D136, D-008, D-038, D-056, D-064, D-101.
1. **Tout le personnel a sa boîte** (D132), sans permission, et n'y voit que ce qui lui est adressé : à tout le personnel,
   ou aux enseignants. Le plus récent d'abord, avec qui l'écrit et à qui.
2. **Ouvrir un message le marque lu**, et rien d'autre : l'école s'y fie dans « Suivi des envois » (D-101). Il n'y a donc pas
   de bouton « tout marquer comme lu ». Prévu : « L'ouvrir, c'est l'avoir lu » (application des familles de la référence).
3. **On n'y répond pas** (D129, D-038 : sens unique ; la référence écarte aussi la messagerie interne au personnel : « les
   annonces à sens unique suffisent pour commencer »).
4. **Retiré par son auteur**, un message quitte la boîte, même lu (D-038). Qui l'avait encore sous les yeux lit « Ce message
   a été retiré par l'école. »
5. **Qui écrit au personnel a déjà lu son message** : il le retrouve dans sa boîte, sans rien à ouvrir **[AMÉLIORATION]**.
6. **Une année clôturée n'attend plus rien** : ses messages se lisent toujours, mais ne comptent plus « à lire », ni ici, ni sur
   « Aujourd'hui », ni au portail des parents **[AMÉLIORATION]** (la référence ne montre que l'année choisie).
7. **Une seule fois** : écrit à la fiche d'un enseignant et à son compte relié plus tard, un message n'apparaît qu'une fois et
   s'ouvre en une fois.
8. Deux cartes (tous, à lire), recherche dans l'objet, le texte et le nom, pages (D-064). Dans « À lire », ce qu'on vient
   d'ouvrir reste sous les yeux.
9. **Pas fait** : écrire à une seule personne du personnel (D128 ne le prévoit pas) ; répondre.

## D-104 · 2026-12-29 · VALIDÉE (2026-12-29, porteur du projet) — le thème de l'application change (tous les écrans)
Demande du porteur du projet : son responsable trouve le design bon, mais « trop Ai-look » ; il préfère le thème et le style
de son autre projet, `alciz224/my-tanstack-app` (guide `THEME_STYLE_GUIDE.md`, thème « Academic Blue »).
Règles préalables (fiche écrite avant le code) : D-007, D-008, D-053, D-056, D-059 (point 6), D-064 (point 2), D-087.
1. **Remplace la charte de D-059 (point 6) et la carte active de D-064 (point 2)** : plus de dégradé (le logo seul), plus de
   cercles ni de reflets, plus de cartes qui se soulèvent. Couleurs pleines, bordures fines, titres simples.
2. **Les couleurs du modèle** : bleu `#1d44a3` pour l'action et l'endroit où l'on est, fond bleu très pâle, cartes blanches ;
   sarcelle (information), vert (fait), ambre (attention), rouge (alerte). Un texte en couleur prend une teinte un peu plus
   foncée que le modèle, pour rester lisible **[ADAPTATION]**.
3. **Le cadre du modèle** : menu clair à gauche, l'écran ouvert en bleu plein ; barre fine en haut avec l'endroit où l'on est,
   le bouton clair ou sombre et le profil. « Se déconnecter » passe du bas du menu au profil. Le nom de l'école reste
   visible quand le menu défile.
4. **Clair ou sombre** : le bureau suit l'ordinateur ; le bouton change ce poste, et le choix reste après une relance. Réglage
   d'apparence gardé sur le poste : le moteur ne le connaît pas (D-008). Revenir à ce que montre l'ordinateur efface le choix.
5. **Le papier reste blanc** : bulletins, reçus et arrêtés s'impriment en clair, même d'un poste en sombre ; le bulletin à
   l'écran reste une feuille blanche (D-087).
6. **Lisible partout** : chaque texte a un contraste d'au moins 4,5 (3 pour un grand titre), contrôlé à chaque capture du
   parcours, en clair et en sombre. Un frais ou un cours annulé est gris et barré, plus jamais transparent.
7. **Petite fenêtre** : à 1 024 pixels, la plus petite taille permise, rien ne déborde et aucune carte ne coupe son contenu ;
   contrôlé aussi. À la caisse, le paiement passe alors sous le compte de l'élève (E-180).
8. **Vieux postes** : couleurs écrites en hexadécimal, le composant web de Windows 7 et 8 ne lisant pas celles du modèle.
   Aucune dépendance nouvelle : on reprend l'apparence, pas la pile (D-007).
9. **Pas repris du modèle** : le bandeau violet en dégradé de sa page d'accueil (contraire à son propre guide, et c'est ce que
   le responsable reproche), le bouton FR/EN (tout est en français), les animations.
10. **Corrigé en route** : les boutons « Fille / Garçon » de l'inscription étaient abîmés depuis B41 (E-179).
11. **L'icône de l'application installée** prend les couleurs du logo (elle était verte).
12. **Les composants du modèle** (question du porteur du projet : « Tu as vérifié d'autres pages ? » ; ses 53 pages ont été
    revues une à une, E-183) :
    - l'action principale est un bouton bleu plein en haut à droite, au lieu d'une barre en pointillés au bas de la liste ;
    - une fiche à créer ou à changer s'ouvre dans une **fenêtre** à en-tête bleu, au-dessus de la liste qui reste en place.
      Échap et la croix ferment ; un clic à côté ne ferme rien, pour ne pas perdre ce qui est écrit **[AMÉLIORATION]** ;
    - les rubriques d'un écran sont des **onglets** ; deux à quatre choix qui s'excluent tiennent en une seule pièce ;
    - des **barres** : places d'une classe, part payée d'un frais, moyenne d'une matière. Le moteur donne la part et la
      phrase, l'écran dessine (D-008) ; sans salle connue, pas de barre ; au-delà des places, signalé, jamais refusé (D97) ;
    - une **couleur par famille de matières** dans l'emploi du temps **[ADAPTATION]** : cinq teintes et un gris. Le modèle en
      met une par matière ; à treize, plusieurs se confondent. Celles-ci se distinguent toutes, daltoniens compris (mesuré).
      Le nom reste écrit ; un conflit ou une annulation garde sa couleur d'alerte ;
    - la **fiche de l'élève** : carte d'identité en tête, « Actions rapides » à droite.
13. **Ce qui vient d'être fait reste sous les yeux**, même en bas d'une longue liste, et se ferme d'une croix (E-181). Il ne
    disparaît pas tout seul comme dans le modèle : on peut l'avoir manqué **[AMÉLIORATION]**. Un refus vient lui aussi sous les
    yeux. Dans une longue fenêtre, les boutons restent en bas.
14. **Retirer ou annuler est en rouge**, le lien et sa confirmation (E-182). Le mot de passe se relit d'un geste, à la connexion.
15. **Pas repris du modèle non plus** : les menus « ⋮ » qui cachent les actions, l'inscription en plusieurs étapes (une page
    suffit), l'anneau en graphique, les bandeaux vert, rose et violet.

## D-105 · 2026-12-29 · VALIDÉE (porteur du projet, 2026-12-29) — l'écran « Examens blancs » (B45)
Règles préalables (fiche écrite avant le code) : D32, D33, D43 à D45, D109, D110, D134, D139, D140, D-008, D-047, D-048, D-061,
D-064, D-080, D-086, D-104. Les examens nationaux restent hors du système : on n'attend que leurs résultats.
1. **Trois temps**, dits sur chaque carte : en préparation, notes à saisir, publié. Une session porte toujours son cycle, son
   niveau, sa période et ses dates (D-061, D-086).
2. **Créer en une fenêtre** : le niveau, un nom proposé (« CEE blanc n°1 »), les dates, et si l'examen compte dans les moyennes.
   La période se déduit des dates (D-047). Sans poids au calendrier, « compte » est fermé, avec la raison et où le régler.
3. **Toutes les épreuves d'un coup [AMÉLIORATION]** : une par matière du programme, avec son coefficient. Les plus gros
   coefficients d'abord, réparties sur les jours ouverts **[HYPOTHÈSE]** ; l'école retouche ensuite le jour, l'heure, le
   coefficient, la note maximale et le correcteur.
4. **Signalé, pas refusé** : deux épreuves en même temps, une épreuve un jour sans cours. Un jour posé pour un examen n'est pas
   un jour fermé.
5. **Modifier tant que c'est en préparation [AMÉLIORATION]** : la session et chaque épreuve. Repoussée sans changer de durée,
   ses épreuves suivent d'autant ; sinon, celle qui tombe dehors va au jour le plus proche. Le niveau ne change qu'une fois les
   épreuves retirées : elles suivent son programme.
6. **Ce qui empêche de lancer se voit avant** (D139) : les classes sans enseignant, avec le bouton qui mène à l'étape « Enseignants »
   de l'emploi du temps.
7. **Défaire un lancement [AMÉLIORATION]** : « Revenir en préparation », tant qu'aucune note n'est saisie. Les feuilles vides se
   retirent ; on les retrouve en relançant. Dès la première note, ce n'est plus possible (`SESSION_NOTEE`, en base).
8. **Le correcteur désigné trouve ses feuilles** (D134) dans « Saisir des notes », sous « Examens blancs à corriger », et sur
   « Aujourd'hui ». L'enseignant de la classe lit alors les notes sans les changer, et on ne lui réclame rien. Une classe sans
   élève n'a pas de feuille à remplir.
9. **Publier même s'il manque des notes** : le nombre qui manque est dit avant, et ce que cela change. Rouvrir annule les
   résultats, qui restent gardés (D-047). Une fois publié, l'examen n'attend plus rien, nulle part : ni « Aujourd'hui », ni
   « Moyennes de la classe », ni la clôture. Une matière qui n'a que lui, sans qu'il compte, dit « Aucune évaluation ne compte
   encore dans la moyenne ».
10. **Avant la publication, la famille ne voit rien** : ni le résultat (D-047, point 8), ni la note d'une épreuve
    **[AMÉLIORATION]**, qui paraissait jusqu'ici dès sa saisie. Rouvrir les cache de nouveau. Les notes ordinaires, elles,
    paraissent toujours dès leur saisie.
11. **La note suit l'élève** (D33) : composé en CM2 A puis passé en CM2 B, il garde sa note, sa moyenne et son rang. Un départ
    après la publication ne refait pas le classement des autres.
12. **La liste à afficher [AMÉLIORATION]** : rang, nom, classe, moyenne, mention ; toute la session ou une classe, le rang
    restant celui de la session. Une longue liste passe d'une page à l'autre sans couper une ligne, l'en-tête répété.
13. **Pas fait** : l'anonymat des copies (écarté par la référence, § 19) ; imprimer le calendrier des épreuves ; les feuilles du
    correcteur sur les téléphones ; une feuille pour une classe ouverte après le lancement (l'écran le signale).

## D-106 · 2026-12-29 · VALIDÉE (porteur du projet, 2026-12-30) — l'écran « Résultats des examens nationaux » (B46)
Règles préalables (fiche écrite avant le code) : D34, D107, D108, D111, D147, D-008, D-023, D-048, D-061, D-064, D-088, D-089,
D-104. L'examen n'est pas de l'école (D-048) : aucun mot de candidature, de centre à choisir ni d'épreuve à organiser. On
attend la liste officielle, on la recopie.
1. **Cocher les noms de la liste, donner la date, confirmer.** Rien d'autre n'est exigé. L'élève passe au niveau suivant, même
   si l'année est clôturée. Ce que fait le geste est dit avant.
2. **Le relevé se recopie ensuite, si on veut** : moyenne, mention, numéro, centre, référence, notes. Les épreuves sont déjà
   écrites : celles du relevé recopié avant, sinon les matières du programme **[AMÉLIORATION]**. Une ligne sans note n'est pas
   gardée. Corriger garde la trace (D-048, point 5).
3. **« Non admis » en un geste [AMÉLIORATION]**, pour les seuls élèves cochés : ils redoublent. Il faut le droit de décider
   (`decision.gerer`) ; la personne qui recopie la liste ne l'a pas forcément. Retrouvé plus tard sur une liste, un élève peut
   encore devenir admis.
4. **Chaque geste a son retour** : retirer un relevé, « Remettre en attente ». Refusé seulement si l'élève est déjà réinscrit.
   Cela ajoute au point 7 de D-048 un troisième passage permis dans une année clôturée : redouble → en attente d'examen.
5. **La série après le BEPC [AMÉLIORATION]** : donnée pour tous les cochés, ou plus tard, sans rouvrir le relevé. Une carte
   « À compléter » garde ces élèves tant qu'elle manque.
6. **Résultat reçu avant les décisions** : il est gardé, et « Décisions de fin d'année » propose alors « admis ». Rien n'est
   décidé d'office (D-023).
7. **Admis par l'école avant l'examen** : l'élève reste admis, avec la phrase « pas encore sur la liste officielle ». Le cocher
   ajoute son résultat sans toucher à la décision.
8. **L'année où des élèves attendent s'ouvre d'elle-même** ; l'année en cours, à partir de deux mois avant sa fin
   **[HYPOTHÈSE]**. « Aujourd'hui » compte ces élèves une fois l'année finie, et tombe à zéro **[AMÉLIORATION]**.
9. **La fiche de l'élève montre son résultat** (D108) : « Admise au CEE · Bien », jamais la moyenne.
10. **La liste des admis à afficher [AMÉLIORATION]** : nom, classe, mention. Seuls y sont ceux de la liste officielle ; la
    moyenne n'y est pas.
11. **Une date à venir est refusée** par cet écran ; une date avant le début de l'année aussi.
12. **Pas fait** : importer la liste depuis un fichier ; message aux familles (D-048, point 8) ; relevé d'un élève venu d'une
    école hors de la plateforme (D-048, point 6).

## D-107 · 2026-12-30 · VALIDÉE (porteur du projet, 2026-12-30) — l'écran « Préparer l'année » (B47)
Règles préalables (fiche écrite avant le code) : D-057 point 3, D90, D34, D96, D-008, D-018, D-044, D-056, D-080, D-089, D-090,
D-104. L'assistant lit ce qui existe et se coche seul ; il ne fait rien lui-même et ne bloque rien (D-057, inchangé).
1. **Des étapes dans l'ordre, par chapitres** : l'école, l'année, les classes, les enseignants, les frais, les élèves, la
   rentrée. Un seul bouton « Continuer ». **Change D-057 point 3** : seize étapes au lieu de quatorze (jours sans cours et emploi
   du temps, dont les écrans existent maintenant), et une dix-septième, « Clôturer l'année d'avant », quand il y en a une.
2. **Il suit l'année qu'on prépare** (D90) : celle qui n'a pas encore démarré ; sinon, dès deux mois avant la fin de l'année en
   cours **[HYPOTHÈSE]**, la suivante, à ouvrir. L'autre année reste à un clic.
3. **Trois états** : faite, à faire, **en attente**. Une étape en attente dit ce qui vient avant (« Après les périodes. », « Après
   la clôture de 2026-2027. ») et ne s'ouvre pas **[AMÉLIORATION]**.
4. **Facultatif** : jours sans cours, emploi du temps, frais, modes de paiement, postes et téléphones **[HYPOTHÈSE]**. « Continuer »
   passe d'abord par l'essentiel.
5. **Chacun ses étapes [AMÉLIORATION]** : une étape s'ouvre si la personne peut la faire ; sinon « Autre compte ».
6. **Chaque étape ouvre le bon endroit** : l'année, la rubrique, et pour ouvrir, clôturer ou démarrer, la fenêtre du geste. En
   haut de l'écran ouvert, « ← Préparer l'année » ramène à la liste **[AMÉLIORATION]**.
7. **Ce qui coche** : les périodes quand chaque cycle en a ; le programme quand chaque niveau qui a une classe en a un ; les
   enseignants quand chaque classe en a au moins un (les matières qui manquent sont dites, sans retenir) ; les élèves quand tous
   ceux de l'an dernier sont réinscrits, ou un mois après la rentrée (D-044, D-089).
8. **La carte d'« Aujourd'hui »** compte ce que la personne peut faire maintenant et nomme l'étape suivante. L'année démarrée,
   le facultatif n'est plus réclamé : la carte tombe à zéro. Elle n'est importante que si l'année n'a pas démarré et que celle
   d'avant est finie.
9. **Pas fait** : importer une liste d'élèves (écran suivant ; l'étape y mènera).

## D-108 · 2026-12-30 · VALIDÉE (porteur du projet, 2026-12-30, avec le point 11) — l'écran « Importer une liste » (B48)
Règles préalables (fiche écrite avant le code) : Q5, D-027 (contrôler puis importer, le fichier fait foi), D19, D20, D34, D63, D85, D94,
D96, D97, D143, D146, D-008, D-018, D-064, D-065, D-104, D-107 point 9.
1. **Le fichier tel que l'école l'a** **[AMÉLIORATION]** : Excel (.xlsx, .xls), LibreOffice (.ods) ou CSV ; un titre au-dessus du
   tableau, des lignes vides, une ligne « Total », le nom et le prénom dans une colonne, « 12 mars 2015 à Kindia », « 7ème
   année A », deux téléphones dans une case. Une feuille par classe : on passe de l'une à l'autre. 5 Mo et 5 000 élèves au plus.
2. **Rien n'est écrit avant la confirmation** (D-027). L'écran dit ce qu'il a compris : les classes du fichier et où elles vont, les
   colonnes lues, chaque élève avec son numéro de ligne dans le fichier, ce qui manque d'abord.
3. **On corrige sur place** **[AMÉLIORATION]** : une case, une classe pour toutes ses lignes, « Fille » ou « Garçon » d'un toucher ;
   « Laisser de côté » pour une ligne. Seuls le nom, le prénom, le sexe et le niveau sont exigés ; le reste est signalé. Les
   lignes à corriger n'empêchent pas d'inscrire les autres : on les reprendra avec le même fichier. Aller voir un autre écran ne
   perd pas les corrections ; elles s'oublient à la déconnexion.
4. **Un élève que l'école connaît garde sa fiche et son matricule** (D19, D85). Même nom et même date de naissance, ou même nom et
   même matricule : c'est lui. Il manque une date : l'écran demande « Est-ce le même élève ? » (D94). Sa fiche se complète, sans
   rien changer de ce qu'elle dit déjà. Au même niveau que l'an dernier, il redouble (D34). S'il doit de l'argent d'une année
   passée et que l'école bloque la réinscription, c'est dit avant (D143). **Change D-027** : l'import créait une seconde fiche.
5. **Relire le même fichier n'inscrit personne deux fois** : ceux qui y sont déjà sont mis de côté.
6. **Classe facultative** (D96) : l'élève est placé si la classe existe, s'il a un contact (D146) et si la personne a le droit de
   répartir ; sinon il est inscrit à son niveau, et c'est dit avant.
7. **Annuler une liste** **[AMÉLIORATION]** : tant que rien n'est payé ni noté, on retire d'un geste ceux qu'elle a amenés, avec leurs
   frais et leurs contacts. Celui qui a payé, qui a une note, une absence, un dossier, ou qui est parti reste, et il est nommé. La
   fiche d'un élève déjà connu avant la liste ne s'efface pas. Les matricules ne resservent pas.
8. **Où on y arrive** : le menu, « Inscrire un élève », et l'étape « Inscrire les élèves » de « Préparer l'année » quand l'école n'a
   pas encore d'année passée dans le système.
9. **Lectures du fichier** (proposées comme hypothèses, validées) : « 1ère année » à « 6ème année » = CP1 à CM2 ; un nom en
   capitales est le nom de famille dans une colonne « Nom et prénom », sinon on suit l'ordre du titre ; le père ou la mère du fichier est aussi le contact
   de l'élève s'il n'y a pas de tuteur.
10. **Pas fait** : importer des enseignants ou des notes ; glisser le fichier dans la fenêtre (un bouton suffit) ; garder le fichier
    (l'école ne garde que son nom et la liste des élèves venus avec).
11. **La 13ème année est toujours la Terminale** (remarque du porteur du projet à la validation : « 13ème doit toujours être
    terminale »). Dans une liste, toute écriture la donne : « 13 », « 13e », « 13ème année SM », « Tle 13ème », « 13ème (Terminale)
    SM ». **Elle s'écrit « Tle »** (précision du porteur du projet : « 13ème en Tle ») : les classes proposées s'appellent
    « Tle SM A », et une classe nommée « 13ème année SM A » s'enregistre « Tle SM A ». Une classe d'un autre niveau ne peut pas
    s'appeler « 13ème… » (`TREIZIEME_HORS_TERMINALE`). « 12ème et 13ème » dans une même case : la personne choisit.

## D-109 · 2026-12-30 · VALIDÉE (porteur du projet, 2026-12-30) — l'écran « Départs et exeats » (B49)
Règles préalables (fiche écrite avant le code) : D21, D22, D25, D26, D33, D68, D156, D-008, D-032, D-041, D-044, D-045, D-046, D-064,
D-104.
1. **Une seule question : « Que se passe-t-il ? »** L'élève part dans une autre école (un exeat), il arrête l'école, ou il change
   d'école l'an prochain (rien ne change ici : on remet sa fiche et sa décision, D-046 point 5). L'écran ne montre que ce qui est
   possible pour lui.
2. **À décider** (D156) : ceux qui manquent depuis plus de jours d'appel que l'école n'en a fixé. Rien ne se fait seul. L'écran
   propose le dernier jour où l'élève était là, ou son jour d'entrée s'il n'est jamais venu, donne le contact à appeler, et dit
   si ses absences sont justifiées. Une carte d'« Aujourd'hui » y mène **[AMÉLIORATION]**.
3. **L'exeat s'imprime** : l'école, l'élève, sa naissance, ses parents, sa classe, son dernier jour, le code, les signatures **[HYPOTHÈSE :
   la présentation du papier]**. Le dossier s'enregistre dans un fichier (clé USB) ; si l'école est reliée au cloud, le code
   suffit. L'écran dit ce que le dossier contient ; jamais les tuteurs, l'argent ni la discipline (D-044, D25).
4. **Ce qui a été marqué après le dernier jour ne part pas** **[AMÉLIORATION]** : un départ se note souvent des semaines après ; les
   absences et les notes d'après cette date restent ici et ne suivent pas l'élève dans la nouvelle école.
5. **Un arrêt noté se reprend** **[ADAPTATION de D22]** : D22 dit « pour un retour, réinscrire ». On peut maintenant annuler un arrêt,
   par erreur ou parce que l'élève revient : il retrouve sa classe, ses notes, ses absences et ses frais. Réinscrire reste possible.
6. **Un exeat après coup** **[AMÉLIORATION]** : un élève qui a arrêté, ou qui est exclu, peut demander son exeat plus tard ; il porte le
   jour où il est parti. L'exclu reste « exclu » ici **[HYPOTHÈSE]**, et l'exclusion elle-même se prononce toujours en discipline.
7. **Une dette ne retient pas un exeat** (D-032, D68) : l'écran dit ce qui reste à payer, il n'empêche rien **[HYPOTHÈSE]**.
8. **Pourquoi il est parti** (`inscription.motif_sortie`, facultatif) reste au secrétariat et à la direction : le téléphone d'un
   enseignant reçoit la date, pas le motif.
9. **Entre deux années**, l'écran montre la dernière année close : c'est en août que les familles viennent chercher un dossier
   **[AMÉLIORATION]**. On imprime et on enregistre ; on n'annule plus rien (D-045 point 4).
10. **Qui** : l'exeat, `transfert.gerer` ; l'arrêt et « À décider », `eleve.gerer`. L'écran s'ouvre avec l'un des deux.
11. **Dépendance** : `tauri-plugin-dialog` 2 (coquille seulement), pour la fenêtre « Enregistrer sous » de Windows et de Linux. Sans
    elle, le fichier irait toujours au même dossier, sans choisir la clé USB. Le fichier est écrit jusqu'au disque avant que
    l'écran dise « enregistré ».
12. **Pas fait** : recevoir un élève transféré (écran suivant) ; un modèle d'exeat propre à chaque école ; prévenir la famille par
    message.

## D-110 · 2026-12-30 · VALIDÉE (porteur du projet, 2026-12-30) — l'écran « Recevoir un élève transféré » (B50)
Règles préalables (fiche écrite avant le code) : D17, D25, D26, D33, D34, D96, D143, D-018, D-044, D-045, D-046, D-063, D-064, D-104, D-109.
1. **Une question : « Que remet la famille ? »** Le fichier du dossier (clé USB, téléphone), le code de l'exeat (si l'école est reliée au
   cloud), ou un papier, ou rien encore. L'écran reconnaît seul un exeat et un dossier de fin d'année (D-046 point 5).
2. **Voir avant d'enregistrer.** Qui est l'élève, d'où il vient, ce que le dossier apporte, ce qui ne comptera pas ici (matière hors du
   programme, trimestre déjà fini). Rien n'est écrit avant l'accord. Un fichier abîmé, retouché de travers, trop récent, ou d'une
   autre nature est refusé avec ce qu'il faut faire **[AMÉLIORATION]**.
3. **L'élève arrivé sans son dossier commence tout de suite** (D-044 point 5, resté sans écran) : on l'inscrit comme un nouvel élève. Quand le
   dossier arrive, l'écran demande « Déjà dans l'école ? » et montre l'élève qui lui ressemble ; une personne décide. Le dossier rejoint
   alors son inscription : sa classe, ses frais et son matricule ne changent pas ; ses notes d'avant comptent, sauf dans un
   bulletin déjà fait **[AMÉLIORATION]**.
4. **Le premier jour proposé est aujourd'hui**, jamais avant le jour de l'exeat **[ADAPTATION de D-045 point 6]** (qui proposait le jour de
   l'exeat) : on reçoit l'élève le jour où il arrive. Il se change.
5. **Un exeat de l'an passé se reçoit** **[ADAPTATION de D-045 point 6]** (qui le refusait) : la famille est venue en juillet, l'élève
   arrive en octobre. Ses notes se lisent dans le dossier et ne comptent pas cette année ; on choisit son niveau.
6. **La personne à appeler peut attendre** (D25 : elle se saisit ici). La fiche dit ce qui manque : son contact, puis sa classe, à la
   répartition (D96). Sans contact, pas de classe (règle déjà en place).
7. **« Ajouter un contact »** existe maintenant aussi sur la « Fiche de l'élève » **[ADAPTATION de D-063 point 4]** (fiche en lecture seule).
   Sans lui, un élève inscrit sans contact ne pouvait plus entrer dans une classe depuis l'application.
8. **Un dossier reçu par erreur se retire en entier** **[AMÉLIORATION]** (D-045 point 7 : rien de reçu ne se modifie ; cela reste vrai).
   S'il avait rejoint un élève déjà là, l'élève reste. Sinon son inscription part aussi, sauf s'il a déjà payé, ou déjà des notes ou
   des absences ici. Tout reste tracé, et l'ancienne école voit son exeat de nouveau « à recevoir » **[HYPOTHÈSE]**.
9. **Le contrôle du cloud se lit** (D-046 point 2, resté sans écran) : « 19 dans ce dossier, 9 à l'ancienne école ». La direction dit
   « C'est vu », ou prend le dossier de l'ancienne école à la place. Une carte d'« Aujourd'hui » y mène **[AMÉLIORATION]**.
10. **Une dette d'une année passée ici** retient l'élève qui revient, comme une réinscription (D143). Une dette dans l'autre école ne
    regarde pas celle-ci : le dossier n'en parle pas (D-044 point 2).
11. **Qui** : `transfert.gerer` ; saisir un contact demande `eleve.gerer`.
12. **Pas fait** : rattacher un dossier tout seul au retour d'Internet (la personne redemande le code) ; noter l'ancienne école d'un
    élève venu avec un papier seulement ; corriger ou retirer un contact ; réunir deux fiches du même enfant dans le cloud ; un même
    exeat reçu par deux écoles hors ligne.

## D-111 · 2026-12-30 · VALIDÉE (porteur du projet : « Je veux rester avec ton idée ») — Svelte 5 pour le portail web des parents et des élèves
Rien n'est encore construit : les routes `/portail/…` du cloud existent (D-037), pas les écrans.
1. **Svelte 5 et TypeScript**, comme le bureau (D-059) : une seule technologie d'écran, le thème et une partie des composants repris, peu de
   code à télécharger pour un téléphone modeste (repère mesuré : l'interface du bureau, 48 écrans, 0,23 Mo compressée).
2. **Aucune règle métier dans le portail** : le moteur décide et écrit les textes (D-008).
3. **Écartés.** TanStack Start : son serveur ferait double emploi avec le cloud en Rust. React seul : plus répandu, bon choix si une équipe
   qui le connaît reprend le portail ; il ferait deux technologies d'écran à entretenir. Flutter web : plus lourd à ouvrir.
4. **Écart avec la référence, signalé** : scolaire-guinee (T3) avait retenu Flutter aussi pour le portail des familles. D-035 ne change pas :
   Flutter reste pour les téléphones des enseignants.
5. **À régler avant de coder** : le portail servi par le cloud lui-même (proposé) ; ce que le navigateur garde de la session sur un poste
   partagé (T20 de la référence) ; l'ajout à l'écran d'accueil du téléphone. Les écrans parents et élèves de `my-tanstack-app` servent
   d'idées de présentation, pas de code (D-104).
6. **Ordre proposé** : d'abord les deux derniers écrans du bureau ; « Comptes des parents » relie un parent à son enfant.

## D-112 · 2026-12-30 · VALIDÉE (porteur du projet, 2026-12-31) — l'écran « Fiches en double » (B51)
Règles préalables (fiche écrite avant le code) : D33, D61, D66, D91 à D95bis, D-018, D-020, D-032, D-033, D-063, D-064, D-098, D-104, D-110.
1. **Le logiciel propose, une personne décide** (D94). La liste montre les fiches au même nom avec un autre point commun, les presque
   sûres d'abord. Une carte d'« Aujourd'hui » y mène **[AMÉLIORATION]** : sans elle, personne n'irait voir.
2. **« Est-ce le même enfant ? »** Les deux fiches côte à côte : état civil, années, classes, notes, absences, contacts. Quand elles ne
   disent pas la même chose, on choisit (D94).
3. **Tout est dit avant de réunir** **[AMÉLIORATION]** : la place qui reste, ce qui disparaît, les frais, le matricule, les contacts, le
   compte. L'aperçu fait la vraie réunion puis la défait : il ne peut pas se tromper. Aucun montant n'est montré.
4. **Inscrit deux fois la même année : la ligne qui a le plus de notes reste** **[ADAPTATION de D-020]** (qui gardait d'abord celle qui a
   une classe). Les notes et les absences de l'autre ligne partent avec elle et ne comptent plus. Ses sanctions, ses incidents, ses
   dossiers reçus et ses contacts restent à l'enfant.
5. **L'argent** : un frais ne se paie qu'une fois ; ce qui est payé reste payé. **Payé sur les deux fiches** : l'école ne les réunit pas
   tout de suite, et l'écran dit quel reçu annuler et où l'encaisser de nouveau (un reçu ne bouge jamais, D66).
6. **Un ancien élève inscrit comme un nouveau** : il doit la réinscription à la place de l'inscription (D-098), sauf s'il l'a déjà payée.
7. **Deux fiches choisies à la main** **[ADAPTATION de D-020 : la fusion partait d'une paire proposée]** : « Ba » et « Bah » ne se
   proposent pas, « Comparer deux fiches » permet de les réunir. Deux dates de naissance différentes l'empêchent toujours (D95bis).
   Le même père ou la même mère au même numéro, écrit de deux façons, ne devient pas deux contacts.
8. **« Ce sont deux enfants » est retenu** (D94). La paire ne revient que si une fiche a changé et qu'un élément de plus concorde
   **[HYPOTHÈSE]**. On peut y revenir depuis la carte « Deux enfants », qui dit qui l'a décidé et quand.
9. **Une fiche qu'une autre école connaît** (dossier reçu, exeat remis) est celle qui reste **[ADAPTATION de D92]** ; si les deux le sont,
   l'école ne les réunit pas : c'est à l'administrateur de la plateforme. Même chose au cloud, si l'enfant est entre-temps inscrit dans
   une autre école sans que celle-ci le sache.
10. **L'ancien matricule mène encore à l'élève** **[AMÉLIORATION]** : une carte déjà imprimée le porte.
11. **C'est définitif pour l'école** (D93) : l'écran le dit et demande confirmation. La trace garde tout ce qui a bougé, pour que
    l'administrateur de la plateforme puisse défaire.
12. **Qui** : `eleve.fusionner_local`.
13. **Pas fait** : reprendre une à une les notes de la ligne qui disparaît ; corriger l'état civil d'un élève depuis sa fiche ; proposer
    seul les noms proches ou inversés ; défaire une réunion, et réunir deux fiches de deux écoles, au cloud.

## D-113 · 2026-12-31 · VALIDÉE (porteur du projet) — l'écran « Comptes des parents » (B52)
Règles préalables (fiche écrite avant le code) : D35, D72 à D77, D84, D-034, D-055, D-063, D-064, D-094, D-095, D-102, D-104, D-111 ; T19 de la référence.
1. **Une liste de personnes, pas de codes.** Les parents des élèves présents cette année, puis les élèves. Pour chacun : compte relié,
   sans compte, en attente du cloud, à recommencer (code refusé).
2. **D'abord le compte que la personne a déjà** (D77) : elle montre le code de son téléphone. **En secours**, l'école lui ouvre un compte
   et remet un code imprimé, à donner en main propre (D84). Dans les deux cas, il faut cocher « J'ai vu la personne ».
3. **Le nom de connexion est proposé par le logiciel** **[AMÉLIORATION]** : l'école, puis le téléphone du parent ou le matricule de l'élève.
   Deux parents au même téléphone ont chacun le leur. Sans code officiel, le nom de l'école est suivi de
   quatre chiffres à elle, pour que deux écoles hors ligne ne donnent pas le même.
4. **Un parent qui travaille à l'école garde son compte** (D35) **[AMÉLIORATION]** : proposé quand le numéro est le même, ou le nom quand
   l'un des deux n'a pas de numéro. Un même nom avec deux numéros : deux personnes.
5. **Papier ou mot de passe perdu : un nouveau code** **[AMÉLIORATION]**, seulement pour un compte que cette école a ouvert. L'ancien mot
   de passe ne marche plus et les téléphones connectés se ferment. Une personne qui a créé son compte elle-même utilise « Mot de passe
   oublié ». Un membre du personnel passe par « Personnel » : un secrétariat ne prend pas la main sur le compte de sa direction.
6. **Au cloud, le mot de passe choisi par la famille tient** (T19) : un nom corrigé à l'école, ou un vieux fichier de clé USB, ne
   l'efface pas et ne rend pas un vieux code valable. Une école ne touche pas à un compte qu'elle n'a pas ouvert.
7. **« Voit cet enfant »** se règle ici aussi (D75), avec `eleve.gerer`. Un compte qui ne montre aucun enfant est signalé
   **[AMÉLIORATION]**.
8. **Un code refusé par le cloud** se voit sur « Aujourd'hui » **[AMÉLIORATION]**, jusqu'à ce qu'on recommence ou qu'on y renonce.
9. **Détacher** enlève le compte de la fiche ; il reste à la personne. Ouvrir de nouveau reprend le compte que l'école avait ouvert.
10. **Le compte d'un élève transféré suit sa fiche** (D35) : l'école d'accueil, qui ne le connaît pas, ne le retire pas au cloud.
11. **Qui** : `compte_portail.gerer` (direction, secrétariat, administrateur de l'école).
12. **Le papier** donnait le nom et le code, sans adresse, faute de portail ; l'adresse et le dessin à scanner s'y ajoutent avec D-114.

## D-114 · 2026-12-31 · VALIDÉE (porteur du projet, case « Rester connecté » comprise) — le portail web des familles, première tranche
Règles préalables (fiche écrite avant le code) : D35, D68, D72 à D79, D84, D96, D-008, D-018, D-037, D-040, D-053, D-104, D-111, D-113 ; T10, T19,
T20 et T21 de la référence. Dossier `portail/` ; détail dans `docs/PORTAIL.md`.
1. **Pour les familles seulement.** Aucun écran de l'administration n'est refait sur le web. Première tranche : entrer (compte de l'école
   ou compte créé soi-même), mot de passe oublié, accueil des enfants, code à montrer à l'école.
2. **Servi par le cloud lui-même** (T21), à la même adresse que ses routes : rien chez un tiers, rien à régler. **À la racine**, pas sous
   `/familles/` **[ADAPTATION de T21]** : l'adresse se dicte et se tape sur un téléphone.
3. **Sur un appareil partagé, rien n'est gardé** (T20). La session finit quand on quitte la page, et après 30 minutes sans rien faire, 12 heures
   au plus **[HYPOTHÈSE]**. **Écart avec T20, signalé** **[AMÉLIORATION]** : la case « Rester connecté sur cet appareil », jamais cochée d'avance
   dans un navigateur, garde la session 30 jours (D-037). Sans elle, un parent retaperait son mot de passe à chaque visite.
4. **L'accueil** : une carte par enfant, tous ses enfants et toutes ses écoles ensemble (D72). Les cours du jour, la dernière note, les absences,
   les frais : ce que l'école permet (D75), en phrases écrites par le moteur. Jamais de rouge : une famille n'est pas en faute.
5. **La fraîcheur est dite** (D77, T10) : « À jour : hier à 17:40 ». Une école muette depuis plus de 7 jours se voit en ambre **[HYPOTHÈSE]**.
   Le portail ne marche qu'avec Internet : il ne montre pas de vieilles données comme si elles étaient neuves.
6. **Le papier de l'école donne l'adresse et un dessin à scanner** **[AMÉLIORATION]** (D-113 point 12). Le dessin ouvre « J'ai un code », nom de
   connexion déjà écrit ; jamais le code : il se recopie. Le nom tapé avec une majuscule ou une espace passe quand même **[AMÉLIORATION]**.
7. **Un code d'activation faux compte comme un mot de passe faux** **[AMÉLIORATION]** : 5 en 15 minutes ferment la porte. Avant, on pouvait en
   essayer autant qu'on voulait.
8. **L'année se reconnaît à ses dates** **[AMÉLIORATION]** : une école qui a oublié « Démarrer l'année » mais fait l'appel montre quand même les
   cours, les notes et les absences à ses familles.
9. **Le même thème que le bureau** (D-104) : les couleurs sont dans `bureau/src/theme.css`, partagées. Le portail suit le réglage clair ou sombre du
   téléphone. Ses quelques composants sont à lui : une colonne, des cibles pour le doigt.
10. **Dépendances** : aucune nouvelle. Svelte, Vite, Lucide et TypeScript aux versions du bureau. `qrcode` passe de `synchro` à `coeur`, qui
    dessine aussi pour le papier.
11. **SMS et e-mails sont encore simulés** (D-040) : tant qu'aucun fournisseur n'est branché, le portail ne montre pas « Créer mon compte », et
    « Mot de passe oublié » envoie vers le secrétariat ; le cloud refuse aussi ces demandes **[AMÉLIORATION]**. Une famille entre par le papier
    de l'école. **Avant de brancher un fournisseur**, limiter les demandes de code par adresse Internet : sinon un robot ferait partir des SMS
    payants.
12. **Pas fait** : le détail d'un enfant (notes, bulletins, emploi du temps, absences à expliquer, reçus, discipline, examens), les messages, les
    demandes. L'accueil n'a pas de porte vers ces écrans tant qu'ils n'existent pas. L'école imprime l'adresse sans savoir si le cloud sert déjà
    le portail : à mettre en service avant les papiers (`docs/EXPLOITATION.md`).

## D-115 · 2026-12-31 · VALIDÉE (porteur du projet) — le portail web des familles, deuxième tranche : le détail d'un enfant
Règles préalables (fiche écrite avant le code) : D29, D31, D32, D33, D43, D44, D49, D50, D53, D56, D61 à D63, D66, D68, D72, D75, D77, D79, D110, D111,
D120 et D122 de la référence ; D-008, D-018, D-033, D-050, D-061, D-085, D-104, D-111, D-114.
1. **Chaque ligne de l'accueil s'ouvre**, et « Tout son dossier » donne les autres rubriques : emploi du temps, notes, bulletins, absences et
   retards, frais et reçus, examens, discipline. Examens et discipline n'apparaissent que s'il y a quelque chose à lire.
2. **Une seule forme de page, écrite par le moteur** (`portail/dossier.rs`) : l'écran ne sait pas de quelle rubrique il s'agit et ne calcule rien.
3. **Les notes n'affichent pas de moyenne** **[HYPOTHÈSE]** : tant que le trimestre est ouvert, elle change à chaque note. « La moyenne paraît sur le
   bulletin, à la fin de la période. » Ce qui ne compte pas est dit : absence justifiée, dispense, exercice hors moyenne.
4. **Le bulletin est la feuille de l'école, mot pour mot** : rien de plus que sur le papier (rang caché, absences non imprimées). L'écran le dit :
   « Copie pour information : le bulletin signé est remis par l'école. » **[HYPOTHÈSE]** Ni impression ni téléchargement.
5. **Bulletin retenu pour un impayé** (D68) : une phrase polie, le montant seulement pour qui lit les frais ; rien si aucun bulletin n'est encore
   fait. **Bulletin en correction** (D43) **[AMÉLIORATION]** : « L'école corrige le bulletin du 1er trimestre : il reviendra ici. »
6. **Absences** : une demi-journée compte une fois. À expliquer, en attente, refusée, justifiée. Expliquer se fait encore à l'école ; pas de geste ici.
7. **Frais** : ce qui est en retard, ce qui reste, les prochaines dates, les reçus (un reçu annulé reste, barré, D66). Ce qui reste des années
   passées est rappelé à part, sans être ajouté au « Reste à payer » de l'année (D-033) **[AMÉLIORATION]**.
8. **Emploi du temps** : la semaine passée, celle-ci, la prochaine ; le dimanche ouvre la prochaine **[AMÉLIORATION]**. Un cours annulé, remplacé ou
   déplacé se voit ; **son motif reste à l'école** (« Mme X est malade »).
9. **Ses autres années** (D75) ; pour une année finie, ce qui y reste à payer (D-033).
10. **Ce qui est lu reste lisible si le réseau coupe**, tant que le portail est ouvert **[AMÉLIORATION]** : en mémoire seulement, avec « Pas de connexion
    Internet » au-dessus et la date des nouvelles en dessous. Tout s'efface quand on sort : la personne suivante ne voit rien.
11. **Écarts voulus avec le modèle** (`my-tanstack-app`) : pas de moyenne calculée par la page, pas de rouge, pas de tableau (une liste, pour le
    téléphone), pas d'impression.
12. **Pas fait** : expliquer une absence, envoyer une demande ou un recours, les messages.

## D-116 · 2026-12-31 · VALIDÉE (porteur du projet) — le portail web des familles, troisième tranche : les messages et les demandes
Règles préalables (fiche écrite avant le code) : D39, D51, D58, D74, D75, D77, D78, D79, D117, D120, D129 à D132 de la référence ; D-008, D-036, D-038,
D-102, D-103, D-104, D-111, D-114, D-115.
1. **Le courrier est en haut de l'accueil**, pour tous les enfants et toutes les écoles : les messages non lus, puis « Écrire à l'école » ou ce que
   deviennent les demandes. **[HYPOTHÈSE]** Une réponse de l'école y reste une semaine.
2. **Les messages de l'école** : ceux à lire d'abord, tous ; les autres par trente **[HYPOTHÈSE]**. Ouvrir un message le marque lu (D132). Retiré par
   l'école, il quitte la boîte et le dit (D-038). On n'y répond pas (D129) : la page le rappelle et mène à « Écrire à l'école ».
3. **« Écrire à l'école »** : l'enfant (s'il y en a plusieurs), ce qu'on veut dire, puis un formulaire court. Seulement ce qui a un sens : pas
   d'absence à expliquer, pas de ligne. Quatre choses, celles de D78 : un message, une absence, un nouveau numéro, une sanction contestée. Demander un
   document ou discuter une note s'écrit comme un message.
4. **Expliquer une absence** : une raison touchée du doigt, ou quelques mots ; au moins l'un des deux **[HYPOTHÈSE]**. Une explication vaut pour
   la journée entière (D58), et une seule attend à la fois, même entre les deux parents. Hors délai, on le dit avant l'envoi, sans l'empêcher (D51).
   Un retard ne s'explique pas par un formulaire **[HYPOTHÈSE]**.
5. **Les portes sont là où l'on lit** : la ligne d'une absence ouvre son explication, celle d'une sanction son recours. Déjà envoyée, elle ouvre
   ce qu'on a écrit. L'autre parent voit « En attente », jamais le texte de l'autre.
6. **Ce que dit une demande est vrai aujourd'hui** **[AMÉLIORATION]** : accepter ne change rien tout seul (D78). « Acceptée : l'absence est justifiée »
   seulement si elle l'est ; sinon « L'école n'a pas encore noté l'absence comme justifiée ». Pareil pour le numéro et la sanction. Une explication
   refusée se refait d'un bouton. **Qui a répondu reste à l'école.**
7. **Rien ne part deux fois, rien ne se perd** **[AMÉLIORATION]** : chaque formulaire porte sa clé. Le réseau coupe après l'envoi, on renvoie : l'école
   n'en reçoit qu'une. Un texte commencé attend tant que le portail est ouvert ; en mémoire seulement, et effacé quand on sort.
8. **On ne promet pas de délai** : « L'école recevra votre demande quand elle se connectera à Internet. » Une demande se retire tant que l'école n'a
   pas répondu (D-036), après une confirmation.
9. **Un numéro que l'école a déjà ne part pas** **[AMÉLIORATION]** ; le changer ne touche pas à la connexion au portail.
10. **Une année close n'attend plus rien** : ni « à expliquer », ni « en attente », ni bouton ; une demande restée sans réponse le dit.
11. **L'élève n'a ni messages ni demandes** (D131) : « Tes parents écrivent à l'école, depuis leur compte. »
12. **Pas fait, exprès** : répondre à un message, tout marquer lu, joindre une photo, écrire à un enseignant.

## D-117 · 2026-12-31 · VALIDÉE (porteur du projet, 2027-01-01) — installer une école sans aucune commande, et l'essayer sur un vrai Windows
Règles préalables (fiche écrite avant le code) : D81, D84, D148, D163, D166 de la référence ; D-008, D-012, D-041, D-053, D-059, D-093, D-096, D-097.
1. **Un double-clic installe tout** **[AMÉLIORATION]** : « Installer Pigment » pose PostgreSQL s'il manque, le serveur, puis l'application, qui
   s'ouvre. Avant, il fallait un terminal, un fichier à écrire et une longue clé à recopier. Les commandes marchent toujours (D-041).
2. **L'école se crée dans l'application, en deux temps** : l'école (nom, publique ou privée, enseignement, cycles), puis la personne qui dirige.
   Sans Internet. Le lieu, les salles et l'année viennent après, dans « Préparer l'année ».
3. **Un technicien peut installer pour le directeur** (D84) : « Cette personne n'est pas là » donne un code à remettre en main propre, montré une
   fois. **Perdu avant d'avoir servi, il se refait** **[AMÉLIORATION]**, tant que personne n'est jamais entré ; après, plus personne ne peut.
4. **L'ordinateur du serveur se relie tout seul.** L'application y garde sa clé, sans la montrer (D-097). Réinstallée, elle se relie avec la
   première connexion d'une personne qui gère les postes. Les autres ordinateurs prennent toujours un code court.
5. **Seulement depuis l'ordinateur du serveur** : créer l'école, refaire le code ou relier sans code est refusé à tout autre appareil du réseau, et à
   un site web ouvert sur cet ordinateur. Cinq mots de passe faux ferment la porte (D-041).
6. **Tout ou rien** : l'école, son directeur et son premier poste naissent ensemble. Deux fenêtres à la fois : une seule école, l'autre se connecte.
7. **[HYPOTHÈSE]** Au moins un cycle pour commencer ; « Général » choisi d'avance ; le poste s'appelle « Poste du serveur ».
8. **[AMÉLIORATION]** Un numéro de téléphone mal tapé est refusé : il servirait à se connecter, et personne ne le retrouverait.
9. **Relancer l'installation met à jour**, sous Windows comme sous Linux : le programme change, les données et les réglages restent.
10. **Le mot de passe de PostgreSQL** est tiré au hasard et gardé près de la configuration, pour les administrateurs seuls. Il sert à relancer et à
    restaurer sans le demander. Un PostgreSQL installé par quelqu'un d'autre garde le sien, demandé une fois.
11. **L'essai se fait sur de vraies machines neuves** (GitHub, à chaque changement) : Windows, avec la vraie application pilotée, et Linux.
12. **Écart avec D-053, signalé** : elle citait aussi Debian 12 pour une école sous Linux. Il n'a que PostgreSQL 15, trop ancien ; l'installateur le
    refusait déjà. Reste Ubuntu 24.04, le seul essayé.
13. **Écart avec D-053, signalé** : le serveur Windows ne se construit plus depuis Linux. Lancé pour la première fois sur un vrai Windows, ce programme-là
    s'arrêtait aussitôt (E-275). Il se construit maintenant sous Windows, comme l'application.
14. **Pas fait** : l'éditeur n'est pas signé, donc Windows prévient (« éditeur inconnu ») ; un certificat s'achète. Reprendre une école depuis le
    cloud reste une commande. Pas d'école de démonstration. L'essai sur un ordinateur d'école reste à faire.

## D-118 · 2027-01-01 · VALIDÉE (porteur du projet) — le cloud en ligne en une commande, et le portail sur un téléphone
Règles préalables (fiche écrite avant le code) : D79, T20 et T21 de la référence ; D-024, D-037, D-040, D-053, D-104, D-114, D-116, D-117.
1. **Une commande met tout en ligne** **[AMÉLIORATION]** : sur une machine louée neuve, `en-ligne.sh familles.exemple.gn` pose la base, le cloud, le
   portail, les sauvegardes et le https. Elle se colle dans la case « script de démarrage » de l'hébergeur : un téléphone suffit. Relancée, elle met à jour.
   Pour un essai sans acheter de nom : `auto`, l'adresse se tire du numéro de la machine par un service gratuit (sslip.io). Jamais pour de vraies écoles.
2. **Le certificat se demande et se renouvelle seul.** Nouvelle dépendance, justifiée : **Caddy**, le paquet d'Ubuntu, devant le cloud. Comparé à :
   nginx avec certbot (deux outils et deux réglages à tenir), ou le https dans notre programme (une dépendance Rust de plus, et un programme qui écoute
   sur Internet avec ses propres droits). Le cloud, lui, n'écoute toujours que sur sa machine.
3. **Une machine à nous, pas une base louée** : recevoir une synchronisation demande un droit PostgreSQL (D-024) que les bases louées refusent souvent.
4. **Un même réseau ne demande pas sans fin** (D-114, point 11) : 60 codes par heure, 100 mots de passe faux en 15 minutes **[HYPOTHÈSE]**. C'est
   large exprès : chez un opérateur mobile, des milliers de familles sortent par la même adresse. Chaque personne garde sa limite de 5 (D-037).
5. **Une fuite fermée** (D79) : à la sixième demande, seul un compte qui existe répondait « trop de codes » ; on pouvait donc deviner qui a un compte.
   Chaque demande est maintenant comptée avant de chercher le compte. En **créant** un compte, un numéro déjà pris se dit toujours : la personne
   doit savoir qu'elle a déjà le sien.
6. **L'adresse Internet d'une famille ne se garde qu'un jour** **[AMÉLIORATION]**, le temps de compter ; le relais n'écrit aucun journal des visites.
7. **Une école inventée pour essayer** : `--essai` donne le papier d'un parent, à ouvrir sur son propre téléphone. Les SMS restent simulés (D-040).
8. **Essayé à chaque changement sur GitHub** : la mise en ligne sur une machine neuve, le portail dans le Chrome d'un Android simulé, et tout le
   parcours dans le moteur de l'iPhone. Les trois réussissent le 2027-01-01 (`docs/TESTING.md`). Ce que seule la machine neuve a montré : le relais
   d'Ubuntu ne se relançait pas après une panne, et l'installation a pu rester bloquée une fois (E-285, E-290).
9. **Pas fait** : un vrai téléphone dans une vraie main, Safari lui-même, un vrai fournisseur de SMS. Le programme se construit sur la machine louée ;
   publier des programmes tout faits irait plus vite, mais c'est une publication, à décider.

## D-119 · 2027-01-01 · VALIDÉE — l'application des enseignants : faire l'appel sans réseau
Règles préalables (fiche écrite avant le code) : D59, D87, D122, D173, D174, T13, T17 de la référence ; D-008, D-026, D-028, D-030, D-035, D-050, D-060,
D-080, D-097, D-104.
1. **Première tranche : relier, entrer, faire l'appel, avec ou sans réseau.** Les notes sur le téléphone viendront ensuite.
2. **Le moteur prépare un « carnet »** **[AMÉLIORATION]** : les classes de la personne, les moments à appeler, ce qui est fermé et pourquoi, pour aujourd'hui
   et les 14 jours qui suivent **[HYPOTHÈSE]**. Le téléphone le garde et le montre ; il ne décide rien (D-008).
3. **Écart avec D-026 (point 3), signalé** : le téléphone n'utilise pas encore le tirage ligne à ligne. Il aurait fallu refaire dans le téléphone les règles
   de l'appel. Le carnet est relu en entier : 958 Ko au pire (direction, 3 000 élèves), 90 ms au serveur. Le tirage reste là.
4. **Un appel fait sans réseau attend, puis part seul, une seule fois**, l'application ouverte. Il ne part que sous le compte de son auteur, et jamais vers
   une autre école qui répondrait à la même adresse. « Mes envois » dit ce que l'école a reçu, et pourquoi elle a refusé.
5. **Sur la feuille, « Absent » et « Retard » seulement** **[ADAPTATION]** de D-060 : tout le monde est présent d'office, appuyer de nouveau remet présent.
   Au bureau, trois boutons par élève ; sur un petit écran, c'était trop long pour une classe de soixante.
6. **Ses cours du jour d'abord**, avec leurs heures, si un emploi du temps est publié **[AMÉLIORATION]** ; puis ses autres classes. Un matin oublié se voit encore
   l'après-midi.
7. **Un téléphone perdu ne livre rien** (T13) : fichiers chiffrés, clé dans le coffre d'Android, pas de copie chez un tiers. Le carnet n'a ni parent, ni
   numéro, ni note. Retiré par l'école, le téléphone efface les noms à son prochain passage.
   L'application parle toujours par le **Wi-Fi** : celui d'une école hors ligne n'a pas Internet, et Android choisirait sinon les données mobiles.
8. **Trois défauts du moteur corrigés, pour le bureau aussi** : le remplaçant du jour pouvait faire l'appel sans pouvoir voir la classe (D-050) ; en mode
   journée, le bureau proposait « Retard », que le moteur refuse (D59) ; un téléphone en avance pouvait dater un appel de demain (D-028).
9. **Dépendances, justifiées** : Flutter et son habillage `material_ui` (D-035) ; `mobile_scanner`, pour lire l'image de l'école sans services Google (environ
   4 Mo ; écrire un lecteur nous-mêmes n'aurait pas de sens) ; `lucide_icons_flutter`, les icônes du bureau et du portail. Le coffre est écrit en Kotlin,
   80 lignes, avec ce qu'Android fournit : un paquet de moins à suivre pour la partie la plus sensible.
10. **À savoir** : sur le réseau de l'école, tout passe en http, comme pour les postes du bureau ; quelqu'un d'outillé sur ce Wi-Fi peut lire ce qui passe, mot
    de passe compris. Une parade existe (l'empreinte du serveur dans l'image à scanner), à faire avec les postes.
11. **Pas fait** : envoyer l'application fermée, l'installer depuis l'école, la clé de signature, l'iPhone, un vrai téléphone dans une vraie main.

## D-120 · 2027-01-01 · VALIDÉE (2027-01-02) — l'application des enseignants s'installe depuis l'école et s'y met à jour
Règles préalables (fiche écrite avant le code) : T11, T12, T13, T17, D173 de la référence ; D-008, D-053, D-097, D-104, D-117, D-119.
1. **L'école donne elle-même l'application**, sans magasin ni Internet (T11). Le serveur d'école sert une page, `/telephone`, et le fichier à installer.
2. **Une seule image pour tout** **[AMÉLIORATION]** de D-097 : lue par l'appareil photo, elle ouvre la page qui donne l'application ; lue par l'application,
   elle relie le téléphone. Le code est après « # » : le navigateur ne l'envoie pas. L'écran « Postes et téléphones » dit les deux étapes, et quoi faire
   si la page ne s'ouvre pas (couper les données mobiles). Les anciennes images se lisent toujours.
3. **La mise à jour se propose, elle ne s'impose jamais** (T12) **[AMÉLIORATION]** : une ligne sur « Aujourd'hui », les appels partent d'abord. Le fichier vient
   par le Wi-Fi de l'école, reprend après une coupure, et s'installe aussi plus tard, loin de l'école. Rien n'est perdu : écoles, compte, appels en attente.
4. **Le serveur compare les versions** (D-008), sans session : même un téléphone trop ancien pour lire la suite apprend qu'il y a mieux. Un téléphone plus
   récent que l'école (deux écoles, D173) garde sa version.
5. **Rien de nouveau à faire pour l'école** : l'installateur, Windows comme Linux (D-053), pose le fichier qu'il trouve à côté de lui. Un seul fichier pour tous
   les téléphones, 22 Mo : l'école ne peut pas savoir lequel demande.
6. **Une clé de signature, créée une fois, gardée hors du dépôt** : c'est elle qui empêche une fausse mise à jour. La construction refuse toute autre clé ; sans
   elle, on obtient une application d'essai, à part, que l'installateur refuse de donner (`docs/TELEPHONE.md`).
7. **Dépendance** : `futures-util`, pour donner le fichier au fur et à mesure sans remplir la mémoire ; déjà dans l'arbre, par axum.
8. **À décider par le porteur du projet** : créer la clé et choisir les deux personnes qui la gardent ; l'inscription chez Google. **En 2027, Google étend au
   monde entier une règle** : sans éditeur inscrit (25 $, pièce d'identité), installer demandera 24 heures d'attente et plusieurs étapes à chaque enseignant.
   Aucune date trouvée pour la Guinée.
9. **À savoir** : la première installation passe en http sur le Wi-Fi de l'école, comme le reste (D-119, point 10) ; seules les mises à jour sont protégées par
   la clé.
10. **Pas fait** : l'iPhone ; une liste, au bureau, des téléphones restés sur une ancienne version ; un vrai téléphone dans une vraie main.

## D-121 · 2027-01-02 · VALIDÉE (porteur du projet, avec ses deux hypothèses) — les notes sur le téléphone des enseignants
Règles préalables (fiche écrite avant le code) : D30, D31, D32, D38, D43, D53, D54, D110, D134, T12, T13, T17 de la référence ; D-008, D-026, D-061, D-104,
D-105, D-119, D-120.
1. **L'enseignant crée une évaluation et tape ses notes, avec ou sans réseau.** Mêmes choix qu'au bureau (D-061) : la période d'abord, puis le type, la date dans
   la période, sur combien. **Le type et la période se voient partout** : liste, feuille, envois (D-061, point 6).
2. **La feuille** : une case par élève, « suivant » passe au prochain, « Absent » en un geste. « Absent justifié » et « Dispensé » n'apparaissent que
   pour qui l'école le sait déjà (D53, D54). Une note impossible se voit tout de suite et s'arrête avant l'envoi.
3. **Changement, signalé, de D-119 (point 7)** : le carnet du téléphone porte maintenant des notes. Le moins possible : celles de **ses** cours et des examens
   blancs qu'on lui a donnés à corriger (D-026, point 3), chiffrées comme le reste, effacées quand l'école retire le téléphone. Ni moyenne, ni motif d'absence,
   ni parent.
4. **Ses cours seulement, même pour la direction** (hypothèse validée) : au bureau, elle note partout ; son téléphone n'emporte pas les notes de toute l'école.
5. **Les périodes ouvertes seulement** (hypothèse validée), ou rouvertes pour la classe (D43). Une phrase dit que les autres se lisent au bureau.
6. **Une note changée des deux côtés n'écrase personne** : la direction choisit, sur « Postes et téléphones » (D-026, point 5). En attendant, la feuille montre
   les deux notes et ne laisse pas l'auteur trancher. Le téléphone apprend ensuite ce qui a été choisi **[AMÉLIORATION]**. Jamais de conflit avec soi-même, même
   quand on corrige trois fois sans réseau.
7. **La même note écrite des deux côtés n'est plus un conflit** **[AMÉLIORATION]**, pour tous les téléphones : il n'y a rien à choisir.
8. **Rien de tapé ne se perd** **[AMÉLIORATION]** : les notes commencées se gardent à mesure, et « Aujourd'hui » propose de les reprendre ; un envoi refusé (période
   clôturée entre-temps) se relit, et se renvoie si la direction rouvre la période.
9. **L'évaluation part avec ses premières notes** **[ADAPTATION]** : au bureau, elle se crée tout de suite. Elle peut aussi partir seule. Tant qu'elle n'est pas
   partie, elle se corrige ; après, c'est au bureau.
10. **Aucune dépendance de plus**, aucune table de plus : les deux gestes existaient au serveur depuis D-026.
11. **Pas fait** : modifier ou retirer une évaluation déjà partie (au bureau) ; les moyennes et les appréciations sur le téléphone ; envoyer l'application fermée.
