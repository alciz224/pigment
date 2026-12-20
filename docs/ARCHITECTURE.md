# ARCHITECTURE — Organisation technique du moteur

> **Phase 3**, **validée le 2026-12-20** (D-011). Aucun code n'est écrit.
> Couvre le moteur seulement : **aucune interface graphique** (bureau, mobile, portails) n'est
> concernée. Les « contrats d'API » décrits ici sont la porte par laquelle elles se brancheront
> plus tard (phase 9).
> Regroupe aussi les anciens SERVICES.md et SELECTORS.md (D-002).

---

## 1. Découpage en crates (workspace Cargo)

```
crates/
  domaine/          règles pures : types, valeurs, invariants, calculs. Aucune base, aucun réseau.
  coeur/            services (écritures) et lectures, sur PostgreSQL. Permissions, transactions, erreurs.
  synchro/          synchronisation école ↔ cloud (tranche T3).
  serveur-ecole/    exécutable installé dans chaque école (une seule école, hors ligne).
  serveur-cloud/    exécutable global (toutes les écoles).
migrations/         commun/ + ecole/ + cloud/ (voir ci-dessous).
```

Sens des dépendances, **jamais l'inverse** :

```
domaine  ◄──  coeur  ◄──  synchro  ◄──  serveur-ecole
                                   ◄──  serveur-cloud
```

| Crate | Contient | Ne contient jamais |
|---|---|---|
| `domaine` | Identifiants typés (`EleveId`, `EcoleId`…), valeurs validées (`Nom`, `Telephone`, `BaseNotation`, `Coefficient`, `PlageDeDates`), énumérations métier, règles et calculs purs (moyennes, rangs, suffixes d'homonymes, critères de doublons), erreurs métier | SQLx, Axum, Tokio, accès au réseau ou aux fichiers |
| `coeur` | Un module par module fonctionnel (`referentiel`, `acces`, `etablissement`, `annee`, `scolarite`…), chacun avec ses **services** et ses **lectures** ; SQL écrit à la main et vérifié à la compilation ; contexte d'exécution ; erreur centrale | Routes HTTP, format JSON des réponses, interfaces |
| `synchro` | Journal des modifications, envoi et réception, conflits, transport réseau ou fichier | Règles métier propres à une table (il appelle le cœur) |
| `serveur-ecole` / `serveur-cloud` | Configuration, démarrage, migrations au démarrage, authentification, routes Axum **minces** qui traduisent une requête en appel du cœur | Règle métier, SQL |

Pourquoi des noms français : ils reprennent les noms des tables et des documents métier ; un
mot de la conversation avec l'école se retrouve tel quel dans le code.

### Migrations : chaque serveur n'a que ses tables — **[point à valider]**
Le serveur d'école sert aux **opérations de l'école** (précision du porteur du projet,
2026-12-20). Sa base ne contient donc que :
- les données de **son** école ;
- une **copie** des listes nationales (géographie, cycles, niveaux, matières, rôles, permissions) ;
- les **comptes** de son personnel, pour la connexion hors ligne.

Les tables propres au cloud (consolidation de toutes les écoles, comptes des portails,
fournisseurs de SMS, administration de la plateforme) **n'existent pas** dans l'école.

Organisation :
```
migrations/
  commun/   tables présentes des deux côtés (structure identique, pour la synchronisation)
  ecole/    tables propres au serveur d'école
  cloud/    tables propres au cloud
```
Ce découpage suit les **portées** de la référence (`server/data/portees.py` de scolaire-guinee) :
nationale, globale, école, école + année, et **locale**. Une table locale n'a de sens que sur sa
machine et ne circule jamais : identité de l'installation (`parametre_installation`), clé de
liaison avec le cloud (`liaison_ecole`), compteurs (`compteur_matricule`, journal de
synchronisation), photo des élèves (D178). Comme dans la référence, **chaque table déclare sa
portée**, et un test échoue si une table n'en a pas : une table oubliée ne circulerait nulle part.

Chaque serveur applique `commun` + son dossier. Les migrations sont numérotées par **date et
heure** (`20261220153000_…`), si bien que deux migrations de dossiers différents n'ont jamais
le même numéro, et l'ordre d'application reste celui de leur création.
Un test vérifie, pour chaque serveur, que la base obtenue contient exactement les tables
attendues, ni plus ni moins.

---

## 2. Le contexte d'exécution

Chaque appel au cœur reçoit un **contexte**, construit par le serveur après l'authentification :

| Élément | Origine | Rôle |
|---|---|---|
| `ecole_id` | **Identité du serveur d'école**, jamais la requête | Remplit le tampon d'école de chaque ligne (condition du point 2 de `DATA_MODEL.md`) |
| `utilisateur_id` | Jeton de session | Auteur des modifications (`modifie_par`) et garde-fous de D81 |
| `appareil_id` | Jeton lié à un appareil enregistré | `appareil_id` des lignes ; refus si l'appareil est révoqué |
| Permissions | Calculées à la connexion selon l'algorithme de la référence (§ 10, « Calcul des droits ») | Vérifiées au début de chaque service |

Au cloud, `ecole_id` vient du jeton de liaison du serveur d'école qui synchronise (T15 de la
référence), ou de la tutelle et de l'inscription pour un parent ou un élève.

