---
name: design-ux-ui-match
description: Comparer un écran (bureau ou portail web) à son modèle — le projet my-tanstack-app et les écrans déjà validés — pour l'apparence et pour les gestes, lister les écarts, corriger ceux qui ne sont pas voulus et montrer les deux images côte à côte. À utiliser avant de dessiner un écran du portail, après avoir dessiné n'importe quel écran, et dès que le porteur du projet dit qu'un écran ne ressemble pas au modèle, aux autres écrans, ou fait « trop IA ».
---

# Accorder un écran à son modèle

`/design-ecran` dit comment dessiner. Ce skill vérifie que le résultat **ressemble** : même apparence (UI)
et mêmes gestes (UX) que le modèle et que les autres écrans. Il ne change jamais une règle métier.

## 1. Choisir les modèles de l'écran
Toujours deux, dans cet ordre quand ils se contredisent :
1. **Nos écrans déjà validés** (`docs/BUREAU.md`, `docs/ECRANS.md` § 5) : le plus proche par le geste (une liste, une
   fiche, une saisie, un réglage). C'est lui que l'école connaît.
2. **`alciz224/my-tanstack-app`** (à attacher à la session s'il manque) : l'apparence seulement, jamais sa pile ni ses
   règles (D-007, D-104). Lire le code de la page, pas seulement une image :

| Besoin | Où regarder dans `my-tanstack-app` |
|---|---|
| Couleurs, espaces, textes | `project_notes/THEME_STYLE_GUIDE.md`, `src/styles/theme.css` |
| Cadre, menu, profil | `src/components/Sidebar.tsx`, `Header.tsx`, `UserMenu.tsx`, `NavDrawer.tsx` (téléphone) |
| Fenêtre pour créer ou modifier | `src/components/CreateClassroomModal.tsx`, `RecordPaymentModal.tsx` |
| Connexion, mot de passe | `src/components/auth/`, `src/routes/_auth/` |
| **Portail des parents** | `src/routes/_authed/parent/` : accueil, enfants, notes, bulletins, emploi du temps |
| **Portail des élèves** | `src/routes/_authed/student/` : accueil, notes, bulletins, emploi du temps |
| Choix du portail | `src/routes/_authed/select-portal.tsx` |
| École, enseignant | `src/routes/_authed/school-admin/`, `teacher/` |

Regarder **toutes** les pages du même genre, pas une seule (E-183).

## 2. Les écarts voulus : ne pas les « corriger »
Le modèle a des choses que le porteur du projet ou son responsable refusent, ou que nous faisons mieux (D-104, points 9, 13 et 15) :
- dégradés, reflets, cartes qui se soulèvent, animations d'entrée, y compris `hover-lift` et `btn-shine`, que son propre guide
  conseille : c'est le « look IA » (E-178) ;
- bouton FR/EN, menu « ⋮ » qui cache les actions, formulaire en étapes, message qui disparaît seul, anneau en graphique ;
- couleurs `oklch` : chez nous en hexadécimal, dans les variables de `bureau/src/theme.css` (vieux postes).

## 3. La grille
Une ligne par point, remplie en regardant les deux écrans : **pareil**, **voulu** (avec la décision citée) ou **à corriger**.

| UI | UX |
|---|---|
| Couleurs : mêmes variables, un sens par couleur | L'action principale : même place, un seul bouton bleu plein |
| Cartes : bordure fine, rayon, pas d'ombre | Le même geste a le même mot et la même icône partout |
| Titre, phrase grise, actions à droite | On arrive, on agit, on revient : même nombre de pas ou moins |
| Tailles et graisses du texte, chiffres alignés | Ce qui vient d'être fait se voit ; un refus se lit près du geste |
| Icônes : même jeu, même taille | Vide, chargement, refus : dessinés comme ailleurs |
| Espaces et alignements, à 1 280 et 1 024 pixels | Une perte demande confirmation, en rouge |
| Clair et sombre | Rien de technique à l'écran (code, UUID, « cloud » dans un texte pour une famille) |

**Pour le portail, en plus** : à 360 pixels de large d'abord, une seule colonne, cibles de 44 pixels, rien qui défile de côté, texte
lisible au soleil, peu de choses à télécharger, mots d'une famille et non d'une école.

## 4. Corriger au bon endroit
- Un écart d'apparence se corrige dans une **variable** ou un **composant commun**, pas dans l'écran seul.
- Un défaut trouvé sur un écran se cherche ensuite sur **tous** les autres, par l'essai (`boitesTropPleines` et
  `textesIllisibles` dans `bureau/essais/lisible.mjs`, partagé avec le portail ; règle 180).
- Un écart qui demande de changer une décision validée : **le dire** au porteur du projet, ne pas trancher seul.

## 5. Montrer
Les deux images côte à côte, chacune nommée :
```
node .claude/skills/design-ux-ui-match/cote-a-cote.mjs sortie.png "Modèle=a.png" "Chez nous=b.png"
```
Le modèle a besoin de son propre serveur pour montrer ses données : sans lui, comparer à partir de son code et des captures
données par le porteur du projet, et **le dire**. Nommer chaque image : « capture de l'application réelle », « capture du
modèle » ou « maquette ». Regarder l'image avant de l'envoyer.

## 6. Rendre compte
Trois lignes suffisent : ce qui était différent et a été corrigé, ce qui reste différent exprès (avec la décision), ce qui demande
un choix. Une remarque du porteur du projet sur la ressemblance entre dans `/registre-erreurs` et dans la partie 2 ou 3 d'ici.
