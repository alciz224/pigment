# L'application des enseignants (`telephone/`, D-119 à D-121)

Flutter, Android 7 et plus. **Faire l'appel et saisir ses notes, avec ou sans réseau.** Elle parle au **serveur de l'école**, sur le réseau de
l'école, jamais au cloud (D-035). Les parents, eux, ont le portail web (`docs/PORTAIL.md`).

## Ce que la personne voit
| Page | Ce qu'elle dit et permet |
|---|---|
| Relier | Scanner l'image de « Postes et téléphones » (D-097), ou taper l'adresse et le code. |
| Entrer | Le même compte qu'au bureau ; première fois : « J'ai un code de l'école », puis un mot de passe choisi. |
| Aujourd'hui | Ses cours du jour dans l'ordre des heures, puis ses autres classes ; où en est chaque appel. |
| La feuille | Tout le monde est présent ; on touche « Absent » ou « Retard ». Exclus et partis ne se touchent pas. |
| Notes | Ses cours par classe, et les examens blancs qu'on lui a donnés à corriger ; où en est chacun. |
| Un cours | Ses évaluations par période, le type et la date en titre ; « Nouvelle évaluation ». |
| Nouvelle évaluation | La période, le type, la date, sur combien ; un titre si l'on veut. Elle part avec ses notes. |
| La feuille de notes | Une case par élève, « Absent » en un geste ; « Absent justifié » et « Dispensé » seulement pour qui l'école le sait. |
| Mes envois | Chaque appel, chaque saisie faite ici : reçu par l'école, en attente du réseau, refusé et pourquoi, ou « la direction choisit ». |
| Écoles | Plusieurs écoles sur un téléphone, une seule ouverte (D173) ; corriger l'adresse du serveur ; la version de l'application. |

## L'installer et la mettre à jour (D-120)
**La première fois.** Au bureau, « Postes et téléphones », « Ajouter un téléphone » : une image, une adresse, un code.
1. Le téléphone, sur le Wi-Fi de l'école, lit l'image avec son appareil photo : elle ouvre la page `/telephone` du serveur de l'école, qui donne le fichier.
   Android prévient que l'application ne vient pas de son magasin : accepter.
2. Dans l'application, « Scanner l'image » : la même image relie le téléphone.

La page ne s'ouvre pas ? Le Wi-Fi n'a pas Internet et le téléphone passe par les données mobiles : les couper le temps d'installer. Après, plus besoin :
l'application, elle, passe toujours par le Wi-Fi. Sur un téléphone sans lecteur d'image, taper l'adresse suivie de `/telephone` dans le navigateur.

**Ensuite.** À chaque passage, l'application donne son numéro et le serveur dit s'il a mieux. Une ligne le propose sur « Aujourd'hui » ; rien n'est imposé, et
les appels partent d'abord (T12). Le fichier vient par le Wi-Fi de l'école ; coupé, il reprend où il en était ; entier, il s'installe aussi plus tard, loin de
l'école. Android demande de confirmer. Les écoles reliées, le compte et les appels en attente restent.

**Ce que l'école a à faire** : rien de plus que mettre Pigment à jour. L'installateur (Windows et Linux) pose le fichier `pigment-telephone-<numéro>.apk` qu'il
trouve à côté de lui ; le serveur donne le plus grand numéro, sans redémarrer. Une école en retard sur une autre ne fait jamais reculer un téléphone.

## La clé de signature
Android n'accepte une mise à jour que si elle est signée par la même clé. C'est ce qui protège les téléphones : un fichier glissé par quelqu'un d'autre sur le Wi-Fi
est refusé.
- **La créer, une seule fois** : `scripts/cle-telephone.sh <dossier hors du dépôt>`. Il donne la clé, son mot de passe et son empreinte.
- **La garder en deux copies**, chez deux personnes de confiance. Perdue, plus aucune mise à jour : chaque téléphone désinstalle et recommence. Volée,
  quelqu'un peut fabriquer une fausse mise à jour. Elle n'entre jamais dans ce dépôt, qui est public.
- **L'empreinte** (`telephone/cle.sha256`) est publique et se commite : la construction refuse toute autre clé.
- **GitHub construit l'application des écoles** quand la clé est dans deux secrets du dépôt, `PIGMENT_CLE_TELEPHONE_BASE64` et `PIGMENT_CLE_MOT_DE_PASSE` : elle
  entre alors dans le dossier « Pigment-windows » et dans « Pigment-linux » (`installation.yml`).
- **Sans clé**, on construit « Pigment (essai) » : une application à part, à côté de la vraie, que l'installateur refuse de donner à une école.

## Ce qui se passe sans la personne
- L'application ouverte, elle essaie l'école toutes les 30 secondes s'il y a quelque chose à envoyer, sinon toutes les 5 minutes ; et chaque fois
  qu'on y revient, et dès qu'Android retrouve un Wi-Fi. **Fermée, elle n'envoie rien.**
- **Le Wi-Fi de l'école n'a souvent pas Internet** : Android enverrait alors les demandes par les données mobiles, d'où le serveur ne répond pas.
  L'application passe donc toujours par le Wi-Fi quand il y en a un (`Wifi`, dans `MainActivity.kt`). Rien à régler pour l'enseignant.
- À chaque passage : quelle école répond ? (une autre : rien ne part) ; les appels en attente ; puis le carnet, relu en entier.
- Un appel jamais parti se remplace quand on le corrige. Parti, même sans réponse, il reste et le nouveau suit : l'école garde le plus récent.
- Par paquets de 40. Un appel que l'école ne sait pas lire est refusé seul, sans retenir les autres.
- Session finie (30 jours) : on continue l'appel, il part une fois entré de nouveau. Un appel ne part que sous le compte de son auteur (D174).
- Téléphone retiré par l'école : les noms s'effacent au prochain passage ; les appels non partis restent, pour leur auteur.

