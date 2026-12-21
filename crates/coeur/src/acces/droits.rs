//! Lecture des droits dans la base, pour le calcul pur de `domaine::droits`.

use std::collections::BTreeSet;

use domaine::droits::{
    Ajustement, Catalogue, Permission, Refus, Role, Situation, Tenu, a_permission,
};
use domaine::enums::{ModeAcces, PorteeRole};
use domaine::id::{EcoleId, UtilisateurId};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;
use crate::contexte::Contexte;

/// Les droits d'une personne dans une école, lus dans la transaction en cours.
#[derive(Debug, Clone)]
pub struct Droits {
    pub catalogue: Catalogue,
    pub situation: Situation,
}

impl Droits {
    pub fn permissions(&self) -> BTreeSet<String> {
        domaine::droits::permissions_effectives(&self.catalogue, &self.situation)
    }

    /// Refuse l'opération si la permission manque.
    pub fn exiger(&self, permission: &str) -> Result<(), Erreur> {
        if a_permission(&self.catalogue, &self.situation, permission) {
            Ok(())
        } else {
            Err(Erreur::interdit(permission))
        }
    }
}

/// Un refus du calcul des droits devient une erreur du cœur.
impl From<Refus> for Erreur {
    fn from(r: Refus) -> Self {
        match r {
            Refus::PermissionManquante(p) => Erreur::interdit(p),
            autre => Erreur::metier(autre.code(), autre.message()),
        }
    }
}

fn valeur<T: std::str::FromStr>(texte: &str) -> Result<T, Erreur>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    texte.parse().map_err(Erreur::technique)
}

/// Le catalogue national : rôles, permissions et droits par défaut actifs.
pub async fn catalogue(cx: &mut PgConnection) -> Result<Catalogue, Erreur> {
    let mut c = Catalogue::default();
    let roles: Vec<(String, String, String)> = sqlx::query!(
        "SELECT code, portee, mode_acces FROM role WHERE actif AND deleted_at IS NULL"
    )
    .map(|r| (r.code, r.portee, r.mode_acces))
    .fetch_all(&mut *cx)
    .await?;
    for (code, portee, mode) in roles {
        let role = Role {
            code: code.clone(),
            portee: valeur::<PorteeRole>(&portee)?,
            mode_acces: valeur::<ModeAcces>(&mode)?,
        };
        c.roles.insert(code, role);
    }
    let permissions: Vec<(String, String, bool)> = sqlx::query!(
        "SELECT code, portee, verrouillee FROM permission WHERE actif AND deleted_at IS NULL"
    )
    .map(|r| (r.code, r.portee, r.verrouillee))
    .fetch_all(&mut *cx)
    .await?;
    for (code, portee, verrouillee) in permissions {
        let p = Permission {
            code: code.clone(),
            portee: valeur::<PorteeRole>(&portee)?,
            verrouillee,
        };
        c.permissions.insert(code, p);
    }
    let defauts: Vec<(String, String)> = sqlx::query!(
        "SELECT r.code AS role, p.code AS permission FROM role_permission rp
           JOIN role r ON r.id = rp.role_id
           JOIN permission p ON p.id = rp.permission_id
          WHERE rp.deleted_at IS NULL"
    )
    .map(|r| (r.role, r.permission))
    .fetch_all(&mut *cx)
    .await?;
    for (role, permission) in defauts {
        c.par_defaut.entry(role).or_default().insert(permission);
    }
    Ok(c)
}

