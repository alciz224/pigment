//! Lectures de l'organisation de l'année. Aucune n'expose `ecole_id`.
//!
//! **[VALIDÉE le 2026-12-20]** Années, calendriers, programme et classes se lisent par tout membre de
//! l'école (toute personne qui y a au moins une permission) : chacun en a besoin pour son
//! travail, et rien de cela n'est confidentiel.

use domaine::annee::{
    Centiemes, LigneDeProgramme, matieres_sans_enseignant, nom_de_classe_propose,
    programme_de_la_classe,
};
use domaine::enums::{StatutAnnee, TypeSalle};
use domaine::id::{
    AnneeScolaireId, AttributionId, CalendrierId, CalendrierPeriodeId, ClasseId, EnseignantId,
    ProgrammeId, SalleId,
};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::{niveau, serie};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

async fn exiger_membre(cx: &mut PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    if droits::de(cx, ctx).await?.permissions().is_empty() {
        return Err(Erreur::interdit("membre de l'école"));
    }
    Ok(())
}

fn statut(texte: &str) -> Result<StatutAnnee, Erreur> {
    Ok(texte.parse()?)
}

// --- Années ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AnneeVue {
    pub id: AnneeScolaireId,
    /// Code du référentiel, ex. « 2026-2027 ».
    pub annee: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub statut: StatutAnnee,
    pub jours_de_repos: Vec<i16>,
    pub delai_abandon_jours: i16,
    pub version: i64,
}

/// Les années de l'école, la plus récente d'abord.
pub async fn annees(pool: &PgPool, ctx: &Contexte) -> Result<Vec<AnneeVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_membre(&mut cx, ctx).await?;
    let lignes = sqlx::query!(
        "SELECT s.id, a.code, s.date_debut, s.date_fin, s.statut, s.jours_de_repos,
                s.delai_abandon_jours, s.version
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL
          ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|r| {
            Ok(AnneeVue {
                id: r.id.into(),
                annee: r.code,
                date_debut: r.date_debut,
                date_fin: r.date_fin,
                statut: statut(&r.statut)?,
                jours_de_repos: r.jours_de_repos,
                delai_abandon_jours: r.delai_abandon_jours,
                version: r.version,
            })
        })
        .collect()
}

// --- Calendriers ----------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct PeriodeVue {
    pub id: CalendrierPeriodeId,
    pub periode: String,
    pub libelle: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub cloturee: bool,
    pub poids_moyenne_annuelle: Centiemes,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CalendrierVue {
    pub id: CalendrierId,
    pub cycle: String,
    pub type_periode: String,
    pub base_notation: Centiemes,
    pub afficher_rang: bool,
    /// Dans l'ordre de l'année.
    pub periodes: Vec<PeriodeVue>,
}

/// Les calendriers de l'année, par ordre des cycles, avec leurs périodes.
pub async fn calendriers(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<CalendrierVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_membre(&mut cx, ctx).await?;
    let mut vues: Vec<CalendrierVue> = sqlx::query!(
        r#"SELECT c.id, cy.code AS cycle, t.code AS type_periode,
                  (c.base_notation * 100)::int8 AS "base!", c.afficher_rang
             FROM calendrier c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN type_periode t ON t.id = c.type_periode_id
            WHERE c.annee_scolaire_id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre"#,
        annee.0,
        ctx.ecole_id.0
    )
    .map(|r| CalendrierVue {
        id: r.id.into(),
        cycle: r.cycle,
        type_periode: r.type_periode,
        base_notation: Centiemes::depuis_centiemes(r.base),
        afficher_rang: r.afficher_rang,
        periodes: Vec::new(),
    })
    .fetch_all(&mut *cx)
    .await?;
    let periodes = sqlx::query!(
        r#"SELECT cp.id, cp.calendrier_id, p.code, p.libelle, cp.date_debut, cp.date_fin, cp.cloturee,
                  (cp.poids_moyenne_annuelle * 100)::int8 AS "poids!"
             FROM calendrier_periode cp JOIN periode p ON p.id = cp.periode_id
            WHERE cp.annee_scolaire_id = $1 AND cp.ecole_id = $2 AND cp.deleted_at IS NULL
            ORDER BY cp.date_debut"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    for p in periodes {
        if let Some(c) = vues.iter_mut().find(|c| c.id.0 == p.calendrier_id) {
            c.periodes.push(PeriodeVue {
                id: p.id.into(),
                periode: p.code,
                libelle: p.libelle,
                date_debut: p.date_debut,
                date_fin: p.date_fin,
                cloturee: p.cloturee,
                poids_moyenne_annuelle: Centiemes::depuis_centiemes(p.poids),
            });
        }
    }
    Ok(vues)
}

