//! Import des élèves depuis le fichier de l'école (SERVICES.md S4 ; Q5, D-009, D-027, D-108 ;
//! référence P7, `data/imports.py`).
//!
//! Deux temps, le même fichier envoyé deux fois : [`controler_import`] lit et juge sans rien
//! écrire ; [`importer_eleves`] relit et rejuge le fichier reçu (c'est lui qui fait foi, avec ce
//! que la personne a corrigé à l'écran), puis écrit les lignes sans erreur, en une transaction,
//! chaque ligne sous un point de reprise. [`annuler_import`] revient en arrière tant que rien ne
//! s'est passé.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use calamine::{Data, Reader, SheetType, SheetVisible, open_workbook_auto_from_rs};
use domaine::enums::{Consequence, LienTutelle, Sexe, StatutInscription};
use domaine::finances::message_de_blocage;
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, ImportListeId, InscriptionId, TuteurId};
use domaine::import::{
    Champ, ClasseConnue, Connus, Correction, LigneBrute, LigneLue, NiveauConnu, Precision, Rapport,
    Reglages, Tableau, analyser, cle_du_nom, couper_nom, reperer_tableau, signaler_les_doublons,
};
use domaine::scolarite::verifier_naissance;
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::annulation::{self, Retenue};
use super::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, inscrire_dans, verifier as verifier_eleve,
};
use super::repartition::placer_plusieurs_dans;
use super::tuteurs::{
    DemandeTutelle, FicheTuteur, rattacher_tuteur_dans, trouver_ou_creer_tuteur_dans,
    verifier as verifier_tuteur,
};
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::annee::annee_ouverte;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::finances::impayes::reinscriptions_bloquees;
use crate::vues::nom_affiche;
use crate::{Erreur, Famille, rejouer};

/// Au-delà, ce n'est pas une liste d'élèves (comme la référence).
pub const TAILLE_MAX: usize = 5 * 1024 * 1024;

/// Au-delà, une feuille se coupe en deux : l'import est d'un seul tenant.
pub const LIGNES_MAX: usize = 5_000;

/// « Est-ce le même élève ? » : la réponse de la personne, pour une ligne du fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReponseMeme {
    pub ligne: usize,
    /// L'élève de l'école que c'est ; vide : un autre enfant.
    pub eleve: Option<EleveId>,
}

/// Le fichier, et ce que la personne en a dit.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeImport {
    /// Vide : l'année de travail.
    #[serde(default)]
    pub annee: Option<AnneeScolaireId>,
    pub nom_fichier: String,
    pub contenu: Vec<u8>,
    /// Pour les lignes sans niveau (un fichier par classe).
    #[serde(default)]
    pub niveau_par_defaut: Option<String>,
    /// La feuille du classeur ; vide : la première qui contient une liste.
    #[serde(default)]
    pub feuille: Option<String>,
    /// « Dans le fichier → dans l'école. »
    #[serde(default)]
    pub precisions: Vec<Precision>,
    #[serde(default)]
    pub corrections: Vec<Correction>,
    /// Les lignes que la personne laisse de côté.
    #[serde(default)]
    pub laissees: Vec<usize>,
    #[serde(default)]
    pub memes: Vec<ReponseMeme>,
}

fn illisible(message: &'static str) -> Erreur {
    Erreur::validation("FICHIER_ILLISIBLE", message)
}

fn vide() -> Erreur {
    Erreur::validation("FICHIER_VIDE", "Ce fichier est vide.")
}

// --- Lire le fichier -----------------------------------------------------------------

/// Une feuille du fichier, avec les numéros de ligne que la personne voit.
#[derive(Debug, Clone, Default)]
pub struct Feuille {
    /// Vide pour un fichier CSV : il n'a pas de feuilles.
    pub nom: Option<String>,
    pub lignes: Vec<LigneBrute>,
}

/// Les feuilles du fichier, Excel (xlsx, xls, ods : reconnus à leur contenu, pas à leur nom)
/// ou CSV. Les lignes vides sont sautées ; une feuille cachée ou vide n'est pas rendue.
pub fn lire_fichier(nom: &str, contenu: &[u8]) -> Result<Vec<Feuille>, Erreur> {
    if contenu.len() > TAILLE_MAX {
        return Err(Erreur::validation(
            "FICHIER_TROP_GROS",
            "Ce fichier dépasse 5\u{a0}Mo : il ne ressemble pas à une liste d'élèves.",
        ));
    }
    let classeur =
        contenu.starts_with(b"PK\x03\x04") || contenu.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]);
    let nom = nom.to_lowercase();
    let mut feuilles = if classeur {
        lire_classeur(contenu)?
    } else if [".xlsx", ".xlsm", ".xls", ".xlsb", ".ods"]
        .iter()
        .any(|e| nom.ends_with(e))
    {
        return Err(classeur_illisible());
    } else {
        vec![Feuille {
            nom: None,
            lignes: lire_csv(contenu)?,
        }]
    };
    for f in &mut feuilles {
        f.lignes
            .retain(|(_, l)| l.iter().any(|c| !c.trim().is_empty()));
    }
    feuilles.retain(|f| !f.lignes.is_empty());
    if feuilles.is_empty() {
        return Err(vide());
    }
    Ok(feuilles)
}

fn classeur_illisible() -> Erreur {
    illisible(
        "Ce fichier Excel n'a pas pu être ouvert. L'enregistrer au format « .xlsx » ou « CSV », puis réessayer.",
    )
}

