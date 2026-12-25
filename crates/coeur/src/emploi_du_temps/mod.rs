//! Emploi du temps (M9 ; section 14 de la référence, D98 à D106 ; D-049). Les horaires de
//! l'école (grilles et créneaux), la semaine type en versions datées (une version publiée ne
//! change jamais), les séances, les conflits, les indisponibilités et les avis des enseignants.

pub mod enseignants;
pub mod generation;
pub mod jour;
pub mod lecture;
pub mod seances;

use domaine::enums::{StatutVersionEdt, TypeCreneau};
use domaine::id::{AnneeScolaireId, CreneauId, GrilleHoraireId, VersionEmploiDuTempsId};
use domaine::valeurs::Texte;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

pub const GERER: &str = "emploi_du_temps.gerer";
pub const CONSULTER: &str = "emploi_du_temps.consulter";
pub const CONSULTER_SIENNES: &str = "emploi_du_temps.consulter_siennes";

/// 1 = lundi … 7 = dimanche (D175).
pub fn nom_du_jour(jour: i16) -> &'static str {
    match jour {
        1 => "lundi",
        2 => "mardi",
        3 => "mercredi",
        4 => "jeudi",
        5 => "vendredi",
        6 => "samedi",
        _ => "dimanche",
    }
}

pub(crate) fn heure(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

fn jour_valide(jour: i16) -> Result<(), Erreur> {
    if (1..=7).contains(&jour) {
        Ok(())
    } else {
        Err(Erreur::validation(
            "JOUR_INVALIDE",
            "Un jour va de 1 (lundi) à 7 (dimanche).",
        ))
    }
}

// --- Grilles et créneaux ---------------------------------------------------------------------

/// Un créneau, posé d'un coup sur plusieurs jours aux mêmes heures **[AMÉLIORATION]**.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeCreneau {
    pub jours: Vec<i16>,
    pub heure_debut: Time,
    pub heure_fin: Time,
    #[serde(default = "cours")]
    pub type_creneau: TypeCreneau,
    #[serde(default)]
    pub libelle: Option<String>,
}

fn cours() -> TypeCreneau {
    TypeCreneau::Cours
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeGrille {
    pub annee: AnneeScolaireId,
    /// Code du cycle ; vide : les horaires de toute l'école.
    #[serde(default)]
    pub cycle: Option<String>,
    pub libelle: String,
    #[serde(default)]
    pub creneaux: Vec<DemandeCreneau>,
}

async fn ecrire_creneaux(
    tx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    grille: Uuid,
    creneaux: &[DemandeCreneau],
) -> Result<Vec<CreneauId>, Erreur> {
    let mut ids = Vec::new();
    for c in creneaux {
        if c.jours.is_empty() {
            return Err(Erreur::validation(
                "JOUR_INVALIDE",
                "Un créneau se pose sur au moins un jour.",
            ));
        }
        if c.heure_fin <= c.heure_debut {
            return Err(Erreur::validation(
                "HEURES_INCOHERENTES",
                "Un créneau finit après l'heure où il commence.",
            ));
        }
        let libelle = c
            .libelle
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty());
        for &jour in &c.jours {
            jour_valide(jour)?;
            let id = CreneauId::nouveau();
            sqlx::query!(
                "INSERT INTO creneau (id, ecole_id, annee_scolaire_id, grille_id, jour, heure_debut,
                                      heure_fin, type, libelle, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                id.0,
                ctx.ecole_id.0,
                annee,
                grille,
                jour,
                c.heure_debut,
                c.heure_fin,
                c.type_creneau.as_str(),
                libelle,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Les horaires d'une année, pour l'école ou pour un de ses cycles (D98) ; une classe prend
/// la grille de son cycle, sinon celle de l'école.
pub async fn creer_grille(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeGrille,
) -> Result<GrilleHoraireId, Erreur> {
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let cycle = match d.cycle.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            None => None,
            Some(code) => Some(
                sqlx::query_scalar!(
                    "SELECT id FROM cycle WHERE code = $1 AND deleted_at IS NULL",
                    code
                )
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| inconnu("CYCLE_INCONNU", "Cycle", code))?,
            ),
        };
        let id = GrilleHoraireId::nouveau();
        sqlx::query!(
            "INSERT INTO grille_horaire (id, ecole_id, annee_scolaire_id, cycle_id, libelle,
                                         modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            id.0,
            ctx.ecole_id.0,
            d.annee.0,
            cycle,
            libelle.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        ecrire_creneaux(&mut tx, ctx, d.annee.0, id.0, &d.creneaux).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

async fn grille_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    grille: Uuid,
) -> Result<Uuid, Erreur> {
    sqlx::query_scalar!(
        "SELECT annee_scolaire_id FROM grille_horaire
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        grille,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "grille horaire",
    })
}

pub async fn ajouter_creneaux(
    pool: &PgPool,
    ctx: &Contexte,
    grille: GrilleHoraireId,
    creneaux: &[DemandeCreneau],
) -> Result<Vec<CreneauId>, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let annee = grille_verrouillee(&mut tx, ctx, grille.0).await?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let ids = ecrire_creneaux(&mut tx, ctx, annee, grille.0, creneaux).await?;
        tx.commit().await?;
        Ok(ids)
    })
    .await
}

