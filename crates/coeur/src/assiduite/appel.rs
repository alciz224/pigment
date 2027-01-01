//! Faire l'appel (D49, D58, D59, D174, D176 ; référence `data/assiduite.py` `faire_l_appel`,
//! `appel_de_la_journee`, `_tracer_l_appel`).
//!
//! L'appel est **l'état complet** du moment appelé : un élève signalé et absent de la liste
//! refaite était là, sa ligne est retirée — sauf si une décision a déjà été prise sur elle.
//! Une ligne refusée ne touche pas à ce qui existe pour cet élève. La trace `appel` dit qui
//! l'a fait, à quelle heure de son appareil, et quand le serveur l'a reçu (D174, D176).
//!
//! Deux appels du même moment arrivés dans le désordre : le plus récent selon l'heure de
//! l'appareil l'emporte ; un plus ancien qui arrive ensuite est refusé (D-028, point 3).
//!
//! Souplesse (D-030) : aucun appel n'est obligatoire. En mode « journée », un appel seul est
//! définitif ; le second, s'il est fait, dans n'importe quel ordre et refait autant qu'il le
//! faut, permet de déduire retards et départs. Le mode est celui du jour appelé.

use std::collections::{BTreeMap, BTreeSet};

use domaine::assiduite::{
    absent_a_la_fin, absent_au_debut, deduire_la_journee, verifier_ligne, verifier_moment,
};
use domaine::enums::{DemiJournee, ModeAppel, MomentAppel, StatutAbsence, TypeAbsence};
use domaine::evaluation::inscrit_a_la_date;
use domaine::id::{AnneeScolaireId, AppelId, AttributionId, ClasseId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time, UtcOffset};
use uuid::Uuid;

use super::{date_fr, mode_appel_du};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

/// Quand l'appel a été fait, et donc à quelle date il compte (D174).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quand {
    /// Au bureau, sur le serveur : maintenant.
    Maintenant,
    /// Sur un appareil (geste rejoué) : son heure, contrôlée à la synchronisation (D-026).
    Appareil {
        fait_le: OffsetDateTime,
        ecart_secondes: Option<i32>,
    },
    /// Un appel oublié, rattrapé au bureau pour un jour passé (`absence.saisir`, D-028
    /// point 4). Jamais un jour futur.
    Rattrapage(Date),
}

/// L'avance d'horloge permise à un appareil (D-026, point 6).
const AVANCE_TOLEREE: time::Duration = time::Duration::minutes(5);

fn type_absence() -> TypeAbsence {
    TypeAbsence::Absence
}

/// Un élève qui manque, tel qu'il est signalé.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LigneAppel {
    pub inscription: InscriptionId,
    #[serde(rename = "type", default = "type_absence")]
    pub genre: TypeAbsence,
    #[serde(default)]
    pub minutes_retard: Option<i16>,
    #[serde(default)]
    pub heure_depart: Option<Time>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeAppel {
    pub classe: ClasseId,
    pub demi_journee: DemiJournee,
    /// En mode par cours : le cours appelé.
    #[serde(default)]
    pub attribution: Option<AttributionId>,
    /// En mode journée : lequel des deux appels ; vide = celui du début.
    #[serde(default)]
    pub moment: Option<MomentAppel>,
    pub manquants: Vec<LigneAppel>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusLigne {
    pub inscription: InscriptionId,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BilanAppel {
    pub appel: AppelId,
    pub date: Date,
    /// Élèves signalés (absents, retards, départs) après cet appel.
    pub signales: i32,
    /// Lignes retirées : l'élève était là.
    pub retires: i32,
    pub refus: Vec<RefusLigne>,
}

fn refus(inscription: InscriptionId, code: &'static str, message: &str) -> RefusLigne {
    RefusLigne {
        inscription,
        code,
        message: message.to_owned(),
    }
}

/// Ce qui sera écrit pour un élève.
struct Cible {
    genre: TypeAbsence,
    minutes_retard: Option<i16>,
    heure_depart: Option<Time>,
    commentaire: Option<String>,
}

struct Existante {
    id: Uuid,
    genre: TypeAbsence,
}

/// Droit de faire cet appel : `absence.saisir` partout ; `absence.saisir_siennes` dans une
/// classe où l'on enseigne, et en mode par cours pour son propre cours (référence
/// `peut_faire_l_appel`). Rend vrai si le droit vaut partout.
pub(super) async fn exiger_droit(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
    attribution: Option<Uuid>,
) -> Result<bool, Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger("absence.saisir").is_ok() {
        return Ok(true);
    }
    d.exiger("absence.saisir_siennes")
        .map_err(|_| Erreur::interdit("absence.saisir"))?;
    let sien = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                           WHERE a.classe_id = $1 AND a.ecole_id = $2 AND e.utilisateur_id = $3
                             AND ($4::uuid IS NULL OR a.id = $4)
                             AND a.deleted_at IS NULL AND e.deleted_at IS NULL) AS "existe!""#,
        classe,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        attribution
    )
    .fetch_one(&mut *cx)
    .await?;
    if sien {
        return Ok(false);
    }
    Err(match attribution {
        Some(_) => Erreur::metier(
            "PAS_SON_COURS",
            "Ce cours n'est pas le vôtre : on ne signale que les absents de son propre cours.",
        ),
        None => Erreur::metier(
            "PAS_SA_CLASSE",
            "Vous n'enseignez pas dans cette classe : l'appel y revient au surveillant ou à la direction.",
        ),
    })
}