/// Une cellule d'Excel en texte : les nombres entiers sans « ,0 » (téléphones, matricules),
/// les dates en `aaaa-mm-jj` (comprises par `lire_date`).
fn cellule(d: &Data) -> String {
    match d {
        Data::Empty | Data::Error(_) => String::new(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Int(n) => n.to_string(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::Float(f) => f.to_string(),
        Data::Bool(b) => if *b { "oui" } else { "non" }.to_owned(),
        // Le calendrier d'Excel de 1900 (celui de Windows) : le jour 0 est le 30/12/1899.
        Data::DateTime(t) => {
            let origine =
                Date::from_calendar_date(1899, time::Month::December, 30).expect("date fixe");
            origine
                .checked_add(Duration::days(t.as_f64().floor() as i64))
                .map(|d| d.to_string())
                .unwrap_or_default()
        }
    }
}

fn lire_classeur(contenu: &[u8]) -> Result<Vec<Feuille>, Erreur> {
    let mut classeur = open_workbook_auto_from_rs(Cursor::new(contenu.to_vec()))
        .map_err(|_| classeur_illisible())?;
    let noms: Vec<String> = classeur
        .sheets_metadata()
        .iter()
        .filter(|f| f.typ == SheetType::WorkSheet && f.visible == SheetVisible::Visible)
        .map(|f| f.name.clone())
        .collect();
    noms.into_iter()
        .map(|nom| {
            let plage = classeur
                .worksheet_range(&nom)
                .map_err(|_| classeur_illisible())?;
            // La plage commence à la première cellule remplie, pas à la ligne 1.
            let debut = plage.start().map_or(0, |(ligne, _)| ligne as usize);
            Ok(Feuille {
                nom: Some(nom),
                lignes: plage
                    .rows()
                    .enumerate()
                    .map(|(i, r)| (debut + i + 1, r.iter().map(cellule).collect()))
                    .collect(),
            })
        })
        .collect()
}

fn lire_csv(contenu: &[u8]) -> Result<Vec<LigneBrute>, Erreur> {
    // Excel sous Windows enregistre en Windows-1252 ; ailleurs, de l'UTF-8 (parfois avec BOM).
    let contenu = contenu.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(contenu);
    let texte = match std::str::from_utf8(contenu) {
        Ok(t) => t.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(contenu).0.into_owned(),
    };
    if texte.contains('\0') {
        return Err(illisible(
            "Ce fichier n'est pas lisible comme une liste : l'enregistrer en « CSV » ou en « .xlsx ».",
        ));
    }
    // Excel en français écrit des points-virgules ; ailleurs, des virgules ; un copier-coller,
    // des tabulations. Un titre au-dessus du tableau n'en a pas : on regarde plus loin.
    let debut: Vec<&str> = texte.lines().take(30).collect();
    let mut separateur = (b';', 0);
    for s in *b";,\t" {
        let n: usize = debut
            .iter()
            .map(|l| l.bytes().filter(|b| *b == s).count())
            .sum();
        if n > separateur.1 {
            separateur = (s, n);
        }
    }
    let mut lecteur = csv::ReaderBuilder::new()
        .delimiter(separateur.0)
        .has_headers(false)
        .flexible(true)
        .from_reader(texte.as_bytes());
    lecteur
        .records()
        .map(|r| {
            r.map(|r| {
                let ligne = r.position().map_or(0, |p| p.line() as usize);
                (ligne, r.iter().map(str::to_owned).collect())
            })
            .map_err(|_| illisible("Ce fichier CSV est abîmé (guillemets mal fermés ?)."))
        })
        .collect()
}

// --- Juger -----------------------------------------------------------------------------

/// Ce que l'école connaît : niveaux (cycle proposé ou non, séries) et classes de l'année.
async fn connus(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Connus, Erreur> {
    let mut series: BTreeMap<Uuid, BTreeMap<String, String>> = BTreeMap::new();
    for r in sqlx::query!(
        "SELECT ns.niveau_id, s.code, s.libelle
           FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
          WHERE ns.deleted_at IS NULL AND s.actif AND s.deleted_at IS NULL"
    )
    .fetch_all(&mut *cx)
    .await?
    {
        series
            .entry(r.niveau_id)
            .or_default()
            .insert(r.code, r.libelle);
    }
    let niveaux = sqlx::query!(
        r#"SELECT n.id, n.code, n.libelle,
                  EXISTS (SELECT 1 FROM ecole_cycle ec
                           WHERE ec.ecole_id = $1 AND ec.cycle_id = n.cycle_id
                             AND ec.deleted_at IS NULL) AS "propose!"
             FROM niveau n JOIN cycle y ON y.id = n.cycle_id
            WHERE n.actif AND n.deleted_at IS NULL
            ORDER BY y.ordre, n.ordre"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| NiveauConnu {
        series: series.remove(&r.id).unwrap_or_default(),
        code: r.code,
        libelle: r.libelle,
        propose: r.propose,
    })
    .collect();
    let classes = sqlx::query!(
        r#"SELECT c.id, c.nom, n.code AS niveau, s.code AS "serie?"
             FROM classe c JOIN niveau n ON n.id = c.niveau_id LEFT JOIN serie s ON s.id = c.serie_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseConnue {
        id: ClasseId(c.id),
        nom: c.nom,
        niveau: c.niveau,
        serie: c.serie,
    })
    .collect();
    Ok(Connus { niveaux, classes })
}

/// Un élève de l'école, pour le reconnaître dans le fichier.
struct EleveConnu {
    id: EleveId,
    nom: String,
    prenom: String,
    sexe: Sexe,
    naissance: Option<Date>,
    matricule: Option<String>,
    cle: String,
    contact: bool,
    /// Sa dernière année avant celle-ci : libellé, niveau, classe.
    avant: Option<(String, String, Option<String>)>,
    ici: Option<Ici>,
}

/// Son inscription de cette année.
struct Ici {
    inscrit: bool,
    sortie: Option<Date>,
    niveau: String,
}

impl EleveConnu {
    /// « née le 02/03/2015 · CM1 A · 2025-2026 · 2025-0004 ».
    fn detail(&self) -> String {
        let mut v = Vec::new();
        v.push(match self.naissance {
            Some(d) if self.sexe == Sexe::Feminin => format!("née le {}", date_fr(d)),
            Some(d) => format!("né le {}", date_fr(d)),
            None => "sans date de naissance".into(),
        });
        match &self.ici {
            Some(_) => v.push("cette année".into()),
            None => {
                if let Some((annee, _, classe)) = &self.avant {
                    v.extend(classe.clone());
                    v.push(annee.clone());
                }
            }
        }
        v.extend(self.matricule.clone());
        v.join(" · ")
    }
}

/// Tous les élèves de l'école, avec leur dernière classe.
async fn eleves_connus(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    debut: Date,
) -> Result<Vec<EleveConnu>, Erreur> {
    sqlx::query!(
        r#"WITH toutes AS (
               SELECT i.id, i.eleve_id, i.annee_scolaire_id, i.statut, i.date_entree, i.date_sortie,
                      i.niveau_id, i.classe_id, s.date_debut, s.annee_id
                 FROM inscription i JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                WHERE i.ecole_id = $1 AND i.deleted_at IS NULL
           ), avant AS (
               SELECT DISTINCT ON (t.eleve_id) t.eleve_id, t.id, a.libelle AS annee,
                      n.code AS niveau, c.nom AS classe
                 FROM toutes t JOIN annee a ON a.id = t.annee_id JOIN niveau n ON n.id = t.niveau_id
                 LEFT JOIN classe c ON c.id = t.classe_id
                WHERE t.date_debut < $3
                ORDER BY t.eleve_id, t.date_debut DESC, t.date_entree DESC, t.id DESC
           ), ici AS (
               SELECT DISTINCT ON (t.eleve_id) t.eleve_id, t.statut, t.date_sortie, n.code AS niveau
                 FROM toutes t JOIN niveau n ON n.id = t.niveau_id WHERE t.annee_scolaire_id = $2
                ORDER BY t.eleve_id, (t.statut = 'inscrit') DESC, t.date_entree DESC
           )
           SELECT e.id, e.nom, e.prenom, e.sexe, e.date_naissance, m.matricule AS "matricule?",
                  avant.annee AS "annee?", avant.niveau AS "niveau?", avant.classe AS "classe?",
                  ici.statut AS "statut?", ici.date_sortie AS "sortie?", ici.niveau AS "ici_niveau?",
                  EXISTS (SELECT 1 FROM tutelle t WHERE t.inscription_id = avant.id
                             AND t.contact_principal AND t.deleted_at IS NULL) AS "contact!"
             FROM eleve e
             LEFT JOIN avant ON avant.eleve_id = e.id
             LEFT JOIN ici ON ici.eleve_id = e.id
             LEFT JOIN matricule_ecole m ON m.ecole_id = $1 AND m.eleve_id = e.id
                                        AND m.deleted_at IS NULL
            WHERE e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL
              AND e.id IN (SELECT eleve_id FROM toutes)
            ORDER BY e.nom_recherche, e.id"#,
        ctx.ecole_id.0,
        annee.0,
        debut
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(EleveConnu {
            id: EleveId(r.id),
            cle: cle_du_nom(&r.nom, &r.prenom),
            nom: r.nom,
            prenom: r.prenom,
            sexe: r.sexe.parse()?,
            naissance: r.date_naissance,
            matricule: r.matricule,
            contact: r.contact,
            avant: r.annee.zip(r.niveau).map(|(a, n)| (a, n, r.classe)),
            ici: r.statut.zip(r.ici_niveau).map(|(s, niveau)| Ici {
                inscrit: s == StatutInscription::Inscrit.as_str(),
                sortie: r.sortie,
                niveau,
            }),
        })
    })
    .collect()
}

