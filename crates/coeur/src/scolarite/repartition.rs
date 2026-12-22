//! Répartition dans les classes (D87, D88, D96, D97, D146 ; référence `data/repartition.py` ;
//! options du porteur du projet, D-019).
//!
//! Verrous : toutes les classes touchées (nouvelles et anciennes) dans l'ordre des identifiants,
//! puis les inscriptions dans l'ordre des identifiants, puis l'année en partage. Les numéros
//! d'homonymes des classes touchées sont recalculés dans la même transaction.

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::enums::{Sexe, StatutInscription};
use domaine::evaluation::groupe_de_niveau;
use domaine::id::{AnneeScolaireId, ClasseId, InscriptionId};
use domaine::repartition::{
    ClasseDisponible, Contrainte, Critere, EleveARepartir, Raison, proposer,
};
use domaine::scolarite::Avertissement;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::lecture::exiger_lecteur;
use super::{
    classe_actuelle, inscription_et_classe_verrouillees, recalculer_suffixes, verrouiller_classe,
};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, niveau, serie};
use crate::contexte::Contexte;
use crate::rejouer;

/// Un élève qui n'a pas pu être placé, et pourquoi.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusPlacement {
    pub inscription: InscriptionId,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Bilan {
    pub places: Vec<InscriptionId>,
    pub refus: Vec<RefusPlacement>,
    /// Salle trop petite pour l'effectif : signalé, jamais refusé (D97).
    pub avertissements: Vec<Avertissement>,
}

struct ClasseLue {
    nom: String,
    annee_scolaire_id: Uuid,
    niveau_id: Uuid,
    serie_id: Option<Uuid>,
    capacite: Option<i16>,
}

struct InscriptionLue {
    annee_scolaire_id: Uuid,
    niveau_id: Uuid,
    serie_id: Option<Uuid>,
    classe_id: Option<Uuid>,
    statut: String,
    contact: bool,
}

/// Place chaque inscription dans la classe demandée (une proposition confirmée, ou des choix
/// à la main). **Succès partiel** : ce qui peut être placé l'est ; les autres reviennent avec leur
/// refus. Un élève déjà réparti ailleurs est déplacé (D97 : tant qu'il n'a ni note ni absence,
/// contrôle à venir avec T2 et T4).
pub async fn placer_plusieurs(
    pool: &PgPool,
    ctx: &Contexte,
    demandes: &[(InscriptionId, ClasseId)],
) -> Result<Bilan, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("repartition.gerer")?;
        let r = placer_plusieurs_dans(&mut tx, ctx, demandes).await?;
        tx.commit().await?;
        Ok(r)
    })
    .await
}

