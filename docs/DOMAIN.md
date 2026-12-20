# DOMAIN — Analyse fonctionnelle et règles métier

> Phase 1. Source métier : `alciz224/scolaire-guinee`, `docs/modele-donnees.md`
> (décisions D01…D178, notées « Dxx »). Ce qui n'en vient pas est marqué **[HYPOTHÈSE]**
> ou **[ADAPTATION]**. Les choix techniques de scolaire-guinee ne sont pas repris (D-007).
> Aucun code, aucune table à ce stade.

---

## 1. Vision globale

Un moteur de gestion scolaire pour **plusieurs écoles guinéennes**, publiques ou privées,
d'enseignement général ou franco-arabe (D162, D163), qui **fonctionne sans Internet**
(D01) : une école doit pouvoir inscrire, faire l'appel, saisir des notes, encaisser et
imprimer pendant une semaine sans connexion.

Trois niveaux (D-004, D-008) :

| Niveau | Rôle | Autorité sur |
|---|---|---|
| **serveur-cloud** (un seul) | Reçoit, sauvegarde, consolide ; sert les portails familles et la plateforme | Référentiels nationaux, matricule national, fusion de doublons entre écoles, envois SMS/WhatsApp/e-mail |
| **serveur-ecole** (un par école, sur un PC) | Pilote toutes les opérations de l'école, hors ligne | Toutes les données de son école |
| **Appareils clients** (téléphones, tablettes, postes) | Saisie quotidienne (enseignants : appel, notes, appréciations) | Rien : ils proposent, le serveur d'école décide |

Principe central : **une donnée a un seul écrivain** (D39). Le cloud n'écrit jamais dans
les données d'une école, sauf trois exceptions tracées (demandes du portail, statut des
envois, crédit de messages : D78, D130, D136).

Le système est **organisé autour de l'année scolaire de chaque école** : presque toutes les
données opérationnelles appartiennent à un couple (école, année scolaire) (D03, D04).

---

## 2. Acteurs et responsabilités

Rôles nationaux (D47, D48, D72, D80). Chaque école peut en plus créer ses propres
**fonctions** avec les permissions de son choix (D82, D83).

| Acteur | Portail | Accès | Responsabilités principales |
|---|---|---|---|
| Administrateur de la plateforme | plateforme (cloud) | affectation plateforme | Référentiels nationaux, déclaration des écoles, fusion de doublons entre écoles (D91, D93) |
| Directeur | administration | affectation à l'école | Toutes les permissions de l'école, sans ajustement possible ; réouverture de période (D43) ; résolution des conflits (D38) ; exclusion définitive (D124) |
| Censeur | administration | affectation | Pédagogie : programmes, classes, attributions, notes, clôtures |
| Secrétaire | administration | affectation | Élèves, inscriptions, tuteurs, transferts, comptes élèves et parents |
| Surveillant | administration | affectation | Assiduité, discipline (D57) |
| Comptable | comptabilité | affectation | Frais, paiements, caisse (D71) |
| Administrateur d'école | administration | affectation | **Responsable informatique** : comptes, fonctions, permissions, appareils, synchronisation ; aucune permission pédagogique ou financière (D80) |
| Enseignant | enseignant (mobile) | affectation | Ses évaluations, ses notes, ses appels, ses appréciations ; ses classes en lecture |
| Parent / tuteur | parent (cloud, lecture seule) | par la tutelle (D73) | Suivi de ses enfants ; dépose des demandes (justification, contact) (D78) |
| Élève | élève (cloud, lecture seule) | par l'inscription (D73) | Suivi de sa propre scolarité |

Règles sur les acteurs :
- **Un compte par personne** (D35), qui peut avoir des affectations dans plusieurs écoles.
  Un même parent a un seul compte pour tous ses enfants, même dans plusieurs écoles, sans
  qu'une école voie les autres (D74).
- Connexion **hors ligne** du personnel sur le serveur d'école (D35).
- Garde-fous : personne ne modifie ses propres droits ; directeur et administrateur ne sont
  nommés que par un directeur ; historique des droits non modifiable (D81).
- Un enseignant sans smartphone n'est pas bloqué : l'administration saisit pour lui.

---

## 3. Modules fonctionnels

