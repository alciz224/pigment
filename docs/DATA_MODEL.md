# DATA_MODEL — Entités et schéma PostgreSQL

> **Phase 2, tranches T0 (socle) et T1 (année et scolarité).** C'est une spécification :
> aucune migration n'est écrite et aucune table n'est créée. Les expressions SQL
> ci-dessous décrivent des contraintes ; elles seront écrites en migrations en phase 4.
>
> Source métier : scolaire-guinee, `docs/modele-donnees.md` (« Dxx »). Ce qui diffère est
> marqué **[ADAPTATION]** avec sa raison, et ce qui est supposé **[HYPOTHÈSE]**.
> Légende de la colonne « Garantie » : **BD** = garanti par PostgreSQL ; **DÉCL** = déclencheur
> PostgreSQL ; **CŒUR** = vérifié par le cœur métier Rust, dans la transaction.

---

## 1. Conventions

### 1.1 Nommage
- Tables et colonnes en **français**, `snake_case`, au singulier, avec le nom du concept
  métier (reprend D06) : `eleve`, `inscription`, `annee_scolaire`.
- **[ADAPTATION]** `Option` (série du lycée) devient **`serie`**, et `NiveauOption` devient
  **`niveau_serie`**. Raison : `Option` est un type de base de Rust, et le confondre serait
  une source d'erreurs permanente. Le sens métier est inchangé (SM, SE, SS, D165).

### 1.2 Colonnes communes à toutes les tables (reprend § 1.3 de la référence)

| Colonne | Type | Règle | Garantie |
|---|---|---|---|
| `id` | `uuid` | Clé primaire. **UUID v7**, généré par l'application (triable dans le temps, créé hors ligne sans collision, D02) | BD (PK) |
| `created_at` | `timestamptz` | `NOT NULL DEFAULT now()`. Information seulement | BD |
| `updated_at` | `timestamptz` | `NOT NULL DEFAULT now()`. Information seulement | DÉCL |
| `version` | `bigint` | `NOT NULL DEFAULT 1`, `CHECK (version >= 1)`. +1 à chaque modification. Sert au contrôle de concurrence et aux conflits (D37) | DÉCL |
| `deleted_at` | `timestamptz` | Vide par défaut. Suppression logique : « n'aurait jamais dû exister » | BD |
| `appareil_id` | `uuid` → `appareil` | Dernier appareil qui a modifié la ligne ; vide si la modification vient du cloud | BD (FK) |
| `modifie_par` | `uuid` → `utilisateur` | Dernier utilisateur qui a modifié la ligne | BD (FK) |
| `seq` | `bigint` | `NOT NULL`. Numéro de séquence **local** à chaque base, croissant, attribué à chaque écriture ; jamais transmis comme donnée métier (D37) | DÉCL |

Les référentiels ont en plus `code` (`text`, identifiant métier stable, unique) et `actif`
(`boolean NOT NULL DEFAULT true`) (D05).

> **Validé en phase 3 (D-011) :** `seq` quitte les tables et passe dans un journal des
> modifications numéroté à la validation (`ARCHITECTURE.md` § 6).

Le mécanisme exact de `seq` et de `version` (en particulier à la réception d'une
synchronisation) est **à fixer en phase 3** : voir le risque K12 au § 6.

### 1.3 Types
- **Texte :** `text` avec des `CHECK` de longueur, plutôt que `varchar(n)` (même coût dans
  PostgreSQL, plus simple à faire évoluer). Champ obligatoire = `NOT NULL CHECK (btrim(x) <> '')`.
- **Identifiants de connexion et e-mails :** `citext` (comparaison sans tenir compte des
  majuscules).
- **Dates scolaires** (début d'année, entrée, sortie) : `date`, sans fuseau. **Événements**
  (clôture, fusion) : `timestamptz`. Fuseau métier : Africa/Conakry (UTC+0).
- **Valeurs énumérées :** `text` + `CHECK (x IN (...))`, et non les types `ENUM` de
  PostgreSQL. Raison : on ne retire jamais une valeur d'un `ENUM`, et la synchronisation entre
  versions différentes (D-009, Q1) demande de pouvoir faire évoluer ces listes.
- **Coefficients, poids, base de notation :** `numeric(5,2)`, jamais de flottant.
- **Montants (à partir de T5) :** `bigint` en GNF (D67).

### 1.4 Clés étrangères
- **`ON DELETE RESTRICT`** partout : aucune ligne n'est jamais effacée physiquement (D05,
  suppression logique). **`ON UPDATE NO ACTION`** : un UUID ne change jamais.
- **[ADAPTATION] `ecole_id` sur toutes les tables de portée école ou école + année**, alors que
  la référence ne répète pas une clé qu'on peut déduire (D06). Deux raisons :
  1. dans le cloud, chaque ligne porte la colonne de son école (D-009, Q3) ;
  2. elle permet des **clés étrangères composites** qui garantissent dans la base que deux
     lignes liées appartiennent à la même école. Exemple :
     `FOREIGN KEY (salle_id, ecole_id) REFERENCES salle (id, ecole_id)` empêche une classe
     d'occuper la salle d'une autre école.
  Pour cela, chaque table référencée de cette façon porte un `UNIQUE (id, ecole_id)`.
- **Ce mécanisme est interne** (condition du porteur du projet, 2026-12-20) : `ecole_id` n'est
  jamais saisi, choisi ni affiché dans les interfaces de l'école. Le serveur d'école le remplit
  avec sa propre identité ; ses contrats d'API ne le demandent ni ne le renvoient.
- Même procédé pour l'année : `annee_scolaire_id` et, si besoin, `annee_id` sont recopiés
  dans les tables annuelles, protégés par des clés composites.

### 1.5 Unicité et suppression logique
- Toute règle d'unicité métier devient un **index unique partiel `WHERE deleted_at IS NULL`** :
  une ligne marquée supprimée ne bloque pas une nouvelle saisie correcte.
