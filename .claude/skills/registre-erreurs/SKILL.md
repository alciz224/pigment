---
name: registre-erreurs
description: Inscrire dans docs/ERREURS.md une erreur, un bogue, un échec de test ou de compilation, un avertissement clippy, une règle métier mal reprise ou une correction du porteur du projet, avec sa cause et sa parade, pour ne pas la refaire. À utiliser dès qu'une erreur est corrigée, et avant de coder pour relire les règles tirées.
---

# Registre des erreurs

Le registre est `docs/ERREURS.md`. Il a deux parties : **Règles tirées** (courtes, à relire
avant de coder) et **Journal** (une fiche par erreur).

## Avant de coder
Relire la section « Règles tirées » de `docs/ERREURS.md`. Les skills `/tranche-service` et
`/nouvelle-table` y renvoient.

## Quand inscrire une erreur
Dès qu'elle est corrigée, sans attendre la fin de l'étape :
- échec de compilation, de test, de clippy ou de formatage qui n'était pas une simple faute de frappe ;
- bogue trouvé par un test, une contre-épreuve ou une relecture (surtout concurrence et sécurité) ;
- règle métier mal reprise de scolaire-guinee, hypothèse contredite par la référence ;
- correction ou incompréhension signalée par le porteur du projet ;
- panne d'environnement (base arrêtée, accès refusé, outil manquant).
Ne pas inscrire : une faute de frappe corrigée aussitôt, sans leçon.

## Comment
1. **Chercher d'abord** dans le journal (`grep -i` sur un mot du symptôme). Si l'erreur y est
   déjà : ajouter la date de récidive à sa fiche (« Revue le … »), et **renforcer la parade** —
   une récidive veut dire que la parade ne suffit pas.
2. Sinon, ajouter une fiche à la fin du journal, numérotée à la suite (`E-0xx`) :

   ```
   ### E-0xx · AAAA-MM-JJ · <catégorie> · <titre court>
   - Symptôme : ce qu'on a vu (message d'erreur exact, en une ligne).
   - Cause : pourquoi.
   - Correction : ce qui a été fait (fichier).
   - Parade : ce qui empêche la récidive — un test, une contrainte en base, une ligne de skill,
     une règle de CLAUDE.md — ou « vigilance » s'il n'y en a pas.
   ```
   Catégories : `Rust`, `SQLx`, `PostgreSQL`, `Concurrence`, `Tests`, `Métier`, `Environnement`,
   `Outils`, `Méthode`.
3. **Promouvoir la parade** quand elle est générale : une ligne dans « Règles tirées » ; et si
   elle concerne une étape précise, une ligne dans le skill concerné (`/tranche-service`,
   `/nouvelle-table`, `/reference`, `/fin-etape`) ou un test qui échouerait à la récidive.
   Une parade par test ou par contrainte vaut mieux qu'une parade par vigilance.
4. Le registre part avec le commit de l'étape (`/fin-etape`).

## Règles d'écriture
- Français, une ligne par champ, sans recopier de longs journaux.
- Jamais de secret, de mot de passe ni de donnée personnelle dans le registre.
- Ne pas effacer une fiche, même devenue sans objet : la marquer « Sans objet depuis … ».
