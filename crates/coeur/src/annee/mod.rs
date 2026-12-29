//! Organisation de l'année : année scolaire, calendriers, programme, classes, attributions
//! (SERVICES.md, tranche T1 ; référence section 7, `server/core/annee.py`).
//!
//! Une année clôturée ne reçoit plus aucune écriture : la base le refuse elle-même
//! (déclencheurs `outil_annee_ouverte`, `annee_scolaire_controler`), et chaque service lit
//! l'année **en la verrouillant en partage** pour qu'une clôture simultanée attende.

pub mod calendrier;
pub mod classes;
pub mod lecture;
pub mod programme;

use std::borrow::Cow;

use domaine::annee::{RefusAnnee, dates_de_l_annee, jours_de_repos, peut_passer, verifier_dates};
use domaine::enums::StatutAnnee;
use domaine::id::AnneeScolaireId;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;

impl From<RefusAnnee> for Erreur {
    fn from(r: RefusAnnee) -> Self {
        Erreur::Metier {
            code: r.code,
            message: Cow::Owned(r.message),
        }
    }
}

/// L'année telle qu'un service annuel la lit.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AnneeLue {
    pub debut: Date,
    pub fin: Date,
}

/// L'année de l'école, verrouillée en partage jusqu'à la fin de la transaction ; refusée si
/// elle est clôturée.
pub(crate) async fn annee_ouverte(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<AnneeLue, Erreur> {
    let a = sqlx::query!(
        "SELECT statut, date_debut, date_fin FROM annee_scolaire
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
        annee,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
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
    Ok(AnneeLue {
        debut: a.date_debut,
        fin: a.date_fin,
    })
}

/// Une valeur référentielle par son code, ou l'erreur `code_erreur`.
pub(crate) fn inconnu(code_erreur: &'static str, quoi: &str, code: &str) -> Erreur {
    Erreur::validation(code_erreur, format!("{quoi} inconnu(e) : {code}."))
}

// --- Ouvrir ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeAnnee {
    /// Code de l'année du référentiel national, ex. « 2026-2027 ».
    pub annee: String,
    pub date_debut: Date,
    pub date_fin: Date,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct AnneeOuverte {
    pub id: AnneeScolaireId,
    /// Lignes de programme reprises de l'année précédente.
    pub programme_reconduit: u64,
    /// Tarifs repris de l'année précédente, avec leur échéancier quand il tient dans l'année.
    pub tarifs_reconduits: u64,
    /// Politiques d'impayés actives reprises de l'année précédente (D68).
    pub politiques_reconduites: u64,
    /// Seuils d'alerte de conduite repris de l'année précédente **[AMÉLIORATION]**.
    pub alertes_reconduites: u64,
    /// Messages automatiques repris de l'année précédente (section 17).
    pub messages_reconduits: u64,
}

/// Ouvre une année en préparation, même si une autre est en cours (D90). Reprend les réglages
/// et le programme de la dernière année de l'école (référence `ouvrir_annee`, `reconduire`).
pub async fn ouvrir_annee(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeAnnee,
) -> Result<AnneeOuverte, Erreur> {
    verifier_dates(d.date_debut, d.date_fin)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("annee.gerer")?;
        let annee_id = sqlx::query_scalar!(
            "SELECT id FROM annee WHERE code = $1 AND actif AND deleted_at IS NULL",
            d.annee
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("ANNEE_INCONNUE", "Année", &d.annee))?;
        dates_de_l_annee(&d.annee, d.date_debut, d.date_fin)?;
        let precedente = sqlx::query!(
            "SELECT id FROM annee_scolaire
              WHERE ecole_id = $1 AND deleted_at IS NULL
              ORDER BY date_debut DESC LIMIT 1",
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = AnneeScolaireId::nouveau();
        // Réglages de l'année précédente reconduits (jours de repos, abandon, assiduité, conduite), ou
        // les valeurs par défaut pour une première année.
        sqlx::query!(
            "INSERT INTO annee_scolaire (id, ecole_id, annee_id, date_debut, date_fin,
                                         jours_de_repos, delai_abandon_jours, mode_appel,
                                         delai_justification_jours, seuil_alerte_absences,
                                         afficher_absences_bulletin, transmettre_absences_transfert,
                                         note_conduite_active, note_conduite_compte_moyenne,
                                         coefficient_conduite, evaluation_pendant_exclusion,
                                         afficher_sanctions_bulletin, modifie_par, appareil_id)
             SELECT $1, $2, $3, $4, $5, coalesce(p.jours_de_repos, '{7}'),
                    coalesce(p.delai_abandon_jours, 30), coalesce(mode_appel_du(p.id, 'infinity'), 'demi_journee'),
                    coalesce(p.delai_justification_jours, 7), p.seuil_alerte_absences,
                    coalesce(p.afficher_absences_bulletin, true),
                    coalesce(p.transmettre_absences_transfert, true),
                    coalesce(p.note_conduite_active, false),
                    coalesce(p.note_conduite_compte_moyenne, false), p.coefficient_conduite,
                    coalesce(p.evaluation_pendant_exclusion, 'exclue'),
                    coalesce(p.afficher_sanctions_bulletin, false), $7, $8
               FROM (VALUES (1)) AS v (x) LEFT JOIN annee_scolaire p ON p.id = $6",
            id.0,
            ctx.ecole_id.0,
            annee_id,
            d.date_debut,
            d.date_fin,
            precedente.as_ref().map(|p| p.id),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        // Le programme se reconduit, puis l'école l'ajuste (D13). Identifiants v7 tirés ici.
        let anciens: Vec<Uuid> = match &precedente {
            None => Vec::new(),
            Some(p) => {
                sqlx::query_scalar!(
                    // Un cycle retiré entre-temps ne revient pas.
                    "SELECT p.id FROM programme p
                       JOIN ecole_cycle e ON e.ecole_id = p.ecole_id AND e.cycle_id = p.cycle_id
                                         AND e.deleted_at IS NULL
                      WHERE p.annee_scolaire_id = $1 AND p.deleted_at IS NULL ORDER BY p.id",
                    p.id
                )
                .fetch_all(&mut *tx)
                .await?
            }
        };
        let nouveaux: Vec<Uuid> = anciens.iter().map(|_| Uuid::now_v7()).collect();
        let programme_reconduit = sqlx::query!(
            "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, serie_id,
                                    matiere_id, coefficient, heures_semaine, type_salle,
                                    modifie_par, appareil_id)
             SELECT n.id, p.ecole_id, $3, p.cycle_id, p.niveau_id, p.serie_id, p.matiere_id,
                    p.coefficient, p.heures_semaine, p.type_salle, $4, $5
               FROM unnest($1::uuid[], $2::uuid[]) AS n (ancien, id)
               JOIN programme p ON p.id = n.ancien",
            &anciens,
            &nouveaux,
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let tarifs_reconduits = match &precedente {
            None => 0,
            Some(p) => {
                crate::finances::reconduire_tarifs(
                    &mut tx,
                    ctx,
                    p.id,
                    id.0,
                    d.date_debut,
                    d.date_fin,
                )
                .await?
            }
        };
        let politiques_reconduites = match &precedente {
            None => 0,
            Some(p) => {
                crate::finances::impayes::reconduire_politiques(&mut tx, ctx, p.id, id.0).await?
            }
        };
        let alertes_reconduites = match &precedente {
            None => 0,
            Some(p) => {
                crate::discipline::seuils::reconduire_seuils(&mut tx, ctx, p.id, id.0).await?
            }
        };
        let messages_reconduits = match &precedente {
            None => 0,
            Some(p) => crate::messages::regles::reconduire(&mut tx, ctx, p.id, id.0).await?,
        };
        tx.commit().await?;
        Ok(AnneeOuverte {
            id,
            messages_reconduits,
            alertes_reconduites,
            programme_reconduit,
            tarifs_reconduits,
            politiques_reconduites,
        })
    })
    .await
}

// --- Paramétrer -----------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ParametresAnnee {
    pub date_debut: Date,
    pub date_fin: Date,
    /// 1 = lundi … 7 = dimanche (D175).
    pub jours_de_repos: Vec<i16>,
    /// Jours d'absence sans exeat avant que la direction statue (D156).
    pub delai_abandon_jours: i16,
}