/// Un élève de l'école qui porte le même nom : la personne dit si c'est lui.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Semblable {
    /// Jamais montré.
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « née le 02/03/2015 · CM1 A · 2025-2026 · 2025-0004 ».
    pub detail: String,
}

/// Une feuille du fichier et ce qu'elle contient.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleLue {
    pub nom: Option<String>,
    /// Vide : pas une liste d'élèves.
    pub eleves: Option<usize>,
}

/// Le fichier jugé, prêt à montrer ou à écrire.
#[derive(Debug, Clone)]
pub(crate) struct Jugement {
    pub annee: AnneeScolaireId,
    pub libelle: String,
    pub debut: Date,
    pub fin: Date,
    pub feuilles: Vec<FeuilleLue>,
    /// Celle qui est lue.
    pub feuille: usize,
    pub connus: Connus,
    pub rapport: Rapport,
    /// Les questions sans réponse : ligne → les élèves de ce nom.
    pub semblables: BTreeMap<usize, Vec<Semblable>>,
}

/// Le fichier ouvert : ses feuilles, et la liste de celle qu'on lit.
struct Ouvert {
    feuilles: Vec<FeuilleLue>,
    feuille: usize,
    tableau: Tableau,
}

fn ouvrir(d: &DemandeImport) -> Result<Ouvert, Erreur> {
    let lues = lire_fichier(&d.nom_fichier, &d.contenu)?;
    let mut feuilles = Vec::new();
    let mut tableaux = Vec::new();
    for f in lues {
        let tableau = reperer_tableau(f.lignes);
        feuilles.push(FeuilleLue {
            nom: f.nom,
            eleves: tableau.as_ref().map(|t| {
                analyser(
                    t,
                    &Connus::default(),
                    &Reglages::default(),
                    Date::from_ordinal_date(2000, 1).expect("date fixe"),
                )
                .lignes
                .len()
            }),
        });
        tableaux.push(tableau);
    }
    let voulue = match &d.feuille {
        Some(nom) => feuilles
            .iter()
            .position(|f| f.nom.as_ref() == Some(nom))
            .ok_or_else(|| {
                Erreur::validation(
                    "FEUILLE_INCONNUE",
                    "Cette feuille n'est plus dans le fichier : le choisir de nouveau.",
                )
            })?,
        // La première qui a des élèves ; sinon la première qui a des colonnes.
        None => feuilles
            .iter()
            .position(|f| f.eleves.is_some_and(|n| n > 0))
            .or_else(|| feuilles.iter().position(|f| f.eleves.is_some()))
            .unwrap_or(0),
    };
    let tableau = tableaux.swap_remove(voulue).ok_or_else(|| {
        Erreur::validation(
            "COLONNES_ESSENTIELLES",
            "Aucune colonne « Nom » trouvée : ce fichier ne ressemble pas à une liste d'élèves. La première ligne du tableau doit porter le titre de chaque colonne.",
        )
    })?;
    if tableau.lignes.len() > LIGNES_MAX {
        return Err(Erreur::validation(
            "LISTE_TROP_LONGUE",
            "Plus de 5 000 lignes dans cette feuille : la couper en deux, une classe ou un niveau par fichier.",
        ));
    }
    Ok(Ouvert {
        feuilles,
        feuille: voulue,
        tableau,
    })
}

