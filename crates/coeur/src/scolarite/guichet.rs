//! Le guichet d'inscription (B7, D-065) : le formulaire tout prêt, les élèves déjà connus qui
//! ressemblent, puis **une seule opération** — inscrire, rattacher le tuteur, placer en classe —
//! dans une transaction (rien à moitié fait).

use domaine::enums::{LienTutelle, Sexe};
use domaine::id::{ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::Date;

use super::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire_dans, verifier};
use super::repartition::placer_plusieurs_dans;
use super::tuteurs::{
    DemandeTutelle, FicheTuteur, rattacher_tuteur_dans, trouver_ou_creer_tuteur_dans,
    verifier as verifier_tuteur,
};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::vues::{lien_texte, nom_affiche};

// --- Le formulaire --------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseAChoisir {
    pub classe: ClasseId,
    /// Code de la série de la classe, s'il y en a.
    pub serie: Option<String>,
    /// « CM2 A · 32 élèves ».
    pub libelle: String,
}

/// Un niveau que l'école propose, avec ses séries et ses classes de l'année.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauAChoisir {
    pub code: String,
    pub libelle: String,
    /// « Primaire », pour grouper la liste.
    pub cycle: String,
    pub series: Vec<Choix>,
    pub classes: Vec<ClasseAChoisir>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FormulaireInscription {
    /// « Inscrire un élève · 2026-2027 ».
    pub titre: String,
    pub niveaux: Vec<NiveauAChoisir>,
    /// Les liens d'un tuteur, « Mère » d'abord.
    pub liens: Vec<Choix>,
    /// La date d'entrée proposée : aujourd'hui dans l'année, sinon son début.
    pub date_entree: Date,
    pub debut: Date,
    pub fin: Date,
    /// Faux sans `repartition.gerer` : l'élève est inscrit sans classe.
    pub peut_placer: bool,
    /// Le message quand l'école ne peut pas encore inscrire (pas d'année, pas de niveau).
    pub bloque: Option<String>,
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map(|p| p.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Le formulaire d'inscription tout prêt — `eleve.gerer`.
pub async fn formulaire(
    pool: &PgPool,
    ctx: &Contexte,
    le: Date,
) -> Result<FormulaireInscription, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger("eleve.gerer")?;
    let peut_placer = d.exiger("repartition.gerer").is_ok();
    let liens = [
        LienTutelle::Mere,
        LienTutelle::Pere,
        LienTutelle::Tante,
        LienTutelle::Oncle,
        LienTutelle::Soeur,
        LienTutelle::Frere,
        LienTutelle::Tuteur,
        LienTutelle::Autre,
    ]
    .iter()
    .map(|l| Choix {
        code: l.as_str().to_owned(),
        libelle: majuscule(lien_texte(*l)),
    })
    .collect();
    let Some((annee, libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(FormulaireInscription {
            titre: "Inscrire un élève".into(),
            niveaux: Vec::new(),
            liens,
            date_entree: le,
            debut: le,
            fin: le,
            peut_placer,
            bloque: Some("Ouvrir l'année scolaire avant d'inscrire des élèves.".into()),
        });
    };
    let bornes = sqlx::query!(
        "SELECT date_debut, date_fin FROM annee_scolaire WHERE id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let niveaux = sqlx::query!(
        r#"SELECT n.id, n.code, n.libelle, cy.libelle AS cycle
             FROM niveau n
             JOIN cycle cy ON cy.id = n.cycle_id
             JOIN ecole_cycle ec ON ec.cycle_id = cy.id AND ec.ecole_id = $1
                               AND ec.deleted_at IS NULL
            WHERE n.actif AND n.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let series = sqlx::query!(
        r#"SELECT ns.niveau_id, s.code, s.libelle
             FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
            WHERE ns.deleted_at IS NULL AND s.actif AND s.deleted_at IS NULL
            ORDER BY s.code"#
    )
    .fetch_all(&mut *cx)
    .await?;
    let classes = sqlx::query!(
        r#"SELECT c.id, c.niveau_id, c.nom, s.code AS "serie?",
                  (SELECT count(*) FROM inscription i
                    WHERE i.classe_id = c.id AND i.statut = 'inscrit'
                      AND i.deleted_at IS NULL) AS "n!"
             FROM classe c LEFT JOIN serie s ON s.id = c.serie_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let niveaux: Vec<NiveauAChoisir> = niveaux
        .into_iter()
        .map(|n| NiveauAChoisir {
            series: series
                .iter()
                .filter(|s| s.niveau_id == n.id)
                .map(|s| Choix {
                    code: s.code.clone(),
                    libelle: s.libelle.clone(),
                })
                .collect(),
            classes: classes
                .iter()
                .filter(|c| c.niveau_id == n.id)
                .map(|c| ClasseAChoisir {
                    classe: ClasseId(c.id),
                    serie: c.serie.clone(),
                    libelle: format!(
                        "{} · {} {}",
                        c.nom,
                        nombre(c.n),
                        if c.n > 1 { "élèves" } else { "élève" }
                    ),
                })
                .collect(),
            code: n.code,
            libelle: n.libelle,
            cycle: n.cycle,
        })
        .collect();
    let bloque = niveaux
        .is_empty()
        .then(|| "Déclarer les cycles de l'école avant d'inscrire des élèves.".to_owned());
    Ok(FormulaireInscription {
        titre: format!("Inscrire un élève · {libelle}"),
        niveaux,
        liens,
        date_entree: le.clamp(bornes.date_debut, bornes.date_fin),
        debut: bornes.date_debut,
        fin: bornes.date_fin,
        peut_placer,
        bloque,
    })
}

// --- Déjà connu ? ---------------------------------------------------------------------------

/// Un élève de l'école qui ressemble à celui qu'on tape : le choisir le réinscrit, sans
/// nouvelle fiche ni nouveau matricule (D85).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveSemblable {
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « née le 02/03/2015 · CM2 A · 2026-2027 · 2026-0001 ».
    pub detail: String,
    /// Déjà inscrit cette année : on ne peut que l'ouvrir.
    pub deja_inscrit: bool,
    /// « Déjà inscrite cette année ».
    pub deja: Option<String>,
}

/// Les élèves de l'école dont le nom contient celui tapé et dont le prénom ressemble — dès que
/// le nom a deux lettres. `eleve.gerer`.
pub async fn semblables(
    pool: &PgPool,
    ctx: &Contexte,
    nom: &str,
    prenom: &str,
) -> Result<Vec<EleveSemblable>, Erreur> {
    {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx).await?.exiger("eleve.gerer")?;
    }
    if cle_de_comparaison(nom).chars().count() < 2 {
        return Ok(Vec::new());
    }
    let p = cle_de_comparaison(prenom);
    let trouves = super::lecture::rechercher_eleves(pool, ctx, nom).await?;
    let mut cx = pool.acquire().await?;
    let travail = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|a| a.0.0);
    let mut v = Vec::new();
    for e in trouves {
        let q = cle_de_comparaison(&e.prenom);
        if !p.is_empty() && !q.contains(&p) && !p.contains(&q) {
            continue;
        }
        let deja_inscrit = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM inscription
                               WHERE eleve_id = $1 AND ecole_id = $2
                                 AND annee_scolaire_id = $3 AND statut = 'inscrit'
                                 AND deleted_at IS NULL) AS "x!""#,
            e.eleve.0,
            ctx.ecole_id.0,
            travail
        )
        .fetch_one(&mut *cx)
        .await?;
        let feminin = e.sexe == Sexe::Feminin;
        let mut detail = Vec::new();
        if let Some(n) = e.date_naissance {
            let ne = if e.sexe == Sexe::Feminin {
                "née"
            } else {
                "né"
            };
            detail.push(format!("{ne} le {}", date_fr(n)));
        }
        if let Some(c) = &e.classe {
            detail.push(c.clone());
        }
        detail.push(e.derniere_annee.clone());
        if let Some(m) = &e.matricule {
            detail.push(m.clone());
        }
        v.push(EleveSemblable {
            eleve: e.eleve,
            nom_affiche: nom_affiche(&e.nom, &e.prenom, None),
            detail: detail.join(" · "),
            deja: deja_inscrit
                .then(|| format!("Déjà inscrit{} cette année", if feminin { "e" } else { "" })),
            deja_inscrit,
        });
    }
    Ok(v)
}

