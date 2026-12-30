//! Transferts entre écoles, première partie (T7 TR1, D-044 ; référence section 8, D26, D33).
//!
//! - L'école d'origine **émet l'exeat** (seule à modifier ses inscriptions) et produit le
//!   **dossier de transfert** : la fiche de l'élève, ses notes, ses bulletins et, si l'école
//!   le veut, ses absences de l'année. Jamais ses tuteurs, son argent ni sa discipline.
//! - L'école d'accueil **reçoit le dossier**, même hors ligne : l'élève garde sa fiche (pas
//!   de doublon), et ce qui vient de l'origine est gardé tel quel, à part (`note_recue`,
//!   `absence_recue`), puis compte dans ses moyennes et ses compteurs.

use domaine::annee::Centiemes;
use domaine::enums::{
    DecisionFinAnnee, DemiJournee, Sexe, StatutInscription, StatutNote, StatutTransfert,
    TypeAbsence,
};
use domaine::id::{
    AdmissionRecueId, AnneeScolaireId, EcoleId, EleveId, InscriptionId, TransfertId,
    TransfertRecuId,
};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::annulation::{self, Retenue};
use super::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, exiger_eleve_de_l_ecole, inscrire_dans,
    partir_dans, verifier,
};
use super::guichet::TuteurSaisi;
use super::{inscription_et_classe_verrouillees, recalculer_suffixes};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

/// Permission des transferts (par défaut : directeur, secrétaire).
pub const TRANSFERT: &str = "transfert.gerer";

/// Version du format du dossier : un dossier d'un autre format est refusé, pas deviné.
pub const FORMAT_DOSSIER: u32 = 1;

/// Un exeat émis.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Exeat {
    pub id: TransfertId,
    /// Imprimé sur l'exeat ; l'école d'accueil peut le saisir (TR2).
    pub code: String,
    pub date_emission: Date,
}

fn texte_facultatif(t: Option<&str>) -> Option<&str> {
    t.map(str::trim).filter(|t| !t.is_empty())
}

/// Crée l'exeat d'une inscription qui vient de partir en transfert, dans la transaction du
/// départ. Le code : `TR-<école>-<année>-<numéro>`, le numéro compté sur tous les exeats
/// de l'école (jamais rendu, même annulé), sous un verrou qui sérialise deux émissions.
pub(crate) async fn creer_exeat(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
    annee: Uuid,
    date: Date,
    motif: Option<&str>,
    destination: Option<&str>,
) -> Result<Exeat, Erreur> {
    sqlx::query_scalar!(
        r#"SELECT 1 AS "verrou!" FROM pg_advisory_xact_lock(hashtext('exeat:' || $1::uuid::text))"#,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let r = sqlx::query!(
        r#"SELECT (SELECT count(*) FROM transfert WHERE ecole_id = $1) AS "deja!", a.code
             FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $2"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_one(&mut *cx)
    .await?;
    // La fin de l'identifiant de l'école : son début est l'heure de sa création (UUID v7),
    // le même pour deux écoles installées le même jour.
    let ecole = ctx.ecole_id.0.simple().to_string().to_uppercase();
    let prefixe = &ecole[ecole.len() - 8..];
    let annee_code: String = r.code.chars().take(4).collect();
    let code = format!("TR-{prefixe}-{annee_code}-{:04}", r.deja + 1);
    let id = TransfertId::nouveau();
    sqlx::query!(
        "INSERT INTO transfert (id, ecole_id, annee_scolaire_id, inscription_id, code,
                                date_emission, motif, destination, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        id.0,
        ctx.ecole_id.0,
        annee,
        inscription.0,
        code,
        date,
        texte_facultatif(motif),
        texte_facultatif(destination),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(Exeat {
        id,
        code,
        date_emission: date,
    })
}

// --- Émettre, annuler -----------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeExeat {
    pub inscription: InscriptionId,
    /// Aujourd'hui si absente ; c'est aussi la date de sortie de l'inscription.
    pub date: Option<Date>,
    pub motif: Option<String>,
    /// L'école d'accueil, si on la connaît (un nom).
    pub destination: Option<String>,
}

/// D26 : l'école d'origine émet l'exeat ; l'inscription passe à « transféré » à sa date.
pub async fn emettre_transfert(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeExeat,
) -> Result<Exeat, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        let (_, exeat) = partir_dans(
            &mut tx,
            ctx,
            d.inscription,
            StatutInscription::Transfere,
            d.date,
            d.motif.as_deref(),
            d.destination.as_deref(),
        )
        .await?;
        let exeat = exeat.ok_or_else(|| {
            Erreur::technique(std::io::Error::other("départ en transfert sans exeat"))
        })?;
        tx.commit().await?;
        Ok(exeat)
    })
    .await
}

/// L'exeat d'un élève déjà parti : sa famille le demande plus tard (référence section 8,
/// « transfert a posteriori »). Daté de son départ. Un élève qui avait arrêté l'école devient
/// « transféré » ; un élève exclu reste exclu ici **[AMÉLIORATION]** (D-109).
pub async fn exeat_apres_depart(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    motif: Option<&str>,
    destination: Option<&str>,
) -> Result<Exeat, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        let r = sqlx::query!(
            r#"SELECT i.statut, i.date_sortie,
                      EXISTS (SELECT 1 FROM inscription j
                               WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                                 AND j.annee_scolaire_id = i.annee_scolaire_id
                                 AND j.statut = 'inscrit' AND j.deleted_at IS NULL) AS "ici!"
                 FROM inscription i WHERE i.id = $1"#,
            inscription.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if r.ici {
            return Err(Erreur::metier(
                "ELEVE_DEJA_INSCRIT",
                "Cet élève est de nouveau inscrit : noter son nouveau départ.",
            ));
        }
        let (Some(sortie), true) = (
            r.date_sortie,
            matches!(
                i.statut,
                StatutInscription::Abandon | StatutInscription::Exclu
            ),
        ) else {
            return Err(Erreur::metier(
                "EXEAT_DEJA_EMIS",
                "Cet élève est déjà parti vers une autre école.",
            ));
        };
        if i.statut == StatutInscription::Abandon {
            sqlx::query!(
                "UPDATE inscription SET statut = 'transfere', motif_sortie = NULL, modifie_par = $2,
                                        appareil_id = $3
                  WHERE id = $1",
                inscription.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        let exeat = creer_exeat(
            &mut tx,
            ctx,
            inscription,
            i.annee_scolaire_id,
            sortie,
            motif,
            destination,
        )
        .await?;
        tx.commit().await?;
        Ok(exeat)
    })
    .await
}

