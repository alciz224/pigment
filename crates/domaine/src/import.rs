//! Lire une liste d'élèves telle que l'école l'a, et dire ce qu'elle vaut, sans rien écrire
//! (Q5, D-009 ; référence P7, `core/import_eleves.py` ; D-108).
//!
//! Colonnes nommées à la façon de l'école, dates à la guinéenne, sexes notés « M », « Fille »
//! ou « Garçon », « 7ème année A » : tout est compris ici, ligne par ligne, et chaque ligne dit
//! ce qui cloche. Une ligne fautive n'arrête pas la lecture : l'école voit **toutes** ses erreurs
//! d'un coup. Les contrôles qui demandent la base (élève déjà connu, dette) sont faits par le
//! cœur, qui ajoute ses problèmes aux lignes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use time::{Date, Month};

use crate::enums::{LienTutelle, Sexe};
use crate::id::{ClasseId, EleveId};
use crate::niveau::{ClasseEcrite, lire_classe, lire_classe_seule, lire_serie, serre};
use crate::texte::cle_de_comparaison;
use crate::valeurs::Telephone;

// --- Les colonnes ----------------------------------------------------------------------

/// Ce qu'une colonne du fichier désigne.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Champ {
    Nom,
    Prenom,
    /// Une seule colonne, le nom d'abord : « Nom et prénoms ».
    NomPrenom,
    /// Une seule colonne, les prénoms d'abord : « Prénoms et nom ».
    PrenomNom,
    Sexe,
    DateNaissance,
    /// « Date et lieu de naissance ».
    DateLieu,
    LieuNaissance,
    Niveau,
    Classe,
    Option,
    Tuteur,
    Pere,
    Mere,
    Telephone,
    Matricule,
    Redoublant,
}

impl Champ {
    /// Comme l'école le dit.
    pub fn libelle(self) -> &'static str {
        match self {
            Champ::Nom => "Nom",
            Champ::Prenom => "Prénom",
            Champ::NomPrenom | Champ::PrenomNom => "Nom et prénom",
            Champ::Sexe => "Sexe",
            Champ::DateNaissance => "Date de naissance",
            Champ::DateLieu => "Date et lieu de naissance",
            Champ::LieuNaissance => "Lieu de naissance",
            Champ::Niveau => "Niveau",
            Champ::Classe => "Classe",
            Champ::Option => "Série",
            Champ::Tuteur => "Tuteur",
            Champ::Pere => "Père",
            Champ::Mere => "Mère",
            Champ::Telephone => "Téléphone",
            Champ::Matricule => "Matricule",
            Champ::Redoublant => "Redoublant",
        }
    }
}

const FEMININ: &[&str] = &["f", "fille", "feminin", "femme", "fem"];
const MASCULIN: &[&str] = &["m", "g", "h", "garcon", "masculin", "homme", "mas", "masc"];
const VRAI: &[&str] = &["oui", "o", "1", "vrai", "x", "true", "redoublant", "r"];

/// La forme de comparaison d'un en-tête ou d'une valeur courte.
fn cle(texte: &str) -> String {
    cle_de_comparaison(
        &texte
            .replace(['(', ')'], "")
            .replace(
                ['\'', '’', '-', '_', '.', '/', ',', '°', 'º', ':', '*'],
                " ",
            )
            .replace('&', " et "),
    )
}

/// Ce que veut dire un en-tête, d'après ses mots : une école écrit « Prénom », une autre
/// « PRENOMS », une troisième « Prénoms et nom de l'élève ». Un mot qu'on ne connaît pas
/// (« Profession du père », « Date d'inscription », « Ancienne classe ») : on ne devine pas.
fn comprendre(entete: &str) -> Option<Champ> {
    const VIDES: &[&str] = &[
        "de", "du", "des", "d", "la", "le", "les", "l", "et", "e", "a", "au", "n", "no", "s",
        "eleve", "eleves", "enfant", "enfants",
    ];
    const FAMILLE: &[&str] = &["pere", "mere", "tuteur", "tutrice", "parent", "responsable"];
    let k = cle(entete);
    if matches!(k.as_str(), "s" | "f m" | "m f" | "f g" | "g f") {
        return Some(Champ::Sexe);
    }
    let mots: Vec<&str> = k
        .split(' ')
        .filter(|m| !VIDES.contains(m))
        // Au singulier.
        .map(|m| m.strip_suffix('s').filter(|_| m.len() > 3).unwrap_or(m))
        .collect();
    if mots.is_empty() {
        // « Élève » ; mais « N° élève » est un rang.
        let rang = k.split(' ').any(|m| matches!(m, "n" | "no"));
        return (k.contains("eleve") && !rang).then_some(Champ::NomPrenom);
    }
    let place = |m: &str| mots.iter().position(|x| *x == m);
    let a = |liste: &[&str]| mots.iter().any(|m| liste.contains(m));
    let que = |listes: &[&[&str]]| mots.iter().all(|m| listes.iter().any(|l| l.contains(m)));

    let telephone = &[
        "telephone",
        "tel",
        "contact",
        "portable",
        "cellulaire",
        "mobile",
        "gsm",
        "numero",
        "whatsapp",
    ];
    let naissance = &["naissance", "naiss", "nai", "ne", "nee", "dn", "ddn", "ln"];
    if que(&[&["nom", "prenom", "famille", "complet"]]) && a(&["nom", "prenom"]) {
        return Some(match (place("nom"), place("prenom")) {
            (Some(n), Some(p)) if n < p => Champ::NomPrenom,
            (Some(_), Some(_)) => Champ::PrenomNom,
            (None, _) => Champ::Prenom,
            _ if a(&["complet"]) => Champ::NomPrenom,
            _ => Champ::Nom,
        });
    }
    if que(&[&["matricule", "mle", "numero"]]) && a(&["matricule", "mle"]) {
        return Some(Champ::Matricule);
    }
    if que(&[telephone, FAMILLE]) && a(telephone) {
        return Some(Champ::Telephone);
    }
    if que(&[FAMILLE, &["nom", "prenom", "complet", "legal"]]) && a(FAMILLE) {
        return Some(match (a(&["pere"]), a(&["mere"])) {
            (true, false) => Champ::Pere,
            (false, true) => Champ::Mere,
            _ => Champ::Tuteur,
        });
    }
    let lieu = a(&["lieu", "ln"]) || k.ends_with(" a");
    let date = a(&["date"]) || k.contains(" le");
    if que(&[naissance, &["date", "lieu"]]) && (a(naissance) || (lieu && date) || k == "lieu") {
        return Some(match (lieu, date) {
            (true, true) => Champ::DateLieu,
            (true, false) => Champ::LieuNaissance,
            _ => Champ::DateNaissance,
        });
    }
    if que(&[&["sexe", "genre", "sex", "m", "f", "g"]]) && a(&["sexe", "genre", "sex"]) {
        return Some(Champ::Sexe);
    }
    if que(&[&["niveau", "classe", "etude", "scolaire"]]) && a(&["niveau"]) {
        return Some(Champ::Niveau);
    }
    if que(&[&["classe", "salle", "actuelle", "frequentee"]]) {
        return Some(Champ::Classe);
    }
    if que(&[&["option", "serie", "filiere", "profil"]]) {
        return Some(Champ::Option);
    }
    que(&[&["redoublant", "redoublante", "redouble", "red"]]).then_some(Champ::Redoublant)
}

/// Les colonnes comprises.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Colonnes {
    /// Position dans la ligne et champ.
    pub positions: Vec<(usize, Champ)>,
    /// En-tête du fichier et champ, pour le rapport.
    pub reconnues: Vec<(String, Champ)>,
    pub ignorees: Vec<String>,
    /// À qui est le numéro, si la colonne le dit (« Téléphone de la mère »).
    pub telephone_de: Option<LienTutelle>,
}

impl Colonnes {
    pub fn a(&self, champ: Champ) -> bool {
        self.positions.iter().any(|(_, c)| *c == champ)
    }

    /// Une colonne au moins dit le nom des élèves.
    fn nomme(&self) -> bool {
        self.a(Champ::NomPrenom) || self.a(Champ::PrenomNom) || self.a(Champ::Nom)
    }

    fn oublier(&mut self, champ: Champ) {
        self.positions.retain(|(_, c)| *c != champ);
        if let Some(i) = self.reconnues.iter().position(|(_, c)| *c == champ) {
            self.ignorees.push(self.reconnues.remove(i).0);
        }
    }
}

