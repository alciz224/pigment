//! Emploi du temps (M9 ; section 14 de la référence, D98 à D106 ; D-049). Les horaires de
//! l'école (grilles et créneaux), la semaine type en versions datées (une version publiée ne
//! change jamais), les séances, les conflits, les indisponibilités et les avis des enseignants.

pub mod enseignants;
pub mod generation;
pub mod jour;
pub mod lecture;
pub mod seances;

use domaine::enums::{StatutVersionEdt, TypeCreneau};
use domaine::id::{AnneeScolaireId, ClasseId, CreneauId, GrilleHoraireId, VersionEmploiDuTempsId};
use domaine::valeurs::Texte;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::assiduite::date_fr;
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

/// Ce qui suit un horaire. Pour une classe, le plus précis l'emporte : elle-même, puis son
/// niveau, puis son cycle, puis l'horaire de l'école (D-080).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "genre", rename_all = "snake_case", deny_unknown_fields)]
pub enum CibleGrille {
    Cycle { code: String },
    Niveau { code: String },
    Classe { classe: ClasseId },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeGrille {
    pub annee: AnneeScolaireId,
    /// Qui suit cet horaire ; vide : toute l'école.
    #[serde(default)]
    pub cibles: Vec<CibleGrille>,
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

/// Ce que devient ce qui est déjà placé quand des classes changent d'horaires.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SuiteHoraires {
    /// Séances de versions en préparation passées aux nouvelles heures, à la même place dans
    /// la journée (le premier cours reste le premier cours).
    pub deplacees: u64,
    /// Séances de versions en préparation sans heure équivalente : à déplacer à la main.
    pub sans_place: i64,
    /// Séances de la version publiée, qui ne change jamais : elle garde ses anciennes heures.
    pub publiees: i64,
}

/// Une cible en clair : (cycle, niveau, classe), un seul renseigné.
async fn cible_resolue(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    c: &CibleGrille,
) -> Result<(Option<Uuid>, Option<Uuid>, Option<Uuid>), Erreur> {
    Ok(match c {
        CibleGrille::Cycle { code } => {
            let id = sqlx::query_scalar!(
                "SELECT c.id FROM cycle c JOIN ecole_cycle e ON e.cycle_id = c.id
                    AND e.ecole_id = $2 AND e.deleted_at IS NULL
                  WHERE c.code = $1 AND c.deleted_at IS NULL",
                code.trim(),
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or_else(|| inconnu("CYCLE_INCONNU", "Cycle", code))?;
            (Some(id), None, None)
        }
        CibleGrille::Niveau { code } => {
            let id = sqlx::query_scalar!(
                "SELECT n.id FROM niveau n JOIN ecole_cycle e ON e.cycle_id = n.cycle_id
                    AND e.ecole_id = $2 AND e.deleted_at IS NULL
                  WHERE n.code = $1 AND n.deleted_at IS NULL",
                code.trim(),
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or_else(|| inconnu("NIVEAU_INCONNU", "Niveau", code))?;
            (None, Some(id), None)
        }
        CibleGrille::Classe { classe } => {
            let id = sqlx::query_scalar!(
                "SELECT id FROM classe WHERE id = $1 AND ecole_id = $2 AND annee_scolaire_id = $3
                    AND deleted_at IS NULL",
                classe.0,
                ctx.ecole_id.0,
                annee
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or(Erreur::Introuvable { entite: "classe" })?;
            (None, None, Some(id))
        }
    })
}

/// Fait suivre l'horaire par ces cibles ; celles qui en suivaient un autre le quittent.
async fn ecrire_cibles(
    tx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    grille: Uuid,
    cibles: &[CibleGrille],
) -> Result<(), Erreur> {
    for c in cibles {
        let (cycle, niveau, classe) = cible_resolue(tx, ctx, annee, c).await?;
        sqlx::query!(
            "UPDATE grille_cible SET deleted_at = now(), modifie_par = $5, appareil_id = $6
              WHERE annee_scolaire_id = $1 AND deleted_at IS NULL
                AND (cycle_id = $2 OR niveau_id = $3 OR classe_id = $4)",
            annee,
            cycle,
            niveau,
            classe,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "INSERT INTO grille_cible (id, ecole_id, annee_scolaire_id, grille_id, cycle_id,
                                       niveau_id, classe_id, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee,
            grille,
            cycle,
            niveau,
            classe,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Après un changement d'horaires : les versions en préparation suivent, à la même place dans
/// la journée ; la version publiée ne bouge pas (D101).
async fn realigner(
    tx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<SuiteHoraires, Erreur> {
    let deplacees = sqlx::query!(
        "UPDATE seance s SET creneau_debut_id = x.nouveau_debut, creneau_fin_id = x.nouveau_fin,
                modifie_par = $2, appareil_id = $3
           FROM (SELECT z.id, e.nouveau_debut, e.nouveau_fin
                   FROM seance z
                   JOIN version_emploi_du_temps v ON v.id = z.version_id AND v.deleted_at IS NULL
                                                 AND v.statut IN ('brouillon', 'en_consultation')
                   CROSS JOIN LATERAL edt_creneaux_equivalents(z.creneau_debut_id, z.creneau_fin_id,
                                                               z.classe_id) e
                  WHERE z.annee_scolaire_id = $1 AND z.deleted_at IS NULL
                    AND e.nouveau_debut <> z.creneau_debut_id) x
          WHERE s.id = x.id",
        annee,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let restes = sqlx::query!(
        r#"SELECT count(*) FILTER (WHERE v.statut IN ('brouillon', 'en_consultation')) AS "sans_place!",
                  count(*) FILTER (WHERE v.statut = 'publiee') AS "publiees!"
             FROM seance s
             JOIN version_emploi_du_temps v ON v.id = s.version_id AND v.deleted_at IS NULL
             JOIN creneau k ON k.id = s.creneau_debut_id
            WHERE s.annee_scolaire_id = $1 AND s.deleted_at IS NULL
              AND k.grille_id IS DISTINCT FROM edt_grille_de(s.classe_id)"#,
        annee
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(SuiteHoraires {
        deplacees,
        sans_place: restes.sans_place,
        publiees: restes.publiees,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NouvelleGrille {
    pub id: GrilleHoraireId,
    pub suite: SuiteHoraires,
}

/// Les horaires d'une année, pour toute l'école, ou pour des cycles, des niveaux et des classes
/// qui les partagent (D98, D-080).
pub async fn creer_grille(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeGrille,
) -> Result<NouvelleGrille, Erreur> {
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let id = GrilleHoraireId::nouveau();
        sqlx::query!(
            "INSERT INTO grille_horaire (id, ecole_id, annee_scolaire_id, toute_l_ecole, libelle,
                                         modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            id.0,
            ctx.ecole_id.0,
            d.annee.0,
            d.cibles.is_empty(),
            libelle.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        ecrire_creneaux(&mut tx, ctx, d.annee.0, id.0, &d.creneaux).await?;
        ecrire_cibles(&mut tx, ctx, d.annee.0, id.0, &d.cibles).await?;
        let suite = realigner(&mut tx, ctx, d.annee.0).await?;
        tx.commit().await?;
        Ok(NouvelleGrille { id, suite })
    })
    .await
}

/// L'horaire de l'école vaut pour toutes les classes qui n'en suivent pas d'autre : il n'a pas
/// de liste, et ne se retire pas.
async fn exiger_horaire_particulier(cx: &mut PgConnection, grille: Uuid) -> Result<(), Erreur> {
    if sqlx::query_scalar!(
        "SELECT toute_l_ecole FROM grille_horaire WHERE id = $1",
        grille
    )
    .fetch_one(&mut *cx)
    .await?
    {
        return Err(Erreur::metier(
            "HORAIRE_DE_L_ECOLE",
            "Ces horaires sont ceux de l'école : ils valent pour toutes les classes qui n'en suivent pas d'autres.",
        ));
    }
    Ok(())
}

async fn liberer_cibles(tx: &mut PgConnection, ctx: &Contexte, grille: Uuid) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE grille_cible SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE grille_id = $1 AND deleted_at IS NULL",
        grille,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Change qui suit un horaire (la liste entière) ; ce qui en sort revient au suivant dans
/// l'ordre : niveau, cycle, école.
pub async fn changer_cibles(
    pool: &PgPool,
    ctx: &Contexte,
    grille: GrilleHoraireId,
    cibles: &[CibleGrille],
) -> Result<SuiteHoraires, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let annee = grille_verrouillee(&mut tx, ctx, grille.0).await?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        exiger_horaire_particulier(&mut tx, grille.0).await?;
        liberer_cibles(&mut tx, ctx, grille.0).await?;
        ecrire_cibles(&mut tx, ctx, annee, grille.0, cibles).await?;
        let suite = realigner(&mut tx, ctx, annee).await?;
        tx.commit().await?;
        Ok(suite)
    })
    .await
}

/// Retire un horaire particulier : ses classes reviennent au suivant. Les créneaux qu'une
/// séance occupe encore restent en base, l'historique aussi.
pub async fn retirer_grille(
    pool: &PgPool,
    ctx: &Contexte,
    grille: GrilleHoraireId,
) -> Result<SuiteHoraires, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let annee = grille_verrouillee(&mut tx, ctx, grille.0).await?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        exiger_horaire_particulier(&mut tx, grille.0).await?;
        liberer_cibles(&mut tx, ctx, grille.0).await?;
        let suite = realigner(&mut tx, ctx, annee).await?;
        sqlx::query!(
            "UPDATE grille_horaire SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
            grille.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(suite)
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

/// Reprend les horaires de l'année précédente, avec leurs créneaux et ceux qui les suivent
/// (les classes par leur nom) : celui de l'école s'il manque, les autres s'il n'y en a pas déjà
/// un du même nom. Ce qui suit déjà un horaire cette année n'en change pas. Renvoie le nombre
/// d'horaires repris.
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
            "SELECT g.id, g.toute_l_ecole, g.libelle FROM grille_horaire g
               JOIN annee_scolaire y ON y.id = g.annee_scolaire_id
              WHERE g.ecole_id = $1 AND g.deleted_at IS NULL
                AND y.id = (SELECT id FROM annee_scolaire WHERE ecole_id = $1 AND deleted_at IS NULL
                               AND date_fin < $2 ORDER BY date_fin DESC LIMIT 1)
                AND NOT EXISTS (SELECT 1 FROM grille_horaire x
                                 WHERE x.annee_scolaire_id = $3 AND x.deleted_at IS NULL
                                   AND ((g.toute_l_ecole AND x.toute_l_ecole)
                                     OR (NOT g.toute_l_ecole AND NOT x.toute_l_ecole
                                         AND lower(x.libelle) = lower(g.libelle))))
              ORDER BY g.toute_l_ecole DESC, g.created_at, g.id",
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
                "INSERT INTO grille_horaire (id, ecole_id, annee_scolaire_id, toute_l_ecole, libelle,
                                             modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                id,
                ctx.ecole_id.0,
                annee.0,
                g.toute_l_ecole,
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
            sqlx::query!(
                "INSERT INTO grille_cible (id, ecole_id, annee_scolaire_id, grille_id, cycle_id,
                                           niveau_id, classe_id, modifie_par, appareil_id)
                 SELECT gen_random_uuid(), t.ecole_id, $2, $3, t.cycle_id, t.niveau_id, n.id, $4, $5
                   FROM grille_cible t
                   LEFT JOIN classe c ON c.id = t.classe_id
                   LEFT JOIN classe n ON n.annee_scolaire_id = $2 AND n.deleted_at IS NULL
                                     AND lower(n.nom) = lower(c.nom)
                   LEFT JOIN ecole_cycle ec ON ec.ecole_id = t.ecole_id AND ec.cycle_id = t.cycle_id
                  WHERE t.grille_id = $1 AND t.deleted_at IS NULL
                    AND (t.classe_id IS NULL OR n.id IS NOT NULL)
                    AND (t.cycle_id IS NULL OR ec.deleted_at IS NULL)
                 ON CONFLICT DO NOTHING",
                g.id,
                annee.0,
                id,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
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
    /// Séances sans heure équivalente dans les horaires actuels de leur classe, non reprises.
    pub seances_sans_horaire: i64,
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
        // Une classe qui a changé d'horaires depuis : ses séances prennent les nouvelles heures.
        let (copiees, ecartees, sans_horaire) = match d.copier_de {
            None => (0, 0, 0),
            Some(source) => {
                let copiees = sqlx::query!(
                    "INSERT INTO seance (id, ecole_id, annee_scolaire_id, version_id, attribution_id,
                                         classe_id, enseignant_id, jour, creneau_debut_id,
                                         creneau_fin_id, heure_debut, heure_fin, salle_id,
                                         verrouillee, modifie_par, appareil_id)
                     SELECT gen_random_uuid(), s.ecole_id, s.annee_scolaire_id, $2, s.attribution_id,
                            s.classe_id, a.enseignant_id, s.jour, e.nouveau_debut,
                            e.nouveau_fin, s.heure_debut, s.heure_fin,
                            -- Une salle retirée depuis : celle de la classe.
                            (SELECT x.id FROM salle x
                              WHERE x.id = s.salle_id AND x.deleted_at IS NULL),
                            s.verrouillee, $3, $4
                       FROM seance s JOIN attribution a ON a.id = s.attribution_id
                                     AND a.deleted_at IS NULL
                       CROSS JOIN LATERAL edt_creneaux_equivalents(s.creneau_debut_id,
                                                                   s.creneau_fin_id, s.classe_id) e
                      WHERE s.version_id = $1 AND s.deleted_at IS NULL
                        AND e.nouveau_debut IS NOT NULL",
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
                let total = sqlx::query_scalar!(
                    r#"SELECT count(*) AS "n!" FROM seance WHERE version_id = $1 AND deleted_at IS NULL"#,
                    source.0
                )
                .fetch_one(&mut *tx)
                .await?;
                (copiees, ecartees, total - ecartees - copiees as i64)
            }
        };
        tx.commit().await?;
        Ok(NouvelleVersion {
            id,
            seances_copiees: copiees,
            seances_ecartees: ecartees,
            seances_sans_horaire: sans_horaire,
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
        if en_consultation && seances_de(&mut tx, id.0).await? == 0 {
            return Err(version_vide());
        }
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

/// Change le nom et le premier jour d'une version en préparation.
pub async fn modifier_version(
    pool: &PgPool,
    ctx: &Contexte,
    id: VersionEmploiDuTempsId,
    version: i64,
    libelle: &str,
    date_debut: Date,
) -> Result<i64, Erreur> {
    let libelle = Texte::nouveau("libellé", libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let v = version_verrouillee(&mut tx, ctx, id.0, Some(version)).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        exiger_preparation(&v)?;
        let n = sqlx::query_scalar!(
            "UPDATE version_emploi_du_temps SET libelle = $2, date_debut = $3, modifie_par = $4,
                    appareil_id = $5
              WHERE id = $1 RETURNING version",
            id.0,
            libelle.as_str(),
            date_debut,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(n)
    })
    .await
}

async fn seances_de(cx: &mut PgConnection, version: Uuid) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM seance WHERE version_id = $1 AND deleted_at IS NULL"#,
        version
    )
    .fetch_one(&mut *cx)
    .await?)
}

fn version_vide() -> Erreur {
    Erreur::metier(
        "VERSION_VIDE",
        "Aucun cours n'est placé dans cette semaine : la remplir d'abord.",
    )
}

/// La version publiée la plus récente de l'année : celle qu'une publication remplace.
pub(crate) struct Precedente {
    pub id: Uuid,
    pub libelle: String,
    pub date_debut: Date,
}

pub(crate) async fn precedente(
    cx: &mut PgConnection,
    annee: Uuid,
) -> Result<Option<Precedente>, Erreur> {
    Ok(sqlx::query_as!(
        Precedente,
        "SELECT id, libelle, date_debut FROM version_emploi_du_temps
          WHERE annee_scolaire_id = $1 AND statut = 'publiee' AND deleted_at IS NULL",
        annee
    )
    .fetch_optional(&mut *cx)
    .await?)
}

/// Ce qui empêche de publier : le service le refuse, l'écran le montre d'avance (même règle).
pub(crate) fn obstacle(
    bloquants: &[seances::Conflit],
    seances: i64,
    date_debut: Date,
    precedente: Option<&Precedente>,
) -> Option<Erreur> {
    if seances == 0 {
        return Some(version_vide());
    }
    if let Some(c) = bloquants.first() {
        return Some(Erreur::metier(
            "CONFLITS_BLOQUANTS",
            format!(
                "{} conflit(s) à régler avant de publier, dont : {}",
                bloquants.len(),
                c.libelle
            ),
        ));
    }
    precedente
        .filter(|p| p.date_debut >= date_debut)
        .map(|p| {
            Erreur::metier(
                "VERSION_AVANT_PRECEDENTE",
                format!(
                    "« {} » est publiée dès le {} : celle-ci doit commencer après. Changer sa date de début.",
                    p.libelle,
                    date_fr(p.date_debut)
                ),
            )
        })
}

/// Les changements du jour de la version `precedente` que la nouvelle, dès `date_debut`, rend
/// sans objet (D-050 : une séance change à une date où sa version vaut). Une séance déplacée
/// **avant** cette date a eu, ou aura, lieu : elle reste.
pub(crate) async fn changements_sans_objet(
    cx: &mut PgConnection,
    precedente: Uuid,
    date_debut: Date,
) -> Result<Vec<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT m.id FROM modification_seance m JOIN seance s ON s.id = m.seance_id
          WHERE s.version_id = $1 AND m.deleted_at IS NULL AND m.date >= $2
            AND (m.type <> 'deplacement' OR m.nouvelle_date >= $2)
          ORDER BY m.date, m.id",
        precedente,
        date_debut
    )
    .fetch_all(&mut *cx)
    .await?)
}

#[derive(Debug, Clone, Serialize)]
pub struct Publication {
    pub version: i64,
    /// La version qui valait jusque-là, désormais close la veille.
    pub remplacee: Option<VersionEmploiDuTempsId>,
    /// Les alertes qui n'empêchent pas de publier (heures, salles).
    pub alertes: Vec<seances::Alerte>,
    /// Les changements du jour notés sur la version précédente après cette date : retirés.
    pub changements_retires: i64,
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
        let precedente = precedente(&mut tx, v.annee).await?;
        let seances = seances_de(&mut tx, id.0).await?;
        if let Some(refus) = obstacle(
            &analyse.bloquants,
            seances,
            v.date_debut,
            precedente.as_ref(),
        ) {
            return Err(refus);
        }
        let mut changements_retires = 0;
        if let Some(p) = &precedente {
            let retires = changements_sans_objet(&mut tx, p.id, v.date_debut).await?;
            changements_retires = retires.len() as i64;
            sqlx::query!(
                "UPDATE modification_seance SET deleted_at = now(), modifie_par = $2, appareil_id = $3
                  WHERE id = ANY($1)",
                &retires,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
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
            changements_retires,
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