/// D26 : tant que l'élève n'est pas reçu ailleurs, l'école d'origine annule l'exeat ;
/// l'élève revient (inscription en cours, sans date de sortie). Renvoie la nouvelle version
/// de l'exeat.
pub async fn annuler_transfert(
    pool: &PgPool,
    ctx: &Contexte,
    id: TransfertId,
    version: i64,
    motif: &str,
) -> Result<i64, Erreur> {
    let motif = motif.trim();
    if motif.is_empty() {
        return Err(Erreur::validation(
            "MOTIF_REQUIS",
            "Dire pourquoi l'exeat est annulé.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        let lu = sqlx::query!(
            "SELECT inscription_id, annee_scolaire_id FROM transfert
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "exeat" })?;
        annee_ouverte(&mut tx, ctx, lu.annee_scolaire_id).await?;
        // La classe, puis l'inscription, puis l'exeat : l'ordre de tous les départs.
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, InscriptionId(lu.inscription_id))
            .await?;
        let statut = sqlx::query_scalar!(
            "SELECT statut FROM transfert WHERE id = $1 FOR UPDATE",
            id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if statut == StatutTransfert::Annule.as_str() {
            return Err(Erreur::metier(
                "TRANSFERT_ANNULE",
                "Cet exeat est déjà annulé.",
            ));
        }
        let recu = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM accuse_transfert
                               WHERE transfert_id = $1 AND deleted_at IS NULL) AS "recu!""#,
            id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if recu {
            return Err(Erreur::metier(
                "TRANSFERT_DEJA_RECU",
                "L'élève a été reçu dans une autre école : l'exeat ne s'annule plus.",
            ));
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE transfert SET statut = 'annule', motif_annulation = $3, annule_par = $4,
                                  annule_le = now(), modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND version = $2 RETURNING version",
            id.0,
            version,
            motif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        sqlx::query!(
            "UPDATE inscription SET statut = 'inscrit', date_sortie = NULL, modifie_par = $2,
                                    appareil_id = $3
              WHERE id = $1 AND statut = 'transfere'",
            lu.inscription_id,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        if let Some(c) = i.classe_id {
            recalculer_suffixes(&mut tx, ctx, c).await?;
        }
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Un exeat de l'école, pour la liste.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ExeatVue {
    pub id: TransfertId,
    pub version: i64,
    pub code: String,
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub date_emission: Date,
    pub motif: Option<String>,
    pub destination: Option<String>,
    pub statut: StatutTransfert,
    pub motif_annulation: Option<String>,
    /// Le jour où l'élève a été reçu ailleurs, selon l'accusé du cloud (rien d'autre de
    /// l'école d'accueil, D-044 point 6).
    pub recu_le: Option<Date>,
    pub recu_malgre_annulation: bool,
}

/// Les exeats de l'année, les plus récents d'abord.
pub async fn transferts(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<ExeatVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
    sqlx::query!(
        r#"SELECT t.id, t.version, t.code, t.inscription_id, e.nom, e.prenom, t.date_emission,
                t.motif, t.destination, t.statut, t.motif_annulation,
                a.recu_le AS "recu_le?", a.malgre_annulation AS "malgre_annulation?"
           FROM transfert t
           JOIN inscription i ON i.id = t.inscription_id
           JOIN eleve e ON e.id = i.eleve_id
           LEFT JOIN accuse_transfert a ON a.transfert_id = t.id AND a.deleted_at IS NULL
          WHERE t.ecole_id = $1 AND t.annee_scolaire_id = $2 AND t.deleted_at IS NULL
          ORDER BY t.date_emission DESC, t.code DESC"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|t| {
        Ok(ExeatVue {
            id: t.id.into(),
            version: t.version,
            code: t.code,
            inscription: t.inscription_id.into(),
            nom: t.nom,
            prenom: t.prenom,
            date_emission: t.date_emission,
            motif: t.motif,
            destination: t.destination,
            statut: t.statut.parse()?,
            motif_annulation: t.motif_annulation,
            recu_le: t.recu_le,
            recu_malgre_annulation: t.malgre_annulation.unwrap_or(false),
        })
    })
    .collect()
}

// --- Le dossier de transfert ----------------------------------------------------------

/// La fiche de l'élève, sans le matricule de l'école (jamais repris ailleurs, D86).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheTransferee {
    pub id: EleveId,
    pub matricule_national: Option<String>,
    pub nom: String,
    pub prenom: String,
    pub sexe: Sexe,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    pub nom_pere: Option<String>,
    pub nom_mere: Option<String>,
}

/// Une note de l'année : rangée par matière, type et période nationale, avec son barème.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteTransferee {
    pub periode: Uuid,
    pub periode_libelle: String,
    pub matiere: Uuid,
    pub matiere_libelle: String,
    pub type_evaluation: Uuid,
    pub date: Date,
    pub libelle: Option<String>,
    pub note_sur: Centiemes,
    pub statut: StatutNote,
    pub valeur: Option<Centiemes>,
    pub compte_dans_moyenne: bool,
}

/// Une absence de l'année (si l'école d'origine les transmet).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbsenceTransferee {
    pub date: Date,
    pub demi_journee: DemiJournee,
    pub type_absence: TypeAbsence,
    pub justifiee: bool,
}

/// Une ligne d'un bulletin délivré par l'école d'origine.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LigneTransferee {
    pub matiere: String,
    pub coefficient: Option<Centiemes>,
    pub moyenne: Option<Centiemes>,
    pub rang: Option<i32>,
    pub appreciation: Option<String>,
}

/// Un bulletin délivré par l'école d'origine, recopié pour le parcours de l'élève.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulletinTransfere {
    pub periode_libelle: String,
    pub base_notation: Centiemes,
    pub moyenne_generale: Option<Centiemes>,
    pub rang: Option<i32>,
    pub effectif_classe: i32,
    pub mention: Option<String>,
    pub appreciation: Option<String>,
    pub absences_justifiees: i32,
    pub absences_non_justifiees: i32,
    pub lignes: Vec<LigneTransferee>,
}

/// Le dossier de transfert : ce que l'école d'origine remet, en fichier ou par le cloud.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DossierTransfert {
    pub format: u32,
    pub transfert: TransfertId,
    pub code: String,
    pub date_emission: Date,
    pub motif: Option<String>,
    pub ecole_origine: Uuid,
    pub ecole_origine_nom: String,
    /// Code de l'année nationale, ex. « 2026-2027 ».
    pub annee: String,
    pub inscription_origine: InscriptionId,
    /// Code du niveau et de la série à l'origine : l'accueil les propose par défaut.
    pub niveau: String,
    pub serie: Option<String>,
    pub redoublant: bool,
    pub eleve: FicheTransferee,
    pub notes: Vec<NoteTransferee>,
    /// Vide (`None`) : l'école d'origine ne transmet pas les absences.
    pub absences: Option<Vec<AbsenceTransferee>>,
    pub bulletins: Vec<BulletinTransfere>,
}

/// D26 : le dossier d'un exeat émis, à remettre à l'école d'accueil.
pub async fn dossier_de_transfert(
    pool: &PgPool,
    ctx: &Contexte,
    id: TransfertId,
) -> Result<DossierTransfert, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
    dossier_dans(&mut cx, ctx.ecole_id, id, false).await
}

