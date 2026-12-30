-- Recevoir un élève transféré (B50, D-110 ; DATA_MODEL § 7 ; D25, D26, D-044 à D-046).

-- L'élève arrivé sans son dossier est inscrit tout de suite ; le dossier le rejoint ensuite.
-- Vrai : l'inscription existait déjà, retirer le dossier la laisse.
ALTER TABLE transfert_recu
    ADD COLUMN rejoint boolean NOT NULL DEFAULT false,
    -- La direction a vu ce que le contrôle a trouvé.
    ADD COLUMN vu_le timestamptz;
ALTER TABLE admission_recue
    ADD COLUMN rejoint boolean NOT NULL DEFAULT false;

-- Ce qui a été reçu ne se retouche toujours pas (D-045 point 7). Un dossier reçu par erreur se
-- retire en entier (suppression logique), et le contrôle se note « vu ».
CREATE OR REPLACE FUNCTION recu_fige() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    libres constant text[] := ARRAY['deleted_at', 'vu_le', 'updated_at', 'version',
                                    'modifie_par', 'appareil_id'];
BEGIN
    IF OLD.deleted_at IS NOT NULL OR to_jsonb(NEW) - libres <> to_jsonb(OLD) - libres THEN
        RAISE EXCEPTION 'RECU_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
