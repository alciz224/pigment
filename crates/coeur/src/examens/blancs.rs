//! Examens blancs (D109, D110, D-047). Une session par niveau (et série), dans une période ;
//! ses épreuves ; au lancement, une évaluation par classe et par épreuve (les notes sont des
//! notes ordinaires, pas de double saisie) ; à la publication, des résultats figés (moyenne
//! avec les coefficients des épreuves, rang sur toute la session, mention).

use std::collections::BTreeMap;

use domaine::annee::Centiemes;
use domaine::enums::{StatutNote, StatutResultatExamen, StatutSessionExamen};
use domaine::evaluation::{NoteACompter, Palier, arrondir, classer, mention_de, moyenne_d_examen};
use domaine::id::{
    AnneeScolaireId, EnseignantId, EpreuveExamenBlancId, InscriptionId, SessionExamenBlancId,
};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

pub const GERER: &str = "examen_blanc.gerer";
pub const NOTER_SIENNES: &str = "examen_blanc.noter_siennes";
const TYPE: &str = "EXAMEN_BLANC";

// --- Sessions ------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeSession {
    pub annee: AnneeScolaireId,
    pub libelle: String,
    /// Code du niveau, ex. « 10E ».
    pub niveau: String,
    pub serie: Option<String>,
    /// La période est celle du cycle du niveau qui contient ces dates **[AMÉLIORATION]**.
    pub date_debut: Date,
    pub date_fin: Date,
    /// Faux : les notes sont affichées, hors des moyennes de la période (D110).
    pub compte_dans_moyennes: bool,
}

fn non_pondere() -> Erreur {
    Erreur::validation(
        "EXAMEN_BLANC_NON_PONDERE",
        "Le calendrier du cycle n'a pas de poids pour les examens blancs : en donner un, ou ne pas compter cette session dans les moyennes.",
    )
}

async fn pondere(cx: &mut PgConnection, calendrier: Uuid) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM ponderation p JOIN type_evaluation t ON t.id = p.type_evaluation_id
                           WHERE p.calendrier_id = $1 AND t.code = $2 AND p.poids > 0
                             AND p.deleted_at IS NULL) AS "oui!""#,
        calendrier,
        TYPE
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Crée une session en préparation.
pub async fn creer_session(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSession,
) -> Result<SessionExamenBlancId, Erreur> {
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    if d.date_fin < d.date_debut {
        return Err(Erreur::validation(
            "DATES_INCOHERENTES",
            "La session finit le jour où elle commence ou après.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let niveau = sqlx::query!(
            "SELECT id, cycle_id FROM niveau WHERE code = $1 AND deleted_at IS NULL",
            d.niveau.trim()
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("NIVEAU_INCONNU", "Niveau", &d.niveau))?;
        let serie = match d.serie.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(code) => Some(
                sqlx::query_scalar!(
                    "SELECT s.id FROM serie s JOIN niveau_serie ns ON ns.serie_id = s.id
                      WHERE s.code = $1 AND ns.niveau_id = $2 AND ns.deleted_at IS NULL",
                    code,
                    niveau.id
                )
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| inconnu("SERIE_INCONNUE", "Série", code))?,
            ),
        };
        let p = sqlx::query!(
            "SELECT cp.id, cp.calendrier_id, cp.cloturee FROM calendrier_periode cp
               JOIN calendrier k ON k.id = cp.calendrier_id
              WHERE k.annee_scolaire_id = $1 AND k.cycle_id = $2 AND cp.deleted_at IS NULL
                AND $3 BETWEEN cp.date_debut AND cp.date_fin",
            d.annee.0,
            niveau.cycle_id,
            d.date_debut
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Erreur::validation(
                "SESSION_HORS_PERIODE",
                "Les dates de la session doivent tenir dans une période du calendrier du niveau.",
            )
        })?;
        if p.cloturee {
            return Err(Erreur::metier(
                "PERIODE_CLOTUREE",
                "Cette période est clôturée : la session se place dans une période ouverte.",
            ));
        }
        if d.compte_dans_moyennes && !pondere(&mut tx, p.calendrier_id).await? {
            return Err(non_pondere());
        }
        let id = SessionExamenBlancId::nouveau();
        sqlx::query!(
            "INSERT INTO session_examen_blanc (id, ecole_id, annee_scolaire_id, libelle, niveau_id,
                                               serie_id, calendrier_periode_id,
                                               compte_dans_moyennes, date_debut, date_fin,
                                               modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            id.0,
            ctx.ecole_id.0,
            d.annee.0,
            libelle.as_str(),
            niveau.id,
            serie,
            p.id,
            d.compte_dans_moyennes,
            d.date_debut,
            d.date_fin,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

struct SessionLue {
    annee: Uuid,
    statut: StatutSessionExamen,
    version: i64,
    niveau: Uuid,
    serie: Option<Uuid>,
    periode: Uuid,
    calendrier: Uuid,
    compte: bool,
    libelle: String,
}

async fn session_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: SessionExamenBlancId,
) -> Result<SessionLue, Erreur> {
    let s = sqlx::query!(
        "SELECT s.annee_scolaire_id, s.statut, s.version, s.niveau_id, s.serie_id,
                s.calendrier_periode_id, cp.calendrier_id, s.compte_dans_moyennes, s.libelle
           FROM session_examen_blanc s JOIN calendrier_periode cp ON cp.id = s.calendrier_periode_id
          WHERE s.id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL FOR UPDATE OF s",
        id.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "session d'examen blanc",
    })?;
    Ok(SessionLue {
        annee: s.annee_scolaire_id,
        statut: s.statut.parse()?,
        version: s.version,
        niveau: s.niveau_id,
        serie: s.serie_id,
        periode: s.calendrier_periode_id,
        calendrier: s.calendrier_id,
        compte: s.compte_dans_moyennes,
        libelle: s.libelle,
    })
}

