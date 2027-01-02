//! Les gestes d'un appareil (Y3, D-026 points 4 et 5 ; T17, D38).
//!
//! Ce qu'une personne saisit hors réseau part comme un **geste** : une clé tirée par
//! l'appareil, l'heure de l'appareil, et le service à rejouer. Le serveur rejoue le service
//! sous l'identité de la personne : toutes les règles s'appliquent au moment de l'arrivée.
//! La clé est marquée dans la transaction du service (`Contexte::geste`, `geste_marque`) : un
//! geste renvoyé ne s'applique jamais deux fois. Ce qu'il est devenu est gardé dans
//! `geste_recu` (un refus avec son motif) ; une panne n'est pas un refus.

use std::collections::BTreeMap;

use coeur::assiduite::appel::{DemandeAppel, Quand, faire_l_appel};
use coeur::contexte::Contexte;
use coeur::evaluation::notes::{BilanSaisie, LigneNote, NoteEnregistree, saisir_notes};
use coeur::evaluation::{DemandeEvaluation, creer_evaluation_identifiee};
use coeur::{Erreur, Famille};
use domaine::annee::Centiemes;
use domaine::enums::StatutNote;
use domaine::id::{EvaluationId, InscriptionId, UtilisateurId};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::appareil::Horloge;

/// Ce que la personne a fait sur l'appareil.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "nature", rename_all = "snake_case")]
pub enum Action {
    /// Une évaluation créée sur l'appareil, avec l'identifiant qu'il lui a donné.
    CreerEvaluation {
        evaluation: EvaluationId,
        demande: DemandeEvaluation,
    },
    /// Une feuille de notes (versions lues sur l'appareil).
    SaisirNotes {
        evaluation: EvaluationId,
        lignes: Vec<LigneNote>,
    },
    /// L'appel d'une classe (T4). Sa date est celle de l'horloge de l'appareil au moment du
    /// geste, pas un choix (D174).
    FaireLAppel { appel: DemandeAppel },
}

impl Action {
    fn nature(&self) -> &'static str {
        match self {
            Action::CreerEvaluation { .. } => "creer_evaluation",
            Action::SaisirNotes { .. } => "saisir_notes",
            Action::FaireLAppel { .. } => "faire_l_appel",
        }
    }
}

/// Un geste, tel que l'appareil l'envoie.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Geste {
    pub cle: Uuid,
    /// L'heure de l'appareil au moment du geste.
    #[serde(with = "time::serde::rfc3339")]
    pub fait_le: OffsetDateTime,
    #[serde(flatten)]
    pub action: Action,
}

/// Ce qu'un geste est devenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Statut {
    Applique,
    Refuse,
    /// Une note a changé entre-temps (D38) : à trancher par `conflit.resoudre`.
    Conflit,
    /// Conflit tranché pour la valeur de l'appareil.
    Force,
    /// Conflit tranché pour la valeur du serveur.
    Abandonne,
    /// Panne : rien n'est gardé, l'appareil renverra le geste tel quel.
    AReessayer,
}

impl Statut {
    fn as_str(self) -> &'static str {
        match self {
            Statut::Applique => "applique",
            Statut::Refuse => "refuse",
            Statut::Conflit => "conflit",
            Statut::Force => "force",
            Statut::Abandonne => "abandonne",
            Statut::AReessayer => "a_reessayer",
        }
    }

    fn lire(s: &str) -> Statut {
        match s {
            "applique" => Statut::Applique,
            "refuse" => Statut::Refuse,
            "conflit" => Statut::Conflit,
            "force" => Statut::Force,
            _ => Statut::Abandonne,
        }
    }
}

/// L'accusé d'un geste, rendu à l'appareil.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Accuse {
    pub cle: Uuid,
    pub statut: Statut,
    /// Le geste avait déjà été reçu : c'est son accusé d'origine.
    pub deja_recu: bool,
    pub code: Option<String>,
    pub message: Option<String>,
    /// Le bilan du service (évaluation créée, notes enregistrées et refusées, conflits).
    pub resultat: Option<Value>,
}

