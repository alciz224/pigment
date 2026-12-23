-- Transferts entre écoles, deuxième partie (T7 TR2b, D-044 point 8, D-046) : un élève qui
-- change d'école entre deux années arrive avec la fiche et la décision de fin d'année ; il est
-- inscrit au bon niveau, sans doublon. L'origine n'écrit rien (son année est close).

CREATE TABLE admission_recue (
    id                     uuid PRIMARY KEY,
    ecole_id               uuid NOT NULL,
    annee_scolaire_id      uuid NOT NULL,
    inscription_id         uuid NOT NULL,
    -- L'école et l'inscription d'origine : sans clé (elles ne sont pas sur ce serveur).
    ecole_origine_id       uuid NOT NULL,
    ecole_origine_nom      text NOT NULL,
    annee_origine          text NOT NULL,
    inscription_origine_id uuid NOT NULL,
    decision               text NOT NULL
        CONSTRAINT admission_recue_decision_valide CHECK (decision IN ('admis', 'redouble')),
    dossier                jsonb NOT NULL,
    recu_par               uuid NOT NULL,
    CONSTRAINT admission_recue_autre_ecole CHECK (ecole_origine_id <> ecole_id),
    CONSTRAINT admission_recue_inscription_fk FOREIGN KEY (inscription_id, ecole_id)
        REFERENCES inscription (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT admission_recue_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('admission_recue');
SELECT outil_proteger_annee('admission_recue');
-- Un dossier se reçoit une fois ; une inscription n'a qu'une admission.
CREATE UNIQUE INDEX admission_recue_unique ON admission_recue (ecole_id, inscription_origine_id)
    WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX admission_recue_inscription_unique ON admission_recue (inscription_id)
    WHERE deleted_at IS NULL;
CREATE TRIGGER admission_recue_fige BEFORE UPDATE ON admission_recue
    FOR EACH ROW EXECUTE FUNCTION recu_fige();
