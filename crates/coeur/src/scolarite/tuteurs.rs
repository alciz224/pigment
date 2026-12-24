//! Tuteurs et tutelles (D23, D24, D25, D75, D146 ; référence `data/eleves.py`).
//!
//! Un tuteur n'existe que dans son école (D24) : la même personne dans deux écoles a deux
//! fiches. Les services de tutelle verrouillent l'inscription : deux secrétariats qui
//! désignent chacun un contact principal passent l'un après l'autre (et l'index unique de la
//! base reste le dernier rempart).

use domaine::enums::{LienTutelle, StatutInscription};
use domaine::id::{InscriptionId, TutelleId, TuteurId};
use domaine::valeurs::{Telephone, Texte};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    InscriptionLue, facultatif, inscription_et_classe_verrouillees, inscription_verrouillee,
};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::transaction::controler_version;
use domaine::texte::cle_de_comparaison;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct FicheTuteur {
    pub nom: String,
    pub prenom: String,
    pub telephone: Option<String>,
    pub profession: Option<String>,
}

pub(crate) struct FicheVerifiee {
    nom: Texte,
    prenom: Texte,
    telephone: Option<Telephone>,
    profession: Option<String>,
}

pub(crate) fn verifier(f: &FicheTuteur) -> Result<FicheVerifiee, Erreur> {
    Ok(FicheVerifiee {
        nom: Texte::nouveau("nom", &f.nom)?,
        prenom: Texte::nouveau("prénom", &f.prenom)?,
        telephone: facultatif(f.telephone.as_deref())
            .map(|t| Telephone::nouveau(&t))
            .transpose()?,
        profession: facultatif(f.profession.as_deref()),
    })
}

pub async fn creer_tuteur(
    pool: &PgPool,
    ctx: &Contexte,
    f: &FicheTuteur,
) -> Result<TuteurId, Erreur> {
    let v = verifier(f)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let r = creer_tuteur_dans(&mut tx, ctx, &v).await?;
        tx.commit().await?;
        Ok(r)
    })
    .await
}

/// [`creer_tuteur`] dans une transaction ouverte, droits déjà vérifiés (import, D-027).
pub(crate) async fn creer_tuteur_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    v: &FicheVerifiee,
) -> Result<TuteurId, Erreur> {
    let id = TuteurId::nouveau();
    sqlx::query!(
        "INSERT INTO tuteur (id, ecole_id, nom, prenom, telephone, profession, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        id.0,
        ctx.ecole_id.0,
        v.nom.as_str(),
        v.prenom.as_str(),
        v.telephone.as_ref().map(Telephone::as_str),
        v.profession,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(id)
}

/// Le tuteur de l'école qui a le même nom **et** le même téléphone, sinon une nouvelle fiche
/// (import D-027, guichet d'inscription D-065). Sans téléphone, deux homonymes ne sont jamais
/// confondus : nouvelle fiche **[HYPOTHÈSE]**.
pub(crate) async fn trouver_ou_creer_tuteur_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    v: &FicheVerifiee,
) -> Result<TuteurId, Erreur> {
    if let Some(t) = &v.telephone {
        let cle = cle_de_comparaison(&format!("{} {}", v.prenom.as_str(), v.nom.as_str()));
        let existant = sqlx::query!(
            "SELECT id, nom, prenom FROM tuteur
              WHERE ecole_id = $1 AND telephone = $2 AND deleted_at IS NULL ORDER BY id",
            ctx.ecole_id.0,
            t.as_str()
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .find(|r| cle_de_comparaison(&format!("{} {}", r.prenom, r.nom)) == cle);
        if let Some(r) = existant {
            return Ok(TuteurId(r.id));
        }
    }
    creer_tuteur_dans(tx, ctx, v).await
}

/// Renvoie la nouvelle version.
pub async fn modifier_tuteur(
    pool: &PgPool,
    ctx: &Contexte,
    tuteur: TuteurId,
    version: i64,
    f: &FicheTuteur,
) -> Result<i64, Erreur> {
    let v = verifier(f)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE tuteur SET nom = $4, prenom = $5, telephone = $6, profession = $7,
                               modifie_par = $8, appareil_id = $9
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL
              RETURNING version",
            tuteur.0,
            ctx.ecole_id.0,
            version,
            v.nom.as_str(),
            v.prenom.as_str(),
            v.telephone.as_ref().map(Telephone::as_str),
            v.profession,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(nouvelle) = nouvelle else {
            return Err(
                controler_version(&mut tx, "tuteur", "tuteur", tuteur.0, ctx.ecole_id, 0)
                    .await
                    .err()
                    .unwrap_or_else(Erreur::modifiee_entre_temps),
            );
        };
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// L'inscription verrouillée, dans une année ouverte, et encore en cours : on ne change plus
/// les tuteurs d'un élève parti.
async fn inscription_modifiable(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<InscriptionLue, Erreur> {
    let i = inscription_verrouillee(cx, ctx, inscription).await?;
    annee_ouverte(cx, ctx, i.annee_scolaire_id).await?;
    if i.statut != StatutInscription::Inscrit {
        return Err(Erreur::metier(
            "ELEVE_PARTI",
            "Cet élève a quitté l'école : son inscription ne change plus.",
        ));
    }
    Ok(i)
}

/// La tutelle active de ce tuteur pour cette inscription : (id, contact principal).
async fn tutelle(
    cx: &mut PgConnection,
    inscription: InscriptionId,
    tuteur: TuteurId,
) -> Result<(Uuid, bool), Erreur> {
    sqlx::query!(
        "SELECT id, contact_principal FROM tutelle
          WHERE inscription_id = $1 AND tuteur_id = $2 AND deleted_at IS NULL",
        inscription.0,
        tuteur.0
    )
    .map(|r| (r.id, r.contact_principal))
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| {
        Erreur::metier(
            "TUTELLE_INCONNUE",
            "Ce tuteur ne répond pas de cet élève cette année.",
        )
    })
}

// --- Rattacher ------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct DemandeTutelle {
    pub inscription: InscriptionId,
    pub tuteur: TuteurId,
    pub lien: LienTutelle,
    pub contact_principal: bool,
    /// Par défaut : le contact principal voit l'enfant sur le portail, les autres non (D75).
    pub acces_portail: Option<bool>,
}

pub async fn rattacher_tuteur(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTutelle,
) -> Result<TutelleId, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let r = rattacher_tuteur_dans(&mut tx, ctx, d).await?;
        tx.commit().await?;
        Ok(r)
    })
    .await
}

