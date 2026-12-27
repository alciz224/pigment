//! Étape « Publication » de « Construire l'emploi du temps » (D-081) : montrer la semaine type
//! aux enseignants, répondre à leurs avis, puis la publier (D106, D-049 points 2, 4 et 6).
//! L'écran dit d'avance ce qui empêche de publier (la même règle que le service) et ce qui
//! mérite un regard, sans empêcher.

use domaine::enums::{StatutAvis, StatutVersionEdt};
use domaine::id::{AnneeScolaireId, AvisEnseignantId, VersionEmploiDuTempsId};
use sqlx::PgConnection;
use time::{Date, Duration};

use super::construire::{enumerer, pluriel, statut_en_clair};
use super::edt::majuscule;
use crate::Erreur;
use crate::assiduite::date_fr;
use crate::emploi_du_temps::seances::{Analyse, NatureAlerte};
use crate::emploi_du_temps::{changements_sans_objet, nom_du_jour, obstacle, precedente};

/// Un point regardé avant de publier.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Controle {
    pub titre: String,
    pub details: Vec<String>,
    /// « bon », « attention » (n'empêche pas), « alerte » (empêche).
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AvisRecu {
    pub avis: AvisEnseignantId,
    pub enseignant: String,
    pub texte: String,
    /// « 12/11/2026 ».
    pub recu: String,
    pub etat: &'static str,
    pub ton: &'static str,
    pub reponse: Option<String>,
    pub a_traiter: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VuePublication {
    pub version: VersionEmploiDuTempsId,
    /// À renvoyer avec chaque action (changée entre-temps : refusé).
    pub numero: i64,
    pub libelle: String,
    pub date_debut: Date,
    /// « Dès le lundi 09/11/2026 ».
    pub periode: String,
    pub statut: &'static str,
    pub ton: &'static str,
    /// « En consultation · 2 avis à lire ».
    pub resume: String,
    pub modifiable: bool,
    pub en_consultation: bool,
    /// Où elle en est avec les enseignants.
    pub consultation: String,
    /// « Sans compte : Touré Fanta. Leur montrer la semaine sur ce poste. »
    pub sans_compte: Option<String>,
    pub avis: Vec<AvisRecu>,
    pub sans_avis: Option<&'static str>,
    pub controles: Vec<Controle>,
    /// Pourquoi on ne peut pas la publier.
    pub empeche: Option<String>,
    /// Sans aucun cours placé, elle ne se montre pas.
    pub montrable: bool,
    /// Ce que publier va faire, à confirmer.
    pub avant_publier: Vec<String>,
}

pub(super) fn etat_avis(s: StatutAvis) -> (&'static str, &'static str) {
    match s {
        StatutAvis::Envoye => ("Sans réponse", "attention"),
        StatutAvis::PrisEnCompte => ("Pris en compte", "bon"),
        StatutAvis::NonRetenu => ("Non retenu", "neutre"),
    }
}

/// « lundi 09/11/2026 ».
pub(super) fn jour_et_date(d: Date) -> String {
    format!(
        "{} {}",
        nom_du_jour(i16::from(d.weekday().number_from_monday())),
        date_fr(d)
    )
}

/// Six lignes au plus, puis « et N autres ».
fn quelques(mut l: Vec<String>) -> Vec<String> {
    l.dedup();
    let n = l.len();
    if n > 6 {
        l.truncate(5);
        l.push(format!("et {} autres", n - 5));
    }
    l
}

pub(super) async fn vue_publication(
    cx: &mut PgConnection,
    annee: AnneeScolaireId,
    version: VersionEmploiDuTempsId,
    analyse: &Analyse,
    sans_enseignant: Option<String>,
    le: Date,
) -> Result<VuePublication, Erreur> {
    let v = sqlx::query!(
        r#"SELECT version, libelle, date_debut, date_fin, statut,
                  (SELECT count(*) FROM seance s WHERE s.version_id = v.id
                      AND s.deleted_at IS NULL) AS "seances!"
             FROM version_emploi_du_temps v WHERE id = $1"#,
        version.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let statut: StatutVersionEdt = v.statut.parse()?;
    let modifiable = matches!(
        statut,
        StatutVersionEdt::Brouillon | StatutVersionEdt::EnConsultation
    );
    let en_consultation = statut == StatutVersionEdt::EnConsultation;
    let mut avis = Vec::new();
    for a in sqlx::query!(
        r#"SELECT a.id, t.nom || ' ' || t.prenom AS "enseignant!", a.texte, a.statut, a.reponse,
                  a.created_at::date AS "recu!"
             FROM avis_enseignant a JOIN enseignant t ON t.id = a.enseignant_id
            WHERE a.version_id = $1 AND a.deleted_at IS NULL
            ORDER BY (a.statut <> 'envoye'), a.created_at, a.id"#,
        version.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let s: StatutAvis = a.statut.parse()?;
        let (etat, ton) = etat_avis(s);
        avis.push(AvisRecu {
            avis: AvisEnseignantId(a.id),
            enseignant: a.enseignant,
            texte: a.texte,
            recu: date_fr(a.recu),
            etat,
            ton,
            reponse: a.reponse,
            a_traiter: s == StatutAvis::Envoye,
        });
    }
    let a_lire = avis.iter().filter(|a| a.a_traiter).count();
    let (nom_statut, ton) = statut_en_clair(statut);
    let periode = match v.date_fin {
        Some(f) => format!("Du {} au {}", date_fr(v.date_debut), date_fr(f)),
        None => format!("Dès le {}", jour_et_date(v.date_debut)),
    };
    let mut p = VuePublication {
        version,
        numero: v.version,
        libelle: v.libelle,
        date_debut: v.date_debut,
        statut: nom_statut,
        ton,
        resume: match a_lire {
            0 if modifiable => nom_statut.to_owned(),
            0 => periode.clone(),
            n => format!("{nom_statut} · {}", pluriel(n, "avis à lire", "avis à lire")),
        },
        periode,
        modifiable,
        en_consultation,
        consultation: match statut {
            StatutVersionEdt::Brouillon => {
                "Seule la direction la voit. La montrer : chaque enseignant voit ses cours et ses classes, et donne son avis. On peut encore tout changer."
            }
            StatutVersionEdt::EnConsultation => {
                "Les enseignants la voient dans «\u{a0}Voir l'emploi du temps\u{a0}» et donnent leur avis. On peut encore tout changer."
            }
            _ => "Tout le monde suit cette semaine à ses dates.",
        }
        .into(),
        sans_compte: None,
        sans_avis: avis.is_empty().then_some(match statut {
            StatutVersionEdt::EnConsultation => "Aucun avis pour l'instant.",
            StatutVersionEdt::Brouillon => "Les avis arriveront une fois la semaine montrée.",
            _ => "Aucun avis n'a été donné.",
        }),
        avis,
        controles: Vec::new(),
        empeche: None,
        montrable: v.seances > 0,
        avant_publier: Vec::new(),
    };
    if !modifiable {
        return Ok(p);
    }

    let noms: Vec<String> = sqlx::query_scalar!(
        r#"SELECT t.nom || ' ' || t.prenom AS "nom!" FROM enseignant t
            WHERE t.utilisateur_id IS NULL AND t.deleted_at IS NULL
              AND EXISTS (SELECT 1 FROM seance s WHERE s.version_id = $1 AND s.enseignant_id = t.id
                             AND s.deleted_at IS NULL)
            ORDER BY t.nom, t.prenom, t.id"#,
        version.0
    )
    .fetch_all(&mut *cx)
    .await?;
    p.sans_compte = (!noms.is_empty()).then(|| {
        let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
        format!(
            "Sans compte dans l'application : {}. Leur montrer la semaine sur ce poste.",
            enumerer(&noms)
        )
    });

    // Ce qui empêche : la règle du service, mot pour mot.
    let avant = precedente(&mut *cx, annee.0).await?;
    let refus = obstacle(&analyse.bloquants, v.seances, v.date_debut, avant.as_ref());
    p.empeche = refus.as_ref().map(ToString::to_string);
    let mut c = |ton, titre: String, details: Vec<String>| {
        p.controles.push(Controle {
            titre,
            details: quelques(details),
            ton,
        })
    };
    if v.seances == 0 {
        c("alerte", "Aucun cours n'est placé".into(), Vec::new());
    } else if analyse.bloquants.is_empty() {
        c("bon", "Aucun conflit".into(), Vec::new());
    } else {
        c(
            "alerte",
            pluriel(
                analyse.bloquants.len(),
                "conflit à régler",
                "conflits à régler",
            ),
            analyse
                .bloquants
                .iter()
                .map(|x| majuscule(&x.libelle))
                .collect(),
        );
    }
    match &avant {
        Some(a) if a.date_debut >= v.date_debut => c(
            "alerte",
            format!("Elle doit commencer après le {}", date_fr(a.date_debut)),
            vec![format!(
                "« {} » est publiée dès cette date : changer la date de début.",
                a.libelle
            )],
        ),
        Some(_) if v.date_debut <= le => c(
            "attention",
            format!("Elle commence le {}, déjà passé", date_fr(v.date_debut)),
            vec!["L'emploi du temps des jours passés changerait aussi.".into()],
        ),
        _ => {}
    }
    let alertes = |heures: bool| -> Vec<String> {
        analyse
            .alertes
            .iter()
            .filter(|a| (a.nature == NatureAlerte::Heures) == heures)
            .map(|a| a.libelle.clone())
            .collect()
    };
    let heures = alertes(true);
    if let Some(m) = sans_enseignant {
        c("attention", m, Vec::new());
    }
    if !heures.is_empty() {
        c(
            "attention",
            "Des heures ne suivent pas le programme".into(),
            heures,
        );
    } else if v.seances > 0 {
        c(
            "bon",
            "Les heures des cours attribués suivent le programme".into(),
            Vec::new(),
        );
    }
    let salles = alertes(false);
    if !salles.is_empty() {
        c("attention", "Salles et horaires à vérifier".into(), salles);
    }
    if a_lire > 0 {
        c(
            "attention",
            pluriel(a_lire, "avis sans réponse", "avis sans réponse"),
            Vec::new(),
        );
    } else if !en_consultation && p.avis.is_empty() {
        c(
            "attention",
            "Les enseignants ne l'ont pas encore vue".into(),
            Vec::new(),
        );
    }
    p.avant_publier.push(format!(
        "Elle vaudra dès le {}.",
        jour_et_date(v.date_debut)
    ));
    if let Some(a) = avant.filter(|a| a.date_debut < v.date_debut) {
        p.avant_publier.push(format!(
            "« {} » s'arrêtera le {}.",
            a.libelle,
            jour_et_date(v.date_debut - Duration::days(1))
        ));
        let n = changements_sans_objet(&mut *cx, a.id, v.date_debut)
            .await?
            .len();
        if n > 0 {
            p.avant_publier.push(format!(
                "{} après cette date : à refaire ensuite au besoin.",
                pluriel(
                    n,
                    "changement du jour ne vaudra plus",
                    "changements du jour ne vaudront plus"
                )
            ));
        }
        // Une séance d'avant, déplacée après : elle aura lieu, au milieu de la nouvelle semaine.
        let gardees = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM modification_seance m JOIN seance s ON s.id = m.seance_id
                WHERE s.version_id = $1 AND m.deleted_at IS NULL AND m.type = 'deplacement'
                  AND m.date < $2 AND m.nouvelle_date >= $2"#,
            a.id,
            v.date_debut
        )
        .fetch_one(&mut *cx)
        .await?;
        if gardees > 0 {
            p.avant_publier.push(format!(
                "{} après cette date : vérifier qu'elle ne gêne pas la nouvelle semaine.",
                pluriel(
                    gardees as usize,
                    "séance d'avant reste déplacée",
                    "séances d'avant restent déplacées"
                )
            ));
        }
    }
    p.avant_publier.push(
        "Ensuite elle ne change plus : pour la modifier, en créer une nouvelle à partir d'elle."
            .into(),
    );
    Ok(p)
}