/// Le dossier d'un exeat de l'école `ecole`. Au cloud, pour le contrôle, celui d'un exeat
/// annulé depuis se lit encore (`meme_annule`).
pub(crate) async fn dossier_dans(
    cx: &mut PgConnection,
    ecole: EcoleId,
    id: TransfertId,
    meme_annule: bool,
) -> Result<DossierTransfert, Erreur> {
    let t = sqlx::query!(
        r#"SELECT t.code, t.date_emission, t.motif, t.statut, t.inscription_id,
                  o.nom AS ecole_nom, a.code AS annee, n.code AS niveau, s.code AS "serie?",
                  i.redoublant, y.transmettre_absences_transfert,
                  e.id AS eleve_id, e.matricule_national, e.nom, e.prenom, e.sexe,
                  e.date_naissance, e.lieu_naissance, e.nom_pere, e.nom_mere
             FROM transfert t
             JOIN ecole o ON o.id = t.ecole_id
             JOIN inscription i ON i.id = t.inscription_id
             JOIN annee_scolaire y ON y.id = t.annee_scolaire_id
             JOIN annee a ON a.id = y.annee_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN serie s ON s.id = i.serie_id
             JOIN eleve e ON e.id = i.eleve_id
            WHERE t.id = $1 AND t.ecole_id = $2 AND t.deleted_at IS NULL"#,
        id.0,
        ecole.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "exeat" })?;
    if !meme_annule && t.statut == StatutTransfert::Annule.as_str() {
        return Err(Erreur::metier(
            "TRANSFERT_ANNULE",
            "Cet exeat est annulé : il n'a plus de dossier.",
        ));
    }
    // Les notes de toute la chaîne d'inscriptions de l'année (D33), et celles qu'elle avait
    // elle-même reçues d'une école précédente. Une note jamais saisie ne part pas, ni ce qui a
    // été marqué après son dernier jour, avant qu'on sache qu'il était parti (D-109).
    let notes = sqlx::query!(
        r#"SELECT p.id AS periode, p.libelle AS periode_libelle, m.id AS matiere,
                  m.libelle AS matiere_libelle, x.type_evaluation_id AS "type_evaluation_id!",
                  x.date AS "date!", x.libelle AS "libelle?",
                  (x.note_sur * 100)::int8 AS "note_sur!", x.statut AS "statut!",
                  (x.valeur * 100)::int8 AS "valeur?", x.compte_dans_moyenne AS "compte_dans_moyenne!"
             FROM (SELECT cp.periode_id, pr.matiere_id, e.type_evaluation_id, e.date, e.libelle,
                          e.note_sur, n.statut, n.valeur, e.compte_dans_moyenne
                     FROM note n
                     JOIN evaluation e ON e.id = n.evaluation_id AND e.deleted_at IS NULL
                     JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
                     JOIN attribution at ON at.id = e.attribution_id
                     JOIN programme pr ON pr.id = at.programme_id
                    WHERE n.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
                      AND n.deleted_at IS NULL AND n.statut <> 'non_saisie'
                   UNION ALL
                   SELECT r.periode_id, r.matiere_id, r.type_evaluation_id, r.date, r.libelle,
                          r.note_sur, r.statut, r.valeur, r.compte_dans_moyenne
                     FROM note_recue r
                    WHERE r.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
                      AND r.deleted_at IS NULL) x
             JOIN periode p ON p.id = x.periode_id
             JOIN matiere m ON m.id = x.matiere_id
            WHERE x.date <= $2
            ORDER BY x.date, m.code, x.libelle"#,
        t.inscription_id,
        t.date_emission
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|n| {
        Ok(NoteTransferee {
            periode: n.periode,
            periode_libelle: n.periode_libelle,
            matiere: n.matiere,
            matiere_libelle: n.matiere_libelle,
            type_evaluation: n.type_evaluation_id,
            date: n.date,
            libelle: n.libelle,
            note_sur: Centiemes::depuis_centiemes(n.note_sur),
            statut: n.statut.parse()?,
            valeur: n.valeur.map(Centiemes::depuis_centiemes),
            compte_dans_moyenne: n.compte_dans_moyenne,
        })
    })
    .collect::<Result<Vec<_>, Erreur>>()?;
    let absences = if t.transmettre_absences_transfert {
        Some(
            sqlx::query!(
                r#"SELECT x.date AS "date!", x.demi_journee AS "demi_journee!",
                          x.type AS "type_absence!", x.justifiee AS "justifiee!"
                     FROM (SELECT a.date, a.demi_journee, a.type, a.statut = 'justifiee' AS justifiee
                             FROM absence a
                            WHERE a.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
                              AND a.deleted_at IS NULL
                              AND pas_de_cours(a.classe_id, a.date, a.demi_journee) IS NULL
                           UNION ALL
                           SELECT r.date, r.demi_journee, r.type, r.justifiee
                             FROM absence_recue r
                            WHERE r.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
                              AND r.deleted_at IS NULL) x
                    WHERE x.date <= $2
                    ORDER BY 1, 2, 3"#,
                t.inscription_id,
                t.date_emission
            )
            .fetch_all(&mut *cx)
            .await?
            .into_iter()
            .map(|a| {
                Ok(AbsenceTransferee {
                    date: a.date,
                    demi_journee: a.demi_journee.parse()?,
                    type_absence: a.type_absence.parse()?,
                    justifiee: a.justifiee,
                })
            })
            .collect::<Result<Vec<_>, Erreur>>()?,
        )
    } else {
        None
    };
    // Les bulletins délivrés (valides) de la chaîne.
    let mut bulletins = Vec::new();
    for b in sqlx::query!(
        "SELECT b.id, p.libelle FROM bulletin b
           JOIN calendrier_periode cp ON cp.id = b.calendrier_periode_id
           JOIN periode p ON p.id = cp.periode_id
          WHERE b.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
            AND b.statut = 'valide' AND b.deleted_at IS NULL
          ORDER BY cp.date_debut",
        t.inscription_id
    )
    .fetch_all(&mut *cx)
    .await?
    {
        for v in crate::evaluation::bulletins::charger(&mut *cx, ecole, Some(b.id), None).await? {
            bulletins.push(BulletinTransfere {
                periode_libelle: b.libelle.clone(),
                base_notation: v.base_notation,
                moyenne_generale: v.moyenne_generale,
                rang: v.rang,
                effectif_classe: v.effectif_classe,
                mention: v.mention,
                appreciation: v.appreciation,
                absences_justifiees: v.absences_justifiees,
                absences_non_justifiees: v.absences_non_justifiees,
                lignes: v
                    .lignes
                    .into_iter()
                    .map(|l| LigneTransferee {
                        matiere: l.matiere,
                        coefficient: l.coefficient,
                        moyenne: l.moyenne,
                        rang: l.rang,
                        appreciation: l.appreciation,
                    })
                    .collect(),
            });
        }
    }
    Ok(DossierTransfert {
        format: FORMAT_DOSSIER,
        transfert: id,
        code: t.code,
        date_emission: t.date_emission,
        motif: t.motif,
        ecole_origine: ecole.0,
        ecole_origine_nom: t.ecole_nom,
        annee: t.annee,
        inscription_origine: t.inscription_id.into(),
        niveau: t.niveau,
        serie: t.serie,
        redoublant: t.redoublant,
        eleve: FicheTransferee {
            id: t.eleve_id.into(),
            matricule_national: t.matricule_national,
            nom: t.nom,
            prenom: t.prenom,
            sexe: t.sexe.parse()?,
            date_naissance: t.date_naissance,
            lieu_naissance: t.lieu_naissance,
            nom_pere: t.nom_pere,
            nom_mere: t.nom_mere,
        },
        notes,
        absences,
        bulletins,
    })
}

// --- Recevoir -------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeReception {
    pub annee: AnneeScolaireId,
    pub dossier: DossierTransfert,
    /// Le niveau et la série du dossier si absents.
    pub niveau: Option<String>,
    pub serie: Option<String>,
    /// La date de l'exeat (ou le début de l'année) si absente ; jamais avant l'exeat.
    pub date_entree: Option<Date>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Recu {
    pub transfert_recu: TransfertRecuId,
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    /// Le matricule de l'élève dans cette école (jamais celui de l'origine).
    pub matricule: String,
    /// La fiche existait déjà ici (élève déjà passé par l'école) : elle n'est pas réécrite.
    pub fiche_connue: bool,
    /// L'élève était déjà inscrit cette année : le dossier l'a rejoint.
    pub rejoint: bool,
    pub notes: usize,
    pub absences: usize,
    pub bulletins: usize,
}

