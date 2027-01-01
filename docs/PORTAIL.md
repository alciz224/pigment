# Le portail web des familles (D-111, D-114 à D-116, D-118)

Écrans seulement : le moteur décide et écrit les textes. Dossier `portail/` ; servi par `serveur-cloud`.

## Ce qu'il y a dedans
- `src/lib/session.svelte.ts` : le seul chemin vers le cloud, et ce que le navigateur garde de la session.
- `src/lib/ecrans.svelte.ts` : l'écran montré et le bouton retour du téléphone, qui rend aussi la place dans la page. L'adresse ne change jamais et
  l'historique ne reçoit qu'un numéro : rien d'une famille n'y reste.
- `src/lib/lecture.svelte.ts` : une page déjà lue se montre tout de suite, puis se relit. En mémoire seulement ; effacée en sortant.
- `src/ecrans/Page.svelte` : toutes les pages du dossier et du courrier. Le moteur les écrit (`crates/coeur/src/portail/dossier.rs`, `courrier.rs`) ; en
  ajouter une ne demande qu'une icône ici (`src/lib/icones.ts`).
- `src/ecrans/Ecrire.svelte` : les choix et les formulaires de « Écrire à l'école », tout faits par le moteur (`portail/ecrire.rs`).
- `src/lib/brouillon.svelte.ts` : ce qu'on a commencé à écrire, et la clé qui évite un double envoi. En mémoire seulement ; effacé en sortant.
- `src/lib/code.svelte.ts` : le code montré à l'école, gardé tant qu'on est connecté (en demander un autre remplace le premier).
- `src/lib/appareil.svelte.ts` : l'icône à poser sur l'écran du téléphone.
- `src/style.css` : le dessin, pensé pour 360 pixels ; les couleurs viennent de `bureau/src/theme.css`.
- `essais/parcours.mjs` : le parcours dans un vrai navigateur, contre un vrai cloud et derrière son relais HTTPS (`scripts/essai-portail.sh`).
  `PIGMENT_MOTEUR=webkit` : dans le moteur de l'iPhone.
- `essais/telephone.mjs` : le portail dans le Chrome d'un Android simulé (`scripts/essai-telephone.sh`) : clavier, touche retour, écran couché, grande
  écriture, mode avion, mode sombre. Les deux se lancent sur GitHub à chaque changement (`.github/workflows/portail.yml`, D-118).
- Le mettre en ligne et l'ouvrir sur son propre téléphone : `docs/EXPLOITATION.md`, « En ligne en une commande ».

## Écrans faits
| Écran | Ce qu'il fait |
|---|---|
| Connexion | Téléphone, e-mail ou nom de connexion, et mot de passe ; « Rester connecté sur cet appareil ». |
| J'ai un code | Le papier de l'école : nom de connexion, code, mot de passe choisi. Ouvert aussi par le dessin du papier. |
| Créer mon compte | Prénom, nom, téléphone ou e-mail, mot de passe ; puis le code reçu. Caché tant que le cloud n'envoie pas de vrais codes. |
| Mot de passe oublié | Un code vers le téléphone ou l'e-mail vérifié, puis un nouveau mot de passe. Sans envoi de codes : « Passer au secrétariat ». |
| Accueil | Les messages et les demandes ; puis une carte par enfant : cours du jour, dernière note, absences, frais, date des nouvelles. Chaque ligne ouvre sa page. |
| Le dossier d'un enfant | Toutes ses rubriques, puis ses autres années ; pour une année finie, ce qui y reste à payer. |
| Notes | Par période : type, date, note sur son barème, ce qui ne compte pas. Pas de moyenne : elle est sur le bulletin. |
| Bulletins, un bulletin | La feuille de l'école, rangée pour un téléphone ; retenu ou en correction, c'est dit. |
| Absences et retards | Trois nombres, puis jour par jour ; les dispenses. |
| Frais de l'école | En retard, reste à payer, prochaines dates, reçus. |
| Emploi du temps | La semaine passée, celle-ci, la prochaine. |
| Examens, discipline | Seulement s'il y a quelque chose à lire. |
| Messages de l'école, un message | Ceux à lire d'abord. Ouvrir un message le marque lu. On n'y répond pas : un bouton mène à « Écrire à l'école ». |
| Écrire à l'école | L'enfant, puis : un message, une absence à expliquer, un nouveau numéro, une sanction à contester. |
| Mes demandes, une demande | Ce qui attend, ce qui est terminé ; la réponse de l'école ; retirer, ou expliquer autrement après un refus. |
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
