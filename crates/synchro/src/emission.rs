//! Préparer un paquet : lire le journal, prendre l'état actuel des lignes, ajouter leurs
//! parents pas encore partis, ranger parents d'abord (reprend la 0.1.9 de la référence).

use std::collections::{BTreeMap, BTreeSet};

use coeur::portee::Portee;
use domaine::id::EcoleId;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::catalogue::{Catalogue, circule};
use crate::{Ligne, Paquet, Sens};

/// Les modifications validées après `depuis`, au plus `limite` entrées du journal, dans le
/// sens donné. Lu dans un instantané : le journal et les lignes disent le même moment.
pub async fn preparer_paquet(
    pool: &PgPool,
    emetteur: Uuid,
    sens: Sens,
    depuis: i64,
    limite: i64,
) -> Result<Paquet, coeur::Erreur> {
    preparer(pool, emetteur, sens, depuis, limite, None).await
}

/// Au cloud : le paquet qui descend vers **cette** école (D-034 point 4) — les
/// référentiels, ses lignes écrites au cloud, et les comptes que ses confirmations donnent.
/// Sans école (`preparer_paquet`), seuls les référentiels descendent.
pub async fn preparer_paquet_pour(
    pool: &PgPool,
    ecole: EcoleId,
    depuis: i64,
    limite: i64,
) -> Result<Paquet, coeur::Erreur> {
    preparer(
        pool,
        Uuid::nil(),
        Sens::Descendant,
        depuis,
        limite,
        Some(ecole),
    )
    .await
}

async fn preparer(
    pool: &PgPool,
    emetteur: Uuid,
    sens: Sens,
    depuis: i64,
    limite: i64,
    pour: Option<EcoleId>,
) -> Result<Paquet, coeur::Erreur> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let modifications = coeur::journal::depuis(&mut *tx, depuis, limite).await?;
    let jusqu_a = modifications.last().map_or(depuis, |m| m.seq);
    let catalogue = Catalogue::lire(&mut tx).await?;

    // Le dernier numéro de chaque ligne du lot : son état actuel part une fois.
    let mut numeros: BTreeMap<(String, Uuid), i64> = BTreeMap::new();
    for m in modifications {
        if circule(&m.table_nom, sens) {
            numeros.insert((m.table_nom, m.ligne_id), m.seq);
        }
    }
    let mut lignes = lire_lignes(&mut tx, &numeros).await?;

    // Les parents désignés et pas encore partis : leur dernier numéro dépasse le lot. Ils
    // repartiront à leur numéro ; le récepteur les ignorera (même version, même contenu).
    let mut a_voir: Vec<usize> = (0..lignes.len()).collect();
    while !a_voir.is_empty() {
        let mut candidats: BTreeSet<(String, Uuid)> = BTreeSet::new();
        for i in a_voir.drain(..) {
            let (_, l) = &lignes[i];
            for (colonne, parent) in catalogue.parents.get(&l.table).into_iter().flatten() {
                let Some(valeur) = l.colonnes.get(colonne).and_then(|v| v.as_str()) else {
                    continue;
                };
                let Ok(id) = valeur.parse::<Uuid>() else {
                    continue;
                };
                let cle = (parent.clone(), id);
                if circule(parent, sens) && !numeros.contains_key(&cle) {
                    candidats.insert(cle);
                }
            }
        }
        if candidats.is_empty() {
            break;
        }
        let (tables, ids): (Vec<String>, Vec<Uuid>) = candidats.into_iter().unzip();
        let mut nouveaux: BTreeMap<(String, Uuid), i64> = BTreeMap::new();
        for r in sqlx::query!(
            r#"SELECT j.table_nom, j.ligne_id, max(j.seq) AS "seq!"
                 FROM journal_modification j
                 JOIN unnest($1::text[], $2::uuid[]) AS c (table_nom, ligne_id)
                   ON c.table_nom = j.table_nom AND c.ligne_id = j.ligne_id
                WHERE j.seq IS NOT NULL
                GROUP BY j.table_nom, j.ligne_id
               HAVING max(j.seq) > $3"#,
            &tables,
            &ids,
            jusqu_a
        )
        .fetch_all(&mut *tx)
        .await?
        {
            nouveaux.insert((r.table_nom, r.ligne_id), r.seq);
        }
        // Un parent déjà parti (numéro au plus `jusqu_a`) n'est plus candidat.
        for (t, id) in tables.into_iter().zip(ids) {
            numeros.entry((t, id)).or_insert(0);
        }
        let debut = lignes.len();
        lignes.extend(lire_lignes(&mut tx, &nouveaux).await?);
        for (cle, seq) in nouveaux {
            numeros.insert(cle, seq);
        }
        a_voir.extend(debut..lignes.len());
    }
    if sens == Sens::Descendant {
        let comptes: BTreeSet<Uuid> = match pour {
            None => BTreeSet::new(),
            Some(e) => sqlx::query_scalar!(
                r#"SELECT utilisateur_id AS "id!" FROM confirmation_rattachement
                    WHERE ecole_id = $1 AND resultat = 'confirme' AND utilisateur_id IS NOT NULL
                      AND deleted_at IS NULL"#,
                e.0
            )
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect(),
        };
        lignes.retain(|(_, l)| descend_vers(l, pour, &comptes));
        // Le compte d'une confirmation part avec elle, même s'il est passé plus tôt dans un
        // lot où il n'était encore confirmé nulle part (et donc pas envoyé).
        let presents: BTreeSet<Uuid> = lignes
            .iter()
            .filter(|(_, l)| l.table == "utilisateur")
            .map(|(_, l)| l.id)
            .collect();
        let manquants: BTreeMap<(String, Uuid), i64> = lignes
            .iter()
            .filter(|(_, l)| l.table == "confirmation_rattachement")
            .filter_map(|(seq, l)| {
                let u: Uuid = l.colonnes.get("utilisateur_id")?.as_str()?.parse().ok()?;
                (!presents.contains(&u)).then(|| (("utilisateur".to_owned(), u), *seq))
            })
            .collect();
        lignes.extend(lire_lignes(&mut tx, &manquants).await?);
    }
    tx.commit().await?;

    lignes.sort_by(|(sa, a), (sb, b)| {
        let rang = |t: &str| catalogue.rang.get(t).copied().unwrap_or(usize::MAX);
        rang(&a.table).cmp(&rang(&b.table)).then(sa.cmp(sb))
    });
    Ok(Paquet {
        emetteur,
        sens,
        depuis,
        jusqu_a,
        lignes: lignes.into_iter().map(|(_, l)| l).collect(),
    })
}

