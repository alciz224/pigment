//! L'accueil du portail (D-114) : la personne, et pour chaque élève qu'elle suit une carte et
//! quelques faits, déjà écrits en phrases. L'écran ne calcule rien (D-008).
//!
//! Les faits viennent des lectures de [`super::lecture`] : mêmes droits, revérifiés par chacune
//! (D75, D79), et rien que ce que l'école permet.

use std::collections::BTreeMap;

use domaine::enums::{
    StatutAbsence, StatutAnnee, StatutFrais, StatutInscription, StatutNote, TypeAbsence,
};
use domaine::id::{InscriptionId, UtilisateurId};
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::courrier;
use super::dossier::Porte;
use super::lecture::{self, AbsencePortail, InscriptionVisible, Lien};
use crate::Erreur;
use crate::accueil::gnf;
use crate::vues::{jour, quand};

/// **[HYPOTHÈSE]** Une école qui n'a rien envoyé depuis plus de 7 jours : on le dit en ambre.
const SILENCE: Duration = Duration::days(7);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AccueilPortail {
    /// « Bonjour Mariama ».
    pub bonjour: String,
    /// « Mariama BAH ».
    pub personne: String,
    /// « Vous suivez 2 enfants. »
    pub phrase: String,
    /// Les messages reçus et les demandes envoyées, toutes écoles ensemble (D-116).
    pub courrier: Vec<FaitDuCourrier>,
    pub eleves: Vec<EleveSuivi>,
    /// Comment relier son compte à l'école ; rien pour un élève déjà relié.
    pub relier: Option<Relier>,
}

/// D84 : le code se montre au secrétariat, qui voit la personne.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Relier {
    pub titre: &'static str,
    pub etapes: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveSuivi {
    pub inscription: InscriptionId,
    /// « Aïssatou BAH ».
    pub nom_affiche: String,
    /// « CM2 A · 2026-2027 », « CM2, pas encore de classe · 2027-2028 ».
    pub classe: String,
    pub ecole: String,
    /// « Pour 2027-2028 : 7ème année. », « L'année 2026-2027 est terminée. »
    pub situation: Option<String>,
    pub faits: Vec<FaitPortail>,
    /// D77 : « À jour : hier à 17:40. »
    pub fraicheur: String,
    /// L'école n'a rien envoyé depuis longtemps.
    pub ancien: bool,
}

/// Un fait de la carte : ce qu'une famille vient chercher, en une ligne.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FaitPortail {
    /// `cours`, `note`, `absences`, `frais` : l'icône.
    pub genre: &'static str,
    pub titre: &'static str,
    pub texte: String,
    pub detail: Option<String>,
    /// `bon`, `attention`, `info`, `neutre`. Jamais `alerte` : une famille n'est pas en faute.
    pub ton: &'static str,
}

/// Un fait qui n'est pas celui d'un seul élève, et la page qu'il ouvre.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FaitDuCourrier {
    #[serde(flatten)]
    pub fait: FaitPortail,
    pub ouvre: Porte,
}

pub(super) fn compte(n: usize, un: &str, plusieurs: &str) -> String {
    format!("{n} {}", if n > 1 { plusieurs } else { un })
}

