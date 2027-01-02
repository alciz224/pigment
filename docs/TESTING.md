# TESTING — Stratégie de tests

## Environnement
- PostgreSQL 16 local, lancé par `./scripts/dev-db.sh`.
- Rôle `school` avec `CREATEDB` : `#[sqlx::test]` crée une base isolée par test
  et y applique les migrations.
- Bases : `school_dev` (développement), `school_test`.

## Types de tests prévus
Unitaires (domaine), services, selectors, contraintes SQL, transactions,
concurrence (opérations simultanées de plusieurs administrateurs), cas limites.

## Commandes
`./scripts/test.sh` lance tout : PostgreSQL, formatage, clippy, cache SQLx à jour, tests.
Après tout changement de requête ou de migration : `./scripts/sqlx-prepare.sh` (D-016), puis
commiter `.sqlx/`.
Les tests d'intégration utilisent `#[sqlx::test(migrations = false)]` : chaque test reçoit une
base neuve, y applique lui-même les migrations du serveur voulu (`commun/` + `ecole/` ou
`cloud/`), et la base est supprimée si le test réussit.

> Le conteneur peut arrêter PostgreSQL lors d'un redémarrage : relancer `./scripts/dev-db.sh`.
> Symptôme : `failed to connect to setup test database: PoolTimedOut`.

## Tests en place (phases 4 à 8 F3, relance D-055, phase 9 P9a, P9b, P9c) — 444 tests et les essais d'exploitation (Linux, Windows), tous réussis le 2026-12-24

