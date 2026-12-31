-- Les codes d'activation qui ne valent plus rien au cloud (B52, D-113 ; T19 de la référence).
-- Un compte de secours a deux mains : l'école, qui remet les codes, et la personne, qui choisit
-- son mot de passe en ligne. La copie de l'école porte encore le vieux code ; la recevoir de
-- nouveau (réponse perdue, fichier renvoyé) ne doit ni rendre ce code valable, ni effacer le mot
-- de passe. Table locale : ne circule jamais. Elle ne garde que l'empreinte, jamais le code.
CREATE TABLE code_activation_perime (
    id             uuid PRIMARY KEY,
    utilisateur_id uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    empreinte      text NOT NULL CONSTRAINT code_activation_perime_empreinte_non_vide CHECK (btrim(empreinte) <> '')
);
SELECT outil_preparer_table('code_activation_perime');
DROP TRIGGER code_activation_perime_journal ON code_activation_perime;
CREATE UNIQUE INDEX code_activation_perime_unique ON code_activation_perime (utilisateur_id, empreinte)
    WHERE deleted_at IS NULL;
