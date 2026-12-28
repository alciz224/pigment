//! Finances, sous-étape F2 : ce que doit chaque élève — frais, échéancier de l'élève,
//! réductions (D62, D63, D64, D142 ; D-032 points 1 à 3).
//!
//! « Chaîne de l'année » : les inscriptions du même élève, la même année scolaire, dans
//! l'école (changement de classe, D21). Un seul frais actif par élève, année et type de
//! frais, garanti par la base. Ce qui est versé vient des paiements valides (F3).

use domaine::enums::ModeReduction;
use domaine::finances::{
    Echeance, code_de_frais, echeances_a_retenir, montant_de_reduction, reajuster, remplir,
    repartir_sur_impayees, restant_du, verifier_echeancier, verifier_reduction, verifier_valeur,
};
use domaine::id::{AnneeScolaireId, FraisId, InscriptionId, ReductionId, TypeReductionId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::echeances_de;
use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

/// Ce qui a été versé sur un frais : les lignes des paiements valides (F3).
pub(super) async fn verse_sur(cx: &mut PgConnection, frais: Uuid) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT coalesce(sum(l.montant), 0)::bigint AS "verse!"
             FROM paiement_ligne l JOIN paiement p ON p.id = l.paiement_id
            WHERE l.frais_du_id = $1 AND p.statut = 'valide' AND l.deleted_at IS NULL"#,
        frais
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Les réductions actives d'un frais.
pub(super) async fn reductions_sur(cx: &mut PgConnection, frais: Uuid) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT coalesce(sum(montant), 0)::bigint AS "total!" FROM reduction
            WHERE frais_du_id = $1 AND statut = 'active' AND deleted_at IS NULL"#,
        frais
    )
    .fetch_one(&mut *cx)
    .await?)
}

// --- Création des frais (D63) -----------------------------------------------------------------

struct InscriptionLue {
    id: Uuid,
    annee: Uuid,
    eleve: Uuid,
    cycle: Uuid,
    niveau: Uuid,
    date_entree: Date,
    inscrite: bool,
}

async fn inscription_lue(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: Uuid,
) -> Result<InscriptionLue, Erreur> {
    let r = sqlx::query!(
        r#"SELECT id, annee_scolaire_id, eleve_id, cycle_id, niveau_id, date_entree,
                  statut = 'inscrit' AS "inscrite!"
             FROM inscription WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL"#,
        id,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| Erreur::validation("INSCRIPTION_INCONNUE", "Cette inscription n'existe pas."))?;
    Ok(InscriptionLue {
        id: r.id,
        annee: r.annee_scolaire_id,
        eleve: r.eleve_id,
        cycle: r.cycle_id,
        niveau: r.niveau_id,
        date_entree: r.date_entree,
        inscrite: r.inscrite,
    })
}

enum Creation {
    Cree(Uuid),
    SansTarif,
    DejaDu,
}

