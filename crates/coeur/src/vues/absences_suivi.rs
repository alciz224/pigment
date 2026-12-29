//! « Absences à suivre » (B13, D-071) : les absences, retards et départs de l'année à
//! justifier ou déjà décidés, les élèves au-dessus du seuil d'alerte (D52), les classes sans
//! appel du jour (une information, D-030), et de quoi agir : justifier, noter un justificatif
//! déposé, refuser (D50, D51), écrire au tuteur. Une ligne par élève, jour et type : la
//! journée se tranche en une fois (D58). Le moteur rédige tout.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{DemiJournee, Justificatif, Sexe, StatutAbsence, StatutNote, TypeAbsence};
use domaine::id::{AbsenceId, ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::impayes::ecrire_aux_tuteurs;
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::{nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::assiduite::justification::{BilanJustification, DemandeJustification, justifier};
use crate::assiduite::lecture::{classes_sans_appel, motifs_absence};
use crate::contexte::Contexte;
use crate::emploi_du_temps::nom_du_jour;

/// Le groupe choisi par une carte de filtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeSuivi {
    /// Non justifiées et justificatifs déposés.
    #[default]
    ATraiter,
    Deposes,
    Seuil,
    Decidees,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeSuivi {
    pub groupe: Option<GroupeSuivi>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteSuivi {
    pub groupe: GroupeSuivi,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Un choix d'une liste : motif national ou justificatif.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneSuivi {
    /// L'absence à désigner et sa version (jamais montrées) ; les autres lignes du jour
    /// suivent (D58).
    pub absence: AbsenceId,
    pub version: i64,
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub matricule: Option<String>,
    pub classe: String,
    /// « mardi 22/12/2026 · journée ».
    pub quand: String,
    /// « Absence », « Retard de 15 min », « Départ à 10 h 30 », « Absence · 3 cours ».
    pub quoi: String,
    pub statut: StatutAbsence,
    /// « Non justifiée », « Justificatif déposé », « Justifiée », « Refusée ».
    pub etat: &'static str,
    pub ton: &'static str,
    /// « Maladie · certificat médical · commentaire ».
    pub motif: Option<String>,
    pub motif_code: Option<String>,
    pub justificatif: Option<Justificatif>,
    /// « Encore 5 jours pour justifier », « Dernier jour pour justifier », « Délai dépassé ».
    pub delai: Option<String>,
    pub delai_depasse: bool,
    /// Ce que la personne peut décider ici.
    pub peut_justifier: bool,
    pub peut_deposer: bool,
    pub peut_refuser: bool,
    /// Pourquoi elle ne peut pas : « Délai dépassé : seul le directeur peut encore trancher. »
    pub pourquoi_pas: Option<String>,
    pub au_dessus_du_seuil: bool,
    /// Une demande du parent par le portail, pas encore tranchée (D78).
    pub demande_parent: Option<String>,
    /// « BAH Mariama · 622 00 00 00 ».
    pub contact: Option<String>,
    pub ecrire_a: Option<InscriptionId>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranSuivi {
    pub titre: String,
    /// « 4 absences à traiter · délai de justification : 7 jours ».
    pub resume: String,
    /// « Pas d'appel aujourd'hui : CM2 B (matin, après-midi). C'est une information… »
    pub sans_appel: Option<String>,
    /// « Seuil d'alerte : 4 demi-journées non justifiées sur le 1er trimestre. »
    pub seuil: Option<String>,
    pub cartes: Vec<CarteSuivi>,
    pub classes: Vec<ClasseFiltre>,
    pub motifs: Vec<Choix>,
    pub justificatifs: Vec<Choix>,
    pub lignes: Vec<LigneSuivi>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub peut_justifier: bool,
    pub peut_ecrire: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn etat(s: StatutAbsence) -> (&'static str, &'static str) {
    match s {
        StatutAbsence::NonJustifiee => ("Non justifiée", "attention"),
        StatutAbsence::EnAttente => ("Justificatif déposé", "neutre"),
        StatutAbsence::Justifiee => ("Justifiée", "bon"),
        StatutAbsence::Refusee => ("Refusée", "alerte"),
    }
}

pub fn libelle_justificatif(j: Justificatif) -> &'static str {
    match j {
        Justificatif::CertificatMedical => "certificat médical",
        Justificatif::MotTuteur => "mot du tuteur",
        Justificatif::Convocation => "convocation",
        Justificatif::Autre => "autre pièce",
    }
}

pub(super) fn demi(d: DemiJournee) -> &'static str {
    match d {
        DemiJournee::Matin => "matin",
        DemiJournee::ApresMidi => "après-midi",
        DemiJournee::Journee => "journée",
    }
}

fn ordre_demi(d: DemiJournee) -> u8 {
    match d {
        DemiJournee::Matin => 0,
        DemiJournee::ApresMidi => 1,
        DemiJournee::Journee => 2,
    }
}

fn jour_fr(d: Date) -> String {
    format!(
        "{} {}",
        nom_du_jour(i16::from(d.weekday().number_from_monday())),
        date_fr(d)
    )
}

/// L'écran « Absences à suivre ». `absence.justifier` ou `absence.saisir`.
pub async fn ecran_suivi(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSuivi,
    le: Date,
) -> Result<EcranSuivi, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    if droits.exiger("absence.justifier").is_err() {
        droits.exiger("absence.saisir")?;
    }
    let p = droits.permissions();
    let peut_justifier = p.contains("absence.justifier");
    let hors_delai = p.contains("absence.justifier_hors_delai");
    let peut_ecrire = p.contains("message.envoyer");
    let groupe = d.groupe.unwrap_or_default();
    let filtre = groupe != GroupeSuivi::ATraiter
        || d.classe.is_some()
        || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty());
    let mut ecran = EcranSuivi {
        titre: "Absences à suivre".into(),
        resume: String::new(),
        sans_appel: None,
        seuil: None,
        cartes: Vec::new(),
        classes: Vec::new(),
        motifs: motifs_absence(pool)
            .await?
            .into_iter()
            .map(|m| Choix {
                code: m.code,
                libelle: m.libelle,
            })
            .collect(),
        justificatifs: [
            Justificatif::CertificatMedical,
            Justificatif::MotTuteur,
            Justificatif::Convocation,
            Justificatif::Autre,
        ]
        .into_iter()
        .map(|j| {
            let l = libelle_justificatif(j);
            Choix {
                code: j.as_str().into(),
                libelle: format!("{}{}", l[..1].to_uppercase(), &l[1..]),
            }
        })
        .collect(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre,
        peut_justifier,
        peut_ecrire,
        fait: None,
        bloque: None,
    };
    // Par libellé, « Autre » en dernier.
    ecran
        .motifs
        .sort_by_key(|m| (m.code == "AUTRE", cle_de_comparaison(&m.libelle)));
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        ecran.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(ecran);
    };
    let reglage = sqlx::query!(
        "SELECT delai_justification_jours, seuil_alerte_absences, date_debut
           FROM annee_scolaire WHERE id = $1 AND ecole_id = $2",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let delai = i64::from(reglage.delai_justification_jours);

    // Les classes sans appel du jour : une information (D-030, point 2).
    let manquent = classes_sans_appel(pool, ctx, annee, le).await?;
    if !manquent.is_empty() {
        let noms: Vec<String> = manquent
            .iter()
            .map(|c| {
                let mut x = c.manquants.clone();
                x.sort_by_key(|d| ordre_demi(*d));
                let m: Vec<&str> = x.iter().map(|d| demi(*d)).collect();
                format!("{} ({})", c.nom, m.join(", "))
            })
            .collect();
        ecran.sans_appel = Some(format!(
            "Pas d'appel aujourd'hui : {}. C'est une information, pas une faute.",
            noms.join(", ")
        ));
    }

    // Le seuil d'alerte, sur la période du jour (D52) **[HYPOTHÈSE]** : sinon depuis la rentrée.
    let mut au_dessus: BTreeSet<Uuid> = BTreeSet::new();
    let mut seuil_detail = "aucun seuil fixé".to_string();
    if let Some(seuil) = reglage.seuil_alerte_absences {
        let periode = sqlx::query!(
            r#"SELECT min(cp.date_debut) AS "du?", max(cp.date_fin) AS "au?",
                      min(p.libelle) AS "libelle?"
                 FROM calendrier_periode cp JOIN periode p ON p.id = cp.periode_id
                WHERE cp.ecole_id = $1 AND cp.annee_scolaire_id = $2 AND cp.deleted_at IS NULL
                  AND $3 BETWEEN cp.date_debut AND cp.date_fin"#,
            ctx.ecole_id.0,
            annee.0,
            le
        )
        .fetch_one(&mut *cx)
        .await?;
        let (du, au, sur) = match (periode.du, periode.au) {
            (Some(du), Some(au)) => (
                du,
                au,
                format!("sur {}", periode.libelle.unwrap_or_default().to_lowercase()),
            ),
            _ => (reglage.date_debut, le, "depuis la rentrée".to_string()),
        };
        for r in sqlx::query!(
            r#"SELECT i.id
                 FROM inscription i
                 CROSS JOIN LATERAL compteurs_absences(i.id, $3, $4) k
                WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit'
                  AND i.deleted_at IS NULL AND k.absences_non_justifiees >= $5"#,
            annee.0,
            ctx.ecole_id.0,
            du,
            au,
            i32::from(seuil)
        )
        .fetch_all(&mut *cx)
        .await?
        {
            au_dessus.insert(r.id);
        }
        ecran.seuil = Some(format!(
            "Seuil d'alerte : {} non justifiées {sur}.",
            pluriel(i64::from(seuil), "demi-journée", "demi-journées")
        ));
        seuil_detail = format!(
            "{} ou plus {sur}",
            pluriel(i64::from(seuil), "demi-journée", "demi-journées")
        );
    }

    ecran.classes = sqlx::query!(
        r#"SELECT c.id, c.nom
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: c.nom,
    })
    .collect();

    // Une ligne par élève, jour et type ; les jours déclarés sans cours après coup ne
    // comptent pas (D172) et ne sont pas à suivre.
    let lignes = sqlx::query!(
        r#"WITH j AS (
             SELECT a.inscription_id, a.date, a.type, a.classe_id,
                    (array_agg(a.id ORDER BY a.created_at, a.id))[1] AS id,
                    (array_agg(a.version ORDER BY a.created_at, a.id))[1] AS version,
                    (array_agg(a.statut ORDER BY a.created_at, a.id))[1] AS statut,
                    array_agg(DISTINCT a.demi_journee) AS demis,
                    count(a.attribution_id) AS cours,
                    max(a.minutes_retard) AS minutes, min(a.heure_depart) AS heure,
                    (array_agg(a.motif_absence_id) FILTER (WHERE a.motif_absence_id IS NOT NULL))[1] AS motif,
                    (array_agg(a.justificatif) FILTER (WHERE a.justificatif IS NOT NULL))[1] AS justificatif,
                    (array_agg(a.commentaire) FILTER (WHERE a.commentaire IS NOT NULL))[1] AS commentaire,
                    array_agg(a.id) AS ids
               FROM absence a
              WHERE a.ecole_id = $1 AND a.annee_scolaire_id = $2 AND a.deleted_at IS NULL
                AND pas_de_cours(a.classe_id, a.date, a.demi_journee) IS NULL
              GROUP BY a.inscription_id, a.date, a.type, a.classe_id),
           -- Les justifications du portail sans réponse, et l'absence qu'elles visent aujourd'hui.
           dem AS MATERIALIZED (
             SELECT absence_visee(q.id) AS absence, q.envoyee_le,
                    coalesce(mp.libelle, 'sans motif') AS libelle
               FROM demande_portail q
               LEFT JOIN motif_absence mp ON mp.id = q.motif_absence_id
              WHERE q.ecole_id = $1 AND q.annee_scolaire_id = $2 AND q.absence_id IS NOT NULL
                AND q.retiree_le IS NULL AND q.deleted_at IS NULL
                AND NOT EXISTS (SELECT 1 FROM reponse_demande r
                                 WHERE r.demande_portail_id = q.id AND r.deleted_at IS NULL
                                   AND r.statut IN ('acceptee', 'refusee')))
           SELECT j.id AS "id!", j.version AS "version!", j.statut AS "statut!", j.demis AS "demis!",
                  j.cours AS "cours!", j.minutes, j.heure, j.date,
                  j.type AS "type!", j.justificatif, j.commentaire,
                  i.id AS inscription, i.eleve_id, i.suffixe_homonyme, e.nom, e.prenom, e.sexe,
                  e.nom_recherche, m.matricule AS "matricule?", c.id AS classe_id, c.nom AS classe,
                  mo.code AS "motif_code?", mo.libelle AS "motif_libelle?",
                  t.nom AS "t_nom?", t.prenom AS "t_prenom?", t.telephone AS "t_telephone?",
                  dp.libelle AS "demande?"
             FROM j
             JOIN inscription i ON i.id = j.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             JOIN classe c ON c.id = j.classe_id
             LEFT JOIN motif_absence mo ON mo.id = j.motif
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN LATERAL (SELECT x.nom, x.prenom, x.telephone
                                  FROM tutelle u JOIN tuteur x ON x.id = u.tuteur_id
                                 WHERE u.inscription_id = i.id AND u.contact_principal
                                   AND u.deleted_at IS NULL AND x.deleted_at IS NULL
                                 LIMIT 1) t ON true
             LEFT JOIN LATERAL (SELECT q.libelle FROM dem q WHERE q.absence = ANY(j.ids)
                                 ORDER BY q.envoyee_le DESC LIMIT 1) dp ON true
            WHERE i.deleted_at IS NULL
            ORDER BY j.date DESC, e.nom_recherche, j.type"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;

    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let brut = d.texte.as_deref().map(str::trim).unwrap_or("");
    let (mut a_traiter, mut deposes, mut decidees) = (0i64, 0i64, 0i64);
    let mut eleves_seuil: BTreeSet<Uuid> = BTreeSet::new();
    let mut choisies = Vec::new();
    for r in lignes {
        if d.classe.is_some_and(|k| k.0 != r.classe_id) {
            continue;
        }
        if let Some(cle) = &cle {
            let par_matricule = r
                .matricule
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case(brut));
            if !r.nom_recherche.contains(cle.as_str()) && !par_matricule {
                continue;
            }
        }
        let statut: StatutAbsence = r.statut.parse()?;
        let ouverte = matches!(
            statut,
            StatutAbsence::NonJustifiee | StatutAbsence::EnAttente
        );
        let seuil = au_dessus.contains(&r.inscription);
        if ouverte {
            a_traiter += 1;
        } else {
            decidees += 1;
        }
        if statut == StatutAbsence::EnAttente {
            deposes += 1;
        }
        if seuil {
            eleves_seuil.insert(r.inscription);
        }
        let garde = match groupe {
            GroupeSuivi::ATraiter => ouverte,
            GroupeSuivi::Deposes => statut == StatutAbsence::EnAttente,
            GroupeSuivi::Seuil => seuil && ouverte,
            GroupeSuivi::Decidees => !ouverte,
        };
        if !garde {
            continue;
        }
        let type_: TypeAbsence = r.r#type.parse()?;
        let feminin = r.sexe.parse::<Sexe>()? == Sexe::Feminin;
        let e_ = if feminin { "e" } else { "" };
        let mut demis: Vec<DemiJournee> = r
            .demis
            .iter()
            .map(|x| x.parse())
            .collect::<Result<_, _>>()?;
        demis.sort_by_key(|x| ordre_demi(*x));
        let moment = if demis.len() == 2
            && demis.contains(&DemiJournee::Matin)
            && demis.contains(&DemiJournee::ApresMidi)
        {
            "matin et après-midi".to_string()
        } else {
            demis
                .iter()
                .map(|x| demi(*x))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut quoi = match type_ {
            TypeAbsence::Absence => "Absence".to_string(),
            TypeAbsence::Retard => match r.minutes {
                Some(m) => format!("Retard de {m} min"),
                None => "Retard".into(),
            },
            TypeAbsence::DepartAnticipe => match r.heure {
                Some(h) => format!("Départ à {} h {:02}", h.hour(), h.minute()),
                None => "Départ avant la fin".into(),
            },
        };
        if r.cours > 1 {
            quoi.push_str(&format!(" · {} cours", nombre(r.cours)));
        }
        let justificatif: Option<Justificatif> =
            r.justificatif.as_deref().map(str::parse).transpose()?;
        let motif = r.motif_libelle.as_deref().map(|m| {
            let mut x = m.to_string();
            if let Some(j) = justificatif {
                x.push_str(&format!(" · {}", libelle_justificatif(j)));
            }
            if let Some(c) = r.commentaire.as_deref() {
                x.push_str(&format!(" · {c}"));
            }
            x
        });
        // Le délai (D51) : le jour limite passe encore.
        let ecoules = (le - r.date).whole_days();
        let reste = delai - ecoules;
        let delai_depasse = reste < 0;
        let delai_texte = ouverte.then(|| match reste {
            r if r < 0 => format!("Délai dépassé depuis {}", pluriel(-r, "jour", "jours")),
            0 => "Dernier jour pour justifier".into(),
            r => format!("Encore {} pour justifier", pluriel(r, "jour", "jours")),
        });
        let possible = peut_justifier && (!delai_depasse || hors_delai);
        let pourquoi_pas = if !peut_justifier {
            Some("Justifier demande le droit de la direction ou de la surveillance.".into())
        } else if delai_depasse && !hors_delai {
            Some("Délai dépassé : seul le directeur peut encore trancher.".into())
        } else {
            None
        };
        let nom = nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme);
        let contact = r.t_nom.as_deref().map(|n| {
            let mut x = nom_affiche(n, r.t_prenom.as_deref().unwrap_or(""), None);
            if let Some(t) = r.t_telephone.as_deref() {
                x.push_str(&format!(" · {}", telephone_affiche(t)));
            }
            x
        });
        let quand = format!("{} · {moment}", jour_fr(r.date));
        let ecrire_a = (peut_ecrire && ouverte).then_some(InscriptionId(r.inscription));
        let message = ecrire_a.map(|_| {
            let fait = match type_ {
                TypeAbsence::Absence => format!("était absent{e_}"),
                TypeAbsence::Retard => format!("est arrivé{e_} en retard"),
                TypeAbsence::DepartAnticipe => format!("est parti{e_} avant la fin des cours"),
            };
            format!(
                "Bonjour. {nom} {fait} le {} ({moment}). Merci de nous en dire la raison, au bureau de l'école ou par le portail. La direction.",
                jour_fr(r.date)
            )
        });
        let (etat, ton) = etat(statut);
        choisies.push(LigneSuivi {
            absence: AbsenceId(r.id),
            version: r.version,
            inscription: InscriptionId(r.inscription),
            eleve: EleveId(r.eleve_id),
            nom_affiche: nom,
            matricule: r.matricule,
            classe: r.classe,
            quand,
            quoi,
            statut,
            etat,
            ton,
            motif,
            motif_code: r.motif_code,
            justificatif,
            delai: delai_texte,
            delai_depasse,
            peut_justifier: possible && statut != StatutAbsence::Justifiee,
            peut_deposer: possible && statut == StatutAbsence::NonJustifiee,
            peut_refuser: possible && statut != StatutAbsence::Refusee,
            pourquoi_pas,
            au_dessus_du_seuil: seuil,
            demande_parent: r.demande.map(|m| {
                format!("Le tuteur a envoyé une justification par le portail ({}) : à traiter dans Demandes des parents.", m.to_lowercase())
            }),
            contact,
            ecrire_a,
            message,
        });
    }

    let carte = |g, titre, n: i64, detail: String, ton| CarteSuivi {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    let n_seuil = eleves_seuil.len() as i64;
    ecran.cartes = vec![
        carte(
            GroupeSuivi::ATraiter,
            "À traiter",
            a_traiter,
            "pas encore justifiées".into(),
            if a_traiter == 0 { "bon" } else { "attention" },
        ),
        carte(
            GroupeSuivi::Deposes,
            "Justificatif déposé",
            deposes,
            "à accepter ou refuser".into(),
            "neutre",
        ),
        carte(
            GroupeSuivi::Seuil,
            "Au-dessus du seuil",
            n_seuil,
            seuil_detail,
            if n_seuil == 0 { "neutre" } else { "alerte" },
        ),
        carte(
            GroupeSuivi::Decidees,
            "Décidées",
            decidees,
            "justifiées ou refusées".into(),
            "neutre",
        ),
    ];
    ecran.resume = format!(
        "{} · délai de justification : {}",
        if a_traiter == 0 {
            "Rien à traiter".to_string()
        } else {
            format!("{} à traiter", pluriel(a_traiter, "absence", "absences"))
        },
        pluriel(delai, "jour", "jours")
    );
    let n = choisies.len();
    ecran.pages = n.div_ceil(PAR_PAGE).max(1);
    ecran.page = d.page.unwrap_or(1).clamp(1, ecran.pages);
    let debut = (ecran.page - 1) * PAR_PAGE;
    ecran.lignes = choisies.into_iter().skip(debut).take(PAR_PAGE).collect();
    if n > 0 {
        ecran.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + ecran.lignes.len(),
            pluriel(n as i64, "ligne", "lignes")
        );
    }
    ecran.vide = (n == 0).then(|| match groupe {
        _ if d.classe.is_some() || cle.is_some() => {
            "Aucune absence ne correspond à ces filtres.".to_string()
        }
        GroupeSuivi::ATraiter => "Aucune absence à traiter : tout est justifié ou décidé.".into(),
        GroupeSuivi::Deposes => "Aucun justificatif en attente.".into(),
        GroupeSuivi::Seuil => if reglage.seuil_alerte_absences.is_none() {
            "Aucun seuil d'alerte n'est fixé : il se règle dans Réglages, Année scolaire."
        } else {
            "Aucun élève n'atteint le seuil d'alerte."
        }
        .into(),
        GroupeSuivi::Decidees => "Aucune absence décidée pour l'instant.".into(),
    });
    Ok(ecran)
}

