//! Import des élèves depuis le fichier de l'école (SERVICES.md S4 ; Q5, D-009, D-027 ;
//! référence P7, `data/imports.py`).
//!
//! Deux temps, le même fichier envoyé deux fois : [`controler_import`] lit et juge sans rien
//! écrire ; [`importer_eleves`] relit et rejuge le fichier reçu (c'est lui qui fait foi), puis
//! écrit les lignes sans erreur, en une transaction, chaque ligne sous un point de reprise.

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{Data, Reader, open_workbook_auto_from_rs};
use domaine::enums::LienTutelle;
use domaine::id::{AnneeScolaireId, ClasseId, InscriptionId, TuteurId};
use domaine::import::{Connus, LigneLue, NiveauConnu, Rapport, analyser, couper_nom};
use domaine::scolarite::verifier_naissance;
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Telephone;
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, inscrire_dans, verifier as verifier_eleve,
};
use super::repartition::placer_plusieurs_dans;
use super::tuteurs::{
    DemandeTutelle, FicheTuteur, creer_tuteur_dans, rattacher_tuteur_dans,
    verifier as verifier_tuteur,
};
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::{Erreur, Famille, rejouer};

/// Au-delà, ce n'est pas une liste d'élèves (comme la référence).
pub const TAILLE_MAX: usize = 5 * 1024 * 1024;

/// Le fichier, et pour quelle année.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeImport {
    pub annee: AnneeScolaireId,
    pub nom_fichier: String,
    pub contenu: Vec<u8>,
    /// Pour les lignes sans niveau (un fichier par classe).
    pub niveau_par_defaut: Option<String>,
}

fn illisible(message: &'static str) -> Erreur {
    Erreur::validation("FICHIER_ILLISIBLE", message)
}

// --- Lire le fichier -----------------------------------------------------------------

/// Les en-têtes et les lignes du fichier, Excel (xlsx, xls, ods : reconnus à leur contenu, pas
/// à leur nom) ou CSV. Les lignes vides sont sautées.
pub fn lire_fichier(nom: &str, contenu: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>), Erreur> {
    if contenu.len() > TAILLE_MAX {
        return Err(Erreur::validation(
            "FICHIER_TROP_GROS",
            "Ce fichier dépasse 5 Mo : il ne ressemble pas à une liste d'élèves.",
        ));
    }
    let classeur =
        contenu.starts_with(b"PK\x03\x04") || contenu.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]);
    let nom = nom.to_lowercase();
    let mut lignes = if classeur {
        lire_classeur(contenu)?
    } else if [".xlsx", ".xlsm", ".xls", ".xlsb", ".ods"]
        .iter()
        .any(|e| nom.ends_with(e))
    {
        return Err(illisible(
            "Ce fichier Excel n'a pas pu être ouvert. L'enregistrer au format « .xlsx » ou « CSV », puis réessayer.",
        ));
    } else {
        lire_csv(contenu)?
    };
    lignes.retain(|l| l.iter().any(|c| !c.trim().is_empty()));
    if lignes.is_empty() {
        return Err(Erreur::validation("FICHIER_VIDE", "Ce fichier est vide."));
    }
    let entetes = lignes.remove(0);
    Ok((entetes, lignes))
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

fn lire_classeur(contenu: &[u8]) -> Result<Vec<Vec<String>>, Erreur> {
    let ouvrir = || {
        illisible(
            "Ce fichier Excel n'a pas pu être ouvert. L'enregistrer au format « .xlsx » ou « CSV », puis réessayer.",
        )
    };
    let mut classeur =
        open_workbook_auto_from_rs(Cursor::new(contenu.to_vec())).map_err(|_| ouvrir())?;
    let feuille = classeur
        .worksheet_range_at(0)
        .ok_or_else(|| Erreur::validation("FICHIER_VIDE", "Ce fichier est vide."))?
        .map_err(|_| ouvrir())?;
    Ok(feuille
        .rows()
        .map(|r| r.iter().map(cellule).collect())
        .collect())
}