| Fichier | Ce qui est vérifié |
|---|---|
| `coeur/src/erreur.rs` (3) | Traduction exacte avant suffixe ; message technique sans détail ; familles et codes |
| `synchro/tests/cloud.rs` (10) | Cloud **en service sur un port local**, école par HTTP : liaison puis montée complète, tables identiques, accusé noté, suite seule, référentiels descendus ; `lier_au_cloud` (permission, adresse, format de clé, saisie en majuscules) ; clé inconnue ou révoquée, jeton d'avant la révocation, sans jeton (401), **empreintes seules au cloud** ; clé empruntée par une autre école (refus du client et 403 du cloud), deuxième clé refusée, clé remplacée ; **coupure** (réponse perdue) sans doublon ni conflit ; **fichier USB** aller et retour, renvoyé, modifié, à contresens, clé révoquée ; **restauration** sur machine neuve (pages de 10, tables identiques, ancien serveur désactivé, `SRV2`, compteurs de matricule, directeur reconnecté, matricule suivant sans doublon, seul le nouveau remonte, seconde restauration refusée) ; rien de la voisine ; clé sans dépôt ; chaque table d'école porte `ecole_id` ; **aucune table locale journalisée** |
| `coeur/tests/assiduite.rs` (13) | **Appel (T4 A1)** : appel refait = état complet (absent devenu présent retiré, retard ajouté, auteur et appareil) ; appel sans absent tracé, `classes_sans_appel` ; lignes refusées une à une (doublon, autre classe, hors inscription, minutes) **sans toucher au reste** ; décision prise gardée quand l'appel est refait ; **jours sans cours** (jour de repos, fermeture de l'école ou d'un cycle, demi-journée, absences concernées signalées) et leurs refus ; dates (heure de l'appareil, rattrapage au bureau, jour futur refusé, téléphone sans rattrapage) ; **appel plus ancien arrivé après refusé** ; **le mode change en cours d'année** (D-030 : à partir du lendemain du dernier jour appelé, lundi garde le sien y compris au rattrapage et en base, changement prévu remplacé, même mode sans effet, mode de l'année gardé, dernier mode reconduit) ; **appel de la journée une ou deux fois** (appel seul définitif, second appel qui déduit retards et départs, fin refaite, début corrigé après la fin, ligne refusée qui garde l'absence, appel du soir seul, jour sans appel simple information) et mode cours ; qui fait l'appel (surveillant partout, enseignant dans ses classes et ses cours) ; refus de la base ; **concurrence** : deux appels du même moment (6 tours, les deux issues observées) |
| `coeur/tests/justification.rs` (9) | **A2** : une journée justifiée en une action, refus dans l'ordre (retour à non justifiée, motif, justificatif, motif inconnu, **délai au jour près** sans dépendre de l'horloge, droit), rien d'écrit sur refus, version, même statut, **hors délai réservé au directeur**, retour refusé par la base ; **période clôturée** (service et base) puis réouverture ; **compteurs du bulletin** calculés à la clôture, imprimés si l'école le veut, figés ; notes « absent justifié » et « dispensé » appuyées (service et base), **requalification proposée dans les deux sens** sans changer la note ; **dispenses** (dates, motif, matière inconnue ou hors programme, hors inscription, droit, lecture par l'enseignant, matière, dates, retrait et raccourcissement refusés tant qu'une note s'appuie dessus) ; **départs signalés** (statut selon motif, justificatif et droit ; matin ou après-midi ; précisé sur la même ligne ; **gardés par l'appel arrivé après**, élève déjà absent, mode cours, son cours seulement, base) ; compteurs à la main (journée = 2, en attente = non justifiée, jour sans cours après coup exclu), **seuil d'alerte** ; **absences des enseignants** (une ligne par demi-journée, motif en attente, hors année, droits, les siennes seulement, trancher, décision gardée) ; **concurrence** : deux décisions simultanées (5 tours), départ et appel du même moment (5 tours) |
| `coeur/tests/finances.rs` (7) | **F1** : modes de paiement acceptés (au moins un, mode inconnu, retrait puis reprise, déjà accepté refusé par la base) ; types de frais (code, catégorie, retrait = inactif, redéclaration) ; **tarifs** de l'école, du cycle et du niveau (cycle non offert, type inactif, portée double, montant, droit), tarif applicable le plus précis ; **échéanciers** proposés (quatre modèles, rien d'écrit) puis posés (somme exacte au franc près, dates dans l'année, même jour, version), échéancier réajusté quand le tarif change, retrait du tarif ; **reconduction** à l'ouverture de l'année suivante (type retiré et tarif retiré exclus, échéances décalées d'un an, tarif sans échéancier si ses dates sortent de l'année), dates d'année refusées si une échéance sortirait ; **concurrence** : deux échéanciers (5 tours), deux tarifs de la même portée (5 niveaux) |
| `coeur/tests/frais.rs` (11) | **F2** : frais **créés avec l'inscription** (tarif du niveau sans échéancier : échéance unique en fin d'année ; tarif de l'école : échéancier copié, échéance passée en retard ; **arrivée en cours d'année** : échéances à venir, au moins la dernière ; frais gardant leur montant quand le tarif change ; montant figé et tarif utilisé refusés par la base) ; **rattrapage** (frais manquants listés, droit, relancé sans doublon, frais annulé ni manquant ni recréé, élève parti : ses frais restent dus) ; **souscription** (montant à la main, échéancier en proportion, déjà dû, sans tarif, type inconnu ou inactif, inscription close, droit) et **annulation** (motif, version, une fois, lisible avec son motif, hors des totaux, souscription à nouveau, retour refusé par la base) ; **changement de classe** : le compte se lit sur la chaîne, pas de second frais (service, rattrapage et base) ; **facilité de paiement** (cadeau refusé, hors année, version, droit, copie indépendante du tarif, somme revérifiée par la base, frais annulé) ; **types de réduction** (pourcentage invalide, retrait, inconnu, base) ; **réductions** (10 % du montant initial réparti sur les échéances, version, droit du comptable refusé, motif, valeur, **plafond du restant dû** refusé par le service puis par la base, type inconnu ou inactif, bourse du reste : plus d'échéance ; annulation lisible, une fois ; montant revenu sur la dernière échéance ; réduction figée) ; **fratrie proposée** sans rien appliquer (enfant seul exclu, élève parti exclu, droit) ; **concurrence** : deux réductions sur le même frais (5 tours), deux rattrapages (5 tours) |
| `domaine/assiduite` (3) | Moment d'appel selon le mode ; ligne vérifiée (type déduit, minutes de retard, heure de départ) ; journée déduite des appels du début et de la fin |
| `coeur/tests/caisse.rs` (9) | **F3** : **reçu numéroté** `GROUPE-SRV-2026-0001` puis `0002`, montant en lettres, un reçu pour deux élèves, versé au compte, séquence propre à chaque poste du bureau, référence Orange Money ; données du reçu, **duplicata** dès la deuxième impression ; liste la plus récente d'abord ; auteur et appareil ; paiement et lignes **figés et jamais effacés** (base) ; **téléphone refusé** (service, rien d'écrit ; base, même par la synchronisation) ; **refus dans l'ordre** (mode non accepté, référence, montant, payeur, date hors année, sans ligne, lignes ≠ montant, ligne en double, frais inconnu, **trop-perçu**, tuteur inconnu, frais annulé, droit), rien d'écrit, trop-perçu et reçu incomplet refusés par la base ; **répartition proposée** (le plus ancien d'abord, surplus non placé, rien d'écrit, encaissée telle quelle, droit) ; **annulation** (frais payé non annulable, service et base ; motif ; le paiement d'un autre demande `paiement.annuler` ; version ; le sien par la secrétaire ; lisible avec son motif ; frais redevenu dû ; une fois ; pas de retour ; hors de la caisse ; frais alors annulable) ; **après la clôture** : réimpression permise, annulation et encaissement refusés (service et base) ; **arrêté de caisse** (ses reçus seulement, retardataire, écart à commenter, message, brouillon corrigé, **à refaire** si un encaissement arrive, rien rattaché, la secrétaire ne valide pas, validé par le comptable : reçus rattachés, figé (service et base), paiement arrêté annulé par le directeur seulement, compté en espèces rendues dans son arrêté suivant, qu'il valide lui-même, retardataire dans l'arrêté suivant, arrêtés visibles selon le droit) ; **concurrence** : deux encaissements sur le même frais (3 fois, un seul passe, refus du service), trois encaissements simultanés sur le même appareil (séquences sans trou), validation pendant un encaissement (3 fois : rattaché = compté) |
| `coeur/tests/impayes.rs` (5) | **F4** : **sans politique**, rien n'est signalé ni bloqué ; politiques (délai négatif, minimum, type inconnu, droit ; reposer corrige la même ligne ; lecture ; retrait avec version, toujours lisible ; reposée, elle revient) ; **liste des impayés** (le plus gros d'abord, minimum qui épargne, restant) ; **délivrance** (délai de l'école pas écoulé, bloquée avec message, permise sous le minimum, droit) ; rien d'écrit par l'évaluation ; **dérogations** (motif, date passée, hors année, droit ; ne retire que sa conséquence ; terminée elle ne vaut plus ; une nouvelle remplace l'ancienne, lisible ; retrait avec version, une fois ; figée, sans retour et une seule active en base) ; **réinscription bloquée** par la dette de l'année précédente (proposition qui le dit, rien d'écrit, réglée : passe ; dérogation à la réinscription : passe ; dérogation à l'alerte seulement : bloquée ; politique reconduite) ; **arriérés** (payés après la fin d'une année close, séquence de son année, jamais une date future — service et base —, trop-perçu, frais figés, compté dans l'arrêté du jour de la nouvelle année, annulation permise et comptée ensuite) ; **concurrence** : deux dérogations simultanées (une active à la fois), deux politiques simultanées (3 fois, une ligne) |
| `synchro/tests/appareils.rs` (12) | **Appareils (Y3)** : paramétrage financier et frais des élèves au tirage selon le rôle (F1, F2) ; dispenses et absences des enseignants au tirage selon le rôle (A2) ; inscription (droit, empreinte seule), session (clé inconnue ou mal formée, mot de passe, expirée, fermée), nouvelle clé (l'ancienne et ses sessions ne valent plus), appareil révoqué ; **horloge** notée (appareil, geste), au-delà de 5 min à régler ; **tirage selon le rôle** (direction : tout ; enseignant : sa classe, ses évaluations et notes, ni tuteurs, ni autre matière, ni autres comptes ; aucune empreinte de mot de passe, aucune table locale) ; **remise à zéro** quand le périmètre change, pas sinon ; **geste renvoyé** (même accusé, rien de plus), appliqué mais accusé perdu, envoyé deux fois en même temps (3 fois) ; **refus gardé**, refus partiel d'une saisie, **panne** à réessayer et file qui attend ; **conflit D38** (deux valeurs, consulter et trancher : droits, garder, appliquer sous l'identité de qui tranche, décision gardée, deux décisions simultanées 3 fois, l'auteur ne tranche pas) ; **routes HTTP** (heure exigée, 401 sans jeton ou session fermée, tirage, geste) ; **appel du matin saisi sur le téléphone** (date de l'appareil, écart noté, appel plus ancien refusé, autre classe refusée, rattrapage du surveillant, tirage de l'assiduité selon le rôle) |
| `coeur/tests/messages.rs` (4) | **Messages (P4a)** : canal SMS (expéditeur requis, 11 caractères, réglé de nouveau sans doublon, interdit à l'enseignant, garde de la base) ; modèles (objet, champ inconnu, doublon par canal, version, coût en SMS avec et sans accents) ; coordonnées (e-mail, canal préféré sans adresse, WhatsApp sans accord, version). Message à la classe : champ individuel refusé, canal éteint, **aperçu identique au message et sans écriture**, tuteur de deux enfants une fois, adresses figées, canal en double ; message individuel rempli, tante incluse sauf « contacts principaux », champ non remplissable ; classe vide, cible manquante ou en trop ; école, personnel (fiche sans compte), enseignants ; enseignant : sa classe, son élève, pas une autre classe ni l'école, annule le sien et pas celui du directeur ; base : message, destinataires, annulation figés. Boîte du personnel : non lus, message d'un autre, lu deux fois, compté au suivi, annulé invisible. **Concurrence** : 2 annulations (5 tours), 2 réglages du même canal |
| `coeur/tests/notifications.rs` (8) | **Messages automatiques (P4b)** : règles (modèle manquant, d'un autre événement ou libre, canal éteint, heure requise, événement pas encore pris en charge, interdit à l'enseignant, rien d'écrit ; réglée de nouveau sans doublon et sans perdre sa date d'activation ; garde de la base ; reconduction une fois) ; champ que l'événement ne remplit pas refusé ; absence dite une fois, faits d'avant l'activation tus, absence décochée ou requalifiée retirée puis redite ; résumé du jour (pas avant l'heure, une fois, ce qui suit attend le lendemain) ; reçu par SMS (montants « 150 000 GNF », silence de nuit, validité, adresse) et retrait à l'annulation ; échéance proche et retard de paiement relus une fois par jour, retard d'avant l'activation tu ; réponse à une demande ; bulletin annoncé quand l'impayé ne le bloque plus. **Concurrence** : 2 passes (6 tours) |
| `coeur/tests/discipline.rs` (9) | **T7 D1 (D-042)** : types proposés adoptés une fois (15), réservés à `discipline.parametrer`, avertissement oral invisible au portail, durée incohérente, nature d'un type employé figée ; **incident** (futur refusé, impliqués) ; enseignant : retenue de son élève auteur, **victime non sanctionnable** pour l'incident, autre classe `PAS_SA_CLASSE`, blâme interdit ; ce que voit chacun (ses incidents, les sanctions de ses élèves) ; classer (droit, version) ; **majeure** : tuteur à informer si commencée, à venir notée puis informée ; **exclusion en jours de cours** (week-end compté à part), trop longue, chevauchée ; annulation (motif, droit, deux fois, exécutée refusée) ; base : jamais effacée, annulée figée ; **exclu non noté absent** (ligne refusée, le reste passe, absence déjà notée retirée, `exclus` à l'appel) ; **définitive** (convocation tardive, droit, conseil exigé, inscription `exclu` au premier jour, fin = début, exécutée non annulable, plus de sanction ensuite ; annulée à venir → l'élève revient) ; **recours** (portail : sanctions visibles seulement ; recours sur une invisible introuvable ; un seul par sanction, même refusé ; refusé = sanction gardée ; accepté = annulée même exécutée ; annulée disparaît du portail) ; **concurrence** : appel et exclusion du même jour (5 tours), absence synchronisée non validée pendant l'exclusion, exclusion non validée quand l'absence arrive |
| `coeur/tests/discipline_suite.rs` (8) | **T7 D2 (D-043)** : réglages (incohérents, coefficient requis ou illisible, droit, version, base) ; **conduite** (inactive, enseignant non titulaire refusé, titulaire accepté, hors barème, autre classe, doublon, version lue exigée, retrait, incidents de la période sur la feuille, base hors barème, période close) ; **bulletin** : conduite figée, ligne « Conduite » comptée (moyenne, rang, moyenne de classe), élève sans conduite non pénalisé, **jours d'exclusion** en jours de cours, **sanctions** affichées (invisible et annulée exclues), figé ; par défaut, conduite hors moyenne et sanctions absentes ; **exclusion** : absent justifié appuyé en mode `exclue`, refusé en mode `absent` ; **seuils** (refus, droit, doublon ; type, catégorie ; période ou année ; sans suite non compté ; jamais de sanction ; retrait) ; **archivage** (pas avant la clôture de l'année suivante ; censeur refusé, directeur accepté ; portail vide) ; **message « sanction »** (oral invisible non annoncé, motif écrit jamais cité, une seule fois, retiré à l'annulation) |
| `coeur/tests/examens_nationaux.rs` (1) | **M11b (D111, D-048)**, l'année close : droits, examen inconnu, autre niveau ; liste officielle en lot, chaque ligne jugée seule (barème, inconnu, en double) ; admis au niveau suivant, « redouble » trop tôt → admis, déjà réinscrit (relevé gardé, signalé), sans décision (signalé) ; sans relevé reste en attente ; une fois ; candidats ; relevé recopié tel quel (notes dans l'ordre, matière reliée) ; portail de la mère et dossier de fin d'année ; correction (version, barème, notes remplacées) ; base (identité figée, décision close intouchable hors service) ; retrait (retour en attente, saisi de nouveau) ; retrait refusé après réinscription |
| `coeur/tests/examens_blancs.rs` (3) | Message des résultats aux familles : dit une fois, retiré à la réouverture, redit à la republication.  **M11a (D110, D-047)** : session (droits, poids exigé, hors période, libellé unique), épreuves (coefficient du programme, note sur, correcteur, une par matière, hors programme, hors session), lancement (version, attributions manquantes listées, une évaluation par classe et par épreuve, session et évaluations figées en base), notes (correcteur désigné, enseignant de la classe, pas celle d'un autre), publication (coefficients, absent 0, non noté hors calcul, rang sur les deux classes, mention), résultats figés, plus de note une fois publiée, portail (son enfant seulement, rien pendant la correction), rouvrir et republier (anciens résultats gardés annulés), réouverture de la période (résultats refaits, rien si rien n'a changé) ; hors moyennes sans poids, élève sans note ni moyenne ni rang, ex aequo ; **concurrence** : deux publications au même moment, une seule série (4 tours). Domaine : `moyenne_d_examen_blanc` |
| `coeur/tests/transferts.rs` (5) | **T7 TR2b (D-046)** : dossier de fin d'année (droits, sans décision, attente d'examen, réinscrit ici, rien des tuteurs), réception dans l'année suivante seulement, format, niveau à choisir, admis au niveau suivant, redoublant au même niveau, une fois, figé ; partis sans exeat (droits, délai, une demi-journée de présence remet à zéro, abandon : sorti de la liste). **T7 TR1 (D-044, D-045)**, deux bases (origine et accueil) : exeat (code, départ à sa date), dossier (notes, absences, **jamais les tuteurs**), droits ; réception refusée à l'origine, format, autre année, entrée avant l'exeat, note hors barème (rien d'écrit) ; reçue : **même fiche**, matricule d'ici, aucune tutelle reprise, une seule fois, dossier relu tel quel ; à l'accueil, **note reçue comptée** dans la moyenne et **absence reçue** au bulletin ; reçu figé ; second départ : le dossier emporte notes reçues et bulletin d'ici ; **annulation** (motif, version, deux fois, dossier refusé), base (pas de retour avec exeat émis, exeat figé, exeat sans départ), numéro jamais rendu, `quitter` transféré émet son exeat ; **concurrence** : deux exeats au même moment, deux numéros (5 tours) |
| `synchro/tests/transferts.rs` (1) | **T7 TR2a (D-046)**, trois bases (origine, accueil, cloud par HTTP) : clé sans dépôt refusée ; code inconnu et nom faux, **même réponse** ; l'origine elle-même ; prof refusé **avant l'appel au cloud** ; reçu par le code (casse et espaces ignorés), une seule fois ; dossier **falsifié** en route, annulation **croisée** hors ligne ; contrôle seulement après la montée, **une fois** (3 contrôles, 1 non conforme, 1 malgré l'annulation) ; l'origine voit l'accusé et rien de l'accueil ; exeat reçu : annulation refusée (service et base) ; l'accueil voit chaque contrôle et ses écarts ; **aucun conflit** au cloud pour les fiches reprises |
| `synchro/tests/bureau.rs` (4) | **Routes du bureau (D-041)**, serveur en service sur un port local : poste inscrit par la commande du serveur (directeur seul, vrai mot de passe), session, `moi` et ses permissions, lectures, écriture au nom du directeur et du poste ; champ inconnu refusé au premier niveau et **imbriqué**, rien d'écrit ; version périmée 409 ; silence aller-retour ; enseignant 403 ; sans session 401 avant le corps ; session fermée. **Chacune des 193 routes** : 401 sans session, puis 200 ou `CORPS_INVALIDE` sur un corps vide, jamais une panne. Garde : 4 faux puis bon remet à zéro, 5 faux bloquent même le bon (429), autre compte libre |
| `coeur/tests/envois.rs` (3) | **Envoi dehors (P5)** : repli WhatsApp refusé → SMS dans la même passe ; crédit compté sur la passe (une unité pour deux SMS : un part, l'autre attend), épuisé et bas, achat, rien envoyé deux fois, refus non payé ; message ouvert tant qu'un envoi attend, clos ensuite ; suivi par destinataire, interdit à l'enseignant ; accusés délivré et lu sans retour en arrière ; base : retour en arrière, échec rouvert, second débit, achat négatif refusés. Silence réglable (12 h – 14 h, plage invalide, interdit) vérifié au départ ; annulé et périmé abandonnés ; pannes réessayées puis échec à 3 ; WhatsApp en compte de l'école sans débit. **Concurrence** : 2 expéditions (5 tours), un seul envoi remis, crédit jamais négatif |
| `synchro/tests/portail_http.rs` (+1) | **Boîte du parent au cloud** : messages arrivés par la synchronisation, pas celui du personnel, élève nommé, pas d'`ecole_id` ; lu (deux fois sans effet), 404 pour un autre ; la lecture descend vers l'école (suivi : 1 lu) ; annulé à l'école, il quitte la boîte |
| `synchro/tests/portail_http.rs` (2) | **Routes des portails** (cloud en service, HTTP) : compte demandé (destination masquée, **jamais le code dans la réponse**), mauvais code, confirmé et connecté d'emblée ; jeton gardé en empreinte seulement ; 401 sans jeton ou faux ; code de liaison, rattachement, synchronisation ; enfants (« à jour au », pas d'`ecole_id`), notes, 404 pour l'enfant d'un autre, 422 pour une date mal écrite, bulletins, assiduité, finances, demandes ; demande envoyée puis retirée, seconde fois refusée ; **mot de passe oublié** (même réponse pour un inconnu, sessions fermées par le nouveau mot de passe) ; déconnexion. **Garde des essais** : 4 échecs puis réussite (identifiant écrit autrement), 5 échecs → 429 même au bon mot de passe, voisin non touché, identifiant inconnu compté, fenêtre passée : rouvert |
| `coeur/tests/demandes.rs` (3) | **P3** : justification envoyée (signalée hors délai, une seule ouverte par absence, absence d'un autre élève et enfant d'un autre : `INTROUVABLE`, motif inconnu) ; vue de l'école (plus ancienne d'abord, élève, tuteur, motif proposé, enseignant refusé) ; prise en charge (deux fois sans effet, vue du parent) ; **acceptée et appliquée** (absence justifiée, motif, « mot du tuteur ») ; plus de retour (école, parent, base) ; absence déjà justifiée ; message vide ou trop long, recours avant T7, téléphone faux, rien d'écrit ; l'élève n'envoie pas ; **téléphone appliqué** (surveillant sans `eleve.gerer` refusé, rien d'écrit) ; refus motivé exigé, rien à appliquer à un message ; **retrait** (auteur seul, une fois, plus traitable) ; limite de 10 par jour ; compte désactivé ; incohérence refusée par la base ; **concurrence** : accepter contre refuser (5 tours), deux envois de la même justification (5 tours) |
| `coeur/tests/portail.rs` (2) | **P2** : la mère voit son enfant (inscription, classe, niveau, lectures permises ; notes saisies seulement, la plus récente d'abord, période ; absences de l'enfant seul ; compte et **reçus réduits à sa part** quand un reçu paie aussi pour un autre ; bulletins : aucun avant la clôture, puis celui du trimestre, **bloqués par l'impayé** avec le message, permis avant l'échéance) ; **D79** : l'enfant d'un autre et l'inscription inconnue répondent pareil ; accès retiré sur la tutelle : plus rien ; **élève** : ses notes et absences, pas ses finances ; **ajustement de l'école** qui retire les notes au parent (l'élève les garde) ; un rôle d'école ne donne rien au portail ; compte désactivé |
| `synchro/tests/portail.rs` (9) | **P3 au cloud** : demande envoyée au cloud, descendue à sa seule école, acceptée et appliquée hors ligne, réponse et absence justifiée remontées ; **retrait croisé** avec la réponse : la réponse l'emporte, le retrait descend. **P2 au cloud** : lecture sur les copies reçues, date de la dernière réception, note saisie ensuite visible au tour suivant. **P1**, cloud en service et école par HTTP : **QR d'un parent** (compte créé au cloud après le code, connexion, clé publique descendue, rattachement en attente, confirmé à la synchronisation, fiche liée des deux côtés, rien ne se rejoue, **une autre école ne reçoit ni le compte ni la confirmation**, ligne d'une autre école refusée à l'école) ; **code court** (saisi en minuscules, une seule fois : deuxième fiche rejetée, code inconnu rejeté, motif revenu, nouvel essai ; même compte sur deux tuteurs de l'école rejeté) ; **refus à l'école** (droit, identité, QR falsifié, QR périmé, code mal formé, rien d'écrit ; compte connu confirmé sur place ; déjà rattaché ; déjà lié ; en attente ; détacher, plus rien à détacher, rattacher de nouveau ; auteur et appareil) ; **élève** (inconnu de l'école refusé, confirmé) ; **secours** (code d'activation, fiche occupée, non activé, mauvais code, activé au cloud, connexion, code qui ne resert pas) ; **création et mot de passe oublié** (contact requis, mot de passe court, compte absent avant le code, 5 essais puis plus, 5 codes par heure, espaces dans le code, code qui ne resert pas, identifiant inconnu muet, pas d'e-mail vérifié, nouveau mot de passe, identifiant pris) ; **concurrence** : deux traitements au cloud (4 tours : une réponse par rattachement, code court une fois), deux applications à l'école |
| `domaine/portail` (4) | QR écrit puis relu, une seule écriture (majuscules, zéros en tête, accents refusés) ; code court (tirets, espaces, minuscules) ; identité, expiration, tolérance de 14 jours |
| `synchro/src/tirage.rs` (2) | Chaque table qui peut partir vers un appareil a son filtre (et aucune autre) ; la discipline d'une année archivée ne part qu'avec la permission des archives (D121) |
| `coeur/tests/import.rs` (8) | **Import des élèves (S4)** : CSV de Windows (`;`, Windows-1252) lu tel quel, colonnes à la façon de l'école, le contrôle n'écrit rien ; erreurs par ligne (nom, niveau hors cycle, déjà inscrit, date future) et avertissements (date illisible, doublon du fichier) ; import : matricules, tuteur père d'après la colonne, contact principal, placement, classe inconnue, sans tuteur pas placé, auteur et appareil ; **vrai classeur Excel** (cellule de date, téléphone numérique, nom de fichier trompeur) ; **relancé** sans double inscription, **deux imports simultanés** (3 fois) ; une seule fiche pour la même personne, pas de fusion sans téléphone ; ligne refusée à l'écriture **défaite seule** ; **panne : tout défait** ; droits (comptable, enseignant ; secrétaire sans droit de répartir) ; fichiers vides, trop gros, pas une liste, Excel abîmé |
| `domaine/import` (6) | Colonnes (orthographes, « Né(e) le », lien père), dates (7 écritures, années à deux chiffres, refus), sexes, une ligne fautive n'arrête pas la lecture, doublon du fichier, nom du tuteur coupé |
| `domaine/synchro` (1) | Décision par ligne : inconnue, renvoyée, plus haute (même par saut), divergente ordinaire ou sensible |
| `synchro/tests/synchro.rs` (8) | Deux bases (école et cloud créé à côté) : **une semaine hors ligne** (plus de 200 écritures) en lots de 7, **toutes les tables montantes identiques**, aucun écho dans le journal du cloud, puis plus aucun lot, puis la suite seule ; **lot renvoyé** : tout ignoré, aucun conflit ; **envoi coupé** : lot qui laisse un trou refusé (`LOT_DISCONTINU`), reprise au lot perdu ; **sens** (D39) : ligne d'une autre école, référentiel monté par l'école, table locale, ligne d'école descendue par le cloud refusés et tracés, paquet usurpé ou à contresens refusé entier ; **divergence** : note (sensible) en attente avec les deux copies, tuteur remplacé avec l'ancienne copie gardée, version plus haute qui passe ensuite ; **unicité d'ordre** levée seule ; **référentiels descendus** sans trace pour les copies identiques ; **écritures pendant la synchro** (3 tours) : rien de perdu |
| `domaine/evaluation` (+2) | Proposition de décision (examen, moitié de la base au centième, sans moyenne) ; groupes de niveau (50 %, 70 %) |
| `domaine/repartition` (+1) | Critères `niveau_melanger` (forts séparés) et `niveau_regrouper` (classes de niveau) |
| `coeur/tests/fin_annee.rs` (5) | Moyenne et rang annuels, proposition « attente d'examen » en CM2 ; refus ligne par ligne (autre classe, redoublement hors niveau, admis au même niveau, niveau inconnu, série requise, version, doublon) ; valeurs figées et auteur ; clôture refusée (périodes, décisions manquantes) puis faite ; année clôturée : seule l'attente d'examen se tranche ; garde-fous de la base ; décisions à revoir après réouverture ; **concurrence** : deux décisions simultanées (8 tours, décalages de 0 à 3 ms), décision pendant la clôture de l'année (8 tours) |
| `coeur/tests/reinscription.rs` (4) | Réinscription guidée (niveau et redoublement de la décision, même matricule, tutelles reconduites, refus sans décision / attente d'examen / doublon / parti / déjà réinscrit, examen tranché puis réinscrit) ; répartition par niveau scolaire ; changement de classe sans note (déplacement) et avec notes (inscription fermée la veille, nouvelle reliée, refus notes après, date, période clôturée, autre niveau, déjà dans la classe) ; **concurrence** : note saisie pendant le changement (8 tours, les deux issues observées) |
| `coeur/tests/schema.rs` (5) | Chaque serveur a **exactement** ses tables ; toute table a une portée ; migrations rejouables ; **toute contrainte, tout index unique et tout code de déclencheur a sa traduction**, pour chaque serveur |
| `coeur/tests/journal.rs` (4) | **K12** : le numéro suit l'ordre des validations ; 10 écrivains parallèles × 15 transactions de durées variables, un lecteur qui avance son curseur ne saute rien ; chaque écriture journalisée avec sa version ; version et date de modification tenues par la base ; identifiant immuable |
| `domaine/annee` (6) | Nombres en centièmes (« 2,5 », bornes, refus de « 2, », « 1e3 »…) ; statut à sens unique ; jours de repos ; périodes dans l'année, sans chevauchement, dans l'ordre ; nom de classe proposé (D177) ; ligne de la série prioritaire (D154) et matières sans enseignant |
| `coeur/tests/annee.rs` (16) | Cycle de vie de l'année (préparation, démarrage, clôture, D90, versions, clôture signée, **année clôturée figée en base**, statut à sens unique en base) ; paramètres (jours de repos, dates qui gardent les périodes) ; permissions (directeur, censeur, secrétaire ; refusé = rien d'écrit) ; **reconduction** des réglages, du programme (nouveaux identifiants v7, lignes retirées exclues) et de la base de notation ; calendriers et périodes (cycle non proposé, découpage, chevauchement, hors année, ordre, poids) ; refus de la base sur les périodes ; programme par niveau et série ; classes (calendrier manquant, série requise en cœur et en base, nom unique sans majuscules, titulaire inactif, renommage) ; attributions (série, remplacement, matières sans enseignant, retrait du programme refusé, enseignant inactif, refus en base) ; écritures refusées dans une année clôturée ; **concurrence** : deux démarrages, clôture contre écriture (dans les deux ordres), retrait du programme contre attribution, deux attributions, rôle enseignant contre liaison de fiche, deux périodes contradictoires (5 répétitions chacune) |
| `domaine/scolarite` (7) | Date de naissance (manquante = avertissement, future, avant 1950) ; matricule `2026-0451` ; départ (daté, dans l'année, pas avant l'entrée, inscription close, statut) ; date d'entrée ; **homonymes tous numérotés dans l'ordre**, sans accents ni majuscules, le dernier restant perd son numéro ; contact principal exigé |
| `coeur/tests/scolarite.rs` (15) | Inscrire un nouvel élève (matricules qui se suivent, avertissement sans date, sans classe, auteur et appareil, clé de recherche ; 11 refus sans rien écrire ; série au lycée) ; **réinscrire** (même matricule, tutelles reconduites avec contact et portail, compteur par année d'entrée, retour après un départ) ; fiche (version, élève inconnu, clé recalculée) ; départs (date, statut, hors année, inscription close) ; départ qui renumérote les homonymes ; tuteurs et tutelles (téléphone, version, déjà rattaché, deux contacts principaux, changement de contact, portail, retrait refusé du contact d'un élève placé, élève parti) ; lectures (alphabétique, non répartis, classe, recherche par nom sans accents et par matricule, `%` sans effet, tuteurs par téléphone) ; permissions (comptable, censeur lecteur, secrétaire) ; **clôture refusée tant qu'un élève inscrit n'a pas de classe** puis écritures refusées ; 13 refus de la base ; **concurrence** : deux inscriptions → deux matricules, une seule réinscription du même élève, un seul contact principal, deux départs d'homonymes, clôture contre inscription (3 à 5 répétitions) |
| `domaine/repartition` (8) | **Alphabétique « un par ci, un par là »** ; filles-garçons ; redoublants ; **priorité entre deux critères contraires** ; âge, ancienne classe, fratrie (mélanger et regrouper) ; choix imposés (classe, ensemble, jamais ensemble, contradictions) ; effectif maximum ; élèves déjà placés comptés ; **effectifs égaux à un près** pour 2 à 6 classes et trois jeux de critères (47 élèves pseudo-aléatoires) |
| `coeur/tests/repartition.rs` (9) | Placer (contact principal exigé, niveau, série, inconnus, déjà dans la classe, auteur, date de répartition, homonymes numérotés puis dénumérotés au déplacement, élève parti) ; salle trop petite signalée sans refus ; **placer plusieurs avec succès partiel** (refus élève par élève, doublon, ordre de la demande = ordre des homonymes) ; retirer puis replacer ; **proposer** (aucune classe, alphabétique, sans contact non proposé, rien d'écrit, filles-garçons avec élève imposé, confirmation, élèves déjà placés, effectif maximum, série exigée) ; effectifs et départs ; permissions (comptable, censeur) ; **concurrence** : deux homonymes placés en même temps, placer et quitter en même temps (5 répétitions) |
| `domaine` (23) | Valeurs : téléphone (formats guinéens), e-mail, code d'appareil, textes vides ou trop longs ; clé de comparaison sans accents ; énumérations ; identifiant de référentiel figé ; **droits** : le directeur a toutes les permissions d'école et ne perd rien par ajustement, ajustement qui ajoute et retire, aucune permission verrouillée par une fonction, garde-fous d'affectation (soi-même, second directeur, rôle non affectable) et d'ajustement (directeur, rôle tenu par soi, permission verrouillée ou de plateforme) |
| `domaine/doublons` (8) | Le nom seul ne propose rien ; même date = possible, plus un élément = quasi certain ; deux dates différentes tranchent ; champ vide sans effet ; paire ordonnée ; paires tranchées et fiches fusionnées exclues ; refus de la fusion sur place (même fiche, déjà fusionnée, matricule national, inscrit ailleurs, fiches différentes) ; fiche gardée (matricule national, puis la plus ancienne) ; état civil (choix, fiche gardée, trou rempli) |
| `coeur/tests/doublons.rs` (8) | Avertissement `DOUBLON_POSSIBLE` à l'inscription (avec le matricule) ; recherche (homonymes nés un autre jour ignorés, niveau et critères, paire ordonnée, rien de réécrit) ; écart définitif ; **fusion** sur deux années dont une clôturée (inscriptions rattachées, une seule par année, tuteurs recopiés avec un seul contact principal, matricule et compte, choix nettoyés, trace, fiche fusionnée gardée) ; année clôturée fermée hors fusion (autre colonne, insertion, réglage limité à la transaction) ; refus (permissions, matricule national, fiche corrigée, choix vide) sans rien écrire ; secrétariat autorisé ; **concurrence** : deux recherches (3 tours), fusion pendant une réinscription (6 délais), deux fusions sur trois fiches (3 tours) |
| `domaine/evaluation` (10) | Note vérifiée (valeur requise ou interdite, barème, absent justifié et dispense refusés jusqu'à T4) ; inscrit à la date ; moyenne de matière pondérée ramenée à la base, absent = 0, hors moyenne ignorée ; moyenne générale coefficientée ; moyenne annuelle ; arrondi au centième ; rangs ex æquo jugés sur l'arrondi (1, 2, 2, 4) ; mention sur la moyenne arrondie ; résumé de classe |
| `coeur/tests/evaluation.rs` (9) | Pondérations (poids positif, changé sur la même ligne, retrait refusé si utilisée) et **reconduction** à l'année suivante ; évaluation : période déduite de la date, hors période, type non pondéré (sauf hors moyenne), type inconnu, auteur et appareil ; modification (version, barème jamais sous une note) ; suppression seulement sans note ; **droits** (ses matières, pas celles du collègue, comptable rien, censeur tout, enseignant remplacé n'écrit plus) ; **saisie** à succès partiel (barème, doublon, autre classe, hors inscription, valeur requise, interdite, invalide, justification et dispense inconnues, version), feuille alphabétique, « non saisie » efface ; **moyennes provisoires calculées à la main** (10 et 13 → 11 ; 16 et absent → 10,67 ; non classé ; rangs, mentions, classe) ; inscription notée : déplacement et retrait refusés (cœur et base), matière évaluée non retirable ; refus de la base (statuts, barème, cohérence, doublon, période, période clôturée) ; **concurrence** : deux saisies de la même note (5 tours), note pendant un déplacement (6 délais) |
| `coeur/tests/bulletins.rs` (9) | **Clôture** : notes non saisies par matière (élève parti compris), confirmation exigée, bulletins des seuls élèves présents le dernier jour, valeurs figées **calculées à la main** (11 et 10,67 ; rangs, effectif classé, moyennes de classe et par matière, mention, appréciation proposée non écrite, enseignant), non classé sans rang ; figé malgré un changement de coefficient ou de nom ; période fermée (note, évaluation, déclôture, dates) ; refus de la base (figé, annulé, naissance hors période fermée) ; **appréciations** (matière par son enseignant, générale par le titulaire, version, effacement, censeur, lecture refusée hors de ses classes, année clôturée) ; **distinctions** (avant et après clôture, copie suivie, retrait, hors classe, permission) ; **réouverture** (directeur seul, motif, bulletins annulés et gardés, autre classe intacte, saisie permise dans la seule classe rouverte, nouveaux bulletins recalculés à la main : 17,89 très bien, rangs refaits, appréciation reprise, fermeture unique) ; **concurrence** : deux clôtures, note pendant la clôture, note pendant la fermeture (10 tours), appréciation pendant une réouverture (8 tours, deux issues), deux réouvertures (3 tours) |
| `coeur/tests/enumerations.rs` (3) | Chaque énumération du domaine a exactement les valeurs du CHECK de sa colonne ; type de salle du programme aligné sur celui des salles ; sexe de l'élève aligné sur celui de l'enseignant |
| `coeur/tests/referentiels.rs` (5) | Premier chargement complet (comptes par table) ; rechargement sans aucune écriture ni ligne de journal ; libellé modifié → version 2 ; code retiré désactivé (D05), lien retiré supprimé logiquement, puis retour sous le même identifiant ; chargement refusé = rien d'écrit ; **cloud et école ont les mêmes identifiants** |
| `domaine/connexion` (4, inclus dans les 21 du domaine) | Ordre des refus de connexion ; inconnu et mot de passe faux indiscernables ; identifiants normalisés ; mot de passe et code d'activation |
| `coeur/src/securite.rs` (2) | Empreinte Argon2id salée et vérifiable ; codes d'activation de 8 caractères de l'alphabet |
| `coeur/tests/acces.rs` (11) | Installation complète (référentiels, cycles, appareil `SRV`, directeur et sa trace, droits du directeur) ; **deux installations simultanées : une seule** ; installation refusée = rien d'écrit ; connexion (formats de numéro, refus indiscernables, compte désactivé, sans accès) ; code d'activation (empreinte seule, saisie souple, usage unique) ; contexte (appareil inconnu, compte désactivé) ; compte de secours (identifiant pris, auteur et appareil renseignés) ; garde-fous des affectations, retrait puis retour tracés avec avant / après ; ajustements et leurs garde-fous ; **deux directeurs qui se destituent au même instant : un seul y parvient** (5 répétitions) |
| `coeur/tests/etablissement.rs` (5) | Situer l'école (version, localité inconnue, réservé au directeur) ; ajouter des cycles (déjà proposés ignorés, inconnu refusé sans rien écrire, cycle repris réactivé) ; salles (nom unique sans majuscules, capacité, version, lecture) ; **deux postes modifient la même salle depuis la même version : une seule modification passe** (5 répétitions) ; enseignants (téléphone, matricule unique, compte lié exige le rôle enseignant, une fiche par compte, retrait, lecture triée, auteur et appareil) |
| `coeur/tests/personnel.rs` (4) | Fonctions (modèle copié sans permissions verrouillées, droits effectifs, code réservé, permission verrouillée ou de plateforme, code déjà pris, portail, redéfinition tracée, fonction occupée par soi, désactivation) ; appareils (code jamais réutilisé, nom libéré après révocation, second serveur, format, serveur seul non révocable, lecture) ; liste du personnel ; **rejeu automatique** (interblocage rejoué, abandon après 3 essais, refus métier jamais rejoué) |
| `coeur/tests/contraintes.rs` (7) | Téléphone unique et bien formé ; nom de salle libéré après suppression logique ; code d'appareil jamais réutilisé (D148) ; un seul serveur actif ; affectations contrôlées (D145) ; directeur et permissions verrouillées non ajustables (D47) ; fonction confinée à son école (clé composite) ; historique des droits immuable (D81) |

**Contre-épreuve K12 (faite le 2026-12-20) :** en remplaçant temporairement la numérotation à
la validation par un numéro pris à l'écriture, les deux tests K12 **échouent** (« le lecteur a
sauté des modifications »). Le test détecte donc bien le défaut qu'il doit prévenir.

**Contre-épreuve de l'idempotence (faite le 2026-12-20) :** en forçant la récriture de chaque
ligne au chargement, deux tests de `referentiels.rs` **échouent**.

**Contre-épreuves de T1 (faites le 2026-12-20)**, chaque test échouant sans sa protection :
- sans le verrou partagé des déclencheurs annuels, une écriture lancée pendant une clôture passe
  dans l'année clôturée (`cloture_et_ecriture_simultanees` échoue) ;
- sans l'index unique de l'année en cours, deux années démarrent (`deux_demarrages_simultanes`) ;
- sans les verrous de la ligne de programme, une attribution survit à son programme retiré ;
- sans la garde `ROLE_ENSEIGNANT_LIE`, le rôle est retiré ; sans le verrou de l'affectation, la
  liaison simultanée d'une fiche laisse un enseignant sans rôle (3 fois sur 3) ;
- sans le verrou du calendrier, deux périodes contradictoires passent ensemble (3 fois sur 3).

**Contre-épreuves de la scolarité S1 (faites le 2026-12-20)**, chaque test échouant sans sa protection :
- compteur de matricule lu puis écrit (au lieu d'une seule instruction) : deux inscriptions
  simultanées tombent sur le même matricule (`MATRICULE_DEJA_UTILISE`) ;
- sans l'index unique de l'inscription en cours, le même élève est inscrit deux fois ;
- sans le verrou de la classe, deux départs simultanés laissent au seul homonyme restant un
  numéro « 1 » (3 fois sur 3). Un premier test (deux homonymes voisins) passait sans le verrou :
  l'interblocage était rejoué ; le cas qui échoue est celui où un départ ne touche aucune ligne.
- Non contre-éprouvé : le verrou de l'inscription dans `rattacher_tuteur` (l'index unique rend le
  même code ; le verrou évite seulement l'erreur de la base).

**Contre-épreuves de la répartition S2 (faites le 2026-12-20) :**
- sans la limite du nombre de classes qui atteignent la part égale, les effectifs finissent à
  deux d'écart (test des effectifs égaux) ;
- sans le verrou des classes dans `placer_plusieurs`, deux homonymes placés en même temps
  restent tous deux sans numéro (3 fois sur 3).

**Contre-épreuves de T4 A1 (faites le 2026-12-21) :**
- appel refait qui retire aussi une absence déjà décidée (sans `statut = 'non_justifiee'`) :
  `decision_prise…` échoue ;
- sans le refus de l'appel plus ancien arrivé après : `appel_plus_ancien…` échoue ;
- sans le verrou de l'appel (`pg_advisory_xact_lock`) : deux appels du même moment
  en même temps → `deux_appels…` échoue ;
- sans le filtre des lignes refusées (demi-journée) : l'absence de Camara est retirée
  (`lignes_refusees…` échoue) ; même filtre dans l'appel de fin : `mode_debut_et_fin…`
  échoue (après E-067) ;
- retard non compté comme « absent au début » : un départ devient une absence
  (`mode_debut_et_fin…` échoue) ;
- sans le refus `PAS_DE_COURS` du service : `pas_d_appel…` échoue ;
- filtre d'assiduité du tirage toujours vrai : l'enseignant reçoit l'appel de l'autre classe
  (`l_appel_du_matin…` échoue) ;
- sans le déclencheur qui fige le mode d'appel : `mode_fige…` échoue (déclencheur retiré
  ensuite par D-030).

**Contre-épreuves des assouplissements D-030 (faites le 2026-12-21) :**
- l'autre appel de la journée ignoré : le second appel ne déduit plus retards ni départs
  (`appel_de_la_journee…` échoue) ;
- le début refait relit la fin dans `absence` et `retard` au lieu de `absence` et
  `depart_anticipe` : `appel_de_la_journee…` échoue (après E-069) ;
- `mode_appel_du` qui ignore les changements : mardi garde le mode de lundi
  (`le_mode_change…` échoue) ;
- changement prévu pas remplacé : deux changements le même jour, refusés par la base ;
- même mode redemandé qui recrée un changement : `le_mode_change…` échoue ;
- mode de l'année écrasé par le changement : `le_mode_change…` échoue ;
- la base qui contrôle le mode de l'année au lieu de celui du jour : l'appel de mardi est
  refusé (`le_mode_change…` échoue) ;
- un appel seul ne retire que des lignes `absence` : couvert avec A2 par la protection plus
  large des départs signalés hors appel (contre-épreuve a ci-dessous).

**Contre-épreuves de A2 (faites le 2026-12-21, toutes échouent comme attendu) :**
- a. l'appel retire aussi les départs signalés hors appel : `depart_signale…` échoue ;
- b. sans contrôle de version dans `justifier` : deux décisions simultanées passent
  (`deux_decisions…` échoue) ;
- c. délai compté sans le jour limite : `justifier_la_journee…` échoue ;
- d. retour à `non_justifiee` permis par la base : `justifier_la_journee…` échoue ;
- e. période clôturée ignorée par la base : `une_periode_close…` échoue ;
- f. note `absent_justifie` sans justification permise par la base : `les_notes…` échoue ;
- g. dispense raccourcie sans contrôle des notes : `dispenses` échoue (E-073) ;
- h. une journée comptée pour une demi-journée : `compteurs_et_alertes` échoue ;
- i. compteurs du bulletin non figés : `une_periode_close…` échoue ;
- j. sans verrou du moment dans `signaler_depart` : `depart_et_appel…` échoue ;
- k. dispenses envoyées à tous les téléphones : `dispenses_et_absences…_au_tirage` échoue ;
- l. note `dispense` sans dispense permise par la base : `les_notes…` échoue.

**Contre-épreuves de P4a (faites le 2026-12-22) :** échouent comme attendu — a. champs
individuels permis en collectif ; b. tuteur de deux enfants compté deux fois ; c. enseignant
hors de sa classe ; d. aperçu validé ; f. annulé visible au personnel ; g. annulé visible au
parent ; h. message d'un autre marqué lu ; i. canal éteint accepté. **Passe** : e. sans
`FOR UPDATE` à l'annulation, la seconde annulation bute sur le déclencheur
`MESSAGE_ANNULE` (double garde).

**Contre-épreuves des routes des portails (faites le 2026-12-22, toutes échouent comme attendu) :**
- a. garde des 5 essais levée ; b. échecs non notés ; c. pas de remise à zéro après une
  réussite ; g. échecs comptés sans fenêtre de 15 minutes : `la_porte…` échoue ;
- d. sessions gardées après le changement de mot de passe ; e. session fermée encore
  reconnue ; f. destination montrée en clair : `le_parcours…` échoue.

**Contre-épreuves de P3 (faites le 2026-12-22) :**
- a. verrous de l'envoi remplacés par des verrous au hasard : deux justifications de la même
  absence passent (`deux_traitements…` échoue, après qu'on l'a répété 5 fois : une seule
  fois, il passait) ;
- c. déclencheur qui fige une réponse définitive retiré : la base laisse changer la réponse
  (`une_justification…` échoue) ;
- e. contrôle « une justification ouverte par absence » retiré, f. contrôle « absence déjà
  justifiée » retiré : `une_justification…` échoue ;
- g. limite du jour levée : `messages…` échoue ;
- i. le retrait l'emporte sur la réponse : `une_demande_fait_l_aller_retour` échoue ;
- j. `eleve.gerer` non exigé pour appliquer un téléphone : le surveillant le change
  (`messages…` échoue) ;
- k. retrait par un autre que l'auteur : `messages…` échoue ;
- b. demande lue sans `FOR UPDATE` : le test **passe**, le déclencheur refuse la seconde
  réponse avec le même code ; d. refus sans motif non vérifié par le domaine : le test
  **passe**, la contrainte de la base rend le même code. Doubles gardes, gardés.
- Non faite : le contrôle « parent seulement » (l'élève est déjà arrêté par sa permission).

**Contre-épreuves de P2 (faites le 2026-12-22) :**
- a. accès sans « ouverte au portail » sur la tutelle : la mère lit encore après le retrait
  (`ce_que_voit_un_parent` échoue) ;
- b. permission `portail.*` non exigée : l'élève lit ses finances (`ce_que_voit_un_eleve…`
  échoue) ;
- c. ajustements de l'école ignorés : la mère lit encore les notes (`ce_que_voit_un_eleve…`
  échoue) ;
- d. blocage de la délivrance non regardé : le bulletin passe malgré l'impayé
  (`ce_que_voit_un_parent` échoue) ;
- e. reçu au montant entier au lieu de la part de l'élève : 350 000 apparaît
  (`ce_que_voit_un_parent` échoue) ;
- g. compte désactivé non vérifié : `ce_que_voit_un_eleve…` échoue ;
- h. lien supposé sans vérifier la fiche : l'enfant d'un autre se lit (`ce_que_voit_un_parent`
  échoue) ;
- f. filtre « non saisie » retiré : le test **passe**, la saisie « non saisie » efface la
  note au lieu de l'écrire ; filtre gardé par prudence.
- Non faites : la chaîne d'inscriptions après un changement de classe (aucun test ne change
  l'élève de classe ici) ; un parent qui est aussi membre du personnel (`affectations`
  vidées).

