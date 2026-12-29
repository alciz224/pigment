//! La passe des messages automatiques (section 17 ; D127, D130, D131, D168, D169 ; D-039).
//!
//! **[ADAPTATION]** La référence fait naître le message là où le fait est saisi, et relève
//! par une passe les faits qui dépendent du temps. Ici, une seule passe, lancée avant chaque
//! synchronisation, fait les deux : une famille ne voit un message qu'au cloud, donc après
//! la synchronisation, et rien ne part dehors avant elle ; l'appel, la caisse et la clôture
//! n'ont ainsi rien à savoir des messages.
//!
//! - **Un fait n'est dit qu'une fois** : le message garde le nom de ses faits (`sources`).
//! - **Un fait qui n'a plus lieu se retire** : absence décochée ou requalifiée, reçu annulé,
//!   bulletin annulé — le message est annulé (sans auteur) et quitte les boîtes.
//! - Les comptes de l'école ne sont relus qu'une fois par jour (échéances, retards).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use domaine::enums::{
    CanalExterne, Consequence, DestinatairesRegle, Evenement, FormeExterne, Regroupement,
    StatutAnnee, StatutFrais,
};
use domaine::id::{EcoleId, InscriptionId};
use domaine::messages::{
    DELAI_ECHEANCE_PROCHE, Joignable, ecrire_la_date, ecrire_la_demi_journee, ecrire_le_montant,
    ecrire_le_sms, forme_conseillee, nombre_de_sms, remplir, texte_du_resume,
};
use sqlx::{PgConnection, PgPool};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Erreur;
use crate::finances::{compte, impayes};

/// Ce que la passe a fait.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct RapportPasse {
    pub crees: usize,
    pub annules: u64,
}

struct Modele {
    objet: Option<String>,
    contenu: String,
}

struct Regle {
    evenement: Evenement,
    destinataires: DestinatairesRegle,
    canaux: Vec<CanalExterne>,
    forme: Option<FormeExterne>,
    regroupement: Regroupement,
    heure_envoi: Option<time::Time>,
    validite_heures: Option<i16>,
    actif_depuis: OffsetDateTime,
    portail: Modele,
    externes: HashMap<CanalExterne, String>,
}

/// Un fait à annoncer.
struct Fait {
    cle: String,
    inscription: Uuid,
    /// Un seul tuteur (celui qui a fait la demande), sinon ceux que la règle désigne.
    tuteur: Option<Uuid>,
    valeurs: BTreeMap<&'static str, String>,
}

/// Passe sur chaque année non clôturée qui a une règle.
pub async fn passe_des_messages(
    pool: &PgPool,
    maintenant: OffsetDateTime,
) -> Result<RapportPasse, Erreur> {
    let annees = sqlx::query!(
        "SELECT y.id, y.ecole_id FROM annee_scolaire y
          WHERE y.statut <> $1 AND y.deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM regle_notification r
                         WHERE r.annee_scolaire_id = y.id AND r.deleted_at IS NULL)",
        StatutAnnee::Cloturee.as_str()
    )
    .fetch_all(pool)
    .await?;
    let mut rapport = RapportPasse::default();
    for a in annees {
        let mut tx = pool.begin().await?;
        // Deux passes en même temps (deux synchronisations) : l'une après l'autre.
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended('passe-messages:' || $1::uuid::text, 0))",
            a.id
        )
        .execute(&mut *tx)
        .await?;
        let r = passe_de_l_annee(&mut tx, EcoleId(a.ecole_id), a.id, maintenant).await?;
        tx.commit().await?;
        rapport.crees += r.crees;
        rapport.annules += r.annules;
    }
    Ok(rapport)
}