fn exiger_statut(s: &SessionLue, attendu: StatutSessionExamen) -> Result<(), Erreur> {
    if s.statut == attendu {
        return Ok(());
    }
    Err(match s.statut {
        StatutSessionExamen::Preparation => Erreur::metier(
            "SESSION_EN_PREPARATION",
            "La session n'est pas encore lancée.",
        ),
        StatutSessionExamen::EnCours => Erreur::metier(
            "SESSION_LANCEE",
            "La session est lancée : ses épreuves ne changent plus.",
        ),
        StatutSessionExamen::Publiee => Erreur::metier(
            "SESSION_PUBLIEE",
            "La session est publiée : la rouvrir d'abord pour corriger.",
        ),
    })
}

fn exiger_version(s: &SessionLue, version: i64) -> Result<(), Erreur> {
    if s.version == version {
        Ok(())
    } else {
        Err(Erreur::modifiee_entre_temps())
    }
}

/// Retire une session encore en préparation.
pub async fn retirer_session(
    pool: &PgPool,
    ctx: &Contexte,
    id: SessionExamenBlancId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let s = session_verrouillee(&mut tx, ctx, id).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        exiger_statut(&s, StatutSessionExamen::Preparation)?;
        exiger_version(&s, version)?;
        sqlx::query!(
            "UPDATE epreuve_examen_blanc SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE session_id = $1 AND deleted_at IS NULL",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE session_examen_blanc SET deleted_at = now(), modifie_par = $2, appareil_id = $3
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

// --- Épreuves ------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeEpreuve {
    /// Code de la matière, au programme du niveau.
    pub matiere: String,
    /// Celui du programme si absent.
    pub coefficient: Option<String>,
    pub date: Date,
    pub heure_debut: Option<Time>,
    pub heure_fin: Option<Time>,
    /// La base de notation du calendrier si absente.
    pub note_sur: Option<String>,
    /// Vide : l'enseignant de la matière dans chaque classe corrige.
    pub correcteur: Option<EnseignantId>,
}

/// Ajoute une épreuve à une session en préparation (une par matière).
pub async fn ajouter_epreuve(
    pool: &PgPool,
    ctx: &Contexte,
    session: SessionExamenBlancId,
    d: &DemandeEpreuve,
) -> Result<EpreuveExamenBlancId, Erreur> {
    let coefficient = d
        .coefficient
        .as_deref()
        .map(|c| Centiemes::lire_positif("coefficient", c))
        .transpose()?;
    let note_sur = d
        .note_sur
        .as_deref()
        .map(|n| Centiemes::lire_positif("note sur", n))
        .transpose()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let s = session_verrouillee(&mut tx, ctx, session).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        exiger_statut(&s, StatutSessionExamen::Preparation)?;
        let m = sqlx::query!(
            r#"SELECT m.id, (g.coefficient * 100)::int8 AS "coefficient!",
                      (k.base_notation * 100)::int8 AS "base!"
                 FROM matiere m
                 JOIN programme g ON g.matiere_id = m.id AND g.annee_scolaire_id = $2
                                 AND g.niveau_id = $3 AND g.deleted_at IS NULL
                                 AND (g.serie_id IS NULL OR g.serie_id IS NOT DISTINCT FROM $4)
                 JOIN calendrier k ON k.id = $5
                WHERE m.code = $1 AND m.deleted_at IS NULL
                ORDER BY g.serie_id NULLS LAST LIMIT 1"#,
            d.matiere.trim(),
            s.annee,
            s.niveau,
            s.serie,
            s.calendrier
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Erreur::validation(
                "EPREUVE_HORS_PROGRAMME",
                format!(
                    "La matière {} n'est pas au programme de ce niveau.",
                    d.matiere.trim()
                ),
            )
        })?;
        let coefficient = coefficient.unwrap_or(Centiemes::depuis_centiemes(m.coefficient));
        let note_sur = note_sur.unwrap_or(Centiemes::depuis_centiemes(m.base));
        let id = EpreuveExamenBlancId::nouveau();
        sqlx::query!(
            "INSERT INTO epreuve_examen_blanc (id, ecole_id, annee_scolaire_id, session_id,
                                               matiere_id, coefficient, date, heure_debut,
                                               heure_fin, note_sur, correcteur_id, modifie_par,
                                               appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6::int8 / 100.0, $7, $8, $9, $10::int8 / 100.0, $11,
                     $12, $13)",
            id.0,
            ctx.ecole_id.0,
            s.annee,
            session.0,
            m.id,
            coefficient.en_centiemes(),
            d.date,
            d.heure_debut,
            d.heure_fin,
            note_sur.en_centiemes(),
            d.correcteur.map(|c| c.0),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Retire une épreuve d'une session en préparation.
pub async fn retirer_epreuve(
    pool: &PgPool,
    ctx: &Contexte,
    epreuve: EpreuveExamenBlancId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let session = sqlx::query_scalar!(
            "SELECT session_id FROM epreuve_examen_blanc
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            epreuve.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "épreuve" })?;
        let s = session_verrouillee(&mut tx, ctx, SessionExamenBlancId(session)).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        exiger_statut(&s, StatutSessionExamen::Preparation)?;
        sqlx::query!(
            "UPDATE epreuve_examen_blanc SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            epreuve.0,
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

// --- Lancer ----------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct Lancement {
    pub version: i64,
    pub classes: usize,
    pub evaluations: usize,
}

/// Lance la session : une évaluation par classe du niveau (et de la série) et par épreuve,
/// sur l'attribution de la matière ; son auteur est le correcteur, sinon l'enseignant de la
/// classe. Refusé tant qu'une classe n'a pas d'enseignant pour une matière d'épreuve : la
/// liste des manques est donnée.
pub async fn lancer_session(
    pool: &PgPool,
    ctx: &Contexte,
    id: SessionExamenBlancId,
    version: i64,
) -> Result<Lancement, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let s = session_verrouillee(&mut tx, ctx, id).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        exiger_statut(&s, StatutSessionExamen::Preparation)?;
        exiger_version(&s, version)?;
        let cloturee = sqlx::query_scalar!(
            "SELECT cloturee FROM calendrier_periode WHERE id = $1 FOR SHARE",
            s.periode
        )
        .fetch_one(&mut *tx)
        .await?;
        if cloturee {
            return Err(Erreur::metier(
                "PERIODE_CLOTUREE",
                "La période de la session est clôturée.",
            ));
        }
        if s.compte && !pondere(&mut tx, s.calendrier).await? {
            return Err(non_pondere());
        }
        let epreuves = sqlx::query!(
            r#"SELECT e.id, e.matiere_id, m.libelle AS matiere, e.date,
                      (e.note_sur * 100)::int8 AS "note_sur!", e.correcteur_id
                 FROM epreuve_examen_blanc e JOIN matiere m ON m.id = e.matiere_id
                WHERE e.session_id = $1 AND e.deleted_at IS NULL ORDER BY e.date, m.libelle"#,
            id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        if epreuves.is_empty() {
            return Err(Erreur::metier(
                "SESSION_SANS_EPREUVE",
                "Ajouter au moins une épreuve avant de lancer la session.",
            ));
        }
        let classes = sqlx::query!(
            "SELECT id, nom, cycle_id FROM classe
              WHERE annee_scolaire_id = $1 AND niveau_id = $2
                AND serie_id IS NOT DISTINCT FROM $3 AND deleted_at IS NULL
              ORDER BY nom FOR SHARE",
            s.annee,
            s.niveau,
            s.serie
        )
        .fetch_all(&mut *tx)
        .await?;
        if classes.is_empty() {
            return Err(Erreur::metier(
                "SESSION_SANS_CLASSE",
                "Aucune classe de ce niveau cette année.",
            ));
        }
        let t = sqlx::query_scalar!("SELECT id FROM type_evaluation WHERE code = $1", TYPE)
            .fetch_one(&mut *tx)
            .await?;
        let mut manques = Vec::new();
        let mut a_creer = Vec::new();
        for c in &classes {
            for e in &epreuves {
                let a = sqlx::query!(
                    "SELECT a.id, a.enseignant_id FROM attribution a
                       JOIN programme g ON g.id = a.programme_id
                      WHERE a.classe_id = $1 AND g.matiere_id = $2 AND a.deleted_at IS NULL
                      FOR SHARE OF a",
                    c.id,
                    e.matiere_id
                )
                .fetch_optional(&mut *tx)
                .await?;
                match a {
                    None => manques.push(format!("{} : {}", c.nom, e.matiere)),
                    Some(a) => a_creer.push((c, e, a)),
                }
            }
        }
        if !manques.is_empty() {
            return Err(Erreur::validation(
                "ATTRIBUTIONS_MANQUANTES",
                format!(
                    "Il manque un enseignant pour : {}. Compléter les attributions avant de lancer.",
                    manques.join(" ; ")
                ),
            ));
        }
        for (c, e, a) in &a_creer {
            sqlx::query!(
                "INSERT INTO evaluation (id, ecole_id, annee_scolaire_id, classe_id, cycle_id,
                                         calendrier_id, calendrier_periode_id, attribution_id,
                                         enseignant_id, type_evaluation_id, libelle, date, note_sur,
                                         compte_dans_moyenne, epreuve_examen_blanc_id,
                                         modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::int8 / 100.0,
                         $14, $15, $16, $17)",
                Uuid::now_v7(),
                ctx.ecole_id.0,
                s.annee,
                c.id,
                c.cycle_id,
                s.calendrier,
                s.periode,
                a.id,
                e.correcteur_id.unwrap_or(a.enseignant_id),
                t,
                format!("{} — {}", s.libelle, e.matiere),
                e.date,
                e.note_sur,
                s.compte,
                e.id,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        let version = changer_statut(&mut tx, ctx, id, StatutSessionExamen::EnCours).await?;
        tx.commit().await?;
        Ok(Lancement {
            version,
            classes: classes.len(),
            evaluations: a_creer.len(),
        })
    })
    .await
}

