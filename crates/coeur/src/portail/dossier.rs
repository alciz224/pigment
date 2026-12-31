//! Le détail d'un élève sur le portail (D-115) : son dossier (les rubriques, les autres années)
//! puis une page par rubrique. Toutes les pages ont la même forme, écrite ici en phrases :
//! l'écran la montre, il ne calcule rien (D-008).
//!
//! Chaque page passe par une lecture de [`super::lecture`], qui revérifie les droits (D75, D79).

use std::collections::{BTreeMap, BTreeSet};

use domaine::annee::Centiemes;
use domaine::discipline::EtatSanction;
use domaine::enums::{
    DemiJournee, StatutAbsence, StatutAnnee, StatutFrais, StatutInscription, StatutNote,
    StatutPaiement, TypeAbsence, TypeDemande,
};
use domaine::finances::EtatEcheance;
use domaine::id::{InscriptionId, UtilisateurId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::format_description::well_known::Iso8601;
use time::{Date, Duration, OffsetDateTime, Weekday};
use uuid::Uuid;

use super::accueil::{
    self, FaitPortail, ancien, classe_de, compte, court, demi_journees_manquees, fraicheur_de,
    nom_de, rang, situation,
};
use super::ecrire;
use super::lecture::{self, AbsencePortail, InscriptionVisible, Lien, NotePortail};
use crate::Erreur;
use crate::accueil::gnf;
use crate::emploi_du_temps::heure;
use crate::emploi_du_temps::jour::SeanceDuJour;
use crate::vues::edt::{en_clair, majuscule};
use crate::vues::jour;
use crate::vues::moyennes::{moyenne_fr, rang_fr};

// --- Le dossier ----------------------------------------------------------------------------------

/// Tout ce que la famille peut ouvrir sur un élève, pour une année et une école.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DossierEleve {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub classe: String,
    pub ecole: String,
    pub situation: Option<String>,
    /// Une ligne par rubrique ; son `genre` est la page qu'elle ouvre.
    pub rubriques: Vec<FaitPortail>,
    /// D75 : ses autres années, celles où la personne était déjà son tuteur.
    pub annees: Vec<AutreAnnee>,
    /// « Écrire à l'école », pour cet élève (D-116).
    pub gestes: Vec<Geste>,
    pub fraicheur: String,
    pub ancien: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AutreAnnee {
    pub inscription: InscriptionId,
    /// « CM1 B · 2025-2026 ».
    pub titre: String,
    pub ecole: String,
    /// « Reste à payer : 150 000 GNF » : une dette d'une année passée se paie toujours (D-033).
    pub detail: Option<String>,
    /// Ce qui reste à payer d'une année finie, sinon 0 : pour la page des frais.
    #[serde(skip)]
    restant: i64,
}

/// Ce qu'une page demande à lire : la personne, l'élève, le moment.
struct Cadre<'a> {
    pool: &'a PgPool,
    utilisateur: UtilisateurId,
    i: &'a InscriptionVisible,
    maintenant: OffsetDateTime,
}

impl Cadre<'_> {
    fn le(&self) -> Date {
        self.maintenant.date()
    }

    fn permis(&self, p: &str) -> bool {
        self.i.lectures.iter().any(|l| l == p)
    }

    /// Ses propres demandes se relisent, même celles d'une année finie.
    fn demande(&self) -> bool {
        self.i.lien == Lien::Parent && self.permis(lecture::DEMANDER)
    }

    /// L'élève est dans l'école et l'année court : ses cours se montrent.
    fn present(&self) -> bool {
        self.i.statut == StatutInscription::Inscrit && court(self.i, self.le())
    }

    /// L'année a commencé : il peut y avoir des notes, des absences, des bulletins.
    fn commencee(&self) -> bool {
        self.i.statut_annee != StatutAnnee::Preparation || court(self.i, self.le())
    }
}

/// D79 : un dossier d'un autre, ou refermé par l'école, a la même réponse qu'un dossier inconnu.
fn trouver(v: &[InscriptionVisible], i: InscriptionId) -> Result<&InscriptionVisible, Erreur> {
    v.iter().find(|x| x.inscription == i).ok_or_else(|| {
        Erreur::metier(
            "DOSSIER_FERME",
            "Ce dossier n'est pas ouvert sur votre compte. Voir le secrétariat de l'école.",
        )
    })
}

pub async fn dossier(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    maintenant: OffsetDateTime,
) -> Result<DossierEleve, Erreur> {
    let visibles = lecture::enfants(pool, utilisateur).await?;
    let i = trouver(&visibles, inscription)?;
    let c = Cadre {
        pool,
        utilisateur,
        i,
        maintenant,
    };
    Ok(DossierEleve {
        inscription,
        nom_affiche: nom_de(i),
        classe: classe_de(i),
        ecole: i.ecole.clone(),
        situation: situation(i, c.le()),
        rubriques: rubriques(&c).await?,
        annees: autres_annees(&c, &visibles).await?,
        gestes: ecrire::geste(i, false).into_iter().collect(),
        fraicheur: fraicheur_de(i, maintenant),
        ancien: ancien(i, maintenant),
    })
}