async fn regles_actives(cx: &mut PgConnection, annee: Uuid) -> Result<Vec<Regle>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT r.id, r.evenement, r.destinataires, r.canaux_externes, r.forme_externe,
                  r.regroupement, r.heure_envoi, r.validite_heures, r.actif_depuis AS "actif_depuis!"
             FROM regle_notification r
            WHERE r.annee_scolaire_id = $1 AND r.actif AND r.deleted_at IS NULL"#,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let ecole = sqlx::query_scalar!("SELECT ecole_id FROM annee_scolaire WHERE id = $1", annee)
        .fetch_one(&mut *cx)
        .await?;
    let allumes: Vec<String> = sqlx::query_scalar!(
        "SELECT canal FROM configuration_canal WHERE ecole_id = $1 AND actif AND deleted_at IS NULL",
        ecole
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut regles = Vec::new();
    for l in lignes {
        let modeles = sqlx::query!(
            "SELECT l.canal, m.objet, m.contenu FROM regle_notification_modele l
               JOIN modele_message m ON m.id = l.modele_message_id
              WHERE l.regle_notification_id = $1 AND l.deleted_at IS NULL
                AND m.deleted_at IS NULL AND m.actif",
            l.id
        )
        .fetch_all(&mut *cx)
        .await?;
        let mut portail = None;
        let mut externes = HashMap::new();
        for m in modeles {
            if m.canal == "portail" {
                portail = Some(Modele {
                    objet: m.objet,
                    contenu: m.contenu,
                });
            } else {
                externes.insert(m.canal.parse::<CanalExterne>()?, m.contenu);
            }
        }
        // Un modèle désactivé ou retiré depuis : la règle se tait plutôt que d'écrire vide.
        let Some(portail) = portail else { continue };
        let canaux = l
            .canaux_externes
            .iter()
            .filter(|c| allumes.contains(c))
            .map(|c| c.parse())
            .collect::<Result<Vec<CanalExterne>, _>>()?;
        regles.push(Regle {
            evenement: l.evenement.parse()?,
            destinataires: l.destinataires.parse()?,
            canaux,
            forme: l.forme_externe.map(|f| f.parse()).transpose()?,
            regroupement: l.regroupement.parse()?,
            heure_envoi: l.heure_envoi,
            validite_heures: l.validite_heures,
            actif_depuis: l.actif_depuis,
            portail,
            externes,
        });
    }
    Ok(regles)
}

/// Les faits déjà dits : les sources des messages automatiques, sauf ceux que la passe a
/// retirés (un fait encore vrai d'un résumé retiré sera redit).
async fn deja_dits(cx: &mut PgConnection, annee: Uuid) -> Result<BTreeSet<String>, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT DISTINCT unnest(sources) AS "cle!" FROM message
            WHERE annee_scolaire_id = $1 AND origine = 'automatique' AND deleted_at IS NULL
              AND (statut <> 'annule' OR annule_par IS NOT NULL)"#,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect())
}

/// Retire les messages dont un fait n'a plus lieu.
async fn retirer(cx: &mut PgConnection, annee: Uuid) -> Result<u64, Erreur> {
    Ok(sqlx::query!(
        r#"UPDATE message m SET statut = 'annule', annule_le = now()
            WHERE m.annee_scolaire_id = $1 AND m.origine = 'automatique' AND m.statut <> 'annule'
              AND m.deleted_at IS NULL
              AND EXISTS (
                  SELECT 1 FROM unnest(m.sources) s
                   WHERE (s LIKE 'absence:%' AND NOT EXISTS (
                              SELECT 1 FROM absence a
                               WHERE a.annee_scolaire_id = $1 AND a.deleted_at IS NULL
                                 AND 'absence:' || a.id || ':' || a.type = s))
                      OR (s LIKE 'paiement:%' AND NOT EXISTS (
                              SELECT 1 FROM paiement p
                               WHERE p.annee_scolaire_id = $1 AND p.deleted_at IS NULL
                                 AND p.statut = 'valide' AND s LIKE 'paiement:' || p.id || ':%'))
                      OR (s LIKE 'bulletin:%' AND NOT EXISTS (
                              SELECT 1 FROM bulletin b
                               WHERE b.annee_scolaire_id = $1 AND b.deleted_at IS NULL
                                 AND b.statut = 'valide' AND 'bulletin:' || b.id = s))
                      OR (s LIKE 'sanction:%' AND NOT EXISTS (
                              SELECT 1 FROM sanction x
                               WHERE x.annee_scolaire_id = $1 AND x.deleted_at IS NULL
                                 AND x.statut = 'prononcee' AND 'sanction:' || x.id = s))
                      OR (s LIKE 'examen_blanc:%' AND NOT EXISTS (
                              SELECT 1 FROM resultat_examen_blanc x
                               WHERE x.annee_scolaire_id = $1 AND x.deleted_at IS NULL
                                 AND x.statut = 'valide' AND 'examen_blanc:' || x.id = s))
                      OR (s LIKE 'seance_modifiee:%' AND NOT EXISTS (
                              SELECT 1 FROM modification_seance x
                               WHERE x.annee_scolaire_id = $1 AND x.deleted_at IS NULL
                                 AND s LIKE 'seance_modifiee:' || x.id || ':%')))"#,
        annee
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}

/// Ce qu'on dit de l'élève dans tout message.
async fn eleves(
    cx: &mut PgConnection,
    annee: Uuid,
) -> Result<HashMap<Uuid, BTreeMap<&'static str, String>>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, c.nom AS "classe?", ec.nom AS ecole
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
             JOIN ecole ec ON ec.id = i.ecole_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.annee_scolaire_id = $1 AND i.deleted_at IS NULL"#,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|l| {
            let mut v = BTreeMap::new();
            v.insert("prenom_eleve", l.prenom);
            v.insert("nom_eleve", l.nom);
            v.insert("ecole", l.ecole);
            if let Some(c) = l.classe {
                v.insert("classe", c);
            }
            (l.id, v)
        })
        .collect())
}

