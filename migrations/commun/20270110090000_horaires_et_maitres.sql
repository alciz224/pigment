-- Horaires partagés par des cycles, des niveaux ou des classes, et classe confiée à un maître
-- (D-080 ; étend D98, D15 de la référence et D-049 point 1). Un horaire vaut pour toute
-- l'école, ou pour ce qui le suit ; pour une classe, le plus précis l'emporte : elle-même, puis
-- son niveau, puis son cycle, puis l'école.

CREATE TABLE grille_cible (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    grille_id         uuid NOT NULL,
    cycle_id          uuid,
    niveau_id         uuid REFERENCES niveau (id) ON DELETE RESTRICT,
    classe_id         uuid,
    CONSTRAINT grille_cible_portee_valide CHECK (num_nonnulls(cycle_id, niveau_id, classe_id) = 1),
    CONSTRAINT grille_cible_grille_fk FOREIGN KEY (grille_id, ecole_id, annee_scolaire_id)
        REFERENCES grille_horaire (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT grille_cible_cycle_fk FOREIGN KEY (ecole_id, cycle_id)
        REFERENCES ecole_cycle (ecole_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT grille_cible_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('grille_cible');
-- Un cycle, un niveau ou une classe ne suit qu'un horaire dans l'année.
CREATE UNIQUE INDEX grille_cible_cycle_unique ON grille_cible (annee_scolaire_id, cycle_id)
    WHERE deleted_at IS NULL AND cycle_id IS NOT NULL;
CREATE UNIQUE INDEX grille_cible_niveau_unique ON grille_cible (annee_scolaire_id, niveau_id)
    WHERE deleted_at IS NULL AND niveau_id IS NOT NULL;
CREATE UNIQUE INDEX grille_cible_classe_unique ON grille_cible (annee_scolaire_id, classe_id)
    WHERE deleted_at IS NULL AND classe_id IS NOT NULL;
CREATE INDEX grille_cible_grille ON grille_cible (grille_id) WHERE deleted_at IS NULL;

-- Les horaires de cycle existants deviennent des cibles. Le même identifiant à l'école et au
-- cloud (celui de l'horaire) : les deux bouts ont la même ligne.
INSERT INTO grille_cible (id, ecole_id, annee_scolaire_id, grille_id, cycle_id, modifie_par, appareil_id)
SELECT id, ecole_id, annee_scolaire_id, id, cycle_id, modifie_par, appareil_id
  FROM grille_horaire WHERE cycle_id IS NOT NULL AND deleted_at IS NULL;
SELECT outil_proteger_annee('grille_cible');

DROP INDEX grille_horaire_unique;
-- Colonne calculée puis libérée : les années closes sont reprises sans être modifiées.
ALTER TABLE grille_horaire
    ADD COLUMN toute_l_ecole boolean NOT NULL GENERATED ALWAYS AS (cycle_id IS NULL) STORED;
ALTER TABLE grille_horaire ALTER COLUMN toute_l_ecole DROP EXPRESSION;
ALTER TABLE grille_horaire ALTER COLUMN toute_l_ecole SET DEFAULT false;
ALTER TABLE grille_horaire DROP COLUMN cycle_id;
CREATE UNIQUE INDEX grille_horaire_unique ON grille_horaire (annee_scolaire_id)
    WHERE deleted_at IS NULL AND toute_l_ecole;

CREATE OR REPLACE FUNCTION edt_grille_de(classe uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT coalesce(
        (SELECT t.grille_id FROM grille_cible t
          WHERE t.annee_scolaire_id = c.annee_scolaire_id AND t.deleted_at IS NULL AND t.classe_id = c.id),
        (SELECT t.grille_id FROM grille_cible t
          WHERE t.annee_scolaire_id = c.annee_scolaire_id AND t.deleted_at IS NULL AND t.niveau_id = c.niveau_id),
        (SELECT t.grille_id FROM grille_cible t
          WHERE t.annee_scolaire_id = c.annee_scolaire_id AND t.deleted_at IS NULL AND t.cycle_id = c.cycle_id),
        (SELECT g.id FROM grille_horaire g
          WHERE g.annee_scolaire_id = c.annee_scolaire_id AND g.deleted_at IS NULL AND g.toute_l_ecole))
      FROM classe c WHERE c.id = classe
$$;

-- Les créneaux où va une séance quand sa classe change d'horaires : le premier cours du jour
-- reste le premier cours. Vides : pas d'équivalent (journée plus courte, ou une pause au milieu).
CREATE FUNCTION edt_creneaux_equivalents(debut uuid, fin uuid, classe uuid,
                                         OUT nouveau_debut uuid, OUT nouveau_fin uuid)
LANGUAGE plpgsql STABLE AS $$
DECLARE
    d creneau%ROWTYPE;
    f creneau%ROWTYPE;
    a creneau%ROWTYPE;
    b creneau%ROWTYPE;
    g uuid := edt_grille_de(classe);
BEGIN
    SELECT * INTO d FROM creneau WHERE id = debut;
    SELECT * INTO f FROM creneau WHERE id = fin;
    IF d.grille_id = g THEN
        nouveau_debut := debut;
        nouveau_fin := fin;
        RETURN;
    END IF;
    SELECT * INTO a FROM creneau k
     WHERE k.grille_id = g AND k.jour = d.jour AND k.type = 'cours' AND k.deleted_at IS NULL
     ORDER BY k.heure_debut
    OFFSET (SELECT count(*) FROM creneau k WHERE k.grille_id = d.grille_id AND k.jour = d.jour
               AND k.type = 'cours' AND k.deleted_at IS NULL AND k.heure_debut < d.heure_debut)
     LIMIT 1;
    SELECT * INTO b FROM creneau k
     WHERE k.grille_id = g AND k.jour = f.jour AND k.type = 'cours' AND k.deleted_at IS NULL
     ORDER BY k.heure_debut
    OFFSET (SELECT count(*) FROM creneau k WHERE k.grille_id = f.grille_id AND k.jour = f.jour
               AND k.type = 'cours' AND k.deleted_at IS NULL AND k.heure_debut < f.heure_debut)
     LIMIT 1;
    IF a.id IS NULL OR b.id IS NULL
       OR EXISTS (SELECT 1 FROM creneau p WHERE p.grille_id = g AND p.jour = a.jour
                     AND p.type = 'pause' AND p.deleted_at IS NULL
                     AND p.heure_debut >= a.heure_debut AND p.heure_fin <= b.heure_fin) THEN
        RETURN;
    END IF;
    nouveau_debut := a.id;
    nouveau_fin := b.id;
END;
$$;

-- Une classe confiée à un maître (son titulaire), qui y enseigne tout ce qui n'est pas donné à
-- un enseignant spécialisé ; faux : un enseignant par matière.
ALTER TABLE classe
    ADD COLUMN maitre_unique boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT classe_maitre_requis CHECK (NOT maitre_unique OR titulaire_id IS NOT NULL);
