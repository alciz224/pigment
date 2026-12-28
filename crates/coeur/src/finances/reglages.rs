//! Les réglages d'argent tels que l'écran « Frais et tarifs » les pose (B39, D-098) : sans code à
//! choisir, un montant et ses dates d'un seul geste, pour plusieurs niveaux à la fois, et jamais
//! par-dessus ce qu'un autre poste vient de changer.

use domaine::enums::{CategorieFrais, Consequence, ModeReduction};
use domaine::finances::{
    Echeance, Modele, proposer, reajuster, verifier_echeancier, verifier_politique, verifier_tarif,
    verifier_valeur,
};
use domaine::id::{AnneeScolaireId, PolitiqueId, TarifId, TypeFraisId, TypeReductionId};
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    TarifLu, ecrire_echeances, periodes_du_tarif, portee_connue, tarif_verrouille, verrou, vide,
};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::gnf;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

pub const PARAMETRER: &str = "finance.parametrer";

/// Un nom devient un code interne, que l'école ne voit jamais ; un code déjà pris reçoit un
/// numéro.
fn code_libre(libelle: &str, pris: &[String]) -> String {
    let brut: String = cle_de_comparaison(libelle)
        .to_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let mut code: String = brut
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .take(16)
        .collect();
    if code.is_empty() {
        code = "FRAIS".into();
    }
    let mut essai = code.clone();
    let mut n = 2;
    while pris.contains(&essai) {
        essai = format!("{code}_{n}");
        n += 1;
    }
    essai
}

/// Ce que l'école a déjà déclaré, sous un nom.
struct Nomme {
    id: Uuid,
    code: String,
    libelle: String,
    actif: bool,
}

/// Le même nom, actif : refusé (on ne saurait plus lequel choisir). Retiré : rendu, pour le
/// remettre au lieu d'en créer un second.
fn chercher_nom<'a>(
    deja: &'a [Nomme],
    libelle: &Texte,
    sauf: Option<Uuid>,
    code: &'static str,
) -> Result<Option<&'a Nomme>, Erreur> {
    let cle = cle_de_comparaison(libelle.as_str());
    let meme = |n: &&Nomme| Some(n.id) != sauf && cle_de_comparaison(&n.libelle) == cle;
    if let Some(n) = deja.iter().filter(|n| n.actif).find(meme) {
        return Err(Erreur::metier(
            code,
            format!(
                "« {} » existe déjà : le modifier, ou choisir un autre nom.",
                n.libelle
            ),
        ));
    }
    Ok(deja.iter().find(meme))
}

// --- Types de frais (D60) ----------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheFrais {
    pub libelle: String,
    pub categorie: CategorieFrais,
    pub obligatoire: bool,
}

/// Ce qui a été enregistré ; `remis` : un frais retiré portait ce nom, c'est lui qui revient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enregistre<T> {
    pub id: T,
    pub remis: bool,
}

