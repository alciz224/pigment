---
name: design-ecran
description: Dessiner ou retoucher un écran de l'application du bureau (bureau/, Svelte) pour que l'UI colle aux données du moteur et reste épurée et moderne — charte bleu éducatif et académique, dégradés, icônes, formulaires à en-tête en dégradé, états vides et de chargement, captures vérifiées puis envoyées. À utiliser pour tout nouvel écran, tout formulaire, toute retouche visuelle ou toute remarque du porteur du projet sur le design.
---

# Dessiner un écran du bureau

Le moteur décide de tout (CLAUDE.md, D-008) : l'écran **montre** ses données, il ne calcule
rien. Le design doit être **épuré** (peu d'éléments, beaucoup d'air) mais **moderne** (icônes,
dégradés, relief doux), jamais nu ni austère.

## 0. Les règles préalables
Lancer d'abord `/regles-prealables` : les décisions validées qui touchent l'écran (et son mémo
des oublis) passent avant le dessin.

## 1. Partir des données, pas d'une page blanche
- Lire le type rendu par la route (`crates/coeur/src/…`, `bureau/src/lib/types.ts`) et la
  fiche de l'écran dans `docs/ECRANS.md` (§ 4 composants, § 5 maquettes).
- Faire le tableau « champ → composant » avant d'écrire une ligne :

| Donnée du moteur | Composant | Règle |
|---|---|---|
| `titre`, `phrase` déjà rédigés | texte tel quel | ne jamais reformuler ni recomposer une phrase |
| `nombre` | gros chiffre | `toLocaleString("fr-FR")` (4 172) |
| `montant` (GNF, entier) | `Montant` | « 1 251 600 GNF », chiffres alignés (`tabular-nums`) |
| date ISO | date longue | `dateLongue()` ; dans une liste : courte |
| `etat`, `importance` | pastille de couleur + icône | une couleur = un sens, partout le même |
| liste | lignes, pas de tableau dense | 1 info principale + 1 secondaire par ligne |
| refus `{code, message}` | alerte | seulement `message`, jamais `code` |
| `ecole_id`, UUID, clés, chemins `/bureau/` | **rien** | jamais à l'écran (condition du porteur du projet) |

- Choix d'une classe : composant `ChoixClasse` (classes groupées « Cycle · Niveau »), jamais une
  liste plate (D-087).
- Ce qui n'est pas dans les données n'est pas inventé : un champ manque → le demander au moteur
  (nouvelle lecture), pas le calculer dans l'écran.

## 2. La charte (`bureau/src/style.css`, variables CSS uniquement)
- **Bleu académique** `--academique: #14306b` (profond : menu, titres, en-têtes) et **bleu
  éducatif** `--educatif: #2563eb` (vif : actions, liens, chiffres).
- **Dégradé de marque** `--degrade: linear-gradient(135deg, #14306b 0%, #1d4ed8 55%, #3b82f6 100%)`
  : en-têtes de formulaire, bouton principal, menu, bandeau d'accueil. Pas ailleurs.
- Fond `#f4f7fc`, surfaces blanches, rayon 14 px, ombre douce
  (`0 1px 2px rgb(20 48 107 / .06), 0 8px 24px rgb(20 48 107 / .08)`).
- Couleurs de sens : succès `#0f9d6b`, attention `#d97706`, alerte `#dc2626`, chacune avec son
  fond clair. Contraste texte ≥ 4.5:1.
- Police système, titres 600, chiffres `tabular-nums`.

## 3. Icônes
- `@lucide/svelte` (D-059), traits 2 px, taille 18–22 px. Une icône par espace du menu, par
  carte, par champ de formulaire et dans chaque en-tête.
- La correspondance code → icône vit dans `bureau/src/lib/icones.ts`, une seule fois ; un code
  inconnu prend une icône neutre (jamais d'erreur).

## 4. Formulaires
- Carte blanche centrée ; **en-tête en dégradé bleu** : icône dans un rond translucide, titre,
  une phrase d'aide.
- Étiquette au-dessus du champ, icône dans le champ, aide en petit sous le champ, focus bleu
  éducatif avec halo. Grandes cibles (44 px de haut).
- Un seul bouton principal (dégradé, pleine largeur) ; les autres en lien discret.
- Refus du moteur : bandeau d'alerte avec icône, sous les champs, `role="alert"`.
- Bouton désactivé tant que l'obligatoire manque ; pendant l'envoi : « … » et désactivé.

## 5. États de chaque écran
Chargement (squelette ou « Un instant… »), vide (icône, phrase `rien` du moteur, ton calme),
refus, données. Les quatre sont dessinés et essayés.

## 6. Vérifier par l'image
1. `cd bureau && npm run verifier && npm run build` (aucun avertissement).
2. `scripts/essai-bureau.sh target/debug/serveur-ecole <dossier>` prend les captures
   (`deviceScaleFactor` 2) ; adapter `essais/parcours.mjs` si l'écran change.
3. **Regarder chaque capture** (outil Read) avec cette grille : charte respectée, une icône
   par élément, rien de technique, nombres groupés, alignements, air, lisible à 1280×800.
4. Pour l'école réaliste : la base `pigment_grosse_ecole` (3 000 élèves, `scripts/mesurer.sh`).
5. Envoyer les captures avec `SendUserFile` en disant clairement : **« captures de
   l'application réelle »** ou **« maquette »** — jamais d'ambiguïté.

## 7. Clôturer
Remarque du porteur du projet sur le design → la règle va dans ce skill (et l'erreur dans
`docs/ERREURS.md` via `/registre-erreurs`). Puis `/fin-etape`.