fn heure(t: time::Time) -> String {
    format!("{:02}h{:02}", t.hour(), t.minute())
}

async fn faits_absences(
    cx: &mut PgConnection,
    annee: Uuid,
    r: &Regle,
) -> Result<Vec<Fait>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT a.id, a.type, a.inscription_id, a.date, a.demi_journee, a.minutes_retard,
                  a.heure_depart, mo.libelle AS "motif?"
             FROM absence a LEFT JOIN motif_absence mo ON mo.id = a.motif_absence_id
            WHERE a.annee_scolaire_id = $1 AND a.deleted_at IS NULL AND a.type = $2
              AND a.statut = 'non_justifiee' AND a.created_at >= $3
            ORDER BY a.date, a.created_at"#,
        annee,
        r.evenement.as_str(),
        r.actif_depuis
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|l| {
            let mut v = BTreeMap::new();
            v.insert("date", ecrire_la_date(l.date));
            v.insert(
                "demi_journee",
                ecrire_la_demi_journee(&l.demi_journee).to_owned(),
            );
            if let Some(h) = l.heure_depart {
                v.insert("heure", heure(h));
            } else if let Some(m) = l.minutes_retard {
                v.insert("heure", format!("{m} min de retard"));
            }
            if let Some(m) = l.motif {
                v.insert("motif", m);
            }
            Fait {
                cle: format!("absence:{}:{}", l.id, l.r#type),
                inscription: l.inscription_id,
                tuteur: None,
                valeurs: v,
            }
        })
        .collect())
}

/// Ce qui reste à payer pour l'élève, à la date dite.
async fn compte_de(
    cx: &mut PgConnection,
    ecole: EcoleId,
    inscription: Uuid,
    le: time::Date,
) -> Result<compte::Compte, Erreur> {
    let i = sqlx::query!(
        "SELECT i.eleve_id, i.annee_scolaire_id, y.date_fin FROM inscription i
           JOIN annee_scolaire y ON y.id = i.annee_scolaire_id WHERE i.id = $1",
        inscription
    )
    .fetch_one(&mut *cx)
    .await?;
    compte::compte_de(
        cx,
        ecole,
        InscriptionId(inscription),
        i.eleve_id,
        i.annee_scolaire_id,
        i.date_fin,
        le,
    )
    .await
}

async fn faits_recus(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    r: &Regle,
    aujourd_hui: time::Date,
) -> Result<Vec<Fait>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT p.id, p.numero_recu, p.date_paiement, f.inscription_id, sum(l.montant)::int8 AS "part!"
             FROM paiement p
             JOIN paiement_ligne l ON l.paiement_id = p.id AND l.deleted_at IS NULL
             JOIN frais_du f ON f.id = l.frais_du_id
            WHERE p.annee_scolaire_id = $1 AND p.statut = 'valide' AND p.deleted_at IS NULL
              AND p.created_at >= $2
            GROUP BY p.id, f.inscription_id ORDER BY p.created_at, p.id"#,
        annee,
        r.actif_depuis
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut faits = Vec::new();
    for l in lignes {
        let c = compte_de(cx, ecole, l.inscription_id, aujourd_hui).await?;
        let mut v = BTreeMap::new();
        v.insert("date", ecrire_la_date(l.date_paiement));
        v.insert("montant", ecrire_le_montant(l.part));
        v.insert("numero_recu", l.numero_recu);
        v.insert("solde", ecrire_le_montant(c.restant));
        faits.push(Fait {
            cle: format!("paiement:{}:{}", l.id, l.inscription_id),
            inscription: l.inscription_id,
            tuteur: None,
            valeurs: v,
        });
    }
    Ok(faits)
}

