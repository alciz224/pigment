# Pigment — l'application des enseignants

Flutter, Android (D-035, D-119). Ce qu'elle fait, ses règles et ses essais : `docs/TELEPHONE.md`.

```sh
flutter pub get
flutter test                       # sans serveur, 30 secondes
../scripts/essai-application.sh    # contre un vrai serveur d'école
flutter build apk --release --split-per-abi
```

Aucune règle métier ici : tout ce que l'écran dit ou permet vient du carnet préparé par le moteur.