async fn changer_statut(
    tx: &mut PgConnection,
    ctx: &Contexte,
    id: SessionExamenBlancId,
    statut: StatutSessionExamen,
) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        "UPDATE session_examen_blanc SET statut = $2, modifie_par = $3, appareil_id = $4
          WHERE id = $1 RETURNING version",
        id.0,
        statut.as_str(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *tx)
    .await?)
}

// --- Saisie des notes ------------------------------------------------------------------------

/// Le droit de noter une évaluation d'épreuve (appelé par la saisie des notes) :
/// `examen_blanc.gerer` ou `evaluation.gerer_toutes` ; sinon le correcteur désigné avec
/// `examen_blanc.noter_siennes` ; sans correcteur, l'enseignant de la classe comme pour une
/// évaluation ordinaire. Une session publiée ne se note plus, sauf pendant une réouverture de
/// la période pour la classe (les résultats sont alors refaits à la fermeture).
pub(crate) async fn exiger_droit_de_noter(
    cx: &mut PgConnection,
    ctx: &Contexte,
    epreuve: Uuid,
    enseignant_actuel: Uuid,
    reouverte: bool,
) -> Result<(), Erreur> {
    let e = sqlx::query!(
        "SELECT e.correcteur_id, s.statut FROM epreuve_examen_blanc e
           JOIN session_examen_blanc s ON s.id = e.session_id
          WHERE e.id = $1 FOR SHARE OF s",
        epreuve
    )
    .fetch_one(&mut *cx)
    .await?;
    if e.statut == StatutSessionExamen::Publiee.as_str() && !reouverte {
        return Err(Erreur::metier(
            "SESSION_PUBLIEE",
            "Les résultats de cet examen blanc sont publiés : rouvrir la session pour corriger une note.",
        ));
    }
    let d = droits::de(&mut *cx, ctx).await?;
    if d.exiger(GERER).is_ok() || d.exiger("evaluation.gerer_toutes").is_ok() {
        return Ok(());
    }
    match e.correcteur_id {
        None => crate::evaluation::exiger_droit_sur(cx, ctx, enseignant_actuel).await,
        Some(correcteur) => {
            d.exiger(NOTER_SIENNES)?;
            let lui = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM enseignant WHERE id = $1 AND utilisateur_id = $2
                                   AND deleted_at IS NULL) AS "oui!""#,
                correcteur,
                ctx.utilisateur_id.0
            )
            .fetch_one(&mut *cx)
            .await?;
            if lui {
                Ok(())
            } else {
                Err(Erreur::interdit(GERER))
            }
        }
    }
}