async fn faits_demandes(
    cx: &mut PgConnection,
    annee: Uuid,
    r: &Regle,
) -> Result<Vec<Fait>, Erreur> {
    let lignes = sqlx::query!(
        "SELECT x.id, x.statut, x.reponse, x.traitee_le, d.inscription_id, d.tuteur_id, d.type
           FROM reponse_demande x JOIN demande_portail d ON d.id = x.demande_portail_id
          WHERE x.annee_scolaire_id = $1 AND x.deleted_at IS NULL
            AND x.statut IN ('acceptee', 'refusee') AND x.traitee_le >= $2
          ORDER BY x.traitee_le",
        annee,
        r.actif_depuis
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|l| {
            let decision = if l.statut == "acceptee" {
                "Demande acceptée."
            } else {
                "Demande refusée."
            };
            let motif = match l.reponse.as_deref().map(str::trim) {
                // Un message n'est ni accepté ni refusé : on y répond, ou on l'a lu.
                Some(t) if l.r#type == "message" && !t.is_empty() => t.to_owned(),
                _ if l.r#type == "message" => "Votre message a été lu.".to_owned(),
                Some(t) if !t.is_empty() => format!("{decision} {t}"),
                _ => decision.to_owned(),
            };
            let mut v = BTreeMap::new();
            v.insert("date", ecrire_la_date(l.traitee_le.date()));
            v.insert("motif", motif);
            Fait {
                cle: format!("demande:{}", l.id),
                inscription: l.inscription_id,
                // **[AMÉLIORATION]** La réponse va à qui a demandé, pas à tous les tuteurs.
                tuteur: Some(l.tuteur_id),
                valeurs: v,
            }
        })
        .collect())
}

/// T7 D2 : une sanction visible sur le portail est annoncée à la famille ; annulée, le
/// message se retire. Le texte dit le type (« Retenue »), jamais l'incident ni le motif
/// écrit **[HYPOTHÈSE]** : le détail se lit sur le portail.
async fn faits_sanctions(
    cx: &mut PgConnection,
    annee: Uuid,
    r: &Regle,
) -> Result<Vec<Fait>, Erreur> {
    Ok(sqlx::query!(
        "SELECT s.id, s.inscription_id, s.date_decision, t.libelle
           FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
          WHERE s.annee_scolaire_id = $1 AND s.statut = 'prononcee' AND s.deleted_at IS NULL
            AND s.visible_famille AND s.created_at >= $2
          ORDER BY s.created_at, s.id",
        annee,
        r.actif_depuis
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let mut v = BTreeMap::new();
        v.insert("date", ecrire_la_date(l.date_decision));
        v.insert("motif", l.libelle);
        Fait {
            cle: format!("sanction:{}", l.id),
            inscription: l.inscription_id,
            tuteur: None,
            valeurs: v,
        }
    })
    .collect())
}

/// M11a (D-047) : un résultat d'examen blanc publié. Une session rouverte annule ses
/// résultats : le message se retire ; la republication en dit un nouveau.
async fn faits_examens_blancs(
    cx: &mut PgConnection,
    annee: Uuid,
    r: &Regle,
) -> Result<Vec<Fait>, Erreur> {
    Ok(sqlx::query!(
        "SELECT x.id, x.inscription_id, s.libelle, x.date_generation
           FROM resultat_examen_blanc x JOIN session_examen_blanc s ON s.id = x.session_id
          WHERE x.annee_scolaire_id = $1 AND x.statut = 'valide' AND x.deleted_at IS NULL
            AND s.statut = 'publiee' AND x.created_at >= $2
          ORDER BY x.created_at, x.id",
        annee,
        r.actif_depuis
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let mut v = BTreeMap::new();
        v.insert("date", ecrire_la_date(l.date_generation.date()));
        v.insert("motif", l.libelle);
        Fait {
            cle: format!("examen_blanc:{}", l.id),
            inscription: l.inscription_id,
            tuteur: None,
            valeurs: v,
        }
    })
    .collect())
}

