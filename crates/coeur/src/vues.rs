//! Phase 9, P9c (D-058) : les lectures d'écran. Un écran fréquent s'ouvre sur **une**
//! lecture qui donne tout ce qu'il montre, dans l'ordre, valeurs par défaut déjà choisies.
//! Les écritures restent les services existants (`faire_l_appel`, `saisir_notes`,
//! `encaisser`…), qui gardent toutes leurs vérifications.

use domaine::enums::{
    DemiJournee, LienTutelle, ModeAppel, MomentAppel, Sexe, StatutAbsence, StatutInscription,
    TypeAbsence,
};
use domaine::id::{AbsenceId, AttributionId, ClasseId, EleveId, InscriptionId};
use sqlx::PgPool;
use time::{Date, OffsetDateTime};

use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;

// --- Feuille d'appel ------------------------------------------------------------------------

/// Ce que l'appel retient d'un élève. Par défaut : présent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Etat {
    Present,
    Absent,
    Retard,
    Depart,
    /// D122 : exclu temporairement ce jour-là ; la ligne ne se touche pas.
    Exclu,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDAppel {
    pub inscription: InscriptionId,
    /// « BAH Aïssatou », avec le numéro d'homonyme s'il y en a un (D87).
    pub nom_affiche: String,
    pub etat: Etat,
    pub minutes_retard: Option<i16>,
    /// B2 : l'heure d'un départ déjà signalé et le commentaire noté, que l'écran renvoie tels
    /// quels (réenregistrer l'appel retire ce qui n'est pas renvoyé).
    pub heure_depart: Option<time::Time>,
    pub commentaire: Option<String>,
    /// L'absence déjà notée (pour la justifier) et sa version.
    pub absence: Option<AbsenceId>,
    pub version: Option<i64>,
    /// Vrai si l'absence est déjà justifiée (ou en attente d'un justificatif).
    pub justifiee: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MomentDAppel {
    pub demi_journee: DemiJournee,
    /// Pourquoi il n'y a pas cours, si c'est fermé.
    pub ferme: Option<String>,
    /// « Fait par Fanta Sylla à 08:12 », s'il est fait.
    pub fait: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleDAppel {
    pub classe: String,
    pub date: Date,
    pub mode: ModeAppel,
    /// Les moments ouverts ce jour, dans l'ordre ; l'écran les montre en onglets.
    pub moments: Vec<MomentDAppel>,
    /// Le moment affiché : celui demandé, sinon le premier ouvert sans appel, sinon le premier.
    pub demi_journee: Option<DemiJournee>,
    pub attribution: Option<AttributionId>,
    pub lignes: Vec<LigneDAppel>,
    /// « 32 élèves : 30 présents, 2 absents. » ou la raison de la fermeture.
    pub resume: String,
    /// Vrai si le moment affiché peut encore être appelé (ouvert) ; faux s'il est fermé.
    pub ouvert: bool,
    /// B2 (D-060) : ce que l'écran renvoie tel quel à `faire_l_appel`, avec les seuls
    /// manquants ; vide quand on ne peut pas appeler (fermé, ou cours à choisir).
    pub envoi: Option<EnvoiAppel>,
}

/// Le moment à appeler, déjà choisi par le moteur : l'écran n'a rien à décider.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EnvoiAppel {
    pub classe: ClasseId,
    pub demi_journee: DemiJournee,
    pub attribution: Option<AttributionId>,
    /// En mode journée : le premier appel du jour, puis celui de fin de journée (D59).
    pub moment: Option<MomentAppel>,
}

/// La feuille d'appel d'une classe : tous les élèves présents à la date, **présents par
/// défaut**, avec ce qui est déjà noté pour le moment affiché. Mêmes droits que
/// `appel_du_jour` : la direction et la vie scolaire partout, l'enseignant dans ses classes.
pub async fn feuille_d_appel(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    date: Date,
    demi_journee: Option<DemiJournee>,
    attribution: Option<AttributionId>,
) -> Result<FeuilleDAppel, Erreur> {
    let jour = crate::assiduite::lecture::appel_du_jour(pool, ctx, classe, date).await?;
    let mut cx = pool.acquire().await?;
    let nom: String = sqlx::query_scalar!(
        "SELECT nom FROM classe WHERE id = $1 AND ecole_id = $2",
        classe.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let ouverts: Vec<DemiJournee> = DemiJournee::TOUTES
        .iter()
        .copied()
        .filter(|d| match jour.mode {
            ModeAppel::Journee => *d == DemiJournee::Journee,
            _ => *d != DemiJournee::Journee,
        })
        .collect();
    let moments: Vec<MomentDAppel> = ouverts
        .iter()
        .map(|d| MomentDAppel {
            demi_journee: *d,
            ferme: jour
                .fermetures
                .iter()
                .find(|(f, _)| f == d)
                .map(|(_, l)| l.clone()),
            fait: jour
                .appels
                .iter()
                .filter(|a| a.demi_journee == *d && a.attribution == attribution)
                .max_by_key(|a| a.fait_le)
                .map(|a| format!("Fait par {} à {}", a.fait_par, heure(a.fait_le))),
        })
        .collect();
    let choisi = demi_journee
        .filter(|d| ouverts.contains(d))
        .or_else(|| {
            moments
                .iter()
                .find(|m| m.ferme.is_none() && m.fait.is_none())
                .map(|m| m.demi_journee)
        })
        .or_else(|| ouverts.first().copied());
    let ferme = choisi.and_then(|d| {
        moments
            .iter()
            .find(|m| m.demi_journee == d)
            .and_then(|m| m.ferme.clone())
    });

    let eleves = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
            WHERE i.classe_id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL
              AND i.date_entree <= $3 AND (i.date_sortie IS NULL OR i.date_sortie >= $3)
            ORDER BY e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        classe.0,
        ctx.ecole_id.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut lignes = Vec::with_capacity(eleves.len());
    for r in eleves {
        let i = InscriptionId(r.id);
        let absence = choisi.and_then(|d| {
            jour.absences
                .iter()
                .find(|a| a.inscription == i && a.demi_journee == d && a.attribution == attribution)
        });
        let etat = if jour.exclus.contains(&i) {
            Etat::Exclu
        } else {
            match absence.map(|a| a.genre) {
                None => Etat::Present,
                Some(TypeAbsence::Absence) => Etat::Absent,
                Some(TypeAbsence::Retard) => Etat::Retard,
                Some(_) => Etat::Depart,
            }
        };
        lignes.push(LigneDAppel {
            inscription: i,
            nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            etat,
            minutes_retard: absence.and_then(|a| a.minutes_retard),
            heure_depart: absence.and_then(|a| a.heure_depart),
            commentaire: absence.and_then(|a| a.commentaire.clone()),
            absence: absence.map(|a| a.id),
            version: absence.map(|a| a.version),
            justifiee: absence.is_some_and(|a| a.statut != StatutAbsence::NonJustifiee),
        });
    }
    // En mode par cours, l'appel se fait depuis un cours (D-030) : sans lui, rien à envoyer.
    let cours_a_choisir = jour.mode == ModeAppel::Cours && attribution.is_none();
    let resume = match (&ferme, lignes.len()) {
        (None, _) if cours_a_choisir => {
            "En ce moment, l'appel se fait à chaque cours : choisissez le cours.".to_owned()
        }
        (Some(raison), _) => format!("Pas d'appel : {raison}."),
        (None, 0) => "Aucun élève dans cette classe à cette date.".to_owned(),
        (None, n) => {
            let compte = |e: Etat| lignes.iter().filter(|l| l.etat == e).count();
            let mut parts = vec![pluriel(compte(Etat::Present), "présent", "présents")];
            for (e, un, plusieurs) in [
                (Etat::Absent, "absent", "absents"),
                (Etat::Retard, "retard", "retards"),
                (Etat::Depart, "départ", "départs"),
                (Etat::Exclu, "exclu", "exclus"),
            ] {
                if compte(e) > 0 {
                    parts.push(pluriel(compte(e), un, plusieurs));
                }
            }
            format!("{} : {}.", pluriel(n, "élève", "élèves"), parts.join(", "))
        }
    };
    let ouvert = choisi.is_some() && ferme.is_none() && !cours_a_choisir;
    let envoi = choisi.filter(|_| ouvert).map(|d| EnvoiAppel {
        classe,
        demi_journee: d,
        attribution,
        moment: (jour.mode == ModeAppel::Journee).then(|| {
            let debut_fait = jour
                .appels
                .iter()
                .any(|a| a.demi_journee == d && a.moment == Some(MomentAppel::Debut));
            if debut_fait {
                MomentAppel::Fin
            } else {
                MomentAppel::Debut
            }
        }),
    });
    Ok(FeuilleDAppel {
        classe: nom,
        date,
        mode: jour.mode,
        ouvert,
        envoi,
        moments,
        demi_journee: choisi,
        attribution,
        lignes,
        resume,
    })
}

fn heure(t: OffsetDateTime) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

fn pluriel(n: usize, un: &str, plusieurs: &str) -> String {
    format!("{n} {}", if n > 1 { plusieurs } else { un })
}

/// « BAH Aïssatou », « BAH Aïssatou (2) » pour un homonyme de la classe.
pub fn nom_affiche(nom: &str, prenom: &str, suffixe: Option<i16>) -> String {
    match suffixe {
        Some(n) => format!("{} {prenom} ({n})", nom.to_uppercase()),
        None => format!("{} {prenom}", nom.to_uppercase()),
    }
}

// --- Fiche de l'élève -----------------------------------------------------------------------

/// Un chiffre utile sous le nom, qui ouvre l'écran où il se traite.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Pastille {
    pub code: &'static str,
    pub phrase: String,
    pub nombre: i64,
    pub montant: Option<i64>,
    pub ecran: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ContactPrincipal {
    pub nom_affiche: String,
    pub lien: LienTutelle,
    pub telephone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheEleve {
    pub eleve: EleveId,
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    /// « fille, 11 ans » ; l'âge seulement si la date de naissance est connue.
    pub identite: String,
    pub matricule: Option<String>,
    pub annee: String,
    pub classe: Option<String>,
    /// Vide quand l'élève est inscrit ; sinon « Transféré le 03/02/2027. ».
    pub situation: Option<String>,
    pub pastilles: Vec<Pastille>,
    pub contact: Option<ContactPrincipal>,
    /// Vrai si la personne peut modifier l'identité et les tuteurs (`eleve.gerer`) : sinon
    /// l'écran ne montre pas les boutons de modification.
    pub peut_modifier: bool,
    /// Les versions, pour modifier la fiche sans écraser un autre (verrou optimiste).
    pub version_eleve: i64,
    pub version_inscription: i64,
}

/// L'en-tête de la fiche d'un élève de l'école (`ECRANS.md` § 4.3), lisible par qui peut le
/// chercher (`CHERCHEURS`). L'inscription montrée : celle de l'année de travail, sinon la
/// dernière. Chaque pastille a sa permission et n'apparaît pas à zéro.
pub async fn fiche_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    eleve: EleveId,
    le: Date,
) -> Result<FicheEleve, Erreur> {
    let mut cx = pool.acquire().await?;
    crate::scolarite::lecture::exiger_chercheur(&mut cx, ctx).await?;
    let p = droits::de(&mut cx, ctx).await?.permissions();
    let a = |x: &str| p.contains(x);
    let travail = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|(id, _, _)| id.0);
    let r = sqlx::query!(
        r#"SELECT e.nom, e.prenom, e.sexe, e.date_naissance, e.version AS version_eleve,
                  m.matricule AS "matricule?", i.id AS inscription, i.annee_scolaire_id,
                  i.suffixe_homonyme, i.statut, i.date_sortie, i.version, an.libelle AS annee,
                  c.nom AS "classe?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
             JOIN annee an ON an.id = s.annee_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.eleve_id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL
              AND e.deleted_at IS NULL
            ORDER BY (i.annee_scolaire_id = $3) DESC NULLS LAST, s.date_debut DESC,
                     i.date_entree DESC, i.id DESC
            LIMIT 1"#,
        eleve.0,
        ctx.ecole_id.0,
        travail
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "élève" })?;
    let annee = r.annee_scolaire_id;
    let sexe: Sexe = r.sexe.parse()?;
    let genre = match sexe {
        Sexe::Feminin => "fille",
        Sexe::Masculin => "garçon",
    };
    let identite = match r.date_naissance {
        Some(n) => {
            let mut age = le.year() - n.year();
            if (le.month() as u8, le.day()) < (n.month() as u8, n.day()) {
                age -= 1;
            }
            format!("{genre}, {age} ans")
        }
        None => genre.to_owned(),
    };
    let statut: StatutInscription = r.statut.parse()?;
    let quand = r
        .date_sortie
        .map(|d| format!(" le {}", date_fr(d)))
        .unwrap_or_default();
    let situation = match statut {
        StatutInscription::Inscrit => None,
        StatutInscription::Transfere => Some(format!("Transféré{quand}.")),
        StatutInscription::Abandon => Some(format!("A quitté l'école{quand}.")),
        StatutInscription::Exclu => Some(format!("Exclu{quand}.")),
    };

    let mut pastilles = Vec::new();
    if a("absence.justifier") || a("absence.saisir") {
        let n = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM absence x
                 JOIN inscription i ON i.id = x.inscription_id
                WHERE i.eleve_id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
                  AND x.type = 'absence' AND x.statut = 'non_justifiee'
                  AND x.deleted_at IS NULL"#,
            eleve.0,
            ctx.ecole_id.0,
            annee
        )
        .fetch_one(&mut *cx)
        .await?;
        if n > 0 {
            pastilles.push(Pastille {
                code: "absences",
                phrase: format!(
                    "{n} {}",
                    if n > 1 {
                        "absences non justifiées"
                    } else {
                        "absence non justifiée"
                    }
                ),
                nombre: n,
                montant: None,
                ecran: "appel.suivi",
            });
        }
    }
    if [
        "impaye.consulter",
        "paiement.encaisser",
        "frais.gerer",
        "finance.parametrer",
    ]
    .iter()
    .any(|x| a(x))
    {
        let c =
            crate::finances::compte::compte(pool, ctx, InscriptionId(r.inscription), le).await?;
        if c.restant > 0 {
            pastilles.push(Pastille {
                code: "argent",
                phrase: if c.impaye > 0 {
                    format!(
                        "{} à payer, dont {} en retard",
                        gnf(c.restant),
                        gnf(c.impaye)
                    )
                } else {
                    format!("{} à payer", gnf(c.restant))
                },
                nombre: 1,
                montant: Some(c.restant),
                ecran: "argent.frais_eleve",
            });
        }
    }
    if a("discipline.consulter") {
        let n = sqlx::query_scalar!(
            r#"SELECT count(DISTINCT x.id) AS "n!" FROM implication m
                 JOIN incident x ON x.id = m.incident_id
                 JOIN inscription i ON i.id = m.inscription_id
                WHERE i.eleve_id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
                  AND m.role = 'auteur' AND x.statut <> 'classe_sans_suite'
                  AND m.deleted_at IS NULL AND x.deleted_at IS NULL"#,
            eleve.0,
            ctx.ecole_id.0,
            annee
        )
        .fetch_one(&mut *cx)
        .await?;
        if n > 0 {
            pastilles.push(Pastille {
                code: "incidents",
                phrase: format!("{n} {}", if n > 1 { "incidents" } else { "incident" }),
                nombre: n,
                montant: None,
                ecran: "conduite.incidents",
            });
        }
    }
    let contact = sqlx::query!(
        r#"SELECT t.nom, t.prenom, t.telephone, u.lien
             FROM tutelle u JOIN tuteur t ON t.id = u.tuteur_id
            WHERE u.inscription_id = $1 AND u.contact_principal
              AND u.deleted_at IS NULL AND t.deleted_at IS NULL
            LIMIT 1"#,
        r.inscription
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|t| -> Result<ContactPrincipal, Erreur> {
        Ok(ContactPrincipal {
            nom_affiche: nom_affiche(&t.nom, &t.prenom, None),
            lien: t.lien.parse()?,
            telephone: t.telephone,
        })
    })
    .transpose()?;
    Ok(FicheEleve {
        eleve,
        inscription: InscriptionId(r.inscription),
        nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
        identite,
        matricule: r.matricule,
        annee: r.annee,
        classe: r.classe,
        situation,
        pastilles,
        contact,
        peut_modifier: a("eleve.gerer"),
        version_eleve: r.version_eleve,
        version_inscription: r.version,
    })
}

