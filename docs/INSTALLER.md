# Installer Pigment dans une école

Pour la personne qui prépare l'ordinateur de l'école, sans commande à taper. Le détail technique est dans
`EXPLOITATION`.

## Ce qu'il faut
- Un ordinateur **Windows 10 ou 11** (64 bits) qui reste allumé pendant les cours : il garde les données de l'école.
- Internet la première fois (environ 400 Mo). **Sans Internet** : télécharger ailleurs l'installateur de PostgreSQL 16 pour Windows
  (site postgresql.org) et le poser dans le dossier Pigment, à côté des autres fichiers. Windows 11 a déjà tout le reste ; un Windows 10 doit être à
  jour (il lui faut « WebView2 », que Windows installe seul).
- Le dossier **Pigment**, sur une clé USB ou téléchargé. S'il arrive en `.zip`, l'extraire d'abord (clic droit, « Extraire tout »).

## Sur l'ordinateur principal
1. Ouvrir le dossier et double-cliquer sur **Installer Pigment**.
2. Windows peut prévenir que l'éditeur est inconnu : « Informations complémentaires », puis « Exécuter quand même ».
3. Répondre **Oui** quand Windows demande l'autorisation, puis attendre quelques minutes sans fermer la fenêtre.
4. Pigment s'ouvre sur **« Créer votre école »** : le nom, publique ou privée, les cycles, puis la personne qui dirige.
   - Elle est là : elle choisit son mot de passe et entre aussitôt.
   - Elle n'est pas là : noter le code affiché et le lui remettre en main propre.
5. « Préparer l'année » dit la suite, dans l'ordre.

## Les autres ordinateurs
1. Copier le fichier **Pigment_…-setup.exe** et double-cliquer dessus.
2. Sur l'ordinateur principal, écran « Postes et téléphones », « Ajouter un poste » : il donne une adresse et un code.
3. Les recopier sur l'autre ordinateur. C'est tout.

Tous doivent être sur le même réseau. Dans les réglages de Windows, le réseau de l'école doit être « **privé** ».

## Mettre à jour
Recommencer l'étape 1 avec le nouveau dossier. Rien n'est perdu.

## Si quelque chose ne va pas
- **« Le serveur ne répond pas »** : redémarrer l'ordinateur principal, attendre deux minutes.
- **L'installation s'arrête** : la fenêtre dit pourquoi ; on peut recommencer sans risque.
- **L'application a été réinstallée sur l'ordinateur principal** : une personne de la direction se connecte, et tout revient.
