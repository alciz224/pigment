//! « Importer une liste » (B48, D-108) : le fichier de l'école — Excel ou CSV, tel qu'elle l'a —
//! se lit, se vérifie élève par élève, se corrige sur place, puis s'inscrit d'un seul geste (Q5,
//! D-027). Rien n'est écrit avant la confirmation ; une liste importée par erreur s'annule tant
//! que rien ne s'est passé. La classe du fichier place l'élève, si la personne répartit (D96).

use std::collections::BTreeMap;

use domaine::enums::{LienTutelle, Sexe};
use domaine::id::ImportListeId;
use domaine::import::{Champ, Connus, LigneLue, Place, Rapport, de_la_classe};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::bulletins::Suite;
use super::moyennes::pluriel;
use super::reinscrire::Arrivee;
use super::{lien_texte, nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::scolarite::annulation::{self, Retenue};
use crate::scolarite::import::{
    DemandeImport, Jugement, ReponseMeme, Reste, Semblable, TAILLE_MAX, annuler_import,
    importer_eleves, juger, liste_importee,
};

const PAR_PAGE: usize = 40;
/// Les listes déjà importées montrées d'abord.
const LISTES: usize = 5;
/// Au-delà, une remarque commune remplace la même phrase sous chaque élève.
const SOUS_CHAQUE_ELEVE: usize = 3;

// --- La page -----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ColonneAttendue {
    pub titre: &'static str,
    pub exemple: &'static str,
    pub obligatoire: bool,
}

const COLONNES: &[(&str, &str, bool)] = &[
    ("Nom", "Bah", true),
    ("Prénom", "Mamadou Aliou", true),
    ("Sexe", "F ou M", true),
    ("Classe", "7ème année A", true),
    ("Date de naissance", "12/05/2015", false),
    ("Lieu de naissance", "Kindia", false),
    ("Père", "Ibrahima Bah", false),
    ("Mère", "Hawa Sow", false),
    ("Tuteur", "Oumar Bah", false),
    ("Téléphone", "622 11 22 33", false),
    ("Redoublant", "oui", false),
];

/// Une liste déjà importée cette année.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ListePassee {
    /// Pour l'annuler (jamais montré).
    pub import: ImportListeId,
    /// « liste 7e.xlsx · feuille CM2 A ».
    pub titre: String,
    /// « 30/12/2026 à 09:12 · BAH Aïssatou ».
    pub detail: String,
    /// « 45 élèves », « 2 élèves sur 45 », « Annulée ».
    pub etat: String,
    pub ton: &'static str,
    pub annulable: bool,
}

/// L'écran avant de choisir un fichier.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranImport {
    pub titre: String,
    pub resume: String,
    pub bloque: Option<String>,
    pub ouvrir: Option<Suite>,
    /// Une autre année est ouverte : dans laquelle entre la liste.
    pub a_savoir: Option<String>,
    pub formats: &'static str,
    /// Les extensions que le choix du fichier propose.
    pub extensions: &'static str,
    /// En octets : un fichier plus gros n'est pas envoyé, et la phrase le dit.
    pub taille_max: usize,
    pub trop_gros: &'static str,
    pub colonnes: Vec<ColonneAttendue>,
    /// Les titres, à coller dans une feuille vide.
    pub titres: String,
    pub listes: Vec<ListePassee>,
    /// « Voir les 12 listes ».
    pub toutes: Option<String>,
    /// Ce qu'une annulation vient de faire.
    pub fait: Option<String>,
}

fn message_d_annee() -> (String, Suite) {
    (
        "Ouvrir l'année scolaire avant d'inscrire des élèves.".into(),
        Suite {
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        },
    )
}

/// L'écran « Importer une liste », avant le fichier — `eleve.gerer`.
pub async fn ecran_import(
    pool: &PgPool,
    ctx: &Contexte,
    toutes: bool,
) -> Result<EcranImport, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("eleve.gerer")?;
    let mut e = EcranImport {
        titre: "Importer une liste".into(),
        resume: "Les élèves d'un fichier Excel, inscrits d'un seul geste".into(),
        bloque: None,
        ouvrir: None,
        a_savoir: None,
        formats: "Excel (.xlsx, .xls), LibreOffice (.ods) ou CSV, jusqu'à 5 Mo",
        extensions: ".xlsx,.xlsm,.xls,.xlsb,.ods,.csv,.txt",
        taille_max: TAILLE_MAX,
        trop_gros: "Ce fichier dépasse 5 Mo : retirer les images, ou n'en garder que la liste des élèves.",
        colonnes: COLONNES
            .iter()
            .map(|(titre, exemple, obligatoire)| ColonneAttendue {
                titre,
                exemple,
                obligatoire: *obligatoire,
            })
            .collect(),
        titres: COLONNES.iter().map(|c| c.0).collect::<Vec<_>>().join("\t"),
        listes: Vec::new(),
        toutes: None,
        fait: None,
    };
    let Some((annee, libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        let (message, suite) = message_d_annee();
        e.bloque = Some(message);
        e.ouvrir = Some(suite);
        return Ok(e);
    };
    e.titre = format!("Importer une liste · {libelle}");
    let cycles = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM ecole_cycle WHERE ecole_id = $1 AND deleted_at IS NULL) AS "x!""#,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !cycles {
        e.bloque = Some("Déclarer les cycles de l'école avant d'inscrire des élèves.".into());
        e.ouvrir = Some(Suite {
            ecran: "reglages.ecole",
            bouton: "Fiche de l'école",
        });
        return Ok(e);
    }
    if let Some(suivante) = suivante(&mut cx, ctx, annee.0).await? {
        e.a_savoir = Some(format!(
            "La liste entre dans {libelle}. Pour {suivante}, les élèves se réinscrivent sans fichier."
        ));
    }
    let (listes, total) = listes(&mut cx, ctx, annee.0, toutes).await?;
    if total > listes.len() {
        e.toutes = Some(format!("Voir les {} listes", nombre(total as i64)));
    }
    e.listes = listes;
    Ok(e)
}

