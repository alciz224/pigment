//! Phase 9, P9c (D-058) : les lectures d'écran. Un écran fréquent s'ouvre sur **une**
//! lecture qui donne tout ce qu'il montre, dans l'ordre, valeurs par défaut déjà choisies.
//! Les écritures restent les services existants (`faire_l_appel`, `saisir_notes`,
//! `encaisser`…), qui gardent toutes leurs vérifications.

pub mod absences_enseignants;
pub mod absences_suivi;
pub mod annee;
pub mod arretes;
pub mod arrivees;
pub mod bulletins;
pub mod caisse;
pub mod carnet;
mod carnet_notes;
pub mod changements;
pub mod classes;
pub mod cloture;
pub mod comptes_parents;
pub mod conduite;
pub mod conseils;
pub mod construire;
pub mod demandes_parents;
pub mod departs;
pub mod dispenses;
pub mod doublons;
pub mod droits_particuliers;
pub mod ecole;
pub mod ecrire_parents;
pub mod edt;
pub mod examens_blancs;
pub mod examens_nationaux;
pub mod fin_annee;
pub mod frais_eleve;
pub mod frais_tarifs;
pub mod impayes;
pub mod importer;
pub mod incidents;
pub mod indisponibilites;
pub mod jauge;
pub mod jours;
pub mod liste;
pub mod ma_boite;
pub mod ma_caisse;
pub mod messages_automatiques;
pub mod moyennes;
pub mod personnel;
pub mod premiere;
pub mod publication;
pub mod regles_conduite;
pub mod reinscrire;
pub mod rentree;
pub mod repartir;
pub mod sanctions;
pub mod suivi_envois;

use domaine::annee::Centiemes;
use domaine::enums::StatutNote;
use domaine::enums::{
    DemiJournee, LienTutelle, ModeAppel, MomentAppel, Sexe, StatutAbsence, StatutInscription,
    TypeAbsence,
};
use domaine::id::{AbsenceId, AttributionId, ClasseId, EleveId, EvaluationId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};

use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf};
use crate::assiduite::appel::LigneAppel;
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
    /// « Parti à 10:30 », « Arrivé après le premier appel » : ce que l'état ne dit pas.
    pub detail: Option<String>,
    /// Une ligne qui ne se touche pas mais que l'appel doit redire, toute prête.
    pub a_renvoyer: Option<LigneAppel>,
    /// L'absence déjà notée (pour la justifier) et sa version.
    pub absence: Option<AbsenceId>,
    pub version: Option<i64>,
    /// Vrai si l'absence est déjà justifiée (ou en attente d'un justificatif).
    pub justifiee: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MomentDAppel {
    pub demi_journee: DemiJournee,
    /// En mode journée : le premier appel, ou celui de la fin (facultatif, D-030).
    pub moment: Option<MomentAppel>,
    /// « Matin », « Après-midi », « Premier appel », « Fin de journée ».
    pub nom: &'static str,
    /// À partir de quelle heure ce moment se propose de lui-même.
    pub des: time::Time,
    pub facultatif: bool,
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
    pub moment: Option<MomentAppel>,
    /// Ce qu'on peut dire d'un élève. En mode journée, présent ou absent : retards et départs se
    /// déduisent des deux appels (D59).
    pub choix: &'static [Etat],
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

/// Les états proposés, selon le mode du jour (D59, `verifier_ligne`).
pub(crate) fn choix(mode: ModeAppel) -> &'static [Etat] {
    match mode {
        ModeAppel::Journee => &[Etat::Present, Etat::Absent],
        _ => &[Etat::Present, Etat::Absent, Etat::Retard],
    }
}

/// Les moments d'un jour d'appel, dans l'ordre : demi-journée, moment, nom, heure où il se
/// propose, facultatif. Midi partage la journée, comme à l'emploi du temps (`edt_demi`).
type Moment = (
    DemiJournee,
    Option<MomentAppel>,
    &'static str,
    time::Time,
    bool,
);
pub(crate) fn moments(mode: ModeAppel) -> [Moment; 2] {
    use time::macros::time;
    match mode {
        ModeAppel::Journee => [
            (
                DemiJournee::Journee,
                Some(MomentAppel::Debut),
                "Premier appel",
                time!(0:00),
                false,
            ),
            (
                DemiJournee::Journee,
                Some(MomentAppel::Fin),
                "Fin de journée",
                time!(12:00),
                true,
            ),
        ],
        _ => [
            (DemiJournee::Matin, None, "Matin", time!(0:00), false),
            (
                DemiJournee::ApresMidi,
                None,
                "Après-midi",
                time!(12:00),
                false,
            ),
        ],
    }
}

/// Une absence déjà notée, vue du moment qu'on appelle.
pub(crate) struct Notee<'a> {
    pub genre: TypeAbsence,
    pub hors_appel: bool,
    pub heure_depart: Option<time::Time>,
    pub commentaire: Option<&'a str>,
}

