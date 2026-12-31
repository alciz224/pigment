# Le portail web des familles (D-111, D-114)

Écrans seulement : le moteur décide et écrit les textes. Dossier `portail/` ; servi par `serveur-cloud`.

## Ce qu'il y a dedans
- `src/lib/session.svelte.ts` : le seul chemin vers le cloud, et ce que le navigateur garde de la session.
- `src/lib/ecrans.svelte.ts` : l'écran montré et le bouton retour du téléphone. L'adresse ne change jamais : rien d'une famille ne reste dans
  l'historique.
- `src/lib/code.svelte.ts` : le code montré à l'école, gardé tant qu'on est connecté (en demander un autre remplace le premier).
- `src/lib/appareil.svelte.ts` : l'icône à poser sur l'écran du téléphone.
- `src/style.css` : le dessin, pensé pour 360 pixels ; les couleurs viennent de `bureau/src/theme.css`.
- `essais/parcours.mjs` : le parcours dans un vrai navigateur, contre un vrai cloud (`scripts/essai-portail.sh`).

## Écrans faits
| Écran | Ce qu'il fait |
|---|---|
| Connexion | Téléphone, e-mail ou nom de connexion, et mot de passe ; « Rester connecté sur cet appareil ». |
| J'ai un code | Le papier de l'école : nom de connexion, code, mot de passe choisi. Ouvert aussi par le dessin du papier. |
| Créer mon compte | Prénom, nom, téléphone ou e-mail, mot de passe ; puis le code reçu. Caché tant que le cloud n'envoie pas de vrais codes. |
| Mot de passe oublié | Un code vers le téléphone ou l'e-mail vérifié, puis un nouveau mot de passe. Sans envoi de codes : « Passer au secrétariat ». |
| Accueil | Une carte par enfant : cours du jour, dernière note, absences, frais, date des nouvelles. |
| Mon code pour l'école | Le dessin à scanner et le code à recopier, pour relier un enfant. |

## Ce que le navigateur garde
| | Appareil partagé (par défaut) | « Rester connecté » |
|---|---|---|
| Où est le jeton | En mémoire seulement | Dans ce navigateur |
| Fin de session | Page quittée ou rechargée ; 30 minutes sans rien faire ; 12 heures | « Sortir » ; 30 jours ; mot de passe changé |
| Réponses du cloud | Jamais sur le disque (`no-store`) | Pareil |

Une coupure de réseau ne ferme pas la session. « Sortir » la ferme aussi au cloud et dans les autres onglets.

## Travailler dessus
    ./scripts/dev-db.sh
    cd portail && npm ci
    PIGMENT_CLOUD=http://127.0.0.1:8090 npm run dev      # http://localhost:5174
    npm run verifier && npm run build                    # dist/, avec les fichiers serrés d'avance (.gz)
    ../scripts/essai-portail.sh /tmp/captures

Le cloud sert `dist/` avec `PORTAIL_DOSSIER=portail/dist`. La politique de sécurité refuse tout style ou script écrit dans la page : pas de
`style="…"`, pas de transitions Svelte.
