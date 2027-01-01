# L'application des enseignants (`telephone/`, D-119)

Flutter, Android 7 et plus. Première tranche : **faire l'appel, avec ou sans réseau**. Elle parle au **serveur de l'école**, sur le réseau de
l'école, jamais au cloud (D-035). Les parents, eux, ont le portail web (`docs/PORTAIL.md`).

## Ce que la personne voit
| Page | Ce qu'elle dit et permet |
|---|---|
| Relier | Scanner l'image de « Postes et téléphones » (D-097), ou taper l'adresse et le code. |
| Entrer | Le même compte qu'au bureau ; première fois : « J'ai un code de l'école », puis un mot de passe choisi. |
| Aujourd'hui | Ses cours du jour dans l'ordre des heures, puis ses autres classes ; où en est chaque appel. |
| La feuille | Tout le monde est présent ; on touche « Absent » ou « Retard ». Exclus et partis ne se touchent pas. |
| Mes envois | Chaque appel fait ici : reçu par l'école, en attente du réseau, ou refusé et pourquoi. |
| Écoles | Plusieurs écoles sur un téléphone, une seule ouverte (D173) ; corriger l'adresse du serveur. |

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

## Ce qui reste sur le téléphone
Un fichier pour les écoles reliées et les envois, un par école pour le carnet. Chiffrés (AES-GCM) par une clé au hasard, elle-même chiffrée par le
Keystore d'Android, qui ne sort jamais du téléphone ; exclus des copies de sauvegarde. Un fichier se remplace d'un coup : une batterie vide en pleine
écriture laisse le précédent. Si Android perd sa clé, on relie de nouveau le téléphone.
Le carnet n'a ni parent, ni numéro, ni date de naissance, ni note, ni identifiant de l'école.

## Le code
| Fichier | Rôle |
|---|---|
| `lib/modele.dart` | Ce que l'école envoie, et les appels faits ici |
| `lib/serveur.dart` | Les demandes au serveur : délais, refus, hors de portée |
| `lib/classeur.dart` | Les fichiers gardés |
| `MainActivity.kt` | Ce que seul Android fait : le coffre qui chiffre, et le choix du Wi-Fi |
| `lib/telephone.dart` | L'état de l'application et le passage à l'école ; aucun écran |
| `lib/theme.dart`, `lib/composants.dart`, `lib/ecrans/` | Ce qui se voit. Les couleurs sont celles de `bureau/src/theme.css` (un essai les compare) |

**Aucune règle métier** : les moments, leurs noms, ce qu'on peut dire d'un élève, ce qui est fermé et pourquoi, ce qu'il faut redire, tout vient du
carnet (`docs/SERVICES.md`, phase 11). L'application n'ajoute que le résumé « 1 absent, 1 retard sur 24 élèves ».

## Construire et essayer
Flutter 3.50.4 (la version essayée, aussi dans `.github/workflows/telephone.yml`).
```sh
cd telephone && flutter test                    # sans serveur : faux serveur en mémoire, vraies prises réseau
scripts/essai-application.sh                    # tout le parcours, contre un vrai serveur d'école
PIGMENT_ANDROID=oui scripts/essai-application.sh  # le même, sur le téléphone Android branché ; simulé, il imite l'école hors ligne
flutter build apk --release --split-per-abi     # les fichiers à installer (arm64-v8a : presque tous les téléphones)
scripts/essai-apk.sh <fichier.apk> <captures>   # ce fichier, installé et ouvert
```

## À savoir
- **Android 17 et plus** : une application qui vise la version 37 doit demander le droit d'atteindre le réseau local. Nous visons 36, où ce droit
  n'est pas demandé. Le jour où l'on monte : déclarer et demander `ACCESS_LOCAL_NETWORK`.
- **http, pas https**, sur le réseau de l'école, comme les postes du bureau : quelqu'un de branché sur ce Wi-Fi, avec des outils, peut lire ce qui
  passe, mot de passe compris. Parade possible : l'empreinte du serveur dans l'image à scanner.
- **ML Kit** (Google) lit l'image sur le téléphone, sans Internet ni services Google ; l'envoi de ses mesures d'usage est coupé dans le manifeste.
- La signature est encore celle d'essai. La vraie clé se crée une fois et se garde : la perdre oblige à désinstaller partout.