/// Fait correspondre les colonnes du fichier à celles qu'on attend ; la première colonne
/// reconnue pour un champ l'emporte, les suivantes sont ignorées. « Nom » sans « Prénom »
/// contient le nom entier **[HYPOTHÈSE]**.
pub fn reconnaitre_colonnes(entetes: &[String]) -> Colonnes {
    let mut c = Colonnes::default();
    for (position, entete) in entetes.iter().enumerate() {
        // « Né(e) le », puis « à » : le lieu.
        let suite = (cle(entete) == "a"
            && matches!(c.positions.last(), Some((p, Champ::DateNaissance)) if p + 1 == position))
        .then_some(Champ::LieuNaissance);
        match suite
            .or_else(|| comprendre(entete))
            .filter(|champ| !c.a(*champ))
        {
            Some(champ) => {
                if champ == Champ::Telephone {
                    let k = cle(entete);
                    c.telephone_de = match (k.contains("pere"), k.contains("mere")) {
                        (true, false) => Some(LienTutelle::Pere),
                        (false, true) => Some(LienTutelle::Mere),
                        _ => None,
                    };
                }
                c.positions.push((position, champ));
                c.reconnues.push((entete.trim().to_owned(), champ));
            }
            None if !cle(entete).is_empty() => c.ignorees.push(entete.trim().to_owned()),
            None => {}
        }
    }
    if c.a(Champ::Nom) && !c.a(Champ::Prenom) {
        if c.a(Champ::NomPrenom) || c.a(Champ::PrenomNom) {
            c.oublier(Champ::Nom);
        } else {
            for (_, champ) in &mut c.positions {
                if *champ == Champ::Nom {
                    *champ = Champ::NomPrenom;
                }
            }
            for (_, champ) in &mut c.reconnues {
                if *champ == Champ::Nom {
                    *champ = Champ::NomPrenom;
                }
            }
        }
    }
    c
}

// --- Le tableau dans la feuille ----------------------------------------------------------

/// Une ligne du fichier : son numéro, tel que la personne le lit dans Excel, et ses cellules.
pub type LigneBrute = (usize, Vec<String>);

/// La liste trouvée dans une feuille : souvent sous un titre (« Groupe scolaire…, Classe : CM2 A »).
#[derive(Debug, Clone, Default)]
pub struct Tableau {
    /// Ce qui est écrit au-dessus.
    pub titres: Vec<String>,
    pub entetes: Vec<String>,
    pub lignes: Vec<LigneBrute>,
}

/// Au-delà, ce n'est plus un titre.
const TITRE_AU_PLUS: usize = 30;

/// Cherche la ligne des en-têtes : la première qui nomme les élèves et une autre colonne (ou
/// leur nom entier).
pub fn reperer_tableau(mut lignes: Vec<LigneBrute>) -> Option<Tableau> {
    let i = lignes.iter().take(TITRE_AU_PLUS).position(|(_, l)| {
        let c = reconnaitre_colonnes(l);
        let entier = l
            .iter()
            .any(|e| matches!(comprendre(e), Some(Champ::NomPrenom | Champ::PrenomNom)));
        c.nomme() && (c.positions.len() > 1 || entier)
    })?;
    let suite = lignes.split_off(i + 1);
    let entetes = lignes.pop().map(|(_, l)| l).unwrap_or_default();
    Some(Tableau {
        titres: lignes
            .into_iter()
            .flat_map(|(_, l)| l)
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect(),
        entetes,
        lignes: suite,
    })
}

// --- Les valeurs --------------------------------------------------------------------------

/// Une valeur que l'on n'a pas comprise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Illisible;

/// Une année à deux chiffres : celle du siècle qui ne la met pas dans le futur.
fn annee_complete(aa: i32, aujourdhui: Date) -> i32 {
    let siecle = aujourdhui.year() / 100 * 100;
    if siecle + aa > aujourdhui.year() {
        siecle - 100 + aa
    } else {
        siecle + aa
    }
}

/// « 3 », « 03 », « mars », « Sept. ».
fn lire_mois(texte: &str) -> Result<Month, Illisible> {
    const MOIS: [&str; 12] = [
        "jan", "fev", "mar", "avr", "mai", "juin", "juil", "aou", "sep", "oct", "nov", "dec",
    ];
    let n = if texte.bytes().all(|o| o.is_ascii_digit()) {
        texte.parse().map_err(|_| Illisible)?
    } else {
        let k = cle(texte);
        1 + MOIS
            .iter()
            .position(|m| k.starts_with(m))
            .ok_or(Illisible)? as u8
    };
    Month::try_from(n).map_err(|_| Illisible)
}

/// Une date telle qu'on l'écrit vraiment : `jj/mm/aaaa`, `jj-mm-aaaa`, `jj.mm.aaaa`,
/// `jj/mm/aa`, `12 mars 2015`, `aaaa-mm-jj` (et la forme ISO que rend une cellule de date
/// d'Excel, heure comprise). Vide : `Ok(None)` ; illisible : `Err`.
pub fn lire_date(texte: &str, aujourdhui: Date) -> Result<Option<Date>, Illisible> {
    let t = texte.trim();
    if t.is_empty() {
        return Ok(None);
    }
    // Une cellule de date d'Excel arrive en « 2015-03-02T00:00:00 » ou « 2015-03-02 00:00:00 ».
    let t = match t.split_once('T') {
        Some((jour, _)) if jour.ends_with(|c: char| c.is_ascii_digit()) => jour,
        _ => t,
    };
    let parties: Vec<&str> = t
        .split(['/', '-', '.', ' '])
        .filter(|p| !p.is_empty() && !p.contains(':'))
        .filter(|p| !matches!(cle(p).as_str(), "le" | "ne" | "nee" | "nee le" | "ne le"))
        .collect();
    let [a, b, c] = parties[..] else {
        return Err(Illisible);
    };
    let nombre = |s: &str| -> Result<i32, Illisible> {
        if s.is_empty() || s.len() > 4 || !s.bytes().all(|o| o.is_ascii_digit()) {
            return Err(Illisible);
        }
        s.parse().map_err(|_| Illisible)
    };
    let (jour, mois, annee) = if a.len() == 4 {
        (c, b, nombre(a)?)
    } else if c.len() == 4 {
        (a, b, nombre(c)?)
    } else if c.len() == 2 {
        (a, b, annee_complete(nombre(c)?, aujourdhui))
    } else {
        return Err(Illisible);
    };
    let jour = nombre(jour.strip_suffix("er").unwrap_or(jour))?;
    Date::from_calendar_date(
        annee,
        lire_mois(mois)?,
        u8::try_from(jour).map_err(|_| Illisible)?,
    )
    .map(Some)
    .map_err(|_| Illisible)
}

/// « 12/05/2015 à Conakry », « 12 mai 2015 Kindia », « Conakry » : la date, et le lieu.
fn lire_date_et_lieu(
    texte: &str,
    aujourdhui: Date,
) -> (Result<Option<Date>, Illisible>, Option<String>) {
    let mots: Vec<&str> = texte.split_whitespace().collect();
    for n in (1..=mots.len()).rev() {
        if let Ok(Some(d)) = lire_date(&mots[..n].join(" "), aujourdhui) {
            let suite = mots[n..]
                .iter()
                .skip_while(|m| matches!(cle(m).as_str(), "a" | ""))
                .copied()
                .collect::<Vec<_>>()
                .join(" ");
            return (Ok(Some(d)), Some(suite).filter(|s| !s.is_empty()));
        }
    }
    if texte.bytes().any(|o| o.is_ascii_digit()) {
        (Err(Illisible), None)
    } else {
        (Ok(None), Some(mots.join(" ")).filter(|s| !s.is_empty()))
    }
}

/// Le sexe tel que l'école le note. Vide : `Ok(None)` ; incompris : `Err`.
pub fn lire_sexe(texte: &str) -> Result<Option<Sexe>, Illisible> {
    let k = cle(texte);
    if k.is_empty() {
        Ok(None)
    } else if FEMININ.contains(&k.as_str()) {
        Ok(Some(Sexe::Feminin))
    } else if MASCULIN.contains(&k.as_str()) {
        Ok(Some(Sexe::Masculin))
    } else {
        Err(Illisible)
    }
}

pub fn lire_oui(texte: &str) -> bool {
    VRAI.contains(&cle(texte).as_str())
}

/// Les numéros d'une case, dans l'ordre : « 622 11 22 33 / 664 00 11 22 » en a deux.
fn lire_telephones(texte: &str) -> Vec<String> {
    texte
        .replace(" ou ", "/")
        .replace(" et ", "/")
        .split(['/', ',', ';', '|', '\n'])
        .filter_map(|t| Telephone::nouveau(t.trim()).ok())
        .map(|t| t.as_str().to_owned())
        .collect()
}

/// « Ibrahima Sow 622 11 22 33 » : le nom, et le numéro écrit après.
fn nom_et_telephone(texte: &str) -> (String, Option<String>) {
    let debut = texte
        .trim_end_matches(|c: char| {
            c.is_ascii_digit() || matches!(c, ' ' | '-' | '.' | '+' | '(' | ')')
        })
        .len();
    let (nom, numero) = texte.split_at(debut);
    match Telephone::nouveau(numero.trim()) {
        Ok(t) if !nom.trim().is_empty() => (nom.trim().to_owned(), Some(t.as_str().to_owned())),
        _ => (texte.to_owned(), None),
    }
}