**Contre-épreuves de P1 (faites le 2026-12-21) :**
- a. code court sans « pas encore utilisé » : la deuxième fiche est confirmée
  (`le_code_court…` échoue) ;
- b. verrou par rattachement au cloud remplacé par un verrou au hasard : deux traitements
  écrivent deux réponses, l'unicité de la base refuse la seconde (`deux_traitements…` échoue) ;
- c. signature du QR non vérifiée à l'école : le QR falsifié passe (`les_refus…` échoue) ;
- d. identité vue en personne non exigée (domaine) : `les_refus…` échoue ;
- e. fiche libre non vérifiée : un second rattachement rend le code de l'index au lieu de
  `COMPTE_DEJA_RATTACHE` (`les_refus…` échoue) ;
- f. descente non triée par école : le compte du parent arrive à l'école avant toute
  confirmation, le QR est confirmé sur place (`le_qr…` échoue) ;
- g. compte non joint à sa confirmation : la fiche ne reçoit jamais son compte (`le_qr…`
  échoue) ;
- h. essais illimités, i. codes illimités par heure : `la_creation…` échoue ;
- j. école qui ne vérifie pas le propriétaire d'une ligne venue du cloud : la ligne d'une
  autre école passe (`le_qr…` échoue) ;
- k. sans le contrôle « compte déjà lié » au cloud : le test **passe**, l'école fait le même
  contrôle à l'application (même motif) ; gardé des deux côtés.

**Contre-épreuves de F4 (faites le 2026-12-21, toutes échouent comme attendu) :**
- a. dérogation sans verrou : `deux_accords…` échoue ;
- b. délai de l'école ignoré : `les_politiques…` échoue ;
- c. dérogation sans effet : `les_derogations` échoue ;
- d. réinscription sans contrôle de la dette : `la_dette…` échoue ;
- e. verrou de clôture sur les paiements : `un_arriere…` échoue ;
- f. date limitée à la fin de l'année par le service : `un_arriere…` échoue ;
- g. date limitée à la fin de l'année par la base : `un_arriere…` échoue ;
- h. dérogation modifiable en base : `les_derogations` échoue ;
- i. dérogation terminée qui vaut encore : `les_derogations` échoue ;
- j. liste des impayés sans regarder les conséquences : `les_politiques…` échoue.
- Non faite : « seulement les années précédentes » dans le blocage (aucun test n'inscrit un
  élève endetté dans une année plus ancienne) ; à couvrir avec les transferts (T7).

**Contre-épreuves de F3 (faites le 2026-12-21) :**
- a. frais lus sans `FOR UPDATE` : la base refuse encore, en famille Métier
  (`deux_encaissements…` échoue) ;
- b. séquence sans verrou consultatif : `deux_encaissements…` échoue (d'abord passé : les
  quatre encaissements réglaient le même frais, donc le verrou du frais les sérialisait ;
  le test règle désormais trois frais différents) ;
- c. paiement modifiable en base : `encaisser…` échoue ;
- d. téléphone accepté par la base : `un_telephone…` échoue ;
- e. frais payé annulable par le service : **le test passe**, la base refuse avec le même
  code et la même famille (garde de la base vérifiée par f) ;
- f. frais payé annulable en base : `annuler_un_paiement` échoue (test SQL direct) ;
- g. validation sans comparer les totaux au brouillon : `l_arrete…` échoue ;
- h. rattachement sans « pas encore arrêté » : `valider_pendant…` échoue (`PAIEMENT_FIGE`) ;
  `l_arrete…` passait, il ne valide pas deux arrêtés de la même personne ;
- i. trop-perçu non vérifié par la base : `les_refus…` échoue ;
- j. lignes ≠ montant accepté par la base : `les_refus…` échoue ;
- k. son paiement déjà arrêté annulable par son auteur : `l_arrete…` échoue ;
- l. paiement effaçable : `encaisser…` échoue.
- Le refus du téléphone par le service est doublé par la base (même code, même famille) :
  sa contre-épreuve ne dirait rien ; d vérifie la base.

**Contre-épreuves de F2 (faites le 2026-12-21, toutes échouent comme attendu) :**
- a. sans contrôle de version du frais : deux réductions simultanées passent (`deux_reductions…` échoue) ;
- c. arrivée en cours d'année ignorée : `…naissent…` échoue ;
- d. rattrapage qui recrée un frais annulé par l'école : `le_rattrapage…` échoue ;
- e. plafond du restant dû retiré du service : la base refuse encore, mais en famille Métier
  (`…baisse…` échoue depuis que le test vérifie la famille ; avant, il passait) ;
- f. plafond des réductions retiré de la base : `…baisse…` échoue ;
- g. somme de l'échéancier de l'élève non vérifiée par la base : `une_facilite…` échoue ;
- h. réduction non retirée des échéances : `…baisse…` échoue ;
- i. réduction annulée sans retour sur la dernière échéance : `…derniere_echeance` échoue ;
- j. tarif retiré sous des frais actifs : `…naissent…` échoue ;
- k. montant d'un frais modifiable en base : `…naissent…` échoue.
- Non faite : l'unicité « un frais actif par élève, année et type » est la cible de
  `ON CONFLICT` ; sans elle, toute création échoue (la contre-épreuve ne dirait rien de plus).

**Contre-épreuves de F1 (faites le 2026-12-21, toutes échouent comme attendu) :**
- a. sans contrôle de version du tarif dans `poser_echeancier` : `deux_echeanciers…` échoue ;
- b. sans verrou de la portée dans `poser_tarif` : `deux_tarifs…` échoue ;
- c. somme de l'échéancier non vérifiée par la base : `echeanciers…` échoue ;
- d. tarif changé sans réajuster l'échéancier : `echeanciers…` échoue ;
- e. cycle non offert permis par la base : `tarifs_de…` échoue ;
- f. reconduction d'échéances hors de la nouvelle année : `…reconduisent…` échoue ;
- g. reconduction d'un type de frais retiré : `…reconduisent…` échoue ;
- h. dates d'année changées sans regarder les échéances : `…reconduisent…` échoue ;
- i. paramétrage financier envoyé à tous les téléphones : `le_parametrage_financier…` échoue.

**Contre-épreuves de l'import des élèves (faites le 2026-12-21) :**
- sans le retour au point de reprise : l'élève d'une ligne refusée reste (`une_ligne_refusee…` échoue) ;
- sans le refus « déjà inscrit » : relancer le fichier inscrit deux fois ;
- sans le verrou de l'import de l'année : deux imports simultanés inscrivent deux fois ;
- sans la reprise du tuteur connu : deux fiches pour la même personne (après E-062) ;
- une panne traitée comme un refus de ligne : la première ligne reste (`une_panne…` échoue) ;
- origine des dates d'Excel décalée d'un jour : `un_vrai_classeur…` échoue.

**Contre-épreuves de Y3 (faites le 2026-12-21) :**
- sans la marque du geste dans `droits::de` : `un_geste_renvoye_ne_s_applique_qu_une_fois` échoue ;
- sans le filtre du périmètre (tout part) : `chacun_recoit_selon_son_role` échoue ;
- sans les secrets retirés : `chacun_recoit_selon_son_role` échoue (empreinte de mot de passe) ;
- sans la remise à zéro quand le périmètre change : `le_perimetre_change_tout_recommence` échoue ;
- sans le verrou du geste dans `trancher_geste` : deux décisions simultanées passent ;
- sans le refus de l'auteur : `AUTEUR_DU_GESTE` manque ;
- sans la détection des conflits dans le bilan de saisie : le geste passe en `applique`.

**Contre-épreuves de Y2 (faites le 2026-12-21) :**
- journal de la machine restaurée laissé au début : la machine ne remonte rien de nouveau (`une_ecole_se_restaure…` échoue) ;
- sans le refus d'une autre école au rattachement : `une_cle_ne_depose_que_son_ecole` échoue (le 403) ;
- signature du fichier non vérifiée : `le_fichier_usb_fait_l_aller_et_le_retour` échoue ;
- jeton accepté après révocation : `une_cle_inconnue_ou_revoquee_n_ouvre_rien` échoue ;
- restauration de toutes les lignes globales : `une_restauration_ne_rend_rien_de_la_voisine` échoue ;
- compteurs de matricule non recalculés : `une_ecole_se_restaure…` échoue (matricule en double).

**Contre-épreuves de Y1 (faites le 2026-12-21) :**
- sans le mode réplique : 6 tests sur 8 échouent ;
- sans la comparaison du contenu : 4 échouent (lot renvoyé, référentiels, semaine, écritures pendant) ;
- sans le réessai des unicités : `une_unicite_d_ordre_se_leve_seule` échoue ;
- sans le refus des lots discontinus : `un_envoi_coupe_reprend_ou_il_s_est_arrete` échoue ;
- sans le contrôle de l'école propriétaire : `chaque_bout_n_ecrit_que_dans_son_sens` échoue.

**Contre-épreuves de E3 (faites le 2026-12-21) :**
- sans `ON CONFLICT … DO NOTHING` à l'insertion d'une décision, deux décisions simultanées font
  échouer un appel entier au lieu d'un refus `MODIFIEE_ENTRE_TEMPS` (3 fois sur 3) ;
- sans le verrou de l'inscription dans `changer_de_classe`, une note saisie au même instant fait
  échouer le changement (`INSCRIPTION_NOTEE` du déclencheur) au lieu d'ouvrir une nouvelle
  inscription (3 fois sur 3) ;
- sans la comparaison des autres colonnes dans l'exception de l'année clôturée, une décision
  tranchée pourrait changer sa moyenne figée (garde-fou de la base en échec).
- Première tentative sans effet : avec des décalages de 10 à 15 ms, les appels passaient l'un
  après l'autre (E-051).

**Contre-épreuves de E2 (faites le 2026-12-20) :**
- sans le verrou du bulletin dans `apprecier_bulletin`, une appréciation écrite pendant une
  réouverture rend `MODIFIEE_ENTRE_TEMPS` au lieu de `BULLETIN_ANNULE` (2 fois sur 3) ;
- sans aucun verrou partagé sur la période et la réouverture (cœur et déclencheur), une note
  saisie pendant la fermeture manque au nouveau bulletin (3 fois sur 3) ; les verrous du cœur
  seuls, ou ceux du déclencheur seuls, suffisent (3 fois sur 3) : les deux sont gardés ;
- **non démontrée** : sans le verrou de la période dans `cloturer_periode`, deux clôtures
  simultanées restent justes (le verrou de ligne de l'`UPDATE` et le rejeu après interblocage
  les départagent) ; le verrou est gardé pour que le contrôle « déjà clôturée » et le décompte
  des notes manquantes lisent l'état verrouillé.

**Contre-épreuves des évaluations E1 (faites le 2026-12-20) :**
- sans `ON CONFLICT … DO NOTHING` à l'insertion d'une note, deux saisies simultanées font
  échouer l'une des deux en erreur au lieu d'un refus `MODIFIEE_ENTRE_TEMPS` ;
- sans le contrôle `INSCRIPTION_NOTEE` dans `placer_plusieurs`, un lot qui déplace un élève
  noté échoue en entier au lieu du succès partiel ;
- sans les deux verrous partagés de l'inscription (saisie et déclencheur `note_controler`), une
  note saisie pendant un déplacement donne un état faux ou une erreur (3 fois sur 3) ; avec le
  verrou du déclencheur seul, la base reste juste mais renvoie une erreur (3 fois sur 3) ; avec
  le verrou de la saisie seul, le test passe. Les deux sont gardés (la base protège aussi les
  écritures hors du cœur).

**Contre-épreuves des doublons S3 (faites le 2026-12-20) :**
- sans le réglage `pigment.fusion`, la fusion qui touche une année clôturée est refusée
  (`fusion_rattache_tout` échoue) ;