/// M9b (D105, D-050) : un cours annulé ou déplacé, dit aux familles des élèves de la classe,
/// s'il n'est pas déjà passé ; un remplacement ou un changement de salle se lit sur le
/// portail sans message **[HYPOTHÈSE]**. Le changement retiré, le message se retire.
async fn faits_seances_modifiees(
    cx: &mut PgConnection,
    annee: Uuid,
    r: &Regle,
    aujourd_hui: time::Date,
) -> Result<Vec<Fait>, Erreur> {
    Ok(sqlx::query!(
        "SELECT m.id, m.type, m.date, m.nouvelle_date, m.nouvelle_heure_debut, s.heure_debut,
                mt.libelle AS matiere, i.id AS inscription
           FROM modification_seance m
           JOIN seance s ON s.id = m.seance_id
           JOIN attribution a ON a.id = s.attribution_id
           JOIN programme g ON g.id = a.programme_id
           JOIN matiere mt ON mt.id = g.matiere_id
           JOIN inscription i ON i.classe_id = s.classe_id AND i.statut = 'inscrit'
                             AND i.deleted_at IS NULL
          WHERE m.annee_scolaire_id = $1 AND m.deleted_at IS NULL
            AND m.type IN ('annulation', 'deplacement') AND m.created_at >= $2
            AND m.date >= $3
          ORDER BY m.created_at, m.id, i.id",
        annee,
        r.actif_depuis,
        aujourd_hui
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let mut v = BTreeMap::new();
        v.insert("date", ecrire_la_date(l.date));
        v.insert("heure", heure(l.heure_debut));
        let motif = match (l.nouvelle_date, l.nouvelle_heure_debut) {
            (Some(d), Some(h)) => format!(
                "{} déplacé au {} à {}",
                l.matiere,
                ecrire_la_date(d),
                heure(h)
            ),
            _ => format!("{} annulé", l.matiere),
        };
        v.insert("motif", motif);
        Fait {
            cle: format!("seance_modifiee:{}:{}", l.id, l.inscription),
            inscription: l.inscription,
            tuteur: None,
            valeurs: v,
        }
    })
    .collect())
}

async fn faits_bulletins(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    r: &Regle,
    aujourd_hui: time::Date,
    dits: &BTreeSet<String>,
) -> Result<Vec<Fait>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT b.id, b.inscription_id, (b.moyenne_generale * 100)::int8 AS "moyenne?",
                  (b.base_notation * 100)::int8 AS "base!", b.date_generation,
                  p.libelle AS periode, i.eleve_id
             FROM bulletin b
             JOIN calendrier_periode cp ON cp.id = b.calendrier_periode_id
             JOIN periode p ON p.id = cp.periode_id
             JOIN inscription i ON i.id = b.inscription_id
            WHERE b.annee_scolaire_id = $1 AND b.statut = 'valide' AND b.deleted_at IS NULL
              AND b.created_at >= $2
            ORDER BY b.created_at"#,
        annee,
        r.actif_depuis
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut faits = Vec::new();
    for l in lignes {
        let cle = format!("bulletin:{}", l.id);
        if dits.contains(&cle) {
            continue;
        }
        // D68 : un bulletin dont la délivrance est bloquée par un impayé est annoncé le jour
        // où le blocage tombe.
        let s =
            impayes::situation(cx, ecole, l.inscription_id, l.eleve_id, annee, aujourd_hui).await?;
        if s.consequences
            .contains(&Consequence::BloquerDelivranceBulletin)
        {
            continue;
        }
        let mut v = BTreeMap::new();
        v.insert("date", ecrire_la_date(l.date_generation.date()));
        v.insert("periode", l.periode);
        if let Some(m) = l.moyenne {
            let base = if l.base % 100 == 0 {
                (l.base / 100).to_string()
            } else {
                format!("{},{:02}", l.base / 100, l.base % 100)
            };
            v.insert("moyenne", format!("{},{:02}/{base}", m / 100, m % 100));
        }
        faits.push(Fait {
            cle,
            inscription: l.inscription_id,
            tuteur: None,
            valeurs: v,
        });
    }
    Ok(faits)
}

