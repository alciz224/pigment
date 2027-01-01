//! Lectures de l'appel : l'appel d'une classe un jour donné, et, pour la direction qui le
//! demande, les classes où l'appel n'a pas été fait (D176). Un jour sans appel n'est jamais
//! une faute : rien n'est bloqué ni signalé d'office (D-030).

use std::collections::BTreeMap;

use domaine::enums::{DemiJournee, ModeAppel, MomentAppel, StatutAbsence, TypeAbsence};
use domaine::id::{
    AbsenceId, AnneeScolaireId, AppelId, AttributionId, ClasseId, EcoleId, InscriptionId,
};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppelVue {
    pub id: AppelId,
    pub demi_journee: DemiJournee,
    pub attribution: Option<AttributionId>,
    pub moment: Option<MomentAppel>,
    /// Qui l'a fait (nom affiché du compte).
    pub fait_par: String,
    pub fait_le: OffsetDateTime,
    pub recu_le: OffsetDateTime,
    pub signales: i32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AbsenceVue {
    pub id: AbsenceId,
    pub version: i64,
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub demi_journee: DemiJournee,
    pub attribution: Option<AttributionId>,
    #[serde(rename = "type")]
    pub genre: TypeAbsence,
    pub minutes_retard: Option<i16>,
    pub heure_depart: Option<Time>,
    pub statut: StatutAbsence,
    pub commentaire: Option<String>,
    /// Un départ signalé pendant la journée : aucun appel ne le retire (D59).
    pub hors_appel: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppelDuJour {
    /// Le mode en vigueur ce jour-là (il peut changer en cours d'année, D-030).
    pub mode: ModeAppel,
    /// Pourquoi il n'y a pas cours, par demi-journée fermée (« Jour de repos », le libellé
    /// d'un jour sans cours).
    pub fermetures: Vec<(DemiJournee, String)>,
    pub appels: Vec<AppelVue>,
    pub absences: Vec<AbsenceVue>,
    /// D122 : les élèves exclus temporairement ce jour-là, affichés « exclu » à l'appel.
    pub exclus: Vec<InscriptionId>,
}

/// L'appel d'une classe un jour donné : les appels faits et les élèves signalés.
pub async fn appel_du_jour(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    date: Date,
) -> Result<AppelDuJour, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let c = sqlx::query!(
        r#"SELECT mode_appel_du(c.annee_scolaire_id, $4) AS "mode_appel!",
                  EXISTS (SELECT 1 FROM attribution t JOIN enseignant e ON e.id = t.enseignant_id
                           WHERE t.classe_id = c.id AND e.utilisateur_id = $3
                             AND t.deleted_at IS NULL AND e.deleted_at IS NULL) AS "enseigne!"
             FROM classe c
            WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL"#,
        classe.0,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        date
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "classe" })?;
    let partout = d.exiger("absence.saisir").is_ok() || d.exiger("absence.justifier").is_ok();
    // Le remplaçant fait l'appel ce jour-là (D-050, point 5) : il doit aussi pouvoir le lire.
    let sienne = d.exiger("absence.saisir_siennes").is_ok()
        && (c.enseigne
            || crate::emploi_du_temps::jour::remplace_ce_jour(&mut cx, ctx, classe, None, date)
                .await?);
    if !partout && !sienne {
        return Err(Erreur::interdit("absence.saisir"));
    }
    let mode: ModeAppel = c.mode_appel.parse()?;
    let mut fermetures = Vec::new();
    for demi in DemiJournee::TOUTES {
        let ouverte = match mode {
            ModeAppel::Journee => *demi == DemiJournee::Journee,
            _ => *demi != DemiJournee::Journee,
        };
        if !ouverte {
            continue;
        }
        let libelle: Option<String> = sqlx::query_scalar!(
            "SELECT pas_de_cours($1, $2, $3) AS libelle",
            classe.0,
            date,
            demi.as_str()
        )
        .fetch_one(&mut *cx)
        .await?;
        if let Some(l) = libelle {
            fermetures.push((*demi, l));
        }
    }
    let mut appels = Vec::new();
    for r in sqlx::query!(
        r#"SELECT p.id, p.demi_journee, p.attribution_id, p.moment,
                  u.prenom || ' ' || u.nom AS "fait_par!", p.fait_le, p.recu_le, p.signales
             FROM appel p JOIN utilisateur u ON u.id = p.fait_par
            WHERE p.classe_id = $1 AND p.date = $2 AND p.deleted_at IS NULL
            ORDER BY p.demi_journee, p.moment, p.fait_le"#,
        classe.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    {
        appels.push(AppelVue {
            id: AppelId(r.id),
            demi_journee: r.demi_journee.parse()?,
            attribution: r.attribution_id.map(AttributionId),
            moment: r.moment.as_deref().map(str::parse).transpose()?,
            fait_par: r.fait_par,
            fait_le: r.fait_le,
            recu_le: r.recu_le,
            signales: r.signales,
        });
    }
    let mut absences = Vec::new();
    for r in sqlx::query!(
        "SELECT a.id, a.version, a.inscription_id, e.nom, e.prenom, a.demi_journee,
                a.attribution_id, a.type, a.minutes_retard, a.heure_depart, a.statut,
                a.commentaire, a.signale_hors_appel
           FROM absence a
           JOIN inscription i ON i.id = a.inscription_id
           JOIN eleve e ON e.id = i.eleve_id
          WHERE a.classe_id = $1 AND a.date = $2 AND a.deleted_at IS NULL
          ORDER BY e.nom_recherche, a.demi_journee, a.id",
        classe.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    {
        absences.push(AbsenceVue {
            id: AbsenceId(r.id),
            version: r.version,
            inscription: InscriptionId(r.inscription_id),
            nom: r.nom,
            prenom: r.prenom,
            demi_journee: r.demi_journee.parse()?,
            attribution: r.attribution_id.map(AttributionId),
            genre: r.r#type.parse()?,
            minutes_retard: r.minutes_retard,
            heure_depart: r.heure_depart,
            statut: r.statut.parse()?,
            commentaire: r.commentaire,
            hors_appel: r.signale_hors_appel,
        });
    }
    let exclus = sqlx::query_scalar!(
        r#"SELECT i.id AS "id!" FROM inscription i
            WHERE i.classe_id = $1 AND i.deleted_at IS NULL AND exclu_ce_jour_la(i.id, $2)
            ORDER BY i.id"#,
        classe.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(InscriptionId)
    .collect();
    Ok(AppelDuJour {
        mode,
        fermetures,
        appels,
        absences,
        exclus,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ClasseSansAppel {
    pub classe: ClasseId,
    pub nom: String,
    /// Les demi-journées sans appel ; en mode journée, `journee`.
    pub manquants: Vec<DemiJournee>,
}

/// Les classes où l'appel n'a pas été fait ce jour-là (D176), pour la direction qui le
/// demande : simple information, jamais une alerte (D-030). Hors jours sans cours, jours de
/// repos et classes sans élève inscrit à la date. Mode demi-journée : chaque demi-journée sans
/// appel ; mode journée : aucun des deux appels ; mode par cours : aucun appel de la
/// demi-journée **[HYPOTHÈSE]**.
pub async fn classes_sans_appel(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date: Date,
) -> Result<Vec<ClasseSansAppel>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("absence.saisir").is_err() {
        d.exiger("absence.justifier")?;
    }
    sans_appel(&mut cx, ctx.ecole_id, annee, date).await
}

/// Le calcul de `classes_sans_appel`, sans contrôle de droits (l'accueil le reprend pour les
/// classes de l'enseignant).
pub(crate) async fn sans_appel(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: AnneeScolaireId,
    date: Date,
) -> Result<Vec<ClasseSansAppel>, Erreur> {
    let mut classes: BTreeMap<(String, Uuid), Vec<DemiJournee>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"WITH attendus AS (
               SELECT c.id, c.nom, m.demi
                 FROM classe c
                 JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                 JOIN (VALUES ('demi_journee', 'matin'),
                              ('demi_journee', 'apres_midi'),
                              ('cours', 'matin'),
                              ('cours', 'apres_midi'),
                              ('journee', 'journee')) AS m (mode, demi)
                   ON m.mode = mode_appel_du(a.id, $3)
                WHERE c.annee_scolaire_id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL
                  AND $3 BETWEEN a.date_debut AND a.date_fin)
           SELECT t.id AS "id!", t.nom AS "nom!", t.demi AS "demi!"
             FROM attendus t
            WHERE pas_de_cours(t.id, $3, t.demi) IS NULL
              AND EXISTS (SELECT 1 FROM inscription i
                           WHERE i.classe_id = t.id AND i.deleted_at IS NULL
                             AND i.date_entree <= $3 AND (i.date_sortie IS NULL OR i.date_sortie >= $3))
              AND NOT EXISTS (SELECT 1 FROM appel p
                               WHERE p.classe_id = t.id AND p.date = $3 AND p.demi_journee = t.demi
                                 AND p.deleted_at IS NULL)
            ORDER BY t.nom, t.demi"#,
        annee.0,
        ecole.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    {
        classes
            .entry((r.nom, r.id))
            .or_default()
            .push(r.demi.parse()?);
    }
    Ok(classes
        .into_iter()
        .map(|((nom, id), manquants)| ClasseSansAppel {
            classe: ClasseId(id),
            nom,
            manquants,
        })
        .collect())
}

// --- Compteurs et alertes (D52, D56, D58) --------------------------------------------------

/// Ce qu'un bulletin porte et ce que le seuil d'alerte regarde, en demi-journées (une
/// journée entière vaut deux) ; retards et départs à l'unité. Les jours déclarés sans cours
/// après coup ne comptent plus (D172).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Compteurs {
    pub absences_justifiees: i32,
    /// `en_attente` et `refusee` comptent ici (D50).
    pub absences_non_justifiees: i32,
    pub retards: i32,
    pub departs_anticipes: i32,
}

async fn compter(
    cx: &mut sqlx::PgConnection,
    inscription: Uuid,
    du: Date,
    au: Date,
) -> Result<Compteurs, Erreur> {
    let r = sqlx::query!(
        r#"SELECT absences_justifiees AS "j!", absences_non_justifiees AS "n!",
                  retards AS "r!", departs_anticipes AS "d!"
             FROM compteurs_absences($1, $2, $3)"#,
        inscription,
        du,
        au
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(Compteurs {
        absences_justifiees: r.j,
        absences_non_justifiees: r.n,
        retards: r.r,
        departs_anticipes: r.d,
    })
}

/// Les compteurs d'un élève entre deux dates (toute sa chaîne d'inscriptions, D21).
pub async fn compteurs_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    du: Date,
    au: Date,
) -> Result<Compteurs, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("absence.saisir").is_err() {
        d.exiger("absence.justifier")?;
    }
    let existe = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM inscription WHERE id = $1 AND ecole_id = $2) AS "existe!""#,
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !existe {
        return Err(Erreur::Introuvable {
            entite: "inscription",
        });
    }
    compter(&mut cx, inscription.0, du, au).await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EleveASignaler {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub compteurs: Compteurs,
}

/// Les élèves au-dessus du seuil d'alerte de l'école sur ces dates (D52) : seules les
/// absences **non justifiées** comptent. Sans seuil, personne. Les plus absents d'abord.
pub async fn eleves_au_dessus_du_seuil(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    du: Date,
    au: Date,
) -> Result<Vec<EleveASignaler>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("absence.justifier").is_err() {
        d.exiger("absence.saisir")?;
    }
    let seuil = sqlx::query_scalar!(
        "SELECT seuil_alerte_absences FROM annee_scolaire WHERE id = $1 AND ecole_id = $2",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    let Some(seuil) = seuil else {
        return Ok(Vec::new());
    };
    let mut eleves = Vec::new();
    for r in sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, c.nom AS "classe?",
                  k.absences_justifiees AS "j!", k.absences_non_justifiees AS "n!",
                  k.retards AS "r!", k.departs_anticipes AS "d!"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             CROSS JOIN LATERAL compteurs_absences(i.id, $3, $4) k
            WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL AND k.absences_non_justifiees >= $5
            ORDER BY k.absences_non_justifiees DESC, e.nom_recherche, i.id"#,
        annee.0,
        ctx.ecole_id.0,
        du,
        au,
        i32::from(seuil)
    )
    .fetch_all(&mut *cx)
    .await?
    {
        eleves.push(EleveASignaler {
            inscription: InscriptionId(r.id),
            nom: r.nom,
            prenom: r.prenom,
            classe: r.classe,
            compteurs: Compteurs {
                absences_justifiees: r.j,
                absences_non_justifiees: r.n,
                retards: r.r,
                departs_anticipes: r.d,
            },
        });
    }
    Ok(eleves)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MotifAbsence {
    pub code: String,
    pub libelle: String,
}

/// Les motifs d'absence nationaux en service (D50), pour les listes de choix.
pub async fn motifs_absence(pool: &PgPool) -> Result<Vec<MotifAbsence>, Erreur> {
    Ok(sqlx::query_as!(
        MotifAbsence,
        "SELECT code, libelle FROM motif_absence WHERE actif AND deleted_at IS NULL ORDER BY code"
    )
    .fetch_all(pool)
    .await?)
}