Votre prompt listait 10 modules. La référence en contient davantage : **Discipline**,
**Examens**, **Communication et portails**, et la **Synchronisation**, qui touche tout.
Regroupement proposé, par responsabilité réelle et non par entité :

| # | Module | Contenu | Portée des données |
|---|---|---|---|
| M1 | **Référentiels** | Géographie (région → préfecture → commune → localité), cycles, niveaux, options (séries), matières, années, types de périodes, mentions, motifs d'absence, modes de paiement, examens nationaux | Nationale (écrite au cloud) |
| M2 | **Identité et accès** | Utilisateurs, rôles, permissions, ajustements par école, fonctions d'école, affectations, appareils, historique des droits | Globale + école |
| M3 | **Établissement** | École, cycles offerts, salles, enseignants (une fiche par école, D10, D152) | École (stable) |
| M4 | **Organisation de l'année** | Année scolaire, calendrier par cycle, périodes datées, réouvertures, programme (matières et coefficients par niveau et option), classes, attributions enseignant ↔ matière ↔ classe | École + année |
| M5 | **Scolarité** | Élève (identité durable), matricules école et national, tuteurs, tutelles, inscription annuelle, répartition, départs, changement de classe, transferts, doublons et fusions | Globale (élève) + école + année |
| M6 | **Évaluation et résultats** | Types d'évaluation, pondérations, évaluations, notes, bulletins figés, rangs, mentions, décisions de fin d'année, distinctions | École + année |
| M7 | **Assiduité** | Appels, absences, retards, justifications, dispenses, absences des enseignants, jours sans cours | École + année |
| M8 | **Finances** | Types de frais, tarifs, échéanciers, frais dus, réductions, paiements, reçus, impayés, arrêtés de caisse | École + année |
| M9 | **Emploi du temps** | Grilles horaires, créneaux, versions, séances, indisponibilités, remplacements | École + année |
| M10 | **Discipline** | Incidents, sanctions, conseils de discipline, note de conduite | École + année |
| M11 | **Examens** | Résultats nationaux (CEE, BEPC, BAC), examens blancs | Globale + école + année |
| M12 | **Communication et portails** | Messages, règles de notification, canaux, crédit, demandes du portail | École + année (exceptions au cloud) |
| T1 | **Synchronisation** (transversal) | Séquences, versions, conflits, transport réseau ou clé USB | Toutes |
| T2 | **Rapports** (transversal) | Effectifs, statistiques, listes, bulletins imprimés : ce sont des **selectors**, pas un module à part | Lecture seule |

---

## 4. Interactions entre modules

```
M1 Référentiels ──► (lu par tous)
M2 Identité ──► contrôle chaque opération (permissions, contexte école)
M3 Établissement ──► M4 Organisation de l'année
M4 ──► M5 Scolarité (une inscription vise une année, un niveau, une option ; la répartition vise une classe)
M5 ──► M6 Évaluation (une note est liée à l'inscription, D27)
M5 ──► M7 Assiduité, M8 Finances (frais liés à l'inscription, D63), M10 Discipline
M7 ──► M6 (absence justifiée ou dispense = note exclue de la moyenne, D32, D53, D54)
M8 ──► M6 (impayé ⇒ bulletin non délivré si l'école le choisit, jamais d'effet sur les notes, D68)
M8 ──► M5 (impayé ⇒ réinscription bloquée si l'école le choisit, D143)
M10 ──► M5 (exclusion définitive ⇒ inscription au statut « exclu », D133)
M10 ──► M6 (note de conduite éventuellement comptée, D118, D141)
M9 ──► M7 (appel par cours, remplacement : le remplaçant fait l'appel, D105)
M4 ──► M6, M7 (période clôturée ⇒ notes et justifications verrouillées, D12, D51)
M12 ◄── événements de M6, M7, M8, M10 (messages automatiques paramétrés, D127)
T1 ◄──► toutes les tables (sens de circulation donné par la portée)
```

Dépendances à surveiller :
- **M6, M7, M8 dépendent tous de l'inscription.** Toute erreur de modèle sur M5 se propage.
  C'est pour cela que M5 passe en premier après le socle.
- La **clôture de période** (M4) verrouille M6 et M7. La **réouverture** pour une seule
  classe (D43) doit annuler puis régénérer les bulletins (D46), et les résultats d'examen
  blanc concernés (D140).

---

## 5. Grandes entités métier envisagées

