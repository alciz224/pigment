//! Dispenses (D54 ; référence `data/assiduite.py` `dispenser`, `dispense_couvrant`).
//!
//! Une dispense par élève, matière et dates ; elle seule permet la note « dispensé ». Elle
//! suit la chaîne d'inscriptions de l'année : un changement de classe ne la fait pas perdre
//! **[ADAPTATION]** (la référence demandait de la reconduire).

use domaine::assiduite::verifier_dispense;
use domaine::enums::{Justificatif, StatutNote};
use domaine::id::{DispenseId, EvaluationId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::evaluation::notes::{LigneNote, saisir_notes};
use crate::rejouer;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeDispense {
    pub inscription: InscriptionId,
    /// Code de la matière (ex. EPS).
    pub matiere: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub motif: String,
    pub justificatif: Justificatif,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DispenseVue {
    pub id: DispenseId,
    pub version: i64,
    pub matiere: String,
    pub libelle_matiere: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub motif: String,
    pub justificatif: Justificatif,
}

/// Accorde une dispense (`dispense.gerer`). La base vérifie les dates d'inscription
/// (`DISPENSE_HORS_INSCRIPTION`) et le programme de la classe (`MATIERE_HORS_PROGRAMME`).
pub async fn accorder_dispense(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDispense,
) -> Result<DispenseId, Erreur> {
    verifier_dispense(d.date_debut, d.date_fin, &d.motif)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("dispense.gerer")?;
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM inscription
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.inscription.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let matiere = sqlx::query_scalar!(
            "SELECT id FROM matiere WHERE code = upper($1) AND deleted_at IS NULL",
            d.matiere.trim()
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("MATIERE_INCONNUE", "Matière", &d.matiere))?;
        pas_deja_dispense(
            &mut tx,
            d.inscription.0,
            matiere,
            d.date_debut,
            d.date_fin,
            None,
        )
        .await?;
        let depuis = inscription_du_debut(&mut tx, d.inscription.0, d.date_debut).await?;
        let id = DispenseId::nouveau();
        sqlx::query!(
            "INSERT INTO dispense (id, ecole_id, annee_scolaire_id, inscription_id, matiere_id,
                                   date_debut, date_fin, motif, justificatif, accordee_par,
                                   modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11)",
            id.0,
            ctx.ecole_id.0,
            annee,
            depuis,
            matiere,
            d.date_debut,
            d.date_fin,
            d.motif.trim(),
            d.justificatif.as_str(),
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

/// Une seule dispense à la fois par élève et matière : la demande répétée, ou qui en chevauche
/// une autre, nomme celle qui existe (à prolonger plutôt qu'à doubler) **[AMÉLIORATION]**.
/// L'élève est verrouillé ici, pas l'inscription : après un changement de classe, il en a deux.
async fn pas_deja_dispense(
    cx: &mut PgConnection,
    inscription: Uuid,
    matiere: Uuid,
    debut: Date,
    fin: Date,
    sauf: Option<Uuid>,
) -> Result<(), Erreur> {
    sqlx::query!(
        "SELECT l.id FROM eleve l JOIN inscription i ON i.eleve_id = l.id
          WHERE i.id = $1 FOR NO KEY UPDATE OF l",
        inscription
    )
    .fetch_one(&mut *cx)
    .await?;
    let autre = sqlx::query!(
        "SELECT d.date_debut, d.date_fin, m.libelle
           FROM inscription i
           JOIN inscription x ON x.eleve_id = i.eleve_id AND x.ecole_id = i.ecole_id
                AND x.annee_scolaire_id = i.annee_scolaire_id
           JOIN dispense d ON d.inscription_id = x.id AND d.deleted_at IS NULL
           JOIN matiere m ON m.id = d.matiere_id
          WHERE i.id = $1 AND d.matiere_id = $2 AND d.date_debut <= $4 AND d.date_fin >= $3
            AND ($5::uuid IS NULL OR d.id <> $5)
          ORDER BY d.date_debut LIMIT 1",
        inscription,
        matiere,
        debut,
        fin,
        sauf
    )
    .fetch_optional(&mut *cx)
    .await?;
    match autre {
        None => Ok(()),
        Some(a) => Err(Erreur::metier(
            "DISPENSE_DEJA_ACCORDEE",
            format!(
                "L'élève est déjà dispensé de cette matière ({}) du {} au {} : modifier cette dispense.",
                a.libelle,
                date_fr(a.date_debut),
                date_fr(a.date_fin)
            ),
        )),
    }
}

/// L'inscription de l'élève où la dispense commence : après un changement de classe, elle couvre
/// ainsi les notes de l'ancienne classe comme celles de la nouvelle (la couverture remonte la
/// chaîne d'inscriptions, D-028).
async fn inscription_du_debut(
    cx: &mut PgConnection,
    inscription: Uuid,
    debut: Date,
) -> Result<Uuid, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT x.id FROM inscription i
           JOIN inscription x ON x.eleve_id = i.eleve_id AND x.ecole_id = i.ecole_id
                AND x.annee_scolaire_id = i.annee_scolaire_id AND x.deleted_at IS NULL
          WHERE i.id = $1 AND (x.id IN (SELECT inscriptions_de_la_chaine(i.id))
                               OR i.id IN (SELECT inscriptions_de_la_chaine(x.id)))
          ORDER BY x.date_entree <= $2 DESC,
                   CASE WHEN x.date_entree <= $2 THEN x.date_entree END DESC, x.date_entree, x.id
          LIMIT 1",
        inscription,
        debut
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Ce qui peut changer : l'élève et la matière restent ; se tromper là, c'est retirer.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ModificationDispense {
    pub date_debut: Date,
    pub date_fin: Date,
    pub motif: String,
    pub justificatif: Justificatif,
}

/// Prolonge, écourte ou précise une dispense (`dispense.gerer`, « créer et modifier »). Refusée
/// si une note « dispensé » n'était plus couverte (base : `DISPENSE_UTILISEE`).
pub async fn modifier_dispense(
    pool: &PgPool,
    ctx: &Contexte,
    id: DispenseId,
    version: i64,
    d: &ModificationDispense,
) -> Result<(), Erreur> {
    verifier_dispense(d.date_debut, d.date_fin, &d.motif)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("dispense.gerer")?;
        let avant = sqlx::query!(
            "SELECT d.annee_scolaire_id, d.inscription_id, d.matiere_id
               FROM dispense d
              WHERE d.id = $1 AND d.ecole_id = $2 AND d.deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "dispense" })?;
        annee_ouverte(&mut tx, ctx, avant.annee_scolaire_id).await?;
        pas_deja_dispense(
            &mut tx,
            avant.inscription_id,
            avant.matiere_id,
            d.date_debut,
            d.date_fin,
            Some(id.0),
        )
        .await?;
        let depuis = inscription_du_debut(&mut tx, avant.inscription_id, d.date_debut).await?;
        let fait = sqlx::query!(
            "UPDATE dispense SET inscription_id = $9, date_debut = $3, date_fin = $4, motif = $5, justificatif = $6,
                    modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND version = $2 AND deleted_at IS NULL",
            id.0,
            version,
            d.date_debut,
            d.date_fin,
            d.motif.trim(),
            d.justificatif.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
            depuis
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if fait == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Une note que la dispense couvre et qui compte encore : pas saisie, ou « absent » (zéro).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NoteADispenser {
    pub dispense: DispenseId,
    pub evaluation: EvaluationId,
    pub inscription: InscriptionId,
    pub libelle: String,
    pub date: Date,
    /// Vide : pas encore saisie.
    pub version: Option<i64>,
}

/// Les notes à **proposer** en « dispensé » (référence § Dispense) : jamais une note chiffrée, ni
/// celles d'une période clôturée ou d'un examen blanc publié, que la saisie refuserait.
pub(crate) async fn notes_a_dispenser(
    cx: &mut PgConnection,
    dispenses: &[Uuid],
) -> Result<Vec<NoteADispenser>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT d.id AS dispense, e.id AS evaluation, i.id AS inscription, e.libelle, e.date,
                  n.version AS "version?"
             FROM dispense d
             JOIN inscription o ON o.id = d.inscription_id
             JOIN inscription i ON i.eleve_id = o.eleve_id AND i.ecole_id = o.ecole_id
                  AND i.annee_scolaire_id = o.annee_scolaire_id AND i.deleted_at IS NULL
                  AND d.inscription_id IN (SELECT inscriptions_de_la_chaine(i.id))
             JOIN evaluation e ON e.classe_id = i.classe_id AND e.deleted_at IS NULL
                  AND e.date BETWEEN d.date_debut AND d.date_fin
                  AND e.date >= i.date_entree AND (i.date_sortie IS NULL OR e.date <= i.date_sortie)
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id AND p.matiere_id = d.matiere_id
             JOIN calendrier_periode c ON c.id = e.calendrier_periode_id
             LEFT JOIN epreuve_examen_blanc b ON b.id = e.epreuve_examen_blanc_id
             LEFT JOIN session_examen_blanc s ON s.id = b.session_id
             LEFT JOIN note n ON n.evaluation_id = e.id AND n.inscription_id = i.id
                  AND n.deleted_at IS NULL
            WHERE d.id = ANY($1) AND d.deleted_at IS NULL
              AND (n.id IS NULL OR n.statut IN ('absent', 'non_saisie'))
              AND (NOT c.cloturee AND s.statut IS DISTINCT FROM 'publiee'
                   OR EXISTS (SELECT 1 FROM reouverture_periode r
                               WHERE r.calendrier_periode_id = c.id AND r.classe_id = e.classe_id
                                 AND r.fermee_le IS NULL AND r.deleted_at IS NULL))
            ORDER BY e.date, e.libelle, e.id"#,
        dispenses
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| NoteADispenser {
        dispense: DispenseId(r.dispense),
        evaluation: EvaluationId(r.evaluation),
        inscription: InscriptionId(r.inscription),
        libelle: r.libelle,
        date: r.date,
        version: r.version,
    })
    .collect())
}

/// Passe ces notes en « dispensé », sur confirmation (jamais d'office). Chaque évaluation suit
/// les règles de la saisie (`saisir_notes` : droits, période, note changée entre-temps). Rend le
/// nombre de notes passées et la raison du premier refus.
pub async fn noter_dispense(
    pool: &PgPool,
    ctx: &Contexte,
    dispense: DispenseId,
) -> Result<(usize, Option<String>), Erreur> {
    let notes = {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx).await?.exiger("dispense.gerer")?;
        sqlx::query_scalar!(
            "SELECT id FROM dispense WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            dispense.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "dispense" })?;
        notes_a_dispenser(&mut cx, &[dispense.0]).await?
    };
    let (mut faites, mut raison) = (0, None);
    for n in notes {
        let ligne = LigneNote {
            inscription: n.inscription,
            statut: StatutNote::Dispense,
            valeur: None,
            version: n.version,
        };
        match saisir_notes(pool, ctx, n.evaluation, &[ligne]).await {
            Ok(b) => {
                faites += b.enregistrees.len();
                if let Some(x) = b.refus.into_iter().next() {
                    raison.get_or_insert(x.message.to_string());
                }
            }
            // Rien n'est encore passé : le refus se dit tel quel.
            Err(x) if faites == 0 => return Err(x),
            Err(x) => {
                raison.get_or_insert(x.message_utilisateur());
            }
        }
    }
    Ok((faites, raison))
}

/// Retire une dispense accordée par erreur (`dispense.gerer`) ; refusé tant que des notes
/// « dispensé » s'appuient sur elle (base : `DISPENSE_UTILISEE`).
pub async fn retirer_dispense(
    pool: &PgPool,
    ctx: &Contexte,
    id: DispenseId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("dispense.gerer")?;
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM dispense
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "dispense" })?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let fait = sqlx::query!(
            "UPDATE dispense SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND version = $2",
            id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if fait == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Les dispenses d'un élève (toute sa chaîne d'inscriptions de l'année). Lisible avec
/// `dispense.gerer`, et par qui saisit des notes (pour noter « dispensé »).
pub async fn dispenses_de(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Vec<DispenseVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("dispense.gerer").is_err() && d.exiger("evaluation.gerer_toutes").is_err() {
        d.exiger("evaluation.gerer_siennes")?;
    }
    let mut vues = Vec::new();
    for r in sqlx::query!(
        "SELECT d.id, d.version, m.code, m.libelle, d.date_debut, d.date_fin, d.motif,
                d.justificatif
           FROM dispense d JOIN matiere m ON m.id = d.matiere_id
          WHERE d.ecole_id = $2 AND d.deleted_at IS NULL
            AND d.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
          ORDER BY d.date_debut, m.code, d.id",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        vues.push(DispenseVue {
            id: DispenseId(r.id),
            version: r.version,
            matiere: r.code,
            libelle_matiere: r.libelle,
            date_debut: r.date_debut,
            date_fin: r.date_fin,
            motif: r.motif,
            justificatif: r.justificatif.parse()?,
        });
    }
    Ok(vues)
}