/// L'année suivante, si elle est déjà ouverte.
async fn suivante(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Option<String>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL AND s.statut <> 'cloturee'
            AND s.date_debut > (SELECT date_debut FROM annee_scolaire WHERE id = $2)
          ORDER BY s.date_debut LIMIT 1",
        ctx.ecole_id.0,
        annee
    )
    .fetch_optional(cx)
    .await?)
}

/// Les listes importées cette année, la dernière d'abord, et combien il y en a.
async fn listes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    toutes: bool,
) -> Result<(Vec<ListePassee>, usize), Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT l.id, l.nom_fichier, l.feuille, l.created_at, u.nom AS "nom?", u.prenom AS "prenom?",
                  count(*) OVER () AS "total!"
             FROM import_liste l LEFT JOIN utilisateur u ON u.id = l.modifie_par
            WHERE l.ecole_id = $1 AND l.annee_scolaire_id = $2 AND l.deleted_at IS NULL
            ORDER BY l.created_at DESC, l.id DESC LIMIT $3"#,
        ctx.ecole_id.0,
        annee,
        if toutes { i64::MAX } else { LISTES as i64 }
    )
    .fetch_all(&mut *cx)
    .await?;
    let total = lignes.first().map_or(0, |l| l.total as usize);
    let ids: Vec<Uuid> = lignes.iter().map(|l| l.id).collect();
    let mut venus: BTreeMap<Uuid, (usize, Vec<Uuid>, bool)> = BTreeMap::new();
    let mut presents = Vec::new();
    for v in sqlx::query!(
        r#"SELECT x.import_liste_id, i.id, (i.deleted_at IS NULL) AS "la!",
                  (i.statut = 'inscrit') AS "inscrit!"
             FROM import_liste_eleve x JOIN inscription i ON i.id = x.inscription_id
            WHERE x.import_liste_id = ANY($1)"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let l = venus.entry(v.import_liste_id).or_default();
        l.0 += 1;
        if v.la {
            l.1.push(v.id);
            if v.inscrit {
                presents.push((v.id, v.import_liste_id));
            }
        }
    }
    let ids: Vec<Uuid> = presents.iter().map(|p| p.0).collect();
    let retenues = annulation::retenues(cx, &ids).await?;
    for (_, liste) in presents.iter().filter(|p| !retenues.contains_key(&p.0)) {
        if let Some(l) = venus.get_mut(liste) {
            l.2 = true;
        }
    }
    let v = lignes
        .into_iter()
        .map(|l| {
            let (tous, la, annulable) = venus.remove(&l.id).unwrap_or_default();
            let auteur = l.nom.zip(l.prenom).map(|(n, p)| nom_affiche(&n, &p, None));
            ListePassee {
                import: ImportListeId(l.id),
                titre: titre_de_liste(&l.nom_fichier, l.feuille.as_deref()),
                detail: [
                    Some(format!(
                        "{} à {:02}:{:02}",
                        date_fr(l.created_at.date()),
                        l.created_at.hour(),
                        l.created_at.minute()
                    )),
                    auteur,
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
                etat: match la.len() {
                    0 => "Annulée".into(),
                    n if n == tous => pluriel(n, "élève", "élèves"),
                    n => format!("{} sur {tous}", pluriel(n, "élève", "élèves")),
                },
                ton: if la.is_empty() { "neutre" } else { "bon" },
                annulable,
            }
        })
        .collect();
    Ok((v, total))
}

fn titre_de_liste(fichier: &str, feuille: Option<&str>) -> String {
    match feuille {
        Some(f) => format!("{fichier} · feuille {f}"),
        None => fichier.to_owned(),
    }
}

