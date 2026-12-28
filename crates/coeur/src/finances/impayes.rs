//! Finances, sous-étape F4 : politiques d'impayés, dérogations, liste des impayés,
//! délivrance du bulletin, blocage de la réinscription (D68, D143).
//!
//! **Rien n'est écrit quand une conséquence s'évalue** : elle se calcule au moment de
//! l'action. Un blocage stocké survivrait au paiement qui l'a levé. Sans politique, rien
//! n'est bloqué (D-032 point 1).

use domaine::enums::{Consequence, StatutDerogation};
use domaine::finances::{
    Politique, consequences_applicables, message_de_blocage, retards, verifier_derogation,
    verifier_politique,
};
use domaine::id::{AnneeScolaireId, DerogationId, EcoleId, EleveId, InscriptionId, PolitiqueId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::compte::{Compte, compte_de};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

fn aujourd_hui() -> Date {
    OffsetDateTime::now_utc().date()
}

// --- Politiques ---------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DemandePolitique {
    pub annee: AnneeScolaireId,
    pub consequence: Consequence,
    /// Code du type de frais ; vide : tous les types.
    pub type_frais: Option<String>,
    pub jours_apres_echeance: i32,
    /// Vide : dès le premier franc.
    pub montant_minimum: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PolitiquePosee {
    pub id: PolitiqueId,
    pub version: i64,
}

/// Pose une politique, ou corrige et réactive celle de même conséquence et même type
/// (référence : reposer corrige, sans refus).
pub async fn poser_politique(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandePolitique,
) -> Result<PolitiquePosee, Erreur> {
    verifier_politique(d.jours_apres_echeance, d.montant_minimum)?;
    let code = d.type_frais.as_deref().map(|c| c.trim().to_uppercase());
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let type_frais = match &code {
            None => None,
            Some(c) => Some(
                sqlx::query_scalar!(
                    "SELECT id FROM type_frais WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
                    ctx.ecole_id.0,
                    c
                )
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| inconnu("TYPE_FRAIS_INCONNU", "Type de frais", c))?,
            ),
        };
        let r = sqlx::query!(
            "INSERT INTO politique_impaye (id, ecole_id, annee_scolaire_id, type_frais_id, consequence,
                                           jours_apres_echeance, montant_minimum, modifie_par,
                                           appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (ecole_id, annee_scolaire_id, consequence, type_frais_id)
                WHERE deleted_at IS NULL
             DO UPDATE SET jours_apres_echeance = EXCLUDED.jours_apres_echeance,
                           montant_minimum = EXCLUDED.montant_minimum, actif = true,
                           modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
             RETURNING id, version",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            d.annee.0,
            type_frais,
            d.consequence.as_str(),
            d.jours_apres_echeance,
            d.montant_minimum,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(PolitiquePosee {
            id: PolitiqueId(r.id),
            version: r.version,
        })
    })
    .await
}

/// La rend inactive : l'école cesse de bloquer sans perdre la trace de ce qu'elle appliquait.
pub async fn retirer_politique(
    pool: &PgPool,
    ctx: &Contexte,
    politique: PolitiqueId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        let p = sqlx::query!(
            "SELECT annee_scolaire_id, version FROM politique_impaye
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            politique.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "politique d'impayé",
        })?;
        if p.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        annee_ouverte(&mut tx, ctx, p.annee_scolaire_id).await?;
        sqlx::query!(
            "UPDATE politique_impaye SET actif = false, modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            politique.0,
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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PolitiqueVue {
    pub id: PolitiqueId,
    pub version: i64,
    pub consequence: Consequence,
    pub type_frais: Option<String>,
    pub jours_apres_echeance: i32,
    pub montant_minimum: Option<i64>,
    pub actif: bool,
}

/// Les politiques de l'année, actives ou non.
pub async fn politiques(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<PolitiqueVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("finance.parametrer").is_err() {
        d.exiger("impaye.consulter")?;
    }
    let mut v = Vec::new();
    for r in sqlx::query!(
        r#"SELECT p.id, p.version, p.consequence, t.code AS "type_frais?",
                  p.jours_apres_echeance, p.montant_minimum, p.actif
             FROM politique_impaye p LEFT JOIN type_frais t ON t.id = p.type_frais_id
            WHERE p.ecole_id = $1 AND p.annee_scolaire_id = $2 AND p.deleted_at IS NULL
            ORDER BY p.consequence, t.code NULLS FIRST"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.push(PolitiqueVue {
            id: PolitiqueId(r.id),
            version: r.version,
            consequence: r.consequence.parse()?,
            type_frais: r.type_frais,
            jours_apres_echeance: r.jours_apres_echeance,
            montant_minimum: r.montant_minimum,
            actif: r.actif,
        });
    }
    Ok(v)
}

