//! Structure de l'école : localité, cycles, salles, enseignants (SERVICES.md, tranche 6b).

use domaine::enums::{Sexe, StatutJuridique, TypeEnseignement, TypeSalle};
use domaine::id::{EnseignantId, SalleId, UtilisateurId};
use domaine::valeurs::{Telephone, Texte};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::transaction::controler_version;

// --- Localité et cycles -------------------------------------------------------------

/// Choisit la localité de l'école dans le référentiel national (`None` : la retire). Renvoie
/// la nouvelle version de la fiche de l'école.
pub async fn situer_ecole(
    pool: &PgPool,
    ctx: &Contexte,
    localite: Option<&str>,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("ecole.situer")?;
        let localite_id: Option<Uuid> = match localite {
            None => None,
            Some(code) => Some(
                sqlx::query_scalar!(
                    "SELECT id FROM localite WHERE code = $1 AND actif AND deleted_at IS NULL",
                    code
                )
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| {
                    Erreur::validation("LOCALITE_INCONNUE", format!("Localité inconnue : {code}."))
                })?,
            ),
        };
        let nouvelle: Option<i64> = sqlx::query_scalar!(
            "UPDATE ecole SET localite_id = $2, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND version = $3 AND deleted_at IS NULL RETURNING version",
            ctx.ecole_id.0,
            localite_id,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let nouvelle = nouvelle.ok_or_else(Erreur::modifiee_entre_temps)?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeEcole {
    pub nom: String,
    pub statut: StatutJuridique,
    pub enseignement: TypeEnseignement,
}

/// Corrige ce qui a été écrit à l'installation : le nom, le statut, l'enseignement
/// (D162, D163). **[ADAPTATION]** (D-093) : la référence réserve ces champs à la plateforme,
/// mais l'école tient sa propre ligne (D-024) et personne d'autre ne peut la corriger.
/// Renvoie la nouvelle version.
pub async fn corriger_ecole(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeEcole,
    version: i64,
) -> Result<i64, Erreur> {
    let nom = Texte::nouveau("nom de l'école", &d.nom)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("ecole.situer")?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE ecole SET nom = $2, statut_juridique = $3, type_enseignement = $4,
                              modifie_par = $6, appareil_id = $7
              WHERE id = $1 AND version = $5 AND deleted_at IS NULL RETURNING version",
            ctx.ecole_id.0,
            nom.as_str(),
            d.statut.as_str(),
            d.enseignement.as_str(),
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Ajoute des cycles à ceux que l'école propose ; n'en retire jamais (référence
/// `declarer_cycles`). Renvoie les codes réellement ajoutés ou réactivés.
pub async fn ajouter_cycles(
    pool: &PgPool,
    ctx: &Contexte,
    codes: &[String],
) -> Result<Vec<String>, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("ecole.situer")?;
        let cycles: Vec<(Uuid, String)> =
            sqlx::query!("SELECT id, code FROM cycle WHERE code = ANY($1) AND actif AND deleted_at IS NULL", codes).map(|r| (r.id, r.code))
                .fetch_all(&mut *tx)
                .await?;
        if let Some(inconnu) = codes.iter().find(|c| !cycles.iter().any(|(_, code)| code == *c)) {
            return Err(Erreur::validation("CYCLE_INCONNU", format!("Cycle inconnu : {inconnu}.")));
        }
        let mut ajoutes = Vec::new();
        for (cycle, code) in cycles {
            // Un cycle retiré puis repris est réactivé, pas recréé (D-012).
            let ecrit: Option<Uuid> = sqlx::query_scalar!("INSERT INTO ecole_cycle (id, ecole_id, cycle_id, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT ON CONSTRAINT ecole_cycle_unique DO UPDATE
                    SET deleted_at = NULL, modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
                  WHERE ecole_cycle.deleted_at IS NOT NULL
                 RETURNING id", Uuid::now_v7(), ctx.ecole_id.0, cycle, ctx.utilisateur_id.0, ctx.appareil_id.0)
            .fetch_optional(&mut *tx)
            .await?;
            if ecrit.is_some() {
                ajoutes.push(code);
            }
        }
        tx.commit().await?;
        Ok(ajoutes)
    })
    .await
}

/// Retire un cycle de ceux que l'école propose (D-052). Refusé tant qu'une année non
/// clôturée l'organise (`CYCLE_UTILISE`, gardé par la base) ; repris plus tard, il est
/// réactivé (`ajouter_cycles`). Sans effet s'il n'était pas proposé.
pub async fn retirer_cycle(pool: &PgPool, ctx: &Contexte, code: &str) -> Result<bool, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("ecole.situer")?;
        let cycle = sqlx::query_scalar!(
            "SELECT id FROM cycle WHERE code = $1 AND deleted_at IS NULL",
            code
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Erreur::validation("CYCLE_INCONNU", format!("Cycle inconnu : {code}.")))?;
        let retire = sqlx::query!(
            "UPDATE ecole_cycle SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE ecole_id = $1 AND cycle_id = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            cycle,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0;
        tx.commit().await?;
        Ok(retire)
    })
    .await
}