/// Les rubriques que l'école ouvre (D75), dans l'ordre d'une journée. Les examens et la
/// discipline n'apparaissent que s'il y a quelque chose à lire.
async fn rubriques(c: &Cadre<'_>) -> Result<Vec<FaitPortail>, Erreur> {
    let (pool, u, i) = (c.pool, c.utilisateur, c.i.inscription);
    let rien = |genre, texte: &str| FaitPortail {
        genre,
        titre: "",
        texte: texte.to_owned(),
        detail: None,
        ton: "neutre",
    };
    let mut v = Vec::with_capacity(8);
    if c.present() && c.permis(lecture::EMPLOI_DU_TEMPS) {
        v.extend(accueil::cours(pool, u, i, c.le()).await?);
    }
    if c.commencee() && c.permis(lecture::NOTES) {
        v.push(
            accueil::derniere_note(pool, u, i)
                .await?
                .unwrap_or_else(|| {
                    rien(
                        "note",
                        if c.present() {
                            "Pas encore de note"
                        } else {
                            "Aucune note"
                        },
                    )
                }),
        );
    }
    if c.commencee() && c.permis(lecture::BULLETINS) {
        v.push(dernier_bulletin(c).await?);
    }
    if c.commencee() && c.permis(lecture::ABSENCES) {
        v.push(accueil::absences(pool, u, c.i).await?);
    }
    if c.permis(lecture::FINANCES) {
        v.extend(accueil::frais(pool, u, i, c.le()).await?);
    }
    if c.permis(lecture::EXAMENS) {
        let e = lecture::examens(pool, u, i).await?;
        let n = e.examens_blancs.len() + e.examens_nationaux.len();
        if n > 0 {
            v.push(rien("examens", &compte(n, "résultat", "résultats")));
        }
    }
    if c.permis(lecture::DISCIPLINE) {
        let n = lecture::discipline(pool, u, i, c.le())
            .await?
            .sanctions
            .len();
        if n > 0 {
            v.push(rien("discipline", &compte(n, "sanction", "sanctions")));
        }
    }
    for f in &mut v {
        f.titre = match f.genre {
            "cours" => "Emploi du temps, aujourd'hui",
            "note" => "Notes",
            "bulletins" => "Bulletins",
            "absences" => "Absences et retards",
            "frais" => "Frais de l'école",
            "examens" => "Examens",
            _ => "Discipline",
        };
    }
    Ok(v)
}

async fn dernier_bulletin(c: &Cadre<'_>) -> Result<FaitPortail, Erreur> {
    let b = lecture::bulletins(c.pool, c.utilisateur, c.i.inscription, c.le()).await?;
    let fait = |texte: String, detail: Option<String>, ton| FaitPortail {
        genre: "bulletins",
        titre: "",
        texte,
        detail,
        ton,
    };
    if b.blocage.is_some() {
        return Ok(fait("Pas encore remis".into(), None, "attention"));
    }
    let Some(dernier) = b.bulletins.last() else {
        return Ok(match b.en_correction.last() {
            Some(p) => fait(format!("{p} : en correction"), None, "info"),
            None if c.present() => fait("Pas encore de bulletin".into(), None, "neutre"),
            None => fait("Aucun bulletin".into(), None, "neutre"),
        });
    };
    let periodes = periodes(c.pool, &[dernier.periode.0]).await?;
    let p = periodes.get(&dernier.periode.0).cloned();
    Ok(fait(
        match dernier.moyenne_generale {
            Some(m) => format!(
                "{} : {}\u{a0}sur\u{a0}{}",
                p.unwrap_or_default(),
                moyenne_fr(m),
                dernier.base_notation
            ),
            None => format!("{} : sans moyenne", p.unwrap_or_default()),
        },
        dernier.mention.clone(),
        "neutre",
    ))
}

/// « 1er trimestre » de chaque période.
async fn periodes(pool: &PgPool, ids: &[Uuid]) -> Result<BTreeMap<Uuid, String>, Erreur> {
    Ok(sqlx::query!(
        "SELECT k.id, p.libelle FROM calendrier_periode k JOIN periode p ON p.id = k.periode_id
          WHERE k.id = ANY($1)",
        ids
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| (r.id, r.libelle))
    .collect())
}

/// Les autres années de l'élève, la plus récente d'abord. Un changement de classe laisse deux
/// inscriptions la même année (D63) : une seule ligne, celle où il est encore.
async fn autres_annees(
    c: &Cadre<'_>,
    visibles: &[InscriptionVisible],
) -> Result<Vec<AutreAnnee>, Erreur> {
    let mut vues = BTreeSet::from([(c.i.ecole.clone(), c.i.annee.clone())]);
    let mut siennes: Vec<&InscriptionVisible> = visibles
        .iter()
        .filter(|x| x.eleve == c.i.eleve && x.inscription != c.i.inscription)
        .collect();
    siennes.sort_by_key(|x| (std::cmp::Reverse(x.annee_du), rang(x, c.le())));
    let mut v = Vec::new();
    for x in siennes {
        if !vues.insert((x.ecole.clone(), x.annee.clone())) {
            continue;
        }
        let voit_les_frais = x.lectures.iter().any(|l| l == lecture::FINANCES);
        // L'année qui court a ses dates de paiement : le reste d'une année ne se dit qu'une fois
        // qu'elle est finie.
        let finie = x.statut_annee == StatutAnnee::Cloturee || x.annee_au < c.le();
        let restant = if voit_les_frais && finie {
            lecture::finances(c.pool, c.utilisateur, x.inscription, c.le())
                .await?
                .compte
                .restant
        } else {
            0
        };
        v.push(AutreAnnee {
            inscription: x.inscription,
            titre: classe_de(x),
            ecole: x.ecole.clone(),
            detail: (restant > 0).then(|| format!("Reste à payer : {}", gnf(restant))),
            restant,
        });
    }
    Ok(v)
}

// --- La forme d'une page -------------------------------------------------------------------------

/// Une page du dossier, ou du courrier (D-116). L'ordre des champs est l'ordre de lecture.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct PagePortail {
    /// « Notes ».
    pub titre: String,
    /// « Aïssatou BAH ».
    pub eleve: String,
    /// « CM2 A · 2026-2027 ».
    pub classe: String,
    /// La période, la semaine : une seule est ouverte. Vide s'il n'y a rien à choisir.
    pub choix: Vec<ChoixPage>,
    pub phrase: Option<String>,
    pub chiffres: Vec<Chiffre>,
    pub groupes: Vec<Groupe>,
    /// Rien à montrer, et pourquoi.
    pub vide: Option<String>,
    /// La suite d'une longue liste : « Voir les plus anciens ».
    pub suite: Option<ChoixPage>,
    pub remarque: Option<String>,
    pub gestes: Vec<Geste>,
    /// Un message pas encore lu : l'écran qui le montre le dit au cloud (D132).
    pub a_lire: bool,
    pub fraicheur: String,
    pub ancien: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixPage {
    /// À renvoyer tel quel ; jamais montré.
    pub code: String,
    pub libelle: String,
    pub actif: bool,
}

