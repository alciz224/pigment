//! Lectures de F2 : le compte d'un élève, les frais manquants, les fratries, les types de
//! réduction. Rien n'est stocké : tout se calcule à la lecture (D63).

use std::collections::BTreeMap;

use domaine::enums::{CategorieFrais, ModeReduction, StatutFrais, StatutReduction};
use domaine::finances::{Echeance, EcheanceRemplie, impaye, remplir, restant_du};
use domaine::id::{
    AnneeScolaireId, EcoleId, EleveId, FraisId, InscriptionId, ReductionId, TuteurId,
    TypeReductionId,
};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::lecture::exiger_lecture;
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReductionVue {
    pub id: ReductionId,
    pub version: i64,
    pub type_reduction: String,
    pub libelle: String,
    pub mode: ModeReduction,
    pub valeur: i64,
    pub montant: i64,
    pub motif: String,
    pub statut: StatutReduction,
    pub motif_annulation: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LigneCompte {
    pub id: FraisId,
    pub version: i64,
    /// L'inscription qui porte le frais (celle d'origine après un changement de classe).
    pub inscription: InscriptionId,
    pub type_frais: String,
    pub libelle: String,
    pub categorie: CategorieFrais,
    pub statut: StatutFrais,
    pub motif_annulation: Option<String>,
    pub montant_initial: i64,
    pub reductions: Vec<ReductionVue>,
    /// Réductions actives.
    pub total_reductions: i64,
    pub verse: i64,
    pub restant: i64,
    /// Sans échéancier : une échéance unique à la fin de l'année (D-032 point 1).
    pub sans_echeancier: bool,
    pub echeances: Vec<EcheanceRemplie>,
    /// Ce qui est en retard à la date demandée.
    pub impaye: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Compte {
    pub inscription: InscriptionId,
    pub le: Date,
    pub frais: Vec<LigneCompte>,
    /// Totaux des frais actifs.
    pub du: i64,
    pub reductions: i64,
    pub verse: i64,
    pub restant: i64,
    pub impaye: i64,
}

/// Le compte d'un élève à une date, sur toute sa chaîne d'inscriptions de l'année (D63) ;
/// les frais annulés y figurent, avec leur motif, hors des totaux.
pub async fn compte(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    le: Date,
) -> Result<Compte, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("reduction.accorder").is_err() {
        exiger_lecture(&mut cx, ctx).await?;
    }
    let i = sqlx::query!(
        "SELECT i.eleve_id, i.annee_scolaire_id, a.date_fin
           FROM inscription i JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
          WHERE i.id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| Erreur::validation("INSCRIPTION_INCONNUE", "Cette inscription n'existe pas."))?;
    compte_de(
        &mut cx,
        ctx.ecole_id,
        inscription,
        i.eleve_id,
        i.annee_scolaire_id,
        i.date_fin,
        le,
    )
    .await
}

/// Le compte d'un élève pour une année, sans contrôle de droits (impayés, blocages).
pub(crate) async fn compte_de(
    cx: &mut PgConnection,
    ecole: EcoleId,
    inscription: InscriptionId,
    eleve: Uuid,
    annee: Uuid,
    fin_annee: Date,
    le: Date,
) -> Result<Compte, Erreur> {
    let lignes = sqlx::query!(
        "SELECT f.id, f.version, f.inscription_id, t.code, t.libelle, t.categorie, f.statut,
                f.motif_annulation, f.montant_initial
           FROM frais_du f JOIN type_frais t ON t.id = f.type_frais_id
          WHERE f.ecole_id = $1 AND f.eleve_id = $2 AND f.annee_scolaire_id = $3
            AND f.deleted_at IS NULL
          ORDER BY f.statut, t.libelle, f.created_at",
        ecole.0,
        eleve,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut c = Compte {
        inscription,
        le,
        frais: Vec::new(),
        du: 0,
        reductions: 0,
        verse: 0,
        restant: 0,
        impaye: 0,
    };
    for f in lignes {
        let reductions = reductions_de(&mut *cx, f.id).await?;
        let total_reductions: i64 = reductions
            .iter()
            .filter(|r| r.statut == StatutReduction::Active)
            .map(|r| r.montant)
            .sum();
        let verse = super::eleves::verse_sur(&mut *cx, f.id).await?;
        let mut echeances = sqlx::query_as!(
            Echeance,
            "SELECT libelle, date_limite, montant FROM echeance_eleve
              WHERE frais_du_id = $1 AND deleted_at IS NULL ORDER BY date_limite",
            f.id
        )
        .fetch_all(&mut *cx)
        .await?;
        let sans_echeancier = echeances.is_empty();
        let du = f.montant_initial - total_reductions;
        if sans_echeancier && du > 0 {
            echeances.push(Echeance {
                libelle: "Fin d'année".into(),
                date_limite: fin_annee,
                montant: du,
            });
        }
        let remplies = remplir(&echeances, verse, le);
        let statut: StatutFrais = f.statut.parse()?;
        let ligne = LigneCompte {
            id: FraisId(f.id),
            version: f.version,
            inscription: InscriptionId(f.inscription_id),
            type_frais: f.code,
            libelle: f.libelle,
            categorie: f.categorie.parse()?,
            statut,
            motif_annulation: f.motif_annulation,
            montant_initial: f.montant_initial,
            total_reductions,
            verse,
            restant: restant_du(f.montant_initial, total_reductions, verse),
            sans_echeancier,
            impaye: impaye(&remplies, le),
            echeances: remplies,
            reductions,
        };
        if statut == StatutFrais::Actif {
            c.du += ligne.montant_initial;
            c.reductions += ligne.total_reductions;
            c.verse += ligne.verse;
            c.restant += ligne.restant;
            c.impaye += ligne.impaye;
        }
        c.frais.push(ligne);
    }
    Ok(c)
}

async fn reductions_de(cx: &mut PgConnection, frais: Uuid) -> Result<Vec<ReductionVue>, Erreur> {
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT r.id, r.version, t.code, t.libelle, r.mode, r.valeur, r.montant, r.motif,
                r.statut, r.motif_annulation
           FROM reduction r JOIN type_reduction t ON t.id = r.type_reduction_id
          WHERE r.frais_du_id = $1 AND r.deleted_at IS NULL
          ORDER BY r.created_at",
        frais
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.push(ReductionVue {
            id: ReductionId(r.id),
            version: r.version,
            type_reduction: r.code,
            libelle: r.libelle,
            mode: r.mode.parse()?,
            valeur: r.valeur,
            montant: r.montant,
            motif: r.motif,
            statut: r.statut.parse()?,
            motif_annulation: r.motif_annulation,
        });
    }
    Ok(v)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisManquant {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub type_frais: String,
    /// « Scolarité », pour une phrase.
    pub libelle: String,
}

/// Les élèves en cours qui n'ont pas un frais obligatoire que leur tarif prévoit (tarif
/// posé après l'inscription) ; un frais annulé par l'école n'est pas « manquant ».
pub async fn frais_manquants(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<FraisManquant>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("frais.gerer")?;
    Ok(sqlx::query!(
        "SELECT i.id, e.nom, e.prenom, t.code, t.libelle
           FROM inscription i
           JOIN eleve e ON e.id = i.eleve_id
           JOIN type_frais t ON t.ecole_id = i.ecole_id AND t.actif AND t.obligatoire
                            AND t.deleted_at IS NULL
          WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
            AND i.deleted_at IS NULL
            AND frais_demande_a(t.id, t.categorie, i.ecole_id, i.eleve_id, i.annee_scolaire_id)
            AND EXISTS (SELECT 1 FROM tarif r
                         WHERE r.annee_scolaire_id = i.annee_scolaire_id AND r.type_frais_id = t.id
                           AND r.deleted_at IS NULL
                           AND (r.niveau_id = i.niveau_id
                                OR (r.niveau_id IS NULL AND (r.cycle_id = i.cycle_id OR r.cycle_id IS NULL))))
            AND NOT EXISTS (SELECT 1 FROM frais_du f
                             WHERE f.ecole_id = i.ecole_id AND f.eleve_id = i.eleve_id
                               AND f.annee_scolaire_id = i.annee_scolaire_id
                               AND f.type_frais_id = t.id AND f.deleted_at IS NULL)
          ORDER BY e.nom, e.prenom, i.id, t.code",
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| FraisManquant {
        inscription: InscriptionId(r.id),
        nom: r.nom,
        prenom: r.prenom,
        type_frais: r.code,
        libelle: r.libelle,
    })
    .collect())
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Enfant {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom: String,
    pub prenom: String,
    pub niveau: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Fratrie {
    pub tuteur: TuteurId,
    pub nom: String,
    pub prenom: String,
    pub telephone: Option<String>,
    pub enfants: Vec<Enfant>,
}

/// Les tuteurs qui ont au moins deux enfants inscrits cette année : **proposé, jamais
/// appliqué** (D64). Les plus grandes fratries d'abord.
pub async fn fratries(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<Fratrie>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("reduction.accorder").is_err() {
        d.exiger("frais.gerer")?;
    }
    let lignes = sqlx::query!(
        "SELECT u.id AS tuteur_id, u.nom AS tuteur_nom, u.prenom AS tuteur_prenom, u.telephone,
                i.id AS inscription_id, e.id AS eleve_id, e.nom, e.prenom, n.code AS niveau
           FROM tutelle l
           JOIN tuteur u ON u.id = l.tuteur_id
           JOIN inscription i ON i.id = l.inscription_id
           JOIN eleve e ON e.id = i.eleve_id
           JOIN niveau n ON n.id = i.niveau_id
          WHERE l.ecole_id = $1 AND l.annee_scolaire_id = $2 AND l.deleted_at IS NULL
            AND i.statut = 'inscrit' AND i.deleted_at IS NULL AND u.deleted_at IS NULL
          ORDER BY u.id, e.nom, e.prenom, i.id",
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut par: BTreeMap<Uuid, Fratrie> = BTreeMap::new();
    for r in lignes {
        par.entry(r.tuteur_id)
            .or_insert_with(|| Fratrie {
                tuteur: TuteurId(r.tuteur_id),
                nom: r.tuteur_nom,
                prenom: r.tuteur_prenom,
                telephone: r.telephone,
                enfants: Vec::new(),
            })
            .enfants
            .push(Enfant {
                inscription: InscriptionId(r.inscription_id),
                eleve: EleveId(r.eleve_id),
                nom: r.nom,
                prenom: r.prenom,
                niveau: r.niveau,
            });
    }
    let mut v: Vec<Fratrie> = par.into_values().filter(|f| f.enfants.len() >= 2).collect();
    v.sort_by(|a, b| {
        b.enfants
            .len()
            .cmp(&a.enfants.len())
            .then_with(|| (&a.nom, &a.prenom).cmp(&(&b.nom, &b.prenom)))
    });
    Ok(v)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TypeReductionVue {
    pub id: TypeReductionId,
    pub code: String,
    pub libelle: String,
    pub mode: ModeReduction,
    pub valeur_defaut: Option<i64>,
    pub actif: bool,
}

/// Les types de réduction de l'école, actifs d'abord.
pub async fn types_de_reduction(
    pool: &PgPool,
    ctx: &Contexte,
) -> Result<Vec<TypeReductionVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("reduction.accorder").is_err() {
        exiger_lecture(&mut cx, ctx).await?;
    }
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT id, code, libelle, mode, valeur_defaut, actif FROM type_reduction
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY actif DESC, libelle, code",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.push(TypeReductionVue {
            id: TypeReductionId(r.id),
            code: r.code,
            libelle: r.libelle,
            mode: r.mode.parse()?,
            valeur_defaut: r.valeur_defaut,
            actif: r.actif,
        });
    }
    Ok(v)
}