/// Le premier écran de la personne connectée.
pub async fn accueil(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    maintenant: OffsetDateTime,
) -> Result<AccueilPortail, Erreur> {
    let le = maintenant.date();
    let visibles = lecture::enfants(pool, utilisateur).await?;
    let u = sqlx::query!(
        "SELECT nom, prenom FROM utilisateur WHERE id = $1",
        utilisateur.0
    )
    .fetch_one(pool)
    .await?;

    let courrier = courrier::resume(pool, utilisateur, &visibles, maintenant).await?;
    let mut par_eleve: BTreeMap<Uuid, Vec<InscriptionVisible>> = BTreeMap::new();
    for i in visibles {
        par_eleve.entry(i.eleve.0).or_default().push(i);
    }
    let mut choisies = Vec::with_capacity(par_eleve.len());
    for (_, mut v) in par_eleve {
        v.sort_by_key(|i| rang(i, le));
        let i = v.remove(0);
        let suite = v
            .iter()
            .find(|s| {
                s.statut_annee == StatutAnnee::Preparation
                    && s.statut == StatutInscription::Inscrit
                    && s.annee_du > i.annee_du
            })
            .map(|s| format!("Pour {} : {}.", s.annee, s.niveau));
        choisies.push((i, suite));
    }
    // Les enfants de l'année d'abord ; puis par prénom, comme on les appelle à la maison.
    choisies.sort_by_cached_key(|(i, _)| {
        (
            rang(i, le),
            i.prenom.to_lowercase(),
            i.nom.to_lowercase(),
            i.inscription.0,
        )
    });

    let parents = choisies
        .iter()
        .filter(|(i, _)| i.lien == Lien::Parent)
        .count();
    let phrase = match (choisies.len(), parents) {
        (0, _) => sans_eleve(pool, utilisateur).await?,
        (_, 0) => "Voici ton année à l'école.".to_owned(),
        (_, n) => format!("Vous suivez {}.", compte(n, "enfant", "enfants")),
    };
    let relier = (choisies.is_empty() || parents > 0).then(|| Relier {
        titre: if parents > 0 {
            "Relier un autre enfant"
        } else {
            "Relier mon compte à l'école"
        },
        etapes: vec![
            "Toucher « Montrer mon code ».",
            "Montrer ce code au secrétariat de l'école, qui vérifie qui vous êtes.",
            "Revenir ici : le dossier apparaît le jour même ou le lendemain.",
        ],
    });

    let mut eleves = Vec::with_capacity(choisies.len());
    for (i, suite) in choisies {
        eleves.push(EleveSuivi {
            nom_affiche: nom_de(&i),
            classe: classe_de(&i),
            ecole: i.ecole.clone(),
            situation: situation(&i, le).or(suite),
            faits: faits(pool, utilisateur, &i, le).await?,
            fraicheur: fraicheur_de(&i, maintenant),
            ancien: ancien(&i, maintenant),
            inscription: i.inscription,
        });
    }
    Ok(AccueilPortail {
        bonjour: format!("Bonjour {}", u.prenom),
        personne: format!("{} {}", u.prenom, u.nom.to_uppercase()),
        phrase,
        courrier,
        eleves,
        relier,
    })
}

/// « Aïssatou BAH », « Aïssatou BAH (2) » pour un homonyme de la classe.
pub(super) fn nom_de(i: &InscriptionVisible) -> String {
    match i.suffixe {
        Some(n) => format!("{} {} ({n})", i.prenom, i.nom.to_uppercase()),
        None => format!("{} {}", i.prenom, i.nom.to_uppercase()),
    }
}

/// « CM2 A · 2026-2027 », « CM2, pas encore de classe · 2027-2028 » (D-018).
pub(super) fn classe_de(i: &InscriptionVisible) -> String {
    match &i.classe {
        Some(c) => format!("{c} · {}", i.annee),
        // Une année finie sans classe n'en aura jamais : on ne la promet pas.
        None if i.statut_annee == StatutAnnee::Cloturee => format!("{} · {}", i.niveau, i.annee),
        None => format!("{}, pas encore de classe · {}", i.niveau, i.annee),
    }
}

/// D77 : la date des nouvelles.
pub(super) fn fraicheur_de(i: &InscriptionVisible, maintenant: OffsetDateTime) -> String {
    fraicheur(i.a_jour_au, maintenant)
}

pub(super) fn fraicheur(a_jour_au: Option<OffsetDateTime>, maintenant: OffsetDateTime) -> String {
    match a_jour_au {
        None => "L'école n'a encore rien envoyé.".to_owned(),
        Some(t) if maintenant - t > SILENCE => {
            format!("L'école n'a rien envoyé depuis le {}.", jour(t.date()))
        }
        Some(t) => format!("À jour : {}.", quand(t, maintenant)),
    }
}