/// Un bouton : « Écrire à l'école ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Geste {
    /// L'icône.
    pub genre: &'static str,
    pub libelle: &'static str,
    pub principal: bool,
    pub ouvre: Porte,
}

/// Un grand chiffre : « Moyenne · 12,40 · sur 20 ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Chiffre {
    pub titre: &'static str,
    pub valeur: String,
    pub detail: Option<String>,
    pub ton: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Groupe {
    pub titre: String,
    pub detail: Option<String>,
    /// Un texte seul (l'appréciation générale).
    pub texte: Option<String>,
    pub lignes: Vec<LignePage>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LignePage {
    /// « 08:00 », « 09:00 » : devant un cours.
    pub heures: Option<(String, String)>,
    pub titre: String,
    pub detail: Option<String>,
    /// Une phrase écrite pour la famille : l'appréciation, le motif.
    pub mot: Option<String>,
    /// « 14,5 ».
    pub valeur: Option<String>,
    /// « sur 20 ».
    pub sous_valeur: Option<String>,
    /// Une pastille : « À expliquer ».
    pub etat: Option<String>,
    /// `bon`, `attention`, `info`, `neutre`. Jamais `alerte` (D-114 point 4).
    pub ton: &'static str,
    /// Le cours n'a pas lieu.
    pub barree: bool,
    pub ouvre: Option<Porte>,
}

impl Default for LignePage {
    fn default() -> Self {
        LignePage {
            heures: None,
            titre: String::new(),
            detail: None,
            mot: None,
            valeur: None,
            sous_valeur: None,
            etat: None,
            ton: "neutre",
            barree: false,
            ouvre: None,
        }
    }
}

/// Où mène une ligne ou un bouton. À rendre tel quel ; jamais montré.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Porte {
    /// `page` ou `ecrire`.
    pub ecran: &'static str,
    /// L'élève dont c'est la page ; rien pour le courrier de toute la famille.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inscription: Option<InscriptionId>,
    /// La page ; sur `ecrire`, ce qu'on écrit.
    pub page: &'static str,
    /// Ce que la page montre ; sur `ecrire`, ce dont on parle.
    pub choix: String,
}

impl Porte {
    /// Une page du dossier de cet élève.
    fn dossier(i: InscriptionId, page: &'static str, choix: String) -> Self {
        Porte {
            ecran: "page",
            inscription: Some(i),
            page,
            choix,
        }
    }

    /// Une page du courrier : `messages`, `message`, `demandes`, `demande`.
    pub(super) fn courrier(page: &'static str, choix: String) -> Self {
        Porte {
            ecran: "page",
            inscription: None,
            page,
            choix,
        }
    }

    /// Le formulaire ; sans objet, on choisit d'abord ce qu'on veut dire.
    pub(super) fn ecrire(
        inscription: Option<InscriptionId>,
        objet: &'static str,
        cible: String,
    ) -> Self {
        Porte {
            ecran: "ecrire",
            inscription,
            page: objet,
            choix: cible,
        }
    }
}

/// Le portail ne montre jamais de rouge : une famille n'est pas en faute (D-114).
fn doux(ton: &'static str) -> &'static str {
    if ton == "alerte" { "attention" } else { ton }
}

/// Au moins la moitié du barème.
fn ton_note(valeur: Centiemes, sur: Centiemes) -> &'static str {
    if valeur.en_centiemes() * 2 >= sur.en_centiemes() {
        "bon"
    } else {
        "attention"
    }
}

/// Une page du dossier : `note`, `bulletins`, `bulletin`, `absences`, `frais`, `cours`,
/// `examens`, `discipline`. `choix` : le code d'un [`ChoixPage`] ou d'une [`Porte`].
pub async fn page(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    page: &str,
    choix: Option<&str>,
    maintenant: OffsetDateTime,
) -> Result<PagePortail, Erreur> {
    let visibles = lecture::enfants(pool, utilisateur).await?;
    let i = trouver(&visibles, inscription)?;
    let c = Cadre {
        pool,
        utilisateur,
        i,
        maintenant,
    };
    let permission = match page {
        "cours" => lecture::EMPLOI_DU_TEMPS,
        "note" => lecture::NOTES,
        "bulletins" | "bulletin" => lecture::BULLETINS,
        "absences" => lecture::ABSENCES,
        "frais" => lecture::FINANCES,
        "examens" => lecture::EXAMENS,
        "discipline" => lecture::DISCIPLINE,
        _ => return Err(Erreur::Introuvable { entite: "page" }),
    };
    if !c.permis(permission) {
        return Err(Erreur::metier(
            "RUBRIQUE_FERMEE",
            "L'école ne montre pas cette rubrique sur le portail. Voir le secrétariat.",
        ));
    }
    let p = match page {
        "cours" => cours(&c, choix).await?,
        "note" => notes(&c, choix).await?,
        "bulletins" => bulletins(&c).await?,
        "bulletin" => bulletin(&c, choix).await?,
        "absences" => absences(&c).await?,
        "frais" => frais(&c, &visibles).await?,
        "examens" => examens(&c).await?,
        _ => discipline(&c).await?,
    };
    Ok(PagePortail {
        eleve: nom_de(i),
        classe: classe_de(i),
        fraicheur: fraicheur_de(i, maintenant),
        ancien: ancien(i, maintenant),
        ..p
    })
}

// --- Notes ---------------------------------------------------------------------------------------

