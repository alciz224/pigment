//! Seuils d'alerte de discipline (D119 ; D-043). Un seuil compte les incidents où l'élève
//! est auteur, sur la période en cours ou sur l'année. L'atteindre alerte la direction ;
//! **aucune sanction n'est créée automatiquement**.
//!
//! **[ADAPTATION]** L'alerte est une lecture (`alertes_discipline`), comme les élèves au-dessus
//! du seuil d'absences (D52) : la direction la consulte depuis son tableau de bord.

use std::collections::BTreeMap;

use domaine::discipline::{
    CONSULTER, CibleSeuil, FauteComptee, PARAMETRER, bornes_du_seuil, compter_pour_seuil,
};
use domaine::enums::{CategorieFaute, PorteeSeuil};
use domaine::id::{AnneeScolaireId, InscriptionId};
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::{Erreur, rejouer};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeSeuil {
    pub annee: AnneeScolaireId,
    /// Code du type de faute ; vide avec `categorie` vide : toutes les fautes.
    #[serde(default)]
    pub type_faute: Option<String>,
    #[serde(default)]
    pub categorie: Option<CategorieFaute>,
    pub nombre: i16,
    pub portee: PorteeSeuil,
}

/// Pose un seuil ; renvoie son identifiant.
pub async fn poser_seuil(pool: &PgPool, ctx: &Contexte, d: &DemandeSeuil) -> Result<Uuid, Erreur> {
    if d.nombre <= 0 {
        return Err(Erreur::validation(
            "VALEUR_NON_POSITIVE",
            "Un seuil est un nombre d'incidents, au moins 1.",
        ));
    }
    if d.type_faute.is_some() && d.categorie.is_some() {
        return Err(Erreur::validation(
            "SEUIL_CIBLE_INCOHERENTE",
            "Un seuil vise un type de faute, ou une catégorie, ou toutes les fautes : pas les deux.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let type_faute = match &d.type_faute {
            None => None,
            Some(code) => Some(
                sqlx::query_scalar!(
                    "SELECT id FROM type_faute
                      WHERE ecole_id = $1 AND code = upper(btrim($2)) AND actif
                        AND deleted_at IS NULL FOR SHARE",
                    ctx.ecole_id.0,
                    code
                )
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Erreur::metier(
                    "TYPE_FAUTE_INCONNU",
                    "Ce type de faute n'existe pas à l'école, ou il a été retiré.",
                ))?,
            ),
        };
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO seuil_alerte_discipline (id, ecole_id, annee_scolaire_id, type_faute_id,
                                                   categorie, nombre, portee, modifie_par,
                                                   appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            id,
            ctx.ecole_id.0,
            d.annee.0,
            type_faute,
            d.categorie.map(|c| c.as_str()),
            d.nombre,
            d.portee.as_str(),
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

/// Le seuil verrouillé, dans une année ouverte, à la version lue par l'écran.
async fn seuil_verrouille(
    cx: &mut sqlx::PgConnection,
    ctx: &Contexte,
    seuil: Uuid,
    version: i64,
) -> Result<(), Erreur> {
    let s = sqlx::query!(
        "SELECT annee_scolaire_id, version FROM seuil_alerte_discipline
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        seuil,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "seuil d'alerte",
    })?;
    annee_ouverte(cx, ctx, s.annee_scolaire_id).await?;
    if s.version != version {
        return Err(Erreur::modifiee_entre_temps());
    }
    Ok(())
}

/// Change le nombre et la durée d'un seuil ; les fautes qu'il compte ne changent pas (D-099).
pub async fn changer_seuil(
    pool: &PgPool,
    ctx: &Contexte,
    seuil: Uuid,
    version: i64,
    nombre: i16,
    portee: PorteeSeuil,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        seuil_verrouille(&mut tx, ctx, seuil, version).await?;
        sqlx::query!(
            "UPDATE seuil_alerte_discipline SET nombre = $2, portee = $3, modifie_par = $4,
                                                appareil_id = $5
              WHERE id = $1",
            seuil,
            nombre,
            portee.as_str(),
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

/// Retire un seuil (jamais effacé : `deleted_at`).
pub async fn retirer_seuil(
    pool: &PgPool,
    ctx: &Contexte,
    seuil: Uuid,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        seuil_verrouille(&mut tx, ctx, seuil, version).await?;
        sqlx::query!(
            "UPDATE seuil_alerte_discipline SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            seuil,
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

/// Reprend les seuils de l'année précédente, sauf ceux d'une faute retirée. Appelé par
/// `ouvrir_annee`, dans sa transaction. **[AMÉLIORATION]**
pub(crate) async fn reconduire_seuils(
    cx: &mut sqlx::PgConnection,
    ctx: &Contexte,
    precedente: Uuid,
    annee: Uuid,
) -> Result<u64, Erreur> {
    let anciens = sqlx::query_scalar!(
        "SELECT s.id FROM seuil_alerte_discipline s LEFT JOIN type_faute t ON t.id = s.type_faute_id
          WHERE s.ecole_id = $1 AND s.annee_scolaire_id = $2 AND s.actif AND s.deleted_at IS NULL
            AND coalesce(t.actif, true) ORDER BY s.id",
        ctx.ecole_id.0,
        precedente
    )
    .fetch_all(&mut *cx)
    .await?;
    let nouveaux: Vec<Uuid> = anciens.iter().map(|_| Uuid::now_v7()).collect();
    Ok(sqlx::query!(
        "INSERT INTO seuil_alerte_discipline (id, ecole_id, annee_scolaire_id, type_faute_id,
                                              categorie, nombre, portee, modifie_par, appareil_id)
         SELECT n.id, s.ecole_id, $3, s.type_faute_id, s.categorie, s.nombre, s.portee, $4, $5
           FROM unnest($1::uuid[], $2::uuid[]) AS n (ancien, id)
           JOIN seuil_alerte_discipline s ON s.id = n.ancien",
        &anciens,
        &nouveaux,
        annee,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SeuilVue {
    pub id: Uuid,
    pub version: i64,
    /// La faute précise que le seuil compte a été retirée.
    pub retiree: bool,
    /// « Bagarre », « Violence » ou « Toutes les fautes ».
    pub fautes: String,
    pub nombre: i16,
    pub portee: PorteeSeuil,
}

pub(crate) fn categorie_lisible(c: CategorieFaute) -> &'static str {
    match c {
        CategorieFaute::Retard => "Retards",
        CategorieFaute::Absence => "Absences",
        CategorieFaute::Comportement => "Comportement",
        CategorieFaute::Tricherie => "Tricherie",
        CategorieFaute::Violence => "Violence",
        CategorieFaute::Degradation => "Dégradations",
        CategorieFaute::Autre => "Autres fautes",
    }
}

struct SeuilLu {
    vue: SeuilVue,
    cible: CibleSeuil,
}

async fn lire_seuils(
    cx: &mut sqlx::PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<SeuilLu>, Erreur> {
    sqlx::query!(
        r#"SELECT s.id, s.version, s.type_faute_id, t.libelle AS "libelle?", t.actif AS "actif?",
                  s.categorie, s.nombre, s.portee
             FROM seuil_alerte_discipline s LEFT JOIN type_faute t ON t.id = s.type_faute_id
            WHERE s.ecole_id = $1 AND s.annee_scolaire_id = $2 AND s.actif
              AND s.deleted_at IS NULL
            ORDER BY t.libelle NULLS FIRST, s.categorie NULLS FIRST, s.portee DESC, s.id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|s| {
        let categorie: Option<CategorieFaute> =
            s.categorie.as_deref().map(str::parse).transpose()?;
        let (cible, fautes) = match (s.type_faute_id, categorie) {
            (Some(t), _) => (CibleSeuil::Type(t), s.libelle.unwrap_or_default()),
            (None, Some(c)) => (CibleSeuil::Categorie(c), categorie_lisible(c).to_owned()),
            (None, None) => (CibleSeuil::Toutes, "Toutes les fautes".to_owned()),
        };
        Ok(SeuilLu {
            vue: SeuilVue {
                id: s.id,
                version: s.version,
                retiree: s.actif == Some(false),
                fautes,
                nombre: s.nombre,
                portee: s.portee.parse()?,
            },
            cible,
        })
    })
    .collect()
}

/// Les seuils de l'année.
pub async fn seuils(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<SeuilVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    super::lecture::exiger_un_droit(&mut cx, ctx).await?;
    Ok(lire_seuils(&mut cx, ctx, annee)
        .await?
        .into_iter()
        .map(|s| s.vue)
        .collect())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AlerteDiscipline {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub seuil: SeuilVue,
    /// Incidents comptés (au moins le seuil).
    pub incidents: usize,
}

/// D119 : les élèves qui atteignent un seuil à la date `le` (aujourd'hui par défaut). Les
/// incidents classés sans suite ne comptent pas **[HYPOTHÈSE]**. `discipline.consulter`.
pub async fn alertes_discipline(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    le: Option<Date>,
) -> Result<Vec<AlerteDiscipline>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(CONSULTER)?;
    let le = le.unwrap_or_else(|| OffsetDateTime::now_utc().date());
    let seuils = lire_seuils(&mut cx, ctx, annee).await?;
    if seuils.is_empty() {
        return Ok(Vec::new());
    }
    let a = sqlx::query!(
        "SELECT date_debut, date_fin FROM annee_scolaire WHERE id = $1 AND ecole_id = $2",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    // Les élèves en cours, leur classe, la période de leur calendrier qui contient `le`.
    let eleves = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, c.nom AS "classe?",
                  cp.date_debut AS "periode_debut?", cp.date_fin AS "periode_fin?"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN calendrier k ON k.annee_scolaire_id = i.annee_scolaire_id
                                   AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
             LEFT JOIN calendrier_periode cp ON cp.calendrier_id = k.id AND cp.deleted_at IS NULL
                                            AND $3 BETWEEN cp.date_debut AND cp.date_fin
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY c.nom, e.nom_recherche, i.id"#,
        ctx.ecole_id.0,
        annee.0,
        le
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = eleves.iter().map(|e| e.id).collect();
    let mut fautes: BTreeMap<Uuid, Vec<FauteComptee>> = BTreeMap::new();
    // La chaîne se déroule une fois par élève : dans un `IN`, elle se rejouait pour chaque paire
    // élève × implication (plus d'une minute à 3 000 élèves et 6 000 incidents, E-155).
    for f in sqlx::query!(
        r#"SELECT i AS "inscription!", x.type_faute_id, t.categorie, x.date
             FROM UNNEST($1::uuid[]) AS i
             CROSS JOIN LATERAL inscriptions_de_la_chaine(i) AS origine
             JOIN implication m ON m.inscription_id = origine
                               AND m.role = 'auteur' AND m.deleted_at IS NULL
             JOIN incident x ON x.id = m.incident_id AND x.deleted_at IS NULL
                            AND x.statut <> 'classe_sans_suite'
             JOIN type_faute t ON t.id = x.type_faute_id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    {
        fautes.entry(f.inscription).or_default().push(FauteComptee {
            type_faute: f.type_faute_id,
            categorie: f.categorie.parse()?,
            date: f.date,
        });
    }
    let mut alertes = Vec::new();
    for e in eleves {
        let Some(siennes) = fautes.get(&e.id) else {
            continue;
        };
        let periode = e.periode_debut.zip(e.periode_fin);
        for s in &seuils {
            let (du, au) = bornes_du_seuil(s.vue.portee, (a.date_debut, a.date_fin), periode);
            let n = compter_pour_seuil(s.cible, siennes, du, au.min(le));
            if n >= s.vue.nombre as usize {
                alertes.push(AlerteDiscipline {
                    inscription: InscriptionId(e.id),
                    nom: e.nom.clone(),
                    prenom: e.prenom.clone(),
                    classe: e.classe.clone(),
                    seuil: s.vue.clone(),
                    incidents: n,
                });
            }
        }
    }
    Ok(alertes)
}
