//! Changement de classe en cours d'année (D97, D21, D33 ; SERVICES.md « Sous-étape E3 »).
//!
//! Sans note, l'élève se déplace. Avec des notes, l'historique ne s'écrase pas : l'ancienne
//! inscription se ferme la veille, une nouvelle, reliée, s'ouvre dans la nouvelle classe ; les
//! notes restent sur l'ancienne et comptent dans la nouvelle classe par la chaîne (D33).
//!
//! Verrous : les deux classes dans l'ordre des identifiants, puis l'inscription (une saisie de
//! note la prend en partage, elle attend donc), puis l'année et les périodes en partage.

use domaine::enums::StatutInscription;
use domaine::id::{ClasseId, InscriptionId};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::eleves::reconduire_tutelles;
use super::{classe_actuelle, recalculer_suffixes, verrouiller_classe};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::transaction::rejouer;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ChangementDeClasse {
    /// L'inscription en cours après le changement : la même, ou la nouvelle.
    pub inscription: InscriptionId,
    /// Une nouvelle inscription a été ouverte (l'élève avait des notes).
    pub nouvelle_inscription: bool,
    pub tutelles_reconduites: u64,
}

/// Change l'élève de classe le jour `date`, dans son niveau et sa série.
pub async fn changer_de_classe(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    classe: ClasseId,
    date: Date,
) -> Result<ChangementDeClasse, Erreur> {
    rejouer(async || {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("repartition.gerer")?;
        let actuelle = classe_actuelle(&mut tx, ctx, inscription).await?;
        let mut classes: Vec<Uuid> = actuelle.into_iter().chain([classe.0]).collect();
        classes.sort();
        classes.dedup();
        let trouvees = sqlx::query_scalar!(
            "SELECT id FROM classe WHERE id = ANY($1) AND ecole_id = $2 AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            &classes,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        if !trouvees.contains(&classe.0) {
            return Err(Erreur::Introuvable { entite: "classe" });
        }
        let i = sqlx::query!(
            "SELECT annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id, serie_id, classe_id,
                    statut, date_entree, redoublant
               FROM inscription WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            inscription.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
        // Déplacé entre la lecture et le verrou : sa classe actuelle est verrouillée à son tour
        // (hors de l'ordre habituel ; un interblocage est rejoué).
        if let Some(c) = i.classe_id
            && !classes.contains(&c)
        {
            verrouiller_classe(&mut tx, c).await?;
            classes.push(c);
        }
        let annee = annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        if i.statut != StatutInscription::Inscrit.as_str() {
            return Err(Erreur::metier(
                "ELEVE_PARTI",
                "Cet élève a quitté l'école : il ne change plus de classe.",
            ));
        }
        let Some(ancienne) = i.classe_id else {
            return Err(Erreur::metier(
                "NON_REPARTI",
                "Cet élève n'est dans aucune classe : le placer plutôt.",
            ));
        };
        let cible = sqlx::query!(
            "SELECT annee_scolaire_id, niveau_id, serie_id FROM classe
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        if cible.annee_scolaire_id != i.annee_scolaire_id {
            return Err(Erreur::metier("CLASSE_AUTRE_ANNEE", "Cette classe est celle d'une autre année."));
        }
        if cible.niveau_id != i.niveau_id {
            return Err(Erreur::metier(
                "CLASSE_AUTRE_NIVEAU",
                "Cette classe est d'un autre niveau que l'élève.",
            ));
        }
        if cible.serie_id != i.serie_id {
            return Err(Erreur::metier(
                "CLASSE_AUTRE_SERIE",
                "Cette classe est celle d'une autre série que l'élève.",
            ));
        }
        if ancienne == classe.0 {
            return Err(Erreur::metier("DEJA_DANS_LA_CLASSE", "Cet élève est déjà dans cette classe."));
        }
        if date < annee.debut || date > annee.fin {
            return Err(Erreur::validation(
                "DATE_INVALIDE",
                "La date du changement doit tomber dans l'année scolaire.",
            ));
        }
        // Lu après le verrou de l'inscription : une note en cours de saisie est visible.
        let notee = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM note WHERE inscription_id = $1 AND deleted_at IS NULL) AS "oui!""#,
            inscription.0
        )
        .fetch_one(&mut *tx)
        .await?;

        let (active, tutelles) = if !notee {
            sqlx::query!(
                "UPDATE inscription SET classe_id = $2, suffixe_homonyme = NULL, reparti_le = clock_timestamp(),
                                        modifie_par = $3, appareil_id = $4
                  WHERE id = $1",
                inscription.0,
                classe.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            (inscription, 0)
        } else {
            if date <= i.date_entree {
                return Err(Erreur::validation(
                    "DATE_INVALIDE",
                    "Le changement d'un élève noté se fait après son entrée dans la classe.",
                ));
            }
            let apres = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM note n JOIN evaluation e ON e.id = n.evaluation_id
                                   WHERE n.inscription_id = $1 AND n.deleted_at IS NULL
                                     AND e.date >= $2) AS "oui!""#,
                inscription.0,
                date
            )
            .fetch_one(&mut *tx)
            .await?;
            if apres {
                return Err(Erreur::metier(
                    "NOTES_APRES_CHANGEMENT",
                    "L'élève a des notes dans son ancienne classe à cette date ou après : choisir une date plus tardive.",
                ));
            }
            // [HYPOTHÈSE] D-023 : une période déjà clôturée qui finit ce jour-là ou après a ses
            // bulletins dans l'ancienne classe. En partage : une clôture attend le changement.
            let fermee = sqlx::query_scalar!(
                r#"SELECT count(*) FILTER (WHERE cloturee AND date_fin >= $2) AS "n!" FROM
                     (SELECT cp.cloturee, cp.date_fin FROM calendrier_periode cp
                        JOIN calendrier k ON k.id = cp.calendrier_id
                       WHERE k.annee_scolaire_id = $1 AND k.cycle_id = $3 AND cp.deleted_at IS NULL
                       ORDER BY cp.id FOR SHARE OF cp) p"#,
                i.annee_scolaire_id,
                date,
                i.cycle_id
            )
            .fetch_one(&mut *tx)
            .await?;
            if fermee > 0 {
                return Err(Erreur::metier(
                    "PERIODE_CLOTUREE",
                    "Une période clôturée couvre cette date : ses bulletins sont faits dans l'ancienne classe.",
                ));
            }
            sqlx::query!(
                "UPDATE inscription SET statut = 'transfere', date_sortie = $2::date - 1,
                                        modifie_par = $3, appareil_id = $4
                  WHERE id = $1",
                inscription.0,
                date,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            let nouvelle = InscriptionId::nouveau();
            sqlx::query!(
                "INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id,
                                          niveau_id, serie_id, classe_id, reparti_le, date_entree,
                                          redoublant, inscription_origine_id, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, clock_timestamp(), $10, $11, $12, $13, $14)",
                nouvelle.0,
                ctx.ecole_id.0,
                i.annee_scolaire_id,
                i.annee_id,
                i.eleve_id,
                i.cycle_id,
                i.niveau_id,
                i.serie_id,
                classe.0,
                date,
                i.redoublant,
                inscription.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            let n = reconduire_tutelles(&mut tx, ctx, inscription.0, nouvelle, i.annee_scolaire_id.into()).await?;
            (nouvelle, n)
        };
        for c in &classes {
            recalculer_suffixes(&mut tx, ctx, *c).await?;
        }
        tx.commit().await?;
        Ok(ChangementDeClasse {
            inscription: active,
            nouvelle_inscription: active != inscription,
            tutelles_reconduites: tutelles,
        })
    })
    .await
}
