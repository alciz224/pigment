-- « Comptes des parents » (B52, D-113 ; D35, D74, D84 ; DATA_MODEL.md § 12).
-- Un parent qui travaille à l'école a déjà un compte : il sert aussi pour ses enfants, sans code
-- de liaison (l'école connaît ce compte). Forme « personnel », confirmée d'office comme un secours.
ALTER TABLE rattachement_compte
    DROP CONSTRAINT rattachement_compte_forme_valide,
    DROP CONSTRAINT rattachement_compte_forme_coherente;
ALTER TABLE rattachement_compte
    ADD CONSTRAINT rattachement_compte_forme_valide CHECK (forme IN ('qr', 'saisi', 'secours', 'personnel')),
    ADD CONSTRAINT rattachement_compte_forme_coherente CHECK (
        (forme = 'saisi' AND code IS NOT NULL)
        OR (forme = 'qr' AND code IS NOT NULL AND utilisateur_id IS NOT NULL)
        OR (forme IN ('secours', 'personnel') AND code IS NULL AND utilisateur_id IS NOT NULL));