/// « liste_7e_A.xlsx » → « liste 7e A ».
fn nom_sans_extension(nom: &str) -> String {
    nom.rsplit_once('.')
        .map_or(nom, |(debut, _)| debut)
        .replace(['_', '-'], " ")
}

/// L'année où l'on importe : celle demandée, sinon l'année de travail.
async fn annee_d_import(
    cx: &mut PgConnection,
    ctx: &Contexte,
    voulue: Option<AnneeScolaireId>,
) -> Result<AnneeScolaireId, Erreur> {
    match voulue {
        Some(a) => Ok(a),
        None => annee_de_travail(cx, ctx.ecole_id)
            .await?
            .map(|a| a.0)
            .ok_or_else(|| {
                Erreur::metier(
                    "ANNEE_A_OUVRIR",
                    "Ouvrir l'année scolaire avant d'inscrire des élèves.",
                )
            }),
    }
}

/// Lit et juge, dans la transaction donnée : analyse du fichier, puis ce que seule la base
/// sait (élève déjà connu ou déjà inscrit, dette d'une année passée).
pub(crate) async fn juger(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeImport,
) -> Result<Jugement, Erreur> {
    let ouvert = ouvrir(d)?;
    let annee = annee_d_import(cx, ctx, d.annee).await?;
    let bornes = annee_ouverte(cx, ctx, annee.0).await?;
    let libelle = sqlx::query_scalar!(
        "SELECT a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $1",
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let connus = connus(cx, ctx, annee).await?;
    let aujourdhui = OffsetDateTime::now_utc().date();
    let reglages = Reglages {
        niveau_par_defaut: d.niveau_par_defaut.clone().filter(|n| !n.trim().is_empty()),
        // Le nom de la feuille d'abord, puis celui du fichier.
        indices: ouvert.feuilles[ouvert.feuille]
            .nom
            .iter()
            .cloned()
            .chain([nom_sans_extension(&d.nom_fichier)])
            .collect(),
        precisions: d.precisions.clone(),
        corrections: d.corrections.clone(),
        laissees: d.laissees.clone(),
    };
    let mut rapport = analyser(&ouvert.tableau, &connus, &reglages, aujourdhui);
    let eleves = eleves_connus(cx, ctx, annee, bornes.debut).await?;
    let semblables = reconnaitre(&mut rapport, &eleves, &d.memes);

    // D143 : une dette d'une année passée peut bloquer le retour d'un élève connu.
    let reviennent: Vec<Uuid> = rapport
        .lignes
        .iter()
        .filter(|l| l.importable())
        .filter_map(|l| l.connu.map(|e| e.0))
        .collect();
    let bloques = if reviennent.is_empty() {
        BTreeMap::new()
    } else {
        reinscriptions_bloquees(cx, ctx, &reviennent, annee.0).await?
    };
    for l in &mut rapport.lignes {
        if let Some(b) = l.connu.and_then(|e| bloques.get(&e.0)) {
            l.erreur(
                "REINSCRIPTION_BLOQUEE",
                message_de_blocage(Consequence::BloquerReinscription, b.restant),
            );
        }
        if let Err(refus) = verifier_naissance(l.date_naissance, aujourdhui) {
            l.erreur(refus.code, refus.message);
        }
    }
    signaler_les_doublons(&mut rapport.lignes);
    Ok(Jugement {
        annee,
        libelle,
        debut: bornes.debut,
        fin: bornes.fin,
        feuilles: ouvert.feuilles,
        feuille: ouvert.feuille,
        connus,
        rapport,
        semblables,
    })
}

/// Un matricule tel qu'on le tape : « 2026 - 0004 », « 2026-0004 ».
fn cle_matricule(t: &str) -> String {
    t.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

fn semblables(eleves: &[&EleveConnu]) -> Vec<Semblable> {
    eleves
        .iter()
        .map(|e| Semblable {
            eleve: e.id,
            nom_affiche: nom_affiche(&e.nom, &e.prenom, None),
            detail: e.detail(),
        })
        .collect()
}

/// Retrouve les élèves que l'école connaît déjà : ils gardent leur fiche et leur matricule
/// (D85). Le même nom et la même date de naissance, ou le même nom et le même matricule : c'est
/// lui. Le nom seul ne prouve rien (D94) : quand une date manque, la personne le dit, et la
/// ligne attend sa réponse.
fn reconnaitre(
    rapport: &mut Rapport,
    eleves: &[EleveConnu],
    memes: &[ReponseMeme],
) -> BTreeMap<usize, Vec<Semblable>> {
    let mut par_nom: BTreeMap<&str, Vec<&EleveConnu>> = BTreeMap::new();
    let mut par_matricule: BTreeMap<String, &EleveConnu> = BTreeMap::new();
    for e in eleves {
        par_nom.entry(&e.cle).or_default().push(e);
        if let Some(m) = &e.matricule {
            par_matricule.insert(cle_matricule(m), e);
        }
    }
    let reponses: BTreeMap<usize, Option<EleveId>> =
        memes.iter().map(|m| (m.ligne, m.eleve)).collect();
    let dit_redoublant = rapport.colonnes.a(Champ::Redoublant);
    let mut questions = BTreeMap::new();
    for l in &mut rapport.lignes {
        if l.laissee || (l.nom.is_empty() && l.prenom.is_empty()) {
            continue;
        }
        let du_nom: &[&EleveConnu] = par_nom
            .get(cle_du_nom(&l.nom, &l.prenom).as_str())
            .map_or(&[], Vec::as_slice);
        let du_matricule = l
            .matricule
            .as_deref()
            .and_then(|m| par_matricule.get(&cle_matricule(m)).copied());
        let certain = du_matricule
            .filter(|e| du_nom.iter().any(|n| n.id == e.id))
            .or_else(|| {
                du_nom
                    .iter()
                    .copied()
                    .find(|e| e.naissance.is_some() && e.naissance == l.date_naissance)
            });
        // Une date manque d'un côté, ou le matricule est celui d'un autre nom : à dire.
        let mut possibles: Vec<&EleveConnu> = du_nom
            .iter()
            .copied()
            .filter(|e| e.naissance.is_none() || l.date_naissance.is_none())
            .collect();
        if let Some(e) = du_matricule
            && !possibles.iter().any(|p| p.id == e.id)
        {
            possibles.push(e);
        }
        let trouve = match (certain, reponses.get(&l.numero)) {
            (Some(e), _) => Some(e),
            (None, Some(None)) => None,
            (None, Some(Some(id))) if possibles.iter().any(|e| e.id == *id) => {
                possibles.iter().copied().find(|e| e.id == *id)
            }
            (None, _) if possibles.is_empty() => None,
            // Pas de date, mais le même nom au même niveau cette année : la même liste, relue. La
            // ligne reste de côté ; la personne peut dire que c'est un autre enfant.
            (None, _)
                if possibles.iter().any(|e| {
                    e.ici
                        .as_ref()
                        .is_some_and(|i| i.inscrit && Some(&i.niveau) == l.niveau.as_ref())
                }) =>
            {
                l.erreur(
                    "DEJA_INSCRIT",
                    "un élève de ce nom est déjà inscrit à ce niveau cette année",
                );
                questions.insert(l.numero, semblables(&possibles));
                continue;
            }
            (None, _) => {
                l.erreur(
                    "DEJA_CONNU",
                    if possibles.len() > 1 {
                        "des élèves de l'école portent ce nom : est-ce l'un d'eux ?"
                    } else {
                        "l'école connaît déjà un élève qui lui ressemble : est-ce lui ?"
                    },
                );
                questions.insert(l.numero, semblables(&possibles));
                None
            }
        };
        let Some(e) = trouve else {
            if let Some(m) = &l.matricule {
                let message =
                    format!("le matricule {m} n'est pas repris : l'école donne les siens");
                l.avertir("MATRICULE_NON_REPRIS", message);
            }
            continue;
        };
        l.connu = Some(e.id);
        // Sa fiche sait ce que le fichier ne dit pas.
        l.erreurs.retain(|p| !p.code.starts_with("SEXE_"));
        l.sexe = Some(e.sexe);
        if e.naissance.is_some() {
            l.avertissements
                .retain(|p| p.code != "SANS_DATE_DE_NAISSANCE");
            l.date_naissance = e.naissance;
        }
        match &e.ici {
            Some(i) if i.inscrit => {
                l.erreur("DEJA_INSCRIT", "déjà inscrit cette année");
                continue;
            }
            Some(i) => {
                let quand = i.sortie.map(|d| format!(" le {}", date_fr(d)));
                l.erreur(
                    "PARTI_CETTE_ANNEE",
                    format!(
                        "a quitté l'école{} : s'il revient, l'inscrire à la main",
                        quand.unwrap_or_default()
                    ),
                );
                continue;
            }
            None => {}
        }
        if let Some((_, niveau, _)) = &e.avant
            && !dit_redoublant
            && l.niveau.as_ref() == Some(niveau)
        {
            // D34 : le même niveau que l'an dernier.
            l.redoublant = true;
        }
    }
    for l in &mut rapport.lignes {
        let contact = l.tuteur.is_some()
            || l.connu
                .is_some_and(|c| eleves.iter().any(|e| e.id == c && e.contact));
        if !contact {
            l.avertir(
                "SANS_TUTEUR",
                match &l.classe {
                    Some(c) => format!(
                        "sans contact : inscrit, mais pas placé en {c} tant qu'il n'en a pas"
                    ),
                    None => "sans contact : en donner un avant de le placer en classe".into(),
                },
            );
        }
    }
    questions
}

/// Lit le fichier et dit ce qu'il vaut, sans rien écrire — `eleve.gerer`.
pub async fn controler_import(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeImport,
) -> Result<Rapport, Erreur> {
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
    let j = juger(&mut tx, ctx, d).await?;
    tx.rollback().await?;
    Ok(j.rapport)
}

// --- Écrire ----------------------------------------------------------------------------

/// Un élève inscrit par l'import.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LigneInscrite {
    pub numero: usize,
    pub inscription: InscriptionId,
    pub matricule: String,
    /// La classe où il a été placé.
    pub classe: Option<String>,
    /// L'école le connaissait : sa fiche et son matricule ont servi.
    pub connu: bool,
}

/// Ce qu'une ligne appelle de l'attention après l'import.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MessageLigne {
    /// Zéro : toute la liste.
    pub numero: usize,
    pub nom: String,
    pub code: String,
    pub message: String,
}