/// D26 : l'école d'accueil reçoit le dossier, même hors ligne. L'élève garde sa fiche ; ses
/// tuteurs se saisissent ici (D25) ; notes et absences de l'origine sont gardées à part.
/// La fiche d'un élève venu d'ailleurs : celle d'ici s'il est déjà connu (ou la fiche gardée
/// d'une fusion), sinon celle du dossier, avec le même identifiant (D17, pas de doublon).
async fn reprendre_fiche(
    tx: &mut PgConnection,
    ctx: &Contexte,
    f: &FicheTransferee,
    fiche: &super::eleves::EtatCivilVerifie,
) -> Result<(EleveId, bool), Erreur> {
    let ici = sqlx::query_scalar!(
        "SELECT fusionnee_dans_id FROM eleve WHERE id = $1 AND deleted_at IS NULL FOR SHARE",
        f.id.0
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(fusion) = ici {
        return Ok((EleveId(fusion.unwrap_or(f.id.0)), true));
    }
    sqlx::query!(
        "INSERT INTO eleve (id, matricule_national, nom, prenom, nom_recherche, sexe,
                            date_naissance, lieu_naissance, nom_pere, nom_mere,
                            modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        f.id.0,
        f.matricule_national
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty()),
        fiche.nom.as_str(),
        fiche.prenom.as_str(),
        fiche.nom_recherche,
        f.sexe.as_str(),
        f.date_naissance,
        fiche.lieu_naissance,
        fiche.nom_pere,
        fiche.nom_mere,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok((f.id, false))
}

fn etat_civil(f: &FicheTransferee) -> Result<super::eleves::EtatCivilVerifie, Erreur> {
    verifier(&EtatCivil {
        nom: f.nom.clone(),
        prenom: f.prenom.clone(),
        sexe: f.sexe,
        date_naissance: f.date_naissance,
        lieu_naissance: f.lieu_naissance.clone(),
        nom_pere: f.nom_pere.clone(),
        nom_mere: f.nom_mere.clone(),
    })
}

/// Comment l'élève d'un dossier entre dans cette école (B50, D-110).
#[derive(Debug, Clone, Default)]
pub struct Entree {
    /// Ceux du dossier si absents.
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub date: Option<Date>,
    /// Le même enfant, que l'école connaît déjà sous une autre fiche : le dossier le rejoint.
    pub connu: Option<EleveId>,
    /// Son contact, à saisir de nouveau ici (D25) ; demande aussi `eleve.gerer`.
    pub tuteur: Option<TuteurSaisi>,
}

/// L'inscription d'ici qui reçoit le dossier.
struct Place {
    inscription: InscriptionId,
    eleve: EleveId,
    matricule: String,
    fiche_connue: bool,
    rejoint: bool,
}

/// Un même dossier ne se reçoit que sur un poste à la fois : le second lit « déjà reçu », pas
/// un refus sur l'inscription que le premier vient d'écrire.
async fn verrouiller_dossier(tx: &mut PgConnection, dossier: Uuid) -> Result<(), Erreur> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('dossier:' || $1::uuid::text, 0))",
        dossier
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// L'élève déjà inscrit cette année reçoit son dossier sans changer de place ; sinon il est
/// inscrit, sous sa fiche de toujours ou celle du dossier (D17, D26).
async fn placer(
    tx: &mut PgConnection,
    ctx: &Contexte,
    fiche: (&FicheTransferee, &super::eleves::EtatCivilVerifie),
    entree: &Entree,
    demande: DemandeInscription,
) -> Result<Place, Erreur> {
    let (eleve, fiche_connue) = match entree.connu {
        Some(c) => {
            exiger_eleve_de_l_ecole(&mut *tx, ctx, c).await?;
            (c, true)
        }
        None => reprendre_fiche(&mut *tx, ctx, fiche.0, fiche.1).await?,
    };
    let ici = sqlx::query!(
        r#"SELECT i.id, m.matricule AS "matricule?"
             FROM inscription i
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.eleve_id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
              AND i.statut = 'inscrit' AND i.deleted_at IS NULL
              FOR UPDATE OF i"#,
        eleve.0,
        ctx.ecole_id.0,
        demande.annee.0
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(i) = ici {
        return Ok(Place {
            inscription: InscriptionId(i.id),
            eleve,
            matricule: i.matricule.unwrap_or_default(),
            fiche_connue: true,
            rejoint: true,
        });
    }
    // Celui qui est déjà inscrit garde son niveau ; à un autre, il en faut un.
    if demande.niveau.is_empty() {
        return Err(Erreur::validation(
            "NIVEAU_A_CHOISIR",
            "Le dossier ne dit pas son niveau de cette année : le choisir.",
        ));
    }
    let inscrit = inscrire_dans(
        &mut *tx,
        ctx,
        &DemandeInscription {
            eleve: EleveAInscrire::Recu(eleve),
            ..demande
        },
        None,
    )
    .await?;
    Ok(Place {
        inscription: inscrit.inscription,
        eleve,
        matricule: inscrit.matricule,
        fiche_connue,
        rejoint: false,
    })
}

/// Le contact saisi avec le dossier, s'il y en a un.
async fn noter_contact(
    tx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
    tuteur: Option<&TuteurSaisi>,
) -> Result<(), Erreur> {
    let Some(t) = tuteur else {
        return Ok(());
    };
    droits::de(&mut *tx, ctx).await?.exiger("eleve.gerer")?;
    super::guichet::rattacher_contact_dans(tx, ctx, inscription, t).await
}

pub async fn recevoir_transfert(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReception,
) -> Result<Recu, Erreur> {
    let entree = Entree {
        niveau: d.niveau.clone(),
        serie: d.serie.clone(),
        date: d.date_entree,
        ..Entree::default()
    };
    recevoir_exeat(pool, ctx, d.annee, &d.dossier, &entree).await
}

/// Un dossier d'exeat que ce serveur sait lire, venu d'une autre école.
fn verifier_exeat(ctx: &Contexte, dossier: &DossierTransfert) -> Result<(), Erreur> {
    if dossier.format != FORMAT_DOSSIER {
        return Err(Erreur::validation(
            "DOSSIER_FORMAT_INCONNU",
            format!(
                "Ce dossier est au format {} ; ce serveur lit le format {FORMAT_DOSSIER}.",
                dossier.format
            ),
        ));
    }
    if dossier.ecole_origine == ctx.ecole_id.0 {
        return Err(Erreur::validation(
            "TRANSFERT_MEME_ECOLE",
            "Ce dossier vient de cette école : un changement de classe ne passe pas par un transfert.",
        ));
    }
    Ok(())
}

/// [`recevoir_transfert`], avec le choix d'un élève déjà connu et son contact.
pub async fn recevoir_exeat(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    dossier: &DossierTransfert,
    entree: &Entree,
) -> Result<Recu, Erreur> {
    verifier_exeat(ctx, dossier)?;
    let f = &dossier.eleve;
    let fiche = etat_civil(f)?;
    let contenu = serde_json::to_value(dossier).map_err(Erreur::technique)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        let bornes = annee_ouverte(&mut tx, ctx, annee.0).await?;
        let code_annee = sqlx::query_scalar!(
            "SELECT a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $1",
            annee.0
        )
        .fetch_one(&mut *tx)
        .await?;
        // D-110 : un exeat d'une année passée se reçoit encore, sans ses notes ; jamais celui
        // d'une année à venir.
        let meme_annee = code_annee == dossier.annee;
        if code_annee < dossier.annee {
            return Err(Erreur::metier(
                "ANNEE_DIFFERENTE",
                format!(
                    "Ce dossier est de l'année {} : il ne se reçoit pas dans une année d'avant.",
                    dossier.annee
                ),
            ));
        }
        verrouiller_dossier(&mut tx, dossier.transfert.0).await?;
        let deja = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM transfert_recu
                               WHERE transfert_id = $1 AND deleted_at IS NULL) AS "existe!""#,
            dossier.transfert.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if deja {
            return Err(Erreur::Conflit {
                code: "TRANSFERT_DEJA_RECU",
                message: "Ce dossier de transfert a déjà été reçu.".into(),
            });
        }
        let date = entree
            .date
            .unwrap_or_else(|| dossier.date_emission.max(bornes.debut));
        // Un exeat d'une année passée ne dit pas le niveau de celle-ci.
        let niveau = entree
            .niveau
            .clone()
            .or_else(|| meme_annee.then(|| dossier.niveau.clone()))
            .unwrap_or_default();
        let demande = DemandeInscription {
            annee,
            eleve: EleveAInscrire::Recu(f.id),
            redoublant: if meme_annee {
                dossier.redoublant
            } else {
                niveau == dossier.niveau
            },
            // Un autre niveau que celui du dossier : sa série ne vaut plus.
            serie: entree
                .serie
                .clone()
                .or_else(|| dossier.serie.clone().filter(|_| niveau == dossier.niveau)),
            niveau,
            date_entree: Some(date),
        };
        let place = placer(&mut tx, ctx, (f, &fiche), entree, demande).await?;
        if !place.rejoint && date < dossier.date_emission {
            return Err(Erreur::validation(
                "ENTREE_AVANT_EXEAT",
                "L'élève entre ici le jour de son exeat ou après.",
            ));
        }
        let (recu, notes, absences) = ecrire_exeat(
            &mut tx,
            ctx,
            annee,
            place.inscription,
            dossier,
            &contenu,
            meme_annee,
            place.rejoint,
        )
        .await?;
        noter_contact(&mut tx, ctx, place.inscription, entree.tuteur.as_ref()).await?;
        tx.commit().await?;
        Ok(Recu {
            transfert_recu: recu,
            inscription: place.inscription,
            eleve: place.eleve,
            matricule: place.matricule,
            fiche_connue: place.fiche_connue,
            rejoint: place.rejoint,
            notes,
            absences,
            bulletins: dossier.bulletins.len(),
        })
    })
    .await
}

/// Range le dossier sur une inscription verrouillée : lui-même, puis ses notes et ses absences
/// si elles sont de la même année. Une note dont ce serveur ne connaît pas la matière, le type
/// ou la période reste au dossier, sans compter (D-110).
#[allow(clippy::too_many_arguments)]
async fn ecrire_exeat(
    tx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    inscription: InscriptionId,
    dossier: &DossierTransfert,
    contenu: &serde_json::Value,
    meme_annee: bool,
    rejoint: bool,
) -> Result<(TransfertRecuId, usize, usize), Erreur> {
    let occupee = sqlx::query_scalar!(
        "SELECT ecole_origine_nom FROM transfert_recu
          WHERE inscription_id = $1 AND deleted_at IS NULL",
        inscription.0
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(ecole) = occupee {
        return Err(Erreur::metier(
            "AUTRE_DOSSIER_RECU",
            format!(
                "Cet élève a déjà le dossier d'un exeat ({ecole}) cette année : retirer d'abord celui-là."
            ),
        ));
    }
    let recu = TransfertRecuId::nouveau();
    sqlx::query!(
        "INSERT INTO transfert_recu (id, ecole_id, annee_scolaire_id, inscription_id,
                                     transfert_id, code, ecole_origine_id, ecole_origine_nom,
                                     date_emission, inscription_origine_id, dossier, recu_par,
                                     modifie_par, appareil_id, rejoint)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12, $13, $14)",
        recu.0,
        ctx.ecole_id.0,
        annee.0,
        inscription.0,
        dossier.transfert.0,
        dossier.code.trim(),
        dossier.ecole_origine,
        dossier.ecole_origine_nom.trim(),
        dossier.date_emission,
        dossier.inscription_origine.0,
        contenu,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        rejoint
    )
    .execute(&mut *tx)
    .await?;
    if !meme_annee {
        return Ok((recu, 0, 0));
    }
    let connues = notes_connues(&mut *tx, dossier).await?;
    for n in &connues {
        sqlx::query!(
            "INSERT INTO note_recue (id, ecole_id, annee_scolaire_id, transfert_recu_id,
                                     inscription_id, periode_id, matiere_id,
                                     type_evaluation_id, date, libelle, note_sur, statut,
                                     valeur, compte_dans_moyenne, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::int8 / 100.0, $12,
                     $13::int8 / 100.0, $14, $15, $16)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee.0,
            recu.0,
            inscription.0,
            n.periode,
            n.matiere,
            n.type_evaluation,
            n.date,
            n.libelle.as_deref(),
            n.note_sur.en_centiemes(),
            n.statut.as_str(),
            n.valeur.map(Centiemes::en_centiemes),
            n.compte_dans_moyenne,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    let absences = dossier.absences.as_deref().unwrap_or_default();
    for a in absences {
        sqlx::query!(
            "INSERT INTO absence_recue (id, ecole_id, annee_scolaire_id, transfert_recu_id,
                                        inscription_id, date, demi_journee, type, justifiee,
                                        modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            annee.0,
            recu.0,
            inscription.0,
            a.date,
            a.demi_journee.as_str(),
            a.type_absence.as_str(),
            a.justifiee,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok((recu, connues.len(), absences.len()))
}

/// Les notes du dossier que ce serveur sait ranger : matière, type et période de son référentiel.
pub(crate) async fn notes_connues<'d>(
    cx: &mut PgConnection,
    dossier: &'d DossierTransfert,
) -> Result<Vec<&'d NoteTransferee>, Erreur> {
    use std::collections::BTreeSet;
    let mut cles = BTreeSet::new();
    for n in &dossier.notes {
        cles.extend([n.periode, n.matiere, n.type_evaluation]);
    }
    let cles: Vec<Uuid> = cles.into_iter().collect();
    let ici: BTreeSet<Uuid> = sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM periode WHERE id = ANY($1)
           UNION ALL SELECT id FROM matiere WHERE id = ANY($1)
           UNION ALL SELECT id FROM type_evaluation WHERE id = ANY($1)"#,
        &cles
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .collect();
    Ok(dossier
        .notes
        .iter()
        .filter(|n| {
            [n.periode, n.matiere, n.type_evaluation]
                .iter()
                .all(|k| ici.contains(k))
        })
        .collect())
}