fn lire_csv(contenu: &[u8]) -> Result<Vec<Vec<String>>, Erreur> {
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
    // Excel en français écrit des points-virgules ; ailleurs, des virgules.
    let premiere = texte.lines().next().unwrap_or_default();
    let separateur = if premiere.matches(';').count() >= premiere.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut lecteur = csv::ReaderBuilder::new()
        .delimiter(separateur)
        .has_headers(false)
        .flexible(true)
        .from_reader(texte.as_bytes());
    lecteur
        .records()
        .map(|r| {
            r.map(|r| r.iter().map(str::to_owned).collect())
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
    let niveaux = sqlx::query!(
        r#"SELECT n.code,
                  EXISTS (SELECT 1 FROM ecole_cycle ec
                           WHERE ec.ecole_id = $1 AND ec.cycle_id = n.cycle_id
                             AND ec.deleted_at IS NULL) AS "propose!",
                  coalesce(array_agg(s.code ORDER BY s.code) FILTER (WHERE s.id IS NOT NULL),
                           '{}') AS "series!"
             FROM niveau n
             LEFT JOIN niveau_serie ns ON ns.niveau_id = n.id AND ns.deleted_at IS NULL
             LEFT JOIN serie s ON s.id = ns.serie_id AND s.actif AND s.deleted_at IS NULL
            WHERE n.actif AND n.deleted_at IS NULL
            GROUP BY n.id, n.code"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| NiveauConnu {
        code: r.code,
        propose: r.propose,
        series: r.series.into_iter().collect(),
    })
    .collect();
    let classes = sqlx::query_scalar!(
        "SELECT nom FROM classe WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL",
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(Connus { niveaux, classes })
}

fn cle_eleve(l: &LigneLue) -> String {
    cle_de_comparaison(&format!("{} {}", l.nom, l.prenom))
}

/// Lit et juge, dans la transaction donnée : analyse du fichier, puis ce que seule la base
/// sait (élève déjà inscrit cette année, téléphone d'un tuteur).
async fn juger(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeImport,
    entetes: &[String],
    lignes: &[Vec<String>],
) -> Result<Rapport, Erreur> {
    annee_ouverte(cx, ctx, d.annee.0).await?;
    let connus = connus(cx, ctx, d.annee).await?;
    let aujourdhui = OffsetDateTime::now_utc().date();
    let mut rapport = analyser(
        entetes,
        lignes,
        &connus,
        d.niveau_par_defaut.as_deref(),
        aujourdhui,
    );
    if !rapport.colonnes.a(domaine::import::Champ::Nom)
        || !rapport.colonnes.a(domaine::import::Champ::Prenom)
    {
        return Err(Erreur::validation(
            "COLONNES_ESSENTIELLES",
            "Ni « nom » ni « prénom » trouvés en première ligne : ce fichier ne ressemble pas à une liste d'élèves.",
        ));
    }

    // Les élèves déjà inscrits cette année : relancer le même fichier n'inscrit personne deux
    // fois **[HYPOTHÈSE]**.
    let mut inscrits: BTreeMap<String, Vec<Option<Date>>> = BTreeMap::new();
    for r in sqlx::query!(
        "SELECT e.nom_recherche, e.date_naissance FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
            AND i.deleted_at IS NULL",
        ctx.ecole_id.0,
        d.annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        inscrits
            .entry(r.nom_recherche)
            .or_default()
            .push(r.date_naissance);
    }
    for l in &mut rapport.lignes {
        if let Some(dates) = inscrits.get(&cle_eleve(l)) {
            if l.date_naissance.is_some() && dates.contains(&l.date_naissance) {
                l.erreur(
                    "DEJA_INSCRIT",
                    "déjà inscrit cette année (même nom, prénom et date de naissance)",
                );
            } else if l.date_naissance.is_none() || dates.contains(&None) {
                l.avertir(
                    "HOMONYME_DEJA_INSCRIT",
                    "un élève du même nom est déjà inscrit cette année : vérifier que ce n'est pas lui",
                );
            }
        }
        if let Err(refus) = verifier_naissance(l.date_naissance, aujourdhui) {
            l.erreur(refus.code, refus.message);
        }
        if let Some(t) = &l.telephone
            && Telephone::nouveau(t).is_err()
        {
            l.avertir(
                "TELEPHONE_ILLISIBLE",
                format!("téléphone illisible : « {t} » (le tuteur est créé sans)"),
            );
            l.telephone = None;
        }
    }
    Ok(rapport)
}

/// Lit le fichier et dit ce qu'il vaut, sans rien écrire — `eleve.gerer`.
pub async fn controler_import(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeImport,
) -> Result<Rapport, Erreur> {
    let (entetes, lignes) = lire_fichier(&d.nom_fichier, &d.contenu)?;
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
    let rapport = juger(&mut tx, ctx, d, &entetes, &lignes).await?;
    tx.rollback().await?;
    Ok(rapport)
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
}

/// Ce qu'une ligne appelle de l'attention après l'import.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MessageLigne {
    pub numero: usize,
    pub code: String,
    pub message: String,
}

/// Ce que l'import a écrit, et ce qu'il a laissé.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ResultatImport {
    pub inscrits: Vec<LigneInscrite>,
    /// Lignes en erreur au contrôle, ou refusées à l'écriture.
    pub ignorees: usize,
    pub messages: Vec<MessageLigne>,
}