/// Ce que l'import a écrit, et ce qu'il a laissé.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ResultatImport {
    /// Pour revenir en arrière ; vide si personne n'a été inscrit.
    pub import: Option<ImportListeId>,
    pub inscrits: Vec<LigneInscrite>,
    /// Lignes en erreur au contrôle, laissées de côté, ou refusées à l'écriture.
    pub ignorees: usize,
    pub frais: u64,
    pub messages: Vec<MessageLigne>,
}

impl ResultatImport {
    fn dire(&mut self, l: Option<&LigneLue>, code: &str, message: impl Into<String>) {
        self.messages.push(MessageLigne {
            numero: l.map_or(0, |l| l.numero),
            nom: l
                .map(|l| nom_affiche(&l.nom, &l.prenom, None))
                .unwrap_or_default(),
            code: code.to_owned(),
            message: message.into(),
        });
    }

    pub fn places(&self) -> usize {
        self.inscrits.iter().filter(|l| l.classe.is_some()).count()
    }
}

/// Rattache qui répond de l'élève : le tuteur qu'il avait déjà s'il porte ce nom, sinon la fiche
/// de l'école qui a le même nom **et** le même téléphone (créée plus tôt dans ce même import, ou
/// déjà là), sinon une nouvelle. Sans téléphone, deux homonymes ne sont jamais confondus :
/// nouvelle fiche **[HYPOTHÈSE]**. Contact principal s'il n'y en a pas.
async fn rattacher(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
    l: &LigneLue,
) -> Result<(), Erreur> {
    let Some(complet) = &l.tuteur else {
        return Ok(());
    };
    let (nom, prenom) = couper_nom(complet);
    let cle = cle_du_nom(&nom, &prenom);
    let v = verifier_tuteur(&FicheTuteur {
        nom,
        prenom,
        telephone: l.telephone.clone(),
        profession: None,
    })?;
    let siens = if l.connu.is_some() {
        sqlx::query!(
            "SELECT u.id, u.nom, u.prenom, u.telephone, t.contact_principal
               FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
              WHERE t.inscription_id = $1 AND t.deleted_at IS NULL",
            inscription.0
        )
        .fetch_all(&mut *cx)
        .await?
    } else {
        Vec::new()
    };
    if let Some(t) = siens.iter().find(|t| cle_du_nom(&t.nom, &t.prenom) == cle) {
        if t.telephone.is_none() && l.telephone.is_some() {
            sqlx::query!(
                "UPDATE tuteur SET telephone = $2, modifie_par = $3, appareil_id = $4
                  WHERE id = $1 AND telephone IS NULL AND deleted_at IS NULL",
                t.id,
                l.telephone,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *cx)
            .await?;
        }
        return Ok(());
    }
    let tuteur: TuteurId = trouver_ou_creer_tuteur_dans(cx, ctx, &v).await?;
    if siens.iter().any(|t| t.id == tuteur.0) {
        return Ok(());
    }
    rattacher_tuteur_dans(
        cx,
        ctx,
        &DemandeTutelle {
            inscription,
            tuteur,
            lien: l.lien.unwrap_or(LienTutelle::Tuteur),
            contact_principal: !siens.iter().any(|t| t.contact_principal),
            acces_portail: None,
        },
    )
    .await?;
    Ok(())
}