/// [`rattacher_tuteur`] dans une transaction ouverte, droits déjà vérifiés (import, D-027).
pub(crate) async fn rattacher_tuteur_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeTutelle,
) -> Result<TutelleId, Erreur> {
    let i = inscription_modifiable(&mut *tx, ctx, d.inscription).await?;
    let connu = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM tuteur
                           WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL) AS "existe!""#,
        d.tuteur.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *tx)
    .await?;
    if !connu {
        return Err(Erreur::Introuvable { entite: "tuteur" });
    }
    let actuelles = sqlx::query!(
        "SELECT tuteur_id, contact_principal FROM tutelle
          WHERE inscription_id = $1 AND deleted_at IS NULL",
        d.inscription.0
    )
    .fetch_all(&mut *tx)
    .await?;
    if actuelles.iter().any(|t| t.tuteur_id == d.tuteur.0) {
        return Err(Erreur::metier(
            "TUTEUR_DEJA_RATTACHE",
            "Ce tuteur répond déjà de cet élève cette année.",
        ));
    }
    if d.contact_principal && actuelles.iter().any(|t| t.contact_principal) {
        return Err(Erreur::metier(
            "CONTACT_PRINCIPAL_DEJA_DESIGNE",
            "Un autre tuteur est déjà le contact principal : le changer d'abord.",
        ));
    }
    let id = TutelleId::nouveau();
    sqlx::query!(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien,
                              contact_principal, acces_portail, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        id.0,
        ctx.ecole_id.0,
        i.annee_scolaire_id,
        d.inscription.0,
        d.tuteur.0,
        d.lien.as_str(),
        d.contact_principal,
        d.acces_portail.unwrap_or(d.contact_principal),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(id)
}

/// Ce tuteur devient le contact principal ; l'ancien ne l'est plus (en une seule opération).
pub async fn designer_contact_principal(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    tuteur: TuteurId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        inscription_modifiable(&mut tx, ctx, inscription).await?;
        let (id, deja) = tutelle(&mut tx, inscription, tuteur).await?;
        if !deja {
            // L'ancien d'abord : l'index unique est vérifié à chaque ligne.
            sqlx::query!(
                "UPDATE tutelle SET contact_principal = false, modifie_par = $2, appareil_id = $3
                  WHERE inscription_id = $1 AND contact_principal AND deleted_at IS NULL",
                inscription.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!(
                "UPDATE tutelle SET contact_principal = true, modifie_par = $2, appareil_id = $3
                  WHERE id = $1",
                id,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// D75 : ouvre ou ferme le portail à ce tuteur, pour cet enfant et cette année. Rien d'autre
/// ne change (ni le lien, ni le contact principal, ni le compte de la personne).
pub async fn regler_acces_portail(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    tuteur: TuteurId,
    acces: bool,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        inscription_modifiable(&mut tx, ctx, inscription).await?;
        let (id, _) = tutelle(&mut tx, inscription, tuteur).await?;
        sqlx::query!(
            "UPDATE tutelle SET acces_portail = $2, modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND acces_portail <> $2",
            id,
            acces,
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

/// **[VALIDÉE le 2026-12-20]** Retire un tuteur rattaché par erreur. Le contact principal d'un élève déjà
/// placé dans une classe ne se retire pas : en désigner un autre d'abord (D146).
pub async fn detacher_tuteur(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    tuteur: TuteurId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        // La classe d'abord, comme la répartition : « placé » ne change pas pendant ce retrait.
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        inscription_modifiable(&mut tx, ctx, inscription).await?;
        let (id, principal) = tutelle(&mut tx, inscription, tuteur).await?;
        if principal && i.classe_id.is_some() {
            return Err(Erreur::metier(
                "CONTACT_PRINCIPAL_REQUIS",
                "L'élève est dans une classe : désigner un autre contact principal avant de retirer celui-ci.",
            ));
        }
        sqlx::query!(
            "UPDATE tutelle SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
            id,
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