impl Accuse {
    fn a_reessayer(cle: Uuid, e: Option<&Erreur>) -> Accuse {
        Accuse {
            cle,
            statut: Statut::AReessayer,
            deja_recu: false,
            code: e.map(|e| e.code().to_owned()),
            message: e.map(|e| e.message_utilisateur()),
            resultat: None,
        }
    }
}

/// Le contraire d'une panne : une règle a parlé, le refus est définitif.
fn est_un_refus(e: &Erreur) -> bool {
    !matches!(e.famille(), Famille::Technique)
}

const CONFLIT: &str = "MODIFIEE_ENTRE_TEMPS";

/// Les notes du serveur pour ces élèves (valeur, statut, version), pour montrer les deux
/// valeurs d'un conflit.
async fn notes_du_serveur(
    pool: &PgPool,
    evaluation: EvaluationId,
    inscriptions: &[Uuid],
) -> Result<BTreeMap<Uuid, Value>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT inscription_id, statut, valeur::text AS valeur, version FROM note
            WHERE evaluation_id = $1 AND inscription_id = ANY($2) AND deleted_at IS NULL"#,
        evaluation.0,
        inscriptions
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.inscription_id,
            json!({"statut": r.statut, "valeur": r.valeur, "version": r.version}),
        )
    })
    .collect())
}

/// La même note des deux côtés : deux personnes ont écrit 14, ou l'ont effacée ; il n'y a rien
/// à choisir.
fn pareilles(appareil: &LigneNote, serveur: &Value) -> bool {
    let lue = |v: Option<&str>| v.and_then(|v| Centiemes::lire("note", v).ok());
    let statut = serveur["statut"]
        .as_str()
        .unwrap_or(StatutNote::NonSaisie.as_str());
    statut == appareil.statut.as_str()
        && lue(appareil.valeur.as_deref()) == lue(serveur["valeur"].as_str())
}

/// Le bilan d'une saisie, et ses lignes en conflit (valeur de l'appareil, valeur du serveur).
async fn bilan_de_saisie(
    pool: &PgPool,
    evaluation: EvaluationId,
    lignes: &[LigneNote],
    mut bilan: BilanSaisie,
) -> Result<(Statut, Value), Erreur> {
    let changees: Vec<Uuid> = bilan
        .refus
        .iter()
        .filter(|r| r.code == CONFLIT)
        .map(|r| r.inscription.0)
        .collect();
    let serveur = notes_du_serveur(pool, evaluation, &changees).await?;
    let mut conflits: Vec<Value> = Vec::new();
    for l in lignes
        .iter()
        .filter(|l| changees.contains(&l.inscription.0))
    {
        let ici = serveur.get(&l.inscription.0).unwrap_or(&Value::Null);
        if pareilles(l, ici) {
            bilan.refus.retain(|r| r.inscription != l.inscription);
            bilan.enregistrees.push(NoteEnregistree {
                inscription: l.inscription,
                version: ici["version"].as_i64(),
            });
        } else {
            conflits.push(json!({
                "inscription": l.inscription,
                "appareil": l,
                "serveur": ici,
            }));
        }
    }
    let statut = if conflits.is_empty() {
        Statut::Applique
    } else {
        Statut::Conflit
    };
    Ok((
        statut,
        json!({
            "evaluation": evaluation,
            "enregistrees": bilan.enregistrees,
            "refus": bilan.refus,
            "conflits": conflits,
        }),
    ))
}

/// Rejoue l'action sous l'identité de la personne, la clé du geste marquée.
async fn rejouer_geste(
    pool: &PgPool,
    ctx: &Contexte,
    g: &Geste,
    horloge: Horloge,
) -> Result<(Statut, Value), Erreur> {
    match &g.action {
        Action::CreerEvaluation {
            evaluation,
            demande,
        } => {
            let id = creer_evaluation_identifiee(pool, ctx, *evaluation, demande).await?;
            Ok((Statut::Applique, json!({ "evaluation": id })))
        }
        Action::SaisirNotes { evaluation, lignes } => {
            let bilan = saisir_notes(pool, ctx, *evaluation, lignes).await?;
            bilan_de_saisie(pool, *evaluation, lignes, bilan).await
        }
        Action::FaireLAppel { appel } => {
            let quand = Quand::Appareil {
                fait_le: g.fait_le,
                ecart_secondes: Some(horloge.ecart_secondes),
            };
            let bilan = faire_l_appel(pool, ctx, quand, appel).await?;
            Ok((
                Statut::Applique,
                serde_json::to_value(&bilan).map_err(Erreur::technique)?,
            ))
        }
    }
}