/// Complète la fiche d'un élève connu avec ce que le fichier sait de plus, sans rien changer
/// de ce qu'elle dit déjà.
async fn completer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleve: EleveId,
    l: &LigneLue,
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE eleve
            SET date_naissance = coalesce(date_naissance, $2),
                lieu_naissance = coalesce(lieu_naissance, $3),
                nom_pere = coalesce(nom_pere, $4), nom_mere = coalesce(nom_mere, $5),
                modifie_par = $6, appareil_id = $7
          WHERE id = $1 AND deleted_at IS NULL
            AND ((date_naissance IS NULL AND $2::date IS NOT NULL)
                 OR (lieu_naissance IS NULL AND $3::text IS NOT NULL)
                 OR (nom_pere IS NULL AND $4::text IS NOT NULL)
                 OR (nom_mere IS NULL AND $5::text IS NOT NULL))",
        eleve.0,
        l.date_naissance,
        l.lieu_naissance,
        l.pere,
        l.mere,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(cx)
    .await?;
    Ok(())
}

/// Une ligne : l'élève, son inscription, son tuteur. Rend l'inscription, ses frais et ce qu'il y
/// a à dire.
async fn ecrire_ligne(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date_entree: Option<Date>,
    l: &LigneLue,
    // La personne l'a dit : ce n'est pas l'élève du même nom.
    autre_enfant: bool,
) -> Result<(LigneInscrite, u64, Vec<(String, String)>), Erreur> {
    let (eleve, verifie) = match l.connu {
        Some(id) => {
            completer(cx, ctx, id, l).await?;
            (EleveAInscrire::Connu(id), None)
        }
        None => {
            let e = EtatCivil {
                nom: l.nom.clone(),
                prenom: l.prenom.clone(),
                sexe: l
                    .sexe
                    .ok_or_else(|| Erreur::validation("SEXE_MANQUANT", "sexe manquant"))?,
                date_naissance: l.date_naissance,
                lieu_naissance: l.lieu_naissance.clone(),
                nom_pere: l.pere.clone(),
                nom_mere: l.mere.clone(),
            };
            let v = verifier_eleve(&e)?;
            (EleveAInscrire::Nouveau(e), Some(v))
        }
    };
    let demande = DemandeInscription {
        annee,
        eleve,
        niveau: l.niveau.clone().unwrap_or_default(),
        serie: l.serie.clone(),
        date_entree,
        redoublant: l.redoublant,
    };
    let inscrit = inscrire_dans(cx, ctx, &demande, verifie.as_ref()).await?;
    rattacher(cx, ctx, inscrit.inscription, l).await?;
    // Les avertissements du contrôle d'abord, puis ceux de l'inscription (la date manquante et
    // l'élève semblable sont déjà dits par le contrôle).
    let deja_dit = |code: &str| {
        code == "DATE_NAISSANCE_MANQUANTE"
            || (code == "DOUBLON_POSSIBLE"
                && (autre_enfant || l.dit("DOUBLON_POSSIBLE_DANS_LE_FICHIER")))
    };
    let dire = l
        .avertissements
        .iter()
        .map(|a| (a.code.to_owned(), a.message.clone()))
        .chain(
            inscrit
                .avertissements
                .iter()
                .filter(|a| !deja_dit(a.code))
                .map(|a| (a.code.to_owned(), a.message.clone())),
        )
        .collect();
    Ok((
        LigneInscrite {
            numero: l.numero,
            inscription: inscrit.inscription,
            matricule: inscrit.matricule,
            classe: None,
            connu: l.connu.is_some(),
        },
        inscrit.frais_crees,
        dire,
    ))
}

