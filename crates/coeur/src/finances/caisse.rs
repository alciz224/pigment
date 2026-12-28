//! Finances, sous-étape F3 : encaisser, annuler, le reçu, l'arrêté de caisse (D65, D66, D69,
//! D70, D148, D150 ; D-032 point 5 : **au bureau seulement**).
//!
//! Un paiement n'est jamais modifié ni supprimé : une erreur se répare par une annulation
//! motivée puis un nouveau reçu, et les deux restent (D66).

use domaine::enums::{StatutArrete, StatutPaiement};
use domaine::finances::{
    Ligne, code_ecole, en_lettres, message_d_arrete, numero_de_recu, premier_jour_de_caisse,
    repartir_sur_les_frais, restant_du, verifier_arrete, verifier_paiement,
};
use domaine::id::{AnneeScolaireId, ArreteId, FraisId, InscriptionId, PaiementId, TuteurId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::eleves::{reductions_sur, verse_sur};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

fn aujourd_hui() -> Date {
    OffsetDateTime::now_utc().date()
}

async fn verrou(cx: &mut PgConnection, cle: String) -> Result<(), Erreur> {
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", cle)
        .execute(&mut *cx)
        .await?;
    Ok(())
}

// --- Encaisser ----------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandePaiement {
    pub annee: AnneeScolaireId,
    /// Vide : aujourd'hui.
    pub date: Option<Date>,
    pub montant: i64,
    /// Code du mode de paiement, ex. `ESPECES`.
    pub mode: String,
    pub reference: Option<String>,
    pub payeur: String,
    pub tuteur: Option<TuteurId>,
    /// Un frais par ligne ; un même reçu peut régler plusieurs élèves (D66).
    pub lignes: Vec<Ligne<FraisId>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Encaisse {
    pub id: PaiementId,
    pub numero: String,
    pub montant_en_lettres: String,
}

/// Encaisse un paiement et lui donne son numéro de reçu, `<école>-<appareil>-<année>-
/// <séquence>` : fabriqué sur place, jamais réutilisé (D66, D148).
pub async fn encaisser(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandePaiement,
) -> Result<Encaisse, Erreur> {
    let mode = d.mode.trim().to_uppercase();
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("paiement.encaisser")?;
        let appareil = sqlx::query!(
            "SELECT code, type FROM appareil WHERE id = $1 AND ecole_id = $2",
            ctx.appareil_id.0,
            ctx.ecole_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if appareil.r#type == "mobile" {
            return Err(Erreur::metier(
                "ENCAISSEMENT_AU_BUREAU",
                "Les paiements s'encaissent au bureau de l'école, pas sur un téléphone (D-032).",
            ));
        }
        // Une année close ou finie reste payable : ses arriérés se règlent (D143).
        let dates = sqlx::query!(
            r#"SELECT date_debut, date_fin, (created_at AT TIME ZONE 'UTC')::date AS "ouverte_le!"
                 FROM annee_scolaire
                WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE"#,
            d.annee.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "année scolaire",
        })?;
        let m = sqlx::query!(
            r#"SELECT m.id, m.reference_obligatoire,
                      EXISTS (SELECT 1 FROM ecole_mode_paiement e
                               WHERE e.ecole_id = $2 AND e.mode_paiement_id = m.id
                                 AND e.deleted_at IS NULL) AS "accepte!"
                 FROM mode_paiement m WHERE m.code = $1 AND m.deleted_at IS NULL"#,
            mode,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .filter(|m| m.accepte)
        .ok_or_else(|| {
            Erreur::validation(
                "MODE_NON_ACCEPTE",
                "Ce mode de paiement n'est pas accepté par l'école : le choisir dans ses réglages.",
            )
        })?;
        let reference = d
            .reference
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        if m.reference_obligatoire && reference.is_none() {
            return Err(Erreur::validation(
                "REFERENCE_OBLIGATOIRE",
                "Ce mode de paiement demande un numéro de transaction : sans lui, l'encaissement ne se vérifie pas.",
            ));
        }
        let date = d.date.unwrap_or_else(aujourd_hui);
        // Les frais réglés, verrouillés dans l'ordre : deux encaissements simultanés sur le
        // même frais ne dépassent jamais le restant dû.
        let mut ids: Vec<Uuid> = d.lignes.iter().map(|l| l.frais.0).collect();
        ids.sort();
        ids.dedup();
        let frais = sqlx::query!(
            "SELECT id, statut, montant_initial FROM frais_du
              WHERE id = ANY($1) AND ecole_id = $2 AND annee_scolaire_id = $3
                AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            &ids,
            ctx.ecole_id.0,
            d.annee.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut restants = Vec::new();
        for f in frais.iter().filter(|f| f.statut == "actif") {
            let r = reductions_sur(&mut tx, f.id).await?;
            let v = verse_sur(&mut tx, f.id).await?;
            restants.push((FraisId(f.id), restant_du(f.montant_initial, r, v)));
        }
        if let Err(e) = verifier_paiement(
            d.montant,
            &d.payeur,
            date,
            premier_jour_de_caisse(dates.date_debut, dates.ouverte_le, date, aujourd_hui()),
            dates.date_fin.max(aujourd_hui()),
            &d.lignes,
            &restants,
        ) {
            let annule = |l: &Ligne<FraisId>| {
                frais
                    .iter()
                    .any(|f| f.id == l.frais.0 && f.statut != "actif")
            };
            if e.code == "FRAIS_INCONNU" && d.lignes.iter().any(annule) {
                return Err(Erreur::metier(
                    "FRAIS_ANNULE",
                    "Un des frais réglés est annulé : il n'y a plus rien à payer dessus.",
                ));
            }
            return Err(e.into());
        }
        if let Some(t) = d.tuteur {
            let connu = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM tuteur WHERE id = $1 AND ecole_id = $2
                                   AND deleted_at IS NULL) AS "connu!""#,
                t.0,
                ctx.ecole_id.0
            )
            .fetch_one(&mut *tx)
            .await?;
            if !connu {
                return Err(Erreur::validation(
                    "TUTEUR_INCONNU",
                    "Ce tuteur n'existe pas dans l'école.",
                ));
            }
        }
        // Le numéro : la séquence suivante de cet appareil, sous verrou.
        verrou(
            &mut tx,
            format!("recu:{}:{}:{}", ctx.ecole_id.0, d.annee.0, appareil.code),
        )
        .await?;
        let sequence = sqlx::query_scalar!(
            r#"SELECT coalesce(max(sequence), 0) + 1 AS "suivante!" FROM paiement
                WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND appareil_code = $3"#,
            ctx.ecole_id.0,
            d.annee.0,
            appareil.code
        )
        .fetch_one(&mut *tx)
        .await?;
        let ecole = sqlx::query!(
            "SELECT code_officiel, nom FROM ecole WHERE id = $1",
            ctx.ecole_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let numero = numero_de_recu(
            &code_ecole(ecole.code_officiel.as_deref(), &ecole.nom),
            &appareil.code,
            dates.date_debut.year(),
            sequence,
        );
        let id = PaiementId::nouveau();
        sqlx::query!(
            "INSERT INTO paiement (id, ecole_id, annee_scolaire_id, numero_recu, appareil_code,
                                   sequence, date_paiement, montant, mode_paiement_id, reference,
                                   payeur_nom, tuteur_id, encaisse_par, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13, $14)",
            id.0,
            ctx.ecole_id.0,
            d.annee.0,
            numero,
            appareil.code,
            sequence,
            date,
            d.montant,
            m.id,
            reference,
            d.payeur.trim(),
            d.tuteur.map(|t| t.0),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let lignes: Vec<Uuid> = d.lignes.iter().map(|_| Uuid::now_v7()).collect();
        let frais_lignes: Vec<Uuid> = d.lignes.iter().map(|l| l.frais.0).collect();
        let montants: Vec<i64> = d.lignes.iter().map(|l| l.montant).collect();
        sqlx::query!(
            "INSERT INTO paiement_ligne (id, ecole_id, annee_scolaire_id, paiement_id, frais_du_id,
                                         montant, modifie_par, appareil_id)
             SELECT n.id, $4, $5, $6, n.f, n.m, $7, $8
               FROM unnest($1::uuid[], $2::uuid[], $3::int8[]) AS n (id, f, m)",
            &lignes,
            &frais_lignes,
            &montants,
            ctx.ecole_id.0,
            d.annee.0,
            id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Encaisse {
            id,
            montant_en_lettres: en_lettres(d.montant),
            numero,
        })
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneProposee {
    pub frais: FraisId,
    pub inscription: InscriptionId,
    pub type_frais: String,
    pub montant: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Repartition {
    pub lignes: Vec<LigneProposee>,
    /// Ce qui dépasse tout ce qui reste dû : refusé à l'encaissement (pas d'avance, D161).
    pub reste_a_placer: i64,
}

/// Propose comment répartir un encaissement sur les frais d'un ou plusieurs élèves : les
/// échéances impayées les plus anciennes d'abord. Une proposition : rien n'est écrit.
pub async fn repartition_proposee(
    pool: &PgPool,
    ctx: &Contexte,
    inscriptions: &[InscriptionId],
    montant: i64,
) -> Result<Repartition, Erreur> {
    repartition_parmi(pool, ctx, inscriptions, montant, None).await
}

/// Comme [`repartition_proposee`], limitée aux frais choisis par la caisse (« seulement la
/// tenue ») quand `choisis` est donné (D-062, point 6).
pub async fn repartition_parmi(
    pool: &PgPool,
    ctx: &Contexte,
    inscriptions: &[InscriptionId],
    montant: i64,
    choisis: Option<&[FraisId]>,
) -> Result<Repartition, Erreur> {
    {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx)
            .await?
            .exiger("paiement.encaisser")?;
    }
    let mut dus = Vec::new();
    let mut infos: Vec<(FraisId, InscriptionId, String)> = Vec::new();
    for i in inscriptions {
        let c = super::compte::compte(pool, ctx, *i, aujourd_hui()).await?;
        for l in c.frais {
            if l.statut != domaine::enums::StatutFrais::Actif
                || l.restant <= 0
                || infos.iter().any(|x| x.0 == l.id)
                || choisis.is_some_and(|c| !c.contains(&l.id))
            {
                continue;
            }
            let plus_ancienne = l
                .echeances
                .iter()
                .filter(|e| e.reste() > 0)
                .map(|e| e.date_limite)
                .min()
                .unwrap_or(Date::MAX);
            dus.push((l.id, plus_ancienne, l.restant));
            infos.push((l.id, l.inscription, l.type_frais));
        }
    }
    let (lignes, reste_a_placer) = repartir_sur_les_frais(&dus, montant);
    Ok(Repartition {
        lignes: lignes
            .into_iter()
            .filter_map(|l| {
                infos
                    .iter()
                    .find(|x| x.0 == l.frais)
                    .map(|x| LigneProposee {
                        frais: l.frais,
                        inscription: x.1,
                        type_frais: x.2.clone(),
                        montant: l.montant,
                    })
            })
            .collect(),
        reste_a_placer,
    })
}

// --- Annuler --------------------------------------------------------------------------------------

/// Annule un paiement : il reste lisible, avec son motif ; les frais redeviennent dus. Son
/// propre paiement, pas encore arrêté : `paiement.encaisser` suffit ; sinon
/// `paiement.annuler`.
pub async fn annuler_paiement(
    pool: &PgPool,
    ctx: &Contexte,
    paiement: PaiementId,
    version: i64,
    motif: &str,
) -> Result<(), Erreur> {
    let motif = motif.trim().to_owned();
    if motif.is_empty() {
        return Err(Erreur::validation(
            "MOTIF_OBLIGATOIRE",
            "Dire pourquoi ce paiement est annulé : c'est ce qui justifiera l'écart dans l'arrêté de caisse.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let d = droits::de(&mut tx, ctx).await?;
        let p = sqlx::query!(
            "SELECT statut, version, encaisse_par, arrete_caisse_id
               FROM paiement WHERE id = $1 AND ecole_id = $2 FOR UPDATE",
            paiement.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "paiement" })?;
        let le_sien = p.encaisse_par == ctx.utilisateur_id.0 && p.arrete_caisse_id.is_none();
        if !(le_sien && d.exiger("paiement.encaisser").is_ok()) {
            d.exiger("paiement.annuler")?;
        }
        if p.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        if p.statut != StatutPaiement::Valide.as_str() {
            return Err(Erreur::metier(
                "PAIEMENT_DEJA_ANNULE",
                "Ce paiement est déjà annulé.",
            ));
        }
        // Permise sur une année close : un arriéré mal saisi se corrige (D143).
        sqlx::query!(
            "UPDATE paiement SET statut = 'annule', motif_annulation = $2, annule_par = $3,
                                 annule_le = now(), modifie_par = $3, appareil_id = $4
              WHERE id = $1",
            paiement.0,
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

// --- Le reçu --------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneRecu {
    pub frais: FraisId,
    pub nom: String,
    pub prenom: String,
    pub matricule: Option<String>,
    pub classe: Option<String>,
    pub type_frais: String,
    pub montant: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Recu {
    pub id: PaiementId,
    pub version: i64,
    pub ecole: String,
    pub numero: String,
    pub date: Date,
    pub montant: i64,
    pub montant_en_lettres: String,
    pub mode: String,
    pub reference: Option<String>,
    pub payeur: String,
    pub encaisse_par: String,
    pub statut: StatutPaiement,
    pub motif_annulation: Option<String>,
    pub lignes: Vec<LigneRecu>,
    pub impressions: i32,
    /// Réimpression : le papier porte « DUPLICATA » (D66).
    pub duplicata: bool,
}

async fn exiger_recu(cx: &mut PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger("paiement.encaisser").is_err() {
        d.exiger("impaye.consulter")?;
    }
    Ok(())
}

async fn recu_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    paiement: PaiementId,
) -> Result<Recu, Erreur> {
    let p = sqlx::query!(
        r#"SELECT p.id, p.version, e.nom AS ecole, p.numero_recu, p.date_paiement, p.montant,
                  m.libelle AS mode, p.reference, p.payeur_nom, p.statut, p.motif_annulation,
                  p.impressions, u.prenom || ' ' || u.nom AS "encaisse_par!"
             FROM paiement p
             JOIN ecole e ON e.id = p.ecole_id
             JOIN mode_paiement m ON m.id = p.mode_paiement_id
             JOIN utilisateur u ON u.id = p.encaisse_par
            WHERE p.id = $1 AND p.ecole_id = $2"#,
        paiement.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "paiement" })?;
    let lignes = sqlx::query!(
        r#"SELECT l.frais_du_id, e.nom, e.prenom, me.matricule AS "matricule?",
                  c.nom AS "classe?", t.libelle, l.montant
             FROM paiement_ligne l
             JOIN frais_du f ON f.id = l.frais_du_id
             JOIN type_frais t ON t.id = f.type_frais_id
             JOIN inscription i ON i.id = f.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN matricule_ecole me ON me.eleve_id = e.id AND me.ecole_id = i.ecole_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE l.paiement_id = $1 AND l.deleted_at IS NULL
            ORDER BY e.nom, e.prenom, t.libelle"#,
        paiement.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| LigneRecu {
        frais: FraisId(r.frais_du_id),
        nom: r.nom,
        prenom: r.prenom,
        matricule: r.matricule,
        classe: r.classe,
        type_frais: r.libelle,
        montant: r.montant,
    })
    .collect();
    Ok(Recu {
        id: PaiementId(p.id),
        version: p.version,
        ecole: p.ecole,
        numero: p.numero_recu,
        date: p.date_paiement,
        montant: p.montant,
        montant_en_lettres: en_lettres(p.montant),
        mode: p.mode,
        reference: p.reference,
        payeur: p.payeur_nom,
        encaisse_par: p.encaisse_par,
        statut: p.statut.parse()?,
        motif_annulation: p.motif_annulation,
        lignes,
        impressions: p.impressions,
        duplicata: p.impressions > 1,
    })
}

/// Les données du reçu, sans le compter comme imprimé.
pub async fn recu(pool: &PgPool, ctx: &Contexte, paiement: PaiementId) -> Result<Recu, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_recu(&mut cx, ctx).await?;
    recu_de(&mut cx, ctx, paiement).await
}

/// Compte une impression du reçu et rend ses données : au-delà de la première, c'est un
/// duplicata (deux papiers identiques feraient croire à deux paiements, D66).
pub async fn imprimer_recu(
    pool: &PgPool,
    ctx: &Contexte,
    paiement: PaiementId,
) -> Result<Recu, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        exiger_recu(&mut tx, ctx).await?;
        let n = sqlx::query!(
            "UPDATE paiement SET impressions = impressions + 1, modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND ecole_id = $2",
            paiement.0,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::Introuvable { entite: "paiement" });
        }
        let r = recu_de(&mut tx, ctx, paiement).await?;
        tx.commit().await?;
        Ok(r)
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PaiementVue {
    pub id: PaiementId,
    pub version: i64,
    pub numero: String,
    pub date: Date,
    pub montant: i64,
    pub mode: String,
    pub payeur: String,
    pub statut: StatutPaiement,
}

/// Les paiements de l'année entre deux dates, les plus récents d'abord.
pub async fn paiements(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    du: Date,
    au: Date,
) -> Result<Vec<PaiementVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_recu(&mut cx, ctx).await?;
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT p.id, p.version, p.numero_recu, p.date_paiement, p.montant, m.code, p.payeur_nom,
                p.statut
           FROM paiement p JOIN mode_paiement m ON m.id = p.mode_paiement_id
          WHERE p.ecole_id = $1 AND p.annee_scolaire_id = $2
            AND p.date_paiement BETWEEN $3 AND $4
          ORDER BY p.date_paiement DESC, p.appareil_code, p.sequence DESC",
        ctx.ecole_id.0,
        annee.0,
        du,
        au
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.push(PaiementVue {
            id: PaiementId(r.id),
            version: r.version,
            numero: r.numero_recu,
            date: r.date_paiement,
            montant: r.montant,
            mode: r.code,
            payeur: r.payeur_nom,
            statut: r.statut.parse()?,
        });
    }
    Ok(v)
}