/// Remplace l'échéancier d'un frais (l'ancien est marqué retiré).
async fn ecrire_echeances(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    frais: Uuid,
    echeances: &[Echeance],
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE echeance_eleve SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE frais_du_id = $1 AND deleted_at IS NULL",
        frais,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = echeances.iter().map(|_| Uuid::now_v7()).collect();
    let libelles: Vec<String> = echeances
        .iter()
        .map(|e| e.libelle.trim().to_owned())
        .collect();
    let dates: Vec<Date> = echeances.iter().map(|e| e.date_limite).collect();
    let montants: Vec<i64> = echeances.iter().map(|e| e.montant).collect();
    sqlx::query!(
        "INSERT INTO echeance_eleve (id, ecole_id, annee_scolaire_id, frais_du_id, libelle,
                                     date_limite, montant, modifie_par, appareil_id)
         SELECT n.id, $5, $6, $7, n.l, n.d, n.m, $8, $9
           FROM unnest($1::uuid[], $2::text[], $3::date[], $4::int8[]) AS n (id, l, d, m)",
        &ids,
        &libelles,
        &dates,
        &montants,
        ctx.ecole_id.0,
        annee,
        frais,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Crée le frais d'un type pour une inscription en cours, au tarif le plus précis (niveau,
/// cycle, école ; D61, D-032 point 2), avec l'échéancier **copié** du tarif (D62).
async fn creer_frais(
    cx: &mut PgConnection,
    ctx: &Contexte,
    i: &InscriptionLue,
    type_frais: Uuid,
    montant: Option<i64>,
) -> Result<Creation, Erreur> {
    // Le tarif est lu en partage : son échéancier ne change pas pendant la copie.
    let Some(tarif) = sqlx::query!(
        "SELECT id, montant FROM tarif
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND type_frais_id = $3
            AND deleted_at IS NULL
            AND (niveau_id = $4 OR (niveau_id IS NULL AND (cycle_id = $5 OR cycle_id IS NULL)))
          ORDER BY niveau_id IS NULL, cycle_id IS NULL
          LIMIT 1 FOR SHARE",
        ctx.ecole_id.0,
        i.annee,
        type_frais,
        i.niveau,
        i.cycle
    )
    .fetch_optional(&mut *cx)
    .await?
    else {
        return Ok(Creation::SansTarif);
    };
    let debut = sqlx::query_scalar!(
        "SELECT date_debut FROM annee_scolaire WHERE id = $1",
        i.annee
    )
    .fetch_one(&mut *cx)
    .await?;
    let mut echeances = echeances_de(cx, tarif.id).await?;
    if i.date_entree > debut {
        echeances = echeances_a_retenir(&echeances, i.date_entree);
    }
    let initial = match montant {
        Some(m) => {
            if m <= 0 {
                return Err(Erreur::validation(
                    "MONTANT_NON_POSITIF",
                    "Un frais est un montant en francs guinéens, supérieur à zéro.",
                ));
            }
            echeances = reajuster(&echeances, m)?;
            m
        }
        None if echeances.is_empty() => tarif.montant,
        None => echeances.iter().map(|e| e.montant).sum(),
    };
    let Some(id) = sqlx::query_scalar!(
        "INSERT INTO frais_du (id, ecole_id, annee_scolaire_id, inscription_id, eleve_id, tarif_id,
                               type_frais_id, montant_initial, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (ecole_id, eleve_id, annee_scolaire_id, type_frais_id)
            WHERE statut = 'actif' AND deleted_at IS NULL DO NOTHING
         RETURNING id",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        i.annee,
        i.id,
        i.eleve,
        tarif.id,
        type_frais,
        initial,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    else {
        return Ok(Creation::DejaDu);
    };
    if !echeances.is_empty() {
        ecrire_echeances(cx, ctx, i.annee, id, &echeances).await?;
    }
    Ok(Creation::Cree(id))
}

/// Crée les frais des types **obligatoires** qu'une inscription en cours n'a pas encore sur
/// sa chaîne (inscription ou réinscription, pas les deux : D-098) ; un frais annulé par l'école n'est pas recréé **[HYPOTHÈSE]**. Rend combien.
/// Un tarif manquant ne fait jamais échouer l'appelant (l'inscription).
pub(crate) async fn creer_frais_obligatoires(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: Uuid,
) -> Result<u64, Erreur> {
    let i = inscription_lue(cx, ctx, inscription).await?;
    if !i.inscrite {
        return Ok(0);
    }
    let types = sqlx::query_scalar!(
        "SELECT t.id FROM type_frais t
          WHERE t.ecole_id = $1 AND t.actif AND t.obligatoire AND t.deleted_at IS NULL
            AND frais_demande_a(t.id, t.categorie, t.ecole_id, $2, $3)
            AND NOT EXISTS (SELECT 1 FROM frais_du f
                             WHERE f.ecole_id = t.ecole_id AND f.eleve_id = $2
                               AND f.annee_scolaire_id = $3 AND f.type_frais_id = t.id
                               AND f.deleted_at IS NULL)
          ORDER BY t.code",
        ctx.ecole_id.0,
        i.eleve,
        i.annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut n = 0;
    for t in types {
        if let Creation::Cree(_) = creer_frais(cx, ctx, &i, t, None).await? {
            n += 1;
        }
    }
    Ok(n)
}

/// Crée les frais obligatoires qui manquent aux inscriptions en cours de l'année : l'école
/// a fixé ses tarifs après la rentrée. Relancé, ne crée rien deux fois.
pub async fn rattraper_frais(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<u64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        crate::base::operation_de_masse(&mut tx).await?;
        droits::de(&mut tx, ctx).await?.exiger("frais.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let inscriptions = sqlx::query_scalar!(
            "SELECT id FROM inscription
              WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'inscrit'
                AND deleted_at IS NULL ORDER BY id",
            ctx.ecole_id.0,
            annee.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut n = 0;
        for i in inscriptions {
            n += creer_frais_obligatoires(&mut tx, ctx, i).await?;
        }
        tx.commit().await?;
        Ok(n)
    })
    .await
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeSouscription {
    pub inscription: InscriptionId,
    pub type_frais: String,
    /// Vide : le montant du tarif (ou des échéances à venir pour une arrivée en cours
    /// d'année).
    pub montant: Option<i64>,
}

/// Ajoute un frais à un élève : cantine, transport, ou tout type actif de l'école.
pub async fn souscrire(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSouscription,
) -> Result<FraisId, Erreur> {
    let code = code_de_frais(&d.type_frais)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("frais.gerer")?;
        let i = inscription_lue(&mut tx, ctx, d.inscription.0).await?;
        annee_ouverte(&mut tx, ctx, i.annee).await?;
        if !i.inscrite {
            return Err(Erreur::metier(
                "INSCRIPTION_INACTIVE",
                "Cette inscription n'est plus en cours : un frais dessus serait dû par un élève parti.",
            ));
        }
        let t = sqlx::query!(
            "SELECT id, actif FROM type_frais WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            code
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("TYPE_FRAIS_INCONNU", "Type de frais", &code))?;
        if !t.actif {
            return Err(Erreur::metier(
                "TYPE_FRAIS_INACTIF",
                "Ce type de frais n'est plus actif dans l'école.",
            ));
        }
        let id = match creer_frais(&mut tx, ctx, &i, t.id, d.montant).await? {
            Creation::Cree(id) => id,
            Creation::SansTarif => {
                return Err(Erreur::metier(
                    "TARIF_ABSENT",
                    "Aucun tarif ne s'applique à cet élève pour ce frais : fixer celui de son niveau, de son cycle ou de l'école.",
                ));
            }
            Creation::DejaDu => {
                return Err(Erreur::metier(
                    "FRAIS_DEJA_DU",
                    "Cet élève doit déjà ce frais cette année : un changement de classe ne le fait pas payer deux fois.",
                ));
            }
        };
        tx.commit().await?;
        Ok(FraisId(id))
    })
    .await
}

// --- Un frais existant -----------------------------------------------------------------------

struct FraisLu {
    annee: Uuid,
    montant_initial: i64,
    actif: bool,
}

/// Verrouille un frais de l'école dans une année ouverte ; version vérifiée.
async fn frais_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    id: Uuid,
    version: i64,
) -> Result<FraisLu, Erreur> {
    let f = sqlx::query!(
        "SELECT annee_scolaire_id, montant_initial, statut, version FROM frais_du
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        id,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "frais" })?;
    if f.version != version {
        return Err(Erreur::modifiee_entre_temps());
    }
    annee_ouverte(&mut *cx, ctx, f.annee_scolaire_id).await?;
    Ok(FraisLu {
        annee: f.annee_scolaire_id,
        montant_initial: f.montant_initial,
        actif: f.statut == "actif",
    })
}