// --- Salles -------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeSalle {
    pub nom: String,
    /// Nombre de places, ou rien.
    pub capacite: Option<i16>,
    pub type_salle: TypeSalle,
    /// Plusieurs classes peuvent l'utiliser en même temps (ex. terrain de sport).
    pub partageable: bool,
}

pub async fn creer_salle(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSalle,
) -> Result<SalleId, Erreur> {
    Ok(creer_salles(pool, ctx, std::slice::from_ref(d)).await?[0])
}

/// Plusieurs salles d'un coup : toutes, ou aucune (D-093).
pub async fn creer_salles(
    pool: &PgPool,
    ctx: &Contexte,
    demandes: &[DemandeSalle],
) -> Result<Vec<SalleId>, Erreur> {
    if demandes.is_empty() {
        return Err(Erreur::validation(
            "AUCUNE_SALLE",
            "Donner au moins une salle à ajouter.",
        ));
    }
    let noms = demandes
        .iter()
        .map(|d| Texte::nouveau("nom de la salle", &d.nom))
        .collect::<Result<Vec<_>, _>>()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let mut ids = Vec::with_capacity(demandes.len());
        for (d, nom) in demandes.iter().zip(&noms) {
            let id = SalleId::nouveau();
            // Le nom déjà pris se dit par son nom : on en ajoute plusieurs à la fois.
            let ecrite = sqlx::query!(
                "INSERT INTO salle (id, ecole_id, nom, capacite, type, partageable, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT (ecole_id, lower(nom)) WHERE deleted_at IS NULL DO NOTHING",
                id.0,
                ctx.ecole_id.0,
                nom.as_str(),
                d.capacite,
                d.type_salle.as_str(),
                d.partageable,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if ecrite == 0 {
                return Err(Erreur::metier(
                    "SALLE_NOM_DEJA_UTILISE",
                    format!("Une salle s'appelle déjà « {} ».", nom.as_str()),
                ));
            }
            ids.push(id);
        }
        tx.commit().await?;
        Ok(ids)
    })
    .await
}