// --- Programme ------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProgrammeVue {
    pub id: ProgrammeId,
    pub niveau: String,
    /// Vide : toutes les séries du niveau.
    pub serie: Option<String>,
    pub matiere: String,
    pub matiere_libelle: String,
    pub coefficient: Centiemes,
    pub heures_semaine: Centiemes,
    pub type_salle: Option<TypeSalle>,
    pub version: i64,
}

/// Le programme de l'année, par niveau puis matière.
pub async fn programme(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<ProgrammeVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_membre(&mut cx, ctx).await?;
    let lignes = sqlx::query!(
        r#"SELECT p.id, n.code AS niveau, s.code AS "serie?", m.code AS matiere, m.libelle,
                  (p.coefficient * 100)::int8 AS "coefficient!", (p.heures_semaine * 100)::int8 AS "heures!",
                  p.type_salle, p.version
             FROM programme p
             JOIN niveau n ON n.id = p.niveau_id
             JOIN cycle cy ON cy.id = n.cycle_id
             JOIN matiere m ON m.id = p.matiere_id
             LEFT JOIN serie s ON s.id = p.serie_id
            WHERE p.annee_scolaire_id = $1 AND p.ecole_id = $2 AND p.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, m.code, s.code NULLS FIRST"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|r| {
            Ok(ProgrammeVue {
                id: r.id.into(),
                niveau: r.niveau,
                serie: r.serie,
                matiere: r.matiere,
                matiere_libelle: r.libelle,
                coefficient: Centiemes::depuis_centiemes(r.coefficient),
                heures_semaine: Centiemes::depuis_centiemes(r.heures),
                type_salle: r.type_salle.as_deref().map(str::parse).transpose()?,
                version: r.version,
            })
        })
        .collect()
}

// --- Classes --------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct ClasseVue {
    pub id: ClasseId,
    pub nom: String,
    pub niveau: String,
    pub serie: Option<String>,
    pub salle: Option<SalleId>,
    pub salle_nom: Option<String>,
    pub titulaire: Option<EnseignantId>,
    /// « Prénom Nom » du titulaire.
    pub titulaire_nom: Option<String>,
    /// La classe est confiée à son titulaire, le maître (D-080).
    pub maitre_unique: bool,
    pub version: i64,
}

/// Les classes de l'année, par niveau puis nom.
pub async fn classes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<ClasseVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_membre(&mut cx, ctx).await?;
    Ok(sqlx::query!(
        r#"SELECT c.id, c.nom, n.code AS niveau, s.code AS "serie?", c.salle_id, sa.nom AS "salle_nom?",
                  c.titulaire_id, e.prenom || ' ' || e.nom AS "titulaire_nom?", c.maitre_unique,
                  c.version
             FROM classe c
             JOIN niveau n ON n.id = c.niveau_id
             JOIN cycle cy ON cy.id = n.cycle_id
             LEFT JOIN serie s ON s.id = c.serie_id
             LEFT JOIN salle sa ON sa.id = c.salle_id
             LEFT JOIN enseignant e ON e.id = c.titulaire_id
            WHERE c.annee_scolaire_id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, lower(c.nom)"#,
        annee.0,
        ctx.ecole_id.0
    )
    .map(|r| ClasseVue {
        id: r.id.into(),
        nom: r.nom,
        niveau: r.niveau,
        serie: r.serie,
        salle: r.salle_id.map(Into::into),
        salle_nom: r.salle_nom,
        titulaire: r.titulaire_id.map(Into::into),
        titulaire_nom: r.titulaire_nom,
        maitre_unique: r.maitre_unique,
        version: r.version,
    })
    .fetch_all(&mut *cx)
    .await?)
}

/// Le nom proposé pour une nouvelle classe : « 8ème Année A », « 11ème Année SM B » (D177).
pub async fn nom_propose(
    pool: &PgPool,
    ctx: &Contexte,
    code_niveau: &str,
    code_serie: Option<&str>,
    section: &str,
) -> Result<String, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_membre(&mut cx, ctx).await?;
    let n = niveau(&mut cx, code_niveau).await?;
    serie(&mut cx, n.id, code_serie, false).await?;
    Ok(nom_de_classe_propose(&n.libelle, code_serie, section))
}

