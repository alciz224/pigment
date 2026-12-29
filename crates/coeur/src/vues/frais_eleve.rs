//! « Frais d'un élève » (B12, D-070) : les frais de l'élève sur toute la chaîne de l'année
//! (D63), leurs réductions (D64, D142) et leur échéancier (D62), avec de quoi agir : ajouter
//! un frais, l'annuler, ajuster l'échéancier, accorder ou retirer une réduction ; la fratrie
//! est proposée, jamais appliquée ; les frais obligatoires manquants se rattrapent (D-032).

use domaine::enums::{CategorieFrais, ModeReduction, StatutFrais, StatutReduction};
use domaine::finances::{Echeance, EtatEcheance};
use domaine::id::{AnneeScolaireId, FraisId, InscriptionId, ReductionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::Date;

use super::jauge::{self, Jauge};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::finances::compte::{compte, frais_manquants, fratries, types_de_reduction};
use crate::finances::eleves::{
    DemandeReduction, DemandeSouscription, accorder_reduction, annuler_frais, annuler_reduction,
    poser_echeancier_eleve, rattraper_frais, souscrire,
};

/// Un élève trouvé : « BAH Aïssatou », « CM2 A · 2026-0001 ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveAFrais {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteFrais {
    pub titre: &'static str,
    pub valeur: String,
    pub detail: String,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReductionLigne {
    pub reduction: ReductionId,
    pub version: i64,
    /// « Fratrie 10 % : −60 000 GNF · deux enfants inscrits ».
    pub texte: String,
    /// « Retirée : erreur ».
    pub annulee: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcheanceLigne {
    pub libelle: String,
    /// « 31/10/2026 », et la date brute pour l'ajustement.
    pub date: String,
    pub date_limite: Date,
    pub montant: String,
    pub valeur: i64,
    /// « Réglée », « 50 000 GNF payés », « En retard », « À venir ».
    pub etat: String,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisLigne {
    pub frais: FraisId,
    pub version: i64,
    pub libelle: String,
    /// « Scolarité », « Tenue »…
    pub categorie: &'static str,
    /// « 600 000 GNF ».
    pub montant: String,
    /// « versé 200 000 GNF · reste 340 000 GNF ».
    pub resume: String,
    /// Ce qui est versé, réductions déduites ; vide : rien à payer, ou frais annulé.
    pub paye: Option<Jauge>,
    pub reductions: Vec<ReductionLigne>,
    pub echeances: Vec<EcheanceLigne>,
    /// « Dû en une fois, le 30/06/2027 (pas d'échéancier). »
    pub sans_echeancier: Option<String>,
    /// « Les échéances doivent faire 540 000 GNF en tout. »
    pub cible: String,
    /// « Annulé : changement d'école de l'aîné ».
    pub annule: Option<String>,
    pub peut_annuler: bool,
    /// Pourquoi l'annulation n'est pas proposée (déjà payé).
    pub annulation_impossible: Option<String>,
    pub peut_reduire: bool,
    pub peut_echeancier: bool,
}

/// Un frais que l'on peut ajouter : « Cantine · 150 000 GNF ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisAAjouter {
    pub code: String,
    pub libelle: String,
}

/// Un type de réduction : « Fratrie · 10 % », « Bourse · 100 000 GNF ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TypeReductionChoix {
    pub code: String,
    pub libelle: String,
    /// « % » ou « GNF ».
    pub unite: &'static str,
    pub valeur_defaut: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisEleve {
    pub titre: String,
    /// Les frais obligatoires qui manquent dans l'école (tarif posé après les inscriptions).
    pub manquants: Option<String>,
    pub inscription: Option<InscriptionId>,
    /// « BAH Aïssatou ».
    pub eleve: Option<String>,
    /// « CM2 A · 2026-0001 · inscrite le 01/10/2026 ».
    pub detail: Option<String>,
    pub cartes: Vec<CarteFrais>,
    pub frais: Vec<FraisLigne>,
    pub a_ajouter: Vec<FraisAAjouter>,
    pub types_reduction: Vec<TypeReductionChoix>,
    /// Proposé, jamais appliqué (D64).
    pub fratrie: Option<String>,
    pub peut_gerer: bool,
    pub peut_reduire: bool,
    pub peut_encaisser: bool,
    pub vide: Option<String>,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

pub(crate) fn categorie(c: CategorieFrais) -> &'static str {
    match c {
        CategorieFrais::Scolarite => "Scolarité",
        CategorieFrais::Inscription => "Inscription",
        CategorieFrais::Reinscription => "Réinscription",
        CategorieFrais::Examen => "Examen",
        CategorieFrais::Tenue => "Tenue",
        CategorieFrais::Cantine => "Cantine",
        CategorieFrais::Transport => "Transport",
        CategorieFrais::Fournitures => "Fournitures",
        CategorieFrais::Activite => "Activité",
        CategorieFrais::Autre => "Autre",
    }
}

fn exiger(d: &droits::Droits) -> Result<(), Erreur> {
    if d.exiger("frais.gerer").is_ok() || d.exiger("reduction.accorder").is_ok() {
        Ok(())
    } else {
        Err(Erreur::interdit("frais.gerer"))
    }
}

/// Les élèves de l'année de travail dont le nom (sans accents) ou le matricule correspond.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveAFrais>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger(&droits::de(&mut cx, ctx).await?)?;
    let cle = cle_de_comparaison(texte);
    let brut = texte.trim();
    if cle.is_empty() {
        return Ok(Vec::new());
    }
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, c.nom AS "classe?",
                  n.libelle AS "niveau!", m.matricule AS "matricule?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND (e.nom_recherche LIKE '%' || $3 || '%' OR lower(m.matricule) = lower($4))
            ORDER BY e.nom_recherche
            LIMIT 8"#,
        ctx.ecole_id.0,
        annee.0,
        cle,
        brut
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| EleveAFrais {
        inscription: InscriptionId(r.id),
        nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
        detail: [Some(r.classe.unwrap_or(r.niveau)), r.matricule]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
    })
    .collect())
}