/// Retire un créneau qu'aucune séance n'occupe (`CRENEAU_UTILISE` sinon).
pub async fn retirer_creneau(
    pool: &PgPool,
    ctx: &Contexte,
    creneau: CreneauId,
) -> Result<(), Erreur> {
    retirer_creneaux(pool, ctx, &[creneau]).await
}

/// Retire plusieurs créneaux d'un coup (la même heure sur toute la semaine) : tous ou aucun.
pub async fn retirer_creneaux(
    pool: &PgPool,
    ctx: &Contexte,
    creneaux: &[CreneauId],
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        for creneau in creneaux {
            let grille = sqlx::query_scalar!(
                "SELECT grille_id FROM creneau WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
                creneau.0,
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Erreur::Introuvable { entite: "créneau" })?;
            let annee = grille_verrouillee(&mut tx, ctx, grille).await?;
            annee_ouverte(&mut tx, ctx, annee).await?;
            sqlx::query!(
                "UPDATE creneau SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
                creneau.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Reprend les grilles de l'année précédente de l'école, avec leurs créneaux, pour chaque
/// cycle (ou l'école) qui n'en a pas encore cette année. Renvoie le nombre de grilles reprises.
pub async fn reconduire_grilles(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<u32, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let a = annee_ouverte(&mut tx, ctx, annee.0).await?;
        let grilles = sqlx::query!(
            "SELECT g.id, g.cycle_id, g.libelle FROM grille_horaire g
               JOIN annee_scolaire y ON y.id = g.annee_scolaire_id
              WHERE g.ecole_id = $1 AND g.deleted_at IS NULL
                AND y.id = (SELECT id FROM annee_scolaire WHERE ecole_id = $1 AND deleted_at IS NULL
                               AND date_fin < $2 ORDER BY date_fin DESC LIMIT 1)
                AND NOT EXISTS (SELECT 1 FROM grille_horaire x
                                 WHERE x.annee_scolaire_id = $3 AND x.deleted_at IS NULL
                                   AND x.cycle_id IS NOT DISTINCT FROM g.cycle_id)
              ORDER BY g.cycle_id NULLS FIRST",
            ctx.ecole_id.0,
            a.debut,
            annee.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let repos: Vec<i16> = sqlx::query_scalar!(
            r#"SELECT jours_de_repos AS "j!" FROM annee_scolaire WHERE id = $1"#,
            annee.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let mut reprises = 0;
        for g in grilles {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO grille_horaire (id, ecole_id, annee_scolaire_id, cycle_id, libelle,
                                             modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                id,
                ctx.ecole_id.0,
                annee.0,
                g.cycle_id,
                g.libelle,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            // Les jours devenus jours de repos ne sont pas repris.
            sqlx::query!(
                "INSERT INTO creneau (id, ecole_id, annee_scolaire_id, grille_id, jour, heure_debut,
                                      heure_fin, type, libelle, modifie_par, appareil_id)
                 SELECT gen_random_uuid(), ecole_id, $2, $3, jour, heure_debut, heure_fin, type,
                        libelle, $4, $5
                   FROM creneau WHERE grille_id = $1 AND deleted_at IS NULL AND jour <> ALL ($6)",
                g.id,
                annee.0,
                id,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0,
                &repos
            )
            .execute(&mut *tx)
            .await?;
            reprises += 1;
        }
        tx.commit().await?;
        Ok(reprises)
    })
    .await
}

// --- Versions ----------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeVersion {
    pub annee: AnneeScolaireId,
    pub libelle: String,
    /// Le premier jour où elle vaudra, une fois publiée.
    pub date_debut: Date,
    /// La version de départ : ses séances sont recopiées (l'enseignant actuel de chaque
    /// attribution) ; le motif du changement est alors exigé.
    #[serde(default)]
    pub copier_de: Option<VersionEmploiDuTempsId>,
    #[serde(default)]
    pub motif: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NouvelleVersion {
    pub id: VersionEmploiDuTempsId,
    pub seances_copiees: u64,
    /// Séances d'attributions retirées depuis, non reprises.
    pub seances_ecartees: i64,
}

pub async fn creer_version(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeVersion,
) -> Result<NouvelleVersion, Erreur> {
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    let motif = d
        .motif
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned);
    if d.copier_de.is_some() && motif.is_none() {
        return Err(Erreur::validation(
            "MOTIF_REQUIS",
            "Dire pourquoi l'emploi du temps change.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        if let Some(source) = d.copier_de {
            sqlx::query_scalar!(
                "SELECT id FROM version_emploi_du_temps
                  WHERE id = $1 AND ecole_id = $2 AND annee_scolaire_id = $3 AND deleted_at IS NULL",
                source.0,
                ctx.ecole_id.0,
                d.annee.0
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Erreur::Introuvable {
                entite: "version d'emploi du temps",
            })?;
        }
        let id = VersionEmploiDuTempsId::nouveau();
        sqlx::query!(
            "INSERT INTO version_emploi_du_temps (id, ecole_id, annee_scolaire_id, libelle,
                                                  date_debut, version_precedente_id,
                                                  motif_changement, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            id.0,
            ctx.ecole_id.0,
            d.annee.0,
            libelle.as_str(),
            d.date_debut,
            d.copier_de.map(|v| v.0),
            motif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let (copiees, ecartees) = match d.copier_de {
            None => (0, 0),
            Some(source) => {
                let copiees = sqlx::query!(
                    "INSERT INTO seance (id, ecole_id, annee_scolaire_id, version_id, attribution_id,
                                         classe_id, enseignant_id, jour, creneau_debut_id,
                                         creneau_fin_id, heure_debut, heure_fin, salle_id,
                                         verrouillee, modifie_par, appareil_id)
                     SELECT gen_random_uuid(), s.ecole_id, s.annee_scolaire_id, $2, s.attribution_id,
                            s.classe_id, a.enseignant_id, s.jour, s.creneau_debut_id,
                            s.creneau_fin_id, s.heure_debut, s.heure_fin, s.salle_id,
                            s.verrouillee, $3, $4
                       FROM seance s JOIN attribution a ON a.id = s.attribution_id
                                     AND a.deleted_at IS NULL
                      WHERE s.version_id = $1 AND s.deleted_at IS NULL",
                    source.0,
                    id.0,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?
                .rows_affected();
                let ecartees = sqlx::query_scalar!(
                    r#"SELECT count(*) AS "n!" FROM seance s JOIN attribution a ON a.id = s.attribution_id
                        WHERE s.version_id = $1 AND s.deleted_at IS NULL AND a.deleted_at IS NOT NULL"#,
                    source.0
                )
                .fetch_one(&mut *tx)
                .await?;
                (copiees, ecartees)
            }
        };
        tx.commit().await?;
        Ok(NouvelleVersion {
            id,
            seances_copiees: copiees,
            seances_ecartees: ecartees,
        })
    })
    .await
}

pub(crate) struct VersionLue {
    pub annee: Uuid,
    pub statut: StatutVersionEdt,
    pub date_debut: Date,
}

pub(crate) async fn version_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: Uuid,
    version: Option<i64>,
) -> Result<VersionLue, Erreur> {
    let v = sqlx::query!(
        "SELECT annee_scolaire_id, statut, date_debut, version FROM version_emploi_du_temps
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        id,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "version d'emploi du temps",
    })?;
    if version.is_some_and(|n| n != v.version) {
        return Err(Erreur::modifiee_entre_temps());
    }
    Ok(VersionLue {
        annee: v.annee_scolaire_id,
        statut: v.statut.parse()?,
        date_debut: v.date_debut,
    })
}

pub(crate) fn exiger_preparation(v: &VersionLue) -> Result<(), Erreur> {
    match v.statut {
        StatutVersionEdt::Brouillon | StatutVersionEdt::EnConsultation => Ok(()),
        _ => Err(Erreur::metier(
            "VERSION_FIGEE",
            "Cette version est publiée : elle ne change plus. Créer une nouvelle version à partir d'elle.",
        )),
    }
}

async fn changer_statut(
    tx: &mut PgConnection,
    ctx: &Contexte,
    id: Uuid,
    statut: StatutVersionEdt,
) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        "UPDATE version_emploi_du_temps SET statut = $2, modifie_par = $3, appareil_id = $4
          WHERE id = $1 RETURNING version",
        id,
        statut.as_str(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *tx)
    .await?)
}