fn frais_annule() -> Erreur {
    Erreur::metier(
        "FRAIS_ANNULE",
        "Ce frais est annulé : il n'y a plus rien à y changer.",
    )
}

/// Fait passer la version du frais (son compte a changé) et la rend.
async fn toucher(cx: &mut PgConnection, ctx: &Contexte, frais: Uuid) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        "UPDATE frais_du SET modifie_par = $2, appareil_id = $3 WHERE id = $1 RETURNING version",
        frais,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Annule un frais (désinscription de la cantine, élève parti) : il reste lisible, avec son
/// motif. Refusé tant qu'un paiement valide s'y trouve (D63).
pub async fn annuler_frais(
    pool: &PgPool,
    ctx: &Contexte,
    frais: FraisId,
    version: i64,
    motif: &str,
) -> Result<(), Erreur> {
    let motif = motif_de(motif, "Dire pourquoi ce frais est annulé.")?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("frais.gerer")?;
        let f = frais_verrouille(&mut tx, ctx, frais.0, version).await?;
        if !f.actif {
            return Err(Erreur::metier(
                "FRAIS_DEJA_ANNULE",
                "Ce frais est déjà annulé.",
            ));
        }
        if verse_sur(&mut tx, frais.0).await? > 0 {
            return Err(Erreur::metier(
                "FRAIS_PAYE",
                "Ce frais a reçu des paiements : les annuler d'abord, sinon la caisse aurait encaissé pour un frais qui n'existe plus.",
            ));
        }
        sqlx::query!(
            "UPDATE frais_du SET statut = 'annule', motif_annulation = $2, annule_le = now(),
                                 modifie_par = $3, appareil_id = $4
              WHERE id = $1",
            frais.0,
            motif,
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

fn motif_de(motif: &str, message: &'static str) -> Result<String, Erreur> {
    let m = motif.trim();
    if m.is_empty() {
        return Err(Erreur::validation("MOTIF_OBLIGATOIRE", message));
    }
    Ok(m.to_owned())
}

/// Une facilité de paiement : remplace l'échéancier de l'élève, dont la somme fait ce qu'il
/// doit (montant initial moins réductions), ni plus ni moins (D62). Rend la version du frais.
pub async fn poser_echeancier_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    frais: FraisId,
    version: i64,
    echeances: &[Echeance],
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("frais.gerer")?;
        let f = frais_verrouille(&mut tx, ctx, frais.0, version).await?;
        if !f.actif {
            return Err(frais_annule());
        }
        let dates = annee_ouverte(&mut tx, ctx, f.annee).await?;
        let attendu = f.montant_initial - reductions_sur(&mut tx, frais.0).await?;
        verifier_echeancier(attendu, echeances, dates.debut, dates.fin)?;
        ecrire_echeances(&mut tx, ctx, f.annee, frais.0, echeances).await?;
        let version = toucher(&mut tx, ctx, frais.0).await?;
        tx.commit().await?;
        Ok(version)
    })
    .await
}

