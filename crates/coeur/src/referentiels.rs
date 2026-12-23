//! Chargement des référentiels nationaux (`referentiels/*.json`, D05, D-013).
//!
//! Le chargement est idempotent : relancé sur une base à jour, il n'écrit rien et ne
//! produit donc aucune ligne de journal. Une ligne n'est récrite que si une de ses
//! valeurs a changé (`IS DISTINCT FROM`), ce qui incrémente sa version. Un code disparu
//! du fichier est **désactivé**, jamais supprimé (D05) ; un lien disparu (niveau ↔ série,
//! rôle ↔ permission) est marqué supprimé (`deleted_at`) et revit s'il réapparaît.
//!
//! Identifiants : UUID v5 de « table:code » (`domaine::id::id_referentiel`), si bien que le
//! cloud et chaque école obtiennent les mêmes sans s'être parlé.

use std::collections::BTreeMap;

use domaine::id::id_referentiel;
use serde::Deserialize;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;

/// Les fichiers embarqués dans l'exécutable : une école hors ligne n'a rien à télécharger.
pub mod fichiers {
    pub const GEOGRAPHIE: &str = include_str!("../../../referentiels/geographie.json");
    pub const PEDAGOGIE: &str = include_str!("../../../referentiels/pedagogie.json");
    pub const TEMPS: &str = include_str!("../../../referentiels/temps.json");
    pub const PERMISSIONS: &str = include_str!("../../../referentiels/permissions.json");
    pub const EVALUATION: &str = include_str!("../../../referentiels/evaluation.json");
    pub const VIE_SCOLAIRE: &str = include_str!("../../../referentiels/vie_scolaire.json");
    pub const FINANCES: &str = include_str!("../../../referentiels/finances.json");
}