/// Comme `exiger_droit`, et le remplaçant d'une séance de la classe ce jour-là fait l'appel
/// (D105, M9b).
pub(super) async fn exiger_droit_du_jour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
    attribution: Option<Uuid>,
    quand: Quand,
) -> Result<bool, Erreur> {
    match exiger_droit(cx, ctx, classe, attribution).await {
        Err(e) if matches!(e.code(), "PAS_SON_COURS" | "PAS_SA_CLASSE") => {
            let (date, _, _) = dater(quand, false)?;
            if crate::emploi_du_temps::jour::remplace_ce_jour(
                cx,
                ctx,
                ClasseId(classe),
                attribution.map(AttributionId),
                date,
            )
            .await?
            {
                Ok(false)
            } else {
                Err(e)
            }
        }
        r => r,
    }
}

/// La date de l'appel, l'heure retenue et l'écart d'horloge (D174, D-028 point 4).
pub(super) fn dater(
    quand: Quand,
    partout: bool,
) -> Result<(Date, OffsetDateTime, Option<i32>), Erreur> {
    let maintenant = OffsetDateTime::now_utc();
    // Conakry est à l'heure UTC, sans heure d'été.
    let jour = |t: OffsetDateTime| t.to_offset(UtcOffset::UTC).date();
    match quand {
        Quand::Maintenant => Ok((jour(maintenant), maintenant, None)),
        Quand::Appareil {
            fait_le,
            ecart_secondes,
        } => {
            // Jamais un jour futur (D-028, point 4) : un téléphone en avance daterait de demain.
            if jour(fait_le) > jour(maintenant + AVANCE_TOLEREE) {
                return Err(Erreur::validation(
                    "DATE_FUTURE",
                    "L'heure de ce téléphone est en avance : la régler, puis refaire l'appel.",
                ));
            }
            Ok((jour(fait_le), fait_le, ecart_secondes))
        }
        Quand::Rattrapage(date) => {
            if !partout {
                return Err(Erreur::interdit("absence.saisir"));
            }
            if date > jour(maintenant) {
                return Err(Erreur::validation(
                    "DATE_FUTURE",
                    "On ne fait pas l'appel d'un jour qui n'est pas encore arrivé.",
                ));
            }
            Ok((date, maintenant, None))
        }
    }
}

/// Un seul appel (ou signalement) à la fois pour ce moment d'une classe.
pub(super) async fn verrouiller_le_moment(
    cx: &mut PgConnection,
    classe: Uuid,
    date: Date,
    demi: &str,
    attribution: Option<Uuid>,
) -> Result<(), Erreur> {
    let cle = format!(
        "appel:{classe}:{date}:{demi}:{}",
        attribution.map(|a| a.to_string()).unwrap_or_default()
    );
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", cle)
        .execute(&mut *cx)
        .await?;
    Ok(())
}