// --- Réductions (D64, D142) --------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeTypeReduction {
    pub code: String,
    pub libelle: String,
    pub mode: ModeReduction,
    /// Pourcentage entier (1 à 100) ou montant en GNF ; vide : donné à chaque octroi.
    pub valeur_defaut: Option<i64>,
}

/// Déclare un type de réduction ; redéclarer un code corrige la fiche et la réactive.
/// Aucune n'est imposée (D64).
pub async fn declarer_type_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTypeReduction,
) -> Result<TypeReductionId, Erreur> {
    let code = code_de_frais(&d.code)?;
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    if let Some(v) = d.valeur_defaut {
        verifier_valeur(d.mode == ModeReduction::Pourcentage, v)?;
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        let id = sqlx::query_scalar!(
            "INSERT INTO type_reduction (id, ecole_id, code, libelle, mode, valeur_defaut,
                                         modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (ecole_id, code) WHERE deleted_at IS NULL
               DO UPDATE SET libelle = EXCLUDED.libelle, mode = EXCLUDED.mode,
                             valeur_defaut = EXCLUDED.valeur_defaut, actif = true,
                             modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
             RETURNING id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            code,
            libelle.as_str(),
            d.mode.as_str(),
            d.valeur_defaut,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(TypeReductionId(id))
    })
    .await
}