/// Les notes d'une période, la plus récente d'abord. Pas de moyenne : tant que la période est
/// ouverte elle change à chaque note, et le bulletin la donnera **[HYPOTHÈSE]** (D29, D-085).
async fn notes(c: &Cadre<'_>, choix: Option<&str>) -> Result<PagePortail, Erreur> {
    let lues = lecture::notes(c.pool, c.utilisateur, c.i.inscription)
        .await?
        .notes;
    let par_date: BTreeMap<Date, &str> = lues
        .iter()
        .map(|n| (n.periode_du, n.periode.as_str()))
        .collect();
    let mut p = PagePortail {
        titre: "Notes".into(),
        ..Default::default()
    };
    let Some(derniere) = par_date.keys().last().copied() else {
        p.vide = Some(
            if c.present() {
                "Pas encore de note cette année."
            } else {
                "Aucune note pour cette année."
            }
            .into(),
        );
        return Ok(p);
    };
    let ouverte = par_date
        .keys()
        .copied()
        .find(|d| choix == Some(d.to_string().as_str()))
        .unwrap_or(derniere);
    if par_date.len() > 1 {
        p.choix = par_date
            .iter()
            .map(|(d, libelle)| ChoixPage {
                code: d.to_string(),
                libelle: (*libelle).to_owned(),
                actif: *d == ouverte,
            })
            .collect();
    }
    let lignes: Vec<LignePage> = lues
        .iter()
        .filter(|n| n.periode_du == ouverte)
        .map(|n| ligne_de_note(n, c.i.fille))
        .collect();
    if c.permis(lecture::BULLETINS) && c.present() {
        p.phrase = Some("La moyenne paraît sur le bulletin, à la fin de la période.".into());
    }
    p.groupes = vec![Groupe {
        titre: par_date[&ouverte].to_owned(),
        detail: Some(compte(lignes.len(), "note", "notes")),
        lignes,
        ..Default::default()
    }];
    Ok(p)
}

fn ligne_de_note(n: &NotePortail, fille: bool) -> LignePage {
    // Le type toujours (D-061 point 6) ; le nom donné par l'enseignant s'il dit autre chose.
    // « Examen blanc de décembre — Mathématiques » : la matière est déjà le titre de la ligne.
    let nom = n.evaluation.strip_suffix(n.matiere.as_str());
    let nom = nom
        .and_then(|x| x.strip_suffix(" — "))
        .unwrap_or(&n.evaluation);
    let (cle, genre) = (
        cle_de_comparaison(nom),
        cle_de_comparaison(&n.type_evaluation),
    );
    let mut detail = Vec::with_capacity(3);
    if !cle.starts_with(&genre) || cle == genre {
        detail.push(n.type_evaluation.clone());
    }
    if cle != genre {
        detail.push(nom.to_owned());
    }
    detail.push(jour(n.date));
    let ligne = LignePage {
        titre: n.matiere.clone(),
        detail: Some(detail.join(" · ")),
        ..Default::default()
    };
    match (n.statut, n.valeur) {
        (StatutNote::Notee, Some(v)) => LignePage {
            valeur: Some(v.to_string()),
            sous_valeur: Some(format!("sur {}", n.note_sur)),
            ton: ton_note(v, n.note_sur),
            mot: (!n.compte_dans_moyenne).then(|| "Ne compte pas dans la moyenne.".into()),
            ..ligne
        },
        // D32 : 0, tant que l'école n'a pas accepté l'explication (D53).
        (StatutNote::Absent, _) => LignePage {
            etat: Some(accorde("Absent", fille)),
            ton: "attention",
            mot: n
                .compte_dans_moyenne
                .then(|| "Compte pour 0 tant que l'absence n'est pas justifiée.".into()),
            ..ligne
        },
        (StatutNote::Dispense, _) => LignePage {
            etat: Some(accorde("Dispensé", fille)),
            mot: Some("Ne compte pas dans la moyenne.".into()),
            ..ligne
        },
        _ => LignePage {
            etat: Some(accorde("Absent", fille)),
            mot: Some("Absence justifiée : ne compte pas dans la moyenne.".into()),
            ..ligne
        },
    }
}

fn accorde(mot: &str, fille: bool) -> String {
    format!("{mot}{}", if fille { "e" } else { "" })
}

// --- Bulletins -----------------------------------------------------------------------------------

/// Les bulletins de l'année. Retenu pour un impayé (D68) ou refait par l'école (D43) : on le dit.
async fn bulletins(c: &Cadre<'_>) -> Result<PagePortail, Erreur> {
    let b = lecture::bulletins(c.pool, c.utilisateur, c.i.inscription, c.le()).await?;
    let ids: Vec<Uuid> = b.bulletins.iter().map(|x| x.periode.0).collect();
    let libelles = periodes(c.pool, &ids).await?;
    let mut p = PagePortail {
        titre: "Bulletins".into(),
        ..Default::default()
    };
    // Le plus récent d'abord, comme les notes.
    let lignes: Vec<LignePage> = b
        .bulletins
        .iter()
        .rev()
        .map(|x| LignePage {
            titre: libelles.get(&x.periode.0).cloned().unwrap_or_default(),
            detail: x.mention.clone(),
            valeur: x.moyenne_generale.map(moyenne_fr),
            sous_valeur: x
                .moyenne_generale
                .map(|_| format!("sur {}", x.base_notation)),
            etat: x
                .moyenne_generale
                .is_none()
                .then(|| "Sans moyenne".to_owned()),
            ton: x
                .moyenne_generale
                .map_or("neutre", |m| ton_note(m, x.base_notation)),
            ouvre: Some(Porte::dossier(
                c.i.inscription,
                "bulletin",
                x.id.0.to_string(),
            )),
            ..Default::default()
        })
        .collect();
    p.phrase = b.blocage.or_else(|| {
        (!b.en_correction.is_empty()).then(|| {
            format!(
                "L'école corrige le bulletin du {} : il reviendra ici.",
                b.en_correction.join(" et du ")
            )
        })
    });
    if !lignes.is_empty() {
        p.groupes = vec![Groupe {
            titre: compte(lignes.len(), "bulletin", "bulletins"),
            lignes,
            ..Default::default()
        }];
    } else if p.phrase.is_none() {
        p.vide = Some(
            if c.present() {
                "Pas encore de bulletin. Il paraît ici quand l'école a clôturé la période."
            } else {
                "Aucun bulletin pour cette année."
            }
            .into(),
        );
    }
    Ok(p)
}