/// Les frais d'un élève, tout prêts ; sans élève, la page d'accueil (chercher). `frais.gerer`
/// ou `reduction.accorder`.
pub async fn frais_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: Option<InscriptionId>,
    le: Date,
) -> Result<FraisEleve, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    exiger(&d)?;
    let peut_gerer = d.exiger("frais.gerer").is_ok();
    let peut_reduire = d.exiger("reduction.accorder").is_ok();
    let peut_encaisser = d.exiger("paiement.encaisser").is_ok();
    let mut v = FraisEleve {
        titre: "Frais d'un élève".into(),
        manquants: None,
        inscription,
        eleve: None,
        detail: None,
        cartes: Vec::new(),
        frais: Vec::new(),
        a_ajouter: Vec::new(),
        types_reduction: Vec::new(),
        fratrie: None,
        peut_gerer,
        peut_reduire,
        peut_encaisser,
        vide: None,
        fait: None,
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        v.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(v);
    };
    drop(cx);
    if peut_gerer {
        let m = frais_manquants(pool, ctx, annee).await?;
        if !m.is_empty() {
            let eleves = m
                .iter()
                .map(|x| x.inscription)
                .collect::<std::collections::BTreeSet<_>>()
                .len() as i64;
            v.manquants = Some(format!(
                "{} {} {} : leur tarif a été fixé après l'inscription. Un frais annulé par l'école n'est pas recréé.",
                nombre(m.len() as i64),
                if m.len() > 1 {
                    "frais obligatoires manquent"
                } else {
                    "frais obligatoire manque"
                },
                if eleves > 1 {
                    format!("à {} élèves", nombre(eleves))
                } else {
                    "à 1 élève".into()
                }
            ));
        }
    }
    let Some(inscription) = inscription else {
        v.vide =
            Some("Chercher un élève pour voir ses frais, ses réductions et son échéancier.".into());
        return Ok(v);
    };
    let mut cx = pool.acquire().await?;
    let e = sqlx::query!(
        r#"SELECT i.eleve_id, i.annee_scolaire_id, e.nom, e.prenom, i.suffixe_homonyme,
                  e.sexe, c.nom AS "classe?", n.libelle AS "niveau!", m.matricule AS "matricule?",
                  i.date_entree, y.date_fin, i.statut
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN niveau n ON n.id = i.niveau_id
             JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL"#,
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| Erreur::validation("INSCRIPTION_INCONNUE", "Cette inscription n'existe pas."))?;
    let nom = nom_affiche(&e.nom, &e.prenom, e.suffixe_homonyme);
    let feminin = e.sexe.parse::<domaine::enums::Sexe>()? == domaine::enums::Sexe::Feminin;
    v.titre = format!("Frais de {nom}");
    v.detail = Some(
        [
            Some(e.classe.clone().unwrap_or_else(|| e.niveau.clone())),
            e.matricule.clone(),
            Some(format!(
                "inscrit{} le {}",
                if feminin { "e" } else { "" },
                date_fr(e.date_entree)
            )),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · "),
    );
    v.eleve = Some(nom.clone());
    drop(cx);

    let c = compte(pool, ctx, inscription, le).await?;
    v.cartes = vec![
        CarteFrais {
            titre: "Dû",
            valeur: gnf(c.du),
            detail: {
                let n = c
                    .frais
                    .iter()
                    .filter(|f| f.statut == StatutFrais::Actif)
                    .count();
                format!(
                    "{} {}",
                    nombre(n as i64),
                    if n > 1 { "frais actifs" } else { "frais actif" }
                )
            },
            ton: "neutre",
        },
        CarteFrais {
            titre: "Réductions",
            valeur: gnf(c.reductions),
            detail: if c.reductions > 0 {
                "déjà déduites".into()
            } else {
                "aucune".into()
            },
            ton: "neutre",
        },
        CarteFrais {
            titre: "Versé",
            valeur: gnf(c.verse),
            detail: "reçus valides".into(),
            ton: "bon",
        },
        CarteFrais {
            titre: "Reste à payer",
            valeur: gnf(c.restant),
            detail: if c.impaye > 0 {
                format!("dont {} en retard", gnf(c.impaye))
            } else if c.restant == 0 {
                "tout est réglé".into()
            } else {
                "rien en retard".into()
            },
            ton: if c.impaye > 0 {
                "attention"
            } else if c.restant == 0 {
                "bon"
            } else {
                "neutre"
            },
        },
    ];
    for f in &c.frais {
        let actif = f.statut == StatutFrais::Actif;
        let reductions = f
            .reductions
            .iter()
            .map(|r| {
                let valeur = match r.mode {
                    ModeReduction::Pourcentage => format!(" {} %", r.valeur),
                    ModeReduction::Montant => String::new(),
                };
                ReductionLigne {
                    reduction: r.id,
                    version: r.version,
                    texte: format!("{}{valeur} : −{} · {}", r.libelle, gnf(r.montant), r.motif),
                    annulee: (r.statut == StatutReduction::Annulee).then(|| {
                        format!(
                            "Retirée : {}",
                            r.motif_annulation.clone().unwrap_or_default()
                        )
                    }),
                }
            })
            .collect();
        let echeances = if f.sans_echeancier {
            Vec::new()
        } else {
            f.echeances
                .iter()
                .map(|x| {
                    let (etat, ton) = match x.etat {
                        EtatEcheance::Payee => ("Réglée".to_owned(), "bon"),
                        EtatEcheance::Partielle => (format!("{} payés", gnf(x.verse)), "neutre"),
                        EtatEcheance::EnRetard if x.verse > 0 => {
                            (format!("En retard · {} payés", gnf(x.verse)), "attention")
                        }
                        EtatEcheance::EnRetard => ("En retard".to_owned(), "attention"),
                        EtatEcheance::AVenir => ("À venir".to_owned(), "neutre"),
                    };
                    EcheanceLigne {
                        libelle: x.libelle.clone(),
                        date: date_fr(x.date_limite),
                        date_limite: x.date_limite,
                        montant: gnf(x.montant),
                        valeur: x.montant,
                        etat,
                        ton,
                    }
                })
                .collect()
        };
        let paye = f.verse > 0;
        v.frais.push(FraisLigne {
            frais: f.id,
            version: f.version,
            libelle: f.libelle.clone(),
            categorie: categorie(f.categorie),
            montant: gnf(f.montant_initial),
            resume: {
                let cat = categorie(f.categorie);
                let debut = if cat == f.libelle {
                    String::new()
                } else {
                    format!("{cat} · ")
                };
                if actif {
                    format!("{debut}versé {} · reste {}", gnf(f.verse), gnf(f.restant))
                } else {
                    format!("{debut}hors du compte")
                }
            },
            paye: actif
                .then(|| jauge::paye(f.verse, f.montant_initial - f.total_reductions))
                .flatten(),
            reductions,
            echeances,
            sans_echeancier: (actif && f.sans_echeancier).then(|| {
                format!(
                    "Dû en une fois, le {} (pas d'échéancier).",
                    date_fr(e.date_fin)
                )
            }),
            cible: format!(
                "Les échéances doivent faire {} en tout.",
                gnf(f.montant_initial - f.total_reductions)
            ),
            annule: (!actif).then(|| {
                format!(
                    "Annulé : {}",
                    f.motif_annulation.clone().unwrap_or_default()
                )
            }),
            peut_annuler: peut_gerer && actif && !paye,
            annulation_impossible: (peut_gerer && actif && paye).then(|| {
                "Déjà payé en partie : pour l'annuler, annuler d'abord ses reçus.".to_owned()
            }),
            peut_reduire: peut_reduire && actif && f.restant > 0,
            peut_echeancier: peut_gerer && actif && f.restant > 0,
        });
    }
    if peut_gerer && e.statut == "inscrit" {
        let dus: Vec<&str> = c
            .frais
            .iter()
            .filter(|f| f.statut == StatutFrais::Actif)
            .map(|f| f.type_frais.as_str())
            .collect();
        let mut cx = pool.acquire().await?;
        let niveau_cycle = sqlx::query!(
            "SELECT niveau_id, cycle_id FROM inscription WHERE id = $1",
            inscription.0
        )
        .fetch_one(&mut *cx)
        .await?;
        for t in sqlx::query!(
            r#"SELECT t.code, t.libelle,
                      (SELECT r.montant FROM tarif r
                        WHERE r.annee_scolaire_id = $2 AND r.type_frais_id = t.id
                          AND r.deleted_at IS NULL
                          AND (r.niveau_id = $3
                               OR (r.niveau_id IS NULL AND (r.cycle_id = $4 OR r.cycle_id IS NULL)))
                        ORDER BY r.niveau_id IS NULL, r.cycle_id IS NULL LIMIT 1) AS montant
                 FROM type_frais t
                WHERE t.ecole_id = $1 AND t.actif AND t.deleted_at IS NULL
                ORDER BY t.libelle"#,
            ctx.ecole_id.0,
            e.annee_scolaire_id,
            niveau_cycle.niveau_id,
            niveau_cycle.cycle_id
        )
        .fetch_all(&mut *cx)
        .await?
        {
            if dus.contains(&t.code.as_str()) {
                continue;
            }
            if let Some(m) = t.montant {
                v.a_ajouter.push(FraisAAjouter {
                    code: t.code,
                    libelle: format!("{} · {}", t.libelle, gnf(m)),
                });
            }
        }
    }
    if peut_reduire {
        v.types_reduction = types_de_reduction(pool, ctx)
            .await?
            .into_iter()
            .filter(|t| t.actif)
            .map(|t| {
                let unite = match t.mode {
                    ModeReduction::Pourcentage => "%",
                    ModeReduction::Montant => "GNF",
                };
                TypeReductionChoix {
                    libelle: match t.valeur_defaut {
                        Some(x) if unite == "%" => format!("{} · {x} %", t.libelle),
                        Some(x) => format!("{} · {}", t.libelle, gnf(x)),
                        None => t.libelle.clone(),
                    },
                    code: t.code,
                    unite,
                    valeur_defaut: t.valeur_defaut,
                }
            })
            .collect();
        // La fratrie : proposée, jamais appliquée (D64).
        if let Some(fr) = fratries(pool, ctx, AnneeScolaireId(e.annee_scolaire_id))
            .await?
            .into_iter()
            .find(|f| f.enfants.iter().any(|x| x.eleve.0 == e.eleve_id))
        {
            let autres: Vec<String> = fr
                .enfants
                .iter()
                .filter(|x| x.eleve.0 != e.eleve_id)
                .map(|x| format!("{} ({})", nom_affiche(&x.nom, &x.prenom, None), x.niveau))
                .collect();
            v.fratrie = Some(format!(
                "Fratrie : {} a {} enfants inscrits cette année (aussi {}). Une réduction peut être accordée ; rien n'est appliqué d'office.",
                nom_affiche(&fr.nom, &fr.prenom, None),
                nombre(fr.enfants.len() as i64),
                autres.join(", ")
            ));
        }
    }
    if v.frais.is_empty() {
        v.vide = Some(format!(
            "{nom} ne doit rien cette année : aucun tarif ne s'applique encore."
        ));
    }
    Ok(v)
}