/// Désactive un type de réduction ; les réductions accordées restent.
pub async fn retirer_type_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
) -> Result<(), Erreur> {
    let code = code_de_frais(code)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("finance.parametrer")?;
        let n = sqlx::query!(
            "UPDATE type_reduction SET actif = false, modifie_par = $3, appareil_id = $4
              WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            code,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(inconnu(
                "TYPE_REDUCTION_INCONNU",
                "Type de réduction",
                &code,
            ));
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeReduction {
    pub frais: FraisId,
    pub version: i64,
    pub type_reduction: String,
    /// Vide : la valeur par défaut du type.
    pub valeur: Option<i64>,
    pub motif: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ReductionAccordee {
    pub id: ReductionId,
    pub montant: i64,
    /// Nouvelle version du frais.
    pub version: i64,
}

/// Les échéances vivantes d'un frais, avec leur identifiant, dans l'ordre des dates.
async fn echeances_eleve(
    cx: &mut PgConnection,
    frais: Uuid,
) -> Result<(Vec<Uuid>, Vec<Echeance>), Erreur> {
    let lignes = sqlx::query!(
        "SELECT id, libelle, date_limite, montant FROM echeance_eleve
          WHERE frais_du_id = $1 AND deleted_at IS NULL ORDER BY date_limite",
        frais
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|r| {
            (
                r.id,
                Echeance {
                    libelle: r.libelle,
                    date_limite: r.date_limite,
                    montant: r.montant,
                },
            )
        })
        .unzip())
}

/// Accorde une réduction sur un frais : montant figé (pourcentage du montant initial,
/// arrondi vers le bas), jamais au-delà du restant dû (D142), retiré des échéances non
/// payées en proportion (D64).
pub async fn accorder_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReduction,
) -> Result<ReductionAccordee, Erreur> {
    let code = code_de_frais(&d.type_reduction)?;
    let motif = motif_de(&d.motif, "Dire pourquoi cette réduction est accordée.")?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("reduction.accorder")?;
        let f = frais_verrouille(&mut tx, ctx, d.frais.0, d.version).await?;
        if !f.actif {
            return Err(frais_annule());
        }
        let t = sqlx::query!(
            "SELECT id, mode, valeur_defaut, actif FROM type_reduction
              WHERE ecole_id = $1 AND code = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            code
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("TYPE_REDUCTION_INCONNU", "Type de réduction", &code))?;
        if !t.actif {
            return Err(Erreur::metier(
                "TYPE_REDUCTION_INACTIF",
                "Ce type de réduction n'est plus actif dans l'école.",
            ));
        }
        let pourcentage = t.mode == ModeReduction::Pourcentage.as_str();
        let valeur = d.valeur.or(t.valeur_defaut).ok_or_else(|| {
            Erreur::validation(
                "VALEUR_INVALIDE",
                "Ce type de réduction n'a pas de valeur par défaut : la donner.",
            )
        })?;
        verifier_valeur(pourcentage, valeur)?;
        let montant = montant_de_reduction(pourcentage, valeur, f.montant_initial);
        let verse = verse_sur(&mut tx, d.frais.0).await?;
        let restant = restant_du(
            f.montant_initial,
            reductions_sur(&mut tx, d.frais.0).await?,
            verse,
        );
        verifier_reduction(montant, restant, &motif)?;
        let id = ReductionId::nouveau();
        sqlx::query!(
            "INSERT INTO reduction (id, ecole_id, annee_scolaire_id, frais_du_id, type_reduction_id,
                                    mode, valeur, montant, motif, accordee_par, modifie_par,
                                    appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11)",
            id.0,
            ctx.ecole_id.0,
            f.annee,
            d.frais.0,
            t.id,
            t.mode,
            valeur,
            montant,
            motif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        // Retirée des échéances non payées ; une échéance ramenée à zéro disparaît.
        let (ids, echeances) = echeances_eleve(&mut tx, d.frais.0).await?;
        let aujourd_hui = OffsetDateTime::now_utc().date();
        let parts = repartir_sur_impayees(&remplir(&echeances, verse, aujourd_hui), montant);
        sqlx::query!(
            "UPDATE echeance_eleve e
                SET montant = CASE WHEN e.montant > n.p THEN e.montant - n.p ELSE e.montant END,
                    deleted_at = CASE WHEN e.montant > n.p THEN NULL ELSE now() END,
                    modifie_par = $3, appareil_id = $4
               FROM unnest($1::uuid[], $2::int8[]) AS n (id, p)
              WHERE e.id = n.id AND n.p > 0",
            &ids,
            &parts,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let version = toucher(&mut tx, ctx, d.frais.0).await?;
        tx.commit().await?;
        Ok(ReductionAccordee {
            id,
            montant,
            version,
        })
    })
    .await
}

/// Retire une réduction : elle reste lisible, avec son motif. Son montant revient sur la
/// **dernière** échéance de l'élève **[ADAPTATION]**, ce qui ne met personne en retard du
/// jour au lendemain ; l'école réajuste ensuite si elle le veut.
pub async fn annuler_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    reduction: ReductionId,
    version: i64,
    motif: &str,
) -> Result<(), Erreur> {
    let motif = motif_de(motif, "Dire pourquoi cette réduction est retirée.")?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("reduction.accorder")?;
        let frais = sqlx::query_scalar!(
            "SELECT frais_du_id FROM reduction WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            reduction.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "réduction",
        })?;
        // Le frais d'abord, puis la réduction (même ordre que l'octroi).
        let f = sqlx::query!(
            "SELECT annee_scolaire_id FROM frais_du WHERE id = $1 FOR UPDATE",
            frais
        )
        .fetch_one(&mut *tx)
        .await?;
        annee_ouverte(&mut tx, ctx, f.annee_scolaire_id).await?;
        let r = sqlx::query!(
            "SELECT montant, statut, version FROM reduction WHERE id = $1 FOR UPDATE",
            reduction.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if r.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        if r.statut != "active" {
            return Err(Erreur::metier(
                "REDUCTION_DEJA_ANNULEE",
                "Cette réduction est déjà annulée.",
            ));
        }
        sqlx::query!(
            "UPDATE reduction SET statut = 'annulee', motif_annulation = $2, annulee_par = $3,
                                  annulee_le = now(), modifie_par = $3, appareil_id = $4
              WHERE id = $1",
            reduction.0,
            motif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE echeance_eleve SET montant = montant + $2, modifie_par = $3, appareil_id = $4
              WHERE id = (SELECT id FROM echeance_eleve
                           WHERE frais_du_id = $1 AND deleted_at IS NULL
                           ORDER BY date_limite DESC LIMIT 1)",
            frais,
            r.montant,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        toucher(&mut tx, ctx, frais).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