/// Ce que la feuille montre d'un élève signalé, et la ligne à redire telle quelle.
///
/// En mode journée, l'absence est la déduction de deux appels : au premier, un retard était un
/// absent ; à la fin, un départ en est un. Un départ signalé pendant la journée ne se touche
/// pas, et aucun appel de la journée n'a à le redire.
pub(crate) fn vu_du_moment(
    inscription: InscriptionId,
    n: &Notee,
    moment: Option<MomentAppel>,
) -> (Etat, Option<String>, Option<LigneAppel>) {
    use domaine::assiduite::{absent_a_la_fin, absent_au_debut};
    let parti = || match n.heure_depart {
        Some(h) => format!("Parti à {:02}:{:02}", h.hour(), h.minute()),
        None => "Parti avant la fin".to_owned(),
    };
    match (moment, n.genre) {
        (None, TypeAbsence::Absence) => (Etat::Absent, None, None),
        (None, TypeAbsence::Retard) => (Etat::Retard, None, None),
        (None, TypeAbsence::DepartAnticipe) => (
            Etat::Depart,
            Some(parti()),
            Some(LigneAppel {
                inscription,
                genre: n.genre,
                minutes_retard: None,
                heure_depart: n.heure_depart,
                commentaire: n.commentaire.map(str::to_owned),
            }),
        ),
        (Some(_), TypeAbsence::DepartAnticipe) if n.hors_appel => {
            (Etat::Depart, Some(parti()), None)
        }
        (Some(m), genre) => {
            let absent = match m {
                MomentAppel::Debut => absent_au_debut(genre),
                MomentAppel::Fin => absent_a_la_fin(genre),
            };
            let detail = match genre {
                TypeAbsence::Absence => None,
                TypeAbsence::Retard => Some("Arrivé après le premier appel".to_owned()),
                TypeAbsence::DepartAnticipe => Some("Parti avant la fin".to_owned()),
            };
            (
                if absent { Etat::Absent } else { Etat::Present },
                detail,
                None,
            )
        }
    }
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
    moment: Option<MomentAppel>,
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
    let moments: Vec<MomentDAppel> = moments(jour.mode)
        .into_iter()
        .map(|(demi, moment, nom, des, facultatif)| MomentDAppel {
            demi_journee: demi,
            moment,
            nom,
            des,
            facultatif,
            ferme: jour
                .fermetures
                .iter()
                .find(|(f, _)| *f == demi)
                .map(|(_, l)| l.clone()),
            fait: jour
                .appels
                .iter()
                .filter(|a| {
                    a.demi_journee == demi && a.moment == moment && a.attribution == attribution
                })
                .max_by_key(|a| a.fait_le)
                .map(|a| fait_dit(&a.fait_par, a.fait_le)),
        })
        .collect();
    // Le moment demandé ; sinon le premier à faire ; sinon le premier.
    let voulus = || {
        moments.iter().filter(|m| {
            demi_journee.is_none_or(|d| m.demi_journee == d)
                && (moment.is_none() || m.moment == moment)
        })
    };
    let choisi = voulus()
        .find(|m| m.ferme.is_none() && m.fait.is_none())
        .or_else(|| voulus().next())
        .or_else(|| {
            moments
                .iter()
                .find(|m| m.ferme.is_none() && m.fait.is_none())
        })
        .or_else(|| moments.first())
        .cloned();
    let ferme = choisi.as_ref().and_then(|m| m.ferme.clone());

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
        let absence = choisi.as_ref().and_then(|m| {
            jour.absences.iter().find(|a| {
                a.inscription == i
                    && a.demi_journee == m.demi_journee
                    && a.attribution == attribution
            })
        });
        let (etat, detail, a_renvoyer) = match absence {
            _ if jour.exclus.contains(&i) => (Etat::Exclu, None, None),
            None => (Etat::Present, None, None),
            Some(a) => vu_du_moment(
                i,
                &Notee {
                    genre: a.genre,
                    hors_appel: a.hors_appel,
                    heure_depart: a.heure_depart,
                    commentaire: a.commentaire.as_deref(),
                },
                choisi.as_ref().and_then(|m| m.moment),
            ),
        };
        lignes.push(LigneDAppel {
            inscription: i,
            nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            etat,
            minutes_retard: absence.and_then(|a| a.minutes_retard),
            heure_depart: absence.and_then(|a| a.heure_depart),
            commentaire: absence.and_then(|a| a.commentaire.clone()),
            detail,
            a_renvoyer,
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
    let envoi = choisi.as_ref().filter(|_| ouvert).map(|m| EnvoiAppel {
        classe,
        demi_journee: m.demi_journee,
        attribution,
        moment: m.moment,
    });
    Ok(FeuilleDAppel {
        classe: nom,
        date,
        mode: jour.mode,
        ouvert,
        envoi,
        demi_journee: choisi.as_ref().map(|m| m.demi_journee),
        moment: choisi.as_ref().and_then(|m| m.moment),
        choix: choix(jour.mode),
        moments,
        attribution,
        lignes,
        resume,
    })
}

/// « Fait par Fanta Sylla à 08:12 ».
pub(crate) fn fait_dit(par: &str, le: OffsetDateTime) -> String {
    format!("Fait par {par} à {}", heure(le))
}

pub(crate) fn heure(t: OffsetDateTime) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// « lundi 28/12/2026 ».
pub fn jour(d: Date) -> String {
    incidents::jour_fr(d)
}

/// « aujourd'hui à 14:05 », « hier à 08:30 », « lundi 28/12/2026 à 17:10 ».
pub fn quand(t: OffsetDateTime, maintenant: OffsetDateTime) -> String {
    let jour = match (maintenant.date() - t.date()).whole_days() {
        0 => "aujourd'hui".to_owned(),
        1 => "hier".to_owned(),
        _ => incidents::jour_fr(t.date()),
    };
    format!("{jour} à {}", heure(t))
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
    /// « mère », « oncle ».
    pub lien_texte: &'static str,
    /// « 622 00 00 00 ».
    pub telephone_affiche: Option<String>,
}

/// Un tuteur de l'élève cette année, sur la fiche (B5, D-063).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TuteurDeFiche {
    pub nom_affiche: String,
    /// « mère », « oncle ».
    pub lien: &'static str,
    /// « 622 00 00 00 ».
    pub telephone: Option<String>,
    pub principal: bool,
    /// L'école lui a ouvert le portail pour cet élève (D75).
    pub portail: bool,
    /// « suit en ligne », « code attendu du cloud »… ; vide sans compte.
    pub compte: Option<&'static str>,
}

/// Une année de l'élève dans l'école, la plus récente en haut (B5, D-063).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeDeParcours {
    /// « 2026-2027 ».
    pub annee: String,
    pub classe: Option<String>,
    /// « Inscrit », « Transféré le 03/02/2027 », « Redouble ».
    pub situation: String,
    /// Le résultat de son examen national, cette année-là : « Admise au CEE · Bien » (D108).
    pub examen: Option<String>,
}