impl ResultatImport {
    fn dire(&mut self, numero: usize, code: &str, message: impl Into<String>) {
        self.messages.push(MessageLigne {
            numero,
            code: code.to_owned(),
            message: message.into(),
        });
    }

    pub fn places(&self) -> usize {
        self.inscrits.iter().filter(|l| l.classe.is_some()).count()
    }
}

/// Le tuteur d'une ligne : la fiche de l'école qui a le même nom **et** le même téléphone
/// (créée plus tôt dans ce même import, ou déjà là), sinon une nouvelle. Sans téléphone, deux
/// homonymes ne sont jamais confondus : nouvelle fiche **[HYPOTHÈSE]**.
async fn tuteur_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    l: &LigneLue,
) -> Result<Option<TuteurId>, Erreur> {
    let Some(complet) = &l.tuteur else {
        return Ok(None);
    };
    let telephone = l
        .telephone
        .as_deref()
        .and_then(|t| Telephone::nouveau(t).ok())
        .map(|t| t.as_str().to_owned());
    if let Some(t) = &telephone {
        let cle = cle_de_comparaison(complet);
        let existant = sqlx::query!(
            "SELECT id, nom, prenom FROM tuteur
              WHERE ecole_id = $1 AND telephone = $2 AND deleted_at IS NULL ORDER BY id",
            ctx.ecole_id.0,
            t
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .find(|r| cle_de_comparaison(&format!("{} {}", r.prenom, r.nom)) == cle);
        if let Some(r) = existant {
            return Ok(Some(TuteurId(r.id)));
        }
    }
    let (nom, prenom) = couper_nom(complet);
    let v = verifier_tuteur(&FicheTuteur {
        nom,
        prenom,
        telephone,
        profession: None,
    })?;
    Ok(Some(creer_tuteur_dans(cx, ctx, &v).await?))
}

/// Une ligne : l'élève, son inscription, son tuteur. Rend l'inscription et ce qu'il y a à dire.
async fn ecrire_ligne(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeImport,
    date_entree: Option<Date>,
    lien: LienTutelle,
    l: &LigneLue,
) -> Result<(LigneInscrite, Vec<(String, String)>), Erreur> {
    let etat_civil = EtatCivil {
        nom: l.nom.clone(),
        prenom: l.prenom.clone(),
        sexe: l
            .sexe
            .ok_or_else(|| Erreur::validation("SEXE_MANQUANT", "sexe manquant"))?,
        date_naissance: l.date_naissance,
        lieu_naissance: l.lieu_naissance.clone(),
        nom_pere: None,
        nom_mere: None,
    };
    let v = verifier_eleve(&etat_civil)?;
    let demande = DemandeInscription {
        annee: d.annee,
        eleve: EleveAInscrire::Nouveau(etat_civil),
        niveau: l.niveau.clone().unwrap_or_default(),
        serie: l.serie.clone(),
        date_entree,
        redoublant: l.redoublant,
    };
    let inscrit = inscrire_dans(cx, ctx, &demande, Some(&v)).await?;
    // Les avertissements du contrôle d'abord, puis ceux de l'inscription (la date manquante
    // est déjà dite par le contrôle).
    let mut dire: Vec<(String, String)> = l
        .avertissements
        .iter()
        .map(|a| (a.code.to_owned(), a.message.clone()))
        .chain(
            inscrit
                .avertissements
                .iter()
                .filter(|a| a.code != "DATE_NAISSANCE_MANQUANTE")
                .map(|a| (a.code.to_owned(), a.message.clone())),
        )
        .collect();
    match tuteur_de(cx, ctx, l).await? {
        Some(id) => {
            rattacher_tuteur_dans(
                cx,
                ctx,
                &DemandeTutelle {
                    inscription: inscrit.inscription,
                    tuteur: id,
                    lien,
                    contact_principal: true,
                    acces_portail: None,
                },
            )
            .await?;
        }
        None => dire.push((
            "SANS_TUTEUR".into(),
            "inscrit sans tuteur : en rattacher un avant de le placer en classe".into(),
        )),
    }
    Ok((
        LigneInscrite {
            numero: l.numero,
            inscription: inscrit.inscription,
            matricule: inscrit.matricule,
            classe: None,
        },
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
    let (entetes, lignes) = lire_fichier(&d.nom_fichier, &d.contenu)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let droits = droits::de(&mut tx, ctx).await?;
        droits.exiger("eleve.gerer")?;
        let peut_placer = droits.exiger("repartition.gerer").is_ok();
        // Deux imports de la même année passent l'un après l'autre : le second voit les
        // élèves du premier comme déjà inscrits, au lieu de les inscrire une seconde fois.
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended('import_eleves:' || $1::uuid::text, 0))",
            d.annee.0
        )
        .execute(&mut *tx)
        .await?;
        let rapport = juger(&mut tx, ctx, d, &entetes, &lignes).await?;
        let lien = rapport.colonnes.lien_tuteur.unwrap_or(LienTutelle::Tuteur);
        let mut r = ResultatImport::default();
        let mut a_placer: Vec<(usize, InscriptionId, String)> = Vec::new();

        for l in &rapport.lignes {
            if !l.importable() {
                r.ignorees += 1;
                for e in &l.erreurs {
                    r.dire(l.numero, e.code, format!("non importée : {}", e.message));
                }
                continue;
            }
            sqlx::query("SAVEPOINT ligne").execute(&mut *tx).await?;
            match ecrire_ligne(&mut tx, ctx, d, date_entree, lien, l).await {
                Ok((inscrite, dire)) => {
                    sqlx::query("RELEASE SAVEPOINT ligne")
                        .execute(&mut *tx)
                        .await?;
                    for (code, message) in dire {
                        r.dire(l.numero, &code, message);
                    }
                    if let Some(c) = &l.classe {
                        a_placer.push((l.numero, inscrite.inscription, c.clone()));
                    }
                    r.inscrits.push(inscrite);
                }
                Err(e) if e.famille() == Famille::Technique => return Err(e),
                Err(e) => {
                    sqlx::query("ROLLBACK TO SAVEPOINT ligne")
                        .execute(&mut *tx)
                        .await?;
                    r.ignorees += 1;
                    r.dire(
                        l.numero,
                        e.code(),
                        format!("non importée : {}", e.message_utilisateur()),
                    );
                }
            }
        }

        // Les placements, en une fois, avec les règles de la répartition.
        if !a_placer.is_empty() {
            if peut_placer {
                let classes: BTreeMap<String, Uuid> = sqlx::query!(
                    "SELECT id, nom FROM classe
                      WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL",
                    ctx.ecole_id.0,
                    d.annee.0
                )
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|c| (c.nom, c.id))
                .collect();
                let demandes: Vec<(InscriptionId, ClasseId)> = a_placer
                    .iter()
                    .filter_map(|(_, i, c)| classes.get(c).map(|id| (*i, ClasseId(*id))))
                    .collect();
                let bilan = placer_plusieurs_dans(&mut tx, ctx, &demandes).await?;
                for (numero, i, classe) in &a_placer {
                    if bilan.places.contains(i) {
                        if let Some(l) = r.inscrits.iter_mut().find(|l| l.inscription == *i) {
                            l.classe = Some(classe.clone());
                        }
                    } else if let Some(refus) = bilan.refus.iter().find(|x| x.inscription == *i) {
                        r.dire(
                            *numero,
                            refus.code,
                            format!("inscrit, mais pas placé en {classe} : {}", refus.message),
                        );
                    }
                }
                for a in bilan.avertissements {
                    r.dire(0, a.code, a.message);
                }
            } else {
                for (numero, _, classe) in &a_placer {
                    r.dire(
                        *numero,
                        "PLACEMENT_NON_AUTORISE",
                        format!("inscrit, mais pas placé en {classe} : la répartition demande le droit de répartir"),
                    );
                }
            }
        }
        tx.commit().await?;
        Ok(r)
    })
    .await
}
