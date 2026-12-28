//! Assiduité (tranche T4 ; SERVICES.md « Tranche T4 », DATA_MODEL.md § 10, D-028).
//!
//! A1 : réglages de l'année, jours sans cours, appel (`appel`) et ses lectures (`lecture`).
//! A2 : justifications et départs signalés (`justification`), dispenses (`dispenses`),
//! absences des enseignants (`enseignants`), compteurs et alertes (`lecture`).
//! Ordre des verrous : l'année en partage, puis le verrou consultatif du moment appelé, puis
//! la trace d'appel, puis les inscriptions de la classe en partage, puis leurs absences.

pub mod appel;
pub mod dispenses;
pub mod enseignants;
pub mod justification;
pub mod lecture;

use domaine::enums::{DemiJourneeFermee, ModeAppel, MotifJourSansCours, StatutAnnee};
use domaine::id::{AnneeScolaireId, JourSansCoursId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

/// « 02/10/2026 », comme sur les écrans de l'école.
pub(crate) fn date_fr(d: Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

// --- Réglages de l'année (D49, D51, D52, D56, D58) ------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReglagesAssiduite {
    pub mode_appel: ModeAppel,
    /// Jours pour trancher un justificatif ; au-delà, `absence.justifier_hors_delai` (D51).
    pub delai_justification_jours: i16,
    /// Demi-journées non justifiées dans une période qui déclenchent une alerte ; vide = pas
    /// d'alerte (D52).
    pub seuil_alerte_absences: Option<i16>,
    pub afficher_absences_bulletin: bool,
    pub transmettre_absences_transfert: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReglagesEnregistres {
    /// La nouvelle version de l'année.
    pub version: i64,
    /// Le jour d'où vaut le nouveau mode d'appel, quand il a changé après des appels ; vide :
    /// toute l'année (aucun appel encore) ou mode inchangé.
    pub mode_appel_depuis: Option<Date>,
}

/// Le mode d'appel en vigueur un jour donné (D-030).
pub(crate) async fn mode_appel_du(
    cx: &mut PgConnection,
    annee: AnneeScolaireId,
    jour: Date,
) -> Result<ModeAppel, Erreur> {
    Ok(
        sqlx::query_scalar!(r#"SELECT mode_appel_du($1, $2) AS "mode!""#, annee.0, jour)
            .fetch_one(cx)
            .await?
            .parse()?,
    )
}

/// Règle l'assiduité de l'année. Le mode d'appel peut changer en cours d'année (D-030) : sans
/// appel encore, il vaut pour toute l'année ; sinon à partir du lendemain du dernier jour
/// appelé, et les jours déjà appelés gardent le leur.
pub async fn regler_assiduite(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    r: &ReglagesAssiduite,
) -> Result<ReglagesEnregistres, Erreur> {
    if r.delai_justification_jours < 0 {
        return Err(Erreur::validation(
            "VALEUR_NON_POSITIVE",
            "Un délai de justification se compte en jours, à partir de 0.",
        ));
    }
    if r.seuil_alerte_absences.is_some_and(|s| s <= 0) {
        return Err(Erreur::validation(
            "VALEUR_NON_POSITIVE",
            "Le seuil d'alerte est un nombre de demi-journées, ou rien du tout si l'école ne veut pas d'alerte.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("annee.gerer")?;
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
        let dernier: Option<Date> = sqlx::query_scalar!(
            "SELECT max(date) AS dernier FROM (
                 SELECT date FROM appel WHERE annee_scolaire_id = $1 AND deleted_at IS NULL
                 UNION ALL
                 SELECT date FROM absence WHERE annee_scolaire_id = $1 AND deleted_at IS NULL) j",
            annee.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let mut depuis = None;
        if let Some(jour) = dernier {
            let lendemain = jour.next_day().ok_or(Erreur::Introuvable { entite: "date" })?;
            let mut mode = mode_appel_du(&mut tx, annee, lendemain).await?;
            if mode != r.mode_appel {
                // Un changement prévu à partir de ce jour, jamais utilisé, est remplacé.
                sqlx::query!(
                    "UPDATE changement_mode_appel SET deleted_at = now(), modifie_par = $3, appareil_id = $4
                      WHERE annee_scolaire_id = $1 AND depuis >= $2 AND deleted_at IS NULL",
                    annee.0,
                    lendemain,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                mode = mode_appel_du(&mut tx, annee, lendemain).await?;
            }
            if mode != r.mode_appel {
                sqlx::query!(
                    "INSERT INTO changement_mode_appel (id, ecole_id, annee_scolaire_id, depuis,
                                                        mode_appel, modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)",
                    Uuid::now_v7(),
                    ctx.ecole_id.0,
                    annee.0,
                    lendemain,
                    r.mode_appel.as_str(),
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                depuis = Some(lendemain);
            }
        }
        // Sans appel encore, le mode de l'année entière change ; sinon il reste celui du début.
        let nouvelle = sqlx::query_scalar!(
            "UPDATE annee_scolaire
                SET mode_appel = CASE WHEN $10 THEN $3 ELSE mode_appel END,
                    delai_justification_jours = $4, seuil_alerte_absences = $5,
                    afficher_absences_bulletin = $6, transmettre_absences_transfert = $7,
                    modifie_par = $8, appareil_id = $9
              WHERE id = $1 AND ecole_id = $2 RETURNING version",
            annee.0,
            ctx.ecole_id.0,
            r.mode_appel.as_str(),
            r.delai_justification_jours,
            r.seuil_alerte_absences,
            r.afficher_absences_bulletin,
            r.transmettre_absences_transfert,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
            dernier.is_none()
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(ReglagesEnregistres {
            version: nouvelle,
            mode_appel_depuis: depuis,
        })
    })
    .await
}

// --- Jours sans cours (D171, D172, D175) ------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeJourSansCours {
    pub date_debut: Date,
    /// La même date pour un seul jour.
    pub date_fin: Date,
    /// Vide : journées entières.
    pub demi_journee: Option<DemiJourneeFermee>,
    /// Code du cycle ; vide : toute l'école.
    pub cycle: Option<String>,
    pub motif: MotifJourSansCours,
    /// Ex. « Fête de l'indépendance », « Ville morte ».
    pub libelle: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct JourSansCoursDeclare {
    pub id: JourSansCoursId,
    pub version: i64,
    /// Absences déjà saisies sur ces jours : elles restent, mais ne comptent plus (D172).
    pub absences_concernees: i64,
}

struct JourVerifie {
    libelle: String,
    cycle: Option<Uuid>,
}

async fn verifier_jour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeJourSansCours,
) -> Result<JourVerifie, Erreur> {
    if d.date_fin < d.date_debut {
        return Err(Erreur::validation(
            "DATES_INVERSEES",
            "La fin d'un jour sans cours vient après son début (le même jour pour un seul jour).",
        ));
    }
    let libelle = Texte::nouveau("libellé", &d.libelle)?.as_str().to_owned();
    let cycle = match &d.cycle {
        None => None,
        Some(code) => {
            let id = sqlx::query_scalar!(
                "SELECT c.id FROM cycle c JOIN ecole_cycle e ON e.cycle_id = c.id
                  WHERE c.code = $1 AND e.ecole_id = $2 AND e.deleted_at IS NULL",
                code,
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *cx)
            .await?
            .ok_or_else(|| inconnu("CYCLE_NON_OFFERT", "Cycle offert par l'école", code))?;
            Some(id)
        }
    };
    Ok(JourVerifie { libelle, cycle })
}

/// Absences vivantes couvertes par ce jour sans cours.
async fn absences_couvertes(cx: &mut PgConnection, jour: Uuid) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM absence a
             JOIN classe c ON c.id = a.classe_id
             JOIN jour_sans_cours j ON j.id = $1 AND j.annee_scolaire_id = a.annee_scolaire_id
            WHERE a.deleted_at IS NULL AND jour_sans_cours_couvre(j, c.cycle_id, a.date, a.demi_journee)"#,
        jour
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Absences couvertes par ce jour sans cours et par rien d'autre : le retirer les fait compter de
/// nouveau. Un empêchement pendant les vacances se retire sans que rien ne recommence à compter.
async fn absences_qui_reviendraient(cx: &mut PgConnection, jour: Uuid) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM absence a
             JOIN classe c ON c.id = a.classe_id
             JOIN annee_scolaire y ON y.id = a.annee_scolaire_id
             JOIN jour_sans_cours j ON j.id = $1 AND j.annee_scolaire_id = a.annee_scolaire_id
            WHERE a.deleted_at IS NULL AND jour_sans_cours_couvre(j, c.cycle_id, a.date, a.demi_journee)
              AND NOT extract(isodow FROM a.date)::smallint = ANY (y.jours_de_repos)
              AND NOT EXISTS (SELECT 1 FROM jour_sans_cours x
                               WHERE x.annee_scolaire_id = a.annee_scolaire_id AND x.id <> j.id
                                 AND jour_sans_cours_couvre(x, c.cycle_id, a.date, a.demi_journee))"#,
        jour
    )
    .fetch_one(&mut *cx)
    .await?)
}

fn hors_annee() -> Erreur {
    Erreur::validation(
        "JOUR_SANS_COURS_HORS_ANNEE",
        "Un jour sans cours se déclare dans les dates de l'année scolaire.",
    )
}

/// L'année, ouverte et réservée : deux postes qui déclarent la même fête passent l'un après
/// l'autre, et un appel en train de s'écrire est fini quand on compte ses absences.
async fn annee_reservee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<crate::annee::AnneeLue, Erreur> {
    sqlx::query_scalar!(
        "SELECT id FROM annee_scolaire WHERE id = $1 AND ecole_id = $2 FOR NO KEY UPDATE",
        annee,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    annee_ouverte(cx, ctx, annee).await
}

/// La même déclaration est-elle déjà là (double clic, deux postes) ? Les chevauchements, eux, sont
/// permis (référence § 14).
async fn deja_declare(
    cx: &mut PgConnection,
    annee: Uuid,
    sauf: Option<Uuid>,
    d: &DemandeJourSansCours,
    v: &JourVerifie,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM jour_sans_cours
             WHERE annee_scolaire_id = $1 AND deleted_at IS NULL AND id IS DISTINCT FROM $2
               AND date_debut = $3 AND date_fin = $4 AND demi_journee IS NOT DISTINCT FROM $5
               AND cycle_id IS NOT DISTINCT FROM $6
               AND outil_cle_recherche(libelle) = outil_cle_recherche($7)) AS "la!""#,
        annee,
        sauf,
        d.date_debut,
        d.date_fin,
        d.demi_journee.map(|x| x.as_str()),
        v.cycle,
        v.libelle
    )
    .fetch_one(&mut *cx)
    .await?)
}