/// Fait (ou refait) l'appel d'une classe. Une ligne fautive n'empêche pas les autres.
pub async fn faire_l_appel(
    pool: &PgPool,
    ctx: &Contexte,
    quand: Quand,
    d: &DemandeAppel,
) -> Result<BilanAppel, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let c = sqlx::query!(
            "SELECT annee_scolaire_id FROM classe
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        let attribution = d.attribution.map(|a| a.0);
        let partout = exiger_droit_du_jour(&mut tx, ctx, d.classe.0, attribution, quand).await?;
        // L'année en partage : son mode ne change pas pendant l'appel.
        let annee = annee_ouverte(&mut tx, ctx, c.annee_scolaire_id).await?;
        let (date, fait_le, ecart) = dater(quand, partout)?;
        if date < annee.debut || date > annee.fin {
            return Err(Erreur::validation(
                "HORS_ANNEE",
                "Cette date ne tombe pas dans l'année scolaire.",
            ));
        }
        // Le mode en vigueur ce jour-là (D-030).
        let mode = mode_appel_du(&mut tx, AnneeScolaireId(c.annee_scolaire_id), date).await?;
        let moment_appele = match mode {
            ModeAppel::Journee => Some(d.moment.unwrap_or(MomentAppel::Debut)),
            _ => d.moment,
        };
        verifier_moment(mode, d.demi_journee, attribution.is_some(), moment_appele)?;
        if let Some(a) = attribution {
            let de_la_classe = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM attribution
                                   WHERE id = $1 AND classe_id = $2 AND deleted_at IS NULL) AS "existe!""#,
                a,
                d.classe.0
            )
            .fetch_one(&mut *tx)
            .await?;
            if !de_la_classe {
                return Err(Erreur::metier(
                    "COURS_AUTRE_CLASSE",
                    "Ce cours n'est pas celui de cette classe.",
                ));
            }
        }
        let demi = d.demi_journee.as_str();
        let ferme: Option<String> = sqlx::query_scalar!(
            "SELECT pas_de_cours($1, $2, $3) AS libelle",
            d.classe.0,
            date,
            demi
        )
        .fetch_one(&mut *tx)
        .await?;
        if let Some(libelle) = ferme {
            return Err(Erreur::metier(
                "PAS_DE_COURS",
                format!("Pas de cours le {} : {libelle}.", date_fr(date)),
            ));
        }

        // Un seul appel à la fois pour ce moment ; en mode journée, les deux appels du jour se
        // suivent (chacun lit ce que l'autre a laissé).
        verrouiller_le_moment(&mut tx, d.classe.0, date, demi, attribution).await?;
        let moment = moment_appele.map(|m| m.as_str());
        let traces = sqlx::query!(
            "SELECT id, moment, fait_le FROM appel
              WHERE classe_id = $1 AND date = $2 AND demi_journee = $3
                AND attribution_id IS NOT DISTINCT FROM $4 AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            d.classe.0,
            date,
            demi,
            attribution
        )
        .fetch_all(&mut *tx)
        .await?;
        let existant = traces.iter().find(|t| t.moment.as_deref() == moment);
        if let Some(t) = existant
            && t.fait_le > fait_le
        {
            return Err(Erreur::metier(
                "APPEL_PLUS_RECENT",
                "Un appel plus récent de ce moment est déjà arrivé : celui-ci, fait avant, ne le remplace pas.",
            ));
        }
        // L'autre appel de la journée est-il fait ?
        let autre_fait = moment_appele.is_some_and(|m| {
            let autre = match m {
                MomentAppel::Debut => "fin",
                MomentAppel::Fin => "debut",
            };
            traces.iter().any(|t| t.moment.as_deref() == Some(autre))
        });

        // Les élèves de la classe, en partage : un changement de classe attend l'appel.
        let inscriptions: BTreeMap<Uuid, (Date, Option<Date>)> = sqlx::query!(
            "SELECT id, date_entree, date_sortie FROM inscription
              WHERE classe_id = $1 AND ecole_id = $2 AND deleted_at IS NULL
              ORDER BY id FOR SHARE",
            d.classe.0,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|i| (i.id, (i.date_entree, i.date_sortie)))
        .collect();
        let ids: Vec<Uuid> = inscriptions.keys().copied().collect();
        let mut existantes: BTreeMap<Uuid, Existante> = BTreeMap::new();
        for r in sqlx::query!(
            "SELECT id, inscription_id, type FROM absence
              WHERE classe_id = $1 AND date = $2 AND demi_journee = $3
                AND attribution_id IS NOT DISTINCT FROM $4 AND inscription_id = ANY($5)
                AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            d.classe.0,
            date,
            demi,
            attribution,
            &ids
        )
        .fetch_all(&mut *tx)
        .await?
        {
            existantes.insert(
                r.inscription_id,
                Existante {
                    id: r.id,
                    genre: r.r#type.parse()?,
                },
            );
        }

        // Les lignes de l'appel, jugées une à une.
        let mut bilan_refus = Vec::new();
        let mut touches: BTreeSet<Uuid> = BTreeSet::new();
        let mut signales: BTreeMap<Uuid, Cible> = BTreeMap::new();
        for l in &d.manquants {
            let qui = l.inscription;
            if !touches.insert(qui.0) {
                bilan_refus.push(refus(
                    qui,
                    "DEMANDE_EN_DOUBLE",
                    "Cet élève figure deux fois dans l'appel.",
                ));
                continue;
            }
            let Some((entree, sortie)) = inscriptions.get(&qui.0) else {
                bilan_refus.push(refus(
                    qui,
                    "ELEVE_AUTRE_CLASSE",
                    "Cet élève n'est pas dans cette classe.",
                ));
                continue;
            };
            if !inscrit_a_la_date(date, *entree, *sortie) {
                bilan_refus.push(refus(
                    qui,
                    "ABSENCE_HORS_INSCRIPTION",
                    "Cet élève n'était pas inscrit ce jour-là : vérifier sa date d'entrée ou de départ.",
                ));
                continue;
            }
            // D122 : un élève exclu temporairement ce jour-là n'est pas noté absent ; sa
            // ligne est refusée, le reste de l'appel passe (T7).
            let exclu = sqlx::query_scalar!(
                r#"SELECT exclu_ce_jour_la($1, $2) AS "exclu!""#,
                qui.0,
                date
            )
            .fetch_one(&mut *tx)
            .await?;
            if exclu {
                bilan_refus.push(refus(
                    qui,
                    "ELEVE_EXCLU",
                    "Cet élève est exclu temporairement ce jour-là : il n'est pas noté absent.",
                ));
                continue;
            }
            if let Err(r) = verifier_ligne(mode, l.genre, l.minutes_retard, l.heure_depart) {
                bilan_refus.push(RefusLigne {
                    inscription: qui,
                    code: r.code,
                    message: r.message,
                });
                continue;
            }
            let commentaire = l
                .commentaire
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_owned);
            signales.insert(
                qui.0,
                Cible {
                    genre: l.genre,
                    minutes_retard: l.minutes_retard,
                    heure_depart: l.heure_depart,
                    commentaire,
                },
            );
        }
        let refuses: BTreeSet<Uuid> = touches
            .iter()
            .filter(|i| !signales.contains_key(i))
            .copied()
            .collect();

        // Ce qui sera écrit, et ce qui partira, selon le moment.
        let (cibles, a_retirer): (BTreeMap<Uuid, Cible>, Vec<Uuid>) = match moment_appele {
            None => {
                let retirer = existantes
                    .iter()
                    .filter(|(i, _)| !signales.contains_key(i) && !refuses.contains(i))
                    .map(|(_, e)| e.id)
                    .collect();
                (signales, retirer)
            }
            Some(m) => {
                let appeles: BTreeSet<Uuid> = signales.keys().copied().collect();
                let journee = if autre_fait {
                    // Les deux appels sont faits : l'autre se relit dans ce qu'il a laissé.
                    let laisses: BTreeSet<Uuid> = existantes
                        .iter()
                        .filter(|(i, e)| {
                            !refuses.contains(i)
                                && match m {
                                    MomentAppel::Debut => absent_a_la_fin(e.genre),
                                    MomentAppel::Fin => absent_au_debut(e.genre),
                                }
                        })
                        .map(|(i, _)| *i)
                        .collect();
                    match m {
                        MomentAppel::Debut => deduire_la_journee(&appeles, &laisses),
                        MomentAppel::Fin => deduire_la_journee(&laisses, &appeles),
                    }
                } else {
                    // Un appel seul est définitif : ses absents le sont pour la journée.
                    appeles
                        .iter()
                        .map(|i| (*i, TypeAbsence::Absence))
                        .collect()
                };
                let mut cibles = BTreeMap::new();
                for (i, genre) in journee {
                    let commentaire = signales.get_mut(&i).and_then(|c| c.commentaire.take());
                    cibles.insert(
                        i,
                        Cible {
                            genre,
                            minutes_retard: None,
                            heure_depart: None,
                            commentaire,
                        },
                    );
                }
                let retirer = existantes
                    .iter()
                    .filter(|(i, e)| {
                        !cibles.contains_key(i)
                            && !refuses.contains(i)
                            // Seul, l'appel ne retire que ce qu'un appel seul a pu écrire : un
                            // départ signalé pendant la journée reste.
                            && (autre_fait || e.genre == TypeAbsence::Absence)
                    })
                    .map(|(_, e)| e.id)
                    .collect();
                (cibles, retirer)
            }
        };

        for (inscription, cible) in &cibles {
            match existantes.get(inscription) {
                Some(e) => {
                    sqlx::query!(
                        "UPDATE absence
                            SET type = $2, minutes_retard = $3,
                                signale_hors_appel = signale_hors_appel AND $2 = 'depart_anticipe',
                                heure_depart = CASE WHEN $2 = 'depart_anticipe'
                                                    THEN coalesce($4, heure_depart) END,
                                commentaire = coalesce($5, commentaire),
                                modifie_par = $6, appareil_id = $7
                          WHERE id = $1",
                        e.id,
                        cible.genre.as_str(),
                        cible.minutes_retard,
                        cible.heure_depart,
                        cible.commentaire,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query!(
                        "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id,
                                              date, demi_journee, attribution_id, type, minutes_retard,
                                              heure_depart, commentaire,
                                              signalee_par, modifie_par, appareil_id)
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13, $14)",
                        Uuid::now_v7(),
                        ctx.ecole_id.0,
                        c.annee_scolaire_id,
                        d.classe.0,
                        inscription,
                        date,
                        demi,
                        attribution,
                        cible.genre.as_str(),
                        cible.minutes_retard,
                        cible.heure_depart,
                        cible.commentaire,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        // Une décision prise (justificatif déposé, accepté ou refusé) reste, et un départ
        // signalé hors appel aussi (D59).
        let retires = sqlx::query!(
            "UPDATE absence SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE id = ANY($1) AND statut = $2 AND NOT signale_hors_appel",
            &a_retirer,
            StatutAbsence::NonJustifiee.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected() as i32;

        let nombre = cibles.len() as i32;
        let appel = match existant {
            Some(t) => {
                sqlx::query!(
                    "UPDATE appel SET fait_par = $2, fait_le = $3, recu_le = now(),
                                      ecart_horloge_secondes = $4, signales = $5,
                                      modifie_par = $2, appareil_id = $6
                      WHERE id = $1",
                    t.id,
                    ctx.utilisateur_id.0,
                    fait_le,
                    ecart,
                    nombre,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                AppelId(t.id)
            }
            None => {
                let id = AppelId::nouveau();
                sqlx::query!(
                    "INSERT INTO appel (id, ecole_id, annee_scolaire_id, classe_id, date, demi_journee,
                                        attribution_id, moment, fait_par, fait_le, recu_le,
                                        ecart_horloge_secondes, signales, modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now(), $11, $12, $9, $13)",
                    id.0,
                    ctx.ecole_id.0,
                    c.annee_scolaire_id,
                    d.classe.0,
                    date,
                    demi,
                    attribution,
                    moment,
                    ctx.utilisateur_id.0,
                    fait_le,
                    ecart,
                    nombre,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                id
            }
        };
        tx.commit().await?;
        Ok(BilanAppel {
            appel,
            date,
            signales: nombre,
            retires,
            refus: bilan_refus,
        })
    })
    .await
}