pub(super) fn ancien(i: &InscriptionVisible, maintenant: OffsetDateTime) -> bool {
    silencieuse(i.a_jour_au, maintenant)
}

pub(super) fn silencieuse(a_jour_au: Option<OffsetDateTime>, maintenant: OffsetDateTime) -> bool {
    a_jour_au.is_none_or(|t| maintenant - t > SILENCE)
}

/// L'année court-elle ce jour-là ? **[AMÉLIORATION]** Les dates le disent, pas seulement le
/// bouton « Démarrer l'année » : une école qui l'a oublié fait l'appel et saisit des notes, et
/// ses familles les lisent.
pub(super) fn court(i: &InscriptionVisible, le: Date) -> bool {
    i.statut_annee == StatutAnnee::EnCours
        || i.statut_annee == StatutAnnee::Preparation && i.annee_du <= le && le <= i.annee_au
}

/// L'inscription qui parle le mieux de l'élève : celle de l'année qui court, dans l'école où il
/// est ; sinon la dernière année finie ; sinon la prochaine. À rang égal, l'ordre de la lecture
/// tient (la plus récente d'abord).
pub(super) fn rang(i: &InscriptionVisible, le: Date) -> (u8, u8, Option<Date>) {
    (
        match i.statut_annee {
            _ if i.annee_du <= le && le <= i.annee_au && court(i, le) => 0,
            StatutAnnee::EnCours => 1,
            StatutAnnee::Cloturee => 2,
            StatutAnnee::Preparation => 3,
        },
        u8::from(i.statut != StatutInscription::Inscrit),
        (i.statut_annee == StatutAnnee::Preparation).then_some(i.annee_du),
    )
}

/// Aucun élève : le compte n'est relié à personne, ou l'école ne lui montre rien (D75).
pub(super) async fn sans_eleve(
    pool: &PgPool,
    utilisateur: UtilisateurId,
) -> Result<String, Erreur> {
    let ecole = sqlx::query_scalar!(
        "SELECT o.nom FROM tuteur t JOIN ecole o ON o.id = t.ecole_id
          WHERE t.utilisateur_id = $1 AND t.deleted_at IS NULL ORDER BY o.nom, o.id LIMIT 1",
        utilisateur.0
    )
    .fetch_optional(pool)
    .await?;
    Ok(match ecole {
        None => "Votre compte n'est pas encore relié à une école.".to_owned(),
        Some(e) => format!(
            "Votre compte est relié à {e}, mais l'école ne lui montre pas d'enfant. Voir le secrétariat."
        ),
    })
}

pub(super) fn situation(i: &InscriptionVisible, le: Date) -> Option<String> {
    match (i.statut, i.statut_annee) {
        (StatutInscription::Inscrit, _) if court(i, le) => None,
        (StatutInscription::Transfere, _) => Some("A changé d'école.".to_owned()),
        (StatutInscription::Abandon | StatutInscription::Exclu, _) => {
            Some("N'est plus dans cette école.".to_owned())
        }
        (StatutInscription::Inscrit, StatutAnnee::Cloturee) => {
            Some(format!("L'année {} est terminée.", i.annee))
        }
        (StatutInscription::Inscrit, StatutAnnee::Preparation) => {
            Some(format!("L'année {} n'a pas commencé.", i.annee))
        }
        (StatutInscription::Inscrit, StatutAnnee::EnCours) => None, // vu plus haut
    }
}