// --- Revenir sur une réception (B50, D-110) --------------------------------------------------

/// Un dossier reçu : d'un exeat, ou de fin d'année.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reception {
    Exeat(TransfertRecuId),
    FinAnnee(AdmissionRecueId),
}

/// Retire de l'inscription un exeat reçu, avec ses notes et ses absences ; au journal, tout reste.
async fn detacher_exeat(
    tx: &mut PgConnection,
    ctx: &Contexte,
    recu: TransfertRecuId,
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE note_recue SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE transfert_recu_id = $1 AND deleted_at IS NULL",
        recu.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE absence_recue SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE transfert_recu_id = $1 AND deleted_at IS NULL",
        recu.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE transfert_recu SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE id = $1 AND deleted_at IS NULL",
        recu.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Un dossier reçu par erreur se retire. L'inscription qu'il avait créée disparaît avec ses frais
/// et ses contacts, tant que rien ne s'y rattache (D-089) ; celle qu'il avait rejointe reste.
/// Rend l'élève et ce qu'il devient (`true` : il reste inscrit).
pub async fn retirer_reception(
    pool: &PgPool,
    ctx: &Contexte,
    reception: Reception,
) -> Result<bool, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        let (inscription, rejoint) = reception_active(&mut tx, ctx, reception).await?;
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        // Relu sous le verrou de l'inscription : une autre personne vient peut-être de le retirer.
        reception_active(&mut tx, ctx, reception).await?;
        annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        // Encore ici, sur cette inscription ou, après un changement de classe, sur la suivante.
        let present = i.statut == StatutInscription::Inscrit
            || sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM inscription a, inscription b
                                   WHERE a.id = $1 AND b.eleve_id = a.eleve_id
                                     AND b.ecole_id = a.ecole_id
                                     AND b.annee_scolaire_id = a.annee_scolaire_id
                                     AND b.statut = 'inscrit' AND b.deleted_at IS NULL) AS "oui!""#,
                inscription.0
            )
            .fetch_one(&mut *tx)
            .await?;
        if !present {
            return Err(Erreur::metier(
                "ELEVE_PARTI",
                "Cet élève est déjà parti : son dossier ne se retire plus.",
            ));
        }
        annulation::verrouiller_frais(&mut tx, &[inscription.0]).await?;
        match reception {
            Reception::Exeat(id) => detacher_exeat(&mut tx, ctx, id).await?,
            Reception::FinAnnee(id) => {
                sqlx::query!(
                    "UPDATE admission_recue SET deleted_at = now(), modifie_par = $2,
                                                appareil_id = $3
                      WHERE id = $1 AND deleted_at IS NULL",
                    id.0,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
            }
        }
        if !rejoint {
            match annulation::retenues(&mut tx, &[inscription.0])
                .await?
                .get(&inscription.0)
            {
                Some(Retenue::Payee) => {
                    return Err(Erreur::metier(
                        "RECEPTION_PAYEE",
                        "Des frais de cette année sont déjà payés : annuler d'abord le reçu à la caisse.",
                    ));
                }
                Some(Retenue::Commencee) => {
                    return Err(Erreur::metier(
                        "RECEPTION_COMMENCEE",
                        "L'élève a déjà des notes ou des absences ici : noter plutôt son départ, dans « Départs et exeats ».",
                    ));
                }
                None => {}
            }
            annulation::effacer(&mut tx, ctx, &[inscription.0]).await?;
            if let Some(c) = i.classe_id {
                recalculer_suffixes(&mut tx, ctx, c).await?;
            }
        }
        tx.commit().await?;
        Ok(rejoint)
    })
    .await
}

/// L'inscription d'une réception de cette école, pas encore retirée ; et si le dossier l'avait
/// rejointe.
async fn reception_active(
    cx: &mut PgConnection,
    ctx: &Contexte,
    reception: Reception,
) -> Result<(InscriptionId, bool), Erreur> {
    let (exeat, admission) = match reception {
        Reception::Exeat(id) => (Some(id.0), None),
        Reception::FinAnnee(id) => (None, Some(id.0)),
    };
    sqlx::query!(
        r#"SELECT inscription_id AS "inscription!", rejoint AS "rejoint!" FROM transfert_recu
            WHERE id = $1 AND ecole_id = $3 AND deleted_at IS NULL
           UNION ALL
           SELECT inscription_id, rejoint FROM admission_recue
            WHERE id = $2 AND ecole_id = $3 AND deleted_at IS NULL"#,
        exeat,
        admission,
        ctx.ecole_id.0
    )
    .fetch_optional(cx)
    .await?
    .map(|r| (InscriptionId(r.inscription), r.rejoint))
    .ok_or(Erreur::Introuvable {
        entite: "dossier reçu",
    })
}

/// Remplace le dossier d'un exeat par celui que l'école d'origine a maintenant (D-110) : une
/// note changée en route, ou ajoutée depuis. L'inscription ne bouge pas.
pub async fn remplacer_dossier(
    pool: &PgPool,
    ctx: &Contexte,
    recu: TransfertRecuId,
    dossier: &DossierTransfert,
) -> Result<TransfertRecuId, Erreur> {
    verifier_exeat(ctx, dossier)?;
    let contenu = serde_json::to_value(dossier).map_err(Erreur::technique)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        let (inscription, _) = reception_active(&mut tx, ctx, Reception::Exeat(recu)).await?;
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        let (_, rejoint) = reception_active(&mut tx, ctx, Reception::Exeat(recu)).await?;
        annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        let r = sqlx::query!(
            "SELECT r.transfert_id, a.code FROM transfert_recu r
               JOIN annee_scolaire s ON s.id = r.annee_scolaire_id
               JOIN annee a ON a.id = s.annee_id
              WHERE r.id = $1",
            recu.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if r.transfert_id != dossier.transfert.0 {
            return Err(Erreur::metier(
                "AUTRE_EXEAT",
                "Ce dossier est celui d'un autre exeat.",
            ));
        }
        detacher_exeat(&mut tx, ctx, recu).await?;
        let (nouveau, _, _) = ecrire_exeat(
            &mut tx,
            ctx,
            AnneeScolaireId(i.annee_scolaire_id),
            inscription,
            dossier,
            &contenu,
            r.code == dossier.annee,
            rejoint,
        )
        .await?;
        tx.commit().await?;
        Ok(nouveau)
    })
    .await
}