/// Relit et rejuge le fichier, puis inscrit les lignes sans erreur — `eleve.gerer` ; place
/// en classe avec `repartition.gerer`. Une transaction : une panne ne laisse pas d'import à
/// moitié fait ; une ligne refusée à l'écriture est défaite seule (point de reprise).
pub async fn importer_eleves(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeImport,
    date_entree: Option<Date>,
) -> Result<ResultatImport, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        crate::base::operation_de_masse(&mut tx).await?;
        let droits = droits::de(&mut tx, ctx).await?;
        droits.exiger("eleve.gerer")?;
        let peut_placer = droits.exiger("repartition.gerer").is_ok();
        // Deux imports de la même année passent l'un après l'autre : le second voit les
        // élèves du premier comme déjà inscrits, au lieu de les inscrire une seconde fois.
        let annee = annee_d_import(&mut tx, ctx, d.annee).await?;
        verrouiller_imports(&mut tx, annee).await?;
        let j = juger(&mut tx, ctx, d).await?;
        let mut r = ResultatImport::default();
        let mut a_placer: Vec<(&LigneLue, InscriptionId, ClasseId)> = Vec::new();

        for l in &j.rapport.lignes {
            if !l.importable() {
                r.ignorees += 1;
                if l.laissee {
                    continue;
                }
                for e in &l.erreurs {
                    r.dire(Some(l), e.code, format!("non importée : {}", e.message));
                }
                continue;
            }
            sqlx::query("SAVEPOINT ligne").execute(&mut *tx).await?;
            let autre = d
                .memes
                .iter()
                .any(|m| m.ligne == l.numero && m.eleve.is_none());
            match ecrire_ligne(&mut tx, ctx, j.annee, date_entree, l, autre).await {
                Ok((inscrite, frais, dire)) => {
                    sqlx::query("RELEASE SAVEPOINT ligne")
                        .execute(&mut *tx)
                        .await?;
                    for (code, message) in dire {
                        r.dire(Some(l), &code, message);
                    }
                    if let Some(c) = l.classe_id {
                        a_placer.push((l, inscrite.inscription, c));
                    }
                    r.frais += frais;
                    r.inscrits.push(inscrite);
                }
                Err(e) if e.famille() == Famille::Technique => return Err(e),
                Err(e) => {
                    sqlx::query("ROLLBACK TO SAVEPOINT ligne")
                        .execute(&mut *tx)
                        .await?;
                    r.ignorees += 1;
                    r.dire(
                        Some(l),
                        e.code(),
                        format!("non importée : {}", e.message_utilisateur()),
                    );
                }
            }
        }
        if !r.inscrits.is_empty() {
            r.import = Some(retenir(&mut tx, ctx, d, &j, &r.inscrits).await?);
        }

        // Les placements, en une fois, avec les règles de la répartition.
        if !a_placer.is_empty() && peut_placer {
            let demandes: Vec<(InscriptionId, ClasseId)> =
                a_placer.iter().map(|(_, i, c)| (*i, *c)).collect();
            let bilan = placer_plusieurs_dans(&mut tx, ctx, &demandes).await?;
            let places: BTreeSet<Uuid> = bilan.places.iter().map(|i| i.0).collect();
            let refus: BTreeMap<Uuid, _> =
                bilan.refus.iter().map(|x| (x.inscription.0, x)).collect();
            let classes: BTreeMap<Uuid, &str> = a_placer
                .iter()
                .filter(|(_, i, _)| places.contains(&i.0))
                .map(|(l, i, _)| (i.0, l.classe.as_deref().unwrap_or_default()))
                .collect();
            for i in &mut r.inscrits {
                i.classe = classes.get(&i.inscription.0).map(|c| (*c).to_owned());
            }
            for (l, i, _) in &a_placer {
                if let Some(x) = refus.get(&i.0) {
                    r.dire(
                        Some(l),
                        x.code,
                        format!(
                            "inscrit, mais pas placé en {} : {}",
                            l.classe.as_deref().unwrap_or_default(),
                            x.message
                        ),
                    );
                }
            }
            for a in bilan.avertissements {
                r.dire(None, a.code, a.message);
            }
        } else {
            for (l, _, _) in &a_placer {
                r.dire(
                    Some(l),
                    "PLACEMENT_NON_AUTORISE",
                    format!(
                        "inscrit, mais pas placé en {} : la répartition demande le droit de répartir",
                        l.classe.as_deref().unwrap_or_default()
                    ),
                );
            }
        }
        tx.commit().await?;
        Ok(r)
    })
    .await
}

async fn verrouiller_imports(cx: &mut PgConnection, annee: AnneeScolaireId) -> Result<(), Erreur> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('import_eleves:' || $1::uuid::text, 0))",
        annee.0
    )
    .execute(cx)
    .await?;
    Ok(())
}

/// Garde qui est venu avec cette liste, pour revenir en arrière.
async fn retenir(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeImport,
    j: &Jugement,
    inscrits: &[LigneInscrite],
) -> Result<ImportListeId, Erreur> {
    let id = ImportListeId::nouveau();
    let nom = d.nom_fichier.trim();
    sqlx::query!(
        "INSERT INTO import_liste (id, ecole_id, annee_scolaire_id, nom_fichier, feuille,
                                   modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        id.0,
        ctx.ecole_id.0,
        j.annee.0,
        if nom.is_empty() {
            "Liste sans nom"
        } else {
            nom
        },
        j.feuilles[j.feuille].nom,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    let (ids, nouveaux): (Vec<Uuid>, Vec<bool>) =
        inscrits.iter().map(|i| (i.inscription.0, !i.connu)).unzip();
    sqlx::query!(
        "INSERT INTO import_liste_eleve (inscription_id, import_liste_id, nouvel_eleve)
         SELECT x.id, $2, x.nouveau FROM unnest($1::uuid[], $3::bool[]) AS x (id, nouveau)",
        &ids,
        id.0,
        &nouveaux
    )
    .execute(cx)
    .await?;
    Ok(id)
}

// --- Revenir en arrière ------------------------------------------------------------------

/// Pourquoi un élève de la liste reste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reste {
    /// Ses frais sont payés, ou l'année a commencé pour lui.
    Retenu(Retenue),
    /// Il a quitté l'école : son départ est tracé.
    Parti,
}

