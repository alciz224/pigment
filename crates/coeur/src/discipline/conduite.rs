//! Réglages de la discipline pour l'année et note de conduite (D118, D120, D122 ; D-043).
//!
//! La note de conduite est facultative (`note_conduite_active`), saisie par période, figée
//! sur le bulletin ; par défaut hors de la moyenne, ou comptée avec un coefficient.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::discipline::{CONDUITE, CONDUITE_SIENNES, PARAMETRER, verifier_reglages_conduite};
use domaine::enums::{EvaluationPendantExclusion, StatutAnnee};
use domaine::id::{AnneeScolaireId, CalendrierPeriodeId, ClasseId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::{Erreur, rejouer};

// --- Réglages -------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReglesDiscipline {
    pub note_conduite_active: bool,
    pub note_conduite_compte_moyenne: bool,
    /// « 1 » ou « 0,5 » ; seulement si la conduite compte dans la moyenne.
    #[serde(default)]
    pub coefficient_conduite: Option<String>,
    pub evaluation_pendant_exclusion: EvaluationPendantExclusion,
    pub afficher_sanctions_bulletin: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReglesVues {
    /// Version de l'année, à rendre pour modifier.
    pub version: i64,
    pub regles: ReglesDiscipline,
}

/// Les réglages de discipline de l'année.
pub async fn reglages_discipline(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<ReglesVues, Erreur> {
    let mut cx = pool.acquire().await?;
    super::lecture::exiger_un_droit(&mut cx, ctx).await?;
    let a = sqlx::query!(
        r#"SELECT version, note_conduite_active, note_conduite_compte_moyenne,
                  (coefficient_conduite * 100)::int8 AS "coefficient?",
                  evaluation_pendant_exclusion, afficher_sanctions_bulletin
             FROM annee_scolaire WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL"#,
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    Ok(ReglesVues {
        version: a.version,
        regles: ReglesDiscipline {
            note_conduite_active: a.note_conduite_active,
            note_conduite_compte_moyenne: a.note_conduite_compte_moyenne,
            coefficient_conduite: a
                .coefficient
                .map(|c| Centiemes::depuis_centiemes(c).to_string()),
            evaluation_pendant_exclusion: a.evaluation_pendant_exclusion.parse()?,
            afficher_sanctions_bulletin: a.afficher_sanctions_bulletin,
        },
    })
}

/// Règle la discipline de l'année ; renvoie la nouvelle version de l'année. Les bulletins
/// déjà faits gardent ce qu'ils avaient (D43). **[HYPOTHÈSE]** `discipline.parametrer`.
pub async fn regler_discipline(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    r: &ReglesDiscipline,
) -> Result<i64, Erreur> {
    let coefficient = r
        .coefficient_conduite
        .as_deref()
        .map(|c| Centiemes::lire_positif("coefficient", c))
        .transpose()
        .map_err(|_| {
            Erreur::validation(
                "VALEUR_INVALIDE",
                "Le coefficient s'écrit comme 1 ou 0,5, plus grand que zéro.",
            )
        })?;
    verifier_reglages_conduite(
        r.note_conduite_active,
        r.note_conduite_compte_moyenne,
        coefficient,
    )?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let a = sqlx::query!(
            "SELECT statut, version FROM annee_scolaire
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            annee.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "année scolaire",
        })?;
        if a.statut == StatutAnnee::Cloturee.as_str() {
            return Err(Erreur::metier(
                "ANNEE_CLOTUREE",
                "Cette année scolaire est clôturée : elle ne se modifie plus.",
            ));
        }
        if a.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        let v = sqlx::query_scalar!(
            "UPDATE annee_scolaire
                SET note_conduite_active = $3, note_conduite_compte_moyenne = $4,
                    coefficient_conduite = $5::int8 / 100.0, evaluation_pendant_exclusion = $6,
                    afficher_sanctions_bulletin = $7, modifie_par = $8, appareil_id = $9
              WHERE id = $1 AND ecole_id = $2 RETURNING version",
            annee.0,
            ctx.ecole_id.0,
            r.note_conduite_active,
            r.note_conduite_compte_moyenne,
            coefficient.map(Centiemes::en_centiemes),
            r.evaluation_pendant_exclusion.as_str(),
            r.afficher_sanctions_bulletin,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(v)
    })
    .await
}

// --- Note de conduite ------------------------------------------------------------------------

/// `note_conduite.saisir`, ou `note_conduite.saisir_siennes` pour la classe dont on est
/// titulaire (D118).
async fn exiger_conduite(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger(CONDUITE).is_ok() {
        return Ok(());
    }
    d.exiger(CONDUITE_SIENNES)
        .map_err(|_| Erreur::interdit(CONDUITE))?;
    let titulaire = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM classe c JOIN enseignant n ON n.id = c.titulaire_id
                           WHERE c.id = $1 AND n.utilisateur_id = $2 AND n.deleted_at IS NULL)
                  AS "oui!""#,
        classe,
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if titulaire {
        Ok(())
    } else {
        Err(Erreur::metier(
            "PAS_TITULAIRE",
            "Seul le titulaire de la classe saisit sa note de conduite.",
        ))
    }
}

