# ERREURS — Registre des erreurs et de leurs parades

Tenu par le skill `/registre-erreurs`. **À relire avant de coder : « Règles tirées ».**

## Règles tirées
1. SQL construit dans le code (nom de table constant) : `sqlx::AssertSqlSafe(sql)`, jamais `&str` d'un `format!`. (E-001)
2. Test qui échoue sur `PoolTimedOut` : PostgreSQL est arrêté → `./scripts/dev-db.sh`. (E-002)
3. Une valeur figée dans un test se calcule **hors du code testé** (autre outil, autre langage). (E-004)
4. `sum()`, `avg()` en PostgreSQL rendent `numeric` : caster (`::bigint`) avant de lire en `i64`. (E-005)
5. Dans `tokio::join!`, ne passer que des références à des variables déjà liées, pas à des temporaires. (E-006)
6. Rien après le module `#[cfg(test)]` d'un fichier ; `if let` imbriqués → chaîne `if let … && …`. (E-007, E-009)
7. Tout service qui **change des droits** prend le verrou de l'école puis relit les droits de l'auteur **dans** la transaction. (E-010)
8. Chaque protection (verrou, version, garde-fou) a un test qui échoue quand on la retire : faire la contre-épreuve. (E-010, E-013)
9. Jamais `$1`, `$2`… ni `$ARGUMENTS` dans un `SKILL.md` : ils sont remplacés par les arguments d'appel. (E-011)
10. Une contrainte qu'un utilisateur peut heurter a une traduction **exacte** (code et message précis), pas seulement une règle par suffixe. (E-012)
11. Avant de poser une **[HYPOTHÈSE]**, chercher aussi dans le code et les tests de la référence (`server/core`, `server/data`, `server/tests`), pas seulement dans `modele-donnees.md`. (E-014)
12. Une seule question à la fois au porteur du projet, sans « ou » : une réponse « Oui » doit être sans ambiguïté. (E-016)
13. Expliquer une notion technique par son effet concret pour l'école, avec un exemple, avant le vocabulaire. (E-017)
14. Avant `cargo add`, vérifier les fonctionnalités de la version qui sera prise : elles changent d'une version majeure à l'autre. (E-018)
15. Requête en macro SQLx : nommer **toute** colonne calculée et toute colonne en double (`AS role_id`) ; `AS "x!"` pour forcer non nul (EXISTS, IS NULL, coalesce, expression), `AS "x?"` pour une colonne de LEFT JOIN. (E-020, E-021, E-022)
16. Après tout changement de requête ou de migration : `./scripts/sqlx-prepare.sh`, puis commiter `.sqlx/` ; `test.sh` refuse un cache périmé. (E-024)
17. Migration : une contrainte ou un index qui cite `deleted_at` (ou une autre colonne commune) se pose **après** `outil_preparer_table`, par `ALTER TABLE`. (E-025)
18. Paramètre SQL dans `coalesce`, `unnest` ou une expression : le caster (`$1::int2[]`, `$1::uuid[]`) pour que la macro connaisse son type. (E-026)
19. Les futurs des services (`rejouer(async || …)`) ne passent pas à `tokio::spawn` : tester la concurrence avec `tokio::join!` et un drapeau partagé. (E-027)
20. Une contre-épreuve qui change du SQL du cœur se compile **avec la base** (`SQLX_OFFLINE=false`, `school_compile`) ; une sortie de test vide cache une erreur de compilation : lire la fin de la sortie. (E-028)
21. Avant d'ajouter un verrou, chercher si la ligne est déjà verrouillée plus haut dans la transaction. (E-029)
22. Un calcul automatique qui écrit d'autres lignes (numéros d'homonymes) change leur version : ne pas exiger de version pour une action que l'état protège déjà. (E-032)
23. Ordre des verrous : la ligne « parente » que le calcul réécrit (la classe) **avant** la ligne visée (l'inscription), partout. (E-033)
24. Une contre-épreuve de concurrence qui passe encore : chercher le cas où le résultat est **faux** (pas seulement bloqué), le rejeu masque les interblocages. (E-033)
25. Code attendu d'un refus de la base : un déclencheur `BEFORE` passe avant les CHECK et les clés étrangères ; une traduction de famille Intégrité rend le code `INTEGRITE`. (E-034)
26. Une règle « la moins remplie d'abord » annule les critères qui regroupent ; une limite « part égale » ne garantit pas seule l'écart d'un : limiter aussi le nombre de classes qui l'atteignent. Vérifier un algorithme par un test de propriété sur des données variées. (E-037)
27. Une ligne qui a bougé entre sa lecture et son verrou : verrouiller aussi sa nouvelle dépendance et continuer, plutôt que refuser un utilisateur qui n'a rien fait de mal. (E-038)
28. Une ligne verrouillée après une attente est relue, mais une sous-requête (`EXISTS`) de la même instruction peut voir l'état d'avant : verrouiller la ligne seule, puis vérifier le reste par une autre requête. (E-040)
29. Une opération qui fait pointer une fiche vers une autre (fusion, remplacement) : rediriger ce qui pointait déjà vers la fiche qui disparaît, sinon des chaînes se forment. Le tester avec trois fiches. (E-041)
30. « Année clôturée » ne veut pas dire « inscriptions closes » : une inscription garde son statut `inscrit` dans une année clôturée. (E-042)
31. Une trace enregistre la valeur **retenue** (nettoyée), pas la saisie brute. (E-043)
32. Contre-épreuve compilée avec la base : la même `DATABASE_URL` (`school_compile`) pour compiler **et** lancer ; l'URL d'une base vide recompile les macros contre elle et tout casse. (E-044)
33. Une table citée dans un test se vérifie dans les migrations avant d'écrire la requête. (E-045)
34. Contre-épreuve : vérifier que la modification a pris (`assert` sur le texte remplacé, ou `diff`) avant de conclure qu'une protection est inutile ; éditer par script Python, pas par `sed`. (E-047)
35. Test de concurrence : faire partir **chaque côté le premier** selon les tours, et vérifier (une fois, à la main) que chaque issue se produit ; sinon la course n'est jamais jouée. Quand l'action ne se répète pas (clôture), la rejouer par un cycle (réouverture puis fermeture). (E-048)
36. Les décalages d'un test de concurrence restent **plus courts que le service** (0 à 5 ms) : à 10 ms, un service rapide a fini avant que l'autre parte. (E-051)
37. Une clippy `type_complexity` dans un test : nommer le tuple par un `type`. (E-050)
38. Deux appels de service en parallèle dans un test : `tokio::join!`, pas `tokio::spawn` (« Send n'est pas assez général »). (E-054)
40. Une table **locale** n'a pas de déclencheur de journal (`DROP TRIGGER <t>_journal` après `outil_preparer_table`) : un test le vérifie pour chaque base. (E-057)
41. Un état reçu d'un partenaire dit **de qui** il parle ; le client vérifie que c'est bien lui avant d'agir dessus. (E-058)
42. Un service du cœur doit pouvoir tourner derrière une route Axum : pas de fermeture
    asynchrone générique (`AsyncFnMut`) dans son chemin ; le rejeu s'écrit `rejouer!(async { … })`,
    et un test de route appelle au moins un service. (E-060)
43. Un test qui compte des lignes « de même personne » compte par une clé **normalisée**
    (téléphone, forme sans accents ni majuscules), et chaque contre-épreuve doit le faire
    échouer ; sinon il peut passer sans la protection qu'il prétend vérifier. (E-062)
39. Synchronisation : une copie en attente est **dépassée** dès qu'une copie plus récente de la même ligne passe ; sinon, réessayée, elle écrase la nouvelle. (E-055)
44. Un service qui crée une ligne ne la réécrit pas dans la même transaction (la version
    passe à 2 alors que l'appelant attend 1) : tout calculer dans l'`INSERT … SELECT`. (E-066)
45. Disque du conteneur limité : `CARGO_INCREMENTAL=0` pour les longues séries de builds,
    `cargo clean` si `target` dépasse quelques dizaines de Go. (E-065)
46. Une ligne écrite par un service A et retirée « par état complet » par un service B : B
    doit savoir la reconnaître (marque en base) et ne pas la retirer ; à tester avec B
    rejoué **après** A, comme le fait un téléphone hors ligne. (E-072)
47. Une protection « rien ne reste sans appui » se vérifie au retrait **et** à toute
    modification qui rétrécit l'appui (dates, matière, élève). (E-073)
48. Une règle gardée **deux fois** (service et base) : le test vérifie la **famille** du refus
    du service (Validation, Métier…), sinon la base masque le retrait du contrôle du service.
    Et dans un test, une requête SQL ponctuelle s'écrit sans macro (`query_as`), le cache
    `.sqlx/` ne couvrant pas les tests. (E-076)
49. Une écriture « anodine » (réimpression, rattachement) **change la version** de la ligne :
    relire la version après elle avant un service à verrou optimiste. Et quand service et
    base gardent la même règle avec le même code et la même famille, la contre-épreuve se
    fait sur chacun par un test qui contourne l'autre (SQL direct pour la base). (E-077)
50. Après **toute** retouche d'une requête `query!` (même un paramètre), relancer
    `./scripts/sqlx-prepare.sh` avant les tests : le cache hors ligne ne la connaît plus.
    Une fonction générique du domaine sur des codes (`String`) borne par `Clone`, pas
    `Copy`. (E-078)
51. Une durée passée à SQL : un nombre de secondes (`$1::bigint * interval '1 second'`), pas
    un texte `::interval`. Un test de synchronisation commence par un vrai dépôt : la clé ne
    sait de quelle école elle est qu'après lui. (E-079)
52. Le type d'un champ de vue se lit dans la migration (`smallint` → `i16`) ; un libellé
    attendu par un test se lit dans le référentiel, pas dans le nom d'une variable. (E-080)
53. Un test de concurrence se répète (au moins 5 tours) et sa contre-épreuve se fait
    toujours : un seul tour peut passer sans la course. Une nouvelle permission du portail
    entre dans la liste `PORTAIL`, et les listes attendues **de chaque rôle** (parent, élève)
    se mettent à jour avec elle. (E-081, E-083)
54. Toute contrainte nommée se traduit, même sur une table locale du cloud. Un test qui
    crée un `reqwest::Client` installe d'abord le fournisseur `ring`. (E-082)
55. Une colonne se vérifie dans **la dernière** migration qui touche la table (une colonne
    peut avoir été retirée) ; un service sans contexte ne suppose pas l'année « en cours » :
    les jeux d'essai la laissent « en préparation ». (E-084)
56. Un test lit la version d'une ligne avant de la modifier, jamais `1` en dur : une passe
    automatique (clôture des messages) peut l'avoir changée. (E-085)
57. Un corps JSON reçu de dehors est contrôlé **à toute profondeur** (`serde_ignored`) :
    `deny_unknown_fields` sur l'enveloppe ne protège pas les types imbriqués. (E-086)
58. Un fichier de test qui inclut `bases` ou `commun` ne remet pas `#[allow(dead_code)]` :
    ces modules l'ont déjà en attribut interne (clippy `duplicated_attributes`). (E-086)
59. Avant la contre-épreuve d'un verrou, chercher les verrous déjà pris sur la même ligne
    (autres déclencheurs, qui passent par ordre alphabétique, clés étrangères, service) :
    un test qui passe sans le verrou n'est pas forcément faux. (E-087)
60. Avant un `CREATE OR REPLACE FUNCTION`, chercher **sa dernière définition dans toutes les
    migrations** (`grep -l "FUNCTION nom"`) et partir d'elle : la première version a pu être
    complétée depuis. (E-088)
61. Une ligne **globale** (élève) peut être écrite par deux écoles : toute copie d'une ligne
    venue d'ailleurs (transfert, import) se teste **jusqu'au cloud**, à trois bases, en
    vérifiant `conflit_sync` vide. (E-089)
62. Un type de retour en tuple de quatre champs ou plus (`Vec<(…)>`) passe par un alias
    `type` : clippy `type_complexity` le refuse, tests compris. Dans un test, une note
    « dispensé » exige une dispense accordée ; calculer la mention attendue en pourcentage de la
    base avant de l'écrire. (E-090)
63. Dans un test : `expect_err("…")`, jamais `unwrap_err()` (clippy `unwrap_used`) ; un refus
    de droit a le code `INTERDIT` ; un garde-fou de déclencheur à deux conditions se contre-éprouve
    condition par condition, avec un test pour chacune. (E-091)
64. Dans une fonction SQL (`LANGUAGE sql`), un paramètre qui porte le nom d'une colonne d'une
    table de la requête est caché par la colonne, sans erreur : nommer les paramètres `p_…`.
    Une nouvelle lecture du portail change la liste attendue des tests du portail. (E-092)
65. Une colonne générée (`GENERATED ALWAYS … STORED`) ne s'écrit pas : toute copie de ligne
    (`INSERT … SELECT *`, `jsonb_populate_record`) nomme ses colonnes écrivables. Une unicité
    qui sert de cible de clé étrangère ne peut pas être partielle : vérifier, avant de rendre
    une ligne supprimable, qu'elle ne bloque pas sa recréation. (E-093)
66. Shell : pas d'apostrophe dans le message de `${VAR:?message}` (bash la prend pour un
    guillemet ouvert) ; une requête SQL sur plusieurs lignes se lit par `read -r -d '' v <<'SQL'`.
    Un script d'exploitation s'essaie de bout en bout (`bash -n` ne suffit pas). (E-094)
67. Un test qui lit la configuration utilise des noms de variables propres au test : une
    vraie variable d'environnement (`DATABASE_URL` de la machine) l'emporte sur le fichier. (E-095)
68. Une migration ajoutée seule n'est pas vue par `sqlx::migrate!` sans
    `cargo:rerun-if-changed` sur le dossier des migrations (`crates/coeur/build.rs`) : après une
    nouvelle migration, vérifier dans la base qu'elle est appliquée. (E-096)
69. Une lenteur se mesure avant de se corriger (`pg_stat_user_functions`, `auto_explain`, un
    essai isolé dans une base jetable) : une fonction SQL qui renvoie des lignes porte son
    estimation (`ROWS`), et un déclencheur par ligne ne relit jamais « toutes les lignes de la
    transaction ». (E-096)
70. Une fiche globale (élève, compte) reçue d'une école se vérifie comme une ligne d'école :
    l'école doit y avoir un lien (inscription, affectation). (E-096)
71. Un lien qu'une école envoie (inscription, affectation) ne prouve rien : elle peut le
    fabriquer. Une vérification de sécurité s'appuie sur un fait noté par le cloud lui-même
    (`origine_fiche`, rattachement confirmé, exeat), et s'essaie avec des lots coupés court
    (`synchroniser(…, 7)`) : un parent et son enfant peuvent arriver dans deux lots. (E-097)
72. Un déclencheur qui lit une table, et une opération de masse dans une seule transaction,
    refont leurs plans (`plan_cache_mode = force_custom_plan` ; `base::operation_de_masse`) :
    un plan gardé, fait quand la table était vide, la parcourt à chaque ligne. Le test de schéma
    le vérifie pour les déclencheurs. Une requête filtrée sans le prédicat d'un index partiel
    ne s'en sert pas : regarder les parcours par table (`pg_stat_user_tables`) après une
    mesure à une autre taille. (E-098)
73. Un écran montré à une permission doit pouvoir **s'ouvrir** avec elle : sa première
    lecture accepte au moins cette permission. Tester chaque rôle par défaut sur le parcours
    de ses écrans de tous les jours, par les routes (`le_comptable_trouve_l_eleve_a_encaisser`),
    pas seulement le menu. (E-099)
74. Un écran du bureau suit la charte du skill `/design-ecran` (D-104) ; « épuré » veut dire peu
    d'éléments, pas sans couleur ni icône (E-100), et « moderne » ne veut pas dire décoré :
    ni dégradé, ni cercle, ni reflet, ni carte qui se soulève (E-178). Toute capture envoyée
    est annoncée « application réelle » ou « maquette ».
75. Une valeur qu'un écran propose (date, type, base) vient du moteur et doit pouvoir être
    **acceptée** par le service qui la recevra : l'essayer hors des jours ordinaires
    (vacances, avant l'année). Avant un essai du bureau, reconstruire `serveur-ecole` : le
    script réutilise le binaire existant. (E-101)
76. Une classe CSS d'un écran porte un nom qui lui est propre (`.puce`, pas `.etiquette`, déjà
    prise par les formulaires) : avant d'en ajouter une, chercher le nom dans `style.css`. Le
    parcours vérifie que les étiquettes d'un formulaire se lisent. (E-102)
77. Avant tout écran ou service, `/regles-prealables` : chercher dans les décisions validées et
    la référence chaque notion de la tâche (avec ses synonymes) ; le plan les respecte ou le dit.
    Inscription ≠ répartition (D96). (E-103)
78. Une heure envoyée par l'écran au moteur (`time::Time`) s'écrit `hh:mm:ss.0` ; un champ `<input type="time">` donne `hh:mm` : compléter avant l'envoi. (E-104)
79. Une vérification du parcours doit distinguer la bonne réponse des valeurs par défaut du moteur : vérifier ce que seul le choix fait voir (la matière de l'enseignant choisi), pas un trait commun à plusieurs choix. (E-105)
80. Quand un réglage change sous des données déjà posées (horaires, enseignant), essayer aussi l'opération suivante (recopier, publier, fixer), pas seulement l'affichage. (E-106)
81. Un contrôle ne porte que sur ce qui change : une ligne devenue hors règle (horaires changés, enseignant parti) doit rester modifiable pour le reste, et être signalée. (E-107, E-108, E-110)
82. Un avertissement d'écran qui permet de confirmer lit exactement la même condition que le refus du service. (E-109)
83. « Signalé à X » dans une décision veut dire que **X** le voit de lui-même (carte, liste), pas
    que l'auteur de l'action reçoit l'information. (E-113)
84. Deux périodes qui se chevauchent ne partagent pas forcément un jour de semaine donné :
    comparer les jours concernés, pas seulement les bornes. (E-114)
85. « Les cours de X » un jour donné sont ceux qu'il **fait** ce jour-là (remplacements compris),
    pas ceux de sa semaine type. (E-117)
86. Toute saisie faite à la main doit pouvoir être retirée (tracé) : le vérifier en écrivant
    l'écran, avec le texte des refus lu dans ce contexte. (E-118)
87. Une fonction SQL qui lit tout un jour se met dans un `WITH … AS MATERIALIZED` avant d'être
    jointe, et se mesure sur la grosse école. (E-119)
88. Une règle « suit l'élève dans l'année » se teste avec un changement de classe au milieu, sur le
    serveur **et** au tirage du téléphone. Le verrou se prend sur l'élève. (E-120, E-122, E-123)
89. Un test de double envoi se répète plusieurs tours : au premier, une connexion s'ouvre encore et
    les deux envois ne se croisent pas. (E-123)
90. Une réponse qui arrive tard ne touche pas à ce que la personne vient d'ouvrir ou de taper : le
    panneau se ferme au clic qui change la liste, jamais à l'arrivée de la réponse. (E-124)
91. Ce qui manque se cherche sur le même périmètre que ce qui est compté : si le calcul suit la
    chaîne d'inscriptions, le contrôle la suit aussi ; tester avec un changement de classe. (E-125)
92. Une demande a deux délais : court pour joindre le serveur, long pour attendre un gros travail ;
    comparer au pire temps mesuré, sur une machine plus lente. (E-126)
93. Une page à imprimer s'essaie en PDF avec le cas le plus long (matières, textes), et se regarde :
    l'écran ne montre ni les débordements ni le fond imprimé. (E-128)
94. Un écran qui remplace des routes par les siennes garde les anciennes au catalogue tant qu'elles
    sont servies ; après tout changement de route, lancer `cargo test -p synchro --test bureau`. (E-129)
95. De l'ouverture de l'année suivante à la clôture de l'ancienne, deux années vivent ensemble : tout
    essai qui touche un élève, l'argent ou l'année se refait avec les deux ouvertes. (E-130 à E-132)
96. Toute annulation d'un parent se vérifie contre la naissance d'un enfant au même instant, dans la
    base aussi ; et tout passage d'état demande : « l'ancien état peut-il encore se terminer ? »
97. Une contre-épreuve « non vue » s'explique avant de compléter le test : elle peut montrer un défaut
    des données. Une liste datée se vérifie dans dix ans aussi. (E-136)
98. Quand une ligne précise remplace une ligne générale (série, classe, élève), ce qui était accroché à
    la générale la suit, dans les deux sens ; sinon rien n'est perdu mais tout semble l'être. (E-137)
99. Quand deux lignes peuvent couvrir la même chose, on dit laquelle l'emporte, partout de la même façon, et retirer
    l'une se calcule en regardant l'autre. (E-138)
100. Rendre une ligne retirable : chercher **toutes** les tables qui la citent (`REFERENCES`), ce qui la recopie d'une
    année à l'autre, et ce qui peut naître pendant le retrait. (E-139)
101. Désactiver une personne ou une chose (`actif = false`) : chercher toutes les lectures qui comptent encore ce qui
    s'y rattache (« attribué » ne veut pas dire « enseigné »). (E-140)
102. Ce qu'une personne recopie à la main (code, clé) évite les signes qui se confondent, et ce qui a déjà été
    remis reste accepté. (E-141)
103. Contre-épreuves en parallèle : un fichier de test au nom différent par copie (SQLx tire le nom de la base de
    celui du test), et d'abord un témoin sans mutation, qui doit passer. (E-143)
104. Un pli (`<details>`) dont l'ouverture est calculée : garder l'état dans l'écran, et essayer d'y agir **deux
    fois** de suite. (E-144)
105. Une liste reprise de la référence (droits par défaut) se compare aussi à ses **phrases**, pas seulement à son
    tableau : le tableau peut être en retard sur la décision.
106. Un refus venu d'un autre serveur ne doit pas se confondre avec la session de la personne : 401 est réservé à la
    session du poste.
107. Un écran lent se mesure sur l'école de 3 000 élèves **par la route réelle**, et la lenteur s'explique avant
    d'être acceptée : comparer à un écran voisin, puis au journal des requêtes lentes.
108. Un essai de droit vérifie aussi que **rien n'a été écrit** : un refus rendu après l'écriture passe inaperçu.
109. Deux choix qui s'excluent dans la vie (inscription ou réinscription) s'essaient **ensemble** : seuls, ils
    semblent justes.
110. Un partage se recalcule depuis le total, jamais depuis des parts déjà arrondies.
111. Un réglage lu au moment de l'affichage réécrit le passé. Ce qui engage l'école envers une famille se fige avec
    l'acte ; un réglage ne vaut que pour la suite.
112. Une colonne ajoutée à l'année rejoint aussitôt la reprise de `ouvrir_annee`, avec son essai.
113. Une mesure sur une table vide ne prouve rien : compter d'abord les lignes que l'écran doit lire.
114. La clé d'une liste (`{#each … (clé)}`) est unique dans les données, pas seulement d'habitude.
115. Un essai vérifie **lesquels**, pas seulement combien.
116. Un texte qui part en SMS s'essaie avec de vrais prénoms d'ici (Aïssatou) et chaque texte proposé tient en un SMS.
117. Une relève faite une fois par jour ne se marque « faite » qu'après avoir écrit ce qu'elle a trouvé.
118. Un champ proposé à l'écran a toujours une valeur pour ce fait ; sinon il laisse un trou dans la phrase.
119. Avant une vérification complète, regarder la place libre ; compiler les essais sans informations de débogage.
120. Fermer une voie (canal, compte, droit) traite aussi ce qui y attend déjà, pas seulement ce qui arrive ensuite.
121. Un délai qui empêche un travail de commencer doit aussi le clore, sinon il reste ouvert pour toujours.
122. Une somme commune à toutes les lignes se calcule une fois, pas une fois par ligne.
123. Pendant qu'une autre année se lit, l'écran ne laisse rien ouvrir de l'ancienne (`inert={charge && !panneau}`).
124. Un délai imposé à quelqu'un se compte jusqu'au jour où il agit, jamais jusqu'au jour où l'école le lit.
125. Une demande vise une chose qui a pu changer depuis (corrigée, retirée, déjà faite) : essayer chacun de ces cas ; il doit
     toujours rester une réponse possible.
126. Un détail coûteux (fonction de base par ligne) ne se lit que pour la page affichée, pas pour toute la liste.
127. Ce que « Aujourd'hui » compte doit pouvoir tomber à zéro : essayer chaque compteur avec une année clôturée, où la base
     n'écrit plus.
128. Une personne peut être désignée par deux fiches (compte, enseignant) reliées après coup : ses listes en montrent une.
129. Un texte libre passe à la ligne (jamais `white-space: nowrap` sur ce qu'une personne a écrit) ; le parcours vérifie à
     chaque capture que la page ne déborde pas à droite.
130. Une couleur s'écrit une seule fois, dans les variables de `bureau/src/theme.css`, avec son clair et son sombre ; jamais dans une
     règle ni dans un écran. Pour dire « annulé » ou « éteint », du gris, pas de transparence : le texte doit se lire. Le
     parcours mesure le contraste de chaque texte.
131. Avant de nommer une classe de style, chercher si le nom existe déjà : la seconde règle abîme l'écran de la première, et
     aucun essai de texte ne le voit. Regarder aussi les captures des écrans qu'on n'a pas touchés.
132. Un écran s'essaie aussi à la plus petite fenêtre permise. Une carte qui cache ce qui dépasse trompe le contrôle de la
     page : contrôler chaque boîte.
133. Une réponse à un geste se voit de l'endroit où le geste se fait : essayer en bas de la liste, pas seulement en haut. Ce
     qui retire ou annule se confirme en rouge, jamais dans la couleur de « Enregistrer ».
134. Un modèle à suivre se regarde en entier avant de coder : écrire la liste de ses pages et cocher chacune ; dire au
     porteur du projet ce qui n'a pas été vu.
135. Une fenêtre s'essaie avec sa fiche la plus longue : le titre, la croix et les boutons restent atteignables, et rien n'est
     plus large qu'elle.
136. Une lecture qui part de l'inscription du jour perd ce qui s'est passé dans la classe d'avant : tout calcul par élève suit
     la chaîne de ses inscriptions, et s'essaie avec un élève qui change de classe au milieu (D33).
137. Une personne qui a le droit d'écrire doit pouvoir lire, et un écran doit l'y mener : suivre chaque droit jusqu'au geste.
     Lire, écrire et compter emploient la même règle.
138. Un compteur de travail à faire s'essaie jusqu'à zéro, et quand le travail est confié à un autre. Une condition corrigée
     dans une lecture se cherche dans toutes les autres (`grep` de la table).
139. Un calcul figé puis refait reprend les mêmes candidats ; on ne remplace pas ce qui n'a pas changé.
140. Un geste qui ouvre beaucoup de choses d'un coup a son retour en arrière, tant que rien n'est fait dessus.
141. Une information gardée pour plus tard (résultat à publier) se cherche partout où elle paraît : la note seule la révèle.
142. `CREATE OR REPLACE FUNCTION` oublie les réglages de la fonction : récrire `SET plan_cache_mode = force_custom_plan`.
143. TypeScript réunit sans rien dire deux `interface` du même nom : chercher le nom dans `types.ts` avant de le prendre.
144. Pendant un parcours du bureau, ne toucher ni aux migrations ni au code Rust : le serveur et la base d'essai doivent venir
     des mêmes sources.
145. Une ligne en grille compte ses colonnes : une carte à laquelle on ajoute une donnée se regarde aussi dans la liste. Une
     classe sans élève n'est ni « finie » ni « à faire ».
146. Un fait qui peut arriver avant ou après une décision s'essaie dans les deux ordres ; l'écran de la décision doit le lire.
147. Ce qui est gardé « à compléter » a un écran où le terminer, ouvert à la personne qui l'a saisi.
148. Une écriture en lot se fait à deux en même temps dans l'essai : verrouiller les lignes, dans le même ordre, avant de
     regarder ce qui existe déjà.
149. Une liste « officielle » ne contient que ce qui vient de la source officielle, pas ce que l'école a décidé elle-même.
150. Un renvoi ouvre l'endroit où le geste se fait vraiment : un écran construit, sur la bonne année et la bonne rubrique.
151. Une phrase qui dit ce que fait un geste se vérifie dans le service, avec une date passée et une date à venir.
152. Une même suite d'essais ne se lance pas deux fois à la fois : les deux prennent les mêmes bases et se gênent. Des suites
    différentes, oui.
153. Un long travail à l'écran ne se perd ni en allant voir un autre écran, ni en fermant sans le savoir.
154. Un refus qui résume (« rien à importer ») dit aussi la vraie raison, avec la première ligne en cause.
155. Un essai de concurrence impose l'ordre (un verrou tenu, puis lâché) ; deux appels lancés ensemble ne tombent pas toujours au
     mauvais moment.
156. Une lecture de fichier s'essaie avec un vrai fichier d'école : titre au-dessus, lignes vides, total en bas, plusieurs feuilles,
     deux informations dans une case.
157. Une erreur corrigée se cherche aussi dans les copies du même code (`grep`) avant de la dire réglée.
158. Un même niveau a deux noms (« 13ème » et « Terminale », « 6ème année » et « CM2 ») : essayer chacun, seul, ensemble, avec la série
     et la lettre.
159. Un document qui part ailleurs a une date de fin : ce qui est marqué après le départ n'en fait pas partie.
160. Une colonne ajoutée se suit jusqu'aux appareils : `tirage.rs` envoie toute la ligne ; retirer ce qui n'est pas pour tous.
161. Un essai de navigateur règle sa langue par `LANGUAGE`, son alphabet par `LC_ALL=C.UTF-8` : une langue non installée fait perdre
     les accents d'un nom de fichier.
162. Une mesure « sans effet » se vérifie : regarder que les données ajoutées sont bien là avant de lire les durées.
163. Un nouvel écran s'essaie aussi dans la vraie application (écran virtuel), avec chaque état de passage : liste ouverte, second
     geste, refus après une réussite.
164. Un échec qu'on ne comprend pas : garder la base au moment de l'échec et lire les données, avant toute explication.
165. Une réponse qui arrive tard ne défait pas ce que la personne a fait entre-temps : bouton en attente, ou réponse ignorée. L'essai
     ralentit le serveur pour le voir.
166. Une liste écrite par le moteur se parcourt par son rang, jamais par son texte : deux lignes peuvent dire la même chose.
167. Une case remplie n'est jamais jetée sans le dire : ou elle part, ou l'écran dit ce qui manque à côté.
168. Un service se protège sans compter sur l'écran qui l'appelle ; l'essai l'appelle directement et regarde que rien n'est écrit.
169. Quand un écran exige une étape (un contact avant la classe), une autre page de l'application permet de la faire à tout moment.
170. Une phrase qui promet un effet (« ses notes comptent ») se vérifie jusqu'au document final (le bulletin), pas au calcul du milieu.
171. Un écran terminé : chercher son nom dans tout `parcours.mjs` avant la vérification complète ; une étape ancienne peut compter dessus.
172. Un service écrit avant une nouvelle table qui cite les mêmes lignes se rejoue avec elle : lister les clés étrangères vers ce qu'il déplace.
173. Un geste qui déplace ou retire des lignes à l'école se vérifie jusqu'au cloud, par petits lots : le cloud a ses propres refus.
174. Une phrase avec un nombre se lit avec 0, 1 et 2, verbe compris. Dans Svelte, un texte qui commence juste après `{#if}` perd son espace.
175. Un geste définitif sur une fiche commune à plusieurs écoles a son propre contrôle au cloud : le droit de la modifier ne suffit pas.
176. Des données ajoutées au milieu du parcours suivent l'année jusqu'au bout : penser à la clôture qui vient après.
177. Une ligne que deux serveurs écrivent (le compte d'une famille) : dire, colonne par colonne, qui a raison, et l'essayer avec une vieille copie renvoyée.
178. Un refus se vérifie sur le service, pas sur l'écran qui le relit : l'écran refuse aussi, et cache un service qui aurait écrit.
179. Le type d'un écran (`types.ts`) se copie d'une vraie réponse du moteur, surtout pour une énumération à contenu ; le vérificateur ne voit pas l'écart.
180. Un défaut vu à l'œil sur un écran se cherche ensuite par l'essai sur tous les écrans, avant de le corriger à un seul endroit.
181. Une phrase qui cite deux choses les range par leur nom, jamais par leur identifiant. Un essai qui échoue une fois sur dix dit vrai : chercher la cause, ne pas relancer.
182. Tout ce qui se devine (mot de passe, code reçu, code imprimé) passe par la même garde contre les essais répétés : chercher les autres portes quand on en ferme une.
183. Un état que l'école change à la main (année « démarrée ») peut être oublié : quand une date dit la même chose, c'est elle qui parle à la famille.
184. Une réponse qui parle d'une personne ne se garde pas sur le disque du navigateur : `no-store`, essayé sur la réponse elle-même.
185. Un écran ne promet pas ce que le serveur ne fait pas encore (un SMS simulé) : le serveur le dit, l'écran le cache, et le serveur refuse aussi.
186. Avant une longue vérification, regarder la place libre (`df -h /`) : `target/` et les bases `_sqlx_test_annexe_…` grossissent à chaque essai.
187. Un message de refus parle de ce qui vient d'être envoyé : il s'efface dès qu'on corrige.
188. Un disque plein qui revient a une cause : la chercher (qui écrit, quand) avant de nettoyer une fois de plus. Les compilations de développement se
     font sans fichiers de débogage ni cache incrémental (`[profile.dev]`).
189. Une lecture faite pour les familles ne rend que ce que l'école imprime ou publie : relire **chaque champ** du type partagé avec le bureau, pas
     seulement les lignes. Un champ que l'écran ne montre pas part quand même sur le réseau.
190. Un essai qui vérifie une absence (« rien de la personne d'avant ») attend d'abord un signe que **seul** l'écran visé peut donner ; et l'on retire la
     protection pour voir l'essai échouer.
191. Un état qui attend quelqu'un (« à expliquer », « en attente ») se relit pour une année close : plus personne ne répond, il ne promet plus rien.
192. Un refus peut faire disparaître le formulaire qui l'a reçu : la raison doit rester à l'écran, et l'essai regarde ce qui s'affiche **après** le refus.
193. Réécrire un fichier par un script garde son droit d'exécution et ses fins de ligne : écrire dedans, jamais le remplacer par un neuf ; `scripts/test.sh` refuse un script non exécutable.
194. Un outil de PostgreSQL reçoit ses options **avant** l'adresse, et `-w` : sous Windows (version 16), ce qui suit l'adresse est ignoré, et une question posée sans fenêtre bloque tout. `essai-windows.sh` reproduit ce comportement (`POSIXLY_CORRECT`).
195. Un programme long dit chaque étape au moment où elle commence, et un essai long a une limite de temps et montre ce qui tournait : sans cela, un blocage ne se comprend pas.
196. Un programme livré se construit et **se lance** sur le système où il servira. « Il compile » et « il marche sous Wine » ne prouvent rien pour un vrai Windows.
197. Ce qui relance un programme garde la raison de son dernier arrêt : un arrêt avant l'ouverture du journal ne laisse sinon aucune trace.
198. Une réponse qui ne doit rien trahir se compare **sur la durée**, refus compris : la même suite de demandes pour un compte vrai et un compte inventé
     doit donner la même suite de réponses.
199. Deux verrous pris l'un après l'autre portent chacun leur sorte (`compte:`, `reseau:`) : deux valeurs de sortes différentes peuvent s'écrire pareil.
200. Un essai de demandes simultanées prouve quelque chose seulement si, le verrou retiré, il échoue : assez de tâches, parties ensemble, près de la limite.
201. Un service posé par un paquet du système ne se relance pas toujours seul : lire son réglage, et l'essai arrête brutalement **chaque** programme de
     la chaîne, pas seulement le nôtre.
202. Dans un essai d'écran, compter ou lire tout de suite n'attend rien : attendre d'abord ce qu'on va compter, lire ou cocher.
203. Un `curl` dans un script a toujours un délai (`-m`) : sans lui, une connexion perdue attend sans fin et le script paraît mort.
204. Les choix qu'un écran propose viennent du moteur, et le moteur les accepte tous : un essai les envoie un à un, dans chaque mode.
205. Une heure donnée par un appareil se compare à celle du serveur **avant** de dater quoi que ce soit, pas seulement pour prévenir.
206. Ce qui prévient des écrans peut être fermé pendant une attente réseau : il finit son travail, et ne prévient plus.
207. Un écran qui ne montre que « le moment présent » cache ce qui reste à faire d'avant ; et un essai à l'heure réelle se pense pour toutes les heures.
208. Un script de contre-épreuve peut être arrêté au milieu : vérifier `git diff` ensuite, et remettre la copie de sauvegarde.
209. Sur un téléphone, une page reste ouverte des jours : avant d'enregistrer, vérifier qu'elle parle encore d'aujourd'hui.
210. Un essai réseau imite le réseau de l'école, pas le nôtre : Wi-Fi sans Internet, données mobiles allumées. Là où l'essai réussirait de toute
     façon, il ne prouve rien.
211. Un fichier posé sous son nom définitif est d'abord forcé sur le disque (`fsync`), et se lit en supposant qu'il peut être vide.
212. Construire avant de démarrer le téléphone simulé, jamais pendant ; toute attente a une fin, et dit ce qu'elle voyait. (E-301)
213. Ce qu'un canal d'Android rend est une valeur simple ou `null` : jamais le résultat d'une fonction Kotlin qui ne rend rien. (E-302)
214. Un flux écrit dans un fichier puis coupé : écrire morceau par morceau (`RandomAccessFile`), et fermer toujours ; `IOSink.addStream` garde la main. (E-303)
215. Après la construction d'une application Android, lire ce qu'elle contient (`aapt dump badging`, `unzip -l`) : droits, nom, processeurs. (E-304)
216. Un service relancé par systemd peut échouer au premier essai : on attend qu'il réponde, on n'arrête pas sur sa première réponse. (E-305)
217. PowerShell 5.1 : `$PSScriptRoot` est vide dans `param()` ; le lire dans le corps du script. Un essai sous Linux ne le voit pas. (E-306)
218. Un essai qui dérègle une machine (réseau, réglages) la rend comme il l'a trouvée, ou le suivant la remet d'aplomb : les essayer l'un après l'autre. (E-307)
219. Dans un essai d'écran, rien ne se dessine entre « je vois le bouton » et « je le touche » : le clavier du téléphone va à son rythme. (E-308)
220. Un geste qui range une ligne (« vu », « retirer ») n'efface que ce qui est réglé : ce qui attend encore quelqu'un d'autre reste suivi. (E-309)
221. Une longue feuille à remplir se mesure pleine (soixante lignes) : taper dans une case ne redessine que sa ligne. (E-310)
222. « La même chose des deux côtés » comprend aussi « plus rien des deux côtés ». (E-311)
223. Un message qui passe (« enregistré ») ne recouvre jamais le bouton de la page suivante : elle le retire en s'ouvrant. (E-312)
224. Une seconde chance, dans un essai, va à l'outil qui se fige, jamais à ce qu'on essaie : un refus reste un échec. (E-313)
225. Changer une phrase de l'application : la chercher partout, y compris dans les essais qui ne tournent que sur GitHub. (E-314)
226. Un écran montre un seul instant : ce qu'il a gardé et ce qu'il relit en dessinant ne se mélangent pas. (E-315)

## Journal

### E-001 · 2026-12-20 · SQLx · SQL dynamique refusé à la compilation
- Symptôme : `E0521 borrowed data escapes` sur `sqlx::query(&sql)`.
- Cause : sqlx 0.9 exige une requête `'static` ; un `String` construit ne l'est pas.
- Correction : `sqlx::query(sqlx::AssertSqlSafe(sql))` (tests, référentiels, traces).
- Parade : règle 1 ; noms de tables pris dans des énumérations fermées (`TableTracee`).

### E-002 · 2026-12-20 · Environnement · Tests bloqués, base arrêtée
- Symptôme : `failed to connect to setup test database: PoolTimedOut`.
- Cause : le conteneur avait arrêté PostgreSQL.
- Correction : `./scripts/dev-db.sh`.
- Parade : hook de démarrage `.claude/hooks/session-start.sh` ; règle 2 ; `TESTING.md`.

### E-003 · 2026-12-20 · Rust · Avertissement clippy `match_like_matches_macro`
- Symptôme : clippy `-D warnings` refuse un `match` qui rend un booléen (`portee.rs`).
- Correction : `matches!`.
- Parade : `./scripts/test.sh` lance clippy à chaque étape.

### E-004 · 2026-12-20 · Tests · Test tautologique sur l'identifiant de référentiel
- Symptôme : le test « valeur figée » comparait la fonction à elle-même : il ne pouvait pas échouer.
- Correction : valeur calculée avec Python (`uuid.uuid5`) puis figée (`domaine/src/id.rs`).
- Parade : règle 3.

### E-005 · 2026-12-20 · PostgreSQL · `sum()` lu en `i64`
- Symptôme : `mismatched types; Rust type i64 (INT8) is not compatible with SQL type NUMERIC`.
- Cause : `sum(bigint)` rend `numeric`.
- Correction : `sum(version)::bigint` (`tests/referentiels.rs`).
- Parade : règle 4.

### E-006 · 2026-12-20 · Rust · Temporaire détruit dans `tokio::join!`
- Symptôme : `E0716 temporary value dropped while borrowed` (deux fois : `acces.rs`, `etablissement.rs`).
- Cause : `&demande(None)` ou `&salle(…)` créés dans l'appel ; le futur vit plus longtemps.
- Correction : lier la demande à une variable avant `tokio::join!`.
- Parade : règle 5.

### E-007 · 2026-12-20 · Rust · Code placé après le module de tests
- Symptôme : clippy `items_after_test_module` (`erreur.rs`).
- Correction : `impl From<ErreurValeur>` déplacé avant `#[cfg(test)]`.
- Parade : règle 6.

### E-008 · 2026-12-20 · Rust · Emprunt inutile dans `format!`
- Symptôme : clippy `useless_borrows_in_formatting` (`&code[..4].to_lowercase()`).
- Correction : retirer le `&`.
- Parade : clippy à chaque étape.

### E-009 · 2026-12-20 · Rust · `if` imbriqués
- Symptôme : clippy `collapsible_if` (`domaine/src/droits.rs`).
- Correction : `if let Some(f) = fonction && …` (édition 2024).
- Parade : règle 6.

### E-010 · 2026-12-20 · Concurrence · Deux directeurs se destituaient en même temps
- Symptôme : sans protection, les deux retraits réussissaient : école sans directeur (3 sur 3).
- Cause : chacun vérifiait les droits de l'autre avant que l'autre n'ait validé.
- Correction : verrou consultatif par école + droits relus dans la transaction (`acces/droits.rs`).
- Parade : test `deux_directeurs_ne_se_destituent_pas_en_meme_temps` ; règles 7 et 8 ; skill `/tranche-service`.

### E-011 · 2026-12-20 · Outils · Exemple SQL abîmé dans un skill
- Symptôme : le skill affichait « `id = 6b AND version = :` ».
- Cause : `$1` et `$2` d'un `SKILL.md` sont remplacés par les arguments d'appel du skill.
- Correction : exemple réécrit sans `$n` (`tranche-service/SKILL.md`).
- Parade : règle 9.

### E-012 · 2026-12-20 · PostgreSQL · Code d'erreur trop vague
- Symptôme : `CODE_DEJA_UTILISE` au lieu d'un message sur la fonction.
- Cause : `fonction_code_unique` n'était couverte que par la règle par suffixe `_code_unique`.
- Correction : traduction exacte `FONCTION_CODE_DEJA_UTILISE` (`erreur.rs`).
- Parade : règle 10 ; skill `/nouvelle-table`.

### E-013 · 2026-12-20 · Concurrence · Verrou optimiste et garde-fous vérifiés par contre-épreuve
- Symptôme : (préventif) un test de concurrence peut passer sans tester la protection.
- Correction : contre-épreuves faites (K12, verrou des droits, version des salles, fonction occupée).
- Parade : règle 8 ; étape 5 de `/tranche-service`.

### E-014 · 2026-12-20 · Métier · Hypothèse contredite par la référence
- Symptôme : code d'appareil fixé à 8 caractères sans tiret (D-012) ; enseignant à matricule et sexe obligatoires.
- Cause : seule la table de `modele-donnees.md` avait été lue ; la référence le précise dans `server/core/appareils.py` et `creer_enseignant`.
- Correction : migration `20261220090400_corrections_t0.sql`, D-015.
- Parade : règle 11 ; skill `/reference`.

### E-015 · 2026-12-20 · Métier · Incohérence dans la référence
- Symptôme : `Ecole.localite_id` « obligatoire » dans le tableau, « facultative » dans D166.
- Correction : D166 suivie (plus récente), incohérence écrite dans `DATA_MODEL.md`.
- Parade : skill `/reference` (« une décision plus récente l'emporte ; signaler »).

### E-016 · 2026-12-20 · Méthode · Question à choix avec une réponse « Oui »
- Symptôme : à « cloud pour toutes les écoles, ou par école ? », le porteur a répondu « Oui ».
- Correction : question reposée avec des options à choisir.
- Parade : règle 12.

### E-017 · 2026-12-20 · Méthode · Notion de clé composite mal comprise
- Symptôme : le point 2 de la modélisation (`ecole_id` partout) incompris plusieurs fois.
- Correction : explication par l'exemple (tampon de l'école, liste générale du cloud) ; condition du
  porteur : `ecole_id` jamais visible dans les interfaces de l'école.
- Parade : règle 13.

### E-018 · 2026-12-20 · Outils · Fonctionnalité de dépendance inexistante
- Symptôme : `cargo add argon2 --features std` → `unrecognized feature … std` (argon2 0.6).
- Correction : ajout sans fonctionnalité (les défauts suffisent).
- Parade : règle 14.

### E-019 · 2026-12-20 · Environnement · Envoi refusé par GitHub
- Symptôme : `git push` → 403, trois fois.
- Cause : l'application GitHub n'avait pas accès au dépôt.
- Correction : accès accordé par le porteur du projet.
- Parade : vigilance ; en cas de 403, lire la documentation d'accès GitHub avant de réessayer.

### E-020 · 2026-12-20 · SQLx · Colonnes de même nom dans une macro
- Symptôme : `SELECT r.id, p.id` puis `SELECT r.code, p.code` → deux champs `id` (ou `code`) dans l'enregistrement, compilation refusée.
- Cause : `query!` nomme chaque champ d'après la colonne, sans le préfixe de table.
- Correction : alias `AS role_id`, `AS permission_id`, `AS role`, `AS fonction` (`acces/affectations.rs`, `acces/droits.rs`).
- Parade : règle 15 ; ligne dans `/tranche-service`.

### E-021 · 2026-12-20 · SQLx · Colonne calculée sans nom
- Symptôme : `column name "?column?" is invalid` (coalesce(array_agg…), `x IS NULL`, `utilisateur_id IS NOT NULL`, `identifiant::text`).
- Cause : PostgreSQL ne nomme pas une expression ; la macro ne peut en faire un champ.
- Correction : alias explicites (`acces/lecture.rs`, `etablissement/lecture.rs`).
- Parade : règle 15.

### E-022 · 2026-12-20 · SQLx · Nullabilité supposée d'une expression
- Symptôme : `expected bool, found Option<bool>` sur `SELECT EXISTS (…)` et `actif AND deleted_at IS NULL`.
- Cause : la macro ne sait pas qu'une expression est non nulle et la rend `Option`.
- Correction : `AS "existe!"`, `AS "actif!"` (cinq fichiers, `contexte.rs`).
- Parade : règle 15.

### E-023 · 2026-12-20 · Outils · Conversion automatique incomplète
- Symptôme : le script de conversion s'arrête sur un `EXISTS (SELECT …)` imbriqué ; il produit `r.type` (mot-clé), `r.text` (pour `identifiant::text`), et passe `&Option<String>` là où la macro attend `Option<&str>`.
- Cause : un script de réécriture ne voit ni les alias à créer ni les types attendus.
- Correction : à la main : `r.r#type`, alias, `.as_deref()` ; paramètre de verrou casté `$1::uuid::text` (la macro typait le paramètre en `text`).
- Parade : vigilance ; une conversion automatique se relit fichier par fichier et se compile contre la base `school_compile`.

### E-024 · 2026-12-20 · SQLx · Cache de requêtes à tenir à jour (prévention)
- Symptôme : (contre-épreuve) une requête modifiée sans régénérer le cache → `SQLX_OFFLINE=true but there is no cached data for this query`.
- Cause : la compilation lit `.sqlx/`, pas la base (D-016).
- Correction : `./scripts/sqlx-prepare.sh`.
- Parade : `./scripts/test.sh` lance `sqlx-prepare.sh --check` ; règle 16 ; `/nouvelle-table` et `/tranche-service`.

### E-025 · 2026-12-20 · PostgreSQL · Contrainte d'exclusion posée avant `deleted_at`
- Symptôme : `column "deleted_at" does not exist` en appliquant la migration T1.
- Cause : l'`EXCLUDE … WHERE (deleted_at IS NULL)` était dans le `CREATE TABLE`, avant que `outil_preparer_table` n'ajoute les colonnes communes.
- Correction : `ALTER TABLE calendrier_periode ADD CONSTRAINT … EXCLUDE …` après la préparation.
- Parade : règle 17 ; migration appliquée sur une base d'essai avant tout code.

### E-026 · 2026-12-20 · SQLx · Type d'un paramètre deviné de travers
- Symptôme : `column "jours_de_repos" is of type smallint[] but expression is of type text` sur `coalesce($6, '{7}')`.
- Cause : dans `coalesce`, PostgreSQL déduit le type du paramètre depuis le littéral texte.
- Correction : `coalesce($6::int2[], '{7}')`, `coalesce($7::int2, 30)` (`annee/mod.rs`).
- Parade : règle 18.

### E-027 · 2026-12-20 · Rust · Futur de service refusé par `tokio::spawn`
- Symptôme : `implementation of Send is not general enough` dans le test de clôture concurrente.
- Cause : les fermetures `async ||` de `rejouer` donnent des futurs que le compilateur ne prouve pas `Send` pour toute durée de vie.
- Correction : `tokio::join!` de deux branches et un `AtomicBool` pour vérifier l'attente.
- Parade : règle 19.

### E-028 · 2026-12-20 · Outils · Contre-épreuve muette
- Symptôme : la contre-épreuve n'affichait aucun résultat de test.
- Cause : cache `.sqlx/` pas encore régénéré pour les requêtes de T1 (et toute requête modifiée pour l'épreuve est absente du cache) : la compilation échouait, filtrée par `grep`.
- Correction : `./scripts/sqlx-prepare.sh`, puis contre-épreuves du code compilées avec la base.
- Parade : règle 20.

### E-029 · 2026-12-20 · Concurrence · Verrou en double
- Symptôme : (relecture pendant la contre-épreuve) la garde `ROLE_ENSEIGNANT_LIE` reverrouillait une affectation déjà prise `FOR UPDATE` par `existante`.
- Cause : le verrou existant n'avait pas été cherché.
- Correction : verrou retiré de la garde ; la contre-épreuve sur le verrou d'`existante` échoue 3 fois sur 3.
- Parade : règle 21.

### E-030 · 2026-12-20 · Tests · Nombre « 2, » accepté
- Symptôme : le test unitaire de `Centiemes::lire` échouait : « 2, » était accepté.
- Cause : un séparateur sans décimales donnait une partie décimale vide, lue comme zéro.
- Correction : séparateur sans chiffres derrière refusé (`domaine/annee.rs`).
- Parade : le test unitaire liste les écritures refusées.

### E-031 · 2026-12-20 · Rust · `unwrap` refusé par clippy dans les tests
- Symptôme : `used unwrap() on a Result value` (lint du projet `unwrap_used`) dans les tests de `domaine::annee`.
- Correction : `expect("…")` et `expect_err("…")`.
- Parade : vigilance ; écrire `expect` d'emblée, comme les autres modules.

### E-032 · 2026-12-20 · Métier · Second départ simultané refusé à tort
- Symptôme : `deux_departs_simultanes_dans_une_classe` : le second départ rendait `MODIFIEE_ENTRE_TEMPS`.
- Cause : le premier départ renumérote les homonymes, donc change la version de l'inscription du second élève.
- Correction : `quitter` n'exige plus de version ; l'état « inscrit » protège (`INSCRIPTION_CLOSE`).
- Parade : règle 22.

### E-033 · 2026-12-20 · Concurrence · Ordre des verrous et contre-épreuve trop faible
- Symptôme : (relecture) l'inscription était verrouillée avant la classe ; deux départs pouvaient s'attendre en croix. La contre-épreuve sans verrou de classe passait encore.
- Cause : le recalcul écrit les inscriptions des autres élèves ; l'interblocage était rejoué par `rejouer`, donc invisible.
- Correction : classe puis inscription (`inscription_et_classe_verrouillees`) ; test refait avec trois homonymes dont le premier et le dernier partent : il échoue 3 fois sur 3 sans le verrou.
- Parade : règles 23 et 24.

### E-034 · 2026-12-20 · Tests · Codes attendus des refus de la base
- Symptôme : `la_base_refuse` attendait `REPARTITION_INCOHERENTE`, `SORTIE_AVANT_ENTREE` et une clé étrangère ; la base rendait `INTEGRITE`, `DATE_HORS_ANNEE`, `CLASSE_AUTRE_SERIE`.
- Cause : famille Intégrité → code générique ; le déclencheur passe avant CHECK et clés étrangères.
- Correction : attentes corrigées ; chaque cas ne viole qu'une règle.
- Parade : règle 25.

### E-035 · 2026-12-20 · Tests · Entier `int4` lu en `i64`
- Symptôme : `mismatched types; Rust type i64 (INT8) is not compatible with SQL type INT4` dans `compter`.
- Correction : `dernier_numero::int8` dans la requête du test.
- Parade : règle 4 (même famille : caster avant de lire).

### E-036 · 2026-12-20 · SQLx · Paramètre `timestamptz` pris pour un intervalle
- Symptôme : `column "reparti_le" is of type timestamp with time zone but expression is of type interval`.
- Cause : `$3 + n.rang * interval '…'` : sans cast, PostgreSQL devine `interval` pour `$3`.
- Correction : `$3::timestamptz`.
- Parade : règle 18 (caster tout paramètre pris dans une expression).

### E-037 · 2026-12-20 · Métier · Critères « regrouper » sans effet, puis écart de deux
- Symptôme : (relecture avant tests) avec « la classe la moins remplie d'abord » strict, regrouper par âge ne regroupait rien ; avec la seule limite de la part égale, on pouvait finir à 13, 13, 13, 11.
- Correction : part égale, et nombre de classes qui l'atteignent limité ; test de propriété (2 à 6 classes, trois jeux de critères) ; contre-épreuve : sans la limite, le test échoue.
- Parade : règle 26. [ADAPTATION] notée dans SERVICES et le module.

### E-038 · 2026-12-20 · Concurrence · Départ refusé si l'élève est déplacé au même instant
- Symptôme : `placer_et_quitter_simultanes` : `quitter` rendait `MODIFIEE_ENTRE_TEMPS`.
- Cause : la classe lue puis verrouillée n'était plus celle de l'inscription verrouillée.
- Correction : la nouvelle classe est verrouillée à son tour (`inscription_et_classe_verrouillees`, `placer_plusieurs`, `retirer_de_la_classe`).
- Parade : règle 27.

### E-039 · 2026-12-20 · Rust · Fonction de test à 8 arguments refusée par clippy
- Symptôme : `this function has too many arguments (8/7)`.
- Correction : niveau et série passés ensemble.
- Parade : regrouper les paramètres liés dès l'écriture.

### E-040 · 2026-12-20 · Concurrence · Réinscription attendue puis refusée avec le mauvais code
- Symptôme : `fusion_pendant_une_reinscription` : `ELEVE_INCONNU` au lieu de `ELEVE_FUSIONNE`.
- Cause : `SELECT … WHERE EXISTS (inscriptions) FOR SHARE` : après l'attente, PostgreSQL relit la fiche mais revérifie la condition ; les inscriptions étaient parties avec la fiche gardée.
- Correction : `exiger_eleve_de_l_ecole` verrouille la fiche seule, dit si elle est fusionnée, puis cherche ses inscriptions.
- Parade : règle 28.

### E-041 · 2026-12-20 · Métier · Chaîne de fusions
- Symptôme : `deux_fusions_simultanees` : une fiche fusionnée pointait vers une fiche elle-même fusionnée.
- Cause : Z fusionnée dans Y, puis Y dans X ; Z restait sur Y.
- Correction : à la fusion, les fiches déjà fusionnées dans la fiche qui disparaît sont redirigées vers la fiche gardée (`fiches_redirigees` dans la trace). [ADAPTATION]
- Parade : règle 29.

### E-042 · 2026-12-20 · Tests · Attente fausse sur une année clôturée
- Symptôme : `fusion_rattache_tout` : 2 inscriptions mises de côté au lieu de 1.
- Cause : les deux fiches avaient chacune une inscription en cours dans l'année clôturée ; il fallait en garder une seule là aussi (l'index de l'inscription en cours l'exige).
- Correction : attente du test corrigée (le code était juste).
- Parade : règle 30.

### E-043 · 2026-12-20 · Métier · Trace de fusion avec la saisie brute
- Symptôme : `valeurs_choisies ->> 'lieu_naissance'` valait `"  Kindia "`.
- Correction : la trace reçoit les choix nettoyés.
- Parade : règle 31.

### E-044 · 2026-12-20 · SQLx · 216 erreurs pendant une contre-épreuve
- Symptôme : `could not compile coeur (lib) due to 216 previous errors`.
- Cause : `cargo test` lancé avec `DATABASE_URL=…/school_test` (base vide) et `SQLX_OFFLINE=false` : les macros se sont vérifiées contre cette base.
- Correction : compiler et lancer avec `school_compile` (`#[sqlx::test]` crée ses propres bases sur le même serveur).
- Parade : règle 32.

### E-045 · 2026-12-20 · Tests · Table `journal` inexistante
- Symptôme : `moyennes_provisoires_calculees_a_la_main` : `relation "journal" does not exist`.
- Correction : vérification retirée (le journal s'appelle `journal_modification` ; elle n'apportait rien).
- Parade : règle 33.

### E-046 · 2026-12-20 · Rust · Durée de vie explicite inutile (clippy)
- Symptôme : `the following explicit lifetimes could be elided: 'a` sur `mention_de`, puis `useless use of format!` dans un test.
- Correction : durée de vie élidée ; `String::from`.
- Parade : écrire la signature sans durée de vie quand une seule référence entre.

### E-047 · 2026-12-20 · Outils · Contre-épreuve sans effet
- Symptôme : sans le verrou de clôture, le test passait encore.
- Cause : le `sed` n'avait rien remplacé (motif avec `$1`) ; le code testé était intact.
- Correction : remplacement par script Python avec `assert` sur le motif.
- Parade : règle 34.

### E-048 · 2026-12-20 · Concurrence · Course jamais jouée
- Symptôme : sans le verrou du bulletin, `appreciation_pendant_une_reouverture` passait ; sans les verrous de la période, `note_pendant_la_cloture` aussi.
- Cause : l'appréciation (rapide) finissait toujours avant la réouverture ; une clôture ne se joue qu'une fois par période (deux tours seulement).
- Correction : attentes alternées des deux côtés (les deux issues observées) ; nouveau test `note_pendant_la_fermeture` (10 tours par réouverture et fermeture). Contre-épreuves alors en échec 2 fois sur 3 et 3 fois sur 3.
- Parade : règle 35.

### E-049 · 2026-12-20 · Tests · Préparation refusée par la base
- Symptôme : `PASSAGE_DE_STATUT_INTERDIT` en clôturant l'année par SQL dans un test ; `INTEGRITE` attendu `BULLETINS_NON_ANNULES`.
- Cause : l'année passe par `en_cours` avant `cloturee` ; la famille Intégrité rend toujours le code générique `INTEGRITE`.
- Correction : deux mises à jour ; attente `INTEGRITE`.
- Parade : un état de test se construit par les mêmes passages que le vrai.

### E-050 · 2026-12-20 · Rust · Type trop complexe (clippy)
- Symptôme : `very complex type used` sur un `Vec<(String, Option<String>, …)>` lu par `query_as` dans un test.
- Cause : tuple à cinq champs écrit en place.
- Correction : `type LigneLue = (…)`.
- Parade : règle 37.

### E-051 · 2026-12-21 · Concurrence · Course encore jamais jouée
- Symptôme : sans `ON CONFLICT` (décisions) ou sans le verrou de l'inscription (changement de classe), les tests de concurrence passaient.
- Cause : décalages de 10 et 15 ms, plus longs que le service : le second appel partait après le premier.
- Correction : décalages de 0 à 5 ms, dans les deux sens ; contre-épreuves alors en échec 3 fois sur 3.
- Parade : règle 36.

### E-052 · 2026-12-21 · Tests · État de test incomplet ou ordre des contrôles
- Symptôme : `PASSAGE_DE_STATUT_INTERDIT` en clôturant d'office une année en préparation ; `CALENDRIER_MANQUANT` en créant une classe dans la nouvelle année ; `DATE_INVALIDE` reçu au lieu de `NOTES_APRES_CHANGEMENT` (date égale à l'entrée).
- Cause : l'aide de test sautait le passage `en_cours` ; la classe exige le calendrier du cycle ; le contrôle de la date passe avant celui des notes.
- Correction : `cloturer_d_office` démarre l'année d'abord ; calendrier ouvert dans la nouvelle année ; attente corrigée.
- Parade : règle 30 et E-049 : un état de test se construit par les mêmes passages que le vrai ; relire l'ordre des contrôles du service avant d'écrire l'attente.

### E-053 · 2026-12-21 · Base · Mode réplique refusé
- Symptôme : `permission denied to set parameter "session_replication_role"` pour le rôle `school`.
- Cause : paramètre réservé au superutilisateur, sauf droit donné.
- Correction : `GRANT SET ON PARAMETER session_replication_role TO school` dans `scripts/dev-db.sh`.
- Parade : tout droit que le moteur demande à la base est donné par le script d'installation, et noté pour l'installation réelle (Y2).

### E-054 · 2026-12-21 · Rust · Futur de service lancé par `tokio::spawn`
- Symptôme : `implementation of Send is not general enough` sur un test qui écrit pendant la synchronisation.
- Cause : le futur d'un service (fermeture asynchrone de `rejouer`) n'est pas `Send` pour toute durée de vie.
- Correction : `tokio::join!` de la synchronisation et de l'écrivain.
- Parade : règle 38.

### E-055 · 2026-12-21 · Conception · Copie ancienne rejouée par-dessus une nouvelle
- Symptôme (relu avant les tests) : une ligne mise en attente pour unicité, puis reçue plus récente et appliquée, aurait été réessayée avec l'ancienne copie, qui l'aurait écrasée (table ordinaire : la reçue gagne).
- Cause : le réessai ne savait pas qu'une copie plus récente était passée.
- Correction : quand une ligne passe, ses attentes d'unicité sont levées comme dépassées.
- Parade : règle 39.

### E-056 · 2026-12-21 · Tests · Données et attentes de test
- Symptôme : `tuteur_telephone_format` refusé ; premier lot de 50 sans aucune ligne créée.
- Cause : téléphone écrit sans `+224` ; les premières écritures du journal de l'école sont les référentiels, qui ne montent pas.
- Correction : `+224622123456` ; lot complet.
- Parade : relire la contrainte avant d'écrire une donnée de test ; un lot compte les modifications du journal, pas les lignes envoyées.

### E-057 · 2026-12-21 · Conception · Boucle sans fin entre l'école et le cloud
- Symptôme : les tests HTTP ne finissaient pas ; le journal de l'école grossissait de 15 000 numéros.
- Cause : `etat_synchro` (table locale) était journalisée ; chaque accusé noté après un envoi devenait une modification à envoyer, donc un paquet non vide (lignes filtrées, numéro avancé), sans fin.
- Correction : déclencheurs `_journal` retirés des quatre tables locales ; test `aucune_table_locale_n_est_journalisee`.
- Parade : règle 40.

### E-058 · 2026-12-21 · Sécurité · Clé empruntée : rien ne part, et rien ne le dit
- Symptôme : `AUTRE_ECOLE` attendu, `Ok` (zéro lot) reçu en montant une école avec la clé d'une autre.
- Cause : le cloud rendait l'état de l'école de la clé ; le journal de l'emprunteuse était plus court, donc rien à envoyer et aucun refus.
- Correction : le client compare l'école de l'état à la sienne ; le test vérifie aussi le refus du cloud par un dépôt HTTP direct (403).
- Parade : règle 41.

### E-059 · 2026-12-21 · Rust et tests · Petites erreurs de mise au point
- Symptômes : `no method named execute` sur `query!("SELECT setval…")` ; `rustls::crypto::ring::default_provider` déprécié ; `column t.id does not exist` en comparant `compteur_matricule` ; « 3 pages » au lieu de plus de 5.
- Causes : une requête qui renvoie une colonne se lit (`query_scalar!` + `fetch_one`) ; rustls pousse aws-lc-rs (compilateur C) ; la table n'a pas d'`id` ; l'école de test a moins de lignes que supposé.
- Corrections : `query_scalar!` ; `#[allow(deprecated)]` justifié (D-025) ; tri par `to_jsonb(t)::text` ; pages de 10.
- Parade : un test qui compare des tables trie par le contenu, pas par une colonne supposée.

### E-060 · 2026-12-21 · Rust · Route Axum refusée : « Send n'est pas assez général »
- Symptôme : `implementation of Send is not general enough` sur `post(gestes)` (Y3) ; une
  future mise en boîte (`Box::pin`) ne suffit pas.
- Cause : `rejouer` prenait une fermeture asynchrone (`impl AsyncFnMut`) ; le compilateur ne
  prouve pas que la future qu'elle rend est `Send` pour toute durée de vie. C'est E-054 vu
  d'Axum : **aucun** service du cœur n'aurait pu être servi par une route.
- Correction : `rejouer!` devient une macro qui recopie un bloc `async` dans sa boucle (64
  appels convertis) ; plus de fermeture, plus de boîte.
- Parade : règle 42 ; `les_routes_des_appareils` appelle de vrais services par HTTP.

### E-061 · 2026-12-21 · Tests · Client HTTP sans fournisseur de chiffrement
- Symptôme : panique de reqwest (« no process-level CryptoProvider ») dans un test de route.
- Cause : reqwest est compilé sans fournisseur (D-025) ; seul `ClientCloud::nouveau` installe
  celui de rustls.
- Correction : le test installe le fournisseur comme le client du cœur.
- Parade : tout `reqwest::Client` construit hors de `ClientCloud` installe d'abord le fournisseur.

### E-062 · 2026-12-21 · Tests · Contre-épreuve sans effet sur la reprise des tuteurs
- Symptôme : sans la reprise d'un tuteur déjà connu (même nom, même téléphone), le test
  `la_meme_personne_garde_une_seule_fiche_de_tuteur` passait encore.
- Causes : (1) un cache des tuteurs du fichier doublait la recherche en base, qui retrouve
  déjà les fiches créées plus tôt dans la même transaction ; (2) le test comptait
  `nom = 'Traoré'`, alors que la fiche en double se serait appelée « TRAORE ».
- Corrections : cache retiré (et, sans téléphone, plus de fusion d'homonymes) ; le test compte
  par téléphone et par nom normalisé ; la contre-épreuve le fait échouer.
- Parade : règle 43.

### E-063 · 2026-12-21 · Tests · Données de test supposées
- Symptômes : « 6E » attendu hors cycle (le référentiel dit « 7E ») ; 5 inscriptions au lieu
  de 4 (l'école de test a déjà une élève « Diallo ») ; avertissements du contrôle absents du
  résultat de l'import ; « date manquante » dite deux fois.
- Corrections : codes lus dans `referentiels/pedagogie.json` ; filtre par prénoms du fichier ;
  avertissements du contrôle reportés, celui de l'inscription sur la date filtré.
- Parade : règle 3 (valeur figée prise hors du code testé) ; regarder le jeu de données commun
  (`commun::notes::preparer`) avant de compter.

### E-064 · 2026-12-21 · Rust · Dates envoyées au téléphone sous forme `[2026, 306]`
- Symptôme : dans le résultat JSON d'un geste, la date de l'appel valait `[2026, 306]`.
- Cause : sans la fonction `serde-human-readable` du crate `time`, `Date` se sérialise en
  (année, jour de l'année).
- Correction : fonction activée dans `domaine` (D-029) ; les dates partent en « 2026-11-02 ».
- Parade : un test de geste vérifie la date telle que le téléphone la lit.

### E-065 · 2026-12-21 · Outils · Disque plein pendant l'édition des liens
- Symptôme : « No space left on device » au lien des tests ; `target` pesait 60 Go.
- Cause : compilation incrémentale gardée pour chaque contre-épreuve (une copie par variante).
- Correction : `cargo clean`, puis `CARGO_INCREMENTAL=0`.
- Parade : règle 45.

### E-066 · 2026-12-21 · Rust · Année ouverte en version 2
- Symptôme : `une_annee_se_prepare_demarre_et_se_cloture` refusé (`MODIFIEE_ENTRE_TEMPS`).
- Cause : la reconduction des réglages d'assiduité était un `UPDATE` après l'`INSERT` de
  l'année, qui faisait passer sa version à 2.
- Correction : un seul `INSERT … SELECT` qui lit les réglages de l'année précédente.
- Parade : règle 44.

### E-067 · 2026-12-21 · Tests · Une branche de la protection sans test
- Symptôme : sans le filtre des lignes refusées dans l'appel de **fin** de journée, tous les
  tests passaient (la contre-épreuve visait la branche `fin`, le test la demi-journée).
- Cause : la même protection est écrite dans deux branches (`demi-journée`/`début` et `fin`)
  et un seul test l'exerçait.
- Correction : cas ajouté à `mode_debut_et_fin_de_journee` (ligne refusée à la fin, absence
  du début gardée) ; les deux contre-épreuves échouent.
- Parade : règle 43 (chaque contre-épreuve doit faire échouer un test) appliquée à **chaque
  branche** où la protection est répétée.

### E-068 · 2026-12-21 · Rust · Fermeture qui rend une requête SQLx : durée de vie refusée
- Symptôme : « lifetime may not live long enough » sur `|cx: &mut PgConnection| query!(…).fetch_one(cx)`.
- Cause : le futur rendu emprunte la connexion au-delà de ce qu'une fermeture peut exprimer.
- Correction : petite fonction `async fn mode_appel_du(cx: &mut PgConnection, …)`, réutilisée
  par l'appel et les réglages.
- Parade : une requête répétée devient une fonction `async` qui reçoit `&mut PgConnection`
  (déjà la forme d'une étape réutilisable, skill `/tranche-service`).

### E-069 · 2026-12-21 · Tests · Contre-épreuve sans effet sur la relecture de la fin
- Symptôme : le début refait relisant la fin dans `absence` et `retard` (au lieu de
  `absence` et `depart_anticipe`) laissait passer `appel_de_la_journee…`.
- Cause : au moment de la correction, aucun élève n'était en retard ni parti : les deux
  relectures donnaient le même ensemble.
- Correction : seconde correction du début avec un élève en retard et un élève parti.
- Parade : règle 43 ; un test de relecture met en jeu **chaque** valeur que la relecture trie.

### E-070 · 2026-12-21 · Tests · Base annexe impossible à supprimer, de temps en temps
- Symptôme : `une_restauration_ne_rend_rien_de_la_voisine` échoue une fois sur la série
  complète : « permission denied to terminate process » sur `DROP DATABASE … WITH (FORCE)` ;
  repassé seul, le test réussit.
- Cause : un processus d'autovacuum (superutilisateur) connecté un instant à la base annexe ;
  le rôle `school` ne peut pas le couper.
- Correction : `Base::fermer` réessaie (10 fois, 200 ms) sur cette seule erreur.
- Parade : un test qui supprime une base qu'il a créée tolère un processus système passager.

### E-071 · 2026-12-21 · SQL · Fonction SQL qui lit une table créée plus loin
- Symptôme : la migration A2 échoue : `relation "dispense" does not exist` à la création de
  `dispense_couvre` (fonction `LANGUAGE sql`, dont le corps est validé à la création).
- Cause : fonction placée avec les fonctions partagées, avant `CREATE TABLE dispense`.
- Correction : la fonction suit la table.
- Parade : une fonction `LANGUAGE sql` vient après toutes les tables qu'elle lit
  (`plpgsql` n'est validé qu'à l'exécution).

### E-072 · 2026-12-21 · Métier · Un appel refait effaçait le départ signalé par le surveillant
- Symptôme : vu en écrivant les tests de A2 — en mode demi-journée, l'appel du matin reçu
  après coup d'un téléphone hors ligne (ou refait) retirait le départ anticipé `non_justifiee`
  signalé à 10 h, qu'il ne listait pas.
- Cause : l'appel est « l'état complet du moment » et retire toute ligne non décidée absente
  de sa liste ; rien ne distinguait une ligne de l'appel d'un départ signalé à part.
- Correction : colonne `absence.signale_hors_appel` (départs seulement), posée par
  `signaler_depart` ; l'appel ne retire jamais ces lignes. Test `depart_signale…` et
  contre-épreuve.
- Parade : règle 46.

### E-073 · 2026-12-21 · SQL · Dispense raccourcie : note « dispensé » sans appui
- Symptôme : vu en écrivant les tests — `dispense_controle` ne vérifiait les notes qu'au
  retrait ; raccourcir les dates laissait une note « dispensé » hors de la dispense.
- Correction : la vérification vaut pour toute modification d'une dispense vivante.
- Parade : règle 47.

### E-074 · 2026-12-21 · Rust · Emprunt d'une valeur temporaire dans `tokio::join!`
- Symptôme : E0716 « temporary value dropped while borrowed » sur `&certificat()` passé à un
  service dans `tokio::join!`.
- Cause : la macro garde les futurs au-delà de l'instruction ; le temporaire meurt avant.
- Correction : `let` avant le `join!`.
- Parade : dans un test de concurrence, construire les demandes avant `tokio::join!`.

### E-075 · 2026-12-21 · Rust/SQL · Récidives en F1 (règles 37, 10 et E-074)
- Symptômes : E0716 dans `deux_tarifs_en_meme_temps` (demande construite dans
  `tokio::join!`) ; clippy `type_complexity` sur un tuple de test ; test de schéma en échec
  pour `tarif_id_annee_unique` non traduite ; réanimation des échéances qui touchait deux
  lignes (index de date unique).
- Cause : règles connues non relues avant d'écrire les tests ; réanimation par date sans
  choisir une seule ligne.
- Correction : `let` avant `join!` ; `type Vu = …` ; traduction exacte (Intégrité
  `CLE_COMPOSITE`) ; réanimation de la ligne la plus récente seulement (`ORDER BY
  created_at DESC LIMIT 1`).
- Parade : relire les règles 10, 37 et E-074 avant les tests ; une réanimation vise un `id`.

### E-076 · 2026-12-21 · Test · Contrôle du service masqué par celui de la base (F2)
- Symptôme : contre-épreuve e — le plafond du restant dû retiré d'`accorder_reduction`, le
  test passait encore : la base refusait avec le même code (`REDUCTION_TROP_ELEVEE`).
- Cause : le test ne vérifiait que le code, commun aux deux protections.
- Correction : le test vérifie aussi la famille (Validation pour le service, Métier pour la
  base) ; la contre-épreuve échoue désormais.
- Aussi en F2 : `sqlx::query!` dans un test (pas de cache hors ligne) → `query_as` ;
  clippy `clone_on_copy` sur `Contexte`.
- Parade : règle 48.

### E-077 · 2026-12-21 · Test · Version changée par une réimpression ; doublons de garde (F3)
- Symptôme : `le_recu_se_reimprime…` attendait `MODIFIEE_ENTRE_TEMPS` avec la version
  ancienne + 1 et recevait `ANNEE_CLOTUREE` : la réimpression avait déjà monté la version.
- Cause : toute mise à jour (impressions, rattachement à un arrêté) incrémente `version`.
- Correction : assertion retirée ; la version est relue avant d'annuler.
- Aussi en F3 : le reçu rend le **libellé** du mode (« Espèces »), pas son code (test
  corrigé) ; clippy `match_overlapping_arm` sur `..70` puis `..80` → `70..80` ; refus du
  téléphone et du frais payé gardés par le service **et** la base avec le même code et la
  même famille → un test SQL direct pour chaque garde de la base.
- Parade : règle 49.

### E-078 · 2026-12-21 · Compilation · Cache SQLx périmé ; borne `Copy` sur un code (F4)
- Symptômes : `no cached data for this query` après l'ajout d'un verrou dans
  `accorder_derogation` ; `String: Copy` non satisfait pour `retards`.
- Causes : tests lancés sans régénérer le cache après la retouche d'une requête ; borne
  `Copy` choisie pour des identifiants alors que le cœur passe des codes de type de frais.
- Corrections : `sqlx-prepare.sh` puis tests ; borne `Clone`.
- Parade : règle 50.

### E-079 · 2026-12-21 · Compilation, clippy, test · Durée SQL, multiple de deux, descente avant dépôt (P1)
- Symptômes : `expected PgInterval, found String` pour `now() + $6::interval` ; clippy
  `manual_is_multiple_of` sur `len() % 2 != 0` ; le test de concurrence ne recevait aucune
  confirmation à la descente.
- Causes : un paramètre `::interval` se lie à `PgInterval`, pas à un texte ; la clé de
  liaison n'est rattachée à son école qu'au **premier dépôt** — avant, la descente ne porte
  que les référentiels, et le test avait recopié les lignes sans passer par un dépôt.
- Corrections : `$6::bigint * interval '1 second'` avec un nombre de secondes ;
  `is_multiple_of(2)` ; une synchronisation complète en tête du test.
- Parade : règle 51.

### E-080 · 2026-12-22 · Compilation, clippy, test · Type d'une colonne, libellé supposé (P2)
- Symptômes : `expected Option<i32>, found Option<i16>` pour `minutes_retard` ; clippy
  `map_entry` (`contains_key` puis `insert`) ; un test attendait la période « T1 » et lisait
  « 1er trimestre ».
- Causes : type de la vue écrit de mémoire au lieu de lire la migration (`smallint`) ; le
  code court du monde de test (« T1 ») n'est pas le libellé du référentiel.
- Corrections : `Option<i16>` ; `btree_map::Entry` ; libellé lu dans le référentiel.
- Parade : règle 52.

### E-081 · 2026-12-22 · Test, clippy · Droit filtré, test de course joué une fois (P3)
- Symptômes : toutes les demandes refusées `INTERDIT` ; clippy `unwrap_used` sur
  `unwrap_err()` ; un code `INTEGRITE` attendu sous son nom de contrainte ; la contre-épreuve
  des verrous **passait** ; puis le test répété butait sur `TROP_DE_DEMANDES`.
- Causes : la liste des droits du portail (P2) ne gardait que les lectures ; une erreur
  d'intégrité rend toujours le code `INTEGRITE` (la contrainte est dans l'erreur) ; un test
  de concurrence joué une seule fois ne rencontre pas la course ; la limite du jour comptait
  les demandes des tours précédents.
- Corrections : `portail.demande_envoyer` dans la liste ; `expect_err` ; vérifier la
  contrainte de l'erreur ; 5 tours ; demandes précédentes datées de la veille.
- Parade : règle 53.

### E-082 · 2026-12-22 · Test · Contraintes d'une table locale non traduites ; fournisseur TLS (routes des portails)
- Symptômes : `toutes_les_contraintes_cloud_sont_traduites` échoue
  (`session_portail_dates_coherentes`, `session_portail_empreinte_unique`) ; le client HTTP
  des tests s'arrête : « No rustls crypto provider is configured ».
- Causes : une table locale du cloud a aussi ses contraintes à traduire ; un client
  `reqwest` sans fournisseur installé (comme le fait `ClientCloud::nouveau`).
- Corrections : traductions exactes ; `ring` installé en tête du banc d'essai.
- Parade : règle 54.

### E-083 · 2026-12-22 · Test · Une permission de portail de plus change ce que voit l'élève
- Symptôme : `ce_que_voit_un_eleve…` échoue : `portail.messages_consulter` en plus.
- Cause : la permission ajoutée à `PORTAIL` vaut aussi pour le rôle élève (catalogue) ;
  seul le test du parent avait été mis à jour.
- Correction : liste attendue de l'élève complétée.
- Parade : règle 53 étendue.


### E-084 · 2026-12-22 · SQLx · Colonne retirée, somme en `numeric`, année supposée en cours (P4b)
- Symptômes : `column a.journee_confirmee does not exist` ; « feature `bigdecimal`
  required » sur `sum(l.montant)` ; `CanalExterne: Ord` manquant ; puis tous les tests de la
  passe à 0 message.
- Causes : colonne retirée par `assiduite_souple` (D-030) ; `sum(bigint)` rend `numeric` ;
  clé de `BTreeMap` sans ordre ; la passe ne prenait que les années `en_cours`, le jeu
  d'essai est `en preparation`.
- Corrections : filtre retiré ; `sum(...)::int8` ; `HashMap` ; passe sur toute année non
  clôturée.
- Parade : règle 55.

### E-085 · 2026-12-22 · Test · Version en dur après une passe automatique (P5)
- Symptôme : `la_boite_de_reception_du_parent` échoue : `MODIFIEE_ENTRE_TEMPS` à l'annulation.
- Cause : la clôture des messages, lancée à chaque synchronisation, pose « traité » sur un
  message sans canal externe ; le test annulait avec la version 1 écrite en dur.
- Correction : le test relit la version.
- Parade : règle 56.

### E-086 · 2026-12-22 · Test, clippy · Champ inconnu imbriqué accepté ; attribut en double (routes du bureau)
- Symptôme : le test refusant `{"demande": {…, "etage": 2}}` reçoit 200 ; clippy refuse
  `#[allow(dead_code)] mod bases;` ; le test de `moi` attendait l'identifiant tel que tapé.
- Cause : `deny_unknown_fields` posé sur l'enveloppe du corps seulement ; les modules de test
  partagés portent déjà `#![allow(dead_code)]` ; l'identifiant est normalisé (`+224…`).
- Correction : `serde_ignored` relève tout champ ignoré à toute profondeur → `CORPS_INVALIDE` ;
  attributs retirés ; test sur l'identifiant normalisé.
- Parade : règles 57 et 58.

### E-087 · 2026-12-22 · Contre-épreuve, clippy · Verrou retiré sans effet ; `Ok(…?)` (T7 D1)
- Symptôme : sans le `FOR SHARE` du déclencheur `absence_hors_exclusion`, les tests de
  concurrence passent encore ; clippy `needless_question_mark` sur `Ok(code_de_frais(c).map_err(…)?)`.
- Cause : `absence_controle` (déclenché avant) verrouille déjà l'inscription en partage, la clé
  étrangère de l'absence fait attendre le `FOR UPDATE` du prononcé, et l'appel verrouille ses
  inscriptions ; écriture redondante du `Result`.
- Correction : deux tests déterministes (transaction tenue ouverte, dans les deux ordres) ;
  contre-épreuve en retirant les deux verrous : le test échoue ; chacun suffit seul. `map_err`
  rendu tel quel.
- Parade : règle 59.

### E-088 · 2026-12-22 · Migration · Gel du bulletin repris d'une version périmée (T7 D2)
- Symptôme : `une_periode_close_ne_se_justifie_plus` échoue : `UPDATE bulletin SET retards = 9`
  n'est plus refusé.
- Cause : `bulletin_controler` a été réécrite à partir de sa définition d'origine
  (`bulletin.sql`) au lieu de la dernière (`assiduite_justification.sql`, qui figeait aussi
  les compteurs d'absences D56) : les compteurs n'étaient plus figés.
- Correction : la nouvelle version reprend la dernière liste et y ajoute conduite, jours
  d'exclusion et sanctions (migration pas encore commitée, donc corrigée sur place).
- Parade : règle 60.

### E-089 · 2026-12-23 · Synchronisation · Fiche reprise par l'accueil comptée comme conflit (T7 TR2a)
- Symptôme : au cloud, trois `conflit_sync` (`eleve`, version 1 contre 1) après les réceptions ;
  la fiche de l'origine était remplacée par la copie de l'accueil (autre auteur, sans compte
  rattaché).
- Cause : l'accueil insère la fiche reçue (même identifiant) avec sa propre version 1 et son
  auteur ; le cloud y voyait un contenu différent d'une version égale.
- Correction : à la réception d'une ligne `eleve`, l'auteur, l'appareil et le compte rattaché
  ne comptent pas dans « même contenu » ; la copie est ignorée.
- Parade : règle 61 ; le test des transferts à trois bases vérifie `conflit_sync` vide.

### E-090 · 2026-12-23 · Rust / tests · `type_complexity` et attendus faux (M11a)
- Symptôme : `./scripts/test.sh` arrêté par clippy (« very complex type used ») sur
  `fn rangs(…) -> Vec<(String, Option<String>, Option<u32>, Option<String>)>` du test ; en
  rédigeant le test, `DISPENSE_INCONNUE` (dispense sans dispense accordée) et mention
  « Bien » attendue pour 17,6/20 (88 % : « Très bien »).
- Cause : test compilé seulement avec `cargo test`, sans clippy ; attendus écrits sans calcul.
- Correction : alias `type Ligne` ; note de Diallo retirée (non noté, même effet) ; attendu
  corrigé.
- Parade : règle 62 ; `cargo clippy --all-targets` avant la suite complète.

### E-091 · 2026-12-23 · Rust / tests · attendus et contre-épreuve non couverte (M9a)
- Symptôme : clippy `unwrap_used` sur `unwrap_err()` dans les tests ; attendus
  `PERMISSION_REFUSEE` au lieu de `INTERDIT`, `INTERDIT` au lieu de `ENSEIGNANT_REQUIS` (la
  direction a le droit de consulter ses séances, mais pas de fiche d'enseignant) ; contre-épreuve
  « e » (version figée au passage à « remplacée ») passée : aucun test ne la couvrait.
- Cause : codes écrits de mémoire ; test du déclencheur sur une seule de ses deux conditions.
- Correction : `expect_err`, codes réels ; test ajouté (remplacée + libellé changé → refus).
- Parade : règle 63.

### E-092 · 2026-12-23 · SQL · paramètre caché par une colonne (M9b)
- Symptôme : `edt_du_jour(annee_id, …)` ne rendait aucune séance ; aucune erreur.
- Cause : `annee_scolaire` a une colonne `annee_id` (l'année du référentiel) : dans une
  fonction SQL, la colonne l'emporte sur le paramètre du même nom.
- Correction : paramètres `p_annee`, `p_jour`. Aussi : `CHAMP_OBLIGATOIRE` (et non
  `VALEUR_VIDE`) pour un texte vide ; listes des lectures du portail mises à jour.
- Parade : règle 64.

### E-093 · 2026-12-23 · SQL · colonne générée et unicité non partielle (phase 8, F1)
- Symptômes : un outil de test qui copie des lignes par `SELECT *` refusait la colonne
  générée `tuteur.nom_recherche` ; un calendrier supprimé empêchait d'en rouvrir un
  (`CALENDRIER_DEJA_OUVERT`), son unicité sans condition servant de cible à la clé des classes.
- Corrections : colonnes écrivables nommées ; unicité partielle et déclencheur
  `CALENDRIER_MANQUANT` à la place de la clé (migration de F1).
- Parade : règle 65.

### E-094 · 2026-12-23 · Shell et journal (phase 8, F2)
- Symptômes : `restaurer.sh` refusé par bash (« unexpected EOF ») ; un test du journal
  attendait toutes les versions d'une ligne dans la lecture du journal.
- Causes : l'apostrophe de « d'administration » dans `${ADMIN_URL:?…}` ; la lecture saute
  désormais les entrées dépassées (D-053), le test lit maintenant la table et vérifie la règle.
- Aussi : une base restaurée par l'administrateur aurait appartenu à l'administrateur ; elle
  est créée au nom du rôle de l'application et restaurée sous son nom (vu par l'essai).
- Parade : règle 66.

### E-095 · 2026-12-23 · Configuration par fichier (école sous Windows)
- Symptôme : le test de `Configuration::lire` lisait l'adresse de la base de développement.
- Cause : le test employait `DATABASE_URL`, présente dans l'environnement de la machine, qui
  l'emporte (voulu) sur le fichier.
- Aussi : l'essai Windows prenait le dossier de `pg_dump` (un aiguillage de Debian) pour celui
  de PostgreSQL ; le disque plein après la construction pour Windows (dossier `target` à vider).
- Parade : règle 67.

### E-096 · 2026-12-24 · Performances et sécurité (phase 8, F3)
- Symptômes : seuil d'absences à 2,5 s, impayés à 3,4 s, clôture du trimestre à 47 s pour
  3 000 élèves ; un premier correctif sans effet ; une école pouvait réécrire l'élève d'une autre.
- Causes : estimation de 1 000 lignes pour la chaîne d'inscriptions ; un calcul complet par élève ;
  le numérotage du journal relisait à chaque ligne les lignes de la transaction par l'index
  `seq IS NULL` (coût en carré) — le premier correctif (chercher par la clé en gardant
  `seq IS NULL`) laissait PostgreSQL choisir le même index ; le binaire de test n'embarquait pas la
  nouvelle migration (pas de `rerun-if-changed`) ; `None => true` pour les tables sans `ecole_id`.
- Aussi : test qui envoyait deux commandes dans une requête préparée, `nom_recherche` oublié,
  `% n == 0` refusé par clippy (`is_multiple_of`),
  disque plein (dossier `target` à vider).
- Parades : règles 68 à 70.

### E-097 · 2026-12-24 · Sécurité · lien fabriqué (relance de F3)
- Symptôme : une école réécrivait encore le mot de passe d'un parent et le nom de l'élève d'une
  autre école, en glissant dans son paquet une affectation ou une inscription fabriquées ; le
  premier correctif refusait ensuite l'affectation légitime du directeur quand les lots étaient
  coupés court (son compte et son affectation dans deux lots).
- Causes : le contrôle de F3 croyait le lien envoyé par l'école ; « compte nouveau » se jugeait
  sur le seul paquet en cours. Aussi : la nouvelle table locale était journalisée (vu par le test
  `aucune_table_locale_n_est_journalisee`, règle E-057) et sa contrainte sans traduction (vu par
  le test de schéma).
- Correction : au cloud, `origine_fiche` note l'école qui fait naître une fiche ; une affectation
  ne se crée que vers un compte connu de l'école, un élève ne se réécrit que s'il lui est connu
  (né chez elle, inscrit nulle part ailleurs, ou arrivé par exeat ou admission).
- Parade : règle 71.

### E-098 · 2026-12-24 · Performances · plans gardés et index partiel (relance de F3)
- Symptôme : à 5 400 élèves, la clôture prenait 19,3 s (6,8 s à 3 000) et les impayés 1,3 s ;
  86 000 parcours de la table des bulletins.
- Causes : le déclencheur de `bulletin_ligne` et le contrôle de clé étrangère de PostgreSQL
  gardaient pour toute la transaction un plan fait quand la table des bulletins était vide ; le
  compte d'un élève lit ses frais annulés compris, que l'index partiel des frais actifs ne couvre
  pas. Aussi : refaire les plans dans l'import (une classe à la fois) le ralentissait (67 s →
  87 s) : retiré.
- Correction : migrations `20270109090100_plans_des_declencheurs.sql` et
  `20270109090200_index_compte_eleve.sql`, `base::operation_de_masse` dans la clôture de
  période et d'année, le rattrapage des frais et la réinscription : clôture 19,3 s → 10,6 s,
  impayés 1,3 s → 0,7 s.
- Parade : règle 72.

### E-099 · 2026-12-24 · Contrat d'écran · écran montré, lecture refusée (P9a)
- Symptôme : le menu du comptable et du surveillant montrait « Trouver un élève », mais
  `rechercher_eleves` leur répondait 403 : le comptable ne pouvait pas trouver l'élève à
  encaisser. Le résultat de la recherche ne donnait ni la classe ni l'inscription dont
  « Encaisser » a besoin.
- Cause : le catalogue des écrans (D-056) a été écrit d'après les permissions des écrans, sans
  vérifier celles de leur lecture d'ouverture ; le test du catalogue ne regardait que le menu.
- Correction (D-058) : `CHERCHEURS`, une seule liste pour la recherche, l'écran « Trouver » et
  la fiche ; la recherche rend la classe et l'inscription ; test par les routes du parcours du
  comptable. Trouvé en écrivant le contrat de l'écran « Encaisser » (P9c).
- Parade : règle 73.

### E-100 · 2026-12-24 · Design · Premier bureau jugé trop nu, captures prises pour des maquettes
- Le porteur du projet : design trop minimal, pas moderne, sans icône ; il ne savait pas si
  c'était une maquette ou une capture.
- Cause : « UX épurée » (consigne de la phase 9) lu comme « sans ornement » ; aucune charte de
  marque n'avait été demandée ; l'envoi ne disait pas que c'était l'application réelle.
- Correction : charte bleu éducatif et académique, dégradés, icônes Lucide, formulaires à
  en-tête en dégradé (D-059 point 6) ; skill `/design-ecran`.
- Parade : règle 74.

### E-101 · 2026-12-24 · Écran · Date proposée refusée en vacances ; essai sur un vieux binaire (B3)
- Le parcours « Saisir des notes » : « La date de l'évaluation doit tomber dans une période du
  calendrier de la classe. » Le 24/12 tombe entre T1 et T2 ; l'écran proposait aujourd'hui.
  Avant cela : « Cette adresse n'existe pas. », le serveur d'essai était un ancien binaire.
- Cause : la proposition ne tenait pas compte du calendrier ; `essai-bureau.sh` ne reconstruit
  le serveur que s'il manque (`scripts/test.sh` le reconstruit, lui).
- Correction : `notes_du_cours` propose une date dans la période ouverte la plus proche
  [AMÉLIORATION], testée le 24/12 et le 15/09.
- Parade : règle 75.

### E-102 · 2026-12-24 · Écran · Étiquettes du formulaire de caisse invisibles (B4)
- Capture de « Encaisser » : « Montant », « Mode », « Payé par » absents ; aussi « Élève »
  au-dessus de la recherche.
- Cause : la classe `.etiquette` ajoutée pour les puces de la feuille de notes (texte blanc sur
  le bandeau) écrasait celle des formulaires (texte bleu).
- Correction : les puces s'appellent `.puce` ; le parcours vérifie la couleur des étiquettes.
- Parade : règle 76.


### E-103 · 2026-12-24 · Métier · L'inscription plaçait en classe (B7)
- Remarque du porteur du projet : « Pourtant y'avait une notion de pré-inscription puis
  affectation plus tard. »
- Cause : le formulaire « Inscrire un élève » proposait la classe et le guichet plaçait l'élève
  dans la même opération, contre D96 (inscription et répartition en deux étapes, validée par le
  porteur du projet ; rappelée dans D-018). Les décisions n'avaient pas été relues avant l'écran.
- Correction : le guichet inscrit au niveau (et à la série) et rattache le tuteur ; plus de
  classe ni de `repartition.gerer` ; le compte rendu dit « La classe se choisit à la
  répartition » et propose « Répartir dans les classes ». Le parcours vérifie l'absence du champ.
- Parade : règle 77 et skill `/regles-prealables` (mémo des oublis).

### E-104 · 2026-12-25 · Écran · Heure d'incident refusée par le moteur (B15)
- Symptôme : l'essai bloquait après « Signaler » ; refus « a character literal was not valid
  (ligne 1, colonne 73) ».
- Cause : l'écran envoyait `10:15:00` ; `time::Time` (format lisible) attend `10:15:00.0`.
  Aussi : la route « adopter » refusait le champ `vue` que l'écran ajoutait à tout appel.
- Correction : l'heure part en `hh:mm:00.0` ; l'appel « adopter » n'envoie plus `vue`.
- Parade : règle 78 ; l'essai du bureau couvre le formulaire avec une heure.

### E-105 · 2026-12-25 · Essai · Contre-épreuve de l'écran passée à tort (B19)
- Symptôme : l'écran « Voir l'emploi du temps » cassé exprès (l'enseignant choisi n'était plus
  envoyé) passait quand même le parcours.
- Cause : le moteur montrait alors le premier enseignant (Sylla), qui enseigne lui aussi en
  CM2 A ; le parcours ne vérifiait que « CM2 A ».
- Correction : le parcours vérifie le français (Touré) et l'absence des maths (Sylla) ; la
  contre-épreuve échoue désormais.
- Parade : règle 79.

### E-106 · 2026-12-25 · Emploi du temps · Repartir d'une semaine publiée refusé après un changement d'horaires
- Symptôme : `CRENEAU_HORS_GRILLE` en créant une version à partir de la publiée, dès qu'une
  classe avait reçu d'autres horaires. L'école ne pouvait que repartir d'une semaine vide.
- Cause : les séances étaient recopiées avec leurs anciens créneaux, que la base refuse. D-079
  l'avait contourné par un conseil (« créer une semaine vide ») au lieu de l'essayer.
- Correction : chaque séance prend le créneau de même rang dans les horaires actuels (D-080).
- Parade : règle 80.

### E-107 · 2026-12-26 · Emploi du temps · Une séance hors horaires bloquait le changement d'enseignant
- Symptôme : `CRENEAU_HORS_GRILLE` en changeant l'enseignant d'une matière ou en confiant la classe,
  dès qu'une séance d'un brouillon n'avait plus d'heure équivalente (D-080, point 2).
- Cause : la base contrôlait la place d'une séance à chaque écriture, même sans la déplacer.
- Correction : migration `20270111090000` ; la place n'est contrôlée que si elle change. Une
  récréation ajoutée au milieu d'un bloc est signalée elle aussi.
- Parade : règle 81.

### E-108 · 2026-12-26 · Classes · Classe figée quand son maître quitte l'école
- Symptôme : impossible de renommer la classe ou de changer sa salle (`ENSEIGNANT_INACTIF` avec le
  maître, `CLASSE_CONFIEE` sans lui) ; l'écran montrait un enseignant vide.
- Correction : le titulaire n'est contrôlé que s'il change ; l'écran le montre « a quitté l'école ».
- Parade : règle 81.

### E-109 · 2026-12-26 · Écran · Confirmation du maître impossible dans un cas rare
- Symptôme : le service demandait de confirmer (`MAITRE_AUTRE_CLASSE`) sans que l'écran propose la
  confirmation, si l'autre cours porte sur une matière sortie du programme.
- Cause : l'écran et le service ne regardaient pas les mêmes attributions.
- Correction : la même liste des deux côtés.
- Parade : règle 82.

### E-110 · 2026-12-26 · Horaires · Horaires repris de l'an dernier, sans personne et sans le dire
- Symptôme : repris avant l'ouverture des classes, les horaires propres à une classe n'étaient
  suivis par personne ; rien ne l'annonçait.
- Correction : l'écran le dit à la reprise, et demande de choisir les classes une fois ouvertes.
- Parade : règle 81.

### E-111 · 2026-12-27 · Emploi du temps · Séance fantôme après la publication d'une nouvelle semaine
- Symptôme : un cours de l'ancienne semaine, prévu après la date de la nouvelle et déjà noté
  « déplacé », apparaissait encore à son nouveau jour, en plus de la nouvelle semaine.
- Cause : publier raccourcit la semaine précédente sans regarder les changements du jour notés
  après cette date (règle 47, déjà connue, non appliquée au moment de M9b).
- Correction : la publication les retire (tracé) et les compte ; l'écran l'annonce avant.
- Parade : règle 47. Test `publier_retire_les_changements_devenus_sans_objet`.

### E-112 · 2026-12-27 · Essai du bureau · Le parcours échouait le dimanche
- Symptôme : « Absences à suivre » restait vide, l'essai s'arrêtait ; l'application allait bien.
- Cause : l'essai comptait sur l'appel du jour, fermé le dimanche.
- Correction : le dimanche, l'école d'essai a déjà l'appel de la veille (une absente, un retard).
- Parade : un essai qui dépend du jour prépare ses données pour les jours sans classe. Les autres
  jours sans cours (vacances, fériés) ne sont pas encore couverts.

### E-113 · 2026-12-27 · Emploi du temps · La direction n'était pas prévenue d'une indisponibilité
- Symptôme : déclarée après la publication, elle ne signalait les cours gênés qu'à son auteur.
- Cause : D144 (« signalé à la direction ») reprise dans la réponse du service, pas chez elle.
- Correction : carte d'« Aujourd'hui », écran « Indisponibilités », « Changements du jour ».
- Parade : règle 83.

### E-114 · 2026-12-27 · Emploi du temps · Une indisponibilité finie bloquait la semaine suivante
- Symptôme : « le lundi, jusqu'au mercredi 11 » bloquait une semaine commençant le mardi 10.
- Cause : les périodes se chevauchent, sans qu'aucun lundi ne soit commun.
- Correction : les dates se calent, à la déclaration, sur le premier et le dernier jour concernés.
  Celles notées avant la correction gardent leurs dates : les retirer et les noter de nouveau.
- Parade : règle 84. Test `une_periode_finie_ne_bloque_pas_la_semaine_suivante`.

### E-115 · 2026-12-27 · Tests · Une protection masquée par une autre
- Symptôme : l'écran montrant tout à un enseignant ne faisait échouer aucun test.
- Cause : la lecture dessous filtrait déjà, sauf pour qui peut consulter tout l'emploi du temps.
- Correction : le test donne ce droit à l'enseignant.
- Parade : règle 8 (contre-épreuve).

### E-116 · 2026-12-27 · Emploi du temps · Un cours sans enseignant n'était pas signalé le jour même
- Symptôme : rien dans « Aujourd'hui » ; il fallait ouvrir « Changements du jour » pour le voir.
- Cause : D105 reprise dans une lecture (`a_decider`), sans la carte qui prévient la direction.
- Correction : carte `edt_absents`. Parade : règle 83 (même oubli qu'E-113).

### E-117 · 2026-12-27 · Emploi du temps · Un remplaçant absent passait inaperçu
- Symptôme : cours confié à un remplaçant, lui-même absent ensuite : aucun signal.
- Cause : on cherchait les séances **prévues** de l'absent, pas celles qu'il doit **faire**.
- Correction : `a_decider` lit `enseignant_id` (celui qui fait la séance). Parade : règle 85.

### E-118 · 2026-12-27 · Assiduité · Une absence d'enseignant ne pouvait pas être retirée
- Symptôme : une erreur de saisie restait pour toujours ; et le refus « motif » parlait de l'élève.
- Cause : service jamais prévu ; texte partagé avec les élèves.
- Correction : `retirer_absences_enseignant` ; texte propre à l'enseignant. Parade : règle 86.

### E-119 · 2026-12-27 · Emploi du temps · L'emploi du temps du jour recalculé pour chaque absence
- Symptôme : 0,6 s pour « à décider », 3,3 s pour les cours de cinq jours (grosse école, tous absents).
- Cause : `edt_du_jour` jointe sans être figée : PostgreSQL la rejouait pour chaque ligne.
- Correction : `WITH e AS MATERIALIZED`. Parade : règle 87.

### E-120 · 2026-12-27 · Assiduité · Une dispense à cheval sur un changement de classe refusée
- Symptôme : `DISPENSE_HORS_INSCRIPTION` pour un élève pourtant toujours à l'école ; et rien
  n'empêchait une dispense de dépasser la fin de l'année.
- Cause : dates comparées à une seule inscription, pas à l'année de l'élève.
- Correction : migration `20270112090000` ; dispense rattachée à l'inscription où elle commence.
  Parade : règle 88.

### E-121 · 2026-12-27 · Assiduité · Une dispense ne pouvait pas être modifiée
- Symptôme : ni prolongée ni écourtée ; accordée deux fois sans avertissement ; les notes « absent »
  jamais proposées.
- Cause : la référence dit « créer et modifier » et prévoit la proposition : repris à moitié.
- Correction : `modifier_dispense`, `DISPENSE_DEJA_ACCORDEE`, `notes_a_dispenser`. Parade : règle 86.

### E-122 · 2026-12-27 · Synchronisation · Le téléphone de l'enseignant ignorait la dispense d'un arrivant
- Symptôme : élève dispensé puis changé de classe : son nouvel enseignant ne recevait rien.
- Cause : le tirage filtrait sur la seule inscription actuelle.
- Correction : `Perimetre::anciennes`. Parade : règle 88.

### E-123 · 2026-12-27 · Tests · Le double envoi d'une dispense n'était pas vraiment essayé
- Symptôme : le verrou retiré, aucun test n'échouait ; et il portait sur l'inscription, alors que
  l'élève peut en avoir deux.
- Correction : verrou sur l'élève ; le test répète l'envoi huit fois. Parade : règles 88 et 89.

### E-124 · 2026-12-27 · Bureau · Un panneau ouvert se refermait tout seul
- Symptôme : l'essai du bureau, lancé avec les autres, ne trouvait plus « Justifier » (Absences des
  enseignants) : le panneau, ouvert pendant que la liste se relisait, disparaissait.
- Cause : `poser` fermait le panneau à chaque réponse. Même code recopié dans « Dispenses ».
- Correction : fermé au clic (filtre, recherche, page) et après une action réussie, dans les deux
  écrans. Parade : règle 90 ; le parcours ralentit exprès la réponse.

### E-125 · 2026-12-27 · Moteur · La note oubliée dans l'ancienne classe ne se voyait pas
- Symptôme : (relecture avant livraison de B26) après un changement de classe, une note jamais
  saisie dans l'ancienne classe n'apparaissait ni sur l'élève ni sur la matière.
- Cause : seule l'inscription actuelle était regardée, alors que la moyenne suit la chaîne (D33).
- Correction : la chaîne est suivie, l'ancienne classe nommée ; la matière de l'ancienne classe
  compte aussi l'élève parti. Parade : règle 91.

### E-126 · 2026-12-27 · Bureau · Une longue clôture aurait été coupée
- Symptôme : (relecture avant livraison de B27) l'application abandonnait toute demande après
  30 s ; clôturer 3 000 bulletins a pris jusqu'à 19 s sur la machine de mesure.
- Cause : un seul délai pour « serveur éteint » et « long travail ».
- Correction : 10 s pour joindre le serveur, 5 minutes pour finir. Parade : règle 92.

### E-127 · 2026-12-27 · Moteur · Des notes réclamées pour un élève déjà parti
- Symptôme : la clôture demandait de confirmer malgré des notes manquantes d'un élève qui n'aura pas
  de bulletin.
- Cause : le contrôle regardait la présence le jour de l'évaluation, pas à la fin de la période.
- Correction : `notes_manquantes`. Parade : règle 91 (même périmètre que ce qui est compté).

### E-128 · 2026-12-28 · Bureau · Un bulletin de quatorze matières débordait sur deux pages
- Symptôme : l'essai d'impression comptait 6 pages pour 3 élèves ; le bas de page était gris.
- Cause : la mise en page n'avait été regardée qu'avec deux matières ; le fond de l'écran s'imprimait.
- Correction : version papier resserrée au-delà de huit matières, fond blanc. Parade : règle 93.

### E-129 · 2026-12-28 · Bureau · Deux routes servies n'étaient plus dans aucun écran
- Symptôme : `le_catalogue_des_ecrans_couvre_le_bureau` échouait en fin de vérification complète.
- Cause : les routes de « Décisions de fin d'année » avaient remplacé les anciennes au catalogue.
- Correction : anciennes et nouvelles y figurent. Parade : règle 94.

### E-130 · 2026-12-28 · Finances · On ne pouvait pas payer avant la rentrée
- Symptôme : un paiement ou un arrêté daté d'avant le premier jour de l'année était refusé
  (`DATE_HORS_ANNEE`), alors que les familles réinscrivent et paient en août et septembre.
- Cause : D-033 n'avait traité que l'après (arriérés), pas l'avant.
- Correction : `premier_jour_de_caisse`, `paiement_controler`, `arreter_caisse`. Parade : règle 95.

### E-131 · 2026-12-28 · Année · Ouvrir l'année suivante faisait basculer toute l'application
- Symptôme : dans l'essai du bureau, dès l'année suivante ouverte, les écrans montraient celle-ci, vide.
- Cause : sans année démarrée, `annee_de_travail` prenait la plus récente au lieu de la première (D90).
- Correction : ordre des dates. Vu par une capture, pas par les tests. Parade : règle 95.

### E-132 · 2026-12-28 · Caisse · Le reste dû de l'année en cours était introuvable après réinscription
- Symptôme : la recherche n'ouvrait que la dernière inscription, donc la nouvelle année.
- Cause : la lecture supposait une seule inscription ouverte par élève.
- Correction : inscription de l'année de travail, et passage d'une année à l'autre. Parade : règle 95.

### E-133 · 2026-12-28 · Année · Démarrer la nouvelle année enfermait l'ancienne
- Symptôme : une école qui n'a jamais appuyé sur « démarrer » pouvait démarrer l'année suivante ;
  l'ancienne, en préparation, ne pouvait alors plus ni démarrer ni se clôturer.
- Cause : seul « une année déjà en cours » était vérifié (D90). Vu en relisant l'essai du bureau.
- Correction : `ANNEE_PRECEDENTE_OUVERTE`, dit d'avance à l'écran. Parade : règle 96.

### E-134 · 2026-12-28 · Année · Une ligne pouvait naître dans une année annulée
- Cause : la base ne regardait que « clôturée ». Le service relisait l'année, la base non.
- Correction : `outil_annee_presente`, essai de concurrence avec la création d'une classe. Parade : règle 96.

### E-135 · 2026-12-28 · Outils · Disque plein pendant la compilation
- Symptôme : l'éditeur de liens s'arrête (« Bus error »), 100 % du disque.
- Cause : compilations incrémentales et informations de débogage accumulées dans `target/`, et bases
  `_sqlx_test*` laissées par des essais interrompus.
- Correction : `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` ;
  `target/debug` se refabrique, il peut être vidé.

### E-136 · 2026-12-28 · Référentiel · Plus d'année à ouvrir après 2027-2028
- Symptôme : la contre-épreuve « saut d'année » n'était pas vue ; la liste nationale s'arrêtait là.
- Cause : liste reprise telle quelle de la référence. Une école hors ligne aurait été bloquée en 2028,
  sans bouton ni explication.
- Correction : années jusqu'à 2039-2040 ; une école neuve n'en voit que deux. Parade : règle 97.

### E-137 · 2026-12-28 · Programme · Une ligne de série cachait l'enseignant
- Symptôme : au lycée, donner aux SM un coefficient propre en maths après avoir choisi l'enseignant faisait
  afficher « sans enseignant » ; ses évaluations restaient sur un cours que plus aucun écran ne montrait.
- Cause : la ligne de la série l'emporte (D154), mais l'attribution restait sur la ligne commune. Vu en
  relisant le code avant l'écran.
- Correction : l'attribution suit la ligne, dans les deux sens ; la base garde un seul enseignant par
  matière et par classe ; la migration répare les années ouvertes ; les appréciations du bulletin se
  cherchent par matière. Parade : règle 98.

### E-138 · 2026-12-28 · Jours sans cours · Le mauvais motif, et des absences annoncées à tort
- Symptôme : une inondation pendant les vacances se lisait « Vacances » ; un matin fermé pouvait cacher, à
  l'emploi du temps, la journée entière fermée ; retirer une déclaration annonçait des absences « qui comptent de
  nouveau » alors qu'une autre les couvrait encore. Les compteurs, eux, étaient justes.
- Cause : `pas_de_cours` prenait la première commencée, l'écran la première trouvée, le retrait comptait sans
  regarder les autres déclarations. Règle de la référence (§ 14) mal reprise en T4, vue en écrivant la fiche.
- Correction : la plus précise d'abord ; journée entière avant une moitié ; le retrait regarde le reste.
  Parade : règle 99.

### E-139 · 2026-12-28 · Cycles · Un cycle retiré revenait, ou se retirait avec ses élèves
- Symptôme : un cycle retiré après la clôture voyait son programme recopié à l'ouverture de l'année suivante ; un
  cycle sans périodes se retirait alors que des élèves y étaient inscrits. Vu en écrivant la fiche de B34.
- Cause : la reconduction du programme ne regardait pas `ecole_cycle` (celle des tarifs, si) ; la garde de D-052
  oubliait les inscriptions, possibles avant tout calendrier (D97). Rien ne verrouillait le cycle à la naissance.
- Correction : reconduction limitée aux cycles proposés ; garde étendue ; verrou en partage à la naissance.
  Parade : règle 100.

### E-140 · 2026-12-28 · Enseignants · Un enseignant parti comptait encore comme enseignant de ses matières
- Symptôme : après un départ, « matières sans enseignant » restait à zéro (classes, construction de l'emploi du temps,
  rentrée, programme de la classe) ; la génération plaçait encore ses cours ; confier la classe à un maître lui
  laissait ses matières. Vu en lisant l'existant pour B35.
- Cause : ces lectures cherchaient une attribution, sans regarder si l'enseignant était en activité.
- Correction : les six requêtes joignent l'enseignant actif. Parade : règle 101.

### E-141 · 2026-12-28 · Comptes · Un code remis à la main mêlait O et 0, I et 1
- Symptôme : le code « OYC7 6O1Y » sur la capture de « Personnel » ; recopié avec un zéro, il est refusé.
- Cause : l'alphabet des codes avait toutes les lettres et tous les chiffres, bien que le code soit lu et recopié.
- Correction : les codes neufs (activation et code court du portail) n'ont ni O, 0, I ni 1 ; ceux déjà remis restent
  valables. Parade : règle 102.

### E-142 · 2026-12-28 · Droits · Le directeur apparaissait comme un rôle changé par l'école
- Symptôme : « 1 rôle changé » dans une école qui n'avait rien changé. Vu par le premier essai de B36.
- Cause : le directeur a tous les droits par calcul (D47), pas par la liste des droits habituels.
- Correction : son réglage habituel est « tout ».

### E-143 · 2026-12-28 · Contre-épreuves · Trois copies du projet partageaient les mêmes bases de test
- Symptôme : une mutation de « Personnel » faisait échouer des essais de « Droits particuliers ».
- Cause : `sqlx::test` nomme sa base d'après le chemin du test ; les copies lançaient les mêmes en même temps.
- Correction : résultats jetés, noms distincts, témoin sans mutation avant de commencer. Parade : règle 103.

### E-144 · 2026-12-28 · Bureau · Cocher un droit refermait son sujet
- Symptôme : sur la capture, tous les sujets repliés alors que l'essai venait d'en ouvrir deux.
- Cause : `open` calculé était réécrit par Svelte à chaque changement de la page. L'essai ne cochait qu'une fois.
- Correction : les sujets dépliés sont gardés dans l'écran ; l'essai vérifie qu'ils le restent. Parade : règle 104.

### E-145 · 2026-12-28 · Droits · L'administrateur n'avait pas les appareils ni la synchronisation
- Symptôme : le responsable informatique de l'école ne voyait ni « Synchronisation » ni « Postes et téléphones ».
- Cause : le tableau et le contrat de la référence ne citent que directeur et censeur ; sa phrase sur le rôle (D80,
  validée) donne `appareil.gerer` et `conflit.consulter` à l'administrateur. Nous avions repris le tableau.
- Correction : `referentiels/permissions.json`. Parade : règle 105, essai `chacun_selon_ses_droits`.

### E-146 · 2026-12-28 · Bureau · Une clé refusée par le cloud déconnectait la personne
- Symptôme : au parcours, « Votre session a pris fin » après une clé fausse.
- Cause : `CLE_INCONNUE` répond 401, juste entre l'école et le cloud ; relayé tel quel par le bureau, il y voulait dire
  « session finie ». La réception d'un élève par code avait le même défaut.
- Correction : dans les routes du bureau, un refus de service n'est jamais un 401. Parade : règle 106, essai
  `une_cle_refusee_ne_deconnecte_personne`.

### E-147 · 2026-12-28 · Base · PostgreSQL compilait des requêtes qui n'en avaient pas besoin
- Symptôme : « Postes et téléphones » en 270 ms pour quatre appareils ; la même requête à la main, moins de 1 ms.
- Cause : sans statistiques sur les petites tables, PostgreSQL croit la requête lourde et la compile (`jit`) à chaque
  appel. D'autres écrans le payaient aussi.
- Correction : `jit` coupé à la connexion des deux serveurs (`coeur::base::ouvrir`). L'écran passe à 10 ms.
  Parade : règle 107.

### E-148 · 2026-12-28 · Essais · Trois protections de B38 n'étaient pas vraiment essayées
- Symptôme : retirées en contre-épreuve, les essais passaient encore (verrou du code, verrou du numéro, droit).
- Cause : deux demandes « à la fois » ne se croisaient presque jamais ; le refus de droit venait après l'écriture.
- Correction : le croisement est provoqué (le code est retenu, puis lâché), quinze inscriptions par trois, et l'essai
  vérifie que rien n'a changé. Parade : règle 108.

### E-149 · 2026-12-28 · Finances · Des parts rondes devenaient 99 999
- Symptôme : 250 000 en trois fois, porté à 300 000 : 99 999, 99 999, 100 002. Vu au parcours du bureau.
- Cause : `reajuster` calculait chaque part depuis l'ancienne, déjà arrondie.
- Correction : des parts égales se repartagent depuis le nouveau montant. Parade : règle 110, essai
  `les_dates_font_le_montant`.

### E-150 · 2026-12-28 · Finances · Inscription et réinscription demandées au même élève
- Symptôme : une école avec les deux frais demandés à tous réclamait les deux à chaque élève. Trouvé en écrivant
  la fiche des règles, avant le code.
- Cause : la règle « demandé à tous » (D63) ne regardait pas la sorte de frais.
- Correction : `frais_demande_a` (D-098, point 6). Parade : règle 109, essai `inscription_ou_reinscription`.

### E-151 · 2026-12-28 · Essais · Le verrou des noms de frais n'était pas prouvé
- Symptôme : retiré en contre-épreuve, l'essai « deux postes à la fois » passait encore.
- Cause : comme en E-148, les deux demandes ne se croisaient pas ; l'unicité en base rattrapait parfois le reste.
- Correction : l'essai tient le verrou et vérifie que l'autre poste attend. Parade : règle 108 et E-148.

### E-152 · 2026-12-28 · Discipline · Changer une règle montrait ou cachait d'anciennes sanctions
- Symptôme : rendre visible un type de sanction affichait aux familles celles déjà prononcées, avec leur motif. Trouvé
  à la lecture, avant le code.
- Cause : le portail, le bulletin, le message et le recours lisaient la règle **actuelle** du type.
- Correction : `sanction.visible_famille`, fixé quand on prononce, même reçue d'une école pas encore mise à jour.
  Parade : règle 111, essais `les_sanctions_et_ce_que_voit_la_famille` et `une_sanction_d_une_ecole_pas_a_jour`.

### E-153 · 2026-12-28 · Année · La note de conduite se perdait à la rentrée
- Symptôme : une année ouverte repartait sans note de conduite, sans sanctions au bulletin et sans alertes. La
  référence reprend ces réglages.
- Cause : les colonnes ajoutées à l'année en T7 D2 n'avaient pas rejoint la copie faite par `ouvrir_annee`.
- Correction : elles y sont, et les seuils aussi. Parade : règle 112, essai `la_note_de_conduite_et_l_annee_suivante`.

### E-154 · 2026-12-28 · Discipline · La liste proposée ne revenait pas
- Symptôme : une école qui avait tout retiré appuyait sur « Prendre la liste proposée » : rien. À l'inverse, celle
  qui avait ses sanctions recevait les huit proposées en prenant les fautes.
- Cause : un type retiré comptait comme présent, et les deux listes se prenaient ensemble.
- Correction : chaque liste se prend seule, vide, et remet ce qui était retiré. Essai
  `la_liste_proposee_puis_les_siennes`.

### E-155 · 2026-12-28 · Performance · Les alertes de conduite prenaient plus d'une minute
- Symptôme : « Prévenir la direction », « Incidents » et « Sanctions » dépassaient 60 s à 3 000 élèves et 6 000
  incidents. Jamais vu : la grosse école simulée n'a aucun incident.
- Cause : `inscriptions_de_la_chaine` dans un `IN` de jointure, rejouée pour chaque paire élève × implication.
- Correction : `CROSS JOIN LATERAL`, une fois par élève (même résultat ; la requête, 86 s estimées → 0,14 s).
  Parade : règle 113.

### E-156 · 2026-12-28 · Bureau · Un élève à deux seuils aurait bloqué l'écran « Sanctions »
- Symptôme : deux alertes pour le même élève, donc deux fois la même clé de liste : Svelte arrête l'écran. Trouvé à la
  lecture, avant l'école.
- Cause : une ligne par seuil atteint, avec l'élève pour clé. Et 200 élèves signalés auraient fait 200 bandeaux.
- Correction : `alertes_par_eleve`, une ligne par élève, cinq visibles puis « Voir les autres ». Parade : règle 114,
  essai `une_ligne_par_eleve_puis_la_suite` et parcours.

### E-157 · 2026-12-28 · Essais · Compter ne disait pas lesquelles
- Symptôme : la contre-épreuve « le bulletin lit la règle du type » passait inaperçue.
- Cause : l'essai vérifiait « 2 sanctions » ; l'ancienne règle en donnait 2 aussi, d'autres.
- Correction : il vérifie leurs noms. Parade : règle 115.

### E-158 · 2026-12-29 · Messages · « Aïssatou » coûtait deux SMS
- Symptôme : un prénom avec « ï », ou « n° » dans le reçu, doublait le coût ; la famille ne recevait alors qu'un avis
  vague (« un message vous attend »).
- Cause : ces lettres ne sont pas dans l'alphabet des SMS ; le message entier change de codage.
- Correction : `ecrire_le_sms` retire ces accents quand cela économise un SMS ; « ° » devient « o ». Parade : règle 116.

### E-159 · 2026-12-29 · Messages · Le résumé des échéances pouvait ne jamais partir
- Symptôme : si l'école se synchronisait avant l'heure du résumé, les échéances du jour étaient perdues.
- Cause : les comptes étaient marqués « relus aujourd'hui » avant l'heure où le résumé s'écrit.
- Correction : la relecture attend l'heure du résumé. Parade : règle 117.

### E-160 · 2026-12-29 · Messages · Le SMS de l'école remplacé par un avis
- Symptôme : un texte court écrit par l'école pour le SMS ne partait pas si le message de la boîte était long (D168).
- Cause : la forme se décidait sur le texte de la boîte, puis s'appliquait à tous les canaux.
- Correction : `texte_du_canal`, essai `le_sms_dit_ce_que_l_ecole_a_ecrit`.

### E-161 · 2026-12-29 · Messages · Réglages perdus ou écrasés
- Symptôme : les messages ne passaient pas à l'année suivante ; retirer un modèle faisait taire un message allumé ; deux
  postes s'écrasaient sans le savoir ; le seuil d'absences n'était jamais annoncé.
- Cause : reprise à la main (règle 112 oubliée), aucun contrôle d'usage ni de version, événement remis à plus tard.
- Correction : reprise par `ouvrir_annee`, `MODELE_UTILISE`, versions vérifiées, `faits_seuil`. Essais dans
  `messages_automatiques.rs` et `notifications.rs`.

### E-162 · 2026-12-29 · Messages · Un champ « Heure » vide pour une absence
- Symptôme : l'écran proposait d'insérer « Heure » dans le message d'absence ; une absence n'a pas d'heure. Vu sur la
  première capture.
- Cause : absence, retard et départ partageaient la même liste de champs.
- Correction : l'absence ne propose plus que date, matin ou après-midi et motif. Parade : règle 118.

### E-163 · 2026-12-29 · Essais · Disque plein pendant la vérification
- Symptôme : édition de liens en échec, « No space left on device » ; aucun test n'avait tourné.
- Cause : 44 Go d'anciennes compilations du projet dans `target/debug/deps`, avec informations de débogage.
- Correction : anciennes compilations supprimées, tests rejoués avec `CARGO_PROFILE_TEST_DEBUG=0`. Parade : règle 119.

### E-164 · 2026-12-29 · Messages · Un canal éteint envoyait encore
- Symptôme : l'école éteint les SMS ; ceux qui attendaient du crédit partaient quand même, payés, à l'achat suivant.
- Cause : l'extinction n'était lue qu'à l'ouverture d'un envoi, pas à son départ.
- Correction : `fermer_les_eteints`, essai `un_canal_eteint_n_emporte_plus_rien`. Parade : règle 120.

### E-165 · 2026-12-29 · Messages · Un message périmé jamais clos
- Symptôme : écrit sans Internet, périmé avant la connexion, le message restait « en attente » pour toujours.
- Cause : le cloud n'ouvrait rien (périmé) et l'école attendait une réponse.
- Correction : `clore_les_messages` le clôt, essai `un_message_perime_se_clot`. Parade : règle 121.

### E-166 · 2026-12-29 · Messages · Le crédit additionné pour chaque envoi
- Symptôme : vu à la relecture, avant livraison ; la première mesure n'avait aucun mouvement de crédit et ne le montrait pas.
- Cause : la somme du crédit était une sous-requête de chaque ligne.
- Correction : une somme par canal, puis nouvelle mesure avec les mouvements. Parade : règles 113 et 122.

### E-167 · 2026-12-29 · Jours sans cours · Les fêtes de l'ancienne année
- Symptôme : sur une machine chargée, ouvrir les fêtes proposées juste après avoir changé d'année montrait les dates de
  l'année d'avant ; l'ajout était refusé. Vu à la vérification complète de B42.
- Cause : l'ancien contenu restait cliquable pendant la lecture de la nouvelle année.
- Correction : contenu inactif pendant la lecture, sur les six écrans de réglage qui changent d'année ; le parcours
  ralentit cette lecture exprès. Premier essai trop large : il bloquait aussi un formulaire ouvert, pendant la
  relecture qui suit un refus ; un formulaire ouvert reste donc actif. Parade : règle 123.

### E-168 · 2026-12-29 · Demandes des parents · Une justification impossible à accepter
- Symptôme : vu à la relecture, avant l'écran. Sans motif du parent, accepter était refusé (`MOTIF_REQUIS`) et l'école ne
  pouvait pas en donner un.
- Cause : le service ne prenait que le motif du parent, qui est facultatif.
- Correction : `Decision.motif`, essai `de_la_demande_a_la_reponse`. Parade : règle 125.

### E-169 · 2026-12-29 · Demandes des parents · Le retard de l'école compté au parent
- Symptôme : envoyée à temps mais lue tard, une justification était refusée au surveillant (`DELAI_DEPASSE`).
- Cause : le délai se comptait jusqu'au jour du traitement.
- Correction : `recue_le`, essai `le_delai_se_compte_a_l_envoi`. Parade : règle 124.

### E-170 · 2026-12-29 · Demandes des parents · Des demandes sans réponse possible
- Symptôme : absence déjà justifiée, sanction déjà annulée ou appel corrigé entre-temps : accepter échouait, la demande
  restait ouverte ou ne pouvait qu'être refusée.
- Cause : le service supposait que rien n'avait changé depuis l'envoi.
- Correction : « déjà fait », « sans objet » et `absence_visee`, essais `deja_justifiee_ou_appel_corrige` et
  `une_sanction_contestee`. Parade : règle 125.

### E-171 · 2026-12-29 · Messages · « Demande acceptée » en réponse à une question
- Symptôme : un parent qui demandait un rendez-vous recevait « Demande acceptée. Jeudi à 10 h. », et une longue réponse
  serait partie en plusieurs SMS payés.
- Cause : un seul texte pour tous les types de demande ; la limite d'un SMS ne valait que pour les résumés.
- Correction : `faits_demandes`, essais `la_reponse_va_a_qui_a_demande` et `une_longue_reponse_ne_coute_qu_un_sms`.

### E-172 · 2026-12-29 · Demandes des parents · Demandes de l'année suivante invisibles
- Symptôme : « Aujourd'hui » ne comptait que l'année de travail ; clôturer une année fermait les demandes sans le dire.
- Cause : la règle 95 (deux années ouvertes) n'avait pas été appliquée à cette carte.
- Correction : carte, écran et étape « Clôturer » ; essai `filtres_et_deux_annees`.

### E-173 · 2026-12-29 · Demandes des parents · Cinq secondes pour ouvrir l'écran
- Symptôme : 5 à 7 s avec 6 000 demandes sur 3 000 élèves, vu à la mesure, avant livraison.
- Cause : l'absence visée et sa période étaient cherchées pour toutes les demandes, page ou pas.
- Correction : liste légère, puis détail de 25 lignes : 0,07 à 0,09 s. Parade : règle 126.

### E-174 · 2026-12-29 · Messages · Un compteur bloqué pour toujours
- Symptôme : vu à la relecture, avant l'écran. Un message resté fermé quand l'année est clôturée comptait « non lu » sur
  « Aujourd'hui » et au portail des parents, sans moyen de le lire.
- Cause : la base n'écrit plus dans une année clôturée ; les compteurs ne le savaient pas.
- Correction : `messages_recus` et `boite_portail`, essai `une_annee_cloturee_n_attend_plus`. Parade : règle 127.

### E-175 · 2026-12-29 · Messages · Le même message deux fois
- Symptôme : vu à la relecture. Fiche d'enseignant reliée à un compte après l'envoi : le message arrivait en double, et en
  lire un laissait l'autre « non lu ».
- Cause : la boîte listait les lignes de destinataires, pas les messages.
- Correction : une ligne par message, essai `une_fiche_reliee_apres_coup`. Parade : règle 128.

### E-176 · 2026-12-29 · Messages · L'auteur prévenu de son propre message
- Symptôme : vu à la relecture. Écrire à tout le personnel laissait « 1 message non lu » à celui qui venait de l'écrire.
- Cause : l'auteur fait partie du personnel, sans distinction.
- Correction : sa ligne naît lue, essai `chacun_lit_le_sien`.

### E-177 · 2026-12-29 · Ma boîte · Une page élargie par un message
- Symptôme : vu sur la première capture : bandeau, cartes et liste dépassaient à droite.
- Cause : les premiers mots du message étaient tenus sur une seule ligne, qui poussait toute la page.
- Correction : ils passent à la ligne ; le parcours refuse tout débordement, sur toutes ses captures (contre-épreuve :
  164 pixels de trop avec l'ancien style, 0 avec le nouveau). Aucun autre écran ne débordait. Parade : règle 129.

### E-178 · 2026-12-29 · Design · « Trop Ai-look »
- Symptôme : remarque du responsable du porteur du projet sur les 42 écrans : design bon, mais il ressemble à ce que fait une
  IA.
- Cause : en réponse à « trop nu » (E-100), des dégradés, des cercles translucides, des ombres et des cartes qui se
  soulèvent partout : de la décoration à la place d'un style.
- Correction : le thème et le style de `my-tanstack-app` (D-104), charte du skill `/design-ecran` réécrite. Parade : règles 74
  et 130.

### E-179 · 2026-12-29 · Inscrire un élève · « Fille » écrasé par un interrupteur
- Symptôme : vu en comparant les captures d'avant et d'après : le bouton « Fille » était rétréci, un rond blanc sur son texte.
- Cause : B41 a nommé `.bascule` l'interrupteur des messages automatiques, un nom déjà pris par « Fille / Garçon » (B7). Le
  parcours cliquait toujours le bouton : rien n'échouait.
- Correction : l'interrupteur s'appelle `.interrupteur`. Parade : règle 131.

### E-180 · 2026-12-29 · Petite fenêtre · Des colonnes coupées sans un signe
- Symptôme : vu sur les captures à 1 024 pixels, avant livraison du thème : à la caisse, les colonnes « Reste » et l'état des
  frais étaient cachées ; le poids des périodes et la salle au programme étaient coupés ; des montants sortaient de leur
  carte ; à la liste, les noms touchaient la classe.
- Cause : l'application permet cette taille depuis le début, mais on n'essayait qu'à 1 280. Le contrôle d'E-177 ne regardait
  que la page, or les cartes cachent ce qui dépasse.
- Correction : une mise en page pour les petites fenêtres ; le parcours contrôle chaque boîte, aux deux tailles. Parade :
  règle 132.

### E-181 · 2026-12-29 · Une trentaine d'écrans · La confirmation hors de vue
- Symptôme : en bas d'une longue liste (impayés, absences, demandes des parents…), on agissait et rien ne semblait se
  passer : « Message déposé » s'écrivait tout en haut de la page.
- Cause : le message est en tête d'écran ; certains écrans remontaient après l'action, les autres non. Les essais jouent des
  listes de trois élèves, où tout tient sans défiler.
  Les deux écrans les plus longs, « Faire l'appel » et « Saisir des notes », étaient dans le même cas ; après une note
  refusée, on revenait à la première note, pas à celle à corriger.
- Correction : un seul composant (`Fait.svelte`), qui reste sous la barre du haut quand la page défile et se ferme d'une
  croix ; un refus (`Refus.svelte`) fait venir la page jusqu'à lui. Le parcours contrôle les deux, page descendue et petite
  fenêtre ; sans le message collé en haut, il échoue dès l'appel. L'écran ramène à la ligne refusée. Parade : règle 133.

### E-182 · 2026-12-29 · Dix-sept écrans · « Retirer » confirmé en bleu
- Symptôme : la confirmation d'un retrait ou d'une annulation avait la couleur d'« Enregistrer ».
- Cause : le bouton rouge existait depuis « Ma caisse », sans règle qui dise quand s'en servir.
- Correction : rouge partout où l'on retire, annule ou supprime. Parade : règle 133.

### E-183 · 2026-12-29 · Thème · Le modèle regardé en partie
- Symptôme : question du porteur du projet : « Tu as vérifié d'autres pages ? » Huit pages sur 53 avaient été regardées, avec
  le guide de style et les cinq captures ; le compte rendu ne le disait pas.
- Cause : les couleurs et le cadre étaient les mêmes partout ; on en a conclu, à tort, que le reste aussi.
- Correction : les 53 pages revues, leurs composants repris ou écartés avec la raison (D-104, points 12 à 15). Parade :
  règle 134.

### E-184 · 2026-12-29 · Fenêtres · Une croix qui s'en va, un champ trop large
- Symptôme : vu sur les captures, avant livraison : la croix partait en défilant dans « Régler un message » ; « Heure »
  sortait de la fenêtre dans « Signaler un incident » ; derrière trois fenêtres, la liste disparaissait. Et un défaut
  ancien : à « Impayés », « Frais » et « Fiche » étaient écartés l'un de l'autre. « Avis envoyé » recouvrait la ligne
  suivante dans « Voir l'emploi du temps ».
- Cause : toute la fenêtre défilait, la croix avec ; des colonnes prévues pour une page entière ; des écrans qui cachaient
  leur liste pendant la saisie ; un message posé dans une carte qui coupe ce qui dépasse.
- Correction : seule la fiche défile, boutons toujours en bas ; colonnes refaites ; la liste reste ; le message en tête. Contre-épreuve : le parcours refuse l'ancienne
  version (« la croix reste visible »). Parade : règle 135.

### E-185 · 2026-12-29 · Rust · `unwrap()` dans les tests de `vues/jauge.rs`
- Symptôme : clippy `unwrap_used` refuse quatre lignes, vu seulement à la vérification complète.
- Cause : règle 63 non relue ; le nouveau module avait été essayé avec `cargo test`, qui ne lance pas clippy.
- Correction : `expect("une jauge")`. Parade : règle 63 ; après un nouveau module Rust, `cargo clippy --all-targets` tout de suite.

### E-186 · 2026-12-29 · Métier · Examen blanc : l'élève qui change de classe perdait sa note
- Symptôme : composé en CM2 A puis passé en CM2 B, l'élève n'avait ni moyenne ni rang à la publication.
- Cause : `calculer` lisait les notes de la seule inscription du jour.
- Correction : les notes suivent la chaîne des inscriptions, une épreuve ne comptant qu'une fois. Parade : règle 136.

### E-187 · 2026-12-29 · Métier · Le correcteur désigné pouvait noter, pas ouvrir la feuille
- Symptôme : `examen_blanc.noter_siennes` permettait d'écrire ; la lecture de la feuille était refusée et aucun écran n'y menait.
- Cause : deux règles de droit, une pour lire, une pour écrire.
- Correction : `droit_de_feuille`, employée par la feuille, la saisie et les listes. Parade : règle 137.

### E-188 · 2026-12-29 · Métier · « Notes à saisir » ne tombait jamais à zéro après un examen blanc
- Symptôme : « Aujourd'hui », « Mes cours » et « Saisir des notes » réclamaient les notes manquantes d'une session publiée,
  qu'on ne peut plus saisir, et celles qu'un autre correcteur devait mettre ; la feuille publiée se montrait ouverte.
- Le parcours en a trouvé la suite : « Moyennes de la classe » et la clôture réclamaient les mêmes notes, et une matière qui
  n'avait que cet examen, hors moyenne, passait pour évaluée.
- Correction : une session publiée n'attend plus rien, dans les six lectures ; on compte au correcteur, sinon à l'enseignant
  actuel ; `feuille.fermee` dit pourquoi ; « sans évaluation » veut dire « sans évaluation qui compte ». Parade : règle 138.

### E-189 · 2026-12-29 · Métier · Un départ refaisait tout le classement d'un examen publié
- Symptôme : après la réouverture d'une période, un élève parti depuis la publication sortait du calcul, et les rangs de tous
  étaient refaits sans lui.
- Correction : le refait reprend les candidats de la publication. Parade : règle 139.

### E-190 · 2026-12-29 · Métier · Un lancement par erreur ne se défaisait pas
- Symptôme : une fois lancé, un examen aux mauvaises dates restait ; en préparation, rien ne se modifiait non plus.
- Correction : `annuler_lancement` tant qu'aucune note n'est saisie, `modifier_session`, `modifier_epreuve`. Parade : règle 140.

### E-191 · 2026-12-29 · Métier · Les familles voyaient les notes d'un examen avant sa publication
- Cause : `portail::notes` montrait toute note saisie ; seule la moyenne attendait la publication.
- Correction : la note d'une épreuve attend sa session. Parade : règle 141.

### E-192 · 2026-12-29 · SQL · Deux déclencheurs récrits sans leur réglage
- Symptôme : test `schema` en échec, `plan_cache_mode` absent. Correction : réglage récrit. Parade : règle 142.

### E-193 · 2026-12-29 · TypeScript · Deux types du même nom réunis en silence
- Symptôme : `PourQui` existait déjà ; ses champs s'ajoutaient à ceux du nouveau, sans erreur. Correction : `NiveauExamen`.
  Parade : règle 143.

### E-194 · 2026-12-29 · Essais · Parcours en échec ou ralenti sans défaut dans l'application
- Cause : une migration, puis du code Rust, changés pendant que le parcours tournait. Parade : règle 144.

### E-195 · 2026-12-29 · Écran · Chevron à la ligne, « 0 sur 0 » avec une coche verte
- Symptôme : vus sur les captures seulement. La carte d'un examen a cinq morceaux dans une grille de quatre colonnes ; une classe
  sans élève était dite « finie » et proposée au correcteur.
- Correction : carte en ligne souple ; « aucun élève », sans feuille à ouvrir ; dans la liste d'un cours, une épreuve publiée
  porte le cadenas et « résultats publiés ». Parade : règle 145.

### E-196 · 2026-12-29 · Métier · Résultat reçu avant les décisions : l'écran proposait encore « attend l'examen »
- Cause : la proposition ne lisait que la classe et la moyenne, jamais le relevé.
- Correction : `EleveADecider::proposer`, « admis » si un relevé existe. Parade : règle 146.

### E-197 · 2026-12-29 · Métier · La fiche de l'élève ne montrait pas son examen national
- Cause : D108 (le résultat entre dans le parcours) reprise dans le portail et le dossier, oubliée dans la fiche.
- Correction : `AnneeDeParcours.examen`. Parade : règle 141, dans l'autre sens : une donnée se montre partout où on la cherche.

### E-198 · 2026-12-29 · Métier · Un relevé « à compléter » ne se terminait nulle part
- Symptôme : la série donnée avec un relevé, la décision pas encore prise, était perdue sans le dire ; ajoutée plus tard, le
  relevé étant déjà là, elle était refusée.
- Correction : `declarer_admis` complète le relevé existant ; carte « À compléter ». Parade : règle 147.

### E-199 · 2026-12-29 · Concurrence · Deux personnes recopiaient la même liste : la seconde perdait tout son lot
- Cause : l'unicité du relevé, découverte à l'écriture, annulait la transaction entière.
- Correction : verrou des inscriptions, dans l'ordre, avant de lire les relevés. Parade : règle 148.

### E-200 · 2026-12-29 · Métier · « Redouble » par erreur dans une année clôturée ne se défaisait pas
- Correction : `remettre_en_attente` et un passage de plus dans `outil_annee_ouverte`. Parade : règle 140.

### E-201 · 2026-12-29 · Métier · Un admis de l'école aurait figuré sur la liste officielle imprimée
- Symptôme : trouvé en relisant, avant livraison : « Liste des admis » prenait toute décision « admis », même sans relevé.
- Correction : seuls les relevés y sont ; l'écran dit « pas encore sur la liste officielle ». Parade : règle 149.

### E-202 · 2026-12-29 · Écran · Une ligne cochée prenait deux teintes sous la souris
- Symptôme : vu sur la capture en sombre ; le bouton du bout de ligne gardait la couleur de la ligne cochée, le reste non. Même
  défaut dans « Réinscriptions ».
- Correction : la ligne entière change de couleur, pas le bouton qui en occupe une partie ; cochée, elle reste bleue.

### E-203 · 2026-12-30 · Écran · « Préparer l'année » menait au mauvais endroit
- Symptôme : trouvé en relisant avant de coder : « Dire qui enseigne quoi » ouvrait « Classes et programme », où cela ne se fait
  pas ; « Inscrire les élèves » ouvrait « Importer une liste », écran pas encore construit.
- Correction : l'étape donne l'écran, l'année et la rubrique. Parade : règle 150.

### E-204 · 2026-12-30 · Métier · L'année suivante n'apparaissait jamais pendant que l'actuelle court
- Cause : l'assistant prenait l'année de travail, toute cochée, au lieu de celle qu'on prépare (D90).
- Correction : l'année pas encore démarrée d'abord, sinon la suivante à ouvrir ; un choix quand il y en a deux.

### E-205 · 2026-12-30 · Métier · La carte « Préparer l'année » restait toute l'année
- Symptôme : une école sans frais ni appareils gardait « 12 étapes sur 14 » jusqu'en juillet.
- Correction : l'année démarrée, le facultatif n'est plus réclamé. Parade : règle 127.

### E-206 · 2026-12-30 · Métier · Des étapes se cochaient trop tôt
- Symptôme : « Poser les périodes » dès qu'un cycle en avait, « Poser le programme » dès une matière, « Inscrire les élèves » dès un
  élève.
- Correction : voir D-107, point 7. Un calendrier posé sans période ne coche rien non plus.

### E-207 · 2026-12-30 · Écran · Une étape s'ouvrait pour qui n'a pas le droit de la faire
- Correction : `ouvrable` vient des droits du geste ; sinon « Autre compte ». Un essai vérifie, pour trois rôles, que toute étape
  ouvrable est dans leur menu. Parade : règle 137.

### E-208 · 2026-12-30 · Écran · Deux phrases fausses sur le démarrage
- Symptôme : « les notes, l'appel et la caisse s'ouvrent » : vu dans l'école de 3 000 élèves, qui les emploie avant d'avoir démarré.
  « En cours depuis le 01/10/2027 », lu en juillet 2027 sur la capture.
- Correction : « elle devient l'année en cours » ; « démarrée, rentrée le…, dans 68 jours ». Parade : règle 151.

### E-209 · 2026-12-30 · Essais · Des contre-épreuves lancées ensemble se gênaient
- Symptôme : plus d'échecs que prévu, différents d'une fois à l'autre.
- Cause : une même suite prend toujours les mêmes noms de bases.
- Correction : relancées une à une, 19 sur 19 vues, chacune à l'endroit attendu. Parade : règle 152.

### E-210 · 2026-12-30 · Écran · Toucher l'année à ouvrir ne changeait rien
- Symptôme : trouvé en relisant : en mai, si l'année en cours n'a jamais été démarrée, « 2027-2028 » remontrait 2026-2027.
- Cause : « pas d'année » voulait dire à la fois « celle qui vient » et « celle à ouvrir ».
- Correction : la demande dit laquelle des deux (`QuelleAnnee`) ; essai ajouté.

### E-211 · 2026-12-30 · Métier · L'import créait une seconde fiche à un élève connu
- Symptôme : trouvé en écrivant la fiche des règles : une liste de la rentrée donnait une nouvelle fiche et un nouveau matricule à
  chaque élève de l'an dernier (contraire à D85).
- Correction : l'élève connu est retrouvé, sa fiche se complète ; dans le doute, la personne répond (D-108, point 4).

### E-212 · 2026-12-30 · Import · De vraies listes étaient refusées ou mal lues
- Symptôme : un titre au-dessus du tableau, le nom et le prénom ensemble, « 7ème année A », plusieurs feuilles : refus, ou première
  feuille seule. Après une ligne vide, le numéro de ligne annoncé n'était plus celui du fichier.
- Correction : lecture refaite (`domaine::import`, `domaine::niveau`). Parade : règle 156.

### E-213 · 2026-12-30 · Import · Trois lectures fausses, vues en écrivant les essais
- « 11ème » seul prenait la classe « 11E SM » ; « Total : 2 » était lu comme un élève ; une colonne « à » après « Né(e) le » était
  ignorée. Corrigées, un essai chacune. Parade : règle 156.

### E-214 · 2026-12-30 · Écran · « Aucun élève à importer » cachait la vraie raison
- Symptôme : un élève refusé au dernier moment (dette, date) donnait une phrase générale.
- Correction : la phrase cite la première ligne et son motif. Parade : règle 154.

### E-215 · 2026-12-30 · Métier · « Connu » élargi à tort, puis ramené à D19
- Symptôme : pour un essai, j'avais compté comme connus des élèves avec un matricule et sans aucune inscription.
- Correction : retour à la règle validée (D19 : une inscription au moins).

### E-216 · 2026-12-30 · Écran · Les corrections se perdaient en changeant d'écran
- Symptôme : trouvé en écrivant la fiche de l'écran : aller créer la classe « CM2 C » dans « Classes » effaçait tout le travail ;
  « Fermer » aussi, sans prévenir.
- Correction : le cadre garde la liste en cours jusqu'à la déconnexion ; « Fermer » demande. Parade : règle 153.

### E-217 · 2026-12-30 · Essais · Quatre protections de l'import n'étaient pas éprouvées
- Symptôme : sans elles, aucun essai n'échouait : contact principal, élève connu écrit deux fois sans date, « un autre enfant »,
  verrou des frais (l'essai lancé « en même temps » passait par chance).
- Correction : deux essais ajoutés, puis les quatre vues. Parade : règle 155.

### E-218 · 2026-12-30 · Essais · Une base annexe impossible à supprimer, encore
- Symptôme : un essai de transfert échoue une fois dans la série complète (« permission denied to terminate process »).
- Cause : la même que E-070, corrigée alors dans les essais de synchronisation seulement ; `transferts.rs` avait sa propre copie.
- Correction : la même reprise. Parade : règle 157.

### E-219 · 2026-12-30 · Métier · « 13ème » ne donnait pas la Terminale dans tous les cas
- Symptôme : trouvé en vérifiant la remarque du porteur du projet : « 13ème année (Terminale) SM » ou « Tle 13ème SM » donnait la
  Terminale sans sa série, avec une classe inconnue ; « Terminales SM » donnait la série SS ; une classe de 12ème pouvait
  s'appeler « 13ème SM ».
- Correction : `domaine::niveau` lit le niveau redit de l'autre façon ; le nom d'une classe est contrôlé (D-108, point 11).
- Parade : règle 158.

### E-220 · 2026-12-30 · Métier · Le dossier emportait ce qui a été marqué après le départ
- Symptôme : trouvé en relisant B49 : un élève parti le 3, noté parti le 27, aurait eu dans son dossier les absences du 4 au 27.
- Cause : jusque-là l'exeat se faisait le jour même ; l'écran permet de dater le départ de son dernier jour de présence.
- Correction : le dossier s'arrête à la date de l'exeat (D-109, point 4). Parade : règle 159.

### E-221 · 2026-12-30 · Confidentialité · Le motif d'un départ allait sur les téléphones des enseignants
- Symptôme : trouvé en relisant B49, avant toute mise en service : la nouvelle colonne `inscription.motif_sortie` partait avec la ligne.
- Correction : `synchro::tirage` la retire pour qui n'a pas la scolarité ; essai ajouté. Parade : règle 160.

### E-222 · 2026-12-30 · Essais · Un nom de fichier à accents devenait « download »
- Cause : le navigateur d'essai tournait en `fr_FR.UTF-8`, langue absente de la machine. Le mettre en `C.UTF-8` seul rendait les
  dates à l'américaine.
- Correction : `LC_ALL=C.UTF-8` et `LANGUAGE=fr`. Dans l'application, le nom passe par la fenêtre du système. Parade : règle 161.

### E-223 · 2026-12-30 · Mesure · 300 absents qui n'étaient pas là
- Symptôme : l'écran aussi rapide avec 300 élèves toujours absents que sans : l'ajout avait échoué (une colonne obligatoire oubliée).
- Correction : refait, 165 élèves à décider, 0,6 s. Parade : règle 162.

### E-224 · 2026-12-30 · Écran · Les élèves trouvés s'affichaient sur les boutons
- Symptôme : trouvé en essayant la vraie application : la liste sortait tout en bas de « Noter un départ », loin de la recherche.
- Cause : une hauteur réservée ajoutée autour du champ ; la liste se plaçait sous cette hauteur. Aucune capture ne montrait ce moment.
- Correction : la liste suit le champ ; l'essai mesure la distance et prend une capture. Parade : règle 163.

### E-225 · 2026-12-30 · Écran · « Enregistré » restait affiché à côté d'un refus
- Symptôme : trouvé dans la vraie application : un second enregistrement refusé (emplacement interdit) sous le message vert du premier.
- Correction : le message s'efface au geste suivant, et un refus prend sa place. Parade : règle 163.

### E-226 · 2026-12-30 · Essais · Un essai qui dépend de ce que d'autres ont fait, et une cause affirmée trop vite
- Symptôme : le parcours court passe, le parcours complet attend une carte qui ne vient pas.
- Cause : une autre étape avait fait un appel récent où l'élève était là ; l'écran avait raison. Deux explications données d'abord sans
  regarder les données (dont une fausse : « la mauvaise année ») ont coûté un passage complet.
- Correction : la base gardée au moment de l'échec, puis l'élève absente aussi aux appels récents. Parade : règle 164.

### E-227 · 2026-12-30 · Écran · Le reçu imprimé revenait par-dessus l'élève suivant
- Symptôme : une fois, le parcours complet attend l'élève suivant à la caisse et voit encore l'ancien reçu.
- Cause : ancienne (B4) : « Imprimer » redemande le reçu ; touché juste après, « Élève suivant » était défait par la réponse.
- Correction : les deux boutons attendent le reçu ; l'essai ralentit le serveur exprès. Les autres écrans qui impriment n'ont pas
  ce cas (regardés un à un). Parade : règle 165.

### E-228 · 2026-12-30 · Service · Deux postes recevaient le même dossier avec un message trompeur
- Symptôme : le second poste lisait « élève déjà inscrit », comme si on s'était trompé d'élève, au lieu de « dossier déjà reçu ».
- Cause : les deux regardaient en même temps si le dossier était reçu, avant que l'un des deux n'écrive.
- Correction : un verrou par dossier avant de regarder ; essai à quatre tours. Parade : règle 155 et contre-épreuve `verrou-dossier`.

### E-229 · 2026-12-30 · Écran · Un élève inscrit sans contact restait sans classe
- Symptôme : trouvé en écrivant l'écran : la répartition exige un contact, et aucun écran ne permettait d'en ajouter un après l'inscription.
- Cause : la fiche de l'élève était en lecture seule (D-063, point 4), le contact facultatif à l'inscription (D-065).
- Correction : « Ajouter un contact » sur la fiche d'arrivée et sur la fiche de l'élève (D-110, point 7). Parade : règle 169.

### E-230 · 2026-12-30 · Écran · Renoncer à choisir un fichier aurait fermé la fenêtre
- Cause : la case du fichier envoie `cancel`, comme la touche Échap ; la fenêtre l'écoutait sans regarder d'où il venait.
- Correction : `Fenetre` n'écoute que le sien. Parade : règle 163 (essai dans la vraie application).

### E-231 · 2026-12-30 · Écran · Deux lignes au même texte auraient cassé la fiche
- Symptôme : trouvé en relisant : un élève qui a passé deux fois le même examen national, ou deux notes égales le même jour dans le
  contrôle, donne deux lignes identiques ; l'écran s'en servait comme d'une clé.
- Correction : les listes de phrases se parcourent par leur rang, ici et dans les 21 autres écrans qui en montrent.
  Parade : règle 166.

### E-232 · 2026-12-30 · Écran · Un téléphone écrit sans nom disparaissait
- Symptôme : trouvé en relisant : le contact n'était envoyé que si un nom ou un prénom était écrit ; le numéro seul était perdu sans un mot.
  Le même défaut existait dans « Inscrire un élève » (B7).
- Correction : le numéro part aussi, le moteur dit que le nom manque ; ajouté au parcours. Parade : règle 167.

### E-233 · 2026-12-30 · Essais · Cinq protections de l'arrivée n'étaient pas éprouvées
- Symptôme : sans elles, aucun essai n'échouait : les droits du service lui-même (l'écran refusait avant), un élève reparti sans classe,
  deux retraits à la fois d'un dossier qui avait rejoint un élève.
- Correction : essais ajoutés, puis les cinq vues. Parade : règle 168.

### E-234 · 2026-12-30 · Essais · La même suite lancée trois fois à la fois, malgré la règle
- Symptôme : le témoin des contre-épreuves, sans rien de retiré, échoue dix fois.
- Cause : trois files de contre-épreuves en parallèle sur les mêmes bases (règle 152, écrite pourtant).
- Correction : une seule file, chaque protection avec les essais qui la regardent ; le témoin d'abord, et rien n'est lu s'il échoue.

### E-235 · 2026-12-30 · Métier · « Ses notes comptent ici » alors qu'elles n'entraient dans aucun bulletin
- Symptôme : vu dans la vraie application : 16 notes d'un trimestre déjà clôturé, et la phrase au-dessus du signal contraire.
- Cause : la phrase s'écrivait dès que le dossier avait des notes. En la corrigeant, un essai a montré deux autres cas : un élève arrivé après
  la fin du trimestre n'a pas de bulletin pour ce trimestre, même clôturé plus tard (le bulletin va à ceux qui sont là le dernier jour) ; un
  dossier qui rejoint un élève après la clôture n'est pas dans le bulletin déjà fait.
- Correction : l'aperçu et la fiche disent « déjà fini ici », avec le nom du trimestre ; retirer un dossier prévient qu'un bulletin déjà fait
  ne change pas. Deux essais. Vues ensuite sur les captures : « ses notes comptent » encore écrit sous le choix de l'année, et « déjà fini à
  son arrivée » pour une élève présente depuis octobre (c'est le dossier qui était en retard) ; corrigées. Parade : règle 170.

### E-236 · 2026-12-30 · Métier · Un dossier de fin d'année refusé pour un élève déjà inscrit
- Symptôme : si le dossier ne dit pas le niveau suivant, le moteur demandait « choisir le niveau » alors que l'élève était déjà inscrit ;
  l'écran, lui, ne montre plus ce champ dans ce cas : impossible d'enregistrer. À l'inverse, un exeat de l'an passé pour un élève connu mais
  pas inscrit cette année l'aurait inscrit, sans le dire, au niveau de l'an passé.
- Cause : le niveau se vérifiait avant de savoir si l'élève avait déjà sa place.
- Correction : le niveau n'est exigé qu'au moment d'inscrire (`placer`). Deux essais. Trouvé en relisant, pas par un essai.

### E-237 · 2026-12-30 · Essais · Le parcours attendait « Cet écran arrive bientôt » sur l'écran qui venait d'être fait
- Symptôme : le parcours complet s'arrête à l'étape 4, après 20 minutes de vérification. Déjà arrivé à B47.
- Cause : l'étape visait le prochain écran à construire ; l'essai court de l'écran nouveau ne la joue pas.
- Correction : elle vise le dernier écran prévu (« Comptes des parents ») ; un commentaire dit quand la retirer. Parade : règle 171.

### E-238 · 2026-12-30 · Essais · Le parcours complet n'a pas le même décor que l'essai court
- Symptôme : la partie « arrivées » passe seule, et s'arrête dans le parcours complet : deux années y sont ouvertes, la phrase le dit.
- Cause : l'essai court prépare une école plus simple. L'écran avait raison, l'essai avait tort.
- Correction : l'essai accepte une ou deux années. C'est aussi ce décor qui a montré la phrase fausse sous le choix de l'année (E-235).

### E-239 · 2026-12-30 · Métier · Réunir deux fiches échouait dès qu'un élève avait des frais
- Symptôme : `frais_du_inscription_fk`, un message technique. Le service existait depuis la sous-étape S3 et ses 8 essais réussissaient.
- Cause : écrit avant les frais, les sanctions, les transferts et les examens nationaux ; ses essais n'en avaient pas. En cherchant les autres
  tables, trouvés aussi : une ligne en double avec des notes ou des absences ne pouvait jamais être mise de côté ; les sanctions, dossiers et
  relevés y restaient accrochés ; le compte de la fiche disparue gardait son rattachement ; un ancien élève inscrit comme un nouveau aurait
  dû l'inscription et la réinscription ; une paire dite différente ne revenait jamais, même après une correction.
- Correction : `scolarite/fusion.rs` réécrit, migration `20270131090000`. Parade : règle 172.

### E-240 · 2026-12-30 · Synchronisation · Le cloud refusait la fiche réunie
- Symptôme : l'essai d'une réunion envoyée au cloud donne un refus « Cette fiche est connue d'autres écoles ». La fiche disparue y restait
  vivante, avec son ancien nom.
- Cause : le cloud n'accepte une fiche d'élève que de l'école où il est inscrit (D-055) ; une fiche réunie n'a plus d'inscription. Le défaut
  datait du premier jour de la synchronisation : aucun essai n'envoyait une réunion.
- Correction : elle reste modifiable par l'école qui l'a fait naître, tant qu'aucune autre n'y a inscrit l'élève. Parade : règle 173.

### E-241 · 2026-12-30 · Écran · Quatre défauts vus sur les captures, pas par les essais
- Symptôme : « disparaît avec 1 absence, qui ne compteront plus » ; « Fiche gardée » sans couleur (la classe `succes` n'existe pas pour une
  pastille, c'est `bon`) ; un numéro de téléphone coupé en deux lignes ; « 2026-2027· 2026-0008 » (Svelte retire l'espace qui suit `{#if}`).
- Correction : l'accord dans le moteur, avec le bon mot pour un seul ; le numéro à part ; les morceaux joints par le code. Aucun autre écran
  n'avait l'espace perdu (cherché). Parade : règle 174.

### E-242 · 2026-12-30 · Métier · Le même père saisi « Ba » puis « Bah » devenait deux contacts
- Symptôme : vu sur la capture de deux fiches choisies à la main : le même numéro, deux orthographes ; réunir gardait les deux.
- Correction : au même numéro, deux fois le père ou deux fois la mère est une seule personne. Un oncle au même numéro reste une autre
  personne. Essai ajouté.

### E-243 · 2026-12-30 · Essais · Des protections de la fusion sans essai, dont une depuis le premier jour
- Symptôme : contre-épreuves : « inscrit dans une autre école », les fiches déjà réunies à rediriger, les homonymes à renuméroter, l'examen
  national d'abord, la réduction à garder, le bon tarif, le matricule repris, la dette d'une année finie : les retirer ne faisait échouer
  aucun essai.
- Correction : essais ajoutés (`fiches_en_double.rs`, `doublons_ecran.rs`), contre-épreuves refaites. Parade : règle 168, déjà écrite.

### E-244 · 2026-12-30 · Synchro · Le cloud laissait une école fermer la fiche d'un élève inscrit aussi dans une autre
- Symptôme : trouvé par un essai écrit pour une contre-épreuve : l'enfant est inscrit dans deux écoles, la première ne le sait pas et
  réunit sa fiche à une autre ; le cloud acceptait, et l'élève de la seconde école devenait « réuni » à une fiche qu'elle ne connaît pas.
- Cause : le cloud demandait seulement « l'élève est-il inscrit dans cette école ? » : c'était encore vrai quand tout arrive en un lot.
- Correction : une réunion est refusée au cloud si l'élève est inscrit ailleurs (`inscrit_ailleurs`) ; le reste passe. Essai dans les deux
  ordres d'arrivée. Parade : règle 175.

### E-245 · 2026-12-30 · Outils · Deux avertissements clippy trouvés seulement par la vérification complète
- Symptôme : `manual_contains` (`domaine/src/doublons.rs`), puis `type_complexity` (`vues/doublons.rs`), que le premier cachait : la
  vérification complète est arrêtée et relancée.
- Cause : clippy pas lancé avant. Un paquet qui échoue empêche de voir les suivants.
- Correction : `contains`, et une structure nommée. Parade : `cargo clippy --keep-going --all-targets` avant la vérification complète.

### E-246 · 2026-12-30 · Essais · Le parcours court passait, le parcours complet s'arrêtait
- Symptôme : `getByRole("button", { name: "Élèves" })` trouve deux boutons : dans le parcours complet, le menu « Élèves » est déjà déplié
  et montre « Liste des élèves ». Dans le parcours court, il est replié.
- Correction : `exact: true`. L'application n'était pas en cause. Parade : un nom court du menu se cherche toujours exactement.

### E-247 · 2026-12-30 · Essais · Des élèves arrangés pour un écran bloquaient la clôture de l'année, plus loin
- Symptôme : le parcours complet s'arrête à « Clôturer 2026-2027 » : « 4 élèves n'ont pas de décision de fin d'année. »
- Cause : l'étape « Fiches en double » ajoute des élèves après « Fin d'année ». L'application avait raison.
- Correction : une décision pour chacun avant la suite (`les_decisions_qui_manquent`). Parade : règle 176.

### E-248 · 2026-12-30 · Essais · Une photo sombre sans croix ni boutons, pour la deuxième fois
- Symptôme : 1 fenêtre sur 61 (`31-incident-signaler`) ; complète en clair. Déjà vu une fois sur « Départs » (B49), non reproduit en 91 essais.
- Cause probable, non prouvée : la photo part avant que la page soit redessinée après le changement de thème fait par l'essai. Dans
  l'application, le thème ne se change pas quand une fenêtre est ouverte.
- Correction : l'essai attend deux images dessinées avant de photographier. À surveiller encore sur un vrai poste.

### E-249 · 2026-12-31 · Synchro · Un nouveau code donné à une famille n'arrivait pas au cloud
- Symptôme : trouvé en relisant avant de coder B52. Le cloud aurait refusé le nouveau code d'un compte de secours : un parent n'a pas
  d'affectation, et c'est elle qui disait « ce compte est de cette école ».
- Second défaut, même cause : quand la copie de l'école passait (compte du personnel), elle portait encore l'ancien code et remplaçait le
  mot de passe choisi en ligne. La référence l'avait prévu (T19) ; la règle n'avait pas été reprise.
- Correction : `ouvert_par`, `compte_recu` (`reception.rs`), table `code_activation_perime`. Essais avec un vrai cloud, une vieille copie
  renvoyée, trois noms corrigés de suite, deux codes de suite, une école voisine. Parade : règle 177.

### E-250 · 2026-12-31 · Synchro · L'école d'accueil d'un transfert retirait le compte de l'élève au cloud
- Symptôme : vu en relisant : l'accueil ne connaît pas ce compte ; dès qu'elle modifiait la fiche, sa copie vide l'effaçait.
- Correction : `avec_son_compte` : seule une école qui l'avait rattaché le détache. Essai dans `transferts.rs`. Parade : règle 177.

### E-251 · 2026-12-31 · Essais · Des contre-épreuves lancées ensemble se gênaient
- Symptôme : des échecs « mod.rs:227 » qui ne venaient d'aucune protection retirée.
- Cause : `sqlx::test` donne une base par nom de test : le même test lancé deux fois au même moment se dispute la même base.
- Correction : les mutants d'un même test à la suite, des tests différents ensemble.

### E-252 · 2026-12-31 · Bureau · « Comptes des parents » s'ouvrait vide
- Symptôme : page blanche au premier essai dans le navigateur ; le vérificateur de types ne disait rien.
- Cause : `FicheCompte` écrit de mémoire dans `types.ts` (`{ tuteur }`) ; le moteur rend `{ cible, id }`.
- Correction : le type suit la réponse. Le parcours affiche maintenant les erreurs de la page quand il échoue, et les données arrangées
  qui échouent disent pourquoi (`arranger`). Parade : règle 179.

### E-253 · 2026-12-31 · Bureau · Les cartes de filtre se touchaient à 1 024 pixels
- Symptôme : vu en regardant les captures de la petite fenêtre : la carte « En attente » collée à « À recommencer », la dernière un peu
  dehors. Le parcours était pourtant réussi.
- Cause : la petite phrase d'une carte n'allait jamais à la ligne et poussait la carte hors de sa place. L'essai ne regardait que la page et
  les boîtes qui coupent leur contenu.
- Correction : l'essai mesure chaque carte dans sa place, sur tous les écrans (il échoue bien quand on retire la correction). Il a trouvé le
  même défaut dans « Postes et téléphones » et « Départs et exeats ». La phrase va maintenant à la ligne, partout ; et cinq cartes passent à
  trois par ligne sous 1 150 pixels dans « Comptes des parents ». Parade : règle 180.

### E-254 · 2026-12-31 · Emploi du temps · Un conflit citait les deux classes dans un ordre changeant
- Symptôme : le parcours complet, réussi plusieurs fois, a échoué sur « attendu(e) en CM2 B et en CM2 A » au lieu de « CM2 A et en CM2 B ».
- Cause : l'ordre des deux séances suivait leur identifiant ; quand une semaine est reprise, les identifiants naissent au même instant et
  leur ordre est au hasard.
- Correction : les classes sont citées par ordre de nom (enseignant et salle), avec un essai où CM2 B est placée d'abord.
  Parade : règle 181.

### E-255 · 2026-12-31 · Portail · Le code d'activation d'une famille se devinait sans limite
- Symptôme : trouvé en relisant avant d'écrire le portail. Les 5 essais en 15 minutes protégeaient le mot de passe, pas « J'ai un code ».
- Correction : `activer_et_ouvrir` passe par la même garde ; changer les majuscules du nom ne redonne pas d'essais. Essai par HTTP.
  Parade : règle 182.

### E-256 · 2026-12-31 · Portail · Le navigateur d'un poste partagé pouvait garder les réponses du cloud
- Symptôme : trouvé en relisant : rien n'interdisait au navigateur d'écrire sur son disque les notes et les frais d'une famille.
- Correction : `Cache-Control: no-store` sur toutes les réponses de `/portail/…`, refus compris. Parade : règle 184.

### E-257 · 2026-12-31 · Portail · « L'année n'a pas commencé », en novembre
- Symptôme : l'essai de l'accueil montrait une carte vide : l'école d'essai fait l'appel et note sans avoir démarré son année.
- Cause : l'accueil ne regardait que le statut de l'année. Une vraie école peut oublier ce bouton.
- Correction : `court` : les dates de l'année décident aussi. Parade : règle 183.

### E-258 · 2026-12-31 · Portail · « Un code est parti par SMS », alors que rien ne partait
- Symptôme : trouvé en relisant le portail fini : sans fournisseur (D-040), le cloud écrivait l'envoi dans son journal et l'écran promettait
  un SMS. Un parent aurait attendu un code qui n'arrive jamais.
- Correction : `GET /portail/ouverture` ; le cloud refuse ces demandes tant qu'il n'envoie rien, et le portail envoie vers le secrétariat.
  Parade : règle 185.

### E-259 · 2026-12-31 · Essais · Disque plein au milieu d'une contre-épreuve
- Symptôme : « No space left on device » en compilant deux lots de protections retirées ; les sources ont bien été remises en place.
- Cause : 42 Go de vieilles compilations dans `target/`, et 168 bases « annexe » (le cloud ou la seconde école d'un essai) : `sqlx::test` ne les
  connaît pas, un essai qui échoue ou qui oublie `fermer()` les laisse.
- Correction : compilations incrémentales, vieux binaires et bases « annexe » retirés ; les deux lots relancés. Parade : règle 186.

### E-260 · 2026-12-31 · Portail · Un refus restait affiché après la correction
- Symptôme : vu en regardant une capture : « 8 caractères au moins » sous un mot de passe de douze.
- Correction : le refus s'efface dès qu'on écrit (`Entree.svelte`, donc sur tous les écrans d'entrée) ; le parcours le vérifie.
  Parade : règle 187.

### E-261 · 2026-12-31 · Exploitation · Le disque se remplissait à chaque reprise de session
- Symptôme : disque plein une troisième fois, sorties des commandes perdues, juste après un nettoyage de 34 Go (suite de E-259).
- Cause : pas les essais, mais le démarrage. `.claude/hooks/session-start.sh` compile tous les tests avec les réglages par défaut : 35 Go de
  binaires avec leur débogage et 9 Go de cache incrémental. L'échec arrêtait aussi le script avant le démarrage de PostgreSQL.
- Correction : `[profile.dev]` sans débogage ni incrémental (3 Go, 2 min 51 s pour tout le workspace) ; la base démarre d'abord ; une compilation
  ratée se dit sans arrêter le reste. Parade : règle 188.

### E-262 · 2026-12-31 · Métier · Le portail envoyait aux familles plus que le papier
- Symptôme : vu en relisant les lectures avant d'écrire les pages. Les bulletins du portail portaient le rang même caché par l'école, l'appréciation
  proposée à la direction, les absences et les jours d'exclusion que le bulletin n'imprime pas ; l'emploi du temps, le motif d'un changement
  (« Mme X est malade »). Aucun écran ne les montrait encore ; ils partaient sur le réseau.
- Cause : les lectures du portail rendent les types du bureau tels quels.
- Correction : `portail/lecture.rs` efface ces champs ; la page du bulletin passe par la feuille imprimée (`feuille_de_famille`). Le message d'un
  bulletin retenu parlait aux familles comme au bureau : réécrit, et il ne paraît plus quand aucun bulletin n'est fait. Essai :
  `les_bulletins`, `la_semaine_de_la_classe`. Parade : règle 189.

### E-263 · 2026-12-31 · Interface · Ce qu'on voit seulement sur la capture
- Symptôme : toutes les assertions passaient, et les captures montraient « 150 000 GN/F » coupé dans une case, une longue pastille qui écrasait
  le texte, « Examen blanc — Mathématiques » sous « Mathématiques », « Pas encore de bulletin » pour une année finie, un bandeau rouge au-dessus
  d'une page déjà lue.
- Cause : l'essai cherche des mots ; il ne sait pas s'ils sont bien placés, ni s'ils sont justes pour une année passée.
- Correction : cases d'une ligne quand un montant n'y tient pas, états en un mot, textes propres à une année finie, bandeau calme. Essais :
  `les_notes_d_une_periode`, `le_dossier_et_les_autres_annees`. Parade : regarder chaque capture (déjà dans `/design-ecran`).

### E-264 · 2026-12-31 · Test · Une tranche payée pouvait rester dans « À payer » sans qu'aucun essai ne le voie
- Symptôme : contre-épreuve. Le filtre retiré, tous les essais passaient : aucun n'avait de tranche réglée en entier.
- Correction : `les_frais_et_les_recus` paie octobre jusqu'au bout. La relecture a aussi trouvé « Admis » pour une fille reçue à l'examen
  national (« Admise »), que l'essai acceptait parce qu'il ne lisait que le début du mot.

### E-265 · 2026-12-31 · Test · L'essai du poste partagé regardait trop tôt
- Symptôme : contre-épreuve. La mémoire de la famille d'avant n'étant plus effacée à la sortie, le parcours réussissait quand même.
- Cause : l'essai attendait « Un instant… » pour lire l'accueil ; le bouton de la connexion affiche les mêmes mots un peu avant. Le portail, lui,
  effaçait bien.
- Correction : attendre la demande de l'accueil et le bouton « Sortir » avant de lire. Parade : règle 190.

### E-266 · 2026-12-31 · Métier · Deux explications pouvaient attendre pour la même journée
- Symptôme : vu en préparant le formulaire. Une absence le matin et une l'après-midi se justifiaient par deux demandes ouvertes, ou le père et la mère
  chacun la sienne ; l'école aurait répondu deux fois, peut-être autrement.
- Cause : `envoyer_demande` cherchait une demande ouverte sur la **même ligne** d'absence, alors que D58 justifie la journée.
- Correction : la recherche porte sur la journée de l'élève, sous un verrou par élève. Essais : `une_absence_expliquee`, `demandes_parents.rs`.

### E-267 · 2026-12-31 · Métier · Une année finie attendait encore une explication
- Symptôme : vu en relisant. Pour une année close, une absence jamais justifiée disait « À expliquer », et une explication restée sans réponse
  « En attente », sans que personne puisse encore rien faire.
- Correction : « Non justifiée », sans couleur d'alerte ; la ligne mène encore à ce qu'on avait écrit. Essai : `mes_demandes`. Parade : règle 191.

### E-268 · 2026-12-31 · Interface · La raison du refus partait avec le formulaire
- Symptôme : vu en relisant l'écran. Le réseau coupe après l'arrivée d'un recours, la personne récrit son texte et renvoie : la page disait seulement
  « Cette sanction ne se conteste plus », sans dire que sa demande était partie.
- Cause : le message du refus était dessiné dans le formulaire, que la relecture venait d'enlever.
- Correction : `Ecrire.svelte` garde la raison au-dessus. Essai : le parcours, capture `43-deja-partie`. Parade : règle 192.

### E-269 · 2026-12-31 · Interface · Le même mot dit deux ou trois fois
- Symptôme : vu sur les captures. « C'est envoyé. » au-dessus de « Envoyée. L'école la recevra… », « Écrire à l'école » deux fois sur la même carte,
  « Votre demande est retirée. Vous l'avez retirée », un point « · » seul en bout de ligne.
- Cause : chaque phrase était juste seule ; personne ne les avait lues ensemble.
- Correction : un seul bandeau, une phrase courte puis la suite ; qui sur une ligne, quand sur la suivante.

### E-270 · 2026-12-31 · Test · Quatre protections qu'aucun essai ne voyait
- Symptôme : contre-épreuves. Retirées, tous les essais passaient : une explication refusée qui redevient « à expliquer », « Voir les plus anciens »
  quand il n'y a rien de plus, un retard proposé à l'explication, « l'école a votre nouveau numéro » alors qu'il a encore changé.
- Correction : essais complétés dans `portail_courrier.rs` ; toutes les protections sont vues.

### E-271 · 2026-12-31 · Outil · Trois scripts avaient perdu leur droit d'exécution
- Symptôme : la première construction du dossier Windows sur GitHub s'arrête, « Permission denied » ; ici, `installer.sh` refusait aussi de se lancer.
- Cause : l'outil de correction écrivait un nouveau fichier puis le mettait à la place de l'ancien ; le nouveau n'avait pas les droits de l'ancien.
- Correction : écrire dans le fichier lui-même, fins de ligne gardées ; `scripts/test.sh` le contrôle. Parade : règle 193.

### E-272 · 2026-12-31 · Interface · « Déjà installé », et plus rien à faire
- Symptôme : vu sur une capture. Deux fenêtres créent l'école en même temps : la seconde restait sur son formulaire, avec un refus et un bouton qui ne
  pouvait plus servir. Même impasse si la réponse du serveur se perd en route.
- Correction : ce refus mène à la connexion, sa phrase en haut. Essai : `premiere.mjs`, deux fenêtres.

### E-273 · 2026-12-31 · Test · L'essai réel lisait mal « Clé de l'école »
- Symptôme : sur le vrai Windows, « The system cannot find the path specified » avant même de commencer.
- Cause : PowerShell 5.1 lit un script sans marque d'encodage comme du texte d'Europe de l'Ouest ; les commandes écrites dans le fichier de GitHub n'en
  ont pas. Les scripts du dossier Pigment, eux, la portent déjà.
- Correction : le chemin passe par une variable d'environnement.

### E-274 · 2026-12-31 · Exploitation · Sous un vrai Windows, l'installation s'arrêtait sans rien dire
- Symptôme : PostgreSQL installé en une minute, puis plus rien, sans fin. `psql` attendait un mot de passe que personne ne voyait.
- Cause : `psql <adresse> -v … -c …`. Sous Linux, les options se lisent où qu'elles soient ; sous Windows, PostgreSQL 16 s'arrête au premier mot qui n'en
  est pas une. Il prenait « -v » pour le nom de la personne. La restauration avait le même défaut. L'essai local tournait sous Linux : il ne voyait rien.
- Correction : options d'abord, et `-w` partout. Un mot de passe faux se dit. Essai : `essai-windows.sh` avec `POSIXLY_CORRECT`, qui échoue sans la
  correction, puis le vrai Windows de GitHub. Parade : règles 194 et 195.

### E-275 · 2026-12-31 · Exploitation · Le serveur construit depuis Linux ne démarrait pas sur un vrai Windows
- Symptôme : le serveur s'arrêtait avant d'écrire la première ligne de son journal, et le lanceur le relançait sans fin. Code `0xC0000005` (violation
  d'accès), lu seulement après avoir appris au lanceur à garder la raison d'un arrêt.
- Cause : non établie. Le programme était construit depuis Linux (`x86_64-pc-windows-gnu`, outils d'Ubuntu, Rust 1.101). Construit ici de la même
  façon (Rust 1.97), il marche sous Wine ; un petit programme d'essai marche avec les deux. D-053 l'avait construit et vérifié ses dépendances, mais
  jamais lancé sur un vrai Windows.
- Correction : il se construit sous Windows, avec les outils de Microsoft, comme l'application, et la construction vérifie qu'il démarre.
  Les migrations gardent leurs fins de ligne (`.gitattributes`) : autrement, une école mise à jour aurait refusé de démarrer.
  Parade : règles 196 et 197.

### E-276 · 2026-12-31 · Sécurité · Le mot de passe de PostgreSQL restait lisible dans un journal
- Symptôme : vu en lisant le journal d'un essai : winget y écrit la commande entière, donc le mot de passe tiré au hasard.
- Cause : il ne se donne à l'installateur de PostgreSQL que sur sa ligne de commande.
- Correction : aussitôt PostgreSQL installé, tout journal qui le contient est supprimé. Les fichiers de mots de passe se ferment avant d'être remplis, et
  une configuration s'écrit d'un coup. Essai : `essai-reel.ps1` cherche le mot de passe dans tous les journaux.

### E-277 · 2026-12-31 · Test · Dans la vraie application, un bouton jugé trop pâle
- Symptôme : sous Windows, « Continuer » et « Créer l'école » illisibles, une fois sur la capture prise juste après la saisie. Dans le navigateur, rien.
- Cause : le bouton passe d'éteint à allumé en 0,15 s ; l'essai mesurait au milieu. Le navigateur s'ouvrait sans animation, la vraie application avec.
  Refait ici en remettant l'animation : même échec.
- Correction : `emulateMedia` après l'ouverture de la page, le même réglage pour les deux.

### E-278 · 2026-12-31 · Test · Un essai échoué laissait son serveur allumé
- Symptôme : l'essai suivant ouvrait « Créer votre école » sans aucun cycle à cocher.
- Cause : `tail -20` refuse plusieurs fichiers ; en échec, le ménage s'arrêtait là et le serveur restait. Le suivant ne pouvait plus prendre son port :
  l'ancien répondait à sa place, sur une base encore vide.
- Correction : `tail -n 20 … || true` avant le ménage ; l'essai refuse de commencer si son port est pris.

### E-279 · 2027-01-01 · Sécurité · « Mot de passe oublié » disait qui a un compte
- Symptôme : trouvé en relisant D79 avant d'ouvrir le cloud à Internet, sans qu'un essai échoue. À la sixième demande dans l'heure, un compte vrai
  répondait « trop de codes » ; un numéro inconnu répondait toujours pareil.
- Cause : les codes étaient comptés au moment de les envoyer, donc seulement pour un compte qui existe.
- Correction : chaque demande est comptée avant de chercher le compte ; un contact qui a déjà eu ses codes ne reçoit rien, sans que la réponse le dise.
  Essai : `demander_un_code_ne_dit_pas_si_le_compte_existe`.
  Parade : règle 198.

### E-280 · 2027-01-01 · Test · L'essai en https passait par le mandataire de la machine
- Symptôme : `curl` attendait sans fin, puis le navigateur perdait la connexion, alors que le relais répondait.
- Cause : sur cette machine, tout nom qui n'est pas local passe par un mandataire. Une adresse en chiffres y échappait ; un nom inventé, non.
- Correction : l'essai s'appelle `familles.localhost`, qui mène partout à la machine elle-même ; `curl` reçoit `--noproxy` et un délai.

### E-281 · 2027-01-01 · Concurrence · Deux demandes croisées s'attendaient sans fin
- Symptôme : trouvé en relisant le verrou des demandes de code. Un nom de connexion écrit comme l'adresse d'un autre, et l'inverse en même temps :
  PostgreSQL coupait l'une des deux (erreur 500).
- Cause : le compte et le réseau se verrouillaient sous leur seul texte. L'ordre « compte, puis réseau » ne protège plus si les textes se croisent.
- Correction : la clé porte sa sorte. Essai : `des_demandes_croisees_ne_se_bloquent_pas`, qui échoue sans elle.
  Parade : règle 199.

### E-282 · 2027-01-01 · Test · L'essai des demandes simultanées passait aussi sans verrou
- Symptôme : contre-épreuve sans effet : le verrou retiré, l'essai restait bon.
- Cause : dix demandes partant d'une table vide, peu nombreuses, qui se suivaient en fait.
- Correction : douze demandes sur quatre réseaux, à cinq places de la limite (`douze_demandes_en_meme_temps`). Sans verrou, huit passent au lieu de cinq.
  Parade : règle 200.

### E-283 · 2027-01-01 · Exploitation · Le programme de l'école d'essai cherché au mauvais endroit
- Symptôme : sur la machine neuve, tout se met en ligne, puis « No such file or directory ».
- Cause : le nom du dossier où Cargo range un programme d'essai était deviné ; il n'est pas le même là-bas (Cargo 1.101 ; 1.97 ici).
- Correction : Cargo dit lui-même le chemin (`--message-format=json`).

### E-284 · 2027-01-01 · Test · Le moteur de l'iPhone refusait le style de l'outil de photo
- Symptôme : tout le parcours réussit, puis l'essai échoue sur « Refused to apply a stylesheet ».
- Cause : pour une photo, Playwright ajoute son propre style à la page ; la règle de sécurité du portail le refuse, et WebKit le dit. Chrome se tait.
- Correction : ce message-là n'est ignoré que pendant une photo, et dans ce moteur seulement ; ailleurs il fait toujours échouer l'essai.

### E-285 · 2027-01-01 · Exploitation · Le relais HTTPS ne revenait pas après une panne
- Symptôme : sur la machine neuve, Caddy arrêté brutalement : trente secondes plus tard, le portail était toujours fermé. Le cloud, lui, revenait.
- Cause : le service du paquet d'Ubuntu n'a pas de `Restart=`. Nous l'avions supposé.
- Correction : `installer.sh` ajoute ce réglage à côté du sien (`caddy.service.d/pigment.conf`), sans toucher au fichier du paquet.
  Parade : règle 201.

### E-286 · 2027-01-01 · Test · Toucher par l'outil n'est pas toucher le téléphone
- Symptôme : sur l'Android simulé, la case « Rester connecté » restait vide, le clavier ne s'ouvrait pas, puis il cachait le champ.
- Cause : l'outil envoyait le toucher au navigateur, sans passer par le téléphone, et l'essai regardait sans attendre : Chrome remonte la page un peu plus
  d'une seconde après le clavier.
- Correction : l'essai touche et écrit par Android (`input tap`, `input text`), et attend ce qu'il doit voir. Une étape qui échoue n'arrête plus les
  suivantes : un seul passage dit tout.

### E-287 · 2027-01-01 · Exploitation · Construire le cloud étouffait une petite machine
- Symptôme : mesuré avant de conseiller une machine à louer, sans qu'un essai échoue : 6,3 Go de mémoire, sur une machine qui en aurait 4.
- Cause : Cargo lance une tâche par processeur, et deux de nos parties demandent chacune jusqu'à 3,5 Go. La mémoire d'appoint, elle, n'était pas reprise
  après un redémarrage.
- Correction : autant de tâches que la mémoire en permet (une seule sur 4 Go) ; l'appoint est repris à chaque mise à jour.

### E-288 · 2027-01-01 · Test · Sous Windows, « 0 espaces, 0 écrans », parfois
- Symptôme : l'essai de la première installation échoue sous Windows, alors que le menu est bien à l'écran ; les passages d'avant avaient réussi.
- Cause : l'essai comptait les entrées du menu juste après la connexion. Compter n'attend pas : sur une machine lente, rien n'était encore affiché.
- Correction : attendre la première entrée avant de compter.
  Parade : règle 202.

### E-289 · 2027-01-01 · Exploitation · Une écriture d'`awk` acceptée ici, refusée là-bas
- Symptôme : sur la machine neuve, « syntax error » avant la construction.
- Cause : `print t > n` : l'`awk` d'ici (mawk) y lit une comparaison, celui de là-bas (gawk) un fichier où écrire.
- Correction : le calcul se fait dans le shell.

### E-290 · 2027-01-01 · Exploitation · L'installation du cloud est restée bloquée une fois
- Symptôme : sur une machine neuve, après cinq passages réussis, plus rien après la pose du relais HTTPS : treize minutes, jusqu'à l'arrêt à la main.
- Cause : pas prouvée. Cent quatre-vingt-cinq rechargements refaits ici ne l'ont pas reproduite. Une seule chose pouvait attendre aussi longtemps à cet
  endroit : `curl`, sans délai, sur une connexion ouverte pendant que Caddy passait de l'ancien réglage au nouveau.
- Correction : Caddy est relancé au lieu d'être rechargé ; chaque question a un délai et se repose. L'essai refait l'installation dix fois de suite sur la
  machine neuve et montre ce qui tourne si l'une se bloque.
  Parade : règle 203.

### E-291 · 2027-01-01 · Métier · Le remplaçant du jour faisait l'appel sans voir la classe
- Symptôme : `faire_l_appel` l'acceptait ce jour-là (D-050, point 5), mais `appel_du_jour`, `feuille_d_appel` et `classes_a_appeler` lui refusaient la
  classe. Aucun écran ne l'y menait.
- Cause : la règle écrite dans le service, oubliée dans ses lectures (règle 137, déjà tirée une fois).
- Correction : la même question (`remplace_ce_jour`) dans les lectures ; un essai fait l'appel et le relit avec le compte du remplaçant.

### E-292 · 2027-01-01 · Métier · En mode journée, le bureau proposait « Retard », que le moteur refuse
- Symptôme : enregistrer un retard était refusé ; après les deux appels du jour, un élève paraissait deux fois ou dans le mauvais état ; un seul onglet pour
  deux appels.
- Cause : l'écran avait sa propre liste d'états et de moments, pensée pour la demi-journée (D59 oubliée).
- Correction : `choix`, `moments`, `detail` et `a_renvoyer` viennent du moteur. Parade : règle 204.

### E-293 · 2027-01-01 · Métier · Un téléphone en avance pouvait dater un appel de demain
- Symptôme : l'écart d'horloge était dit, mais l'appel s'enregistrait au jour du téléphone, même à venir (contraire à D-028, point 4).
- Correction : `DATE_FUTURE`, avec la marche à suivre. Parade : règle 205.

### E-294 · 2027-01-01 · Téléphone · « A Telephone was used after being disposed », sur la machine de GitHub seulement
- Cause : l'application fermée pendant un échange avec l'école ; à la fin de l'échange, elle prévenait un écran qui n'existait plus. Ici, l'échange
  finissait toujours avant.
- Correction : l'échange se termine et se range, sans prévenir personne ; un essai ferme l'application exprès à ce moment-là. Parade : règle 206.

### E-295 · 2027-01-01 · Téléphone · À midi, l'appel du matin oublié disparaissait de la liste
- Symptôme : l'essai avec le vrai serveur, réussi à 11 h 59, échoue à 12 h 04 : la liste du jour ne parlait plus que de l'après-midi.
- Cause : un seul état par classe, celui du moment présent.
- Correction : un état par moment déjà commencé. Parade : règle 207.

### E-296 · 2027-01-01 · Méthode · Une protection retirée est restée retirée
- Symptôme : le script qui retire une protection, lance l'essai et la remet a été arrêté par son délai, entre les deux. Vu aussitôt dans `git diff`.
- Parade : règle 208 ; ces scripts se lancent sans délai, en arrière-plan.

### E-297 · 2027-01-01 · Téléphone · La feuille d'hier, restée ouverte, aurait noté aujourd'hui
- Symptôme : trouvé en relisant, avant tout usage. Une feuille ouverte le soir, le téléphone posé, l'application réveillée le lendemain : « Enregistrer »
  datait l'appel d'aujourd'hui avec les absents d'hier, puisque l'appel se date de l'heure où il se fait (D174).
- Correction : la feuille connaît son jour ; passé minuit, elle se ferme et le dit, au réveil comme à l'enregistrement. Parade : règle 209.

### E-298 · 2027-01-01 · Téléphone · À l'école sans Internet, les données mobiles auraient caché le serveur
- Symptôme : trouvé en relisant, avant tout usage. Quand un Wi-Fi n'a pas Internet, Android garde le Wi-Fi mais envoie les demandes par les données
  mobiles : « Le serveur de l'école ne répond pas », devant le serveur, chez tout enseignant dont les données mobiles sont allumées.
- Pourquoi aucun essai ne le voyait : le téléphone simulé a Internet par son Wi-Fi.
- Correction : l'application se lie au Wi-Fi (`bindProcessToNetwork`), et passe à l'école dès qu'Android en trouve un. L'essai simulé reproduit
  l'école hors ligne, et le serveur n'y répond que par le Wi-Fi. Parade : règle 210.

### E-299 · 2027-01-01 · Téléphone · Une batterie vide à la première ouverture pouvait fermer le coffre pour toujours
- Symptôme : trouvé en relisant. La clé des fichiers prenait son nom avant d'être sur le disque ; lue vide ensuite, le coffre répondait « panne »
  à chaque ouverture, et l'application n'allait jamais plus loin que « Réessayer ».
- Correction : la clé est forcée sur le disque d'abord ; un fichier trop court est perdu, pas en panne : on relie le téléphone. Parade : règle 211.

### E-300 · 2027-01-01 · Essai du portail · Chrome s'arrête seul dans le téléphone simulé
- Symptôme : sur GitHub, une fois, sans changement du portail : « Target page, context or browser has been closed », juste après que la page a bien
  paru ; l'écran montre l'accueil du téléphone. Les étapes avant et après réussissent.
- Cause : pas connue. Le programme Chrome du téléphone simulé s'est arrêté ; l'outil d'essai ne l'a pas fermé (lu dans son code).
- Correction : l'essai écrit maintenant ce que le téléphone dit de cet arrêt, et recommence une fois les étapes qui rouvrent Chrome elles-mêmes. Tout
  autre échec reste un échec.

### E-301 · 2027-01-01 · Essai de l'application · L'installation dans le téléphone simulé ne finissait plus
- Symptôme : sur GitHub, trois fois sur six, `adb install` ou le démarrage ne rendait jamais la main ; `flutter test` attendait sans fin.
- Recherche : l'application n'était pas encore installée la première fois, donc pas en cause ; six téléphones simulés à la fois, préparés de trois façons,
  l'application construite d'avance : six réussites.
- Cause probable : l'application se construisait pendant que le téléphone simulé tournait, sur une machine de 16 Go.
- Correction : tout se construit avant ; l'essai a une fin certaine et donne le journal du téléphone.

### E-302 · 2027-01-01 · Téléphone · La mise à jour aurait dit « refusée » alors qu'Android la proposait
- Symptôme : trouvé en relisant, avant tout essai. Le canal d'Android rendait le résultat d'une fonction Kotlin sans résultat (`Unit`), que Flutter ne sait pas
  transmettre : une erreur, donc un message de refus, derrière la question d'Android.
- Correction : `null` rendu explicitement. Parade : règle 213.

### E-303 · 2027-01-01 · Téléphone · Un téléchargement coupé accusait le manque de place
- Symptôme : l'essai « coupé, il reprend » recevait « Vérifier qu'il lui reste de la place ».
- Cause : `IOSink.addStream` garde le fichier quand le flux tombe ; le fermer levait une autre erreur, qui cachait la coupure.
- Correction : écriture morceau par morceau. Parade : règle 214.

### E-304 · 2027-01-01 · Téléphone · Le fichier se disait fait pour un processeur où il ne s'ouvre pas
- Symptôme : vu en lisant le fichier construit. Le lecteur d'image apportait ses morceaux pour les processeurs d'ordinateur (x86), sans l'application : un
  appareil de ce genre l'aurait installée sans pouvoir l'ouvrir. Et rien n'était comprimé : 50 Mo à prendre sur le Wi-Fi.
- Correction : les seuls processeurs pour qui l'on construit ; fichiers comprimés : 22 Mo. Parade : règle 215.

### E-305 · 2027-01-01 · Installation · Un port pris un instant arrêtait la mise en ligne du cloud
- Symptôme : sur GitHub, une fois : Caddy ne démarre pas, « address already in use » sur le port 443, et l'installation s'arrête sans phrase. Une seconde après, le
  port était libre.
- Cause : ce qui tenait le port n'est pas connu. Le défaut, lui, est à nous : systemd relance Caddy toutes les deux secondes, mais le script sortait au
  premier échec.
- Correction : on attend qu'il réponde ; s'il ne démarre toujours pas, le script dit quel programme tient les ports. L'essai prend le port exprès. Parade :
  règle 216.

### E-306 · 2027-01-01 · Installation · Sous un vrai Windows, l'application des téléphones n'était pas posée
- Symptôme : essai sur un vrai Windows : installation réussie, mais le serveur ne donnait pas l'application. L'essai de Windows fait sous Linux réussissait.
- Cause : `$PSScriptRoot` écrit comme valeur par défaut d'un paramètre ; Windows PowerShell 5.1 ne le connaît pas encore à ce moment. Aucun message : pas de
  fichier trouvé, donc rien à poser.
- Correction : lu dans le corps du script, comme le programme à côté. Parade : règle 217.

### E-307 · 2027-01-01 · Essais · Le deuxième essai trouvait le téléphone simulé sans données mobiles
- Symptôme : sur Android 14, l'installation depuis l'école réussit, puis le parcours ordinaire s'arrête : « pas de données mobiles ».
- Cause : le premier essai rebranche les données mobiles pendant que la vérification d'Internet est détournée ; Android les garde notées « sans Internet » et ne
  revérifie que bien plus tard. Défaut de l'essai, pas de l'application.
- Correction : rebranchées une fois la vérification rétablie, si elles ne servent pas après 20 secondes. Parade : règle 218.

### E-308 · 2027-01-01 · Essais · Le clavier recouvrait le bouton entre le voir et le toucher
- Symptôme : sur les deux Android le même jour, à deux endroits du parcours : « Bad state: No element », alors qu'il passait une heure plus tôt.
- Cause : l'essai voyait le bouton, laissait passer quelques images, puis touchait ; le clavier, qui s'ouvrait ou se fermait, pouvait l'avoir recouvert. Défaut de
  l'essai : une personne, elle, attend que le clavier ait fini.
- Correction : vérifier et toucher au même instant. Reproduit avec un bouton recouvert toutes les 45 ms : l'ancien tombe au premier passage, le nouveau touche 40
  fois sur 40, cinq fois de suite. Parade : règle 219.

### E-309 · 2027-01-02 · Téléphone · « J'ai vu, retirer » oubliait une note que la direction devait choisir
- Symptôme : trouvé par une contre-épreuve que rien n'arrêtait. Un même envoi peut avoir une note refusée et une autre en conflit ; ranger la première effaçait
  tout l'envoi, et le téléphone ne demandait plus ce que la direction avait choisi. L'école, elle, n'y perdait rien.
- Correction : tant que la direction n'a pas choisi, seule la raison lue s'efface. Des notes refusées ne s'oublient plus d'un seul doigt non plus : une question
  d'abord. Parade : règle 220.

### E-310 · 2027-01-02 · Téléphone · Chaque chiffre tapé redessinait toute la classe
- Symptôme : vu en essayant une classe de soixante : chaque frappe refaisait les soixante lignes. Sur un petit téléphone, les chiffres auraient traîné.
- Correction : une ligne qui n'a pas changé se reprend telle quelle ; un essai tape soixante notes et le vérifie à chaque chiffre. Parade : règle 221.

### E-311 · 2027-01-02 · Synchronisation · La même note effacée au bureau et au téléphone faisait un conflit
- Symptôme : trouvé en relisant. La règle « la même note des deux côtés n'est pas un conflit » ne reconnaissait pas une note effacée des deux côtés : la
  direction aurait eu à choisir entre rien et rien.
- Correction : une note absente se lit « non saisie ». Parade : règle 222.

### E-312 · 2027-01-02 · Téléphone · « Notes enregistrées » cachait le bouton « Enregistrer » de la feuille suivante
- Symptôme : vu sur les images : le message reste quatre secondes en bas, sur le bouton de la page qu'on vient d'ouvrir. La feuille d'appel avait le même défaut.
- Correction : chaque feuille retire le message précédent en s'ouvrant ; « une note est à corriger » s'écrit dans la barre, pas par-dessus. Parade : règle 223.

### E-313 · 2027-01-02 · Essais · `adb install` figé deux minutes sur l'Android 7 simulé
- Symptôme : l'essai sur GitHub s'arrête à la pose de l'application, avant tout écran. La veille, la même commande prenait deux secondes.
- Cause : l'outil `adb` ne répond plus ; pourquoi, on ne le sait pas. Ni l'application ni le serveur n'avaient encore servi.
- Correction : copie puis installation, et une seconde fois seulement si l'outil se fige ; un refus d'Android arrête toujours l'essai. Parade : règle 224.
- Revu le même jour : figé de nouveau, dans la commande de Flutter cette fois, alors que tout était construit d'avance (la cause probable d'E-301 n'explique donc
  pas tout). Même règle : une seconde fois si Flutter dit que `adb` a été arrêté pendant la pose ; un essai raté, ou une application qui ne démarre pas, reste un
  échec. Essayé avec de faux outils, dans les cinq cas. Piège évité : dans `a || { b; c; }`, bash ne s'arrête pas quand `b` échoue, même avec `set -e`.

### E-314 · 2027-01-02 · Essais · Une phrase changée dans l'application, et l'essai d'installation l'attendait encore
- Symptôme : sur Android 14, « Un appel attend le réseau » n'est jamais venu : avec les notes, l'accueil dit « Un envoi attend le réseau » (D-121).
- Cause : cet essai ne tourne que sur GitHub ; les autres avaient été mis à jour, pas lui.
- Correction : phrase corrigée ; un essai rapide vérifie que tout ce qu'il attend existe dans l'application. Le parcours ordinaire tourne aussi quand
  l'installation échoue : un passage dit tout. Parade : règle 225.

### E-315 · 2027-01-02 · Téléphone · La direction avait choisi, et la feuille montrait un instant l'autre note
- Symptôme : sur les deux Android simulés, « la direction choisit » a disparu et la case dit encore 17, alors que 16 a été choisi. Jamais vu ici, où l'écran va vite.
- Cause : la feuille gardait les notes lues à la dernière nouvelle, mais relisait le choix de la direction au moment de dessiner. Écran lent, réseau rapide : la
  phrase partait avant que la note ne change, et la case se laissait modifier : une note tapée là faisait un nouveau désaccord.
- Correction : les deux se lisent au même instant. Un essai retient la réponse de l'école et dessine entre les deux : il échoue sur l'ancien code. Parade : règle 226.