- sans le verrou partagé de la fiche dans `inscrire`, une réinscription simultanée laisse une
  inscription sur la fiche fusionnée (3 fois sur 3) ;
- sans la redirection des fiches déjà fusionnées, deux fusions sur trois fiches laissent une
  chaîne (`deux_fusions_simultanees` échouait avant la correction, E-041).

**Contre-épreuve des requêtes vérifiées (D-016, faite le 2026-12-20) :** une colonne mal nommée
(`idd`) dans `contexte.rs` arrête la compilation : sans base (« no cached data for this query ») et
avec base (« column "idd" does not exist »).

**Contre-épreuve du verrou des droits (faite le 2026-12-20) :** sans le verrou par école dans
`retirer_affectation`, le test des deux directeurs **échoue 3 fois sur 3**.

**Contre-épreuves de la tranche 6b (faites le 2026-12-20) :** sans le contrôle de version dans
`modifier_salle`, le test de concurrence des salles **échoue** ; sans le garde-fou « fonction occupée
par soi », le test des fonctions **échoue**.

**Contre-épreuves de P4b (faites le 2026-12-22) :** échouent comme attendu — a. faits déjà
dits redits ; b. sans verrou consultatif, deux passes écrivent le même fait (2 fois sur 2) ;
c. requalification non retirée ; d. faits d'avant l'activation annoncés ; e. bulletin bloqué
annoncé ; f. fait arrivé après le résumé du jour envoyé le jour même ; g. résumé avant
l'heure ; h. retard d'avant l'activation rappelé ; i. reçu annulé non retiré ; j. règle
active sans modèle ; k. champ non rempli accepté ; l. sans silence de nuit.

**Contre-épreuves des routes du bureau (faites le 2026-12-22) :** échouent comme attendu —
a. corps lu avant la session (422 au lieu de 401) ; b. champs inconnus non refusés ; c. sans
garde des essais ; d. sans remise à zéro après une connexion réussie ; e. poste inscrit comme
mobile ; f. échecs notés comme réussis ; g. `inscrire-poste` sans vrai mot de passe.

**Contre-épreuves de P5 (faites le 2026-12-22) :** échouent comme attendu — a. sans contrôle
du crédit ; b. sans verrou par école, le même envoi est remis deux fois ; c. sans silence au
départ ; d. périmé envoyé ; e. sans repli dans la même passe ; f. pannes jamais en échec ;
g. compte de l'école débité ; h. message clos alors qu'un envoi attend. **Passe** : i. sans
l'ensemble des envois déjà vus dans la passe (défense en double : un envoi déjà traité
n'est plus « en attente »).

**Contre-épreuves de T7 D1 (faites le 2026-12-22) :** échouent comme attendu — b. appel
sans contrôle de l'exclusion (l'appel entier tombe sur le refus de la base) ; c. enseignant
sans contrôle de ses classes ; d. définitive annulée sans retour de l'élève ; e. sanction
d'un incident sans exiger un auteur ; f. deux recours sur la même sanction ; g. recours sur
une sanction invisible ; h. portail montrant les sanctions invisibles ; i. enseignant voyant
toutes les sanctions. a. **Verrou partagé du déclencheur `absence_hors_exclusion`** : retiré
seul, les tests passent encore, car `absence_controle` (qui passe avant, ordre alphabétique)
verrouille déjà l'inscription en partage et la clé étrangère de l'absence pose un verrou
qui fait attendre le prononcé ; les deux verrous retirés, « exclusion non validée quand
l'absence arrive » **échoue** ; chacun seul suffit (défense en double).

**Contre-épreuves de T7 D2 (faites le 2026-12-22) :** toutes échouent comme attendu — a. conduite
jamais ajoutée à la moyenne (moyenne 12 au lieu de 13,20) ; b. titulaire non vérifié (le
professeur non titulaire passe) ; c. version lue non vérifiée ; d. incidents sans suite comptés
dans les seuils ; e. sanction invisible annoncée ; f. message gardé après l'annulation ; g. appui
« absent justifié » sans l'exclusion (service) ; h. idem dans le déclencheur de la base ;
i. archives lisibles sans permission ; j. portail montrant la discipline archivée ; k. bulletin
non figé sur les nouvelles colonnes ; l. sanctions invisibles sur le bulletin ; m. tirage sans
garde des archives.

**Contre-épreuves de T7 TR1 (faites le 2026-12-22) :** toutes échouent comme attendu — a. sans
le verrou de l'école, deux exeats simultanés prennent le même numéro ; b. notes reçues hors du
calcul (moyenne 10 au lieu de 12) ; c. absences reçues hors des compteurs ; d. élève revenu
avec un exeat émis ; e. exeat sans départ accepté ; f. annulation sans version ; g. entrée
avant l'exeat ; h. dossier d'une autre année ; i. dossier sans les notes reçues ; j. note
reçue modifiable ; k. format du dossier non vérifié.

**Contre-épreuves de T7 TR2a (faites le 2026-12-23) :** a. nom non vérifié ; b. déclencheur
`transfert_recu_ailleurs` retiré (annulation d'un exeat reçu acceptée par la base) ; c.
dossier falsifié déclaré conforme ; d. fiche reprise comptée comme nouvelle version (3
conflits au cloud) ; e. annulation croisée non signalée : toutes échouent comme attendu. f. le
refus `TRANSFERT_ANNULE` de `dossier_par_code` retiré : le test passe encore, car
`dossier_dans` refuse aussi un exeat annulé (protection doublée).

**Contre-épreuves de T7 TR2b (faites le 2026-12-23) :** toutes échouent comme attendu — a.
dossier d'un élève réinscrit ici ; b. reçu dans une autre année que la suivante ; d.
redoublant non marqué ; e. présence non comptée (remise à zéro absente) ; f. délai d'abandon
ignoré ; g. élève sorti encore listé ; h. admission reçue modifiable.

**Contre-épreuves de M11a (faites le 2026-12-23) :** b à i échouent comme attendu — b. note
acceptée sur une session publiée ; c. épreuve sans correcteur notée par n'importe quel
enseignant ; d. résultats non refaits après la réouverture ; e. coefficients des épreuves
ignorés ; f. lancement malgré des attributions manquantes ; g. rouvrir sans annuler les
résultats (la republication échoue) ; h. évaluation d'épreuve modifiable à la main ; i.
résultat modifiable. **a. verrou de la session retiré** : le test de publication simultanée
passe encore — la protection est doublée par l'index unique `resultat_examen_blanc_unique`
(la seconde publication échoue en intégrité) ; le verrou garde un refus propre.

**Contre-épreuves de M11b (faites le 2026-12-23) :** a à i échouent comme attendu — a.
relevé d'un élève d'une autre classe ; b. relevé enregistré deux fois ; c. redoublant déjà
réinscrit passé admis ; d. retrait après réinscription ; e. version ignorée à la correction ;
f. décision non remise en attente au retrait ; g. service sans le droit de changer une
décision close (le relevé échoue) ; h. identité du relevé modifiable ; i. décision close
modifiable hors du service. **j. barème des notes retiré du service** : le test passe encore —
la contrainte `note_examen_national_bareme` refuse en base, traduite par le même code.

**Contre-épreuves de M9a (faites le 2026-12-23) :** a à n échouent comme attendu — a. séance
modifiable dans une version publiée ; b. séance sur une pause ; c. publication en base malgré
un conflit ; d. publication par le service malgré un conflit (la base refuse, mais sans le
message en clair) ; e. version modifiée au passage à « remplacée » (test ajouté après coup,
E-091) ; f. précédente non remplacée (chevauchement) ; g. publications simultanées sans le
verrou de l'année (la seconde échoue en chevauchement au lieu d'un refus propre) ; h.
indisponibilité hors des dates de la version comptée ; i. enseignant qui déclare pour un autre ;
j. brouillon visible d'un enseignant ; k. créneau occupé modifiable ; l. copie sans motif ; m.
avis modifiable ; n. créneau un jour de repos.

**Contre-épreuves de M9b (faites le 2026-12-23) :** a à f et h à m échouent comme attendu —
a. changement d'une séance non publiée ; b. remplaçant = titulaire ; c. absence d'un autre
enseignant ; d. changement un jour sans cours ; e. contrainte différée retirée (la base laisse
passer un remplaçant indisponible) ; f. conflit non rendu en clair par le service (la base
refuse, message générique) ; h. remplaçant indisponible accepté ; i. jours sans cours dans
l'emploi du temps d'une date ; j. le remplaçant ne fait plus l'appel ; k. il le fait dans une
autre classe ; l. message pour un cours passé ; m. message non retiré avec le changement.
**g. verrou de la séance retiré** : le test de concurrence passe encore — l'index unique
`modification_seance_unique` refuse le second, traduit par le même code. **n. filtre « prévue »
retiré de la requête des séances à décider** : passe encore — le filtre Rust le double.

**Contre-épreuves de M9c (faites le 2026-12-23) :** a à e, g et h échouent comme attendu —
a. séances verrouillées retirées par la génération ; b. heures verrouillées non déduites ;
c. indisponibilités ignorées ; d. enseignant à deux endroits ; e. matière non étalée ;
g. numéro de version inchangé (deux générations se suivent) ; h. durée au-delà du reste
(test du domaine, la demi-heure). **f. `exiger_preparation` retiré** : passe encore — la base
refuse toute séance d'une version publiée (`VERSION_FIGEE`, même code).

**Contre-épreuves de la phase 8, F1 (faites le 2026-12-23) :** a à h échouent comme
attendu — a. conflit non verrouillé (deux décisions passent) ; b. conflit déjà tranché
retranché ; c. copie reçue écrite hors mode réplique (journalisée, version changée) ;
d. pas de levée seule d'un conflit de version ; e. cycle retiré alors qu'un programme
l'organise (cas ajouté au test : un programme sans calendrier ; la première fois, la
contre-épreuve passait, faute de ce cas) ; f. calendrier qui porte des classes supprimé ;
g. recherche des tuteurs avec accents ; h. classe sans calendrier vivant acceptée.

**Phase 8, F2 (2026-12-23).** `scripts/essai-exploitation.sh` (dans `test.sh`) : installation
dans un dossier vide, configuration non lisible par tous et gardée à la relance, refus clair
sans le droit de mode réplique, démarrage, sauvegarde et rotation, restauration comparée
table par table, redémarrage sur la base restaurée. **Contre-épreuves :** a. ménage des jetons
sans condition d'expiration ; b. des tentatives récentes ; c. des sessions d'appareil
valables ; d. journal sans le saut des entrées dépassées — toutes échouent comme attendu.
Pour d, la première version du test passait encore (le paquet dédoublonnait déjà au sein d'un
lot) : le test compte maintenant les envois d'une ligne modifiée cinquante fois, par petits lots.

**École sous Windows (D-053).** `scripts/windows/essai-windows.sh` (dans `test.sh` ; il échoue si
`pwsh` manque, sauf `PIGMENT_SANS_ESSAI_WINDOWS=1`) : les scripts PowerShell sous PowerShell 7, installation dans un dossier vide,
configuration gardée à la relance, serveur lancé avec `--config` et son journal dans un fichier,
sauvegarde, rotation, restauration comparée table par table. Les parties propres à Windows
(tâches planifiées, `icacls`, pare-feu, `powercfg`) ne s'essaient que sur un vrai Windows ; la
syntaxe des quatre scripts est vérifiée par l'analyseur de PowerShell. `construire.sh` produit
`serveur-ecole.exe` (cible `x86_64-pc-windows-gnu`) ; il n'importe que des bibliothèques de
Windows (vérifié avec `objdump -p`).