/// L'accusé gardé d'un geste déjà reçu.
async fn accuse_garde(pool: &PgPool, cle: Uuid) -> Result<Option<(Accuse, Uuid, Uuid)>, Erreur> {
    Ok(sqlx::query!(
        "SELECT statut, code, message, resultat, appareil_id, utilisateur_id
           FROM geste_recu WHERE cle = $1",
        cle
    )
    .fetch_optional(pool)
    .await?
    .map(|r| {
        (
            Accuse {
                cle,
                statut: Statut::lire(&r.statut),
                deja_recu: true,
                code: r.code,
                message: r.message,
                resultat: r.resultat,
            },
            r.appareil_id,
            r.utilisateur_id,
        )
    }))
}

/// Reçoit la file de l'appareil, dans l'ordre (la file part avant le tirage, T17). À la
/// première panne, le reste de la file attend : un geste peut dépendre du précédent (des
/// notes, de l'évaluation créée juste avant).
pub async fn recevoir_gestes(
    pool: &PgPool,
    ctx: &Contexte,
    horloge: Horloge,
    gestes: &[Geste],
) -> Result<Vec<Accuse>, Erreur> {
    let mut accuses = Vec::with_capacity(gestes.len());
    let mut en_panne = false;
    for g in gestes {
        if en_panne {
            accuses.push(Accuse::a_reessayer(g.cle, None));
            continue;
        }
        if let Some((accuse, appareil, utilisateur)) = accuse_garde(pool, g.cle).await? {
            if appareil != ctx.appareil_id.0 || utilisateur != ctx.utilisateur_id.0 {
                accuses.push(Accuse {
                    cle: g.cle,
                    statut: Statut::Refuse,
                    deja_recu: false,
                    code: Some("GESTE_D_UN_AUTRE".into()),
                    message: Some(
                        "Cette clé de geste est déjà prise par un autre appareil.".into(),
                    ),
                    resultat: None,
                });
            } else {
                accuses.push(accuse);
            }
            continue;
        }
        let ctx_geste = Contexte {
            geste: Some(g.cle),
            ..*ctx
        };
        let (statut, code, message, resultat, gagnant) =
            match rejouer_geste(pool, &ctx_geste, g, horloge).await {
                Ok((statut, resultat)) => (statut, None, None, Some(resultat), true),
                // Appliqué par un envoi précédent (ou un envoi simultané) dont l'accusé n'est
                // pas encore gardé : c'est ce même geste, pas un refus.
                Err(e) if e.code() == "GESTE_DEJA_APPLIQUE" => {
                    (Statut::Applique, None, None, None, false)
                }
                Err(e) if est_un_refus(&e) => (
                    Statut::Refuse,
                    Some(e.code().to_owned()),
                    Some(e.message_utilisateur()),
                    None,
                    true,
                ),
                Err(e) => {
                    tracing::warn!(cle = %g.cle, erreur = %e, "geste à réessayer");
                    accuses.push(Accuse::a_reessayer(g.cle, Some(&e)));
                    en_panne = true;
                    continue;
                }
            };
        // Le geste qui a réellement passé écrit son accusé ; un doublon simultané ne
        // l'écrase pas (il n'écrit que si rien n'est encore gardé).
        sqlx::query!(
            "INSERT INTO geste_recu (cle, appareil_id, utilisateur_id, nature, contenu, fait_le,
                                     ecart_horloge_secondes, statut, code, message, resultat)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             ON CONFLICT (cle) DO UPDATE
                SET statut = EXCLUDED.statut, code = EXCLUDED.code, message = EXCLUDED.message,
                    resultat = EXCLUDED.resultat
              WHERE $12 AND geste_recu.resultat IS NULL AND geste_recu.statut = 'applique'",
            g.cle,
            ctx.appareil_id.0,
            ctx.utilisateur_id.0,
            g.action.nature(),
            serde_json::to_value(&g.action).map_err(Erreur::technique)?,
            g.fait_le,
            horloge.ecart_secondes,
            statut.as_str(),
            code,
            message,
            resultat,
            gagnant
        )
        .execute(pool)
        .await?;
        let mut accuse = accuse_garde(pool, g.cle)
            .await?
            .map(|(a, _, _)| a)
            .expect("l'accusé vient d'être gardé");
        accuse.deja_recu = !gagnant;
        accuses.push(accuse);
    }
    Ok(accuses)
}

