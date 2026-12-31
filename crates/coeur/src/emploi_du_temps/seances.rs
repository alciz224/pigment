//! Les séances d'une semaine type, et ce qui les gêne : conflits bloquants (une classe, un
//! enseignant ou une salle non partageable deux fois au même moment ; un enseignant
//! indisponible) et simples alertes (heures du programme, type et capacité de salle) — D106.

use domaine::id::{AttributionId, CreneauId, SalleId, SeanceId, VersionEmploiDuTempsId};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::Time;
use uuid::Uuid;

use super::{GERER, exiger_preparation, heure, nom_du_jour, version_verrouillee};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

/// Où et quand.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub jour: i16,
    pub creneau_debut: CreneauId,
    /// Le même créneau si absent (séance simple).
    #[serde(default)]
    pub creneau_fin: Option<CreneauId>,
    /// La salle habituelle de la classe si absente.
    #[serde(default)]
    pub salle: Option<SalleId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatureConflit {
    Classe,
    Enseignant,
    Salle,
    Indisponibilite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conflit {
    pub nature: NatureConflit,
    pub jour: i16,
    pub heure_debut: Time,
    pub heure_fin: Time,
    pub seances: Vec<SeanceId>,
    pub libelle: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatureAlerte {
    /// Les heures placées d'une attribution ne sont pas celles du programme.
    Heures,
    /// La salle n'est pas du type que la matière demande.
    TypeSalle,
    /// La classe compte plus d'élèves que la salle n'a de places.
    Capacite,
    /// La séance est à une heure qui n'est plus dans les horaires de sa classe.
    Horaires,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alerte {
    pub nature: NatureAlerte,
    pub attribution: AttributionId,
    pub seance: Option<SeanceId>,
    pub libelle: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Analyse {
    pub bloquants: Vec<Conflit>,
    pub alertes: Vec<Alerte>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Placement {
    pub seance: SeanceId,
    /// Les conflits où cette séance est prise : la version ne se publiera pas sans les régler.
    pub conflits: Vec<Conflit>,
}

fn quand(jour: i16, debut: Time, fin: Time) -> String {
    format!("{} {}–{}", nom_du_jour(jour), heure(debut), heure(fin))
}

/// Les conflits et alertes d'une version.
pub(crate) async fn analyser(cx: &mut PgConnection, version: Uuid) -> Result<Analyse, Erreur> {
    let mut a = Analyse::default();
    let paires = sqlx::query!(
        r#"SELECT x.id AS a, y.id AS b, x.jour,
                  greatest(x.heure_debut, y.heure_debut) AS "debut!",
                  least(x.heure_fin, y.heure_fin) AS "fin!",
                  x.classe_id = y.classe_id AS "meme_classe!",
                  x.enseignant_id = y.enseignant_id AS "meme_enseignant!",
                  coalesce(coalesce(x.salle_id, cx.salle_id) = coalesce(y.salle_id, cy.salle_id)
                           AND NOT s.partageable, false) AS "meme_salle!",
                  cx.nom AS classe_a, cy.nom AS classe_b, t.nom || ' ' || t.prenom AS "enseignant!",
                  s.nom AS "salle?"
             FROM seance x
             JOIN seance y ON y.version_id = x.version_id AND x.id < y.id AND y.deleted_at IS NULL
                          AND x.jour = y.jour AND x.heure_debut < y.heure_fin
                          AND y.heure_debut < x.heure_fin
             JOIN classe cx ON cx.id = x.classe_id
             JOIN classe cy ON cy.id = y.classe_id
             JOIN enseignant t ON t.id = x.enseignant_id
             LEFT JOIN salle s ON s.id = coalesce(x.salle_id, cx.salle_id)
            WHERE x.version_id = $1 AND x.deleted_at IS NULL
            ORDER BY x.jour, 4, x.id, y.id"#,
        version
    )
    .fetch_all(&mut *cx)
    .await?;
    for p in paires {
        let q = quand(p.jour, p.debut, p.fin);
        let seances = vec![SeanceId(p.a), SeanceId(p.b)];
        // Toujours dans le même ordre : une semaine reprise mélange celui des séances.
        let (une, autre) = if p.classe_b < p.classe_a {
            (&p.classe_b, &p.classe_a)
        } else {
            (&p.classe_a, &p.classe_b)
        };
        let mut ajouter = |nature, libelle: String| {
            a.bloquants.push(Conflit {
                nature,
                jour: p.jour,
                heure_debut: p.debut,
                heure_fin: p.fin,
                seances: seances.clone(),
                libelle,
            })
        };
        if p.meme_classe {
            ajouter(
                NatureConflit::Classe,
                format!("{q} : la classe {} a deux cours en même temps", p.classe_a),
            );
        }
        if p.meme_enseignant {
            ajouter(
                NatureConflit::Enseignant,
                format!(
                    "{q} : {} est attendu(e) en {une} et en {autre}",
                    p.enseignant
                ),
            );
        }
        if p.meme_salle {
            ajouter(
                NatureConflit::Salle,
                format!(
                    "{q} : la salle {} sert à {une} et à {autre}",
                    p.salle.as_deref().unwrap_or("?")
                ),
            );
        }
    }
    let indisponibles = sqlx::query!(
        r#"SELECT x.id, x.jour, greatest(x.heure_debut, i.heure_debut) AS "debut!",
                  least(x.heure_fin, i.heure_fin) AS "fin!", t.nom || ' ' || t.prenom AS "enseignant!",
                  c.nom AS classe
             FROM seance x
             JOIN version_emploi_du_temps v ON v.id = x.version_id
             JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
             JOIN classe c ON c.id = x.classe_id
             JOIN enseignant t ON t.id = x.enseignant_id
             JOIN indisponibilite_enseignant i ON i.enseignant_id = x.enseignant_id
                  AND i.deleted_at IS NULL AND i.annee_scolaire_id = v.annee_scolaire_id
                  AND i.jour = x.jour AND i.heure_debut < x.heure_fin AND x.heure_debut < i.heure_fin
                  AND daterange(i.date_debut, i.date_fin, '[]')
                      && daterange(v.date_debut, coalesce(v.date_fin, y.date_fin), '[]')
            WHERE x.version_id = $1 AND x.deleted_at IS NULL
            ORDER BY x.jour, 3, x.id"#,
        version
    )
    .fetch_all(&mut *cx)
    .await?;
    for i in indisponibles {
        a.bloquants.push(Conflit {
            nature: NatureConflit::Indisponibilite,
            jour: i.jour,
            heure_debut: i.debut,
            heure_fin: i.fin,
            seances: vec![SeanceId(i.id)],
            libelle: format!(
                "{} : {} est indisponible (cours de {})",
                quand(i.jour, i.debut, i.fin),
                i.enseignant,
                i.classe
            ),
        });
    }

    // Alertes : les heures du programme, attribution par attribution (même sans séance).
    let heures = sqlx::query!(
        r#"SELECT a.id, c.nom AS classe, m.libelle AS matiere,
                  (g.heures_semaine * 100)::int8 AS "attendues!",
                  coalesce((SELECT sum(extract(epoch FROM s.heure_fin - s.heure_debut)) / 36
                              FROM seance s WHERE s.version_id = $1 AND s.attribution_id = a.id
                               AND s.deleted_at IS NULL), 0)::int8 AS "placees!"
             FROM attribution a
             JOIN classe c ON c.id = a.classe_id AND c.deleted_at IS NULL
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             JOIN version_emploi_du_temps v ON v.id = $1
            WHERE a.annee_scolaire_id = v.annee_scolaire_id AND a.deleted_at IS NULL
              AND g.heures_semaine > 0
            ORDER BY c.nom, m.libelle"#,
        version
    )
    .fetch_all(&mut *cx)
    .await?;
    let h = |c: i64| {
        if c % 100 == 0 {
            format!("{} h", c / 100)
        } else {
            format!("{},{:02} h", c / 100, c % 100)
        }
    };
    for l in heures.into_iter().filter(|l| l.attendues != l.placees) {
        a.alertes.push(Alerte {
            nature: NatureAlerte::Heures,
            attribution: AttributionId(l.id),
            seance: None,
            libelle: format!(
                "{} — {} : {} placée(s) sur {} au programme",
                l.classe,
                l.matiere,
                h(l.placees),
                h(l.attendues)
            ),
        });
    }
    let hors_horaires = sqlx::query!(
        "SELECT x.id, x.attribution_id, x.jour, x.heure_debut, x.heure_fin, c.nom AS classe,
                m.libelle AS matiere
           FROM seance x
           JOIN creneau k ON k.id = x.creneau_debut_id
           JOIN classe c ON c.id = x.classe_id
           JOIN attribution a ON a.id = x.attribution_id
           JOIN programme g ON g.id = a.programme_id
           JOIN matiere m ON m.id = g.matiere_id
          WHERE x.version_id = $1 AND x.deleted_at IS NULL
            AND (k.grille_id IS DISTINCT FROM edt_grille_de(x.classe_id)
                 OR EXISTS (SELECT 1 FROM creneau p WHERE p.grille_id = k.grille_id AND p.jour = x.jour
                               AND p.deleted_at IS NULL AND p.type = 'pause'
                               AND p.heure_debut >= x.heure_debut AND p.heure_fin <= x.heure_fin))
          ORDER BY x.jour, x.heure_debut, x.id",
        version
    )
    .fetch_all(&mut *cx)
    .await?;
    for s in hors_horaires {
        a.alertes.push(Alerte {
            nature: NatureAlerte::Horaires,
            attribution: AttributionId(s.attribution_id),
            seance: Some(SeanceId(s.id)),
            libelle: format!(
                "{} — {} : {} n'est plus dans les horaires de la classe",
                s.classe,
                s.matiere,
                quand(s.jour, s.heure_debut, s.heure_fin)
            ),
        });
    }
    let salles = sqlx::query!(
        r#"SELECT x.id, x.attribution_id, c.nom AS classe, m.libelle AS matiere,
                  g.type_salle AS "type_attendu?", s.nom AS "salle?", s.type AS "type_salle?",
                  s.capacite AS "capacite?",
                  (SELECT count(*) FROM inscription i WHERE i.classe_id = c.id
                      AND i.statut = 'inscrit' AND i.deleted_at IS NULL) AS "effectif!"
             FROM seance x
             JOIN classe c ON c.id = x.classe_id
             JOIN attribution a ON a.id = x.attribution_id
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             LEFT JOIN salle s ON s.id = coalesce(x.salle_id, c.salle_id)
            WHERE x.version_id = $1 AND x.deleted_at IS NULL
            ORDER BY x.jour, x.heure_debut, x.id"#,
        version
    )
    .fetch_all(&mut *cx)
    .await?;
    for s in salles {
        if let Some(attendu) = &s.type_attendu
            && s.type_salle.as_ref() != Some(attendu)
        {
            a.alertes.push(Alerte {
                nature: NatureAlerte::TypeSalle,
                attribution: AttributionId(s.attribution_id),
                seance: Some(SeanceId(s.id)),
                libelle: format!(
                    "{} — {} : demande une salle « {attendu} »{}",
                    s.classe,
                    s.matiere,
                    s.salle
                        .as_deref()
                        .map(|n| format!(", placée en {n}"))
                        .unwrap_or_else(|| ", sans salle".into())
                ),
            });
        }
        if let Some(capacite) = s.capacite
            && s.effectif > i64::from(capacite)
        {
            a.alertes.push(Alerte {
                nature: NatureAlerte::Capacite,
                attribution: AttributionId(s.attribution_id),
                seance: Some(SeanceId(s.id)),
                libelle: format!(
                    "{} — {} : {} élèves pour {} places en {}",
                    s.classe,
                    s.matiere,
                    s.effectif,
                    capacite,
                    s.salle.as_deref().unwrap_or("?")
                ),
            });
        }
    }
    Ok(a)
}

/// Les conflits et alertes d'une version (lecture : gestion ou consultation de tout).
pub async fn conflits(
    pool: &PgPool,
    ctx: &Contexte,
    version: VersionEmploiDuTempsId,
) -> Result<Analyse, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(super::CONSULTER).is_err() {
        d.exiger(GERER)?;
    }
    sqlx::query_scalar!(
        "SELECT id FROM version_emploi_du_temps WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        version.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "version d'emploi du temps",
    })?;
    analyser(&mut cx, version.0).await
}

async fn conflits_de(
    cx: &mut PgConnection,
    version: Uuid,
    seance: SeanceId,
) -> Result<Vec<Conflit>, Erreur> {
    Ok(analyser(cx, version)
        .await?
        .bloquants
        .into_iter()
        .filter(|c| c.seances.contains(&seance))
        .collect())
}

/// Place une séance dans une version en préparation. Un conflit ne l'empêche pas (on arrange
/// à la main) : il est rendu tout de suite **[AMÉLIORATION]** et bloquera la publication.
pub async fn placer_seance(
    pool: &PgPool,
    ctx: &Contexte,
    version: VersionEmploiDuTempsId,
    attribution: AttributionId,
    place: &Place,
) -> Result<Placement, Erreur> {
    super::jour_valide(place.jour)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let v = version_verrouillee(&mut tx, ctx, version.0, None).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        exiger_preparation(&v)?;
        let a = sqlx::query!(
            "SELECT classe_id, enseignant_id FROM attribution
              WHERE id = $1 AND ecole_id = $2 AND annee_scolaire_id = $3 AND deleted_at IS NULL",
            attribution.0,
            ctx.ecole_id.0,
            v.annee
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "attribution",
        })?;
        let id = SeanceId::nouveau();
        // Les heures sont recopiées des créneaux par la base.
        sqlx::query!(
            "INSERT INTO seance (id, ecole_id, annee_scolaire_id, version_id, attribution_id,
                                 classe_id, enseignant_id, jour, creneau_debut_id, creneau_fin_id,
                                 heure_debut, heure_fin, salle_id, verrouillee, modifie_par,
                                 appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, '00:00', '00:01', $11, true, $12, $13)",
            id.0,
            ctx.ecole_id.0,
            v.annee,
            version.0,
            attribution.0,
            a.classe_id,
            a.enseignant_id,
            place.jour,
            place.creneau_debut.0,
            place.creneau_fin.unwrap_or(place.creneau_debut).0,
            place.salle.map(|s| s.0),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let conflits = conflits_de(&mut tx, version.0, id).await?;
        tx.commit().await?;
        Ok(Placement {
            seance: id,
            conflits,
        })
    })
    .await
}

