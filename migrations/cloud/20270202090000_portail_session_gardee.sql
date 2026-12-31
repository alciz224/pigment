-- Portail web (D-114, point 3) : une session ouverte sur un poste partagé (cybercafé, voisin,
-- bureau) n'est gardée nulle part et se ferme seule ; celle d'un téléphone à soi dure 30 jours.
ALTER TABLE session_portail ADD COLUMN gardee boolean NOT NULL DEFAULT false;

-- Le nom de connexion d'un papier (« gskipe-622000211 ») se recopie sur un téléphone, qui met une
-- majuscule ou une espace : on le retrouve quand même (`portail::session`).
CREATE INDEX utilisateur_nom_de_connexion ON utilisateur (regexp_replace(lower(identifiant), '[^a-z0-9]', '', 'g'))
    WHERE deleted_at IS NULL;