/// Un nom entier en (nom, prénom). Les mots tout en majuscules, s'il n'y en a pas partout, sont
/// le nom (« Mamadou Aliou BAH ») ; sinon le premier mot, ou le dernier, selon l'ordre dit par
/// la colonne. Un seul mot : le nom, sans prénom.
pub fn couper(complet: &str, nom_d_abord: bool) -> (String, String) {
    let mots: Vec<&str> = complet.split_whitespace().collect();
    let crie =
        |m: &str| m.chars().filter(|c| c.is_alphabetic()).count() > 1 && *m == m.to_uppercase();
    let devant = mots.iter().take_while(|m| crie(m)).count();
    let derriere = mots.iter().rev().take_while(|m| crie(m)).count();
    let coupe = match (devant, derriere) {
        (n, _) if n == mots.len() => None,
        (n, 0) if n > 0 => Some((n, true)),
        (0, n) if n > 0 => Some((mots.len() - n, false)),
        _ => None,
    };
    let (ou, nom_d_abord) = coupe.unwrap_or(if nom_d_abord {
        (1.min(mots.len()), true)
    } else {
        (mots.len().saturating_sub(1), false)
    });
    let (a, b) = mots.split_at(ou);
    let (nom, prenom) = if nom_d_abord { (a, b) } else { (b, a) };
    (nom.join(" "), prenom.join(" "))
}

/// Un nom de tuteur en une colonne : le dernier mot est le nom, le reste le prénom (comme la
/// référence) ; un seul mot sert aux deux. « M. » et « Mme » ne sont pas des prénoms.
pub fn couper_nom(complet: &str) -> (String, String) {
    let mots: Vec<&str> = complet
        .split_whitespace()
        .filter(|m| !matches!(cle(m).as_str(), "m" | "mr" | "mme" | "mlle"))
        .collect();
    let (nom, prenom) = couper(&mots.join(" "), false);
    let prenom = if prenom.is_empty() {
        nom.clone()
    } else {
        prenom
    };
    (nom, prenom)
}

// --- Les lignes ---------------------------------------------------------------------------

/// Un problème d'une ligne : code stable et message pour l'école.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Probleme {
    pub code: &'static str,
    pub message: String,
}

fn probleme(code: &'static str, message: impl Into<String>) -> Probleme {
    Probleme {
        code,
        message: message.into(),
    }
}

/// Une ligne du fichier, telle qu'on l'a comprise.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct LigneLue {
    /// Numéro de la ligne dans le fichier, tel qu'Excel le montre.
    pub numero: usize,
    pub nom: String,
    pub prenom: String,
    pub sexe: Option<Sexe>,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    /// Ce que le fichier dit de sa classe, tel quel : « 7ème · A ».
    pub repere: String,
    /// Code du niveau du référentiel, une fois reconnu.
    pub niveau: Option<String>,
    /// La classe de l'année, une fois reconnue ; vide si inconnue.
    pub classe: Option<String>,
    pub classe_id: Option<ClasseId>,
    /// Code de la série, une fois reconnue.
    pub serie: Option<String>,
    /// État civil (D20).
    pub pere: Option<String>,
    pub mere: Option<String>,
    /// Qui répond de l'élève, et son lien : la colonne du tuteur, sinon le père, sinon la mère.
    pub tuteur: Option<String>,
    pub lien: Option<LienTutelle>,
    pub telephone: Option<String>,
    /// Le matricule écrit dans le fichier.
    pub matricule: Option<String>,
    pub redoublant: bool,
    /// L'élève de l'école que c'est (ajouté par le cœur).
    pub connu: Option<EleveId>,
    /// Laissée de côté par la personne.
    pub laissee: bool,
    pub erreurs: Vec<Probleme>,
    pub avertissements: Vec<Probleme>,
}

impl LigneLue {
    pub fn importable(&self) -> bool {
        self.erreurs.is_empty() && !self.laissee
    }

    pub fn erreur(&mut self, code: &'static str, message: impl Into<String>) {
        self.erreurs.push(probleme(code, message));
    }

    pub fn avertir(&mut self, code: &'static str, message: impl Into<String>) {
        self.avertissements.push(probleme(code, message));
    }

    pub fn dit(&self, code: &str) -> bool {
        self.erreurs
            .iter()
            .chain(&self.avertissements)
            .any(|p| p.code == code)
    }
}

/// Un niveau du référentiel, vu de l'école.
#[derive(Debug, Clone, Default)]
pub struct NiveauConnu {
    pub code: String,
    pub libelle: String,
    /// Son cycle est proposé par l'école.
    pub propose: bool,
    /// Codes et libellés des séries du niveau (vide : pas de série).
    pub series: BTreeMap<String, String>,
}

/// Une classe de l'année.
#[derive(Debug, Clone)]
pub struct ClasseConnue {
    pub id: ClasseId,
    pub nom: String,
    pub niveau: String,
    pub serie: Option<String>,
}

/// Ce que l'école connaît, pour reconnaître les valeurs du fichier.
#[derive(Debug, Clone, Default)]
pub struct Connus {
    pub niveaux: Vec<NiveauConnu>,
    pub classes: Vec<ClasseConnue>,
}

/// Où va une ligne : dans une classe, ou au niveau seulement. S'écrit « classe:<id> »,
/// « niveau:11E:SM ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Place {
    Classe(ClasseId),
    Niveau {
        niveau: String,
        serie: Option<String>,
    },
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Classe(c) => write!(f, "classe:{}", c.0),
            Place::Niveau { niveau, serie } => {
                write!(
                    f,
                    "niveau:{niveau}:{}",
                    serie.as_deref().unwrap_or_default()
                )
            }
        }
    }
}

impl From<Place> for String {
    fn from(p: Place) -> Self {
        p.to_string()
    }
}

impl FromStr for Place {
    type Err = String;
    fn from_str(t: &str) -> Result<Self, String> {
        let faux = || format!("« {t} » n'est ni une classe ni un niveau");
        let mut parties = t.split(':');
        let p = match (parties.next(), parties.next(), parties.next()) {
            (Some("classe"), Some(id), None) => {
                Place::Classe(ClasseId(id.parse().map_err(|_| faux())?))
            }
            (Some("niveau"), Some(n), Some(s)) if !n.is_empty() => Place::Niveau {
                niveau: n.to_owned(),
                serie: Some(s.to_owned()).filter(|s| !s.is_empty()),
            },
            _ => return Err(faux()),
        };
        match parties.next() {
            None => Ok(p),
            Some(_) => Err(faux()),
        }
    }
}

impl TryFrom<String> for Place {
    type Error = String;
    fn try_from(t: String) -> Result<Self, String> {
        t.parse()
    }
}

/// « Dans le fichier, « 7ème · A » ; dans l'école, la 7E A. »
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Precision {
    /// Le repère du fichier ; vide : les lignes qui n'en ont pas.
    pub repere: String,
    pub place: Place,
}

/// Une case du fichier corrigée à l'écran.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Correction {
    pub ligne: usize,
    pub champ: Champ,
    pub valeur: String,
}

/// Ce que la personne a dit de ce fichier ; le reste se devine.
#[derive(Debug, Clone, Default)]
pub struct Reglages {
    /// Pour les lignes sans niveau (un fichier par classe).
    pub niveau_par_defaut: Option<String>,
    /// Le nom de la feuille, celui du fichier : ils disent souvent la classe.
    pub indices: Vec<String>,
    pub precisions: Vec<Precision>,
    pub corrections: Vec<Correction>,
    pub laissees: Vec<usize>,
}

/// Un problème de classe se règle une fois pour toutes les lignes qui disent la même.
pub fn de_la_classe(code: &str) -> bool {
    ["NIVEAU_", "CLASSE_", "SERIE_", "OPTION_"]
        .iter()
        .any(|d| code.starts_with(d))
}

/// Une façon de dire la classe dans le fichier, et ce qu'on en a compris.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Repere {
    pub texte: String,
    pub lignes: usize,
    pub place: Option<Place>,
    /// Ce qui cloche, une fois pour toutes les lignes qui la disent.
    pub probleme: Option<Probleme>,
}

/// Ce que l'école lit avant de décider d'importer.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Rapport {
    pub colonnes: Colonnes,
    pub lignes: Vec<LigneLue>,
    pub reperes: Vec<Repere>,
}

impl Rapport {
    pub fn importables(&self) -> usize {
        self.lignes.iter().filter(|l| l.importable()).count()
    }

    pub fn en_erreur(&self) -> usize {
        self.lignes.len() - self.importables()
    }
}

fn texte(valeur: Option<&String>) -> Option<String> {
    valeur
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty())
}

/// Où va la ligne : le niveau, la série, la classe, et ce qui empêche de le savoir.
#[derive(Default)]
struct Trouve<'a> {
    niveau: Option<&'a NiveauConnu>,
    serie: Option<String>,
    classe: Option<&'a ClasseConnue>,
}

impl Connus {
    fn niveau(&self, code: &str) -> Option<&NiveauConnu> {
        self.niveaux.iter().find(|n| n.code == code)
    }