async fn frais_declares(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Nomme>, Erreur> {
    verrou(cx, format!("types_frais:{}", ctx.ecole_id.0)).await?;
    Ok(sqlx::query_as!(
        Nomme,
        "SELECT id, code, libelle, actif FROM type_frais
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY libelle, id FOR UPDATE",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// Déclare un frais par son nom.
pub async fn ajouter_frais(
    pool: &PgPool,
    ctx: &Contexte,
    f: &FicheFrais,
) -> Result<Enregistre<TypeFraisId>, Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = frais_declares(&mut tx, ctx).await?;
        let ancien =
            chercher_nom(&deja, &libelle, None, "FRAIS_MEME_NOM")?.map(|n| (n.id, n.code.clone()));
        let remis = ancien.is_some();
        let (id, code) = ancien.unwrap_or_else(|| {
            let pris: Vec<String> = deja.iter().map(|n| n.code.clone()).collect();
            (Uuid::now_v7(), code_libre(libelle.as_str(), &pris))
        });
        sqlx::query!(
            "INSERT INTO type_frais (id, ecole_id, code, libelle, categorie, obligatoire,
                                     modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (id) DO UPDATE SET libelle = EXCLUDED.libelle, categorie = EXCLUDED.categorie,
                    obligatoire = EXCLUDED.obligatoire, actif = true,
                    modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id",
            id,
            ctx.ecole_id.0,
            code,
            libelle.as_str(),
            f.categorie.as_str(),
            f.obligatoire,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Enregistre {
            id: TypeFraisId(id),
            remis,
        })
    })
    .await
}

/// Change le nom, le genre ou à qui on le demande. Ce que les élèves doivent déjà ne change pas.
pub async fn modifier_frais(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeFraisId,
    version: i64,
    f: &FicheFrais,
) -> Result<(), Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = frais_declares(&mut tx, ctx).await?;
        if !deja.iter().any(|n| n.id == id.0) {
            return Err(Erreur::Introuvable { entite: "frais" });
        }
        chercher_nom(&deja, &libelle, Some(id.0), "FRAIS_MEME_NOM")?;
        let n = sqlx::query!(
            "UPDATE type_frais SET libelle = $4, categorie = $5, obligatoire = $6,
                                   modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND actif AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            libelle.as_str(),
            f.categorie.as_str(),
            f.obligatoire,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Retire un frais (`actif` faux) ou le remet. Rien ne s'efface : les élèves qui le doivent
/// continuent à le devoir.
pub async fn activer_frais(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeFraisId,
    version: i64,
    actif: bool,
) -> Result<String, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = frais_declares(&mut tx, ctx).await?;
        let Some(n) = deja.iter().find(|n| n.id == id.0) else {
            return Err(Erreur::Introuvable { entite: "frais" });
        };
        if actif {
            let nom = Texte::nouveau("libellé", &n.libelle)?;
            chercher_nom(&deja, &nom, Some(id.0), "FRAIS_MEME_NOM")?;
        }
        let fait = sqlx::query!(
            "UPDATE type_frais SET actif = $4, modifie_par = $5, appareil_id = $6
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            actif,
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
        Ok(n.libelle.clone())
    })
    .await
}

// --- Montants et dates (D61, D62) ----------------------------------------------------------------

/// Un cycle, un niveau, ou aucun des deux : toute l'école.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pour {
    pub cycle: Option<String>,
    pub niveau: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Montant {
    pub montant: i64,
    /// Vide : aucune date, à payer avant la fin de l'année (D-032, point 1).
    pub echeances: Vec<Echeance>,
}

fn verifier_dates(m: &Montant, l: &TarifLu) -> Result<(), Erreur> {
    if m.echeances.is_empty() {
        return Ok(());
    }
    let somme = m
        .echeances
        .iter()
        .try_fold(0_i64, |t, e| t.checked_add(e.montant))
        .unwrap_or(i64::MAX);
    if somme != m.montant && m.echeances.iter().all(|e| e.montant > 0) {
        let ecart = gnf((m.montant - somme).abs());
        return Err(Erreur::validation(
            "ECHEANCIER_INCOMPLET",
            format!(
                "Les dates font {} au lieu de {} : il y a {ecart} {}.",
                gnf(somme),
                gnf(m.montant),
                if somme > m.montant {
                    "en trop"
                } else {
                    "à ajouter"
                }
            ),
        ));
    }
    verifier_echeancier(m.montant, &m.echeances, l.dates.debut, l.dates.fin)?;
    Ok(())
}

