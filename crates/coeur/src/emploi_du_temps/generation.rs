//! Génération automatique d'une semaine type (M9c, D106, D-051) : les séances non verrouillées
//! d'une version en préparation sont refaites à partir des heures du programme ; les séances
//! verrouillées (placées à la main) restent où elles sont et comptent.

use std::collections::HashMap;

use domaine::emploi_du_temps::{Besoin, CreneauLibre, Occupation, Ressource, generer};
use domaine::id::{AttributionId, VersionEmploiDuTempsId};
use serde::Serialize;
use sqlx::PgPool;
use time::Time;
use uuid::Uuid;

use super::{GERER, exiger_preparation, version_verrouillee};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

fn minutes(t: Time) -> i32 {
    i32::from(t.hour()) * 60 + i32::from(t.minute())
}

/// Une attribution dont les heures n'ont pas toutes trouvé place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NonPlace {
    pub attribution: AttributionId,
    pub classe: String,
    pub matiere: String,
    pub enseignant: String,
    pub minutes_manquantes: i32,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Generation {
    /// Le nouveau numéro de la version.
    pub version: i64,
    /// Séances non verrouillées retirées avant de générer.
    pub retirees: u64,
    /// Séances verrouillées gardées.
    pub gardees: i64,
    pub placees: usize,
    pub non_placees: Vec<NonPlace>,
}

/// Une durée en clair : « 3 h », « 1 h 30 ».
pub(crate) fn h(m: i32) -> String {
    if m % 60 == 0 {
        format!("{} h", m / 60)
    } else {
        format!("{} h {:02}", m / 60, m % 60)
    }
}