// --- Inscrire au guichet --------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TuteurSaisi {
    pub nom: String,
    pub prenom: String,
    pub telephone: Option<String>,
    pub lien: LienTutelle,
}

/// Ce que le formulaire envoie. L'année est celle de travail (jamais dans la demande).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeGuichet {
    /// Un nouvel élève (état civil) ou un élève déjà connu de l'école.
    pub nouveau: Option<EtatCivil>,
    pub connu: Option<EleveId>,
    pub niveau: String,
    pub serie: Option<String>,
    pub classe: Option<ClasseId>,
    pub date_entree: Option<Date>,
    #[serde(default)]
    pub redoublant: bool,
    pub tuteur: Option<TuteurSaisi>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InscriptionFaite {
    /// Pour ouvrir la fiche, encaisser (jamais montrés).
    pub eleve: EleveId,
    pub inscription: InscriptionId,
    /// « BAH Aïssatou est inscrite. »
    pub titre: String,
    /// « Matricule 2026-0004 », « En CM2 A », « Contact : BAH Mariama, mère », « 1 frais à payer ».
    pub details: Vec<String>,
    /// Ce qui mérite un regard : homonyme possible, date de naissance manquante…
    pub avertissements: Vec<String>,
}

/// Inscrit l'élève, rattache son tuteur (retrouvé s'il a le même nom et le même téléphone) comme
/// contact principal, puis le place dans la classe choisie : une seule transaction.
/// `eleve.gerer`, et `repartition.gerer` pour placer.
pub async fn inscrire_au_guichet(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeGuichet,
) -> Result<InscriptionFaite, Erreur> {
    // Les valeurs d'abord, avant toute écriture.
    let (eleve, verifie) = match (&d.nouveau, d.connu) {
        (Some(e), None) => (EleveAInscrire::Nouveau(e.clone()), Some(verifier(e)?)),
        (None, Some(id)) => (EleveAInscrire::Connu(id), None),
        _ => {
            return Err(Erreur::validation(
                "ELEVE_A_PRECISER",
                "Saisir un nouvel élève, ou choisir un élève déjà connu.",
            ));
        }
    };
    let tuteur = d
        .tuteur
        .as_ref()
        .map(|t| -> Result<_, Erreur> {
            Ok((
                verifier_tuteur(&FicheTuteur {
                    nom: t.nom.clone(),
                    prenom: t.prenom.clone(),
                    telephone: t.telephone.clone(),
                    profession: None,
                })?,
                t.lien,
                nom_affiche(&t.nom, &t.prenom, None),
            ))
        })
        .transpose()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let dr = droits::de(&mut tx, ctx).await?;
        dr.exiger("eleve.gerer")?;
        if d.classe.is_some() {
            dr.exiger("repartition.gerer")?;
        }
        let Some((annee, _, _)) = annee_de_travail(&mut tx, ctx.ecole_id).await? else {
            return Err(Erreur::metier(
                "ANNEE_A_OUVRIR",
                "Ouvrir l'année scolaire avant d'inscrire des élèves.",
            ));
        };
        let demande = DemandeInscription {
            annee,
            eleve: eleve.clone(),
            niveau: d.niveau.clone(),
            serie: d.serie.clone().filter(|s| !s.trim().is_empty()),
            date_entree: d.date_entree,
            redoublant: d.redoublant,
        };
        let inscrit = inscrire_dans(&mut tx, ctx, &demande, verifie.as_ref()).await?;
        let mut details = vec![format!("Matricule {}", inscrit.matricule)];
        let mut avertissements: Vec<String> = inscrit
            .avertissements
            .iter()
            .map(|a| a.message.clone())
            .collect();
        if let Some((v, lien, nom)) = &tuteur {
            let id = trouver_ou_creer_tuteur_dans(&mut tx, ctx, v).await?;
            let principal = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM tutelle WHERE inscription_id = $1
                                     AND contact_principal AND deleted_at IS NULL) AS "x!""#,
                inscrit.inscription.0
            )
            .fetch_one(&mut *tx)
            .await?;
            let deja = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM tutelle WHERE inscription_id = $1
                                     AND tuteur_id = $2 AND deleted_at IS NULL) AS "x!""#,
                inscrit.inscription.0,
                id.0
            )
            .fetch_one(&mut *tx)
            .await?;
            if !deja {
                rattacher_tuteur_dans(
                    &mut tx,
                    ctx,
                    &DemandeTutelle {
                        inscription: inscrit.inscription,
                        tuteur: id,
                        lien: *lien,
                        contact_principal: !principal,
                        acces_portail: None,
                    },
                )
                .await?;
            }
            details.push(format!("Contact : {nom}, {}", lien_texte(*lien)));
        } else if inscrit.tutelles_reconduites > 0 {
            details.push("Tuteurs de l'an dernier repris".into());
        }
        if let Some(c) = d.classe {
            let bilan = placer_plusieurs_dans(&mut tx, ctx, &[(inscrit.inscription, c)]).await?;
            if let Some(r) = bilan.refus.first() {
                return Err(Erreur::metier(r.code, r.message.clone()));
            }
            avertissements.extend(bilan.avertissements.iter().map(|a| a.message.clone()));
            let nom = sqlx::query_scalar!("SELECT nom FROM classe WHERE id = $1", c.0)
                .fetch_one(&mut *tx)
                .await?;
            details.push(format!("En {nom}"));
        } else {
            details.push("Sans classe : à placer à la répartition".into());
        }
        if inscrit.frais_crees > 0 {
            details.push(format!(
                "{} à payer",
                if inscrit.frais_crees > 1 {
                    format!("{} frais", inscrit.frais_crees)
                } else {
                    "1 frais".into()
                }
            ));
        }
        let e = sqlx::query!(
            "SELECT e.nom, e.prenom, e.sexe, i.suffixe_homonyme FROM inscription i
               JOIN eleve e ON e.id = i.eleve_id WHERE i.id = $1",
            inscrit.inscription.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let inscrite = if e.sexe == Sexe::Feminin.as_str() {
            "inscrite"
        } else {
            "inscrit"
        };
        tx.commit().await?;
        Ok(InscriptionFaite {
            eleve: inscrit.eleve,
            inscription: inscrit.inscription,
            titre: format!(
                "{} est {inscrite}.",
                nom_affiche(&e.nom, &e.prenom, e.suffixe_homonyme)
            ),
            details,
            avertissements,
        })
    })
    .await
}