/// Les faits de la carte, dans l'ordre d'une journée : les cours, la dernière note, les
/// absences, l'argent. Une année finie, ou un élève parti, ne garde que l'argent (D-033).
async fn faits(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
    le: Date,
) -> Result<Vec<FaitPortail>, Erreur> {
    let permis = |p: &str| i.lectures.iter().any(|l| l == p);
    let present = i.statut == StatutInscription::Inscrit && court(i, le);
    let mut v = Vec::with_capacity(4);
    if present && permis(lecture::EMPLOI_DU_TEMPS) {
        v.extend(cours(pool, utilisateur, i.inscription, le).await?);
    }
    if present && permis(lecture::NOTES) {
        v.extend(derniere_note(pool, utilisateur, i.inscription).await?);
    }
    if present && permis(lecture::ABSENCES) {
        v.push(absences(pool, utilisateur, i).await?);
    }
    if permis(lecture::FINANCES) {
        v.extend(frais(pool, utilisateur, i.inscription, le).await?);
    }
    Ok(v)
}

pub(super) async fn cours(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    le: Date,
) -> Result<Option<FaitPortail>, Erreur> {
    let Some(j) = lecture::journee(pool, utilisateur, inscription, le).await? else {
        return Ok(None);
    };
    let changes = j
        .seances
        .iter()
        .filter(|s| s.etat != crate::emploi_du_temps::jour::EtatSeance::Prevue)
        .count();
    let tenus = || j.seances.iter().filter(|s| s.etat.a_lieu());
    let debut = tenus().map(|s| s.heure_debut).min();
    let fin = tenus().map(|s| s.heure_fin).max();
    let (texte, detail) = match (&j.sans_cours, debut.zip(fin)) {
        (None, Some((d, f))) => (
            format!(
                "Cours de {:02}:{:02} à {:02}:{:02}",
                d.hour(),
                d.minute(),
                f.hour(),
                f.minute()
            ),
            (changes > 0).then(|| {
                compte(
                    changes,
                    "changement dans la journée",
                    "changements dans la journée",
                )
            }),
        ),
        (Some(raison), _) => ("Pas de cours".to_owned(), Some(raison.clone())),
        (None, None) => (
            "Pas de cours".to_owned(),
            (changes > 0).then(|| "Les cours du jour sont annulés ou déplacés".to_owned()),
        ),
    };
    Ok(Some(FaitPortail {
        genre: "cours",
        titre: "Aujourd'hui",
        ton: if changes > 0 && j.sans_cours.is_none() {
            "info"
        } else {
            "neutre"
        },
        texte,
        detail,
    }))
}

pub(super) async fn derniere_note(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
) -> Result<Option<FaitPortail>, Erreur> {
    let notes = lecture::notes(pool, utilisateur, inscription).await?.notes;
    let Some(n) = notes.first() else {
        return Ok(None);
    };
    let resultat = match (n.statut, n.valeur) {
        (StatutNote::Notee, Some(v)) => format!("{v}\u{a0}sur\u{a0}{}", n.note_sur),
        (StatutNote::Dispense, _) => "dispense".to_owned(),
        _ => "absence".to_owned(),
    };
    Ok(Some(FaitPortail {
        genre: "note",
        titre: "Dernière note",
        texte: format!("{} : {resultat}", n.matiere),
        detail: Some(format!("{}, {}", n.evaluation, jour(n.date))),
        ton: "neutre",
    }))
}

/// Une demi-journée manquée compte une fois, même si l'appel se fait à chaque cours ; ce qui
/// reste à expliquer l'emporte. De la plus récente à la plus ancienne, comme lues.
pub(super) fn demi_journees_manquees(lues: &[AbsencePortail]) -> Vec<&AbsencePortail> {
    let poids = |s: StatutAbsence| match s {
        StatutAbsence::NonJustifiee => 0,
        StatutAbsence::Refusee => 1,
        StatutAbsence::EnAttente => 2,
        StatutAbsence::Justifiee => 3,
    };
    let mut v: Vec<&AbsencePortail> = Vec::new();
    for a in lues
        .iter()
        .filter(|a| a.type_absence == TypeAbsence::Absence)
    {
        match v
            .iter_mut()
            .find(|x| (x.date, x.demi_journee) == (a.date, a.demi_journee))
        {
            Some(x) if poids(a.suivi()) < poids(x.suivi()) => *x = a,
            Some(_) => {}
            None => v.push(a),
        }
    }
    v
}