/// Génère (ou regénère) la semaine type d'une version en préparation.
pub async fn generer_version(
    pool: &PgPool,
    ctx: &Contexte,
    id: VersionEmploiDuTempsId,
    version: i64,
) -> Result<Generation, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let v = version_verrouillee(&mut tx, ctx, id.0, Some(version)).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        exiger_preparation(&v)?;
        let retirees = sqlx::query!(
            "UPDATE seance SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE version_id = $1 AND deleted_at IS NULL AND NOT verrouillee",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();

        // Les besoins : les heures du programme de chaque attribution vivante.
        let attributions = sqlx::query!(
            r#"SELECT a.id, a.classe_id, a.enseignant_id, c.nom AS classe, m.libelle AS matiere,
                      t.nom || ' ' || t.prenom AS "enseignant!",
                      CASE WHEN NOT s.partageable THEN s.id END AS "salle?",
                      round(g.heures_semaine * 60)::int4 AS "minutes!",
                      edt_grille_de(c.id) AS grille
                 FROM attribution a
                 JOIN classe c ON c.id = a.classe_id AND c.deleted_at IS NULL
                 JOIN programme g ON g.id = a.programme_id
                 JOIN matiere m ON m.id = g.matiere_id
                 JOIN enseignant t ON t.id = a.enseignant_id AND t.actif
                 LEFT JOIN salle s ON s.id = c.salle_id
                WHERE a.annee_scolaire_id = $1 AND a.deleted_at IS NULL AND g.heures_semaine > 0
                ORDER BY a.id"#,
            v.annee
        )
        .fetch_all(&mut *tx)
        .await?;
        let creneaux = sqlx::query!(
            "SELECT id, grille_id, jour, heure_debut, heure_fin FROM creneau
              WHERE annee_scolaire_id = $1 AND deleted_at IS NULL AND type = 'cours'",
            v.annee
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut par_grille: HashMap<Uuid, Vec<CreneauLibre>> = HashMap::new();
        for c in creneaux {
            par_grille
                .entry(c.grille_id)
                .or_default()
                .push(CreneauLibre {
                    id: c.id,
                    jour: c.jour,
                    debut: minutes(c.heure_debut),
                    fin: minutes(c.heure_fin),
                });
        }

        // Ce qui est déjà pris : les séances gardées, les indisponibilités sur la période.
        let gardees = sqlx::query!(
            r#"SELECT s.attribution_id, s.classe_id, s.enseignant_id, s.jour, s.heure_debut,
                      s.heure_fin, CASE WHEN NOT x.partageable THEN x.id END AS "salle?"
                 FROM seance s JOIN classe c ON c.id = s.classe_id
                 LEFT JOIN salle x ON x.id = coalesce(s.salle_id, c.salle_id)
                WHERE s.version_id = $1 AND s.deleted_at IS NULL"#,
            id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut occupations = Vec::new();
        let mut couvert: HashMap<Uuid, (i32, [u8; 8])> = HashMap::new();
        for s in &gardees {
            let (d, f) = (minutes(s.heure_debut), minutes(s.heure_fin));
            let mut prendre = |r| {
                occupations.push(Occupation {
                    ressource: r,
                    jour: s.jour,
                    debut: d,
                    fin: f,
                })
            };
            prendre(Ressource::Classe(s.classe_id));
            prendre(Ressource::Enseignant(s.enseignant_id));
            if let Some(x) = s.salle {
                prendre(Ressource::Salle(x));
            }
            let e = couvert.entry(s.attribution_id).or_insert((0, [0; 8]));
            e.0 += f - d;
            e.1[s.jour.clamp(0, 7) as usize] += 1;
        }
        let indisponibles = sqlx::query!(
            "SELECT i.enseignant_id, i.jour, i.heure_debut, i.heure_fin
               FROM indisponibilite_enseignant i
               JOIN version_emploi_du_temps v ON v.id = $1
               JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
              WHERE i.annee_scolaire_id = v.annee_scolaire_id AND i.deleted_at IS NULL
                AND daterange(i.date_debut, i.date_fin, '[]')
                    && daterange(v.date_debut, coalesce(v.date_fin, y.date_fin), '[]')",
            id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        for i in indisponibles {
            occupations.push(Occupation {
                ressource: Ressource::Enseignant(i.enseignant_id),
                jour: i.jour,
                debut: minutes(i.heure_debut),
                fin: minutes(i.heure_fin),
            });
        }

        let mut noms = HashMap::new();
        let besoins: Vec<Besoin> = attributions
            .into_iter()
            .map(|a| {
                let (deja, par_jour) = couvert.get(&a.id).copied().unwrap_or((0, [0; 8]));
                noms.insert(a.id, (a.classe, a.matiere, a.enseignant));
                Besoin {
                    attribution: a.id,
                    classe: a.classe_id,
                    enseignant: a.enseignant_id,
                    salle: a.salle,
                    minutes: (a.minutes - deja).max(0),
                    creneaux: a
                        .grille
                        .and_then(|g| par_grille.get(&g).cloned())
                        .unwrap_or_default(),
                    deja_par_jour: par_jour,
                }
            })
            .collect();
        let plan = generer(besoins, &occupations);

        for p in &plan.placements {
            let classe = sqlx::query_scalar!(
                "SELECT classe_id FROM attribution WHERE id = $1",
                p.attribution
            )
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query!(
                "INSERT INTO seance (id, ecole_id, annee_scolaire_id, version_id, attribution_id,
                                     classe_id, enseignant_id, jour, creneau_debut_id,
                                     creneau_fin_id, heure_debut, heure_fin, verrouillee,
                                     modifie_par, appareil_id)
                 SELECT $1, $2, $3, $4, a.id, $5, a.enseignant_id, $6, $7, $7, '00:00', '00:01',
                        false, $8, $9
                   FROM attribution a WHERE a.id = $10",
                Uuid::now_v7(),
                ctx.ecole_id.0,
                v.annee,
                id.0,
                classe,
                p.jour,
                p.creneau,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0,
                p.attribution
            )
            .execute(&mut *tx)
            .await?;
        }
        // La version change de numéro : une autre génération partie du même numéro est refusée.
        let nouvelle = sqlx::query_scalar!(
            "UPDATE version_emploi_du_temps SET modifie_par = $2, appareil_id = $3
              WHERE id = $1 RETURNING version",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let non_placees = plan
            .manques
            .iter()
            .map(|m| {
                let (classe, matiere, enseignant) = noms.remove(&m.attribution).unwrap_or_default();
                NonPlace {
                    attribution: AttributionId(m.attribution),
                    libelle: format!(
                        "{classe} — {matiere} ({enseignant}) : {} sans créneau libre",
                        h(m.minutes)
                    ),
                    classe,
                    matiere,
                    enseignant,
                    minutes_manquantes: m.minutes,
                }
            })
            .collect();
        tx.commit().await?;
        Ok(Generation {
            version: nouvelle,
            retirees,
            gardees: gardees.len() as i64,
            placees: plan.placements.len(),
            non_placees,
        })
    })
    .await
}