/// Reprend les politiques actives de l'année précédente. Appelé par `ouvrir_annee`, dans
/// sa transaction (référence : « reconduite d'une année à l'autre »).
pub(crate) async fn reconduire_politiques(
    cx: &mut PgConnection,
    ctx: &Contexte,
    precedente: Uuid,
    annee: Uuid,
) -> Result<u64, Erreur> {
    let anciennes = sqlx::query!(
        "SELECT type_frais_id, consequence, jours_apres_echeance, montant_minimum
           FROM politique_impaye
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND actif AND deleted_at IS NULL
          ORDER BY id",
        ctx.ecole_id.0,
        precedente
    )
    .fetch_all(&mut *cx)
    .await?;
    for p in &anciennes {
        sqlx::query!(
            "INSERT INTO politique_impaye (id, ecole_id, annee_scolaire_id, type_frais_id, consequence,
                                           jours_apres_echeance, montant_minimum, modifie_par,
                                           appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee,
            p.type_frais_id,
            p.consequence,
            p.jours_apres_echeance,
            p.montant_minimum,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *cx)
        .await?;
    }
    Ok(anciennes.len() as u64)
}

// --- Dérogations --------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DemandeDerogation {
    pub inscription: InscriptionId,
    pub consequence: Consequence,
    pub motif: String,
    /// Vide : sans fin.
    pub date_fin: Option<Date>,
}

/// Accorde une dérogation à une conséquence ; elle remplace l'active de même conséquence
/// pour l'élève et l'année. Permise sur une année close : c'est là qu'une dette bloque la
/// réinscription (D143) **[ADAPTATION]**.
pub async fn accorder_derogation(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDerogation,
) -> Result<DerogationId, Erreur> {
    let motif = d.motif.trim().to_owned();
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("impaye.deroger")?;
        let i = sqlx::query!(
            r#"SELECT i.annee_scolaire_id, i.eleve_id, a.date_fin,
                      (a.statut = 'cloturee') AS "close!"
                 FROM inscription i JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
                WHERE i.id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL"#,
            d.inscription.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Erreur::validation("INSCRIPTION_INCONNUE", "Cette inscription n'existe pas.")
        })?;
        let jour = aujourd_hui();
        let fin_annee = (!i.close && i.date_fin >= jour).then_some(i.date_fin);
        verifier_derogation(&motif, d.date_fin, jour, fin_annee)?;
        // Une seule active par élève, année et conséquence : l'ancienne passe retirée, sous
        // verrou (deux accords simultanés se suivent).
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))",
            format!("derogation:{}:{}:{}", i.annee_scolaire_id, i.eleve_id, d.consequence.as_str())
        )
        .execute(&mut *tx)
        .await?;
                sqlx::query!(
            "UPDATE derogation_impaye SET statut = 'retiree', retiree_par = $5, retiree_le = now(),
                                         modifie_par = $5, appareil_id = $6
              WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND eleve_id = $3 AND consequence = $4
                AND statut = 'active' AND deleted_at IS NULL",
            ctx.ecole_id.0,
            i.annee_scolaire_id,
            i.eleve_id,
            d.consequence.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let id = DerogationId::nouveau();
        sqlx::query!(
            "INSERT INTO derogation_impaye (id, ecole_id, annee_scolaire_id, inscription_id, eleve_id,
                                            consequence, motif, date_fin, accordee_par,
                                            modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10)",
            id.0,
            ctx.ecole_id.0,
            i.annee_scolaire_id,
            d.inscription.0,
            i.eleve_id,
            d.consequence.as_str(),
            motif,
            d.date_fin,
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

/// Retire une dérogation : la conséquence s'applique de nouveau ; la dérogation reste
/// lisible, avec qui l'a retirée.
pub async fn retirer_derogation(
    pool: &PgPool,
    ctx: &Contexte,
    derogation: DerogationId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("impaye.deroger")?;
        let r = sqlx::query!(
            "SELECT statut, version FROM derogation_impaye
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            derogation.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "dérogation",
        })?;
        if r.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        if r.statut != StatutDerogation::Active.as_str() {
            return Err(Erreur::metier(
                "DEROGATION_RETIREE",
                "Cette dérogation est déjà retirée.",
            ));
        }
        sqlx::query!(
            "UPDATE derogation_impaye SET statut = 'retiree', retiree_par = $2, retiree_le = now(),
                                         modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            derogation.0,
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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DerogationVue {
    pub id: DerogationId,
    pub version: i64,
    pub consequence: Consequence,
    pub motif: String,
    pub date_fin: Option<Date>,
    pub accordee_par: String,
    pub statut: StatutDerogation,
}

/// Les dérogations de l'élève pour l'année de cette inscription, retirées comprises.
pub async fn derogations(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Vec<DerogationVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("impaye.consulter")?;
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT d.id, d.version, d.consequence, d.motif, d.date_fin, d.statut,
                u.prenom || ' ' || u.nom AS \"accordee_par!\"
           FROM derogation_impaye d
           JOIN inscription i ON i.id = $1 AND i.ecole_id = d.ecole_id
                             AND i.annee_scolaire_id = d.annee_scolaire_id AND i.eleve_id = d.eleve_id
           JOIN utilisateur u ON u.id = d.accordee_par
          WHERE d.ecole_id = $2 AND d.deleted_at IS NULL
          ORDER BY d.created_at",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.push(DerogationVue {
            id: DerogationId(r.id),
            version: r.version,
            consequence: r.consequence.parse()?,
            motif: r.motif,
            date_fin: r.date_fin,
            accordee_par: r.accordee_par,
            statut: r.statut.parse()?,
        });
    }
    Ok(v)
}