/// D52, D169 : un élève a atteint le seuil d'absences non justifiées de l'école, dit une fois
/// par période, pendant la période (sur le bulletin, il est trop tard). Sans seuil, rien. Il faut
/// une absence notée depuis l'activation : pas de rafale le premier jour.
async fn faits_seuil(
    cx: &mut PgConnection,
    annee: Uuid,
    r: &Regle,
    aujourd_hui: time::Date,
) -> Result<Vec<Fait>, Erreur> {
    Ok(sqlx::query!(
        r#"WITH en_cours AS (
               SELECT DISTINCT ON (c.id) c.cycle_id, cp.id, cp.date_debut,
                      least(cp.date_fin, $3::date) AS au, p.libelle
                 FROM calendrier c
                 JOIN calendrier_periode cp ON cp.calendrier_id = c.id AND cp.deleted_at IS NULL
                 JOIN periode p ON p.id = cp.periode_id
                WHERE c.annee_scolaire_id = $1 AND c.deleted_at IS NULL AND cp.date_debut <= $3
                ORDER BY c.id, cp.date_debut DESC)
           SELECT i.id, t.id AS periode, t.libelle, k.absences_non_justifiees AS "n!"
             FROM annee_scolaire y
             JOIN inscription i ON i.annee_scolaire_id = y.id AND i.statut = 'inscrit'
                               AND i.deleted_at IS NULL
             JOIN niveau v ON v.id = i.niveau_id
             JOIN en_cours t ON t.cycle_id = v.cycle_id
             CROSS JOIN LATERAL compteurs_absences(i.id, t.date_debut, t.au) k
            WHERE y.id = $1 AND k.absences_non_justifiees >= y.seuil_alerte_absences
              AND EXISTS (SELECT 1 FROM absence a
                           WHERE a.inscription_id = i.id AND a.type = 'absence'
                             AND a.deleted_at IS NULL AND a.created_at >= $2
                             AND a.date BETWEEN t.date_debut AND t.au)
            ORDER BY i.id"#,
        annee,
        r.actif_depuis,
        aujourd_hui
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let mut v = BTreeMap::new();
        v.insert("date", ecrire_la_date(aujourd_hui));
        v.insert("periode", l.libelle);
        v.insert(
            "motif",
            format!(
                "{} demi-journée{} sans justification",
                l.n,
                if l.n > 1 { "s" } else { "" }
            ),
        );
        Fait {
            cle: format!("seuil:{}:{}", l.id, l.periode),
            inscription: l.id,
            tuteur: None,
            valeurs: v,
        }
    })
    .collect())
}

/// Une fois par jour : les échéances qui approchent (D169) et celles en retard.
async fn faits_echeances(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    proche: Option<&Regle>,
    retard: Option<&Regle>,
    aujourd_hui: time::Date,
) -> Result<(Vec<Fait>, Vec<Fait>), Erreur> {
    let relue = sqlx::query_scalar!(
        "SELECT relue_le FROM relecture_comptes WHERE annee_scolaire_id = $1 AND deleted_at IS NULL",
        annee
    )
    .fetch_optional(&mut *cx)
    .await?;
    if relue.is_some_and(|d| d >= aujourd_hui) || (proche.is_none() && retard.is_none()) {
        return Ok((Vec::new(), Vec::new()));
    }
    let inscriptions = sqlx::query_scalar!(
        "SELECT id FROM inscription
          WHERE annee_scolaire_id = $1 AND statut = 'inscrit' AND deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM frais_du f WHERE f.inscription_id = inscription.id
                          AND f.statut = 'actif' AND f.deleted_at IS NULL)",
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let (mut a_venir, mut en_retard) = (Vec::new(), Vec::new());
    for i in inscriptions {
        let c = compte_de(cx, ecole, i, aujourd_hui).await?;
        for f in &c.frais {
            if f.statut != StatutFrais::Actif {
                continue;
            }
            for e in &f.echeances {
                if e.reste() <= 0 {
                    continue;
                }
                let jours = (e.date_limite - aujourd_hui).whole_days();
                let mut v = BTreeMap::new();
                v.insert("date", ecrire_la_date(aujourd_hui));
                v.insert("echeance", ecrire_la_date(e.date_limite));
                v.insert("montant", ecrire_le_montant(e.reste()));
                v.insert("solde", ecrire_le_montant(c.restant));
                v.insert("motif", f.libelle.clone());
                if (0..=DELAI_ECHEANCE_PROCHE).contains(&jours) && proche.is_some() {
                    a_venir.push(Fait {
                        cle: format!("echeance:{}:{}", f.id.0, e.date_limite),
                        inscription: i,
                        tuteur: None,
                        valeurs: v,
                    });
                } else if jours < 0
                    && let Some(r) = retard
                    // **[HYPOTHÈSE]** Pas de rappel pour une échéance passée avant l'activation.
                    && e.date_limite >= r.actif_depuis.date()
                {
                    en_retard.push(Fait {
                        cle: format!("impaye:{}:{}", f.id.0, e.date_limite),
                        inscription: i,
                        tuteur: None,
                        valeurs: v,
                    });
                }
            }
        }
    }
    sqlx::query!(
        "INSERT INTO relecture_comptes (id, ecole_id, annee_scolaire_id, relue_le)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (annee_scolaire_id) DO UPDATE SET relue_le = EXCLUDED.relue_le",
        Uuid::now_v7(),
        ecole.0,
        annee,
        aujourd_hui
    )
    .execute(&mut *cx)
    .await?;
    Ok((a_venir, en_retard))
}