    /// Le niveau écrit : son code, son libellé, ou une façon de le dire.
    fn niveau_ecrit(&self, texte: &str) -> Option<(&NiveauConnu, Option<ClasseEcrite>)> {
        let k = cle(texte);
        if let Some(n) = self
            .niveaux
            .iter()
            .find(|n| cle(&n.code) == k || (!n.libelle.is_empty() && cle(&n.libelle) == k))
        {
            return Some((n, None));
        }
        let e = lire_classe(texte)?;
        Some((self.niveau(e.niveau)?, Some(e)))
    }

    /// La classe écrite : son nom, son nom sans espaces, ou la même classe dite autrement
    /// (« 7ème année A » pour « 7E A »). Deux classes possibles : aucune.
    fn classe_ecrite(&self, texte: &str) -> Option<&ClasseConnue> {
        let (k, court) = (cle(texte), serre(texte));
        if court.is_empty() {
            return None;
        }
        let meme = |e: &ClasseEcrite, c: &ClasseConnue| {
            e.niveau == c.niveau
                // « 11ème A » peut être la 11E SM A ; « 11ème » n'est qu'un niveau.
                && (e.serie == c.serie.as_deref() || (e.serie.is_none() && !e.suite.is_empty()))
                && lire_classe(&c.nom).is_some_and(|n| n.niveau == c.niveau && n.suite == e.suite)
        };
        self.classes
            .iter()
            .find(|c| cle(&c.nom) == k)
            .or_else(|| self.classes.iter().find(|c| serre(&c.nom) == court))
            .or_else(|| {
                let e = lire_classe(texte)?;
                let mut v = self.classes.iter().filter(|c| meme(&e, c));
                v.next().filter(|_| v.next().is_none())
            })
    }
}

/// Le texte d'un titre qui dit la classe : « Classe : CM2 A », « Liste de la 7ème année ».
fn classe_du_titre(titre: &str) -> Option<String> {
    let k = cle(titre);
    let apres = k
        .rsplit_once("classe de ")
        .or_else(|| k.rsplit_once("classe "))
        .or_else(|| k.rsplit_once("niveau "))
        .map_or(k.as_str(), |(_, suite)| suite);
    lire_classe_seule(apres).map(|_| apres.to_owned())
}

/// Cherche où va une ligne d'après ce que le fichier en dit.
fn placer<'a>(
    l: &mut LigneLue,
    connus: &'a Connus,
    reglages: &Reglages,
    indice: Option<&str>,
    (niveau, classe, option): (Option<String>, Option<String>, Option<String>),
) -> Trouve<'a> {
    let k = cle(&l.repere);
    if let Some(p) = reglages.precisions.iter().find(|p| cle(&p.repere) == k) {
        // La personne l'a dit : on ne devine plus.
        return match &p.place {
            Place::Classe(id) => match connus.classes.iter().find(|c| c.id == *id) {
                Some(c) => Trouve {
                    niveau: connus.niveau(&c.niveau),
                    serie: c.serie.clone(),
                    classe: Some(c),
                },
                None => Trouve::default(),
            },
            Place::Niveau { niveau, serie } => Trouve {
                niveau: connus.niveau(niveau),
                serie: serie.clone(),
                classe: None,
            },
        };
    }
    let defaut = reglages.niveau_par_defaut.as_deref();
    let (niveau, classe) = match (niveau, classe) {
        (None, None) => match defaut {
            Some(d) => (Some(d.to_owned()), None),
            None => (None, indice.map(str::to_owned)),
        },
        (n, c) => (n, c),
    };
    let mut t = Trouve::default();
    let mut ecrite = None;
    if let Some(n) = &niveau {
        match connus.niveau_ecrit(n) {
            Some((connu, e)) => {
                t.niveau = Some(connu);
                ecrite = e;
            }
            None => ecrite = None,
        }
    }
    // La classe seule (« CM2 A »), sinon avec son niveau (« 7ème » et « A »).
    let joints = |a: &Option<String>| match (a, &classe) {
        (Some(a), Some(c)) => Some(format!("{a} {c}")),
        _ => None,
    };
    let avec_serie = match (&niveau, &option, &classe) {
        (Some(n), Some(o), Some(c)) => Some(format!("{n} {o} {c}")),
        _ => None,
    };
    let trouvee = classe
        .as_deref()
        .and_then(|c| connus.classe_ecrite(c))
        .or_else(|| avec_serie.as_deref().and_then(|c| connus.classe_ecrite(c)))
        .or_else(|| {
            joints(&niveau)
                .as_deref()
                .and_then(|c| connus.classe_ecrite(c))
        })
        // « 7ème A » dans la colonne du niveau.
        .or_else(|| {
            ecrite
                .as_ref()
                .filter(|e| classe.is_none() && !e.suite.is_empty())
                .and_then(|_| connus.classe_ecrite(niveau.as_deref()?))
        });
    let e_classe = classe.as_deref().and_then(lire_classe);
    match (trouvee, t.niveau) {
        (Some(c), Some(n)) if c.niveau != n.code => l.avertir(
            "CLASSE_AUTRE_NIVEAU",
            format!(
                "la classe {} n'est pas au niveau {} : inscrit sans classe",
                c.nom, n.libelle
            ),
        ),
        (Some(c), _) => {
            t.niveau = connus.niveau(&c.niveau);
            t.classe = Some(c);
        }
        (None, None) => {
            if let Some(e) = &e_classe {
                t.niveau = connus.niveau(e.niveau);
            }
            match (&classe, t.niveau) {
                (_, None) if niveau.is_some() => l.erreur(
                    "NIVEAU_INCONNU",
                    format!(
                        "niveau inconnu : « {} »",
                        niveau.clone().unwrap_or_default()
                    ),
                ),
                (None, _) => l.erreur("NIVEAU_MANQUANT", "niveau manquant"),
                (Some(c), None) => l.erreur("NIVEAU_INCONNU", format!("classe inconnue : « {c} »")),
                // Une lettre de classe que l'école n'a pas ; « CM2 » seul n'est pas une classe.
                (Some(c), Some(_)) if e_classe.as_ref().is_some_and(|e| !e.suite.is_empty()) => l
                    .avertir(
                        "CLASSE_INCONNUE",
                        format!("la classe « {c} » n'existe pas cette année : inscrit sans classe"),
                    ),
                _ => {}
            }
        }
        (None, _) => {
            let dite = classe.filter(|c| {
                // « 7ème » répété dans la colonne de la classe n'en nomme pas une.
                lire_classe(c).is_none_or(|e| !e.suite.is_empty())
            });
            let dite = dite.or_else(|| {
                ecrite
                    .as_ref()
                    .filter(|e| !e.suite.is_empty())
                    .and(niveau.clone())
            });
            if let Some(c) = dite {
                l.avertir(
                    "CLASSE_INCONNUE",
                    format!("la classe « {c} » n'existe pas cette année : inscrit sans classe"),
                );
            }
        }
    }
    // La série : sa colonne, sinon celle dite avec le niveau, sinon celle de la classe.
    let Some(n) = t.niveau else { return t };
    if let Some(o) = &option {
        if n.series.is_empty() {
            l.avertir(
                "OPTION_IGNOREE",
                format!(
                    "le niveau {} n'a pas d'option : « {o} » est ignorée",
                    n.libelle
                ),
            );
        } else {
            let lue = lire_serie(o);
            t.serie = n
                .series
                .iter()
                .find(|(code, libelle)| {
                    cle(code) == cle(o) || cle(libelle) == cle(o) || lue == Some(code.as_str())
                })
                .map(|(code, _)| code.clone());
            if t.serie.is_none() {
                l.erreur(
                    "SERIE_INCONNUE",
                    format!("option « {o} » inconnue pour le niveau {}", n.libelle),
                );
            }
        }
    } else {
        t.serie = ecrite
            .and_then(|e| e.serie)
            .or(e_classe.and_then(|e| e.serie))
            .filter(|s| n.series.contains_key(*s))
            .map(str::to_owned)
            .or_else(|| t.classe.and_then(|c| c.serie.clone()));
    }
    if t.classe.is_some_and(|c| c.serie != t.serie) && t.serie.is_some() {
        let nom = t.classe.map(|c| c.nom.clone()).unwrap_or_default();
        l.avertir(
            "CLASSE_AUTRE_SERIE",
            format!("la classe {nom} est d'une autre série : inscrit sans classe"),
        );
        t.classe = None;
    }
    t
}