/// Un geste en conflit, à trancher.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GesteEnConflit {
    pub cle: Uuid,
    pub appareil: Uuid,
    pub auteur: UtilisateurId,
    pub nature: String,
    #[serde(with = "time::serde::rfc3339")]
    pub fait_le: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub recu_le: OffsetDateTime,
    pub ecart_horloge_secondes: i32,
    /// Les lignes en conflit, avec la valeur de l'appareil et celle du serveur.
    pub resultat: Option<Value>,
}

/// Les gestes en conflit, les plus anciens d'abord — `conflit.consulter`.
pub async fn gestes_en_conflit(
    pool: &PgPool,
    ctx: &Contexte,
) -> Result<Vec<GesteEnConflit>, Erreur> {
    let mut tx = pool.begin().await?;
    coeur::acces::droits::de(&mut tx, ctx)
        .await?
        .exiger("conflit.consulter")?;
    let gestes = sqlx::query!(
        "SELECT cle, appareil_id, utilisateur_id, nature, fait_le, recu_le,
                ecart_horloge_secondes, resultat
           FROM geste_recu WHERE statut = 'conflit' ORDER BY recu_le, cle"
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|r| GesteEnConflit {
        cle: r.cle,
        appareil: r.appareil_id,
        auteur: UtilisateurId(r.utilisateur_id),
        nature: r.nature,
        fait_le: r.fait_le,
        recu_le: r.recu_le,
        ecart_horloge_secondes: r.ecart_horloge_secondes,
        resultat: r.resultat,
    })
    .collect();
    tx.commit().await?;
    Ok(gestes)
}

/// Comment trancher un conflit (D38).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choix {
    /// La valeur du serveur reste ; le geste est abandonné.
    GarderServeur,
    /// Les notes de l'appareil sont réécrites sur la version actuelle.
    AppliquerAppareil,
}

fn pas_en_conflit() -> Erreur {
    Erreur::metier(
        "GESTE_PAS_EN_CONFLIT",
        "Ce geste n'est pas (ou plus) en conflit : il a peut-être déjà été tranché.",
    )
}

/// Tranche un geste en conflit — `conflit.resoudre` ; l'auteur du geste ne tranche pas son
/// propre conflit (D-026, point 5). La décision est gardée sur le geste (qui, quand). Avec
/// « appliquer l'appareil », les notes sont écrites sous l'identité de la personne qui tranche,
/// avec ses droits ; une note encore changée entre-temps laisse le geste en conflit, avec les
/// nouvelles valeurs.
pub async fn trancher_geste(
    pool: &PgPool,
    ctx: &Contexte,
    cle: Uuid,
    choix: Choix,
) -> Result<Accuse, Erreur> {
    trancher_geste_vu(pool, ctx, cle, choix, None).await
}

/// Ce que la personne a sous les yeux : les versions des notes d'ici, en une empreinte.
pub(crate) fn vu(versions: &BTreeMap<Uuid, Option<i64>>) -> String {
    let texte: String = versions
        .iter()
        .map(|(i, v)| format!("{i}:{};", v.unwrap_or(0)))
        .collect();
    crate::liaison::empreinte(&texte)
}

