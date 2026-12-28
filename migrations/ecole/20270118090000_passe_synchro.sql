-- B37 (D-096) : le dernier échange de ce serveur d'école avec le cloud, pour le dire à l'écran.
-- Une seule ligne, comme `liaison_cloud` : l'état, pas une histoire (le journal du serveur la garde).
CREATE TABLE passe_synchro (
    id             smallint PRIMARY KEY DEFAULT 1
                       CONSTRAINT passe_synchro_ligne_unique CHECK (id = 1),
    -- Le dernier essai terminé, réussi ou non.
    essayee_le     timestamptz NOT NULL DEFAULT now(),
    reussie_le     timestamptz,
    resultat       text NOT NULL CONSTRAINT passe_synchro_resultat_valide
                       CHECK (resultat IN ('reussie', 'sans_internet', 'refusee', 'panne')),
    -- La phrase du cloud quand il refuse.
    message        text,
    -- Les lignes que le cloud n'a pas acceptées, la dernière fois que c'est arrivé.
    non_passees    integer NOT NULL DEFAULT 0
                       CONSTRAINT passe_synchro_non_passees_positif CHECK (non_passees >= 0),
    non_passees_le timestamptz
);
