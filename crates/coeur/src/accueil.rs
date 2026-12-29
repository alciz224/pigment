//! Phase 9, P9b (D-057) : ce qui ouvre l'application — les cartes « Aujourd'hui » de la
//! personne connectée, et l'assistant de rentrée.
//!
//! **[AMÉLIORATION]** Une carte n'existe que s'il y a quelque chose à faire (nombre > 0) et si
//! la personne a la permission de le faire. Chaque carte porte tout ce que l'écran affiche :
//! un titre, un nombre, une phrase déjà rédigée, l'écran à ouvrir (code du catalogue), son
//! importance, et un montant en GNF s'il y en a un. L'application n'a rien à calculer ni à
//! rédiger. Les comptages reprennent les lectures existantes, ou leurs requêtes.

use std::collections::BTreeSet;

use domaine::id::{AnneeScolaireId, EcoleId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::scolarite::reinscription::{annees_ouvertes, precedente};

/// Une carte importante passe avant les autres et se montre en couleur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Importance {
    Importante,
    Normale,
}

/// Une tâche du jour.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Carte {
    /// Stable, pour l'application (icône, tests) ; jamais montré.
    pub code: &'static str,
    pub titre: &'static str,
    pub nombre: i64,
    /// La phrase à montrer telle quelle.
    pub phrase: String,
    /// Le code de l'écran à ouvrir (catalogue des écrans, D-056).
    pub ecran: &'static str,
    pub importance: Importance,
    /// En GNF entiers, s'il y a un montant à montrer.
    pub montant: Option<i64>,
}

/// L'écran « Aujourd'hui ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Aujourdhui {
    /// « Bonjour Mamadou ».
    pub salutation: String,
    pub date: Date,
    /// Le libellé de l'année en cours (ou en préparation), s'il y en a une.
    pub annee: Option<String>,
    /// Vide : « Rien ne vous attend aujourd'hui. »
    pub cartes: Vec<Carte>,
    /// La phrase à montrer quand il n'y a aucune carte.
    pub rien: &'static str,
}

/// `900 000 GNF` (espaces insécables entre les milliers).
pub fn gnf(montant: i64) -> String {
    format!("{}\u{a0}GNF", nombre(montant))
}

/// `4 172` (espaces insécables entre les milliers), pour tout nombre d'une phrase.
pub fn nombre(n: i64) -> String {
    let chiffres = n.unsigned_abs().to_string();
    let mut groupes = Vec::new();
    let mut fin = chiffres.len();
    while fin > 3 {
        groupes.push(&chiffres[fin - 3..fin]);
        fin -= 3;
    }
    groupes.push(&chiffres[..fin]);
    groupes.reverse();
    let signe = if n < 0 { "-" } else { "" };
    format!("{signe}{}", groupes.join("\u{a0}"))
}

/// Au-delà, on signale que rien ne part plus au cloud **[HYPOTHÈSE]** (D-096).
pub const JOURS_SANS_CLOUD: i64 = 3;

fn accorder(n: i64, un: &str, plusieurs: &str) -> String {
    if n > 1 {
        format!("{} {plusieurs}", nombre(n))
    } else {
        format!("{n} {un}")
    }
}

/// L'année de travail de l'école : celle en cours, sinon la première en préparation : la
/// suivante ne compte qu'après la clôture de l'ancienne (D90 de la référence, D-089).
pub(crate) async fn annee_de_travail(
    cx: &mut PgConnection,
    ecole: EcoleId,
) -> Result<Option<(AnneeScolaireId, String, String)>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT s.id, a.libelle, s.statut
             FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
            WHERE s.ecole_id = $1 AND s.deleted_at IS NULL AND s.statut IN ('en_cours', 'preparation')
            ORDER BY (s.statut = 'en_cours') DESC, s.date_debut
            LIMIT 1"#,
        ecole.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|r| (AnneeScolaireId(r.id), r.libelle, r.statut)))
}