/// « mère », « oncle » : le lien d'un tuteur, en toutes lettres.
pub fn lien_texte(lien: LienTutelle) -> &'static str {
    match lien {
        LienTutelle::Pere => "père",
        LienTutelle::Mere => "mère",
        LienTutelle::Oncle => "oncle",
        LienTutelle::Tante => "tante",
        LienTutelle::Frere => "frère",
        LienTutelle::Soeur => "sœur",
        LienTutelle::Tuteur => "tuteur",
        LienTutelle::Autre => "autre",
    }
}

/// « +224622000000 » → « 622 00 00 00 » (les numéros de l'école sont guinéens, D-017).
pub fn telephone_affiche(t: &str) -> String {
    let n = t.strip_prefix("+224").unwrap_or(t);
    if n.len() == 9 && n.chars().all(|c| c.is_ascii_digit()) {
        format!("{} {} {} {}", &n[0..3], &n[3..5], &n[5..7], &n[7..9])
    } else {
        t.to_owned()
    }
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
    /// « née le 02/03/2015 à Conakry » ; vide si rien n'est connu.
    pub naissance: Option<String>,
    /// « Père : Alpha BAH · Mère : Mariama BAH ».
    pub parents: Option<String>,
    /// Les tuteurs de l'année montrée, le contact principal en premier.
    pub tuteurs: Vec<TuteurDeFiche>,
    /// Ses années dans l'école, la plus récente en haut.
    pub parcours: Vec<AnneeDeParcours>,
    /// Vrai si la personne peut modifier l'identité et les tuteurs (`eleve.gerer`) : sinon
    /// l'écran ne montre pas les boutons de modification.
    pub peut_modifier: bool,
    /// Les liens d'un contact à ajouter (D-110) ; vide si la personne ne peut pas, ou si
    /// l'élève n'est plus inscrit.
    pub liens: Vec<crate::scolarite::guichet::Choix>,
    /// Les versions, pour modifier la fiche sans écraser un autre (verrou optimiste).
    pub version_eleve: i64,
    pub version_inscription: i64,
}

/// Un élève trouvé par la case « Trouver un élève » (B5, D-063).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveATrouver {
    /// Pour ouvrir sa fiche (jamais montré).
    pub eleve: EleveId,
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    /// « CM2 A · 2026-2027 ».
    pub detail: String,
    pub matricule: Option<String>,
}

