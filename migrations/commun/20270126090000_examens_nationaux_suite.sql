-- Résultats des examens nationaux, suite (B46, D-106 ; D-048, D34). « Non admis » se dit pour
-- plusieurs élèves d'un coup : le geste a son retour, même l'année clôturée. Le déclencheur
-- accepte donc un passage de plus, « redouble » → « en attente d'examen », et toujours seulement
-- depuis le service des relevés (`pigment.releve`). Le reste est inchangé.
CREATE OR REPLACE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    s text;
    communes text[] := ARRAY['eleve_id', 'deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
    decision text[] := ARRAY['decision', 'niveau_suivant_id', 'serie_suivante_id', 'date_decision',
                             'observation', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        IF TG_TABLE_NAME IN ('paiement', 'paiement_ligne', 'derogation_impaye') THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE'
           AND current_setting('pigment.fusion', true) = 'on'
           AND (to_jsonb(NEW) - communes) = (to_jsonb(OLD) - communes) THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE' AND TG_TABLE_NAME = 'decision_fin_annee'
           AND (to_jsonb(NEW) - decision) = (to_jsonb(OLD) - decision)
           AND ((to_jsonb(OLD) ->> 'decision' = 'en_attente_examen'
                 AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'redouble'))
                OR (current_setting('pigment.releve', true) = 'on'
                    AND ((to_jsonb(OLD) ->> 'decision' = 'redouble'
                          AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'en_attente_examen'))
                         OR (to_jsonb(OLD) ->> 'decision' = 'admis'
                             AND to_jsonb(NEW) ->> 'decision' = 'en_attente_examen')))) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