// --- Le contrôle -------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeImport {
    #[default]
    Tous,
    ACorriger,
    AVerifier,
    Prets,
    /// Déjà inscrits, en double, ou laissés par la personne.
    DeCote,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueImport {
    pub groupe: Option<GroupeImport>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleChoix {
    pub nom: String,
    /// « 45 élèves », « pas une liste d'élèves ».
    pub detail: String,
    pub choisie: bool,
    pub utilisable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ColonneLue {
    pub fichier: String,
    pub sens: &'static str,
}

/// « Dans le fichier → dans l'école. »
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneRepere {
    /// Ce que le fichier dit, à renvoyer tel quel.
    pub repere: String,
    /// « 7ème · A », « Sans classe dans le fichier ».
    pub texte: String,
    /// « 45 élèves ».
    pub nombre: String,
    /// Le choix compris ou fait ; vide : à choisir.
    pub place: Option<Place>,
    pub note: Option<String>,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PlaceChoix {
    pub place: Place,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupePlaces {
    pub titre: String,
    pub choix: Vec<PlaceChoix>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteImport {
    pub groupe: GroupeImport,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

/// Une case de la ligne, à corriger sur place.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CaseImport {
    pub champ: Champ,
    pub libelle: &'static str,
    /// « texte », « sexe » ou « date ».
    pub genre: &'static str,
    pub valeur: String,
    /// C'est elle qui cloche.
    pub faux: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneImport {
    /// Le numéro de la ligne dans le fichier.
    pub ligne: usize,
    pub nom_affiche: String,
    /// « née le 12/05/2015 · CM2 A ».
    pub detail: String,
    /// « Contact : Ibrahima Sow, père, 622 11 22 33 ».
    pub contact: Option<String>,
    pub etat: &'static str,
    pub ton: &'static str,
    pub signaux: Vec<String>,
    pub cases: Vec<CaseImport>,
    /// Les élèves de l'école qui portent ce nom : est-ce l'un d'eux ?
    pub semblables: Vec<Semblable>,
    /// La question est posée ; sinon la ligne est de côté, et peut être un autre enfant.
    pub question: bool,
    pub laissee: bool,
    pub peut_laisser: bool,
}

/// Répondre d'un coup : « ce sont les mêmes ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MemesDUnCoup {
    pub phrase: String,
    pub bouton: &'static str,
    pub reponses: Vec<ReponseMeme>,
}

/// Ce que l'import fera, dit avant.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ConfirmationImport {
    pub titre: String,
    pub a_savoir: Vec<String>,
    pub arrivee: Option<Arrivee>,
    pub bouton: String,
}

/// Le fichier lu et jugé, sans rien écrire.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranControle {
    pub titre: String,
    pub resume: String,
    /// Vide quand le fichier n'a qu'une feuille.
    pub feuilles: Vec<FeuilleChoix>,
    /// Celle qui est lue, à renvoyer.
    pub feuille: Option<String>,
    pub colonnes: Vec<ColonneLue>,
    pub ignorees: Option<String>,
    pub remarques: Vec<String>,
    pub reperes: Vec<LigneRepere>,
    pub places: Vec<GroupePlaces>,
    pub cartes: Vec<CarteImport>,
    pub memes: Option<MemesDUnCoup>,
    pub lignes: Vec<LigneImport>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    /// « 43 élèves à inscrire sur 45 ».
    pub bilan: String,
    /// Vide : personne à inscrire pour l'instant.
    pub confirmation: Option<ConfirmationImport>,
}

/// Une ligne de côté n'est pas une erreur : rien n'est à corriger.
fn de_cote(l: &LigneLue) -> bool {
    l.laissee
        || [
            "DEJA_INSCRIT",
            "PARTI_CETTE_ANNEE",
            "DOUBLON_DANS_LE_FICHIER",
            "REINSCRIPTION_BLOQUEE",
        ]
        .iter()
        .any(|c| l.dit(c))
}

/// Ce qui mérite un regard sur cette ligne-là.
fn a_verifier(code: &str) -> bool {
    matches!(
        code,
        "DATE_ILLISIBLE" | "TELEPHONE_ILLISIBLE" | "DOUBLON_POSSIBLE_DANS_LE_FICHIER"
    )
}

fn groupe_de(l: &LigneLue) -> GroupeImport {
    if de_cote(l) {
        GroupeImport::DeCote
    } else if !l.erreurs.is_empty() {
        GroupeImport::ACorriger
    } else if l.avertissements.iter().any(|a| a_verifier(a.code)) {
        GroupeImport::AVerifier
    } else {
        GroupeImport::Prets
    }
}

fn phrase(t: &str) -> String {
    let mut c = t.chars();
    let mut p: String = c
        .next()
        .map(|p| p.to_uppercase().chain(c).collect())
        .unwrap_or_default();
    if !p.ends_with(['.', '?', '!']) {
        p.push('.');
    }
    p
}

/// Les remarques qui valent pour toute la liste, et les codes qu'elles remplacent sous chaque
/// élève.
fn remarques(j: &Jugement, peut_placer: bool) -> (Vec<String>, Vec<&'static str>) {
    let utiles: Vec<&LigneLue> = j
        .rapport
        .lignes
        .iter()
        .filter(|l| groupe_de(l) != GroupeImport::DeCote)
        .collect();
    let mut v = Vec::new();
    let mut dits = Vec::new();
    let sans_colonne = |c: Champ| !j.rapport.colonnes.a(c);
    let mut n_sexe = 0;
    for l in &utiles {
        n_sexe += usize::from(l.dit("SEXE_MANQUANT"));
    }
    if sans_colonne(Champ::Sexe) && n_sexe > 0 {
        v.push(format!(
            "Pas de colonne « Sexe » : le choisir pour {}, ou l'ajouter au fichier.",
            pluriel(n_sexe, "élève", "élèves")
        ));
        dits.push("SEXE_MANQUANT");
    }
    for (code, un, plusieurs, suite) in [
        (
            "SANS_TUTEUR",
            "élève sans contact",
            "élèves sans contact",
            "inscrits, mais sans classe tant qu'ils n'en ont pas.",
        ),
        (
            "SANS_DATE_DE_NAISSANCE",
            "élève sans date de naissance",
            "élèves sans date de naissance",
            "à compléter avant les examens.",
        ),
        (
            "TUTEUR_SANS_TELEPHONE",
            "contact sans téléphone",
            "contacts sans téléphone",
            "aucun message ne les atteindra.",
        ),
        (
            "TUTEUR_A_NOMMER",
            "numéro sans nom",
            "numéros sans nom",
            "gardés sous « Parent » et le nom de l'élève, à compléter.",
        ),
        (
            "SECOND_TELEPHONE",
            "case avec deux numéros",
            "cases avec deux numéros",
            "le premier est gardé.",
        ),
        (
            "MATRICULE_NON_REPRIS",
            "matricule du fichier",
            "matricules du fichier",
            "pas repris, l'école donne les siens.",
        ),
    ] {
        let n = utiles.iter().filter(|l| l.dit(code)).count();
        if n > SOUS_CHAQUE_ELEVE {
            v.push(format!("{} : {suite}", pluriel(n, un, plusieurs)));
            dits.push(code);
        }
    }
    let avec_classe = utiles.iter().any(|l| l.classe_id.is_some());
    if avec_classe && !peut_placer {
        v.push(
            "Vous ne répartissez pas dans les classes : les élèves seront inscrits à leur niveau, la classe se donnera ensuite."
                .into(),
        );
    }
    if j.connus.classes.is_empty() {
        v.push(
            "Aucune classe n'est encore créée cette année : les élèves seront inscrits à leur niveau."
                .into(),
        );
    }
    (v, dits)
}

fn cases(l: &LigneLue) -> Vec<CaseImport> {
    let case = |champ: Champ, genre, valeur: String, faux| CaseImport {
        champ,
        libelle: champ.libelle(),
        genre,
        valeur,
        faux,
    };
    let texte = |t: &Option<String>| t.clone().unwrap_or_default();
    vec![
        case(Champ::Nom, "texte", l.nom.clone(), l.dit("NOM_MANQUANT")),
        case(
            Champ::Prenom,
            "texte",
            l.prenom.clone(),
            l.dit("PRENOM_MANQUANT"),
        ),
        case(
            Champ::Sexe,
            "sexe",
            l.sexe.map(|s| s.as_str().to_owned()).unwrap_or_default(),
            l.dit("SEXE_MANQUANT") || l.dit("SEXE_ILLISIBLE"),
        ),
        case(
            Champ::DateNaissance,
            "date",
            l.date_naissance.map(|d| d.to_string()).unwrap_or_default(),
            l.dit("DATE_ILLISIBLE")
                || l.dit("DATE_NAISSANCE_FUTURE")
                || l.dit("DATE_NAISSANCE_INVALIDE"),
        ),
        case(Champ::Tuteur, "texte", texte(&l.tuteur), false),
        case(
            Champ::Telephone,
            "texte",
            l.telephone
                .as_deref()
                .map(telephone_affiche)
                .unwrap_or_default(),
            l.dit("TELEPHONE_ILLISIBLE"),
        ),
    ]
}

fn ligne(l: &LigneLue, j: &Jugement, dits: &[&str]) -> LigneImport {
    let groupe = groupe_de(l);
    let fille = l.sexe == Some(Sexe::Feminin);
    let accord = |m: &str| format!("{m}{}", if fille { "e" } else { "" });
    let question = l.dit("DEJA_CONNU") && !l.laissee;
    let (etat, ton) = match groupe {
        GroupeImport::DeCote if l.laissee => ("Laissé de côté", "neutre"),
        GroupeImport::DeCote if l.dit("DEJA_INSCRIT") => ("Déjà inscrit", "neutre"),
        GroupeImport::DeCote if l.dit("PARTI_CETTE_ANNEE") => ("Parti cette année", "neutre"),
        GroupeImport::DeCote if l.dit("REINSCRIPTION_BLOQUEE") => ("Dette à régler", "alerte"),
        GroupeImport::DeCote => ("En double", "neutre"),
        _ if question => ("Déjà connu ?", "attention"),
        GroupeImport::ACorriger if l.erreurs.iter().all(|e| de_la_classe(e.code)) => {
            ("Classe à choisir", "alerte")
        }
        GroupeImport::ACorriger => ("À corriger", "alerte"),
        GroupeImport::AVerifier => ("À vérifier", "attention"),
        _ if l.connu.is_some() => ("Déjà connu", "bon"),
        _ => ("Prêt", "bon"),
    };
    let mut signaux: Vec<String> = Vec::new();
    if !l.laissee {
        for p in l.erreurs.iter().chain(&l.avertissements) {
            // La classe se règle une fois, dans le tableau des classes ; l'état suffit pour le
            // reste de ce qui est de côté.
            let ailleurs = de_la_classe(p.code) || dits.contains(&p.code) || p.code == "DEJA_CONNU";
            let de_trop = groupe == GroupeImport::DeCote
                && !matches!(
                    p.code,
                    "PARTI_CETTE_ANNEE" | "DOUBLON_DANS_LE_FICHIER" | "REINSCRIPTION_BLOQUEE"
                );
            if !ailleurs && !de_trop {
                signaux.push(phrase(&p.message));
            }
        }
    }
    let mut detail = Vec::new();
    detail.push(match (l.sexe, l.date_naissance) {
        (Some(_), Some(d)) => format!("{} le {}", accord("né"), date_fr(d)),
        (None, Some(d)) => format!("né(e) le {}", date_fr(d)),
        (Some(Sexe::Feminin), None) => "fille".into(),
        (Some(Sexe::Masculin), None) => "garçon".into(),
        (None, None) => "sexe à préciser".into(),
    });
    match (&l.classe, &l.niveau) {
        (Some(c), _) => detail.push(c.clone()),
        (None, Some(n)) => detail.push(format!("{}, sans classe", niveau_affiche(&j.connus, n, l))),
        (None, None) if !l.repere.is_empty() => detail.push(l.repere.clone()),
        _ => {}
    }
    if l.redoublant {
        detail.push("redouble".into());
    }
    let contact = l.tuteur.as_ref().map(|t| {
        let mut v = format!("{t}, {}", lien_texte(l.lien.unwrap_or(LienTutelle::Tuteur)));
        if let Some(n) = &l.telephone {
            v.push_str(&format!(
                " · {}",
                telephone_affiche(n).replace(' ', "\u{a0}")
            ));
        }
        v
    });
    LigneImport {
        ligne: l.numero,
        nom_affiche: match nom_affiche(&l.nom, &l.prenom, None).trim() {
            "" => "Sans nom".into(),
            n => n.to_owned(),
        },
        detail: detail.join(" · "),
        contact,
        etat,
        ton,
        signaux,
        cases: if matches!(groupe, GroupeImport::DeCote) {
            Vec::new()
        } else {
            cases(l)
        },
        semblables: if l.laissee {
            Vec::new()
        } else {
            j.semblables.get(&l.numero).cloned().unwrap_or_default()
        },
        question,
        laissee: l.laissee,
        peut_laisser: groupe != GroupeImport::DeCote,
    }
}

fn niveau_affiche(connus: &Connus, code: &str, l: &LigneLue) -> String {
    let Some(n) = connus.niveaux.iter().find(|n| n.code == code) else {
        return code.to_owned();
    };
    match l.serie.as_ref().and_then(|s| n.series.get(s)) {
        Some(s) => format!("{} {s}", n.libelle),
        None => n.libelle.clone(),
    }
}

/// Où peut aller une ligne : les classes de chaque niveau, puis le niveau sans classe.
fn places(connus: &Connus) -> Vec<GroupePlaces> {
    connus
        .niveaux
        .iter()
        .filter(|n| n.propose)
        .map(|n| {
            let mut choix: Vec<PlaceChoix> = connus
                .classes
                .iter()
                .filter(|c| c.niveau == n.code)
                .map(|c| PlaceChoix {
                    place: Place::Classe(c.id),
                    libelle: c.nom.clone(),
                })
                .collect();
            let sans = |serie: Option<(&String, &String)>| PlaceChoix {
                place: Place::Niveau {
                    niveau: n.code.clone(),
                    serie: serie.map(|s| s.0.clone()),
                },
                libelle: match serie {
                    Some((_, s)) => format!("{} {s}, sans classe", n.libelle),
                    None => format!("{}, sans classe", n.libelle),
                },
            };
            if n.series.is_empty() {
                choix.push(sans(None));
            } else {
                choix.extend(n.series.iter().map(|s| sans(Some(s))));
            }
            GroupePlaces {
                titre: n.libelle.clone(),
                choix,
            }
        })
        .collect()
}

fn reperes(r: &Rapport, d: &DemandeImport, connus: &Connus) -> Vec<LigneRepere> {
    r.reperes
        .iter()
        .map(|x| {
            let vide = x.texte.is_empty();
            let choisi = d
                .precisions
                .iter()
                .any(|p| cle_de_comparaison(&p.repere) == cle_de_comparaison(&x.texte));
            // Un niveau que l'école n'a pas n'est pas un choix.
            let place = x.place.clone().filter(|p| match p {
                Place::Classe(_) => true,
                Place::Niveau { niveau, .. } => connus
                    .niveaux
                    .iter()
                    .any(|n| n.code == *niveau && n.propose),
            });
            let note = match x.probleme.as_ref().map(|p| (p.code, &p.message)) {
                Some(("NIVEAU_INCONNU" | "NIVEAU_MANQUANT", _)) => {
                    Some("Classe à choisir dans la liste.".into())
                }
                Some((_, m)) => Some(phrase(m)),
                None if vide && place.is_some() && !choisi => {
                    Some("Comprise d'après le titre ou le nom du fichier.".into())
                }
                None => None,
            };
            LigneRepere {
                texte: if vide {
                    "Sans classe dans le fichier".into()
                } else {
                    x.texte.clone()
                },
                repere: x.texte.clone(),
                nombre: pluriel(x.lignes, "élève", "élèves"),
                ton: match (&place, &x.probleme) {
                    (None, _) => "alerte",
                    (Some(_), Some(_)) => "attention",
                    _ => "bon",
                },
                place,
                note,
            }
        })
        .collect()
}

/// Les questions qui n'ont qu'une réponse possible se règlent ensemble.
fn memes_d_un_coup(j: &Jugement) -> Option<MemesDUnCoup> {
    let reponses: Vec<ReponseMeme> = j
        .rapport
        .lignes
        .iter()
        .filter(|l| l.dit("DEJA_CONNU"))
        .filter_map(|l| match j.semblables.get(&l.numero)?.as_slice() {
            [seul] => Some(ReponseMeme {
                ligne: l.numero,
                eleve: Some(seul.eleve),
            }),
            _ => None,
        })
        .collect();
    (reponses.len() > 1).then(|| MemesDUnCoup {
        phrase: format!(
            "{} un nom que l'école connaît déjà, sans date de naissance pour en être sûr.",
            pluriel(reponses.len(), "élève porte", "élèves portent")
        ),
        bouton: "Ce sont les mêmes",
        reponses,
    })
}

fn confirmation(
    j: &Jugement,
    peut_placer: bool,
    frais: bool,
    le: Date,
) -> Option<ConfirmationImport> {
    let prets: Vec<&LigneLue> = j.rapport.lignes.iter().filter(|l| l.importable()).collect();
    if prets.is_empty() {
        return None;
    }
    let mut a_savoir = Vec::new();
    let connus = prets.iter().filter(|l| l.connu.is_some()).count();
    if connus > 0 {
        a_savoir.push(format!(
            "{} leur fiche et leur matricule.",
            pluriel(
                connus,
                "élève déjà connu garde",
                "élèves déjà connus gardent"
            )
        ));
    }
    // Classe par classe, dans l'ordre des classes.
    let mut par_classe: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sans = 0;
    for l in &prets {
        match &l.classe {
            Some(c) if peut_placer && !l.dit("SANS_TUTEUR") => {
                *par_classe.entry(c).or_default() += 1;
            }
            _ => sans += 1,
        }
    }
    if !par_classe.is_empty() {
        let liste: Vec<String> = par_classe
            .iter()
            .take(8)
            .map(|(c, n)| format!("{c} ({n})"))
            .collect();
        let reste = par_classe.len().saturating_sub(8);
        a_savoir.push(format!(
            "{} : {}{}.",
            pluriel(
                par_classe.values().sum(),
                "élève entre en classe",
                "élèves entrent en classe"
            ),
            liste.join(", "),
            if reste > 0 {
                format!(" et {}", pluriel(reste, "autre", "autres"))
            } else {
                String::new()
            }
        ));
    }
    if sans > 0 {
        a_savoir.push(format!(
            "{} sans classe : elle se choisit ensuite, à la répartition.",
            pluriel(sans, "élève inscrit", "élèves inscrits")
        ));
    }
    a_savoir.push(if frais {
        "Chacun a son matricule, et ses frais obligatoires tout de suite : la famille peut déjà payer."
            .into()
    } else {
        format!(
            "Chacun a son matricule. Aucun tarif obligatoire n'est fixé pour {} : les frais seront à ajouter ensuite.",
            j.libelle
        )
    });
    let attendent = j
        .rapport
        .lignes
        .iter()
        .filter(|l| groupe_de(l) == GroupeImport::ACorriger)
        .count();
    if attendent > 0 {
        a_savoir.push(format!(
            "{} : à corriger, puis à importer de nouveau.",
            pluriel(
                attendent,
                "élève n'est pas dans ce geste",
                "élèves ne sont pas dans ce geste"
            )
        ));
    }
    a_savoir.push("Une erreur ? La liste s'annule tant que rien n'est payé ni noté.".into());
    Some(ConfirmationImport {
        titre: format!(
            "Inscrire {} en {} ?",
            pluriel(prets.len(), "élève", "élèves"),
            j.libelle
        ),
        a_savoir,
        arrivee: (le > j.debut).then(|| Arrivee {
            date: j.debut,
            debut: j.debut,
            fin: j.fin,
            aide: "Le premier jour de l'année, sauf si ces élèves arrivent en cours d'année.",
        }),
        bouton: format!("Inscrire {}", pluriel(prets.len(), "élève", "élèves")),
    })
}

/// Lit le fichier et le montre, avec tout ce qui se corrige sur place. N'écrit rien. —
/// `eleve.gerer`.
pub async fn controler(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeImport,
    vue: &VueImport,
    le: Date,
) -> Result<EcranControle, Erreur> {
    let mut tx = pool.begin().await?;
    let droits = droits::de(&mut tx, ctx).await?;
    droits.exiger("eleve.gerer")?;
    let peut_placer = droits.exiger("repartition.gerer").is_ok();
    let j = juger(&mut tx, ctx, d).await?;
    let frais = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM tarif t JOIN type_frais y ON y.id = t.type_frais_id
                           WHERE t.ecole_id = $1 AND t.annee_scolaire_id = $2 AND t.deleted_at IS NULL
                             AND y.actif AND y.obligatoire AND y.deleted_at IS NULL) AS "x!""#,
        ctx.ecole_id.0,
        j.annee.0
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.rollback().await?;

    let toutes = &j.rapport.lignes;
    let (remarques, dits) = remarques(&j, peut_placer);
    let combien = |g: GroupeImport| {
        toutes
            .iter()
            .filter(|l| g == GroupeImport::Tous || groupe_de(l) == g)
            .count()
    };
    let mut groupe = vue.groupe.unwrap_or_default();
    // Une carte vidée disparaît : on revient à toute la liste.
    if combien(groupe) == 0 {
        groupe = GroupeImport::Tous;
    }
    let cartes = [
        (GroupeImport::Tous, "Lus", "dans le fichier", "neutre"),
        (
            GroupeImport::ACorriger,
            "À corriger",
            "sur place, ou plus tard",
            "alerte",
        ),
        (
            GroupeImport::AVerifier,
            "À vérifier",
            "inscrits tels quels",
            "attention",
        ),
        (GroupeImport::Prets, "Prêts", "rien à faire", "bon"),
        (
            GroupeImport::DeCote,
            "De côté",
            "déjà inscrits, laissés",
            "neutre",
        ),
    ]
    .into_iter()
    .filter_map(|(g, titre, detail, ton)| {
        let n = combien(g);
        (n > 0 || matches!(g, GroupeImport::Tous | GroupeImport::Prets)).then(|| CarteImport {
            groupe: g,
            titre,
            nombre: nombre(n as i64),
            detail,
            ton: if n == 0 { "neutre" } else { ton },
            actif: g == groupe,
        })
    })
    .collect();
    let texte = cle_de_comparaison(vue.texte.as_deref().unwrap_or_default());
    let mut choisies: Vec<&LigneLue> = toutes
        .iter()
        .filter(|l| groupe == GroupeImport::Tous || groupe_de(l) == groupe)
        .filter(|l| {
            texte.is_empty()
                || cle_de_comparaison(&format!("{} {} {}", l.nom, l.prenom, l.nom)).contains(&texte)
        })
        .collect();
    // Ce qui attend la personne d'abord, puis l'ordre du fichier.
    choisies.sort_by_key(|l| {
        let rang = match groupe_de(l) {
            GroupeImport::ACorriger => 0,
            GroupeImport::AVerifier => 1,
            GroupeImport::Prets | GroupeImport::Tous => 2,
            GroupeImport::DeCote => 3,
        };
        (rang, l.numero)
    });
    let pages = choisies.len().div_ceil(PAR_PAGE).max(1);
    let page = vue.page.unwrap_or(1).clamp(1, pages);
    let prets = toutes.iter().filter(|l| l.importable()).count();
    let feuille = &j.feuilles[j.feuille];
    Ok(EcranControle {
        titre: d.nom_fichier.trim().to_owned(),
        resume: format!(
            "{} pour {}",
            pluriel(toutes.len(), "élève lu", "élèves lus"),
            j.libelle
        ),
        feuilles: if j.feuilles.len() > 1 {
            j.feuilles
                .iter()
                .enumerate()
                .map(|(i, f)| FeuilleChoix {
                    nom: f.nom.clone().unwrap_or_default(),
                    detail: match f.eleves {
                        Some(n) => pluriel(n, "élève", "élèves"),
                        None => "pas une liste d'élèves".into(),
                    },
                    choisie: i == j.feuille,
                    utilisable: f.eleves.is_some_and(|n| n > 0),
                })
                .collect()
        } else {
            Vec::new()
        },
        feuille: feuille.nom.clone(),
        colonnes: j
            .rapport
            .colonnes
            .reconnues
            .iter()
            .map(|(fichier, champ)| ColonneLue {
                fichier: fichier.clone(),
                sens: champ.libelle(),
            })
            .collect(),
        ignorees: (!j.rapport.colonnes.ignorees.is_empty())
            .then(|| j.rapport.colonnes.ignorees.join(", ")),
        remarques,
        reperes: reperes(&j.rapport, d, &j.connus),
        places: places(&j.connus),
        cartes,
        memes: memes_d_un_coup(&j),
        lignes: choisies
            .iter()
            .skip((page - 1) * PAR_PAGE)
            .take(PAR_PAGE)
            .map(|l| ligne(l, &j, &dits))
            .collect(),
        compte: if choisies.len() == toutes.len() {
            pluriel(toutes.len(), "élève", "élèves")
        } else {
            format!(
                "{} sur {}",
                nombre(choisies.len() as i64),
                pluriel(toutes.len(), "élève", "élèves")
            )
        },
        page,
        pages,
        vide: choisies.is_empty().then(|| {
            if toutes.is_empty() {
                "Aucun élève sous les titres des colonnes."
            } else {
                "Aucun élève à ce nom dans cette liste."
            }
            .into()
        }),
        filtre: groupe != GroupeImport::Tous || !texte.is_empty(),
        bilan: if prets == 0 {
            "Personne à inscrire pour l'instant".into()
        } else {
            format!(
                "{} sur {}",
                pluriel(prets, "élève à inscrire", "élèves à inscrire"),
                nombre(toutes.len() as i64)
            )
        },
        confirmation: confirmation(&j, peut_placer, frais, le),
    })
}

// --- Inscrire ----------------------------------------------------------------------------------

/// Ce que l'import a fait, et la suite.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ImportFait {
    pub titre: String,
    /// « liste.xlsx · feuille CM2 A ».
    pub liste: String,
    pub details: Vec<String>,
    /// Les lignes refusées au dernier moment, et ce qui n'a pas pu se placer.
    pub refus: Vec<String>,
    /// « 3 lignes attendent encore une correction. »
    pub reste: Option<String>,
    pub suites: Vec<Suite>,
    /// La feuille d'après, quand le fichier en a plusieurs.
    pub feuille_suivante: Option<String>,
}

/// Inscrit les élèves prêts — `eleve.gerer` ; les place avec `repartition.gerer`.
pub async fn enregistrer(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeImport,
    date_entree: Option<Date>,
) -> Result<ImportFait, Erreur> {
    let r = importer_eleves(pool, ctx, d, date_entree).await?;
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    let mut tx = pool.begin().await?;
    let j = juger(&mut tx, ctx, d).await?;
    tx.rollback().await?;

    let (n, places) = (r.inscrits.len(), r.places());
    let connus = r.inscrits.iter().filter(|i| i.connu).count();
    let mut details = Vec::new();
    if places == n {
        details.push("Tous sont dans leur classe.".into());
    } else {
        if places > 0 {
            details.push(format!(
                "{} dans leur classe.",
                pluriel(places, "élève est", "élèves sont")
            ));
        }
        details.push(format!(
            "{} encore sans classe.",
            pluriel(n - places, "élève est", "élèves sont")
        ));
    }
    if connus > 0 {
        details.push(format!(
            "{} fiche et leur matricule.",
            pluriel(
                connus,
                "élève déjà connu a gardé sa",
                "élèves déjà connus ont gardé leur"
            )
        ));
    }
    if r.frais > 0 {
        details.push(format!(
            "{} à payer.",
            pluriel(r.frais as usize, "frais", "frais")
        ));
    }
    // Déjà dit au contrôle : seul ce qui arrive à l'écriture est nouveau.
    let inscrits: std::collections::BTreeSet<usize> = r.inscrits.iter().map(|i| i.numero).collect();
    let attendus = |code: &str| {
        matches!(
            code,
            "PLACEMENT_NON_AUTORISE" | "CONTACT_PRINCIPAL_MANQUANT"
        ) || a_verifier(code)
            || de_la_classe(code)
            || code.starts_with("SANS_")
            || code.starts_with("TUTEUR_")
            || matches!(code, "SECOND_TELEPHONE" | "MATRICULE_NON_REPRIS")
    };
    let reste: Vec<&LigneLue> = j
        .rapport
        .lignes
        .iter()
        .filter(|l| groupe_de(l) == GroupeImport::ACorriger)
        .collect();
    let refus: Vec<String> = r
        .messages
        .iter()
        .filter(|m| {
            if m.numero == 0 {
                return true;
            }
            if inscrits.contains(&m.numero) {
                return !attendus(&m.code);
            }
            // Refusée à l'écriture alors que le contrôle la donnait prête.
            j.rapport
                .lignes
                .iter()
                .any(|l| l.numero == m.numero && l.importable())
        })
        .map(|m| match m.numero {
            0 => m.message.clone(),
            n => format!("Ligne {n}, {} : {}", m.nom, m.message),
        })
        .collect();
    if r.inscrits.is_empty() {
        return Err(Erreur::metier(
            "RIEN_A_IMPORTER",
            match refus.first() {
                Some(m) => format!("Aucun élève n'est inscrit. {m}"),
                None => "Aucun élève de cette liste ne peut être inscrit maintenant : elle a changé entre-temps.".into(),
            },
        ));
    }
    let mut suites = Vec::new();
    if places < n && droits.exiger("repartition.gerer").is_ok() {
        suites.push(Suite {
            ecran: "eleves.classes",
            bouton: "Répartir dans les classes",
        });
    }
    if suites.is_empty() {
        suites.push(Suite {
            ecran: "eleves.trouver",
            bouton: "Voir les élèves",
        });
    }
    Ok(ImportFait {
        titre: format!(
            "{} en {}.",
            pluriel(n, "élève inscrit", "élèves inscrits"),
            j.libelle
        ),
        liste: titre_de_liste(d.nom_fichier.trim(), j.feuilles[j.feuille].nom.as_deref()),
        details,
        refus,
        reste: (!reste.is_empty()).then(|| {
            format!(
                "{} encore une correction.",
                pluriel(reste.len(), "élève attend", "élèves attendent")
            )
        }),
        suites,
        feuille_suivante: j
            .feuilles
            .iter()
            .skip(j.feuille + 1)
            .find(|f| f.eleves.is_some_and(|n| n > 0))
            .and_then(|f| f.nom.clone()),
    })
}

// --- Revenir en arrière ------------------------------------------------------------------------

/// Ce que l'annulation fera, dit avant.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ApercuAnnulation {
    pub titre: String,
    pub a_savoir: Vec<String>,
    /// Vide : plus rien à annuler.
    pub bouton: Option<String>,
}