Une liste, pas encore un schéma (le schéma viendra en phase 2). Environ 100 tables dans
la référence ; les entités pivot :

| Entité | Ce qu'elle représente | Règle structurante |
|---|---|---|
| **Ecole** | Un établissement | Statut juridique et type d'enseignement indépendants (D162) |
| **AnneeScolaire** | Une année d'une école (instance de `Annee`, référentiel) | Une seule « en cours » par école ; la suivante se prépare pendant l'ancienne (D90) |
| **Calendrier / CalendrierPeriode** | Découpage de l'année pour un cycle, périodes datées | Primaire en semestres, collège en trimestres dans la même école ; base de notation 10 ou 20 (D11, D40) |
| **Programme** | Ce qui s'enseigne à un niveau (et une option), avec quel coefficient | Décidé par l'école chaque année, reconduit puis ajusté (D13, D164) |
| **Classe** | La « 7e A » d'**une** année | Instance annuelle (D14) ; option obligatoire aux niveaux à options (D16) |
| **Attribution** | Un enseignant pour une matière du programme dans une classe | Un seul enseignant par matière et par classe (D15) |
| **Eleve** | Identité durable, nationale | Global : une école ne le voit que par une inscription (D17, D19) |
| **MatriculeEcole** | Numéro de l'élève dans une école | Donné hors ligne, gardé d'une année à l'autre (D85, D86) |
| **Inscription** | Scolarité d'un élève dans une école pendant une année | Niveau et option à l'inscription, classe à la répartition (D96, D97) ; jamais supprimée si elle a des notes (D22) |
| **Tuteur / Tutelle** | Personne à contacter ; son lien avec une inscription | Tuteur propre à l'école (D24) ; un seul contact principal (D146) |
| **Evaluation / Note** | Un devoir, une composition ; la note d'une inscription | Statut de note (`non_saisie`, `notee`, `absent`, `absent_justifie`, `dispense`) (D31) |
| **Ponderation** | Poids d'un type d'évaluation dans la moyenne d'une matière | Par calendrier (D28) |
| **Bulletin / BulletinLigne** | Résultat figé d'une période | Copie des valeurs ; correction par réouverture seulement (D29, D43) |
| **DecisionFinAnnee** | Passage, redoublement, en attente d'examen | D34 |
| **Absence / Appel** | Absence ou retard ; trace d'un appel fait | Mode d'appel paramétrable (D49, D59) ; une trace même si tout le monde est présent (D176) |
| **FraisDu / EcheanceEleve / Paiement** | Ce que doit un élève ; ce qu'il a payé | Montants en GNF entiers (D67) ; paiement jamais modifié, seulement annulé (D66) |
| **Utilisateur / Affectation / Role / Permission** | Comptes et droits | Un compte par personne (D35) |
| **Appareil** | Un téléphone, un poste, le serveur d'école | Code jamais réutilisé : il entre dans les numéros de reçus (D148) |
| **ConflitSync** | Conflit de synchronisation à résoudre | Résolution humaine sur les tables sensibles (D38) |

---

## 6. Règles métier fondamentales

### 6.1 Données et historique
- **R1.** Identifiants UUID, jamais d'auto-incrément, pour créer hors ligne sans collision (D02).
- **R2.** Chaque table a une seule portée : nationale, globale, école, école + année (D03).
- **R3.** Rien ne s'efface : référentiels et personnes **désactivés** (`actif`), erreurs de
  saisie marquées supprimées (`deleted_at`) ; une ligne référencée ne peut pas être marquée
  supprimée (D05, § 1.3).
- **R4.** Chaque ligne porte `version` (conflits) et une séquence locale (synchronisation) ;
  **jamais l'horloge** pour synchroniser (D37).

### 6.2 Année scolaire
- **R5.** Une seule année `en_cours` par école ; la suivante se prépare en parallèle (D90).
- **R6.** Les périodes d'un calendrier ne se chevauchent pas, restent dans l'année, et leur
  ordre suit leurs dates.
- **R7.** Une année clôturée ne se modifie plus ; on peut toujours la consulter et imprimer.
  On ne la clôture pas s'il reste des élèves sans classe.
- **R8.** Période clôturée ⇒ notes verrouillées pour le cycle (D12) ; réouverture pour **une
  seule classe**, par le directeur, impossible si l'année est clôturée (D43).