/// La case « Trouver un élève » : la recherche des élèves de l'école (D-058), avec le nom
/// affiché et la classe ; ouverte à qui peut chercher (`CHERCHEURS`).
pub async fn trouver_eleves(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveATrouver>, Erreur> {
    Ok(
        crate::scolarite::lecture::rechercher_eleves(pool, ctx, texte)
            .await?
            .into_iter()
            .map(|e| EleveATrouver {
                eleve: e.eleve,
                inscription: e.inscription,
                nom_affiche: nom_affiche(&e.nom, &e.prenom, None),
                detail: match e.classe {
                    Some(c) => format!("{c} · {}", e.derniere_annee),
                    None => e.derniere_annee,
                },
                matricule: e.matricule,
            })
            .collect(),
    )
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
                  e.lieu_naissance, e.nom_pere, e.nom_mere,
                  m.matricule AS "matricule?", i.id AS inscription, i.annee_scolaire_id,
                  i.suffixe_homonyme, i.statut, i.date_sortie, i.version, an.libelle AS annee,
                  s.statut <> 'cloturee' AS "ouverte!",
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
        let lien: LienTutelle = t.lien.parse()?;
        Ok(ContactPrincipal {
            nom_affiche: nom_affiche(&t.nom, &t.prenom, None),
            lien,
            lien_texte: lien_texte(lien),
            telephone_affiche: t.telephone.as_deref().map(telephone_affiche),
            telephone: t.telephone,
        })
    })
    .transpose()?;
    let feminin = sexe == Sexe::Feminin;
    let naissance = match (r.date_naissance, r.lieu_naissance.as_deref().map(str::trim)) {
        (None, None | Some("")) => None,
        (d, lieu) => {
            let mut t = (if feminin { "née" } else { "né" }).to_owned();
            if let Some(d) = d {
                t.push_str(&format!(" le {}", date_fr(d)));
            }
            if let Some(l) = lieu.filter(|l| !l.is_empty()) {
                t.push_str(&format!(" à {l}"));
            }
            Some(t)
        }
    };
    let parents = [("Père", &r.nom_pere), ("Mère", &r.nom_mere)]
        .iter()
        .filter_map(|(q, n)| {
            n.as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(|n| format!("{q} : {n}"))
        })
        .collect::<Vec<_>>();
    let parents = (!parents.is_empty()).then(|| parents.join(" · "));
    let tuteurs = sqlx::query!(
        r#"SELECT t.nom, t.prenom, t.telephone, u.lien, u.contact_principal, u.acces_portail,
                  t.utilisateur_id IS NOT NULL AS "compte!"
             FROM tutelle u JOIN tuteur t ON t.id = u.tuteur_id
            WHERE u.inscription_id = $1 AND u.deleted_at IS NULL AND t.deleted_at IS NULL
            ORDER BY u.contact_principal DESC, t.nom, t.prenom, t.id"#,
        r.inscription
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|t| -> Result<TuteurDeFiche, Erreur> {
        Ok(TuteurDeFiche {
            nom_affiche: nom_affiche(&t.nom, &t.prenom, None),
            lien: lien_texte(t.lien.parse()?),
            telephone: t.telephone.as_deref().map(telephone_affiche),
            principal: t.contact_principal,
            portail: t.acces_portail,
            // D75 : le compte seul ne montre rien ; il faut aussi l'accès pour cet enfant.
            compte: match (t.compte, t.acces_portail) {
                (true, true) => Some("suit en ligne"),
                (true, false) => Some("a un compte, sans accès à cet élève"),
                (false, _) => None,
            },
        })
    })
    .collect::<Result<Vec<_>, _>>()?;
    let parcours = sqlx::query!(
        r#"SELECT an.libelle AS annee, c.nom AS "classe?", i.statut, i.date_sortie,
                  i.redoublant, x.code AS "examen?", r.mention AS "mention?"
             FROM inscription i
             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
             JOIN annee an ON an.id = s.annee_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN releve_examen_national r ON r.inscription_id = i.id
                                               AND r.deleted_at IS NULL
             LEFT JOIN examen_national x ON x.id = r.examen_national_id
            WHERE i.eleve_id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL
            ORDER BY s.date_debut DESC, i.date_entree DESC, i.id DESC"#,
        eleve.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| -> Result<AnneeDeParcours, Erreur> {
        let quand = l
            .date_sortie
            .map(|d| format!(" le {}", date_fr(d)))
            .unwrap_or_default();
        let e = if feminin { "e" } else { "" };
        let situation = match l.statut.parse::<StatutInscription>()? {
            StatutInscription::Inscrit if l.redoublant => "Redouble".to_owned(),
            StatutInscription::Inscrit => format!("Inscrit{e}"),
            StatutInscription::Transfere => format!("Transféré{e}{quand}"),
            StatutInscription::Abandon => format!("A quitté l'école{quand}"),
            StatutInscription::Exclu => format!("Exclu{e}{quand}"),
        };
        Ok(AnneeDeParcours {
            annee: l.annee,
            classe: l.classe,
            situation,
            // Ce que la liste officielle affiche ; la moyenne et les notes restent au relevé.
            examen: l.examen.map(|x| {
                let mention = l.mention.map(|m| format!(" · {m}")).unwrap_or_default();
                format!("Admis{e} au {x}{mention}")
            }),
        })
    })
    .collect::<Result<Vec<_>, _>>()?;
    Ok(FicheEleve {
        naissance,
        parents,
        tuteurs,
        parcours,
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
        liens: if a("eleve.gerer") && r.ouverte && statut == StatutInscription::Inscrit {
            crate::scolarite::guichet::liens_proposes()
        } else {
            Vec::new()
        },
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
                      -- Un examen blanc publié n'attend plus de note ; corrigé par un autre, non plus.
                      AND NOT EXISTS (SELECT 1 FROM epreuve_examen_blanc b
                                        JOIN session_examen_blanc x ON x.id = b.session_id
                                       WHERE b.id = e.epreuve_examen_blanc_id
                                         AND (x.statut = 'publiee' OR b.correcteur_id IS NOT NULL))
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
/// jour-là ; l'enseignant (`absence.saisir_siennes`) ses classes, et celle où il remplace ce
/// jour-là (D-050, point 5). En mode par cours, une ligne par cours. Les mêmes droits que
/// `feuille_d_appel` et `faire_l_appel`.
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
                        AND e.utilisateur_id = $3 AND (t.id IS NULL OR a.id = t.id))
                   OR EXISTS (
                     SELECT 1 FROM modification_seance m
                       JOIN seance s ON s.id = m.seance_id
                       JOIN enseignant e ON e.id = m.enseignant_remplacant_id
                      WHERE m.type = 'remplacement' AND m.date = $4 AND m.deleted_at IS NULL
                        AND e.utilisateur_id = $3 AND e.deleted_at IS NULL
                        AND s.classe_id = c.id AND (t.id IS NULL OR s.attribution_id = t.id)))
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

// --- Saisir des notes (B3, D-061) -----------------------------------------------------------

/// Un cours que la personne peut noter.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CoursANoter {
    pub attribution: AttributionId,
    pub classe: ClasseId,
    pub classe_nom: String,
    pub matiere: String,
    /// Évaluations passées de période ouverte où un élève attend encore sa note.
    pub notes_a_saisir: i64,
    /// « 2 évaluations attendent leurs notes » ou « À jour ».
    pub phrase: String,
}

/// Une feuille d'examen blanc confiée à la personne : elle corrige, sans enseigner forcément
/// dans la classe (D134).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleACorriger {
    pub evaluation: EvaluationId,
    /// « CM2 B · Mathématiques ».
    pub titre: String,
    /// « CM2 blanc n°1 · 02/11/2026 ».
    pub detail: String,
    /// « 18 notes sur 32 ».
    pub compte: String,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CoursDuJour {
    /// Par classe puis matière ; l'écran les regroupe par classe.
    pub lignes: Vec<CoursANoter>,
    /// Les épreuves d'examen blanc qu'on lui a données à corriger.
    pub examens: Vec<FeuilleACorriger>,
    pub resume: String,
}

/// L'entrée de « Saisir des notes » : avec `evaluation.gerer_toutes`, tous les cours de
/// l'année de travail ; avec `evaluation.gerer_siennes`, ceux dont la personne est
/// l'enseignant actuel (mêmes droits que `creer_evaluation` et `saisir_notes`).
pub async fn cours_a_noter(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<CoursDuJour, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let toutes = d.exiger("evaluation.gerer_toutes").is_ok();
    if !toutes {
        d.exiger("evaluation.gerer_siennes")
            .map_err(|_| Erreur::interdit("evaluation.gerer_toutes"))?;
    }
    les_cours_a_noter(&mut cx, ctx, le, toutes).await
}

