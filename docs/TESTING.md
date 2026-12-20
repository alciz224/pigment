# TESTING — Stratégie de tests

## Environnement
- PostgreSQL 16 local, lancé par `./scripts/dev-db.sh`.
- Rôle `school` avec `CREATEDB` : `#[sqlx::test]` crée une base isolée par test
  et y applique les migrations.
- Bases : `school_dev` (développement), `school_test`.

## Types de tests prévus
Unitaires (domaine), services, selectors, contraintes SQL, transactions,
concurrence (opérations simultanées de plusieurs administrateurs), cas limites.

## Commandes
`./scripts/test.sh` lance tout : PostgreSQL, formatage, clippy, cache SQLx à jour, tests.
Après tout changement de requête ou de migration : `./scripts/sqlx-prepare.sh` (D-016), puis
commiter `.sqlx/`.
Les tests d'intégration utilisent `#[sqlx::test(migrations = false)]` : chaque test reçoit une
base neuve, y applique lui-même les migrations du serveur voulu (`commun/` + `ecole/` ou
`cloud/`), et la base est supprimée si le test réussit.

> Le conteneur peut arrêter PostgreSQL lors d'un redémarrage : relancer `./scripts/dev-db.sh`.
> Symptôme : `failed to connect to setup test database: PoolTimedOut`.

## Tests en place (phases 4 à 6b) — 70 tests, tous réussis le 2026-12-20 (après passage aux macros SQLx, D-016)

| Fichier | Ce qui est vérifié |
|---|---|
| `coeur/src/erreur.rs` (3) | Traduction exacte avant suffixe ; message technique sans détail ; familles et codes |
| `coeur/tests/schema.rs` (5) | Chaque serveur a **exactement** ses tables ; toute table a une portée ; migrations rejouables ; **toute contrainte, tout index unique et tout code de déclencheur a sa traduction**, pour chaque serveur |
| `coeur/tests/journal.rs` (4) | **K12** : le numéro suit l'ordre des validations ; 10 écrivains parallèles × 15 transactions de durées variables, un lecteur qui avance son curseur ne saute rien ; chaque écriture journalisée avec sa version ; version et date de modification tenues par la base ; identifiant immuable |
| `domaine` (23) | Valeurs : téléphone (formats guinéens), e-mail, code d'appareil, textes vides ou trop longs ; clé de comparaison sans accents ; énumérations ; identifiant de référentiel figé ; **droits** : le directeur a toutes les permissions d'école et ne perd rien par ajustement, ajustement qui ajoute et retire, aucune permission verrouillée par une fonction, garde-fous d'affectation (soi-même, second directeur, rôle non affectable) et d'ajustement (directeur, rôle tenu par soi, permission verrouillée ou de plateforme) |
| `coeur/tests/enumerations.rs` (1) | Chaque énumération du domaine a exactement les valeurs du CHECK de sa colonne |
| `coeur/tests/referentiels.rs` (5) | Premier chargement complet (comptes par table) ; rechargement sans aucune écriture ni ligne de journal ; libellé modifié → version 2 ; code retiré désactivé (D05), lien retiré supprimé logiquement, puis retour sous le même identifiant ; chargement refusé = rien d'écrit ; **cloud et école ont les mêmes identifiants** |
| `domaine/connexion` (4, inclus dans les 21 du domaine) | Ordre des refus de connexion ; inconnu et mot de passe faux indiscernables ; identifiants normalisés ; mot de passe et code d'activation |
| `coeur/src/securite.rs` (2) | Empreinte Argon2id salée et vérifiable ; codes d'activation de 8 caractères de l'alphabet |
| `coeur/tests/acces.rs` (11) | Installation complète (référentiels, cycles, appareil `SRV`, directeur et sa trace, droits du directeur) ; **deux installations simultanées : une seule** ; installation refusée = rien d'écrit ; connexion (formats de numéro, refus indiscernables, compte désactivé, sans accès) ; code d'activation (empreinte seule, saisie souple, usage unique) ; contexte (appareil inconnu, compte désactivé) ; compte de secours (identifiant pris, auteur et appareil renseignés) ; garde-fous des affectations, retrait puis retour tracés avec avant / après ; ajustements et leurs garde-fous ; **deux directeurs qui se destituent au même instant : un seul y parvient** (5 répétitions) |
| `coeur/tests/etablissement.rs` (5) | Situer l'école (version, localité inconnue, réservé au directeur) ; ajouter des cycles (déjà proposés ignorés, inconnu refusé sans rien écrire, cycle repris réactivé) ; salles (nom unique sans majuscules, capacité, version, lecture) ; **deux postes modifient la même salle depuis la même version : une seule modification passe** (5 répétitions) ; enseignants (téléphone, matricule unique, compte lié exige le rôle enseignant, une fiche par compte, retrait, lecture triée, auteur et appareil) |
| `coeur/tests/personnel.rs` (4) | Fonctions (modèle copié sans permissions verrouillées, droits effectifs, code réservé, permission verrouillée ou de plateforme, code déjà pris, portail, redéfinition tracée, fonction occupée par soi, désactivation) ; appareils (code jamais réutilisé, nom libéré après révocation, second serveur, format, serveur seul non révocable, lecture) ; liste du personnel ; **rejeu automatique** (interblocage rejoué, abandon après 3 essais, refus métier jamais rejoué) |
| `coeur/tests/contraintes.rs` (7) | Téléphone unique et bien formé ; nom de salle libéré après suppression logique ; code d'appareil jamais réutilisé (D148) ; un seul serveur actif ; affectations contrôlées (D145) ; directeur et permissions verrouillées non ajustables (D47) ; fonction confinée à son école (clé composite) ; historique des droits immuable (D81) |

**Contre-épreuve K12 (faite le 2026-12-20) :** en remplaçant temporairement la numérotation à
la validation par un numéro pris à l'écriture, les deux tests K12 **échouent** (« le lecteur a
sauté des modifications »). Le test détecte donc bien le défaut qu'il doit prévenir.

**Contre-épreuve de l'idempotence (faite le 2026-12-20) :** en forçant la récriture de chaque
ligne au chargement, deux tests de `referentiels.rs` **échouent**.

**Contre-épreuve des requêtes vérifiées (D-016, faite le 2026-12-20) :** une colonne mal nommée
(`idd`) dans `contexte.rs` arrête la compilation : sans base (« no cached data for this query ») et
avec base (« column "idd" does not exist »).

**Contre-épreuve du verrou des droits (faite le 2026-12-20) :** sans le verrou par école dans
`retirer_affectation`, le test des deux directeurs **échoue 3 fois sur 3**.

**Contre-épreuves de la tranche 6b (faites le 2026-12-20) :** sans le contrôle de version dans
`modifier_salle`, le test de concurrence des salles **échoue** ; sans le garde-fou « fonction occupée
par soi », le test des fonctions **échoue**.
