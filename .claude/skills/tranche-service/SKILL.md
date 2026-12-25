---
name: tranche-service
description: Implémenter un ou plusieurs services (écritures) ou lectures du moteur de bout en bout — spécification dans SERVICES.md, code dans coeur, tests PostgreSQL dont concurrence, contre-épreuve, docs. À utiliser pour toute nouvelle opération métier (ex. « fais la tranche 6b », « ajoute le service gerer_salle »).
---

# Implémenter une tranche de services

Suivre les étapes **dans l'ordre**. Ne pas passer à la suivante tant que la précédente n'est pas faite.

## 1. Situer
- Lancer `/regles-prealables` : la fiche des règles déjà décidées qui touchent la tranche.
- Relire « Règles tirées » de `docs/ERREURS.md`.
- Lire `docs/PROGRESS.md` (prochaine tâche) et les décisions concernées dans `docs/DECISIONS.md`.
- Lire la partie de `docs/DATA_MODEL.md` et la ligne de `docs/ARCHITECTURE.md` § 3.3 du service.
- Chercher la règle dans scolaire-guinee avec le skill `/reference` (décision D…, `server/core/*.py`,
  `server/data/operations.py`, et **ses tests**, qui décrivent les cas attendus).

## 2. Spécifier avant de coder
Ajouter à `docs/SERVICES.md` une section par service : entrée, permission (code exact du
catalogue `referentiels/permissions.json`), garde-fous, verrous, écritures, trace, résultat,
erreurs (codes stables). Citer les D… repris. Tout ce qui n'est pas dans la référence est
marqué **[HYPOTHÈSE]** (ou **[ADAPTATION]** si on s'écarte de la référence) et listé en fin de section.

## 3. Coder (crate `coeur`, module du domaine)
Forme fixe d'un service public = **une transaction** :
1. `let mut tx = pool.begin().await?;`
2. Droits recalculés dans la transaction : `acces::droits::de(&mut tx, ctx)` puis `.exiger("x.y")`
   ou `domaine::droits::peut_*`. Si le service **change des droits** : `droits::verrouiller` d'abord.
3. Valeurs vérifiées par les types du domaine (`Texte`, `Telephone`, énumérations…) — avant la transaction si possible.
4. Verrous explicites (`FOR UPDATE`, `FOR SHARE` sur l'année) ; modification de fiche = **verrou
   optimiste** : `UPDATE … WHERE id = … AND ecole_id = … AND version = <version lue>`, 0 ligne → `Erreur::modifiee_entre_temps()`.
5. Écritures : toujours `modifie_par` et `appareil_id` depuis le `Contexte` ; `ecole_id` depuis le
   contexte, **jamais** depuis la demande. Changement de droits → `trace::tracer` dans la même transaction.
6. `tx.commit()` ; résultat typé (identifiants typés de `domaine::id`).

Requêtes : macros `sqlx::query!`, `query_scalar!`, `query_as!` (D-016). Nommer toute colonne
calculée et toute colonne en double (`AS role_id`) ; `AS "x!"` force non nul (EXISTS, IS NULL,
coalesce), `AS "x?"` force nullable (LEFT JOIN) ; `r.r#type` pour une colonne `type`. Après le code :
`./scripts/sqlx-prepare.sh`, et commiter `.sqlx/`. SQL dynamique seulement avec `AssertSqlSafe`.

Règles : pas de trait de repository ; règles pures dans `domaine` (sans SQLx) ; une étape réutilisable
reçoit `&mut PgConnection` ; montants en `i64` (GNF) ; jamais de suppression physique ; pas de texte
du client collé dans du SQL (tris et filtres = énumérations). Toute nouvelle contrainte de base passe
par le skill `/nouvelle-table`.

## 4. Tester (`crates/coeur/tests/<module>.rs`, `#[sqlx::test(migrations = false)]`)
- Un test par règle et par refus (vérifier `famille()` et `code()`), un test « refusé = rien d'écrit ».
- **Concurrence** pour chaque point chaud (`DATA_MODEL.md` § 6) : `tokio::join!` de deux appels réels,
  répété quelques fois ; vérifier l'état final en base.
- Auteur et appareil renseignés sur les lignes écrites ; trace présente quand il le faut.
- Domaine : tests unitaires dans le module.

## 5. Contre-épreuve
Pour chaque protection importante (verrou, contrôle de version, garde-fou), la retirer
temporairement (copie de sauvegarde dans le scratchpad), vérifier que le test **échoue**, restaurer,
`cmp` pour confirmer. Noter le résultat dans `docs/TESTING.md`.

## 6. Clôturer
Toute erreur corrigée en route est inscrite avec `/registre-erreurs` ; puis utiliser le skill `/fin-etape`.
