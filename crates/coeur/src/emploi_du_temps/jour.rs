//! L'emploi du temps au jour le jour (M9b ; D105 ; D-050) : une séance annulée, remplacée,
//! déplacée ou changée de salle pour une date précise, sans toucher la version publiée ;
//! l'emploi du temps d'une date ; les séances qu'une absence d'enseignant laisse sans
//! décision ; les séances réellement faites par chaque enseignant.

use std::collections::HashMap;

use domaine::id::{
    AbsenceEnseignantId, AnneeScolaireId, AttributionId, ClasseId, CreneauId, EnseignantId,
    ModificationSeanceId, SalleId, SeanceId,
};
use domaine::valeurs::Texte;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, Time};
use uuid::Uuid;

use super::enseignants::ma_fiche;
use super::lecture::{Regard, Vue, regard};
use super::{CONSULTER, GERER, heure, nom_du_jour};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

pub const MODIFIER: &str = "seance.modifier";

/// Ce qui change ce jour-là.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Changement {
    Annulation,
    Remplacement {
        enseignant: EnseignantId,
        /// Ce que fait le remplaçant s'il n'enseigne pas la matière (ex. étude surveillée).
        #[serde(default)]
        activite: Option<String>,
    },
    Deplacement {
        nouvelle_date: Date,
        creneau_debut: CreneauId,
        /// Le même créneau si absent.
        #[serde(default)]
        creneau_fin: Option<CreneauId>,
        #[serde(default)]
        salle: Option<SalleId>,
    },
    ChangementSalle {
        salle: SalleId,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeModification {
    pub seance: SeanceId,
    /// Le jour où la séance devait avoir lieu.
    pub date: Date,
    pub changement: Changement,
    pub motif: String,
    /// L'absence de l'enseignant à l'origine du changement.
    #[serde(default)]
    pub absence: Option<AbsenceEnseignantId>,
}

/// Annule, fait remplacer, déplace ou change de salle une séance d'une version publiée, pour
/// une date. Un changement qui crée un conflit ce jour-là est refusé, avec le conflit en clair.
pub async fn modifier_seance(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeModification,
) -> Result<ModificationSeanceId, Erreur> {
    let motif = Texte::nouveau("motif", &d.motif)?;
    let (genre, remplacant, activite, nouvelle_date, debut, fin, salle) = match &d.changement {
        Changement::Annulation => ("annulation", None, None, None, None, None, None),
        Changement::Remplacement {
            enseignant,
            activite,
        } => (
            "remplacement",
            Some(enseignant.0),
            activite
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .map(str::to_owned),
            None,
            None,
            None,
            None,
        ),
        Changement::Deplacement {
            nouvelle_date,
            creneau_debut,
            creneau_fin,
            salle,
        } => (
            "deplacement",
            None,
            None,
            Some(*nouvelle_date),
            Some(creneau_debut.0),
            Some(creneau_fin.unwrap_or(*creneau_debut).0),
            salle.map(|s| s.0),
        ),
        Changement::ChangementSalle { salle } => (
            "changement_salle",
            None,
            None,
            None,
            None,
            None,
            Some(salle.0),
        ),
    };
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(MODIFIER)?;
        let s = sqlx::query!(
            "SELECT annee_scolaire_id, jour, heure_debut, heure_fin FROM seance
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.seance.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "séance" })?;
        annee_ouverte(&mut tx, ctx, s.annee_scolaire_id).await?;
        // Une modification de cette séance ce jour-là à la fois.
        sqlx::query_scalar!("SELECT id FROM seance WHERE id = $1 FOR UPDATE", d.seance.0)
            .fetch_one(&mut *tx)
            .await?;
        let existe = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM modification_seance WHERE seance_id = $1 AND date = $2
                               AND deleted_at IS NULL) AS "oui!""#,
            d.seance.0,
            d.date
        )
        .fetch_one(&mut *tx)
        .await?;
        if existe {
            return Err(Erreur::metier(
                "MODIFICATION_EXISTANTE",
                "Cette séance a déjà un changement ce jour-là : le retirer d'abord.",
            ));
        }
        let id = ModificationSeanceId::nouveau();
        sqlx::query!(
            "INSERT INTO modification_seance (id, ecole_id, annee_scolaire_id, seance_id, date, type,
                    enseignant_remplacant_id, activite, nouvelle_date, nouveau_creneau_debut_id,
                    nouveau_creneau_fin_id, salle_id, absence_enseignant_id, motif, decidee_par,
                    modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $15, $16)",
            id.0,
            ctx.ecole_id.0,
            s.annee_scolaire_id,
            d.seance.0,
            d.date,
            genre,
            remplacant,
            activite,
            nouvelle_date,
            debut,
            fin,
            salle,
            d.absence.map(|a| a.0),
            motif.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let conflit = sqlx::query_scalar!(
            "SELECT edt_conflit_de_modification($1) AS conflit",
            id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if let Some(c) = conflit {
            let quand = match &d.changement {
                Changement::Deplacement { .. } => {
                    let n = sqlx::query!(
                        r#"SELECT nouvelle_date AS "d!", nouvelle_heure_debut AS "h!",
                                  nouvelle_heure_fin AS "f!"
                             FROM modification_seance WHERE id = $1"#,
                        id.0
                    )
                    .fetch_one(&mut *tx)
                    .await?;
                    le_jour(n.d, n.h, n.f)
                }
                _ => le_jour(d.date, s.heure_debut, s.heure_fin),
            };
            return Err(Erreur::metier(
                "CONFLIT_CE_JOUR",
                format!("{quand} : {c}."),
            ));
        }
        tx.commit().await?;
        Ok(id)
    })
    .await
}