/// Les cartes du jour `le` de la personne connectée.
pub async fn aujourdhui(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<Aujourdhui, Erreur> {
    let mut cx = pool.acquire().await?;
    let permissions = droits::de(&mut cx, ctx).await?.permissions();
    let a = |p: &str| permissions.contains(p);
    let prenom: String = sqlx::query_scalar!(
        "SELECT prenom FROM utilisateur WHERE id = $1",
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let annee = annee_de_travail(&mut cx, ctx.ecole_id).await?;
    let mut cartes = Vec::new();
    let mut carte = |code, titre, nombre: i64, phrase: String, ecran, importance, montant| {
        if nombre > 0 {
            cartes.push(Carte {
                code,
                titre,
                nombre,
                phrase,
                ecran,
                importance,
                montant,
            });
        }
    };
    use Importance::{Importante, Normale};

    // Préparer l'année : tant que l'assistant a des étapes à faire.
    if a("annee.gerer") {
        let r = etapes(&mut cx, ctx.ecole_id).await?;
        let reste = r.total - r.faites;
        carte(
            "rentree",
            "Préparer l'année",
            reste,
            format!(
                "{} sur {} : il reste {}.",
                accorder(r.faites, "étape faite", "étapes faites"),
                r.total,
                accorder(reste, "étape", "étapes")
            ),
            "aujourdhui.rentree",
            Importante,
            None,
        );
    }

    // Les élèves de l'an dernier pas encore réinscrits, jusqu'à un mois après la rentrée ; les
    // autres sont alors simplement partis (D-044 point 8, D-089).
    if a("eleve.gerer")
        && let Some(suivante) = annees_ouvertes(&mut cx, ctx).await?.into_iter().next()
        && le <= suivante.debut.saturating_add(time::Duration::days(30))
        && let Some(avant) = precedente(&mut cx, ctx, suivante.id).await?
    {
        let n = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM inscription i
                 JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
                                          AND d.decision IN ('admis', 'redouble')
                 JOIN niveau v ON v.id = d.niveau_suivant_id
                 JOIN ecole_cycle ec ON ec.ecole_id = i.ecole_id AND ec.cycle_id = v.cycle_id
                                    AND ec.deleted_at IS NULL
                WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
                  AND i.deleted_at IS NULL
                  AND NOT EXISTS (SELECT 1 FROM inscription x
                                   WHERE x.eleve_id = i.eleve_id AND x.annee_scolaire_id = $3
                                     AND x.deleted_at IS NULL)"#,
            ctx.ecole_id.0,
            avant,
            suivante.id.0
        )
        .fetch_one(&mut *cx)
        .await?;
        carte(
            "reinscriptions",
            "Réinscriptions",
            n,
            format!(
                "{} à réinscrire en {}.",
                accorder(n, "élève", "élèves"),
                suivante.libelle
            ),
            "eleves.reinscrire",
            Normale,
            None,
        );
    }

    // L'année est finie : les résultats des examens nationaux arrivent, même après la clôture
    // (D34, D-106).
    if a(crate::examens::nationaux::SAISIR) {
        let n = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM decision_fin_annee d
                 JOIN annee_scolaire s ON s.id = d.annee_scolaire_id AND s.date_fin < $2
                                      AND s.deleted_at IS NULL
                 JOIN inscription i ON i.id = d.inscription_id AND i.statut = 'inscrit'
                                   AND i.deleted_at IS NULL
                WHERE d.ecole_id = $1 AND d.decision = 'en_attente_examen'
                  AND d.deleted_at IS NULL"#,
            ctx.ecole_id.0,
            le
        )
        .fetch_one(&mut *cx)
        .await?;
        carte(
            "resultats_examens",
            "Résultats d'examens",
            n,
            format!(
                "{} un résultat d'examen national.",
                accorder(n, "élève attend", "élèves attendent")
            ),
            "notes.examens_nationaux",
            Normale,
            None,
        );
    }

    if let Some((annee, _, _)) = &annee {
        let annee = *annee;
        // L'appel : ses classes pour l'enseignant (D-030 : à faire) ; une information pour
        // la direction, jamais une alerte.
        if a("absence.saisir_siennes") && !a("absence.saisir") {
            let siennes = classes_de(&mut cx, ctx, annee).await?;
            let manquent: Vec<String> =
                crate::assiduite::lecture::sans_appel(&mut cx, ctx.ecole_id, annee, le)
                    .await?
                    .into_iter()
                    .filter(|c| siennes.contains(&c.classe.0))
                    .map(|c| c.nom)
                    .collect();
            carte(
                "appel",
                "Faire l'appel",
                manquent.len() as i64,
                format!("Appel à faire : {}.", manquent.join(", ")),
                "appel.faire",
                Importante,
                None,
            );
        } else if a("absence.saisir") || a("absence.justifier") {
            let n = crate::assiduite::lecture::sans_appel(&mut cx, ctx.ecole_id, annee, le)
                .await?
                .len() as i64;
            carte(
                "classes_sans_appel",
                "Classes sans appel",
                n,
                format!(
                    "{} pas encore d'appel aujourd'hui.",
                    accorder(n, "classe n'a", "classes n'ont")
                ),
                "appel.suivi",
                Normale,
                None,
            );
        }

        if a("evaluation.gerer_siennes") {
            let n = sqlx::query_scalar!(
                // Celui qui doit la noter aujourd'hui : le correcteur désigné d'un examen
                // blanc, sinon l'enseignant actuel de la matière. Un examen publié n'attend plus.
                r#"SELECT count(*) AS "n!" FROM evaluation e
                     JOIN attribution t ON t.id = e.attribution_id
                     LEFT JOIN epreuve_examen_blanc b ON b.id = e.epreuve_examen_blanc_id
                     LEFT JOIN session_examen_blanc s ON s.id = b.session_id
                     JOIN enseignant en ON en.id = coalesce(b.correcteur_id, t.enseignant_id)
                                       AND en.deleted_at IS NULL
                     JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
                    WHERE e.ecole_id = $1 AND e.annee_scolaire_id = $2 AND e.deleted_at IS NULL
                      AND s.statut IS DISTINCT FROM 'publiee'
                      AND en.utilisateur_id = $3 AND e.date <= $4 AND NOT cp.cloturee
                      AND EXISTS (
                          SELECT 1 FROM inscription i
                           WHERE i.classe_id = e.classe_id AND i.deleted_at IS NULL
                             AND i.statut = 'inscrit' AND i.date_entree <= e.date
                             AND (i.date_sortie IS NULL OR i.date_sortie >= e.date)
                             AND NOT EXISTS (
                                 SELECT 1 FROM note n
                                  WHERE n.evaluation_id = e.id AND n.inscription_id = i.id
                                    AND n.deleted_at IS NULL AND n.statut <> 'non_saisie'))"#,
                ctx.ecole_id.0,
                annee.0,
                ctx.utilisateur_id.0,
                le
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "notes",
                "Notes à saisir",
                n,
                format!(
                    "{} encore des notes.",
                    accorder(n, "évaluation attend", "évaluations attendent")
                ),
                "notes.saisir",
                Importante,
                None,
            );
        }

        if a("periode.cloturer") {
            let finies: Vec<String> = sqlx::query_scalar!(
                r#"SELECT DISTINCT p.libelle FROM calendrier_periode cp
                     JOIN periode p ON p.id = cp.periode_id
                    WHERE cp.ecole_id = $1 AND cp.annee_scolaire_id = $2
                      AND cp.deleted_at IS NULL AND NOT cp.cloturee AND cp.date_fin < $3
                    ORDER BY p.libelle"#,
                ctx.ecole_id.0,
                annee.0,
                le
            )
            .fetch_all(&mut *cx)
            .await?;
            carte(
                "periode",
                "Période à clôturer",
                finies.len() as i64,
                format!(
                    "{} : la période est finie, les bulletins attendent sa clôture.",
                    finies.join(", ")
                ),
                "notes.cloturer",
                Importante,
                None,
            );
        }

        if a("reouverture.fermer") {
            let n = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM reouverture_periode
                    WHERE ecole_id = $1 AND annee_scolaire_id = $2
                      AND fermee_le IS NULL AND deleted_at IS NULL"#,
                ctx.ecole_id.0,
                annee.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "reouvertures",
                "Réouverture à terminer",
                n,
                format!(
                    "{} : {} bulletins attendent.",
                    accorder(n, "classe rouverte", "classes rouvertes"),
                    if n > 1 { "leurs" } else { "ses" }
                ),
                "notes.cloturer",
                Importante,
                None,
            );
        }

        if a("decision.gerer") {
            // Toutes les périodes de la classe clôturées, aucune rouverte (D-023 point 2).
            let n = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM inscription i JOIN classe c ON c.id = i.classe_id
                    WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
                      AND i.deleted_at IS NULL
                      AND NOT EXISTS (SELECT 1 FROM decision_fin_annee d
                                       WHERE d.inscription_id = i.id AND d.deleted_at IS NULL)
                      AND EXISTS (SELECT 1 FROM calendrier k
                                   WHERE k.annee_scolaire_id = c.annee_scolaire_id
                                     AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL)
                      AND NOT EXISTS (SELECT 1 FROM calendrier k
                                        JOIN calendrier_periode cp ON cp.calendrier_id = k.id
                                       WHERE k.annee_scolaire_id = c.annee_scolaire_id
                                         AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
                                         AND cp.deleted_at IS NULL AND NOT cp.cloturee)
                      AND NOT EXISTS (SELECT 1 FROM reouverture_periode r
                                       WHERE r.classe_id = c.id AND r.fermee_le IS NULL
                                         AND r.deleted_at IS NULL)"#,
                ctx.ecole_id.0,
                annee.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "decisions",
                "Décisions de fin d'année",
                n,
                format!(
                    "{} une décision : admis ou redouble.",
                    accorder(n, "élève attend", "élèves attendent")
                ),
                "notes.fin_d_annee",
                Importante,
                None,
            );
        }

        if a("caisse.arreter") {
            let r = sqlx::query!(
                r#"SELECT count(*) AS "n!", coalesce(sum(montant), 0)::bigint AS "total!"
                     FROM paiement
                    WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND encaisse_par = $3
                      AND statut = 'valide' AND arrete_caisse_id IS NULL
                      AND date_paiement <= $4 AND deleted_at IS NULL"#,
                ctx.ecole_id.0,
                annee.0,
                ctx.utilisateur_id.0,
                le
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "caisse",
                "Ma caisse",
                r.n,
                format!(
                    "{}, {} : à arrêter avant de partir.",
                    accorder(r.n, "reçu", "reçus"),
                    gnf(r.total)
                ),
                "argent.caisse",
                Normale,
                Some(r.total),
            );
        }

        if a("caisse.valider") {
            let n = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM arrete_caisse
                    WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'brouillon'
                      AND deleted_at IS NULL"#,
                ctx.ecole_id.0,
                annee.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "arretes",
                "Arrêtés à valider",
                n,
                format!(
                    "{} votre validation.",
                    accorder(n, "arrêté de caisse attend", "arrêtés de caisse attendent")
                ),
                "argent.arretes",
                Importante,
                None,
            );
        }

        if a("impaye.consulter") {
            let liste = crate::finances::impayes::impayes(pool, ctx, annee, le).await?;
            let total: i64 = liste.iter().map(|i| i.impaye).sum();
            carte(
                "impayes",
                "Impayés",
                liste.len() as i64,
                format!(
                    "{} en retard de paiement, {} en tout.",
                    accorder(liste.len() as i64, "élève", "élèves"),
                    gnf(total)
                ),
                "argent.impayes",
                Normale,
                Some(total),
            );
        }

        if a("demande_portail.traiter") {
            let n = sqlx::query_scalar!(
                // Toute année encore ouverte : un parent écrit aussi pour la rentrée d'après.
                r#"SELECT count(*) AS "n!" FROM demande_portail d
                     JOIN annee_scolaire y ON y.id = d.annee_scolaire_id AND y.statut <> 'cloturee'
                    WHERE d.ecole_id = $1 AND d.deleted_at IS NULL
                      AND d.retiree_le IS NULL
                      AND NOT EXISTS (SELECT 1 FROM reponse_demande r
                                       WHERE r.demande_portail_id = d.id AND r.deleted_at IS NULL
                                         AND r.statut <> 'prise_en_charge')"#,
                ctx.ecole_id.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "demandes",
                "Demandes des parents",
                n,
                format!(
                    "{} une réponse.",
                    accorder(n, "demande attend", "demandes attendent")
                ),
                "messages.demandes",
                Importante,
                None,
            );
        }

        if a("discipline.consulter") {
            let n = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM incident
                    WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'signale'
                      AND deleted_at IS NULL"#,
                ctx.ecole_id.0,
                annee.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "incidents",
                "Incidents à traiter",
                n,
                format!(
                    "{} sans suite pour l'instant.",
                    accorder(n, "incident signalé", "incidents signalés")
                ),
                "conduite.incidents",
                Normale,
                None,
            );
        }
    }

    // L'emploi du temps en consultation (D106) : les avis à lire pour la direction ; pour
    // l'enseignant, la semaine sur laquelle il n'a encore rien dit.
    if let Some((annee, _, _)) = &annee {
        if a("emploi_du_temps.gerer") {
            let n = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM avis_enseignant a
                     JOIN version_emploi_du_temps v ON v.id = a.version_id
                    WHERE v.annee_scolaire_id = $1 AND v.ecole_id = $2
                      AND v.statut = 'en_consultation' AND v.deleted_at IS NULL
                      AND a.statut = 'envoye' AND a.deleted_at IS NULL"#,
                annee.0,
                ctx.ecole_id.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "avis_edt",
                "Avis des enseignants",
                n,
                format!(
                    "{} sur l'emploi du temps.",
                    accorder(n, "avis à lire", "avis à lire")
                ),
                "edt.construire",
                Normale,
                None,
            );
        }
        // D105 : un cours dont l'enseignant est absent aujourd'hui, sans décision.
        if a("seance.modifier") {
            let n = sqlx::query_scalar!(
                r#"WITH e AS MATERIALIZED (SELECT * FROM edt_du_jour($1, $2))
                   SELECT count(DISTINCT e.seance_id) AS "n!" FROM absence_enseignant ab
                     JOIN e ON e.enseignant_id = ab.enseignant_id
                          AND edt_demi(e.heure_debut) = ab.demi_journee
                          AND e.etat NOT IN ('annulation', 'deplacement')
                    WHERE ab.annee_scolaire_id = $1 AND ab.date = $2 AND ab.type = 'absence'
                      AND ab.deleted_at IS NULL"#,
                annee.0,
                le
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "edt_absents",
                "Cours sans enseignant",
                n,
                format!(
                    "{} aujourd'hui : l'enseignant est absent.",
                    accorder(n, "cours à régler", "cours à régler")
                ),
                "edt.changements",
                Importante,
                None,
            );
        }
        if a("disponibilite.gerer") {
            let n = crate::emploi_du_temps::enseignants::cours_genes(&mut cx, annee.0, None, le)
                .await?
                .len() as i64;
            carte(
                "edt_genes",
                "Enseignants indisponibles",
                n,
                format!(
                    "{} à une heure où l'enseignant ne peut pas venir.",
                    accorder(n, "cours prévu", "cours prévus")
                ),
                "edt.disponibilites",
                Importante,
                None,
            );
        }
        if a("emploi_du_temps.consulter_siennes") {
            let n = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM version_emploi_du_temps v
                     JOIN enseignant t ON t.ecole_id = v.ecole_id AND t.utilisateur_id = $3
                                      AND t.deleted_at IS NULL
                    WHERE v.annee_scolaire_id = $1 AND v.ecole_id = $2
                      AND v.statut = 'en_consultation' AND v.deleted_at IS NULL
                      AND NOT EXISTS (SELECT 1 FROM avis_enseignant a WHERE a.version_id = v.id
                                         AND a.enseignant_id = t.id AND a.deleted_at IS NULL)"#,
                annee.0,
                ctx.ecole_id.0,
                ctx.utilisateur_id.0
            )
            .fetch_one(&mut *cx)
            .await?;
            carte(
                "edt_propose",
                "Emploi du temps proposé",
                n,
                "Une nouvelle semaine est proposée\u{a0}: la regarder et donner votre avis.".into(),
                "edt.voir",
                Normale,
                None,
            );
        }
    }

    if a("conflit.consulter") || a("conflit.resoudre") {
        // Seules les tables sensibles attendent quelqu'un ; une unicité se lève seule.
        let n = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM conflit_sync
                WHERE motif = 'version' AND statut = 'en_attente' AND deleted_at IS NULL"#
        )
        .fetch_one(&mut *cx)
        .await?;
        carte(
            "conflits",
            "Synchronisation",
            n,
            format!(
                "{} avec le cloud à trancher.",
                accorder(n, "désaccord", "désaccords")
            ),
            "reglages.synchro",
            Normale,
            None,
        );
    }

    // D-097 : une note saisie sur un téléphone et changée ici entre-temps (D38).
    if a("conflit.consulter") || a("conflit.resoudre") {
        let n = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM geste_recu WHERE statut = 'conflit'"#
        )
        .fetch_one(&mut *cx)
        .await?;
        carte(
            "saisies",
            "Saisies des téléphones",
            n,
            format!(
                "{} à trancher : des notes ont changé ici entre-temps.",
                accorder(n, "saisie", "saisies")
            ),
            "reglages.appareils",
            Normale,
            None,
        );
    }

    // D-096 : le cloud ne reçoit plus rien. Les désaccords, eux, ont leur carte.
    if a("appareil.gerer") || a("conflit.consulter") || a("conflit.resoudre") {
        let l = sqlx::query!(
            r#"SELECT coalesce(p.reussie_le, l.liee_le) AS "depuis!",
                      coalesce(p.resultat = 'refusee', false) AS "refusee!"
                 FROM liaison_cloud l LEFT JOIN passe_synchro p ON p.id = l.id"#
        )
        .fetch_optional(&mut *cx)
        .await?;
        if let Some(l) = l {
            let jours = (le - l.depuis.date()).whole_days();
            let (n, phrase) = if l.refusee {
                (
                    1,
                    "Le cloud refuse l'échange : la clé est à revoir.".to_owned(),
                )
            } else if jours >= JOURS_SANS_CLOUD {
                (
                    jours,
                    format!("Rien n'est parti au cloud depuis {jours} jours."),
                )
            } else {
                (0, String::new())
            };
            carte(
                "synchro",
                "Synchronisation",
                n,
                phrase,
                "reglages.synchro",
                Importante,
                None,
            );
        }
    }

    // D130 : crédit épuisé, les envois attendent et la direction est alertée.
    if a("communication.consulter") {
        let n = sqlx::query_scalar!(
            r#"WITH vides AS MATERIALIZED (
                   SELECT c.canal FROM configuration_canal c
                    WHERE c.ecole_id = $1 AND c.actif AND c.mode = 'plateforme'
                      AND c.deleted_at IS NULL
                      AND coalesce((SELECT sum(k.unites) FROM mouvement_credit k
                                     WHERE k.ecole_id = c.ecole_id AND k.canal = c.canal
                                       AND k.deleted_at IS NULL), 0) <= 0)
               SELECT count(*) AS "n!" FROM envoi_message e
                 JOIN destinataire_message d ON d.id = e.destinataire_message_id
                 JOIN message m ON m.id = d.message_id AND m.statut = 'en_file'
                WHERE e.ecole_id = $1 AND e.statut = 'en_attente' AND e.deleted_at IS NULL
                  AND e.canal IN (SELECT canal FROM vides)"#,
            ctx.ecole_id.0
        )
        .fetch_one(&mut *cx)
        .await?;
        carte(
            "credit",
            "Crédit épuisé",
            n,
            format!(
                "{} du crédit pour partir.",
                accorder(n, "envoi attend", "envois attendent")
            ),
            "messages.suivi",
            Importante,
            None,
        );
    }

    // Chacun lit sa boîte (sans permission, comme `boite_personnel`).
    let n = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM messages_recus($1, $2) WHERE a_lire"#,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    carte(
        "messages",
        "Messages",
        n,
        accorder(n, "message à lire.", "messages à lire."),
        "messages.boite",
        Normale,
        None,
    );

    // Les importantes d'abord, sinon l'ordre ci-dessus (tri stable).
    cartes.sort_by_key(|c| c.importance);
    Ok(Aujourdhui {
        salutation: format!("Bonjour {prenom}"),
        date: le,
        annee: annee.map(|(_, libelle, _)| libelle),
        cartes,
        rien: "Rien ne vous attend aujourd'hui.",
    })
}

