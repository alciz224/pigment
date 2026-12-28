//! Finances (section 13 de la référence ; `data/finances.py`). Sous-étape F1 : ce que
//! l'école paramètre — modes de paiement acceptés, types de frais, tarifs, échéanciers.
//!
//! Chaque école décide de tout, chaque année (D60, D61) ; rien n'est imposé (D-032 point 1).

pub mod caisse;
pub mod compte;
pub mod eleves;
pub mod impayes;
pub mod lecture;
pub mod reglages;

use domaine::enums::CategorieFrais;
use domaine::finances::{
    Echeance, Modele, code_de_frais, decaler_d_un_an, proposer, reajuster, verifier_echeancier,
    verifier_tarif,
};
use domaine::id::{AnneeScolaireId, TarifId, TypeFraisId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{AnneeLue, annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

async fn verrou(cx: &mut PgConnection, cle: String) -> Result<(), Erreur> {
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", cle)
        .execute(&mut *cx)
        .await?;
    Ok(())
}

// --- Modes de paiement acceptés (D65) ---------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModeAccepte {
    pub code: String,
    pub libelle: String,
    pub reference_obligatoire: bool,
}

/// Fixe la liste complète des modes que l'école accepte à sa caisse.
pub async fn accepter_modes(
    pool: &PgPool,
    ctx: &Contexte,
    codes: &[String],
) -> Result<Vec<ModeAccepte>, Erreur> {
    let mut voulus: Vec<String> = codes.iter().map(|c| c.trim().to_uppercase()).collect();
    voulus.sort();
    voulus.dedup();
    if voulus.is_empty() {
        return Err(Erreur::validation(
            "AU_MOINS_UN_MODE",
            "Une école accepte au moins un mode de paiement : sans cela, sa caisse ne peut rien encaisser.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        verrou(&mut tx, format!("modes:{}", ctx.ecole_id.0)).await?;
        let mut ids = Vec::new();
        for code in &voulus {
            ids.push(
                sqlx::query_scalar!(
                    "SELECT id FROM mode_paiement WHERE code = $1 AND actif AND deleted_at IS NULL",
                    code
                )
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| inconnu("MODE_PAIEMENT_INCONNU", "Mode de paiement", code))?,
            );
        }
        sqlx::query!(
            "UPDATE ecole_mode_paiement SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE ecole_id = $1 AND deleted_at IS NULL AND mode_paiement_id <> ALL($2)",
            ctx.ecole_id.0,
            &ids,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let nouveaux: Vec<Uuid> = ids.iter().map(|_| Uuid::now_v7()).collect();
        sqlx::query!(
            "INSERT INTO ecole_mode_paiement (id, ecole_id, mode_paiement_id, modifie_par, appareil_id)
             SELECT n.id, $3, n.mode, $4, $5 FROM unnest($1::uuid[], $2::uuid[]) AS n (id, mode)
              WHERE NOT EXISTS (SELECT 1 FROM ecole_mode_paiement e
                                 WHERE e.ecole_id = $3 AND e.mode_paiement_id = n.mode
                                   AND e.deleted_at IS NULL)",
            &nouveaux,
            &ids,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let modes = lecture::modes_de(&mut tx, ctx).await?;
        tx.commit().await?;
        Ok(modes)
    })
    .await
}

// --- Types de frais (D60) ----------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeTypeFrais {
    pub code: String,
    pub libelle: String,
    pub categorie: CategorieFrais,
    /// Faux : seulement pour les élèves qui y souscrivent (cantine, transport).
    pub obligatoire: bool,
}

/// Déclare un type de frais ; redéclarer un code corrige la fiche et la réactive.
pub async fn declarer_type_frais(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTypeFrais,
) -> Result<TypeFraisId, Erreur> {
    let code = code_de_frais(&d.code)?;
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        let id = sqlx::query_scalar!(
            "INSERT INTO type_frais (id, ecole_id, code, libelle, categorie, obligatoire,
                                     modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (ecole_id, code) WHERE deleted_at IS NULL
               DO UPDATE SET libelle = EXCLUDED.libelle, categorie = EXCLUDED.categorie,
                             obligatoire = EXCLUDED.obligatoire, actif = true,
                             modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
             RETURNING id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            code,
            libelle.as_str(),
            d.categorie.as_str(),
            d.obligatoire,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(TypeFraisId(id))
    })
    .await
}

/// Désactive un type de frais. **Jamais de suppression** : tarifs, frais et reçus le citent.
pub async fn retirer_type_frais(pool: &PgPool, ctx: &Contexte, code: &str) -> Result<(), Erreur> {
    let code = code_de_frais(code)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        let n = sqlx::query!(
            "UPDATE type_frais SET actif = false, modifie_par = $3, appareil_id = $4
              WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            code,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(inconnu("TYPE_FRAIS_INCONNU", "Type de frais", &code));
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Tarifs (D61) -----------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeTarif {
    pub annee: AnneeScolaireId,
    pub type_frais: String,
    /// Code de cycle, ou de niveau, ou aucun des deux : toute l'école.
    pub cycle: Option<String>,
    pub niveau: Option<String>,
    pub montant: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct TarifPose {
    pub id: TarifId,
    pub version: i64,
    /// Le tarif avait un échéancier : ses montants ont suivi, en proportion.
    pub echeances_ajustees: bool,
}

fn vide(c: &Option<String>) -> Option<&str> {
    c.as_deref().map(str::trim).filter(|c| !c.is_empty())
}

/// Les échéances vivantes d'un tarif, dans l'ordre des dates.
async fn echeances_de(cx: &mut PgConnection, tarif: Uuid) -> Result<Vec<Echeance>, Erreur> {
    Ok(sqlx::query_as!(
        Echeance,
        "SELECT libelle, date_limite, montant FROM echeance_tarif
          WHERE tarif_id = $1 AND deleted_at IS NULL ORDER BY date_limite",
        tarif
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// Remplace l'échéancier d'un tarif (l'ancien est marqué retiré).
async fn ecrire_echeances(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    tarif: Uuid,
    echeances: &[Echeance],
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE echeance_tarif SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE tarif_id = $1 AND deleted_at IS NULL",
        tarif,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = echeances.iter().map(|_| Uuid::now_v7()).collect();
    let libelles: Vec<String> = echeances
        .iter()
        .map(|e| e.libelle.trim().to_owned())
        .collect();
    let dates: Vec<Date> = echeances.iter().map(|e| e.date_limite).collect();
    let montants: Vec<i64> = echeances.iter().map(|e| e.montant).collect();
    sqlx::query!(
        "INSERT INTO echeance_tarif (id, ecole_id, annee_scolaire_id, tarif_id, libelle, date_limite,
                                     montant, modifie_par, appareil_id)
         SELECT n.id, $5, $6, $7, n.l, n.d, n.m, $8, $9
           FROM unnest($1::uuid[], $2::text[], $3::date[], $4::int8[]) AS n (id, l, d, m)",
        &ids,
        &libelles,
        &dates,
        &montants,
        ctx.ecole_id.0,
        annee,
        tarif,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Le cycle ou le niveau nommé par son code.
async fn portee_connue(
    cx: &mut PgConnection,
    cycle: Option<&str>,
    niveau: Option<&str>,
) -> Result<(Option<Uuid>, Option<Uuid>), Erreur> {
    let cycle = match cycle {
        None => None,
        Some(c) => Some(
            sqlx::query_scalar!(
                "SELECT id FROM cycle WHERE code = $1 AND deleted_at IS NULL",
                c
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or_else(|| inconnu("CYCLE_INCONNU", "Cycle", c))?,
        ),
    };
    let niveau = match niveau {
        None => None,
        Some(n) => Some(
            sqlx::query_scalar!(
                "SELECT id FROM niveau WHERE code = $1 AND deleted_at IS NULL",
                n
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or_else(|| inconnu("NIVEAU_INCONNU", "Niveau", n))?,
        ),
    };
    Ok((cycle, niveau))
}

/// Fixe le montant d'un type de frais pour l'école, un cycle ou un niveau ; la même portée
/// reposée change le montant.
pub async fn poser_tarif(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTarif,
) -> Result<TarifPose, Erreur> {
    let type_code = code_de_frais(&d.type_frais)?;
    verifier_tarif(
        d.montant,
        vide(&d.cycle).is_some(),
        vide(&d.niveau).is_some(),
    )?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let t = sqlx::query!(
            "SELECT id, actif FROM type_frais WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            type_code
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("TYPE_FRAIS_INCONNU", "Type de frais", &type_code))?;
        if !t.actif {
            return Err(Erreur::metier(
                "TYPE_FRAIS_INACTIF",
                "Ce type de frais n'est plus actif dans l'école : le redéclarer avant de lui donner un tarif.",
            ));
        }
        let (cycle, niveau) =
            portee_connue(&mut tx, vide(&d.cycle), vide(&d.niveau)).await?;
        verrou(
            &mut tx,
            format!("tarif:{}:{}:{cycle:?}:{niveau:?}", d.annee.0, t.id),
        )
        .await?;
        let existant = sqlx::query!(
            "SELECT id FROM tarif
              WHERE annee_scolaire_id = $1 AND type_frais_id = $2
                AND cycle_id IS NOT DISTINCT FROM $3 AND niveau_id IS NOT DISTINCT FROM $4
                AND deleted_at IS NULL
              FOR UPDATE",
            d.annee.0,
            t.id,
            cycle,
            niveau
        )
        .fetch_optional(&mut *tx)
        .await?;
        let (id, ajustees) = match existant {
            Some(e) => {
                let anciennes = echeances_de(&mut tx, e.id).await?;
                sqlx::query!(
                    "UPDATE tarif SET montant = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
                    e.id,
                    d.montant,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                let total: i64 = anciennes.iter().map(|x| x.montant).sum();
                let ajuster = !anciennes.is_empty() && total != d.montant;
                if ajuster {
                    let nouvelles = reajuster(&anciennes, d.montant)?;
                    ecrire_echeances(&mut tx, ctx, d.annee.0, e.id, &nouvelles).await?;
                }
                (e.id, ajuster)
            }
            None => {
                let id = Uuid::now_v7();
                sqlx::query!(
                    "INSERT INTO tarif (id, ecole_id, annee_scolaire_id, type_frais_id, cycle_id,
                                        niveau_id, montant, modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                    id,
                    ctx.ecole_id.0,
                    d.annee.0,
                    t.id,
                    cycle,
                    niveau,
                    d.montant,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                (id, false)
            }
        };
        let version = sqlx::query_scalar!("SELECT version FROM tarif WHERE id = $1", id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(TarifPose {
            id: TarifId(id),
            version,
            echeances_ajustees: ajustees,
        })
    })
    .await
}

/// Le tarif, verrouillé, et son année ouverte ; version vérifiée si donnée.
struct TarifLu {
    annee: Uuid,
    montant: i64,
    cycle: Option<Uuid>,
    niveau: Option<Uuid>,
    dates: AnneeLue,
}

async fn tarif_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: TarifId,
    version: Option<i64>,
) -> Result<TarifLu, Erreur> {
    let t = sqlx::query!(
        "SELECT annee_scolaire_id, montant, cycle_id, niveau_id, version FROM tarif
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        id.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "tarif" })?;
    if version.is_some_and(|v| v != t.version) {
        return Err(Erreur::modifiee_entre_temps());
    }
    let dates = annee_ouverte(cx, ctx, t.annee_scolaire_id).await?;
    Ok(TarifLu {
        annee: t.annee_scolaire_id,
        montant: t.montant,
        cycle: t.cycle_id,
        niveau: t.niveau_id,
        dates,
    })
}

/// Retire un tarif et son échéancier.
pub async fn retirer_tarif(
    pool: &PgPool,
    ctx: &Contexte,
    id: TarifId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        tarif_verrouille(&mut tx, ctx, id, Some(version)).await?;
        sqlx::query!(
            "UPDATE echeance_tarif SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE tarif_id = $1 AND deleted_at IS NULL",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE tarif SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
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

// --- Échéanciers (D62) -------------------------------------------------------------------------

/// Les périodes du calendrier qui servent au modèle « par période » : celui du cycle du tarif
/// (le cycle de son niveau) ; pour un tarif d'école, le premier calendrier découpé.
async fn periodes_du_tarif(
    cx: &mut PgConnection,
    t: &TarifLu,
) -> Result<Vec<(String, Date, Date)>, Erreur> {
    let cycle = match (t.cycle, t.niveau) {
        (Some(c), _) => Some(c),
        (None, Some(n)) => Some(
            sqlx::query_scalar!("SELECT cycle_id FROM niveau WHERE id = $1", n)
                .fetch_one(&mut *cx)
                .await?,
        ),
        _ => None,
    };
    let lignes = sqlx::query!(
        r#"SELECT p.libelle, cp.date_debut, cp.date_fin
             FROM calendrier_periode cp
             JOIN periode p ON p.id = cp.periode_id
             JOIN calendrier k ON k.id = cp.calendrier_id AND k.deleted_at IS NULL
             JOIN cycle c ON c.id = k.cycle_id
            WHERE k.annee_scolaire_id = $1 AND cp.deleted_at IS NULL
              AND k.cycle_id = coalesce($2, (SELECT k2.cycle_id FROM calendrier k2
                                               JOIN cycle c2 ON c2.id = k2.cycle_id
                                              WHERE k2.annee_scolaire_id = $1 AND k2.deleted_at IS NULL
                                                AND EXISTS (SELECT 1 FROM calendrier_periode x
                                                             WHERE x.calendrier_id = k2.id
                                                               AND x.deleted_at IS NULL)
                                              ORDER BY c2.ordre LIMIT 1))
            ORDER BY cp.date_debut"#,
        t.annee,
        cycle
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|l| (l.libelle, l.date_debut, l.date_fin))
        .collect())
}

/// Ce que le moteur propose comme échéancier d'un tarif ; rien n'est écrit.
pub async fn proposer_echeancier(
    pool: &PgPool,
    ctx: &Contexte,
    tarif: TarifId,
    modele: &Modele,
) -> Result<Vec<Echeance>, Erreur> {
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx)
        .await?
        .exiger("finance.parametrer")?;
    let t = tarif_verrouille(&mut tx, ctx, tarif, None).await?;
    let periodes = periodes_du_tarif(&mut tx, &t).await?;
    let v = proposer(modele, t.montant, t.dates.debut, t.dates.fin, &periodes)?;
    tx.rollback().await?;
    Ok(v)
}

/// Remplace l'échéancier d'un tarif ; la somme fait exactement son montant. Rend la nouvelle
/// version du tarif.
pub async fn poser_echeancier(
    pool: &PgPool,
    ctx: &Contexte,
    tarif: TarifId,
    version: i64,
    echeances: &[Echeance],
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        let t = tarif_verrouille(&mut tx, ctx, tarif, Some(version)).await?;
        verifier_echeancier(t.montant, echeances, t.dates.debut, t.dates.fin)?;
        ecrire_echeances(&mut tx, ctx, t.annee, tarif.0, echeances).await?;
        let version = sqlx::query_scalar!(
            "UPDATE tarif SET modifie_par = $2, appareil_id = $3 WHERE id = $1 RETURNING version",
            tarif.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(version)
    })
    .await
}

// --- Reconduction (D61) ------------------------------------------------------------------------

/// Reprend les tarifs de l'année précédente (type actif, cycle encore offert) et leur
/// échéancier décalé d'un an ; un échéancier dont une date sortirait de la nouvelle année
/// n'est pas repris **[HYPOTHÈSE]**. Appelé par `ouvrir_annee`, dans sa transaction.
pub(crate) async fn reconduire_tarifs(
    cx: &mut PgConnection,
    ctx: &Contexte,
    precedente: Uuid,
    annee: Uuid,
    debut: Date,
    fin: Date,
) -> Result<u64, Erreur> {
    let anciens = sqlx::query!(
        "SELECT t.id, t.type_frais_id, t.cycle_id, t.niveau_id, t.montant
           FROM tarif t
           JOIN type_frais f ON f.id = t.type_frais_id AND f.actif AND f.deleted_at IS NULL
          WHERE t.annee_scolaire_id = $1 AND t.deleted_at IS NULL
            AND (coalesce(t.cycle_id, (SELECT n.cycle_id FROM niveau n WHERE n.id = t.niveau_id)) IS NULL
                 OR EXISTS (SELECT 1 FROM ecole_cycle e
                             WHERE e.ecole_id = t.ecole_id AND e.deleted_at IS NULL
                               AND e.cycle_id = coalesce(t.cycle_id, (SELECT n.cycle_id FROM niveau n
                                                                       WHERE n.id = t.niveau_id))))
          ORDER BY t.id",
        precedente
    )
    .fetch_all(&mut *cx)
    .await?;
    for a in &anciens {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO tarif (id, ecole_id, annee_scolaire_id, type_frais_id, cycle_id, niveau_id,
                                montant, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            id,
            ctx.ecole_id.0,
            annee,
            a.type_frais_id,
            a.cycle_id,
            a.niveau_id,
            a.montant,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *cx)
        .await?;
        let echeances: Vec<Echeance> = echeances_de(cx, a.id)
            .await?
            .into_iter()
            .map(|e| Echeance {
                date_limite: decaler_d_un_an(e.date_limite),
                ..e
            })
            .collect();
        if !echeances.is_empty() && verifier_echeancier(a.montant, &echeances, debut, fin).is_ok() {
            ecrire_echeances(cx, ctx, annee, id, &echeances).await?;
        }
    }
    Ok(anciens.len() as u64)
}
