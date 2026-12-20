-- Corrections de la tranche T0, alignées sur la référence (SERVICES.md § « Corrections 6b »).
-- Une migration nouvelle : les précédentes ne se modifient pas.

-- Code d'appareil : 10 caractères au plus, lettres majuscules, chiffres et tiret
-- (référence server/core/appareils.py), au lieu de 8 sans tiret (D-012, hypothèse corrigée).
ALTER TABLE appareil DROP CONSTRAINT appareil_code_format;
ALTER TABLE appareil ADD CONSTRAINT appareil_code_format CHECK (code ~ '^[A-Z0-9-]{1,10}$');

-- Le nom d'un appareil révoqué peut resservir ; son code, jamais (D148).
DROP INDEX appareil_nom_unique;
CREATE UNIQUE INDEX appareil_nom_unique ON appareil (ecole_id, lower(nom))
    WHERE actif AND deleted_at IS NULL;

-- Matricule et sexe de l'enseignant facultatifs (référence : creer_enseignant).
ALTER TABLE enseignant ALTER COLUMN matricule DROP NOT NULL;
ALTER TABLE enseignant ALTER COLUMN sexe DROP NOT NULL;