/// [`cours_a_noter`], droits déjà vérifiés ; aussi pour le carnet d'un téléphone (D-121).
async fn les_cours_a_noter(
    cx: &mut PgConnection,
    ctx: &Contexte,
    le: Date,
    toutes: bool,
) -> Result<CoursDuJour, Erreur> {
    let Some((annee, _, _)) = annee_de_travail(cx, ctx.ecole_id).await? else {
        return Ok(CoursDuJour {
            lignes: Vec::new(),
            examens: Vec::new(),
            resume: "Aucune année scolaire en cours.".to_owned(),
        });
    };
    let lignes = sqlx::query!(
        r#"SELECT t.id AS attribution, c.id AS classe, c.nom AS classe_nom, ma.libelle AS matiere,
                  (SELECT count(*) FROM evaluation e
                     JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
                    WHERE e.attribution_id = t.id AND e.deleted_at IS NULL AND e.date <= $4
                      AND NOT cp.cloturee
                      AND NOT EXISTS (SELECT 1 FROM epreuve_examen_blanc b
                                        JOIN session_examen_blanc x ON x.id = b.session_id
                                       WHERE b.id = e.epreuve_examen_blanc_id
                                         AND (x.statut = 'publiee'
                                              OR (NOT $5 AND b.correcteur_id IS NOT NULL)))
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
            WHERE t.ecole_id = $1 AND c.annee_scolaire_id = $2
              AND ($5 OR en.utilisateur_id = $3)
              AND t.deleted_at IS NULL AND en.deleted_at IS NULL AND c.deleted_at IS NULL
            ORDER BY c.nom, ma.libelle, t.id"#,
        ctx.ecole_id.0,
        annee.0,
        ctx.utilisateur_id.0,
        le,
        toutes
    )
    .fetch_all(&mut *cx)
    .await?;
    let lignes: Vec<CoursANoter> = lignes
        .into_iter()
        .map(|r| CoursANoter {
            attribution: AttributionId(r.attribution),
            classe: ClasseId(r.classe),
            classe_nom: r.classe_nom,
            matiere: r.matiere,
            notes_a_saisir: r.a_saisir,
            phrase: match r.a_saisir {
                0 => "À jour".to_owned(),
                1 => "1 évaluation attend ses notes".to_owned(),
                n => format!("{n} évaluations attendent leurs notes"),
            },
        })
        .collect();
    let examens = feuilles_a_corriger(cx, ctx, annee.0, le).await?;
    let a_faire = lignes.iter().filter(|l| l.notes_a_saisir > 0).count();
    let a_corriger = examens.iter().filter(|f| !f.complete).count();
    let resume = match (lignes.len(), a_faire, a_corriger) {
        (0, _, 0) if examens.is_empty() => "Aucun cours à noter.".to_owned(),
        (_, 0, 0) => "Toutes les notes sont saisies.".to_owned(),
        (_, 0, x) => format!(
            "{} vos notes.",
            accorder_feuilles(x, "d'examen blanc attend", "d'examen blanc attendent")
        ),
        (n, k, x) => {
            let mut r = if k == 1 {
                format!("1 cours sur {n} attend des notes")
            } else {
                format!("{k} cours sur {n} attendent des notes")
            };
            if x > 0 {
                r.push_str(&format!(
                    ", et {}",
                    accorder_feuilles(x, "d'examen blanc", "d'examen blanc")
                ));
            }
            r.push('.');
            r
        }
    };
    Ok(CoursDuJour {
        lignes,
        examens,
        resume,
    })
}

/// « 1 feuille d'examen blanc attend », « 2 feuilles d'examen blanc attendent ».
fn accorder_feuilles(n: usize, un: &str, plusieurs: &str) -> String {
    if n > 1 {
        format!("{n} feuilles {plusieurs}")
    } else {
        format!("{n} feuille {un}")
    }
}

/// Les feuilles des épreuves dont la personne est le correcteur désigné : examen lancé, pas
/// encore publié, épreuve passée, période ouverte.
async fn feuilles_a_corriger(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: uuid::Uuid,
    le: Date,
) -> Result<Vec<FeuilleACorriger>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT e.id, c.nom AS classe, m.libelle AS matiere, s.libelle AS session, e.date,
                  (SELECT count(*) FROM note n
                    WHERE n.evaluation_id = e.id AND n.deleted_at IS NULL
                      AND n.statut <> 'non_saisie') AS "notes!",
                  (SELECT count(*) FROM inscription i
                    WHERE i.classe_id = e.classe_id AND i.deleted_at IS NULL
                      AND i.date_entree <= e.date
                      AND (i.date_sortie IS NULL OR i.date_sortie >= e.date)) AS "eleves!"
             FROM epreuve_examen_blanc b
             JOIN enseignant t ON t.id = b.correcteur_id AND t.deleted_at IS NULL
             JOIN session_examen_blanc s ON s.id = b.session_id AND s.statut = 'en_cours'
             JOIN evaluation e ON e.epreuve_examen_blanc_id = b.id AND e.deleted_at IS NULL
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id AND NOT cp.cloturee
             JOIN classe c ON c.id = e.classe_id
             JOIN matiere m ON m.id = b.matiere_id
            WHERE b.ecole_id = $1 AND b.annee_scolaire_id = $2 AND t.utilisateur_id = $3
              AND b.deleted_at IS NULL AND e.date <= $4
            ORDER BY e.date, m.libelle, c.nom, e.id"#,
        ctx.ecole_id.0,
        annee,
        ctx.utilisateur_id.0,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    // Une classe sans élève n'a rien à corriger.
    .filter(|r| r.eleves > 0)
    .map(|r| FeuilleACorriger {
        evaluation: EvaluationId(r.id),
        titre: format!("{} · {}", r.classe, r.matiere),
        detail: format!("{} · {}", r.session, date_fr(r.date)),
        compte: format!(
            "{} sur {}",
            pluriel(r.notes as usize, "note", "notes"),
            r.eleves
        ),
        complete: r.notes >= r.eleves,
    })
    .collect())
}

