//! Lire l'emploi du temps : les versions de l'année, la semaine type d'une classe, d'un
//! enseignant ou d'une salle, les grilles horaires.

use domaine::enums::{StatutVersionEdt, TypeCreneau};
use domaine::id::{
    AnneeScolaireId, AttributionId, ClasseId, CreneauId, EnseignantId, GrilleHoraireId, SalleId,
    SeanceId, VersionEmploiDuTempsId,
};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::{Date, Time};
use uuid::Uuid;

use super::enseignants::ma_fiche;
use super::{CONSULTER, CONSULTER_SIENNES, CibleGrille, GERER};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

/// Ce que le compte voit : tout (gestion, consultation), ou ses séances et ses classes, dans
/// les versions soumises ou publiées seulement.
pub(crate) enum Regard {
    Tout,
    Enseignant(Uuid),
}

pub(crate) async fn regard(cx: &mut PgConnection, ctx: &Contexte) -> Result<Regard, Erreur> {
    let d = droits::de(&mut *cx, ctx).await?;
    if d.exiger(GERER).is_ok() || d.exiger(CONSULTER).is_ok() {
        return Ok(Regard::Tout);
    }
    d.exiger(CONSULTER_SIENNES)?;
    Ok(Regard::Enseignant(
        ma_fiche(cx, ctx).await?.unwrap_or_default(),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionVue {
    pub id: VersionEmploiDuTempsId,
    pub version: i64,
    pub libelle: String,
    pub date_debut: Date,
    pub date_fin: Option<Date>,
    pub statut: StatutVersionEdt,
    pub motif_changement: Option<String>,
    pub seances: i64,
}

pub async fn versions(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<VersionVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let tout = matches!(regard(&mut cx, ctx).await?, Regard::Tout);
    sqlx::query!(
        r#"SELECT v.id, v.version, v.libelle, v.date_debut, v.date_fin, v.statut, v.motif_changement,
                  (SELECT count(*) FROM seance s WHERE s.version_id = v.id
                      AND s.deleted_at IS NULL) AS "seances!"
             FROM version_emploi_du_temps v
            WHERE v.annee_scolaire_id = $1 AND v.ecole_id = $2 AND v.deleted_at IS NULL
              AND ($3 OR v.statut <> 'brouillon')
            ORDER BY v.date_debut, v.created_at"#,
        annee.0,
        ctx.ecole_id.0,
        tout
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|v| {
        Ok(VersionVue {
            id: VersionEmploiDuTempsId(v.id),
            version: v.version,
            libelle: v.libelle,
            date_debut: v.date_debut,
            date_fin: v.date_fin,
            statut: v.statut.parse()?,
            motif_changement: v.motif_changement,
            seances: v.seances,
        })
    })
    .collect()
}

/// La version publiée (ou remplacée) qui vaut à cette date, s'il y en a une.
pub(crate) async fn version_du(
    cx: &mut PgConnection,
    annee: Uuid,
    date: Date,
) -> Result<Option<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT v.id FROM version_emploi_du_temps v JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
          WHERE v.annee_scolaire_id = $1 AND v.deleted_at IS NULL
            AND v.statut IN ('publiee', 'remplacee')
            AND $2 BETWEEN v.date_debut AND coalesce(v.date_fin, y.date_fin)",
        annee,
        date
    )
    .fetch_optional(&mut *cx)
    .await?)
}

