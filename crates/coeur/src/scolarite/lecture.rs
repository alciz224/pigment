//! Lectures de la scolarité. Aucune n'expose `ecole_id`, et aucune ne sort de l'école : un
//! élève n'apparaît que par une inscription de l'école (D19), un tuteur que s'il est de
//! l'école (D24).
//!
//! **[VALIDÉE le 2026-12-20]** Ces listes sont nominatives : elles se lisent avec `eleve.gerer` ou
//! `repartition.gerer`. Les listes des enseignants (leurs classes) viendront avec T2.

use domaine::enums::{LienTutelle, Sexe, StatutInscription};
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId, TuteurId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

pub(crate) async fn exiger_lecteur(cx: &mut PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger("eleve.gerer").is_err() {
        d.exiger("repartition.gerer")?;
    }
    Ok(())
}

// --- Inscriptions ---------------------------------------------------------------------

/// Quelles inscriptions de l'année lire.
#[derive(Debug, Clone, Copy)]
pub enum Filtre {
    Toutes,
    NonReparties,
    Classe(ClasseId),
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct InscriptionVue {
    pub id: InscriptionId,
    pub eleve: EleveId,
    pub matricule: Option<String>,
    pub nom: String,
    pub prenom: String,
    /// Numéro d'homonyme dans la classe (D87, D88) : « Mamadou 2 Bah ».
    pub suffixe_homonyme: Option<i16>,
    pub sexe: Sexe,
    pub date_naissance: Option<Date>,
    pub niveau: String,
    pub serie: Option<String>,
    pub classe: Option<ClasseId>,
    pub classe_nom: Option<String>,
    pub statut: StatutInscription,
    pub date_entree: Date,
    pub date_sortie: Option<Date>,
    pub redoublant: bool,
    pub a_un_contact_principal: bool,
    pub version: i64,
    pub version_eleve: i64,
}

/// Les inscriptions de l'année, par ordre alphabétique (liste de classe).
pub async fn inscriptions(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    filtre: Filtre,
) -> Result<Vec<InscriptionVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecteur(&mut cx, ctx).await?;
    let (non_reparties, classe) = match filtre {
        Filtre::Toutes => (false, None),
        Filtre::NonReparties => (true, None),
        Filtre::Classe(c) => (false, Some(c.0)),
    };
    let lignes = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, m.matricule AS "matricule?", e.nom, e.prenom, i.suffixe_homonyme,
                  e.sexe, e.date_naissance, n.code AS niveau, s.code AS "serie?",
                  i.classe_id, c.nom AS "classe_nom?", i.statut, i.date_entree, i.date_sortie,
                  i.redoublant, i.version, e.version AS version_eleve,
                  EXISTS (SELECT 1 FROM tutelle t WHERE t.inscription_id = i.id
                             AND t.contact_principal AND t.deleted_at IS NULL) AS "contact!"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN serie s ON s.id = i.serie_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.deleted_at IS NULL
              AND (NOT $3 OR (i.classe_id IS NULL AND i.statut = 'inscrit'))
              AND ($4::uuid IS NULL OR i.classe_id = $4)
            ORDER BY e.nom_recherche, i.suffixe_homonyme NULLS FIRST, i.id"#,
        ctx.ecole_id.0,
        annee.0,
        non_reparties,
        classe
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|r| {
            Ok(InscriptionVue {
                id: r.id.into(),
                eleve: r.eleve_id.into(),
                matricule: r.matricule,
                nom: r.nom,
                prenom: r.prenom,
                suffixe_homonyme: r.suffixe_homonyme,
                sexe: r.sexe.parse()?,
                date_naissance: r.date_naissance,
                niveau: r.niveau,
                serie: r.serie,
                classe: r.classe_id.map(ClasseId),
                classe_nom: r.classe_nom,
                statut: r.statut.parse()?,
                date_entree: r.date_entree,
                date_sortie: r.date_sortie,
                redoublant: r.redoublant,
                a_un_contact_principal: r.contact,
                version: r.version,
                version_eleve: r.version_eleve,
            })
        })
        .collect()
}

// --- Rechercher un élève --------------------------------------------------------------

/// D-058 **[ADAPTATION]** de la règle validée le 2026-12-20 (listes nominatives lues avec
/// `eleve.gerer` ou `repartition.gerer`) : **trouver un élève** est ouvert à qui doit le
/// trouver pour faire son travail (encaisser, justifier une absence, suivre un incident, un
/// transfert). La recherche ne rend que l'identité et la classe ; chaque fiche, compte ou
/// liste garde sa propre permission.
pub const CHERCHEURS: &[&str] = &[
    "eleve.gerer",
    "repartition.gerer",
    "paiement.encaisser",
    "impaye.consulter",
    "absence.justifier",
    "discipline.consulter",
    "transfert.gerer",
    // D-112 : comparer deux fiches qu'on choisit soi-même.
    "eleve.fusionner_local",
];