/// [`trancher_geste`], en refusant d'écraser une note changée depuis que l'écran l'a montrée
/// (`lu` : l'empreinte rendue avec l'écran).
pub(crate) async fn trancher_geste_vu(
    pool: &PgPool,
    ctx: &Contexte,
    cle: Uuid,
    choix: Choix,
    lu: Option<&str>,
) -> Result<Accuse, Erreur> {
    let mut tx = pool.begin().await?;
    coeur::acces::droits::de(&mut tx, ctx)
        .await?
        .exiger("conflit.resoudre")?;
    // Le verrou sur le geste : deux décisions simultanées ne passent pas toutes les deux.
    let g = sqlx::query!(
        "SELECT utilisateur_id, contenu, statut FROM geste_recu WHERE cle = $1 FOR UPDATE",
        cle
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "geste" })?;
    if g.statut != "conflit" {
        return Err(pas_en_conflit());
    }
    if g.utilisateur_id == ctx.utilisateur_id.0 {
        return Err(Erreur::metier(
            "AUTEUR_DU_GESTE",
            "L'auteur de la saisie ne tranche pas son propre conflit : voir la direction.",
        ));
    }
    let (statut, resultat) = match choix {
        Choix::GarderServeur => (Statut::Abandonne, None),
        Choix::AppliquerAppareil => {
            let Ok(Action::SaisirNotes { evaluation, lignes }) =
                serde_json::from_value::<Action>(g.contenu)
            else {
                return Err(pas_en_conflit());
            };
            let resultat_conflit =
                sqlx::query_scalar!("SELECT resultat FROM geste_recu WHERE cle = $1", cle)
                    .fetch_one(&mut *tx)
                    .await?
                    .unwrap_or(Value::Null);
            let en_conflit: Vec<InscriptionId> = resultat_conflit["conflits"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| serde_json::from_value(c["inscription"].clone()).ok())
                .collect();
            let ids: Vec<Uuid> = en_conflit.iter().map(|i| i.0).collect();
            let actuelles = notes_du_serveur(pool, evaluation, &ids).await?;
            let versions = ids
                .iter()
                .map(|i| (*i, actuelles.get(i).and_then(|n| n["version"].as_i64())))
                .collect();
            if lu.is_some_and(|lu| lu != vu(&versions)) {
                return Err(Erreur::modifiee_entre_temps());
            }
            // La valeur de l'appareil, sur la version actuelle du serveur.
            let a_ecrire: Vec<LigneNote> = lignes
                .into_iter()
                .filter(|l| en_conflit.contains(&l.inscription))
                .map(|l| LigneNote {
                    version: actuelles
                        .get(&l.inscription.0)
                        .and_then(|n| n["version"].as_i64()),
                    ..l
                })
                .collect();
            let bilan = saisir_notes(pool, ctx, evaluation, &a_ecrire).await?;
            let (s, r) = bilan_de_saisie(pool, evaluation, &a_ecrire, bilan).await?;
            if s == Statut::Conflit {
                sqlx::query!("UPDATE geste_recu SET resultat = $2 WHERE cle = $1", cle, r)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                return Ok(Accuse {
                    cle,
                    statut: Statut::Conflit,
                    deja_recu: false,
                    code: Some(CONFLIT.into()),
                    message: Some(
                        "Une note a encore changé entre-temps : le conflit reste, avec les nouvelles valeurs.".into(),
                    ),
                    resultat: Some(r),
                });
            }
            (
                Statut::Force,
                Some(json!({ "avant": resultat_conflit, "force": r })),
            )
        }
    };
    sqlx::query!(
        "UPDATE geste_recu
            SET statut = $2, resolu_par = $3, resolu_le = now(),
                resultat = coalesce($4, resultat)
          WHERE cle = $1",
        cle,
        statut.as_str(),
        ctx.utilisateur_id.0,
        resultat
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(accuse_garde(pool, cle)
        .await?
        .map(|(mut a, _, _)| {
            a.deja_recu = false;
            a
        })
        .expect("le geste existe"))
}