/// Affectations actives, fonctions et ajustements de l'école pour cette personne.
pub async fn situation(
    cx: &mut PgConnection,
    ecole: EcoleId,
    utilisateur: UtilisateurId,
) -> Result<Situation, Erreur> {
    let mut s = Situation::default();
    let tenus: Vec<(Option<String>, Option<String>)> = sqlx::query!(
        "SELECT r.code AS \"role?\", f.code AS \"fonction?\" FROM affectation a
           LEFT JOIN role r ON r.id = a.role_id
           LEFT JOIN fonction f ON f.id = a.fonction_id AND f.actif AND f.deleted_at IS NULL
          WHERE a.utilisateur_id = $1 AND a.ecole_id = $2
            AND a.actif AND a.deleted_at IS NULL
            AND a.date_debut <= current_date
            AND (a.date_fin IS NULL OR a.date_fin > current_date)",
        utilisateur.0,
        ecole.0
    )
    .map(|r| (r.role, r.fonction))
    .fetch_all(&mut *cx)
    .await?;
    for (role, fonction) in tenus {
        match (role, fonction) {
            (Some(r), _) => s.affectations.push(Tenu::Role(r)),
            (None, Some(f)) => s.affectations.push(Tenu::Fonction(f)),
            // Fonction désactivée : elle ne donne plus rien.
            (None, None) => {}
        }
    }
    let fonctions: Vec<(String, Option<String>)> = sqlx::query!(
        "SELECT f.code AS fonction, p.code AS \"permission?\" FROM fonction f
           LEFT JOIN fonction_permission fp ON fp.fonction_id = f.id AND fp.deleted_at IS NULL
           LEFT JOIN permission p ON p.id = fp.permission_id
          WHERE f.ecole_id = $1 AND f.actif AND f.deleted_at IS NULL",
        ecole.0
    )
    .map(|r| (r.fonction, r.permission))
    .fetch_all(&mut *cx)
    .await?;
    for (fonction, permission) in fonctions {
        let droits = s.fonctions.entry(fonction).or_default();
        if let Some(p) = permission {
            droits.insert(p);
        }
    }
    let ajustements: Vec<(String, String, bool)> = sqlx::query!(
        "SELECT r.code AS role, p.code AS permission, a.accordee FROM ajustement_permission a
           JOIN role r ON r.id = a.role_id
           JOIN permission p ON p.id = a.permission_id
          WHERE a.ecole_id = $1 AND a.deleted_at IS NULL",
        ecole.0
    )
    .map(|r| (r.role, r.permission, r.accordee))
    .fetch_all(&mut *cx)
    .await?;
    s.ajustements = ajustements
        .into_iter()
        .map(|(role, permission, accordee)| Ajustement {
            role,
            permission,
            accordee,
        })
        .collect();
    // Élèves et parents : avec les inscriptions et les tutelles (tranche T1).
    Ok(s)
}

/// Les droits de l'auteur de l'appel, dans la transaction en cours.
pub async fn de(cx: &mut PgConnection, ctx: &Contexte) -> Result<Droits, Erreur> {
    if let Some(cle) = ctx.geste {
        marquer_geste(cx, cle).await?;
    }
    Ok(Droits {
        catalogue: catalogue(cx).await?,
        situation: situation(cx, ctx.ecole_id, ctx.utilisateur_id).await?,
    })
}

/// Marque un geste d'appareil dans la transaction du service qui le rejoue (T17, D-026) : si
/// elle valide, le geste est appliqué et ne le sera plus jamais ; si elle échoue, la marque
/// part avec elle. Tout service d'écriture recalcule ses droits, donc passe par ici. Une
/// marque déjà posée par cette même transaction (droits relus) n'est pas un doublon.
async fn marquer_geste(cx: &mut PgConnection, cle: Uuid) -> Result<(), Erreur> {
    let posee = sqlx::query_scalar!(
        r#"INSERT INTO geste_marque (cle) VALUES ($1)
           ON CONFLICT (cle) DO UPDATE SET cle = EXCLUDED.cle
             WHERE geste_marque.txid = txid_current()
           RETURNING true AS "posee!""#,
        cle
    )
    .fetch_optional(&mut *cx)
    .await?;
    if posee.is_none() {
        return Err(Erreur::metier(
            "GESTE_DEJA_APPLIQUE",
            "Ce geste a déjà été appliqué : il n'est pas rejoué.",
        ));
    }
    Ok(())
}

/// Sérialise les changements de droits d'une école (SERVICES.md) : à prendre **avant** de
/// relire les droits de l'auteur.
pub async fn verrouiller(cx: &mut PgConnection, ecole: EcoleId) -> Result<(), Erreur> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('droits:' || $1::uuid::text, 0))",
        ecole.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}