// --- Programme d'une classe -----------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct MatiereDeLaClasse {
    pub programme: ProgrammeId,
    pub matiere: String,
    pub matiere_libelle: String,
    pub coefficient: Centiemes,
    /// Vide : personne n'enseigne encore cette matière dans la classe.
    pub attribution: Option<AttributionId>,
    pub attribution_version: Option<i64>,
    pub enseignant: Option<EnseignantId>,
    pub enseignant_nom: Option<String>,
    /// Classe confiée à un maître : la matière est à un autre enseignant (EPS, anglais…).
    pub specialiste: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProgrammeDeLaClasse {
    /// Le maître à qui la classe est confiée ; vide : un enseignant par matière.
    pub maitre: Option<EnseignantId>,
    /// Une ligne par matière ; celle de la série de la classe l'emporte (D154).
    pub matieres: Vec<MatiereDeLaClasse>,
    /// Ce que la direction doit voir avant la rentrée : une matière sans enseignant est une
    /// colonne vide sur tous les bulletins.
    pub sans_enseignant: Vec<ProgrammeId>,
}

pub async fn programme_de_la_classe_vue(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
) -> Result<ProgrammeDeLaClasse, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_membre(&mut cx, ctx).await?;
    let c = sqlx::query!(
        "SELECT annee_scolaire_id, niveau_id, serie_id, titulaire_id, maitre_unique FROM classe
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        classe.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "classe" })?;
    let lignes = sqlx::query!(
        r#"SELECT p.id, p.matiere_id, p.serie_id, m.code, m.libelle,
                  (p.coefficient * 100)::int8 AS "coefficient!"
             FROM programme p JOIN matiere m ON m.id = p.matiere_id
            WHERE p.annee_scolaire_id = $1 AND p.niveau_id = $2 AND p.deleted_at IS NULL
            ORDER BY m.code"#,
        c.annee_scolaire_id,
        c.niveau_id
    )
    .fetch_all(&mut *cx)
    .await?;
    let calcul: Vec<LigneDeProgramme> = lignes
        .iter()
        .map(|l| LigneDeProgramme {
            programme_id: l.id,
            matiere_id: l.matiere_id,
            serie_id: l.serie_id,
            coefficient: Centiemes::depuis_centiemes(l.coefficient),
        })
        .collect();
    let retenues = programme_de_la_classe(&calcul, c.serie_id);
    let attributions = sqlx::query!(
        r#"SELECT a.id, a.version, a.programme_id, a.enseignant_id, e.prenom || ' ' || e.nom AS "nom!",
                  e.actif
             FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
            WHERE a.classe_id = $1 AND a.deleted_at IS NULL"#,
        classe.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let maitre = c.titulaire_id.filter(|_| c.maitre_unique);
    // Un enseignant parti n'enseigne plus : sa matière est à confier (E-140).
    let attribuees: Vec<Uuid> = attributions
        .iter()
        .filter(|a| a.actif)
        .map(|a| a.programme_id)
        .collect();
    let sans_enseignant = matieres_sans_enseignant(&retenues, &attribuees)
        .into_iter()
        .map(|l| l.programme_id.into())
        .collect();
    let matieres = retenues
        .iter()
        .filter_map(|r| {
            let l = lignes.iter().find(|l| l.id == r.programme_id)?;
            let a = attributions
                .iter()
                .find(|a| a.programme_id == r.programme_id);
            Some(MatiereDeLaClasse {
                programme: l.id.into(),
                matiere: l.code.clone(),
                matiere_libelle: l.libelle.clone(),
                coefficient: r.coefficient,
                attribution: a.map(|a| a.id.into()),
                attribution_version: a.map(|a| a.version),
                enseignant: a.map(|a| a.enseignant_id.into()),
                enseignant_nom: a.map(|a| a.nom.clone()),
                specialiste: maitre.is_some() && a.is_some_and(|a| Some(a.enseignant_id) != maitre),
            })
        })
        .collect();
    Ok(ProgrammeDeLaClasse {
        maitre: maitre.map(Into::into),
        matieres,
        sans_enseignant,
    })
}