pub(crate) async fn exiger_chercheur(cx: &mut PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if CHERCHEURS.iter().any(|p| d.exiger(p).is_ok()) {
        Ok(())
    } else {
        Err(Erreur::interdit("eleve.gerer"))
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EleveTrouve {
    pub eleve: EleveId,
    pub matricule: Option<String>,
    pub nom: String,
    pub prenom: String,
    pub sexe: Sexe,
    pub date_naissance: Option<Date>,
    /// Code de l'année de l'inscription montrée.
    pub derniere_annee: String,
    /// L'inscription de l'année de travail, sinon la dernière (comme sa fiche) : un élève déjà
    /// réinscrit reste dans sa classe actuelle jusqu'à la clôture (D-089).
    pub inscription: InscriptionId,
    pub classe: Option<String>,
}

/// Les élèves **de l'école** dont le nom contient le texte (sans accents ni majuscules) ou dont
/// le matricule est celui-là, ou l'était avant de réunir deux fiches (une carte déjà imprimée,
/// D-112). Pour réinscrire un ancien élève sans créer de doublon.
pub async fn rechercher_eleves(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveTrouve>, Erreur> {
    let cle = cle_de_comparaison(texte);
    if cle.chars().count() < 2 {
        return Err(Erreur::validation(
            "RECHERCHE_TROP_COURTE",
            "Taper au moins deux lettres du nom, ou le matricule.",
        ));
    }
    let mut cx = pool.acquire().await?;
    exiger_chercheur(&mut cx, ctx).await?;
    let travail = crate::accueil::annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|a| a.0.0);
    let motif = format!(
        "%{}%",
        cle.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let lignes = sqlx::query!(
        r#"SELECT e.id, m.matricule AS "matricule?", e.nom, e.prenom, e.sexe, e.date_naissance,
                  d.annee AS "derniere_annee!", d.id AS "inscription!", c.nom AS "classe?"
             FROM eleve e
             JOIN LATERAL (SELECT i.id, i.classe_id, a.code AS annee FROM inscription i
                             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                             JOIN annee a ON a.id = s.annee_id
                            WHERE i.eleve_id = e.id AND i.ecole_id = $1 AND i.deleted_at IS NULL
                            ORDER BY (s.id = $4) DESC NULLS LAST, s.date_debut DESC,
                                     i.date_entree DESC, i.id DESC
                            LIMIT 1) d ON true
             LEFT JOIN classe c ON c.id = d.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = $1 AND m.eleve_id = e.id
            WHERE e.deleted_at IS NULL AND e.fusionnee_dans_id IS NULL
              AND EXISTS (SELECT 1 FROM inscription i
                           WHERE i.eleve_id = e.id AND i.ecole_id = $1 AND i.deleted_at IS NULL)
              AND (e.nom_recherche LIKE $2 OR lower(m.matricule) = lower($3)
                   OR e.id IN (SELECT f.fusionnee_dans_id FROM eleve f
                                 JOIN matricule_ecole x ON x.eleve_id = f.id AND x.ecole_id = $1
                                WHERE lower(x.matricule) = lower($3)))
            ORDER BY e.nom_recherche, e.id
            LIMIT 50"#,
        ctx.ecole_id.0,
        motif,
        texte.trim(),
        travail
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|r| {
            Ok(EleveTrouve {
                eleve: r.id.into(),
                matricule: r.matricule,
                nom: r.nom,
                prenom: r.prenom,
                sexe: r.sexe.parse()?,
                date_naissance: r.date_naissance,
                derniere_annee: r.derniere_annee,
                inscription: InscriptionId(r.inscription),
                classe: r.classe,
            })
        })
        .collect()
}

// --- Tuteurs --------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct TuteurVue {
    pub id: TuteurId,
    pub nom: String,
    pub prenom: String,
    pub telephone: Option<String>,
    pub profession: Option<String>,
    pub version: i64,
}

/// Les tuteurs de l'école dont le nom, le prénom ou le téléphone contient le texte (vide :
/// tous), sans tenir compte des accents ni des majuscules (D-052). Jamais ceux d'une autre école (D24).
pub async fn tuteurs(pool: &PgPool, ctx: &Contexte, texte: &str) -> Result<Vec<TuteurVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecteur(&mut cx, ctx).await?;
    let cle = cle_de_comparaison(texte);
    let chiffres: String = texte.chars().filter(char::is_ascii_digit).collect();
    let echapper = |t: &str| {
        t.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    };
    let lignes = sqlx::query_as!(
        TuteurVue,
        r#"SELECT id, nom, prenom, telephone, profession, version FROM tuteur
            WHERE ecole_id = $1 AND deleted_at IS NULL
              AND ($2 = '' OR nom_recherche LIKE '%' || $2 || '%'
                   OR outil_cle_recherche(prenom || ' ' || nom) LIKE '%' || $2 || '%'
                   OR ($3 <> '' AND telephone LIKE '%' || $3 || '%'))
            ORDER BY nom_recherche, id
            LIMIT 100"#,
        ctx.ecole_id.0,
        echapper(&cle),
        echapper(&chiffres)
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TutelleVue {
    pub tuteur: TuteurId,
    pub nom: String,
    pub prenom: String,
    pub telephone: Option<String>,
    pub lien: LienTutelle,
    pub contact_principal: bool,
    pub acces_portail: bool,
}

/// Les tuteurs qui répondent d'une inscription, le contact principal d'abord.
pub async fn tutelles(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Vec<TutelleVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecteur(&mut cx, ctx).await?;
    let lignes = sqlx::query!(
        "SELECT u.id, u.nom, u.prenom, u.telephone, t.lien, t.contact_principal, t.acces_portail
           FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
          WHERE t.inscription_id = $1 AND t.ecole_id = $2 AND t.deleted_at IS NULL
          ORDER BY t.contact_principal DESC, lower(u.nom), u.id",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|r| {
            Ok(TutelleVue {
                tuteur: r.id.into(),
                nom: r.nom,
                prenom: r.prenom,
                telephone: r.telephone,
                lien: r.lien.parse()?,
                contact_principal: r.contact_principal,
                acces_portail: r.acces_portail,
            })
        })
        .collect()
}