fn deja(v: &JourVerifie) -> Erreur {
    Erreur::metier(
        "JOUR_DEJA_DECLARE",
        format!("« {} » est déjà déclaré à ces dates.", v.libelle),
    )
}

/// Écrit la déclaration ; rien si la même est déjà là.
async fn inserer_jour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    a: &crate::annee::AnneeLue,
    d: &DemandeJourSansCours,
) -> Result<Result<JourSansCoursDeclare, JourVerifie>, Erreur> {
    let v = verifier_jour(&mut *cx, ctx, d).await?;
    if d.date_debut < a.debut || d.date_fin > a.fin {
        return Err(hors_annee());
    }
    if deja_declare(&mut *cx, annee.0, None, d, &v).await? {
        return Ok(Err(v));
    }
    let id = JourSansCoursId::nouveau();
    let version = sqlx::query_scalar!(
        "INSERT INTO jour_sans_cours (id, ecole_id, annee_scolaire_id, date_debut, date_fin,
                                      demi_journee, cycle_id, motif, libelle, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING version",
        id.0,
        ctx.ecole_id.0,
        annee.0,
        d.date_debut,
        d.date_fin,
        d.demi_journee.map(|x| x.as_str()),
        v.cycle,
        d.motif.as_str(),
        v.libelle,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(Ok(JourSansCoursDeclare {
        id,
        version,
        absences_concernees: absences_couvertes(cx, id.0).await?,
    }))
}

/// Déclare un jour sans cours (`jour_sans_cours.gerer`). Les chevauchements sont permis.
pub async fn declarer_jour_sans_cours(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeJourSansCours,
) -> Result<JourSansCoursDeclare, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("jour_sans_cours.gerer")?;
        let a = annee_reservee(&mut tx, ctx, annee.0).await?;
        let j = inserer_jour(&mut tx, ctx, annee, &a, d)
            .await?
            .map_err(|v| deja(&v))?;
        tx.commit().await?;
        Ok(j)
    })
    .await
}

