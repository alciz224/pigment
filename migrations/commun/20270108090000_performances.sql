-- Phase 8, F3 (D-054) : ce que la grosse école simulée a montré (scripts/mesurer.sh).

-- La chaîne d'inscriptions d'un élève (transferts, D-043) n'a qu'une ou deux lignes ; sans
-- le dire, PostgreSQL en suppose mille, joint par hachage et parcourt toutes les absences de
-- l'école en appelant pas_de_cours() sur chacune, pour chaque élève. Sur 120 élèves : 2,5 s
-- pour la liste des élèves au-dessus du seuil d'absences ; 28 ms avec l'estimation juste.
ALTER FUNCTION inscriptions_de_la_chaine(uuid) ROWS 2;

-- Le numérotage du journal à la validation (déclencheur différé, une fois par ligne écrite)
-- coûtait le carré du nombre de lignes de la transaction : la clôture d'un trimestre de 3 000
-- élèves (27 000 lignes) prenait 47 s. Chaque appel cherchait « les lignes de la transaction
-- sans numéro » ; PostgreSQL les cherchait par l'index des numéros (seq IS NULL), où toutes
-- celles de la transaction — et leurs anciennes versions — se suivent : relues à chaque
-- appel. Chaque appel numérote maintenant sa propre ligne, par sa clé, et rien d'autre (une
-- ligne n'est numérotée que par son propre appel). Même verrou, pris au premier appel et
-- tenu jusqu'à la fin de la validation, et même ordre (celui des écritures) : une transaction
-- qui valide en même temps obtient toujours des numéros plus grands. 20 000 lignes : 31 s
-- avant, quelques centaines de millisecondes après.
CREATE OR REPLACE FUNCTION outil_numeroter_journal() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(7340120001);
    UPDATE journal_modification
       SET seq = nextval('journal_seq')
     WHERE numero = NEW.numero;
    RETURN NULL;
END;
$$;

-- L'index des lignes à numéroter ne servait qu'à l'ancienne façon.
DROP INDEX journal_modification_a_numeroter;