### 6.3 Élèves et inscriptions
- **R9.** L'élève est global, l'inscription est annuelle et propre à l'école (D17).
- **R10.** Un élève n'a qu'une inscription active par année.
- **R11.** Changement de classe ou d'école en cours d'année : simple déplacement tant que rien
  n'est saisi ; sinon **nouvelle inscription reliée à l'ancienne**, et les notes restent à
  l'ancienne classe (D21).
- **R12.** Un départ (abandon, exclusion, exeat) est une date et un motif : la fiche et
  l'inscription restent (D22). Sans nouvelles au-delà de `delai_abandon_jours` (30 par
  défaut), la direction statue (D156).
- **R13.** Transfert toujours émis par l'école d'origine (exeat), importable hors ligne (D26).
- **R14.** Homonymes dans une classe : chacun reçoit un suffixe numérique, attribué à la
  répartition (D87, D88).
- **R15.** Doublons : détectés, **jamais fusionnés automatiquement** ; le nom seul ne suffit
  pas ; deux dates de naissance différentes écartent la paire (D91 à D95bis).
- **R16.** Un élève sans acte de naissance s'inscrit quand même, avec un signalement.

### 6.4 Notes et résultats
- **R17.** Note liée à l'inscription, pas à l'élève (D27).
- **R18.** Calcul en cascade : note ramenée à la base (10 ou 20) → moyenne par type
  d'évaluation → pondération des types → coefficients des matières (D40, D41).
- **R19.** Absence non justifiée = 0 ; absence justifiée et dispense exclues de la moyenne (D32).
- **R20.** Moyennes **calculées, jamais stockées**, sauf quand un document les fige (bulletin,
  décision) (D29).
- **R21.** Rang avec saut sur ex aequo (1, 2, 2, 4), par classe ; élèves non classés exclus (D44).
- **R22.** Mentions nationales, seuils en pourcentage de la base (D45, D153).
- **R23.** Moyenne annuelle pondérée par période (`poids_moyenne_annuelle`, 1 par défaut) (D42).

### 6.5 Finances
- **R24.** Montants en **GNF entiers** (D67). Tarif par année, le plus précis l'emporte (école,
  cycle, niveau), figé dans le frais de l'élève à sa création (D61).
- **R25.** Paiement jamais modifié ni supprimé : annulation motivée, puis nouveau paiement ;
  trop-perçu refusé ; numéro de reçu unique hors ligne `école-appareil-année-séquence` (D66).
- **R26.** Les impayés n'ont **jamais** d'effet sur les notes (D68).

### 6.6 Synchronisation et concurrence
- **R27.** Tables sensibles (notes, évaluations, inscriptions, décisions, paiements, lignes
  de paiement, sanctions) : conflit **jamais résolu automatiquement**, résolu par le directeur
  ou le censeur (D38, D70, D123). Les autres tables : dernière modification reçue gagne, avec trace.
- **R28.** Une saisie faite hors ligne sur un téléphone repasse par les règles du serveur à
  son arrivée (période close, élève pas encore inscrit…) : le téléphone ne décide rien.
- **R29.** L'appel est daté par l'horloge du téléphone, vérifiée à chaque synchronisation (D174).

---

## 7. Risques de conception