/// Déclare plusieurs jours sans cours d'un coup, tous ou aucun ; ceux qui sont déjà là sont
/// laissés. Rend ce qui a été ajouté.
pub async fn declarer_jours_sans_cours(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    demandes: &[DemandeJourSansCours],
) -> Result<Vec<JourSansCoursDeclare>, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("jour_sans_cours.gerer")?;
        let a = annee_reservee(&mut tx, ctx, annee.0).await?;
        let mut ajoutes = Vec::new();
        for d in demandes {
            if let Ok(j) = inserer_jour(&mut tx, ctx, annee, &a, d).await? {
                ajoutes.push(j);
            }
        }
        tx.commit().await?;
        Ok(ajoutes)
    })
    .await
}

/// L'année d'un jour sans cours : on la réserve avant lui, toujours dans cet ordre.
async fn annee_du_jour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: JourSansCoursId,
) -> Result<Uuid, Erreur> {
    sqlx::query_scalar!(
        "SELECT annee_scolaire_id FROM jour_sans_cours
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        id.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "jour sans cours",
    })
}

/// La ligne verrouillée, version contrôlée.
async fn jour_verrouille(
    cx: &mut PgConnection,
    id: JourSansCoursId,
    version: i64,
) -> Result<(), Erreur> {
    let lue = sqlx::query_scalar!(
        "SELECT version FROM jour_sans_cours WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "jour sans cours",
    })?;
    if lue != version {
        return Err(Erreur::modifiee_entre_temps());
    }
    Ok(())
}