struct AEcrire {
    inscription: Uuid,
    tuteur: Option<Uuid>,
    sources: Vec<String>,
    lignes: Vec<BTreeMap<&'static str, String>>,
}

async fn ecrire(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    r: &Regle,
    a: AEcrire,
    maintenant: OffsetDateTime,
) -> Result<bool, Erreur> {
    let tuteurs = sqlx::query!(
        "SELECT u.id, u.telephone, u.whatsapp, u.email, u.canal_prefere,
                u.consentement_whatsapp, u.refuse_messages_automatiques
           FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id AND u.deleted_at IS NULL
          WHERE t.inscription_id = $1 AND t.deleted_at IS NULL
            AND CASE WHEN $2::uuid IS NOT NULL THEN u.id = $2
                     WHEN $3 = 'contact_principal' THEN t.contact_principal
                     ELSE t.acces_portail END
          ORDER BY u.nom, u.prenom, u.id",
        a.inscription,
        a.tuteur,
        r.destinataires.as_str()
    )
    .fetch_all(&mut *cx)
    .await?;
    if tuteurs.is_empty() {
        return Ok(false);
    }
    let remplir_tout = |modele: &str| {
        let textes: Vec<String> = a.lignes.iter().map(|v| remplir(modele, v)).collect();
        texte_du_resume(&textes)
    };
    let contenu = remplir_tout(&r.portail.contenu);
    let objet = r.portail.objet.as_deref().map(|o| remplir(o, &a.lignes[0]));
    // Un résumé de plusieurs faits, ou une réponse écrite à un parent (jusqu'à 2 000 signes),
    // ne coûte jamais plus d'un SMS : au-delà, c'est l'avis.
    let tient = |c: CanalExterne, texte: &str| {
        c != CanalExterne::Sms
            || (a.lignes.len() == 1 && r.evenement != Evenement::DemandeTraitee)
            || nombre_de_sms(&ecrire_le_sms(texte)) <= 1
    };
    let externes: BTreeMap<&str, String> = r
        .canaux
        .iter()
        .filter(|_| r.forme != Some(FormeExterne::Avis))
        .filter_map(|c| r.externes.get(c).map(|m| (*c, remplir_tout(m))))
        .filter(|(c, texte)| tient(*c, texte))
        .map(|(c, texte)| (c.as_str(), texte))
        .collect();
    let forme = r.forme.unwrap_or_else(|| forme_conseillee(&contenu));
    let differe = if r.canaux.is_empty() {
        None
    } else {
        super::reglages::silence_de(cx, ecole.0)
            .await?
            .prochaine_ouverture(maintenant)
    };
    let perime = r
        .validite_heures
        .map(|h| maintenant + Duration::hours(i64::from(h)));
    let id = Uuid::now_v7();
    let canaux: Vec<String> = r.canaux.iter().map(|c| c.as_str().to_owned()).collect();
    sqlx::query!(
        "INSERT INTO message (id, ecole_id, annee_scolaire_id, origine, evenement, public,
                              inscription_id, objet, contenu, canaux_externes, forme_externe,
                              programme_pour, perime_le, statut, textes_externes, sources)
         VALUES ($1, $2, $3, 'automatique', $4, 'tuteurs_eleve', $5, $6, $7, $8, $9, $10, $11,
                 'en_file', $12, $13)",
        id,
        ecole.0,
        annee,
        r.evenement.as_str(),
        a.inscription,
        objet,
        contenu,
        &canaux,
        forme.as_str(),
        differe,
        perime,
        (!externes.is_empty()).then(|| serde_json::json!(externes)),
        &a.sources
    )
    .execute(&mut *cx)
    .await?;
    for t in tuteurs {
        let j = Joignable {
            telephone: t.telephone,
            whatsapp: t.whatsapp,
            email: t.email,
            canal_prefere: Some(t.canal_prefere.parse()?),
            consentement_whatsapp: t.consentement_whatsapp,
            refuse_messages_automatiques: t.refuse_messages_automatiques,
        };
        let adresse = j
            .canaux(&r.canaux, true)
            .first()
            .and_then(|c| j.adresse(*c))
            .map(str::to_owned);
        sqlx::query!(
            "INSERT INTO destinataire_message (id, ecole_id, annee_scolaire_id, message_id,
                                               tuteur_id, inscription_id, adresse)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            Uuid::now_v7(),
            ecole.0,
            annee,
            id,
            t.id,
            a.inscription,
            adresse
        )
        .execute(&mut *cx)
        .await?;
    }
    Ok(true)
}

