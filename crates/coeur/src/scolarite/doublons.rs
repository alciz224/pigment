//! Doublons et fusion, portée école (D91 à D95bis ; SERVICES.md, sous-étape S3).
//!
//! Le logiciel propose, une personne décide (D94). L'école ne réunit que deux fiches qu'elle
//! seule connaît (D92) ; une fiche à matricule national, ou inscrite ailleurs, revient à
//! l'administrateur de la plateforme (D91).

use std::collections::{BTreeMap, BTreeSet};

use domaine::doublons::{
    Choix, EtatCivilFiche, Fiche, chercher_les_doublons, comparer, etat_civil_fusionne,
    fiche_a_garder, peut_fusionner_sur_place,
};
use domaine::enums::{NiveauDoublon, Sexe, StatutDoublon};
use domaine::id::{DoublonId, EleveId, FusionId};
use domaine::scolarite::{Avertissement, verifier_naissance};
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{facultatif, recalculer_suffixes, verrouiller_classe};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;

const PERMISSION: &str = "eleve.fusionner_local";

/// Une paire de fiches à examiner.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PaireAExaminer {
    pub doublon: DoublonId,
    pub eleve_a: EleveId,
    pub eleve_b: EleveId,
    pub niveau: NiveauDoublon,
    pub criteres: Vec<String>,
}

/// Les fiches des élèves connus de l'école (une inscription au moins, toute année).
async fn fiches_de_l_ecole(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nom_recherche: Option<&str>,
) -> Result<Vec<Fiche>, Erreur> {
    Ok(sqlx::query!(
        "SELECT e.id, e.nom, e.prenom, e.date_naissance, e.lieu_naissance, e.nom_pere,
                e.nom_mere, e.matricule_national, e.fusionnee_dans_id
           FROM eleve e
          WHERE e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL
            AND ($2::text IS NULL OR e.nom_recherche = $2)
            AND EXISTS (SELECT 1 FROM inscription i
                         WHERE i.eleve_id = e.id AND i.ecole_id = $1 AND i.deleted_at IS NULL)
          ORDER BY e.id",
        ctx.ecole_id.0,
        nom_recherche
    )
    .map(|r| Fiche {
        eleve: r.id,
        nom: r.nom,
        prenom: r.prenom,
        date_naissance: r.date_naissance,
        lieu_naissance: r.lieu_naissance,
        nom_pere: r.nom_pere,
        nom_mere: r.nom_mere,
        matricule_national: r.matricule_national,
        fusionnee: r.fusionnee_dans_id.is_some(),
    })
    .fetch_all(&mut *cx)
    .await?)
}