/// Le libellé donné, s'il dit autre chose que le type.
fn libelle_dit(libelle: &str, le_type: &str) -> Option<String> {
    (!libelle.trim().is_empty() && libelle != le_type).then(|| libelle.to_owned())
}

/// Une évaluation dont la période est clôturée, et pas rouverte pour la classe.
const PERIODE_CLOSE: &str = "période clôturée";

/// Une évaluation du cours, telle que la liste la montre.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EvaluationDuCours {
    pub evaluation: EvaluationId,
    /// « Devoir du 30/10/2026 », suivi du libellé s'il y en a un.
    pub titre: String,
    /// « sur 20 · Trimestre 1 », « sur 20 · ne compte pas dans la moyenne ».
    pub detail: String,
    /// « 18 notes sur 32 ».
    pub compte: String,
    pub complete: bool,
    /// Faux si sa période est clôturée (et pas rouverte pour la classe), ou son examen publié.
    pub ouverte: bool,
    /// « période clôturée », « résultats publiés » : pourquoi elle ne se remplit plus.
    pub fermee: Option<&'static str>,
    /// « Devoir », « Composition » : le type, à montrer en étiquette.
    pub type_evaluation: String,
    /// « Trimestre 1 » : la période, à montrer en étiquette et pour regrouper.
    pub periode: String,
    /// « 30/10/2026 ».
    pub date: String,
    /// Le libellé donné, s'il dit autre chose que le type.
    pub libelle: Option<String>,
    /// « 20 ».
    pub note_sur: String,
    pub compte_dans_moyenne: bool,
}

/// Une période du calendrier de la classe, pour choisir où tombe une nouvelle évaluation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PeriodeDuCours {
    /// « Trimestre 1 ».
    pub libelle: String,
    pub du: Date,
    pub au: Date,
    /// « du 01/10/2026 au 20/12/2026 ».
    pub dates: String,
    /// Faux si clôturée (et pas rouverte pour la classe) : on n'y crée plus rien.
    pub ouverte: bool,
    /// Aujourd'hui tombe dedans.
    pub en_cours: bool,
    /// La date à proposer si on la choisit : aujourd'hui borné à la période.
    pub date_proposee: Date,
}

/// Un type d'évaluation proposé à la création.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TypePropose {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NotesDuCours {
    pub attribution: AttributionId,
    #[serde(skip)]
    pub(crate) matiere: uuid::Uuid,
    /// « CM2 A · Mathématiques ».
    pub titre: String,
    /// La plus récente en haut.
    pub evaluations: Vec<EvaluationDuCours>,
    /// Les types qui ont un poids dans le calendrier de la classe (une note qui compte doit
    /// compter quelque part) ; le premier est proposé (« Devoir » s'il y est).
    pub types: Vec<TypePropose>,
    /// Les périodes du calendrier, dans l'ordre ; la date d'une nouvelle évaluation reste
    /// entre `du` et `au` de la période choisie (D-061, point 6).
    pub periodes: Vec<PeriodeDuCours>,
    /// Le libellé de la période proposée (celle de `date_proposee`).
    pub periode_proposee: Option<String>,
    /// Les valeurs proposées pour une nouvelle évaluation.
    pub date_proposee: Date,
    /// « 20 » : la base de notation du calendrier.
    pub note_sur_proposee: String,
    /// Pourquoi on ne peut pas créer, s'il le faut (« Aucun type d'évaluation n'a de poids… »).
    pub creation_impossible: Option<String>,
}

/// Le cours ouvert : ses évaluations et de quoi en créer une (D-061).
pub async fn notes_du_cours(
    pool: &PgPool,
    ctx: &Contexte,
    attribution: AttributionId,
    le: Date,
) -> Result<NotesDuCours, Erreur> {
    le_cours(&mut *pool.acquire().await?, ctx, attribution, le).await
}