/// Les classes où la personne a un cours : là où `faire_l_appel` la laisse faire l'appel
/// (`exiger_droit`, référence `peut_faire_l_appel`).
async fn classes_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<BTreeSet<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT c.id AS "id!" FROM classe c
             JOIN enseignant en ON en.ecole_id = c.ecole_id AND en.utilisateur_id = $3
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND en.deleted_at IS NULL
              AND EXISTS (SELECT 1 FROM attribution t
                           WHERE t.classe_id = c.id AND t.enseignant_id = en.id
                             AND t.deleted_at IS NULL)"#,
        ctx.ecole_id.0,
        annee.0,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect())
}

// --- Assistant de rentrée -------------------------------------------------------------------

/// Une étape de la préparation de l'année, dans l'ordre où elle se fait.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Etape {
    pub code: &'static str,
    pub titre: &'static str,
    pub fait: bool,
    /// Ce qui est déjà là, ou ce qui manque, en une phrase.
    pub detail: String,
    /// L'écran où la faire.
    pub ecran: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Rentree {
    pub annee: Option<String>,
    pub etapes: Vec<Etape>,
    pub faites: i64,
    pub total: i64,
    /// La première étape à faire : le bouton « Continuer ».
    pub suivante: Option<&'static str>,
}

/// L'assistant de rentrée : les réglages de l'année, dans l'ordre, cochés quand ils sont faits.
/// Il ne fait rien lui-même : chaque étape ouvre l'écran qui la fait.
pub async fn rentree(pool: &PgPool, ctx: &Contexte) -> Result<Rentree, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let p = d.permissions();
    if ![
        "annee.gerer",
        "classe.gerer",
        "finance.parametrer",
        "eleve.gerer",
    ]
    .iter()
    .any(|x| p.contains(*x))
    {
        d.exiger("annee.gerer")?;
    }
    etapes(&mut cx, ctx.ecole_id).await
}