| # | Risque | Conséquence | Parade proposée |
|---|---|---|---|
| K1 | **Taille du périmètre** : ~100 tables, 178 décisions | Le projet n'aboutit jamais | Tranches successives (§ 9), chacune livrée testée |
| K2 | **Synchronisation** sous-estimée | Données perdues ou en double entre école et cloud | Colonnes de synchronisation dès la première table ; moteur conçu avant les tranches qui en dépendent |
| K3 | **Concurrence dans une école** : deux postes inscrivent ou encaissent en même temps | Doublons, numéros de reçu en double, deux années en cours | Contraintes PostgreSQL (UNIQUE, index partiels, EXCLUDE), transactions, `version` |
| K4 | **Concurrence hors ligne** : deux appareils sans serveur créent le même objet | Conflit à la réception | Unicités « par école » garanties par le serveur d'école ; conflit tracé (`ConflitSync`) |
| K5 | **Règles verrouillées contournées** (période close, année close) par un chemin oublié | Bulletins faux | Vérifications dans le cœur métier, testées route par route ; certaines garanties par la base |
| K6 | **PostgreSQL sur un PC d'école modeste** | Installation ou maintenance difficile | Valider tôt sur un PC de référence (D-005) |
| K7 | **Coupure de courant** en pleine écriture | Base corrompue | PostgreSQL est transactionnel ; prévoir onduleur et sauvegarde locale (point ouvert de la référence) |
| K8 | **Versions d'école en retard** sur le cloud | Synchronisation refusée, école bloquée | Garder la règle « aucun blocage pour cause de version » de la référence (à confirmer, § 8) |
| K9 | **Données de mineurs** (notes, discipline, contacts) | Fuite de données personnelles | Visibilité par lien explicite uniquement (D19) ; discipline jamais transmise (D121) |
| K10 | **Référentiel géographique incomplet** | Écoles impossibles à installer | Localité facultative (D166) |
| K12 | **Séquence de synchronisation et ordre de validation** : une transaction qui prend un numéro puis valide après une autre peut être sautée par le lecteur | Modification perdue en silence | À trancher en phase 3 (voir `DATA_MODEL.md` § 6) |
| K11 | Calculs de moyennes et de rangs coûteux sur de grandes classes | Lenteur des bulletins | Requêtes agrégées en SQL, sans N+1 ; mesurer avant d'optimiser |

---

## 8. Décisions à prendre

> Toutes validées (D-009). Q6 : option C, PDF produits par le serveur dans une étape à part.