---

## 3. Services (écritures)

### 3.1 Forme d'un service
- Une **fonction** par opération métier, dans le module de son domaine : par exemple
  `scolarite::inscrire_eleve(pool, contexte, demande)`. **Pas de trait de repository** : le SQL
  est écrit directement dans le service. Les tests tournent sur un vrai PostgreSQL, ce qui rend
  inutile un faux dépôt en mémoire.
- **Un service public = une transaction.** Il l'ouvre, fait tout son travail, la valide. Les
  étapes internes réutilisables reçoivent la transaction en paramètre, pour qu'un service
  puisse en composer d'autres sans casser l'atomicité.
- Ordre fixe dans chaque service :
  1. vérifier la **permission** ;
  2. valider la **demande** (valeurs du domaine) ;
  3. ouvrir la transaction et **verrouiller** ce qui doit l'être ;
  4. vérifier les **règles** qui demandent de lire la base ;
  5. **écrire**, avec la trace éventuelle (`historique_droit`…) ;
  6. valider la transaction et renvoyer le **résultat**.

### 3.2 Transactions et concurrence
- Niveau d'isolation **`READ COMMITTED`** (celui de PostgreSQL par défaut), complété par des
  **verrous explicites** sur les lignes concernées. `SERIALIZABLE` partout ralentirait tout et
  multiplierait les échecs à rejouer, sans protéger mieux que des verrous bien placés.
- **Verrou de l'année :** toute écriture annuelle prend un verrou **partagé** sur la ligne de
  son année scolaire (`FOR SHARE`) ; la clôture prend un verrou **exclusif** (`FOR UPDATE`).
  Une inscription et une clôture ne peuvent donc pas se croiser, mais deux inscriptions ne se
  gênent pas.
- **Verrou optimiste** pour les modifications de fiches : la demande porte la `version` lue ;
  `UPDATE … WHERE id = $1 AND version = $2`. Aucune ligne touchée = « modifiée entre-temps ».
- **Rejeu automatique**, jusqu'à 3 fois, quand PostgreSQL signale un interblocage ou un échec
  de sérialisation (codes `40P01`, `40001`). Au-delà, erreur technique.
- Points chauds traités un par un : voir `DATA_MODEL.md` § 6.

### 3.3 Services des tranches T0 et T1

Chaque service sera détaillé (paramètres, validations, lectures, écritures, erreurs,
résultat) dans ce document au moment de son implémentation, avant le code.

