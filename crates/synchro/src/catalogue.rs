//! Ce que la synchronisation sait des tables, lu dans le catalogue de PostgreSQL plutôt que
//! tenu à la main : les colonnes écrivables, les clés vers un parent, l'ordre parents d'abord.

use std::collections::{BTreeMap, BTreeSet};

use coeur::portee::{Portee, TABLES};
use sqlx::PgConnection;

use crate::Sens;

/// La table circule-t-elle dans ce sens (D39) ? Les tables locales jamais ; l'école monte ses
/// tables d'école, d'école-année et globales, sauf celles écrites au cloud ; le cloud descend
/// les référentiels, ses tables écrites au cloud et les comptes qu'il confirme (D-034 point
/// 4 ; le tri par école est fait à l'émission).
pub(crate) fn circule(table: &str, sens: Sens) -> bool {
    let au_cloud = coeur::portee::ecrite_au_cloud(table);
    TABLES
        .iter()
        .find(|t| t.nom == table)
        .is_some_and(|t| match sens {
            Sens::Montant => {
                matches!(
                    t.portee,
                    Portee::Ecole | Portee::EcoleAnnee | Portee::Globale
                ) && !au_cloud
            }
            Sens::Descendant => t.portee == Portee::Nationale || au_cloud || table == "utilisateur",
            Sens::Appareil => matches!(
                t.portee,
                Portee::Ecole | Portee::EcoleAnnee | Portee::Globale | Portee::Nationale
            ),
        })
}

/// Colonnes d'auteur, posées sur toutes les tables : elles ne disent rien de l'ordre des
/// tables (et feraient des cycles), mais leurs parents partent quand même avec le lot.
const AUTEURS: &[&str] = &["modifie_par", "appareil_id"];

pub(crate) struct Catalogue {
    /// Colonnes écrivables (ni générées, ni identité « toujours »), par table.
    pub colonnes: BTreeMap<String, Vec<String>>,
    /// (colonne, table parente) pour chaque clé vers l'`id` d'une autre table.
    pub parents: BTreeMap<String, Vec<(String, String)>>,
    /// Rang de la table : un parent passe avant ses enfants.
    pub rang: BTreeMap<String, usize>,
}

impl Catalogue {
    pub(crate) async fn lire(cx: &mut PgConnection) -> Result<Catalogue, coeur::Erreur> {
        let mut colonnes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for c in sqlx::query!(
            r#"SELECT table_name AS "table!", column_name AS "colonne!"
                 FROM information_schema.columns
                WHERE table_schema = 'public' AND is_generated = 'NEVER'
                  AND identity_generation IS DISTINCT FROM 'ALWAYS'
                ORDER BY table_name, ordinal_position"#
        )
        .fetch_all(&mut *cx)
        .await?
        {
            colonnes.entry(c.table).or_default().push(c.colonne);
        }
        let mut parents: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for f in sqlx::query!(
            r#"SELECT DISTINCT e.relname::text AS "enfant!", a.attname::text AS "colonne!",
                      p.relname::text AS "parent!"
                 FROM pg_constraint c
                 JOIN pg_class e ON e.oid = c.conrelid
                 JOIN pg_class p ON p.oid = c.confrelid
                 CROSS JOIN LATERAL unnest(c.conkey, c.confkey) AS k (cle_enfant, cle_parent)
                 JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.cle_enfant
                 JOIN pg_attribute ap ON ap.attrelid = c.confrelid AND ap.attnum = k.cle_parent
                WHERE c.contype = 'f' AND ap.attname = 'id'
                  AND c.connamespace = 'public'::regnamespace
                ORDER BY 1, 2"#
        )
        .fetch_all(&mut *cx)
        .await?
        {
            parents
                .entry(f.enfant)
                .or_default()
                .push((f.colonne, f.parent));
        }
        let rang = ranger(&colonnes, &parents);
        Ok(Catalogue {
            colonnes,
            parents,
            rang,
        })
    }
}

/// Tri topologique des tables (Kahn) ; les auto-références et les colonnes d'auteur ne
/// comptent pas ; un cycle restant passe en dernier, par ordre alphabétique.
fn ranger(
    colonnes: &BTreeMap<String, Vec<String>>,
    parents: &BTreeMap<String, Vec<(String, String)>>,
) -> BTreeMap<String, usize> {
    let mut attend: BTreeMap<&str, BTreeSet<&str>> = colonnes
        .keys()
        .map(|t| {
            let deps = parents
                .get(t)
                .into_iter()
                .flatten()
                .filter(|(c, p)| p != t && !AUTEURS.contains(&c.as_str()))
                .map(|(_, p)| p.as_str())
                .filter(|p| colonnes.contains_key(*p))
                .collect();
            (t.as_str(), deps)
        })
        .collect();
    let mut rang = BTreeMap::new();
    while !attend.is_empty() {
        let prets: Vec<&str> = attend
            .iter()
            .filter(|(_, d)| d.is_empty())
            .map(|(t, _)| *t)
            .collect();
        let prets = if prets.is_empty() {
            attend.keys().copied().collect()
        } else {
            prets
        };
        for t in &prets {
            rang.insert((*t).to_owned(), rang.len());
            attend.remove(t);
        }
        for d in attend.values_mut() {
            for t in &prets {
                d.remove(t);
            }
        }
    }
    rang
}