// --- Évaluer les conséquences -------------------------------------------------------------------

/// Le compte d'un élève pour une année, et les conséquences qui s'y appliquent à `le`.
pub struct Situation {
    pub compte: Compte,
    pub consequences: Vec<Consequence>,
}

pub async fn situation(
    cx: &mut PgConnection,
    ecole: EcoleId,
    inscription: Uuid,
    eleve: Uuid,
    annee: Uuid,
    le: Date,
) -> Result<Situation, Erreur> {
    let fin = sqlx::query_scalar!("SELECT date_fin FROM annee_scolaire WHERE id = $1", annee)
        .fetch_one(&mut *cx)
        .await?;
    let compte = compte_de(
        &mut *cx,
        ecole,
        InscriptionId(inscription),
        eleve,
        annee,
        fin,
        le,
    )
    .await?;
    let politiques: Vec<Politique<String>> = sqlx::query!(
        r#"SELECT p.consequence, t.code AS "type_frais?", p.jours_apres_echeance, p.montant_minimum
             FROM politique_impaye p LEFT JOIN type_frais t ON t.id = p.type_frais_id
            WHERE p.ecole_id = $1 AND p.annee_scolaire_id = $2 AND p.actif
              AND p.deleted_at IS NULL
            ORDER BY p.consequence, t.code NULLS FIRST"#,
        ecole.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok::<_, Erreur>(Politique {
            consequence: r.consequence.parse()?,
            type_frais: r.type_frais,
            jours_apres_echeance: r.jours_apres_echeance,
            montant_minimum: r.montant_minimum,
        })
    })
    .collect::<Result<_, _>>()?;
    if politiques.is_empty() {
        return Ok(Situation {
            compte,
            consequences: Vec::new(),
        });
    }
    let derogations: Vec<Consequence> = sqlx::query_scalar!(
        "SELECT consequence FROM derogation_impaye
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND eleve_id = $3
            AND statut = 'active' AND deleted_at IS NULL
            AND (date_fin IS NULL OR date_fin >= $4)",
        ecole.0,
        annee,
        eleve,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    .iter()
    .map(|c| c.parse())
    .collect::<Result<_, _>>()?;
    let actifs: Vec<(String, &[domaine::finances::EcheanceRemplie])> = compte
        .frais
        .iter()
        .filter(|l| l.statut == domaine::enums::StatutFrais::Actif)
        .map(|l| (l.type_frais.clone(), l.echeances.as_slice()))
        .collect();
    let en_retard = retards(&actifs, le);
    let consequences = consequences_applicables(&politiques, &en_retard, le, &derogations);
    Ok(Situation {
        compte,
        consequences,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Impaye {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom: String,
    pub prenom: String,
    pub matricule: Option<String>,
    pub classe: Option<String>,
    pub impaye: i64,
    pub restant: i64,
    pub consequences: Vec<Consequence>,
}

/// D-054 : seuls les élèves qui ont un retard passent au calcul complet (3 000 élèves :
/// 3,4 s sinon). Le versé remplit les échéances les plus anciennes d'abord (`remplir`) :
/// l'impayé d'un frais est donc ce que valent ses échéances passées moins le versé ; sans
/// échéancier, le frais entier à la fin de l'année. Les réductions ne font que baisser ce
/// montant : le filtre garde tous les élèves en retard, et peut-être quelques autres.
async fn eleves_en_retard(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    parmi: Option<&[Uuid]>,
    le: Date,
) -> Result<std::collections::BTreeSet<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT DISTINCT f.eleve_id
             FROM frais_du f
             JOIN annee_scolaire y ON y.id = f.annee_scolaire_id
            WHERE f.ecole_id = $1 AND f.annee_scolaire_id = $2 AND f.statut = 'actif'
              AND ($4::uuid[] IS NULL OR f.eleve_id = ANY($4))
              AND f.deleted_at IS NULL
              AND CASE WHEN EXISTS (SELECT 1 FROM echeance_eleve x
                                     WHERE x.frais_du_id = f.id AND x.deleted_at IS NULL)
                       THEN (SELECT coalesce(sum(x.montant), 0) FROM echeance_eleve x
                              WHERE x.frais_du_id = f.id AND x.deleted_at IS NULL
                                AND x.date_limite < $3)
                       WHEN y.date_fin < $3 THEN f.montant_initial
                       ELSE 0 END
                  > (SELECT coalesce(sum(l.montant), 0) FROM paiement_ligne l
                       JOIN paiement p ON p.id = l.paiement_id
                      WHERE l.frais_du_id = f.id AND p.statut = 'valide' AND l.deleted_at IS NULL)"#,
        ecole.0,
        annee,
        le,
        parmi
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect())
}

/// D68 : parmi ces élèves (inscription, élève), ceux dont la remise du bulletin est bloquée à
/// `le`, dérogations comprises, avec leur impayé.
pub(crate) async fn bulletins_retenus(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    eleves: &[(Uuid, Uuid)],
    le: Date,
) -> Result<std::collections::BTreeMap<Uuid, i64>, Erreur> {
    let mut retenus = std::collections::BTreeMap::new();
    let suivi = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM politique_impaye
                           WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND actif
                             AND consequence = 'bloquer_delivrance_bulletin'
                             AND deleted_at IS NULL) AS "oui!""#,
        ecole.0,
        annee
    )
    .fetch_one(&mut *cx)
    .await?;
    if !suivi {
        return Ok(retenus);
    }
    let ids: Vec<Uuid> = eleves.iter().map(|e| e.1).collect();
    let en_retard = eleves_en_retard(cx, ecole, annee, Some(&ids), le).await?;
    for (inscription, eleve) in eleves {
        if !en_retard.contains(eleve) {
            continue;
        }
        let s = situation(cx, ecole, *inscription, *eleve, annee, le).await?;
        if s.consequences
            .contains(&Consequence::BloquerDelivranceBulletin)
        {
            retenus.insert(*inscription, s.compte.impaye);
        }
    }
    Ok(retenus)
}