async fn le_cours(
    cx: &mut PgConnection,
    ctx: &Contexte,
    attribution: AttributionId,
    le: Date,
) -> Result<NotesDuCours, Erreur> {
    let a = sqlx::query!(
        r#"SELECT t.enseignant_id, c.id AS classe, c.nom AS classe_nom, ma.libelle AS matiere,
                  ma.id AS matiere_id, k.id AS "calendrier?", (k.base_notation * 100)::int8 AS "base?"
             FROM attribution t
             JOIN classe c ON c.id = t.classe_id
             JOIN programme p ON p.id = t.programme_id
             JOIN matiere ma ON ma.id = p.matiere_id
             LEFT JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id
                                   AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
            WHERE t.id = $1 AND t.ecole_id = $2 AND t.deleted_at IS NULL"#,
        attribution.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "attribution",
    })?;
    crate::evaluation::exiger_droit_sur(cx, ctx, a.enseignant_id).await?;
    let evaluations = sqlx::query!(
        r#"SELECT e.id, te.libelle AS type_libelle, e.libelle, e.date,
                  (e.note_sur * 100)::int8 AS "note_sur!", e.compte_dans_moyenne,
                  cp.cloturee, ph.libelle AS periode,
                  EXISTS (SELECT 1 FROM reouverture_periode r
                           WHERE r.calendrier_periode_id = cp.id AND r.classe_id = e.classe_id
                             AND r.fermee_le IS NULL AND r.deleted_at IS NULL) AS "rouverte!",
                  EXISTS (SELECT 1 FROM epreuve_examen_blanc b
                            JOIN session_examen_blanc x ON x.id = b.session_id
                           WHERE b.id = e.epreuve_examen_blanc_id
                             AND x.statut = 'publiee') AS "publiee!",
                  (SELECT count(*) FROM note n
                    WHERE n.evaluation_id = e.id AND n.deleted_at IS NULL
                      AND n.statut <> 'non_saisie') AS "notes!",
                  (SELECT count(*) FROM inscription i
                    WHERE i.classe_id = e.classe_id AND i.deleted_at IS NULL
                      AND i.date_entree <= e.date
                      AND (i.date_sortie IS NULL OR i.date_sortie >= e.date)) AS "eleves!"
             FROM evaluation e
             JOIN type_evaluation te ON te.id = e.type_evaluation_id
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE e.attribution_id = $1 AND e.deleted_at IS NULL
            ORDER BY e.date DESC, e.id DESC"#,
        attribution.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let mut titre = format!("{} du {}", r.type_libelle, date_fr(r.date));
        if !r.libelle.trim().is_empty() && r.libelle != r.type_libelle {
            titre.push_str(&format!(" · {}", r.libelle));
        }
        let sur = Centiemes::depuis_centiemes(r.note_sur);
        let detail = if r.compte_dans_moyenne {
            format!("sur {sur} · {}", r.periode)
        } else {
            format!("sur {sur} · ne compte pas dans la moyenne")
        };
        let fermee = match (r.rouverte, r.cloturee, r.publiee) {
            (true, _, _) | (_, false, false) => None,
            (_, true, _) => Some(PERIODE_CLOSE),
            (_, _, true) => Some("résultats publiés"),
        };
        EvaluationDuCours {
            evaluation: EvaluationId(r.id),
            type_evaluation: r.type_libelle.clone(),
            periode: r.periode.clone(),
            date: date_fr(r.date),
            libelle: libelle_dit(&r.libelle, &r.type_libelle),
            note_sur: sur.to_string(),
            compte_dans_moyenne: r.compte_dans_moyenne,
            titre,
            detail,
            compte: match r.eleves {
                0 => "aucun élève".to_owned(),
                n => format!("{} sur {n}", pluriel(r.notes as usize, "note", "notes")),
            },
            complete: r.notes >= r.eleves,
            ouverte: fermee.is_none(),
            fermee,
        }
    })
    .collect();
    let mut types: Vec<TypePropose> = match a.calendrier {
        None => Vec::new(),
        Some(k) => sqlx::query!(
            r#"SELECT te.code AS "code!", te.libelle
                 FROM ponderation p JOIN type_evaluation te ON te.id = p.type_evaluation_id
                WHERE p.calendrier_id = $1 AND p.deleted_at IS NULL
                  AND te.actif AND te.deleted_at IS NULL
                ORDER BY te.libelle"#,
            k
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|r| TypePropose {
            code: r.code,
            libelle: r.libelle,
        })
        .collect(),
    };
    // Les périodes, et la date proposée : aujourd'hui s'il tombe dans une période ouverte ;
    // sinon (vacances) le dernier jour de la dernière période ouverte passée, ou le premier
    // jour de la suivante [AMÉLIORATION] — une date que `creer_evaluation` acceptera.
    let periodes: Vec<PeriodeDuCours> = match a.calendrier {
        None => Vec::new(),
        Some(k) => sqlx::query!(
            r#"SELECT ph.libelle, cp.date_debut, cp.date_fin,
                      (NOT cp.cloturee OR EXISTS (
                        SELECT 1 FROM reouverture_periode r
                         WHERE r.calendrier_periode_id = cp.id AND r.classe_id = $2
                           AND r.fermee_le IS NULL AND r.deleted_at IS NULL)) AS "ouverte!"
                 FROM calendrier_periode cp JOIN periode ph ON ph.id = cp.periode_id
                WHERE cp.calendrier_id = $1 AND cp.deleted_at IS NULL
                ORDER BY cp.date_debut"#,
            k,
            a.classe
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|r| PeriodeDuCours {
            dates: format!("du {} au {}", date_fr(r.date_debut), date_fr(r.date_fin)),
            ouverte: r.ouverte,
            en_cours: r.date_debut <= le && le <= r.date_fin,
            date_proposee: le.clamp(r.date_debut, r.date_fin),
            libelle: r.libelle,
            du: r.date_debut,
            au: r.date_fin,
        })
        .collect(),
    };
    let proposee = periodes.iter().filter(|p| p.ouverte).min_by_key(|p| {
        if p.en_cours {
            (0, 0)
        } else if p.au < le {
            (1, (le - p.au).whole_days())
        } else {
            (2, (p.du - le).whole_days())
        }
    });
    let date_proposee = proposee.map_or(le, |p| p.date_proposee);
    let periode_proposee = proposee.map(|p| p.libelle.clone());
    if let Some(i) = types.iter().position(|t| t.code == "DEVOIR") {
        let devoir = types.remove(i);
        types.insert(0, devoir);
    }
    let creation_impossible = if a.calendrier.is_none() {
        Some(
            "Le calendrier de cette classe n'est pas encore ouvert : à régler dans Réglages."
                .to_owned(),
        )
    } else if types.is_empty() {
        Some("Aucun type d'évaluation n'a encore de poids : à régler dans Réglages.".to_owned())
    } else {
        None
    };
    Ok(NotesDuCours {
        attribution,
        matiere: a.matiere_id,
        titre: format!("{} · {}", a.classe_nom, a.matiere),
        evaluations,
        types,
        periodes,
        periode_proposee,
        date_proposee,
        note_sur_proposee: Centiemes::depuis_centiemes(a.base.unwrap_or(2000)).to_string(),
        creation_impossible,
    })
}