/// Lit toutes les lignes et rend le rapport, sans rien écrire.
pub fn analyser(
    tableau: &Tableau,
    connus: &Connus,
    reglages: &Reglages,
    aujourdhui: Date,
) -> Rapport {
    let mut colonnes = reconnaitre_colonnes(&tableau.entetes);
    // « Numéro » : un téléphone, ou le rang dans la liste ? Les valeurs le disent.
    if let Some((position, _)) = colonnes
        .positions
        .iter()
        .find(|(p, c)| *c == Champ::Telephone && cle(&tableau.entetes[*p]) == "numero")
        && !tableau.lignes.iter().any(|(_, l)| {
            l.get(*position)
                .is_some_and(|v| v.bytes().filter(u8::is_ascii_digit).count() >= 8)
        })
    {
        colonnes.oublier(Champ::Telephone);
    }
    let indice = reglages
        .indices
        .iter()
        .find(|i| lire_classe_seule(i).is_some() || connus.classe_ecrite(i).is_some())
        .cloned()
        .or_else(|| tableau.titres.iter().find_map(|t| classe_du_titre(t)));
    let entete = colonnes.positions.clone();
    let laissees: BTreeSet<usize> = reglages.laissees.iter().copied().collect();
    let mut rapport = Rapport {
        colonnes,
        lignes: Vec::with_capacity(tableau.lignes.len()),
        reperes: Vec::new(),
    };
    let mut reperes: BTreeMap<String, usize> = BTreeMap::new();

    for (numero, brute) in &tableau.lignes {
        let mut v: BTreeMap<Champ, String> = entete
            .iter()
            .filter_map(|(p, c)| texte(brute.get(*p)).map(|t| (*c, t)))
            .collect();
        // La ligne des en-têtes répétée à chaque page imprimée.
        if entete.iter().all(|(p, c)| {
            brute.get(*p).is_none_or(|t| t.trim().is_empty())
                || brute.get(*p).is_some_and(|t| {
                    comprendre(t) == Some(*c)
                        || (*c == Champ::NomPrenom && comprendre(t) == Some(Champ::Nom))
                })
        }) && !v.is_empty()
        {
            continue;
        }
        let total = [
            Champ::Nom,
            Champ::Prenom,
            Champ::NomPrenom,
            Champ::PrenomNom,
        ]
        .iter()
        .filter_map(|c| v.get(c))
        .any(|t| {
            matches!(
                cle(t).split(' ').next(),
                Some("total" | "totaux" | "effectif")
            )
        });
        for (champ, nom_d_abord) in [(Champ::NomPrenom, true), (Champ::PrenomNom, false)] {
            if let Some(entier) = v.remove(&champ) {
                let (nom, prenom) = couper(&entier, nom_d_abord);
                v.entry(Champ::Nom).or_insert(nom);
                if !prenom.is_empty() {
                    v.entry(Champ::Prenom).or_insert(prenom);
                }
            }
        }
        // « Total : 45 », « Le directeur » sous le tableau : pas des élèves.
        let nomme = v.contains_key(&Champ::Nom) || v.contains_key(&Champ::Prenom);
        let vecu = [Champ::Sexe, Champ::DateNaissance, Champ::DateLieu]
            .iter()
            .any(|c| v.contains_key(c));
        if !vecu && (!nomme || total) {
            continue;
        }
        for c in reglages.corrections.iter().filter(|c| c.ligne == *numero) {
            match texte(Some(&c.valeur)) {
                Some(t) => v.insert(c.champ, t),
                None => v.remove(&c.champ),
            };
            if c.champ == Champ::DateNaissance {
                v.remove(&Champ::DateLieu);
            }
        }
        let l = lire_ligne(
            *numero,
            v,
            rapport.colonnes.telephone_de,
            connus,
            reglages,
            indice.as_deref(),
            laissees.contains(numero),
            aujourdhui,
        );
        let k = cle(&l.repere);
        match reperes.get(&k) {
            Some(i) => rapport.reperes[*i].lignes += 1,
            None => {
                reperes.insert(k, rapport.reperes.len());
                rapport.reperes.push(Repere {
                    texte: l.repere.clone(),
                    lignes: 1,
                    probleme: l
                        .erreurs
                        .iter()
                        .chain(&l.avertissements)
                        .find(|p| de_la_classe(p.code))
                        .cloned(),
                    place: match (&l.classe_id, &l.niveau) {
                        (Some(c), _) => Some(Place::Classe(*c)),
                        (None, Some(n))
                            if !l.dit("SERIE_MANQUANTE") && !l.dit("SERIE_INCONNUE") =>
                        {
                            Some(Place::Niveau {
                                niveau: n.clone(),
                                serie: l.serie.clone(),
                            })
                        }
                        _ => None,
                    },
                });
            }
        }
        rapport.lignes.push(l);
    }
    rapport
}

#[allow(clippy::too_many_arguments)]
fn lire_ligne(
    numero: usize,
    mut v: BTreeMap<Champ, String>,
    telephone_de: Option<LienTutelle>,
    connus: &Connus,
    reglages: &Reglages,
    indice: Option<&str>,
    laissee: bool,
    aujourdhui: Date,
) -> LigneLue {
    let mut l = LigneLue {
        numero,
        laissee,
        nom: v.remove(&Champ::Nom).unwrap_or_default(),
        prenom: v.remove(&Champ::Prenom).unwrap_or_default(),
        lieu_naissance: v.remove(&Champ::LieuNaissance),
        matricule: v.remove(&Champ::Matricule),
        redoublant: v.remove(&Champ::Redoublant).is_some_and(|t| lire_oui(&t)),
        ..LigneLue::default()
    };
    if l.nom.is_empty() {
        l.erreur("NOM_MANQUANT", "nom manquant");
    }
    if l.prenom.is_empty() {
        l.erreur("PRENOM_MANQUANT", "prénom manquant");
    }
    let sexe = v.remove(&Champ::Sexe).unwrap_or_default();
    match lire_sexe(&sexe) {
        Ok(Some(s)) => l.sexe = Some(s),
        Ok(None) => l.erreur("SEXE_MANQUANT", "sexe manquant"),
        Err(Illisible) => l.erreur("SEXE_ILLISIBLE", format!("sexe non compris : « {sexe} »")),
    }

    // La naissance.
    let mut ecrite = v.remove(&Champ::DateNaissance);
    let mut date = lire_date(ecrite.as_deref().unwrap_or_default(), aujourdhui);
    if ecrite.is_none()
        && let Some(t) = v.remove(&Champ::DateLieu)
    {
        let (d, lieu) = lire_date_et_lieu(&t, aujourdhui);
        date = d;
        if l.lieu_naissance.is_none() {
            l.lieu_naissance = lieu;
        }
        ecrite = Some(t);
    }
    match date {
        Ok(Some(d)) => l.date_naissance = Some(d),
        Ok(None) => l.avertir("SANS_DATE_DE_NAISSANCE", "sans date de naissance"),
        Err(Illisible) => l.avertir(
            "DATE_ILLISIBLE",
            format!(
                "date de naissance illisible : « {} »",
                ecrite.unwrap_or_default()
            ),
        ),
    }

    // La classe.
    let dit = (
        v.remove(&Champ::Niveau),
        v.remove(&Champ::Classe),
        v.remove(&Champ::Option),
    );
    l.repere = [&dit.0, &dit.1, &dit.2]
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    let t = placer(&mut l, connus, reglages, indice, dit);
    if let Some(n) = t.niveau {
        if !n.propose {
            l.erreur(
                "NIVEAU_NON_PROPOSE",
                format!("l'école n'a pas le niveau « {} »", n.libelle),
            );
        } else {
            if t.serie.is_none() && !n.series.is_empty() && !l.dit("SERIE_INCONNUE") {
                l.erreur(
                    "SERIE_MANQUANTE",
                    format!("le niveau {} a des options : en donner une", n.code),
                );
            }
            l.niveau = Some(n.code.clone());
            l.serie = t.serie.filter(|_| !n.series.is_empty());
            l.classe = t.classe.map(|c| c.nom.clone());
            l.classe_id = t.classe.map(|c| c.id);
        }
    } else if l.erreurs.iter().all(|e| !e.code.starts_with("NIVEAU")) {
        l.erreur("NIVEAU_INCONNU", "classe ou niveau à préciser");
    }

    // La famille.
    l.pere = v.remove(&Champ::Pere);
    l.mere = v.remove(&Champ::Mere);
    let numeros = v.remove(&Champ::Telephone);
    let mut a_cote = None;
    let mut sans_numero = |t: Option<String>| {
        t.map(|t| {
            let (nom, numero) = nom_et_telephone(&t);
            a_cote = a_cote.take().or(numero.clone());
            (nom, numero)
        })
    };
    let pere = sans_numero(l.pere.take());
    let mere = sans_numero(l.mere.take());
    let tuteur = sans_numero(v.remove(&Champ::Tuteur));
    l.pere = pere.as_ref().map(|p| p.0.clone());
    l.mere = mere.as_ref().map(|p| p.0.clone());
    let meme = |a: &str, b: &Option<String>| b.as_deref().is_some_and(|b| cle(a) == cle(b));
    let parents = if telephone_de == Some(LienTutelle::Mere) {
        [(mere, LienTutelle::Mere), (pere, LienTutelle::Pere)]
    } else {
        [(pere, LienTutelle::Pere), (mere, LienTutelle::Mere)]
    };
    let repond = match tuteur {
        Some(t) => {
            let lien = if meme(&t.0, &l.pere) {
                LienTutelle::Pere
            } else if meme(&t.0, &l.mere) {
                LienTutelle::Mere
            } else {
                LienTutelle::Tuteur
            };
            Some((t, lien))
        }
        None => parents
            .into_iter()
            .find_map(|(p, lien)| p.map(|p| (p, lien))),
    };
    if let Some(((nom, numero), lien)) = repond {
        l.tuteur = Some(nom);
        l.lien = Some(lien);
        l.telephone = numero;
    }
    if let Some(t) = numeros {
        let lus = lire_telephones(&t);
        match lus.as_slice() {
            [] => l.avertir(
                "TELEPHONE_ILLISIBLE",
                format!("téléphone illisible : « {t} » (le tuteur est créé sans)"),
            ),
            [premier, autres @ ..] => {
                l.telephone = Some(premier.clone());
                if let Some(second) = autres.iter().find(|a| *a != premier) {
                    l.avertir(
                        "SECOND_TELEPHONE",
                        format!(
                            "second numéro non repris : {}",
                            Telephone::nouveau(second)
                                .map_or_else(|_| second.clone(), |t| t.affiche())
                        ),
                    );
                }
            }
        }
    }
    // Un numéro sans nom : on le garde, au nom de l'élève, pour pouvoir joindre la famille
    // **[HYPOTHÈSE]**. « Parent SOW » : les frères et sœurs du même numéro ont la même fiche.
    if l.tuteur.is_none() && l.telephone.is_some() && !l.nom.is_empty() {
        l.tuteur = Some(format!("Parent {}", l.nom));
        l.lien = Some(telephone_de.unwrap_or(LienTutelle::Tuteur));
        l.avertir(
            "TUTEUR_A_NOMMER",
            format!(
                "numéro sans nom : gardé sous « Parent {} », à compléter",
                l.nom
            ),
        );
    }
    if l.tuteur.is_some() && l.telephone.is_none() && !l.dit("TELEPHONE_ILLISIBLE") {
        l.avertir("TUTEUR_SANS_TELEPHONE", "tuteur sans téléphone");
    }
    l
}