/// Complément de `inscrire` : un nouvel élève qui ressemble à un élève de l'école. Avertit
/// seulement ; c'est l'école qui juge.
pub(crate) async fn avertir_si_doublon(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nouveau: &Fiche,
    nom_recherche: &str,
) -> Result<Option<Avertissement>, Erreur> {
    let mut proches = Vec::new();
    for f in fiches_de_l_ecole(cx, ctx, Some(nom_recherche)).await? {
        if f.eleve != nouveau.eleve && comparer(nouveau, &f).is_some() {
            proches.push(f.eleve);
        }
    }
    if proches.is_empty() {
        return Ok(None);
    }
    let matricules = sqlx::query_scalar!(
        "SELECT matricule FROM matricule_ecole
          WHERE ecole_id = $1 AND eleve_id = ANY($2) AND deleted_at IS NULL ORDER BY matricule",
        ctx.ecole_id.0,
        &proches
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(Some(Avertissement {
        code: "DOUBLON_POSSIBLE",
        message: format!(
            "Cet élève ressemble à un élève déjà connu de l'école (matricule {}) : vérifier qu'il ne s'agit pas du même enfant.",
            matricules.join(", ")
        ),
    }))
}

// --- Rechercher -----------------------------------------------------------------------

/// Compare les élèves de l'école, écrit les paires nouvelles et rend les paires à examiner, les
/// quasi certaines d'abord. Une paire écartée ou fusionnée ne revient jamais.
pub async fn rechercher_doublons(
    pool: &PgPool,
    ctx: &Contexte,
) -> Result<Vec<PaireAExaminer>, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PERMISSION)?;
        let fiches = fiches_de_l_ecole(&mut tx, ctx, None).await?;
        let tranchees: BTreeSet<(Uuid, Uuid)> = sqlx::query!(
            "SELECT eleve_a_id, eleve_b_id FROM doublon_potentiel
              WHERE ecole_id = $1 AND statut <> 'a_examiner' AND deleted_at IS NULL",
            ctx.ecole_id.0
        )
        .map(|r| (r.eleve_a_id, r.eleve_b_id))
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        let trouvees = chercher_les_doublons(&fiches, &tranchees);

        let mut paires = Vec::with_capacity(trouvees.len());
        for (a, b, r) in trouvees {
            let criteres = serde_json::json!(r.criteres);
            // Deux recherches simultanées : l'index unique fait attendre la seconde, qui met à
            // jour la ligne de la première au lieu d'en écrire une autre.
            let ligne = sqlx::query!(
                "INSERT INTO doublon_potentiel (id, eleve_a_id, eleve_b_id, niveau, criteres, portee,
                                                ecole_id, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, 'ecole', $6, $7, $8)
                 ON CONFLICT (eleve_a_id, eleve_b_id, ecole_id) WHERE deleted_at IS NULL
                   DO UPDATE SET niveau = EXCLUDED.niveau, criteres = EXCLUDED.criteres,
                                 modifie_par = EXCLUDED.modifie_par,
                                 appareil_id = EXCLUDED.appareil_id
                   WHERE doublon_potentiel.statut = 'a_examiner'
                     AND (doublon_potentiel.niveau, doublon_potentiel.criteres)
                         IS DISTINCT FROM (EXCLUDED.niveau, EXCLUDED.criteres)
                 RETURNING id",
                Uuid::now_v7(),
                a,
                b,
                r.niveau.as_str(),
                criteres,
                ctx.ecole_id.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .fetch_optional(&mut *tx)
            .await?;
            let id = match ligne {
                Some(l) => l.id,
                // Rien d'écrit : la paire existe, inchangée (ou tranchée par une autre
                // recherche entre-temps : elle sort de la liste).
                None => {
                    match sqlx::query_scalar!(
                        "SELECT id FROM doublon_potentiel
                          WHERE eleve_a_id = $1 AND eleve_b_id = $2 AND ecole_id = $3
                            AND statut = 'a_examiner' AND deleted_at IS NULL",
                        a,
                        b,
                        ctx.ecole_id.0
                    )
                    .fetch_optional(&mut *tx)
                    .await?
                    {
                        Some(id) => id,
                        None => continue,
                    }
                }
            };
            paires.push(PaireAExaminer {
                doublon: DoublonId(id),
                eleve_a: EleveId(a),
                eleve_b: EleveId(b),
                niveau: r.niveau,
                criteres: r.criteres.iter().map(|c| (*c).to_owned()).collect(),
            });
        }
        tx.commit().await?;
        paires.sort_by_key(|p| (p.niveau != NiveauDoublon::QuasiCertain, p.eleve_a.0, p.eleve_b.0));
        Ok(paires)
    })
    .await
}

// --- Écarter --------------------------------------------------------------------------

/// Deux enfants différents : la paire ne sera plus proposée.
pub async fn ecarter_doublon(
    pool: &PgPool,
    ctx: &Contexte,
    doublon: DoublonId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PERMISSION)?;
        let statut = statut_verrouille(&mut tx, ctx, doublon).await?;
        exiger_a_examiner(statut)?;
        sqlx::query!(
            "UPDATE doublon_potentiel SET statut = 'ecarte', examine_par = $2, examine_le = now(),
                    modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            doublon.0,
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

async fn statut_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    doublon: DoublonId,
) -> Result<StatutDoublon, Erreur> {
    let s = sqlx::query_scalar!(
        "SELECT statut FROM doublon_potentiel
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        doublon.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "doublon" })?;
    Ok(s.parse()?)
}

fn exiger_a_examiner(s: StatutDoublon) -> Result<(), Erreur> {
    if s != StatutDoublon::AExaminer {
        return Err(Erreur::metier(
            "DOUBLON_DEJA_TRANCHE",
            "Cette paire a déjà été tranchée (fusionnée ou écartée).",
        ));
    }
    Ok(())
}

// --- Fusionner ------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeFusion {
    pub doublon: DoublonId,
    /// Ce que la personne a retenu, champ par champ ; le reste vient des fiches (D94).
    pub choix: Choix,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Fusion {
    pub fusion: FusionId,
    pub eleve_garde: EleveId,
    pub eleve_fusionne: EleveId,
    /// Inscriptions passées sur la fiche gardée.
    pub inscriptions_rattachees: u64,
    /// Inscriptions en double la même année, mises de côté.
    pub inscriptions_ecartees: u64,
    pub avertissements: Vec<Avertissement>,
}