/// Le contrôle du cloud a été vu par la direction ; ou est à revoir.
pub async fn noter_controle_vu(
    pool: &PgPool,
    ctx: &Contexte,
    recu: TransfertRecuId,
    vu: bool,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        reception_active(&mut tx, ctx, Reception::Exeat(recu)).await?;
        sqlx::query!(
            "UPDATE transfert_recu
                SET vu_le = CASE WHEN $2 THEN now() END, modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND deleted_at IS NULL AND (vu_le IS NOT NULL) <> $2",
            recu.0,
            vu,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Ce qu'une inscription a reçu de l'école d'origine : le dossier tel quel (notes, absences,
/// bulletins délivrés), pour le parcours de l'élève.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TransfertRecuVue {
    pub id: TransfertRecuId,
    pub code: String,
    pub ecole_origine_nom: String,
    pub date_emission: Date,
    pub dossier: DossierTransfert,
    /// Le contrôle du cloud, une fois fait (TR2).
    pub controle: Option<ControleVue>,
}

/// Ce que le cloud a trouvé en comparant le dossier reçu à la copie de l'origine.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ControleVue {
    pub conforme: bool,
    pub ecarts: Vec<Ecart>,
    pub annule_a_l_origine: bool,
}

/// Un écart entre le dossier reçu et l'origine.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Ecart {
    pub nature: NatureEcart,
    pub matiere: String,
    pub date: Date,
    pub valeur: Option<Centiemes>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatureEcart {
    /// Une note du dossier n'est pas à l'origine (dossier modifié) : non conforme.
    AbsenteALOrigine,
    /// Une note de l'origine manque au dossier (notée après son émission) : à rattraper.
    AjouteeALOrigine,
}

/// Le dossier reçu par une inscription, s'il y en a un.
pub async fn recu_de(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Option<TransfertRecuVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger(TRANSFERT).is_err() {
        d.exiger("eleve.gerer")?;
    }
    sqlx::query!(
        r#"SELECT r.id, r.code, r.ecole_origine_nom, r.date_emission, r.dossier,
                  c.conforme AS "conforme?", c.ecarts AS "ecarts?",
                  c.annule_a_l_origine AS "annule_a_l_origine?"
             FROM transfert_recu r
             LEFT JOIN controle_transfert c ON c.transfert_recu_id = r.id AND c.deleted_at IS NULL
            WHERE r.inscription_id = $1 AND r.ecole_id = $2 AND r.deleted_at IS NULL"#,
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|r| {
        Ok(TransfertRecuVue {
            id: r.id.into(),
            code: r.code,
            ecole_origine_nom: r.ecole_origine_nom,
            date_emission: r.date_emission,
            dossier: serde_json::from_value(r.dossier).map_err(Erreur::technique)?,
            controle: match (r.conforme, r.ecarts) {
                (Some(conforme), Some(ecarts)) => Some(ControleVue {
                    conforme,
                    ecarts: serde_json::from_value(ecarts).map_err(Erreur::technique)?,
                    annule_a_l_origine: r.annule_a_l_origine.unwrap_or(false),
                }),
                _ => None,
            },
        })
    })
    .transpose()
}

/// Refuse tôt, avant d'appeler le cloud, une personne sans la permission des transferts.
pub async fn exiger_transferts(pool: &PgPool, ctx: &Contexte) -> Result<(), Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)
}

// --- Au cloud : le dossier par son code, l'accusé et le contrôle (TR2a) ---------------

/// Au cloud : le dossier d'un exeat, pour l'école `demandeuse`, par le code imprimé et le nom
/// de l'élève (sans accents ni majuscules) **[AMÉLIORATION]** : un code seul se devine (il
/// est numéroté). Le cloud lit sa copie de l'origine sans rien y écrire (D39).
pub async fn dossier_par_code(
    pool: &PgPool,
    demandeuse: EcoleId,
    code: &str,
    nom: &str,
) -> Result<DossierTransfert, Erreur> {
    let inconnu = || {
        Erreur::metier(
            "EXEAT_INCONNU",
            "Aucun exeat ne porte ce code pour cet élève : vérifier le code et le nom, ou attendre que l'école d'origine se synchronise.",
        )
    };
    let mut cx = pool.acquire().await?;
    let t = sqlx::query!(
        "SELECT t.id, t.ecole_id, t.statut, e.nom
           FROM transfert t
           JOIN inscription i ON i.id = t.inscription_id
           JOIN eleve e ON e.id = i.eleve_id
          WHERE upper(t.code) = upper(btrim($1)) AND t.deleted_at IS NULL",
        code
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(inconnu)?;
    let cle = domaine::texte::cle_de_comparaison;
    if cle(&t.nom) != cle(nom) {
        return Err(inconnu());
    }
    if t.ecole_id == demandeuse.0 {
        return Err(Erreur::validation(
            "TRANSFERT_MEME_ECOLE",
            "Cet exeat vient de cette école : un changement de classe ne passe pas par un transfert.",
        ));
    }
    if t.statut == StatutTransfert::Annule.as_str() {
        return Err(Erreur::metier(
            "TRANSFERT_ANNULE",
            "Cet exeat a été annulé par l'école d'origine.",
        ));
    }
    let ailleurs = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM transfert_recu WHERE transfert_id = $1
                            AND ecole_id <> $2 AND deleted_at IS NULL) AS "existe!""#,
        t.id,
        demandeuse.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if ailleurs {
        return Err(Erreur::Conflit {
            code: "TRANSFERT_DEJA_RECU",
            message: "Cet élève a déjà été reçu dans une autre école.".into(),
        });
    }
    dossier_dans(&mut cx, EcoleId(t.ecole_id), TransfertId(t.id), false).await
}

/// Ce qu'une passe de contrôle a fait.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct RapportControle {
    pub controles: u32,
    pub non_conformes: u32,
    pub malgre_annulation: u32,
    /// Accusés retirés avec le dossier (D-110).
    pub retires: u32,
}

/// La clé d'une note pour la comparaison : tout ce qui la décrit (sa forme JSON).
fn cle_note(n: &NoteTransferee) -> String {
    serde_json::to_string(n).unwrap_or_default()
}

/// Les écarts entre le dossier reçu et celui de l'origine, aujourd'hui.
pub fn comparer(recu: &DossierTransfert, origine: &DossierTransfert) -> Vec<Ecart> {
    use std::collections::BTreeMap;
    type Compte<'a> = BTreeMap<String, (usize, &'a NoteTransferee)>;
    fn compter(d: &DossierTransfert) -> Compte<'_> {
        let mut m = Compte::new();
        for n in &d.notes {
            m.entry(cle_note(n)).or_insert((0, n)).0 += 1;
        }
        m
    }
    let (r, o) = (compter(recu), compter(origine));
    let mut ecarts = Vec::new();
    let mut ajouter = |nature, plus: &Compte, moins: &Compte| {
        for (k, (n, note)) in plus {
            let autre = moins.get(k).map_or(0, |x| x.0);
            for _ in autre..*n {
                ecarts.push(Ecart {
                    nature,
                    matiere: note.matiere_libelle.clone(),
                    date: note.date,
                    valeur: note.valeur,
                });
            }
        }
    };
    ajouter(NatureEcart::AbsenteALOrigine, &r, &o);
    ajouter(NatureEcart::AjouteeALOrigine, &o, &r);
    ecarts
}