// --- Mes cours -------------------------------------------------------------------------------

/// Un cours de la personne connectée, avec ce qui l'attend aujourd'hui.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MonCours {
    pub classe: ClasseId,
    pub classe_nom: String,
    pub attribution: AttributionId,
    pub matiere: String,
    /// Évaluations passées de ce cours où un élève attend encore sa note.
    pub notes_a_saisir: i64,
    /// Vrai si l'appel de la classe manque encore aujourd'hui.
    pub appel_a_faire: bool,
}

/// Les cours de l'enseignant connecté dans l'année de travail, par classe puis matière : le
/// point d'entrée de « Faire l'appel » et « Saisir des notes » pour lui (D-058). Vide pour
/// qui n'enseigne pas ; la direction choisit parmi toutes les classes (`annee::classes`).
pub async fn mes_cours(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<Vec<MonCours>, Erreur> {
    let mut cx = pool.acquire().await?;
    // Membre de l'école : rien d'autre à exiger, chacun ne lit que ses propres cours.
    droits::de(&mut cx, ctx).await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(Vec::new());
    };
    let sans_appel: Vec<ClasseId> =
        crate::assiduite::lecture::sans_appel(&mut cx, ctx.ecole_id, annee, le)
            .await?
            .into_iter()
            .map(|c| c.classe)
            .collect();
    let lignes = sqlx::query!(
        r#"SELECT c.id AS classe, c.nom AS classe_nom, t.id AS attribution,
                  ma.libelle AS matiere,
                  (SELECT count(*) FROM evaluation e
                     JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
                    WHERE e.attribution_id = t.id AND e.deleted_at IS NULL AND e.date <= $4
                      AND NOT cp.cloturee
                      AND EXISTS (
                          SELECT 1 FROM inscription i
                           WHERE i.classe_id = e.classe_id AND i.deleted_at IS NULL
                             AND i.statut = 'inscrit' AND i.date_entree <= e.date
                             AND (i.date_sortie IS NULL OR i.date_sortie >= e.date)
                             AND NOT EXISTS (
                                 SELECT 1 FROM note n
                                  WHERE n.evaluation_id = e.id AND n.inscription_id = i.id
                                    AND n.deleted_at IS NULL AND n.statut <> 'non_saisie'))
                  ) AS "a_saisir!"
             FROM attribution t
             JOIN enseignant en ON en.id = t.enseignant_id
             JOIN classe c ON c.id = t.classe_id
             JOIN programme p ON p.id = t.programme_id
             JOIN matiere ma ON ma.id = p.matiere_id
            WHERE t.ecole_id = $1 AND c.annee_scolaire_id = $2 AND en.utilisateur_id = $3
              AND t.deleted_at IS NULL AND en.deleted_at IS NULL AND c.deleted_at IS NULL
            ORDER BY c.nom, ma.libelle, t.id"#,
        ctx.ecole_id.0,
        annee.0,
        ctx.utilisateur_id.0,
        le
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|r| MonCours {
            appel_a_faire: sans_appel.contains(&ClasseId(r.classe)),
            classe: ClasseId(r.classe),
            classe_nom: r.classe_nom,
            attribution: AttributionId(r.attribution),
            matiere: r.matiere,
            notes_a_saisir: r.a_saisir,
        })
        .collect())
}