/// Un bulletin : la feuille imprimée par l'école, rangée pour un téléphone.
async fn bulletin(c: &Cadre<'_>, choix: Option<&str>) -> Result<PagePortail, Erreur> {
    let id = choix.and_then(|x| Uuid::parse_str(x).ok());
    let lu = match id {
        Some(id) => lecture::feuille(c.pool, c.utilisateur, c.i.inscription, id, c.le()).await?,
        None => None,
    };
    let Some((b, f)) = lu else {
        return Ok(PagePortail {
            titre: "Bulletin".into(),
            vide: Some(
                "Ce bulletin n'est plus ici : l'école le refait, ou ne l'a pas encore remis."
                    .into(),
            ),
            ..Default::default()
        });
    };
    let mut chiffres = vec![Chiffre {
        titre: "Moyenne",
        valeur: f.moyenne.clone().unwrap_or_else(|| "Sans moyenne".into()),
        detail: f.moyenne.is_some().then(|| f.bareme.clone()),
        ton: b
            .moyenne_generale
            .map_or("neutre", |m| ton_note(m, b.base_notation)),
    }];
    let mut chiffre = |titre, valeur: Option<String>, detail: Option<String>| {
        if let Some(valeur) = valeur {
            chiffres.push(Chiffre {
                titre,
                valeur,
                detail,
                ton: "neutre",
            });
        }
    };
    chiffre("Rang", f.rang, None);
    chiffre("Mention", f.mention, f.distinction.map(str::to_owned));
    chiffre(
        "Moyenne de la classe",
        b.moyenne_classe.map(moyenne_fr),
        b.moyenne_min
            .zip(b.moyenne_max)
            .map(|(x, h)| format!("de {} à {}", moyenne_fr(x), moyenne_fr(h))),
    );
    let tons: BTreeMap<Uuid, &'static str> = b
        .lignes
        .iter()
        .filter_map(|l| Some((l.id.0, ton_note(l.moyenne?, b.base_notation))))
        .collect();
    let matieres = f
        .matieres
        .into_iter()
        .map(|m| {
            let detail = [
                m.coefficient.map(|x| format!("Coefficient {x}")),
                m.moyenne_classe.map(|x| format!("Classe {x}")),
                m.rang,
            ];
            LignePage {
                titre: m.matiere,
                detail: Some(detail.into_iter().flatten().collect::<Vec<_>>().join(" · "))
                    .filter(|d| !d.is_empty()),
                mot: m.appreciation,
                valeur: m.moyenne,
                etat: m.note.map(str::to_owned),
                ton: tons.get(&m.ligne.0).copied().unwrap_or("neutre"),
                ..Default::default()
            }
        })
        .collect();
    let mut groupes = vec![Groupe {
        titre: "Matières".into(),
        lignes: matieres,
        ..Default::default()
    }];
    if let Some(texte) = f.appreciation.filter(|t| !t.trim().is_empty()) {
        groupes.push(Groupe {
            titre: "Appréciation générale".into(),
            texte: Some(texte),
            ..Default::default()
        });
    }
    let mut vie = Vec::new();
    if let Some(n) = f.conduite {
        vie.push(LignePage {
            titre: "Conduite".into(),
            valeur: Some(n),
            ..Default::default()
        });
    }
    for (titre, textes) in [("Assiduité", f.assiduite), ("Sanctions", f.sanctions)] {
        if !textes.is_empty() {
            vie.push(LignePage {
                titre: titre.into(),
                detail: Some(textes.join(" · ")),
                ..Default::default()
            });
        }
    }
    if !vie.is_empty() {
        groupes.push(Groupe {
            titre: "Vie à l'école".into(),
            lignes: vie,
            ..Default::default()
        });
    }
    Ok(PagePortail {
        titre: f.titre,
        chiffres,
        groupes,
        remarque: Some(format!(
            "{}. Copie pour information : le bulletin signé est remis par l'école.",
            f.fait_le
        )),
        ..Default::default()
    })
}

// --- Absences ------------------------------------------------------------------------------------