struct FicheLue {
    fiche: Fiche,
    etat: EtatCivilFiche,
    creee_le: OffsetDateTime,
    utilisateur: Option<Uuid>,
}

/// D92, D94, D95 : réunit deux fiches de l'école sous la fiche gardée. Tout passe ou rien.
pub async fn fusionner_eleves(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeFusion,
) -> Result<Fusion, Erreur> {
    let choix = choix_verifie(&d.choix)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PERMISSION)?;
        let paire = sqlx::query!(
            "SELECT eleve_a_id, eleve_b_id FROM doublon_potentiel
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.doublon.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "doublon" })?;

        // Verrous : les deux fiches (ordre des identifiants), la paire, les classes, les
        // inscriptions. Une inscription simultanée d'un des deux élèves attend la fusion.
        let mut lues = fiches_verrouillees(&mut tx, paire.eleve_a_id, paire.eleve_b_id).await?;
        exiger_a_examiner(statut_verrouille(&mut tx, ctx, d.doublon).await?)?;
        let ailleurs = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM inscription
                               WHERE eleve_id IN ($1, $2) AND ecole_id <> $3
                                 AND deleted_at IS NULL) AS "existe!""#,
            paire.eleve_a_id,
            paire.eleve_b_id,
            ctx.ecole_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        let (b, a) = (lues.pop().expect("deux fiches"), lues.pop().expect("deux fiches"));
        peut_fusionner_sur_place(&a.fiche, &b.fiche, ailleurs)?;
        let (garde, autre) = if fiche_a_garder(&a.fiche, a.creee_le, &b.fiche, b.creee_le) == a.fiche.eleve {
            (a, b)
        } else {
            (b, a)
        };
        let (g, f) = (garde.fiche.eleve, autre.fiche.eleve);

        // Les classes des inscriptions des deux fiches, années ouvertes : leurs homonymes
        // changent (noms, départ de la ligne mise de côté).
        let classes = sqlx::query_scalar!(
            r#"SELECT DISTINCT i.classe_id AS "classe_id!" FROM inscription i
                 JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                WHERE i.eleve_id IN ($1, $2) AND i.ecole_id = $3 AND i.classe_id IS NOT NULL
                  AND i.deleted_at IS NULL AND s.statut <> 'cloturee'
                ORDER BY 1"#,
            g,
            f,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        for c in &classes {
            verrouiller_classe(&mut tx, *c).await?;
        }
        let inscriptions = sqlx::query!(
            r#"SELECT i.id, i.eleve_id, i.annee_id, i.statut, i.classe_id, i.created_at,
                      s.statut <> 'cloturee' AS "ouverte!"
                 FROM inscription i JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                WHERE i.eleve_id IN ($1, $2) AND i.ecole_id = $3 AND i.deleted_at IS NULL
                ORDER BY i.id
                  FOR UPDATE OF i"#,
            g,
            f,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?;

        // La base accepte, pour cette transaction seulement, le changement d'élève et la mise
        // de côté d'une inscription d'une année clôturée.
        sqlx::query_scalar!("SELECT set_config('pigment.fusion', 'on', true)")
            .fetch_one(&mut *tx)
            .await?;

        // [ADAPTATION] Deux inscriptions en cours la même année : une seule reste, celle qui a
        // une classe, sinon la plus ancienne.
        let mut en_cours: BTreeMap<Uuid, Vec<_>> = BTreeMap::new();
        for i in inscriptions.iter().filter(|i| i.statut == "inscrit") {
            en_cours.entry(i.annee_id).or_default().push(i);
        }
        let mut ecartees = Vec::new();
        let mut tutelles_recopiees = 0;
        for lignes in en_cours.values().filter(|l| l.len() > 1) {
            let mut lignes = lignes.clone();
            lignes.sort_by_key(|i| (i.classe_id.is_none(), i.created_at, i.id));
            let gardee = lignes[0];
            for ecartee in &lignes[1..] {
                if ecartee.ouverte {
                    tutelles_recopiees += recopier_tutelles(&mut tx, ctx, ecartee.id, gardee.id).await?;
                }
                ecartees.push(ecartee.id);
            }
        }
        sqlx::query!(
            "UPDATE inscription SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = ANY($1)",
            &ecartees,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        // Toutes les lignes de la fiche fusionnée, mises de côté comprises, en une instruction :
        // l'inscription d'origine (clé composite avec l'élève) bouge avec celle qui la cite.
        let rattachees = sqlx::query_scalar!(
            "UPDATE inscription SET eleve_id = $2, modifie_par = $3, appareil_id = $4
              WHERE eleve_id = $1 AND ecole_id = $5 RETURNING id",
            f,
            g,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?;

        // D95 : matricules et compte.
        let matricules = sqlx::query!(
            "SELECT id, eleve_id, matricule FROM matricule_ecole
              WHERE ecole_id = $1 AND eleve_id IN ($2, $3) AND deleted_at IS NULL FOR UPDATE",
            ctx.ecole_id.0,
            g,
            f
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut matricules_ecartes = Vec::new();
        if let Some(m) = matricules.iter().find(|m| m.eleve_id == f) {
            if matricules.iter().any(|m| m.eleve_id == g) {
                sqlx::query!(
                    "UPDATE matricule_ecole SET deleted_at = now(), modifie_par = $2, appareil_id = $3
                      WHERE id = $1",
                    m.id,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                matricules_ecartes.push(m.matricule.clone());
            } else {
                sqlx::query!(
                    "UPDATE matricule_ecole SET eleve_id = $2, modifie_par = $3, appareil_id = $4
                      WHERE id = $1",
                    m.id,
                    g,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
            }
        }
        let compte_ecarte = match (garde.utilisateur, autre.utilisateur) {
            (Some(_), Some(c)) => Some(c),
            _ => None,
        };
        let compte_garde = garde.utilisateur.or(autre.utilisateur);

        sqlx::query!(
            "UPDATE eleve SET fusionnee_dans_id = $2, utilisateur_id = NULL,
                    modifie_par = $3, appareil_id = $4
              WHERE id = $1",
            f,
            g,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        // [ADAPTATION] Les fiches déjà fusionnées dans la fiche qui disparaît pointent
        // désormais vers la fiche gardée : jamais de chaîne de fusions.
        let redirigees = sqlx::query_scalar!(
            "UPDATE eleve SET fusionnee_dans_id = $2, modifie_par = $3, appareil_id = $4
              WHERE fusionnee_dans_id = $1 RETURNING id",
            f,
            g,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        let etat = etat_civil_fusionne(&garde.etat, &autre.etat, &choix);
        let avertissement = verifier_naissance(etat.date_naissance, OffsetDateTime::now_utc().date())?;
        sqlx::query!(
            "UPDATE eleve
                SET nom = $2, prenom = $3, nom_recherche = $4, sexe = $5, date_naissance = $6,
                    lieu_naissance = $7, nom_pere = $8, nom_mere = $9, utilisateur_id = $10,
                    modifie_par = $11, appareil_id = $12
              WHERE id = $1",
            g,
            etat.nom,
            etat.prenom,
            cle_de_comparaison(&format!("{} {}", etat.nom, etat.prenom)),
            etat.sexe.as_str(),
            etat.date_naissance,
            etat.lieu_naissance,
            etat.nom_pere,
            etat.nom_mere,
            compte_garde,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;

        for c in &classes {
            recalculer_suffixes(&mut tx, ctx, *c).await?;
        }

        let fusion = FusionId::nouveau();
        let elements = serde_json::json!({
            "inscriptions": rattachees,
            "inscriptions_ecartees": ecartees,
            "tutelles_recopiees": tutelles_recopiees,
            "matricules_ecole": matricules_ecartes,
            "compte": compte_ecarte,
            "fiches_redirigees": redirigees,
        });
        let valeurs = serde_json::json!(choix);
        sqlx::query!(
            "INSERT INTO fusion_eleve (id, eleve_garde_id, eleve_fusionne_id, doublon_potentiel_id,
                                       portee, ecole_id, valeurs_choisies, elements_rattaches,
                                       realisee_par, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, 'ecole', $5, $6, $7, $8, $8, $9)",
            fusion.0,
            g,
            f,
            d.doublon.0,
            ctx.ecole_id.0,
            valeurs,
            elements,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE doublon_potentiel SET statut = 'fusionne', examine_par = $2, examine_le = now(),
                    modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            d.doublon.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Fusion {
            fusion,
            eleve_garde: EleveId(g),
            eleve_fusionne: EleveId(f),
            inscriptions_rattachees: rattachees.len() as u64,
            inscriptions_ecartees: ecartees.len() as u64,
            avertissements: avertissement.into_iter().collect(),
        })
    })
    .await
}

/// Les choix de la personne, nettoyés comme une saisie.
fn choix_verifie(c: &Choix) -> Result<Choix, Erreur> {
    Ok(Choix {
        nom: c
            .nom
            .as_deref()
            .map(|n| Texte::nouveau("nom", n).map(|t| t.as_str().to_owned()))
            .transpose()?,
        prenom: c
            .prenom
            .as_deref()
            .map(|n| Texte::nouveau("prénom", n).map(|t| t.as_str().to_owned()))
            .transpose()?,
        sexe: c.sexe,
        date_naissance: c.date_naissance,
        lieu_naissance: facultatif(c.lieu_naissance.as_deref()),
        nom_pere: facultatif(c.nom_pere.as_deref()),
        nom_mere: facultatif(c.nom_mere.as_deref()),
    })
}

async fn fiches_verrouillees(
    cx: &mut PgConnection,
    a: Uuid,
    b: Uuid,
) -> Result<Vec<FicheLue>, Erreur> {
    let lignes = sqlx::query!(
        "SELECT id, nom, prenom, sexe, date_naissance, lieu_naissance, nom_pere, nom_mere,
                matricule_national, fusionnee_dans_id, utilisateur_id, created_at
           FROM eleve WHERE id IN ($1, $2) AND deleted_at IS NULL
          ORDER BY id FOR UPDATE",
        a,
        b
    )
    .fetch_all(&mut *cx)
    .await?;
    if lignes.len() != 2 {
        return Err(Erreur::Introuvable { entite: "eleve" });
    }
    lignes
        .into_iter()
        .map(|r| {
            let sexe: Sexe = r.sexe.parse()?;
            Ok(FicheLue {
                fiche: Fiche {
                    eleve: r.id,
                    nom: r.nom.clone(),
                    prenom: r.prenom.clone(),
                    date_naissance: r.date_naissance,
                    lieu_naissance: r.lieu_naissance.clone(),
                    nom_pere: r.nom_pere.clone(),
                    nom_mere: r.nom_mere.clone(),
                    matricule_national: r.matricule_national,
                    fusionnee: r.fusionnee_dans_id.is_some(),
                },
                etat: EtatCivilFiche {
                    nom: r.nom,
                    prenom: r.prenom,
                    sexe,
                    date_naissance: r.date_naissance,
                    lieu_naissance: r.lieu_naissance,
                    nom_pere: r.nom_pere,
                    nom_mere: r.nom_mere,
                },
                creee_le: r.created_at,
                utilisateur: r.utilisateur_id,
            })
        })
        .collect()
}

/// Les tuteurs de l'inscription mise de côté que la gardée n'a pas ; le contact principal
/// seulement si la gardée n'en a pas.
async fn recopier_tutelles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    ecartee: Uuid,
    gardee: Uuid,
) -> Result<u64, Erreur> {
    let a_un_contact = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM tutelle WHERE inscription_id = $1 AND contact_principal
                            AND deleted_at IS NULL) AS "existe!""#,
        gardee
    )
    .fetch_one(&mut *cx)
    .await?;
    let manquantes = sqlx::query_scalar!(
        "SELECT t.id FROM tutelle t
          WHERE t.inscription_id = $1 AND t.deleted_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM tutelle g WHERE g.inscription_id = $2
                              AND g.tuteur_id = t.tuteur_id AND g.deleted_at IS NULL)
          ORDER BY t.id",
        ecartee,
        gardee
    )
    .fetch_all(&mut *cx)
    .await?;
    let nouvelles: Vec<Uuid> = manquantes.iter().map(|_| Uuid::now_v7()).collect();
    Ok(sqlx::query!(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien,
                              contact_principal, acces_portail, modifie_par, appareil_id)
         SELECT n.id, t.ecole_id, t.annee_scolaire_id, $3, t.tuteur_id, t.lien,
                t.contact_principal AND NOT $4, t.acces_portail, $5, $6
           FROM unnest($1::uuid[], $2::uuid[]) AS n (ancienne, id)
           JOIN tutelle t ON t.id = n.ancienne",
        &manquantes,
        &nouvelles,
        gardee,
        a_un_contact,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}