// --- Classes à appeler ----------------------------------------------------------------------

/// Une classe (ou un cours, en mode par cours) que la personne peut appeler ce jour-là.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseAAppeler {
    pub classe: ClasseId,
    pub classe_nom: String,
    /// En mode par cours : le cours, à passer à `feuille_d_appel`.
    pub attribution: Option<AttributionId>,
    pub matiere: Option<String>,
    /// Vrai si un moment ouvert de la journée n'a pas encore son appel.
    pub a_faire: bool,
    /// « Appel à faire » ou « À jour ».
    pub phrase: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AppelsDuJour {
    pub date: Date,
    /// Celles à faire d'abord, puis par nom de classe et matière.
    pub lignes: Vec<ClasseAAppeler>,
    /// « 12 classes à appeler sur 60. » ou la phrase à montrer quand la liste est vide.
    pub resume: String,
}

/// L'entrée de « Faire l'appel » (B2, D-060) : la direction et la vie scolaire
/// (`absence.saisir`) voient toutes les classes de l'année de travail qui ont des élèves ce
/// jour-là ; l'enseignant (`absence.saisir_siennes`) ses classes. En mode par cours, une ligne
/// par cours. Les mêmes droits que `feuille_d_appel` et `faire_l_appel`.
pub async fn classes_a_appeler(
    pool: &PgPool,
    ctx: &Contexte,
    le: Date,
) -> Result<AppelsDuJour, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let partout = d.exiger("absence.saisir").is_ok();
    if !partout {
        d.exiger("absence.saisir_siennes")
            .map_err(|_| Erreur::interdit("absence.saisir"))?;
    }
    let vide = |resume: &str| AppelsDuJour {
        date: le,
        lignes: Vec::new(),
        resume: resume.to_owned(),
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(vide("Aucune année scolaire en cours."));
    };
    let par_cours = crate::assiduite::mode_appel_du(&mut cx, annee, le).await? == ModeAppel::Cours;
    let sans_appel: Vec<ClasseId> =
        crate::assiduite::lecture::sans_appel(&mut cx, ctx.ecole_id, annee, le)
            .await?
            .into_iter()
            .map(|c| c.classe)
            .collect();
    // Une ligne par cours (de la personne, ou de tous si elle appelle partout), ou par classe.
    let lignes = sqlx::query!(
        r#"SELECT c.id AS "classe!", c.nom AS "classe_nom!",
                  t.id AS "attribution?", ma.libelle AS "matiere?"
             FROM classe c
             LEFT JOIN attribution t ON $5 AND t.classe_id = c.id AND t.deleted_at IS NULL
             LEFT JOIN programme p ON p.id = t.programme_id
             LEFT JOIN matiere ma ON ma.id = p.matiere_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND ($5 IS FALSE OR t.id IS NOT NULL)
              AND EXISTS (SELECT 1 FROM inscription i
                           WHERE i.classe_id = c.id AND i.deleted_at IS NULL
                             AND i.date_entree <= $4
                             AND (i.date_sortie IS NULL OR i.date_sortie >= $4))
              AND ($6 OR EXISTS (
                     SELECT 1 FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                      WHERE a.classe_id = c.id AND a.deleted_at IS NULL AND e.deleted_at IS NULL
                        AND e.utilisateur_id = $3 AND (t.id IS NULL OR a.id = t.id)))
            ORDER BY c.nom, ma.libelle, t.id"#,
        ctx.ecole_id.0,
        annee.0,
        ctx.utilisateur_id.0,
        le,
        par_cours,
        partout
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut lignes: Vec<ClasseAAppeler> = lignes
        .into_iter()
        .map(|r| {
            let a_faire = sans_appel.contains(&ClasseId(r.classe));
            ClasseAAppeler {
                classe: ClasseId(r.classe),
                classe_nom: r.classe_nom,
                attribution: r.attribution.map(AttributionId),
                matiere: r.matiere,
                a_faire,
                phrase: if a_faire { "Appel à faire" } else { "À jour" },
            }
        })
        .collect();
    // Tri stable : l'ordre par nom de la requête reste dans chaque groupe.
    lignes.sort_by_key(|l| !l.a_faire);
    let n = lignes.len();
    let a_faire = lignes.iter().filter(|l| l.a_faire).count();
    let quoi = if par_cours {
        ("cours", "cours")
    } else {
        ("classe", "classes")
    };
    let resume = match (n, a_faire) {
        (0, _) => "Aucune classe à appeler aujourd'hui.".to_owned(),
        (_, 0) => "Aucun appel à faire aujourd'hui.".to_owned(),
        (n, k) => format!("{} à appeler sur {n}.", pluriel(k, quoi.0, quoi.1)),
    };
    Ok(AppelsDuJour {
        date: le,
        lignes,
        resume,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_s_affiche_en_capitales() {
        assert_eq!(nom_affiche("Bah", "Aïssatou", None), "BAH Aïssatou");
        assert_eq!(nom_affiche("Bah", "Aïssatou", Some(2)), "BAH Aïssatou (2)");
    }
}