async fn seance_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    seance: SeanceId,
) -> Result<Uuid, Erreur> {
    let version = sqlx::query_scalar!(
        "SELECT version_id FROM seance WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        seance.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "séance" })?;
    let v = version_verrouillee(cx, ctx, version, None).await?;
    annee_ouverte(cx, ctx, v.annee).await?;
    exiger_preparation(&v)?;
    sqlx::query_scalar!("SELECT id FROM seance WHERE id = $1 FOR UPDATE", seance.0)
        .fetch_one(&mut *cx)
        .await?;
    Ok(version)
}

/// Déplace une séance (jour, créneaux, salle) dans sa version en préparation ; elle devient
/// verrouillée (placée à la main).
pub async fn deplacer_seance(
    pool: &PgPool,
    ctx: &Contexte,
    seance: SeanceId,
    place: &Place,
) -> Result<Placement, Erreur> {
    super::jour_valide(place.jour)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let version = seance_verrouillee(&mut tx, ctx, seance).await?;
        sqlx::query!(
            "UPDATE seance SET jour = $2, creneau_debut_id = $3, creneau_fin_id = $4, salle_id = $5,
                    verrouillee = true, modifie_par = $6, appareil_id = $7
              WHERE id = $1",
            seance.0,
            place.jour,
            place.creneau_debut.0,
            place.creneau_fin.unwrap_or(place.creneau_debut).0,
            place.salle.map(|s| s.0),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let conflits = conflits_de(&mut tx, version, seance).await?;
        tx.commit().await?;
        Ok(Placement { seance, conflits })
    })
    .await
}

pub async fn retirer_seance(pool: &PgPool, ctx: &Contexte, seance: SeanceId) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        seance_verrouillee(&mut tx, ctx, seance).await?;
        sqlx::query!(
            "UPDATE seance SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
            seance.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Verrouille (ou libère) une séance contre une nouvelle génération automatique.
pub async fn verrouiller_seance(
    pool: &PgPool,
    ctx: &Contexte,
    seance: SeanceId,
    verrouillee: bool,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        seance_verrouillee(&mut tx, ctx, seance).await?;
        sqlx::query!(
            "UPDATE seance SET verrouillee = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
            seance.0,
            verrouillee,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