async fn passe_de_l_annee(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: Uuid,
    maintenant: OffsetDateTime,
) -> Result<RapportPasse, Erreur> {
    let mut rapport = RapportPasse {
        crees: 0,
        annules: retirer(cx, annee).await?,
    };
    let regles = regles_actives(cx, annee).await?;
    if regles.is_empty() {
        return Ok(rapport);
    }
    let aujourd_hui = maintenant.date();
    let dits = deja_dits(cx, annee).await?;
    let eleves = eleves(cx, annee).await?;
    let regle = |e: Evenement| regles.iter().find(|r| r.evenement == e);
    // Les comptes ne se relisent qu'une fois par jour : pas avant l'heure du résumé, sinon ce
    // qu'on y trouve se perd, tous les jours.
    let (proche, retard) = (regle(Evenement::EcheanceProche), regle(Evenement::Impaye));
    let trop_tot = [proche, retard]
        .into_iter()
        .flatten()
        .any(|r| r.heure_envoi.is_some_and(|h| maintenant.time() < h));
    let (a_venir, en_retard) = if trop_tot {
        (Vec::new(), Vec::new())
    } else {
        faits_echeances(cx, ecole, annee, proche, retard, aujourd_hui).await?
    };
    let mut par_echeance = Some((a_venir, en_retard));
    for r in &regles {
        let faits = match r.evenement {
            Evenement::Absence | Evenement::Retard | Evenement::DepartAnticipe => {
                faits_absences(cx, annee, r).await?
            }
            Evenement::RecuPaiement => faits_recus(cx, ecole, annee, r, aujourd_hui).await?,
            Evenement::DemandeTraitee => faits_demandes(cx, annee, r).await?,
            Evenement::Sanction => faits_sanctions(cx, annee, r).await?,
            Evenement::ResultatExamenBlanc => faits_examens_blancs(cx, annee, r).await?,
            Evenement::SeanceModifiee => faits_seances_modifiees(cx, annee, r, aujourd_hui).await?,
            Evenement::BulletinDisponible => {
                faits_bulletins(cx, ecole, annee, r, aujourd_hui, &dits).await?
            }
            Evenement::EcheanceProche => par_echeance
                .as_mut()
                .map(|(a, _)| std::mem::take(a))
                .unwrap_or_default(),
            Evenement::Impaye => par_echeance
                .as_mut()
                .map(|(_, b)| std::mem::take(b))
                .unwrap_or_default(),
            Evenement::SeuilAbsences => faits_seuil(cx, annee, r, aujourd_hui).await?,
        };
        let nouveaux: Vec<Fait> = faits
            .into_iter()
            .filter(|f| !dits.contains(&f.cle))
            .collect();
        let valeurs = |f: Fait| -> (Uuid, Option<Uuid>, String, BTreeMap<&'static str, String>) {
            let mut v = eleves.get(&f.inscription).cloned().unwrap_or_default();
            v.extend(f.valeurs);
            (f.inscription, f.tuteur, f.cle, v)
        };
        let a_ecrire: Vec<AEcrire> = match r.regroupement {
            Regroupement::Immediat => nouveaux
                .into_iter()
                .map(|f| {
                    let (inscription, tuteur, cle, v) = valeurs(f);
                    AEcrire {
                        inscription,
                        tuteur,
                        sources: vec![cle],
                        lignes: vec![v],
                    }
                })
                .collect(),
            Regroupement::ResumeQuotidien => {
                let venue = r.heure_envoi.is_some_and(|h| maintenant.time() >= h);
                if !venue {
                    Vec::new()
                } else {
                    let mut groupes: BTreeMap<(Uuid, Option<Uuid>), AEcrire> = BTreeMap::new();
                    for f in nouveaux {
                        let (inscription, tuteur, cle, v) = valeurs(f);
                        let resume = format!(
                            "resume:{}:{inscription}:{aujourd_hui}",
                            r.evenement.as_str()
                        );
                        // Ce qui arrive après le résumé du jour attend celui du lendemain.
                        if dits.contains(&resume) {
                            continue;
                        }
                        let g = groupes
                            .entry((inscription, tuteur))
                            .or_insert_with(|| AEcrire {
                                inscription,
                                tuteur,
                                sources: vec![resume],
                                lignes: Vec::new(),
                            });
                        g.sources.push(cle);
                        g.lignes.push(v);
                    }
                    groupes.into_values().collect()
                }
            }
        };
        for a in a_ecrire {
            if ecrire(cx, ecole, annee, r, a, maintenant).await? {
                rapport.crees += 1;
            }
        }
    }
    Ok(rapport)
}