/// Corrige un jour sans cours (dates, motif…).
pub async fn modifier_jour_sans_cours(
    pool: &PgPool,
    ctx: &Contexte,
    id: JourSansCoursId,
    version: i64,
    d: &DemandeJourSansCours,
) -> Result<JourSansCoursDeclare, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("jour_sans_cours.gerer")?;
        let annee = annee_du_jour(&mut tx, ctx, id).await?;
        let a = annee_reservee(&mut tx, ctx, annee).await?;
        jour_verrouille(&mut tx, id, version).await?;
        let v = verifier_jour(&mut tx, ctx, d).await?;
        if d.date_debut < a.debut || d.date_fin > a.fin {
            return Err(hors_annee());
        }
        if deja_declare(&mut tx, annee, Some(id.0), d, &v).await? {
            return Err(deja(&v));
        }
        let version = sqlx::query_scalar!(
            "UPDATE jour_sans_cours
                SET date_debut = $2, date_fin = $3, demi_journee = $4, cycle_id = $5, motif = $6,
                    libelle = $7, modifie_par = $8, appareil_id = $9
              WHERE id = $1 RETURNING version",
            id.0,
            d.date_debut,
            d.date_fin,
            d.demi_journee.map(|x| x.as_str()),
            v.cycle,
            d.motif.as_str(),
            v.libelle,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let absences_concernees = absences_couvertes(&mut tx, id.0).await?;
        tx.commit().await?;
        Ok(JourSansCoursDeclare {
            id,
            version,
            absences_concernees,
        })
    })
    .await
}

/// Retire un jour sans cours (trace gardée) ; renvoie le nombre d'absences qui comptent de
/// nouveau (D172).
pub async fn retirer_jour_sans_cours(
    pool: &PgPool,
    ctx: &Contexte,
    id: JourSansCoursId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("jour_sans_cours.gerer")?;
        let annee = annee_du_jour(&mut tx, ctx, id).await?;
        annee_reservee(&mut tx, ctx, annee).await?;
        jour_verrouille(&mut tx, id, version).await?;
        let concernees = absences_qui_reviendraient(&mut tx, id.0).await?;
        sqlx::query!(
            "UPDATE jour_sans_cours SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(concernees)
    })
    .await
}
