//! Examens nationaux (D107, D108, D111, D-048). L'État les organise : l'école ne gère ni les
//! candidatures ni les épreuves. Elle attend les résultats officiels, recopie le relevé de
//! chaque **admis** (l'État ne fournit que ceux-là), et le relevé fait passer la décision de
//! fin d'année « en attente d'examen » à « admis », au niveau suivant. Les élèves sans relevé
//! restent en attente : l'école tranche elle-même (redoublement ou autre).

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::DecisionFinAnnee;
use domaine::id::{AnneeScolaireId, InscriptionId, ReleveExamenNationalId};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::inconnu;
use crate::contexte::Contexte;
use crate::rejouer;

pub const SAISIR: &str = "examen_national.saisir";
/// Dire qu'un élève n'est pas admis est une décision de fin d'année (D34).
pub const DECIDER: &str = "decision.gerer";

// --- Demandes --------------------------------------------------------------------------------

/// Une épreuve du relevé, recopiée telle quelle.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteReleve {
    /// L'intitulé du relevé, ex. « Mathématiques ».
    pub epreuve: String,
    /// Code de la matière correspondante, si l'école veut la relier.
    #[serde(default)]
    pub matiere: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub note_sur: Option<String>,
    #[serde(default)]
    pub coefficient: Option<String>,
}

