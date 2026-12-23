//! Ce que les enseignants disent de l'emploi du temps : leurs indisponibilités (ils enseignent
//! souvent ailleurs, D103) et leur avis sur une version soumise en consultation.

use domaine::enums::StatutAvis;
use domaine::id::{
    AnneeScolaireId, AvisEnseignantId, EnseignantId, IndisponibiliteId, SeanceId,
    VersionEmploiDuTempsId,
};
use domaine::valeurs::Texte;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time};
use uuid::Uuid;

use super::{GERER, heure, nom_du_jour, version_verrouillee};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

pub const DECLARER_SIENNES: &str = "disponibilite.declarer_siennes";
pub const GERER_DISPONIBILITES: &str = "disponibilite.gerer";

/// La fiche enseignant du compte connecté, s'il en a une dans l'école.
pub(crate) async fn ma_fiche(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<Option<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT id FROM enseignant WHERE utilisateur_id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        ctx.utilisateur_id.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?)
}

/// Pour soi (`disponibilite.declarer_siennes`), ou pour un autre (`disponibilite.gerer`).
async fn exiger_droit_pour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    enseignant: Option<EnseignantId>,
) -> Result<Uuid, Erreur> {
    let d = droits::de(&mut *cx, ctx).await?;
    let moi = ma_fiche(cx, ctx).await?;
    match (enseignant.map(|e| e.0), moi) {
        (None, Some(moi)) => {
            d.exiger(DECLARER_SIENNES)?;
            Ok(moi)
        }
        (None, None) => Err(Erreur::validation(
            "ENSEIGNANT_REQUIS",
            "Indiquer l'enseignant : ce compte n'a pas de fiche d'enseignant.",
        )),
        (Some(e), Some(moi)) if e == moi && d.exiger(DECLARER_SIENNES).is_ok() => Ok(e),
        (Some(e), _) => {
            d.exiger(GERER_DISPONIBILITES)?;
            Ok(e)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeIndisponibilite {
    pub annee: AnneeScolaireId,
    /// Vide : soi-même.
    #[serde(default)]
    pub enseignant: Option<EnseignantId>,
    pub jours: Vec<i16>,
    pub heure_debut: Time,
    pub heure_fin: Time,
    #[serde(default)]
    pub date_debut: Option<Date>,
    #[serde(default)]
    pub date_fin: Option<Date>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

/// Une séance d'une version publiée que l'indisponibilité gêne : la version ne change pas ;
/// la direction règle par une modification de séance ou une nouvelle version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeanceGenee {
    pub seance: SeanceId,
    pub version: VersionEmploiDuTempsId,
    pub libelle: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Declaration {
    pub ids: Vec<IndisponibiliteId>,
    pub seances_genees: Vec<SeanceGenee>,
}

pub async fn declarer_indisponibilite(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeIndisponibilite,
) -> Result<Declaration, Erreur> {
    if d.jours.is_empty() {
        return Err(Erreur::validation(
            "JOUR_INVALIDE",
            "Une indisponibilité porte sur au moins un jour.",
        ));
    }
    for j in &d.jours {
        super::jour_valide(*j)?;
    }
    if d.heure_fin <= d.heure_debut {
        return Err(Erreur::validation(
            "HEURES_INCOHERENTES",
            "Une indisponibilité finit après l'heure où elle commence.",
        ));
    }
    let commentaire = d
        .commentaire
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let enseignant = exiger_droit_pour(&mut tx, ctx, d.enseignant).await?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let mut ids = Vec::new();
        for &jour in &d.jours {
            let id = IndisponibiliteId::nouveau();
            sqlx::query!(
                "INSERT INTO indisponibilite_enseignant (id, ecole_id, annee_scolaire_id,
                        enseignant_id, jour, heure_debut, heure_fin, date_debut, date_fin,
                        commentaire, declaree_par, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11, $12)",
                id.0,
                ctx.ecole_id.0,
                d.annee.0,
                enseignant,
                jour,
                d.heure_debut,
                d.heure_fin,
                d.date_debut,
                d.date_fin,
                commentaire,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            ids.push(id);
        }
        let seances_genees = sqlx::query!(
            r#"SELECT s.id, s.version_id, s.jour, s.heure_debut, s.heure_fin, c.nom AS classe
                 FROM seance s
                 JOIN version_emploi_du_temps v ON v.id = s.version_id AND v.statut = 'publiee'
                 JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
                 JOIN classe c ON c.id = s.classe_id
                WHERE s.enseignant_id = $1 AND s.deleted_at IS NULL AND v.annee_scolaire_id = $2
                  AND s.jour = ANY($3) AND s.heure_debut < $5 AND $4 < s.heure_fin
                  AND daterange($6, $7, '[]') && daterange(v.date_debut, coalesce(v.date_fin, y.date_fin), '[]')
                ORDER BY s.jour, s.heure_debut"#,
            enseignant,
            d.annee.0,
            &d.jours,
            d.heure_debut,
            d.heure_fin,
            d.date_debut,
            d.date_fin
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|s| SeanceGenee {
            seance: SeanceId(s.id),
            version: VersionEmploiDuTempsId(s.version_id),
            libelle: format!(
                "{} {}–{}, {}",
                nom_du_jour(s.jour),
                heure(s.heure_debut),
                heure(s.heure_fin),
                s.classe
            ),
        })
        .collect();
        tx.commit().await?;
        Ok(Declaration {
            ids,
            seances_genees,
        })
    })
    .await
}

pub async fn retirer_indisponibilite(
    pool: &PgPool,
    ctx: &Contexte,
    id: IndisponibiliteId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let i = sqlx::query!(
            "SELECT enseignant_id, annee_scolaire_id FROM indisponibilite_enseignant
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "indisponibilité",
        })?;
        exiger_droit_pour(&mut tx, ctx, Some(EnseignantId(i.enseignant_id))).await?;
        annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        sqlx::query!(
            "UPDATE indisponibilite_enseignant SET deleted_at = now(), modifie_par = $2,
                    appareil_id = $3 WHERE id = $1",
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndisponibiliteVue {
    pub id: IndisponibiliteId,
    pub enseignant: EnseignantId,
    pub nom: String,
    pub jour: i16,
    pub heure_debut: Time,
    pub heure_fin: Time,
    pub date_debut: Option<Date>,
    pub date_fin: Option<Date>,
    pub commentaire: Option<String>,
}

/// Les indisponibilités de l'année : toutes (gestion, consultation de tout), sinon les siennes.
pub async fn indisponibilites(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<IndisponibiliteVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let tout = d.exiger(GERER_DISPONIBILITES).is_ok()
        || d.exiger(GERER).is_ok()
        || d.exiger(super::CONSULTER).is_ok();
    let moi = if tout {
        None
    } else {
        d.exiger(DECLARER_SIENNES)?;
        Some(ma_fiche(&mut cx, ctx).await?.unwrap_or_default())
    };
    Ok(sqlx::query!(
        "SELECT i.id, i.enseignant_id, t.nom || ' ' || t.prenom AS nom, i.jour, i.heure_debut,
                i.heure_fin, i.date_debut, i.date_fin, i.commentaire
           FROM indisponibilite_enseignant i JOIN enseignant t ON t.id = i.enseignant_id
          WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL
            AND ($3::uuid IS NULL OR i.enseignant_id = $3)
          ORDER BY t.nom, t.prenom, i.jour, i.heure_debut",
        annee.0,
        ctx.ecole_id.0,
        moi
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|i| IndisponibiliteVue {
        id: IndisponibiliteId(i.id),
        enseignant: EnseignantId(i.enseignant_id),
        nom: i.nom.unwrap_or_default(),
        jour: i.jour,
        heure_debut: i.heure_debut,
        heure_fin: i.heure_fin,
        date_debut: i.date_debut,
        date_fin: i.date_fin,
        commentaire: i.commentaire,
    })
    .collect())
}

// --- Avis ------------------------------------------------------------------------------------

/// Un enseignant donne son avis sur une version en consultation.
pub async fn donner_avis(
    pool: &PgPool,
    ctx: &Contexte,
    version: VersionEmploiDuTempsId,
    texte: &str,
) -> Result<AvisEnseignantId, Erreur> {
    let texte = Texte::nouveau("avis", texte)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger(super::CONSULTER_SIENNES)?;
        let moi = ma_fiche(&mut tx, ctx).await?.ok_or_else(|| {
            Erreur::metier(
                "ENSEIGNANT_REQUIS",
                "Seul un enseignant de l'école donne son avis sur l'emploi du temps.",
            )
        })?;
        let v = version_verrouillee(&mut tx, ctx, version.0, None).await?;
        annee_ouverte(&mut tx, ctx, v.annee).await?;
        let id = AvisEnseignantId::nouveau();
        sqlx::query!(
            "INSERT INTO avis_enseignant (id, ecole_id, annee_scolaire_id, version_id, enseignant_id,
                                          texte, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            id.0,
            ctx.ecole_id.0,
            v.annee,
            version.0,
            moi,
            texte.as_str(),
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

/// La direction répond à un avis : pris en compte ou non retenu.
pub async fn traiter_avis(
    pool: &PgPool,
    ctx: &Contexte,
    avis: AvisEnseignantId,
    retenu: bool,
    reponse: Option<&str>,
) -> Result<(), Erreur> {
    let reponse = reponse.map(str::trim).filter(|r| !r.is_empty());
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let a = sqlx::query!(
            "SELECT statut, annee_scolaire_id FROM avis_enseignant
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            avis.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "avis" })?;
        annee_ouverte(&mut tx, ctx, a.annee_scolaire_id).await?;
        if a.statut != StatutAvis::Envoye.as_str() {
            return Err(Erreur::metier("AVIS_DEJA_TRAITE", "Cet avis a déjà reçu sa réponse."));
        }
        let statut = if retenu {
            StatutAvis::PrisEnCompte
        } else {
            StatutAvis::NonRetenu
        };
        sqlx::query!(
            "UPDATE avis_enseignant SET statut = $2, reponse = $3, traite_par = $4, traite_le = now(),
                    modifie_par = $4, appareil_id = $5
              WHERE id = $1",
            avis.0,
            statut.as_str(),
            reponse,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AvisVue {
    pub id: AvisEnseignantId,
    pub enseignant: String,
    pub texte: String,
    pub statut: StatutAvis,
    pub reponse: Option<String>,
    pub envoye_le: OffsetDateTime,
}

/// Les avis d'une version : tous pour la direction, les siens pour un enseignant.
pub async fn avis(
    pool: &PgPool,
    ctx: &Contexte,
    version: VersionEmploiDuTempsId,
) -> Result<Vec<AvisVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let moi = if d.exiger(GERER).is_ok() {
        None
    } else {
        d.exiger(super::CONSULTER_SIENNES)?;
        Some(ma_fiche(&mut cx, ctx).await?.unwrap_or_default())
    };
    sqlx::query!(
        r#"SELECT a.id, t.nom || ' ' || t.prenom AS "enseignant!", a.texte, a.statut, a.reponse,
                  a.created_at
             FROM avis_enseignant a JOIN enseignant t ON t.id = a.enseignant_id
            WHERE a.version_id = $1 AND a.ecole_id = $2 AND a.deleted_at IS NULL
              AND ($3::uuid IS NULL OR a.enseignant_id = $3)
            ORDER BY a.created_at, a.id"#,
        version.0,
        ctx.ecole_id.0,
        moi
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|a| {
        Ok(AvisVue {
            id: AvisEnseignantId(a.id),
            enseignant: a.enseignant,
            texte: a.texte,
            statut: a.statut.parse()?,
            reponse: a.reponse,
            envoye_le: a.created_at,
        })
    })
    .collect()
}
