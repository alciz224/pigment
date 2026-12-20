---
name: nouvelle-table
description: Ajouter ou modifier une table PostgreSQL du moteur (migration SQLx) en respectant les conventions du projet — colonnes communes, clés composites ecole_id, unicités partielles, contraintes nommées et traduites, portée. À utiliser avant d'écrire toute migration.
---

# Ajouter une table

## Avant
Relire « Règles tirées » de `docs/ERREURS.md`.

## Où
- Nouvelle migration (ne **jamais** modifier une migration déjà commitée) :
  `migrations/<commun|ecole|cloud>/<AAAAMMJJHHMMSS>_<sujet>.sql`, horodatage postérieur au dernier.
  - `commun/` : tables présentes sur les deux serveurs ; `ecole/` : propres au serveur d'école
    (portée Locale) ; `cloud/` : propres au cloud. Suivre la portée de `server/data/portees.py` de la référence.
- En tête : commentaire citant la section de `DATA_MODEL.md` et les D… repris.

## Modèle
```sql
CREATE TABLE salle (
    id       uuid PRIMARY KEY,
    ecole_id uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    nom      text NOT NULL CONSTRAINT salle_nom_non_vide CHECK (btrim(nom) <> ''),
    CONSTRAINT salle_id_ecole_unique UNIQUE (id, ecole_id)      -- cible des clés composites
);
SELECT outil_preparer_table('salle');                            -- colonnes communes, version, journal
-- SELECT outil_preparer_referentiel('t');                       -- référentiel national : code, actif
CREATE UNIQUE INDEX salle_nom_unique ON salle (ecole_id, lower(nom)) WHERE deleted_at IS NULL;
```
Une table créée avant `appareil` / `utilisateur` n'a pas encore ses clés d'auteur : `outil_lier_auteurs_de('t')`.

## Règles
- Noms en français ; énumérations = `text` + `CHECK (x IN (...))` nommée `<table>_<colonne>_valide`.
- Table d'école : `ecole_id NOT NULL` ; référence à une autre table d'école par **clé composite**
  `FOREIGN KEY (x_id, ecole_id) REFERENCES x (id, ecole_id)`. `ecole_id` reste interne (jamais exposé côté école).
- Unicités : index partiels `WHERE deleted_at IS NULL` (sauf exception justifiée, ex. code d'appareil D148).
- `ON DELETE RESTRICT` partout ; pas de suppression physique.
- Montants GNF : `bigint`, jamais de flottant. Dates : `date` / `timestamptz`.
- Invariant essentiel → en base (FK, UNIQUE, CHECK, EXCLUDE, déclencheur qui lève un code
  `RAISE EXCEPTION 'CODE' USING ERRCODE = 'P0001'`), pas seulement en Rust.
- **Toute contrainte nommée** : sa traduction dans `TRADUCTIONS` de `crates/coeur/src/erreur.rs`
  (exacte, ou couverte par un suffixe : `_non_vide`, `_valide`, `_format`, `_unique`, `_positif`…).
  Codes de déclencheur : traduction exacte.

## Côté Rust
- Ajouter la table à `TABLES` de `crates/coeur/src/portee.rs` (portée + présence).
- Nouvelle énumération : dans `crates/domaine/src/enums.rs` (macro `enumeration!`, `COLONNE = "table.colonne"`)
  et dans le test `crates/coeur/tests/enumerations.rs`.
- Mettre à jour `docs/DATA_MODEL.md` si le schéma diffère de la spécification.

## Vérifier
`./scripts/sqlx-prepare.sh` : régénère le cache `.sqlx/` sur le nouveau schéma (D-016).
`cargo test -p coeur --test schema` : chaque serveur a exactement ses tables, toute table a une
portée, toute contrainte et tout code de déclencheur ont leur traduction. Puis tester la règle elle-même
dans `crates/coeur/tests/contraintes.rs` (refus attendu via `commun::refus`).
