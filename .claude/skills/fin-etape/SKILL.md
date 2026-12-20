---
name: fin-etape
description: Clôturer une étape du projet — vérifications complètes, documents à jour, commit au format du projet, push sur la branche de travail, compte rendu court en français. À utiliser à la fin de chaque tranche ou phase, avant de rendre la main.
---

# Clôturer une étape

## 1. Vérifier
- `./scripts/test.sh` (démarre PostgreSQL, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, cache `.sqlx/` à jour,
  `cargo test`). Il doit sortir avec le code 0. Lancer `cargo fmt --all` d'abord.
- `PoolTimedOut` : PostgreSQL arrêté → `./scripts/dev-db.sh`, puis relancer.
- Compter les tests réussis : `grep "test result"` sur la sortie, somme des « passed ».
- Un serveur modifié : le lancer sur une base neuve (créée puis supprimée) et appeler `/sante`.

## 2. Mettre à jour `docs/`
- `PROGRESS.md` : tableau des phases, section « Fait » (compilé et testé ou non), problèmes connus,
  **prochaine tâche** précise.
- `TESTING.md` : nombre total de tests, une ligne par fichier de tests nouveau, contre-épreuves faites.
- `DECISIONS.md` : nouvelle entrée `D-0xx · date · statut` pour tout choix technique, toute
  dépendance ajoutée (justifiée), toute **[HYPOTHÈSE]** ou **[ADAPTATION]**.
- `SERVICES.md`, `DATA_MODEL.md`, `ARCHITECTURE.md` si le travail les a fait évoluer.

## 2 bis. Registre des erreurs
Toute erreur rencontrée pendant l'étape est dans `docs/ERREURS.md` (skill `/registre-erreurs`) ;
les parades générales sont promues en « Règles tirées » ou dans le skill concerné.

## 3. Commit et push
- Branche de travail indiquée par la session (jamais `main`, jamais de pull request sans demande).
- `git add -A`, message en français : titre « Phase N… : résumé », puis une liste courte de ce qui
  change et du nombre de tests réussis. Lignes d'attribution demandées par la session à la fin.
  Aucun identifiant de modèle dans le dépôt.
- `git -c push.negotiate=true push -u origin <branche>`.

## 4. Compte rendu (le porteur du projet lit sur téléphone)
- Français simple, court, sans jargon inutile : ce que le moteur sait faire de plus, en termes métier.
- Dire clairement **compilé et testé** (nombre de tests) ou **seulement rédigé**.
- Lister les **[HYPOTHÈSE]** à valider et les limites connues.
- Finir par la prochaine étape proposée et une seule question.