/// Une ligne de la feuille de notes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDeNotes {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub statut: StatutNote,
    /// « 14,5 », pour une note notée.
    pub valeur: Option<String>,
    /// À rendre à `saisir_notes` ; vide : pas encore de note.
    pub version: Option<i64>,
    /// « absent justifié » possible (absence justifiée ce jour-là, D53).
    pub peut_justifier: bool,
    /// « dispensé » possible (dispense de la matière, D54).
    pub peut_dispenser: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleDeNotes {
    pub evaluation: EvaluationId,
    pub attribution: AttributionId,
    /// « CM2 A · Mathématiques ».
    pub titre: String,
    /// « Devoir du 30/10/2026 · sur 20 ».
    pub sous_titre: String,
    /// « 20 » : la note la plus haute.
    pub note_sur: String,
    /// « Devoir », « Composition ».
    pub type_evaluation: String,
    /// « Trimestre 1 ».
    pub periode: String,
    /// « 20/12/2026 ».
    pub date: String,
    /// Le libellé donné, s'il dit autre chose que le type.
    pub libelle: Option<String>,
    pub compte_dans_moyenne: bool,
    pub lignes: Vec<LigneDeNotes>,
    /// « 18 notes sur 32 ».
    pub compte: String,
    /// Faux si la période est clôturée : la feuille se lit, sans champ.
    pub ouverte: bool,
    pub fermee: Option<String>,
}

/// Pourquoi une feuille se lit seulement : les mêmes conditions que le refus de la saisie.
/// `close` : sa période est clôturée, et pas rouverte pour la classe.
fn lue_seulement(
    close: bool,
    rouverte: bool,
    epreuve: Option<&crate::examens::blancs::DroitDeFeuille>,
) -> Option<String> {
    use domaine::enums::StatutSessionExamen;
    if close {
        return Some(
            "Période clôturée : les bulletins sont faits. La feuille se lit seulement.".into(),
        );
    }
    let f = epreuve?;
    if f.statut == StatutSessionExamen::Publiee && !rouverte {
        Some("Résultats publiés : pour corriger une note, rouvrir d'abord l'examen blanc.".into())
    } else if !f.peut_noter {
        Some(format!(
            "{} corrige cette épreuve. La feuille se lit seulement.",
            f.correcteur.as_deref().unwrap_or("Un autre enseignant")
        ))
    } else {
        None
    }
}

/// La feuille de notes d'une évaluation, prête à montrer (D-061) ; mêmes droits que
/// `evaluation::lecture::feuille_de_notes`, dont elle reprend les lignes.
pub async fn feuille_de_notes(
    pool: &PgPool,
    ctx: &Contexte,
    evaluation: EvaluationId,
) -> Result<FeuilleDeNotes, Erreur> {
    let brutes = crate::evaluation::lecture::feuille_de_notes(pool, ctx, evaluation).await?;
    let mut cx = pool.acquire().await?;
    let e = sqlx::query!(
        r#"SELECT e.attribution_id, e.classe_id, e.date, (e.note_sur * 100)::int8 AS "note_sur!",
                  e.libelle, te.libelle AS type_libelle, c.nom AS classe_nom,
                  ma.libelle AS matiere, cp.id AS periode, cp.cloturee,
                  ph.libelle AS periode_libelle, e.compte_dans_moyenne,
                  t.enseignant_id, e.epreuve_examen_blanc_id
             FROM evaluation e
             JOIN type_evaluation te ON te.id = e.type_evaluation_id
             JOIN classe c ON c.id = e.classe_id
             JOIN attribution t ON t.id = e.attribution_id
             JOIN programme p ON p.id = t.programme_id
             JOIN matiere ma ON ma.id = p.matiere_id
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE e.id = $1 AND e.ecole_id = $2"#,
        evaluation.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let rouverte = crate::evaluation::reouverture_en_cours(&mut cx, e.periode, e.classe_id).await?;
    let epreuve = match e.epreuve_examen_blanc_id {
        None => None,
        Some(x) => {
            Some(crate::examens::blancs::droit_de_feuille(&mut cx, ctx, x, e.enseignant_id).await?)
        }
    };
    let fermee = lue_seulement(e.cloturee && !rouverte, rouverte, epreuve.as_ref());
    let ouverte = fermee.is_none();
    let ids: Vec<uuid::Uuid> = brutes.iter().map(|l| l.inscription.0).collect();
    let appuis = crate::evaluation::notes::appuis(&mut cx, evaluation.0, &ids).await?;
    let sur = Centiemes::depuis_centiemes(e.note_sur);
    let mut sous_titre = format!("{} du {}", e.type_libelle, date_fr(e.date));
    if !e.libelle.trim().is_empty() && e.libelle != e.type_libelle {
        sous_titre.push_str(&format!(" · {}", e.libelle));
    }
    sous_titre.push_str(&format!(" · sur {sur}"));
    let saisies = brutes
        .iter()
        .filter(|l| l.statut != StatutNote::NonSaisie)
        .count();
    let n = brutes.len();
    let lignes = brutes
        .into_iter()
        .map(|l| LigneDeNotes {
            nom_affiche: nom_affiche(&l.nom, &l.prenom, l.suffixe_homonyme),
            statut: l.statut,
            valeur: l.valeur.map(|v| v.to_string()),
            version: l.version,
            peut_justifier: appuis.justifiees.contains(&l.inscription.0),
            peut_dispenser: appuis.dispenses.contains(&l.inscription.0),
            inscription: l.inscription,
        })
        .collect();
    Ok(FeuilleDeNotes {
        evaluation,
        attribution: AttributionId(e.attribution_id),
        titre: format!("{} · {}", e.classe_nom, e.matiere),
        sous_titre,
        note_sur: sur.to_string(),
        type_evaluation: e.type_libelle.clone(),
        periode: e.periode_libelle,
        date: date_fr(e.date),
        libelle: libelle_dit(&e.libelle, &e.type_libelle),
        compte_dans_moyenne: e.compte_dans_moyenne,
        lignes,
        compte: format!("{} sur {n}", pluriel(saisies, "note", "notes")),
        ouverte,
        fermee,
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
