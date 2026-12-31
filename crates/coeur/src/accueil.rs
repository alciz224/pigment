//! Phase 9, P9b (D-057) : ce qui ouvre l'application — les cartes « Aujourd'hui » de la
//! personne connectée. L'assistant de rentrée est dans `vues::rentree` (D-107).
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
use crate::vues::rentree::{self, QuelleAnnee, REVENIR, restent_a_reinscrire};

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

    // Préparer l'année : ce que la personne peut y faire maintenant (D-107).
    if a("annee.gerer") {
        let r = rentree::lire(&mut cx, ctx, &permissions, QuelleAnnee::default(), le).await?;
        carte(
            "rentree",
            "Préparer l'année",
            r.restantes,
            format!(
                "{}. Ensuite : {}.",
                r.avancement.libelle,
                minuscule(r.titre_suivante().unwrap_or_default())
            ),
            "aujourdhui.rentree",
            if r.pressant { Importante } else { Normale },
            None,
        );
    }

    // Les élèves de l'an dernier pas encore réinscrits, jusqu'à un mois après la rentrée ; les
    // autres sont alors simplement partis (D-044 point 8, D-089).
    if a("eleve.gerer")
        && let Some(suivante) = annees_ouvertes(&mut cx, ctx).await?.into_iter().next()
        && le <= suivante.debut.saturating_add(REVENIR)
        && let Some(avant) = precedente(&mut cx, ctx, suivante.id).await?
    {
        let (n, _) = restent_a_reinscrire(&mut cx, ctx, avant, suivante.id.0).await?;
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

        // Ceux qui ne viennent plus : la direction décide (D156, D-046 point 7).
        if a("eleve.gerer") {
            let n = crate::vues::departs::a_decider(&mut cx, ctx, annee, le).await?;
            carte(
                "partis_sans_exeat",
                "Élèves qui ne viennent plus",
                n,
                format!(
                    "{} depuis longtemps : décider pour chacun.",
                    accorder(n, "élève est absent", "élèves sont absents")
                ),
                "eleves.depart",
                Normale,
                None,
            );
        }

        // Un dossier reçu qui n'est pas celui de l'ancienne école (D-046 point 2, D-110).
        if a("transfert.gerer") {
            let n = crate::vues::arrivees::a_verifier(&mut cx, ctx).await?;
            carte(
                "dossiers_a_verifier",
                "Dossiers à vérifier",
                n,
                format!(
                    "{} de celui de l'ancienne école.",
                    accorder(
                        n,
                        "dossier reçu est différent",
                        "dossiers reçus sont différents"
                    )
                ),
                "eleves.arrivee",
                Normale,
                None,
            );
        }

        // Deux fiches qui se ressemblent (D94, D-112) : sans cette carte, personne n'irait voir.
        if a("eleve.fusionner_local") {
            let n = crate::vues::doublons::en_attente(&mut cx, ctx).await?;
            carte(
                "fiches_en_double",
                "Fiches en double",
                n,
                format!(
                    "{} : dire si c'est le même enfant.",
                    if n > 1 {
                        format!("{} paires de fiches se ressemblent", nombre(n))
                    } else {
                        "Deux fiches se ressemblent".to_owned()
                    }
                ),
                "eleves.doublons",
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

        if a("compte_portail.gerer") {
            let n =
                crate::vues::comptes_parents::a_recommencer(&mut cx, ctx.ecole_id, annee).await?;
            carte(
                "comptes_parents",
                "Comptes des parents",
                n,
                format!(
                    "{} : la famille montre un nouveau code.",
                    accorder(n, "code refusé", "codes refusés")
                ),
                "eleves.portail",
                Normale,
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

fn minuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or(String::new(), |p| p.to_lowercase().chain(c).collect())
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