- Exception : ce qui ne doit **jamais** être réutilisé (code d'appareil, D148) est unique sans
  condition.
- Colonnes facultatives dans une clé unique : `NULLS NOT DISTINCT` (PostgreSQL 15+).

---

## 2. Tranche T0 — Référentiels nationaux (écrits au cloud, copiés dans les écoles)

Toutes ces tables ont `code` unique et `actif` (§ 1.2).

| Table | Colonnes propres | Contraintes | Source |
|---|---|---|---|
| `region` | `libelle` text NOT NULL | UNIQUE `libelle` | D07 |
| `prefecture` | `region_id` → region NOT NULL ; `libelle` ; `type` | `type IN ('prefecture','ville')` (Conakry = `ville`) ; UNIQUE `(region_id, libelle)` | D07, D151 |
| `commune` | `prefecture_id` NOT NULL ; `libelle` ; `type` | `type IN ('urbaine','rurale')` ; UNIQUE `(prefecture_id, libelle)` | D07 |
| `localite` | `commune_id` NOT NULL ; `libelle` ; `type` | `type IN ('quartier','district')` ; UNIQUE `(commune_id, libelle)` | D07, D166 |
| `cycle` | `libelle` ; `ordre` smallint NOT NULL | UNIQUE `ordre` | § 4 |
| `niveau` | `cycle_id` NOT NULL ; `libelle` ; `ordre` smallint | UNIQUE `(cycle_id, ordre)` ; UNIQUE `(id, cycle_id)` (cible de clés composites) | § 4, D177 |
| `serie` | `libelle` | — | D08, D165 **[ADAPTATION]** nom |
| `niveau_serie` | `niveau_id` NOT NULL ; `serie_id` NOT NULL | UNIQUE `(niveau_id, serie_id)` | D08, D165 |
| `matiere` | `libelle` | — | D164 (catalogue sans lien avec un niveau) |
| `annee` | `libelle` (ex. `2026-2027`) | UNIQUE `libelle` | D09 |
| `type_periode` | `libelle` (trimestriel, semestriel) | — | D09 |
| `periode` | `type_periode_id` NOT NULL ; `libelle` ; `ordre` smallint | UNIQUE `(type_periode_id, ordre)` ; UNIQUE `(id, type_periode_id)` | § 5 |
| `role` | `libelle` ; `portee` ; `portail` ; `mode_acces` | `portee IN ('plateforme','ecole')` ; `portail IN ('plateforme','administration','enseignant','comptabilite','parent','eleve')` ; `mode_acces IN ('affectation','inscription','tutelle')` | D72, D73 |
| `permission` | `libelle` ; `module` ; `portee` ; `verrouillee` bool | `code` de la forme `domaine.action` : `CHECK (code ~ '^[a-z_]+\.[a-z_]+$')` | D47, D48 |
| `role_permission` | `role_id` ; `permission_id` | UNIQUE `(role_id, permission_id)` ; même portée des deux côtés (DÉCL) | D47 |

Logique : le référentiel n'est **jamais écrit dans une école** ; l'école choisit, elle ne
crée pas (§ 3 de la référence). Un code retiré est désactivé, jamais supprimé (D05).
Le contenu initial (8 régions, 33 préfectures, cycles, niveaux…) viendra des fichiers de
`referentiels/` de scolaire-guinee, chargés par une migration de données en phase 4.

---

## 3. Tranche T0 — Identité et accès

### `utilisateur` (globale) — D35, D76, D77

| Colonne | Type | Règle | Garantie |
|---|---|---|---|
| `nom`, `prenom` | text | Obligatoires | BD |
| `identifiant` | citext | Obligatoire, unique : téléphone, e-mail, ou identifiant fourni par l'école pour un compte de secours | BD |
| `telephone` | text | Facultatif, **unique si renseigné** (D76) ; format `+224` suivi de 9 chiffres **[HYPOTHÈSE]** : `CHECK (telephone ~ '^\+224[0-9]{9}$')` | BD |
| `telephone_verifie` | bool | `DEFAULT false` | BD |
| `email` | citext | Facultatif, unique si renseigné | BD |
| `email_verifie` | bool | `DEFAULT false` | BD |
| `mot_de_passe_hash` | text | Facultatif tant que le compte n'est pas activé ; **Argon2id** (T13 de la référence) ; jamais le mot de passe en clair | BD + CŒUR |
| `code_activation_hash` | text | Facultatif. **[ADAPTATION]** stocké haché, et non en clair comme dans la référence : c'est un secret qui ouvre un compte | CŒUR |
| `actif` | bool | `DEFAULT true` | BD |

Contraintes : `CHECK (mot_de_passe_hash IS NOT NULL OR code_activation_hash IS NOT NULL)`
(un compte a toujours un moyen d'être ouvert).

### `ecole` (école) — D162, D163, D166

| Colonne | Type | Règle | Garantie |
|---|---|---|---|
| `localite_id` | uuid → localite | **Facultatif** (D166) | BD |
| `code_officiel` | text | Unique si renseigné | BD |
| `nom` | text | Obligatoire | BD |
| `statut_juridique` | text | `IN ('public','prive')` | BD |
| `type_enseignement` | text | `IN ('general','franco_arabe')` ; une école ne propose jamais les deux (D163) | BD |
| `actif` | bool | | BD |

> **Incohérence de la référence signalée :** sa table `Ecole` dit `localite_id` « obligatoire »,
> mais D166 la rend facultative tant que le référentiel est incomplet. On suit **D166**, plus récente.

### `ecole_cycle` — cycles offerts
`ecole_id`, `cycle_id` NOT NULL ; UNIQUE `(ecole_id, cycle_id)` ; sert de cible à la clé
composite `(ecole_id, cycle_id)` des calendriers. Retrait refusé (`CYCLE_UTILISE`, BD) si une année non clôturée y a
un calendrier, un programme ou une inscription (D-052, D-093) ; rien n'y naît une fois retiré (`CYCLE_RETIRE`, BD).

### `salle` — D102
`ecole_id` ; `nom` (unique par école, sans tenir compte des majuscules : index unique sur
`(ecole_id, lower(nom))`) ; `capacite` smallint `CHECK (capacite > 0)`, facultative ; `type`
`IN ('ordinaire','informatique','laboratoire','sport','bibliotheque','autre') DEFAULT 'ordinaire'` ;
`partageable` bool `DEFAULT false`. UNIQUE `(id, ecole_id)`. Se retire (`deleted_at`) quand ni classe d'une année
ouverte, ni séance encore valable, ni changement à venir ne la cite (`SALLE_UTILISEE`, BD, D-093).

### `enseignant` — D10, D152
`ecole_id` ; `utilisateur_id` facultatif ; `matricule` facultatif, unique par école ; `nom`, `prenom` ;
`sexe` facultatif, `IN ('M','F')` ; `telephone` ; `actif`. (Matricule et sexe facultatifs depuis la
tranche 6b, comme dans la référence.) UNIQUE `(ecole_id, utilisateur_id)` si renseigné ;
UNIQUE `(id, ecole_id)`.
Règle CŒUR : si `utilisateur_id` est renseigné, l'utilisateur a une affectation active avec le
rôle `enseignant` dans cette école.

### `fonction` et `fonction_permission` — D82, D83
`fonction` : `ecole_id`, `code` (unique par école, différent des codes des rôles nationaux,
CŒUR), `libelle`, `portail IN ('administration','enseignant','comptabilite')`, `actif`.
`fonction_permission` : UNIQUE `(fonction_id, permission_id)` ; la permission est de portée
`ecole` et **non verrouillée** (DÉCL : refus à l'insertion).

### `affectation` — D35, D45, D81, D145

| Colonne | Règle | Garantie |
|---|---|---|
| `utilisateur_id` | Obligatoire | BD |
| `ecole_id` | Obligatoire si le rôle est de portée école, vide pour la plateforme | DÉCL |
| `role_id` / `fonction_id` | **Exactement un des deux** : `CHECK (num_nonnulls(role_id, fonction_id) = 1)` | BD |
| `date_debut`, `date_fin` | `CHECK (date_fin IS NULL OR date_fin > date_debut)` | BD |
| `actif` | | BD |

Unicité : `UNIQUE NULLS NOT DISTINCT (utilisateur_id, ecole_id, role_id, fonction_id)`, lignes
non supprimées. La fonction est de la même école : clé composite `(fonction_id, ecole_id)`.
Le rôle est de `mode_acces = 'affectation'` : jamais `parent` ni `eleve` (D145, DÉCL).
Garde-fous de D81 (personne ne modifie ses propres affectations ; directeur et administrateur
nommés seulement par un directeur) : CŒUR, testés.

### `ajustement_permission` — D47
`ecole_id`, `role_id` (portée école, **jamais `directeur`**), `permission_id` (portée école,
non verrouillée), `accordee` bool. UNIQUE `(ecole_id, role_id, permission_id)`. Rôle et
permission vérifiés par DÉCL.

### `historique_droit` — D81
`ecole_id`, `table_nom IN ('affectation','ajustement_permission','fonction','fonction_permission')`,
`ligne_id`, `action IN ('creation','modification','suppression')`, `avant` jsonb, `apres` jsonb,
`auteur_id` NOT NULL, `date` timestamptz NOT NULL.
**Jamais modifiée ni supprimée** : un déclencheur refuse `UPDATE` et `DELETE`. Elle est écrite
dans la **même transaction** que le changement de droits qu'elle trace.

### `appareil` — D89, D148, D173
`ecole_id`, `nom` (unique parmi les appareils actifs de l'école), `code` (1 à 10 majuscules, chiffres ou
tirets, ex. `T03`, référence `appareils.py`), `type IN ('serveur_ecole','poste','mobile')`,
`derniere_sync` timestamptz, `actif`.
- `UNIQUE (ecole_id, code)` **sans condition**, même pour les lignes supprimées : un code n'est
  jamais réutilisé, car il entre dans les numéros de reçus (D148).
- Un seul serveur d'école actif : index unique partiel sur `ecole_id`
  `WHERE type = 'serveur_ecole' AND actif AND deleted_at IS NULL`.

---

## 4. Tranche T1 — Organisation de l'année

### `annee_scolaire` — D90, D175, D156

| Colonne | Type | Règle | Garantie |
|---|---|---|---|
| `ecole_id` | uuid | Obligatoire | BD |
| `annee_id` | uuid → annee | Obligatoire | BD |
| `date_debut`, `date_fin` | date | `CHECK (date_fin > date_debut)` | BD |
| `statut` | text | `IN ('preparation','en_cours','cloturee') DEFAULT 'preparation'` | BD |
| `jours_de_repos` | smallint[] | `DEFAULT '{7}'` ; `CHECK (jours_de_repos <@ '{1,2,3,4,5,6,7}')` (D175) | BD |
| `delai_abandon_jours` | smallint | `DEFAULT 30`, `CHECK (>= 0)` (D156) | BD |
| `cloturee_le`, `cloturee_par` | | Obligatoires si et seulement si `statut = 'cloturee'` | BD (CHECK) |

- UNIQUE `(ecole_id, annee_id)`.
- **Une seule année en cours par école** (D90) : index unique partiel sur `ecole_id`
  `WHERE statut = 'en_cours' AND deleted_at IS NULL`. C'est la base, et non le code, qui empêche
  deux postes de mettre deux années en cours en même temps.
- UNIQUE `(id, ecole_id)` et UNIQUE `(id, ecole_id, annee_id)` : cibles des clés composites.
- Les paramètres d'assiduité, de conduite et de bulletins (mode d'appel, délai de
  justification, note de conduite…) **sont ajoutés dans leur tranche** (T2, T4, T7), par
  migration, avec leurs valeurs par défaut de la référence.
- Passages de statut (BD + CŒUR) : `preparation → en_cours` seulement si aucune autre année de
  l'école n'est en cours (D90, référence `peut_passer_en_cours`) ; `en_cours → cloturee` seulement si toutes les inscriptions
  `inscrit` sont réparties (et, à partir de T2, ont une décision de fin d'année). Une année
  clôturée refuse toute écriture (DÉCL sur les tables annuelles, testé).

- D-090 : deux années d'une école ne se chevauchent pas (`annee_scolaire_chevauchement`) ; les dates ne se
  resserrent pas sur ce qui est daté (`ANNEE_RETRECIE`) ; suppression refusée dès qu'elle sert
  (`ANNEE_UTILISEE`), et rien n'y naît ensuite (`ANNEE_ANNULEE`).

### Classes et programme — D-091
- `classe` : ne se retire que vide (`CLASSE_UTILISEE`) ; rien n'y naît ensuite (`CLASSE_RETIREE`).
- `attribution` : une seule par classe et par **matière**, que la ligne soit commune ou de série
  (`MATIERE_DEJA_ATTRIBUEE`) ; jamais sur une ligne retirée (`PROGRAMME_RETIRE`).
- `programme` : une ligne enseignée ne se retire pas (`MATIERE_ATTRIBUEE`).

### `calendrier` — D11, D40, D158
`ecole_id`, `annee_scolaire_id`, `cycle_id`, `type_periode_id`, `base_notation numeric(5,2) CHECK (> 0)`,
`afficher_rang` bool `DEFAULT true`.
- UNIQUE `(annee_scolaire_id, cycle_id)`.
- Le cycle est offert par l'école : clé composite `(ecole_id, cycle_id) → ecole_cycle`.
- L'année est de la même école : `(annee_scolaire_id, ecole_id) → annee_scolaire`.
- UNIQUE `(id, type_periode_id)`, UNIQUE `(id, ecole_id, annee_scolaire_id, cycle_id)`.

### `calendrier_periode` — D12, D42

| Colonne | Règle | Garantie |
|---|---|---|
| `ecole_id`, `calendrier_id`, `periode_id` | Obligatoires | BD |
| `type_periode_id` | Recopié du calendrier. Clés composites `(calendrier_id, type_periode_id) → calendrier` et `(periode_id, type_periode_id) → periode` : **pas de semestre dans un calendrier trimestriel** | BD |
| `date_debut`, `date_fin` | `CHECK (date_fin > date_debut)` | BD |
| `cloturee` | `DEFAULT false` | BD |
| `poids_moyenne_annuelle` | `numeric(5,2) DEFAULT 1 CHECK (> 0)` (D42) | BD |

- D-090 : la clé vers `(calendrier_id, type_periode_id)` est devenue un déclencheur
  (`PERIODE_AUTRE_DECOUPAGE`, lignes non supprimées seulement) pour pouvoir changer de découpage ;
  le chevauchement se vérifie à la fin de chaque instruction ; une période utilisée garde ses
  évaluations dedans (`PERIODE_UTILISEE`, `PERIODE_RETRECIE`) et ses poids après clôture (`POIDS_FIGES`).
- UNIQUE `(calendrier_id, periode_id)`.
- **Les périodes d'un calendrier ne se chevauchent pas** : contrainte d'exclusion
  `EXCLUDE USING gist (calendrier_id WITH =, daterange(date_debut, date_fin, '[]') WITH &&) WHERE (deleted_at IS NULL)`
  (extension `btree_gist`). BD.
- Les dates sont dans celles de l'année : DÉCL.
- L'ordre des périodes suit leurs dates : CŒUR, vérifié sur l'ensemble du calendrier dans
  la transaction (la base ne vérifie pas facilement une règle qui porte sur plusieurs lignes).

### `programme` — D13, D154, D164
`ecole_id`, `annee_scolaire_id`, `niveau_id`, `serie_id` (facultatif : vide = toutes les séries),
`matiere_id`, `coefficient numeric(5,2) CHECK (> 0)`, `heures_semaine numeric(4,1) CHECK (>= 0)`.
- Unicité : `UNIQUE NULLS NOT DISTINCT (annee_scolaire_id, niveau_id, serie_id, matiere_id)`,
  lignes non supprimées.
- Série autorisée pour le niveau : clé composite `(niveau_id, serie_id) → niveau_serie`. Quand
  `serie_id` est vide, PostgreSQL ne vérifie pas la clé (comportement `MATCH SIMPLE`), ce qui
  correspond à « toutes les séries ».
- Le cycle du niveau est offert par l'école : DÉCL.
- Une ligne « toutes séries » et une ligne par série peuvent coexister ; la plus précise
  l'emporte (D154) : CŒUR, dans le selector qui donne le programme d'une classe.

### `classe` — D14, D16, D177

| Colonne | Règle | Garantie |
|---|---|---|
| `ecole_id`, `annee_scolaire_id`, `niveau_id` | Obligatoires | BD |
| `serie_id` | Obligatoire si le niveau a des séries, vide sinon (D16) | BD (clé composite vers `niveau_serie`) + DÉCL (obligatoire quand le niveau en a) |
| `nom` | Unique dans l'année, sans tenir compte des majuscules ; proposé « 8ème Année A » (D177) | BD |
| `salle_id` | Facultatif ; **même école** : `(salle_id, ecole_id) → salle` | BD |
| `titulaire_id` | Facultatif ; **même école** : `(titulaire_id, ecole_id) → enseignant` ; actif (CŒUR) | BD + CŒUR |
| `maitre_unique` | Faux par défaut ; vrai : la classe est confiée à son titulaire, **obligatoire** alors (D-080) | BD |

- Un calendrier existe pour le cycle du niveau dans cette année : DÉCL.
- UNIQUE `(id, ecole_id, annee_scolaire_id, niveau_id)` : cible des clés composites des
  inscriptions et des attributions.

### `attribution` — D15
`ecole_id`, `classe_id`, `programme_id`, `enseignant_id`.
- UNIQUE `(classe_id, programme_id)` : un seul enseignant par matière et par classe.
- Même année et même niveau des deux côtés : clés composites
  `(classe_id, ecole_id, annee_scolaire_id, niveau_id) → classe` et
  `(programme_id, ecole_id, annee_scolaire_id, niveau_id) → programme`. BD.
- Série du programme vide ou égale à celle de la classe : DÉCL.
- Enseignant de la même école : `(enseignant_id, ecole_id) → enseignant` ; actif : CŒUR.
- Remplacement en cours d'année : on change `enseignant_id` (D30 garde l'auteur de chaque évaluation).

### Mise en œuvre (migration `20261220090500_organisation_annee.sql`, D-017)
- `cycle_id` est recopié dans `programme` et `classe`, avec les clés composites
  `(niveau_id, cycle_id) → niveau`, `(ecole_id, cycle_id) → ecole_cycle` (programme) et
  `(annee_scolaire_id, cycle_id) → calendrier` (classe) : « cycle proposé » et « calendrier
  du cycle ouvert » sont garantis par la base (BD au lieu de DÉCL).
- `calendrier_periode` porte `annee_scolaire_id` (clé composite vers le calendrier) ;
  `attribution` porte `annee_scolaire_id` et `niveau_id` (clés composites vers classe et programme).
- `programme.heures_semaine` : `numeric(5,2)` ; `programme.type_salle` (facultatif, valeurs de `salle.type`).
- Déclencheurs : `outil_annee_ouverte` (toute table annuelle : `ANNEE_CLOTUREE`, ligne de l'année
  verrouillée en partage), `annee_scolaire_controler` (statut à sens unique, année clôturée figée,
  dates qui gardent les périodes), `calendrier_periode_controler` (`PERIODE_HORS_ANNEE`),
  `classe_controler_serie` (`SERIE_REQUISE`), `attribution_controler_serie` (`PROGRAMME_AUTRE_SERIE`).
- Une série donnée à un niveau sans série est refusée par la clé `(niveau_id, serie_id) → niveau_serie`.

---

## 5. Tranche T1 — Scolarité

### `eleve` (globale) — D17, D20, D85, D94

| Colonne | Type | Règle | Garantie |
|---|---|---|---|
| `matricule_national` | text | Facultatif ; **unique si renseigné** ; attribué par le cloud seulement (D85) | BD + CŒUR |
| `nom`, `prenom` | text | Obligatoires | BD |
| `nom_recherche` | text | Nom et prénom sans accents ni majuscules, calculé par le cœur à chaque écriture ; index `pg_trgm` pour la recherche approchée | CŒUR + BD (index) |
| `sexe` | text | `IN ('M','F')` | BD |
| `date_naissance` | date | **Facultative** : un élève sans acte de naissance s'inscrit quand même, avec un signalement | BD |
| `lieu_naissance`, `nom_pere`, `nom_mere` | text | Facultatifs ; état civil, pas des contacts (D20) | BD |
| `utilisateur_id` | uuid | Facultatif, unique : compte du portail élève | BD |
| `fusionnee_dans_id` | uuid → eleve | Facultatif ; `CHECK (fusionnee_dans_id <> id)` | BD |

- **Pas d'`ecole_id`** : l'élève est global (D17). Une école ne le voit qu'à travers une
  inscription (D19) : ce sont les selectors qui l'appliquent.
- `CHECK (date_naissance IS NULL OR date_naissance > DATE '1950-01-01')` **[HYPOTHÈSE]** :
  garde-fou contre les fautes de frappe ; à confirmer.
- Pourquoi `nom_recherche` est calculé par le cœur et non par PostgreSQL : la fonction
  `unaccent` n'est pas déclarée immuable, donc PostgreSQL ne l'accepte pas dans une colonne
  calculée.

### `matricule_ecole` — D85, D86
`ecole_id`, `eleve_id`, `matricule`. UNIQUE `(ecole_id, eleve_id)` et UNIQUE `(ecole_id, matricule)`.
Format par défaut `<année d'entrée>-<numéro>` (ex. `2026-0451`).

**[ADAPTATION] Table `compteur_matricule`** (portée **locale** : elle ne circule pas, comme `compteur_sequence` dans la référence) (`ecole_id`, `annee_code`, `dernier_numero` integer,
UNIQUE `(ecole_id, annee_code)`). Le numéro est pris par une seule instruction qui incrémente
et renvoie le compteur, ce qui verrouille la ligne : deux secrétariats qui inscrivent en même
temps ne peuvent pas obtenir le même numéro. La contrainte UNIQUE reste le dernier rempart.

### `tuteur` (école) — D23, D24
`ecole_id`, `nom`, `prenom`, `telephone` (même format que `utilisateur`), `profession`,
`utilisateur_id` (facultatif, unique par école). UNIQUE `(id, ecole_id)`.
Les colonnes de messagerie (canal préféré, consentement WhatsApp…) arrivent avec T6.
Pas de tuteur global (D24) : une recherche par téléphone ne sort jamais de l'école.

### `inscription` (école + année) — D21, D22, D96, D97

| Colonne | Type | Règle | Garantie |
|---|---|---|---|
| `ecole_id`, `annee_scolaire_id` | uuid | Obligatoires | BD |
| `annee_id` | uuid | Recopiée de l'année scolaire, protégée par `(annee_scolaire_id, ecole_id, annee_id) → annee_scolaire` | BD |
| `eleve_id` | uuid | Obligatoire | BD |
| `niveau_id` | uuid | Obligatoire : fixé à l'inscription | BD |
| `serie_id` | uuid | Obligatoire si le niveau a des séries ; `(niveau_id, serie_id) → niveau_serie` | BD + DÉCL |
| `classe_id` | uuid | **Vide jusqu'à la répartition** ; ensuite une classe de la même école, de la même année et du même niveau : `(classe_id, ecole_id, annee_scolaire_id, niveau_id) → classe` | BD |
| `date_entree` | date | Obligatoire | BD |
| `date_sortie` | date | `CHECK (date_sortie IS NULL OR date_sortie >= date_entree)` | BD |
| `statut` | text | `IN ('inscrit','transfere','abandon','exclu') DEFAULT 'inscrit'` | BD |
| `redoublant` | bool | `DEFAULT false` ; déduit de la décision de l'année précédente (T2) | CŒUR |
| `suffixe_homonyme` | smallint | `CHECK (suffixe_homonyme > 0)` ; attribué à la répartition (D87, D88) | CŒUR |
| `inscription_origine_id` | uuid | Inscription précédente de la **même année** et du **même élève** : `(inscription_origine_id, eleve_id, annee_id) → inscription (id, eleve_id, annee_id)` | BD |

Contraintes :
- **Sortie cohérente avec le statut :**
  `CHECK ((statut = 'inscrit') = (date_sortie IS NULL))`. Un départ a toujours une date ;
  une inscription active n'en a jamais (l'annulation d'un transfert la vide). BD.
- **Une seule inscription active par élève et par année, dans une école :** index unique
  partiel `(ecole_id, eleve_id, annee_id) WHERE statut = 'inscrit' AND deleted_at IS NULL`. BD.
- **[ADAPTATION] Entre deux écoles, ce n'est pas une contrainte de la base.** Deux écoles hors
  ligne peuvent inscrire le même enfant la même année ; si le cloud refusait la seconde ligne,
  la synchronisation de cette école serait bloquée, ce que D-009 (Q1) interdit. Le cloud le
  **détecte et le signale** aux deux écoles (étape 6 de la fusion dans la référence).
- Une inscription n'a qu'une suivante : index unique partiel sur `inscription_origine_id`.
  L'origine est au statut `transfere` : CŒUR.
- Dates d'entrée et de sortie dans celles de l'année : DÉCL.
- Série de la classe égale à celle de l'inscription : DÉCL (une clé composite ne sait pas
  comparer deux valeurs vides).
- Une inscription qui a des notes n'est jamais marquée supprimée (D22) : DÉCL à partir de T2.
- `classe_id` ne change plus dès qu'il existe une note ou une absence par cours (D21, D97) :
  CŒUR + DÉCL à partir de T2 et T4.

### `tutelle` (école + année) — D23, D25, D75, D146
`ecole_id`, `inscription_id`, `tuteur_id`,
`lien IN ('pere','mere','oncle','tante','frere','soeur','tuteur','autre')`,
`contact_principal` bool `DEFAULT false`, `acces_portail` bool.
- UNIQUE `(inscription_id, tuteur_id)`.
- **Au plus un contact principal par inscription** : index unique partiel sur `inscription_id`
  `WHERE contact_principal AND deleted_at IS NULL`. BD.
- Tuteur et inscription de la même école : `(tuteur_id, ecole_id) → tuteur` et
  `(inscription_id, ecole_id) → inscription`. BD.
- Un contact principal est exigé au plus tard à la répartition (D146) : CŒUR, dans le service
  de répartition.

### `doublon_potentiel` et `fusion_eleve` — D91 à D95bis
En T1, seulement la portée **école** (doublon créé dans une même école, D92). La portée
plateforme viendra avec la synchronisation (T3).
- `doublon_potentiel` : `eleve_a_id`, `eleve_b_id` avec `CHECK (eleve_a_id < eleve_b_id)` (paire
  dans un ordre fixe), `niveau IN ('quasi_certain','possible')`, `criteres` jsonb,
  `portee IN ('plateforme','ecole')`, `ecole_id` (obligatoire si portée école : CHECK),
  `statut IN ('a_examiner','fusionne','ecarte')`, `examine_par` et `examine_le` (obligatoires
  si le statut n'est pas `a_examiner` : CHECK). UNIQUE `(eleve_a_id, eleve_b_id)`.
- `fusion_eleve` : comme la référence (`eleve_garde_id`, `eleve_fusionne_id`, `valeurs_choisies`
  jsonb, `elements_rattaches` jsonb, `realisee_par`, `realisee_le`, `statut IN ('active','annulee')`,
  colonnes d'annulation obligatoires si `annulee` : CHECK).
  `CHECK (eleve_garde_id <> eleve_fusionne_id)`.
- Une fusion se fait dans **une seule transaction** : rattachement des inscriptions et des
  matricules, `fusionnee_dans_id`, trace.

### Mise en œuvre de la scolarité (migrations `20261220090600_scolarite.sql`, `ecole/20261220090700_compteur_matricule.sql`)
Écarts et précisions par rapport à la spécification ci-dessus :
- **[ADAPTATION]** `inscription.cycle_id` recopié, pour que « cycle proposé par l'école » et
  « niveau du cycle » soient des clés composites (`ecole_cycle`, `niveau (id, cycle_id)`).
- **[ADAPTATION]** `inscription.reparti_le` : date de répartition ; fixe l'ordre des numéros
  d'homonymes (D88). CHECK `inscription_repartition_coherente` : classe et date ensemble, numéro
  seulement dans une classe.
- `tutelle.annee_scolaire_id` recopié : la tutelle est protégée par le déclencheur d'année
  close et sa clé vers l'inscription est `(inscription_id, ecole_id, annee_scolaire_id)`.
- `annee_scolaire` reçoit `UNIQUE (id, ecole_id, annee_id)`, cible de la recopie de l'année.
- Index uniques de `matricule_ecole` sans condition sur `deleted_at` : un matricule n'est
  jamais rendu.
- `compteur_matricule` : clé primaire `(ecole_id, annee_code)` (au lieu d'un UNIQUE), table
  locale sans colonnes communes (comme `installation`).
- Déclencheurs : `inscription_controler` (dates dans l'année `DATE_HORS_ANNEE`, série requise,
  série de la classe `CLASSE_AUTRE_SERIE`, classe lue `FOR SHARE`) ;
  `annee_scolaire_garder_inscriptions` (`INSCRIPTION_HORS_ANNEE`) ; `classe_garder_serie`
  (`CLASSE_NON_VIDE` : une classe qui a des élèves ne change pas de série).
- Un déclencheur `BEFORE` passe avant les CHECK : une ligne fausse sur deux points rend le code
  du déclencheur.

### Mise en œuvre des doublons (migration `20261220090800_doublons.sql`)
- `doublon_potentiel` : unicité `(eleve_a_id, eleve_b_id, ecole_id) NULLS NOT DISTINCT` parmi
  les lignes non supprimées (une même paire peut être examinée par deux écoles) ; CHECK
  `doublon_potentiel_paire_ordonnee`, `_portee_coherente`, `_examen_coherent`.
- `fusion_eleve` : `doublon_potentiel_id` ; une fiche n'est fusionnée activement qu'une fois
  (`fusion_eleve_fusionne_unique`).
- Déclencheur `inscription_eleve` : aucune inscription créée ou déplacée sur une fiche
  fusionnée (`ELEVE_FUSIONNE`).
- `outil_annee_ouverte()` remplacée : dans une année clôturée, seule une transaction de fusion
  (`set_config('pigment.fusion', 'on', true)`) peut changer `eleve_id` ou `deleted_at` (plus les
  colonnes de suivi) ; toute autre colonne, toute insertion reste `ANNEE_CLOTUREE`.
- Portée globale, envoyée partout : doublons et fusions suivent la fiche élève.

### Tables de la référence volontairement hors de T0 et T1
`ReouverturePeriode`, `Mention`, `TypeDEvaluation` (T2) ; `ConflitSync` (T3) ; `PhotoEleve`
(plus tard) ; `Transfert` entre écoles (T7, la référence le place aussi après le pilote).

---

## 6. Concurrence : les points chauds de T0 et T1

| Situation | Risque | Parade | Garantie |
|---|---|---|---|
| Deux postes inscrivent le même élève en même temps | Deux inscriptions actives | Index unique partiel sur l'inscription active | BD |
| Deux secrétariats inscrivent deux élèves en même temps | Même matricule | Compteur verrouillé + UNIQUE | BD |
| Deux postes passent une année « en cours » | Deux années en cours | Index unique partiel | BD |
| Deux personnes répartissent dans la même classe | Suffixes d'homonymes en double | La répartition verrouille la ligne de la classe (`SELECT … FOR UPDATE`) pendant le calcul | CŒUR (verrou BD) |
| Deux personnes modifient la même fiche | Une modification en écrase une autre sans le savoir | **Verrou optimiste** : la modification ne s'applique que si `version` n'a pas changé depuis la lecture ; sinon l'erreur « modifiée entre-temps » est renvoyée | BD + CŒUR |
| Deux contacts principaux posés en même temps | Deux contacts principaux | Index unique partiel | BD |
| Fusion pendant une réinscription de la fiche fusionnée | Inscription sur une fiche fusionnée | La fusion verrouille les deux fiches ; l'inscription d'un élève connu verrouille sa fiche en partage ; déclencheur `inscription_eleve` | CŒUR (verrou BD) + BD |
| Deux fusions qui touchent la même fiche | Chaîne de fusions, inscriptions perdues | Fiches verrouillées dans l'ordre des identifiants ; redirection des fiches déjà fusionnées | CŒUR (verrou BD) |
| Deux recherches de doublons | Même paire écrite deux fois | Index unique + `ON CONFLICT` | BD |
| Clôture de l'année pendant une inscription | Inscription dans une année close | Verrou sur la ligne de l'année pendant la clôture et pendant chaque écriture annuelle | CŒUR (verrou BD) |

Tous ces cas auront un **test de concurrence** qui lance réellement deux transactions en
parallèle sur PostgreSQL (voir `TESTING.md`, phase 7).

### K12 — Risque nouveau : la séquence de synchronisation et l'ordre de validation
Si `seq` est tiré d'une séquence PostgreSQL au moment de l'écriture, une transaction longue
peut prendre le numéro 100 et **valider après** une transaction qui a pris 101. Un lecteur qui
a déjà demandé « tout depuis 100 » ne reverrait jamais la ligne 100 : **une modification
serait perdue en silence**. C'est un piège classique de ce type de synchronisation.
Parades possibles, à choisir en phase 3 :
1. ne servir que les numéros inférieurs à la plus ancienne transaction encore ouverte
   (`pg_snapshot_xmin(pg_current_snapshot())`) ;
2. attribuer `seq` dans un journal unique, sous verrou, au moment de la validation.
Ce risque est ajouté à `DOMAIN.md` § 7.

---

## 7. Récapitulatif T0 + T1

| Portée | Tables |
|---|---|
| Nationale (15) | region, prefecture, commune, localite, cycle, niveau, serie, niveau_serie, matiere, annee, type_periode, periode, role, permission, role_permission |
| Globale (4) | utilisateur, eleve, doublon_potentiel, fusion_eleve |
| École (13) | ecole, ecole_cycle, salle, enseignant, fonction, fonction_permission, affectation, ajustement_permission, historique_droit, appareil, matricule_ecole, compteur_matricule, tuteur |
| École + année (8) | annee_scolaire, calendrier, calendrier_periode, programme, classe, attribution, inscription, tutelle |

Total : **40 tables** (dont 1 ajoutée : `compteur_matricule`).

Extensions PostgreSQL requises : `btree_gist` (contrainte d'exclusion des périodes),
`citext` (identifiants), `pg_trgm` (recherche approchée des élèves). Toutes trois sont
disponibles et fournies avec PostgreSQL.

## 8. Points à valider par le porteur du projet

> **Tous validés le 2026-12-20** (1 à 6).
> Condition posée sur le point 2 : `ecole_id` et les clés composites sont **internes**. Ils ne
> sont jamais affichés ni demandés dans les interfaces de l'école : le serveur d'école les
> remplit lui-même avec sa propre identité, et ses contrats d'API ne les exposent pas.
1. **`serie` au lieu de `option`** (§ 1.1).
2. **`ecole_id` sur toutes les tables d'école**, contre D06 (§ 1.4).
3. **Code d'activation haché** (§ 3).
4. **Format de téléphone** `+224` + 9 chiffres **[HYPOTHÈSE]**.
5. **Date de naissance postérieure à 1950** **[HYPOTHÈSE]**.
6. **Un élève actif dans deux écoles en même temps** : signalé aux deux écoles, jamais refusé par le cloud (§ 5). Un changement d'école avec exeat reste un cas normal : l'ancienne inscription passe à `transfere`.

---

## 9. Tranche T2 — Évaluations, bulletins, fin d'année (section 9 de la référence)

Principe : **les moyennes ne sont jamais stockées au quotidien** ; elles se calculent à partir
des notes (D29). Seul le bulletin, à la clôture de la période, les **fige** (D43).

### `type_evaluation` et `mention` (nationales) — D28, D45
- Chargées depuis `referentiels/evaluation.json` comme les autres référentiels (identifiants
  fixés par le code, identiques au cloud et dans les écoles).
- `type_evaluation` : `code` unique (INTERRO, DEVOIR, COMPO, EXAMEN_BLANC), `libelle`.
- `mention` : `code` unique, `libelle`, `seuil_min` (0 à 100, **pourcentage de la base**,
  unique), `ordre` unique. Une mention de seuil 0 existe toujours (D45).

### `ponderation` (école + année) — D28, D41
- `calendrier_id`, `type_evaluation_id`, `poids > 0`. Unique `(calendrier, type)`.
- Poids d'un type d'évaluation dans la moyenne d'une matière, pour un cycle et une année
  (ex. composition 2, devoir 1). Reconduite à l'ouverture de l'année suivante, comme le
  programme.

### `evaluation` (école + année) — D30, D109
- `attribution_id` (donne classe, matière, coefficient), `enseignant_id` (l'auteur, **ne
  change pas** si l'attribution change, D30), `calendrier_periode_id`, `type_evaluation_id`,
  `libelle`, `date` (dans la période), `note_sur > 0`, `compte_dans_moyenne` (défaut vrai).
- Clés composites : la période est celle du calendrier du cycle de la classe, même année.
- Refus : période clôturée (sauf réouverture en cours pour la classe), date hors période,
  type sans pondération si l'évaluation compte.
- Droits : `evaluation.gerer_siennes` (l'enseignant **actuel** de l'attribution) ou
  `evaluation.gerer_toutes` (directeur, censeur).
- Supprimable seulement si toutes ses notes sont « non saisie ».

### `note` (école + année) — D27, D31, D32, D53, D54
- `evaluation_id`, `inscription_id` (la note suit l'inscription, pas l'élève, D27),
  `statut` (`non_saisie`, `notee`, `absent`, `absent_justifie`, `dispense`), `valeur`
  (obligatoire si `notee`, vide sinon, entre 0 et `note_sur`). Unique `(evaluation, inscription)`.
- Effet sur la moyenne : `notee` comptée ; `absent` = 0 ; `absent_justifie`, `dispense`,
  `non_saisie` exclues (D32).
- L'élève est dans la classe de l'évaluation et inscrit à sa date.
- Période clôturée : plus aucune saisie, sauf réouverture pour la classe (DÉCL + CŒUR).
- Une inscription qui a des notes n'est jamais supprimée ; sa répartition ne se refait plus
  (D97) : un changement de classe crée une nouvelle inscription reliée (voir plus bas).

### Calcul des moyennes (domaine, D40 à D44)
1. note ramenée sur la base du calendrier (10 ou 20) ; 2. moyenne simple par type ;
3. matière : `Σ poids × moyenne_type / Σ poids` (types notés seulement) ; 4. générale :
`Σ coefficient × moyenne_matière / Σ coefficient` (matières classées seulement) ;
5. annuelle : pondérée par `poids_moyenne_annuelle` des périodes ; 6. arrondi au centième
**seulement** à l'affichage et au bulletin.
- Matière sans note comptée = **non classée** ; élève sans matière classée = sans moyenne ni rang.
- Rang : ex aequo au même rang, le suivant sauté (1, 2, 2, 4), par classe ; les non classés
  ne comptent pas (D44). Égalité jugée au centième.
- Mention : seuil le plus haut atteint, en pourcentage de la base (D45).

### `bulletin` et `bulletin_ligne` (école + année) — D33, D43, D44, D160
- Créés à la **clôture de la période** (`periode.cloturer`), pour chaque inscription
  `inscrit` et répartie à la date de fin de la période, dans les classes du cycle.
- `bulletin` : inscription, période, `statut` (`valide`, `annule`), copies figées
  (`base_notation`, `moyenne_generale`, `rang`, `effectif_classe`, `moyenne_classe`,
  `moyenne_max`, `moyenne_min`, `mention_id`, `distinction`), `appreciation`,
  `date_generation`. Un seul bulletin valide par inscription et période (index partiel).
- `bulletin_ligne` : une par matière : `matiere_id`, `programme_id`, `coefficient`,
  `moyenne` (vide = non classée), `compte_dans_moyenne`, `rang_matiere`,
  `moyenne_classe_matiere`, `enseignant_nom` (texte figé), `appreciation`.
- Après génération, seules les appréciations changent (`bulletin.apprecier_siennes` pour le
  titulaire ou l'enseignant de la matière, `bulletin.apprecier_toutes`), tant que l'année
  n'est pas clôturée. Une appréciation est proposée d'après la mention, jamais imposée.
- Clôture refusée si des notes sont encore « non saisie » ? **Non** : elles sont **signalées**
  (nombre par classe et matière), la clôture passe (référence : « signalée à la clôture »).

### `reouverture_periode` (école + année) — D43, D46
- `calendrier_periode_id`, `classe_id`, `motif` (obligatoire), `ouverte_par`, `ouverte_le`,
  `fermee_par`, `fermee_le`. Une seule réouverture en cours par classe et période.
- Ouverture (`reouverture.ouvrir`, **directeur seul**) : période clôturée, année non
  clôturée ; les bulletins valides de la classe (et des élèves partis de cette classe vers
  une autre classe de l'école) passent à `annule`.
- Fermeture (`reouverture.fermer`) : nouveaux bulletins pour ces élèves ; les autres classes
  du cycle ne bougent pas ; les décisions de fin d'année déjà prises sont signalées.

### `distinction` (école + année) — D160
- Inscription, période, `type` (`encouragements`, `felicitations`, `tableau_honneur`),
  `accordee_par` (`distinction.accorder`). Jamais automatique (une liste peut être proposée
  d'après la moyenne). Figée sur le bulletin.

### `decision_fin_annee` (école + année) — D34
- `inscription_id` (unique), `decision` (`admis`, `redouble`, `en_attente_examen`),
  `moyenne_annuelle` et `rang_annuel` figés, `niveau_suivant_id`, `serie_suivante_id`
  (obligatoire si le niveau suivant a des séries : l'orientation), `date_decision`,
  `observation`. Permission `decision.gerer`.
- Seulement pour une inscription `inscrit`. Niveau proposé : le suivant si admis, le même si
  redouble, rien si en attente d'examen.
- `en_attente_examen` : **seule écriture permise après la clôture de l'année** (passage à
  admis ou redouble).
- À la réinscription : `redoublant` vaut vrai si la décision était `redouble`, et le niveau
  proposé est `niveau_suivant`.
- **Clôture de l'année** : refusée tant qu'une inscription en cours n'a pas de décision.

### Changement de classe après des notes — D97, R11
- Sans note : simple déplacement (déjà fait en S2).
- Avec des notes : l'ancienne inscription est close (`transfere`, à la date du changement),
  une nouvelle est créée dans la nouvelle classe, reliée par `inscription_origine_id`. Les
  notes restent sur l'ancienne ; le bulletin de la nouvelle classe compte les notes de toute
  la chaîne de l'année (D33). Matricule et tuteurs suivent. Ne compte pas comme un départ.

### Ce qui attend d'autres tranches
| Élément | Tranche | En attendant |
|---|---|---|
| Absence justifiée et dispense exigées pour `absent_justifie` et `dispense` (D53, D54) | T4 | Voir point 1 ci-dessous |
| Compteurs d'absences et de retards sur le bulletin | T4 | Colonnes vides |
| Note de conduite (D118) | T7 | Colonne vide, hors moyenne |
| Blocage de la délivrance pour impayé (D68) | T5 | Bulletin toujours délivrable |
| Examens blancs, résultats nationaux (D110, D111) | T7 | `compte_dans_moyenne` déjà là ; décision « en attente » tranchée à la main |
| Transfert entre écoles (notes reçues d'ailleurs) | T7 | Fait en TR1 (D-045) : `note_recue` |
| Impression PDF | Plus tard | Le moteur fournit les données |

### Découpage proposé
- **E1** : référentiels, pondérations, évaluations, notes (saisie en lot), feuille de notes et
  moyennes provisoires.
- **E2** : clôture de période, bulletins figés, rangs, mentions, appréciations, distinctions,
  réouverture.
- **E3** : décisions de fin d'année, réinscription guidée, clôture de l'année, changement de
  classe après notes, critère « niveau scolaire » de la répartition.

### Points T2 à valider par le porteur du projet

> **Tous validés le 2026-12-20** (point 1 : option B). D-021.
1. **`absent_justifie` et `dispense` avant T4 [HYPOTHÈSE]** : la référence les exige appuyés
   sur une absence justifiée ou une dispense enregistrée (D53, D54), qui n'existent qu'en T4.
   - A : les accepter dès maintenant ; T4 ajoutera la vérification. Simple pour l'enseignant,
     mais des notes saisies avant T4 ne seront appuyées sur rien (contraire à D53).
   - B (**recommandé**) : les refuser jusqu'à T4 ; l'élève malade reste « non saisie », qui
     est **aussi exclu** de la moyenne (même effet), et la note est signalée à la clôture.
     D53 reste respectée.
2. **Notes non saisies à la clôture [HYPOTHÈSE]** : signalées, sans bloquer la clôture.
3. **Pondérations reconduites** d'une année à l'autre, comme le programme **[HYPOTHÈSE]**.
4. **Distinctions incluses en T2** (D160) ; note de conduite en T7.

### Mise en œuvre de E1 (migration `commun/20261220090900_evaluation.sql`)
- Référentiels nationaux `type_evaluation` et `mention` (seuil en pourcentage de la base, D45 ;
  `mention_seuil_unique`, `mention_ordre_unique`).
- Clés composites cibles ajoutées : `classe_id_cycle_unique`, `calendrier_id_cycle_unique`,
  `calendrier_periode_id_calendrier_unique`, `attribution_id_classe_unique`,
  `evaluation_id_classe_unique` : une évaluation et ses notes restent dans la classe, le cycle,
  le calendrier et la période de l'attribution (internes, jamais montrées aux écoles).
- `note` : `note_valeur_coherente` (valeur seulement si notée) ; `note_unique` parmi les lignes
  actives ; « non saisie » = pas de ligne active [ADAPTATION, D-021].
- Déclencheurs `evaluation_controle`, `note_controle`, `inscription_notes`,
  `attribution_evaluations`, `ponderation_evaluations` (codes dans `erreur.rs`).
- Portée : `type_evaluation`, `mention` nationales ; `ponderation`, `evaluation`, `note`
  école-année ; envoyées partout.

### Mise en œuvre de E2 (migration `commun/20261220091000_bulletin.sql`)
- `mention.appreciation_proposee` (référentiel national).
- `calendrier_periode_cloture` : une période clôturée ne se déclôture pas, ne change pas de
  dates, ne se supprime pas.
- `reouverture_periode` : classe du cycle et de l'année (clés composites), motif non vide,
  `reouverture_periode_en_cours` (une en cours par classe et période) ; insertion refusée si
  la période n'est pas clôturée ou si des bulletins valides de la classe restent ; fermée,
  elle ne change plus.
- `outil_periode_fermee(periode, classe)` : clôturée et sans réouverture en cours, lue
  verrouillée en partage ; utilisée par `evaluation_controle` et `note_controle` (remplacés).
- `bulletin` : classe, cycle, calendrier et période copiés ; `bulletin_valide_unique` ;
  `bulletin_classement_coherent` (sans moyenne : ni rang ni mention) ; naît d'une période
  fermée pour sa classe ; seuls `statut` (valide → annulé), `appreciation` et `distinction`
  changent ; annulé, il ne change plus.
- `bulletin_ligne` : `bulletin_ligne_unique`, `_classement_coherent` ; seule l'appréciation
  change.
- `distinction` : `distinction_unique` ; élève dans une classe du cycle.
- Portée : les quatre tables école-année, envoyées partout.

### Mise en œuvre de E3 (migration `commun/20261220091100_fin_annee.sql`)
- `decision_fin_annee` : une décision en cours par inscription (`decision_fin_annee_unique`) ;
  `_classement_coherent` (pas de rang sans moyenne) ; `_niveau_coherent` (attente d'examen
  sans niveau, redoublement avec niveau) ; série par clé composite vers `niveau_serie` ;
  déclencheur : inscription en cours, redoublement dans le niveau, série requise, admis avec
  niveau s'il en existe un après (`outil_niveau_suivant`).
- `outil_annee_ouverte` (remplacé) : en année clôturée, une décision « en attente d'examen »
  passe à admis ou redouble sans toucher aux autres colonnes (moyenne, rang, base figés).
- `annee_scolaire_verifier_cloture` : passage à `cloturee` refusé si un élève inscrit est sans
  classe, une période ouverte ou rouverte, une décision manquante ; lu après le verrou de la
  ligne de l'année (les écritures annuelles la tiennent en partage).
- Portée : école-année, envoyée partout.

### Mise en œuvre de Y1 (migration `commun/20261221090000_synchro.sql`)
- `etat_synchro` (portée locale) : `partenaire_id` (école, ou identifiant nul pour le cloud),
  `dernier_recu` (≥ 0), `recu_le` ; un seul état vivant par partenaire
  (`etat_synchro_partenaire_unique`).
- `conflit_sync` (portée locale) : partenaire, appareil source (Y3), table, ligne, motif
  (`version`, `unicite`, `sens`, `invalide`), versions et copies envoyée et locale, statut
  (`en_attente`, `levee`, `garde_recue`, `refusee`, puis `garde_locale`, `garde_envoyee` en Y3),
  message, résolution (`conflit_sync_resolution_coherente` : pas d'auteur sans date). Index
  partiel des attentes par partenaire et motif.
- Les deux tables existent dans chaque base et ne circulent jamais.
- `origine_fiche` (cloud seulement, locale, hors journal ; D-055) : `table_nom` (`eleve`,
  `utilisateur`), `ligne_id`, `ecole_id` (sans clé : le directeur arrive avant son école) ;
  noté à la réception quand une école fait naître la fiche, une seule fois
  (`origine_fiche_unique`). Sert à juger si une fiche globale est connue de l'école.
- Index `frais_du_eleve_annee` (élève, année, hors supprimés ; D-055) : le compte d'un élève.

### Mise en œuvre de Y3 (D-026)
- École seulement, locales, hors journal : `cle_appareil` (empreinte de la clé, une par
  appareil, `cle_appareil_empreinte_unique`), `session_appareil` (personne, appareil, empreinte
  du jeton, ouverture, expiration, fermeture ; `session_appareil_dates_coherentes`),
  `etat_appareil` (dernière vue, écart d'horloge), `geste_marque` (clé du geste et transaction
  qui l'a posée), `geste_recu` (appareil, auteur, nature, contenu, heure de l'appareil, écart,
  statut `applique | refuse | conflit | force | abandonne`, motif, bilan, qui a tranché et
  quand ; `geste_recu_resolution_coherente`).
- `appareil.derniere_sync` n'est pas touchée par les appareils (table journalisée : la toucher
  à chaque tirage ferait partir une modification à chaque fois, E-057) : `etat_appareil` la remplace.

### Mise en œuvre de Y2 (D-025)
- Cloud seulement : `liaison_ecole` (nom déclaré, empreinte SHA-256 de la clé, école fixée au
  premier dépôt, `actif`, `revoquee_le`, dernière utilisation ; une seule clé active par école,
  `liaison_ecole_ecole_active_unique`) et `jeton_liaison` (empreinte, expiration).
- École seulement : `liaison_cloud` (une ligne : adresse, clé, qui l'a posée — vide après une
  restauration).
- École seulement (B37, D-096) : `passe_synchro` (une ligne : dernier essai, dernière réussite, résultat, phrase du
  cloud, lignes non acceptées).
- Partagé (B39, D-098) : fonction `frais_demande_a` (inscription pour les nouveaux, réinscription pour les anciens).
- Partagé (B40, D-099) : `sanction.visible_famille`, posé quand la sanction est prononcée, puis figé (déclencheur
  `sanction_visibilite`, actif aussi pendant la synchronisation).
- École seulement (B38, D-097) : `code_appareil` (un code court par appareil : empreinte, donné le, expire le,
  servi le).
- `etat_synchro.dernier_accuse` : ce que le partenaire a confirmé avoir reçu d'ici.
- Les tables locales (`etat_synchro`, `passe_synchro`, `conflit_sync`, `liaison_ecole`, `jeton_liaison`) ne sont
  pas journalisées (E-057).

## 10. Tranche T4 — Assiduité (section 12 de la référence, et `JourSansCours` de la section 14)

Principe (D49) : **on n'enregistre que ce qui manque** — aucune ligne « présent ». Une trace
`appel` dit qu'un appel a été fait, même sans absent (D176). Les compteurs sont **toujours en
demi-journées** (D58). Validé : D-028 (2026-12-21).

### Paramètres ajoutés à `annee_scolaire` — D49, D51, D52, D56, D58, D59
| Colonne | Type | Règle |
|---|---|---|
| `mode_appel` | text | `demi_journee` (défaut), `cours`, `debut_fin_journee` ; **figé dès la première absence de l'année** (CŒUR + DÉCL) |
| `delai_justification_jours` | smallint | ≥ 0, défaut 7 |
| `seuil_alerte_absences` | smallint | vide = pas d'alerte, sinon > 0 (demi-journées non justifiées dans une période) |
| `afficher_absences_bulletin` | boolean | défaut vrai |
| `transmettre_absences_transfert` | boolean | défaut vrai (servira au transfert, T7) |
Modifiables avec `annee.gerer` ; reconduits à l'ouverture de l'année suivante.

### `motif_absence` (nationale) — D50
`code` unique (MALADIE, DECES_FAMILLE, CONVOCATION, RAISON_FAMILIALE, AUTRE), `libelle`,
`actif`. Chargée depuis `referentiels/` comme les autres.

### `jour_sans_cours` (école + année) — D171, D172, D175
- `date_debut`, `date_fin` (≥ début, dans l'année), `demi_journee` (vide = journées entières,
  sinon `matin` | `apres_midi`), `cycle_id` (vide = toute l'école ; sinon un cycle offert),
  `motif` (`ferie`, `vacances`, `examen`, `evenement`, `empechement_politique`,
  `empechement_naturel`, `autre`), `libelle` (obligatoire). Chevauchements permis.
- **Couvre** une classe, une date, une demi-journée : date dans l'intervalle, cycle vide ou
  celui du niveau de la classe, demi-journée vide ou la même. Un appel `journee` n'est couvert
  que par une journée entière. Les **jours de repos** de l'année (`jours_de_repos`, D175) ont
  le même effet.
- `pas_de_cours` rend le libellé de la déclaration la plus précise (la plus courte, puis une moitié de journée,
  puis un cycle), D-092.
- Pas d'appel ni d'absence sur ce qui est couvert (refus `PAS_DE_COURS` avec le libellé).
- **Déclaré après coup** (D172) : les absences de ces jours restent, mais **ne comptent plus**
  (compteurs, alerte, bulletin) ; retirer la déclaration les fait compter de nouveau.
- `jour_sans_cours.gerer` ; retirer = `deleted_at`. Envoyée aux téléphones (l'appel s'y fait
  hors ligne).

### `appel` (école + année) — D176, D174
- `classe_id`, `date`, `demi_journee` (`matin`, `apres_midi`, `journee`), `attribution_id`
  (mode `cours`, de la classe ; vide sinon), `moment` (`debut` | `fin` en mode
  `debut_fin_journee` ; vide sinon), `fait_par` (l'auteur de la saisie, pas le compte qui
  synchronise), `fait_le` (heure de l'appareil), `recu_le` (heure du serveur),
  `ecart_horloge_secondes`, `signales` (≥ 0).
- Unique `(classe, date, demi_journee, attribution, moment)`, vides compris (index partiels,
  comme `programme.option`). Un appel refait **met la ligne à jour**.
- Cohérence par CHECK : `journee` ⇔ `moment` renseigné ; `attribution` ⇒ ni `journee` ni `moment`.

### `absence` (école + année) — D49, D50, D58, D59, D172
| Colonne | Règle |
|---|---|
| `inscription_id` | inscription `inscrit`, **répartie**, inscrite à la date ; clé composite (école, année) |
| `classe_id` | la classe de l'inscription au moment de l'appel (copie, pour la clé et l'attribution) |
| `date`, `demi_journee` | `journee` seulement en mode `debut_fin_journee` |
| `attribution_id` | obligatoire en mode `cours` (de la classe), vide sinon |
| `type` | `absence`, `retard`, `depart_anticipe` |
| `minutes_retard` | > 0 ; obligatoire pour un retard sauf en `debut_fin_journee` ; vide pour les autres types |
| `heure_depart` | seulement pour un départ anticipé |
| `statut` | `non_justifiee` (défaut), `en_attente`, `justifiee`, `refusee` |
| `journee_confirmee` | défaut vrai ; faux après l'appel du début tant que celui de fin n'est pas fait |
| `motif_absence_id` | obligatoire si `en_attente` ou `justifiee` |
| `justificatif` | `certificat_medical`, `mot_tuteur`, `convocation`, `autre` ; obligatoire si `justifiee` |
| `commentaire` | facultatif (un second événement sur la même clé y est noté) |
| `signalee_par` | obligatoire |
| `decidee_par`, `decidee_le` | obligatoires ensemble si `justifiee` ou `refusee`, vides sinon |
- Unique `(inscription, date, demi_journee, attribution)`, vide compris (index partiels).
- Tous ces liens sont garantis par CHECK et clés composites ; le mode et le jour sans cours
  par CŒUR + DÉCL (déclencheur : `PAS_DE_COURS`, `MODE_APPEL_AUTRE`).
- **Appel refait = état complet** de la demi-journée : un élève qui n'est plus signalé voit
  sa ligne retirée (`deleted_at`), **sauf** si elle a déjà un statut autre que
  `non_justifiee` (une décision prise reste).
- Mode `debut_fin_journee` (D59) : l'appel du début crée des `absence` non confirmées ; celui
  de fin les transforme (présent à la fin = `retard`, absent aux deux = `absence` qui compte
  2 demi-journées, présent au début puis absent = `depart_anticipe`).
- **Justifier** (D50, D51) : `absence.justifier` dans le délai, `absence.justifier_hors_delai`
  au-delà ; **jamais** après la clôture de la période qui contient la date, sauf réouverture
  en cours pour la classe. Une décision s'applique à **toutes les absences de l'élève ce
  jour-là, du même type** (D58). Une absence ne redevient jamais `non_justifiee`.
- Table ordinaire pour la synchronisation (pas sensible, D38).

### `dispense` (école + année) — D54
- `inscription_id`, `matiere_id` (au programme de la classe de l'inscription), `date_debut`,
  `date_fin` (≥ début, dans les dates de l'inscription), `motif` (obligatoire), `justificatif`
  (obligatoire), `accordee_par` (`dispense.gerer`).
- Liée à l'inscription : après un changement de classe avec nouvelle inscription, il faut la
  reconduire (le service le propose).

### `absence_enseignant` (école + année) — D55
- `enseignant_id` (de l'école), `date` (dans l'année), `demi_journee` (`matin` |
  `apres_midi`), `type` (`absence` | `retard`), `minutes_retard` (> 0 si retard, vide sinon),
  `statut`, `motif_absence_id` (obligatoire si `en_attente` ou `justifiee`), `commentaire`,
  `saisie_par`, `decidee_par`, `decidee_le`. Unique `(enseignant, date, demi_journee)`.
- `absence_enseignant.gerer` ; lisible avec ce droit, et par l'enseignant pour lui-même.
- **Ne va pas aux téléphones des enseignants** (sauf les siennes) [HYPOTHÈSE].

### Liens avec T1 et T2
- **Notes** (D53, D54) : le refus « jusqu'à T4 » de D-021 est levé. `absent_justifie` exige
  une absence ou un départ anticipé `justifiee` de l'élève (chaîne d'inscriptions) à la date
  de l'évaluation ; `dispense` exige une dispense qui couvre la matière et la date (DÉCL). Les
  requalifications sont **proposées**, jamais faites d'office (lecture `notes_a_requalifier`).
- **Bulletin** (D56) : quatre compteurs figés à la clôture (`absences_justifiees`,
  `absences_non_justifiees`, `retards`, `departs_anticipes`), sur la chaîne d'inscriptions et
  les dates de la période, sans les jours sans cours. Bulletins générés avant T4 : vides.
- **Répartition** (D97) : refaire la répartition d'un élève qui a une absence en mode
  `cours` est refusé (l'absence désigne un cours de l'ancienne classe) ; dans les autres
  modes, l'absence suit l'inscription.

### Découpage proposé
- **A1** : paramètres de l'année, motifs, jours sans cours, `appel`, `absence` ; services
  `regler_assiduite`, `gerer_jour_sans_cours`, `faire_l_appel` (demi-journée et cours),
  `appel_de_la_journee` (début et fin) ; geste téléphone `faire_l_appel` (Y3) ; lectures
  `appel_de_la_classe`, `classes_sans_appel`, `journees_a_confirmer`.
- **A2** : justifications, départ anticipé signalé en journée, dispenses, absences des
  enseignants, notes appuyées (D53, D54), compteurs au bulletin, élèves au-dessus du seuil.

### Mise en œuvre de A1 (migration `commun/20261222090000_assiduite.sql`)
- Réglages ajoutés à `annee_scolaire` (`mode_appel`, `delai_justification_jours`,
  `seuil_alerte_absences`, `afficher_absences_bulletin`, `transmettre_absences_transfert`),
  reconduits de l'année précédente par `ouvrir_annee` ; le mode se fige dès la première
  absence (déclencheur `annee_scolaire_figer_mode`, D58).
- `motif_absence` : référentiel national (`referentiels/vie_scolaire.json`).
- Unicités de `appel` et `absence` par **contrainte d'exclusion** (`appel_unique`,
  `absence_unique`) : l'attribution et le moment sont nuls hors mode `cours` et hors
  `debut_fin`, d'où `coalesce` dans la clé, et seules les lignes non retirées comptent.
- `classe` reçoit `classe_id_annee_unique (id, ecole_id, annee_scolaire_id)` : l'absence et
  l'appel pointent leur classe **dans la bonne année** par clé composite.
- Fonctions SQL partagées par le cœur et les déclencheurs : `jour_sans_cours_couvre`,
  `pas_de_cours` (jour de repos ou jour sans cours, avec son libellé) et
  `assiduite_controler_annee` (année ouverte en partage, date dans l'année, mode d'appel).
- Déclencheurs de garde : `appel_controler`, `absence_controler` (même classe que
  l'inscription, inscrit à la date, jour de cours), `inscription_garder_absences`,
  `attribution_garder_appels`, `jour_sans_cours_controler` (dans l'année).
- `dispense` et `absence_enseignant` : avec A2.

### Assouplissements (D-030, migration `commun/20261222100000_assiduite_souple.sql`)
- `annee_scolaire.mode_appel` : `demi_journee` | `journee` | `cours` (`debut_fin_journee`
  devient `journee`) ; c'est le mode du **début** de l'année. Déclencheur
  `annee_scolaire_figer_mode` retiré (écart à D58).
- `changement_mode_appel` (école + année) : `depuis` (premier jour du nouveau mode),
  `mode_appel` ; un seul changement vivant par jour (`changement_mode_appel_depuis_unique`).
- `mode_appel_du(annee, jour)` : le mode en vigueur ce jour-là ; `assiduite_controler_annee`
  le consulte, si bien que la base refuse une absence qui ne suit pas le mode de son jour.
- `absence.journee_confirmee` et sa contrainte retirées : un appel seul est définitif.

### Mise en œuvre de A2 (D-031, migration `commun/20261222110000_assiduite_justification.sql`)
- Fonctions partagées : `inscriptions_de_la_chaine` (l'inscription et celles dont elle
  descend), `periode_de_la_classe`, `absence_justifiee_le`, `dispense_couvre`,
  `compteurs_absences` (règles de comptage : SERVICES.md A2).
- `absence` : déclencheur `absence_decision` (jamais de retour à `non_justifiee` ; période
  clôturée sans réouverture : `PERIODE_CLOTUREE`) ; colonne `signale_hors_appel`
  (seulement pour un `depart_anticipe`, `absence_hors_appel_depart`), qu'aucun appel ne retire.
- `dispense` (inscription, matière, dates, motif, justificatif, accordée par) ; déclencheur
  de contrainte `dispense_controle` : dans le temps passé à l'école cette année (toutes les
  inscriptions de l'élève, B25), matière au programme d'une de ses classes,
  et pas de note « dispensé » laissée sans appui si elle est retirée ou raccourcie.
- `absence_enseignant` (enseignant, date, demi-journée, type, minutes, statut, motif,
  décision) : une ligne par enseignant et demi-journée (`absence_enseignant_unique`), dans
  une année de l'école, décision cohérente.
- `bulletin` : quatre compteurs (`absences_justifiees`, `absences_non_justifiees`, `retards`,
  `departs_anticipes`), calculés à la clôture et figés par `bulletin_controler`.
- `note_controler` remplacé : `absent_justifie` et `dispense` doivent s'appuyer sur une
  justification et une dispense.
- Tirage : `dispense` vers qui suit la scolarité, les résultats ou l'assiduité, et
  l'enseignant pour ses classes ; `absence_enseignant` vers la direction et l'enseignant
  concerné.

## 11. Tranche T5 — Finances (section 13 de la référence) — PROPOSÉ (D-032)

Règles reprises : D60 à D71, D142, D143, D148, D150, D161 (avances, remboursements,
dépenses et paiement en ligne écartés en v1). Principes : chaque école paramètre tout,
chaque année ; rien n'est obligatoire (une école sans tarif ne doit rien, sans politique
d'impayé ne bloque rien) ; montants en GNF, `bigint` ; un paiement n'est jamais modifié ni
supprimé (annulation motivée, puis nouveau reçu) ; les finances ne vont jamais à une autre
école (le cloud n'en garde qu'une sauvegarde, D39) ; elles ne touchent jamais une note ni un
bulletin figé (D43).

### `mode_paiement` (nationale) et `ecole_mode_paiement` (école) — D65
- Référentiel `referentiels/finances.json` : code, libellé, `reference_obligatoire`.
- L'école choisit les siens (au moins un pour encaisser).

### `type_frais` (école) — D60
- Code unique par école, libellé, catégorie (`scolarite`, `inscription`, `reinscription`,
  `examen`, `tenue`, `cantine`, `transport`, `fournitures`, `activite`, `autre`),
  `obligatoire` (sinon : à la souscription), `actif`. Jamais effacé : désactivé.

### `tarif` et `echeance_tarif` (école + année) — D61, D62
- Tarif : type de frais, portée **école**, **cycle** ou **niveau** (jamais cycle et niveau
  ensemble ; cycle offert par l'école), montant > 0. Unique par (année, type, cycle, niveau),
  vides compris. Le plus précis l'emporte : niveau, puis cycle, puis école.
- Échéancier : libellé, date limite dans l'année, montant > 0 ; unique par date ; la somme
  fait le montant du tarif (contrôlée en base, différée à la fin de la transaction).
- Quatre modèles proposés, toujours modifiables : paiement unique, par période du
  calendrier du cycle, mensuel (au jour choisi, fin de mois si le jour manque), tranches
  libres ; parts égales arrondies au franc, le reste sur la dernière.
- Reconduits par `ouvrir_annee` (dates décalées d'un an), puis ajustés.

### `frais_du` et `echeance_eleve` (école + année) — D63, D62
- Frais : inscription, tarif (même année), `montant_initial` figé (ajustable à la création),
  `statut` `actif` | `annule` (motif). Un seul frais actif par (inscription, tarif) et un
  seul par type de frais sur la chaîne d'inscriptions de l'année.
- Créé avec l'inscription pour les types obligatoires, au tarif du **niveau de
  l'inscription** (connu même sans classe) ; à la souscription pour les autres. Arrivée en
  cours d'année : seules les échéances à venir sont proposées (au moins la dernière).
- Restant dû = montant initial − réductions actives − lignes de paiements valides ;
  calculé, jamais stocké ; jamais négatif (trop-perçu refusé, D66).
- Échéancier de l'élève : copié du tarif, ajustable (facilité de paiement), somme =
  montant initial − réductions. Les paiements remplissent les échéances dans l'ordre des
  dates ; l'état (payée, partielle, en retard) est calculé.
- Changement de classe : frais et paiements restent sur l'inscription d'origine ; le compte
  se lit sur toute la chaîne. Départ : les frais restent dus, l'école décide de les annuler.
- Un frais payé ne s'annule pas avant l'annulation de ses paiements.

### `type_reduction` (école) et `reduction` (école + année) — D64, D142
- Type : code, libellé, mode `pourcentage` | `montant`, valeur par défaut, actif.
- Réduction : frais, type, mode, valeur (pourcentage ≤ 100), **montant figé** à l'octroi
  (pourcentage du montant initial, arrondi vers le bas), motif, accordée par, statut
  `active` | `annulee`. Jamais au-delà du restant dû. Répartie proportionnellement sur les
  échéances non payées. Fratrie (tuteur commun) **proposée**, jamais appliquée seule.

### `paiement` et `paiement_ligne` (école + année) — D66, D70, D148
- Paiement : numéro de reçu `<école>-<appareil>-<année>-<séquence>` unique par école, date,
  montant > 0, mode accepté, référence si le mode l'exige, nom du payeur, tuteur connu
  (facultatif), encaissé par, statut `valide` | `annule` (motif, par, quand).
- Lignes : un frais par ligne, montant > 0, jamais au-delà du restant dû ; la somme fait le
  paiement ; un paiement peut régler plusieurs élèves. Répartition proposée : échéances les
  plus anciennes d'abord.
- Jamais modifié : seule l'annulation est permise (base). Tables **sensibles** de la
  synchronisation (D38, D70) : une annulation concurrente se tranche à la main.
- Séquence des reçus : par appareil, jamais réutilisée (le code d'appareil non plus, D148) ;
  celle du serveur dans `compteur_recu` (portée locale, comme le matricule).
- Données du reçu fournies par le moteur, montant **en toutes lettres** compris ; le PDF
  vient avec l'étape des documents (Q6) ; une réimpression porte « DUPLICATA ».

### `arrete_caisse` (école + année) — D69, D150
- Par (année, utilisateur, date) : totaux figés (espèces, autres modes, annulations du
  jour), espèces comptées, écart, commentaire obligatoire si écart, `brouillon` | `valide`
  (par `caisse.valider`, pas sur son propre arrêté). Validé : figé. Un paiement daté d'un
  jour déjà arrêté (reçu tard d'un téléphone) entre dans l'arrêté suivant.

### `politique_impaye` et `derogation_impaye` (école + année) — D68, D143
- Politique : type de frais (vide = tous), conséquence (`alerte`,
  `bloquer_delivrance_bulletin`, `bloquer_reinscription`, `signaler_exclusion`), jours après
  l'échéance, montant minimal, actif. Reconduite d'une année à l'autre.
- Dérogation : inscription, conséquence, motif, date de fin (vide = fin d'année), accordée
  par `impaye.deroger`.
- Évaluées au moment de l'action (liste des impayés, réinscription, délivrance) ; rien
  n'est écrit. L'impayé d'une année bloque la réinscription dans les années suivantes de la
  même école (D143). L'exclusion n'est jamais automatique.

### Liens avec T1, T2 et T3
- `inscrire` crée les frais obligatoires dans sa transaction ; la réinscription guidée (E3)
  consulte `bloquer_reinscription` ; le bulletin reste calculé et figé, seule sa
  **délivrance** est conditionnée (lecture `delivrance_autorisee`, branchée sur l'étape des
  documents).
- Téléphones : rien de financier sans permission financière (tirage) ; le transfert vers
  une autre école n'emporte aucune donnée financière.

### Mise en œuvre de F1 (2026-12-21)
- `type_frais.code` : `^[A-Z0-9_]{1,20}$`, unique par école ; retirer un type le rend
  inactif (il reste lisible) ; un type inactif ne reçoit pas de nouveau tarif
  (`TYPE_FRAIS_INACTIF`, base et service).
- `tarif` : une portée au plus (cycle **ou** niveau, `tarif_portee_simple`) ; un seul tarif
  vivant par année, type et portée (`tarif_portee_unique`) ; montant > 0.
- `echeance_tarif` : clé `(tarif_id, ecole_id, annee_scolaire_id)` ; une échéance par date ;
  la somme des échéances vivantes égale le montant, ou il n'y en a aucune
  (`ECHEANCIER_INCOMPLET`, déclencheurs différés sur `tarif` et `echeance_tarif`).
- `annee_scolaire` : changer ses dates est refusé si une échéance en sortirait.
- **[ADAPTATION]** un mode retiré par l'école est marqué supprimé (`deleted_at`), puis
  recréé s'il est repris.

### Mise en œuvre de F2 (2026-12-21)
- `frais_du` porte `eleve_id` et `type_frais_id` (clés composites vers `inscription` et
  `tarif`) : un seul frais actif par (école, élève, année, type), index
  `frais_du_actif_unique` ; la création passe par `ON CONFLICT DO NOTHING`.
- `frais_du.montant_initial` figé (`MONTANT_FIGE`) ; un frais annulé ne redevient pas actif ;
  il naît sur une inscription en cours (`INSCRIPTION_INACTIVE`).
- `echeance_eleve` : comme `echeance_tarif`, clé `(frais_du_id, ecole_id,
  annee_scolaire_id)`.
- `type_reduction.valeur_defaut` et `reduction.valeur` : `bigint` (pourcentage entier 1 à
  100, ou GNF) **[ADAPTATION]**. `reduction.montant` figé (`REDUCTION_FIGEE`).
- Vérifié en fin de transaction (`frais_du_verifier`) : réductions actives ≤ montant
  initial ; échéances vivantes = montant initial − réductions, ou aucune. F3 y ajoutera les
  paiements.
- Un tarif sous des frais actifs ne se retire pas (`TARIF_UTILISE`).

### Mise en œuvre de F3 (2026-12-21)
- **Au bureau seulement** (D-032 point 5, validé) : un paiement venu d'un appareil
  `mobile` est refusé (`ENCAISSEMENT_AU_BUREAU`, service et base).
- **Pas de table `compteur_recu`** **[ADAPTATION]** : la séquence est lue dans `paiement`
  (`max(sequence) + 1` par école, année et code d'appareil, sous verrou consultatif) ;
  unique en base (`paiement_sequence_unique`, `paiement_numero_unique`). Une restauration
  ne peut donc pas la faire reculer. Préfixe : le code officiel de l'école, sinon les six
  premières lettres de son nom.
- `paiement` figé (déclencheur) : seuls changent le statut `valide → annule` (motif, par,
  quand), le nombre d'impressions (croissant), et une fois chacun `arrete_caisse_id` et
  `arrete_annulation_id`. Jamais effacé, ni lui ni ses lignes (`PAIEMENT_FIGE`). Année
  clôturée : seule la réimpression reste permise.
- `paiement_ligne` : un frais par ligne ; la somme des lignes = montant
  (`PAIEMENT_INCOMPLET`, fin de transaction). `frais_du_verifier` compte maintenant les
  lignes des paiements valides : réductions + versé ≤ montant initial (`TROP_PERCU`) ; un
  frais payé ne s'annule pas (`FRAIS_PAYE`).
- `arrete_caisse` : par (année, utilisateur, jour) ; totaux (espèces reçues, espèces
  rendues, autres modes, nombre de paiements, retardataires), espèces comptées, écart
  calculé (`arrete_caisse_ecart_calcule`), commentaire si écart. À la validation, les
  paiements comptés lui sont rattachés (`arrete_caisse_id`) ; si la caisse a changé depuis
  le brouillon : `ARRETE_A_REFAIRE`.
- **[ADAPTATION]** l'auteur peut valider son propre arrêté s'il a `caisse.valider` (le
  directeur d'une petite école est souvent seul au bureau) ; « pas sur son propre arrêté »
  ci-dessus n'est donc pas appliqué. **[HYPOTHÈSE]** l'annulation d'un paiement déjà arrêté
  (espèces) entre en « espèces rendues » dans l'arrêté suivant de celui qui annule
  (`arrete_annulation_id`).

### Mise en œuvre de F4 (2026-12-21)
- `politique_impaye` : une par (année, conséquence, type de frais ; vide = tous), index
  unique `NULLS NOT DISTINCT` ; délai ≥ 0, minimum vide ou > 0 ; retirer = `actif` faux ;
  reconduite par `ouvrir_annee`.
- `derogation_impaye` : porte `eleve_id` (clé composite vers l'inscription) ; une active
  par (élève, année, conséquence) ; une nouvelle remplace l'ancienne, qui passe `retiree`
  (par qui, quand) **[HYPOTHÈSE]** ; figée sinon (`DEROGATION_FIGEE`). Pas de date de fin :
  sans fin.
- Arriérés (D-033) : le verrou de clôture laisse passer `paiement`, `paiement_ligne` et
  `derogation_impaye` ; la date d'un paiement est dans l'année ou après sa fin sans être
  future ; le lien paiement → arrêté ne porte plus l'année (`(arrete_caisse_id, ecole_id)`).
- Rien n'est stocké des conséquences : elles se calculent à la lecture.

### Découpage proposé
- **F1** : modes acceptés, types de frais, tarifs, échéanciers (quatre modèles),
  reconduction.
- **F2** : frais des élèves (création à l'inscription, souscription, arrivée en cours
  d'année, rattrapage des frais manquants, annulation), échéancier de l'élève, réductions
  (dont fratrie proposée), compte de l'élève.
- **F3** : encaissement (reçu, plusieurs élèves, répartition proposée), annulation, données
  du reçu, arrêté de caisse — la caisse d'une journée tombe juste.
- **F4** : politiques d'impayés, dérogations, liste des impayés, blocages (réinscription,
  délivrance), tirage et geste téléphone s'il est retenu.

## 12. Tranche T6 — Portails et communication (sections 10 et 17 de la référence) — VALIDÉ (D-034)

Règles reprises : D72 à D79, D84 (portails et comptes), D125 à D132, D168 à D170
(communication), D39 (le cloud n'écrit pas les données de l'école), D68 (bulletin délivrable).
Le catalogue des permissions a déjà tout ce qu'il faut (`compte_portail.gerer`,
`demande_portail.traiter`, `portail.*_consulter`, `portail.demande_envoyer`,
`message.envoyer`, `message.envoyer_siennes`, réglage et suivi des messages).
Pas d'interface : le moteur offre des services et des lectures, le cloud des routes JSON (Q4).

### Ce qui existe déjà
- `utilisateur` (identifiant unique, téléphone unique D76, contacts vérifiés, mot de passe ou
  code d'activation), `eleve.utilisateur_id`, `tuteur.utilisateur_id` (un compte par fiche
  tuteur d'une école, D74), `tutelle.acces_portail` (défaut : contact principal, D75) et
  `regler_acces_portail`.
- Rôles `parent` et `eleve` sans affectation (D73).

### Comptes (cloud) — D77, D84
- La personne crée son compte **au cloud** : identifiant (téléphone ou e-mail), mot de passe
  (argon2, déjà utilisé), au moins un contact vérifié par un code à usage unique (haché,
  durée limitée). Mot de passe oublié : code envoyé au contact vérifié choisi.
- Création **en secours** par l'école (`compte_portail.gerer`) : identifiant fourni par
  l'école, code d'activation remis en main propre (colonne existante).
- Nouvelle table `code_verification` (globale, **cloud seulement**) : utilisateur, canal
  (`sms`, `email`), but (`verifier_contact`, `mot_de_passe`), code haché, expire_le,
  utilise_le, essais. Ne circule jamais.

### `rattachement_compte` (école) — D77, D84
Trace d'un rattachement fait à l'école, qui attend sa confirmation.

| Colonne | Règle |
|---|---|
| `cible` | `tuteur` ou `eleve` ; `tuteur_id` ou `eleve_id` selon la cible (un seul renseigné) |
| `utilisateur_id` | Le compte (sans clé étrangère tant que la ligne du compte n'est pas arrivée) |
| `forme` | `qr` (code signé, vérifié sur place) ou `saisi` (code court, vérifié au cloud) |
| `code_court` | Si `saisi` |
| `statut` | `en_attente`, `confirme`, `rejete`, `detache` |
| `identite_verifiee_par` | L'utilisateur qui a vu la pièce ou le tuteur en personne (obligatoire) |
| `motif_rejet` | Si `rejete` (code expiré, compte inconnu ou fermé) |

- **Un seul rattachement actif** par fiche (index partiel) ; détacher = statut `detache`
  et `utilisateur_id` remis à vide sur la fiche, jamais d'effacement.
- **QR** : il porte le compte, l'expiration et une signature du cloud (Ed25519) ; le serveur
  d'école la vérifie **hors ligne** avec la clé publique du cloud reçue à la liaison (Y2).
  Un QR faux ou expiré est refusé tout de suite.
- **Code saisi** : 8 caractères, valable 7 jours **[HYPOTHÈSE]** ; seul le cloud sait à
  quel compte il renvoie ; le rattachement reste `en_attente` jusqu'à la synchronisation.
- **Confirmation** : à la synchronisation, le cloud envoie à l'école la ligne `utilisateur`
  du compte (nom, prénom, identifiant ; **jamais** le mot de passe ni les codes) ; à sa
  réception, l'école renseigne `tuteur.utilisateur_id` ou `eleve.utilisateur_id` et passe le
  rattachement à `confirme`. Un code saisi inconnu ou expiré revient comme refus de ligne
  (D-024 point 3) et passe le rattachement à `rejete`.

### Lectures des portails parent et élève (cloud) — D77, D79
- Elles lisent les copies reçues des écoles, **à la date de leur dernière synchronisation**,
  rendue avec chaque réponse (« à jour au … »).
- Un parent voit ses enfants dans toutes les écoles où une fiche tuteur est liée à son
  compte, seulement les inscriptions dont la tutelle a `acces_portail` ; un élève, ses
  propres inscriptions. Chaque lecture exige la permission `portail.*` du rôle dans l'école
  (ajustable par l'école).
- Lectures : enfants et inscriptions ; notes publiées ; bulletins **délivrables**
  (`delivrance_autorisee`, D68) ; absences, retards et dispenses ; compte de l'élève, reçus
  (parent seulement) ; demandes envoyées et leurs réponses ; boîte de réception.
- Jamais `ecole_id` ni une donnée d'un autre élève (hors rang et moyenne de classe du bulletin).

### `demande_portail` (école + année, **écrite au cloud**) — D78
Colonnes de la référence : inscription, auteur (le parent), type
(`justification_absence`, `modification_contact`, `recours_sanction`, `message`),
`absence_id` ou `sanction_id` selon le type, contenu, envoyée le, statut
(`envoyee`, `acceptee`, `refusee`), réponse, traitée par / le.
- Le parent l'écrit au cloud et ne la modifie plus ; elle descend à l'école, **seule à la
  traiter** ; la réponse remonte. Accepter ne change rien d'autre (l'école justifie
  elle-même l'absence, corrige le téléphone…).
- `recours_sanction` attendra les sanctions (T7) : type accepté par la base, refusé par le
  service tant que T7 n'est pas faite **[ADAPTATION]**.

### Communication — D125 à D132, D168 à D170
Tables de la référence, sans changement de fond :
- `configuration_canal` (école) : canal `sms`, `whatsapp`, `email` ; mode `plateforme`
  ou `compte_ecole` ; nom d'expéditeur ; actif. Les clés d'un compte d'école restent au
  cloud (table cloud seulement `cle_fournisseur`, chiffrée).
- `modele_message` (école) : événement (vide = manuel), canal (`portail` compris), objet,
  contenu à champs `{prenom_eleve}`… ; modèles de départ fournis par la plateforme (D170).
- `regle_notification` et `regle_notification_modele` (école + année) : désactivées au
  départ, reconduites à l'ouverture de l'année ; une règle ne s'active qu'avec un modèle
  `portail` et un modèle par canal externe choisi.
- `message` (école + année) : origine, événement, auteur, public, cible, objet, contenu,
  canaux externes, forme (`copie` ou `avis`), programmé pour, statut
  (`brouillon`, `en_file`, `traite`, `annule`), `textes_externes`, `sources` (unique par
  école : un fait n'est annoncé qu'une fois).
- `destinataire_message` (école + année) : tuteur, enseignant ou utilisateur ; élève
  concerné ; adresse figée. Liste figée à la mise en file.
- `statut_envoi` (école + année) : une ligne par destinataire et par canal, **écrite d'un
  seul côté** (le cloud pour les canaux externes et la lecture des portails parent et élève ;
  l'école pour la lecture du personnel).
- `mouvement_credit_message` (école, **écrite au cloud**) : achat, consommation,
  ajustement ; le solde est la somme.
- `tuteur` : colonnes `canal_prefere` (défaut `sms`), `consentement_whatsapp` (défaut
  faux), `refuse_automatiques` (défaut faux) **[HYPOTHÈSE sur le nom]**.
- `ecole` : plage de silence `silence_debut` 20 h, `silence_fin` 7 h (réglables).

Règles : message toujours dans la boîte de réception ; canal externe préféré puis repli ;
pas d'envoi externe la nuit ; message de groupe sans donnée individuelle ; WhatsApp
seulement avec consentement ; élèves : boîte de réception seulement ; un message annulé
ne se lit plus ; sans crédit, les envois externes attendent et la direction est alertée.
Les messages automatiques naissent dans le service du fait (appel, encaissement, clôture
de période…) ; ceux qui dépendent du temps (échéance proche à 7 jours D169, impayé, seuil
d'absences, résumé quotidien) par une **passe** lancée avant chaque synchronisation.

### Sens de la synchronisation (complète D-024 point 3)
En plus des référentiels, le cloud envoie à une école : les comptes rattachés chez elle,
`demande_portail`, `statut_envoi` (lignes du cloud) et `mouvement_credit_message`. Ce sont
les écritures du cloud prévues par D-006 (T18) ; l'école ne les modifie pas, sauf le
traitement d'une demande (statut, réponse).

### Découpage proposé
- **P1** : comptes (création, vérification, mot de passe oublié, secours), QR signé et
  code saisi, rattachement et détachement, descente des comptes, confirmation.
- **P2** : lectures des portails parent et élève au cloud, avec droits et date de
  synchronisation.
- **P3** : demandes du portail (envoi au cloud, descente, traitement, réponse).
- **P4** : messages : canaux, modèles, règles, messages manuels et automatiques,
  destinataires, boîte de réception, annulation, passe d'avant synchronisation.
- **P5** : envoi externe par le cloud (file, repli, silence de nuit, validité, crédit,
  statuts) ; fournisseurs simulés en v1.

### Mise en œuvre de P1 (2026-12-21)
- `cle_plateforme` (nationale) : la clé publique, une seule active ; la graine reste dans
  `cle_privee_plateforme` (cloud, locale), créée au premier code de liaison.
- `rattachement_compte` (école) : cible `tuteur` ou `eleve`, forme `qr`, `saisi` ou
  `secours`, `code` (QR entier ou code court), statut `en_attente`, `confirme`, `rejete`,
  `detache` ; `utilisateur_id` **sans clé étrangère** (le compte n'est peut-être pas encore
  à l'école) ; un seul rattachement vivant par fiche (index partiels) ; cohérence de la
  cible, de la forme et du statut en base.
- `confirmation_rattachement` (école, **écrite au cloud**, `portee::ECRITES_AU_CLOUD`) :
  la réponse du cloud, une par rattachement. **[ADAPTATION]** quatrième table écrite au
  cloud (D-006 en citait trois) : seule façon de dire à l'école à quel compte renvoie un
  code court.
- `code_verification` et `code_liaison` (cloud, locales) : codes hachés (Argon2 pour les 6
  chiffres envoyés ; SHA-256 pour le code court tiré au hasard, retrouvé par index).
- Synchronisation : une table écrite au cloud ne monte pas ; la descente vers une école
  porte les référentiels, ses confirmations et les comptes qu'elles confirment ; l'école
  refuse une ligne d'école qui n'est pas la sienne.

### Mise en œuvre de P3 (2026-12-22, D-036)
- `demande_portail` (école + année, **écrite au cloud**) : inscription, tuteur (la fiche par
  laquelle le parent agit), auteur (sans clé étrangère), type, absence (clé composite),
  sanction (sans clé, T7), motif proposé, téléphone proposé (format guinéen), contenu
  (2 000 caractères), envoyée le, retirée le. Cohérence du type en base.
- `reponse_demande` (école + année, écrite à l'école) : une par demande ; statut
  `prise_en_charge`, `acceptee`, `refusee` ; réponse (exigée pour un refus) ; appliquée
  (seulement si acceptée) ; traitée par / le. Une réponse définitive ne change plus
  (déclencheur).
- `absence` reçoit l'unicité `(id, ecole_id, annee_scolaire_id)`, cible de la clé composite.
- `absence_visee(demande)` (2026-12-29, D-102) : l'absence désignée ; si l'appel l'a retirée, celle du même jour qui
  reste ; sinon rien. Aucune colonne nouvelle.
- `messages_recus(école, compte)` (2026-12-29, D-103) : ce qu'un membre du personnel a reçu, une ligne par message, à lire ou
  non. Aucune colonne nouvelle.

### Routes des portails (2026-12-22, D-037)
- `session_portail` (cloud, locale) : compte, empreinte du jeton, ouverte, expire, vue,
  fermée le ; `gardee` (D-114) : sur un appareil à soi, ou de passage.
- Index `utilisateur_nom_de_connexion` (cloud, D-114) : le nom de connexion sans majuscules, espaces ni tirets.
- `tentative_connexion` (cloud, locale) : identifiant normalisé, réussie ou non, date ;
  sert la garde des 5 essais en 15 minutes. `reseau` (D-118) : l'adresse Internet de qui essaie, ou les 64 premiers bits en IPv6.
- `demande_de_code` (cloud, locale, D-118) : but, identifiant nommé, `reseau`, date. Une ligne par code demandé, que le compte existe ou non.
- Le ménage efface `reseau` après un jour (donnée personnelle) et marque les demandes de code d'hier.

### Mise en œuvre de P4a (2026-12-22, D-038)
- `tuteur` : `email`, `whatsapp`, `canal_prefere` (sms par défaut), `consentement_whatsapp`,
  `refuse_messages_automatiques`.
- `configuration_canal` (école) : canal externe, mode, nom d'expéditeur, actif ; un par canal.
- `modele_message` (école) : nom, événement facultatif, canal, objet, contenu (≤ 2000), actif.
- `message` (école + année) : origine, événement, auteur, public et sa cible (contrainte
  `message_cible_coherente`), contacts principaux seulement, objet, contenu, canaux externes,
  forme externe, `programme_pour`, statut, textes externes, sources, annulation ; figé.
- `destinataire_message` (école + année) : un seul de tuteur, enseignant, compte ; élève
  concerné ; adresse figée ; `lu_le` (personnel seulement) ; figé hors lecture.
- `lecture_message` (école + année, **écrite au cloud**) : lecture d'une famille.


### Mise en œuvre de P4b (2026-12-22, D-039)
- Migration `commun/20261226100000_notifications.sql` : `message.perime_le`, index GIN sur
  `message.sources` ; `regle_notification` (unique par année et événement, `heure_coherente`,
  `activation_coherente`, `validite_positive`) ; `regle_notification_modele` (unique par
  règle et canal, déclencheur `MODELE_INCOMPATIBLE`).
- Migration `ecole/20261226100100_passe_messages.sql` : `relecture_comptes` (locale, une
  ligne par année : dernier jour où les comptes ont été relus).
- Les deux tables de règles descendent vers tous les appareils (`Tous`).

### Mise en œuvre de P5 (2026-12-22, D-040)
- Migration `commun/20261227090000_envois.sql` : `reglage_messages` (école, plage de silence,
  `silence_coherent`) ; `envoi_message` (écrite au cloud : unique par destinataire et canal,
  un seul envoi vivant par destinataire, `parti_coherent`, tentatives ≤ 3, déclencheur
  `ENVOI_CLOS` / `ENVOI_DEJA_PARTI` / `ENVOI_FIGE`) ; `mouvement_credit` (écrite au cloud,
  `sens_coherent`, un débit par envoi).

### Mise en œuvre de T7 D1 (2026-12-22, D-042)
Migration `commun/20261228090000_discipline.sql` : `type_faute`, `type_sanction` (portée
école), `incident`, `implication`, `conseil_discipline`, `sanction` (école et année, clés
composites). Écarts à la référence (§ 16) : **[ADAPTATION]** pas de statut « exécutée »
(lu des dates) ni de colonnes `recours_*` (le recours est une `demande_portail` liée par
`sanction_id`, contrainte `demande_portail_sanction_fk`) ; `heure` en `time`. Fonctions
`jours_de_cours(classe, du, au)` et `exclu_ce_jour_la(inscription, jour)`. Déclencheurs :
`incident_controle`, `sanction_controle` (jamais effacée, annulée figée, dates, conseil,
auteur, année, durée), `absence_hors_exclusion` (verrou partagé sur l'inscription).
Synchronisation : types pour tous les appareils ; incidents pour qui consulte la
discipline et pour celui qui les a signalés ; sanctions aussi pour l'enseignant de l'élève ;
implications et conseils pour qui consulte la discipline seulement.

### Mise en œuvre de T7 D2 (2026-12-22, D-043)
Migration `commun/20261229090000_discipline_suite.sql` : réglages sur `annee_scolaire`
(`note_conduite_active`, `note_conduite_compte_moyenne`, `coefficient_conduite`,
`evaluation_pendant_exclusion`, `afficher_sanctions_bulletin`, contrainte
`annee_scolaire_conduite_coherente`) ; `note_conduite` (une par inscription et période,
déclencheur `note_conduite_controle` : active, élève réparti, période du calendrier de la
classe, ouverte, dans le barème) ; `seuil_alerte_discipline` (type ou catégorie ou toutes,
période ou année). Bulletin : `note_conduite`, `jours_exclusion`, `sanctions` (jsonb), figés
(fonction `bulletin_controler` remplacée) ; `bulletin_ligne.matiere_id` devient facultatif
pour la ligne `conduite` (une au plus par bulletin). Fonctions `jours_exclusion`,
`absent_justifie_permis` (reprise dans `note_controler`) et `discipline_archivee`.
Synchronisation : notes de conduite pour la direction pédagogique, qui saisit la conduite et
l'enseignant de l'élève ; seuils avec la discipline ; rien des années archivées sans la
permission des archives.

### Mise en œuvre de T7 TR1 (2026-12-22, D-044, D-045)
Migration `commun/20261230090000_transferts.sql` : `transfert` (l'exeat, à l'origine ; code
unique jamais rendu ; un seul émis par inscription ; déclencheurs `transfert_controle` : figé,
émis seulement avec le départ à sa date ; `inscription_exeat` : pas de retour tant qu'il est
émis) ; à l'accueil `transfert_recu` (le dossier en jsonb, sans clé vers l'origine, qui n'est
pas sur ce serveur), `note_recue` et `absence_recue` (figées, déclencheur `recu_fige`).
`compteurs_absences` compte aussi les absences reçues. Synchronisation : exeats et dossiers
reçus avec la scolarité, notes reçues avec les résultats, absences reçues avec l'assiduité.

### Mise en œuvre de T7 TR2a (2026-12-23, D-046)
Migration `commun/20261231090000_transferts_suite.sql` : `accuse_transfert` (à l'école
d'origine) et `controle_transfert` (à l'école d'accueil), toutes deux **écrites au cloud** (D39),
une par exeat et par dossier reçu ; déclencheur `transfert_recu_ailleurs` : un exeat accusé ne
s'annule plus. Réception de la synchronisation : une fiche d'élève reprise (autre auteur, même
identité) n'est pas une nouvelle version.

### Mise en œuvre de T7 TR2b (2026-12-23, D-046)
Migration `commun/20270101090000_transferts_fin_annee.sql` : `admission_recue` (à l'école
d'accueil : l'école, l'année et l'inscription d'origine sans clé, la décision, le dossier en
jsonb), une par dossier et par inscription, figée (`recu_fige`), protégée par l'année.

### Mise en œuvre de M11a (2026-12-23, D-047)
Migration `commun/20270102090000_examens_blancs.sql` :
- `session_examen_blanc` (niveau, série, période du calendrier, dates, option
  `compte_dans_moyennes`, statut `preparation | en_cours | publiee`) ; déclencheur : série
  requise, période de l'année et du cycle, dates dans la période, transitions de statut, session
  figée une fois lancée ; libellé unique dans l'année.
- `epreuve_examen_blanc` (matière au programme, coefficient, date et heures dans la session,
  note sur, correcteur) ; une par matière ; figée une fois la session lancée.
- `evaluation.epreuve_examen_blanc_id` (une évaluation par épreuve et par classe) ; une
  évaluation d'épreuve ne se modifie pas à la main (`EVALUATION_D_EXAMEN_BLANC`).
- `resultat_examen_blanc` (moyenne nullable, base, rang, mention, statut `valide | annule`) ;
  un valide par élève et par session ; figé sauf l'annulation.

Migration `commun/20270125090000_examens_blancs_suite.sql` (2026-12-29, D-105), les deux déclencheurs récrits :
- une session en cours revient en préparation, sauf si une note vivante existe (`SESSION_NOTEE`) ; au lancement, chaque
  épreuve est de nouveau vérifiée (dates, programme), puisqu'une session en préparation se modifie ;
- l'évaluation d'une épreuve se retire (suppression logique) seulement quand sa session est revenue en préparation.

### Mise en œuvre de M11b (2026-12-23, D-048)
Migration `commun/20270103090000_examens_nationaux.sql` :
- `examen_national` (référentiel national : code, libellé, niveau ; un par niveau).
- `releve_examen_national` (école et année de l'examen, inscription, élève, examen ; moyenne
  et « sur », mention, numéro, centre, référence, tous facultatifs) ; un par élève et par
  examen ; élève, inscription et examen figés ; pas de protection de la clôture.
- `note_examen_national` (ordre, intitulé, matière facultative, note, sur, coefficient).
- `outil_annee_ouverte` remplacée : deux passages de décision de plus, l'année close, depuis
  le service des relevés seulement (`pigment.releve`).

Migration `commun/20270126090000_examens_nationaux_suite.sql` (2026-12-29, D-106) : `outil_annee_ouverte` récrite avec un
troisième passage, l'année close, depuis le même service : redouble → en attente d'examen (« non admis » par erreur).

### Mise en œuvre de M9a (2026-12-23, D-049)
Migration `commun/20270104090000_emploi_du_temps.sql` (portée école-année, tirée par tous) :
- `grille_horaire` (année, libellé, `toute_l_ecole` ; une seule pour l'école par année).
- `grille_cible` (horaire, et un seul de : cycle, niveau, classe ; chacun ne suit qu'un horaire dans
  l'année) : qui suit un horaire (D-080). La classe l'emporte sur le niveau, puis le cycle, puis l'école.
- `creneau` (grille, jour 1–7, heures, cours ou pause ; EXCLUDE `creneau_chevauchement`) ;
  déclencheur : jour de repos refusé, créneau occupé figé.
- `version_emploi_du_temps` (libellé, dates, statut, version précédente, motif, publiée par et
  le ; EXCLUDE `version_emploi_du_temps_chevauchement` sur les publiées et remplacées) ;
  déclencheur : dates dans l'année, passages d'état, figée une fois publiée, publication
  refusée s'il reste un conflit bloquant (`edt_conflits_bloquants`).
- `seance` (version, attribution, classe et enseignant recopiés, jour, créneaux de début et de
  fin, heures recopiées, salle facultative, verrouillée) ; déclencheur : version en
  préparation, créneaux de la grille de la classe (`edt_grille_de`), même jour, pas de pause.
- `indisponibilite_enseignant` (enseignant, jour, heures, dates facultatives, commentaire,
  déclarée par).
- `avis_enseignant` (version, enseignant, texte, statut, réponse, traité par et le) ;
  déclencheur : version en consultation, texte figé.

### Mise en œuvre de M9b (2026-12-23, D-050)
Migration `commun/20270105090000_modifications_seance.sql` :
- `modification_seance` (séance, date, type, remplaçant, activité, nouvelle date, nouveaux
  créneaux et heures recopiées, salle, absence d'enseignant, motif, décidée par) ; un par
  séance et par date ; cohérence par type (CHECK) ; déclencheur : version publiée, jour de la
  séance dans sa validité, pas de jour sans cours, remplaçant autre, absence du titulaire ce
  jour, créneaux de la grille de la classe ; contrainte différée `CONFLIT_CE_JOUR`.
- Fonctions `edt_demi(heure)`, `edt_du_jour(annee, date)` (l'emploi du temps d'une date),
  `edt_conflit_de_modification(id)` (le premier conflit en clair).
- `absence_enseignant_id_ecole_unique` (cible de la clé composite).

### Phase 8, F1 (2026-12-23, D-052)
Migration `commun/20270106090000_finalisation.sql` : `outil_cle_recherche(texte)` (immuable) ;
`tuteur.nom_recherche` (générée, indexée) ; déclencheurs `CYCLE_UTILISE` (retrait d'un cycle)
et `CALENDRIER_UTILISE` (suppression d'un calendrier) ; `calendrier_cycle_unique` devient un
index partiel ; `classe_calendrier_fk` remplacée par le déclencheur `CALENDRIER_MANQUANT`.

### Phase 8, F2 (2026-12-23, D-053)
Migration `commun/20270107090000_exploitation.sql` : index `journal_modification_ligne`
(table, ligne, numéro), pour sauter les entrées dépassées.

### Phase 8, F3 (2026-12-24, D-054)
Migration `commun/20270108090000_performances.sql` : `inscriptions_de_la_chaine` estimée à
2 lignes (`ROWS 2`) ; `outil_numeroter_journal` numérote sa propre ligne (par `numero`) au lieu
de toutes celles de la transaction ; l'index `journal_modification_a_numeroter` disparaît.

### Phase 10, B48 (2026-12-30, D-108)
Migration `ecole/20270127090000_import_listes.sql`, tables du serveur d'école seulement, jamais envoyées au cloud :
- `import_liste` (année, nom du fichier, feuille) : une liste importée ; le fichier lui-même n'est pas gardé.
- `import_liste_eleve` (inscription, liste, `nouvel_eleve`) : qui est venu avec, et si sa fiche est née avec la liste.

### Phase 10, B49 (2026-12-30, D-109)
Migration `commun/20270128090000_departs.sql` :
- `inscription.motif_sortie` (texte, 500 signes au plus, seulement sur un `abandon`) : pourquoi l'élève a arrêté, si on le sait. Le motif
  d'un exeat reste sur `transfert`, celui d'une exclusion sur la sanction. Ne part que vers les appareils qui voient toute la scolarité.
- `transfert_controler()` : un exeat accompagne une inscription `transfere` **ou** `exclu`, toujours à sa date de sortie.

### Phase 10, B50 (2026-12-30, D-110)
Migration `commun/20270130090000_arrivees.sql` :
- `transfert_recu.rejoint`, `admission_recue.rejoint` : le dossier est arrivé après l'élève ; le retirer laisse l'inscription.
- `transfert_recu.vu_le` : la direction a vu ce que le contrôle du cloud a trouvé. Un dossier remplacé repart sans cette marque.
- `recu_fige()` : ce qui est reçu ne se modifie toujours pas ; seules la suppression logique entière et `vu_le` passent, et plus rien
  sur une ligne déjà retirée. Un dossier remplacé est une ligne nouvelle, l'ancienne reste.
- Cloud : l'accusé d'une réception retirée est retiré à la passe suivante ; une nouvelle réception en écrit un nouveau.

### Phase 10, B51 (2026-12-30, D-112)
Migration `commun/20270131090000_fiches_en_double.sql` :
- Quatre clés deviennent `DEFERRABLE INITIALLY IMMEDIATE` (`frais_du_inscription_fk`, `derogation_impaye_inscription_fk`,
  `note_recue_transfert_fk`, `absence_recue_transfert_fk`) : leurs deux côtés changent dans la même réunion.
- `outil_fusion()` : une réunion est en cours (réglage de la transaction). `outil_mis_de_cote(avant, apres)` : rien d'autre que
  `deleted_at` et les colonnes de suivi ne change. Les déclencheurs des notes, bulletins, conduite, examens blancs, dérogations, relevés
  et dossiers reçus n'acceptent rien de plus que cela, et seulement pendant une réunion.
- `outil_annee_ouverte` : pendant une réunion, `inscription_id` peut aussi changer dans une année clôturée.
- `eleve_connu_ailleurs(eleve, ecole)` : dossier reçu avec cet identifiant, ou exeat remis.
- `frais_demande_a` : pas de réinscription à qui a déjà un frais d'inscription la même année.

### Phase 10, B52 (2026-12-31, D-113)
- `commun/20270201090000_comptes_des_parents.sql` : `rattachement_compte.forme` accepte `personnel` (compte connu de l'école, sans code).
- `cloud/20270201090100_codes_perimes.sql` : `code_activation_perime` (cloud seulement, jamais envoyée) : l'empreinte des codes
  d'activation qui ont servi ou ont été remplacés, unique par compte.