| # | Question | Quand | Recommandation |
|---|---|---|---|
| Q1 | Garder la règle « aucun blocage pour cause de version » (la synchronisation n'est jamais refusée pour une question de version) ? | Avant la tranche synchronisation | **Oui** : c'est une exigence métier du porteur dans la référence |
| Q2 | Garder le transport par **clé USB** (école sans Internet) en plus du réseau ? | Avant la tranche synchronisation | Oui, le contenu échangé reste le même |
| Q3 | Isolation des écoles dans le cloud : colonne d'école sur chaque ligne, avec ou sans *Row-Level Security* PostgreSQL ? | Phase 3 | Colonne d'école partout + contrôles dans le cœur métier ; RLS à étudier |
| Q4 | Le cloud sert-il aussi les **portails familles** (pages web) ou seulement une API ? | Phase 3 | API seulement dans cette phase ; les portails viendront avec l'interface |
| Q5 | **Import Excel/CSV** des élèves dans le moteur (la référence le fait, 1.9) ? | Tranche scolarité | Oui, c'est une règle métier (lecture tolérante, rapport ligne par ligne) |
| Q6 | **Impressions PDF** (listes, bulletins, reçus) produites par le moteur ? | Tranche évaluations | Le moteur fournit les données ; la mise en page vient avec l'interface **[HYPOTHÈSE à valider]** |
| Q7 | Technologie de l'application de bureau et du mobile | Phase 9 | Hors de cette phase (Tauri envisagé pour le bureau) |
| Q8 | Sujets écartés pour la v1 dans la référence (dépenses, paiement en ligne, justificatif scanné…) : on les écarte aussi ? | Maintenant | Oui, même liste (D161) |

---

## 9. Feuille de route

Chaque tranche suit les phases 2 à 7 de la méthode (modélisation → architecture →
infrastructure → domaine → services → tests) et se termine par du code **compilé et testé**.

| Tranche | Contenu | Livrable vérifiable |
|---|---|---|
| **T0 — Socle** | Workspace Rust, erreurs, migrations, colonnes communes ; M1 Référentiels (géographie, pédagogie, temps) ; M3 École, salles, enseignants ; M2 minimal (utilisateurs, rôles, permissions, affectations, connexion hors ligne) | Une école s'installe, son directeur se connecte, les référentiels sont chargés |
| **T1 — Année et scolarité** | M4 (année, calendrier, programme, classes, attributions) ; M5 (élèves, matricules, tuteurs, inscriptions, répartition, départs, changement de classe, doublons internes, import) | Une école ouvre son année, inscrit et répartit ses élèves, connaît ses effectifs |
| **T2 — Évaluations et bulletins** | M6 complet : évaluations, notes, moyennes, rangs, mentions, clôture et réouverture de période, bulletins figés, décisions de fin d'année ; clôture de l'année | Des bulletins justes, figés, reproductibles |
| **T3 — Synchronisation** | Séquences, envoi et réception école ↔ cloud, conflits, appareils, file d'attente des téléphones | Une école hors ligne une semaine se resynchronise sans perte ni doublon |
| **T4 — Assiduité** | M7 : appels, absences, justifications, dispenses, jours sans cours | L'appel du matin saisi sur téléphone arrive au serveur et respecte les règles |
| **T5 — Finances** | M8 : frais, tarifs, échéanciers, réductions, paiements, reçus, impayés, caisse | La caisse d'une journée tombe juste |
| **T6 — Portails et communication** | M12, comptes parents et élèves, demandes du portail | Un parent voit le bulletin délivré de son enfant |
| **T7 — Le reste** | M9 Emploi du temps, M10 Discipline, M11 Examens ; transferts entre écoles | — |
| **Phase 9** | Contrats pour l'application de bureau et le mobile | — |

---

## 10. Modélisation fonctionnelle — premiers processus (tranches T0 et T1)

Pour chaque processus : qui, préconditions, règles, résultat. Le détail technique (paramètres,
erreurs, transactions) ira dans `ARCHITECTURE.md` en phase 3.

### P1. Installer une école
- **Qui :** administrateur de la plateforme (déclaration au cloud) puis premier directeur
  (installation du serveur d'école).
- **Préconditions :** référentiels nationaux disponibles.
- **Règles :** le premier directeur est créé à l'installation (D81) ; la localité est
  facultative (D166) ; l'école choisit ses cycles offerts et son type d'enseignement (D163).
- **Résultat :** une école utilisable hors ligne, avec son directeur.

### P2. Préparer et ouvrir une année scolaire
- **Qui :** directeur, censeur.
- **Règles :** une seule année en cours (R5) ; un calendrier par cycle offert, avec périodes
  datées et base de notation (R6, D40) ; programme reconduit de l'année précédente puis
  ajusté (D13) ; classes créées pour l'année (D14) ; option obligatoire aux niveaux à
  options (D16) ; une classe sans calendrier est refusée.
- **Résultat :** l'année passe « en cours » une fois la précédente clôturée.

### P3. Inscrire un élève
- **Qui :** secrétaire, directeur.
- **Règles :** recherche d'abord (doublons, insensible aux accents et majuscules) ; matricule
  d'école attribué hors ligne et conservé (D86) ; niveau et option fixés, classe vide (D97) ;
  refus si déjà inscrit cette année (R10) ; refus si impayé bloquant d'une année précédente
  et choisi par l'école (D143) ; frais créés dès l'inscription (D61).
- **Résultat :** une inscription « inscrite, non répartie ».

### P4. Réinscrire un élève (année suivante, même école)
- **Règles :** même matricule (D86) ; tutelles reconduites (D25) ; niveau proposé d'après la
  décision de fin d'année (D34) ; blocage éventuel pour impayé (D143).

### P5. Répartir dans les classes
- **Qui :** censeur, secrétaire.
- **Règles :** individuelle ou en masse ; une répartition massive place ce qui peut l'être et
  **nomme** ce qui coince ; contact principal exigé (D146) ; capacité de salle **signalée,
  jamais bloquante** ; suffixes d'homonymes recalculés (D88) ; répartition refaisable tant
  qu'il n'y a ni note ni absence (D97).

### P6. Changer un élève de classe
- **Règles :** un seul geste pour l'école ; déplacement simple sans note ; sinon nouvelle
  inscription reliée (R11) ; matricule et tuteurs suivent ; ne compte pas comme un départ
  dans les effectifs.

### P7. Enregistrer un départ
- **Règles :** date dans l'année, motif ; rien n'est effacé (R12).

### P8. Clôturer une période
- **Règles :** verrouille les notes du cycle (R8) ; produit les bulletins figés (T2).

### P9. Clôturer l'année
- **Règles :** refus s'il reste des élèves sans classe (R7) ; ensuite, plus aucune écriture.

### Points métier à confirmer pour T0 et T1
- **[HYPOTHÈSE]** La référence ne dit pas si le **matricule national** doit être attribué
  par le moteur dans cette phase, ou seulement préparé (colonne vide). Proposition :
  préparé en T1, attribué en T3 (synchronisation).
- **[HYPOTHÈSE]** Import Excel/CSV inclus dans T1 (Q5).