// --- L'arrêté de caisse (D69, D150) ---------------------------------------------------------------

/// Ce que disent les reçus d'une caisse, avant de compter l'argent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Totaux {
    pub especes_recues: i64,
    /// Espèces rendues : paiements déjà arrêtés puis annulés par cette personne.
    pub especes_rendues: i64,
    pub autres_modes: i64,
    pub paiements: i32,
    /// Encaissements d'un jour précédent qu'aucun arrêté n'a encore comptés.
    pub retardataires: i32,
}

impl Totaux {
    pub fn especes_attendues(&self) -> i64 {
        self.especes_recues - self.especes_rendues
    }
}

/// Encaissés par `utilisateur`, valides, jusqu'à `jour`, pas encore arrêtés : (montant,
/// espèces, d'un jour précédent).
pub(crate) async fn recus_a_arreter(
    cx: &mut PgConnection,
    ctx: &Contexte,
    utilisateur: Uuid,
    jour: Date,
    arrete: Option<Uuid>,
) -> Result<Totaux, Erreur> {
    // Sans arrêté : on lit ; avec : on rattache, et on compte ce qui a été rattaché.
    let recus: Vec<(i64, bool, bool)> = match arrete {
        None => sqlx::query!(
            r#"SELECT p.montant, m.code = 'ESPECES' AS "especes!", p.date_paiement < $3 AS "tard!"
                 FROM paiement p JOIN mode_paiement m ON m.id = p.mode_paiement_id
                WHERE p.ecole_id = $1 AND p.encaisse_par = $2
                  AND p.date_paiement <= $3 AND p.statut = 'valide' AND p.arrete_caisse_id IS NULL"#,
            ctx.ecole_id.0,
            utilisateur,
            jour
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|r| (r.montant, r.especes, r.tard))
        .collect(),
        Some(a) => sqlx::query!(
            r#"UPDATE paiement p SET arrete_caisse_id = $4, modifie_par = $5, appareil_id = $6
                 FROM mode_paiement m
                WHERE m.id = p.mode_paiement_id
                  AND p.ecole_id = $1 AND p.encaisse_par = $2
                  AND p.date_paiement <= $3 AND p.statut = 'valide' AND p.arrete_caisse_id IS NULL
            RETURNING p.montant, m.code = 'ESPECES' AS "especes!", p.date_paiement < $3 AS "tard!""#,
            ctx.ecole_id.0,
            utilisateur,
            jour,
            a,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|r| (r.montant, r.especes, r.tard))
        .collect(),
    };
    let rendus: Vec<i64> = match arrete {
        None => {
            sqlx::query_scalar!(
                "SELECT p.montant FROM paiement p JOIN mode_paiement m ON m.id = p.mode_paiement_id
              WHERE p.ecole_id = $1 AND p.annule_par = $2
                AND p.statut = 'annule' AND p.arrete_caisse_id IS NOT NULL
                AND p.arrete_annulation_id IS NULL AND m.code = 'ESPECES'
                AND p.annule_le::date <= $3",
                ctx.ecole_id.0,
                utilisateur,
                jour
            )
            .fetch_all(&mut *cx)
            .await?
        }
        Some(a) => {
            sqlx::query_scalar!(
            "UPDATE paiement p SET arrete_annulation_id = $4, modifie_par = $5, appareil_id = $6
               FROM mode_paiement m
              WHERE m.id = p.mode_paiement_id
                AND p.ecole_id = $1 AND p.annule_par = $2
                AND p.statut = 'annule' AND p.arrete_caisse_id IS NOT NULL
                AND p.arrete_annulation_id IS NULL AND m.code = 'ESPECES'
                AND p.annule_le::date <= $3
            RETURNING p.montant",
            ctx.ecole_id.0,
            utilisateur,
            jour,
            a,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
            .fetch_all(&mut *cx)
            .await?
        }
    };
    let mut t = Totaux::default();
    for (montant, especes, tard) in recus {
        if especes {
            t.especes_recues += montant;
        } else {
            t.autres_modes += montant;
        }
        t.paiements += 1;
        t.retardataires += i32::from(tard);
    }
    t.especes_rendues = rendus.iter().sum();
    Ok(t)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArreteVue {
    pub id: ArreteId,
    pub version: i64,
    pub utilisateur: String,
    pub jour: Date,
    pub totaux: Totaux,
    pub especes_comptees: i64,
    pub ecart: i64,
    pub commentaire: Option<String>,
    pub statut: StatutArrete,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Caisse {
    pub jour: Date,
    pub totaux: Totaux,
    pub especes_attendues: i64,
    pub arrete: Option<ArreteVue>,
}

async fn arretes_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    utilisateur: Option<Uuid>,
    jour: Option<Date>,
) -> Result<Vec<ArreteVue>, Erreur> {
    let mut v = Vec::new();
    for r in sqlx::query!(
        r#"SELECT a.id, a.version, u.prenom || ' ' || u.nom AS "utilisateur!", a.jour,
                  a.especes_recues, a.especes_rendues, a.autres_modes, a.paiements, a.retardataires,
                  a.especes_comptees, a.ecart, a.commentaire, a.statut
             FROM arrete_caisse a JOIN utilisateur u ON u.id = a.utilisateur_id
            WHERE a.ecole_id = $1 AND a.annee_scolaire_id = $2 AND a.deleted_at IS NULL
              AND ($3::uuid IS NULL OR a.utilisateur_id = $3)
              AND ($4::date IS NULL OR a.jour = $4)
            ORDER BY a.jour DESC, u.nom, u.prenom"#,
        ctx.ecole_id.0,
        annee,
        utilisateur,
        jour
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let statut: StatutArrete = r.statut.parse()?;
        let mut message = message_d_arrete(r.ecart, i64::from(r.retardataires));
        if statut == StatutArrete::Valide {
            message.push_str(" Arrêté validé : il ne se modifie plus.");
        }
        v.push(ArreteVue {
            id: ArreteId(r.id),
            version: r.version,
            utilisateur: r.utilisateur,
            jour: r.jour,
            totaux: Totaux {
                especes_recues: r.especes_recues,
                especes_rendues: r.especes_rendues,
                autres_modes: r.autres_modes,
                paiements: r.paiements,
                retardataires: r.retardataires,
            },
            especes_comptees: r.especes_comptees,
            ecart: r.ecart,
            commentaire: r.commentaire,
            statut,
            message,
        });
    }
    Ok(v)
}

/// Sa propre caisse à un jour : ce que disent les reçus pas encore arrêtés, et son arrêté
/// du jour s'il existe.
pub async fn caisse_du_jour(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    jour: Date,
) -> Result<Caisse, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("caisse.arreter")?;
    let totaux = recus_a_arreter(&mut cx, ctx, ctx.utilisateur_id.0, jour, None).await?;
    let arrete = arretes_de(
        &mut cx,
        ctx,
        annee.0,
        Some(ctx.utilisateur_id.0),
        Some(jour),
    )
    .await?
    .into_iter()
    .next();
    Ok(Caisse {
        jour,
        especes_attendues: totaux.especes_attendues(),
        totaux,
        arrete,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArreteFait {
    pub id: ArreteId,
    pub version: i64,
    pub ecart: i64,
    pub message: String,
}

/// Établit ou corrige son arrêté du jour (brouillon), totaux figés à cet instant.
pub async fn arreter_caisse(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    jour: Date,
    especes_comptees: i64,
    commentaire: Option<&str>,
) -> Result<ArreteFait, Erreur> {
    let commentaire = commentaire.map(str::trim).filter(|c| !c.is_empty());
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("caisse.arreter")?;
        let dates = annee_ouverte(&mut tx, ctx, annee.0).await?;
        // Entre deux années aussi, la caisse s'arrête le soir (arriérés, réinscriptions).
        let ouverte_le = sqlx::query_scalar!(
            r#"SELECT (created_at AT TIME ZONE 'UTC')::date AS "x!" FROM annee_scolaire WHERE id = $1"#,
            annee.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let premier = premier_jour_de_caisse(dates.debut, ouverte_le, jour, aujourd_hui());
        if jour < premier || jour > dates.fin.max(aujourd_hui()) {
            return Err(Erreur::validation(
                "DATE_HORS_ANNEE",
                "Ce jour ne tombe pas dans l'année scolaire.",
            ));
        }
        verrou(
            &mut tx,
            format!("caisse:{}:{}", ctx.ecole_id.0, ctx.utilisateur_id.0),
        )
        .await?;
        let t = recus_a_arreter(&mut tx, ctx, ctx.utilisateur_id.0, jour, None).await?;
        let ecart = especes_comptees - t.especes_attendues();
        verifier_arrete(especes_comptees, ecart, commentaire.unwrap_or(""))?;
        let existant = sqlx::query!(
            "SELECT id, statut FROM arrete_caisse
              WHERE annee_scolaire_id = $1 AND utilisateur_id = $2 AND jour = $3
                AND deleted_at IS NULL FOR UPDATE",
            annee.0,
            ctx.utilisateur_id.0,
            jour
        )
        .fetch_optional(&mut *tx)
        .await?;
        let (id, version) = match existant {
            Some(a) if a.statut == StatutArrete::Valide.as_str() => {
                return Err(Erreur::metier(
                    "ARRETE_VALIDE",
                    "Cet arrêté est validé : il ne se modifie plus. Les encaissements qui arrivent entrent dans l'arrêté suivant.",
                ));
            }
            Some(a) => {
                let v = sqlx::query_scalar!(
                    "UPDATE arrete_caisse
                        SET especes_recues = $2, especes_rendues = $3, autres_modes = $4,
                            paiements = $5, retardataires = $6, especes_comptees = $7, ecart = $8,
                            commentaire = $9, modifie_par = $10, appareil_id = $11
                      WHERE id = $1 RETURNING version",
                    a.id,
                    t.especes_recues,
                    t.especes_rendues,
                    t.autres_modes,
                    t.paiements,
                    t.retardataires,
                    especes_comptees,
                    ecart,
                    commentaire,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .fetch_one(&mut *tx)
                .await?;
                (a.id, v)
            }
            None => {
                let id = Uuid::now_v7();
                let v = sqlx::query_scalar!(
                    "INSERT INTO arrete_caisse (id, ecole_id, annee_scolaire_id, utilisateur_id, jour,
                                                especes_recues, especes_rendues, autres_modes,
                                                paiements, retardataires, especes_comptees, ecart,
                                                commentaire, modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $4, $14)
                     RETURNING version",
                    id,
                    ctx.ecole_id.0,
                    annee.0,
                    ctx.utilisateur_id.0,
                    jour,
                    t.especes_recues,
                    t.especes_rendues,
                    t.autres_modes,
                    t.paiements,
                    t.retardataires,
                    especes_comptees,
                    ecart,
                    commentaire,
                    ctx.appareil_id.0
                )
                .fetch_one(&mut *tx)
                .await?;
                (id, v)
            }
        };
        tx.commit().await?;
        Ok(ArreteFait {
            id: ArreteId(id),
            version,
            ecart,
            message: message_d_arrete(ecart, i64::from(t.retardataires)),
        })
    })
    .await
}

/// Valide un arrêté : il ne bouge plus, et les paiements (et annulations) qu'il a comptés
/// lui sont rattachés — un encaissement arrivé ensuite entre dans l'arrêté suivant, une
/// seule fois. Si la caisse a changé depuis le brouillon : `ARRETE_A_REFAIRE`.
pub async fn valider_arrete(
    pool: &PgPool,
    ctx: &Contexte,
    arrete: ArreteId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("caisse.valider")?;
        let a = sqlx::query!(
            "SELECT annee_scolaire_id, utilisateur_id, jour, statut, version, especes_recues,
                    especes_rendues, autres_modes, paiements, retardataires
               FROM arrete_caisse WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            arrete.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "arrêté de caisse",
        })?;
        // Le verrou de la caisse d'abord (comme `arreter_caisse`), puis l'arrêté.
        verrou(
            &mut tx,
            format!("caisse:{}:{}", ctx.ecole_id.0, a.utilisateur_id),
        )
        .await?;
        let v = sqlx::query_scalar!(
            "SELECT version FROM arrete_caisse WHERE id = $1 FOR UPDATE",
            arrete.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if v != version || a.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        if a.statut == StatutArrete::Valide.as_str() {
            return Err(Erreur::metier(
                "ARRETE_VALIDE",
                "Cet arrêté est déjà validé.",
            ));
        }
        annee_ouverte(&mut tx, ctx, a.annee_scolaire_id).await?;
        let t = recus_a_arreter(
            &mut tx,
            ctx,
            a.utilisateur_id,
            a.jour,
            Some(arrete.0),
        )
        .await?;
        let attendu = Totaux {
            especes_recues: a.especes_recues,
            especes_rendues: a.especes_rendues,
            autres_modes: a.autres_modes,
            paiements: a.paiements,
            retardataires: a.retardataires,
        };
        if t != attendu {
            return Err(Erreur::conflit(
                "ARRETE_A_REFAIRE",
                "La caisse a changé depuis cet arrêté (un encaissement ou une annulation) : le refaire avant de le valider.",
            ));
        }
        sqlx::query!(
            "UPDATE arrete_caisse SET statut = 'valide', valide_par = $2, valide_le = now(),
                                      modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            arrete.0,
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

/// Les arrêtés de l'année : tous pour qui valide, les siens sinon.
pub async fn arretes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<ArreteVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let qui = if d.exiger("caisse.valider").is_ok() {
        None
    } else {
        d.exiger("caisse.arreter")?;
        Some(ctx.utilisateur_id.0)
    };
    arretes_de(&mut cx, ctx, annee.0, qui, None).await
}