/// Dit ce que retirerait l'annulation d'une liste — `eleve.gerer`.
pub async fn apercu_annulation(
    pool: &PgPool,
    ctx: &Contexte,
    import: ImportListeId,
) -> Result<ApercuAnnulation, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("eleve.gerer")?;
    let l = liste_importee(&mut cx, ctx, import, false).await?;
    let libelle = sqlx::query_scalar!(
        "SELECT a.libelle FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $1",
        l.annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let retires = l.venus.iter().filter(|v| v.reste.is_none()).count();
    let mut a_savoir = Vec::new();
    if retires > 0 {
        a_savoir.push(format!(
            "{} de {libelle}, avec leurs frais et leurs contacts.",
            pluriel(retires, "élève est retiré", "élèves sont retirés")
        ));
    }
    for (reste, raison) in [
        (Reste::Retenu(Retenue::Payee), "un paiement"),
        (
            Reste::Retenu(Retenue::Commencee),
            "des notes, des absences ou un dossier",
        ),
        (Reste::Parti, "un départ"),
    ] {
        let noms: Vec<&str> = l
            .venus
            .iter()
            .filter(|v| v.reste == Some(reste))
            .map(|v| v.nom_affiche.as_str())
            .collect();
        if noms.is_empty() {
            continue;
        }
        a_savoir.push(format!(
            "{}, avec {raison} : {}.",
            pluriel(noms.len(), "élève reste", "élèves restent"),
            quelques(&noms)
        ));
    }
    if retires > 0 {
        a_savoir.push("Leurs matricules ne resservent pas.".into());
        a_savoir.push("Le fichier corrigé pourra être importé de nouveau.".into());
    }
    Ok(ApercuAnnulation {
        titre: format!(
            "Annuler {} ?",
            titre_de_liste(&l.nom_fichier, l.feuille.as_deref())
        ),
        a_savoir: if a_savoir.is_empty() {
            vec!["Cette liste est déjà annulée : aucun de ses élèves n'est plus inscrit.".into()]
        } else {
            a_savoir
        },
        bouton: (retires > 0).then(|| format!("Retirer {}", pluriel(retires, "élève", "élèves"))),
    })
}

/// « BAH Awa, SOW Ali et 12 autres ».
fn quelques(noms: &[&str]) -> String {
    const MONTRES: usize = 5;
    if noms.len() <= MONTRES + 1 {
        noms.join(", ")
    } else {
        format!(
            "{} et {} autres",
            noms[..MONTRES].join(", "),
            noms.len() - MONTRES
        )
    }
}

/// Annule une liste importée et rend l'écran — `eleve.gerer`.
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    import: ImportListeId,
    toutes: bool,
) -> Result<EcranImport, Erreur> {
    let r = annuler_import(pool, ctx, import).await?;
    let mut e = ecran_import(pool, ctx, toutes).await?;
    let gardes: Vec<&str> = r.gardes.iter().map(String::as_str).collect();
    e.fait = Some(format!(
        "{}.{}",
        pluriel(r.retires, "élève retiré", "élèves retirés"),
        if gardes.is_empty() {
            String::new()
        } else {
            format!(
                " {} : {}.",
                if gardes.len() > 1 { "Restent" } else { "Reste" },
                quelques(&gardes)
            )
        }
    ));
    Ok(e)
}