## Les notes, quand l'école a changé entre-temps (D-121)
- **Une note changée au bureau, puis ici** : la direction choisit, sur « Postes et téléphones ». La feuille montre les deux notes et fige la ligne. À chaque passage, le
  téléphone redemande ; il dit ensuite ce qui a été choisi.
- **La même note des deux côtés** : rien à choisir, elle est prise.
- **La période clôturée entre-temps** : la saisie est refusée, et gardée. « Reprendre » la relit ; si la direction rouvre la période, elle se renvoie.
- **Corrigée plusieurs fois sans réseau** : les saisies partent l'une après l'autre, chacune avec ce que l'école a répondu à la précédente. Jamais encore partie,
  une saisie se complète au lieu de s'ajouter.
- **Le téléphone s'éteint en pleine saisie** : ce qui est tapé est gardé (chiffré) moins d'une seconde après ; « Aujourd'hui » propose de reprendre.

## Ce qui reste sur le téléphone
Un fichier pour les écoles reliées et les envois, un par école pour le carnet. Chiffrés (AES-GCM) par une clé au hasard, elle-même chiffrée par le
Keystore d'Android, qui ne sort jamais du téléphone ; exclus des copies de sauvegarde. Un fichier se remplace d'un coup : une batterie vide en pleine
écriture laisse le précédent. Si Android perd sa clé, on relie de nouveau le téléphone.
Le carnet n'a ni parent, ni numéro, ni date de naissance, ni motif d'absence, ni moyenne, ni identifiant de l'école. Il porte les notes de la personne : ses cours,
dans les périodes ouvertes, et les examens blancs qu'elle corrige. Celles d'un envoi s'effacent une fois relues dans le carnet.

## Le code
| Fichier | Rôle |
|---|---|
| `lib/modele.dart` | Ce que l'école envoie, et les appels faits ici |
| `lib/notes.dart` | La même chose pour les notes, et ce qui est tapé sans être enregistré |
| `lib/serveur.dart` | Les demandes au serveur : délais, refus, hors de portée |
| `lib/classeur.dart` | Les fichiers gardés |
| `MainActivity.kt` | Ce que seul Android fait : le coffre qui chiffre, et le choix du Wi-Fi |
| `lib/telephone.dart` | L'état de l'application et le passage à l'école ; aucun écran |
| `lib/theme.dart`, `lib/composants.dart`, `lib/ecrans/` | Ce qui se voit. Les couleurs sont celles de `bureau/src/theme.css` (un essai les compare) |

**Aucune règle métier** : les moments, leurs noms, ce qu'on peut dire d'un élève, ce qui est fermé et pourquoi, ce qu'il faut redire, tout vient du
carnet (`docs/SERVICES.md`, phase 11). L'application n'ajoute que les résumés (« 1 absent, 1 retard sur 24 élèves ») et prévient d'une note plus grande que le
maximum ; l'école relit tout.

## Construire et essayer
Flutter 3.50.4 (la version essayée, aussi dans `.github/workflows/telephone.yml`).
```sh
cd telephone && flutter test                    # sans serveur : faux serveur en mémoire, vraies prises réseau
scripts/essai-application.sh                    # tout le parcours, contre un vrai serveur d'école
PIGMENT_ANDROID=oui scripts/essai-application.sh  # le même, sur le téléphone Android branché ; simulé, il imite l'école hors ligne
scripts/construire-telephone.sh                 # le fichier à installer, un seul pour tous les téléphones (22 Mo) ; d'essai, sans la clé
PIGMENT_APK="<version>.apk <suivante>.apk" scripts/essai-application.sh target/debug/serveur-ecole <captures>
                                                # sur un téléphone simulé : prise à l'école avec Chrome, installée, reliée, mise à jour
```
Le numéro de version grandit tout seul : les minutes écoulées entre le 1er janvier 2026 et le dernier commit. Le nom est la date de ce commit.

## À savoir
- **Android 17 et plus** : une application qui vise la version 37 doit demander le droit d'atteindre le réseau local. Nous visons 36, où ce droit
  n'est pas demandé. Le jour où l'on monte : déclarer et demander `ACCESS_LOCAL_NETWORK`.
- **http, pas https**, sur le réseau de l'école, comme les postes du bureau : quelqu'un de branché sur ce Wi-Fi, avec des outils, peut lire ce qui
  passe, mot de passe compris. Parade possible : l'empreinte du serveur dans l'image à scanner.
- **ML Kit** (Google) lit l'image sur le téléphone, sans Internet ni services Google ; l'envoi de ses mesures d'usage est coupé dans le manifeste.
- **Google, 2027** : sur les téléphones certifiés (Android 8 et plus), une application dont l'éditeur n'est pas inscrit chez Google ne s'installera plus
  qu'après une démarche en plusieurs étapes, avec **24 heures d'attente**, d'où qu'elle vienne. La règle s'étend au monde entier en 2027 ; aucune date trouvée pour
  la Guinée. L'éditeur doit donc inscrire le nom de l'application (`gn.pigment.telephone`) et la clé : 25 $, une pièce d'identité et une preuve d'adresse. Un
  compte gratuit existe, limité à 50 téléphones. Pages officielles, lues le 2027-01-01 : https://developer.android.com/developer-verification et
  https://developer.android.com/developer-verification/guides/faq. Ce que fait un téléphone **sans Internet** au moment d'installer n'y est pas dit.
- **La première installation passe en http**, comme le reste : sur ce Wi-Fi, quelqu'un d'outillé pourrait donner un autre fichier à sa place. Les mises à
  jour, elles, sont protégées par la clé.