/// Au cloud, à chaque passe : pour chaque dossier reçu pas encore contrôlé, dont l'exeat est
/// arrivé de l'origine, compare le dossier à la copie de l'origine, écrit le contrôle (pour
/// l'accueil) et l'accusé (pour l'origine). Une fois par dossier ; rejouable.
pub async fn controler_transferts(pool: &PgPool) -> Result<RapportControle, Erreur> {
    let a_faire = sqlx::query!(
        "SELECT r.id, r.ecole_id, r.annee_scolaire_id, r.dossier, r.created_at,
                t.id AS transfert_id, t.ecole_id AS origine, t.annee_scolaire_id AS annee_origine,
                t.statut
           FROM transfert_recu r
           JOIN transfert t ON t.id = r.transfert_id AND t.deleted_at IS NULL
          WHERE r.deleted_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM controle_transfert c
                             WHERE c.transfert_recu_id = r.id AND c.deleted_at IS NULL)
          ORDER BY r.created_at"
    )
    .fetch_all(pool)
    .await?;
    let mut rapport = RapportControle {
        // L'école d'accueil a retiré le dossier : l'origine l'apprend, son exeat reste à recevoir.
        retires: sqlx::query!(
            "UPDATE accuse_transfert a SET deleted_at = now()
              WHERE a.deleted_at IS NULL
                AND NOT EXISTS (SELECT 1 FROM transfert_recu r
                                 WHERE r.transfert_id = a.transfert_id AND r.deleted_at IS NULL)"
        )
        .execute(pool)
        .await?
        .rows_affected() as u32,
        ..RapportControle::default()
    };
    for l in a_faire {
        let mut tx = pool.begin().await?;
        let recu: DossierTransfert =
            serde_json::from_value(l.dossier).map_err(Erreur::technique)?;
        let origine = dossier_dans(
            &mut tx,
            EcoleId(l.origine),
            TransfertId(l.transfert_id),
            true,
        )
        .await?;
        let mut ecarts = comparer(&recu, &origine);
        if recu.eleve.id != origine.eleve.id || recu.code != origine.code {
            ecarts.push(Ecart {
                nature: NatureEcart::AbsenteALOrigine,
                matiere: "Fiche de l'élève".into(),
                date: recu.date_emission,
                valeur: None,
            });
        }
        let conforme = !ecarts
            .iter()
            .any(|e| e.nature == NatureEcart::AbsenteALOrigine);
        let annule = l.statut == StatutTransfert::Annule.as_str();
        let ecrit = sqlx::query!(
            "INSERT INTO controle_transfert (id, ecole_id, annee_scolaire_id, transfert_recu_id,
                                             conforme, ecarts, annule_a_l_origine)
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
            Uuid::now_v7(),
            l.ecole_id,
            l.annee_scolaire_id,
            l.id,
            conforme,
            serde_json::to_value(&ecarts).map_err(Erreur::technique)?,
            annule
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        sqlx::query!(
            "INSERT INTO accuse_transfert (id, ecole_id, annee_scolaire_id, transfert_id, recu_le,
                                           malgre_annulation)
             VALUES ($1, $2, $3, $4, $5::timestamptz::date, $6) ON CONFLICT DO NOTHING",
            Uuid::now_v7(),
            l.origine,
            l.annee_origine,
            l.transfert_id,
            l.created_at,
            annule
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if ecrit > 0 {
            rapport.controles += 1;
            rapport.non_conformes += u32::from(!conforme);
            rapport.malgre_annulation += u32::from(annule);
        }
    }
    Ok(rapport)
}

// --- Entre deux années (TR2b, D-044 point 8) ---------------------------------------------

/// Le format du dossier de fin d'année.
pub const FORMAT_FIN_ANNEE: i32 = 1;

/// Ce qu'un élève qui change d'école entre deux années emporte **[AMÉLIORATION]** : sa fiche
/// et la décision de fin d'année, sans notes (D-044 point 8).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DossierFinAnnee {
    pub format: i32,
    pub ecole_origine: Uuid,
    pub ecole_origine_nom: String,
    /// Le code de l'année finie, ex. « 2026-2027 ».
    pub annee: String,
    pub inscription_origine: InscriptionId,
    pub niveau: String,
    pub serie: Option<String>,
    pub decision: DecisionFinAnnee,
    pub niveau_suivant: Option<String>,
    pub serie_suivante: Option<String>,
    pub moyenne_annuelle: Option<String>,
    pub eleve: FicheTransferee,
    /// Les relevés officiels que l'école d'origine connaît (D111 : visibles des écoles où
    /// l'élève est inscrit ensuite).
    #[serde(default)]
    pub examens_nationaux: Vec<crate::examens::nationaux::ReleveVue>,
}

/// À l'origine : le dossier de fin d'année d'une inscription dont la décision est prise.
/// Rien n'est écrit (l'année est close) ; refusé si l'élève est réinscrit ici l'année suivante.
pub async fn dossier_de_fin_d_annee(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<DossierFinAnnee, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(TRANSFERT)?;
    let r = sqlx::query!(
        r#"SELECT o.nom AS ecole_nom, a.code AS annee, n.code AS niveau, s.code AS "serie?",
                  d.decision AS "decision?", ns.code AS "niveau_suivant?",
                  ss.code AS "serie_suivante?",
                  to_char(d.moyenne_annuelle, 'FM990.00') AS "moyenne?",
                  e.id AS eleve_id, e.matricule_national, e.nom, e.prenom, e.sexe,
                  e.date_naissance, e.lieu_naissance, e.nom_pere, e.nom_mere,
                  EXISTS (SELECT 1 FROM inscription j
                            JOIN annee_scolaire y2 ON y2.id = j.annee_scolaire_id
                            JOIN annee a2 ON a2.id = y2.annee_id
                           WHERE j.eleve_id = i.eleve_id AND j.ecole_id = i.ecole_id
                             AND j.deleted_at IS NULL AND a2.code > a.code) AS "reinscrit!"
             FROM inscription i
             JOIN ecole o ON o.id = i.ecole_id
             JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
             JOIN annee a ON a.id = y.annee_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN serie s ON s.id = i.serie_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN niveau ns ON ns.id = d.niveau_suivant_id
             LEFT JOIN serie ss ON ss.id = d.serie_suivante_id
            WHERE i.id = $1 AND i.ecole_id = $2 AND i.deleted_at IS NULL"#,
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    let decision: DecisionFinAnnee = match r.decision {
        None => {
            return Err(Erreur::metier(
                "DECISION_MANQUANTE",
                "La décision de fin d'année n'est pas encore prise pour cet élève.",
            ));
        }
        Some(d) => d.parse()?,
    };
    if decision == DecisionFinAnnee::EnAttenteExamen {
        return Err(Erreur::metier(
            "DECISION_EN_ATTENTE",
            "L'élève attend le résultat de son examen : la décision n'est pas encore définitive.",
        ));
    }
    if r.reinscrit {
        return Err(Erreur::metier(
            "REINSCRIT_ICI",
            "L'élève est déjà réinscrit dans cette école pour l'année suivante.",
        ));
    }
    let examens_nationaux = crate::examens::nationaux::releves_de(&mut cx, r.eleve_id).await?;
    Ok(DossierFinAnnee {
        examens_nationaux,
        format: FORMAT_FIN_ANNEE,
        ecole_origine: ctx.ecole_id.0,
        ecole_origine_nom: r.ecole_nom,
        annee: r.annee,
        inscription_origine: inscription,
        niveau: r.niveau,
        serie: r.serie,
        decision,
        niveau_suivant: r.niveau_suivant,
        serie_suivante: r.serie_suivante,
        moyenne_annuelle: r.moyenne,
        eleve: FicheTransferee {
            id: EleveId(r.eleve_id),
            matricule_national: r.matricule_national,
            nom: r.nom,
            prenom: r.prenom,
            sexe: r.sexe.parse()?,
            date_naissance: r.date_naissance,
            lieu_naissance: r.lieu_naissance,
            nom_pere: r.nom_pere,
            nom_mere: r.nom_mere,
        },
    })
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeAdmission {
    pub annee: AnneeScolaireId,
    pub dossier: DossierFinAnnee,
    /// Celui de la décision si absent (niveau suivant, ou le même s'il redouble).
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub date_entree: Option<Date>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Admis {
    pub admission: AdmissionRecueId,
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub matricule: String,
    pub fiche_connue: bool,
    /// L'élève était déjà inscrit cette année : le dossier l'a rejoint.
    pub rejoint: bool,
    pub niveau: String,
    pub redoublant: bool,
}

/// L'année qui suit `code` (« 2026-2027 » → « 2027-2028 »).
pub(crate) fn annee_suivante(code: &str) -> Option<String> {
    let debut: i32 = code.get(..4)?.parse().ok()?;
    Some(format!("{}-{}", debut + 1, debut + 2))
}

/// À l'accueil : inscrit l'élève d'un dossier de fin d'année dans l'année qui suit, au niveau
/// de la décision (admis : le niveau suivant ; redouble : le même, redoublant). Sans doublon de
/// fiche ; un dossier se reçoit une fois.
pub async fn recevoir_fin_d_annee(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeAdmission,
) -> Result<Admis, Erreur> {
    let entree = Entree {
        niveau: d.niveau.clone(),
        serie: d.serie.clone(),
        date: d.date_entree,
        ..Entree::default()
    };
    recevoir_admission(pool, ctx, d.annee, &d.dossier, &entree).await
}

/// Un dossier de fin d'année que ce serveur sait lire, venu d'une autre école, décision prise.
fn verifier_admission(ctx: &Contexte, dossier: &DossierFinAnnee) -> Result<(), Erreur> {
    if dossier.format != FORMAT_FIN_ANNEE {
        return Err(Erreur::validation(
            "DOSSIER_FORMAT_INCONNU",
            format!(
                "Ce dossier est au format {} ; ce serveur lit le format {FORMAT_FIN_ANNEE}.",
                dossier.format
            ),
        ));
    }
    if dossier.ecole_origine == ctx.ecole_id.0 {
        return Err(Erreur::validation(
            "TRANSFERT_MEME_ECOLE",
            "Ce dossier vient de cette école : l'élève se réinscrit ici.",
        ));
    }
    if dossier.decision == DecisionFinAnnee::EnAttenteExamen {
        return Err(Erreur::metier(
            "DECISION_EN_ATTENTE",
            "L'élève attend le résultat de son examen : la décision n'est pas encore définitive.",
        ));
    }
    Ok(())
}

/// Le niveau et la série où mène la décision du dossier ; aucun si le dossier ne le dit pas.
pub(crate) fn niveau_de_la_decision(d: &DossierFinAnnee) -> Option<(String, Option<String>)> {
    if d.decision == DecisionFinAnnee::Redouble {
        Some((d.niveau.clone(), d.serie.clone()))
    } else {
        d.niveau_suivant
            .clone()
            .map(|n| (n, d.serie_suivante.clone()))
    }
}

/// [`recevoir_fin_d_annee`], avec le choix d'un élève déjà connu et son contact.
pub async fn recevoir_admission(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    dossier: &DossierFinAnnee,
    entree: &Entree,
) -> Result<Admis, Erreur> {
    verifier_admission(ctx, dossier)?;
    let prevu = niveau_de_la_decision(dossier);
    let niveau = entree
        .niveau
        .clone()
        .or(prevu.as_ref().map(|p| p.0.clone()));
    let serie = entree.serie.clone().or_else(|| {
        prevu
            .filter(|p| Some(&p.0) == niveau.as_ref())
            .and_then(|p| p.1)
    });
    let f = &dossier.eleve;
    let fiche = etat_civil(f)?;
    let contenu = serde_json::to_value(dossier).map_err(Erreur::technique)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(TRANSFERT)?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let code_annee = sqlx::query_scalar!(
            "SELECT a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id WHERE s.id = $1",
            annee.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if annee_suivante(&dossier.annee).as_deref() != Some(code_annee.as_str()) {
            return Err(Erreur::metier(
                "ANNEE_NON_SUIVANTE",
                format!(
                    "Ce dossier clôt l'année {} : il se reçoit dans l'année qui la suit.",
                    dossier.annee
                ),
            ));
        }
        verrouiller_dossier(&mut tx, dossier.inscription_origine.0).await?;
        let deja = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM admission_recue
                               WHERE ecole_id = $1 AND inscription_origine_id = $2
                                 AND deleted_at IS NULL) AS "existe!""#,
            ctx.ecole_id.0,
            dossier.inscription_origine.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if deja {
            return Err(Erreur::Conflit {
                code: "DOSSIER_DEJA_RECU",
                message: "Ce dossier de fin d'année a déjà été reçu.".into(),
            });
        }
        let demande = DemandeInscription {
            annee,
            eleve: EleveAInscrire::Recu(f.id),
            redoublant: dossier.decision == DecisionFinAnnee::Redouble,
            niveau: niveau.clone().unwrap_or_default(),
            serie: serie.clone(),
            date_entree: entree.date,
        };
        let redoublant = demande.redoublant;
        let place = placer(&mut tx, ctx, (f, &fiche), entree, demande).await?;
        let occupee = sqlx::query_scalar!(
            "SELECT ecole_origine_nom FROM admission_recue
              WHERE inscription_id = $1 AND deleted_at IS NULL",
            place.inscription.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(ecole) = occupee {
            return Err(Erreur::metier(
                "AUTRE_DOSSIER_RECU",
                format!(
                    "Cet élève a déjà un dossier de fin d'année ({ecole}) : retirer d'abord celui-là."
                ),
            ));
        }
        let admission = AdmissionRecueId::nouveau();
        sqlx::query!(
            "INSERT INTO admission_recue (id, ecole_id, annee_scolaire_id, inscription_id,
                                          ecole_origine_id, ecole_origine_nom, annee_origine,
                                          inscription_origine_id, decision, dossier, recu_par,
                                          modifie_par, appareil_id, rejoint)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11, $12, $13)",
            admission.0,
            ctx.ecole_id.0,
            annee.0,
            place.inscription.0,
            dossier.ecole_origine,
            dossier.ecole_origine_nom.trim(),
            dossier.annee,
            dossier.inscription_origine.0,
            dossier.decision.as_str(),
            contenu,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
            place.rejoint
        )
        .execute(&mut *tx)
        .await?;
        noter_contact(&mut tx, ctx, place.inscription, entree.tuteur.as_ref()).await?;
        let niveau = sqlx::query_scalar!(
            "SELECT n.code FROM inscription i JOIN niveau n ON n.id = i.niveau_id WHERE i.id = $1",
            place.inscription.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Admis {
            admission,
            inscription: place.inscription,
            eleve: place.eleve,
            matricule: place.matricule,
            fiche_connue: place.fiche_connue,
            rejoint: place.rejoint,
            niveau,
            redoublant,
        })
    })
    .await
}