// --- Publier ---------------------------------------------------------------------------------

/// Un résultat calculé, avant d'être écrit.
#[derive(Debug, Clone, PartialEq)]
struct Calcule {
    inscription: Uuid,
    moyenne: Option<Centiemes>,
    rang: Option<u32>,
    mention: Option<Uuid>,
}

/// Les résultats de la session aujourd'hui : chaque élève inscrit dans une classe de la
/// session ; ses notes aux épreuves, avec leurs coefficients.
async fn calculer(
    cx: &mut PgConnection,
    session: Uuid,
    calendrier: Uuid,
) -> Result<(Vec<Calcule>, Centiemes), Erreur> {
    let base = sqlx::query_scalar!(
        r#"SELECT (base_notation * 100)::int8 AS "base!" FROM calendrier WHERE id = $1"#,
        calendrier
    )
    .fetch_one(&mut *cx)
    .await?;
    let base = Centiemes::depuis_centiemes(base);
    let candidats = sqlx::query_scalar!(
        "SELECT i.id FROM inscription i
           JOIN session_examen_blanc s ON s.id = $1
           JOIN classe c ON c.id = i.classe_id AND c.annee_scolaire_id = s.annee_scolaire_id
                        AND c.niveau_id = s.niveau_id AND c.serie_id IS NOT DISTINCT FROM s.serie_id
          WHERE i.statut = 'inscrit' AND i.deleted_at IS NULL
          ORDER BY i.id",
        session
    )
    .fetch_all(&mut *cx)
    .await?;
    let notes = sqlx::query!(
        r#"SELECT n.inscription_id, n.statut, (n.valeur * 100)::int8 AS valeur,
                  (v.note_sur * 100)::int8 AS "note_sur!", v.type_evaluation_id,
                  (e.coefficient * 100)::int8 AS "coefficient!"
             FROM note n
             JOIN evaluation v ON v.id = n.evaluation_id AND v.deleted_at IS NULL
             JOIN epreuve_examen_blanc e ON e.id = v.epreuve_examen_blanc_id
            WHERE e.session_id = $1 AND e.deleted_at IS NULL AND n.deleted_at IS NULL"#,
        session
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut par_eleve: BTreeMap<Uuid, Vec<(Centiemes, NoteACompter)>> = BTreeMap::new();
    for n in notes {
        par_eleve.entry(n.inscription_id).or_default().push((
            Centiemes::depuis_centiemes(n.coefficient),
            NoteACompter {
                statut: n.statut.parse::<StatutNote>()?,
                valeur: n.valeur.map(Centiemes::depuis_centiemes),
                note_sur: Centiemes::depuis_centiemes(n.note_sur),
                type_evaluation: n.type_evaluation_id,
                compte: true,
            },
        ));
    }
    let moyennes: Vec<(Uuid, Option<f64>)> = candidats
        .iter()
        .map(|i| {
            let m = par_eleve
                .get(i)
                .and_then(|notes| moyenne_d_examen(notes, base));
            (*i, m)
        })
        .collect();
    let rangs = classer(&moyennes);
    let mentions = sqlx::query!(
        r#"SELECT id, code, libelle, (seuil_min * 100)::int8 AS "seuil!" FROM mention
            WHERE actif AND deleted_at IS NULL ORDER BY ordre"#
    )
    .fetch_all(&mut *cx)
    .await?;
    let id_mention: BTreeMap<String, Uuid> =
        mentions.iter().map(|m| (m.code.clone(), m.id)).collect();
    let paliers: Vec<Palier> = mentions
        .into_iter()
        .map(|m| Palier {
            code: m.code,
            libelle: m.libelle,
            seuil_min: Centiemes::depuis_centiemes(m.seuil),
        })
        .collect();
    Ok((
        moyennes
            .into_iter()
            .map(|(i, m)| Calcule {
                inscription: i,
                moyenne: m.map(arrondir),
                rang: rangs.get(&i).copied().flatten(),
                mention: mention_de(m, base, &paliers)
                    .and_then(|p| id_mention.get(&p.code).copied()),
            })
            .collect(),
        base,
    ))
}

async fn ecrire(
    tx: &mut PgConnection,
    ctx: &Contexte,
    session: Uuid,
    annee: Uuid,
    resultats: &[Calcule],
    base: Centiemes,
) -> Result<(), Erreur> {
    for r in resultats {
        sqlx::query!(
            "INSERT INTO resultat_examen_blanc (id, ecole_id, annee_scolaire_id, session_id,
                                                inscription_id, moyenne, base_notation, rang,
                                                mention_id, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6::int8 / 100.0, $7::int8 / 100.0, $8, $9, $10, $11)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee,
            session,
            r.inscription,
            r.moyenne.map(Centiemes::en_centiemes),
            base.en_centiemes(),
            r.rang.map(|r| r as i32),
            r.mention,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn annuler_resultats(
    tx: &mut PgConnection,
    ctx: &Contexte,
    session: Uuid,
) -> Result<u64, Erreur> {
    Ok(sqlx::query!(
        "UPDATE resultat_examen_blanc SET statut = 'annule', modifie_par = $2, appareil_id = $3
          WHERE session_id = $1 AND statut = 'valide' AND deleted_at IS NULL",
        session,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?
    .rows_affected())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Publication {
    pub version: i64,
    pub resultats: usize,
    /// Élèves sans aucune épreuve comptée : pas de moyenne ni de rang.
    pub sans_moyenne: usize,
}

/// Publie la session : les résultats sont calculés et figés, visibles des familles.
pub async fn publier_session(
    pool: &PgPool,
    ctx: &Contexte,
    id: SessionExamenBlancId,
    version: i64,
) -> Result<Publication, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let s = session_verrouillee(&mut tx, ctx, id).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        exiger_statut(&s, StatutSessionExamen::EnCours)?;
        exiger_version(&s, version)?;
        let (resultats, base) = calculer(&mut tx, id.0, s.calendrier).await?;
        ecrire(&mut tx, ctx, id.0, s.annee, &resultats, base).await?;
        let version = changer_statut(&mut tx, ctx, id, StatutSessionExamen::Publiee).await?;
        tx.commit().await?;
        Ok(Publication {
            version,
            resultats: resultats.len(),
            sans_moyenne: resultats.iter().filter(|r| r.moyenne.is_none()).count(),
        })
    })
    .await
}

/// Rouvre une session publiée pour corriger : ses résultats sont annulés (et gardés) ; la
/// republication en produit de nouveaux.
pub async fn rouvrir_session(
    pool: &PgPool,
    ctx: &Contexte,
    id: SessionExamenBlancId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let s = session_verrouillee(&mut tx, ctx, id).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        exiger_statut(&s, StatutSessionExamen::Publiee)?;
        exiger_version(&s, version)?;
        annuler_resultats(&mut tx, ctx, id.0).await?;
        let version = changer_statut(&mut tx, ctx, id, StatutSessionExamen::EnCours).await?;
        tx.commit().await?;
        Ok(version)
    })
    .await
}