async fn absences(c: &Cadre<'_>) -> Result<PagePortail, Erreur> {
    let l = lecture::assiduite(c.pool, c.utilisateur, c.i.inscription).await?;
    let manquees = demi_journees_manquees(&l.absences);
    // L'année close n'attend plus rien : ni explication, ni réponse.
    let close = c.i.statut_annee == StatutAnnee::Cloturee;
    let a_expliquer = manquees
        .iter()
        .filter(|a| !close && a.suivi() == StatutAbsence::NonJustifiee)
        .count();
    let retards = l
        .absences
        .iter()
        .filter(|a| a.type_absence == TypeAbsence::Retard)
        .count();
    let mut p = PagePortail {
        titre: "Absences et retards".into(),
        ..Default::default()
    };
    // Les absences comptées une fois, avec les retards et les départs, dans l'ordre des dates.
    let lignes: Vec<LignePage> = l
        .absences
        .iter()
        .filter(|a| {
            a.type_absence != TypeAbsence::Absence || manquees.iter().any(|m| std::ptr::eq(*m, *a))
        })
        .map(|a| LignePage {
            ouvre: porte_d_absence(c, a),
            ..ligne_d_absence(a, close)
        })
        .collect();
    if lignes.is_empty() {
        p.vide = Some("Aucune absence, aucun retard.".into());
    } else {
        let nombre = |titre, n: usize, detail: Option<String>, ton| Chiffre {
            titre,
            valeur: n.to_string(),
            detail,
            ton,
        };
        p.chiffres = vec![
            nombre(
                "Absences",
                manquees.len(),
                (!manquees.is_empty()).then(|| {
                    if manquees.len() > 1 {
                        "demi-journées".into()
                    } else {
                        "demi-journée".into()
                    }
                }),
                "neutre",
            ),
            if close {
                let sans_raison = manquees
                    .iter()
                    .filter(|a| a.suivi() != StatutAbsence::Justifiee)
                    .count();
                nombre("Non justifiées", sans_raison, None, "neutre")
            } else {
                nombre(
                    "À expliquer",
                    a_expliquer,
                    None,
                    if a_expliquer > 0 { "attention" } else { "bon" },
                )
            },
            nombre("Retards", retards, None, "neutre"),
        ];
        // Une journée d'appel unique compte la journée entière (D49).
        if manquees
            .iter()
            .all(|a| a.demi_journee == DemiJournee::Journee)
        {
            p.chiffres[0].detail = None;
        }
        p.groupes.push(Groupe {
            titre: "Jour par jour".into(),
            lignes,
            ..Default::default()
        });
    }
    if a_expliquer > 0 && (c.present() || ecrire::peut_ecrire(c.i)) {
        p.phrase = Some(match c.i.lien {
            Lien::Parent if ecrire::peut_ecrire(c.i) => {
                "Pour expliquer une absence à l'école, toucher sa ligne.".into()
            }
            Lien::Parent => {
                "Une absence s'explique auprès de l'école : un mot, un appel ou une visite au secrétariat."
                    .into()
            }
            Lien::Eleve => "Tes parents expliquent une absence auprès de l'école.".into(),
        });
    }
    if !l.dispenses.is_empty() {
        p.vide = None;
        p.groupes.push(Groupe {
            titre: "Dispenses".into(),
            lignes: l
                .dispenses
                .iter()
                .map(|d| LignePage {
                    titre: d.matiere.clone(),
                    detail: Some(du_au(d.date_debut, d.date_fin)),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }
    Ok(p)
}

/// Une absence à expliquer ouvre le formulaire ; déjà expliquée par la personne, sa demande.
fn porte_d_absence(c: &Cadre<'_>, a: &AbsencePortail) -> Option<Porte> {
    if a.type_absence != TypeAbsence::Absence || !c.demande() {
        return None;
    }
    match (a.suivi(), a.demande) {
        (StatutAbsence::Justifiee, _) => None,
        (StatutAbsence::EnAttente | StatutAbsence::Refusee, Some(d)) => {
            Some(Porte::courrier("demande", d.0.to_string()))
        }
        (StatutAbsence::EnAttente, None) => None,
        (StatutAbsence::NonJustifiee | StatutAbsence::Refusee, _) => {
            ecrire::peut_ecrire(c.i).then(|| {
                Porte::ecrire(
                    Some(c.i.inscription),
                    TypeDemande::JustificationAbsence.as_str(),
                    a.absence.0.to_string(),
                )
            })
        }
    }
}

pub(super) fn du_au(du: Date, au: Date) -> String {
    if du == au {
        majuscule(&format!("le {}", jour(du)))
    } else {
        format!("Du {} au {}", jour(du), jour(au))
    }
}

fn ligne_d_absence(a: &AbsencePortail, close: bool) -> LignePage {
    let quand = match a.demi_journee {
        DemiJournee::Matin => " le matin",
        DemiJournee::ApresMidi => " l'après-midi",
        DemiJournee::Journee => "",
    };
    let quoi = match (a.type_absence, a.minutes_retard) {
        (TypeAbsence::Absence, _) if quand.is_empty() => "Absence toute la journée".to_owned(),
        (TypeAbsence::Absence, _) => format!("Absence{quand}"),
        (TypeAbsence::Retard, Some(1)) => format!("Retard d'une minute{quand}"),
        (TypeAbsence::Retard, Some(m)) if m > 1 => format!("Retard de {m} minutes{quand}"),
        (TypeAbsence::Retard, _) => format!("Retard{quand}"),
        (TypeAbsence::DepartAnticipe, _) => format!("Départ avant la fin{quand}"),
    };
    let (etat, ton) = match (a.type_absence, a.suivi()) {
        // Un retard ou un départ ne se réclame pas ; justifié, on le dit.
        (_, StatutAbsence::Justifiee) => (Some("Justifiée"), "bon"),
        (TypeAbsence::Absence, _) if close => (Some("Non justifiée"), "neutre"),
        (TypeAbsence::Absence, StatutAbsence::NonJustifiee) => (Some("À expliquer"), "attention"),
        (TypeAbsence::Absence, StatutAbsence::EnAttente) => (Some("En attente"), "info"),
        (TypeAbsence::Absence, StatutAbsence::Refusee) => (Some("Refusée"), "attention"),
        _ => (None, "neutre"),
    };
    let etat = match (a.type_absence, etat) {
        (TypeAbsence::Absence, e) => e,
        (_, e) => e.map(|_| "Justifié"),
    };
    LignePage {
        titre: majuscule(&jour(a.date)),
        detail: Some(match &a.motif {
            Some(m) => format!("{quoi} · {m}"),
            None => quoi,
        }),
        etat: etat.map(str::to_owned),
        ton,
        ..Default::default()
    }
}

// --- Frais ---------------------------------------------------------------------------------------

/// Ce qui reste à payer par date, les frais de l'année, les reçus (D61, D62, D66).
async fn frais(c: &Cadre<'_>, visibles: &[InscriptionVisible]) -> Result<PagePortail, Erreur> {
    let f = lecture::finances(c.pool, c.utilisateur, c.i.inscription, c.le()).await?;
    let mut p = PagePortail {
        titre: "Frais de l'école".into(),
        ..Default::default()
    };
    let actifs: Vec<_> = f
        .compte
        .frais
        .iter()
        .filter(|x| x.statut == StatutFrais::Actif)
        .collect();
    // D-033 : une dette d'une année passée se paie toujours, et retient la réinscription. On la
    // dit ici aussi, à part : elle n'est pas dans « Reste à payer ».
    let passees: Vec<LignePage> = autres_annees(c, visibles)
        .await?
        .into_iter()
        .filter(|a| a.restant > 0)
        .map(|a| LignePage {
            titre: a.titre,
            detail: Some(a.ecole),
            valeur: Some(gnf(a.restant)),
            ton: "attention",
            ..Default::default()
        })
        .collect();
    let anciennes = (!passees.is_empty()).then(|| Groupe {
        titre: "Reste des années passées".into(),
        lignes: passees,
        ..Default::default()
    });
    if actifs.is_empty() && f.recus.is_empty() {
        p.groupes.extend(anciennes);
        p.vide = Some("Aucun frais pour cette année.".into());
        return Ok(p);
    }
    let somme = |titre, n: i64, ton| Chiffre {
        titre,
        valeur: gnf(n),
        detail: None,
        ton,
    };
    p.chiffres = vec![
        somme(
            "Reste à payer",
            f.compte.restant,
            if f.compte.restant == 0 {
                "bon"
            } else {
                "neutre"
            },
        ),
        somme("Déjà payé", f.compte.verse, "neutre"),
    ];
    if f.compte.impaye > 0 {
        p.chiffres
            .insert(0, somme("En retard", f.compte.impaye, "attention"));
    }
    let mut dues: Vec<_> = actifs
        .iter()
        .flat_map(|x| x.echeances.iter().map(move |e| (*x, e)))
        .filter(|(_, e)| e.reste() > 0)
        .collect();
    dues.sort_by_key(|(_, e)| e.date_limite);
    if !dues.is_empty() {
        p.groupes.push(Groupe {
            titre: "À payer".into(),
            lignes: dues
                .iter()
                .map(|(x, e)| {
                    let retard = e.etat == EtatEcheance::EnRetard;
                    LignePage {
                        titre: if x.sans_echeancier {
                            x.libelle.clone()
                        } else {
                            format!("{} · {}", x.libelle, e.libelle)
                        },
                        detail: Some(if retard {
                            format!("Attendu depuis le {}", jour(e.date_limite))
                        } else {
                            format!("Avant le {}", jour(e.date_limite))
                        }),
                        valeur: Some(gnf(e.reste())),
                        ton: if retard { "attention" } else { "neutre" },
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        });
    }
    p.groupes.extend(anciennes);
    if !actifs.is_empty() {
        p.groupes.push(Groupe {
            titre: "Frais de l'année".into(),
            lignes: actifs
                .iter()
                .map(|x| LignePage {
                    titre: x.libelle.clone(),
                    detail: (x.total_reductions > 0)
                        .then(|| format!("Après une réduction de {}", gnf(x.total_reductions))),
                    valeur: Some(gnf(x.montant_initial - x.total_reductions)),
                    etat: (x.restant == 0).then(|| "Réglé".into()),
                    ton: if x.restant == 0 { "bon" } else { "neutre" },
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }
    if !f.recus.is_empty() {
        p.groupes.push(Groupe {
            titre: "Reçus".into(),
            lignes: f
                .recus
                .iter()
                .map(|r| {
                    let annule = r.statut == StatutPaiement::Annule;
                    LignePage {
                        titre: format!("Reçu {}", r.numero),
                        detail: Some(format!("{} · {}", majuscule(&jour(r.date)), r.mode)),
                        valeur: Some(gnf(r.montant_eleve)),
                        etat: annule.then(|| "Annulé".into()),
                        barree: annule,
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        });
    }
    Ok(p)
}

// --- Emploi du temps -----------------------------------------------------------------------------

/// La semaine de la classe : la passée, celle-ci, la prochaine. Le dimanche, la prochaine s'ouvre
/// d'abord : c'est elle qu'on prépare **[AMÉLIORATION]**.
async fn cours(c: &Cadre<'_>, choix: Option<&str>) -> Result<PagePortail, Erreur> {
    let le = c.le();
    let lundi = le - Duration::days(i64::from(le.weekday().number_days_from_monday()));
    let semaines = [
        (lundi - Duration::days(7), "Semaine passée"),
        (lundi, "Cette semaine"),
        (lundi + Duration::days(7), "Semaine prochaine"),
    ];
    let defaut = semaines[if le.weekday() == Weekday::Sunday {
        2
    } else {
        1
    }]
    .0;
    let ouverte = choix
        .and_then(|x| Date::parse(x, &Iso8601::DATE).ok())
        .filter(|d| semaines.iter().any(|(s, _)| s == d))
        .unwrap_or(defaut);
    let s = lecture::emploi_du_temps(c.pool, c.utilisateur, c.i.inscription, ouverte).await?;
    let mut p = PagePortail {
        titre: "Emploi du temps".into(),
        choix: semaines
            .iter()
            .map(|(d, libelle)| ChoixPage {
                code: d.to_string(),
                libelle: (*libelle).to_owned(),
                actif: *d == ouverte,
            })
            .collect(),
        ..Default::default()
    };
    let rien = s
        .jours
        .iter()
        .all(|j| j.seances.is_empty() && fermeture(j.sans_cours.as_deref()).is_none());
    if rien {
        p.vide = Some(
            match &c.i.classe {
                None => "L'élève n'a pas encore de classe.",
                Some(_) => "Aucun cours prévu cette semaine-là.",
            }
            .into(),
        );
        return Ok(p);
    }
    p.groupes = s
        .jours
        .iter()
        // Le jour de repos de chaque semaine ne se dit pas ; un jour férié, si.
        .filter(|j| {
            !j.seances.is_empty()
                || j.sans_cours.is_none()
                || fermeture(j.sans_cours.as_deref()).is_some()
        })
        .map(|j| Groupe {
            titre: if j.date == le {
                format!("Aujourd'hui, {}", jour(j.date))
            } else {
                majuscule(&jour(j.date))
            },
            detail: j
                .seances
                .is_empty()
                .then(|| match fermeture(j.sans_cours.as_deref()) {
                    Some(raison) => format!("Pas de cours : {raison}"),
                    None => "Pas de cours".into(),
                }),
            lignes: j.seances.iter().map(ligne_de_cours).collect(),
            ..Default::default()
        })
        .collect();
    Ok(p)
}

/// La raison d'un jour fermé, sauf le repos de chaque semaine (`pas_de_cours`).
fn fermeture(raison: Option<&str>) -> Option<&str> {
    raison.filter(|r| *r != "Jour de repos")
}

fn ligne_de_cours(s: &SeanceDuJour) -> LignePage {
    // Le motif du changement n'est pas là : la lecture l'a gardé pour l'école.
    let (etat, ton, activite) = en_clair(s);
    let salle = s.salle.as_ref().map(|x| format!("Salle {x}"));
    LignePage {
        heures: Some((heure(s.heure_debut), heure(s.heure_fin))),
        titre: s.matiere.clone(),
        detail: Some(
            [Some(s.enseignant.clone()), salle]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
        ),
        mot: activite,
        etat,
        ton: doux(ton),
        barree: !s.etat.a_lieu(),
        ..Default::default()
    }
}

// --- Examens -------------------------------------------------------------------------------------

/// Les examens blancs publiés (D110) et les relevés nationaux recopiés (D111).
async fn examens(c: &Cadre<'_>) -> Result<PagePortail, Erreur> {
    let e = lecture::examens(c.pool, c.utilisateur, c.i.inscription).await?;
    let mut p = PagePortail {
        titre: "Examens".into(),
        ..Default::default()
    };
    if !e.examens_blancs.is_empty() {
        p.groupes.push(Groupe {
            titre: "Examens blancs".into(),
            lignes: e
                .examens_blancs
                .iter()
                .rev()
                .map(|x| {
                    let place = x.rang.map(|r| {
                        format!("{} sur {}", rang_fr(r, x.ex_aequo, c.i.fille), x.candidats)
                    });
                    LignePage {
                        titre: x.session.clone(),
                        detail: Some(
                            [Some(x.periode.clone()), place, x.mention.clone()]
                                .into_iter()
                                .flatten()
                                .collect::<Vec<_>>()
                                .join(" · "),
                        ),
                        valeur: x.moyenne.map(moyenne_fr),
                        sous_valeur: x.moyenne.map(|_| format!("sur {}", x.base_notation)),
                        etat: x.moyenne.is_none().then(|| "Sans moyenne".into()),
                        ton: x.moyenne.map_or("neutre", |m| ton_note(m, x.base_notation)),
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        });
    }
    let admis = accorde("Admis", c.i.fille);
    for r in &e.examens_nationaux {
        let resultat = LignePage {
            titre: match &r.mention {
                Some(m) => format!("{admis} · {m}"),
                None => admis.clone(),
            },
            detail: r.centre.as_ref().map(|x| format!("Centre : {x}")),
            valeur: r.moyenne.map(moyenne_fr),
            sous_valeur: r.moyenne.and(r.moyenne_sur).map(|x| format!("sur {x}")),
            ton: "bon",
            ..Default::default()
        };
        let notes = r.notes.iter().map(|n| LignePage {
            titre: n.epreuve.clone(),
            detail: n.coefficient.map(|x| format!("Coefficient {x}")),
            valeur: n.note.map(|x| x.to_string()),
            sous_valeur: n.note.and(n.note_sur).map(|x| format!("sur {x}")),
            ..Default::default()
        });
        p.groupes.push(Groupe {
            titre: format!("{} · {}", r.examen_libelle, r.annee),
            detail: Some("Résultat officiel, recopié du relevé.".into()),
            lignes: std::iter::once(resultat).chain(notes).collect(),
            ..Default::default()
        });
    }
    if p.groupes.is_empty() {
        p.vide = Some("Aucun résultat d'examen.".into());
    }
    Ok(p)
}

// --- Discipline ----------------------------------------------------------------------------------

/// D120 : la nature, le motif, les dates, le recours ; jamais l'incident ni les autres élèves.
async fn discipline(c: &Cadre<'_>) -> Result<PagePortail, Erreur> {
    let d = lecture::discipline(c.pool, c.utilisateur, c.i.inscription, c.le()).await?;
    let mut p = PagePortail {
        titre: "Discipline".into(),
        ..Default::default()
    };
    if d.sanctions.is_empty() {
        p.vide = Some("Rien à signaler.".into());
        return Ok(p);
    }
    p.groupes = vec![Groupe {
        titre: compte(d.sanctions.len(), "sanction", "sanctions"),
        lignes: d
            .sanctions
            .iter()
            .map(|s| {
                let recours = s.recours.as_deref().map(|r| match r {
                    "refusee" => "Recours refusé",
                    "prise_en_charge" => "Recours à l'étude",
                    _ => "Recours envoyé",
                });
                let quand = match s.date_debut.zip(s.date_fin) {
                    Some((du, au)) => du_au(du, au),
                    None => format!("Décidée le {}", jour(s.date_decision)),
                };
                let (etat, ton) = match s.etat {
                    EtatSanction::AVenir => (Some("À venir"), "info"),
                    EtatSanction::EnCours => (Some("En cours"), "attention"),
                    EtatSanction::Executee | EtatSanction::Annulee => (None, "neutre"),
                };
                LignePage {
                    titre: s.type_sanction.clone(),
                    detail: Some(match recours {
                        Some(r) => format!("{quand} · {r}"),
                        None => quand,
                    }),
                    mot: Some(s.motif.clone()),
                    etat: etat.map(str::to_owned),
                    ton,
                    ouvre: match (s.demande, recours) {
                        (Some(d), _) if c.demande() => {
                            Some(Porte::courrier("demande", d.0.to_string()))
                        }
                        (None, None) if ecrire::peut_ecrire(c.i) => Some(Porte::ecrire(
                            Some(c.i.inscription),
                            TypeDemande::RecoursSanction.as_str(),
                            s.sanction.to_string(),
                        )),
                        _ => None,
                    },
                    ..Default::default()
                }
            })
            .collect(),
        ..Default::default()
    }];
    // D117 : on ne conteste qu'une fois ; la phrase ne se dit que s'il reste quelque chose à contester.
    let contestable = |l: &LignePage| l.ouvre.as_ref().is_some_and(|o| o.ecran == "ecrire");
    if p.groupes[0].lignes.iter().any(contestable) {
        p.remarque = Some(
            "Pas d'accord avec une sanction\u{a0}? Toucher sa ligne pour écrire à la direction."
                .into(),
        );
    }
    Ok(p)
}