/// Une ligne qui descend du cloud va-t-elle à cette école ? Une ligne d'école écrite au
/// cloud ne va qu'à son école ; un compte, seulement à l'école où il est confirmé.
fn descend_vers(l: &Ligne, pour: Option<EcoleId>, comptes: &BTreeSet<Uuid>) -> bool {
    if coeur::portee::table(&l.table).is_some_and(|t| t.portee == Portee::Nationale) {
        return true;
    }
    if l.table == "utilisateur" {
        return comptes.contains(&l.id);
    }
    pour.is_some_and(|e| {
        l.colonnes.get("ecole_id").and_then(|v| v.as_str()) == Some(e.0.to_string().as_str())
    })
}

/// L'état actuel des lignes demandées, avec leur numéro.
async fn lire_lignes(
    cx: &mut PgConnection,
    numeros: &BTreeMap<(String, Uuid), i64>,
) -> Result<Vec<(i64, Ligne)>, coeur::Erreur> {
    let mut par_table: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
    for (t, id) in numeros.keys() {
        par_table.entry(t.as_str()).or_default().push(*id);
    }
    let mut lignes = Vec::new();
    for (table, ids) in par_table {
        // Le nom vient du journal et a passé `circule` : c'est une table déclarée.
        let sql = format!(
            "SELECT t.id, t.version, to_jsonb(t) AS colonnes FROM \"{table}\" t WHERE t.id = ANY($1)"
        );
        let rangees: Vec<(Uuid, i64, serde_json::Value)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&ids)
            .fetch_all(&mut *cx)
            .await?;
        for (id, version, colonnes) in rangees {
            let seq = numeros
                .get(&(table.to_owned(), id))
                .copied()
                .unwrap_or_default();
            lignes.push((
                seq,
                Ligne {
                    table: table.to_owned(),
                    id,
                    version,
                    colonnes,
                },
            ));
        }
    }
    Ok(lignes)
}
