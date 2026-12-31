---
name: design-ecran
description: Dessiner ou retoucher un écran de l'application du bureau (bureau/, Svelte) pour que l'UI colle aux données du moteur et reste épurée — thème « Academic Blue » clair et sombre (D-104), couleurs pleines, bordures fines, icônes, formulaires, états vides et de chargement, captures vérifiées puis envoyées. À utiliser pour tout nouvel écran, tout formulaire, toute retouche visuelle ou toute remarque du porteur du projet sur le design.
---

# Dessiner un écran du bureau

Le moteur décide de tout (CLAUDE.md, D-008) : l'écran **montre** ses données, il ne calcule
rien. Le design est **épuré** (peu d'éléments, beaucoup d'air), avec des icônes et des couleurs
qui ont un sens : ni nu (E-100), ni décoré. Le porteur du projet et son responsable refusent le
« look IA » (E-178) : pas de dégradé, de cercle translucide, de reflet, de carte qui se soulève,
d'emoji ni d'animation d'entrée.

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

## 2. La charte (`bureau/src/theme.css`, D-104)
Le thème du projet `alciz224/my-tanstack-app`, en clair et en sombre. **Une couleur ne s'écrit que
dans les variables de `bureau/src/theme.css`** (règle 130), partagées avec le portail ; en ajouter une = donner son clair et son
sombre, en hexadécimal (ni `oklch`, ni `color-mix` : vieux postes Windows).

| Besoin | Variables |
|---|---|
| action, écran ouvert, choix actif | fond `--primaire`, texte `--sur-primaire` |
| lien, icône active | `--lien` |
| choisi mais pas actif, icône dans sa tuile | `--primaire-doux` ; très léger : `--primaire-pale` |
| page, carte, champ | `--fond`, `--surface`, `--champ` |
| panneau ouvert dans une carte, survol | `--creux`, plus léger `--creux-pale` |
| texte, texte second, bordure | `--texte`, `--doux`, `--trait` |
| information, fait, attention, alerte | `--info`, `--succes`, `--attention`, `--alerte`, chacun avec `-clair` (fond) et `-trait` (bord) ; fond plein sous un texte blanc : `--attention-plein`, `--alerte-plein` |

- Une carte = `--surface` + bordure de 1 px `--trait` + rayon 8 px (`--rayon`, 12 px pour un grand
  panneau). **Pas d'ombre**, sauf ce qui flotte au-dessus de la page (liste ouverte, menu du profil).
- Titre de l'écran : simple, en noir, sur le fond de la page ; phrase grise dessous, actions à droite.
- Carte de filtre active : bord bleu et fond `--primaire-pale`. Bord de couleur à gauche : seulement
  les séances de l'emploi du temps.
- Annulé ou éteint : gris et barré, jamais transparent. Contraste ≥ 4,5 (contrôlé par le parcours).
- Ce qui s'imprime reste en noir sur blanc (`.papier`), même en sombre.
- Nouvelle classe : vérifier que le nom n'existe pas (règle 131). Police du système, chiffres
  `tabular-nums`.

## 3. Icônes
- `@lucide/svelte` (D-059), traits 2 px, taille 18–22 px. Une icône par espace du menu, par
  carte, par champ de formulaire et dans chaque en-tête.
- La correspondance code → icône vit dans `bureau/src/lib/icones.ts`, une seule fois ; un code
  inconnu prend une icône neutre (jamais d'erreur).

## 4. Formulaires
- Carte à bordure fine ; en-tête simple : icône dans une petite tuile bleu pâle, titre, une phrase
  d'aide, un trait dessous.
- Étiquette au-dessus du champ, icône dans le champ, aide en petit sous le champ, bord bleu quand on
  y écrit. Grandes cibles (44 px de haut).
- Un seul bouton principal, en bleu plein ; les autres en bouton bordé ou en lien discret.
- **Créer ou modifier une fiche : dans `Fenetre.svelte`**, ouverte par le bouton bleu en haut à droite de l'écran
  (`.principal.bandeau-bouton`, icône « + », un verbe, sans « … ») ou par « Modifier » sur la ligne. La liste reste
  derrière. Une petite confirmation (« Retirer ? ») reste dans sa ligne, bouton rouge (`.principal.danger`, règle 133).
- Une fenêtre s'essaie avec sa fiche la plus longue (règle 135).
- Refus du moteur : bandeau d'alerte avec icône, sous les champs (dans la fenêtre si elle est ouverte), `role="alert"`.
- Bouton désactivé tant que l'obligatoire manque ; pendant l'envoi : « … » et désactivé.

## 4 bis. Les composants à reprendre (`bureau/src/composants/`, ECRANS § 5.44)
`Fenetre`, `Onglets` (rubriques ; les cartes de filtre comptent une liste), `Jauge` (part et phrase du moteur), `Fait`
(« c'est fait », toujours visible), `Avatar` (deux initiales), `Refus`. Deux à quatre choix courts qui s'excluent :
`.segments`. Une matière dans une grille : `couleurMatiere()`. En créer un autre seulement si aucun ne convient.
Pas de menu « ⋮ » qui cache les actions, pas de message qui disparaît seul, pas de formulaire en étapes.

## 5. États de chaque écran
Chargement (squelette ou « Un instant… »), vide (icône, phrase `rien` du moteur, ton calme),
refus, données. Les quatre sont dessinés et essayés.

## 6. Vérifier par l'image
1. `cd bureau && npm run verifier && npm run build` (aucun avertissement).
2. `scripts/essai-bureau.sh target/debug/serveur-ecole <dossier>` prend les captures
   (`deviceScaleFactor` 2) ; adapter `essais/parcours.mjs` si l'écran change.
   Avec `PIGMENT_SOMBRE=oui`, aussi en sombre (`sombre/`) et à 1 024 pixels (`etroit/`). Le
   parcours refuse un texte peu lisible et une page qui déborde, dans les deux thèmes.
3. **Regarder chaque capture** (outil Read) avec cette grille : charte respectée, une icône
   par élément, rien de technique, nombres groupés, alignements, air, lisible à 1280×800 et à 1 024 pixels, en clair et en sombre.
4. Pour l'école réaliste : la base `pigment_grosse_ecole` (3 000 élèves, `scripts/mesurer.sh`).
5. Passer `/design-ux-ui-match` : l'écran à côté de son modèle et d'un écran validé du même genre.
6. Envoyer les captures avec `SendUserFile` en disant clairement : **« captures de
   l'application réelle »** ou **« maquette »** — jamais d'ambiguïté.

## 7. Clôturer
Remarque du porteur du projet sur le design → la règle va dans ce skill (et l'erreur dans
`docs/ERREURS.md` via `/registre-erreurs`). Puis `/fin-etape`.