/// Un élève venu avec une liste.
#[derive(Debug, Clone)]
pub(crate) struct Venu {
    inscription: Uuid,
    eleve: Uuid,
    nouveau: bool,
    classe: Option<Uuid>,
    pub nom_affiche: String,
    pub reste: Option<Reste>,
}

/// Une liste importée, et ceux de ses élèves qui sont encore là.
#[derive(Debug, Clone)]
pub(crate) struct ListeImportee {
    pub annee: AnneeScolaireId,
    pub nom_fichier: String,
    pub feuille: Option<String>,
    pub venus: Vec<Venu>,
}

/// Relit une liste importée ; `a_defaire` : verrouille d'abord classes, inscriptions et frais.
pub(crate) async fn liste_importee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    import: ImportListeId,
    a_defaire: bool,
) -> Result<ListeImportee, Erreur> {
    let l = sqlx::query!(
        "SELECT annee_scolaire_id, nom_fichier, feuille FROM import_liste
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        import.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "liste importée",
    })?;
    if a_defaire {
        // L'ordre du module : les classes, puis les inscriptions, puis l'année en partage.
        sqlx::query!(
            "SELECT id FROM classe
              WHERE id IN (SELECT i.classe_id FROM inscription i
                             JOIN import_liste_eleve x ON x.inscription_id = i.id
                            WHERE x.import_liste_id = $1)
              ORDER BY id FOR UPDATE",
            import.0
        )
        .fetch_all(&mut *cx)
        .await?;
        sqlx::query!(
            "SELECT id FROM inscription
              WHERE id IN (SELECT inscription_id FROM import_liste_eleve WHERE import_liste_id = $1)
              ORDER BY id FOR UPDATE",
            import.0
        )
        .fetch_all(&mut *cx)
        .await?;
        annee_ouverte(cx, ctx, l.annee_scolaire_id).await?;
    }
    let venus = sqlx::query!(
        "SELECT i.id, i.eleve_id, i.classe_id, i.statut, i.suffixe_homonyme, x.nouvel_eleve,
                e.nom, e.prenom
           FROM import_liste_eleve x
           JOIN inscription i ON i.id = x.inscription_id AND i.deleted_at IS NULL
           JOIN eleve e ON e.id = i.eleve_id
          WHERE x.import_liste_id = $1
          ORDER BY e.nom_recherche, i.id",
        import.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = venus.iter().map(|v| v.id).collect();
    if a_defaire {
        annulation::verrouiller_frais(cx, &ids).await?;
    }
    let retenues = annulation::retenues(cx, &ids).await?;
    Ok(ListeImportee {
        annee: AnneeScolaireId(l.annee_scolaire_id),
        nom_fichier: l.nom_fichier,
        feuille: l.feuille,
        venus: venus
            .into_iter()
            .map(|v| Venu {
                inscription: v.id,
                eleve: v.eleve_id,
                nouveau: v.nouvel_eleve,
                classe: v.classe_id,
                nom_affiche: nom_affiche(&v.nom, &v.prenom, v.suffixe_homonyme),
                reste: if v.statut == StatutInscription::Inscrit.as_str() {
                    retenues.get(&v.id).copied().map(Reste::Retenu)
                } else {
                    Some(Reste::Parti)
                },
            })
            .collect(),
    })
}

/// Ce que l'annulation d'un import a fait.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct ImportAnnule {
    pub retires: usize,
    /// Ceux qui restent, et qui ils sont.
    pub gardes: Vec<String>,
}

/// Retire de l'école les élèves venus avec une liste, avec leurs frais et leurs tutelles, tant
/// que rien ne s'est passé pour eux — `eleve.gerer`. Un élève qui a payé, qui a une note, une
/// absence ou un dossier reste : c'est alors un départ. La fiche de celui que l'école ne
/// connaissait pas s'efface avec lui ; tout reste au journal.
pub async fn annuler_import(
    pool: &PgPool,
    ctx: &Contexte,
    import: ImportListeId,
) -> Result<ImportAnnule, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        crate::base::operation_de_masse(&mut tx).await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let l = liste_importee(&mut tx, ctx, import, true).await?;
        let (retires, gardes): (Vec<&Venu>, Vec<&Venu>) =
            l.venus.iter().partition(|v| v.reste.is_none());
        if retires.is_empty() {
            return Err(Erreur::metier(
                "IMPORT_COMMENCE",
                if gardes.is_empty() {
                    "Cette liste est déjà annulée : aucun de ses élèves n'est plus inscrit."
                } else {
                    "Tous les élèves de cette liste ont déjà un paiement, des notes, des absences ou un départ : elle ne s'annule plus."
                },
            ));
        }
        let ids: Vec<Uuid> = retires.iter().map(|v| v.inscription).collect();
        annulation::effacer(&mut tx, ctx, &ids).await?;
        // La fiche née avec la liste, si rien d'autre n'y tient.
        let fiches: Vec<Uuid> = retires
            .iter()
            .filter(|v| v.nouveau)
            .map(|v| v.eleve)
            .collect();
        sqlx::query!(
            "UPDATE eleve e SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE e.id = ANY($1) AND e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL
                AND NOT EXISTS (SELECT 1 FROM inscription i
                                 WHERE i.eleve_id = e.id AND i.deleted_at IS NULL)
                AND NOT EXISTS (SELECT 1 FROM eleve f WHERE f.fusionnee_dans_id = e.id)
                AND NOT EXISTS (SELECT 1 FROM rattachement_compte r
                                 WHERE r.eleve_id = e.id AND r.deleted_at IS NULL)",
            &fiches,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        for c in retires
            .iter()
            .filter_map(|v| v.classe)
            .collect::<BTreeSet<_>>()
        {
            super::recalculer_suffixes(&mut tx, ctx, c).await?;
        }
        let r = ImportAnnule {
            retires: retires.len(),
            gardes: gardes.iter().map(|v| v.nom_affiche.clone()).collect(),
        };
        tx.commit().await?;
        Ok(r)
    })
    .await
}
