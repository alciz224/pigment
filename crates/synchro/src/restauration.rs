//! La restauration d'une école depuis le cloud (D-025, point 5 ; 0.1.9 de la référence) : le
//! jour où le serveur de l'école a disparu, une machine neuve retrouve tout ce que l'école
//! avait envoyé.
//!
//! Le cloud ne journalise pas ce qu'il reçoit (D-024, point 4) : il rend donc les **tables**,
//! pas son journal. Sont à l'école : sa ligne `ecole`, toute ligne d'une table d'école ou
//! d'école-année qui porte son `ecole_id`, puis les lignes globales que celles-ci désignent
//! (élèves, comptes), de proche en proche. Jamais à travers une table globale vers une autre
//! école : un élève est connu d'une école par son inscription, pas l'inverse.

use std::collections::{BTreeMap, BTreeSet};

use coeur::Erreur;
use coeur::portee::{Portee, TABLES};
use domaine::id::{AppareilId, EcoleId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::catalogue::{Catalogue, circule};
use crate::{Ligne, Partenaire, Sens, dernier_recu};

/// Où reprendre : la table, et le dernier identifiant déjà rendu dans cette table.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Curseur {
    pub table: String,
    pub apres: Uuid,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageRestauration {
    /// L'école de la clé ; aucune si elle n'a encore rien déposé.
    pub ecole: Option<Uuid>,
    pub lignes: Vec<Ligne>,
    /// La page suivante ; aucune à la dernière.
    pub suite: Option<Curseur>,
    /// Le dernier numéro du journal de l'école reçu par le cloud.
    pub dernier_recu: i64,
}

fn globale(table: &str) -> bool {
    TABLES
        .iter()
        .any(|t| t.nom == table && t.portee == Portee::Globale)
}

/// Les tables qui montent et existent ici, parents d'abord.
fn tables_rendues(catalogue: &Catalogue) -> Vec<&str> {
    let mut tables: Vec<&str> = catalogue
        .colonnes
        .keys()
        .map(String::as_str)
        .filter(|t| circule(t, Sens::Montant))
        .collect();
    tables.sort_by_key(|t| (catalogue.rang.get(*t).copied().unwrap_or(usize::MAX), *t));
    tables
}

/// La condition « cette ligne est à l'école `$1` », pour une table d'école.
fn condition_ecole(catalogue: &Catalogue, table: &str) -> Result<&'static str, Erreur> {
    if table == "ecole" {
        return Ok("t.id = $1");
    }
    if catalogue
        .colonnes
        .get(table)
        .is_some_and(|cs| cs.iter().any(|c| c == "ecole_id"))
    {
        return Ok("t.ecole_id = $1");
    }
    Err(Erreur::technique(std::io::Error::other(format!(
        "table d'école sans ecole_id : {table}"
    ))))
}

/// Les identifiants des lignes globales que les lignes de l'école désignent, de proche en
/// proche (un élève désigne son compte).
async fn globales_designees(
    cx: &mut PgConnection,
    catalogue: &Catalogue,
    ecole: EcoleId,
    tables: &[&str],
) -> Result<BTreeMap<String, BTreeSet<Uuid>>, Erreur> {
    let mut ensembles: BTreeMap<String, BTreeSet<Uuid>> = tables
        .iter()
        .filter(|t| globale(t))
        .map(|t| ((*t).to_owned(), BTreeSet::new()))
        .collect();
    let mut premier_tour = true;
    loop {
        let mut nouveau = false;
        for t in tables {
            let Some(cles) = catalogue.parents.get(*t) else {
                continue;
            };
            let est_globale = globale(t);
            // Les tables d'école ne changent pas d'un tour à l'autre : un seul passage.
            if !est_globale && !premier_tour {
                continue;
            }
            for (colonne, parent) in cles {
                if !ensembles.contains_key(parent) || parent == t {
                    continue;
                }
                let ids: Vec<Uuid> = if est_globale {
                    let deja: Vec<Uuid> = ensembles[*t].iter().copied().collect();
                    if deja.is_empty() {
                        continue;
                    }
                    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT DISTINCT t.\"{colonne}\" FROM \"{t}\" t
                          WHERE t.id = ANY($1) AND t.\"{colonne}\" IS NOT NULL"
                    )))
                    .bind(deja)
                    .fetch_all(&mut *cx)
                    .await?
                } else {
                    let c = condition_ecole(catalogue, t)?;
                    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT DISTINCT t.\"{colonne}\" FROM \"{t}\" t
                          WHERE {c} AND t.\"{colonne}\" IS NOT NULL"
                    )))
                    .bind(ecole.0)
                    .fetch_all(&mut *cx)
                    .await?
                };
                let ensemble = ensembles.get_mut(parent).expect("table globale connue");
                for id in ids {
                    nouveau |= ensemble.insert(id);
                }
            }
        }
        premier_tour = false;
        if !nouveau {
            return Ok(ensembles);
        }
    }
}