/// À la fermeture d'une réouverture de la période (D43) : les sessions publiées de la période
/// dont un résultat a changé sont refaites (anciens résultats annulés et gardés). Renvoie le
/// nombre de sessions refaites.
pub(crate) async fn refaire_apres_reouverture(
    tx: &mut PgConnection,
    ctx: &Contexte,
    periode: Uuid,
) -> Result<u32, Erreur> {
    let sessions = sqlx::query!(
        "SELECT s.id, s.annee_scolaire_id, cp.calendrier_id
           FROM session_examen_blanc s JOIN calendrier_periode cp ON cp.id = s.calendrier_periode_id
          WHERE s.calendrier_periode_id = $1 AND s.statut = 'publiee' AND s.deleted_at IS NULL
          ORDER BY s.id FOR UPDATE OF s",
        periode
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut refaites = 0;
    for s in sessions {
        let (nouveaux, base) = calculer(&mut *tx, s.id, s.calendrier_id).await?;
        let actuels: Vec<Calcule> = sqlx::query!(
            r#"SELECT inscription_id, (moyenne * 100)::int8 AS moyenne, rang, mention_id
                 FROM resultat_examen_blanc
                WHERE session_id = $1 AND statut = 'valide' AND deleted_at IS NULL
                ORDER BY inscription_id"#,
            s.id
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| Calcule {
            inscription: r.inscription_id,
            moyenne: r.moyenne.map(Centiemes::depuis_centiemes),
            rang: r.rang.map(|r| r as u32),
            mention: r.mention_id,
        })
        .collect();
        if actuels != nouveaux {
            annuler_resultats(&mut *tx, ctx, s.id).await?;
            ecrire(&mut *tx, ctx, s.id, s.annee_scolaire_id, &nouveaux, base).await?;
            refaites += 1;
        }
    }
    Ok(refaites)
}

// --- Lectures --------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct EpreuveVue {
    pub id: EpreuveExamenBlancId,
    pub matiere: String,
    pub coefficient: Centiemes,
    pub date: Date,
    pub heure_debut: Option<Time>,
    pub heure_fin: Option<Time>,
    pub note_sur: Centiemes,
    pub correcteur: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionVue {
    pub id: SessionExamenBlancId,
    pub version: i64,
    pub libelle: String,
    pub niveau: String,
    pub serie: Option<String>,
    pub periode: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub compte_dans_moyennes: bool,
    pub statut: StatutSessionExamen,
    pub epreuves: Vec<EpreuveVue>,
}

fn exiger_lecture(d: &crate::acces::droits::Droits) -> Result<(), Erreur> {
    if d.exiger(NOTER_SIENNES).is_ok() {
        return Ok(());
    }
    d.exiger(GERER)
}

/// Les sessions de l'année, avec leurs épreuves.
pub async fn sessions(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<SessionVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecture(&droits::de(&mut cx, ctx).await?)?;
    let lignes = sqlx::query!(
        r#"SELECT s.id, s.version, s.libelle, n.code AS niveau, r.code AS "serie?",
                  p.libelle AS periode, s.date_debut, s.date_fin, s.compte_dans_moyennes, s.statut
             FROM session_examen_blanc s
             JOIN niveau n ON n.id = s.niveau_id
             LEFT JOIN serie r ON r.id = s.serie_id
             JOIN calendrier_periode cp ON cp.id = s.calendrier_periode_id
             JOIN periode p ON p.id = cp.periode_id
            WHERE s.annee_scolaire_id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL
            ORDER BY s.date_debut, s.libelle"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut vues = Vec::with_capacity(lignes.len());
    for s in lignes {
        let epreuves = sqlx::query!(
            r#"SELECT e.id, m.libelle AS matiere, (e.coefficient * 100)::int8 AS "coefficient!",
                      e.date, e.heure_debut, e.heure_fin, (e.note_sur * 100)::int8 AS "note_sur!",
                      t.nom || ' ' || t.prenom AS correcteur
                 FROM epreuve_examen_blanc e
                 JOIN matiere m ON m.id = e.matiere_id
                 LEFT JOIN enseignant t ON t.id = e.correcteur_id
                WHERE e.session_id = $1 AND e.deleted_at IS NULL
                ORDER BY e.date, e.heure_debut NULLS LAST, m.libelle"#,
            s.id
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|e| EpreuveVue {
            id: EpreuveExamenBlancId(e.id),
            matiere: e.matiere,
            coefficient: Centiemes::depuis_centiemes(e.coefficient),
            date: e.date,
            heure_debut: e.heure_debut,
            heure_fin: e.heure_fin,
            note_sur: Centiemes::depuis_centiemes(e.note_sur),
            correcteur: e.correcteur,
        })
        .collect();
        vues.push(SessionVue {
            id: SessionExamenBlancId(s.id),
            version: s.version,
            libelle: s.libelle,
            niveau: s.niveau,
            serie: s.serie,
            periode: s.periode,
            date_debut: s.date_debut,
            date_fin: s.date_fin,
            compte_dans_moyennes: s.compte_dans_moyennes,
            statut: s.statut.parse()?,
            epreuves,
        });
    }
    Ok(vues)
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ResultatVue {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: String,
    pub moyenne: Option<Centiemes>,
    pub base_notation: Centiemes,
    pub rang: Option<u32>,
    pub mention: Option<String>,
    pub statut: StatutResultatExamen,
    pub date_generation: OffsetDateTime,
}

/// Les résultats valides d'une session publiée, du premier au dernier (les non classés à la
/// fin) ; avec `historique`, les résultats annulés aussi.
pub async fn resultats(
    pool: &PgPool,
    ctx: &Contexte,
    session: SessionExamenBlancId,
    historique: bool,
) -> Result<Vec<ResultatVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecture(&droits::de(&mut cx, ctx).await?)?;
    sqlx::query!(
        r#"SELECT r.inscription_id, e.nom, e.prenom, c.nom AS "classe?",
                  (r.moyenne * 100)::int8 AS moyenne, (r.base_notation * 100)::int8 AS "base!",
                  r.rang, m.libelle AS "mention?", r.statut, r.date_generation
             FROM resultat_examen_blanc r
             JOIN inscription i ON i.id = r.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN mention m ON m.id = r.mention_id
            WHERE r.session_id = $1 AND r.ecole_id = $2 AND r.deleted_at IS NULL
              AND ($3 OR r.statut = 'valide')
            ORDER BY r.statut DESC, r.date_generation DESC, r.rang NULLS LAST, e.nom_recherche,
                     e.prenom"#,
        session.0,
        ctx.ecole_id.0,
        historique
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(ResultatVue {
            inscription: InscriptionId(r.inscription_id),
            nom: r.nom,
            prenom: r.prenom,
            classe: r.classe.unwrap_or_default(),
            moyenne: r.moyenne.map(Centiemes::depuis_centiemes),
            base_notation: Centiemes::depuis_centiemes(r.base),
            rang: r.rang.map(|r| r as u32),
            mention: r.mention,
            statut: r.statut.parse()?,
            date_generation: r.date_generation,
        })
    })
    .collect()
}