// --- Fichiers ---------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct Geographie {
    pub regions: Vec<Region>,
    pub prefectures: Vec<Prefecture>,
    pub communes: Vec<Commune>,
    pub localites: Vec<Localite>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Region {
    pub code: String,
    pub libelle: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Prefecture {
    pub code: String,
    pub libelle: String,
    pub region: String,
    #[serde(rename = "type")]
    pub genre: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Commune {
    pub code: String,
    pub libelle: String,
    pub prefecture: String,
    #[serde(rename = "type")]
    pub genre: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Localite {
    pub code: String,
    pub libelle: String,
    pub commune: String,
    #[serde(rename = "type")]
    pub genre: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pedagogie {
    pub cycles: Vec<Ordonne>,
    pub niveaux: Vec<Niveau>,
    /// « Options » de la référence ; table `serie` ici (DATA_MODEL.md).
    pub options: Vec<Simple>,
    pub niveau_options: Vec<NiveauOption>,
    pub matieres: Vec<Simple>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Simple {
    pub code: String,
    pub libelle: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Ordonne {
    pub code: String,
    pub libelle: String,
    pub ordre: i16,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Niveau {
    pub code: String,
    pub libelle: String,
    pub cycle: String,
    pub ordre: i16,
}
#[derive(Debug, Clone, Deserialize)]
pub struct NiveauOption {
    pub niveau: String,
    pub option: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Temps {
    pub annees: Vec<Simple>,
    pub types_periode: Vec<Simple>,
    pub periodes: Vec<Periode>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Periode {
    pub code: String,
    pub libelle: String,
    pub type_periode: String,
    pub ordre: i16,
}

/// Assiduité (T4) : motifs d'absence (D50).
#[derive(Debug, Clone, Deserialize)]
pub struct VieScolaire {
    pub motifs_absence: Vec<Simple>,
}

/// Finances (T5) : modes de paiement (D65).
#[derive(Debug, Clone, Deserialize)]
pub struct Finances {
    pub modes_paiement: Vec<ModePaiementFichier>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct ModePaiementFichier {
    pub code: String,
    pub libelle: String,
    /// Numéro de transaction exigé (mobile money, virement, chèque).
    pub reference_obligatoire: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Evaluation {
    pub types_evaluation: Vec<Simple>,
    pub mentions: Vec<MentionFichier>,
    /// Un examen national par niveau de fin de cycle (D111).
    pub examens_nationaux: Vec<ExamenNationalFichier>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct ExamenNationalFichier {
    pub code: String,
    pub libelle: String,
    pub niveau: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct MentionFichier {
    pub code: String,
    pub libelle: String,
    /// Pourcentage de la base de notation (D45).
    pub seuil_min: f64,
    pub ordre: i16,
    /// Phrase proposée sur le bulletin, toujours modifiable.
    pub appreciation: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Droits {
    pub roles: Vec<RoleFichier>,
    pub permissions: Vec<PermissionFichier>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct RoleFichier {
    pub code: String,
    /// Absent de `contracts/permissions.json` : voir [`libelle_role`].
    #[serde(default)]
    pub libelle: Option<String>,
    pub portee: String,
    pub portail: String,
    pub mode_acces: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct PermissionFichier {
    pub code: String,
    pub libelle: String,
    pub module: String,
    pub portee: String,
    pub verrouillee: bool,
    pub roles_par_defaut: Vec<String>,
}

/// Le contenu complet d'un chargement. Public pour que les tests chargent une version
/// modifiée.
#[derive(Debug, Clone)]
pub struct Referentiels {
    pub geographie: Geographie,
    pub pedagogie: Pedagogie,
    pub temps: Temps,
    pub droits: Droits,
    pub evaluation: Evaluation,
    pub vie_scolaire: VieScolaire,
    pub finances: Finances,
}

impl Referentiels {
    /// Les fichiers embarqués. Ils sont relus par les tests : une erreur ici est un défaut
    /// de livraison, pas une situation d'exploitation.
    pub fn embarques() -> Result<Self, serde_json::Error> {
        Ok(Self {
            geographie: serde_json::from_str(fichiers::GEOGRAPHIE)?,
            pedagogie: serde_json::from_str(fichiers::PEDAGOGIE)?,
            temps: serde_json::from_str(fichiers::TEMPS)?,
            droits: serde_json::from_str(fichiers::PERMISSIONS)?,
            evaluation: serde_json::from_str(fichiers::EVALUATION)?,
            vie_scolaire: serde_json::from_str(fichiers::VIE_SCOLAIRE)?,
            finances: serde_json::from_str(fichiers::FINANCES)?,
        })
    }
}

/// [ADAPTATION] `contracts/permissions.json` ne donne pas de libellé aux rôles alors que
/// la table l'exige ; on le déduit du code. Un libellé présent dans le fichier l'emporte.
pub fn libelle_role(code: &str) -> String {
    match code {
        "admin_plateforme" => "Administrateur de la plateforme".into(),
        "directeur" => "Directeur".into(),
        "censeur" => "Censeur".into(),
        "secretaire" => "Secrétaire".into(),
        "surveillant" => "Surveillant".into(),
        "administrateur" => "Administrateur".into(),
        "comptable" => "Comptable".into(),
        "enseignant" => "Enseignant".into(),
        "parent" => "Parent".into(),
        "eleve" => "Élève".into(),
        autre => {
            let texte = autre.replace('_', " ");
            let mut c = texte.chars();
            c.next()
                .map(|p| p.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
    }
}

// --- Écriture ---------------------------------------------------------------------

/// Une colonne à écrire : son nom, son type PostgreSQL et ses valeurs, une par ligne.
enum Colonne {
    Uuid(&'static str, Vec<Uuid>),
    Texte(&'static str, Vec<String>),
    Petit(&'static str, Vec<i16>),
    Booleen(&'static str, Vec<bool>),
    Reel(&'static str, Vec<f64>),
}

impl Colonne {
    fn nom(&self) -> &'static str {
        match self {
            Colonne::Uuid(n, _)
            | Colonne::Texte(n, _)
            | Colonne::Petit(n, _)
            | Colonne::Booleen(n, _)
            | Colonne::Reel(n, _) => n,
        }
    }
    fn type_tableau(&self) -> &'static str {
        match self {
            Colonne::Uuid(..) => "uuid[]",
            Colonne::Texte(..) => "text[]",
            Colonne::Petit(..) => "smallint[]",
            Colonne::Booleen(..) => "boolean[]",
            Colonne::Reel(..) => "float8[]",
        }
    }
}

/// Ce qu'un chargement a changé, table par table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bilan {
    pub tables: BTreeMap<&'static str, Compte>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compte {
    pub ajoutees: u64,
    pub modifiees: u64,
    /// Codes désactivés, ou liens marqués supprimés.
    pub retirees: u64,
}

impl Bilan {
    pub fn total(&self) -> Compte {
        self.tables.values().fold(Compte::default(), |a, c| Compte {
            ajoutees: a.ajoutees + c.ajoutees,
            modifiees: a.modifiees + c.modifiees,
            retirees: a.retirees + c.retirees,
        })
    }
    pub fn rien_n_a_change(&self) -> bool {
        self.total() == Compte::default()
    }
}

/// Deux familles de tables : les référentiels à code (désactivés quand ils disparaissent)
/// et les liens (marqués supprimés).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Genre {
    Code,
    Lien,
}

/// Écrit une table entière : insère ce qui manque, récrit ce qui diffère, retire ce qui
/// n'est plus dans le fichier. `table` et les noms de colonnes sont des constantes de ce
/// module, jamais des données reçues.
async fn ecrire(
    cx: &mut PgConnection,
    table: &'static str,
    genre: Genre,
    ids: Vec<Uuid>,
    colonnes: Vec<Colonne>,
) -> Result<Compte, Erreur> {
    let noms: Vec<&str> = colonnes.iter().map(Colonne::nom).collect();
    let liste = noms.join(", ");
    let parametres: Vec<String> = colonnes
        .iter()
        .enumerate()
        .map(|(i, c)| format!("${}::{}", i + 2, c.type_tableau()))
        .collect();
    let mut a_ecrire: Vec<String> = noms.iter().map(|n| format!("{n} = EXCLUDED.{n}")).collect();
    let mut anciens: Vec<String> = noms.iter().map(|n| format!("{table}.{n}")).collect();
    let mut nouveaux: Vec<String> = noms.iter().map(|n| format!("EXCLUDED.{n}")).collect();
    match genre {
        Genre::Code => {
            a_ecrire.push("actif = true".into());
            anciens.push(format!("{table}.actif"));
            nouveaux.push("true".into());
        }
        Genre::Lien => {
            a_ecrire.push("deleted_at = NULL".into());
            anciens.push(format!("{table}.deleted_at IS NULL"));
            nouveaux.push("true".into());
        }
    }
    let sql = format!(
        "INSERT INTO {table} (id, {liste})
         SELECT * FROM unnest($1::uuid[], {params})
         ON CONFLICT (id) DO UPDATE SET {a_ecrire}
         WHERE ({anciens}) IS DISTINCT FROM ({nouveaux})
         RETURNING (xmax = 0) AS ajoutee",
        params = parametres.join(", "),
        a_ecrire = a_ecrire.join(", "),
        anciens = anciens.join(", "),
        nouveaux = nouveaux.join(", "),
    );
    let mut q = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql)).bind(ids.clone());
    for c in colonnes {
        q = match c {
            Colonne::Uuid(_, v) => q.bind(v),
            Colonne::Texte(_, v) => q.bind(v),
            Colonne::Petit(_, v) => q.bind(v),
            Colonne::Booleen(_, v) => q.bind(v),
            Colonne::Reel(_, v) => q.bind(v),
        };
    }
    let ecrites = q.fetch_all(&mut *cx).await?;
    let ajoutees = ecrites.iter().filter(|a| **a).count() as u64;

    let retrait = match genre {
        Genre::Code => format!(
            "UPDATE {table} SET actif = false WHERE actif AND deleted_at IS NULL AND NOT (id = ANY($1))"
        ),
        Genre::Lien => format!(
            "UPDATE {table} SET deleted_at = now() WHERE deleted_at IS NULL AND NOT (id = ANY($1))"
        ),
    };
    let retirees = sqlx::query(sqlx::AssertSqlSafe(retrait))
        .bind(ids)
        .execute(&mut *cx)
        .await?
        .rows_affected();

    Ok(Compte {
        ajoutees,
        modifiees: ecrites.len() as u64 - ajoutees,
        retirees,
    })
}

fn ref_id(table: &str, code: &str) -> Uuid {
    id_referentiel(table, code)
}

fn lien_id(table: &str, a: &str, b: &str) -> Uuid {
    id_referentiel(table, &format!("{a}/{b}"))
}

/// Charge les référentiels dans une transaction : tout ou rien.
pub async fn charger(cx: &mut PgConnection, r: &Referentiels) -> Result<Bilan, Erreur> {
    let mut tx = sqlx::Connection::begin(&mut *cx).await?;
    let bilan = charger_dans(&mut tx, r).await?;
    tx.commit().await?;
    tracing::info!(?bilan, "référentiels nationaux chargés");
    Ok(bilan)
}

/// Charge les fichiers embarqués.
pub async fn charger_embarques(cx: &mut PgConnection) -> Result<Bilan, Erreur> {
    let r = Referentiels::embarques().map_err(Erreur::technique)?;
    charger(cx, &r).await
}

async fn charger_dans(cx: &mut PgConnection, r: &Referentiels) -> Result<Bilan, Erreur> {
    let mut bilan = Bilan::default();
    let g = &r.geographie;
    let p = &r.pedagogie;
    let t = &r.temps;
    let d = &r.droits;
    let e = &r.evaluation;
    let v = &r.vie_scolaire;

    macro_rules! table {
        ($nom:literal, $genre:expr, $ids:expr, [$($col:expr),* $(,)?]) => {
            let compte = ecrire(&mut *cx, $nom, $genre, $ids, vec![$($col),*]).await?;
            bilan.tables.insert($nom, compte);
        };
    }
    fn col<T, U>(v: &[T], f: impl Fn(&T) -> U) -> Vec<U> {
        v.iter().map(f).collect()
    }

    // Parents avant enfants : les clés étrangères sont vérifiées ligne à ligne.
    table!(
        "region",
        Genre::Code,
        col(&g.regions, |x| ref_id("region", &x.code)),
        [
            Colonne::Texte("code", col(&g.regions, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&g.regions, |x| x.libelle.clone())),
        ]
    );
    table!(
        "prefecture",
        Genre::Code,
        col(&g.prefectures, |x| ref_id("prefecture", &x.code)),
        [
            Colonne::Texte("code", col(&g.prefectures, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&g.prefectures, |x| x.libelle.clone())),
            Colonne::Uuid(
                "region_id",
                col(&g.prefectures, |x| ref_id("region", &x.region))
            ),
            Colonne::Texte("type", col(&g.prefectures, |x| x.genre.clone())),
        ]
    );
    table!(
        "commune",
        Genre::Code,
        col(&g.communes, |x| ref_id("commune", &x.code)),
        [
            Colonne::Texte("code", col(&g.communes, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&g.communes, |x| x.libelle.clone())),
            Colonne::Uuid(
                "prefecture_id",
                col(&g.communes, |x| ref_id("prefecture", &x.prefecture))
            ),
            Colonne::Texte("type", col(&g.communes, |x| x.genre.clone())),
        ]
    );
    table!(
        "localite",
        Genre::Code,
        col(&g.localites, |x| ref_id("localite", &x.code)),
        [
            Colonne::Texte("code", col(&g.localites, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&g.localites, |x| x.libelle.clone())),
            Colonne::Uuid(
                "commune_id",
                col(&g.localites, |x| ref_id("commune", &x.commune))
            ),
            Colonne::Texte("type", col(&g.localites, |x| x.genre.clone())),
        ]
    );

    table!(
        "cycle",
        Genre::Code,
        col(&p.cycles, |x| ref_id("cycle", &x.code)),
        [
            Colonne::Texte("code", col(&p.cycles, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&p.cycles, |x| x.libelle.clone())),
            Colonne::Petit("ordre", col(&p.cycles, |x| x.ordre)),
        ]
    );
    table!(
        "niveau",
        Genre::Code,
        col(&p.niveaux, |x| ref_id("niveau", &x.code)),
        [
            Colonne::Texte("code", col(&p.niveaux, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&p.niveaux, |x| x.libelle.clone())),
            Colonne::Uuid("cycle_id", col(&p.niveaux, |x| ref_id("cycle", &x.cycle))),
            Colonne::Petit("ordre", col(&p.niveaux, |x| x.ordre)),
        ]
    );
    table!(
        "serie",
        Genre::Code,
        col(&p.options, |x| ref_id("serie", &x.code)),
        [
            Colonne::Texte("code", col(&p.options, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&p.options, |x| x.libelle.clone())),
        ]
    );
    table!(
        "niveau_serie",
        Genre::Lien,
        col(&p.niveau_options, |x| lien_id(
            "niveau_serie",
            &x.niveau,
            &x.option
        )),
        [
            Colonne::Uuid(
                "niveau_id",
                col(&p.niveau_options, |x| ref_id("niveau", &x.niveau))
            ),
            Colonne::Uuid(
                "serie_id",
                col(&p.niveau_options, |x| ref_id("serie", &x.option))
            ),
        ]
    );
    table!(
        "matiere",
        Genre::Code,
        col(&p.matieres, |x| ref_id("matiere", &x.code)),
        [
            Colonne::Texte("code", col(&p.matieres, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&p.matieres, |x| x.libelle.clone())),
        ]
    );

    table!(
        "annee",
        Genre::Code,
        col(&t.annees, |x| ref_id("annee", &x.code)),
        [
            Colonne::Texte("code", col(&t.annees, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&t.annees, |x| x.libelle.clone())),
        ]
    );
    table!(
        "type_periode",
        Genre::Code,
        col(&t.types_periode, |x| ref_id("type_periode", &x.code)),
        [
            Colonne::Texte("code", col(&t.types_periode, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&t.types_periode, |x| x.libelle.clone())),
        ]
    );
    table!(
        "periode",
        Genre::Code,
        col(&t.periodes, |x| ref_id("periode", &x.code)),
        [
            Colonne::Texte("code", col(&t.periodes, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&t.periodes, |x| x.libelle.clone())),
            Colonne::Uuid(
                "type_periode_id",
                col(&t.periodes, |x| ref_id("type_periode", &x.type_periode))
            ),
            Colonne::Petit("ordre", col(&t.periodes, |x| x.ordre)),
        ]
    );

    table!(
        "role",
        Genre::Code,
        col(&d.roles, |x| ref_id("role", &x.code)),
        [
            Colonne::Texte("code", col(&d.roles, |x| x.code.clone())),
            Colonne::Texte(
                "libelle",
                col(&d.roles, |x| x
                    .libelle
                    .clone()
                    .unwrap_or_else(|| libelle_role(&x.code)))
            ),
            Colonne::Texte("portee", col(&d.roles, |x| x.portee.clone())),
            Colonne::Texte("portail", col(&d.roles, |x| x.portail.clone())),
            Colonne::Texte("mode_acces", col(&d.roles, |x| x.mode_acces.clone())),
        ]
    );
    table!(
        "permission",
        Genre::Code,
        col(&d.permissions, |x| ref_id("permission", &x.code)),
        [
            Colonne::Texte("code", col(&d.permissions, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&d.permissions, |x| x.libelle.clone())),
            Colonne::Texte("module", col(&d.permissions, |x| x.module.clone())),
            Colonne::Texte("portee", col(&d.permissions, |x| x.portee.clone())),
            Colonne::Booleen("verrouillee", col(&d.permissions, |x| x.verrouillee)),
        ]
    );
    let paires: Vec<(&str, &str)> = d
        .permissions
        .iter()
        .flat_map(|p| {
            p.roles_par_defaut
                .iter()
                .map(move |r| (r.as_str(), p.code.as_str()))
        })
        .collect();
    table!(
        "role_permission",
        Genre::Lien,
        col(&paires, |(r, p)| lien_id("role_permission", r, p)),
        [
            Colonne::Uuid("role_id", col(&paires, |(r, _)| ref_id("role", r))),
            Colonne::Uuid(
                "permission_id",
                col(&paires, |(_, p)| ref_id("permission", p))
            ),
        ]
    );

    table!(
        "type_evaluation",
        Genre::Code,
        col(&e.types_evaluation, |x| ref_id("type_evaluation", &x.code)),
        [
            Colonne::Texte("code", col(&e.types_evaluation, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&e.types_evaluation, |x| x.libelle.clone())),
        ]
    );
    table!(
        "mention",
        Genre::Code,
        col(&e.mentions, |x| ref_id("mention", &x.code)),
        [
            Colonne::Texte("code", col(&e.mentions, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&e.mentions, |x| x.libelle.clone())),
            Colonne::Reel("seuil_min", col(&e.mentions, |x| x.seuil_min)),
            Colonne::Petit("ordre", col(&e.mentions, |x| x.ordre)),
            Colonne::Texte(
                "appreciation_proposee",
                col(&e.mentions, |x| x.appreciation.clone()),
            ),
        ]
    );

    table!(
        "examen_national",
        Genre::Code,
        col(&e.examens_nationaux, |x| ref_id("examen_national", &x.code)),
        [
            Colonne::Texte("code", col(&e.examens_nationaux, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&e.examens_nationaux, |x| x.libelle.clone())),
            Colonne::Uuid(
                "niveau_id",
                col(&e.examens_nationaux, |x| ref_id("niveau", &x.niveau))
            ),
        ]
    );

    table!(
        "motif_absence",
        Genre::Code,
        col(&v.motifs_absence, |x| ref_id("motif_absence", &x.code)),
        [
            Colonne::Texte("code", col(&v.motifs_absence, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&v.motifs_absence, |x| x.libelle.clone())),
        ]
    );

    let f = &r.finances;
    table!(
        "mode_paiement",
        Genre::Code,
        col(&f.modes_paiement, |x| ref_id("mode_paiement", &x.code)),
        [
            Colonne::Texte("code", col(&f.modes_paiement, |x| x.code.clone())),
            Colonne::Texte("libelle", col(&f.modes_paiement, |x| x.libelle.clone())),
            Colonne::Booleen(
                "reference_obligatoire",
                col(&f.modes_paiement, |x| x.reference_obligatoire),
            ),
        ]
    );

    Ok(bilan)
}

/// Au serveur d'école : les fichiers embarqués ne servent qu'à la **première**
/// installation, pour qu'une école hors ligne ait ses listes nationales dès le premier
/// jour. Ensuite, c'est la synchronisation qui apporte les versions du cloud : un
/// exécutable plus ancien que le cloud ne doit pas les faire reculer.
pub async fn charger_si_vide(cx: &mut PgConnection) -> Result<Option<Bilan>, Erreur> {
    let deja: bool = sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM role) AS \"existe!\"")
        .fetch_one(&mut *cx)
        .await?;
    if deja {
        return Ok(None);
    }
    charger_embarques(cx).await.map(Some)
}
