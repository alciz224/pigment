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
use time::{Date, Duration, OffsetDateTime, Time};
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
    /// Les jours déjà couverts par une indisponibilité notée avant : rien n'est ajouté.
    pub deja: Vec<i16>,
    pub seances_genees: Vec<SeanceGenee>,
}

/// Les dates calées sur le jour : du premier au dernier « lundi » de la période. Sans cela,
/// « le lundi, jusqu'au mercredi 7 » gênerait une semaine qui commence le mardi 6. Rien : ce
/// jour ne tombe pas dans la période.
fn caler(
    jour: i16,
    debut: Option<Date>,
    fin: Option<Date>,
) -> Option<(Option<Date>, Option<Date>)> {
    let ecart = |de: i16, a: i16| Duration::days(i64::from((a - de).rem_euclid(7)));
    let du = |d: Date| i16::from(d.weekday().number_from_monday());
    let debut = debut.map(|d| d.saturating_add(ecart(du(d), jour)));
    let fin = fin.map(|d| d.saturating_sub(ecart(jour, du(d))));
    match (debut, fin) {
        (Some(d), Some(f)) if d > f => None,
        p => Some(p),
    }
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
    if let (Some(a), Some(b)) = (d.date_debut, d.date_fin)
        && b < a
    {
        return Err(Erreur::validation(
            "DATES_INCOHERENTES",
            "La période finit après le jour où elle commence.",
        ));
    }
    let mut demandes = d.jours.clone();
    demandes.sort_unstable();
    demandes.dedup();
    let jours: Vec<(i16, Option<Date>, Option<Date>)> = demandes
        .iter()
        .filter_map(|&j| caler(j, d.date_debut, d.date_fin).map(|(a, b)| (j, a, b)))
        .collect();
    if jours.is_empty() {
        return Err(Erreur::validation(
            "DATES_SANS_CE_JOUR",
            format!(
                "Aucun {} entre ces deux dates.",
                demandes
                    .iter()
                    .map(|&j| nom_du_jour(j))
                    .collect::<Vec<_>>()
                    .join(", ni ")
            ),
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let enseignant = exiger_droit_pour(&mut tx, ctx, d.enseignant).await?;
        // L'enseignant d'abord : deux envois de la même déclaration se suivent.
        let actif = sqlx::query_scalar!(
            "SELECT actif FROM enseignant WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL
                FOR NO KEY UPDATE",
            enseignant,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "enseignant",
        })?;
        if !actif {
            return Err(Erreur::metier(
                "ENSEIGNANT_INACTIF",
                "Cet enseignant n'est plus en activité dans l'école.",
            ));
        }
        let annee = annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        if d.date_debut.is_some_and(|x| x > annee.fin) || d.date_fin.is_some_and(|x| x < annee.debut)
        {
            return Err(Erreur::validation(
                "DATES_HORS_ANNEE",
                "Ces dates sont hors de l'année scolaire.",
            ));
        }
        let mut ids = Vec::new();
        let mut deja = Vec::new();
        for &(jour, date_debut, date_fin) in &jours {
            let couvert = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM indisponibilite_enseignant
                     WHERE enseignant_id = $1 AND annee_scolaire_id = $2 AND jour = $3
                       AND deleted_at IS NULL AND heure_debut <= $4 AND heure_fin >= $5
                       AND daterange(date_debut, date_fin, '[]') @> daterange($6, $7, '[]')) AS "x!""#,
                enseignant,
                d.annee.0,
                jour,
                d.heure_debut,
                d.heure_fin,
                date_debut,
                date_fin
            )
            .fetch_one(&mut *tx)
            .await?;
            if couvert {
                deja.push(jour);
                continue;
            }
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
                date_debut,
                date_fin,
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
            deja,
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

/// Un cours prévu à une heure où celui qui doit le faire est indisponible (D144) : la semaine
/// publiée ne change pas, la direction règle (changement du jour, ou nouvelle semaine).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoursGene {
    pub indisponibilite: Uuid,
    pub seance: Uuid,
    pub matiere: String,
    pub classe: String,
    pub debut: Time,
    pub fin: Time,
    /// La première date à régler, et combien il y en a.
    pub date: Date,
    pub fois: i64,
}

/// Les cours gênés à partir du jour `le`, date par date : ni les jours sans cours, ni les
/// séances déjà annulées, remplacées ou déplacées ; avec les remplacements et les séances
/// déplacées qui tombent sur l'indisponibilité de celui qui les fait.
pub(crate) async fn cours_genes(
    cx: &mut PgConnection,
    annee: Uuid,
    enseignant: Option<Uuid>,
    le: Date,
) -> Result<Vec<CoursGene>, Erreur> {
    Ok(sqlx::query!(
        r#"WITH i AS (
               SELECT id, enseignant_id, jour, heure_debut, heure_fin,
                      greatest($3::date, date_debut) AS des, date_fin
                 FROM indisponibilite_enseignant
                WHERE annee_scolaire_id = $1 AND deleted_at IS NULL
                  AND ($2::uuid IS NULL OR enseignant_id = $2)),
           g AS (
               SELECT i.id AS indispo, s.id AS seance, s.heure_debut, s.heure_fin, j.j::date AS le_jour
                 FROM i
                 JOIN seance s ON s.enseignant_id = i.enseignant_id AND s.jour = i.jour
                      AND s.deleted_at IS NULL
                      AND s.heure_debut < i.heure_fin AND i.heure_debut < s.heure_fin
                 JOIN version_emploi_du_temps v ON v.id = s.version_id AND v.deleted_at IS NULL
                      AND v.annee_scolaire_id = $1 AND v.statut IN ('publiee', 'remplacee')
                 JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
                 CROSS JOIN LATERAL generate_series(greatest(i.des, v.date_debut)::timestamp,
                      least(i.date_fin, coalesce(v.date_fin, y.date_fin))::timestamp,
                      interval '1 day') AS j (j)
                WHERE extract(isodow FROM j.j)::smallint = i.jour
                  AND NOT EXISTS (SELECT 1 FROM modification_seance m
                                   WHERE m.seance_id = s.id AND m.date = j.j::date
                                     AND m.deleted_at IS NULL AND m.type <> 'changement_salle')
                  AND pas_de_cours(s.classe_id, j.j::date, edt_demi(s.heure_debut)) IS NULL
               UNION ALL
               SELECT i.id, s.id, s.heure_debut, s.heure_fin, m.date
                 FROM i
                 JOIN modification_seance m ON m.enseignant_remplacant_id = i.enseignant_id
                      AND m.type = 'remplacement' AND m.deleted_at IS NULL
                      AND m.annee_scolaire_id = $1
                      AND m.date >= i.des AND (i.date_fin IS NULL OR m.date <= i.date_fin)
                      AND extract(isodow FROM m.date)::smallint = i.jour
                 JOIN seance s ON s.id = m.seance_id
                      AND s.heure_debut < i.heure_fin AND i.heure_debut < s.heure_fin
                WHERE pas_de_cours(s.classe_id, m.date, edt_demi(s.heure_debut)) IS NULL
               UNION ALL
               SELECT i.id, s.id, m.nouvelle_heure_debut, m.nouvelle_heure_fin, m.nouvelle_date
                 FROM i
                 JOIN seance s ON s.enseignant_id = i.enseignant_id
                 JOIN modification_seance m ON m.seance_id = s.id
                      AND m.type = 'deplacement' AND m.deleted_at IS NULL
                      AND m.annee_scolaire_id = $1
                      AND m.nouvelle_date >= i.des
                      AND (i.date_fin IS NULL OR m.nouvelle_date <= i.date_fin)
                      AND extract(isodow FROM m.nouvelle_date)::smallint = i.jour
                      AND m.nouvelle_heure_debut < i.heure_fin AND i.heure_debut < m.nouvelle_heure_fin)
           SELECT g.indispo AS "indispo!", g.seance AS "seance!", t.libelle AS matiere, c.nom AS classe,
                  g.heure_debut AS "debut!", g.heure_fin AS "fin!",
                  min(g.le_jour) AS "date!", count(*) AS "fois!"
             FROM g
             JOIN seance s ON s.id = g.seance
             JOIN classe c ON c.id = s.classe_id
             JOIN attribution a ON a.id = s.attribution_id
             JOIN programme p ON p.id = a.programme_id
             JOIN matiere t ON t.id = p.matiere_id
            GROUP BY g.indispo, g.seance, t.libelle, c.nom, g.heure_debut, g.heure_fin
            ORDER BY min(g.le_jour), g.heure_debut, c.nom, g.seance"#,
        annee,
        enseignant,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|g| CoursGene {
        indisponibilite: g.indispo,
        seance: g.seance,
        matiere: g.matiere,
        classe: g.classe,
        debut: g.debut,
        fin: g.fin,
        date: g.date,
        fois: g.fois,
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