/// Retire une salle qui ne sert plus (D-093) ; la base refuse tant qu'une classe ou un emploi
/// du temps s'en sert (`SALLE_UTILISEE`). Les années passées la citent encore.
pub async fn retirer_salle(
    pool: &PgPool,
    ctx: &Contexte,
    salle: SalleId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let n = sqlx::query!(
            "UPDATE salle SET deleted_at = now(), modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL",
            salle.0,
            ctx.ecole_id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        controler_version(&mut tx, "salle", "salle", salle.0, ctx.ecole_id, n).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Renvoie la nouvelle version.
pub async fn modifier_salle(
    pool: &PgPool,
    ctx: &Contexte,
    salle: SalleId,
    version: i64,
    d: &DemandeSalle,
) -> Result<i64, Erreur> {
    let nom = Texte::nouveau("nom de la salle", &d.nom)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let nouvelle: Option<i64> = sqlx::query_scalar!("UPDATE salle SET nom = $4, capacite = $5, type = $6, partageable = $7, modifie_par = $8, appareil_id = $9
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version", salle.0, ctx.ecole_id.0, version, nom.as_str(), d.capacite, d.type_salle.as_str(), d.partageable, ctx.utilisateur_id.0, ctx.appareil_id.0)
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(&mut tx, "salle", "salle", salle.0, ctx.ecole_id, u64::from(nouvelle.is_some())).await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}

// --- Enseignants --------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeEnseignant {
    pub nom: String,
    pub prenom: String,
    pub matricule: Option<String>,
    pub sexe: Option<Sexe>,
    pub telephone: Option<String>,
    /// Le compte de l'enseignant, s'il en a un (D10, D152).
    pub compte: Option<UtilisateurId>,
}

/// Les valeurs vérifiées d'une fiche.
pub(crate) struct Enseignant {
    pub nom: Texte,
    pub prenom: Texte,
    pub matricule: Option<Texte>,
    pub telephone: Option<Telephone>,
}

pub(crate) fn verifier_enseignant(d: &DemandeEnseignant) -> Result<Enseignant, Erreur> {
    let facultatif = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    Ok(Enseignant {
        nom: Texte::nouveau("nom", &d.nom)?,
        prenom: Texte::nouveau("prénom", &d.prenom)?,
        matricule: facultatif(&d.matricule)
            .map(|m| Texte::nouveau("matricule", &m))
            .transpose()?,
        telephone: facultatif(&d.telephone)
            .map(|t| Telephone::nouveau(&t))
            .transpose()?,
    })
}

/// Un compte lié à une fiche enseignant doit tenir le rôle `enseignant` dans l'école
/// (référence § 6) : sinon il se connecterait sans voir ses classes. L'affectation est
/// verrouillée en partage, pour qu'un retrait simultané du rôle attende la fin de l'opération.
async fn exiger_role_enseignant(
    cx: &mut PgConnection,
    ctx: &Contexte,
    compte: Option<UtilisateurId>,
) -> Result<(), Erreur> {
    let Some(compte) = compte else { return Ok(()) };
    let tient: Option<Uuid> = sqlx::query_scalar!(
        "SELECT a.id FROM affectation a JOIN role r ON r.id = a.role_id
          WHERE a.utilisateur_id = $1 AND a.ecole_id = $2 AND r.code = 'enseignant'
            AND a.actif AND a.deleted_at IS NULL
            AND a.date_debut <= current_date AND (a.date_fin IS NULL OR a.date_fin > current_date)
          FOR SHARE OF a",
        compte.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    match tient {
        Some(_) => Ok(()),
        None => Err(Erreur::metier(
            "ENSEIGNANT_SANS_ROLE",
            "Ce compte n'a pas le rôle enseignant dans cette école : le lui donner d'abord, sinon il se connectera sans voir ses classes.",
        )),
    }
}

/// Étape interne, sans contrôle de droits.
pub(crate) async fn inserer_enseignant(
    cx: &mut PgConnection,
    ctx: &Contexte,
    sexe: Option<Sexe>,
    compte: Option<Uuid>,
    e: &Enseignant,
) -> Result<EnseignantId, Erreur> {
    let id = EnseignantId::nouveau();
    sqlx::query!("INSERT INTO enseignant (id, ecole_id, utilisateur_id, matricule, nom, prenom, sexe, telephone, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)", id.0, ctx.ecole_id.0, compte, e.matricule.as_ref().map(Texte::as_str), e.nom.as_str(), e.prenom.as_str(), sexe.map(Sexe::as_str), e.telephone.as_ref().map(Telephone::as_str), ctx.utilisateur_id.0, ctx.appareil_id.0)
        .execute(&mut *cx)
        .await?;
    Ok(id)
}

pub async fn creer_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeEnseignant,
) -> Result<EnseignantId, Erreur> {
    let e = verifier_enseignant(d)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("enseignant.gerer")?;
        exiger_role_enseignant(&mut tx, ctx, d.compte).await?;
        let id = inserer_enseignant(&mut tx, ctx, d.sexe, d.compte.map(|c| c.0), &e).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Renvoie la nouvelle version.
pub async fn modifier_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    enseignant: EnseignantId,
    version: i64,
    d: &DemandeEnseignant,
) -> Result<i64, Erreur> {
    let e = verifier_enseignant(d)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("enseignant.gerer")?;
        exiger_role_enseignant(&mut tx, ctx, d.compte).await?;
        let nouvelle: Option<i64> = sqlx::query_scalar!("UPDATE enseignant
                SET utilisateur_id = $4, matricule = $5, nom = $6, prenom = $7, sexe = $8, telephone = $9,
                    modifie_par = $10, appareil_id = $11
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version", enseignant.0, ctx.ecole_id.0, version, d.compte.map(|c| c.0), e.matricule.as_ref().map(Texte::as_str), e.nom.as_str(), e.prenom.as_str(), d.sexe.map(Sexe::as_str), e.telephone.as_ref().map(Telephone::as_str), ctx.utilisateur_id.0, ctx.appareil_id.0)
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(&mut tx, "enseignant", "enseignant", enseignant.0, ctx.ecole_id, u64::from(nouvelle.is_some())).await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}

/// Un départ désactive la fiche : elle reste citée par les classes passées.
pub async fn retirer_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    enseignant: EnseignantId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("enseignant.gerer")?;
        let nouvelle: Option<i64> = sqlx::query_scalar!("UPDATE enseignant SET actif = false, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version", enseignant.0, ctx.ecole_id.0, version, ctx.utilisateur_id.0, ctx.appareil_id.0)
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(&mut tx, "enseignant", "enseignant", enseignant.0, ctx.ecole_id, u64::from(nouvelle.is_some())).await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}