/// [`placer_plusieurs`] dans une transaction ouverte, droits déjà vérifiés (import, D-027).
pub(crate) async fn placer_plusieurs_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    demandes: &[(InscriptionId, ClasseId)],
) -> Result<Bilan, Erreur> {
    // 1. Les classes : demandées et actuelles, verrouillées dans l'ordre.
    let mut actuelles: BTreeMap<Uuid, Option<Uuid>> = BTreeMap::new();
    for (i, _) in demandes {
        let c = classe_actuelle(&mut *tx, ctx, *i).await?;
        actuelles.insert(i.0, c);
    }
    let ids_classes: Vec<Uuid> = demandes
        .iter()
        .map(|(_, c)| c.0)
        .chain(actuelles.values().flatten().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let classes: BTreeMap<Uuid, ClasseLue> = sqlx::query!(
        "SELECT c.id, c.nom, c.annee_scolaire_id, c.niveau_id, c.serie_id, s.capacite AS \"capacite?\"
           FROM classe c LEFT JOIN salle s ON s.id = c.salle_id
          WHERE c.id = ANY($1) AND c.ecole_id = $2 AND c.deleted_at IS NULL
          ORDER BY c.id FOR UPDATE OF c",
        &ids_classes,
        ctx.ecole_id.0
    )
    .map(|r| {
        (
            r.id,
            ClasseLue {
                nom: r.nom,
                annee_scolaire_id: r.annee_scolaire_id,
                niveau_id: r.niveau_id,
                serie_id: r.serie_id,
                capacite: r.capacite,
            },
        )
    })
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();

    // 2. Les inscriptions, verrouillées dans l'ordre.
    let ids_inscriptions: Vec<Uuid> = actuelles.keys().copied().collect();
    let inscriptions: BTreeMap<Uuid, InscriptionLue> = sqlx::query!(
        r#"SELECT i.id, i.annee_scolaire_id, i.niveau_id, i.serie_id, i.classe_id, i.statut,
                  EXISTS (SELECT 1 FROM tutelle t WHERE t.inscription_id = i.id
                             AND t.contact_principal AND t.deleted_at IS NULL) AS "contact!"
             FROM inscription i
            WHERE i.id = ANY($1) AND i.ecole_id = $2 AND i.deleted_at IS NULL
            ORDER BY i.id FOR UPDATE OF i"#,
        &ids_inscriptions,
        ctx.ecole_id.0
    )
    .map(|r| {
        (
            r.id,
            InscriptionLue {
                annee_scolaire_id: r.annee_scolaire_id,
                niveau_id: r.niveau_id,
                serie_id: r.serie_id,
                classe_id: r.classe_id,
                statut: r.statut,
                contact: r.contact,
            },
        )
    })
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();

    // D97 : un élève noté dans sa classe ne se déplace plus. Lu après les verrous, par une
    // requête à part : une saisie de note attendue est alors visible.
    let notees: BTreeSet<Uuid> = sqlx::query_scalar!(
        "SELECT DISTINCT inscription_id FROM note WHERE inscription_id = ANY($1) AND deleted_at IS NULL",
        &ids_inscriptions
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();

    // Déplacé entre la lecture et le verrou : sa classe actuelle est verrouillée à son tour
    // (hors de l'ordre habituel ; un interblocage est rejoué).
    let deplaces: BTreeSet<Uuid> = inscriptions
        .iter()
        .filter(|(id, i)| i.classe_id != actuelles.get(*id).copied().flatten())
        .filter_map(|(_, i)| i.classe_id)
        .filter(|c| !classes.contains_key(c))
        .collect();
    for c in deplaces {
        verrouiller_classe(&mut *tx, c).await?;
    }
    for (id, i) in &inscriptions {
        actuelles.insert(*id, i.classe_id);
    }

    // 3. Les années concernées, ouvertes, verrouillées en partage.
    let mut annees: BTreeMap<Uuid, Result<(), Erreur>> = BTreeMap::new();
    for a in classes
        .values()
        .map(|c| c.annee_scolaire_id)
        .collect::<BTreeSet<_>>()
    {
        let ouverte = annee_ouverte(&mut *tx, ctx, a).await.map(|_| ());
        annees.insert(a, ouverte);
    }

    // 4. Les contrôles, élève par élève.
    let mut bilan = Bilan::default();
    let mut acceptes: Vec<(Uuid, Uuid)> = Vec::new();
    let mut vus: BTreeSet<Uuid> = BTreeSet::new();
    for (i, c) in demandes {
        let refus = |code: &'static str, message: &str| RefusPlacement {
            inscription: *i,
            code,
            message: message.to_owned(),
        };
        let verdict = (|| {
            if !vus.insert(i.0) {
                return Err(refus(
                    "DEMANDE_EN_DOUBLE",
                    "Cet élève figure deux fois dans la demande.",
                ));
            }
            let ins = inscriptions
                .get(&i.0)
                .ok_or_else(|| refus("INTROUVABLE", "Inscription introuvable."))?;
            let classe = classes
                .get(&c.0)
                .ok_or_else(|| refus("INTROUVABLE", "Classe introuvable."))?;
            if let Some(Err(e)) = annees.get(&classe.annee_scolaire_id) {
                return Err(RefusPlacement {
                    inscription: *i,
                    code: if e.code() == "ANNEE_CLOTUREE" {
                        "ANNEE_CLOTUREE"
                    } else {
                        "INTROUVABLE"
                    },
                    message: e.message_utilisateur(),
                });
            }
            if ins.statut != StatutInscription::Inscrit.as_str() {
                return Err(refus(
                    "ELEVE_PARTI",
                    "Cet élève a quitté l'école : il ne se place plus.",
                ));
            }
            if ins.annee_scolaire_id != classe.annee_scolaire_id {
                return Err(refus(
                    "CLASSE_AUTRE_ANNEE",
                    "Cette classe est celle d'une autre année.",
                ));
            }
            if ins.niveau_id != classe.niveau_id {
                return Err(refus(
                    "CLASSE_AUTRE_NIVEAU",
                    "Cette classe est d'un autre niveau que l'élève.",
                ));
            }
            if ins.serie_id != classe.serie_id {
                return Err(refus(
                    "CLASSE_AUTRE_SERIE",
                    "Cette classe est celle d'une autre série que l'élève.",
                ));
            }
            if ins.classe_id == Some(c.0) {
                return Err(refus(
                    "DEJA_DANS_LA_CLASSE",
                    "Cet élève est déjà dans cette classe.",
                ));
            }
            if notees.contains(&i.0) {
                return Err(refus(
                    "INSCRIPTION_NOTEE",
                    "Cet élève a déjà des notes dans sa classe : il ne se déplace plus, un changement de classe crée une nouvelle inscription.",
                ));
            }
            if !ins.contact {
                return Err(refus(
                    "CONTACT_PRINCIPAL_MANQUANT",
                    "Désigner le contact principal de l'élève avant de le placer dans une classe.",
                ));
            }
            Ok(())
        })();
        match verdict {
            Ok(()) => {
                acceptes.push((i.0, c.0));
                bilan.places.push(*i);
            }
            Err(r) => bilan.refus.push(r),
        }
    }

    // 5. Les écritures : l'ordre de la demande fixe l'ordre de répartition (D88).
    if !acceptes.is_empty() {
        let (ids, cibles): (Vec<Uuid>, Vec<Uuid>) = acceptes.iter().copied().unzip();
        let maintenant = sqlx::query_scalar!(r#"SELECT clock_timestamp() AS "t!""#)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query!(
            "UPDATE inscription i
                SET classe_id = n.classe, suffixe_homonyme = NULL,
                    reparti_le = $3::timestamptz + n.rang * interval '1 microsecond',
                    modifie_par = $4, appareil_id = $5
               FROM unnest($1::uuid[], $2::uuid[]) WITH ORDINALITY AS n (id, classe, rang)
              WHERE i.id = n.id",
            &ids,
            &cibles,
            maintenant,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    let touchees: BTreeSet<Uuid> = acceptes
        .iter()
        .flat_map(|(i, c)| [Some(*c), actuelles.get(i).copied().flatten()])
        .flatten()
        .collect();
    for c in &touchees {
        recalculer_suffixes(&mut *tx, ctx, *c).await?;
    }

    // 6. Les salles trop petites.
    for c in acceptes.iter().map(|(_, c)| *c).collect::<BTreeSet<_>>() {
        let classe = &classes[&c];
        if let Some(places) = classe.capacite {
            let effectif = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM inscription
                    WHERE classe_id = $1 AND statut = 'inscrit' AND deleted_at IS NULL"#,
                c
            )
            .fetch_one(&mut *tx)
            .await?;
            if effectif > i64::from(places) {
                bilan.avertissements.push(Avertissement {
                    code: "SALLE_TROP_PETITE",
                    message: format!(
                        "La classe {} a {effectif} élèves pour une salle de {places} places.",
                        classe.nom
                    ),
                });
            }
        }
    }
    Ok(bilan)
}

/// Place un élève dans une classe. Renvoie les avertissements (salle trop petite).
pub async fn placer(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    classe: ClasseId,
) -> Result<Vec<Avertissement>, Erreur> {
    let bilan = placer_plusieurs(pool, ctx, &[(inscription, classe)]).await?;
    match bilan.refus.into_iter().next() {
        None => Ok(bilan.avertissements),
        Some(r) if r.code == "INTROUVABLE" => Err(Erreur::Introuvable {
            entite: "inscription ou classe",
        }),
        Some(r) => Err(Erreur::metier(r.code, r.message)),
    }
}

/// L'élève redevient non réparti ; les numéros de son ancienne classe sont recalculés.
pub async fn retirer_de_la_classe(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("repartition.gerer")?;
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        let Some(c) = i.classe_id else {
            return Err(Erreur::metier(
                "NON_REPARTI",
                "Cet élève n'est dans aucune classe.",
            ));
        };
        annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        if i.statut != StatutInscription::Inscrit {
            return Err(Erreur::metier(
                "ELEVE_PARTI",
                "Cet élève a quitté l'école : sa classe reste dans son historique.",
            ));
        }
        let notee = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM note WHERE inscription_id = $1 AND deleted_at IS NULL) AS "existe!""#,
            inscription.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if notee {
            return Err(Erreur::metier(
                "INSCRIPTION_NOTEE",
                "Cet élève a déjà des notes dans sa classe : il ne se retire plus.",
            ));
        }
        sqlx::query!(
            "UPDATE inscription SET classe_id = NULL, reparti_le = NULL, suffixe_homonyme = NULL,
                                    modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        recalculer_suffixes(&mut tx, ctx, c).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Proposer -------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeProposition {
    pub annee: AnneeScolaireId,
    /// Code du niveau, ex. « CM2 ».
    pub niveau: String,
    /// Code de la série, obligatoire si le niveau en a.
    pub serie: Option<String>,
    /// Les classes à remplir ; vide = toutes celles du niveau et de la série.
    pub classes: Vec<ClasseId>,
    /// Par ordre de priorité ; l'alphabétique vient toujours en dernier.
    pub criteres: Vec<Critere>,
    pub contraintes: Vec<Contrainte>,
    pub effectif_max: Option<usize>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NonPlace {
    pub inscription: InscriptionId,
    pub code: &'static str,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PropositionVue {
    /// À confirmer avec [`placer_plusieurs`], après ajustement.
    pub affectations: Vec<(InscriptionId, ClasseId)>,
    pub non_places: Vec<NonPlace>,
}

/// Propose une classe à chaque élève non réparti du niveau (et de la série). N'écrit rien.
/// Les élèves sans contact principal ne sont pas proposés (D146).
pub async fn proposer_repartition(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeProposition,
) -> Result<PropositionVue, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx)
        .await?
        .exiger("repartition.gerer")?;
    let niv = niveau(&mut cx, &d.niveau).await?;
    let serie_id = serie(&mut cx, niv.id, d.serie.as_deref(), true).await?;
    let choisies: Vec<Uuid> = d.classes.iter().map(|c| c.0).collect();
    let ids_classes: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM classe
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND niveau_id = $3
            AND serie_id IS NOT DISTINCT FROM $4 AND deleted_at IS NULL
            AND (cardinality($5::uuid[]) = 0 OR id = ANY($5))
          ORDER BY lower(nom), id",
        ctx.ecole_id.0,
        d.annee.0,
        niv.id,
        serie_id,
        &choisies
    )
    .fetch_all(&mut *cx)
    .await?;
    if ids_classes.is_empty() || ids_classes.len() < choisies.len() {
        return Err(Erreur::metier(
            "AUCUNE_CLASSE",
            "Aucune classe (ou une classe d'un autre niveau) : créer ou choisir les classes de ce niveau.",
        ));
    }
    let lignes = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, e.sexe, extract(year FROM e.date_naissance)::int4 AS "annee_naissance?",
                  i.redoublant, i.classe_id,
                  EXISTS (SELECT 1 FROM tutelle t WHERE t.inscription_id = i.id
                             AND t.contact_principal AND t.deleted_at IS NULL) AS "contact!",
                  (SELECT p.classe_id FROM inscription p
                     JOIN annee_scolaire s ON s.id = p.annee_scolaire_id
                    WHERE p.eleve_id = i.eleve_id AND p.ecole_id = i.ecole_id AND p.deleted_at IS NULL
                      AND p.classe_id IS NOT NULL
                      AND s.date_debut < (SELECT date_debut FROM annee_scolaire WHERE id = i.annee_scolaire_id)
                    ORDER BY s.date_debut DESC, p.reparti_le DESC LIMIT 1) AS "ancienne_classe?",
                  coalesce((SELECT array_agg(t.tuteur_id ORDER BY t.tuteur_id) FROM tutelle t
                             WHERE t.inscription_id = i.id AND t.deleted_at IS NULL), '{}') AS "tuteurs!",
                  (n.moyenne * 100)::int8 AS "moyenne_annuelle?", (n.base * 100)::int8 AS "base?"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
             -- D-019 : le niveau scolaire, la dernière décision de l'élève dans l'école.
             LEFT JOIN LATERAL (
                 SELECT d.moyenne_annuelle AS moyenne, d.base_notation AS base
                   FROM decision_fin_annee d JOIN inscription p ON p.id = d.inscription_id
                   JOIN annee_scolaire s ON s.id = p.annee_scolaire_id
                  WHERE p.eleve_id = i.eleve_id AND p.ecole_id = i.ecole_id AND d.deleted_at IS NULL
                    AND d.moyenne_annuelle IS NOT NULL
                    AND s.date_debut < (SELECT date_debut FROM annee_scolaire WHERE id = i.annee_scolaire_id)
                  ORDER BY s.date_debut DESC, d.date_decision DESC LIMIT 1) n ON true
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.niveau_id = $3
              AND i.serie_id IS NOT DISTINCT FROM $4 AND i.statut = 'inscrit' AND i.deleted_at IS NULL
              AND (i.classe_id IS NULL OR i.classe_id = ANY($5))
            ORDER BY i.id"#,
        ctx.ecole_id.0,
        d.annee.0,
        niv.id,
        serie_id,
        &ids_classes
    )
    .fetch_all(&mut *cx)
    .await?;

    let mut a_repartir = Vec::new();
    let mut sans_contact = Vec::new();
    let mut presents: BTreeMap<Uuid, Vec<EleveARepartir>> = BTreeMap::new();
    for r in lignes {
        let e = EleveARepartir {
            inscription: r.id,
            nom: r.nom,
            prenom: r.prenom,
            sexe: r.sexe.parse::<Sexe>()?,
            annee_naissance: r.annee_naissance,
            redoublant: r.redoublant,
            ancienne_classe: r.ancienne_classe,
            tuteurs: r.tuteurs,
            niveau_scolaire: match (r.moyenne_annuelle, r.base) {
                (Some(m), Some(b)) => groupe_de_niveau(
                    Centiemes::depuis_centiemes(m),
                    Centiemes::depuis_centiemes(b),
                ),
                _ => None,
            },
        };
        match r.classe_id {
            Some(c) => presents.entry(c).or_default().push(e),
            None if r.contact => a_repartir.push(e),
            None => sans_contact.push(r.id),
        }
    }
    let classes: Vec<ClasseDisponible> = ids_classes
        .iter()
        .map(|id| ClasseDisponible {
            id: *id,
            presents: presents.remove(id).unwrap_or_default(),
        })
        .collect();
    let p = proposer(
        &a_repartir,
        &classes,
        &d.criteres,
        &d.contraintes,
        d.effectif_max,
    );
    let mut non_places: Vec<NonPlace> = sans_contact
        .into_iter()
        .map(|i| NonPlace {
            inscription: i.into(),
            code: "CONTACT_PRINCIPAL_MANQUANT",
        })
        .collect();
    non_places.extend(
        p.non_places
            .into_iter()
            .map(|(i, r): (Uuid, Raison)| NonPlace {
                inscription: i.into(),
                code: r.code(),
            }),
    );
    Ok(PropositionVue {
        affectations: p
            .affectations
            .into_iter()
            .map(|(i, c)| (i.into(), ClasseId(c)))
            .collect(),
        non_places,
    })
}

