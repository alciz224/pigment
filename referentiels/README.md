# Référentiels nationaux

Données de départ reprises de `alciz224/scolaire-guinee` (`referentiels/` et
`contracts/permissions.json`), sans modification. Chaque fichier porte sa version.
Exception : `temps.json` va jusqu'à 2039-2040 (la référence s'arrête à 2027-2028), pour qu'une école
hors ligne puisse toujours ouvrir son année (D-090).

- Écrits au cloud, copiés dans les écoles ; une école ne les modifie jamais.
- Un code retiré d'une version ultérieure est **désactivé**, jamais supprimé (D05).
- L'identifiant de chaque ligne est **déduit de son code** (UUID v5) : le cloud et chaque
  école obtiennent le même identifiant sans s'être parlé (D-013).

Chargés en tranche T0 : `geographie.json`, `pedagogie.json`, `temps.json`, `permissions.json`.
Les autres (`evaluation.json`, `finances.json`, `vie_scolaire.json`) le seront avec leurs tables
(T2, T4, T5).