pub(super) async fn absences(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
) -> Result<FaitPortail, Erreur> {
    let lues = lecture::assiduite(pool, utilisateur, i.inscription)
        .await?
        .absences;
    let par_statut = |s| {
        demi_journees_manquees(&lues)
            .iter()
            .filter(|a| a.suivi() == s)
            .count()
    };
    let toutes = demi_journees_manquees(&lues).len();
    let mut a_expliquer = par_statut(StatutAbsence::NonJustifiee);
    let mut en_attente = par_statut(StatutAbsence::EnAttente);
    let mut refusees = par_statut(StatutAbsence::Refusee);
    // L'année close n'attend plus rien : ni explication, ni réponse.
    let mut sans_raison = 0;
    if i.statut_annee == StatutAnnee::Cloturee {
        sans_raison = a_expliquer + en_attente + refusees;
        (a_expliquer, en_attente, refusees) = (0, 0, 0);
    }
    let retards = lues
        .iter()
        .filter(|a| a.type_absence == TypeAbsence::Retard)
        .count();
    let (texte, ton) = if a_expliquer > 0 {
        (
            compte(a_expliquer, "absence à expliquer", "absences à expliquer"),
            "attention",
        )
    } else if toutes > 0 {
        (compte(toutes, "absence", "absences"), "neutre")
    } else {
        ("Aucune absence".to_owned(), "bon")
    };
    let mut detail = Vec::new();
    if a_expliquer > 0 && toutes > a_expliquer {
        detail.push(format!("{toutes} en tout cette année"));
    }
    if sans_raison > 0 {
        detail.push(compte(sans_raison, "non justifiée", "non justifiées"));
    }
    if en_attente > 0 {
        detail.push(compte(
            en_attente,
            "explication en attente de l'école",
            "explications en attente de l'école",
        ));
    }
    if refusees > 0 {
        detail.push(compte(
            refusees,
            "explication refusée",
            "explications refusées",
        ));
    }
    if retards > 0 {
        detail.push(compte(retards, "retard", "retards"));
    }
    Ok(FaitPortail {
        genre: "absences",
        titre: "Absences",
        texte,
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        ton,
    })
}

pub(super) async fn frais(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    le: Date,
) -> Result<Option<FaitPortail>, Erreur> {
    let c = lecture::finances(pool, utilisateur, inscription, le)
        .await?
        .compte;
    if c.du == 0 && c.restant == 0 {
        return Ok(None);
    }
    let reste = || Some(format!("Reste à payer : {}", gnf(c.restant)));
    let (texte, detail, ton) = if c.impaye > 0 {
        (
            format!("{} en retard", gnf(c.impaye)),
            reste().filter(|_| c.restant > c.impaye),
            "attention",
        )
    } else if c.restant > 0 {
        // La prochaine échéance : ce qui reste à cette date, tous frais ensemble.
        let mut a_venir: BTreeMap<Date, i64> = BTreeMap::new();
        for e in c
            .frais
            .iter()
            .filter(|f| f.statut == StatutFrais::Actif)
            .flat_map(|f| &f.echeances)
            .filter(|e| e.reste() > 0)
        {
            *a_venir.entry(e.date_limite).or_default() += e.reste();
        }
        match a_venir.pop_first() {
            Some((date, montant)) => (
                format!("{} avant le {}", gnf(montant), jour(date)),
                reste().filter(|_| c.restant > montant),
                "neutre",
            ),
            None => (
                format!("Reste à payer : {}", gnf(c.restant)),
                None,
                "neutre",
            ),
        }
    } else {
        ("Tout est réglé".to_owned(), None, "bon")
    };
    Ok(Some(FaitPortail {
        genre: "frais",
        titre: "Frais de l'école",
        texte,
        detail,
        ton,
    }))
}
