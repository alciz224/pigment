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
`./scripts/test.sh` lance tout : PostgreSQL, formatage, clippy, tests.
Les tests d'intégration utilisent `#[sqlx::test(migrations = false)]` : chaque test reçoit une
base neuve, y applique lui-même les migrations du serveur voulu (`commun/` + `ecole/` ou
`cloud/`), et la base est supprimée si le test réussit.

> Le conteneur peut arrêter PostgreSQL lors d'un redémarrage : relancer `./scripts/dev-db.sh`.
> Symptôme : `failed to connect to setup test database: PoolTimedOut`.

## Tests en place (phases 4 et 5) — 42 tests, tous réussis le 2026-12-20

| Fichier | Ce qui est vérifié |
|---|---|
| `coeur/src/erreur.rs` (3) | Traduction exacte avant suffixe ; message technique sans détail ; familles et codes |
| `coeur/tests/schema.rs` (5) | Chaque serveur a **exactement** ses tables ; toute table a une portée ; migrations rejouables ; **toute contrainte, tout index unique et tout code de déclencheur a sa traduction**, pour chaque serveur |
| `coeur/tests/journal.rs` (4) | **K12** : le numéro suit l'ordre des validations ; 10 écrivains parallèles × 15 transactions de durées variables, un lecteur qui avance son curseur ne saute rien ; chaque écriture journalisée avec sa version ; version et date de modification tenues par la base ; identifiant immuable |
| `domaine` (17) | Valeurs : téléphone (formats guinéens), e-mail, code d'appareil, textes vides ou trop longs ; clé de comparaison sans accents ; énumérations ; identifiant de référentiel figé ; **droits** : le directeur a toutes les permissions d'école et ne perd rien par ajustement, ajustement qui ajoute et retire, aucune permission verrouillée par une fonction, garde-fous d'affectation (soi-même, second directeur, rôle non affectable) et d'ajustement (directeur, rôle tenu par soi, permission verrouillée ou de plateforme) |
| `coeur/tests/enumerations.rs` (1) | Chaque énumération du domaine a exactement les valeurs du CHECK de sa colonne |
| `coeur/tests/referentiels.rs` (5) | Premier chargement complet (comptes par table) ; rechargement sans aucune écriture ni ligne de journal ; libellé modifié → version 2 ; code retiré désactivé (D05), lien retiré supprimé logiquement, puis retour sous le même identifiant ; chargement refusé = rien d'écrit ; **cloud et école ont les mêmes identifiants** |
| `coeur/tests/contraintes.rs` (7) | Téléphone unique et bien formé ; nom de salle libéré après suppression logique ; code d'appareil jamais réutilisé (D148) ; un seul serveur actif ; affectations contrôlées (D145) ; directeur et permissions verrouillées non ajustables (D47) ; fonction confinée à son école (clé composite) ; historique des droits immuable (D81) |

**Contre-épreuve K12 (faite le 2026-12-20) :** en remplaçant temporairement la numérotation à
la validation par un numéro pris à l'écriture, les deux tests K12 **échouent** (« le lecteur a
sauté des modifications »). Le test détecte donc bien le défaut qu'il doit prévenir.

**Contre-épreuve de l'idempotence (faite le 2026-12-20) :** en forçant la récriture de chaque
ligne au chargement, deux tests de `referentiels.rs` **échouent**.