/// Pose le même montant et les mêmes dates pour chaque portée demandée, tout ou rien. Une portée
/// qui a déjà son montant est refusée : on le modifie, on ne l'écrase pas.
pub async fn poser_montants(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    frais: TypeFraisId,
    pour: &[Pour],
    m: &Montant,
) -> Result<(), Erreur> {
    if pour.is_empty() {
        return Err(Erreur::validation(
            "PORTEE_VIDE",
            "Choisir pour qui est ce montant : toute l'école, un cycle ou des niveaux.",
        ));
    }
    for p in pour {
        verifier_tarif(
            m.montant,
            vide(&p.cycle).is_some(),
            vide(&p.niveau).is_some(),
        )?;
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let dates = annee_ouverte(&mut tx, ctx, annee.0).await?;
        // Le même verrou que l'ajout et le retrait d'un frais : un montant ne se pose pas sur un
        // frais qu'on retire, et deux postes ne chiffrent pas la même portée.
        frais_declares(&mut tx, ctx)
            .await?
            .iter()
            .find(|f| f.id == frais.0 && f.actif)
            .ok_or_else(Erreur::modifiee_entre_temps)?;
        let lu = TarifLu {
            annee: annee.0,
            montant: m.montant,
            cycle: None,
            niveau: None,
            dates,
        };
        verifier_dates(m, &lu)?;
        for p in pour {
            let (cycle, niveau) = portee_connue(&mut tx, vide(&p.cycle), vide(&p.niveau)).await?;
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO tarif (id, ecole_id, annee_scolaire_id, type_frais_id, cycle_id,
                                    niveau_id, montant, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                id,
                ctx.ecole_id.0,
                annee.0,
                frais.0,
                cycle,
                niveau,
                m.montant,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            if !m.echeances.is_empty() {
                ecrire_echeances(&mut tx, ctx, annee.0, id, &m.echeances).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Change le montant et les dates d'un tarif. Les frais déjà créés gardent les leurs (D61).
pub async fn changer_montant(
    pool: &PgPool,
    ctx: &Contexte,
    tarif: TarifId,
    version: i64,
    m: &Montant,
) -> Result<(), Erreur> {
    verifier_tarif(m.montant, false, false)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let lu = tarif_verrouille(&mut tx, ctx, tarif, Some(version)).await?;
        verifier_dates(m, &lu)?;
        ecrire_echeances(&mut tx, ctx, lu.annee, tarif.0, &m.echeances).await?;
        sqlx::query!(
            "UPDATE tarif SET montant = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
            tarif.0,
            m.montant,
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

/// De quoi partir : un modèle de dates, ou les dates déjà à l'écran à mettre au nouveau montant.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Partir {
    Modele(Modele),
    Dates(Vec<Echeance>),
}

/// Les dates proposées pour un montant ; rien n'est écrit.
pub async fn proposer_dates(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    pour: &Pour,
    montant: i64,
    partir: &Partir,
) -> Result<Vec<Echeance>, Erreur> {
    verifier_tarif(montant, false, false)?;
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
    let dates = annee_ouverte(&mut tx, ctx, annee.0).await?;
    let v = match partir {
        Partir::Dates(d) => reajuster(d, montant)?,
        Partir::Modele(modele) => {
            let (cycle, niveau) =
                portee_connue(&mut tx, vide(&pour.cycle), vide(&pour.niveau)).await?;
            let lu = TarifLu {
                annee: annee.0,
                montant,
                cycle,
                niveau,
                dates,
            };
            let periodes = periodes_du_tarif(&mut tx, &lu).await?;
            proposer(modele, montant, lu.dates.debut, lu.dates.fin, &periodes)?
        }
    };
    tx.rollback().await?;
    Ok(v)
}

// --- Types de réduction (D64) ---------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheReduction {
    pub libelle: String,
    pub mode: ModeReduction,
    pub valeur: Option<i64>,
}

async fn reductions_declarees(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Nomme>, Erreur> {
    verrou(cx, format!("types_reduction:{}", ctx.ecole_id.0)).await?;
    Ok(sqlx::query_as!(
        Nomme,
        "SELECT id, code, libelle, actif FROM type_reduction
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY libelle, id FOR UPDATE",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// Déclare une réduction (`fiche` seule) ou corrige celle qu'on a sous les yeux. Celles déjà
/// accordées gardent leur montant.
pub async fn enregistrer_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    existante: Option<(TypeReductionId, i64)>,
    f: &FicheReduction,
) -> Result<Enregistre<TypeReductionId>, Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    if let Some(v) = f.valeur {
        verifier_valeur(f.mode == ModeReduction::Pourcentage, v)?;
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = reductions_declarees(&mut tx, ctx).await?;
        let sauf = existante.map(|(id, _)| id.0);
        let ancienne = chercher_nom(&deja, &libelle, sauf, "REDUCTION_MEME_NOM")?;
        let (id, remis) = match (existante, ancienne) {
            (Some((id, version)), _) => {
                let n = sqlx::query!(
                    "UPDATE type_reduction SET libelle = $4, mode = $5, valeur_defaut = $6,
                                               modifie_par = $7, appareil_id = $8
                      WHERE id = $1 AND ecole_id = $2 AND version = $3 AND actif
                        AND deleted_at IS NULL",
                    id.0,
                    ctx.ecole_id.0,
                    version,
                    libelle.as_str(),
                    f.mode.as_str(),
                    f.valeur,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?
                .rows_affected();
                if n == 0 {
                    return Err(Erreur::modifiee_entre_temps());
                }
                (id.0, false)
            }
            (None, a) => {
                let remis = a.is_some();
                let pris: Vec<String> = deja.iter().map(|n| n.code.clone()).collect();
                let (id, code) = a.map_or_else(
                    || (Uuid::now_v7(), code_libre(libelle.as_str(), &pris)),
                    |n| (n.id, n.code.clone()),
                );
                sqlx::query!(
                    "INSERT INTO type_reduction (id, ecole_id, code, libelle, mode, valeur_defaut,
                                                 modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT (id) DO UPDATE SET libelle = EXCLUDED.libelle, mode = EXCLUDED.mode,
                            valeur_defaut = EXCLUDED.valeur_defaut, actif = true,
                            modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id",
                    id,
                    ctx.ecole_id.0,
                    code,
                    libelle.as_str(),
                    f.mode.as_str(),
                    f.valeur,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                (id, remis)
            }
        };
        tx.commit().await?;
        Ok(Enregistre {
            id: TypeReductionId(id),
            remis,
        })
    })
    .await
}

/// Retire une réduction ; celles accordées restent.
pub async fn retirer_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeReductionId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let n = sqlx::query!(
            "UPDATE type_reduction SET actif = false, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND actif AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- En cas d'impayé (D68) --------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheRegle {
    pub jours: i32,
    /// Vide : dès le premier franc.
    pub minimum: Option<i64>,
}

/// Ajoute une règle. La même conséquence pour le même frais n'en a qu'une : on la modifie. Une
/// règle retirée reprend sa place.
pub async fn ajouter_regle(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    consequence: Consequence,
    frais: Option<TypeFraisId>,
    f: &FicheRegle,
) -> Result<(), Erreur> {
    verifier_politique(f.jours, f.minimum)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        if let Some(t) = frais {
            frais_declares(&mut tx, ctx)
                .await?
                .iter()
                .find(|x| x.id == t.0 && x.actif)
                .ok_or_else(Erreur::modifiee_entre_temps)?;
        }
        let n = sqlx::query!(
            "INSERT INTO politique_impaye (id, ecole_id, annee_scolaire_id, type_frais_id, consequence,
                                           jours_apres_echeance, montant_minimum, modifie_par,
                                           appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (ecole_id, annee_scolaire_id, consequence, type_frais_id)
                WHERE deleted_at IS NULL
             DO UPDATE SET jours_apres_echeance = EXCLUDED.jours_apres_echeance,
                           montant_minimum = EXCLUDED.montant_minimum, actif = true,
                           modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id
                     WHERE NOT politique_impaye.actif",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee.0,
            frais.map(|t| t.0),
            consequence.as_str(),
            f.jours,
            f.minimum,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::metier(
                "REGLE_DEJA_POSEE",
                "Cette règle existe déjà : la modifier dans la liste.",
            ));
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Change le délai et le montant à partir desquels une règle s'applique.
pub async fn changer_regle(
    pool: &PgPool,
    ctx: &Contexte,
    regle: PolitiqueId,
    version: i64,
    f: &FicheRegle,
) -> Result<(), Erreur> {
    verifier_politique(f.jours, f.minimum)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let annee = sqlx::query_scalar!(
            "UPDATE politique_impaye SET jours_apres_echeance = $4, montant_minimum = $5,
                                         modifie_par = $6, appareil_id = $7
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND actif AND deleted_at IS NULL
              RETURNING annee_scolaire_id",
            regle.0,
            ctx.ecole_id.0,
            version,
            f.jours,
            f.minimum,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_nom_donne_un_code_libre() {
        assert_eq!(code_libre("Scolarité", &[]), "SCOLARITE");
        assert_eq!(
            code_libre("Tenue de sport — filles", &[]),
            "TENUE_DE_SPORT_F"
        );
        assert_eq!(
            code_libre("Cantine", &["CANTINE".into(), "CANTINE_2".into()]),
            "CANTINE_3"
        );
        assert_eq!(code_libre("…", &[]), "FRAIS");
    }
}