**Refus en français (D-053, point 8).** `les_refus_de_lecture_sont_en_francais`
(`portail_http`) : huit refus (champ manquant, JSON incomplet, texte non JSON, mauvais type,
identifiant d'adresse, paramètre, route inconnue, méthode) ont leur code et un message
français ; un corps sans `Content-Type` est lu. Test unitaire des traductions de Serde.
**Contre-épreuve :** messages anglais rendus tels quels → le test échoue.

### Phase 8, F3 (2026-12-24, D-054)
- `grosse_ecole.rs` (ignoré par `cargo test` ; `scripts/mesurer.sh`, `PIGMENT_REBATIR=1` pour
  reconstruire) : une école de 3 000 élèves construite par les services, 20 lectures et la
  clôture mesurées (meilleur de 3), chacune sous un seuil. Dernière mesure (conteneur de
  développement) :

  | Opération | Avant | Après | Seuil |
  |---|---|---|---|
  | clôturer le trimestre (3 000 bulletins) | 47 s | 5,8 s | 20 s |
  | impayés de l'école | 3,4 s | 0,45 s | 1,5 s |
  | élèves au-dessus du seuil d'absences | 2,5 s | 0,15 s | 3 s |
  | journal entier (première synchronisation, 124 000 entrées) | 0,7 s | 0,8 s | 15 s |
  | toute autre lecture d'écran | — | 4 à 35 ms | 0,3 à 1,5 s |
- `synchro.rs` : `une_ecole_ne_reecrit_pas_les_lignes_globales_des_autres` (le compte d'un
  parent et l'élève d'une autre école refusés, ses propres fiches acceptées).
- Contre-épreuves : contrôle `a_l_ecole` retiré → le test de synchronisation échoue (4
  remplacées au lieu de 2) ; lignes annoncées par le paquet ignorées → le transfert par le
  cloud (`transferts.rs`) échoue. Les deux restaurées (`cmp`).
- **Relance après la validation de D-054 (2026-12-24)** : école reconstruite de zéro
  (`PIGMENT_REBATIR=1 ./scripts/mesurer.sh`), toutes les lectures sous leur seuil — clôture
  6,8 s, impayés 0,60 s, seuil d'absences 0,22 s, journal entier 0,92 s (123 866 entrées),
  autres lectures 4 à 38 ms. Tests de sécurité relancés (`synchro`, `transferts`, `portail`,
  `portail_http`, `bureau`, `appareils`, `cloud` : 51 tests) tous réussis ; les deux
  contre-épreuves refaites échouent comme attendu, fichiers restaurés (`cmp`).

### Relance de F3 avec d'autres tailles et d'autres attaques (2026-12-24, D-055)
- Mesures (`PIGMENT_CLASSES`, `PIGMENT_ELEVES`, école reconstruite) :

  | Opération | 240 élèves | 5 400 avant | 5 400 après | Seuil |
  |---|---|---|---|---|
  | clôturer le trimestre | 0,4 s | 19,3 s | 10,6 s | 20 s |
  | impayés de l'école | 52 ms | 1,27 s | 0,71 s | 1,5 s |
  | élèves au-dessus du seuil d'absences | 31 ms | 375 ms | 297 ms | 3 s |
  | journal entier (219 000 entrées à 5 400) | 91 ms | 2,0 s | 2,2 s | 15 s |
  | autres lectures d'écran | 5 à 19 ms | 4 à 82 ms | 4 à 72 ms | 0,3 à 1,5 s |
- `synchro.rs` : `une_ecole_ne_s_attribue_pas_une_fiche_par_une_ligne_fabriquee` (une école
  voisine montée au cloud ; affectation fabriquée vers le compte d'un parent, affectation du
  directeur détournée vers lui, inscription fabriquée de l'élève de la voisine : les deux
  affectations, le compte et l'élève refusés, motif « sens » ; mot de passe et nom inchangés).
- `schema.rs` : `les_declencheurs_de_l_ecole_refont_leur_plan`, `les_declencheurs_du_cloud_refont_leur_plan`.
- Contre-épreuves : contrôle « élève connu » retiré → le nouveau test échoue (l'élève réécrit) ;
  contrôle « compte connu » retiré → il échoue (deux affectations créées) ; origine non notée →
  `une_semaine_hors_ligne_arrive_entiere` (lots de 7) échoue (affectation du directeur refusée).
  Les trois fichiers restaurés (`cmp`).
- À 3 000 élèves après les correctifs : clôture 6,2 s (6,8 s avant), impayés 0,37 s (0,60 s),
  seuil d'absences 0,15 s, journal entier 1,1 s.
- Suite complète : 431 tests réussis, essais d'exploitation Linux et Windows réussis.

### Phase 9, P9a (2026-12-24, D-056)
- `bureau.rs` : `le_catalogue_des_ecrans_couvre_le_bureau` (chaque route servie appartient à un
  écran, chaque écran n'appelle que des routes servies, ne cite que des permissions du catalogue
  national et a son contrat dans `ECRANS.md` ; au plus 9 espaces) ; `chacun_voit_son_menu`
  (directeur : les 9 espaces ; enseignant : Aujourd'hui, Appel, Notes, Messages, ni Argent ni
  Réglages, la saisie des notes mais pas la clôture ; rien de technique dans la réponse ; sans
  session, 401).
- Contre-épreuve : une route retirée du catalogue → le test de couverture échoue ; restauré (`cmp`).

### Phase 9, P9b (2026-12-24, D-057)
- `coeur/tests/accueil.rs` : l'enseignant voit l'appel de sa classe et ses notes à saisir, pas
  l'argent ni la direction ; une carte disparaît quand la tâche est faite ; pas d'appel un
  jour de repos ; la direction voit rentrée, période finie, classes sans appel, importantes
  d'abord, aucune carte vide ; l'assistant donne ses 14 étapes dans l'ordre, se coche seul,
  refuse l'enseignant. Tests unitaires : `gnf` (espaces, négatif), accord du pluriel.
- `synchro/tests/bureau.rs` `chaque_carte_ouvre_un_ecran_du_menu` : pour le directeur et
  l'enseignant, chaque carte ouvre un écran de **son** menu ; chaque étape un écran du
  catalogue ; 403 pour l'enseignant sur la rentrée ; aucun `ecole_id` dans la réponse.
- Contre-épreuves (fichier restauré, `cmp`) : sans le filtre de date des évaluations, le test
  de l'enseignant échoue (2 au lieu de 1) ; en laissant passer les cartes à 0, celui de la
  direction échoue ; sans le refus de l'assistant, son test échoue.
- Mesure (`scripts/mesurer.sh`, 3 000 élèves) : « Aujourd'hui » du directeur 0,41 s (seuil
  2 s ; l'essentiel est la liste des impayés, 0,43 s), assistant de rentrée 7 ms (seuil 0,3 s).

### Phase 9, P9c (2026-12-24, D-058)
- `coeur/tests/vues.rs` : feuille d'appel pré-remplie (tous présents, matin choisi), après
  l'appel l'absente marquée et l'après-midi proposé, « Fait par … à 08:05 », dimanche fermé,
  classe d'un autre refusée ; fiche (identité « fille, 11 ans », contact, pastille d'absence
  pour la direction, rien pour le comptable, pas de modification) ; recherche ouverte au
  comptable avec classe et inscription, refusée à l'enseignant ; « mes cours » (notes à saisir,
  appel à faire, vide pour le directeur).
- `synchro/tests/bureau.rs` `le_comptable_trouve_l_eleve_a_encaisser` : par les routes,
  menu → recherche → fiche → compte pour le comptable ; feuille d'appel pour l'enseignant.
- Contre-épreuves (fichier restauré, `cmp`) : sans le contrôle de la fiche, l'enseignant
  l'ouvre (le test échoue) ; sans `paiement.encaisser` et `impaye.consulter` dans
  `CHERCHEURS`, le comptable est refusé ; sans le « pas encore fait » du choix du moment, le
  matin reste proposé ; sans le filtre « ses cours », le directeur voit ceux de l'enseignant.
- Mesure (3 000 élèves) : feuille d'appel d'une classe de 50 en 11 ms, fiche d'un élève 17 ms
  (seuils 0,3 s).

### Phase 10, B1 (2026-12-24, D-059) — l'application du bureau
- `scripts/essai-bureau.sh` (dans `scripts/test.sh`) : école neuve installée, poste inscrit,
  vrai serveur d'école, interface construite (`svelte-check` sans avertissement), parcours dans
  Chromium : poste sans clé refusé en français ; mauvais mot de passe refusé par le moteur, en
  phrase, sans code ; « Aujourd'hui » avec la carte de rentrée ; rien de technique à l'écran ;
  une carte ouvre son écran ; déconnexion ; aucune erreur dans la page.
- Coquille Tauri : `cargo clippy -D warnings` et son test (adresse du serveur complétée).
- Contre-épreuves (fichier restauré, `cmp`) : un refus montré par son code au lieu de sa phrase
  fait échouer le parcours ; une carte du moteur non affichée aussi.
- Sur la grosse école (3 000 élèves) : le même parcours passe, 4 cartes (captures envoyées).

### Phase 10, B2 (2026-12-24, D-060) — « Faire l'appel »
- `vues.rs` : `les_classes_a_appeler_suivent_les_droits_et_le_mode` (direction, enseignant,
  classe sans élève écartée, matin seul encore « à faire », les deux « À jour », dimanche,
  refus sans droit) ; `le_mode_decide_du_cours_et_du_moment` (par cours : une ligne par cours,
  pas d'envoi sans cours ; journée : premier appel puis fin de journée) ; `envoi` vérifié dans
  la feuille pré-remplie et absent quand c'est fermé.
- Parcours du bureau : la feuille s'ouvre (seule classe), tous présents par défaut, une absente
  et un retard de 10 min, enregistré, feuille relue (« 3 élèves : 1 présent, 1 absent,
  1 retard. »). Sur la grosse école : la liste de 60 classes, puis une feuille de 50 élèves.
- Contre-épreuves (fichier restauré, `cmp`) : l'écran qui n'envoie pas l'absente → le
  parcours échoue à la relecture ; le moteur qui ne propose jamais l'appel de fin de journée →
  `le_mode_decide_du_cours_et_du_moment` échoue.

### Phase 10, B3 (2026-12-24, D-061) — « Saisir des notes »
- `vues.rs` : `la_saisie_des_notes_se_lit_toute_prete` (le prof voit son cours, la direction
  les deux ; cours vide : Devoir proposé, sur 20, date du jour ; en vacances le 20/12, avant
  l'année le 01/10 ; une évaluation « attend ses notes » ; titres et comptes ; la feuille relue
  après une note « 14,5 » ; le français d'un autre refusé).
- Parcours du bureau : évaluation « Essai du bureau » créée, 14,5 / a / 12 tapés au clavier,
  « 3 notes enregistrées », relues ; 25 refusé sur sa ligne (« La note doit être comprise entre
  0 et 20. »), la valeur tapée gardée.
- Contre-épreuves (fichier restauré, `cmp`) : le moteur qui propose toujours aujourd'hui → le
  test échoue (24/12 au lieu du 20/12) ; l'écran qui efface la ligne refusée → le parcours échoue.

### Phase 10, B4 (2026-12-24, D-062) — « Encaisser »
- `vues.rs` : `la_caisse_se_lit_toute_prete` (recherche « bah », compte « En retard »,
  « Reste à payer : 600 000 GNF », « dont 200 000 GNF en retard », Espèces d'abord, payeur
  « Mariama BAH » ; 700 000 refusés sans envoi ; 250 000 répartis sur « Scolarité », bouton,
  encaissés avec l'envoi tel quel, reçu puis duplicata ; reste 350 000 ; deux élèves sur le
  même reçu ; refus sans `paiement.encaisser`). `la_saisie_des_notes_se_lit_toute_prete`
  complété (type, période, périodes du calendrier).
- La caisse de la petite école (`commun::notes::ouvrir_la_caisse`) sert aux tests de F3 et à
  l'essai du bureau.
- Parcours : recherche, compte, avance refusée et bouton fermé, 100 000 GNF répartis,
  étiquettes lisibles, encaissés, reçu « Total 100 000 GNF », impression.
- Contre-épreuves (fichier restauré, `cmp`) : le moteur qui donne l'envoi malgré une avance →
  le test échoue ; l'écran qui laisse le bouton ouvert → le parcours échoue.
- Point 6 (choisir les frais) : la tenue ajoutée (`commun::notes::ajouter_un_frais`), cochée par
  défaut ; la tenue seule : répartition « Tenue 50 000 GNF », envoi sur ce frais, scolarité
  décochée ; 60 000 refusés « sur les frais cochés » ; rien de coché refusé. Parcours :
  scolarité décochée, « Tout régler », « Total 50 000 GNF ».

### Phase 10, B5 (2026-12-24, D-063) — « Fiche de l'élève »
- `vues.rs` : `la_fiche_et_la_recherche_suivent_les_droits` complété (`trouver_eleves`, refus du
  professeur ; « née le 02/03/2015 », puis « à Conakry », « Père : Alpha BAH » ; deux tuteurs, le
  contact principal d'abord, « oncle », « 622 00 00 00 » ; parcours « 2026-2027 · CM2 A ·
  Inscrite »).
- Parcours : trouver « bah », la fiche (reste à payer, contact principal, années), « Encaisser
  pour cet élève » ouvre son compte.
- Contre-épreuves (fichier restauré, `cmp`) : tuteurs dans le mauvais ordre → le test échoue ;
  le bouton qui n'emporte pas l'élève → le parcours échoue.

### Phase 10, B6 (2026-12-24, D-064) — « Liste des élèves »
- `vues.rs` : `la_liste_des_eleves_se_filtre` (cartes et leurs nombres, « 100 % des inscrits »,
  « tous placés », lignes triées, contact, « 1 à 3 sur 3 élèves » ; caisse ouverte : 3 en retard
  le 15/11, 0 le 15/10 ; une élève partie dans « Partis » avec « A quitté l'école le 10/11/2026 » ;
  recherche « Camára », page hors limites ramenée à 1, classe vide, état vide ; refus du
  professeur).
- `grosse_ecole.rs` : « liste des élèves, en retard de paiement » 251 ms (seuil 1 500 ms) ; 1 116 ms
  avant de lire les comptes sur une seule connexion.
- Parcours : 6 cartes, « Inscrits » active, la carte « En retard » filtre (chaque ligne le dit),
  recherche sans résultat puis « Effacer les filtres », recherche « bah », la fiche.
- Contre-épreuves (fichier restauré, `cmp`) : le filtre de classe ignoré → le test échoue (après
  l'ajout d'une classe vide au test : la première tentative ne le voyait pas) ; la carte qui ne
  transmet pas son groupe → le parcours échoue.

### Phase 10, B7 (2026-12-24, D-065) — « Inscrire un élève »
- `guichet.rs` (4 tests) : formulaire (niveaux, « 3 inscrits · 2 classes », « Mère » d'abord,
  date ramenée au début de l'année, refus du professeur) ; inscription complète (titre,
  matricule, « Niveau CM2 », contact, « La classe se choisit à la répartition » ; **aucune
  classe en base** ; une fiche élève, un tuteur, une tutelle de plus ; le frère avec le même
  téléphone reprend la fiche du tuteur ; semblables « déjà inscrit ») ; refus sans rien laisser
  (niveau inconnu, téléphone mal tapé, `ELEVE_A_PRECISER`, professeur) ; élève déjà inscrit refusé.
- Parcours : « Bah Aïssatou » signalée déjà inscrite ; aucun champ de classe dans le formulaire ;
  SOW Mamadou inscrit au niveau CM2 avec sa mère ; étiquettes lisibles ; pas d'identifiant
  visible. Le navigateur de l'essai est en français (champs de date « 24/12/2026 »).
- Contre-épreuves (fichier restauré, `cmp`) : la transaction validée après l'inscription → le
  test « rien à moitié » échouait (version avec placement) ; l'écran qui cherche les semblables
  avec les champs inversés → le parcours échoue. Depuis E-103, plus aucune étape refusable ne
  suit l'inscription : l'atomicité tient à la transaction unique.

### Phase 10, B8 (2026-12-25, D-066) — « Répartir dans les classes »
- `repartir.rs` (3 tests) : tableau (« Tous les inscrits ont une classe. », « 2 élèves
  attendent une classe. », « 2 à placer », sans contact principal, « 3 élèves · 3 F, 0 G »,
  critères et contraires, refus du professeur) ; aperçu (rien d'écrit, « Garçon · 11 ans »,
  classes avant/après, élève mis à part sans contact, ajustement redécrit, résumé) ;
  confirmation (« 2 élèves placés. », par classe, refus nommé, effectif maximum « Plus de
  place », refus du professeur).
- Parcours : depuis le compte rendu d'inscription, « Répartir dans les classes » ; CM2 choisi
  d'office (« 1 à placer ») ; critères numérotés ; proposition ; SOW Mamadou changé de classe à
  la main (« +1 » sur CM2 A) ; « 1 élève placé. » ; puis « tous placés ». Pas d'identifiant.
- Contre-épreuves (restaurées, `cmp`) : l'aperçu qui ignore les ajustements → le test échoue ;
  l'écran qui n'envoie pas la classe changée → le parcours échoue.

### Phase 10, B9 (2026-12-25, D-067) — « Ma caisse »
- `ma_caisse.rs` (2 tests) : titre du jour, caisse vide, trois reçus (dont un de la veille non
  arrêté) en cartes et en lignes, Orange Money avec sa référence, refus du professeur ;
  annulation (motif obligatoire, reçu barré et lisible, totaux), arrêté (commentaire exigé pour
  un écart, « Manque de 5 000 GNF. », corrigé « La caisse tombe juste. »), arrêté à refaire après
  un encaissement, validé puis figé (`ARRETE_VALIDE`).
- Parcours : « Ma caisse » après la répartition ; quatre cartes ; arrêté avec écart refusé sans
  commentaire puis remis ; annulation refusée sans motif puis faite ; « Aucun encaissement
  valide : 1 reçu annulé. » ; l'arrêté remis est à refaire. Pas d'identifiant visible.
- Contre-épreuves (restaurées, `cmp`) : sans la détection « caisse changée » → le test échoue ;
  l'écran qui n'envoie pas le motif → le parcours échoue.

### Phase 10, B10 (2026-12-25, D-068) — « Arrêtés à valider »
- `arretes.rs` (1 test) : liste vide, arrêté remis avec écart (montants, reçus, commentaire,
  cartes), encaissement après l'arrêté → à refaire et `ARRETE_A_REFAIRE`, refait juste puis
  validé (message, rangé dans les validés), refus du professeur.
- Parcours : l'arrêté remis est à refaire (bouton inactif) ; refait dans « Ma caisse » ;
  validé ; « Déjà validés » ; pas d'identifiant visible.
- Contre-épreuves (restaurées, `cmp`) : sans la comparaison à la caisse du jour → le test
  échoue ; l'écran qui envoie une mauvaise version → le parcours échoue.

### Phase 10, B11 (2026-12-25, D-069) — « Impayés »
- `impayes_ecran.rs` (1 test) : écran vide ; sans règle (tous montrés, bandeau, montants,
  « depuis le 31/10/2026 · 40 jours », texte du message) ; une règle (cartes, pastille, choix de
  dérogation) ; recherche ; dérogation (motif exigé, accordée, carte « Avec dérogation »,
  texte, retirée) ; message au tuteur (compte rendu) ; refus du professeur.
- Parcours : « Impayés » après les arrêtés ; une ligne par élève en retard ; bulletin retenu ;
  message au tuteur ; dérogation refusée sans motif puis accordée et retirée ; la fiche s'ouvre.
  Pas d'identifiant visible.
- Contre-épreuves (restaurées, `cmp`) : la carte « Bulletin retenu » qui compte aussi les
  dérogés → le test échoue ; l'écran qui n'envoie pas le motif → le parcours échoue.

### Phase 10, B12 (2026-12-25, D-070) — « Frais d'un élève »
- `frais_eleve.rs` (1 test) : accueil et recherche ; titre, « inscrite le … », cartes,
  échéances ; frais obligatoire manquant puis rattrapé ; cantine proposée avec son tarif,
  ajoutée, annulée (motif exigé) ; payé en partie : annulation non proposée ; réduction 10 %,
  somme attendue, échéancier faux refusé puis juste, réduction retirée (revient sur la
  dernière échéance) ; fratrie proposée ; refus du professeur.
- Parcours : depuis la fiche, réduction refusée sans motif puis accordée ; échéancier en deux
  fois ; cantine ajoutée puis annulée ; pas d'identifiant visible.
- Contre-épreuves (restaurées, `cmp`) : l'annulation proposée même payé → le test échoue ;
  l'écran qui n'envoie pas le motif de la réduction → le parcours échoue.

### Phase 10, B13 (2026-12-25, D-071) — « Absences à suivre »
- `absences_suivi.rs` (1 test) : écran vide, classes sans appel (une classe sans élève n'est
  pas citée), seuil ; journée entière en une ligne, retard, délai restant et dépassé ; le
  directeur tranche hors délai, le surveillant non (raison donnée) ; refus du professeur ;
  recherche, classe, groupe du seuil ; justifier sans motif refusé, puis toute la journée
  justifiée ; justificatif déposé puis refusé ; message au tuteur.
- Parcours : justification refusée sans motif puis acceptée ; message au tuteur du retard ;
  carte « Décidées » ; pas d'identifiant visible.
- Contre-épreuves (restaurées, `cmp`) : les boutons offerts hors délai sans le droit → le test
  échoue ; l'écran qui n'envoie pas le motif → le parcours échoue.

### Phase 10, B14 (2026-12-25, D-072) — « Écrire aux parents »
- `ecrire_parents.rs` (1 test) : publics, champs par public, classes, niveaux, cycles,
  modèle, sans canal ; recherche ; aperçu rempli sans rien écrire ; champ individuel et
  cible manquante refusés ; envoi, derniers messages, annulation ; un élève ; le personnel ;
  l'enseignant (deux publics, sa classe, l'école refusée, ses propres messages) ; refus du
  comptable.
- Parcours : une classe, un modèle, l'aperçu ; le prénom de l'élève refusé pour une classe ;
  envoi puis annulation ; pas d'identifiant visible.
- Contre-épreuves (restaurées, `cmp`) : tous les publics offerts à l'enseignant → le test
  échoue ; l'écran qui n'envoie pas la classe → le parcours échoue.

### Phase 10, B15 (2026-12-25, D-073) — « Incidents »
- `incidents_ecran.rs` (1 test) : sans type puis types pris (refus au surveillant) ;
  signalement avec trois rôles ; droits du surveillant (classe, n'écrit pas) ; message sans
  récit ni autre élève, pas de message à un témoin ; écrire ; retirer puis rajouter ;
  l'enseignant (sans élève, ne voit que le sien, complète, écrit à son élève) ; traité,
  version périmée refusée ; recherche, filtre, état vide ; jamais d'avance ; comptable refusé.
- Parcours : types pris, bagarre signalée (auteur, victime), message sans le récit, traité.
- Contre-épreuves (restaurées, `cmp`) : le récit glissé dans le message → le test échoue ;
  l'écran qui n'envoie pas les élèves → le parcours échoue.

### Phase 10, B16 (2026-12-25, D-074) — « Sanctions »
- `sanctions_ecran.rs` (1 test) : types pris (refus au surveillant) ; types par niveau
  (directeur, surveillant, enseignant) ; incident de l'élève proposé puis traité ; retenue à
  venir ; blâme sans tuteur informé refusé, sans moyen refusé, puis exécuté (non annulable) ;
  exclusion à venir « à informer », puis informée ; annuler sans motif refusé, puis annulée ;
  recours refusé (réponse obligatoire), recours accepté (annule) ; surveillant sans droit de
  trancher ; recherche, filtre ; l'enseignant lit sans annuler ; comptable refusé.
- Parcours : exclusion à venir, tuteur informé, annulation sans motif refusée puis faite.
- Contre-épreuves (restaurées, `cmp`) : « Annuler » offert sur une sanction exécutée → le
  test échoue ; l'écran qui n'envoie pas le motif → le parcours échoue.

### Phase 10, B17 (2026-12-25, D-075) — « Conseils de discipline »
- `conseils_ecran.rs` (1 test) : écran vide ; incident proposé à la recherche ; convocation le
  jour même refusée, conseil d'avance refusé, surveillant refusé ; conseil noté (définitive
  proposée) ; sans proposition (tuteur absent, élève non entendu) ; cartes ; le censeur ne
  prononce pas la définitive ; prononcer depuis Sanctions (conseil requis puis lié) ; suivis ;
  recherche, filtre ; comptable refusé.
- Parcours : conseil noté, blâme proposé, « Prononcer » ouvre Sanctions avec l'élève et le
  conseil, puis le conseil est suivi.
- Contre-épreuves (restaurées, `cmp`) : un conseil dont la sanction est prononcée reste « à
  prononcer » → le test échoue ; l'écran envoie le jour du conseil comme convocation → le
  parcours échoue.

### Phase 10, B18 (2026-12-25, D-076) — « Notes de conduite »
- `conduite_ecran.rs` (1 test) : pas activée (activer refusé au surveillant, fait par le
  directeur) ; comptable refusé ; classes, période en cours, barème, cartes ; rappel incident
  et sanction ; hors barème refusé sans bloquer l'autre ; version ancienne refusée ; retrait ;
  recherche ; autre période ; l'enseignant non titulaire ne voit rien, titulaire voit sa
  classe ; période clôturée en lecture, saisie refusée.
- Parcours : activée, hors barème refusé (la ligne reste tapée), l'autre enregistrée, corrigée.
- Contre-épreuves (restaurées, `cmp`) : toutes les classes offertes à l'enseignant → le test
  échoue ; l'écran envoie l'ancienne valeur → le parcours échoue.

### Phase 10, B19 (2026-12-25, D-077) — « Voir l'emploi du temps »
- `edt_ecran.rs` (1 test) : semaine datée (lundi à samedi), version en vigueur, séances par
  horaire ; jour sans cours ; séance annulée ce jour-là (barrée, motif) et revenue la semaine
  suivante ; vue d'un enseignant avec un remplacement rédigé ; l'enseignant voit son emploi du
  temps et ses classes, jamais celui d'un collègue ; avant la version, hors de l'année ;
  comptable refusé.
- Parcours : semaine suivante de CM2 A avec le français annulé et son motif, puis la semaine
  de Touré (le français, pas les maths de Sylla).
- Contre-épreuves (restaurées, `cmp`) : le regard demandé n'est plus filtré (un enseignant
  regarde un collègue) → le test échoue ; l'écran n'envoie pas l'enseignant choisi → le
  parcours échoue. Une première version du parcours ne l'avait pas vu (Sylla enseigne aussi
  en CM2 A) : il vérifie désormais la matière.

