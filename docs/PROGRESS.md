# PROGRESS

## Phases
| # | Phase | Statut |
|---|-------|--------|
| 0 | Infrastructure de travail | Terminée |
| 1 | Analyse fonctionnelle | **Validée** (2026-12-20) |
| 2 | Modélisation | **T0 + T1 validée** (2026-12-20) |
| 3 | Architecture technique | **Validée** (2026-12-20) |
| 4 | Infrastructure code (workspace, SQLx, migrations) | **Terminée** (2026-12-20), compilée et testée |
| 5 | Domaine | **T0 terminée** (2026-12-20), compilée et testée |
| 6 | Services et selectors | **T0 à T3 faites** (bilan du 2026-12-21 ci-dessous, import des élèves compris), compilées et testées ; **T4 faite** (A1, assouplissements D-030, A2) ; **T5 faite** (F1 à F4) ; **T6 faite** ; **T7 : discipline faite** (D1, D2), transferts faits (TR1, TR2) ; **M11 examens faite** (blancs et nationaux) ; **M9 emploi du temps faite** (M9a, M9b, M9c)  |
| 7 | Tests et validation | Continu |
| 8 | Finalisation du moteur | **F1 et F2 faites** (2026-12-23) ; F3 vérification d'ensemble à faire |
| 9 | Préparation de l'interface | À faire |

## Bilan de la phase 6 pour les tranches T0 à T3 (2026-12-21)

**Livrables de la feuille de route (`DOMAIN.md` § 9), vérifiés par des tests :**

| Tranche | Livrable | État |
|---|---|---|
| T0 Socle | Une école s'installe, son directeur se connecte, les référentiels sont chargés | Fait |
| T1 Année et scolarité | L'école ouvre son année, inscrit et répartit ses élèves, connaît ses effectifs | Fait ; import Excel/CSV des élèves (Q5) ajouté le 2026-12-21 (S4) |
| T2 Évaluations | Des bulletins justes, figés, reproductibles ; fin d'année ; clôture | Fait |
| T3 Synchronisation | Une école hors ligne une semaine se resynchronise sans perte ni doublon ; clé USB ; restauration ; téléphones | Fait (moteur ; l'application mobile n'est pas commencée) |

**En chiffres :** 62 tables, 23 migrations, environ 180 services et lectures (crates `coeur`
et `synchro`), 217 tests (PostgreSQL réel, concurrence comprise), une contre-épreuve pour
chaque protection importante, 61 erreurs inscrites au registre (42 règles tirées), 26
décisions (D-001 à D-026).