/// Les élèves inscrits de l'année sur qui une conséquence se déclenche à `le`, le plus gros
/// impayé d'abord. Sans politique : aucun (l'école décide de ce qu'elle poursuit).
pub async fn impayes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    le: Date,
) -> Result<Vec<Impaye>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("impaye.consulter")?;
    let eleves = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, e.nom, e.prenom, m.matricule AS "matricule?",
                  c.nom AS "classe?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY e.nom, e.prenom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let en_retard = eleves_en_retard(&mut cx, ctx.ecole_id, annee.0, None, le).await?;
    let mut v = Vec::new();
    for e in eleves {
        if !en_retard.contains(&e.eleve_id) {
            continue;
        }
        let s = situation(&mut cx, ctx.ecole_id, e.id, e.eleve_id, annee.0, le).await?;
        if s.compte.impaye <= 0 || s.consequences.is_empty() {
            continue;
        }
        v.push(Impaye {
            inscription: InscriptionId(e.id),
            eleve: EleveId(e.eleve_id),
            nom: e.nom,
            prenom: e.prenom,
            matricule: e.matricule,
            classe: e.classe,
            impaye: s.compte.impaye,
            restant: s.compte.restant,
            consequences: s.consequences,
        });
    }
    v.sort_by_key(|l| std::cmp::Reverse(l.impaye));
    Ok(v)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Delivrance {
    pub autorisee: bool,
    pub impaye: i64,
    pub message: Option<String>,
}