/// Ce que dit le relevé ; tout est facultatif, rien n'est recalculé.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuReleve {
    #[serde(default)]
    pub moyenne: Option<String>,
    #[serde(default)]
    pub moyenne_sur: Option<String>,
    #[serde(default)]
    pub mention: Option<String>,
    #[serde(default)]
    pub numero_candidat: Option<String>,
    #[serde(default)]
    pub centre: Option<String>,
    #[serde(default)]
    pub reference_releve: Option<String>,
    #[serde(default)]
    pub notes: Vec<NoteReleve>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LigneReleve {
    pub inscription: InscriptionId,
    /// La série d'orientation, si le niveau suivant en a (ex. après le BEPC).
    #[serde(default)]
    pub serie_suivante: Option<String>,
    #[serde(flatten)]
    pub contenu: ContenuReleve,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeReleves {
    pub annee: AnneeScolaireId,
    /// Code de l'examen : CEE, BEPC, BAC.
    pub examen: String,
    /// La date des résultats : celle de la décision « admis ».
    pub date: Date,
    pub lignes: Vec<LigneReleve>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Signalement {
    pub inscription: InscriptionId,
    pub code: String,
    pub message: String,
}

fn signal(i: InscriptionId, code: &str, message: impl Into<String>) -> Signalement {
    Signalement {
        inscription: i,
        code: code.to_owned(),
        message: message.into(),
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BilanReleves {
    pub enregistres: Vec<(InscriptionId, ReleveExamenNationalId)>,
    /// Décision passée à « admis » par le relevé.
    pub admis: Vec<InscriptionId>,
    /// Relevé enregistré, décision à compléter par l'école (série à choisir, décision à
    /// prendre, élève déjà réinscrit comme redoublant).
    pub a_completer: Vec<Signalement>,
    /// Lignes refusées : rien d'écrit pour elles.
    pub refus: Vec<Signalement>,
}

// --- Lecture des valeurs ---------------------------------------------------------------------

struct NoteLue {
    epreuve: String,
    matiere: Option<Uuid>,
    note: Option<Centiemes>,
    note_sur: Option<Centiemes>,
    coefficient: Option<Centiemes>,
}

struct ContenuLu {
    moyenne: Option<Centiemes>,
    moyenne_sur: Option<Centiemes>,
    mention: Option<String>,
    numero_candidat: Option<String>,
    centre: Option<String>,
    reference_releve: Option<String>,
    notes: Vec<NoteLue>,
}

fn texte(t: &Option<String>) -> Option<String> {
    t.as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

fn nombre(
    champ: &'static str,
    t: &Option<String>,
    positif: bool,
) -> Result<Option<Centiemes>, Erreur> {
    match texte(t) {
        None => Ok(None),
        Some(t) if positif => Ok(Some(Centiemes::lire_positif(champ, &t)?)),
        Some(t) => Ok(Some(Centiemes::lire(champ, &t)?)),
    }
}

fn hors_bareme() -> Erreur {
    Erreur::validation(
        "NOTE_HORS_BAREME",
        "Une note du relevé dépasse sa note maximale.",
    )
}

async fn lire_contenu(cx: &mut PgConnection, c: &ContenuReleve) -> Result<ContenuLu, Erreur> {
    let moyenne = nombre("moyenne", &c.moyenne, false)?;
    let moyenne_sur = nombre("moyenne sur", &c.moyenne_sur, true)?;
    if let (Some(m), Some(s)) = (moyenne, moyenne_sur)
        && m > s
    {
        return Err(hors_bareme());
    }
    let mut notes = Vec::with_capacity(c.notes.len());
    for n in &c.notes {
        let Some(epreuve) = texte(&Some(n.epreuve.clone())) else {
            return Err(Erreur::validation(
                "EPREUVE_SANS_INTITULE",
                "Chaque note du relevé porte l'intitulé de son épreuve.",
            ));
        };
        let note = nombre("note", &n.note, false)?;
        let note_sur = nombre("note sur", &n.note_sur, true)?;
        if let (Some(v), Some(s)) = (note, note_sur)
            && v > s
        {
            return Err(hors_bareme());
        }
        let matiere = match texte(&n.matiere) {
            None => None,
            Some(code) => Some(
                sqlx::query_scalar!(
                    "SELECT id FROM matiere WHERE code = $1 AND deleted_at IS NULL",
                    code
                )
                .fetch_optional(&mut *cx)
                .await?
                .ok_or_else(|| inconnu("MATIERE_INCONNUE", "Matière", &code))?,
            ),
        };
        notes.push(NoteLue {
            epreuve,
            matiere,
            note,
            note_sur,
            coefficient: nombre("coefficient", &n.coefficient, true)?,
        });
    }
    Ok(ContenuLu {
        moyenne,
        moyenne_sur,
        mention: texte(&c.mention),
        numero_candidat: texte(&c.numero_candidat),
        centre: texte(&c.centre),
        reference_releve: texte(&c.reference_releve),
        notes,
    })
}

async fn ecrire_notes(
    tx: &mut PgConnection,
    ctx: &Contexte,
    releve: Uuid,
    annee: Uuid,
    notes: &[NoteLue],
) -> Result<(), Erreur> {
    for (rang, n) in notes.iter().enumerate() {
        sqlx::query!(
            "INSERT INTO note_examen_national (id, ecole_id, annee_scolaire_id, releve_id, ordre,
                                               libelle_epreuve, matiere_id, note, note_sur,
                                               coefficient, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8::int8 / 100.0, $9::int8 / 100.0,
                     $10::int8 / 100.0, $11, $12)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee,
            releve,
            (rang + 1) as i16,
            n.epreuve,
            n.matiere,
            n.note.map(Centiemes::en_centiemes),
            n.note_sur.map(Centiemes::en_centiemes),
            n.coefficient.map(Centiemes::en_centiemes),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Le service des relevés peut changer une décision d'une année close (voir la migration).
async fn autoriser_decisions(tx: &mut PgConnection) -> Result<(), Erreur> {
    sqlx::query_scalar!("SELECT set_config('pigment.releve', 'on', true)")
        .fetch_one(&mut *tx)
        .await?;
    Ok(())
}

/// L'élève est-il déjà inscrit dans l'école une année d'après ?
async fn reinscrit_ensuite(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: Uuid,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM inscription i
                 JOIN annee_scolaire y ON y.id = i.annee_scolaire_id JOIN annee a ON a.id = y.annee_id
                 JOIN inscription j ON j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                                   AND j.deleted_at IS NULL
                 JOIN annee_scolaire y2 ON y2.id = j.annee_scolaire_id
                 JOIN annee a2 ON a2.id = y2.annee_id
                WHERE i.id = $1 AND i.ecole_id = $2 AND a2.code > a.code) AS "oui!""#,
        inscription,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?)
}

// --- Enregistrer -----------------------------------------------------------------------------

/// L'examen d'une demande : son niveau, celui d'après et les séries de ce dernier.
struct ExamenLu {
    id: Uuid,
    niveau: Uuid,
    suivant: Option<Uuid>,
    series: BTreeMap<String, Uuid>,
}

async fn lire_examen(cx: &mut PgConnection, code: &str) -> Result<ExamenLu, Erreur> {
    let x = sqlx::query!(
        r#"SELECT id, niveau_id, outil_niveau_suivant(niveau_id) AS suivant
             FROM examen_national WHERE code = $1 AND actif AND deleted_at IS NULL"#,
        code.trim()
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| inconnu("EXAMEN_INCONNU", "Examen", code))?;
    let series = match x.suivant {
        None => BTreeMap::new(),
        Some(n) => sqlx::query!(
            "SELECT s.code, s.id FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
              WHERE ns.niveau_id = $1 AND ns.deleted_at IS NULL",
            n
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|s| (s.code, s.id))
        .collect(),
    };
    Ok(ExamenLu {
        id: x.id,
        niveau: x.niveau_id,
        suivant: x.suivant,
        series,
    })
}

/// L'année de l'examen, en partage : une clôture attend. Les résultats tombent après son début.
async fn lire_annee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date: Date,
) -> Result<(), Erreur> {
    let debut = sqlx::query_scalar!(
        "SELECT y.date_debut FROM annee_scolaire y WHERE y.id = $1 AND y.ecole_id = $2 FOR SHARE",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    if date < debut {
        return Err(Erreur::validation(
            "DATE_INVALIDE",
            "Les résultats tombent après le début de l'année de l'examen.",
        ));
    }
    Ok(())
}

/// Les inscriptions d'une demande, une seule liste officielle à la fois : deux personnes qui
/// recopient les mêmes noms passent l'une après l'autre, et la seconde lit ce que la première a
/// écrit au lieu de perdre toute sa saisie. L'ordre évite qu'elles s'attendent l'une l'autre.
async fn verrouiller_inscriptions(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscriptions: &[Uuid],
) -> Result<(), Erreur> {
    sqlx::query_scalar!(
        "SELECT id FROM inscription WHERE id = ANY($1) AND ecole_id = $2 ORDER BY id
            FOR NO KEY UPDATE",
        inscriptions,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(())
}

/// Le relevé fait passer la décision à « admis » : en attente, ou « redouble » (il prouve
/// l'admission). Rend ce qu'il reste à faire quand la décision ne peut pas suivre.
async fn admettre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    examen: &ExamenLu,
    qui: InscriptionId,
    serie: Option<Uuid>,
    date: Date,
) -> Result<Result<bool, Signalement>, Erreur> {
    let decision = sqlx::query!(
        "SELECT id, decision FROM decision_fin_annee
          WHERE inscription_id = $1 AND deleted_at IS NULL FOR UPDATE",
        qui.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    let Some(decision) = decision else {
        return Ok(Err(signal(
            qui,
            "DECISION_A_PRENDRE",
            "Relevé enregistré ; la décision de fin d'année de cet élève n'est pas encore prise : le déclarer admis.",
        )));
    };
    match decision.decision.parse::<DecisionFinAnnee>()? {
        DecisionFinAnnee::Admis => return Ok(Ok(false)),
        DecisionFinAnnee::Redouble if reinscrit_ensuite(&mut *cx, ctx, qui.0).await? => {
            return Ok(Err(signal(
                qui,
                "DEJA_REINSCRIT",
                "Relevé enregistré ; l'élève est déjà réinscrit comme redoublant : revoir sa réinscription.",
            )));
        }
        DecisionFinAnnee::Redouble | DecisionFinAnnee::EnAttenteExamen => {}
    }
    if examen.suivant.is_some() && serie.is_none() && !examen.series.is_empty() {
        return Ok(Err(signal(
            qui,
            "SERIE_A_CHOISIR",
            "Relevé enregistré ; le niveau suivant a des séries : choisir la série d'orientation pour passer la décision à admis.",
        )));
    }
    sqlx::query!(
        "UPDATE decision_fin_annee
            SET decision = 'admis', niveau_suivant_id = $2, serie_suivante_id = $3,
                date_decision = $4, modifie_par = $5, appareil_id = $6
          WHERE id = $1",
        decision.id,
        examen.suivant,
        serie,
        date,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(Ok(true))
}

/// Enregistre les relevés des admis d'un examen, en lot (la liste officielle à la main). Chaque
/// ligne est jugée seule : une ligne refusée n'empêche pas les autres.
pub async fn enregistrer_releves(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReleves,
) -> Result<BilanReleves, Erreur> {
    enregistrer(pool, ctx, d, false).await
}

/// Comme [`enregistrer_releves`], pour des noms cochés sur la liste officielle (D-106). Un élève
/// dont le relevé attendait seulement sa série, ou sa réinscription revue, n'est pas refusé : sa
/// décision suit maintenant, son relevé ne change pas.
pub async fn declarer_admis(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReleves,
) -> Result<BilanReleves, Erreur> {
    enregistrer(pool, ctx, d, true).await
}

async fn enregistrer(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReleves,
    completer: bool,
) -> Result<BilanReleves, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(SAISIR)?;
        lire_annee(&mut tx, ctx, d.annee, d.date).await?;
        let examen = lire_examen(&mut tx, &d.examen).await?;
        autoriser_decisions(&mut tx).await?;
        let ids: Vec<Uuid> = d.lignes.iter().map(|l| l.inscription.0).collect();
        verrouiller_inscriptions(&mut tx, ctx, &ids).await?;

        let mut bilan = BilanReleves::default();
        let mut vues = BTreeSet::new();
        for l in &d.lignes {
            let qui = l.inscription;
            if !vues.insert(qui.0) {
                bilan.refus.push(signal(qui, "DEMANDE_EN_DOUBLE", "Cet élève figure deux fois dans la liste."));
                continue;
            }
            let Some(i) = sqlx::query!(
                "SELECT eleve_id, niveau_id, statut FROM inscription
                  WHERE id = $1 AND ecole_id = $2 AND annee_scolaire_id = $3 AND deleted_at IS NULL",
                qui.0,
                ctx.ecole_id.0,
                d.annee.0
            )
            .fetch_optional(&mut *tx)
            .await?
            else {
                bilan.refus.push(signal(qui, "INTROUVABLE", "Cet élève n'était pas inscrit dans l'école cette année-là."));
                continue;
            };
            if i.statut != "inscrit" {
                bilan.refus.push(signal(qui, "ELEVE_PARTI", "Cet élève a quitté l'école en cours d'année : son relevé revient à l'école qu'il a rejointe."));
                continue;
            }
            if i.niveau_id != examen.niveau {
                bilan.refus.push(signal(qui, "RELEVE_AUTRE_NIVEAU", "Cet élève n'est pas dans la classe de cet examen."));
                continue;
            }
            let serie = match texte(&l.serie_suivante) {
                None => None,
                Some(code) => match examen.series.get(&code) {
                    Some(s) => Some(*s),
                    None => {
                        bilan.refus.push(signal(qui, "SERIE_INCONNUE", "Cette série n'existe pas pour le niveau suivant."));
                        continue;
                    }
                },
            };
            let deja = sqlx::query_scalar!(
                "SELECT inscription_id FROM releve_examen_national
                  WHERE eleve_id = $1 AND examen_national_id = $2 AND deleted_at IS NULL",
                i.eleve_id,
                examen.id
            )
            .fetch_optional(&mut *tx)
            .await?;
            match deja {
                None => {
                    let contenu = match lire_contenu(&mut tx, &l.contenu).await {
                        Ok(c) => c,
                        Err(e @ Erreur::Technique { .. }) => return Err(e),
                        Err(e) => {
                            bilan.refus.push(signal(qui, e.code(), e.message_utilisateur()));
                            continue;
                        }
                    };
                    let id = ecrire_releve(&mut tx, ctx, d.annee, qui, i.eleve_id, &examen, &contenu).await?;
                    bilan.enregistres.push((qui, id));
                }
                Some(meme) if completer && meme == qui.0 => {}
                Some(autre) => {
                    bilan.refus.push(signal(
                        qui,
                        "RELEVE_EXISTANT",
                        if autre == qui.0 {
                            "Le relevé de cet élève est déjà enregistré : le corriger plutôt."
                        } else {
                            "Cet élève a déjà été admis à cet examen une autre année."
                        },
                    ));
                    continue;
                }
            }
            match admettre(&mut tx, ctx, &examen, qui, serie, d.date).await? {
                Ok(true) => bilan.admis.push(qui),
                Ok(false) => {}
                Err(s) => bilan.a_completer.push(s),
            }
        }
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}

async fn ecrire_releve(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    qui: InscriptionId,
    eleve: Uuid,
    examen: &ExamenLu,
    contenu: &ContenuLu,
) -> Result<ReleveExamenNationalId, Erreur> {
    let id = ReleveExamenNationalId::nouveau();
    sqlx::query!(
        "INSERT INTO releve_examen_national (id, ecole_id, annee_scolaire_id, inscription_id,
                                             eleve_id, examen_national_id, moyenne,
                                             moyenne_sur, mention, numero_candidat, centre,
                                             reference_releve, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7::int8 / 100.0, $8::int8 / 100.0, $9, $10, $11,
                 $12, $13, $14)",
        id.0,
        ctx.ecole_id.0,
        annee.0,
        qui.0,
        eleve,
        examen.id,
        contenu.moyenne.map(Centiemes::en_centiemes),
        contenu.moyenne_sur.map(Centiemes::en_centiemes),
        contenu.mention,
        contenu.numero_candidat,
        contenu.centre,
        contenu.reference_releve,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    ecrire_notes(&mut *cx, ctx, id.0, annee.0, &contenu.notes).await?;
    Ok(id)
}

// --- Pas sur la liste ------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize)]
pub struct BilanNonAdmis {
    pub redoublent: Vec<InscriptionId>,
    /// Rien d'écrit pour eux.
    pub refus: Vec<Signalement>,
}

/// L'école constate que ces élèves ne sont pas sur la liste officielle (D111) : leur décision
/// « en attente d'examen » passe à « redouble », même l'année close (D34). `decision.gerer`.
pub async fn declarer_non_admis(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    examen: &str,
    inscriptions: &[InscriptionId],
    date: Date,
) -> Result<BilanNonAdmis, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(DECIDER)?;
        lire_annee(&mut tx, ctx, annee, date).await?;
        let examen = lire_examen(&mut tx, examen).await?;
        let ids: Vec<Uuid> = inscriptions.iter().map(|i| i.0).collect();
        verrouiller_inscriptions(&mut tx, ctx, &ids).await?;
        let mut bilan = BilanNonAdmis::default();
        let mut vues = BTreeSet::new();
        for qui in inscriptions.iter().copied() {
            if !vues.insert(qui.0) {
                continue;
            }
            let Some(i) = sqlx::query!(
                r#"SELECT i.niveau_id, i.serie_id, i.statut,
                          EXISTS (SELECT 1 FROM releve_examen_national r
                                   WHERE r.eleve_id = i.eleve_id AND r.examen_national_id = $4
                                     AND r.deleted_at IS NULL) AS "admis!"
                     FROM inscription i
                    WHERE i.id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
                      AND i.deleted_at IS NULL"#,
                qui.0,
                ctx.ecole_id.0,
                annee.0,
                examen.id
            )
            .fetch_optional(&mut *tx)
            .await?
            else {
                bilan.refus.push(signal(
                    qui,
                    "INTROUVABLE",
                    "Cet élève n'était pas inscrit dans l'école cette année-là.",
                ));
                continue;
            };
            if i.statut != "inscrit" || i.niveau_id != examen.niveau {
                bilan.refus.push(signal(
                    qui,
                    "RELEVE_AUTRE_NIVEAU",
                    "Cet élève n'est pas dans la classe de cet examen.",
                ));
                continue;
            }
            if i.admis {
                bilan.refus.push(signal(
                    qui,
                    "RELEVE_EXISTANT",
                    "Cet élève est sur la liste des admis.",
                ));
                continue;
            }
            let Some(decision) = sqlx::query!(
                "SELECT id, decision FROM decision_fin_annee
                  WHERE inscription_id = $1 AND deleted_at IS NULL FOR UPDATE",
                qui.0
            )
            .fetch_optional(&mut *tx)
            .await?
            else {
                bilan.refus.push(signal(
                    qui,
                    "DECISION_A_PRENDRE",
                    "La décision de fin d'année de cet élève n'est pas encore prise.",
                ));
                continue;
            };
            if decision.decision != DecisionFinAnnee::EnAttenteExamen.as_str() {
                bilan.refus.push(signal(
                    qui,
                    "DEJA_DECIDE",
                    "La décision de cet élève est déjà prise.",
                ));
                continue;
            }
            sqlx::query!(
                "UPDATE decision_fin_annee
                    SET decision = 'redouble', niveau_suivant_id = $2, serie_suivante_id = $3,
                        date_decision = $4, modifie_par = $5, appareil_id = $6
                  WHERE id = $1",
                decision.id,
                i.niveau_id,
                i.serie_id,
                date,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            bilan.redoublent.push(qui);
        }
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}

/// Le retour de [`declarer_non_admis`] et d'une décision prise à la main : l'élève attend de
/// nouveau son résultat, même l'année close. Refusé s'il est déjà réinscrit, ou si son relevé est
/// enregistré : c'est lui qu'on retire. `decision.gerer`.
pub async fn remettre_en_attente(
    pool: &PgPool,
    ctx: &Contexte,
    qui: InscriptionId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(DECIDER)?;
        verrouiller_inscriptions(&mut tx, ctx, &[qui.0]).await?;
        let d = sqlx::query!(
            r#"SELECT d.id, d.decision,
                      EXISTS (SELECT 1 FROM releve_examen_national r
                               WHERE r.inscription_id = i.id AND r.deleted_at IS NULL) AS "releve!"
                 FROM decision_fin_annee d
                 JOIN inscription i ON i.id = d.inscription_id AND i.deleted_at IS NULL
                 JOIN examen_national x ON x.niveau_id = i.niveau_id AND x.actif
                                       AND x.deleted_at IS NULL
                WHERE d.inscription_id = $1 AND d.ecole_id = $2 AND d.deleted_at IS NULL
                  FOR UPDATE OF d"#,
            qui.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "décision"
        })?;
        if d.releve || d.decision == DecisionFinAnnee::EnAttenteExamen.as_str() {
            return Err(Erreur::modifiee_entre_temps());
        }
        if reinscrit_ensuite(&mut tx, ctx, qui.0).await? {
            return Err(Erreur::metier(
                "DEJA_REINSCRIT",
                "L'élève est déjà réinscrit : annuler d'abord sa réinscription.",
            ));
        }
        autoriser_decisions(&mut tx).await?;
        sqlx::query!(
            "UPDATE decision_fin_annee
                SET decision = 'en_attente_examen', niveau_suivant_id = NULL,
                    serie_suivante_id = NULL, modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            d.id,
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

// --- Corriger, retirer -----------------------------------------------------------------------

struct ReleveLu {
    annee: Uuid,
    inscription: Uuid,
}

async fn releve_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: ReleveExamenNationalId,
    version: i64,
) -> Result<ReleveLu, Erreur> {
    let r = sqlx::query!(
        "SELECT annee_scolaire_id, inscription_id, version FROM releve_examen_national
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        id.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "relevé" })?;
    if r.version != version {
        return Err(Erreur::modifiee_entre_temps());
    }
    Ok(ReleveLu {
        annee: r.annee_scolaire_id,
        inscription: r.inscription_id,
    })
}

/// Corrige un relevé (erreur de recopie) : tout son contenu est remplacé ; la version et
/// l'auteur gardent la trace. Seule l'école qui l'a saisi le corrige.
pub async fn corriger_releve(
    pool: &PgPool,
    ctx: &Contexte,
    id: ReleveExamenNationalId,
    version: i64,
    c: &ContenuReleve,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(SAISIR)?;
        let r = releve_verrouille(&mut tx, ctx, id, version).await?;
        let contenu = lire_contenu(&mut tx, c).await?;
        let version = sqlx::query_scalar!(
            "UPDATE releve_examen_national
                SET moyenne = $2::int8 / 100.0, moyenne_sur = $3::int8 / 100.0, mention = $4,
                    numero_candidat = $5, centre = $6, reference_releve = $7, modifie_par = $8,
                    appareil_id = $9
              WHERE id = $1 RETURNING version",
            id.0,
            contenu.moyenne.map(Centiemes::en_centiemes),
            contenu.moyenne_sur.map(Centiemes::en_centiemes),
            contenu.mention,
            contenu.numero_candidat,
            contenu.centre,
            contenu.reference_releve,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE note_examen_national SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE releve_id = $1 AND deleted_at IS NULL",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        ecrire_notes(&mut tx, ctx, id.0, r.annee, &contenu.notes).await?;
        tx.commit().await?;
        Ok(version)
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Retrait {
    /// La décision « admis » est revenue en attente d'examen.
    pub decision_remise_en_attente: bool,
}

/// Retire un relevé saisi par erreur : la décision « admis » revient en attente d'examen.
/// Refusé si l'élève est déjà réinscrit dans l'école l'année suivante (`DEJA_REINSCRIT`).
pub async fn retirer_releve(
    pool: &PgPool,
    ctx: &Contexte,
    id: ReleveExamenNationalId,
    version: i64,
) -> Result<Retrait, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(SAISIR)?;
        let r = releve_verrouille(&mut tx, ctx, id, version).await?;
        let decision = sqlx::query!(
            "SELECT id, decision FROM decision_fin_annee
              WHERE inscription_id = $1 AND deleted_at IS NULL FOR UPDATE",
            r.inscription
        )
        .fetch_optional(&mut *tx)
        .await?;
        let admis = decision
            .as_ref()
            .is_some_and(|d| d.decision == DecisionFinAnnee::Admis.as_str());
        if admis && reinscrit_ensuite(&mut tx, ctx, r.inscription).await? {
            return Err(Erreur::metier(
                "DEJA_REINSCRIT",
                "L'élève est déjà réinscrit au niveau suivant : annuler d'abord sa réinscription.",
            ));
        }
        autoriser_decisions(&mut tx).await?;
        sqlx::query!(
            "UPDATE note_examen_national SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE releve_id = $1 AND deleted_at IS NULL",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE releve_examen_national SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        if let Some(d) = decision.filter(|_| admis) {
            sqlx::query!(
                "UPDATE decision_fin_annee
                    SET decision = 'en_attente_examen', niveau_suivant_id = NULL,
                        serie_suivante_id = NULL, modifie_par = $2, appareil_id = $3
                  WHERE id = $1",
                d.id,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(Retrait {
            decision_remise_en_attente: admis,
        })
    })
    .await
}

// --- Lectures --------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteReleveVue {
    pub epreuve: String,
    pub matiere: Option<String>,
    pub note: Option<Centiemes>,
    pub note_sur: Option<Centiemes>,
    pub coefficient: Option<Centiemes>,
}

/// Un relevé, tel que l'école l'a recopié : aussi dans le dossier de fin d'année et au portail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleveVue {
    pub id: ReleveExamenNationalId,
    pub version: i64,
    pub examen: String,
    pub examen_libelle: String,
    /// Le code de l'année de l'examen, ex. « 2026-2027 ».
    pub annee: String,
    pub ecole: String,
    pub moyenne: Option<Centiemes>,
    pub moyenne_sur: Option<Centiemes>,
    pub mention: Option<String>,
    pub numero_candidat: Option<String>,
    pub centre: Option<String>,
    pub reference_releve: Option<String>,
    pub notes: Vec<NoteReleveVue>,
}

/// Les relevés d'un élève (son parcours) que cette base connaît : à l'école, les siens ; au
/// cloud, ceux de toutes les écoles.
pub(crate) async fn releves_de(
    cx: &mut PgConnection,
    eleve: Uuid,
) -> Result<Vec<ReleveVue>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT r.id, r.version, x.code AS examen, x.libelle AS examen_libelle, a.code AS annee,
                  o.nom AS ecole, (r.moyenne * 100)::int8 AS moyenne,
                  (r.moyenne_sur * 100)::int8 AS moyenne_sur, r.mention, r.numero_candidat,
                  r.centre, r.reference_releve
             FROM releve_examen_national r
             JOIN examen_national x ON x.id = r.examen_national_id
             JOIN annee_scolaire y ON y.id = r.annee_scolaire_id
             JOIN annee a ON a.id = y.annee_id
             JOIN ecole o ON o.id = r.ecole_id
            WHERE r.eleve_id = $1 AND r.deleted_at IS NULL
            ORDER BY a.code, x.code"#,
        eleve
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut vues = Vec::with_capacity(lignes.len());
    for r in lignes {
        let notes = sqlx::query!(
            r#"SELECT n.libelle_epreuve, m.libelle AS "matiere?", (n.note * 100)::int8 AS note,
                      (n.note_sur * 100)::int8 AS note_sur,
                      (n.coefficient * 100)::int8 AS coefficient
                 FROM note_examen_national n LEFT JOIN matiere m ON m.id = n.matiere_id
                WHERE n.releve_id = $1 AND n.deleted_at IS NULL ORDER BY n.ordre"#,
            r.id
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|n| NoteReleveVue {
            epreuve: n.libelle_epreuve,
            matiere: n.matiere,
            note: n.note.map(Centiemes::depuis_centiemes),
            note_sur: n.note_sur.map(Centiemes::depuis_centiemes),
            coefficient: n.coefficient.map(Centiemes::depuis_centiemes),
        })
        .collect();
        vues.push(ReleveVue {
            id: ReleveExamenNationalId(r.id),
            version: r.version,
            examen: r.examen,
            examen_libelle: r.examen_libelle,
            annee: r.annee,
            ecole: r.ecole,
            moyenne: r.moyenne.map(Centiemes::depuis_centiemes),
            moyenne_sur: r.moyenne_sur.map(Centiemes::depuis_centiemes),
            mention: r.mention,
            numero_candidat: r.numero_candidat,
            centre: r.centre,
            reference_releve: r.reference_releve,
            notes,
        });
    }
    Ok(vues)
}

/// Où en est un candidat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatCandidat {
    /// Relevé enregistré.
    Admis,
    /// Pas de relevé, décision en attente d'examen : à trancher par l'école s'il n'est pas admis.
    EnAttente,
    /// Pas de relevé, l'école a déjà décidé autre chose.
    Decide,
    /// Pas de relevé ni de décision.
    SansDecision,
}

#[derive(Debug, Clone, Serialize)]
pub struct CandidatVue {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub examen: String,
    pub etat: EtatCandidat,
    pub decision: Option<DecisionFinAnnee>,
    pub releve: Option<(ReleveExamenNationalId, i64)>,
    pub saisi_le: Option<OffsetDateTime>,
}

/// Les élèves des classes d'examen d'une année et leur état : la liste des « sans relevé »
/// est celle des `en_attente`.
pub async fn candidats(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<CandidatVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, c.nom AS "classe?", x.code AS examen,
                  d.decision AS "decision?", r.id AS "releve?", r.version AS "version?",
                  r.created_at AS "saisi_le?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN examen_national x ON x.niveau_id = i.niveau_id AND x.actif AND x.deleted_at IS NULL
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN releve_examen_national r ON r.inscription_id = i.id
                                               AND r.examen_national_id = x.id
                                               AND r.deleted_at IS NULL
            WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY c.nom NULLS LAST, e.nom_recherche, e.prenom, i.id"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let decision = l
            .decision
            .map(|d| d.parse::<DecisionFinAnnee>())
            .transpose()?;
        let etat = match (l.releve, decision) {
            (Some(_), _) => EtatCandidat::Admis,
            (None, Some(DecisionFinAnnee::EnAttenteExamen)) => EtatCandidat::EnAttente,
            (None, Some(_)) => EtatCandidat::Decide,
            (None, None) => EtatCandidat::SansDecision,
        };
        Ok(CandidatVue {
            inscription: InscriptionId(l.id),
            nom: l.nom,
            prenom: l.prenom,
            classe: l.classe,
            examen: l.examen,
            etat,
            decision,
            releve: l.releve.zip(l.version).map(|(r, v)| (ReleveExamenNationalId(r), v)),
            saisi_le: l.saisi_le,
        })
    })
    .collect()
}

/// Les relevés d'un élève de l'école (par une de ses inscriptions).
pub async fn releves(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Vec<ReleveVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(SAISIR)?;
    let eleve = sqlx::query_scalar!(
        "SELECT eleve_id FROM inscription WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    releves_de(&mut cx, eleve).await
}