// --- Partis sans exeat (TR2b, D-044 point 9) ---------------------------------------------

/// Un élève inscrit qui ne vient plus.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PartiSansExeat {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: String,
    /// Le dernier jour où il était là à un appel (aucun : jamais vu depuis son entrée).
    pub derniere_presence: Option<Date>,
    /// Les jours d'appel de sa classe depuis, où il était absent à chaque appel.
    pub jours_d_absence: i64,
}

/// Les élèves inscrits absents depuis plus de `delai_abandon_jours` jours de cours (les jours
/// où sa classe a fait l'appel **[HYPOTHÈSE]** : un jour sans appel ne dit rien), au jour
/// `au`. Une liste pour la direction, qui statue (départ « abandon ») ; rien ne change seul.
pub async fn partis_sans_exeat(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    au: Date,
) -> Result<Vec<PartiSansExeat>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("eleve.gerer")?;
    absents_de_longue_duree(&mut cx, ctx, annee, au, None).await
}

/// La même liste, ou le seul élève `inscription` ; droits déjà vérifiés.
pub(crate) async fn absents_de_longue_duree(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    au: Date,
    inscription: Option<InscriptionId>,
) -> Result<Vec<PartiSansExeat>, Erreur> {
    let lignes = sqlx::query!(
        r#"WITH eleves AS (
               SELECT i.id, i.classe_id, i.date_entree, e.nom, e.prenom, c.nom AS classe,
                      y.delai_abandon_jours
                 FROM inscription i
                 JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
                 JOIN eleve e ON e.id = i.eleve_id
                 JOIN classe c ON c.id = i.classe_id
                WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit'
                  AND ($4::uuid IS NULL OR i.id = $4) AND i.deleted_at IS NULL
                  -- Présent au dernier jour d'appel de sa classe : rien à compter.
                  AND EXISTS (SELECT 1 FROM absence x
                               WHERE x.inscription_id = i.id AND x.type = 'absence'
                                 AND x.deleted_at IS NULL
                                 AND x.date = (SELECT max(z.date) FROM appel z
                                                WHERE z.classe_id = i.classe_id AND z.date <= $3
                                                  AND z.deleted_at IS NULL))),
           appels AS (
               SELECT el.id AS inscription, ap.date,
                      bool_or(NOT EXISTS (
                          SELECT 1 FROM absence a
                           WHERE a.inscription_id = el.id AND a.date = ap.date
                             AND a.type = 'absence' AND a.deleted_at IS NULL
                             AND (a.demi_journee = 'journee' OR ap.demi_journee = 'journee'
                                  OR a.demi_journee = ap.demi_journee)
                             AND (ap.attribution_id IS NULL
                                  OR a.attribution_id IS NOT DISTINCT FROM ap.attribution_id)))
                        AS present
                 FROM eleves el
                 JOIN appel ap ON ap.classe_id = el.classe_id AND ap.deleted_at IS NULL
                                AND ap.date >= el.date_entree AND ap.date <= $3
                GROUP BY el.id, ap.date),
           dernieres AS (
               SELECT inscription, max(date) FILTER (WHERE present) AS derniere
                 FROM appels GROUP BY inscription)
           SELECT el.id, el.nom, el.prenom, el.classe, d.derniere AS "derniere?",
                  (SELECT count(*) FROM appels p WHERE p.inscription = el.id
                      AND (d.derniere IS NULL OR p.date > d.derniere)) AS "jours!"
             FROM eleves el
             JOIN dernieres d ON d.inscription = el.id
            WHERE (SELECT count(*) FROM appels p WHERE p.inscription = el.id
                      AND (d.derniere IS NULL OR p.date > d.derniere)) > el.delai_abandon_jours
            ORDER BY 6 DESC, el.nom, el.prenom"#,
        annee.0,
        ctx.ecole_id.0,
        au,
        inscription.map(|i| i.0)
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|l| PartiSansExeat {
            inscription: InscriptionId(l.id),
            nom: l.nom,
            prenom: l.prenom,
            classe: l.classe,
            derniere_presence: l.derniere,
            jours_d_absence: l.jours,
        })
        .collect())
}