/// Soumet la version aux enseignants (ils voient leurs séances et donnent leur avis), ou la
/// reprend en brouillon (`en_consultation = false`).
pub async fn consulter_enseignants(
    pool: &PgPool,
    ctx: &Contexte,
    id: VersionEmploiDuTempsId,
    version: i64,
    en_consultation: bool,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let v = version_verrouillee(&mut tx, ctx, id.0, Some(version)).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        exiger_preparation(&v)?;
        let cible = if en_consultation {
            StatutVersionEdt::EnConsultation
        } else {
            StatutVersionEdt::Brouillon
        };
        let n = changer_statut(&mut tx, ctx, id.0, cible).await?;
        tx.commit().await?;
        Ok(n)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
pub struct Publication {
    pub version: i64,
    /// La version qui valait jusque-là, désormais close la veille.
    pub remplacee: Option<VersionEmploiDuTempsId>,
    /// Les alertes qui n'empêchent pas de publier (heures, salles).
    pub alertes: Vec<seances::Alerte>,
}

/// Publie la version à sa date de début : refusé s'il reste un conflit bloquant ; la version
/// publiée qui valait passe « remplacée », close la veille.
pub async fn publier_version(
    pool: &PgPool,
    ctx: &Contexte,
    id: VersionEmploiDuTempsId,
    version: i64,
) -> Result<Publication, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        // Une publication à la fois dans l'année : l'année se lit verrouillée.
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM version_emploi_du_temps WHERE id = $1 AND ecole_id = $2",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "version d'emploi du temps",
        })?;
        sqlx::query_scalar!(
            "SELECT id FROM annee_scolaire WHERE id = $1 FOR UPDATE",
            annee
        )
        .fetch_one(&mut *tx)
        .await?;
        let v = version_verrouillee(&mut tx, ctx, id.0, Some(version)).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        exiger_preparation(&v)?;
        let analyse = seances::analyser(&mut tx, id.0).await?;
        if let Some(c) = analyse.bloquants.first() {
            return Err(Erreur::metier(
                "CONFLITS_BLOQUANTS",
                format!(
                    "{} conflit(s) à régler avant de publier, dont : {}",
                    analyse.bloquants.len(),
                    c.libelle
                ),
            ));
        }
        let precedente = sqlx::query!(
            "SELECT id, date_debut FROM version_emploi_du_temps
              WHERE annee_scolaire_id = $1 AND statut = 'publiee' AND deleted_at IS NULL
              FOR UPDATE",
            v.annee
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(p) = &precedente {
            if p.date_debut >= v.date_debut {
                return Err(Erreur::metier(
                    "VERSION_AVANT_PRECEDENTE",
                    "La nouvelle version commence après celle qu'elle remplace : changer sa date de début.",
                ));
            }
            sqlx::query!(
                "UPDATE version_emploi_du_temps SET statut = 'remplacee', date_fin = $2,
                        modifie_par = $3, appareil_id = $4
                  WHERE id = $1",
                p.id,
                v.date_debut - Duration::days(1),
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        let n = sqlx::query_scalar!(
            "UPDATE version_emploi_du_temps SET statut = 'publiee', publiee_par = $2,
                    publiee_le = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1 RETURNING version",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Publication {
            version: n,
            remplacee: precedente.map(|p| VersionEmploiDuTempsId(p.id)),
            alertes: analyse.alertes,
        })
    })
    .await
}

/// Retire une version encore en préparation, avec ses séances.
pub async fn retirer_version(
    pool: &PgPool,
    ctx: &Contexte,
    id: VersionEmploiDuTempsId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let v = version_verrouillee(&mut tx, ctx, id.0, Some(version)).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        exiger_preparation(&v)?;
        sqlx::query!(
            "UPDATE seance SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE version_id = $1 AND deleted_at IS NULL",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE version_emploi_du_temps SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            id.0,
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