/// La remise du bulletin est-elle permise à `le` ? Le bulletin reste calculé, figé et
/// imprimable pour les archives de l'école : seule sa **remise** est conditionnée (D68).
pub async fn delivrance_autorisee(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    le: Date,
) -> Result<Delivrance, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if [
        "impaye.consulter",
        "bulletin.apprecier_toutes",
        "periode.cloturer",
    ]
    .iter()
    .all(|p| d.exiger(p).is_err())
    {
        d.exiger("impaye.consulter")?;
    }
    let i = sqlx::query!(
        "SELECT eleve_id, annee_scolaire_id FROM inscription
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| Erreur::validation("INSCRIPTION_INCONNUE", "Cette inscription n'existe pas."))?;
    let s = situation(
        &mut cx,
        ctx.ecole_id,
        inscription.0,
        i.eleve_id,
        i.annee_scolaire_id,
        le,
    )
    .await?;
    let bloquee = s
        .consequences
        .contains(&Consequence::BloquerDelivranceBulletin);
    Ok(Delivrance {
        autorisee: !bloquee,
        impaye: s.compte.impaye,
        message: bloquee
            .then(|| message_de_blocage(Consequence::BloquerDelivranceBulletin, s.compte.impaye)),
    })
}

/// D143 : l'impayé d'une **année précédente** de l'école bloque l'inscription de l'élève
/// dans `annee`, si `bloquer_reinscription` de cette année-là se déclenche aujourd'hui
/// (dérogations de cette année-là comprises). Rend le message, ou rien.
pub(crate) async fn reinscription_bloquee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleve: Uuid,
    annee: Uuid,
) -> Result<Option<String>, Erreur> {
    Ok(reinscriptions_bloquees(cx, ctx, &[eleve], annee)
        .await?
        .remove(&eleve)
        .map(|b| message_de_blocage(Consequence::BloquerReinscription, b.restant)))
}

/// La dette qui bloque un élève, et l'inscription où elle se règle (la plus ancienne d'abord).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Blocage {
    pub inscription: Uuid,
    pub restant: i64,
}

/// [`reinscription_bloquee`] pour beaucoup d'élèves : le calcul complet n'est fait que pour
/// ceux qui ont un retard (D-054).
pub(crate) async fn reinscriptions_bloquees(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleves: &[Uuid],
    annee: Uuid,
) -> Result<std::collections::BTreeMap<Uuid, Blocage>, Erreur> {
    let mut bloques = std::collections::BTreeMap::new();
    let annees = sqlx::query_scalar!(
        "SELECT a.id FROM annee_scolaire a
          WHERE a.ecole_id = $1 AND a.deleted_at IS NULL
            AND a.date_debut < (SELECT date_debut FROM annee_scolaire WHERE id = $2)
            AND EXISTS (SELECT 1 FROM politique_impaye p
                         WHERE p.annee_scolaire_id = a.id AND p.actif
                           AND p.consequence = 'bloquer_reinscription' AND p.deleted_at IS NULL)
          ORDER BY a.date_debut",
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let jour = aujourd_hui();
    for a in annees {
        let en_retard: Vec<Uuid> = eleves_en_retard(cx, ctx.ecole_id, a, Some(eleves), jour)
            .await?
            .into_iter()
            .collect();
        let inscriptions = sqlx::query!(
            "SELECT DISTINCT ON (eleve_id) id, eleve_id FROM inscription
              WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND eleve_id = ANY($3)
                AND deleted_at IS NULL
              ORDER BY eleve_id, date_entree DESC",
            ctx.ecole_id.0,
            a,
            &en_retard
        )
        .fetch_all(&mut *cx)
        .await?;
        for i in inscriptions {
            if bloques.contains_key(&i.eleve_id) {
                continue;
            }
            let s = situation(cx, ctx.ecole_id, i.id, i.eleve_id, a, jour).await?;
            if s.consequences.contains(&Consequence::BloquerReinscription) {
                bloques.insert(
                    i.eleve_id,
                    Blocage {
                        inscription: i.id,
                        restant: s.compte.restant,
                    },
                );
            }
        }
    }
    Ok(bloques)
}