struct Cadre {
    annee: Uuid,
    base: Centiemes,
    fermee: bool,
}

/// La classe et la période : même calendrier, conduite active.
async fn cadre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
) -> Result<Cadre, Erreur> {
    let c = sqlx::query!(
        r#"SELECT c.annee_scolaire_id, (k.base_notation * 100)::int8 AS "base!",
                  a.note_conduite_active, outil_periode_fermee(cp.id, c.id) AS "fermee!"
             FROM classe c
             JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
             JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id AND k.cycle_id = c.cycle_id
             JOIN calendrier_periode cp ON cp.calendrier_id = k.id AND cp.id = $3
                                       AND cp.deleted_at IS NULL
            WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL"#,
        classe.0,
        ctx.ecole_id.0,
        periode.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "periode de la classe",
    })?;
    if !c.note_conduite_active {
        return Err(Erreur::metier(
            "CONDUITE_INACTIVE",
            "L'école n'a pas activé la note de conduite pour cette année.",
        ));
    }
    Ok(Cadre {
        annee: c.annee_scolaire_id,
        base: Centiemes::depuis_centiemes(c.base),
        fermee: c.fermee,
    })
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LigneConduite {
    pub inscription: InscriptionId,
    /// « 16 » ou « 15,5 » ; vide : retirer la note saisie.
    #[serde(default)]
    pub valeur: Option<String>,
    #[serde(default)]
    pub appreciation: Option<String>,
    /// Version lue ; vide pour une note pas encore saisie.
    #[serde(default)]
    pub version: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ConduiteEnregistree {
    pub inscription: InscriptionId,
    /// Vide : note retirée.
    pub version: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusConduite {
    pub inscription: InscriptionId,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BilanConduite {
    pub enregistrees: Vec<ConduiteEnregistree>,
    pub refus: Vec<RefusConduite>,
}

fn refus(inscription: InscriptionId, code: &'static str, message: &str) -> RefusConduite {
    RefusConduite {
        inscription,
        code,
        message: message.to_owned(),
    }
}

/// Saisit la note de conduite d'élèves d'une classe pour une période. Une ligne fautive
/// n'empêche pas les autres.
pub async fn saisir_conduite(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
    lignes: &[LigneConduite],
) -> Result<BilanConduite, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        exiger_conduite(&mut tx, ctx, classe.0).await?;
        let k = cadre(&mut tx, ctx, classe, periode).await?;
        annee_ouverte(&mut tx, ctx, k.annee).await?;
        if k.fermee {
            return Err(Erreur::metier(
                "PERIODE_CLOTUREE",
                "Cette période est clôturée pour la classe : la conduite ne se change plus.",
            ));
        }
        let ids: Vec<Uuid> = lignes.iter().map(|l| l.inscription.0).collect();
        let presents: BTreeSet<Uuid> = sqlx::query_scalar!(
            "SELECT id FROM inscription
              WHERE id = ANY($1) AND classe_id = $2 AND deleted_at IS NULL
              ORDER BY id FOR SHARE",
            &ids,
            classe.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        let existantes: BTreeMap<Uuid, (Uuid, i64)> = sqlx::query!(
            "SELECT id, inscription_id, version FROM note_conduite
              WHERE inscription_id = ANY($1) AND calendrier_periode_id = $2
                AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            &ids,
            periode.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| (r.inscription_id, (r.id, r.version)))
        .collect();
        let mut bilan = BilanConduite::default();
        let mut vus = BTreeSet::new();
        for l in lignes {
            let qui = l.inscription;
            if !vus.insert(qui.0) {
                bilan.refus.push(refus(
                    qui,
                    "DEMANDE_EN_DOUBLE",
                    "Cet élève figure deux fois dans la saisie.",
                ));
                continue;
            }
            if !presents.contains(&qui.0) {
                bilan.refus.push(refus(
                    qui,
                    "ELEVE_AUTRE_CLASSE",
                    "Cet élève n'est pas dans cette classe.",
                ));
                continue;
            }
            let valeur = match l
                .valeur
                .as_deref()
                .map(|v| Centiemes::lire("note de conduite", v))
                .transpose()
            {
                Ok(v) => v,
                Err(_) => {
                    bilan.refus.push(refus(
                        qui,
                        "VALEUR_INVALIDE",
                        "La note s'écrit comme 16 ou 15,5 (deux décimales au plus).",
                    ));
                    continue;
                }
            };
            if valeur.is_some_and(|v| v.en_centiemes() < 0 || v > k.base) {
                bilan.refus.push(RefusConduite {
                    inscription: qui,
                    code: "NOTE_HORS_BAREME",
                    message: format!("La note de conduite va de 0 à {}.", k.base),
                });
                continue;
            }
            let appreciation = l
                .appreciation
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty());
            if appreciation.is_some_and(|a| a.chars().count() > 500) {
                bilan.refus.push(refus(
                    qui,
                    "TEXTE_TROP_LONG",
                    "L'appréciation de conduite tient en 500 caractères au plus.",
                ));
                continue;
            }
            let existante = existantes.get(&qui.0);
            if existante.map(|e| e.1) != l.version {
                bilan.refus.push(refus(
                    qui,
                    "MODIFIEE_ENTRE_TEMPS",
                    "Cette note a changé depuis la lecture de la feuille : relire, puis saisir à nouveau.",
                ));
                continue;
            }
            let version = match (existante, valeur) {
                (None, None) => None,
                (Some((id, _)), None) => {
                    sqlx::query!(
                        "UPDATE note_conduite SET deleted_at = now(), modifie_par = $2,
                                appareil_id = $3
                          WHERE id = $1",
                        id,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .execute(&mut *tx)
                    .await?;
                    None
                }
                (Some((id, _)), Some(v)) => Some(
                    sqlx::query_scalar!(
                        "UPDATE note_conduite
                            SET valeur = $2::int8 / 100.0, appreciation = $3, saisie_par = $4,
                                modifie_par = $4, appareil_id = $5
                          WHERE id = $1 RETURNING version",
                        id,
                        v.en_centiemes(),
                        appreciation,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .fetch_one(&mut *tx)
                    .await?,
                ),
                (None, Some(v)) => Some(
                    sqlx::query_scalar!(
                        "INSERT INTO note_conduite (id, ecole_id, annee_scolaire_id, inscription_id,
                                                    calendrier_periode_id, valeur, appreciation,
                                                    saisie_par, modifie_par, appareil_id)
                         VALUES ($1, $2, $3, $4, $5, $6::int8 / 100.0, $7, $8, $8, $9)
                         RETURNING version",
                        Uuid::now_v7(),
                        ctx.ecole_id.0,
                        k.annee,
                        qui.0,
                        periode.0,
                        v.en_centiemes(),
                        appreciation,
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .fetch_one(&mut *tx)
                    .await?,
                ),
            };
            bilan.enregistrees.push(ConduiteEnregistree {
                inscription: qui,
                version,
            });
        }
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ConduiteVue {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub suffixe_homonyme: Option<i16>,
    pub valeur: Option<Centiemes>,
    pub appreciation: Option<String>,
    pub version: Option<i64>,
    /// **[AMÉLIORATION]** Incidents de la période où l'élève est auteur, pour aider la
    /// saisie (jamais un calcul automatique de la note).
    pub incidents_periode: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FeuilleConduite {
    pub base_notation: Centiemes,
    pub periode_fermee: bool,
    pub eleves: Vec<ConduiteVue>,
}

/// La feuille de conduite d'une classe pour une période.
pub async fn feuille_de_conduite(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
) -> Result<FeuilleConduite, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_conduite(&mut cx, ctx, classe.0).await?;
    let k = cadre(&mut cx, ctx, classe, periode).await?;
    let eleves = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme,
                  (n.valeur * 100)::int8 AS "valeur?", n.appreciation AS "appreciation?",
                  n.version AS "version?",
                  (SELECT count(*) FROM implication m JOIN incident x ON x.id = m.incident_id
                     JOIN calendrier_periode cp ON cp.id = $2
                    WHERE m.inscription_id IN (SELECT inscriptions_de_la_chaine(i.id))
                      AND m.role = 'auteur' AND m.deleted_at IS NULL AND x.deleted_at IS NULL
                      AND x.statut <> 'classe_sans_suite'
                      AND x.date BETWEEN cp.date_debut AND cp.date_fin) AS "incidents!"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN note_conduite n ON n.inscription_id = i.id AND n.calendrier_periode_id = $2
                                      AND n.deleted_at IS NULL
            WHERE i.classe_id = $1 AND i.statut = 'inscrit' AND i.deleted_at IS NULL
            ORDER BY e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        classe.0,
        periode.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| ConduiteVue {
        inscription: InscriptionId(r.id),
        nom: r.nom,
        prenom: r.prenom,
        suffixe_homonyme: r.suffixe_homonyme,
        valeur: r.valeur.map(Centiemes::depuis_centiemes),
        appreciation: r.appreciation,
        version: r.version,
        incidents_periode: r.incidents,
    })
    .collect();
    Ok(FeuilleConduite {
        base_notation: k.base,
        periode_fermee: k.fermee,
        eleves,
    })
}