fn le_jour(date: Date, debut: Time, fin: Time) -> String {
    format!(
        "{} {:02}/{:02} {}–{}",
        nom_du_jour(date.weekday().number_from_monday() as i16),
        date.day(),
        u8::from(date.month()),
        heure(debut),
        heure(fin)
    )
}

/// Retire un changement : la séance redevient celle de la semaine type ce jour-là.
pub async fn retirer_modification(
    pool: &PgPool,
    ctx: &Contexte,
    id: ModificationSeanceId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(MODIFIER)?;
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM modification_seance
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "modification de séance",
        })?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        sqlx::query!(
            "UPDATE modification_seance SET deleted_at = now(), modifie_par = $2, appareil_id = $3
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

// --- L'emploi du temps d'une date ------------------------------------------------------------

/// Ce qu'il advient de la séance ce jour-là.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "etat", rename_all = "snake_case")]
pub enum EtatSeance {
    Prevue,
    Annulee,
    Remplacee,
    SalleChangee,
    /// Elle n'a pas lieu à cette heure : elle est faite ailleurs.
    DeplaceeAilleurs {
        date: Date,
        heure_debut: Time,
        heure_fin: Time,
    },
    /// Elle a lieu ici, venue d'un autre moment.
    DeplaceeIci {
        depuis: Date,
        heure_prevue: Time,
    },
}

impl EtatSeance {
    /// La séance se tient-elle à l'heure dite ?
    pub fn a_lieu(&self) -> bool {
        !matches!(
            self,
            EtatSeance::Annulee | EtatSeance::DeplaceeAilleurs { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeanceDuJour {
    pub seance: SeanceId,
    pub modification: Option<ModificationSeanceId>,
    pub attribution: AttributionId,
    #[serde(flatten)]
    pub etat: EtatSeance,
    pub heure_debut: Time,
    pub heure_fin: Time,
    pub classe: String,
    pub matiere: String,
    /// Celui qui fait la séance (le remplaçant, s'il y en a un).
    pub enseignant: String,
    /// L'enseignant de la semaine type, s'il est remplacé.
    pub enseignant_remplace: Option<String>,
    pub salle: Option<String>,
    pub activite: Option<String>,
    pub motif: Option<String>,
}

pub(crate) struct Filtre {
    pub classe: Option<Uuid>,
    pub enseignant: Option<Uuid>,
    pub salle: Option<Uuid>,
}

pub(crate) async fn jour_de(
    cx: &mut PgConnection,
    annee: Uuid,
    date: Date,
    f: &Filtre,
) -> Result<Vec<SeanceDuJour>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT e.seance_id AS "seance!", e.modification_id AS "modification?", e.etat AS "etat!",
                  e.attribution_id AS "attribution!", e.heure_debut AS "debut!",
                  e.heure_fin AS "fin!", e.date_prevue AS "date_prevue!", s.heure_debut AS heure_prevue,
                  c.nom AS classe, mt.libelle AS matiere,
                  t.nom || ' ' || t.prenom AS "enseignant!", p.nom || ' ' || p.prenom AS "prevu!",
                  x.nom AS "salle?", m.activite AS "activite?", m.motif AS "motif?",
                  m.nouvelle_date AS "nouvelle_date?", m.nouvelle_heure_debut AS "nd?",
                  m.nouvelle_heure_fin AS "nf?"
             FROM edt_du_jour($1, $2) e
             JOIN seance s ON s.id = e.seance_id
             JOIN classe c ON c.id = e.classe_id
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme g ON g.id = a.programme_id
             JOIN matiere mt ON mt.id = g.matiere_id
             JOIN enseignant t ON t.id = e.enseignant_id
             JOIN enseignant p ON p.id = e.enseignant_prevu_id
             LEFT JOIN salle x ON x.id = e.salle_id
             LEFT JOIN modification_seance m ON m.id = e.modification_id
            WHERE ($3::uuid IS NULL OR e.classe_id = $3)
              AND ($4::uuid IS NULL OR e.enseignant_id = $4 OR e.enseignant_prevu_id = $4)
              AND ($5::uuid IS NULL OR e.salle_id = $5)
            ORDER BY e.heure_debut, c.nom, e.seance_id"#,
        annee,
        date,
        f.classe,
        f.enseignant,
        f.salle
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|l| {
            let etat = match l.etat.as_str() {
                "prevue" => EtatSeance::Prevue,
                "annulation" => EtatSeance::Annulee,
                "remplacement" => EtatSeance::Remplacee,
                "changement_salle" => EtatSeance::SalleChangee,
                "deplacement" => EtatSeance::DeplaceeAilleurs {
                    date: l.nouvelle_date.unwrap_or(date),
                    heure_debut: l.nd.unwrap_or(l.debut),
                    heure_fin: l.nf.unwrap_or(l.fin),
                },
                "deplacee_ici" => EtatSeance::DeplaceeIci {
                    depuis: l.date_prevue,
                    heure_prevue: l.heure_prevue,
                },
                autre => {
                    return Err(Erreur::technique(std::io::Error::other(format!(
                        "état de séance inconnu : {autre}"
                    ))));
                }
            };
            Ok(SeanceDuJour {
                seance: SeanceId(l.seance),
                modification: l.modification.map(ModificationSeanceId),
                attribution: AttributionId(l.attribution),
                enseignant_remplace: (etat == EtatSeance::Remplacee).then_some(l.prevu),
                etat,
                heure_debut: l.debut,
                heure_fin: l.fin,
                classe: l.classe,
                matiere: l.matiere,
                enseignant: l.enseignant,
                salle: l.salle,
                activite: l.activite,
                motif: l.motif,
            })
        })
        .collect()
}

async fn annee_de_l_ecole(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Uuid, Erreur> {
    sqlx::query_scalar!(
        "SELECT id FROM annee_scolaire WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })
}

/// L'emploi du temps d'une date : pour une classe, un enseignant, une salle, soi ou tout.
/// Un enseignant voit ses séances (prévues ou de remplacement) et celles de ses classes.
pub async fn emploi_du_temps_du_jour(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date: Date,
    vue: Vue,
) -> Result<Vec<SeanceDuJour>, Erreur> {
    let mut cx = pool.acquire().await?;
    let r = regard(&mut cx, ctx).await?;
    let annee = annee_de_l_ecole(&mut cx, ctx, annee).await?;
    let mut f = Filtre {
        classe: None,
        enseignant: None,
        salle: None,
    };
    match (&r, vue) {
        (Regard::Tout, Vue::Tout) => {}
        (Regard::Tout, Vue::Classe(c)) => f.classe = Some(c.0),
        (Regard::Tout, Vue::Enseignant(e)) => f.enseignant = Some(e.0),
        (Regard::Tout, Vue::Salle(s)) => f.salle = Some(s.0),
        (Regard::Tout, Vue::Moi) => {
            f.enseignant = Some(ma_fiche(&mut cx, ctx).await?.unwrap_or_default());
        }
        (Regard::Enseignant(moi), Vue::Moi | Vue::Tout) => f.enseignant = Some(*moi),
        (Regard::Enseignant(moi), Vue::Enseignant(e)) if e.0 == *moi => f.enseignant = Some(*moi),
        (Regard::Enseignant(moi), Vue::Classe(c)) => {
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
            f.classe = Some(c.0);
        }
        (Regard::Enseignant(_), _) => return Err(Erreur::interdit(CONSULTER)),
    }
    jour_de(&mut cx, annee, date, &f).await
}

/// Une séance qu'une absence d'enseignant laisse sans décision : à annuler, faire remplacer
/// ou déplacer (D105) ; signalée à la direction le jour même.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeanceADecider {
    pub absence: AbsenceEnseignantId,
    #[serde(flatten)]
    pub seance: SeanceDuJour,
}

/// Les séances que doit faire ce jour-là un enseignant absent (remplaçant compris).
pub async fn a_decider(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date: Date,
) -> Result<Vec<SeanceADecider>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(MODIFIER).is_err() {
        d.exiger(GERER)?;
    }
    let annee = annee_de_l_ecole(&mut cx, ctx, annee).await?;
    let absences: HashMap<Uuid, Uuid> = sqlx::query!(
        r#"WITH e AS MATERIALIZED (SELECT * FROM edt_du_jour($1, $2))
           SELECT e.seance_id AS "seance!", ab.id
             FROM absence_enseignant ab
             JOIN e ON e.enseignant_id = ab.enseignant_id
                 AND edt_demi(e.heure_debut) = ab.demi_journee
                 AND e.etat NOT IN ('annulation', 'deplacement')
            WHERE ab.annee_scolaire_id = $1 AND ab.date = $2 AND ab.type = 'absence'
              AND ab.deleted_at IS NULL"#,
        annee,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| (l.seance, l.id))
    .collect();
    let tout = Filtre {
        classe: None,
        enseignant: None,
        salle: None,
    };
    Ok(jour_de(&mut cx, annee, date, &tout)
        .await?
        .into_iter()
        .filter(|s| s.etat.a_lieu())
        .filter_map(|s| {
            absences.get(&s.seance.0).map(|a| SeanceADecider {
                absence: AbsenceEnseignantId(*a),
                seance: s,
            })
        })
        .collect())
}

// --- Séances faites -----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeancesFaites {
    pub enseignant: EnseignantId,
    pub nom: String,
    /// Les séances de la semaine type sur la période (jours sans cours exclus).
    pub prevues: i64,
    pub annulees: i64,
    /// Ses séances faites par un remplaçant.
    pub remplacees: i64,
    /// Les séances d'autres qu'il a faites en remplaçant.
    pub remplacements: i64,
    /// Prévues − annulées − remplacées + remplacements (les déplacées comptent une fois).
    pub faites: i64,
    pub minutes_faites: i64,
}

/// Les séances réellement faites par chaque enseignant entre deux dates (D105) : utile pour
/// les vacataires. Un enseignant voit les siennes **[AMÉLIORATION]**.
pub async fn seances_faites(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    du: Date,
    au: Date,
) -> Result<Vec<SeancesFaites>, Erreur> {
    if au < du || au - du > Duration::days(366) {
        return Err(Erreur::validation(
            "DATES_INCOHERENTES",
            "La période va d'une date à une date plus tardive, sur un an au plus.",
        ));
    }
    let mut cx = pool.acquire().await?;
    let moi = match regard(&mut cx, ctx).await? {
        Regard::Tout => None,
        Regard::Enseignant(moi) => Some(moi),
    };
    let annee = annee_de_l_ecole(&mut cx, ctx, annee).await?;
    Ok(sqlx::query!(
        r#"WITH e AS (
               SELECT x.* FROM generate_series($2::date, $3::date, interval '1 day') d,
                      LATERAL edt_du_jour($1, d::date) x)
           SELECT t.id, t.nom || ' ' || t.prenom AS "nom!",
                  count(*) FILTER (WHERE e.enseignant_prevu_id = t.id AND e.etat <> 'deplacee_ici') AS "prevues!",
                  count(*) FILTER (WHERE e.enseignant_prevu_id = t.id AND e.etat = 'annulation') AS "annulees!",
                  count(*) FILTER (WHERE e.enseignant_prevu_id = t.id AND e.etat = 'remplacement') AS "remplacees!",
                  count(*) FILTER (WHERE e.enseignant_id = t.id AND e.enseignant_prevu_id <> t.id) AS "remplacements!",
                  count(*) FILTER (WHERE e.enseignant_id = t.id
                                     AND e.etat NOT IN ('annulation', 'deplacement')) AS "faites!",
                  coalesce(sum(extract(epoch FROM e.heure_fin - e.heure_debut) / 60)
                           FILTER (WHERE e.enseignant_id = t.id
                                     AND e.etat NOT IN ('annulation', 'deplacement')), 0)::int8 AS "minutes!"
             FROM enseignant t JOIN e ON t.id IN (e.enseignant_id, e.enseignant_prevu_id)
            WHERE t.ecole_id = $4 AND ($5::uuid IS NULL OR t.id = $5)
            GROUP BY t.id, t.nom, t.prenom
            ORDER BY t.nom, t.prenom"#,
        annee,
        du,
        au,
        ctx.ecole_id.0,
        moi
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| SeancesFaites {
        enseignant: EnseignantId(l.id),
        nom: l.nom,
        prevues: l.prevues,
        annulees: l.annulees,
        remplacees: l.remplacees,
        remplacements: l.remplacements,
        faites: l.faites,
        minutes_faites: l.minutes,
    })
    .collect())
}

/// Le compte connecté remplace-t-il, ce jour-là, une séance de cette classe (de ce cours) ?
/// Le remplaçant fait l'appel (D105).
pub(crate) async fn remplace_ce_jour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: ClasseId,
    attribution: Option<AttributionId>,
    date: Date,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM modification_seance m
                 JOIN seance s ON s.id = m.seance_id
                 JOIN enseignant e ON e.id = m.enseignant_remplacant_id
                WHERE m.type = 'remplacement' AND m.date = $1 AND m.deleted_at IS NULL
                  AND m.ecole_id = $2 AND e.utilisateur_id = $3 AND e.deleted_at IS NULL
                  AND s.classe_id = $4 AND ($5::uuid IS NULL OR s.attribution_id = $5)) AS "oui!""#,
        date,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        classe.0,
        attribution.map(|a| a.0)
    )
    .fetch_one(&mut *cx)
    .await?)
}