async fn etapes(cx: &mut PgConnection, ecole: EcoleId) -> Result<Rentree, Erreur> {
    let annee = annee_de_travail(cx, ecole).await?;
    let a = annee.as_ref().map(|(id, _, _)| id.0);
    let r = sqlx::query!(
        r#"SELECT
             (SELECT localite_id IS NOT NULL FROM ecole WHERE id = $1) AS "situee!",
             (SELECT count(*) FROM ecole_cycle WHERE ecole_id = $1 AND deleted_at IS NULL) AS "cycles!",
             (SELECT count(*) FROM calendrier_periode
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "periodes!",
             (SELECT count(*) FROM classe
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "classes!",
             (SELECT count(*) FROM programme
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "programme!",
             (SELECT count(*) FROM enseignant
               WHERE ecole_id = $1 AND actif AND deleted_at IS NULL) AS "enseignants!",
             (SELECT count(*) FROM classe c
               WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM attribution t
                                  JOIN enseignant e ON e.id = t.enseignant_id AND e.actif
                                  WHERE t.classe_id = c.id AND t.deleted_at IS NULL)) AS "sans_enseignant!",
             (SELECT count(*) FROM tarif
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "tarifs!",
             (SELECT count(*) FROM ecole_mode_paiement
               WHERE ecole_id = $1 AND deleted_at IS NULL) AS "modes!",
             (SELECT count(*) FROM inscription
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'inscrit'
                 AND deleted_at IS NULL) AS "inscrits!",
             (SELECT count(*) FROM inscription
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'inscrit'
                 AND classe_id IS NULL AND deleted_at IS NULL) AS "sans_classe!",
             (SELECT count(*) FROM appareil
               WHERE ecole_id = $1 AND type IN ('poste', 'mobile') AND actif
                 AND deleted_at IS NULL) AS "appareils!""#,
        ecole.0,
        a
    )
    .fetch_one(&mut *cx)
    .await?;
    let ouverte = annee.is_some();
    let demarree = annee.as_ref().is_some_and(|(_, _, s)| s == "en_cours");
    let compte = |n: i64, un: &str, plusieurs: &str| {
        if n == 0 {
            "Rien pour l'instant.".to_owned()
        } else {
            format!("{}.", accorder(n, un, plusieurs))
        }
    };
    let etape = |code, titre, fait, detail: String, ecran| Etape {
        code,
        titre,
        fait,
        detail,
        ecran,
    };
    let etapes = vec![
        etape(
            "ecole",
            "Situer l'école",
            r.situee,
            if r.situee {
                "La région, la préfecture et la commune sont connues.".into()
            } else {
                "Dire où se trouve l'école.".into()
            },
            "reglages.ecole",
        ),
        etape(
            "cycles",
            "Choisir les cycles",
            r.cycles > 0,
            compte(r.cycles, "cycle", "cycles"),
            "reglages.ecole",
        ),
        etape(
            "annee",
            "Ouvrir l'année",
            ouverte,
            match &annee {
                Some((_, libelle, _)) => format!("Année {libelle}."),
                None => "Aucune année ouverte.".into(),
            },
            "reglages.annee",
        ),
        etape(
            "periodes",
            "Poser les périodes",
            r.periodes > 0,
            compte(r.periodes, "période", "périodes"),
            "reglages.annee",
        ),
        etape(
            "classes",
            "Créer les classes",
            r.classes > 0,
            compte(r.classes, "classe", "classes"),
            "reglages.classes",
        ),
        etape(
            "programme",
            "Poser le programme",
            r.programme > 0,
            compte(r.programme, "matière au programme", "matières au programme"),
            "reglages.classes",
        ),
        etape(
            "enseignants",
            "Enregistrer les enseignants",
            r.enseignants > 0,
            compte(r.enseignants, "enseignant", "enseignants"),
            "reglages.personnel",
        ),
        etape(
            "attributions",
            "Dire qui enseigne quoi",
            r.classes > 0 && r.sans_enseignant == 0,
            if r.classes == 0 {
                "Après les classes.".into()
            } else if r.sans_enseignant == 0 {
                "Chaque classe a ses enseignants.".into()
            } else {
                format!(
                    "{} encore sans enseignant.",
                    accorder(r.sans_enseignant, "classe", "classes")
                )
            },
            "reglages.classes",
        ),
        etape(
            "frais",
            "Fixer les frais",
            r.tarifs > 0,
            compte(r.tarifs, "tarif", "tarifs"),
            "reglages.frais",
        ),
        etape(
            "modes",
            "Choisir les modes de paiement",
            r.modes > 0,
            compte(r.modes, "mode accepté", "modes acceptés"),
            "reglages.frais",
        ),
        etape(
            "eleves",
            "Inscrire les élèves",
            r.inscrits > 0,
            compte(r.inscrits, "élève inscrit", "élèves inscrits"),
            "eleves.importer",
        ),
        etape(
            "repartition",
            "Placer les élèves dans les classes",
            r.inscrits > 0 && r.sans_classe == 0,
            if r.inscrits == 0 {
                "Après les inscriptions.".into()
            } else if r.sans_classe == 0 {
                "Chaque élève a sa classe.".into()
            } else {
                format!(
                    "{} encore sans classe.",
                    accorder(r.sans_classe, "élève", "élèves")
                )
            },
            "eleves.classes",
        ),
        etape(
            "appareils",
            "Inscrire les postes et les téléphones",
            r.appareils > 0,
            compte(r.appareils, "appareil", "appareils"),
            "reglages.appareils",
        ),
        etape(
            "demarrer",
            "Démarrer l'année",
            demarree,
            if demarree {
                "L'année est en cours.".into()
            } else {
                "Quand tout est prêt : les notes, l'appel et la caisse s'ouvrent.".into()
            },
            "reglages.annee",
        ),
    ];
    let faites = etapes.iter().filter(|e| e.fait).count() as i64;
    Ok(Rentree {
        annee: annee.map(|(_, libelle, _)| libelle),
        suivante: etapes.iter().find(|e| !e.fait).map(|e| e.code),
        total: etapes.len() as i64,
        faites,
        etapes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_montants_s_ecrivent_en_gnf() {
        assert_eq!(gnf(0), "0\u{a0}GNF");
        assert_eq!(gnf(950), "950\u{a0}GNF");
        assert_eq!(gnf(900_000), "900\u{a0}000\u{a0}GNF");
        assert_eq!(gnf(3_450_000), "3\u{a0}450\u{a0}000\u{a0}GNF");
        assert_eq!(gnf(-25_000), "-25\u{a0}000\u{a0}GNF");
    }

    #[test]
    fn un_ou_plusieurs() {
        assert_eq!(accorder(1, "reçu", "reçus"), "1 reçu");
        assert_eq!(accorder(3, "reçu", "reçus"), "3 reçus");
        assert_eq!(accorder(4172, "reçu", "reçus"), "4\u{a0}172 reçus");
    }
}