async fn relire(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    le: Date,
    fait: String,
) -> Result<FraisEleve, Erreur> {
    let mut v = frais_eleve(pool, ctx, Some(inscription), le).await?;
    v.fait = Some(fait);
    Ok(v)
}

/// Ajoute un frais (cantine, transport…). `frais.gerer`.
pub async fn ajouter(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    type_frais: &str,
    montant: Option<i64>,
    le: Date,
) -> Result<FraisEleve, Erreur> {
    souscrire(
        pool,
        ctx,
        &DemandeSouscription {
            inscription,
            type_frais: type_frais.to_owned(),
            montant,
        },
    )
    .await?;
    relire(pool, ctx, inscription, le, "Frais ajouté.".into()).await
}

/// Annule un frais, avec son motif. `frais.gerer`.
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    frais: FraisId,
    version: i64,
    motif: &str,
    le: Date,
) -> Result<FraisEleve, Erreur> {
    annuler_frais(pool, ctx, frais, version, motif).await?;
    relire(
        pool,
        ctx,
        inscription,
        le,
        "Frais annulé ; il reste lisible.".into(),
    )
    .await
}

/// Remplace l'échéancier de l'élève pour ce frais (facilité de paiement, D62). `frais.gerer`.
pub async fn echeancier(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    frais: FraisId,
    version: i64,
    echeances: &[Echeance],
    le: Date,
) -> Result<FraisEleve, Erreur> {
    poser_echeancier_eleve(pool, ctx, frais, version, echeances).await?;
    relire(
        pool,
        ctx,
        inscription,
        le,
        format!(
            "Échéancier ajusté : {}.",
            if echeances.len() > 1 {
                format!("{} échéances", nombre(echeances.len() as i64))
            } else {
                "une échéance".into()
            }
        ),
    )
    .await
}