/// Renvoie la nouvelle version. Les dates ne peuvent pas laisser une période dehors (BD).
pub async fn parametrer_annee(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    p: &ParametresAnnee,
) -> Result<i64, Erreur> {
    verifier_dates(p.date_debut, p.date_fin)?;
    let jours = jours_de_repos(&p.jours_de_repos)?;
    if p.delai_abandon_jours < 0 {
        return Err(Erreur::validation(
            "VALEUR_NON_POSITIVE",
            "Le délai d'abandon est un nombre de jours, zéro ou plus.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("annee.gerer")?;
        let statut = statut_verrouille(&mut tx, ctx, annee, version).await?;
        if statut == StatutAnnee::Cloturee {
            return Err(Erreur::metier(
                "ANNEE_CLOTUREE",
                "Cette année scolaire est clôturée : elle ne se modifie plus.",
            ));
        }
        let nom = sqlx::query_scalar!(
            "SELECT a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $1",
            annee.0
        )
        .fetch_one(&mut *tx)
        .await?;
        dates_de_l_annee(&nom, p.date_debut, p.date_fin)?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE annee_scolaire
                SET date_debut = $3, date_fin = $4, jours_de_repos = $5, delai_abandon_jours = $6,
                    modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 RETURNING version",
            annee.0,
            ctx.ecole_id.0,
            p.date_debut,
            p.date_fin,
            &jours,
            p.delai_abandon_jours,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Le statut de l'année, ligne verrouillée pour modification ; version contrôlée.
async fn statut_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
) -> Result<StatutAnnee, Erreur> {
    let a = sqlx::query!(
        "SELECT statut, version FROM annee_scolaire
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    if a.version != version {
        return Err(Erreur::modifiee_entre_temps());
    }
    Ok(a.statut.parse()?)
}

// --- Démarrer, clôturer ---------------------------------------------------------------

/// Préparation → en cours, si aucune autre année de l'école n'est en cours (D90). Deux
/// démarrages simultanés : la base n'en laisse passer qu'un. Renvoie la nouvelle version.
pub async fn demarrer_annee(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("annee.gerer")?;
        let statut = statut_verrouille(&mut tx, ctx, annee, version).await?;
        peut_passer(statut, StatutAnnee::EnCours)?;
        let en_cours = sqlx::query_scalar!(
            "SELECT a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
              WHERE s.ecole_id = $1 AND s.statut = 'en_cours' AND s.deleted_at IS NULL",
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(code) = en_cours {
            return Err(Erreur::metier(
                "ANNEE_DEJA_EN_COURS",
                format!("L'année {code} est encore en cours : la clôturer d'abord."),
            ));
        }
        // On ne saute pas une année : l'ancienne, jamais démarrée, ne pourrait plus se clôturer.
        let sautee = sqlx::query_scalar!(
            "SELECT a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
              WHERE s.ecole_id = $1 AND s.statut = 'preparation' AND s.deleted_at IS NULL
                AND s.date_debut < (SELECT date_debut FROM annee_scolaire WHERE id = $2)
              ORDER BY s.date_debut LIMIT 1",
            ctx.ecole_id.0,
            annee.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(code) = sautee {
            return Err(Erreur::metier(
                "ANNEE_PRECEDENTE_OUVERTE",
                format!(
                    "L'année {code} n'est pas terminée : la démarrer, puis la clôturer d'abord."
                ),
            ));
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE annee_scolaire SET statut = 'en_cours', modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND ecole_id = $2 RETURNING version",
            annee.0,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Ce qui empêche encore de clôturer l'année.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResteAvantCloture {
    pub sans_classe: i64,
    pub periodes: i64,
    pub reouvertures: i64,
    pub sans_decision: i64,
}

pub(crate) async fn reste_avant_cloture(
    cx: &mut PgConnection,
    annee: AnneeScolaireId,
) -> Result<ResteAvantCloture, Erreur> {
    Ok(sqlx::query_as!(
        ResteAvantCloture,
        r#"SELECT
             (SELECT count(*) FROM inscription WHERE annee_scolaire_id = $1
                 AND statut = 'inscrit' AND classe_id IS NULL AND deleted_at IS NULL) AS "sans_classe!",
             (SELECT count(*) FROM calendrier_periode WHERE annee_scolaire_id = $1
                 AND NOT cloturee AND deleted_at IS NULL) AS "periodes!",
             (SELECT count(*) FROM reouverture_periode WHERE annee_scolaire_id = $1
                 AND fermee_le IS NULL AND deleted_at IS NULL) AS "reouvertures!",
             (SELECT count(*) FROM inscription i WHERE i.annee_scolaire_id = $1
                 AND i.statut = 'inscrit' AND i.deleted_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM decision_fin_annee d
                                  WHERE d.inscription_id = i.id AND d.deleted_at IS NULL)) AS "sans_decision!""#,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// En cours → clôturée, si chaque élève inscrit est dans une classe. Ensuite, plus aucune
/// écriture dans l'année (BD). La condition sur les décisions de fin d'année viendra avec T2.
/// Renvoie la nouvelle version.
pub async fn cloturer_annee(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        crate::base::operation_de_masse(&mut tx).await?;
        droits::de(&mut tx, ctx).await?.exiger("annee.gerer")?;
        let statut = statut_verrouille(&mut tx, ctx, annee, version).await?;
        peut_passer(statut, StatutAnnee::Cloturee)?;
        // Tout élève encore inscrit est dans une classe : sinon il n'aurait ni notes ni
        // décision. Une répartition simultanée écrit une inscription, donc attend la clôture
        // (verrou partagé sur l'année) puis est refusée. Toutes les périodes sont clôturées,
        // aucune réouverture n'est en cours, chaque élève inscrit a sa décision (D34, D97). La
        // base le vérifie aussi, après le verrou de la ligne.
        let r = reste_avant_cloture(&mut tx, annee).await?;
        if r.sans_classe > 0 {
            return Err(Erreur::metier(
                "INSCRIPTIONS_NON_REPARTIES",
                format!("{} élève(s) inscrit(s) dans aucune classe : les répartir avant de clôturer.", r.sans_classe),
            ));
        }
        if r.periodes + r.reouvertures > 0 {
            return Err(Erreur::metier(
                "PERIODES_NON_CLOTUREES",
                format!("{} période(s) ou réouverture(s) encore ouverte(s) : les clôturer avant l'année.", r.periodes + r.reouvertures),
            ));
        }
        if r.sans_decision > 0 {
            return Err(Erreur::metier(
                "DECISIONS_MANQUANTES",
                format!("{} élève(s) sans décision de fin d'année.", r.sans_decision),
            ));
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE annee_scolaire
                SET statut = 'cloturee', cloturee_le = now(), cloturee_par = $3,
                    modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND ecole_id = $2 RETURNING version",
            annee.0,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Annule une année ouverte par erreur : encore en préparation, sans classe, élève, paiement ni
/// jour sans cours (`ANNEE_UTILISEE`, gardé par la base). Ce que l'ouverture avait repris
/// (programme, tarifs, politiques) et ses calendriers disparaissent avec elle ; tout reste au
/// journal. **[AMÉLIORATION]**
pub async fn annuler_ouverture(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("annee.gerer")?;
        if statut_verrouille(&mut tx, ctx, annee, version).await? != StatutAnnee::Preparation {
            return Err(Erreur::metier(
                "ANNEE_DEMARREE",
                "Cette année a déjà démarré : son ouverture ne s'annule plus.",
            ));
        }
        // L'année d'abord : c'est elle qui dit si l'école y travaille déjà.
        sqlx::query!(
            "UPDATE annee_scolaire SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            annee.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        for table in [
            "ponderation",
            "calendrier_periode",
            "calendrier",
            "programme",
            "echeance_tarif",
            "tarif",
            "politique_impaye",
            "regle_notification_modele",
            "regle_notification",
            "seuil_alerte_discipline",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET deleted_at = now(), modifie_par = $2, appareil_id = $3
                  WHERE annee_scolaire_id = $1 AND deleted_at IS NULL"
            )))
            .bind(annee.0)
            .bind(ctx.utilisateur_id.0)
            .bind(ctx.appareil_id.0)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Référentiels utilisés par les services annuels ------------------------------------

/// Le cycle est proposé par l'école (cycle retiré exclu).
pub(crate) async fn exiger_cycle_propose(
    cx: &mut PgConnection,
    ctx: &Contexte,
    cycle: Uuid,
) -> Result<(), Erreur> {
    let propose = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM ecole_cycle
                           WHERE ecole_id = $1 AND cycle_id = $2 AND deleted_at IS NULL) AS "existe!""#,
        ctx.ecole_id.0,
        cycle
    )
    .fetch_one(&mut *cx)
    .await?;
    if !propose {
        return Err(Erreur::metier(
            "CYCLE_NON_PROPOSE",
            "Cette école ne propose pas ce cycle : le déclarer d'abord.",
        ));
    }
    Ok(())
}

/// Un niveau du référentiel, avec son cycle et son libellé.
pub(crate) struct NiveauLu {
    pub id: Uuid,
    pub cycle_id: Uuid,
    pub libelle: String,
}

pub(crate) async fn niveau(cx: &mut PgConnection, code: &str) -> Result<NiveauLu, Erreur> {
    sqlx::query_as!(
        NiveauLu,
        "SELECT id, cycle_id, libelle FROM niveau WHERE code = $1 AND actif AND deleted_at IS NULL",
        code
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| inconnu("NIVEAU_INCONNU", "Niveau", code))
}

/// La série demandée, contrôlée pour ce niveau. `obligatoire` : une classe d'un niveau à
/// séries en a toujours une (D16) ; une ligne de programme peut valoir pour toutes (D13).
pub(crate) async fn serie(
    cx: &mut PgConnection,
    niveau: Uuid,
    code: Option<&str>,
    obligatoire: bool,
) -> Result<Option<Uuid>, Erreur> {
    let series: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT s.id, s.code FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
          WHERE ns.niveau_id = $1 AND ns.deleted_at IS NULL AND s.actif AND s.deleted_at IS NULL",
        niveau
    )
    .map(|r| (r.id, r.code))
    .fetch_all(&mut *cx)
    .await?;
    match code.map(str::trim).filter(|c| !c.is_empty()) {
        None if obligatoire && !series.is_empty() => Err(Erreur::validation(
            "SERIE_REQUISE",
            "Ce niveau a des séries : en choisir une pour la classe.",
        )),
        None => Ok(None),
        Some(_) if series.is_empty() => Err(Erreur::validation(
            "NIVEAU_SANS_SERIE",
            "Ce niveau n'a pas de séries.",
        )),
        Some(c) => series
            .iter()
            .find(|(_, code)| code == c)
            .map(|(id, _)| Some(*id))
            .ok_or_else(|| {
                Erreur::validation(
                    "SERIE_HORS_NIVEAU",
                    format!("La série {c} n'existe pas pour ce niveau."),
                )
            }),
    }
}