**Ce qui tient bien :** les invariants sont dans PostgreSQL (contraintes nommées et traduites
en messages) ; chaque service est une transaction qui recalcule les droits ; l'école ne voit
jamais `ecole_id` (il vient de l'installation, pas de la requête) ; rien n'est effacé ; la
synchronisation est rejouable et tracée ; depuis E-060, tout service peut être servi par HTTP.

**Ce qui reste ouvert dans T0 à T3 :**
1. ~~Import Excel/CSV des élèves (Q5)~~ : fait (S4).
2. ~~Conflits école ↔ cloud (`conflit_sync`)~~ : faits (phase 8, F1).
3. ~~Recherche de tuteurs insensible aux accents~~ : faite (F1).
4. ~~Retrait d'un cycle, suppression d'un calendrier~~ : faits (F1).
5. ~~Exploitation~~ : faite (phase 8, F2, D-053).
6. Pas de route HTTP ni de commande pour `lier_au_cloud` et `inscrire_appareil` (il faut une
   session de direction : viendront avec l'interface, phase 9) ; les services sont testés.

**Décisions encore en attente** (`DECISIONS.md`) : opérateur du cloud (réseau d'un promoteur
ou écoles indépendantes), technologie du bureau (Tauri envisagé), comptes élèves et parents
(T6).

**Suite proposée :** fermer T1 par l'import des élèves (petit, règle déjà validée), puis
**T4 Assiduité** (appels, absences, retards, justifications, dispenses, jours sans cours) :
c'est le premier module fait pour le téléphone, qui s'appuie sur les gestes de Y3.

## Fait (phase 0)
- Ancien projet pigment retiré (reste sur `main` et dans l'historique).
- PostgreSQL 16 local, rôle `school` (CREATEDB), bases `school_dev` et `school_test`.
- Extensions disponibles : btree_gist, citext, pg_trgm, pgcrypto, unaccent.
- sqlx-cli installé (postgres, rustls).
- `scripts/dev-db.sh`, `.env.example`, `rust-toolchain.toml`, `CLAUDE.md`, squelette `docs/`.

## Fait (phase 1)
- `DOMAIN.md` : vision, acteurs, 12 modules + 2 transversaux, interactions, entités pivot,
  29 règles fondamentales (R1…R29, chacune reliée à sa décision d'origine), 11 risques,
  8 questions (Q1…Q8), feuille de route en tranches T0…T7, premiers processus P1…P9.
- `PROJECT.md` : vision et périmètre.

## Fait (phase 2, T0 + T1)
- `DATA_MODEL.md` : conventions, 40 tables spécifiées (colonnes, types, unicités, clés
  composites, CHECK, contrainte d'exclusion, index), 7 points chauds de concurrence,
  nouveau risque K12 (séquence de synchronisation), 6 points à valider.

## Fait (phase 3)
- `ARCHITECTURE.md` : crates, contexte d'exécution, forme des services, transactions et
  verrous, 14 groupes de services T0 + T1, lectures, erreurs, parade K12, serveurs,
  dépendances justifiées, 4 points à valider.

## Fait (phase 4) — compilé et testé
- Workspace Cargo (édition 2024) : `domaine`, `coeur`, `synchro`, `serveur-ecole`, `serveur-cloud`.
- Migrations `commun/` (outils, 15 référentiels, identité, école et droits), `ecole/` (installation),
  `cloud/` (vide en T0). 27 tables dans le cloud, 28 dans l'école.
- Outils SQL : colonnes communes ajoutées par fonction, version et `updated_at` tenus par la base,
  identifiant immuable, journal numéroté à la validation (K12), traces immuables.
- `coeur` : migrations par serveur, portées des tables, erreur centrale en 7 familles avec
  traduction de chaque contrainte, lecture du journal.
- Serveurs : démarrage, migrations au démarrage, route `/sante`. Vérifié : le serveur d'école
  démarre sur une base vide, crée ses 28 tables et répond `ok`.
- 19 tests réussis, clippy sans avertissement (`-D warnings`), formatage vérifié.

## Fait (phase 5, T0) — compilé et testé
- `domaine` : identifiants typés (UUID v7) et identifiants de référentiel déduits du code (D-013) ;
  valeurs validées (`Texte`, `Telephone` normalisé en +224, `Email`, `CodeAppareil`) ; clé de
  comparaison des noms sans accents ; 11 énumérations alignées sur les CHECK de la base ;
  calcul des droits (D47, D81, D83, D145) en fonctions pures.
- `coeur::referentiels` : chargement des 15 tables nationales depuis les fichiers embarqués
  (`referentiels/`), idempotent, atomique, avec bilan ajoutées / modifiées / retirées.
- Serveurs : le cloud charge les référentiels à chaque démarrage, l'école à la première
  installation. Vérifié sur une base neuve : 81 permissions, 71 localités chargées, `/sante` → `ok`.
- 42 tests réussis, clippy sans avertissement, formatage vérifié.

## Fait (phase 6, tranche 6a) — compilé et testé
- `docs/SERVICES.md` : spécification des services, écrite avant le code.
- Contexte d'appel (école tirée de l'installation, appareil et compte vérifiés) ; droits lus en
  base et calculés par `domaine::droits` dans chaque transaction ; changements de droits
  sérialisés par école ; trace `historique_droit` (avant / après) dans la même transaction.
- Services : `installer_ecole`, `se_connecter`, `activer_compte`, `creer_compte_secours`,
  `affecter`, `retirer_affectation`, `ajuster_permission`, `annuler_ajustement`.
- 59 tests réussis (dont 11 sur ces services, 2 de concurrence), clippy et formatage vérifiés.

## Fait (phase 6, tranche 6b) — compilé et testé
- Services : `situer_ecole`, `ajouter_cycles`, `creer_salle`, `modifier_salle`, `creer_enseignant`,
  `modifier_enseignant`, `retirer_enseignant`, `creer_fonction` (avec rôle modèle),
  `definir_permissions_fonction`, `desactiver_fonction`, `enregistrer_appareil`, `revoquer_appareil`.
- Lectures : salles, enseignants, appareils (révoqués compris), personnel de l'école.
- Verrou optimiste sur les fiches ; rejeu automatique sur interblocage (tous les services).
- Corrections alignées sur la référence (D-015) : format du code d'appareil, matricule et sexe
  de l'enseignant facultatifs.
- 70 tests réussis, clippy et formatage vérifiés.

## Outillage de session (2026-12-20)
- Hook de démarrage cloud (`.claude/hooks/session-start.sh`) : installe PostgreSQL 16 s'il manque,
  compile dépendances et tests seulement si `Cargo.lock` ou un manifeste a changé, démarre la base,
  exporte `DATABASE_URL`, rappelle la méthode. Synchrone.
- Skills : `/tranche-service`, `/nouvelle-table`, `/reference`, `/fin-etape`, `/registre-erreurs`
  (voir `CLAUDE.md`). Registre des erreurs : `docs/ERREURS.md` (fiches et règles tirées : voir le fichier).

## Fait (tranche T1, organisation de l'année) — compilé et testé
- Migration `20261220090500_organisation_annee.sql` : `annee_scolaire`, `calendrier`,
  `calendrier_periode`, `programme`, `classe`, `attribution` (34 tables par serveur d'école).
  Année clôturée figée par la base, statut à sens unique, une seule année en cours, périodes
  sans chevauchement et dans l'année, série obligatoire, clés composites partout.
- `domaine::annee` : nombres en centièmes, statut, jours de repos, ordre des périodes, nom
  proposé, programme d'une classe. `coeur::annee` : `ouvrir_annee` (avec reconduction),
  `parametrer_annee`, `demarrer_annee`, `cloturer_annee`, `ouvrir_calendrier`, `poser_periode`,
  `poser/modifier/retirer_programme`, `creer/modifier_classe`, `attribuer`,
  `retirer_attribution`, et les lectures. Garde `ROLE_ENSEIGNANT_LIE` (validée).
- 93 tests (23 ajoutés), 6 contre-épreuves de T1. D-017.

## Fait (tranche T3 synchronisation, sous-étape Y3 : appareils, gestes, conflits) — compilé et testé
- D-026 validée (point 3, « selon le rôle », par le porteur du projet). **Moteur seulement** :
  l'application mobile n'est pas développée.
- Migration `ecole/…_appareils_gestes.sql` : `cle_appareil`, `session_appareil`,
  `etat_appareil`, `geste_marque`, `geste_recu` (locales, hors journal).
- `synchro::appareil` (inscription avec clé, nouvelle clé, session de 30 jours, horloge),
  `synchro::tirage` (périmètre selon le rôle, empreinte, remise à zéro, secrets retirés),
  `synchro::geste` (gestes rejoués une seule fois, refus gardés, pannes à réessayer, conflits
  tranchés par `conflit.resoudre`), `http::routeur_ecole` servi par `serveur-ecole`.
- `coeur` : `Contexte::geste` (marque posée par `droits::de` dans la transaction du service),
  `creer_evaluation_identifiee`, `enregistrer_appareil_dans` ; `rejouer!` devient une macro
  (E-060) : tout service peut désormais être servi par Axum.
- 9 tests (8 d'intégration, 1 unitaire), 7 contre-épreuves.

## Fait (tranche T3 synchronisation, sous-étape Y2 : liaison, transport, restauration) — compilé et testé
- D-025 (choix techniques) : clé de liaison (T15) montrée une fois, empreinte seule au cloud,
  jeton d'une heure ; une clé ne vaut que pour l'école de son premier dépôt.
- Migrations : `cloud/…_liaison_ecole.sql` (`liaison_ecole`, `jeton_liaison`),
  `ecole/…_liaison_cloud.sql`, `commun/…_accuse.sql` (`dernier_accuse`, tables locales hors du
  journal).
- `synchro::http` (routes du cloud), `synchro::client` (monter, descendre, restaurer),
  `synchro::fichier` (clé USB, signature HMAC), `synchro::restauration`, `synchro::liaison`.
- Commandes : `serveur-cloud declarer-ecole | remplacer-cle | revoquer-liaison |
  deposer-fichier | exporter-fichier`, `serveur-ecole synchroniser | exporter-fichier |
  importer-fichier | restaurer`.
- 10 tests (cloud en service sur un port local, trois bases), 6 contre-épreuves.

## Fait (tranche T3 synchronisation, sous-étape Y1 : paquets et application) — compilé et testé
- D-024 validée. Migration `commun/20261221090000_synchro.sql` : `etat_synchro` (où en est la
  réception de chaque partenaire) et `conflit_sync` (refus et divergences, avec les deux copies).
- `domaine::synchro::decider` : créer, ignorer, remplacer, remplacer avec trace, refuser (tables
  sensibles).
- Crate `synchro` : `preparer_paquet` (lignes entières lues par le journal, parents pas encore
  partis ajoutés, parents d'abord), `appliquer` (une transaction par lot, mode réplique, point de
  reprise par ligne, sens et école propriétaire contrôlés, unicités en attente réessayées),
  `synchroniser` (par lots, reprend là où la réception en est).
- `scripts/dev-db.sh` donne au rôle `school` le droit de passer en mode réplique.
- 8 tests d'intégration (deux bases : école et cloud), 5 contre-épreuves.

## Fait (tranche T2 évaluations, sous-étape E3 : fin d'année) — compilé et testé
- Migration `commun/20261220091100_fin_annee.sql` : `decision_fin_annee` (une par inscription,
  moyenne, rang et base figés, niveau et série suivants contrôlés) ; année clôturée : seule
  l'attente d'examen passe à admis ou redouble ; clôture de l'année refusée par la base si des
  élèves sont sans classe, des périodes ouvertes ou des décisions manquantes.
- `coeur::evaluation::decisions` : `preparer_decisions` (moyenne et rang annuels, proposition),
  `decider` (succès partiel). `fermer_reouverture` rend les décisions à revoir ;
  `cloturer_annee` contrôle périodes et décisions.
- `coeur::scolarite::reinscription` : `proposer_reinscriptions`, `reinscrire` (par `inscrire`,
  succès partiel). `coeur::scolarite::changement::changer_de_classe` (élève noté : inscription
  fermée la veille, nouvelle inscription reliée).
- Répartition : critères `niveau_melanger` et `niveau_regrouper` (dernière décision).
- 189 tests (12 ajoutés), 3 contre-épreuves démontrées. D-023 validée.

## Fait (tranche T2 évaluations, sous-étape E2 : clôture, bulletins, réouverture) — compilé et testé
- Migration `commun/20261220091000_bulletin.sql` : `reouverture_periode`, `bulletin`,
  `bulletin_ligne`, `distinction` ; période clôturée protégée ; saisie permise pendant une
  réouverture de la classe ; bulletin figé (seules les appréciations changent).
- `coeur::evaluation::periodes` : `preparer_cloture`, `cloturer_periode` (bulletins de toutes
  les classes du cycle), `rouvrir_periode`, `fermer_reouverture`.
- `coeur::evaluation::bulletins` : `apprecier_bulletin`, `apprecier_matiere`,
  `accorder_distinction`, `retirer_distinction` ; lectures `bulletins`, `bulletin`,
  `reouvertures`.
- 177 tests (9 ajoutés), 2 contre-épreuves démontrées, 1 non démontrée. D-022 validée.

## Fait (tranche T2 évaluations, sous-étape E1 : pondérations, évaluations, notes) — compilé et testé
- Migration `commun/20261220090900_evaluation.sql` : `type_evaluation`, `mention` (référentiels
  nationaux, `referentiels/evaluation.json`), `ponderation`, `evaluation`, `note` ; déclencheurs
  (période clôturée, hors période, type non pondéré, barème, élève d'une autre classe, hors
  inscription, inscription notée, matière évaluée, pondération utilisée).
- `domaine::evaluation` : note vérifiée, moyennes (matière, générale, annuelle), arrondi, rangs,
  mentions, résumé de classe.
- `coeur::evaluation` : `ponderer`, `retirer_ponderation` (reconduites à l'ouverture d'un
  calendrier), `creer/modifier/supprimer_evaluation`, `saisir_notes` (succès partiel) ; lectures
  `evaluations`, `feuille_de_notes`, `moyennes_provisoires`. Répartition : élève noté non déplacé.
- 168 tests (19 ajoutés), 3 contre-épreuves. D-021.

## Fait (tranche T1 scolarité, sous-étape S4 : import des élèves) — compilé et testé
- D-027 : `calamine` (xlsx, xls, ods), `csv`, `encoding_rs` (Windows-1252) ; `rust_xlsxwriter`
  en dépendance de test seulement (vrais classeurs dans les tests).
- `domaine::import` : colonnes à la façon de l'école, dates, sexes, contrôles d'une ligne,
  doublons du fichier. `coeur::scolarite::import` : `controler_import` (n'écrit rien),
  `importer_eleves` (rejuge le fichier, une transaction, un point de reprise par ligne, un
  import de l'année à la fois, placements en une fois).
- `inscrire`, `creer_tuteur`, `rattacher_tuteur`, `placer_plusieurs` ont une forme
  « dans une transaction ouverte ».
- 14 tests (6 unitaires, 8 PostgreSQL), 7 contre-épreuves.

## Fait (tranche T1 scolarité, sous-étape S3 : doublons et fusion) — compilé et testé
- Migration `20261220090800_doublons.sql` (`doublon_potentiel`, `fusion_eleve`, fiche fusionnée
  protégée, exception de fusion dans une année clôturée).
- `domaine::doublons` : ressemblance, paire ordonnée, recherche, fusion sur place, fiche gardée,
  état civil fusionné.
- `coeur::scolarite::doublons` : `rechercher_doublons`, `ecarter_doublon`, `fusionner_eleves`
  (`eleve.fusionner_local`) ; `inscrire` avertit `DOUBLON_POSSIBLE`.
- 149 tests (16 ajoutés), 3 contre-épreuves. D-020 validée.

## Fait (tranche T1 scolarité, sous-étape S2 : répartition) — compilé et testé
- `domaine::repartition` : proposition à critères combinables classés par priorité (D-019) :
  filles-garçons, redoublants, âge, ancienne classe, fratrie ; choix imposés ; effectif maximum ;
  alphabétique « un par ci, un par là » en dernier ; effectifs égaux à un près.
- `coeur::scolarite::repartition` : `placer`, `placer_plusieurs` (succès partiel),
  `retirer_de_la_classe`, `proposer_repartition` (n'écrit rien), `effectifs`.
- 133 tests (17 ajoutés), 2 contre-épreuves.

## Fait (tranche T1 scolarité, sous-étape S1) — compilé et testé
- Migrations `20261220090600_scolarite.sql` (`eleve`, `matricule_ecole`, `tuteur`, `inscription`,
  `tutelle`) et `ecole/20261220090700_compteur_matricule.sql`.
- `domaine::scolarite` : naissance, matricule, départ, homonymes, contact principal.
- `coeur::scolarite` : `inscrire` (nouvel élève ou élève connu, matricule, tutelles reconduites),
  `modifier_eleve`, `quitter`, `creer/modifier_tuteur`, `rattacher_tuteur`,
  `designer_contact_principal`, `regler_acces_portail`, `detacher_tuteur` ; lectures
  `inscriptions`, `rechercher_eleves`, `tuteurs`, `tutelles`. Clôture : élèves tous répartis.
- 116 tests (23 ajoutés), 3 contre-épreuves. D-018.

## Fait — requêtes vérifiées à la compilation (D-016), compilé et testé
- 62 requêtes du cœur passées aux macros SQLx ; cache `.sqlx/` commité ; compilation sans base.
- `scripts/sqlx-prepare.sh` (base `school_compile`, toutes migrations) ; `test.sh` vérifie le cache.
- Contre-épreuve : une colonne mal nommée arrête la compilation, avec et sans base.

## Problèmes connus
- Le conteneur peut arrêter PostgreSQL : relancer `./scripts/dev-db.sh` (vu le 2026-12-20).
- Recherche de tuteurs : sans accents côté saisie, mais les noms en base gardent les leurs
  (« aissatou » ne trouve pas « Aïssatou ») ; clé de recherche des tuteurs à ajouter.
- Synchronisation : deux lignes qui échangent leurs noms (unicité croisée) restent en attente
  toutes les deux ; Y3 tranche les conflits de **gestes** d'appareils (D38) ; les conflits
  école ↔ cloud se tranchent depuis la phase 8, F1 (D-052).
- Appareils : deux gestes seulement pour commencer (créer une évaluation, saisir des notes) ;
  les autres saisies du téléphone (absences, paiements…) viendront avec leurs modules. Pas
  encore de commande pour inscrire un appareil (il faut une session de direction : viendra
  avec l'interface) ; le service existe et est testé.
- ~~Tirage après remise à zéro, droit de mode réplique à l'installation, ménage des jetons~~ :
  faits en phase 8, F2 (D-053).
- Pas encore de route HTTP côté école pour `lier_au_cloud` (les routes d'école viendront avec
  l'interface) ; le service existe et est testé.
- Le conteneur est éphémère : relancer `./scripts/dev-db.sh` à chaque session
  (et réinstaller sqlx-cli si le script de setup de l'environnement n'est pas en place).

## Fait (T4, sous-étape A1 : appel et absences) — compilé et testé le 2026-12-21
- D-028 validée (points 1 à 7) ; D-029 (dates lisibles en JSON).
- Migration `commun/20261222090000_assiduite.sql` : réglages d'assiduité de l'année,
  `motif_absence`, `jour_sans_cours`, `appel`, `absence`, déclencheurs de garde.
- `coeur::assiduite` : `regler_assiduite`, jours sans cours (déclarer, modifier, retirer),
  `faire_l_appel` (trois modes, appel refait = état complet, lignes refusées une à une,
  appel plus ancien refusé, rattrapage au bureau), lectures `appel_du_jour`,
  `classes_sans_appel`, `journees_a_confirmer`.
- Téléphone : geste `faire_l_appel` (heure de l'appareil, écart noté), tirage de l'assiduité
  selon le rôle.
- Tests : 13 (cœur) + 3 (domaine) + 1 (téléphone) ; 248 au total, tous réussis ;
  contre-épreuves dans `TESTING.md`.

## Fait (T4, assouplissements D-030) — compilé et testé le 2026-12-21
- Migration `commun/20261222100000_assiduite_souple.sql` : mode `journee` (un ou deux appels),
  `changement_mode_appel` et `mode_appel_du`, plus de mode figé ni de journée à confirmer.
- `regler_assiduite` date le changement de mode (lendemain du dernier jour appelé) ;
  `faire_l_appel` suit le mode du jour, accepte un appel seul, l'appel du soir sans celui du
  matin, et la correction du matin après le soir ; `journees_a_confirmer` retirée.

## Fait (T4 A2) — compilé et testé le 2026-12-21
- Migration `commun/20261222110000_assiduite_justification.sql` : `dispense`,
  `absence_enseignant`, décision d'absence protégée (jamais de retour, période clôturée),
  départs signalés hors appel, compteurs `compteurs_absences` et compteurs figés du bulletin,
  notes « absent justifié » et « dispensé » appuyées en base.
- Services `justifier`, `signaler_depart`, `accorder_dispense`, `retirer_dispense`,
  `signaler_absence_enseignant`, `trancher_absence_enseignant` ; lectures `dispenses_de`,
  `absences_des_enseignants`, `compteurs_eleve`, `eleves_au_dessus_du_seuil`,
  `motifs_absence` ; bulletins avec les compteurs ; `saisir_notes` accepte les deux statuts
  appuyés (réserve de D-021 levée).
- Tirage : dispenses et absences des enseignants selon le rôle.
- D-030 points 6 et 7 validés ; **D-031 proposée** (hypothèses de A2).
- Tests : 9 (cœur) + 2 (domaine) + 1 (téléphone) ; 260 au total, tous réussis ; 12 contre-épreuves (`TESTING.md`).

## Décisions en attente
Voir `docs/DECISIONS.md` § En attente.
Mode de déploiement validé : D-004 (cloud + local par école + téléphones).

## Fait (T5 F1 : paramétrage des finances) — compilé et testé le 2026-12-21
- D-032 validée sauf le point 5 (où l'on encaisse : bureau seul ou aussi téléphone), à
  trancher avant F3.
- Migration `commun/20261223090000_finances_parametres.sql` : `mode_paiement` (référentiel),
  `ecole_mode_paiement`, `type_frais`, `tarif` (école, cycle ou niveau), `echeance_tarif` ;
  somme de l'échéancier vérifiée par la base en fin de transaction, cycle offert, dates dans
  l'année (y compris quand l'année change de dates).
- Domaine `finances` : tarif applicable, quatre modèles d'échéancier, répartition au franc
  près, réajustement proportionnel.
- Services `accepter_modes`, `declarer_type_frais`, `retirer_type_frais`, `poser_tarif`,
  `retirer_tarif`, `proposer_echeancier`, `poser_echeancier` ; lectures `modes_acceptes`,
  `types_de_frais`, `tarifs` ; reconduction des tarifs dans `ouvrir_annee`.
- Tirage : le paramétrage part vers les rôles financiers seulement.
- 7 tests `finances`, 1 test de tirage, 9 contre-épreuves ; 275 tests réussis.

## Fait (T5 F2 : frais des élèves, réductions, compte) — compilé et testé le 2026-12-21
- Migration `commun/20261223100000_finances_eleves.sql` : `frais_du`, `echeance_eleve`,
  `type_reduction`, `reduction` ; un seul frais actif par élève, année et type (chaîne de
  l'année) ; montant figé ; réductions ≤ montant initial et échéancier = montant initial −
  réductions, vérifiés en fin de transaction ; tarif utilisé non retirable.
- Domaine : échéances à retenir à l'arrivée, échéances remplies dans l'ordre des dates
  (payée, partielle, en retard, à venir), impayé à la date, réductions (pourcentage arrondi
  vers le bas, plafond, répartition sur les échéances non payées).
- Services `souscrire`, `rattraper_frais`, `annuler_frais`, `poser_echeancier_eleve`,
  `declarer_type_reduction`, `retirer_type_reduction`, `accorder_reduction`,
  `annuler_reduction` ; frais obligatoires créés dans `inscrire` (donc l'import) ; lectures
  `compte`, `frais_manquants`, `fratries`, `types_de_reduction`.
- 11 tests `frais`, 4 tests de domaine, tirage étendu, 10 contre-épreuves ; 291 tests réussis.

## Fait (T5 F3 : paiements, reçus, annulation, arrêté de caisse) — compilé et testé le 2026-12-21
- D-032 point 5 validé : **encaisser au bureau seulement** (un téléphone est refusé,
  service et base).
- Migration `commun/20261223110000_finances_paiements.sql` : `paiement`, `paiement_ligne`,
  `arrete_caisse` ; numéro de reçu `<école>-<appareil>-<année>-<séquence>` unique, séquence
  par appareil sans table de compteur ; paiement figé (seules l'annulation, la réimpression
  et le rattachement à un arrêté le changent), jamais effacé ; lignes = montant ; versé +
  réductions ≤ dû ; frais payé non annulable ; arrêté validé figé ; réimpression permise
  après la clôture.
- Domaine : préfixe d'école, numéro de reçu, vérification d'un encaissement, répartition
  (le plus ancien d'abord), vérification et message d'arrêté, montant en toutes lettres.
- Services `encaisser`, `annuler_paiement`, `imprimer_recu`, `arreter_caisse`,
  `valider_arrete` ; lectures `repartition_proposee`, `recu` (duplicata), `paiements`,
  `caisse_du_jour`, `arretes`. Le compte de l'élève compte désormais les paiements.
- 9 tests `caisse`, 4 tests de domaine, tirage étendu, 12 contre-épreuves ; 304 tests réussis.

## Fait (T5 F4 : impayés, dérogations, blocages, arriérés) — compilé et testé le 2026-12-21
- D-033 (choix du porteur du projet) : le reste dû d'une année passée se paie après sa
  fin, même close ; le reçu entre dans l'arrêté du jour.
- Migration `commun/20261223120000_finances_impayes.sql` : `politique_impaye`,
  `derogation_impaye` ; verrou de clôture levé pour paiements et dérogations ; date
  d'arriéré ; lien paiement → arrêté sans l'année.
- Domaine : retards par type, politique déclenchée (délai, minimum, type), conséquences
  applicables (dérogations), vérification d'une dérogation, message de blocage.
- Services `poser_politique`, `retirer_politique`, `accorder_derogation`,
  `retirer_derogation` ; lectures `politiques`, `derogations`, `impayes`,
  `delivrance_autorisee` ; blocage de la réinscription dans `inscrire` (D143) et dans la
  proposition ; politiques reconduites par `ouvrir_annee`.
- 5 tests `impayes`, 3 tests de domaine, tirage étendu, 10 contre-épreuves ; 312 tests
  réussis. **T5 Finances est terminée.**

## Fait (T6 P1 : comptes, code de liaison, rattachement) — compilé et testé le 2026-12-21
- D-034 validée (modèle de T6) ; D-035 : Flutter pour les applications mobiles.
- Migrations `commun/20261224090000_portail_comptes.sql` (`cle_plateforme`,
  `rattachement_compte`, `confirmation_rattachement`) et
  `cloud/20261224090100_portail_comptes_cloud.sql` (`cle_privee_plateforme`,
  `code_verification`, `code_liaison`, locales).
- Domaine : forme du QR de liaison, code court, identité et expiration.
- Au cloud : `demander_compte`, `confirmer_compte`, `demander_code_mot_de_passe`,
  `changer_mot_de_passe_par_code`, `activer_compte_portail`, `se_connecter_portail`,
  `code_de_liaison` (Ed25519 par `ring`, déjà présent).
- À l'école : `rattacher_compte`, `detacher_compte`, `creer_compte_portail_secours`,
  `rattachements` ; après réception, `appliquer_confirmations` (école) et
  `traiter_rattachements` (cloud). La descente est triée par école.
- 7 tests `portail`, 4 tests de domaine, 1 de sécurité, contre-épreuves ; 324 tests réussis.

## Fait (T6 P2 : lectures des portails) — compilé et testé le 2026-12-22
- Module `coeur::portail::lecture` : `enfants`, `notes`, `bulletins` (bloqués par
  l'impayé, D68), `assiduite`, `finances` (compte et reçus réduits à la part de l'élève) ;
  accès par la fiche liée et la tutelle ouverte au portail, puis `portail.*` du rôle dans
  l'école, ajustements compris ; « à jour au » (D77). Sans migration.
- `compte_de`, `impayes::situation` et le chargement des bulletins prennent l'école au lieu
  du contexte, pour servir au cloud.
- 2 tests `portail` (cœur), 1 test au cloud, 8 contre-épreuves ; 327 tests réussis.

## Fait (T6 P3 : demandes du portail) — compilé et testé le 2026-12-22
- D-036 (à valider) : réponse de l'école dans sa propre table (écart signalé à D-034) et
  ajouts au-delà de la référence (accepter et appliquer, prise en charge, retrait, refus
  motivé, hors délai signalé, limite du jour, vue de l'école).
- Migration `commun/20261225090000_portail_demandes.sql` : `demande_portail` (écrite au
  cloud), `reponse_demande` (écrite à l'école), réponse définitive figée.
- Cloud : `envoyer_demande`, `retirer_demande`, `demandes_envoyees` ; école :
  `demandes_recues`, `prendre_en_charge`, `traiter_demande` (justification réutilisée).
- 3 tests `demandes`, 1 test au cloud, 1 test de domaine, 10 contre-épreuves ; 332 tests.

## Fait (routes HTTP des portails) — compilé et testé le 2026-12-22
- D-036 validée ; D-037 validée : routes `/portail/…` au cloud, sessions de 30 jours
  en empreinte, garde des 5 essais en 15 minutes, sessions fermées au changement de mot de
  passe, connexion d'emblée, codes jamais rendus, destination masquée, expéditeur simulé.
- Migration `cloud/20261225100000_portail_sessions.sql` (`session_portail`,
  `tentative_connexion`, locales) ; `coeur::portail::session` ; `synchro::portail` ;
  branché dans `serveur-cloud`.
- 2 tests HTTP de bout en bout, 7 contre-épreuves ; 334 tests réussis.

## Fait (T6 P4a, messages écrits à la main) — compilé et testé le 2026-12-22
- D-037 validée ; D-038 validée : canaux, coordonnées du tuteur, modèles, messages
  manuels avec aperçu, destinataires figés, annulation, boîtes de réception du personnel
  (école) et des parents (cloud, routes `/portail/messages`).
- Migration `commun/20261226090000_messages.sql` ; `domaine::messages` ; `coeur::messages`.
- 4 tests + 1 test HTTP, 9 contre-épreuves ; 346 tests réussis.

## Fait (T6 P4b, messages automatiques) — compilé et testé le 2026-12-22
- D-039 validée : règles de notification, passe des messages avant chaque
  synchronisation, fait dit une fois, retrait, résumé du jour, échéances relues une fois
  par jour, réponse à la seule demandeuse, textes proposés.
- Migrations `commun/20261226100000_notifications.sql`, `ecole/20261226100100_passe_messages.sql` ;
  `coeur::messages::{regles, automatiques}` ; passe branchée dans `ClientCloud::synchroniser`.
- 8 tests + 1 test de synchronisation + 2 tests de domaine.

## Fait (T6 P5, envoi dehors) — compilé et testé le 2026-12-22
- D-039 validée ; D-040 validée : envois au cloud un canal à la fois, crédit en
  mouvements, silence réglable vérifié au départ, pannes réessayées, abandon des annulés
  et périmés, accusés, clôture à l'école, fournisseur simulé.
- Migration `commun/20261227090000_envois.sql` ; `coeur::messages::envois` ; expédition
  chaque minute dans `serveur-cloud`, commande `crediter`.
- 3 tests + 1 test de synchronisation + 2 tests de domaine.

## Fait (routes du bureau) — compilé et testé le 2026-12-22
- D-040 validée ; D-041 validée : poste du bureau = appareil inscrit, une route `POST`
  par service (176 routes), garde des mots de passe au serveur d'école, `/bureau/moi`,
  champs inconnus refusés, commandes `installer` et `inscrire-poste`.
- Migration `ecole/20261227100000_tentative_session.sql` ; `synchro::bureau` ; branché
  dans `serveur-ecole`. Types de demande du cœur lisibles en JSON (`Deserialize`).
- 4 tests HTTP (dont un qui appelle chacune des 176 routes).

## Fait (T7 D1, discipline) — compilé et testé le 2026-12-22
- D-041 validée ; D-042 **à valider** : types de faute et de sanction (proposés), incidents
  et élèves impliqués, conseil de discipline, sanctions à trois niveaux, tuteur informé,
  annulation, recours par le portail, exclusion sans absence à l'appel, exclusion
  définitive (départ, retour si annulée), lecture du portail, tirage, 17 routes du bureau.
- Migration `commun/20261228090000_discipline.sql` ; `domaine::discipline` ;
  `coeur::discipline::{incidents, sanctions, lecture}` ; route
  `GET /portail/inscriptions/{id}/discipline`.
- 9 tests PostgreSQL (dont 3 de concurrence) + 4 tests de domaine.

## Fait (T7 D2, discipline suite) — compilé et testé le 2026-12-22
- D-042 et D-043 validées : réglages de discipline de l'année, note de
  conduite (titulaire ou surveillance, figée, ligne « Conduite » si comptée), jours
  d'exclusion et sanctions sur le bulletin, « absent justifié » pendant une exclusion,
  seuils d'alerte, archivage après l'année suivante, message automatique « sanction »,
  8 routes du bureau.
- Migration `commun/20261229090000_discipline_suite.sql` ;
  `coeur::discipline::{conduite, seuils}` ; calcul des résultats et bulletins complétés.
- 8 tests PostgreSQL + 1 test du tirage + 2 tests de domaine.

## Fait (T7 TR1, transferts entre écoles) — compilé et testé le 2026-12-22
- D-044 validée ; D-045 **à valider** : exeat (code unique, annulation), dossier de transfert
  (fiche, notes, bulletins, absences ; jamais tuteurs, argent, discipline), réception même
  hors ligne sans doublon, notes et absences reçues comptées à l'accueil, 6 routes du bureau.
- Migration `commun/20261230090000_transferts.sql` ; `coeur::scolarite::transferts`.
- 3 tests PostgreSQL à deux bases (origine et accueil), concurrence comprise.

## Fait (T7 TR2a, transferts par le cloud) — compilé et testé le 2026-12-23
- D-045 validée ; D-046 **à valider** : réception par le code et le nom (route du cloud),
  accusé de réception pour l'origine, contrôle des dossiers reçus, exeat reçu non annulable,
  annulation croisée signalée ; fiche reprise sans conflit au cloud (E-089).
- Migration `commun/20261231090000_transferts_suite.sql` ; `synchro::transferts` ; passe du
  cloud chaque minute.

## Fait (T7 TR2b) — compilé et testé le 2026-12-23
- Dossier de fin d'année (fiche et décision) et réception dans l'année suivante au niveau
  décidé ; liste des élèves partis sans exeat (D-046, à valider).
- Migration `commun/20270101090000_transferts_fin_annee.sql` ; 3 routes du bureau.

## Fait (M11a, examens blancs) — compilé et testé le 2026-12-23
- D-046 validée ; D-047 **à valider** : sessions, épreuves, lancement (une évaluation par
  classe et par épreuve), notes par le correcteur, publication figée (moyenne, rang, mention),
  correction par réouverture, résultats refaits après une réouverture de la période, portail.
- Migration `commun/20270102090000_examens_blancs.sql` ; `coeur::examens::blancs` ; 9 routes
  du bureau, 1 route du portail.

## Fait (M11b, examens nationaux) — compilé et testé le 2026-12-23
- D-047 validée ; D-048 **à valider** : relevés des admis recopiés en lot, admission au
  niveau suivant par le relevé (même l'année close), sans relevé en attente, correction,
  retrait, portail, dossier de fin d'année ; message des résultats d'examen blanc.
- Migration `commun/20270103090000_examens_nationaux.sql` ; `coeur::examens::nationaux` ;
  5 routes du bureau.

## Fait (M9a, emploi du temps) — compilé et testé le 2026-12-23
- D-048 validée ; D-049 **à valider** : grilles horaires (école, cycle), créneaux, semaines
  types en versions datées (figées une fois publiées, remplacement daté, motif), séances,
  conflits bloquants et alertes, indisponibilités et avis des enseignants.
- Migration `commun/20270104090000_emploi_du_temps.sql` ; `coeur::emploi_du_temps` ;
  23 routes du bureau.

## Fait (M9b, emploi du temps au jour le jour) — compilé et testé le 2026-12-23
- D-049 validée ; D-050 **à valider** : annulation, remplacement, déplacement, changement de
  salle pour une date ; conflits du jour ; emploi du temps d'une date ; séances à décider
  après une absence d'enseignant ; séances faites ; appel par le remplaçant ; portail ;
  message `SeanceModifiee`.
- Migration `commun/20270105090000_modifications_seance.sql` ; `coeur::emploi_du_temps::jour` ;
  5 routes du bureau, 1 route du portail.

## Fait (M9c, génération de la semaine type) — compilé et testé le 2026-12-23
- D-050 validée ; D-051 **à valider** : génération gloutonne et déterministe, séances
  verrouillées gardées, contraintes de classe, d'enseignant, de salle et d'indisponibilité,
  ce qui ne se place pas dit en clair.
- `domaine::emploi_du_temps` (règle pure, 3 tests) ; `coeur::emploi_du_temps::generation` ;
  1 route du bureau. Pas de migration.

## Fait (phase 8, F1 : ce qui restait ouvert) — compilé et testé le 2026-12-23
- D-051 validée ; D-052 **à valider** (plan de la phase 8 et F1).
- Conflits école ↔ cloud consultés et tranchés (module `synchro::conflits`, commandes du
  cloud, routes du bureau) ; levée seule par une copie plus récente.
- Tuteurs cherchés sans accents ; retrait d'un cycle ; suppression d'un calendrier.
- Points 2, 3 et 4 de « Ce qui reste ouvert dans T0 à T3 » fermés.

## Fait (phase 8, F2 : exploitation) — compilé et testé le 2026-12-23
- D-052 validée ; D-053 validée (2026-12-24).
- École sous **Windows** (réponse du porteur) : `serveur-ecole.exe` construit depuis Linux,
  `scripts/windows/` (installation, tâche planifiée avec relance, sauvegardes, restauration),
  configuration par fichier (`--config`), journal dans un fichier. Cloud sous Linux :
  `installer.sh`, `sauvegarder.sh`, `restaurer.sh`. Les deux essais sont dans `test.sh` ;
  guide `docs/EXPLOITATION.md`.
- Pas encore essayé sur un vrai Windows : tâches planifiées, droits des dossiers, pare-feu,
  veille (le reste des scripts PowerShell est essayé sous Linux avec PowerShell 7).
- `coeur::exploitation` : droit de mode réplique vérifié au démarrage, ménage chaque heure.
- Journal sans entrées dépassées (synchronisation, tirage, restauration plus légers).

## Fait (phase 8, F3 : grosse école, sécurité, bilan) — compilé et testé le 2026-12-24
- D-054 validée (porteur du projet, 2026-12-24). Grosse école simulée (3 000 élèves, 60 classes, un trimestre) :
  `scripts/mesurer.sh`. Trois lenteurs corrigées (clôture 47 s → 5,8 s, impayés 3,4 s → 0,45 s,
  seuil d'absences 2,5 s → 0,15 s) ; toutes les lectures mesurées sous leur seuil.
- Faille de synchronisation corrigée (une école réécrivait une fiche globale d'une autre).
- Bilan du moteur : `docs/BILAN.md`. **Phase 8 terminée.**

## Fait (relance de F3 : autres tailles, autres attaques) — compilé et testé le 2026-12-24
- D-055 validée (porteur du projet, 2026-12-24). Mesures à 240 et 5 400 élèves : deux lenteurs croissant plus vite que les
  élèves corrigées (plans gardés par les déclencheurs et les clés étrangères, index des frais
  d'un élève) : clôture à 5 400 élèves 19,3 s → 10,6 s, impayés 1,3 s → 0,7 s.
- Faille corrigée : une affectation ou une inscription fabriquée ne donne plus de droit sur une
  fiche globale (`origine_fiche` au cloud).

## Fait (phase 9, P9a : catalogue des écrans) — compilé et testé le 2026-12-24
- D-056 validée (porteur du projet, 2026-12-24) : interface épurée, 9 espaces et 50 écrans pour les 257 routes du bureau
  (`docs/ECRANS.md`, `synchro::ecrans`), menu de chacun donné par le moteur (`/bureau/ecrans`).

## Fait (phase 9, P9b : composants, Aujourd'hui, rentrée) — compilé et testé le 2026-12-24
- D-057 validée (porteur du projet, 2026-12-24) : sept composants décrits champ par champ (`docs/ECRANS.md` § 4) ; cartes
  « Aujourd'hui » données par le moteur (`/bureau/aujourdhui`) ; assistant de rentrée en 14
  étapes cochées seules (`/bureau/rentree`).

## Fait (phase 9, P9c : les quatre écrans de tous les jours) — compilé et testé le 2026-12-24
- D-058 validée (porteur du projet, 2026-12-24) : contrats et maquettes en texte de l'appel, des notes, de l'encaissement et
  de la fiche (`docs/ECRANS.md` § 5) ; lectures `feuille_d_appel`, `mes_cours`, `fiche_eleve`.
- Corrigé (E-099) : le comptable et le surveillant voyaient « Trouver un élève » sans pouvoir
  chercher ; la recherche rend désormais la classe et l'inscription.
- **Phase 9 terminée.**

## Fait (phase 10, B1 : l'application du bureau commence) — compilé et testé le 2026-12-24
- D-059 proposée : Tauri 2 et Svelte 5 (`bureau/`, `docs/BUREAU.md`). Écrans « Relier le
  poste », « Connexion », le cadre avec le menu du moteur et « Aujourd'hui » ; les autres écrans
  montrent leur titre et « arrive bientôt ».
- Essai de bout en bout dans un vrai navigateur contre un vrai serveur (`scripts/essai-bureau.sh`,
  dans `scripts/test.sh`) ; coquille Tauri compilée et testée sous Linux.
- Le moteur groupe les milliers dans ses phrases (« 4 172 reçus »).

## Fait (phase 10, B2 : « Faire l'appel ») — compilé et testé le 2026-12-24
- D-060 proposée : `/bureau/classes_a_appeler`, `envoi` et départs dans la feuille d'appel ;
  l'écran (liste des classes, feuille, retards en minutes, correction, refus par ligne).
- Essai : la petite école des tests, un vrai appel dans le navigateur, relu ; deux
  contre-épreuves.

## Fait (phase 10, B3 : « Saisir des notes ») — compilé et testé le 2026-12-24
- D-060 validée. D-061 proposée : `/bureau/cours_a_noter`, `/bureau/notes_du_cours`,
  `/bureau/feuille_de_notes` ; date proposée valable pendant les vacances [AMÉLIORATION].
- L'écran : cours par classe, évaluation créée en une ligne, feuille au clavier, refus par ligne.
- Essai : évaluation créée, trois notes tapées et relues, une note de 25 refusée sur sa ligne ;
  deux contre-épreuves.

## Fait (phase 10, B4 : « Encaisser ») — compilé et testé le 2026-12-24
- D-061 validée, avec son point 6 (type et période visibles dans les notes).
- D-062 proposée : `/bureau/caisse/chercher`, `/bureau/caisse/encaissement`,
  `/bureau/caisse/recu` ; l'écran (recherche, compte, paiement, reçu imprimable).
- Essai : la petite école a sa caisse ; avance refusée, 100 000 GNF encaissés, reçu ; deux
  contre-épreuves.

## Fait (phase 10, B5 : « Fiche de l'élève ») — compilé et testé le 2026-12-24
- D-062 validée, avec son point 6 (choisir les frais à régler, « Tout régler »).
- D-063 proposée : `/bureau/trouver_eleves`, la fiche complétée ; l'écran « Élève ».
- Essai : trouver, la fiche, « Encaisser pour cet élève » ; deux contre-épreuves.

## Fait (phase 10, B6 : « Liste des élèves ») — compilé et testé le 2026-12-24
- D-063 validée.
- D-064 proposée : `/bureau/liste_eleves` (cartes de filtre, recherche, classe, pages) ;
  l'écran « Liste des élèves », la fiche s'ouvre d'une ligne.
- Mesure : 251 ms pour 3 000 élèves ; essai et deux contre-épreuves.

## Fait (phase 10, B7 : « Inscrire un élève ») — compilé et testé le 2026-12-24
- D-064 validée.
- D-065 proposée : `scolarite/guichet.rs` (formulaire, semblables, inscription en une
  transaction) ; `tuteurs::trouver_ou_creer_tuteur_dans` partagé avec l'import.
- L'écran « Inscrire un élève » ; essai (dates à la française) et deux contre-épreuves.
- Corrigé (E-103) : l'inscription ne place plus en classe (D96 : la classe vient à la
  répartition). Skill `/regles-prealables` créé (règles déjà décidées + mémo des oublis).

## Fait (phase 10, B8 : « Répartir dans les classes ») — compilé et testé le 2026-12-25
- D-065 validée.
- D-066 proposée : `vues/repartir.rs` (tableau, aperçu, confirmation) ; l'écran ; essai
  (depuis « Inscrire un élève » jusqu'à « 1 élève placé. ») et deux contre-épreuves.

## Fait (phase 10, B9 : « Ma caisse ») — compilé et testé le 2026-12-25
- D-066 validée.
- D-067 proposée : `vues/ma_caisse.rs` (caisse du jour, arrêter, annuler) ; l'écran ; essai
  (arrêté avec écart, commentaire exigé, annulation motivée, arrêté à refaire) ; deux
  contre-épreuves.

## Fait (phase 10, B10 : « Arrêtés à valider ») — compilé et testé le 2026-12-25
- D-067 validée.
- D-068 proposée : `vues/arretes.rs` (liste, valider) ; l'écran ; essai (arrêté à refaire,
  refait dans « Ma caisse », validé) ; deux contre-épreuves.

## Fait (phase 10, B11 : « Impayés ») — compilé et testé le 2026-12-25
- D-068 validée.
- D-069 proposée : `vues/impayes.rs` (écran, déroger, retirer, écrire) ; l'écran ; la fiche
  de l'élève s'ouvre depuis une autre page ; essai (message, dérogation refusée sans motif puis
  accordée et retirée, fiche) ; deux contre-épreuves.

## Fait (phase 10, B12 : « Frais d'un élève ») — compilé et testé le 2026-12-25
- D-069 validée.
- D-070 proposée : `vues/frais_eleve.rs` ; l'écran, ouvert aussi depuis la fiche et les
  impayés ; essai (réduction refusée sans motif puis accordée, échéancier en deux fois,
  cantine ajoutée puis annulée) ; deux contre-épreuves.

## Fait (phase 10, B13 : « Absences à suivre ») — compilé et testé le 2026-12-25
- D-070 validée.
- D-071 proposée : `vues/absences_suivi.rs` ; l'écran ; essai (justification refusée sans
  motif puis acceptée, message au tuteur du retard, absences décidées) ; deux contre-épreuves.

## Fait (phase 10, B14 : « Écrire aux parents ») — compilé et testé le 2026-12-25
- D-071 validée.
- D-072 proposée : `vues/ecrire_parents.rs` ; l'écran ; un modèle dans l'école d'essai ;
  essai (aperçu rempli, champ individuel refusé, envoi, annulation) ; deux contre-épreuves.

## Fait (phase 10, B15 : « Incidents ») — compilé et testé le 2026-12-25
- D-072 validée.
- D-073 proposée : `vues/incidents.rs` ; l'écran ; essai (types pris, bagarre signalée avec
  auteur et victime, message sans le récit, traité) ; deux contre-épreuves.

## Fait (phase 10, B16 : « Sanctions ») — compilé et testé le 2026-12-25
- D-074 proposée : `vues/sanctions.rs` ; l'écran ; essai (exclusion à venir, tuteur informé,
  annulée avec motif) ; deux contre-épreuves.

## Fait (phase 10, B17 : « Conseils de discipline ») — compilé et testé le 2026-12-25
- D-074 validée. D-075 proposée : `vues/conseils.rs` ; l'écran ; essai (conseil noté, blâme
  proposé, prononcé depuis Sanctions, suivi) ; deux contre-épreuves.

## Fait (phase 10, B18 : « Notes de conduite ») — compilé et testé le 2026-12-25
- D-075 validée. D-076 proposée : `vues/conduite.rs` ; l'écran ; essai (activée, note hors
  barème refusée sans bloquer l'autre, corrigée) ; deux contre-épreuves.

## Fait (phase 10, B19 : « Voir l'emploi du temps ») — compilé et testé le 2026-12-25
- D-076 validée. D-077 proposée : `vues/edt.rs` ; l'écran ; l'école d'essai a un emploi du
  temps publié ; essai (séance annulée la semaine prochaine, vue d'un enseignant) ; deux
  contre-épreuves.

## Fait (phase 10, B20 : « Changements du jour ») — compilé et testé le 2026-12-25
- D-077 validée. D-078 proposée : `vues/changements.rs` (écran, propositions, changer,
  retirer) ; l'écran ; l'école d'essai a un enseignant absent lundi prochain ; essai
  (remplaçant proposé et choisi) ; deux contre-épreuves.

## Fait (phase 10, B21 : « Construire l'emploi du temps », étape 1) — compilé et testé le 2026-12-25
- D-078 validée. D-079 proposée : `vues/construire.rs` ; l'écran (horaires, semaine type) ;
  essai (heure ajoutée, brouillon, conflit, déplacement, génération) ; deux contre-épreuves.

## Fait (D-080 : horaires par niveau ou classe, maître de classe et spécialistes) — compilé et testé le 2026-12-25
- D-079 validée. Migration `20270110090000` (`grille_cible`, `classe.maitre_unique`) ; services
  `changer_cibles`, `retirer_grille`, `confier_classe`, `organiser_par_matiere` ; génération en
  deux passes ; écran en trois étapes. E-106 corrigée.

## Fait (phase 10, B22 : « Construire l'emploi du temps », étape 2) — compilé et testé le 2026-12-27
- D-080 validée et relue (E-107 à E-110). D-081 proposée : `vues/publication.rs`,
  `modifier_version`, semaine proposée et avis côté enseignant, cartes d'« Aujourd'hui »,
  plusieurs pauses ; E-111 et E-112 corrigées.

## Prochaine tâche
En cours (phase 11) : l'application des enseignants (`telephone/`, Flutter ; `docs/TELEPHONE.md`). Première tranche faite, D-119 validée : relier le
téléphone, entrer, faire l'appel sans réseau, l'envoi qui part seul (`vues/carnet.rs`, `synchro/appareil.rs`, `.github/workflows/telephone.yml` ;
E-291 à E-301). Deuxième tranche faite, **D-120 validée** : l'installer depuis l'école et l'y mettre à jour, et de quoi la signer (`synchro/application.rs`,
`telephone/lib/mise_a_jour.dart`, `scripts/construire-telephone.sh`, `scripts/cle-telephone.sh` ; E-302 à E-308). **Avant de la donner à une école** : créer
la clé et l'inscrire chez Google (décision du porteur du projet, `docs/TELEPHONE.md`). Troisième tranche faite, **D-121 proposée** : les notes, avec ou sans
réseau (`vues/carnet_notes.rs`, `telephone/lib/notes.dart`, `lib/ecrans/{notes,creation,saisie}.dart` ; E-309 à E-312).
Ensuite : ouvrir le portail sur le téléphone du porteur du projet. Il faut une petite machine louée (Ubuntu 24.04, 2 processeurs, 4 Go) ; la
commande est prête (`docs/EXPLOITATION.md`, « En ligne en une commande »). Avant de brancher un fournisseur de SMS : le choisir, et revoir les limites
par réseau avec les adresses partagées des opérateurs mobiles (D-118, point 4). À essayer sur l'ordinateur d'une école : Windows 10 ou 11,
« Enregistrer sous », l'impression.
Fait : le cloud en ligne en une commande, son relais HTTPS, les limites par réseau, et l'essai du portail sur une machine neuve, un Android simulé et
le moteur de l'iPhone à chaque changement ; D-118 validée (`scripts/en-ligne.sh`, `scripts/installer.sh`, `portail/comptes.rs`, `portail/session.rs`,
`.github/workflows/portail.yml` ; E-279 à E-290). 863 tests.
Fait : « Installer Pigment », l'école créée depuis l'application, et l'essai sur un vrai Windows et un vrai Linux à chaque changement ; D-117 validée
(`synchro/installation.rs`, `vues/premiere.rs`, `Creer.svelte`, `scripts/windows/`, `docs/INSTALLER.md`, `.github/workflows/installation.yml` ;
E-271 à E-278). 856 tests. Le serveur Windows se construit maintenant sous Windows : celui fait depuis Linux n'y démarrait pas.
Fait : le portail, troisième tranche, les messages et les demandes (`portail/courrier.rs`, `portail/ecrire.rs`, `portail/src/ecrans/Ecrire.svelte`) ;
D-116 validée. Lire les messages de l'école, expliquer une absence, écrire, changer de numéro, contester une sanction, suivre la réponse, retirer ;
rien ne part deux fois quand le réseau coupe (E-266 à E-270). 849 tests.
Fait : le portail, deuxième tranche, le détail d'un enfant (`portail/dossier.rs`, `portail/src/ecrans/Page.svelte`) ; D-115 validée. Notes,
bulletins, un bulletin, absences, frais et reçus, emploi du temps, examens, discipline, autres années ; ce qui est lu reste lisible sans réseau
tant que le portail est ouvert (E-262 à E-265). 840 tests.
Fait : le portail web des familles, première tranche (`portail/`, `docs/PORTAIL.md`, `portail/accueil.rs`, `synchro/site.rs`) ; D-114 validée.
Entrer avec le papier de l'école, accueil des enfants, code à montrer à l'école, session de passage sur un appareil partagé ; le papier de B52 donne
l'adresse et un dessin à scanner (E-255 à E-260). 834 tests.
Fait : « Comptes des parents » (`eleves.portail`, B52) ; D-113 validée. Relier le compte d'un parent, en ouvrir un avec un code imprimé,
remettre un nouveau code, choisir qui voit l'enfant ; le mot de passe choisi en ligne tient (`vues/comptes_parents.rs`,
`portail/rattachement.rs`, `synchro/reception.rs` ; E-249 à E-254). 820 tests. **50 écrans du catalogue sur 50 : l'application du bureau est
dessinée en entier.** Reste à l'essayer sur un vrai poste Windows et dans une vraie école.
Fait : « Fiches en double » (`eleves.doublons`, B51) ; D-112 validée. Les deux fiches côte à côte, ce qui va se passer dit avant,
réunir ou séparer, deux fiches choisies à la main, carte d'« Aujourd'hui » (`vues/doublons.rs`, `scolarite/fusion.rs` ; E-239 à E-244).
808 tests du moteur réussis, essais Windows et Linux du serveur, parcours complet du bureau. 49 écrans du catalogue sur 50 (98 %). À faire un jour : corriger l'état
civil d'un élève depuis sa fiche ; défaire une réunion et réunir deux fiches de deux écoles, au cloud.
Fait : « Recevoir un élève transféré » (`eleves.arrivee`, B50) ; D-110 validée. Le fichier, le code ou un papier ; aperçu avant
d'enregistrer ; le dossier rejoint l'élève déjà là ; contrôle lisible ; retrait ; « Ajouter un contact » (`vues/arrivees.rs`,
`recevoir_exeat`, `recevoir_admission`, `retirer_reception`, `remplacer_dossier`, `ajouter_contact` ; E-228 à E-238). 779 tests.
48 écrans du catalogue sur 50 (96 %). Restent : `eleves.doublons`, `portail`. Pour `doublons`, à vérifier d'abord : ce que devient
une fiche reçue d'une autre école quand on la réunit à une fiche d'ici. À faire un jour : corriger ou retirer un contact depuis la fiche.
Fait : « Départs et exeats » (`eleves.depart`, B49) ; D-109 validée. Ceux qui ne viennent plus, noter un départ, exeat imprimé,
dossier enregistré sur une clé, arrêt repris (`vues/departs.rs`, `noter_arret`, `annuler_arret`, `exeat_apres_depart`, commande
`enregistrer_fichier` ; E-220 à E-227). 761 tests. 47 écrans du catalogue sur 50 (94 %). Restent : `eleves.arrivee`, `doublons`,
`portail`. À faire aussi : essayer l'application sur un vrai poste Windows (fenêtre « Enregistrer sous », impression).
Vu sous Linux dans la vraie application : les listes déroulantes y gardent l'aspect du système (gris) ; à habiller un jour.
Fait : « Importer une liste » (`eleves.importer`, B48) ; D-108 validée (la 13ème est toujours la Terminale, E-219). Le fichier tel que l'école l'a, corrigé sur place, élèves
connus repris, liste annulable (`vues/importer.rs`, `scolarite/import.rs`, `domaine/import.rs`, `domaine/niveau.rs` ; E-211 à E-218).
747 tests. 46 écrans du catalogue sur 50 (92 %). Restent : `eleves.depart`, `arrivee`, `doublons`, `portail`.
Fait : « Préparer l'année » (`aujourdhui.rentree`, B47) ; D-107 validée. Étapes par chapitres, année suivante, étapes en
attente, bon endroit et retour (`vues/rentree.rs`, E-203 à E-210). 722 tests. 45 écrans du catalogue sur 50 ; l'espace « Aujourd'hui » est
complet.
Fait : « Résultats des examens nationaux » (`notes.examens_nationaux`, B46) ; D-106 validée. Cocher les noms de la
liste officielle, non admis, relevé recopié, liste à afficher (`vues/examens_nationaux.rs`, `declarer_admis`,
`declarer_non_admis`, `remettre_en_attente` ; E-196 à E-202). 717 tests. 44 écrans du catalogue sur 50 ; l'espace « Notes » est
complet.
Fait : « Examens blancs » (`notes.examens_blancs`, B45) ; D-105 validée. Préparer, noter, publier, imprimer
(`vues/examens_blancs.rs`, `annuler_lancement`, `modifier_session`, `modifier_epreuve` ; E-186 à E-195). 709 tests. 43 écrans
du catalogue sur 50.
À reprendre : « Aujourd'hui » de la direction prend 2 à 4 s dans une école de 3 000 élèves quand beaucoup sont en retard de
paiement (impayés calculés élève par élève, `finances/impayes.rs`).
Fait : **le thème de `my-tanstack-app`** sur les 42 écrans, clair et sombre, puis **ses composants** (D-104 validée ;
E-178 à E-185) : fenêtre, onglets, barres, couleurs de matières, fiche de l'élève (`bureau/src/composants/`,
ECRANS § 5.44). Côté moteur : `vues/jauge.rs` (places d'une classe, part payée, moyenne d'une matière). 698 tests.
Fait : « Ma boîte » (`messages.boite`, B44) ; D-103 validée. Messages de l'école à son personnel, à lire, lus,
chercher (`vues/ma_boite.rs`, E-174 à E-177). 696 tests. 42 écrans du catalogue sur 50. L'espace « Messages » est
complet.
- B43, D-102 validée : `vues/demandes_parents.rs`, justifier, changer un numéro, trancher un recours, répondre (E-168 à
  E-173). 691 tests. Le portail des parents n'a pas encore d'application.
- B42, D-101 validée : `vues/suivi_envois.rs`, partis, en attente, pas joints et pourquoi, crédit restant, annuler
  (E-164 à E-167). 683 tests. Aucun fournisseur de SMS n'est branché.
- B41, D-100 validée : `vues/messages_automatiques.rs`, `messages/regles.rs`, un interrupteur et un texte par message
  (E-158 à E-162). 675 tests.
- B40, D-099 validée : `vues/regles_conduite.rs`, fautes, sanctions et ce que la famille en voit, alertes, note de
  conduite (E-152 à E-157). 662 tests.
- B39, D-098 validée : `vues/frais_tarifs.rs`, un montant pour plusieurs niveaux d'un coup ; inscription ou
  réinscription, pas les deux (E-149, E-150). 654 tests.
- B38, D-097 validée : `synchro::postes`, un code court relie un poste ou un téléphone ; notes des téléphones à
  trancher. 646 tests.
- B37, D-096 validée : `synchro::passe`, échange avec le cloud tout seul, sous Windows et sous Linux ; l'écran relie
  l'école, lance l'échange et dit où il en est (E-145, E-146). 635 tests.
- B36, D-095 validée : `vues/droits_particuliers.rs`, droits de chaque rôle et fonctions de l'école. 625 tests.
- B35, D-094 validée : `vues/personnel.rs`, une ligne par personne, compte et code à remettre, départ et retour ; un
  enseignant parti ne compte plus dans ses matières (E-140). 616 tests, 0 échec.
- B34, D-093 validée : `vues/ecole.rs`, nom, lieu, cycles, salles par lot, retrait d'une salle ; un cycle retiré ne
  revient plus et garde ses élèves (E-139). 605 tests, 0 échec.
- B33, D-092 validée : `vues/jours.rs`, `domaine::jours`, fêtes et vacances proposées, la déclaration la plus
  précise explique le jour (E-138). 593 tests, 0 échec.
- B32, D-091 validée : `vues/classes.rs`, plusieurs classes d'un coup, reprendre celles d'avant, retirer
  une classe vide, feuille du programme par niveau et par série (E-137). 576 tests.
- B31, D-090 validée : `vues/annee.rs`, ouvrir, poser les périodes, corriger, annuler, démarrer,
  clôturer (E-133 à E-136). 557 tests. Plus tard : une école déjà installée et jamais reliée au cloud
  ne reçoit pas les ajouts du référentiel (chargé seulement s'il est vide) ; le prévoir à la mise à jour.
- B30, D-089 validée : `vues/reinscrire.rs`, cocher ceux qui reviennent, annuler une erreur, payer
  avant la rentrée, la caisse entre deux années (E-130 à E-132).
- B29, D-088 validée : `vues/fin_annee.rs`, propositions confirmées en un geste, choix élève par
  élève, à revoir après réouverture, attentes d'examen après la clôture, carte `decisions` (E-129).
  531 tests, 0 échec. Plus tard : liste des résultats de fin d'année à imprimer et à afficher.
- B28, D-087 validée : `vues/bulletins.rs`, feuille où l'on écrit, phrases proposées, distinctions,
  remise bloquée, impression ; classes groupées par cycle et niveau (E-128). 523 tests, 0 échec.
- B27, D-086 validée : `vues/cloture.rs`, clôture confirmée sur ce que l'on a vu, rouvrir et
  terminer, carte `reouvertures` (E-126, E-127). 516 tests, 0 échec.
- B26, D-085 validée : `vues/moyennes.rs`, moyennes provisoires puis celles des bulletins, notes
  manquantes, ouvertes à l'enseignant pour ses classes (E-125). 512 tests, 0 échec.
- B25, D-084 validée : `vues/dispenses.rs`, modifier une dispense, notes proposées, changement de
  classe (E-120 à E-124). L'espace Appel est complet. 506 tests, 0 échec.
  Plus tard : montrer les élèves dispensés sur la feuille d'appel.
- B24, D-083 validée : `vues/absences_enseignants.rs`, carte `edt_absents`, remplaçant absent
  signalé, retrait d'une absence (E-116 à E-119). 501 tests, 0 échec.
- B23, D-082 validée : `vues/indisponibilites.rs`, `cours_genes`, carte `edt_genes`,
  « Changements du jour » compte les indisponibles (E-113 à E-115). 494 tests, 0 échec.
  Plus tard : remplacer un maître absent pour toute une journée en un geste ; essai du bureau les
  jours de vacances ou fériés.

## Avant (B1)
D-059 validée (design compris). Installateur Windows : fabriqué par GitHub Actions
(`bureau-windows.yml`). Puis les écrans de tous les jours (Faire l'appel, Saisir des notes, Encaisser, Fiche de l'élève, `ECRANS.md` § 5).