/// Accorde une réduction, avec son motif. `reduction.accorder`.
pub async fn reduire(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    demande: &DemandeReduction,
    le: Date,
) -> Result<FraisEleve, Erreur> {
    let r = accorder_reduction(pool, ctx, demande).await?;
    relire(
        pool,
        ctx,
        inscription,
        le,
        format!(
            "Réduction accordée : −{}, répartie sur les échéances non payées.",
            gnf(r.montant)
        ),
    )
    .await
}

/// Retire une réduction, avec son motif ; son montant revient sur la dernière échéance.
/// `reduction.accorder`.
pub async fn retirer_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    reduction: ReductionId,
    version: i64,
    motif: &str,
    le: Date,
) -> Result<FraisEleve, Erreur> {
    annuler_reduction(pool, ctx, reduction, version, motif).await?;
    relire(
        pool,
        ctx,
        inscription,
        le,
        "Réduction retirée : son montant revient sur la dernière échéance.".into(),
    )
    .await
}

/// Crée les frais obligatoires qui manquent dans l'école. `frais.gerer`.
pub async fn rattraper(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: Option<InscriptionId>,
    le: Date,
) -> Result<FraisEleve, Erreur> {
    let mut cx = pool.acquire().await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return frais_eleve(pool, ctx, inscription, le).await;
    };
    drop(cx);
    let n = rattraper_frais(pool, ctx, annee).await?;
    let mut v = frais_eleve(pool, ctx, inscription, le).await?;
    v.fait = Some(match n {
        0 => "Aucun frais à créer.".into(),
        1 => "1 frais créé.".into(),
        n => format!("{} frais créés.", nombre(n as i64)),
    });
    Ok(v)
}