| Module | Service | Permission | Points de vigilance |
|---|---|---|---|
| referentiel | `charger_referentiel` (cloud, migration de données) | plateforme | Codes retirés désactivés, jamais supprimés (D05) |
| etablissement | `declarer_ecole` (cloud), `installer_ecole` (école : premier directeur, appareil serveur) | `ecole.gerer` / installation | Un seul serveur d'école actif (BD) |
| etablissement | `situer_ecole`, `choisir_cycles`, `gerer_salle`, `gerer_enseignant` | `ecole.situer`, `enseignant.gerer`… | Enseignant lié à un compte = affectation `enseignant` exigée |
| acces | `creer_compte_secours`, `affecter`, `retirer_affectation`, `ajuster_permission`, `gerer_fonction`, `se_connecter` | `utilisateur.affecter`, `permission.configurer` | Garde-fous D81 ; historique dans la même transaction ; Argon2id |
| acces | `enregistrer_appareil`, `revoquer_appareil` | `appareil.gerer` | Code jamais réutilisé (D148) |
| annee | `preparer_annee` (reconduit calendriers, programme, base de notation) | `annee.gerer` **[à confirmer dans le catalogue]** | Reconduction en une transaction |
| annee | `demarrer_annee`, `cloturer_annee` | idem | Une seule en cours (BD) ; verrou exclusif à la clôture ; élèves non répartis bloquent |
| annee | `definir_calendrier`, `dater_periodes` | idem | Pas de chevauchement (BD) ; ordre suivant les dates (CŒUR) |
| annee | `gerer_programme`, `creer_classe`, `renommer_classe`, `attribuer` | `programme.gerer`, `classe.gerer`, `attribution.gerer` | Série obligatoire aux niveaux à séries ; calendrier exigé |
| scolarite | `rechercher_eleve` (lecture), `inscrire_eleve`, `reinscrire_eleve` | `eleve.gerer` | Matricule par compteur verrouillé ; inscription active unique (BD) |
| scolarite | `gerer_tuteur`, `lier_tuteur` | `eleve.gerer` | Un seul contact principal (BD) |
| scolarite | `repartir` (un ou plusieurs élèves), `proposer_repartition` (lecture, n'écrit rien) | `repartition.gerer` | Verrou sur la classe ; contact principal exigé ; capacité signalée, jamais bloquante ; ce qui coince est nommé, le reste est placé |
| scolarite | `changer_de_classe`, `enregistrer_depart` | `eleve.gerer` | Déplacement simple ou nouvelle inscription reliée (D21) |
| scolarite | `ecarter_doublon`, `fusionner_eleves_ecole`, `importer_eleves` (contrôle puis import) | `eleve.fusionner_local`, `eleve.gerer` | Fusion en une transaction ; l'import contrôle tout avant d'écrire (rapport ligne par ligne) |

---

## 4. Lectures (selectors)

- Rangées dans le même module que les services du domaine, dans un fichier à part (`lecture`).
- Elles renvoient des **structures faites pour le consommateur** (une ligne de liste de
  classe, un tableau d'effectifs), jamais la ligne brute d'une table.
- **Visibilité :** chaque lecture filtre sur l'école du contexte, et un élève n'est visible que
  par une inscription dans cette école (D19). Ce filtre est écrit une fois, dans les fonctions
  de base de chaque module, et testé.
- **Pas de requêtes N+1 :** une liste se lit en une requête avec ses jointures ; les
  agrégats (effectifs, filles et garçons, capacité dépassée) sont calculés par PostgreSQL.
- **Tri et filtres** : choisis dans une liste fermée (énumération Rust) et traduits en SQL par
  le cœur ; jamais de texte venu du client collé dans une requête.
- **Pagination :** par page (`limit`, `offset`, 200 lignes au plus) pour les listes de l'école,
  qui restent petites ; par curseur pour la synchronisation.
- **Recherche d'élèves :** sans accents ni majuscules (`nom_recherche`), approchée grâce à
  `pg_trgm`.

Lectures prévues en T1 : effectifs (inscrits, répartis, non répartis, par niveau et par classe,
filles et garçons, classes au-delà de leur salle, départs à part), liste de classe numérotée
avec suffixes, fiche élève, doublons à examiner, programme effectif d'une classe (D154).
Elles fournissent aussi les **données des documents** (liste de classe, fiche élève), selon D-009 Q6.

---

## 5. Erreurs

### 5.1 Une erreur centrale, sept familles

| Famille | Exemple | Ce que voit l'utilisateur | Journal |
|---|---|---|---|
| **Validation** | Téléphone mal formé, date de fin avant le début | Le champ et la raison, champ par champ | Non |
| **Règle métier** | Élève déjà inscrit cette année ; année clôturée ; série manquante | Un message clair et un code stable (`INSCRIPTION_DEJA_ACTIVE`) | Non |
| **Introuvable** | Classe inconnue dans cette école | « Introuvable » (sans dire si la ligne existe dans une autre école) | Non |
| **Interdit** | Permission manquante, garde-fou D81 | « Vous n'avez pas le droit de… » | Oui (sécurité) |
| **Conflit** | Fiche modifiée entre-temps | « Modifiée entre-temps, rechargez » | Non |
| **Intégrité** | Contrainte de la base refusée alors que le cœur aurait dû l'empêcher | Message métier si on le reconnaît, sinon technique | **Oui** : c'est un oubli dans le cœur |
| **Technique** | Base injoignable, configuration absente, transaction échouée après 3 rejeux | « Erreur technique, référence ABC123 » | **Oui**, avec tous les détails |

Les détails techniques (requête, message de PostgreSQL) **ne sortent jamais** vers
l'utilisateur : ils vont dans le journal, sous une référence que l'utilisateur peut donner.

### 5.2 Lecture des erreurs PostgreSQL
Chaque contrainte porte un **nom choisi** (`inscription_active_unique`,
`calendrier_periode_sans_chevauchement`). Le cœur traduit le code d'erreur et ce nom en erreur
métier :

| Code PostgreSQL | Sens | Traduction |
|---|---|---|
| `23505` | Unicité | Règle métier ou conflit, selon le nom de la contrainte |
| `23P01` | Exclusion | Règle métier (« les périodes se chevauchent ») |
| `23514` | `CHECK` | Validation ou intégrité, selon le nom |
| `23503` | Clé étrangère | Introuvable ou intégrité |
| `P0001` | Refus levé par un déclencheur | Règle métier, code repris du déclencheur |
| `40001`, `40P01` | Sérialisation, interblocage | Rejeu, puis technique |

Un test vérifie que **chaque contrainte nommée** a sa traduction : une contrainte ajoutée sans
traduction fait échouer la suite.

---

## 6. Synchronisation : parade au risque K12 — **[point à valider]**

Rappel du risque : si le numéro de séquence est pris au moment de l'écriture, une transaction
lente peut valider après une plus rapide qui porte un numéro plus grand, et être sautée.

**Recommandation : numéroter au moment de la validation, dans un journal.**
1. Chaque écriture ajoute, dans la même transaction, une ligne au **journal des
   modifications** (`journal_modification` : table, ligne, version), encore sans numéro.
2. Juste avant la validation, un déclencheur différé prend un **verrou court**, puis numérote
   les lignes de journal de la transaction.
3. Le verrou ne se libère qu'à la fin de la validation : la transaction suivante obtient donc
   forcément un numéro plus grand **et** valide après. **L'ordre des numéros est l'ordre des
   validations** : un lecteur qui demande « tout depuis N » ne peut rien sauter.

| | Numéroter à la validation (recommandé) | Lire seulement sous l'horizon des transactions ouvertes |
|---|---|---|
| Dans la référence | scolaire-guinee fait déjà la même chose, sans le dire : son compteur unique (`compteur_sequence`) est verrouillé par la mise à jour **jusqu'à la validation**, ce qui fait passer les écritures une par une. On reprend le principe, avec un verrou tenu moins longtemps (seulement pendant la validation) | — |
| Sûreté | Prouvable par un test de concurrence simple | Subtile : un numéro tiré tôt par une transaction ouverte peut encore être sauté si l'on n'y prend pas garde |
| Coût | Les validations passent une par une sur un instant très court ; négligeable pour une école, à mesurer au cloud | Aucun verrou |

**Conséquence sur `DATA_MODEL.md` (signalée, à valider) :** la colonne commune `seq` sur chaque
table est remplacée par ce journal. Le principe validé (D37 : « tout depuis N », jamais
l'horloge) ne change pas ; seul l'endroit où le numéro est rangé change.

---

## 7. Serveurs

- **Configuration** par variables d'environnement (`DATABASE_URL`, adresse d'écoute, niveau de
  journal), lues au démarrage ; une variable manquante arrête le démarrage avec un message clair.
- **Migrations jouées au démarrage**, embarquées dans l'exécutable (reprend T14 de la référence) :
  une école qui installe une nouvelle version n'a rien à lancer à la main.
- **Routes Axum minces :** lire la requête, construire le contexte, appeler **un** service ou
  **une** lecture, traduire le résultat. Une route ne contient ni règle ni SQL.
- Le serveur d'école connaît son identité (`ecole_id`, appareil serveur) depuis sa base, écrite
  à l'installation.
- **Journaux** avec `tracing` : une ligne par requête (durée, utilisateur, résultat), les
  erreurs techniques avec leur référence.

---

## 8. Dépendances

Chacune est justifiée ; aucune autre ne sera ajoutée sans entrée dans `DECISIONS.md`.

| Bibliothèque | Pour quoi | Crate |
|---|---|---|
| `sqlx` (postgres, tokio, rustls, uuid, time, json, macros, migrate) | Accès à PostgreSQL, requêtes vérifiées à la compilation, migrations | coeur, synchro, serveurs |
| `tokio` | Exécution asynchrone, exigée par SQLx et Axum | coeur, serveurs |
| `axum` | Routes HTTP des serveurs | serveurs |
| `serde`, `serde_json` | Échanges JSON, colonnes `jsonb` | domaine (dérivations), coeur, serveurs |
| `thiserror` | Définition des erreurs sans code répétitif | domaine, coeur |
| `tracing`, `tracing-subscriber` | Journaux structurés | coeur, serveurs |
| `uuid` (v7) | Identifiants créés hors ligne, triables | domaine |
| `time` | Dates et horodatages, pris en charge par SQLx | domaine |
| `argon2` | Hachage des mots de passe et codes d'activation (T13 de la référence) | coeur |
| `unicode-normalization` | Retirer les accents pour la recherche et les homonymes (D88) | domaine |
| `csv`, `calamine`, `encoding_rs` | Import des élèves (Q5) : CSV, Excel `.xlsx`, accents en Windows-1252 | coeur, **ajoutées en T1** |

**Écartée : `validator`**, pourtant suggérée par le prompt. Les valeurs validées du domaine
(`Telephone::nouveau(...)` refuse un numéro mal formé) font déjà ce travail, en un seul
endroit ; des annotations `validator` le répéteraient ailleurs.

---

## 9. Points validés le 2026-12-20
1. **Chaque serveur n'a que ses tables** : migrations communes + propres à chaque serveur (§ 1).
2. **Parade K12 :** numérotation au moment de la validation, dans un journal, qui remplace la
   colonne `seq` de chaque table (§ 6).
3. **`validator` écartée** (§ 8).
4. **Noms du code en français** (§ 1).