fn note_fr(s: StatutNote) -> &'static str {
    match s {
        StatutNote::Absent => "absent",
        StatutNote::AbsentJustifie => "absent justifié",
        StatutNote::Dispense => "dispensé",
        StatutNote::Notee => "notée",
        StatutNote::NonSaisie => "non saisie",
    }
}

/// Ce que la décision a fait, et les notes de ce jour à revoir (D53 : proposées, jamais
/// changées d'office).
pub(super) fn texte_decision(statut: StatutAbsence, b: &BilanJustification) -> String {
    let mut t = match statut {
        StatutAbsence::Justifiee => "Absence justifiée.".to_string(),
        StatutAbsence::EnAttente => {
            "Justificatif noté : il reste à l'accepter ou le refuser.".into()
        }
        StatutAbsence::Refusee => {
            "Justificatif refusé : l'absence compte comme non justifiée.".into()
        }
        StatutAbsence::NonJustifiee => String::new(),
    };
    if !b.notes_a_requalifier.is_empty() {
        let notes: BTreeMap<String, StatutNote> = b
            .notes_a_requalifier
            .iter()
            .map(|n| (format!("{} · {}", n.matiere, n.libelle), n.propose))
            .collect();
        let liste: Vec<String> = notes
            .iter()
            .map(|(n, p)| format!("{n} (proposée « {} »)", note_fr(*p)))
            .collect();
        t.push_str(&format!(
            " {} de ce jour à revoir dans Saisir des notes : {}. Rien n'a été changé.",
            if notes.len() > 1 {
                format!("{} notes", nombre(notes.len() as i64))
            } else {
                "Une note".into()
            },
            liste.join(", ")
        ));
    }
    t
}

/// Tranche une absence (et toute la journée, D58), puis relit l'écran. `absence.justifier`.
pub async fn decider(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeSuivi,
    absence: AbsenceId,
    version: i64,
    demande: &DemandeJustification,
    le: Date,
) -> Result<EcranSuivi, Erreur> {
    let b = justifier(pool, ctx, absence, version, demande).await?;
    let mut e = ecran_suivi(pool, ctx, &vue, le).await?;
    e.fait = Some(texte_decision(demande.statut, &b));
    Ok(e)
}

/// Écrit aux tuteurs de l'élève, puis relit l'écran. `message.envoyer`.
pub async fn ecrire(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeSuivi,
    inscription: InscriptionId,
    contenu: &str,
    le: Date,
) -> Result<EcranSuivi, Erreur> {
    let fait = ecrire_aux_tuteurs(pool, ctx, inscription, "Absence", contenu).await?;
    let mut e = ecran_suivi(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}
