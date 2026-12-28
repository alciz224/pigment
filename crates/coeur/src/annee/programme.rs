//! Programme : matières, coefficients, heures, par niveau et par année (D13, D154, D164 ;
//! référence `server/data/programme.py`).

use domaine::annee::Centiemes;
use domaine::enums::TypeSalle;
use domaine::id::{AnneeScolaireId, ProgrammeId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{annee_ouverte, exiger_cycle_propose, inconnu, niveau, serie};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::transaction::controler_version;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeProgramme {
    /// Code du niveau, ex. « 11E ».
    pub niveau: String,
    /// Code de la série ; vide : la ligne vaut pour toutes les séries du niveau (D13).
    pub serie: Option<String>,
    /// Code de la matière du catalogue national (D164).
    pub matiere: String,
    pub coefficient: String,
    pub heures_semaine: String,
    /// Type de salle exigé par la matière, pour l'emploi du temps.
    pub type_salle: Option<TypeSalle>,
}

fn nombres(coefficient: &str, heures: &str) -> Result<(Centiemes, Centiemes), Erreur> {
    // Un coefficient nul ferait disparaître la matière de la moyenne sans que personne ne
    // le voie (référence).
    Ok((
        Centiemes::lire_positif("coefficient", coefficient)?,
        Centiemes::lire("heures par semaine", heures)?,
    ))
}

/// Pose une matière au programme d'un niveau. Une matière déjà posée pour ce niveau et cette
/// série : `MATIERE_DEJA_AU_PROGRAMME` (BD), on modifie la ligne existante.
pub async fn poser_programme(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeProgramme,
) -> Result<ProgrammeId, Erreur> {
    let (coefficient, heures) = nombres(&d.coefficient, &d.heures_semaine)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("programme.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let n = niveau(&mut tx, &d.niveau).await?;
        exiger_cycle_propose(&mut tx, ctx, n.cycle_id).await?;
        let serie = serie(&mut tx, n.id, d.serie.as_deref(), false).await?;
        let matiere = sqlx::query_scalar!(
            "SELECT id FROM matiere WHERE code = $1 AND actif AND deleted_at IS NULL",
            d.matiere
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("MATIERE_INCONNUE", "Matière", &d.matiere))?;
        let id = poser_ligne(
            &mut tx,
            ctx,
            &Place {
                annee: annee.0,
                cycle: n.cycle_id,
                niveau: n.id,
                serie,
            },
            matiere,
            &Valeurs {
                coefficient,
                heures,
                type_salle: d.type_salle,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ModificationProgramme {
    pub coefficient: String,
    pub heures_semaine: String,
    pub type_salle: Option<TypeSalle>,
}

/// Un coefficient se corrige ; les bulletins déjà figés ne bougent pas. Renvoie la nouvelle
/// version.
pub async fn modifier_programme(
    pool: &PgPool,
    ctx: &Contexte,
    ligne: ProgrammeId,
    version: i64,
    m: &ModificationProgramme,
) -> Result<i64, Erreur> {
    let (coefficient, heures) = nombres(&m.coefficient, &m.heures_semaine)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("programme.gerer")?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE programme
                SET coefficient = $4::int8 / 100.0, heures_semaine = $5::int8 / 100.0, type_salle = $6,
                    modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version",
            ligne.0,
            ctx.ecole_id.0,
            version,
            coefficient.en_centiemes(),
            heures.en_centiemes(),
            m.type_salle.map(TypeSalle::as_str),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(
            &mut tx,
            "programme",
            "ligne de programme",
            ligne.0,
            ctx.ecole_id,
            u64::from(nouvelle.is_some()),
        )
        .await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}

/// Retire une matière du programme si personne ne l'enseigne : sinon ses notes perdraient
/// leur coefficient (référence `retirer_une_ligne`). La ligne d'une série rend ses enseignants
/// à la ligne commune s'il y en a une. La ligne est verrouillée ; une
/// attribution simultanée attend, puis voit la ligne retirée.
pub async fn retirer_programme(
    pool: &PgPool,
    ctx: &Contexte,
    ligne: ProgrammeId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("programme.gerer")?;
        let lue = sqlx::query_scalar!(
            "SELECT version FROM programme WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            ligne.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "ligne de programme",
        })?;
        if lue != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        retirer_ligne(&mut tx, ctx, ligne.0).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Une ligne, dans la transaction de l'appelant ---------------------------------------

/// Où se range une ligne : l'année, le niveau, la série (vide : toutes).
struct Place {
    annee: Uuid,
    cycle: Uuid,
    niveau: Uuid,
    serie: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Valeurs {
    coefficient: Centiemes,
    heures: Centiemes,
    type_salle: Option<TypeSalle>,
}

/// Pose une ligne. Celle d'une série l'emporte sur la ligne commune (D154) : les classes de la
/// série gardent leur enseignant, leurs notes et leurs appels, qui passent à la nouvelle ligne.
async fn poser_ligne(
    tx: &mut PgConnection,
    ctx: &Contexte,
    p: &Place,
    matiere: Uuid,
    v: &Valeurs,
) -> Result<ProgrammeId, Erreur> {
    // La ligne commune d'abord : une attribution simultanée attend, puis voit la nouvelle.
    let commune = sqlx::query_scalar!(
        "SELECT id FROM programme WHERE annee_scolaire_id = $1 AND niveau_id = $2 AND matiere_id = $3
            AND serie_id IS NULL AND deleted_at IS NULL FOR UPDATE",
        p.annee,
        p.niveau,
        matiere
    )
    .fetch_optional(&mut *tx)
    .await?;
    let id = ProgrammeId::nouveau();
    sqlx::query!(
        "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, serie_id, matiere_id,
                                coefficient, heures_semaine, type_salle, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::int8 / 100.0, $9::int8 / 100.0, $10, $11, $12)",
        id.0,
        ctx.ecole_id.0,
        p.annee,
        p.cycle,
        p.niveau,
        p.serie,
        matiere,
        v.coefficient.en_centiemes(),
        v.heures.en_centiemes(),
        v.type_salle.map(TypeSalle::as_str),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    if let (Some(commune), Some(serie)) = (commune, p.serie) {
        sqlx::query!(
            "UPDATE attribution a SET programme_id = $2, modifie_par = $4, appareil_id = $5
               FROM classe c
              WHERE c.id = a.classe_id AND c.serie_id = $3 AND a.programme_id = $1
                AND a.deleted_at IS NULL",
            commune,
            id.0,
            serie,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(id)
}

/// Retire une ligne que l'appelant a verrouillée.
async fn retirer_ligne(tx: &mut PgConnection, ctx: &Contexte, ligne: Uuid) -> Result<(), Erreur> {
    let commune = sqlx::query_scalar!(
        "SELECT g.id FROM programme g JOIN programme s
             ON s.annee_scolaire_id = g.annee_scolaire_id AND s.niveau_id = g.niveau_id
            AND s.matiere_id = g.matiere_id
          WHERE s.id = $1 AND s.serie_id IS NOT NULL AND g.serie_id IS NULL AND g.deleted_at IS NULL
            FOR SHARE OF g",
        ligne
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(commune) = commune {
        sqlx::query!(
            "UPDATE attribution SET programme_id = $2, modifie_par = $3, appareil_id = $4
              WHERE programme_id = $1 AND deleted_at IS NULL",
            ligne,
            commune,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    let classes = sqlx::query_scalar!(
        "SELECT c.nom FROM attribution a JOIN classe c ON c.id = a.classe_id
          WHERE a.programme_id = $1 AND a.deleted_at IS NULL ORDER BY c.nom",
        ligne
    )
    .fetch_all(&mut *tx)
    .await?;
    if !classes.is_empty() {
        let matiere = sqlx::query_scalar!(
            "SELECT m.libelle FROM programme p JOIN matiere m ON m.id = p.matiere_id WHERE p.id = $1",
            ligne
        )
        .fetch_one(&mut *tx)
        .await?;
        return Err(Erreur::metier(
            "MATIERE_ATTRIBUEE",
            format!(
                "{matiere} a un enseignant en {} : retirer d'abord l'attribution.",
                classes.join(", ")
            ),
        ));
    }
    sqlx::query!(
        "UPDATE programme SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
        ligne,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

// --- La feuille d'un niveau (B32, D-091) --------------------------------------------------

/// La ligne telle que l'écran l'a montrée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LigneVue {
    pub ligne: ProgrammeId,
    pub version: i64,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LigneDeFeuille {
    pub matiere: String,
    /// Vide : la matière n'est pas (ou plus) enseignée ici.
    pub coefficient: String,
    /// Vide : pas encore fixées.
    pub heures: String,
    pub type_salle: Option<TypeSalle>,
    /// Vide : la matière n'était pas au programme.
    pub vu: Option<LigneVue>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeuilleProgramme {
    pub niveau: String,
    /// Vide : pour toutes les séries du niveau.
    pub serie: Option<String>,
    pub lignes: Vec<LigneDeFeuille>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleEcrite {
    pub ajoutees: usize,
    pub modifiees: usize,
    pub retirees: usize,
}

/// Enregistre toute la feuille d'un niveau (et d'une série) d'un coup. Une ligne qui a changé
/// depuis l'affichage : rien n'est écrit.
pub async fn enregistrer_programme(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &FeuilleProgramme,
) -> Result<FeuilleEcrite, Erreur> {
    let mut voulues: Vec<(&LigneDeFeuille, Option<Valeurs>)> = Vec::new();
    for l in &d.lignes {
        let v = if l.coefficient.trim().is_empty() {
            None
        } else {
            let heures = match l.heures.trim() {
                "" => "0",
                h => h,
            };
            let (coefficient, heures) = nombres(&l.coefficient, heures)?;
            Some(Valeurs {
                coefficient,
                heures,
                type_salle: l.type_salle,
            })
        };
        if voulues.iter().any(|(x, _)| x.matiere == l.matiere) {
            return Err(Erreur::validation(
                "MATIERE_EN_DOUBLE",
                "Une matière est deux fois sur la feuille.",
            ));
        }
        voulues.push((l, v));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("programme.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let n = niveau(&mut tx, &d.niveau).await?;
        exiger_cycle_propose(&mut tx, ctx, n.cycle_id).await?;
        let serie = serie(&mut tx, n.id, d.serie.as_deref(), false).await?;
        let place = Place {
            annee: annee.0,
            cycle: n.cycle_id,
            niveau: n.id,
            serie,
        };
        let mut actuelles = std::collections::HashMap::new();
        for r in sqlx::query!(
            r#"SELECT p.id, p.version, p.matiere_id, (p.coefficient * 100)::int8 AS "coefficient!",
                      (p.heures_semaine * 100)::int8 AS "heures!", p.type_salle
                 FROM programme p
                WHERE p.annee_scolaire_id = $1 AND p.niveau_id = $2 AND p.ecole_id = $3
                  AND p.serie_id IS NOT DISTINCT FROM $4 AND p.deleted_at IS NULL
                ORDER BY p.id FOR UPDATE"#,
            annee.0,
            n.id,
            ctx.ecole_id.0,
            serie
        )
        .fetch_all(&mut *tx)
        .await?
        {
            actuelles.insert(
                r.matiere_id,
                (
                    r.id,
                    r.version,
                    Valeurs {
                        coefficient: Centiemes::depuis_centiemes(r.coefficient),
                        heures: Centiemes::depuis_centiemes(r.heures),
                        type_salle: r.type_salle.as_deref().map(str::parse).transpose()?,
                    },
                ),
            );
        }
        let mut fait = FeuilleEcrite::default();
        for (l, v) in &voulues {
            let matiere = sqlx::query_scalar!(
                "SELECT id FROM matiere WHERE code = $1 AND deleted_at IS NULL
                    AND (actif OR $2)",
                l.matiere,
                l.vu.is_some()
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| inconnu("MATIERE_INCONNUE", "Matière", &l.matiere))?;
            let actuelle = actuelles.get(&matiere);
            if actuelle.map(|a| (a.0, a.1)) != l.vu.map(|x| (x.ligne.0, x.version)) {
                return Err(Erreur::modifiee_entre_temps());
            }
            match (actuelle, v) {
                (None, None) => {}
                (None, Some(v)) => {
                    poser_ligne(&mut tx, ctx, &place, matiere, v).await?;
                    fait.ajoutees += 1;
                }
                (Some((id, ..)), None) => {
                    retirer_ligne(&mut tx, ctx, *id).await?;
                    fait.retirees += 1;
                }
                (Some((_, _, avant)), Some(v)) if avant == v => {}
                (Some((id, ..)), Some(v)) => {
                    sqlx::query!(
                        "UPDATE programme SET coefficient = $2::int8 / 100.0, heures_semaine = $3::int8 / 100.0,
                                type_salle = $4, modifie_par = $5, appareil_id = $6
                          WHERE id = $1",
                        id,
                        v.coefficient.en_centiemes(),
                        v.heures.en_centiemes(),
                        v.type_salle.map(TypeSalle::as_str),
                        ctx.utilisateur_id.0,
                        ctx.appareil_id.0
                    )
                    .execute(&mut *tx)
                    .await?;
                    fait.modifiees += 1;
                }
            }
        }
        tx.commit().await?;
        Ok(fait)
    })
    .await
}