/// Un nom complet, dans n'importe quel ordre : « BAH Mamadou Aliou », « Mamadou Aliou Bah ».
/// Selon la colonne, le nom et le prénom ne se coupent pas toujours au même endroit.
pub fn cle_du_nom(nom: &str, prenom: &str) -> String {
    let entier = cle(&format!("{nom} {prenom}"));
    let mut mots: Vec<&str> = entier.split(' ').filter(|m| !m.is_empty()).collect();
    mots.sort_unstable();
    mots.join(" ")
}

/// Le même enfant deux fois dans le fichier : même nom et même date (ou le même élève de
/// l'école), il n'est inscrit qu'une fois ; une date manque, on le signale. À faire en dernier :
/// une ligne laissée ou en erreur ne retient pas l'autre.
pub fn signaler_les_doublons(lignes: &mut [LigneLue]) {
    let mut vus: BTreeMap<String, Vec<(usize, Option<Date>)>> = BTreeMap::new();
    let mut connus: BTreeMap<EleveId, usize> = BTreeMap::new();
    for l in lignes.iter_mut().filter(|l| l.importable()) {
        let deja = vus.entry(cle_du_nom(&l.nom, &l.prenom)).or_default();
        let meme = l.connu.and_then(|e| connus.get(&e).copied()).or_else(|| {
            deja.iter()
                .find(|(_, d)| d.is_some() && *d == l.date_naissance)
                .map(|x| x.0)
        });
        if let Some(n) = meme {
            l.erreur(
                "DOUBLON_DANS_LE_FICHIER",
                format!("même élève que la ligne {n} : inscrit une seule fois"),
            );
            continue;
        }
        if let Some((n, _)) = deja
            .iter()
            .find(|(_, d)| d.is_none() || l.date_naissance.is_none())
        {
            l.avertir(
                "DOUBLON_POSSIBLE_DANS_LE_FICHIER",
                format!("même nom que la ligne {n} : vérifier qu'il ne s'agit pas du même enfant"),
            );
        }
        deja.push((l.numero, l.date_naissance));
        if let Some(e) = l.connu {
            connus.insert(e, l.numero);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    const AUJOURDHUI: Date = date!(2026 - 12 - 21);

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    fn classe(n: u128, nom: &str, niveau: &str, serie: Option<&str>) -> ClasseConnue {
        ClasseConnue {
            id: ClasseId(uuid::Uuid::from_u128(n)),
            nom: nom.into(),
            niveau: niveau.into(),
            serie: serie.map(str::to_owned),
        }
    }

    /// Une liste comme dans le fichier : la première ligne porte les en-têtes.
    fn tableau(lignes: &[&[&str]]) -> Tableau {
        reperer_tableau(
            lignes
                .iter()
                .enumerate()
                .map(|(i, l)| (i + 1, s(l)))
                .collect(),
        )
        .expect("une liste d'élèves")
    }

    fn connus() -> Connus {
        Connus {
            niveaux: vec![
                NiveauConnu {
                    code: "CM2".into(),
                    propose: true,
                    ..NiveauConnu::default()
                },
                NiveauConnu {
                    code: "11E".into(),
                    propose: true,
                    series: BTreeMap::from([
                        ("SM".to_owned(), "Sciences mathématiques".to_owned()),
                        ("SE".to_owned(), "Sciences expérimentales".to_owned()),
                    ]),
                    ..NiveauConnu::default()
                },
                NiveauConnu {
                    code: "7A".into(),
                    propose: false,
                    ..NiveauConnu::default()
                },
            ],
            classes: vec![classe(1, "CM2 A", "CM2", None)],
        }
    }

    fn codes(p: &[Probleme]) -> Vec<&'static str> {
        p.iter().map(|x| x.code).collect()
    }

    #[test]
    fn les_colonnes_sont_reconnues_quelle_que_soit_leur_orthographe() {
        let c = reconnaitre_colonnes(&s(&[
            "NOMS",
            "Prénom de l'élève",
            "Né(e) le",
            "Sexe",
            "Classe",
            "Nom du tuteur",
            "Tél",
            "Remarques",
            "Nom",
        ]));
        let champs: Vec<Champ> = c.positions.iter().map(|(_, ch)| *ch).collect();
        assert_eq!(
            champs,
            [
                Champ::Nom,
                Champ::Prenom,
                Champ::DateNaissance,
                Champ::Sexe,
                Champ::Classe,
                Champ::Tuteur,
                Champ::Telephone
            ]
        );
        // La seconde colonne « Nom » est ignorée : la première l'emporte.
        assert_eq!(c.ignorees, ["Remarques", "Nom"]);
        let c = reconnaitre_colonnes(&s(&["Nom", "Prénoms", "Née le", "Date-Naissance"]));
        assert!(c.a(Champ::DateNaissance));
        assert_eq!(c.ignorees, ["Date-Naissance"]);
    }

    #[test]
    fn les_dates_s_ecrivent_de_plusieurs_facons() {
        let d = date!(2015 - 03 - 02);
        for t in [
            "02/03/2015",
            "2/3/2015",
            "02-03-2015",
            "02.03.2015",
            "2015-03-02",
            "02/03/15",
            "2015-03-02T00:00:00",
            "2015-03-02 00:00:00",
            "02 / 03 / 2015",
            "2 mars 2015",
            "02-Mars-15",
            "né le 02/03/2015",
        ] {
            assert_eq!(lire_date(t, AUJOURDHUI), Ok(Some(d)), "{t}");
        }
        assert_eq!(
            lire_date("02/03/98", AUJOURDHUI),
            Ok(Some(date!(1998 - 03 - 02)))
        );
        assert_eq!(lire_date("  ", AUJOURDHUI), Ok(None));
        assert_eq!(
            lire_date("1er août 2015", AUJOURDHUI),
            Ok(Some(date!(2015 - 08 - 01)))
        );
        for t in ["31/02/2015", "mars 2015", "2015", "02/13/2015", "1/2/3/4"] {
            assert_eq!(lire_date(t, AUJOURDHUI), Err(Illisible), "{t}");
        }
    }

    #[test]
    fn le_sexe_se_note_comme_l_ecole_a_l_habitude() {
        for t in ["F", "fille", "Féminin", "FEMME"] {
            assert_eq!(lire_sexe(t), Ok(Some(Sexe::Feminin)), "{t}");
        }
        for t in ["M", "g", "Garçon", "masculin"] {
            assert_eq!(lire_sexe(t), Ok(Some(Sexe::Masculin)), "{t}");
        }
        assert_eq!(lire_sexe(""), Ok(None));
        assert_eq!(lire_sexe("?"), Err(Illisible));
        assert!(lire_oui("Oui") && lire_oui("x") && !lire_oui("non") && !lire_oui(""));
    }

    fn lire(lignes: &[&[&str]], connus: &Connus, reglages: &Reglages) -> Rapport {
        let mut r = analyser(&tableau(lignes), connus, reglages, AUJOURDHUI);
        signaler_les_doublons(&mut r.lignes);
        r
    }

    #[test]
    fn une_ligne_fautive_n_arrete_pas_la_lecture() {
        let r = lire(
            &[
                &[
                    "Nom",
                    "Prénom",
                    "Sexe",
                    "Date de naissance",
                    "Niveau",
                    "Option",
                    "Classe",
                ],
                &["Bah", "Aïssatou", "F", "02/03/2015", "cm2", "", "cm2 a"],
                &["", "Mamadou", "M", "", "CM2", "", ""],
                &["Diallo", "Ibrahima", "?", "hier", "CP1", "", ""],
                &["Sow", "Fanta", "F", "", "11e", "", ""],
                &["Camara", "Sékou", "M", "", "11E", "se", ""],
                &["Keita", "Awa", "F", "", "7A", "", ""],
                &["Touré", "Ali", "M", "", "CM2", "SM", "CM2 Z"],
            ],
            &connus(),
            &Reglages::default(),
        );
        assert_eq!(r.lignes.len(), 7);
        let l = &r.lignes;
        assert!(l[0].importable(), "{:?}", l[0]);
        assert_eq!(l[0].numero, 2);
        assert_eq!(l[0].niveau.as_deref(), Some("CM2"));
        assert_eq!(l[0].classe.as_deref(), Some("CM2 A"));
        assert!(l[0].avertissements.is_empty(), "{:?}", l[0].avertissements);
        assert_eq!(codes(&l[1].erreurs), ["NOM_MANQUANT"]);
        assert_eq!(codes(&l[2].erreurs), ["SEXE_ILLISIBLE", "NIVEAU_INCONNU"]);
        assert_eq!(codes(&l[2].avertissements), ["DATE_ILLISIBLE"]);
        assert_eq!(codes(&l[3].erreurs), ["SERIE_MANQUANTE"]);
        assert!(l[4].importable());
        assert_eq!(l[4].serie.as_deref(), Some("SE"));
        assert_eq!(codes(&l[5].erreurs), ["NIVEAU_NON_PROPOSE"]);
        assert!(l[6].importable());
        assert_eq!(
            codes(&l[6].avertissements),
            [
                "SANS_DATE_DE_NAISSANCE",
                "CLASSE_INCONNUE",
                "OPTION_IGNOREE"
            ]
        );
        assert_eq!(r.importables(), 3);
        assert_eq!(r.en_erreur(), 4);
    }

    #[test]
    fn le_meme_enfant_deux_fois_dans_le_fichier_n_est_inscrit_qu_une_fois() {
        let liste: &[&[&str]] = &[
            &["Nom", "Prénom", "Sexe", "Né le"],
            &["Bah", "Aïssatou", "F", "02/03/2015"],
            &["BAH", "Aissatou", "F", "2015-03-02"],
            &["Bah", "Aïssatou", "F", "03/03/2015"],
            &["Bah", "Aïssatou", "F", ""],
        ];
        let cm2 = Reglages {
            niveau_par_defaut: Some("CM2".into()),
            ..Reglages::default()
        };
        let r = lire(liste, &connus(), &cm2);
        assert_eq!(codes(&r.lignes[1].erreurs), ["DOUBLON_DANS_LE_FICHIER"]);
        assert!(r.lignes[1].erreurs[0].message.contains("ligne 2"));
        assert!(
            r.lignes[2].avertissements.is_empty(),
            "autre date : un autre enfant"
        );
        assert_eq!(
            codes(&r.lignes[3].avertissements),
            ["SANS_DATE_DE_NAISSANCE", "DOUBLON_POSSIBLE_DANS_LE_FICHIER"]
        );
        assert_eq!(r.importables(), 3);
        // La première laissée de côté, la seconde passe.
        let r = lire(
            liste,
            &connus(),
            &Reglages {
                laissees: vec![2],
                ..cm2
            },
        );
        assert!(!r.lignes[0].importable() && r.lignes[1].importable());
    }

    #[test]
    fn un_nom_se_coupe_selon_la_colonne_ou_les_majuscules() {
        let t = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            couper_nom("Mariama  Kadiatou Bah"),
            t("Bah", "Mariama Kadiatou")
        );
        assert_eq!(couper_nom("Bah"), t("Bah", "Bah"));
        assert_eq!(couper_nom("M. Ibrahima Sow"), t("Sow", "Ibrahima"));
        assert_eq!(couper_nom("BAH Mamadou"), t("BAH", "Mamadou"));
        assert_eq!(couper("Bah Mamadou Aliou", true), t("Bah", "Mamadou Aliou"));
        assert_eq!(
            couper("Mamadou Aliou Bah", false),
            t("Bah", "Mamadou Aliou")
        );
        // Les majuscules l'emportent sur l'ordre de la colonne.
        assert_eq!(couper("Mamadou Aliou BAH", true), t("BAH", "Mamadou Aliou"));
        assert_eq!(
            couper("DIALLO BAH Mamadou", false),
            t("DIALLO BAH", "Mamadou")
        );
        // Tout en majuscules : l'ordre de la colonne.
        assert_eq!(
            couper("MAMADOU ALIOU BAH", false),
            t("BAH", "MAMADOU ALIOU")
        );
        assert_eq!(couper("Fatoumata", false), t("Fatoumata", ""));
        assert_eq!(couper("", true), t("", ""));
    }

    /// « Né(e) le | à » : le lieu suit la date ; « A » tout seul ne dit rien.
    #[test]
    fn a_apres_la_date_est_le_lieu() {
        let c = |t: &[&str]| {
            reconnaitre_colonnes(&t.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>())
        };
        assert!(c(&["Nom", "Né(e) le", "à"]).a(Champ::LieuNaissance));
        assert_eq!(c(&["Nom", "A", "Né(e) le"]).ignorees, ["A"]);
        assert!(!c(&["Nom", "Né(e) le", "", "A"]).a(Champ::LieuNaissance));
    }

    #[test]
    fn les_en_tetes_se_comprennent_a_leurs_mots() {
        for (t, champ) in [
            ("Nom et prénoms", Some(Champ::NomPrenom)),
            ("Prénoms et Nom de l'élève", Some(Champ::PrenomNom)),
            ("NOM & PRENOMS", Some(Champ::NomPrenom)),
            ("Élèves", Some(Champ::NomPrenom)),
            ("Prénom(s)", Some(Champ::Prenom)),
            ("Date et lieu de naissance", Some(Champ::DateLieu)),
            ("Né(e) le", Some(Champ::DateNaissance)),
            ("Né(e) à", Some(Champ::LieuNaissance)),
            ("Lieu", Some(Champ::LieuNaissance)),
            ("N° de téléphone", Some(Champ::Telephone)),
            ("Contact des parents", Some(Champ::Telephone)),
            ("Nom et prénoms du père", Some(Champ::Pere)),
            ("Mère", Some(Champ::Mere)),
            ("Parents", Some(Champ::Tuteur)),
            ("Père ou tuteur", None),
            ("Sexe (F/M)", Some(Champ::Sexe)),
            ("Salle de classe", Some(Champ::Classe)),
            ("Niveau scolaire", Some(Champ::Niveau)),
            ("Mle", Some(Champ::Matricule)),
            // Ce qu'on ne connaît pas ne se devine pas.
            ("N°", None),
            ("N° élève", None),
            ("Numéro d'ordre", None),
            ("Matricule national", None),
            ("Profession du père", None),
            ("Ancienne classe", None),
            ("Date d'inscription", None),
            ("Observations", None),
        ] {
            assert_eq!(comprendre(t), champ, "{t}");
        }
    }

    #[test]
    fn la_liste_se_trouve_sous_son_titre_et_garde_ses_numeros() {
        let r = lire(
            &[
                &["GROUPE SCOLAIRE KALOUM"],
                &["", "Classe : CM2 A", ""],
                &[
                    "N°",
                    "Prénoms et nom",
                    "Sexe",
                    "Date et lieu de naissance",
                    "Numéro",
                ],
                &["1", "Mamadou Aliou BAH", "M", "12 mars 2015 à Kindia", "45"],
                &["", "", "", "", ""],
                &[
                    "N°",
                    "Prénoms et nom",
                    "Sexe",
                    "Date et lieu de naissance",
                    "Numéro",
                ],
                &["2", "Fanta Sow", "F", "Conakry", "46"],
                &["", "Total : 2", "", "", ""],
                &["", "", "", "", "12"],
            ],
            &connus(),
            &Reglages::default(),
        );
        assert_eq!(r.lignes.len(), 2, "{:?}", r.lignes);
        let (a, b) = (&r.lignes[0], &r.lignes[1]);
        assert_eq!((a.numero, b.numero), (4, 7), "le numéro qu'Excel montre");
        assert_eq!(
            (a.nom.as_str(), a.prenom.as_str()),
            ("BAH", "Mamadou Aliou")
        );
        assert_eq!(a.date_naissance, Some(date!(2015 - 03 - 12)));
        assert_eq!(a.lieu_naissance.as_deref(), Some("Kindia"));
        assert_eq!(b.lieu_naissance.as_deref(), Some("Conakry"));
        assert_eq!((b.nom.as_str(), b.prenom.as_str()), ("Sow", "Fanta"));
        // La classe est dans le titre ; « Numéro » n'est que le rang.
        assert_eq!(a.classe.as_deref(), Some("CM2 A"));
        assert_eq!(a.telephone, None);
        assert!(a.avertissements.is_empty(), "{:?}", a.avertissements);
        assert_eq!(r.colonnes.ignorees, ["N°", "Numéro"]);
        assert!(reperer_tableau(vec![(1, s(&["Article", "Prix"]))]).is_none());
        assert!(reperer_tableau(vec![(1, s(&["Nom de l'école", "Kaloum"]))]).is_none());
    }

    /// Une école du CP1 à la Terminale, et ses façons d'écrire une classe.
    #[test]
    fn la_classe_se_trouve_comme_l_ecole_l_ecrit() {
        let connus = Connus {
            niveaux: ["CP1", "CM2", "7E", "11E"]
                .iter()
                .map(|c| NiveauConnu {
                    code: (*c).into(),
                    libelle: if *c == "7E" {
                        "7ème Année".into()
                    } else {
                        (*c).into()
                    },
                    propose: true,
                    series: if *c == "11E" {
                        BTreeMap::from([("SM".to_owned(), "Sciences mathématiques".to_owned())])
                    } else {
                        BTreeMap::new()
                    },
                })
                .collect(),
            classes: vec![
                classe(1, "CP1", "CP1", None),
                classe(2, "7E A", "7E", None),
                classe(3, "7E B", "7E", None),
                classe(4, "11E SM", "11E", Some("SM")),
                classe(5, "Les Lions", "CM2", None),
            ],
        };
        let lire_une = |niveau: &str, c: &str, option: &str| {
            let r = lire(
                &[
                    &[
                        "Nom", "Prénom", "Sexe", "Né le", "Niveau", "Classe", "Série",
                    ],
                    &["Bah", "Awa", "F", "02/03/2015", niveau, c, option],
                ],
                &connus,
                &Reglages::default(),
            );
            let l = r.lignes[0].clone();
            let dit = codes(&l.erreurs)
                .into_iter()
                .chain(codes(&l.avertissements))
                .collect::<Vec<_>>();
            (
                l.niveau.unwrap_or_default(),
                l.classe.unwrap_or_default(),
                dit,
            )
        };
        for (n, c, o, niveau, classe, dit) in [
            ("", "7ème année A", "", "7E", "7E A", vec![]),
            ("7ème", "B", "", "7E", "7E B", vec![]),
            ("7ème Année", "7e b", "", "7E", "7E B", vec![]),
            ("7ème A", "", "", "7E", "7E A", vec![]),
            ("", "1ère année", "", "CP1", "CP1", vec![]),
            ("", "les lions", "", "CM2", "Les Lions", vec![]),
            ("11ème", "", "Sciences Mathématiques", "11E", "", vec![]),
            ("", "11ème SM", "", "11E", "11E SM", vec![]),
            ("7ème", "", "", "7E", "", vec![]),
            ("7ème", "7ème", "", "7E", "", vec![]),
            ("", "7ème C", "", "7E", "", vec!["CLASSE_INCONNUE"]),
            ("CP1", "7E A", "", "CP1", "", vec!["CLASSE_AUTRE_NIVEAU"]),
            ("", "Les Tigres", "", "", "", vec!["NIVEAU_INCONNU"]),
            ("?", "7E A", "", "7E", "7E A", vec![]),
            ("", "", "", "", "", vec!["NIVEAU_MANQUANT"]),
            ("", "11ème", "", "11E", "", vec!["SERIE_MANQUANTE"]),
        ] {
            assert_eq!(
                lire_une(n, c, o),
                (niveau.to_owned(), classe.to_owned(), dit),
                "« {n} » « {c} » « {o} »"
            );
        }
    }

    #[test]
    fn la_personne_precise_et_corrige() {
        let liste: &[&[&str]] = &[
            &["Nom", "Prénom", "Sexe", "Né le", "Classe"],
            &["Bah", "Awa", "", "hier", "Les grands"],
            &["Sow", "Ali", "M", "02/03/2015", "les grands"],
            &["Barry", "Oumou", "F", "02/03/2015", ""],
        ];
        let r = lire(liste, &connus(), &Reglages::default());
        assert_eq!(r.importables(), 0);
        let reperes: Vec<_> = r
            .reperes
            .iter()
            .map(|x| {
                let code = x.probleme.as_ref().map(|p| p.code);
                (x.texte.as_str(), x.lignes, x.place.clone(), code)
            })
            .collect();
        assert_eq!(
            reperes,
            [
                ("Les grands", 2, None, Some("NIVEAU_INCONNU")),
                ("", 1, None, Some("NIVEAU_MANQUANT")),
            ]
        );
        let cm2a = Place::Classe(ClasseId(uuid::Uuid::from_u128(1)));
        let corriger = |champ, valeur: &str| Correction {
            ligne: 2,
            champ,
            valeur: valeur.into(),
        };
        let regles = Reglages {
            precisions: vec![
                Precision {
                    repere: "LES GRANDS".into(),
                    place: cm2a.clone(),
                },
                Precision {
                    repere: String::new(),
                    place: "niveau:CM2:".parse().expect("place"),
                },
            ],
            corrections: vec![
                corriger(Champ::Sexe, "F"),
                corriger(Champ::DateNaissance, "2015-04-01"),
            ],
            ..Reglages::default()
        };
        let r = lire(liste, &connus(), &regles);
        assert_eq!(r.importables(), 3, "{:?}", r.lignes);
        assert_eq!(r.lignes[0].sexe, Some(Sexe::Feminin));
        assert_eq!(r.lignes[0].date_naissance, Some(date!(2015 - 04 - 01)));
        assert_eq!(r.lignes[0].classe.as_deref(), Some("CM2 A"));
        assert_eq!(r.lignes[2].classe, None);
        assert_eq!(r.reperes[0].place, Some(cm2a.clone()));
        assert_eq!(r.reperes[0].probleme, None);
        // Une place s'écrit et se relit ; le reste est refusé.
        assert_eq!(cm2a.to_string().parse(), Ok(cm2a));
        assert_eq!(
            "niveau:11E:SM".parse(),
            Ok(Place::Niveau {
                niveau: "11E".into(),
                serie: Some("SM".into())
            })
        );
        for faux in [
            "",
            "classe:7",
            "niveau:11E",
            "niveau::",
            "ecole:1",
            "niveau:7E::x",
        ] {
            assert!(faux.parse::<Place>().is_err(), "{faux}");
        }
    }

    #[test]
    fn la_famille_se_lit_dans_ses_colonnes() {
        let lire_une = |entetes: &[&str], valeurs: &[&str]| {
            let (mut e, mut v) = (vec!["Nom", "Prénom"], vec!["Sow", "Awa"]);
            e.extend(entetes);
            v.extend(valeurs);
            lire(&[&e, &v], &connus(), &Reglages::default()).lignes[0].clone()
        };
        let l = lire_une(
            &["Père", "Mère", "Tél"],
            &["Ibrahima Sow", "Hawa Bah", "622 11 22 33 / 664001122"],
        );
        assert_eq!(
            (l.pere.as_deref(), l.mere.as_deref()),
            (Some("Ibrahima Sow"), Some("Hawa Bah"))
        );
        assert_eq!(
            (l.tuteur.as_deref(), l.lien),
            (Some("Ibrahima Sow"), Some(LienTutelle::Pere))
        );
        assert_eq!(l.telephone.as_deref(), Some("+224622112233"));
        assert!(l.dit("SECOND_TELEPHONE"));
        // Le numéro de la mère : c'est elle qu'on joint.
        let l = lire_une(
            &["Père", "Mère", "Tél de la mère"],
            &["Ibrahima Sow", "Hawa Bah", "622112233"],
        );
        assert_eq!(
            (l.tuteur.as_deref(), l.lien),
            (Some("Hawa Bah"), Some(LienTutelle::Mere))
        );
        // Le tuteur est la mère, dit deux fois ; le numéro est dans la même case.
        let l = lire_une(&["Mère", "Tuteur"], &["Hawa Bah", "HAWA BAH 622 11 22 33"]);
        assert_eq!(
            (l.lien, l.telephone.as_deref()),
            (Some(LienTutelle::Mere), Some("+224622112233"))
        );
        // Un numéro sans nom se garde.
        let l = lire_une(&["Contact"], &["622112233"]);
        assert_eq!(l.tuteur.as_deref(), Some("Parent Sow"));
        assert!(l.dit("TUTEUR_A_NOMMER"));
        let l = lire_une(&["Tuteur", "Contact"], &["Oncle Sow", "à demander"]);
        assert!(l.dit("TELEPHONE_ILLISIBLE") && !l.dit("TUTEUR_SANS_TELEPHONE"));
        assert_eq!(l.telephone, None);
    }
}