### Phase 10, B20 (2026-12-25, D-078) — « Changements du jour »
- `changements_ecran.rs` (1 test) : rien à décider ; enseignant absent → deux séances à
  décider (alerte rédigée, absence jointe) ; filtres classe et recherche ; propositions
  (Touré seul remplaçant, raison ; premier moment libre mardi, jamais le lundi de l'absence) ;
  un enseignant déplacé à 10 h 15 n'est plus proposé à 10 h 15 ; remplacement, conflit refusé
  en clair, annulation, retrait ; jour sans séance ; enseignant refusé.
- Parcours : lundi prochain, « À décider » 2, Touré proposé (pas l'absent), remplacement
  noté, « À décider » 1.
- Contre-épreuves (restaurées, `cmp`) : remplaçants non filtrés sur leurs séances → le test
  échoue (une première vérification portait sur l'enseignant de la séance, toujours exclu :
  elle passait à tort, remplacée) ; l'écran n'envoie plus le jour → le parcours échoue.

### Phase 10, B21 (2026-12-25, D-079) — « Construire l'emploi du temps », étape 1
- `construire_ecran.rs` (3 tests) : journée type (pause, minuit refusé) ; des horaires à la
  semaine générée (heure ajoutée, chevauchement refusé, bloc de deux heures, déplacement trop
  long refusé, conflit placé et dit, numéro dépassé refusé, séance fixée gardée, créneau occupé
  non retiré : tous ou aucun, enseignant refusé) ; version publiée figée, motif exigé, horaires
  de cycle créés après coup : avertissement, séances toujours montrées.
- Parcours : semaine publiée sans bouton, samedi ajouté, brouillon repris, conflit de Sylla,
  séance déplacée, génération.
- Contre-épreuves (restaurées, `cmp`) : un bloc peut passer sur la récréation → le test échoue ;
  l'écran ne déplace plus la séance → le parcours échoue.

### D-080 (2026-12-25) — horaires par niveau ou classe, maître de classe et spécialistes
- `horaires_et_maitres.rs` (6 tests) : priorité classe > niveau > cycle > école, partage, retrait ;
  récréation changée (brouillon suivi, bloc coupé dit, publiée figée, reprise aux nouvelles
  heures, journée plus courte) ; classe confiée, spécialiste gardé, confirmation ; deux classes
  à la fois pour un maître ; séances qui suivent l'enseignant ; lecture d'écran.
- Domaine : `les_specialistes_passent_avant_les_maitres`.
- Migration essayée sur une base à l'ancien schéma, avec un horaire d'école et un horaire de cycle
  dans une année close : les deux repris, versions inchangées.
- Contre-épreuves (restaurées, `cmp`) : génération en une passe, copie sans équivalence des
  heures, maître non verrouillé → le test de chacune échoue.
- Écran : parcours étape 23 (récréation propre à CM2 B, maître prévenu puis confié, spécialiste) ;
  contre-épreuve (les classes choisies ne sont plus envoyées) → le parcours échoue, restauré.
- Ensemble : 479 tests, 0 échec. Essais Windows, Linux et bureau réussis ; l'essai Linux échoue
  s'il tourne en même temps que les autres (mot de passe du rôle `pigment`, sans doute partagé) et
  réussit seul : le lancer seul.

### Relecture de D-080 (2026-12-26)
- Cinq tests de plus dans `horaires_et_maitres.rs` ; quatre échouaient avant correction (E-107 à
  E-110). Synchronisation : `horaires_partages_et_maitre_arrivent_au_cloud` (réussi d'emblée).
- Vitesse, requêtes jouées seules sur une copie de `pigment_grosse_ecole` (60 classes, 2 160
  séances) : passage à d'autres horaires 0,46 s, analyse des séances hors horaires 0,03 s.

### Phase 10, B22 (2026-12-27, D-081) — montrer, écouter, publier
- `publication_edt.rs` (4 tests) : la semaine montrée, l'avis donné et répondu ; chaque
  empêchement dit par l'écran comme le service le refuse ; changements du jour retirés à la
  publication (E-111) ; un avis donné pendant qu'on publie.
- Parcours étape 24 : l'enseignant prévenu ouvre la semaine proposée et écrit ; la direction
  répond, change le nom, publie. Deuxième pause ajoutée puis retirée.
- Contre-épreuves constatées (restaurées, `cmp`) : semaine vide acceptée, changements non
  retirés, brouillon visible des enseignants → un test échoue chaque fois ; l'écran n'envoie plus
  l'avis → le parcours échoue.
- Ensemble : 489 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B23 (2026-12-27, D-082) — indisponibilités
- `indisponibilites_ecran.rs` (5 tests) : l'enseignant déclare, la direction est prévenue et règle ;
  période finie, jour déjà noté, double envoi, chacun les siennes, refus.
- Parcours étape 25 : notée par l'enseignant, carte de la direction, jour à régler ouvert, retirée.
- Contre-épreuves constatées (restaurées, `cmp`) : dates non calées, sans verrou, l'enseignant voit
  tout (après correction du test, E-115), cours réglé encore compté, « À décider » sans les
  indisponibles → un test échoue chaque fois ; « Régler ce jour » sans la date → le parcours échoue.
- Vitesse, requête `cours_genes` jouée seule sur `pigment_grosse_ecole` avec 2 160 séances
  fabriquées et 120 indisponibilités (576 cours gênés à la fois) : 0,7 s.
- Ensemble : 494 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B24 (2026-12-27, D-083) — absences des enseignants
- `absences_enseignants_ecran.rs` (7 tests) : plusieurs jours et leurs cours, motif examiné et
  retard, chacun les siennes et les refus, revenu plus tôt, jour férié au milieu, remplaçant absent
  à son tour, deux envois à la fois.
- Parcours étape 26 : retard et absence de deux jours signalés, cours à régler ouverts à la bonne
  date, motif justifié, retard retiré ; l'enseignant lit les siennes.
- Contre-épreuves constatées (restaurées) : jour férié noté, sans verrou, motif décidé écrasé,
  version non vérifiée au retrait, l'enseignant voit tout, cours remplacé encore à décider,
  remplaçant absent ignoré, carte d'un autre jour → un test échoue chaque fois ; « Régler les
  cours » sans la date → le parcours échoue. Les deux casses sur le remplaçant et la carte
  n'étaient pas vues d'abord : tests renforcés. Retirer `x.cycle_id IS NULL` ne change rien :
  `jour_sans_cours_couvre` applique déjà la règle.
- Vitesse, requêtes jouées seules sur `pigment_grosse_ecole` (2 160 séances fabriquées, 60
  enseignants tous absents cinq jours) : à décider 636 ms → 7 ms ; cours de 600 absences
  3,3 s → 62 ms (E-119).
- Ensemble : 501 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé
  avec les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B25 (2026-12-27, D-084) — dispenses
- `dispenses_ecran.rs` (4 tests) : accorder puis revoir les notes, une seule à la fois (double envoi
  répété) et dans l'année, à cheval sur un changement de classe, droits, filtres, retrait, période
  clôturée. `appareils.rs` : la dispense d'un élève arrivé dans la classe va au téléphone.
- Parcours étape 27 : élève noté « absent » dispensé, note passée en « dispensé », retrait refusé,
  dates changées pendant que la liste se relit lentement.
- Contre-épreuves constatées (restaurées) : note chiffrée proposée, période clôturée proposée,
  version ignorée, dispense non rattachée à son début, dates d'une seule inscription, au-delà de
  l'année, sans verrou, chevauchement à la modification, dispense ou ancienne inscription non
  envoyée au téléphone → un test échoue chaque fois ; justificatif présumé, panneau refermé par la
  réponse → le parcours échoue à l'étape voulue. Deux n'étaient pas vues d'abord : le verrou (test
  répété, E-123) et le téléphone (l'élève sans note gardait la même inscription : note ajoutée).
- Vitesse, requêtes jouées seules sur `pigment_grosse_ecole` (300 dispenses d'une année fabriquées) :
  notes à revoir 13 ms, notes appuyées 64 ms.
- Ensemble : 506 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul. Le parcours a échoué une fois avec les autres
  (E-124), puis réussi seul après correction.

### Phase 10, B26 (2026-12-27, D-085) — moyennes de la classe
- `moyennes_ecran.rs` (6 tests) : moyennes calculées à la main, ce qui manque (évaluation à venir
  exclue), ex æquo, filtres ; l'enseignant et ses classes, le titulaire, « Saisir » sa matière
  seulement ; clôturée = bulletins même si un coefficient change, puis rouverte ; élèves du futur
  bulletin ; conduite ; note oubliée dans l'ancienne classe (E-125). `evaluation.rs` : l'enseignant
  lit sa classe, pas une autre.
- Parcours étape 28 : 14,50 et 1re, dispensé sans moyenne, détail, classe vide, « Saisir » ouvre le
  cours, retour à la même classe.
- Contre-épreuves constatées (restaurées), un test échoue chaque fois : classes des autres ouvertes
  (écran et service), titulaire oublié, clôturée recalculée, évaluation à venir réclamée, élèves
  d'aujourd'hui au lieu de la fin, ex æquo muet, « Saisir » le cours d'un collègue, conduite du
  bulletin oubliée, ancienne classe oubliée (deux façons), « Saisir » sans cours (parcours). Une
  n'était pas vue d'abord : la note de l'ancienne classe réclamée à la nouvelle (test complété).
- Vitesse (`mesurer.sh`, classe de 50, trimestre clôturé) : écran entier 29 ms. Trimestre ouvert :
  seule la requête des notes attendues est mesurée, 13 ms.
- Ensemble : 512 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B27 (2026-12-27, D-086) — clôturer la période
- `cloture_ecran.rs` (4 tests) : ce qui manque, clôture refusée si d'autres notes manquent depuis,
  période pas commencée, clôture en avance, élève parti ou passé dans une autre classe (E-127),
  rouvrir et terminer (bulletin de l'autre classe compris), carte d'« Aujourd'hui », droits.
  `bulletins.rs` : le parti n'est plus réclamé.
- Parcours étape 29 : confirmer, clôturer, moyennes définitives, rouvrir avec motif, rappel sur
  « Aujourd'hui », terminer.
- Contre-épreuves constatées (restaurées), un test échoue chaque fois : tout accepter, période pas
  commencée, parti réclamé, changement de classe oublié, fin de période non dite, « Rouvrir » offert
  au censeur, élève sans bulletin muet, carte comptant les réouvertures terminées.
- Vitesse (`mesurer.sh`, 60 classes, trimestre clôturé) : écran 60 ms. Clôture elle-même : non
  remesurée ici (D-054).
- Coquille Tauri (délais, E-126) : compilée, clippy sans avertissement ; le délai lui-même n'est
  pas essayé avec un serveur lent.
- Ensemble : 516 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B28 (2026-12-28, D-087) — les bulletins
- `bulletins_ecran.rs` (7 tests) : avant, pendant et après la clôture ; réglages du rang et des
  absences ; droits et tout ou rien ; phrases de la mention ; distinctions ; remise bloquée,
  dérogation.
- Parcours étape 30 : apprécier, distinguer, élève suivant, phrases, impression. Le PDF a une page
  par élève, y compris avec quatorze matières toutes appréciées (lignes ajoutées par l'essai).
  Pas essayé : une vraie imprimante, ni l'impression dans la fenêtre Tauri.
- Contre-épreuves constatées (restaurées), un test échoue chaque fois : 16, dont droits, rang et
  absences imprimés malgré le réglage, dette montrée à l'enseignant, texte écrit remplacé, filtre
  d'impression oublié, bulletin annulé. « Retirer sans droit » n'était pas vue d'abord : test
  complété, puis vue.
- Vitesse (`mesurer.sh`, classe de 50) : écran 78 ms, feuilles à imprimer 20 ms ; sans règle qui
  bloque la remise.
- Ensemble : 523 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B29 (2026-12-28, D-088) — décisions de fin d'année
- `fin_annee_ecran.rs` (8 tests) : avant la dernière clôture et classe rouverte ; confirmer ce que
  l'on a vu, double envoi, changer d'avis, saut de classe, date ramenée dans l'année ; classe
  suivante et élève sans classe ; après une réouverture ; tout près, série, sans moyenne ;
  maternelle ; année clôturée et année suivante ; droits et recherche.
- Parcours étape 31 : refus avant la clôture, un redoublement avec avis, l'élève suivant ouvert,
  trois propositions confirmées. La clôture du 2e trimestre y est datée du 1er avril 2027.
- Contre-épreuves constatées (restaurées) : 16 sur le moteur, 1 sur l'écran (élève suivant). Deux
  n'étaient pas vues d'abord (droit de lecture sans classe, observation gardée à la mise à jour) :
  tests complétés, puis vues.
- École de 3 000 élèves (copie de la base de mesure, vrai navigateur) : écran affiché en 148 ms,
  50 décisions confirmées en 223 ms.
- Ensemble : 531 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B30 (2026-12-28, D-089) — réinscriptions
- `reinscrire_ecran.rs` (8 tests) : sans année suivante ; cocher, vérifier, réinscrire, décision
  changée entre-temps, filtres et matricule ; quittent l'école, série à choisir ; dette, dérogation ;
  annuler (payée, commencée, refaite) ; deux postes en même temps (réinscrire deux fois, payer et
  annuler) ; après la rentrée, partie puis revenue ; la caisse entre deux inscriptions.
  `impayes.rs` : payer et arrêter la caisse entre deux années, refus de la base compris.
- Parcours étape 32 : pas d'année suivante, puis ouverte (par une route : l'écran des années n'existe
  pas encore), un redoublant réinscrit, 50 000 GNF payés avant la rentrée, annulation refusée. C'est
  une capture de ce parcours qui a montré E-131.
- Contre-épreuves constatées (restaurées) : 18. Une n'était pas vue d'abord (un parti compté comme
  réinscrit dans l'ancienne lecture) : test complété, puis vue.
- École de 3 000 élèves (copie de la base de mesure, décisions ajoutées, 249 élèves bloqués par une
  dette, vrai navigateur) : écran 823 ms, aperçu 848 ms, 45 élèves réinscrits en 1,3 s.
- Ensemble : 541 tests, 0 échec. Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec
  les autres (déjà noté en D-080) et réussit seul.

### Phase 10, B31 (2026-12-28, D-090) — années scolaires
- `annees_ecran.rs` (13 tests) : école neuve ; la suivante pendant l'année ; année jamais démarrée ;
  corriger un calendrier, changer de découpage ; clôturer avec obstacles ; annuler une ouverture ; dates et
  règles ; droits ; cycle ajouté. En même temps : évaluation et correction des dates, deux calendriers,
  annulation et création d'une classe. `domaine::annee` : dates, partage, périodes manquantes.
- Parcours étapes 32 et 33 : la suivante ouverte par l'écran (faute de frappe refusée), calendrier posé, pas
  démarrée avant l'ancienne ; appel et jours réglés, 2026-2027 démarrée puis clôturée, 2027-2028 démarrée.
- Contre-épreuves constatées (copie du projet) : 23. Une n'était pas vue d'abord (saut d'année) : la
  liste nationale s'arrêtait à 2027-2028 (E-136) ; corrigée, puis vue.
- École de 3 000 élèves (copie de la base de mesure, vrai navigateur) : écran 62 ms, ouverture 125 ms.
- Ensemble : 557 tests. Au dernier passage complet, 556 réussis et 1 échec, un compte d'années figé à 3
  dans `referentiels.rs` ; corrigé, puis `referentiels`, `annee` et `annees_ecran` relancés, sans échec.
  Essais Windows et bureau réussis ; l'essai Linux échoue lancé avec les autres (D-080) et réussit seul.

### Phase 10, B32 (2026-12-28, D-091) — classes et programme
- `classes_ecran.rs` (19 tests) : écran, plusieurs classes ou aucune, cycle sans périodes, modifier et retirer,
  reprendre celles d'avant, feuille du programme, partir d'un autre niveau, lignes de série dans les deux sens,
  réparation par la migration, droits, année close, école neuve. En même temps : retrait et attribution, ligne de
  série et attribution, ligne de série et classe confiée, deux feuilles.
- Parcours étape 33 : classes reprises, deux ouvertes, nom en double refusé, une retirée, programme rempli sans
  perdre la saisie, bouton vers « Enseignants ».
- Contre-épreuves constatées (copies du projet) : 18. Deux n'étaient pas vues d'abord : la garde contre une ligne
  de série posée au même instant (elle sert à `confier_classe`, pas essayé) et le niveau montré d'abord ; essais
  complétés, puis vues.
- École de 3 000 élèves, 60 classes (copie de la base de mesure, vrai navigateur) : écran 142 ms, programme
  124 ms, enregistrement 118 ms.
- Ensemble : 576 tests. Au passage complet, 575 réussis et 1 échec : un essai retirait à la main une matière
  enseignée, ce que la base refuse désormais ; adapté, puis `horaires_et_maitres` et `classes_ecran` relancés,
  sans échec. Essais Windows et bureau réussis. L'essai Linux lancé avec les autres est resté bloqué (droit
  partagé par tout PostgreSQL, D-080) : arrêté, puis réussi seul.

### Phase 10, B33 (2026-12-28, D-092) — jours sans cours
- `jours_ecran.rs` (12 tests) : groupes et jours de classe en moins ; fêtes proposées sans doublon, ni passées,
  ni un jour de repos ; l'année d'avant comme modèle ; plusieurs ou aucune ; la plus précise explique le jour ;
  matin et après-midi fermés ; après coup, puis retirer sous une autre ; évaluation et cours déplacé signalés ;
  cycle, moment, versions ; droits et année close. En même temps : la même fête par deux postes, un appel en cours
  d'écriture. `domaine::jours` (5 tests) : Pâques, dates en lettres, repos, fêtes.
- Parcours étape 34 : fêtes proposées ajoutées, vacances déclarées, doublon refusé, un jour corrigé puis retiré.
- Contre-épreuves constatées (copies du projet) : 15. Une n'était pas vue d'abord (année non réservée) : deux
  déclarations lancées ensemble ne se croisaient pas toujours ; essai ajouté avec un appel laissé ouvert, puis vue.
- École de 3 000 élèves (copie de la base de mesure, vrai navigateur) : écran 155 ms ; toute l'année déclarée
  (8 130 absences comptées) 132 ms ; retrait 163 ms.
- Ensemble : 593 tests, 0 échec. Essais Windows, bureau et Linux réussis (Linux lancé seul, après les autres, D-080).

### Phase 10, B34 (2026-12-28, D-093) — l'école
- `ecole_ecran.rs` (10 tests) : nom, statut, lieu, droits et versions ; cycles ajoutés, retirés, gardés avec leurs
  élèves ; un cycle retiré ne revient pas à l'ouverture de l'année ; plusieurs salles ou aucune, noms libres dans
  l'ordre naturel ; salle et classes, salle et emploi du temps (version finie, copie, changement à venir) ; deux
  classes en même temps. En même temps : retrait contre classe et contre programme (le calendrier et
  l'inscription passent par le même déclencheur, non essayés en concurrence).
- Parcours étape 35 : lieu choisi, quatre salles d'un coup, nom corrigé et relu dans le menu.
- Contre-épreuves (copies du projet) : 22. Une n'était pas vue d'abord (changement à venir oublié par la base) :
  l'essai ne regardait que l'écran ; il demande maintenant aussi le retrait, puis vue.
- École de 3 000 élèves (copie de la base de mesure, vrai navigateur) : écran 124 ms ; 20 salles ajoutées 145 ms.
  Vu là : deux alertes par salle, mal alignées ; réunies en une ligne.
- Ensemble : 605 tests, 0 échec. Essais Windows, bureau et Linux réussis (Linux lancé seul, après les autres, D-080).

### Phase 10, B35 (2026-12-28, D-094) — le personnel
- `personnel_ecran.rs` (10 tests) : une ligne par personne et ce que chacun voit ; ajouts, homonyme et numéro connu
  signalés ; rôles, code, correction, départ et retour ; un enseignant parti ne compte plus (E-140). En même temps :
  la même personne ajoutée par deux postes, avec et sans compte.
- Parcours étape 36 : ajouts, code remis et utilisé à la première connexion, rôles changés, départ et retour.
- Contre-épreuves (copies du projet) : 30, dont 28 vues. « Identifiant pris » ne peut pas l'être : la base refuse
  déjà avec le même code. « Verrou de l'ajout » ne l'était pas : essai ajouté sans compte, rejoué avec B36 : vue.
- École de 3 000 élèves, 67 personnes (copie de la base de mesure, vrai navigateur) : écran 143 ms ; page 120 ms.
- Ensemble : 616 tests, 0 échec. Essais Windows, bureau et Linux réussis (Linux lancé seul, après les autres, D-080).

### Phase 10, B36 (2026-12-28, D-095) — les droits particuliers
- `droits_ecran.rs` (6 tests) : une carte par rôle ; régler, rendre à l'habitude ; garde-fous ; créer, renommer et
  retirer une fonction ; deux postes à la fois (un seul réglage passe, l'autre est averti).
- Parcours étape 37 : rôle réglé et rendu à l'habitude, fonction créée, renommée, retirée ; un sujet déplié le reste
  quand on coche (E-144).
- Contre-épreuves (copies du projet, témoin sans mutation réussi dans chacune, E-143) : 18, toutes vues.
- École de 3 000 élèves (copie de la base de mesure, vrai navigateur) : écran 92 ms ; fiche 62 ms ; enregistrer 110 ms.
- Ensemble : 625 tests, 0 échec. Essais Windows, bureau et Linux réussis (Linux lancé seul, après les autres, D-080).
- Question du porteur du projet : où agissent les cases des parents ? Essai ajouté (`synchro/tests/portail.rs`, vrai
  cloud local) : décochée à l'école, la lecture reste ouverte au cloud jusqu'à la synchronisation, puis est refusée ;
  les autres restent ; recochée, elle revient. Ajouté après l'ensemble ci-dessus ; ce fichier rejoué : 12 réussis.

### Phase 10, B37 (2026-12-28, D-096) — la synchronisation
- `synchro/tests/passe.rs` (6 tests, vrai cloud local) : relier (clé inconnue, d'une autre école, adresse d'un autre
  site : rien n'est gardé), échanger, clé révoquée puis remplacée ; coupure puis reprise par la boucle seule ; un seul
  échange à la fois, et le verrou tombe si la tâche est coupée ; droits ; trois jours sans envoi ; lignes refusées.
- `synchro/tests/bureau.rs` : une clé refusée ne déconnecte personne (E-146, trouvée par le parcours).
- Parcours étape 38, avec un vrai `serveur-cloud` : clé refusée, école reliée, tout envoyé, cloud arrêté.
- Essais Windows et Linux : relié à un cloud absent, le serveur essaie de lui-même et le note.
- Contre-épreuves : 14. Treize vues d'emblée ; « relier sans droit » ne l'était pas (le droit est vérifié deux fois) :
  essai renforcé, vue ensuite.
- École de 3 000 élèves (copie, cloud local, machine chargée) : premier envoi complet 124 s (114 890 fiches), écran
  25 ms à la fin ; un échange sans rien à envoyer 135 ms environ.
- Ensemble : 635 tests ; 2 échecs, le compte des droits par défaut (158 devenu 160, E-145), mis à jour ; ce fichier
  rejoué seul : 5 réussis. Clippy, format, essais Windows, bureau et Linux réussis.

### Phase 10, B38 (2026-12-28, D-097) — postes et téléphones
- `synchro/tests/postes.rs` (7 tests) : du code court à la personne connectée, code servi, remplacé ou expiré ;
  numéros qui se suivent, trois inscriptions à la fois ; un code échangé deux fois au même moment ; retirer, renommer,
  ne pas se couper soi-même ; heure à régler ; droits, et rien d'écrit après un refus ; notes à trancher, relues si
  elles ont changé. Quatre tests dans le module (note dite, écart d'heure, adresse, dessin).
- Parcours étape 27 bis : un poste relié pour de vrai dans un second navigateur ; un téléphone joué par l'essai (son
  application n'existe pas encore) : relié, notes en conflit, saisie refusée, puis retiré (403).
- Contre-épreuves : 14. Onze vues d'emblée, trois non (E-148) ; essais renforcés, vues ensuite.
- École de 3 000 élèves, par la route : écran 10 ms (270 ms avant E-147), inscrire 20 ms, relier 5 ms.
  « Clôturer la période » 166 → 58 ms, « Bulletins » 78 → 25 ms, « Moyennes » 87 → 18 ms ; les autres lectures
  changent peu, parfois un peu plus lentes d'une mesure à l'autre, toutes loin de leur seuil.
- Ensemble, sur le code final : 646 tests, 0 échec ; clippy, format, essais Windows, Linux et bureau réussis.
- `bureau/src-tauri` : clippy et tests réussis sous Linux. L'image à scanner, relue sur la capture par un décodeur,
  donne bien l'adresse et le code ; pas encore essayée avec un vrai téléphone.

### Phase 10, B39 (2026-12-28, D-098) — frais et tarifs
- `coeur/tests/frais_tarifs_ecran.rs` (7 tests) : déclarer, chiffrer pour plusieurs niveaux, retirer et remettre ;
  les dates font le montant, des parts égales le restent ; inscription ou réinscription ; première année ;
  réductions, modes et règles ; droits et année close, sans rien d'écrit ; deux postes à la fois.
- Parcours étape 27 ter : transport chiffré pour CM1 et CM2 en trois dates, une somme fausse refusée, une réduction,
  un mode, une règle posée puis retirée.
- Contre-épreuves : 14. Douze vues d'emblée ; le verrou des noms, non (E-151), vu une fois l'essai renforcé ; le
  contrôle d'année close d'une règle ne se voit pas, la base refusant aussi (`outil_proteger_annee`).
- École de 3 000 élèves, par la route, serveur non optimisé : écran 50 à 70 ms (130 ms s'il manque des frais),
  poser un montant 130 à 230 ms ; ajouter un frais manquant à 3 000 élèves, 9,3 s, une seule fois.
- Ensemble, sur le code final : 654 tests, 0 échec ; clippy, format, essais Windows, Linux et bureau réussis.

### Phase 10, B40 (2026-12-28, D-099) — règles de conduite
- `coeur/tests/regles_conduite_ecran.rs` (6 tests) : liste proposée puis la sienne ; sanctions et ce que voit la
  famille (portail, bulletin) ; alertes ; note de conduite et reprise l'année suivante ; sans année, sans droit, année
  close ; deux postes à la fois. Un test dans `vues/incidents.rs` (une ligne par élève, puis la suite).
- `synchro/tests/synchro.rs` : la sanction d'une école pas encore mise à jour reçoit sa visibilité au cloud.
- Parcours étape 27 quater : faute, sanction, trois alertes, un élève à deux seuils sur une seule ligne, note comptée.
- Contre-épreuves : 15. Treize vues d'emblée ; le bulletin, non (E-157), vu une fois l'essai renforcé ; le contrôle
  d'année close d'une alerte ne se voit pas, la base refusant aussi.
- École de 3 000 élèves, par la route, serveur non optimisé, machine chargée, 6 000 incidents ajoutés : alertes 70 à
  120 ms (plus de 60 s avant E-155), les autres cartes 15 à 40 ms, « Sanctions » 180 ms, « Incidents » 0,7 à 1,1 s
  quand les 6 000 sont à traiter.
- Ensemble : 662 tests, 0 échec ; format, essais Windows, Linux et bureau réussis. Clippy : une remarque de style
  corrigée après coup, sans effet sur le comportement ; clippy et les essais de discipline rejoués.

### Phase 10, B41 (2026-12-29, D-100) — messages automatiques
- `coeur/tests/messages_automatiques.rs` (6 tests) : l'essentiel d'un geste ; texte, canaux, aperçu et refus ; les douze
  textes proposés tiennent chacun en un SMS ; textes prêts ; reprise à la rentrée ; deux postes ; droits et année close.
- `notifications.rs` : seuil d'absences une fois par période, résumé des échéances qui attend son heure ; `envois.rs` : le
  SMS dit ce que l'école a écrit.
- Parcours étape 27 quinquies : quatre messages allumés, SMS nommé, heures calmes, SMS trop long puis texte court, champ
  impossible, texte prêt retiré puis remis.
- Contre-épreuves : 15. Treize vues d'emblée. L'année close ne se voit pas : la base refuse aussi. Le droit de l'écran ne
  se voyait pas (les lectures dessous refusent aussi) : essai renforcé avec quelqu'un qui consulte sans régler.
- École de 3 000 élèves, par la route, serveur non optimisé, machine chargée : chaque carte 13 à 28 ms ; quatre messages
  allumés d'un coup 147 ms ; relève du seuil sur 8 130 absences 0,12 s ; 1 485 absences annoncées d'un coup : 1 047
  messages écrits en moins de 8,2 s, liaison au cloud comprise.
- Ensemble : 675 tests, 0 échec ; format, clippy, essais Windows, Linux et bureau réussis. Le premier passage s'est arrêté,
  disque plein (E-163) ; tests et essai Linux rejoués en entier.

### Phase 10, B42 (2026-12-29, D-101) — suivi des envois
- `coeur/tests/suivi_envois.rs` (8 tests) : états de chaque destinataire, raisons en français, crédit par canal,
  recherche, filtres et pages, annuler selon les droits, canal éteint, message périmé, année close.
- Parcours étape 27 sexies, avec des **envois simulés** : aucun fournisseur de SMS n'est encore branché.
- Contre-épreuves : 12. Onze vues d'emblée ; « annuler proposé à tous », non, vu une fois l'essai renforcé.
- École de 3 000 élèves (21 005 messages, 36 000 envois), par la route, serveur non optimisé, machine chargée :
  30 jours 0,40 à 0,43 s, année 0,37 à 0,43 s, recherche 0,31 à 0,41 s, dernière page 0,46 s, détail 70 ms,
  « Aujourd'hui » 0,35 à 0,44 s.
- Ensemble : 683 tests, 0 échec ; format, clippy, essais Windows et Linux réussis. Le parcours du bureau, lui, a échoué
  sur « Jours sans cours » (E-167). Rejoué avec une lecture ralentie exprès : il échoue sans la correction, réussit avec.
  Seuls des écrans et le parcours ont changé ensuite ; le reste n'a pas été rejoué.

### Phase 10, B43 (2026-12-29, D-102) — demandes des parents
- `coeur/tests/demandes_parents.rs` (7 tests) : de la demande à la réponse, délai compté à l'envoi, déjà justifiée ou appel
  corrigé, numéro et WhatsApp, sanction contestée, filtres et deux années ouvertes, délai direct inchangé.
  `notifications.rs` : une longue réponse ne coûte qu'un SMS.
- Parcours étape 27 septies, avec des **demandes simulées** écrites dans la base de l'école : aucun portail de parents
  n'existe encore. Le recours y est affiché, pas tranché ; il l'est dans les tests du moteur.
- Contre-épreuves : 19, toutes vues. Une seule ne l'était pas d'abord (message classé sans un mot) : essai renforcé.
- École de 3 000 élèves, 6 000 demandes, 8 130 absences, par la route, serveur non optimisé : écran 0,07 à 0,09 s (5 à 7 s
  avant E-173), « Absences à suivre » 0,59 à 0,62 s, « Aujourd'hui » 0,39 à 0,47 s.
- Ensemble : 691 tests, 0 échec ; format, clippy, parcours du bureau, essais Windows et Linux réussis.

### Phase 10, B44 (2026-12-29, D-103) — ma boîte
- `coeur/tests/ma_boite.rs` (5 tests) : chacun lit le sien, message retiré, recherche, filtres et pages, année clôturée (boîte,
  « Aujourd'hui », portail), fiche d'enseignant reliée après coup, deux ouvertures au même instant.
- Parcours étape 27 octies : la direction écrit, l'enseignant se connecte, lit, un message retiré quitte sa boîte. Le parcours
  vérifie désormais à chaque capture que la page ne déborde pas à droite (E-177).
- Contre-épreuves : 14, toutes vues. Une seule ne l'était pas d'abord (deux ouvertures au même instant) : essai ajouté.
- École de 3 000 élèves, 1 000 messages reçus par la même personne, 127 000 destinataires, par la route, serveur non
  optimisé : écran 17 à 27 ms, recherche 67 à 98 ms, ouvrir 25 ms, « Aujourd'hui » 0,52 à 0,63 s. Le compteur
  d'« Aujourd'hui » seul : 4 ms, contre 38 ms avec l'ancienne lecture.
- Ensemble : 696 tests, 0 échec ; format, clippy, parcours du bureau, essais Windows et Linux réussis.

### Phase 10, thème (2026-12-29, D-104) — tous les écrans
- Parcours du bureau, à chaque capture : contraste de chaque texte, en clair et en sombre ; page et boîtes qui débordent, à
  1 280 et à 1 024 pixels. Étape 3 : le poste suit l'ordinateur, le choix reste après une relance, on imprime toujours en
  clair, la déconnexion est dans le profil.
- Contre-épreuves : 4, toutes vues (choix non gardé, impression en sombre, voile du profil, ordinateur non suivi).
- Les contrôles ont trouvé : 6 textes trop pâles (frais annulé, cours annulé), 12 boîtes trop pleines à 1 024 pixels et une à
  1 280 (E-180). Les captures, regardées une à une, ont trouvé le voile gris du profil et « Fille » abîmé (E-179).

- Ensemble : 696 tests, 0 échec (le moteur n'a pas changé) ; format, clippy, coquille Tauri, parcours du bureau, essais Windows
  et Linux réussis.

### Phase 10, composants du thème (2026-12-29, D-104, points 12 à 15)
- Moteur, `vues/jauge.rs` : places d'une classe sans salle, avec salle, pleine, dépassée (signalée, jamais refusée) ; part
  payée d'un frais (rien, en partie, tout) ; moyenne d'une matière. Tests étendus : `classes_ecran.rs`, `repartir.rs`,
  `frais_eleve.rs`, `moyennes_ecran.rs`.
- Parcours : la fenêtre (premier champ, nom lu, clic à côté sans effet, Échap, retour au bouton d'origine) ; croix et boutons
  visibles dans une longue fiche ; un refus visible dans une petite fenêtre ; « c'est fait » visible en bas de page (appel,
  notes, impayés, avis) et fermé d'une croix ; la main ramenée à la note refusée ; mot de passe relu ; barres ; couleur de Mathématiques.
- Contre-épreuves : 3, toutes vues (message qui ne suit pas la page, clic à côté qui ferme, croix qui part en défilant).
- Couleurs des matières mesurées avec un simulateur de daltonisme, en clair et en sombre : cinq teintes et un gris passent,
  huit ou treize non.
- Les contrôles ont trouvé : boutons d'une fenêtre trop larges de 5 pixels à 1 024, phrase d'aide trop pâle en sombre. Les
  captures, regardées une à une, ont trouvé le reste (E-181 à E-184).
- Ensemble : 698 tests, 0 échec ; format, clippy, parcours du bureau (clair, sombre, 1 024 pixels), essais Windows et Linux
  réussis. La coquille Tauri n'a pas changé.

### Phase 10, B45 (2026-12-29, D-105) — examens blancs
- `coeur/tests/examens_blancs_ecran.rs` (11 tests) : la note suit l'élève qui change de classe ; un départ ne refait pas le
  classement ; le correcteur trouve, ouvre et remplit sa feuille, l'enseignant de la classe la lit ; un lancement défait, puis
  relancé ; défaire pendant qu'un autre note ; session et épreuves modifiées, épreuves qui suivent les dates ; l'écran du début
  à la fin ; droits ; la famille attend la publication ; publié, l'examen ne réclame plus rien.
- Parcours étape 27 nonies : créer avec toutes les épreuves, donner l'enseignant qui manque depuis l'écran, deux épreuves à la
  même heure puis corrigées, repousser l'examen, lancer, revenir, relancer ; le correcteur se connecte et note ; la direction
  complète, publie malgré une note qui manque, cherche, imprime (60 élèves sur deux pages), voit la feuille fermée.
- Contre-épreuves : 13, dont 12 vues : chaîne des inscriptions, lancement défait malgré une note, version, lecture par le
  correcteur, feuille d'une classe sans élève, feuille d'un examen publié, mêmes candidats quand on refait, portail, et les
  notes réclamées après la publication (« Aujourd'hui », moyennes, clôture, bulletins). Pas vue : le verrou des feuilles
  pendant qu'on défait un lancement ; sans lui, deux gestes peuvent s'attendre l'un l'autre, PostgreSQL en arrête un, et le
  service le rejoue. Le résultat reste juste ; le verrou évite seulement l'attente.
- Le parcours a trouvé les notes réclamées à tort par « Moyennes de la classe » ; les captures, regardées une à une, le reste
  d'E-195.
- L'étape 33 du parcours a changé : l'examen ayant donné un enseignant à chaque matière, une classe est ouverte puis retirée
  pour essayer « Dire qui enseigne ».
- École de 3 000 élèves, un examen de 500 élèves en 10 classes et 8 matières, 4 000 notes, par la route, serveur non optimisé :
  chaque lecture 15 à 33 ms, créer 60 ms, lancer 80 feuilles 0,1 s, publier 0,25 s. « Aujourd'hui » : 0,47 s, inchangé.
  Vu en passant, sans lien avec cet écran : à une date de février, où beaucoup d'élèves sont en retard de paiement,
  « Aujourd'hui » prend 2 s, les impayés se calculant élève par élève.
- Ensemble : 709 tests ; un essai mal écrit (il prenait une autre matière) a échoué dans la passe complète, puis réussi une
  fois corrigé, sans autre changement. Format, clippy, parcours du bureau (clair, sombre, 1 024 pixels), essais Windows et Linux
  réussis. La coquille Tauri n'a pas changé.

### Phase 10, B46 (2026-12-29, D-106) — résultats des examens nationaux
- `coeur/tests/examens_nationaux_ecran.rs` (8 tests) : cocher la liste officielle, l'année close, et le retour de chaque geste ;
  droits (recopier, décider, aucun) ; relevé reçu avant la décision ; série après le BEPC, pour tous ou plus tard ; deux
  personnes recopient la même liste ; relevé recopié, corrigé, lignes sans note ; déjà réinscrit ; admis par l'école seule.
- Parcours étape 32 bis : la carte d'« Aujourd'hui », deux admis cochés, un relevé refusé (note trop haute) puis enregistré, un
  non admis remis en attente puis redoublant, la liste imprimée, la fiche de l'élève. Le navigateur envoie la date du
  25 juillet 2027, l'examen tombant après la fin de l'année d'essai.
- Contre-épreuves : 16, toutes vues. Deux ne l'étaient pas d'abord (un élève déjà sur la liste déclaré non admis ; l'année où
  l'on attend qui s'ouvre d'elle-même) : deux essais ajoutés, puis vues.
- École de 3 000 élèves, 500 en CM2, par la route, serveur non optimisé : lectures 24 à 61 ms ; 375 admis d'un coup 0,7 s ;
  125 non admis 0,2 s. « Aujourd'hui » en juillet : 3 à 3,8 s, dont presque tout pour les impayés calculés élève par élève (les
  3 000 élèves y sont en retard) ; le comptage des examens prend 1 ms. En décembre : 0,3 à 0,4 s.
- Ensemble : 717 tests, 0 échec ; format, clippy, parcours du bureau (clair, sombre, 1 024 pixels), essais Windows et Linux
  réussis. Une couleur au survol (E-202), changée après, a été revue sur le parcours court. La coquille Tauri n'a pas changé.

### Phase 10, B47 (2026-12-30, D-107) — préparer l'année
- `coeur/tests/rentree_ecran.rs` (6 tests, à la place de celui d'`accueil.rs`) : l'ordre et ce qui se coche seul ; une école
  neuve, où tout attend l'ouverture ; l'année suivante préparée pendant que l'autre court, décisions, examen attendu, clôture,
  démarrage avant la rentrée ; la carte qui tombe à zéro puis revient ; les droits ; deux années en préparation.
- `synchro/tests/bureau.rs` : pour le censeur, le comptable et le secrétaire, toute étape ouvrable est dans leur menu.
- Parcours étapes 4, 38 bis et 39 : la carte ouvre l'écran, « Continuer », les rubriques, le retour ; en juillet (date envoyée
  par le navigateur), clôturer 2026-2027 puis démarrer 2027-2028 depuis l'assistant.
- Contre-épreuves : 19, une seule compilation, toutes vues. Lancées ensemble, elles se gênaient (E-209) : refaites une à une.
- Regardés à l'œil avec des réponses arrangées : « Autre compte », « L'essentiel est fait », « Tout est prêt ».
- École de 3 000 élèves, par la route, serveur non optimisé : l'assistant 7 à 26 ms. « Aujourd'hui » : 0,2 à 0,4 s en décembre,
  2,4 à 2,9 s en juillet (impayés calculés élève par élève, inchangé).
- Ensemble : 722 tests, 0 échec ; format, clippy, parcours du bureau (clair, sombre, 1 024 pixels), essais Windows et Linux
  réussis. Deux passages du parcours avaient échoué avant : un nom de variable pris deux fois, et l'étape 4 qui attendait encore
  « Cet écran arrive bientôt ». La coquille Tauri n'a pas changé.

### Phase 10, B48 (2026-12-30, D-108) — importer une liste
- `coeur/tests/importer_ecran.rs` (14 tests) : une vraie liste lue, corrigée, inscrite ; une feuille par classe ; élèves connus,
  dette, liste sans dates ; laisser, chercher, filtrer ; annuler, sans toucher à l'ancienne fiche ; payer pendant qu'on annule ;
  avant l'année et sans le droit ; refus au dernier moment. `import.rs` (8), `domaine` (`import`, `niveau`).
- `synchro/tests/synchro.rs` : une liste importée puis annulée monte au cloud sans conflit.
- Parcours étape 38 ter : un classeur de trois feuilles corrigé sur place, 9 puis 2 élèves inscrits, relu sans doubler, un aller et
  retour vers un autre écran, tout annulé. Regardés avec des élèves ajoutés à la base : « Est-ce le même élève ? », un nom de
  fichier long, un CSV sans sexe ni date.
- Contre-épreuves : 25, une à une. Quatre n'étaient pas vues d'abord (E-217) : deux essais ajoutés, puis vues.
- École de 3 000 élèves, par la route, serveur non optimisé : 50 élèves lus en 0,08 s, inscrits en 0,7 s, annulés en 0,15 s ;
  3 000 élèves lus en 0,8 s, inscrits en 32 s, annulés en 2,3 s ; 5 001 élèves : refusé.
- Ensemble : 745 tests, un échec dû à la suppression d'une base d'essai (E-218), corrigé, sa suite relancée et réussie ; format,
  clippy, parcours du bureau (clair, sombre, 1 024 pixels), essais Windows et Linux réussis. La coquille Tauri n'a pas changé.

### Phase 10, B49 (2026-12-30, D-109) — départs et exeats
- `coeur/tests/departs_ecran.rs` (12 tests) : un exeat de bout en bout ; un arrêt repris, puis devenu exeat ; un exclu ; ceux qui ne
  viennent plus ; le dernier jour qui fait foi (rien d'après dans le dossier, un départ daté d'avance reste à l'appel) ; reçu ou
  annulé ailleurs ; seulement les vrais départs ; entre deux années ; déjà réinscrit ; les rôles ; deux personnes à la fois ; année close.
- `synchro/tests/appareils.rs` : le motif d'un départ n'arrive pas sur le téléphone d'un enseignant.
- Coquille : `le_fichier_garde_son_nom_et_son_contenu`.
- Parcours étape 38 quater : depuis la fiche de l'élève, l'exeat, le fichier relu, le papier, l'annulation avec son motif, une élève absente
  depuis des jours (appels ajoutés par l'essai, délai ramené à 2 jours puis remis), un arrêt noté puis annulé. Clair, sombre, étroit.
- **La vraie application**, sous Linux, dans un écran virtuel, à la main : connexion, exeat, fenêtre « Enregistrer sous » du système, fichier
  écrit puis relu, emplacement interdit dit en clair. **Pas essayé sur un vrai poste Windows.**
- Contre-épreuves : 28, une à une. 26 vues par un essai, dont une après avoir ajouté l'essai qui manquait (l'année en cours d'abord) ; une
  protection doublée par la base (année close), donc sans effet visible ; une sur le tirage des téléphones, vue.
- École de 3 000 élèves, par la route, serveur non optimisé : l'écran 0,07 à 0,09 s ; avec 300 élèves absents à tous les appels, 0,6 s ;
  chercher, préparer, voir, dossier, papier : 12 à 75 ms. « Aujourd'hui » : 0,5 s avant, 1 s avec ces 300 absents.
- Ensemble : 761 tests, 0 échec ; format, clippy (moteur et coquille), essais Windows et Linux du
  serveur réussis. Le parcours complet du bureau a échoué trois fois avant de réussir (E-226, E-227) ; réussi ensuite, clair, sombre
  et 1 024 pixels, avec les corrections d'écran faites entre-temps (le moteur n'a pas changé depuis les 761 tests).
- Une photo sombre du parcours complet (`202-depart-exeat`) n'a ni croix ni boutons : 1 fenêtre sur 42. Reprise 91 fois sur les
  fenêtres de cet écran, tout y est à chaque fois : raté de la prise de vue, non reproduit, à surveiller sur un vrai poste.

### Phase 10, B50 (2026-12-30, D-110) — recevoir un élève transféré
- `coeur/tests/arrivees_ecran.rs` (16 tests) : un nouvel élève avec son dossier, puis tout retiré et reçu de nouveau ; le dossier qui
  rejoint l'élève déjà là ; qui est proposé ; la même fiche reconnue ; les fichiers refusés ; l'exeat de l'an passé ; l'année à ouvrir ;
  le dossier de fin d'année ; les droits ; ce qui retient l'élève ; le contrôle du cloud ; ce qui ne compte pas ; chercher ; deux
  postes à la fois ; l'élève qui revient ; le bulletin fait avant ou après le dossier. `coeur/tests/transferts.rs` complété.
- `synchro/tests/transferts.rs` : par le code, avec et sans Internet ; dossier différent, repris à l'ancienne école.
- Parcours étape 38 quinquies : fichier, papier, élève déjà là, contact ajouté, dossier retiré. Clair, sombre, étroit. L'écran d'un écart avec
  l'ancienne école est montré avec un contrôle du cloud posé par l'essai dans la base.
- **La vraie application**, sous Linux, dans un écran virtuel (coquille inchangée) : connexion, écran, fenêtre du système pour choisir un
  fichier, dossier lu, aperçu. Enregistrer n'a été fait que dans le navigateur. **Pas essayé sur un vrai
  poste Windows.** C'est là qu'est apparue la phrase fausse de E-235.
- Contre-épreuves : 61. Dix n'étaient pas vues d'abord : cinq essais visaient mal, cinq protections n'avaient pas d'essai (E-233) ; ajoutés.
- École de 3 000 élèves, par la route, serveur non optimisé, 300 dossiers de 16 notes reçus : l'écran 24 ms, chercher 26 à 31 ms, ouvrir
  15 ms, aperçu 21 à 30 ms, recevoir 67 à 97 ms par élève. « Aujourd'hui » : 0,57 s avant, 0,55 s après.
- Ensemble : 779 tests, 0 échec ; format, clippy (moteur et coquille), essais Windows et Linux du serveur réussis. Le parcours complet du bureau
  s'est arrêté deux fois avant de réussir (E-237, E-238). Après les 779 tests, deux phrases du moteur ont changé (E-235) : la suite de l'écran
  (16) et le parcours complet ont été relancés et réussis, clair, sombre et 1 024 pixels.
- 22 autres écrans ont changé d'une ligne (deux phrases pareilles dans une liste l'arrêtaient, E-231) : le parcours complet les a rejoués.

### Phase 10, B51 (2026-12-30, D-112) — fiches en double
- `coeur/tests/fiches_en_double.rs` (21 tests) : frais une seule fois ; payés des deux côtés ; le bon tarif, la réduction et le matricule
  gardés ; la réinscription à la place de l'inscription ; deux classes la même année ; trimestre clos et année fermée ; changement de
  classe ; sanctions et incidents ; un seul compte ; relevé et dérogation ; à la main ; paire écartée qui revient ; aperçu qui n'écrit rien
  (empreinte de toutes les tables) ; deux dossiers reçus ; autre école ; trois fiches ; homonymes ; réunir, encaisser, noter et écarter
  à la fois. `coeur/tests/doublons_ecran.rs` (4 tests) : la liste et sa carte, les phrases avant et après, « deux enfants », deux fiches choisies.
- `synchro/tests/synchro.rs` : une réunion arrive entière au cloud par lots de 3 ; une fiche inscrite aussi dans une autre école ne s'y
  ferme pas, en un lot ou un par un, et l'école ne la renomme plus (E-244).
- Parcours étape 38 sexies : réunir, payé sur les deux fiches, deux enfants, « Ba » et « Bah » choisies à la main, ancien matricule.
- Contre-épreuves : 52 à l'école et 3 au cloud. Onze n'étaient pas vues d'abord (E-243) ; essais ajoutés, puis toutes vues.
- École de 3 000 élèves, par la route, serveur non optimisé, 300 paires arrangées : première ouverture 105 ms, ensuite 117 à 122 ms, chercher
  115 à 123 ms, comparer 15 à 57 ms, réunir 142 à 210 ms (la liste relue comprise). « Aujourd'hui » : 0,38 à 0,40 s avant, 0,36 à 0,37 s avec les 300 paires.
- Ensemble : 808 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur réussis. Le parcours complet du bureau a échoué
  deux fois avant de réussir (E-246, E-247 : le parcours, pas l'application) ; réussi ensuite, en clair, en sombre et à 1 024 pixels.

### Phase 10, B52 (2026-12-31, D-113) — comptes des parents
- `coeur/tests/comptes_parents_ecran.rs` (6 tests) : ouvrir, imprimer, un nouveau code ; détacher et reprendre ; un code refusé puis
  recommencé ou laissé ; le parent qui travaille à l'école ; droits de chaque geste, directement sur les services, avec « rien d'écrit » ;
  deux secrétaires en même temps, deux parents au même téléphone. `domaine` : nom de connexion, à qui l'on remet un code.
- `synchro/tests/portail.rs` (2 de plus) : code remis, activé en ligne, vieille copie renvoyée, nom corrigé trois fois, deux codes de suite ;
  une école voisine ne prend pas la main. `synchro/tests/transferts.rs` (1 de plus) : le compte de l'élève suit sa fiche.
- Parcours étape 38 septies : code refusé, code du téléphone, compte de l'école, code imprimé, enfant caché puis montré, nouveau code,
  détacher, élèves.
- Contre-épreuves : 37. Six n'étaient pas vues d'abord : essais renforcés, puis vues. Une septième (`COMPTE_DEJA_LIE` avant d'écrire) ne
  l'est pas, parce que l'unicité en base donne la même réponse.
- École de 3 000 élèves, par la route, serveur non optimisé : la liste 62 à 66 ms sans compte, 117 à 131 ms avec 1 500 comptes et 300 refus
  arrangés ; chercher 79 à 93 ms ; ouvrir un compte 174 à 202 ms. « Aujourd'hui » : 0,45 à 0,49 s avant, 0,39 à 0,41 s après.
- Ensemble : 820 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur réussis ; parcours complet du bureau réussi en clair,
  en sombre et à 1 024 pixels, après la correction de E-253 et E-254 (il avait échoué deux fois, chaque fois pour un vrai défaut).

### Phase 10, portail web, première tranche (2026-12-31, D-114)
- `coeur/tests/portail_accueil.rs` (6 tests) : les faits d'un enfant, une année que l'école a oublié de démarrer, deux années à la fois, un
  enfant parti, l'élève et ce que l'école permet, une matinée manquée comptée une fois. `comptes_parents_ecran.rs` : l'adresse sur le papier.
- `synchro/tests/portail_http.rs` (5 de plus) : « J'ai un code » puis l'accueil, réponses jamais gardées, codes faux comptés, session de
  passage fermée après 30 minutes, phrases des codes, aucun code promis sans fournisseur. `synchro/tests/site.rs` (2) : les fichiers servis et
  rien d'autre (chemins qui remontent, lien vers un fichier du dehors), dossier vide refusé.
- `scripts/essai-portail.sh` : le cloud installé dans un dossier vide, sans puis avec le portail, configuration gardée ; une petite école
  synchronisée ; parcours dans Chromium à 360 pixels. À chaque capture : rien ne déborde (320, 360 et 1 280 pixels), contraste du texte en clair
  et en sombre, cibles d'au moins 44 pixels, aucune demande hors du cloud. Il lit les codes des SMS dans le journal, à la place du téléphone.
- Contre-épreuves : 22 protections retirées une à une, toutes vues.
- À télécharger à la première visite : 37 Ko serrés (page, style, programme), sans les icônes.
- Ensemble : 834 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur, parcours complet du bureau (clair et sombre) et du portail
  réussis. **Pas essayé** : un vrai téléphone, un vrai fournisseur de SMS, un relais HTTPS, iPhone (Safari).

### Phase 10, portail web, deuxième tranche (2026-12-31, D-115)
- `coeur/tests/portail_dossier.rs` (6 tests) : les notes d'une période et ce qui n'y compte pas, les bulletins (rang et absences cachés comme sur
  le papier, retenu, en correction), les absences jour par jour, les frais et les reçus, la semaine de la classe sans le motif des changements, le
  dossier et les autres années. `discipline.rs`, `examens_blancs.rs` et `examens_nationaux.rs` lisent aussi leur page.
- `synchro/tests/portail_http.rs` : le dossier et chaque page par HTTP, un choix inventé, l'enfant d'une autre famille, sans connexion.
- `scripts/essai-portail.sh` : huit pages et l'année d'avant, le bouton retour qui rend la place dans la page, une semaine à l'autre, le réseau coupé
  sur une page déjà lue, une page refermée par l'école, un poste partagé (rien de la famille d'avant, même avec une réponse en retard). À chaque
  capture : débordements, contraste, taille des cibles, en clair et en sombre, à 320, 360 et 1 280 pixels.
- Contre-épreuves : 26 protections du moteur et 6 de l'écran retirées une à une. Trois n'étaient vues par aucun essai (une tranche payée, la mémoire
  d'un poste partagé, deux fois) ; essais corrigés, toutes vues (E-264, E-265).
- Ensemble : 840 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur, parcours complets du bureau et du portail réussis.
  **Pas essayé** : un vrai téléphone, iPhone (Safari), un vrai fournisseur de SMS, un relais HTTPS.

### Phase 10, portail web, troisième tranche (2026-12-31, D-116)
- `coeur/tests/portail_courrier.rs` (7 tests) : les messages (lus en les ouvrant, retirés, l'élève n'en a pas), les plus anciens, une absence de la
  ligne au formulaire puis à la réponse (deux parents, refusée, refaite, appel corrigé), ce qu'on peut demander, mes demandes et l'année close, un envoi
  répété (même en même temps), une famille dans deux écoles. `demandes_parents.rs` et `portail_dossier.rs` adaptés aux règles nouvelles.
- `synchro/tests/portail_http.rs` : un aller-retour entier par HTTP (écrire, renvoyer, retirer, l'école répond, la famille lit), et les refus.
- `scripts/essai-portail.sh` : messages, absence, message, numéro, recours ; le réseau coupé juste après l'arrivée, puis le même texte et un autre ; le
  bouton retour après l'envoi ; un texte commencé qui ne passe pas à la personne suivante ; l'école qui reçoit, répond et renvoie pour de vrai
  (`famille_d_essai.rs`).
- Contre-épreuves : 30 protections du moteur et 7 de l'écran retirées une à une. Quatre n'étaient vues par aucun essai ; essais complétés, toutes
  vues (E-270).
- À télécharger à la première visite : 40 Ko serrés pour le programme.
- Ensemble : 849 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur, parcours complets du bureau et du portail réussis.
  **Pas essayé** : un vrai téléphone, iPhone (Safari), un vrai fournisseur de SMS, un relais HTTPS.

### Phase 10, première installation et essai réel (2026-12-31, D-117)
- `synchro/tests/installation.rs` (7 tests) : l'école, son directeur et le poste du serveur d'un coup ; ce qui manque se dit et rien n'est écrit ; le code
  du directeur, refait tant que personne n'est entré ; l'ordinateur du serveur relié de nouveau (enseignant refusé, cinq mots de passe faux) ; rien depuis
  le réseau, sans l'en-tête ou sous un autre nom ; deux créations à la fois ; le poste qui ne s'écrit pas ; le mot de passe choisi pendant qu'on refait le code.
- `scripts/essai-premiere.sh` : une base vide, un vrai serveur, Chromium. Directeur présent, technicien seul (code perdu puis refait, deux fenêtres à la
  fois), application réinstallée, puis les 59 entrées du menu dans une école vide : chacune s'ouvre, rien ne déborde, tout se lit.
- Contre-épreuves : 9 protections retirées une à une, toutes vues.
- `essai-windows.sh` et `essai-exploitation.sh` se partagent le compte PostgreSQL `pigment` : jamais les deux à la fois.
- `.github/workflows/installation.yml`, à chaque changement : une machine neuve de chaque système (`essai-reel.ps1`, `essai-reel.sh`).
  **Réussi le 2026-12-31 sur les deux** (passage 53040368147) :
  - Windows (Windows Server 2025, sans PostgreSQL) : le double-clic installe tout en 74 s ; l'école se crée dans la vraie application, qui se relie de
    nouveau après une réinstallation ; ses 59 écrans s'ouvrent et se lisent ; puis 23 contrôles : droits des fichiers, pare-feu, arrêt brutal, PostgreSQL
    prêt après le serveur, sauvegarde, restauration, mise à jour pendant que le serveur tourne.
  - Linux (Ubuntu 24.04) : installation réelle, 14 contrôles, l'application s'ouvre.
- Ce que seul le vrai Windows a montré : E-273 à E-276.
- Ensemble : 856 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur, parcours du bureau, du portail et de la première installation réussis.
  Ensuite, seuls des scripts et l'essai ont changé ; leurs essais ont été refaits.
  **Pas essayé** : Windows 10 ou 11 (la machine d'essai est un Windows Server), l'installation sans Internet, « Enregistrer sous » et l'impression sous
  Windows, l'ordinateur d'une école.

### Phase 10, le cloud en ligne et le portail sur un téléphone (2027-01-01, D-118)
- `synchro/tests/portail_http.rs` (6 de plus) : un réseau ne demande pas des codes sans fin, ni n'essaie des mots de passe sans fin ; on ne croit que
  le relais sur l'adresse de quelqu'un ; la même suite de demandes, pour un compte vrai et un inventé, donne la même suite de réponses ; douze demandes
  en même temps à cinq places de la limite ; des demandes croisées. `domaine` : une adresse, son réseau en IPv6. `exploitation.rs` : l'adresse effacée
  après un jour.
- `scripts/essai-portail.sh` : tout le parcours passe maintenant par un vrai relais HTTPS (Caddy) posé par `installer.sh` ; renvoi de `http` vers
  `https`, en-têtes, adresse du visiteur, réglage de quelqu'un d'autre mis de côté.
- `.github/workflows/portail.yml`, à chaque changement, sur des machines neuves :
  **Réussi le 2027-01-01** (passage 53120362629) :
  - le cloud en ligne par la commande, sur un Ubuntu 24.04 sans PostgreSQL, ni Node.js, ni Rust : 6 minutes (4 processeurs, 16 Go) ; puis 19 contrôles :
    certificat demandé à une autorité d'essai (Pebble), programme et base invisibles du dehors, droits des fichiers, adresse du visiteur, arrêts
    brutaux du cloud et du relais, sauvegarde, mise à jour, dix installations de suite ;
  - le portail sur un Android 14 simulé, dans son Chrome 113, touché et écrit comme par un doigt : clavier, papier de l'école, quatre rubriques et
    touche retour, écran couché, grande écriture, mode avion, Chrome fermé puis rouvert (toujours connecté), nuit ;
  - tout le parcours d'un parent, celui d'ici, dans le moteur de l'iPhone (WebKit).
- Une petite machine, imitée ici (2 processeurs, 3,5 Go pour construire) : 17 minutes pour notre code, 0,7 Go pris sur le disque.
- Contre-épreuves : 7 protections du moteur retirées une à une. Une n'était vue par aucun essai (E-282) ; essai refait, toutes vues.
- Ce que seule la machine neuve a montré : E-283, E-285, E-289, E-290.
- Ensemble : 863 tests, 0 échec ; format, clippy, essais Windows et Linux du serveur, parcours du bureau, du portail et de la première installation
  réussis. Ensuite, seuls des scripts et des essais ont changé ; leurs essais ont été refaits.
  **Pas essayé** : un vrai téléphone dans une main, Safari lui-même (seulement son moteur), la location chez un vrai hébergeur et le vrai Let's Encrypt,
  l'adresse `auto`, un vrai fournisseur de SMS.

### Phase 11, l'application des enseignants : faire l'appel sans réseau (2027-01-01, D-119)
- `coeur/tests/carnet.rs` (5 tests) : le carnet dit la même chose que les lectures du bureau, pour chaque classe, chaque jour et chaque moment ;
  exclus, arrivés plus tard, mode journée, remplaçant du jour, téléphone en avance. `synchro/tests/appareils.rs` : le carnet par les routes.
- `telephone/test/` (42 essais, sans serveur ni Android) : chaque page touchée et lue, avec un faux serveur sur de vraies prises réseau ; petits écrans,
  téléphone couché, lettres doublées, nuit ; couleurs comparées à celles du bureau.
- `scripts/essai-application.sh` : le parcours entier contre un **vrai serveur d'école**. Code refusé, mot de passe faux, appel lu ensuite par la
  direction au bureau, réseau coupé, application fermée puis rouverte, un seul envoi, téléphone retiré et noms effacés.
- `.github/workflows/telephone.yml`, à chaque changement, sur un Android 7 et un Android 14 simulés : le même parcours, l'image à scanner lue pour de
  vrai, le coffre d'Android (fichier abîmé, vide), puis le fichier à installer, réduit : posé, ouvert, appareil photo atteint. Le téléphone y vit dans une
  **école hors ligne** : Wi-Fi sans Internet, données mobiles allumées et préférées par Android, serveur joignable par le Wi-Fi seulement (E-298).
  **Réussi le 2027-01-01 sur les deux** (passage 53144559986). À installer : 26 Mo (22 Mo pour les vieux téléphones 32 bits).
- Contre-épreuves : 6 protections du moteur et 13 de l'application retirées une à une, toutes vues.
- Grosse école (3 000 élèves) : le carnet de la direction, toutes les classes et deux semaines, 90 ms et 958 Ko.
- Ensemble : 869 tests du moteur et 42 de l'application, 0 échec ; format, clippy, essais Windows et Linux du serveur, parcours du bureau, du portail et de la
  première installation réussis.
  **Pas essayé** : un vrai téléphone dans une main, le Wi-Fi et la box d'une vraie école, un téléphone très lent.

### Phase 11, l'application installée depuis l'école et mise à jour (2027-01-01, D-120)
- `synchro::application` (5 tests) et `synchro/tests/application.rs` (le réseau) : quel fichier se donne, et jamais un fichier à moitié copié, vide ou d'essai ;
  la page sans script, aux couleurs du bureau ; un téléchargement coupé reprend le même fichier, ou recommence s'il a changé ; la mise à jour dite à la version
  plus ancienne seulement ; un numéro illisible ne ferme pas l'école (T12).
- `telephone/test/mise_a_jour_test.dart` et `ecole_dit_test.dart` (8 essais, vraies prises réseau) : fichier entier remis à Android, coupure puis reprise, fichier
  changé pendant la coupure, installation remise à plus tard et faite loin de l'école, fichier qu'Android ne lit pas, ménage après l'installation, autre école.
- Bureau : les deux étapes et le conseil à l'écran ; la page ouverte sur un petit écran, claire et sombre, puis le fichier pris.
- Installateurs : application posée, remplacée, gardée quand la mise à jour ne l'apporte pas, application d'essai refusée, configuration inchangée ; essais Windows
  et Linux d'ici, puis **un vrai Windows et un vrai Linux** sur GitHub (passage 53193785239, réussi).
- `telephone/essais/installer.mjs`, sur des téléphones Android simulés, avec le fichier final, réduit et signé (clé d'essai) :
  - **Android 7 : réussi** (sept passages sur sept, du 53191248145 au 53206608306). Posée par câble, ce téléphone simulé n'ayant pas de vrai navigateur ; reliée avec le code ; une
    version plus récente proposée, prise, remise à plus tard ; réseau coupé, un appel fait ; la mise à jour faite quand même ; l'école et le compte toujours là,
    l'appel aussi, reçu ensuite par la direction.
  - **Android 14 : réussi** (passages 53198256824, 53203401968 et 53206608306), avec Chrome : la page de l'école ouverte par l'adresse de l'image, le fichier pris, les questions d'Android (« Download
    anyway », « Settings », « Allow from this source », puis « Install »), l'appareil photo, le code, et la même suite qu'Android 7. Après l'autorisation, la question
    d'installer revient seule ; après « Annuler », la page des réglages reste devant : touche retour.
  - Le dernier passage (53206608306) réussit en entier sur les deux, le parcours ordinaire compris, juste après. Ceux d'avant ont échoué, presque toujours sur Android 14, jamais par
    l'application : des attentes mal écrites dans l'essai ; l'écran d'accueil du téléphone simulé figé, deux fois ; Chrome arrêté avec un service de Google qui tombait ;
    les données mobiles laissées « sans Internet » par le premier essai (E-307) ; le clavier sur un bouton, sur les deux (E-308). L'essai relance l'accueil et Chrome, laisse le
    téléphone finir de démarrer, et dispose de 4 cœurs et 4 Go. Une panne de Pigment, elle, l'arrête toujours.
- Clé : créée, refusée dans le dépôt, jamais refaite par-dessus ; construction refusée quand l'empreinte n'est pas celle du dépôt.
- Contre-épreuves : 12 protections du serveur (l'une, le code jamais envoyé par le navigateur, n'avait pas d'essai : ajouté) et 7 de l'application, toutes vues.
- Ensemble : 876 tests du moteur et 50 de l'application, 0 échec ; format, clippy, parcours du bureau, du portail et de la première installation réussis.
  **Pas essayé** : un vrai téléphone ; la construction sur GitHub avec la vraie clé, qui n'existe pas encore ; les téléphones soumis à la règle de Google de 2027.

### Phase 11, les notes sur le téléphone des enseignants (2027-01-02, D-121)
- `coeur/tests/carnet_notes.rs` (4 tests) : les notes du carnet comparées ligne à ligne à « Saisir des notes » du bureau (période close, rouverte, examens blancs,
  élève changé de classe, justifié, dispensé, exclu) ; chaque choix proposé envoyé au moteur, qui les accepte tous ; chacun ne reçoit que ses cours.
  `synchro/tests/appareils.rs` : une évaluation et ses notes envoyées comme le fait l'application ; la même note des deux côtés n'est pas un conflit.
- `telephone/test/` (28 essais de plus, 78 en tout) : `notes_test` sans écran (file d'attente, corrections en chaîne, panne au milieu, conflit et choix de la
  direction, refus et reprise, brouillon), `notes_ecrans_test` et `notes_ecole_test` en touchant l'écran, `grande_classe_test` (soixante notes au clavier),
  les nouveaux écrans sur petit téléphone, couché, lettres doublées ; `essai_installer_test` (les phrases qu'attend l'essai d'installation existent, E-314).
- `scripts/essai-application.sh` : contre un vrai serveur d'école, une note ajoutée à un devoir, puis sans réseau une composition créée et notée, et une note que
  la directrice change en même temps ; application fermée, réseau revenu, tout est au bureau ; la directrice choisit, le téléphone le dit. Réussi.
- Contre-épreuves : 25 protections de l'application et 10 du serveur retirées une à une. Cinq n'étaient vues par aucun essai : essais ajoutés, et un vrai défaut
  trouvé (E-309). Toutes vues ensuite.
- Grosse école (3 000 élèves, 48 000 notes) : le carnet d'un enseignant de 20 cours, 127 ms et 222 Ko, dont 62 Ko de notes.
- Ensemble : 881 tests du moteur, 0 échec ; format, clippy, parcours du bureau, du portail, exploitation sous Linux et sous Windows, première installation réussis.
- Sur GitHub, deux téléphones simulés, Android 7 et Android 14 (passage 53281770295) : installée et mise à jour depuis l'école, puis le parcours complet, appel et notes,
  avec et sans réseau. Réussi sur les deux. Trois passages avant lui ont échoué : une phrase que l'essai attendait encore sous son ancien nom (E-314) ; un **vrai défaut** de la
  feuille de notes sur un écran lent (E-315) ; l'outil `adb` figé avant que l'application soit posée, deux fois, sur Android 7 (E-313). Au dernier passage, la seconde
  chance donnée à cet outil n'a pas servi.
  **Pas essayé** : un vrai téléphone ; une vraie classe avec un vrai enseignant.