// --- Effectifs ------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct EffectifClasse {
    pub classe: ClasseId,
    pub nom: String,
    pub effectif: i64,
    pub filles: i64,
    pub garcons: i64,
    pub capacite: Option<i16>,
    pub depassement: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Effectifs {
    /// Élèves encore inscrits (les départs à part).
    pub inscrits: i64,
    pub repartis: i64,
    pub non_repartis: i64,
    pub filles: i64,
    pub garcons: i64,
    pub classes: Vec<EffectifClasse>,
    /// Départs par motif ; un changement de classe (inscription suivie) n'est pas un départ.
    pub departs: Vec<(StatutInscription, i64)>,
}

pub async fn effectifs(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Effectifs, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecteur(&mut cx, ctx).await?;
    let t = sqlx::query!(
        r#"SELECT count(*) AS "inscrits!",
                  count(*) FILTER (WHERE i.classe_id IS NOT NULL) AS "repartis!",
                  count(*) FILTER (WHERE e.sexe = 'F') AS "filles!",
                  count(*) FILTER (WHERE e.sexe = 'M') AS "garcons!"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let classes = sqlx::query!(
        r#"SELECT c.id, c.nom, s.capacite AS "capacite?",
                  count(i.id) AS "effectif!",
                  count(i.id) FILTER (WHERE e.sexe = 'F') AS "filles!",
                  count(i.id) FILTER (WHERE e.sexe = 'M') AS "garcons!"
             FROM classe c
             LEFT JOIN salle s ON s.id = c.salle_id
             LEFT JOIN inscription i ON i.classe_id = c.id AND i.statut = 'inscrit' AND i.deleted_at IS NULL
             LEFT JOIN eleve e ON e.id = i.eleve_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            GROUP BY c.id, c.nom, s.capacite
            ORDER BY lower(c.nom), c.id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| EffectifClasse {
        classe: ClasseId(r.id),
        depassement: r.capacite.is_some_and(|p| r.effectif > i64::from(p)),
        nom: r.nom,
        effectif: r.effectif,
        filles: r.filles,
        garcons: r.garcons,
        capacite: r.capacite,
    })
    .collect();
    let departs = sqlx::query!(
        r#"SELECT i.statut, count(*) AS "n!" FROM inscription i
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut <> 'inscrit'
              AND i.deleted_at IS NULL
              AND NOT EXISTS (SELECT 1 FROM inscription s
                               WHERE s.inscription_origine_id = i.id AND s.deleted_at IS NULL)
            GROUP BY i.statut ORDER BY i.statut"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Ok((r.statut.parse::<StatutInscription>()?, r.n)))
    .collect::<Result<Vec<_>, Erreur>>()?;
    Ok(Effectifs {
        inscrits: t.inscrits,
        repartis: t.repartis,
        non_repartis: t.inscrits - t.repartis,
        filles: t.filles,
        garcons: t.garcons,
        classes,
        departs,
    })
}
