---
name: reference
description: Consulter le dépôt de référence alciz224/scolaire-guinee pour une règle métier (décisions D01…D178, modèle de données, code et tests Python) et la reprendre correctement — métier seulement, décision citée, hypothèses marquées. À utiliser dès qu'une règle métier est en jeu ou qu'une question métier se pose.
---

# Consulter la référence métier

## Accès
- Clone attendu dans `/home/user/scolaire-guinee`. S'il manque : outil `add_repo` (owner `alciz224`,
  repo `scolaire-guinee`), cloner, puis `register_repo_root`.

## Où chercher (dans cet ordre)
1. `docs/modele-donnees.md` : tables par section et **tableau des décisions** en fin de fichier
   (`grep -n "| D47 |"` pour une décision ; `grep -n "^### NomTable"` pour une table).
2. `server/core/*.py` : règles pures (droits, connexion, appareils, année…).
3. `server/data/operations.py` et `server/data/*.py` : enchaînement des écritures.
4. `server/tests/` : **les cas attendus** — à transposer en tests Rust.
5. `referentiels/*.json`, `contracts/permissions.json` : données nationales et catalogue des droits.
6. `server/data/portees.py` : portée de chaque table (Nationale, Globale, Ecole, EcoleAnnee, Locale).

## Comment reprendre
- On reprend **le métier, pas la technique** (D-007) : ni FastAPI, ni SQLAlchemy, ni leur structure.
- Citer le numéro repris (« D81 ») dans la spécification, le commentaire SQL ou le test.
- Une décision plus récente l'emporte ; une **incohérence** de la référence est signalée par écrit
  (ex. D166 contre le tableau `Ecole`) et la règle suivie est dite.
- Avant toute hypothèse, chercher aussi dans `server/core`, `server/data` et `server/tests` (E-014).
- Rien trouvé : ne pas inventer en silence — marquer **[HYPOTHÈSE]**, l'inscrire dans `docs/DECISIONS.md`
  et le signaler dans le compte rendu. S'écarter volontairement : **[ADAPTATION]** avec la raison.
- Question qui change le métier (et que la référence ne tranche pas) : la poser au porteur du projet,
  en une phrase simple, avec les options, leurs avantages et inconvénients, et une recommandation.
- Ne jamais contredire une décision validée (`docs/DECISIONS.md`) sans le dire explicitement.