/// Au cloud : une page de la sauvegarde de `ecole`, après `curseur`.
pub async fn page_restauration(
    pool: &PgPool,
    ecole: EcoleId,
    curseur: Option<&Curseur>,
    limite: i64,
) -> Result<PageRestauration, Erreur> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let catalogue = Catalogue::lire(&mut tx).await?;
    let tables = tables_rendues(&catalogue);
    let (debut, mut apres) = match curseur {
        None => (0, Uuid::nil()),
        Some(c) => (
            tables.iter().position(|t| *t == c.table).ok_or_else(|| {
                Erreur::validation("CURSEUR_INVALIDE", "Reprise de restauration inconnue.")
            })?,
            c.apres,
        ),
    };
    let globales = globales_designees(&mut tx, &catalogue, ecole, &tables).await?;
    let mut lignes = Vec::new();
    let mut suite = None;
    for t in &tables[debut..] {
        let reste = limite - lignes.len() as i64;
        let rangees: Vec<(Uuid, i64, serde_json::Value)> = if let Some(ids) = globales.get(*t) {
            let ids: Vec<Uuid> = ids.iter().copied().collect();
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT t.id, t.version, to_jsonb(t) FROM \"{t}\" t
                  WHERE t.id = ANY($1) AND t.id > $2 ORDER BY t.id LIMIT $3"
            )))
            .bind(ids)
            .bind(apres)
            .bind(reste)
            .fetch_all(&mut *tx)
            .await?
        } else {
            let c = condition_ecole(&catalogue, t)?;
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT t.id, t.version, to_jsonb(t) FROM \"{t}\" t
                  WHERE {c} AND t.id > $2 ORDER BY t.id LIMIT $3"
            )))
            .bind(ecole.0)
            .bind(apres)
            .bind(reste)
            .fetch_all(&mut *tx)
            .await?
        };
        let pleine = rangees.len() as i64 == reste;
        let dernier = rangees.last().map(|(id, _, _)| *id);
        lignes.extend(rangees.into_iter().map(|(id, version, colonnes)| Ligne {
            table: (*t).to_owned(),
            id,
            version,
            colonnes,
        }));
        if pleine {
            suite = dernier.map(|apres| Curseur {
                table: (*t).to_owned(),
                apres,
            });
            break;
        }
        apres = Uuid::nil();
    }
    tx.commit().await?;
    Ok(PageRestauration {
        ecole: Some(ecole.0),
        lignes,
        suite,
        dernier_recu: dernier_recu(pool, Partenaire::Ecole(ecole)).await?,
    })
}

/// À l'école : la base est-elle vierge (aucune école installée) ?
pub(crate) async fn verifier_vierge(pool: &PgPool) -> Result<(), Erreur> {
    let deja = sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM installation) AS \"existe!\"")
        .fetch_one(pool)
        .await?;
    if deja {
        return Err(Erreur::metier(
            "DEJA_INSTALLE",
            "Ce serveur sert déjà une école : la restauration se fait sur une machine neuve.",
        ));
    }
    Ok(())
}

/// À l'école, après la dernière page : installe la machine neuve sur les lignes restaurées.
/// L'ancien serveur est désactivé, un nouvel appareil serveur prend le code suivant (D148 :
/// un code ne sert jamais deux fois), les compteurs de matricule repartent du plus grand
/// matricule, et le journal continue après le dernier numéro reçu par le cloud : sinon les
/// nouvelles écritures seraient prises pour déjà reçues.
pub(crate) async fn installer_restauree(
    cx: &mut PgConnection,
    ecole: EcoleId,
    dernier_recu_cloud: i64,
) -> Result<AppareilId, Erreur> {
    let nom = sqlx::query_scalar!("SELECT nom FROM ecole WHERE id = $1", ecole.0)
        .fetch_optional(&mut *cx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "école restaurée",
        })?;
    sqlx::query!(
        "UPDATE appareil SET actif = false
          WHERE ecole_id = $1 AND type = 'serveur_ecole' AND actif AND deleted_at IS NULL",
        ecole.0
    )
    .execute(&mut *cx)
    .await?;
    let codes: BTreeSet<String> =
        sqlx::query_scalar!("SELECT code FROM appareil WHERE ecole_id = $1", ecole.0)
            .fetch_all(&mut *cx)
            .await?
            .into_iter()
            .collect();
    let code = (2..)
        .map(|n| format!("{}{n}", coeur::etablissement::CODE_SERVEUR))
        .find(|c| !codes.contains(c))
        .expect("un code libre");
    let appareil = AppareilId::nouveau();
    sqlx::query!(
        "INSERT INTO appareil (id, ecole_id, nom, code, type, appareil_id)
         VALUES ($1, $2, $3, $4, 'serveur_ecole', $1)",
        appareil.0,
        ecole.0,
        format!("Serveur de {nom} (restauré)"),
        code
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query!(
        "INSERT INTO installation (ecole_id, appareil_id) VALUES ($1, $2)",
        ecole.0,
        appareil.0
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query!(
        "INSERT INTO compteur_matricule (ecole_id, annee_code, dernier_numero)
         SELECT ecole_id, split_part(matricule, '-', 1), max(split_part(matricule, '-', 2)::integer)
           FROM matricule_ecole
          WHERE ecole_id = $1 AND matricule ~ '^[^-]+-[0-9]{1,9}$'
          GROUP BY ecole_id, split_part(matricule, '-', 1)",
        ecole.0
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query_scalar!(
        "SELECT setval('journal_seq', greatest($1, (SELECT last_value FROM journal_seq))) AS \"n!\"",
        dernier_recu_cloud.max(1)
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(appareil)
}