/// Quelle semaine type regarder.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "de", content = "id")]
pub enum Vue {
    Tout,
    Classe(ClasseId),
    Enseignant(EnseignantId),
    Salle(SalleId),
    /// Les séances du compte connecté (un enseignant).
    Moi,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeanceVue {
    pub id: SeanceId,
    pub attribution: AttributionId,
    pub jour: i16,
    pub heure_debut: Time,
    pub heure_fin: Time,
    pub classe: String,
    pub matiere: String,
    pub enseignant: String,
    pub salle: Option<String>,
    pub verrouillee: bool,
}

/// La semaine type d'une version, pour une classe, un enseignant, une salle ou tout.
pub async fn semaine(
    pool: &PgPool,
    ctx: &Contexte,
    version: VersionEmploiDuTempsId,
    vue: Vue,
) -> Result<Vec<SeanceVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let r = regard(&mut cx, ctx).await?;
    let statut = sqlx::query_scalar!(
        "SELECT statut FROM version_emploi_du_temps WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        version.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "version d'emploi du temps",
    })?;
    // Un enseignant ne voit pas les brouillons ; il voit ses séances et ses classes.
    let enseignant_vu = match (&r, vue) {
        (Regard::Enseignant(_), _) if statut == StatutVersionEdt::Brouillon.as_str() => {
            return Err(Erreur::Introuvable {
                entite: "version d'emploi du temps",
            });
        }
        (Regard::Enseignant(moi), Vue::Moi | Vue::Tout) => Some(*moi),
        (Regard::Enseignant(moi), Vue::Enseignant(e)) if e.0 == *moi => Some(*moi),
        (Regard::Enseignant(_), Vue::Classe(_)) => None,
        (Regard::Enseignant(_), _) => return Err(Erreur::interdit(CONSULTER)),
        (Regard::Tout, Vue::Enseignant(e)) => Some(e.0),
        (Regard::Tout, Vue::Moi) => Some(ma_fiche(&mut cx, ctx).await?.unwrap_or_default()),
        (Regard::Tout, _) => None,
    };
    let classe = match vue {
        Vue::Classe(c) => {
            if let Regard::Enseignant(moi) = r {
                let la_sienne = sqlx::query_scalar!(
                    r#"SELECT EXISTS (SELECT 1 FROM attribution WHERE classe_id = $1
                                      AND enseignant_id = $2 AND deleted_at IS NULL) AS "oui!""#,
                    c.0,
                    moi
                )
                .fetch_one(&mut *cx)
                .await?;
                if !la_sienne {
                    return Err(Erreur::interdit(CONSULTER));
                }
            }
            Some(c.0)
        }
        _ => None,
    };
    let salle = match vue {
        Vue::Salle(s) => Some(s.0),
        _ => None,
    };
    Ok(sqlx::query!(
        r#"SELECT s.id, s.attribution_id, s.jour, s.heure_debut, s.heure_fin, c.nom AS classe,
                  m.libelle AS matiere, t.nom || ' ' || t.prenom AS "enseignant!",
                  x.nom AS "salle?", s.verrouillee
             FROM seance s
             JOIN classe c ON c.id = s.classe_id
             JOIN attribution a ON a.id = s.attribution_id
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             JOIN enseignant t ON t.id = s.enseignant_id
             LEFT JOIN salle x ON x.id = coalesce(s.salle_id, c.salle_id)
            WHERE s.version_id = $1 AND s.deleted_at IS NULL
              AND ($2::uuid IS NULL OR s.enseignant_id = $2)
              AND ($3::uuid IS NULL OR s.classe_id = $3)
              AND ($4::uuid IS NULL OR coalesce(s.salle_id, c.salle_id) = $4)
            ORDER BY s.jour, s.heure_debut, c.nom"#,
        version.0,
        enseignant_vu,
        classe,
        salle
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|s| SeanceVue {
        id: SeanceId(s.id),
        attribution: AttributionId(s.attribution_id),
        jour: s.jour,
        heure_debut: s.heure_debut,
        heure_fin: s.heure_fin,
        classe: s.classe,
        matiere: s.matiere,
        enseignant: s.enseignant,
        salle: s.salle,
        verrouillee: s.verrouillee,
    })
    .collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreneauVue {
    pub id: CreneauId,
    pub jour: i16,
    pub heure_debut: Time,
    pub heure_fin: Time,
    pub type_creneau: TypeCreneau,
    pub libelle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrilleVue {
    pub id: GrilleHoraireId,
    /// Vaut pour toutes les classes qui n'en suivent pas d'autre.
    pub toute_l_ecole: bool,
    /// Qui le suit : cycles, puis niveaux, puis classes.
    pub cibles: Vec<CibleGrille>,
    pub libelle: String,
    pub creneaux: Vec<CreneauVue>,
}

/// Ce qui suit un horaire, avec son nom : cycles, puis niveaux, puis classes.
pub(crate) async fn cibles_de(
    cx: &mut PgConnection,
    grille: Uuid,
) -> Result<Vec<(CibleGrille, String)>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT cy.code AS "cycle?", n.code AS "niveau?", k.id AS "classe?",
                  coalesce(cy.libelle, n.libelle, k.nom) AS "nom!"
             FROM grille_cible t
             LEFT JOIN cycle cy ON cy.id = t.cycle_id
             LEFT JOIN niveau n ON n.id = t.niveau_id
             LEFT JOIN classe k ON k.id = t.classe_id
             LEFT JOIN niveau nk ON nk.id = k.niveau_id
            WHERE t.grille_id = $1 AND t.deleted_at IS NULL
            ORDER BY t.cycle_id IS NULL, t.niveau_id IS NULL, cy.ordre, n.ordre, nk.ordre, k.nom"#,
        grille
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .filter_map(|t| {
        let cible = match (t.cycle, t.niveau, t.classe) {
            (Some(code), _, _) => CibleGrille::Cycle { code },
            (_, Some(code), _) => CibleGrille::Niveau { code },
            (_, _, Some(id)) => CibleGrille::Classe {
                classe: ClasseId(id),
            },
            _ => return None,
        };
        Some((cible, t.nom))
    })
    .collect())
}

/// Les grilles horaires de l'année et leurs créneaux.
pub async fn grilles(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<GrilleVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    regard(&mut cx, ctx).await?;
    let lignes = sqlx::query!(
        "SELECT id, toute_l_ecole, libelle FROM grille_horaire
          WHERE annee_scolaire_id = $1 AND ecole_id = $2 AND deleted_at IS NULL
          ORDER BY toute_l_ecole DESC, created_at, id",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut vues = Vec::with_capacity(lignes.len());
    for g in lignes {
        let creneaux = sqlx::query!(
            "SELECT id, jour, heure_debut, heure_fin, type, libelle FROM creneau
              WHERE grille_id = $1 AND deleted_at IS NULL ORDER BY jour, heure_debut",
            g.id
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|c| {
            Ok(CreneauVue {
                id: CreneauId(c.id),
                jour: c.jour,
                heure_debut: c.heure_debut,
                heure_fin: c.heure_fin,
                type_creneau: c.r#type.parse()?,
                libelle: c.libelle,
            })
        })
        .collect::<Result<Vec<_>, Erreur>>()?;
        let cibles = cibles_de(&mut cx, g.id)
            .await?
            .into_iter()
            .map(|(c, _)| c)
            .collect();
        vues.push(GrilleVue {
            id: GrilleHoraireId(g.id),
            toute_l_ecole: g.toute_l_ecole,
            cibles,
            libelle: g.libelle,
            creneaux,
        });
    }
    Ok(vues)
}

/// La semaine type qui vaut à cette date (publiée, ou remplacée depuis), s'il y en a une.
pub async fn version_a_la_date(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date: Date,
) -> Result<Option<VersionEmploiDuTempsId>, Erreur> {
    let mut cx = pool.acquire().await?;
    regard(&mut cx, ctx).await?;
    let annee = sqlx::query_scalar!(
        "SELECT id FROM annee_scolaire WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    Ok(version_du(&mut cx, annee, date)
        .await?
        .map(VersionEmploiDuTempsId))
}
