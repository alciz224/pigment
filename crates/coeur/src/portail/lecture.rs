//! P2 : ce que le parent et l'élève lisent sur leur portail (SERVICES.md « Sous-étape P2 » ;
//! D72, D73, D75, D77, D79, D68).
//!
//! Ces lectures tournent au cloud, sur les copies reçues des écoles : elles prennent le
//! compte de la personne, pas un contexte d'école, car un parent voit ses enfants dans
//! toutes ses écoles. L'accès vient de la fiche liée au compte — une tutelle ouverte au
//! portail pour le parent, la fiche élève pour l'élève — puis de la permission `portail.*`
//! de son rôle dans l'école, ajustements de l'école compris.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{
    Consequence, DemiJournee, StatutAbsence, StatutAnnee, StatutInscription, StatutNote,
    StatutPaiement, TypeAbsence,
};
use domaine::id::{EcoleId, EleveId, InscriptionId, UtilisateurId};
use domaine::{annee::Centiemes, droits::permissions_effectives};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::evaluation::bulletins::{BulletinVue, charger};
use crate::finances::compte::{Compte, compte_de};
use crate::finances::impayes::situation;

pub const NOTES: &str = "portail.notes_consulter";
pub const BULLETINS: &str = "portail.bulletins_consulter";
pub const ABSENCES: &str = "portail.absences_consulter";
pub const FINANCES: &str = "portail.finances_consulter";
pub const DEMANDER: &str = "portail.demande_envoyer";
/// La boîte de réception (T6 P4, D132).
pub const MESSAGES: &str = "portail.messages_consulter";
/// Les sanctions visibles (T7, D120).
pub const DISCIPLINE: &str = domaine::discipline::PORTAIL;
/// Les résultats des examens blancs publiés (M11, D110) et des examens nationaux (D111).
pub const EXAMENS: &str = "portail.examens_consulter";
/// L'emploi du temps de la semaine, avec ses changements (M9b, D105).
pub const EMPLOI_DU_TEMPS: &str = "portail.emploi_du_temps_consulter";
const PORTAIL: [&str; 9] = [
    NOTES,
    BULLETINS,
    ABSENCES,
    FINANCES,
    DEMANDER,
    MESSAGES,
    DISCIPLINE,
    EXAMENS,
    EMPLOI_DU_TEMPS,
];

/// Comment la personne voit cette inscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lien {
    Parent,
    Eleve,
}

/// Une inscription visible sur le portail.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InscriptionVisible {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom: String,
    pub prenom: String,
    /// Le numéro d'un homonyme dans la classe (D88).
    pub suffixe: Option<i16>,
    pub ecole: String,
    pub annee: String,
    pub statut_annee: StatutAnnee,
    pub annee_du: Date,
    pub annee_au: Date,
    pub statut: StatutInscription,
    pub niveau: String,
    pub classe: Option<String>,
    pub lien: Lien,
    /// Ce que le portail permet dans cette école (`portail.*`, demandes comprises).
    pub lectures: Vec<String>,
    /// D77 : la dernière réception de l'école par le cloud.
    pub a_jour_au: Option<OffsetDateTime>,
}

/// Les droits d'une personne sur une inscription.
pub(crate) struct Acces {
    pub ecole: EcoleId,
    pub inscription: Uuid,
    pub eleve: Uuid,
    pub annee: Uuid,
    pub fin_annee: Date,
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
}

pub(crate) async fn compte_actif(
    cx: &mut PgConnection,
    utilisateur: UtilisateurId,
) -> Result<(), Erreur> {
    let actif = sqlx::query_scalar!(
        "SELECT actif FROM utilisateur WHERE id = $1 AND deleted_at IS NULL",
        utilisateur.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    match actif {
        None => Err(Erreur::Introuvable { entite: "compte" }),
        Some(false) => Err(Erreur::metier(
            "COMPTE_DESACTIVE",
            "Ce compte a été désactivé. Voir la direction.",
        )),
        Some(true) => Ok(()),
    }
}

/// Les lectures du portail permises dans l'école, selon le lien.
pub(crate) async fn lectures(
    cx: &mut PgConnection,
    ecole: EcoleId,
    utilisateur: UtilisateurId,
    lien: Lien,
) -> Result<BTreeSet<String>, Erreur> {
    let catalogue = droits::catalogue(cx).await?;
    // Seul le rôle du portail compte ici : un parent qui enseigne dans l'école ne lit pas
    // davantage sur son portail.
    let mut s = droits::situation(cx, ecole, utilisateur).await?;
    s.affectations.clear();
    s.est_parent = lien == Lien::Parent;
    s.est_eleve = lien == Lien::Eleve;
    let mut p = permissions_effectives(&catalogue, &s);
    p.retain(|p| PORTAIL.contains(&p.as_str()));
    Ok(p)
}

pub(crate) async fn a_jour_au(
    cx: &mut PgConnection,
    ecole: EcoleId,
) -> Result<Option<OffsetDateTime>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT recu_le FROM etat_synchro WHERE partenaire_id = $1 AND deleted_at IS NULL",
        ecole.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .flatten())
}

/// D79 : sans lien, la réponse est la même que pour une inscription qui n'existe pas.
pub(crate) async fn acces(
    cx: &mut PgConnection,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    permission: &str,
) -> Result<Acces, Erreur> {
    compte_actif(cx, utilisateur).await?;
    let i = sqlx::query!(
        r#"SELECT i.ecole_id, i.eleve_id, i.annee_scolaire_id, y.date_fin,
                  EXISTS (SELECT 1 FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
                           WHERE t.inscription_id = i.id AND t.acces_portail
                             AND t.deleted_at IS NULL AND u.deleted_at IS NULL
                             AND u.utilisateur_id = $2) AS "parent!",
                  EXISTS (SELECT 1 FROM eleve e
                           WHERE e.id = i.eleve_id AND e.deleted_at IS NULL
                             AND e.utilisateur_id = $2) AS "eleve!"
             FROM inscription i JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
            WHERE i.id = $1 AND i.deleted_at IS NULL"#,
        inscription.0,
        utilisateur.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    let lien = if i.eleve {
        Lien::Eleve
    } else if i.parent {
        Lien::Parent
    } else {
        return Err(Erreur::Introuvable {
            entite: "inscription",
        });
    };
    let ecole = EcoleId(i.ecole_id);
    let lectures = lectures(cx, ecole, utilisateur, lien).await?;
    if !lectures.contains(permission) {
        return Err(Erreur::interdit(permission));
    }
    Ok(Acces {
        ecole,
        inscription: inscription.0,
        eleve: i.eleve_id,
        annee: i.annee_scolaire_id,
        fin_annee: i.date_fin,
        lien,
        a_jour_au: a_jour_au(cx, ecole).await?,
    })
}

/// Les inscriptions de l'élève dans l'école pour l'année : la chaîne d'un changement de
/// classe (D63) se lit en entier.
pub(crate) async fn chaine(cx: &mut PgConnection, a: &Acces) -> Result<Vec<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT id FROM inscription
          WHERE eleve_id = $1 AND ecole_id = $2 AND annee_scolaire_id = $3
            AND deleted_at IS NULL",
        a.eleve,
        a.ecole.0,
        a.annee
    )
    .fetch_all(&mut *cx)
    .await?)
}

// --- Inscriptions visibles ----------------------------------------------------------------------

/// Les inscriptions que la personne voit, de la plus récente à la plus ancienne.
pub async fn enfants(
    pool: &PgPool,
    utilisateur: UtilisateurId,
) -> Result<Vec<InscriptionVisible>, Erreur> {
    let mut cx = pool.acquire().await?;
    compte_actif(&mut cx, utilisateur).await?;
    let lignes = sqlx::query!(
        r#"SELECT i.id, i.ecole_id, i.eleve_id, e.nom, e.prenom, s.nom AS ecole, a.libelle AS annee,
                  n.libelle AS niveau, c.nom AS "classe?", i.suffixe_homonyme, i.statut,
                  y.statut AS statut_annee, y.date_debut, y.date_fin,
                  (e.utilisateur_id IS NOT DISTINCT FROM $1) AS "eleve!"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN ecole s ON s.id = i.ecole_id
             JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
             JOIN annee a ON a.id = y.annee_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.deleted_at IS NULL
              AND (e.utilisateur_id = $1
                   OR EXISTS (SELECT 1 FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
                               WHERE t.inscription_id = i.id AND t.acces_portail
                                 AND t.deleted_at IS NULL AND u.deleted_at IS NULL
                                 AND u.utilisateur_id = $1))
            ORDER BY y.date_debut DESC, i.date_entree DESC, e.nom, e.prenom, i.id"#,
        utilisateur.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut lus: BTreeMap<(Uuid, bool), Vec<String>> = BTreeMap::new();
    let mut a_jour: BTreeMap<Uuid, Option<OffsetDateTime>> = BTreeMap::new();
    let mut v = Vec::with_capacity(lignes.len());
    for l in lignes {
        let lien = if l.eleve { Lien::Eleve } else { Lien::Parent };
        let ecole = EcoleId(l.ecole_id);
        if let Entry::Vacant(e) = lus.entry((l.ecole_id, l.eleve)) {
            e.insert(
                lectures(&mut cx, ecole, utilisateur, lien)
                    .await?
                    .into_iter()
                    .collect(),
            );
        }
        if let Entry::Vacant(e) = a_jour.entry(l.ecole_id) {
            e.insert(a_jour_au(&mut cx, ecole).await?);
        }
        v.push(InscriptionVisible {
            inscription: l.id.into(),
            eleve: l.eleve_id.into(),
            nom: l.nom,
            prenom: l.prenom,
            suffixe: l.suffixe_homonyme,
            ecole: l.ecole,
            annee: l.annee,
            statut_annee: l.statut_annee.parse()?,
            annee_du: l.date_debut,
            annee_au: l.date_fin,
            statut: l.statut.parse()?,
            niveau: l.niveau,
            classe: l.classe,
            lien,
            lectures: lus[&(l.ecole_id, l.eleve)].clone(),
            a_jour_au: a_jour[&l.ecole_id],
        });
    }
    Ok(v)
}

// --- Notes ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct NotePortail {
    pub date: Date,
    pub periode: String,
    pub matiere: String,
    pub evaluation: String,
    pub note_sur: Centiemes,
    pub statut: StatutNote,
    pub valeur: Option<Centiemes>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NotesPortail {
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
    pub notes: Vec<NotePortail>,
}

/// **[HYPOTHÈSE]** Une note se voit dès sa saisie, même si la période est encore ouverte ;
/// les « non saisie » ne se montrent pas. La note d'une épreuve d'examen blanc attend, elle, la
/// publication de l'examen (D-105) : sinon la famille connaît le résultat avant l'école.
pub async fn notes(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
) -> Result<NotesPortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, NOTES).await?;
    let ids = chaine(&mut cx, &a).await?;
    let notes = sqlx::query!(
        r#"SELECT v.date, p.libelle AS periode, m.libelle AS matiere, v.libelle AS evaluation,
                  (v.note_sur * 100)::int8 AS "note_sur!", n.statut,
                  (n.valeur * 100)::int8 AS "valeur?"
             FROM note n
             JOIN evaluation v ON v.id = n.evaluation_id
             JOIN calendrier_periode k ON k.id = v.calendrier_periode_id
             JOIN periode p ON p.id = k.periode_id
             JOIN attribution t ON t.id = v.attribution_id
             JOIN programme g ON g.id = t.programme_id
             JOIN matiere m ON m.id = g.matiere_id
             LEFT JOIN epreuve_examen_blanc b ON b.id = v.epreuve_examen_blanc_id
             LEFT JOIN session_examen_blanc s ON s.id = b.session_id
            WHERE n.inscription_id = ANY($1) AND n.deleted_at IS NULL
              AND v.deleted_at IS NULL AND n.statut <> 'non_saisie'
              AND (s.id IS NULL OR s.statut = 'publiee')
            ORDER BY v.date DESC, m.libelle, v.id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|n| {
        Ok(NotePortail {
            date: n.date,
            periode: n.periode,
            matiere: n.matiere,
            evaluation: n.evaluation,
            note_sur: Centiemes::depuis_centiemes(n.note_sur),
            statut: n.statut.parse()?,
            valeur: n.valeur.map(Centiemes::depuis_centiemes),
        })
    })
    .collect::<Result<_, Erreur>>()?;
    Ok(NotesPortail {
        lien: a.lien,
        a_jour_au: a.a_jour_au,
        notes,
    })
}

// --- Bulletins -----------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct BulletinsPortail {
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
    /// D68 : vide si la délivrance est bloquée par un impayé ; `blocage` dit pourquoi.
    pub bulletins: Vec<BulletinVue>,
    pub blocage: Option<String>,
}

/// Les bulletins valides de l'année, si l'école les délivre à la date `le`.
pub async fn bulletins(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    le: Date,
) -> Result<BulletinsPortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, BULLETINS).await?;
    let s = situation(&mut cx, a.ecole, a.inscription, a.eleve, a.annee, le).await?;
    if s.consequences
        .contains(&Consequence::BloquerDelivranceBulletin)
    {
        return Ok(BulletinsPortail {
            lien: a.lien,
            a_jour_au: a.a_jour_au,
            bulletins: Vec::new(),
            blocage: Some(domaine::finances::message_de_blocage(
                Consequence::BloquerDelivranceBulletin,
                s.compte.impaye,
            )),
        });
    }
    let ids = chaine(&mut cx, &a).await?;
    let choisis = sqlx::query_scalar!(
        "SELECT b.id FROM bulletin b JOIN calendrier_periode k ON k.id = b.calendrier_periode_id
          WHERE b.inscription_id = ANY($1) AND b.statut = 'valide' AND b.deleted_at IS NULL
          ORDER BY k.date_debut, b.id",
        &ids
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut bulletins = Vec::with_capacity(choisis.len());
    for id in choisis {
        bulletins.extend(charger(&mut cx, a.ecole, Some(id), None).await?);
    }
    Ok(BulletinsPortail {
        lien: a.lien,
        a_jour_au: a.a_jour_au,
        bulletins,
        blocage: None,
    })
}

// --- Examens ------------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExamenBlancPortail {
    pub session: String,
    pub periode: String,
    pub moyenne: Option<Centiemes>,
    pub base_notation: Centiemes,
    pub rang: Option<u32>,
    pub candidats: i64,
    pub mention: Option<String>,
    pub publie_le: OffsetDateTime,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExamensPortail {
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
    /// Les sessions publiées seulement (D110) ; une session rouverte disparaît jusqu'à sa
    /// republication.
    pub examens_blancs: Vec<ExamenBlancPortail>,
    /// Les relevés officiels de l'élève (son parcours, D111).
    pub examens_nationaux: Vec<crate::examens::nationaux::ReleveVue>,
}

pub async fn examens(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
) -> Result<ExamensPortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, EXAMENS).await?;
    let ids = chaine(&mut cx, &a).await?;
    let examens_blancs = sqlx::query!(
        r#"SELECT s.libelle, p.libelle AS periode, (r.moyenne * 100)::int8 AS moyenne,
                  (r.base_notation * 100)::int8 AS "base!", r.rang, m.libelle AS "mention?",
                  r.date_generation,
                  (SELECT count(*) FROM resultat_examen_blanc x
                    WHERE x.session_id = s.id AND x.statut = 'valide'
                      AND x.deleted_at IS NULL) AS "candidats!"
             FROM resultat_examen_blanc r
             JOIN session_examen_blanc s ON s.id = r.session_id
             JOIN calendrier_periode cp ON cp.id = s.calendrier_periode_id
             JOIN periode p ON p.id = cp.periode_id
             LEFT JOIN mention m ON m.id = r.mention_id
            WHERE r.inscription_id = ANY($1) AND r.statut = 'valide' AND r.deleted_at IS NULL
              AND s.statut = 'publiee' AND s.deleted_at IS NULL
            ORDER BY s.date_debut, s.libelle"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| ExamenBlancPortail {
        session: r.libelle,
        periode: r.periode,
        moyenne: r.moyenne.map(Centiemes::depuis_centiemes),
        base_notation: Centiemes::depuis_centiemes(r.base),
        rang: r.rang.map(|r| r as u32),
        candidats: r.candidats,
        mention: r.mention,
        publie_le: r.date_generation,
    })
    .collect();
    let examens_nationaux = crate::examens::nationaux::releves_de(&mut cx, a.eleve).await?;
    Ok(ExamensPortail {
        lien: a.lien,
        a_jour_au: a.a_jour_au,
        examens_blancs,
        examens_nationaux,
    })
}

// --- Assiduité -----------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AbsencePortail {
    pub date: Date,
    pub demi_journee: DemiJournee,
    pub type_absence: TypeAbsence,
    pub statut: StatutAbsence,
    pub motif: Option<String>,
    pub minutes_retard: Option<i16>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DispensePortail {
    pub matiere: String,
    pub date_debut: Date,
    pub date_fin: Date,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AssiduitePortail {
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
    pub absences: Vec<AbsencePortail>,
    pub dispenses: Vec<DispensePortail>,
}

pub async fn assiduite(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
) -> Result<AssiduitePortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, ABSENCES).await?;
    let ids = chaine(&mut cx, &a).await?;
    let absences = sqlx::query!(
        r#"SELECT a.date, a.demi_journee, a.type, a.statut, m.libelle AS "motif?",
                  a.minutes_retard
             FROM absence a LEFT JOIN motif_absence m ON m.id = a.motif_absence_id
            WHERE a.inscription_id = ANY($1) AND a.deleted_at IS NULL
            ORDER BY a.date DESC, a.demi_journee, a.id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(AbsencePortail {
            date: r.date,
            demi_journee: r.demi_journee.parse()?,
            type_absence: r.r#type.parse()?,
            statut: r.statut.parse()?,
            motif: r.motif,
            minutes_retard: r.minutes_retard,
        })
    })
    .collect::<Result<_, Erreur>>()?;
    let dispenses = sqlx::query_as!(
        DispensePortail,
        "SELECT m.libelle AS matiere, d.date_debut, d.date_fin
           FROM dispense d JOIN matiere m ON m.id = d.matiere_id
          WHERE d.inscription_id = ANY($1) AND d.deleted_at IS NULL
          ORDER BY d.date_debut DESC, d.id",
        &ids
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(AssiduitePortail {
        lien: a.lien,
        a_jour_au: a.a_jour_au,
        absences,
        dispenses,
    })
}

// --- Discipline (T7, D120) -----------------------------------------------------------------------

/// Une sanction vue par la famille : nature, motif, dates. Jamais la description interne de
/// l'incident ni les autres élèves impliqués (D120).
#[derive(Debug, Clone, serde::Serialize)]
pub struct SanctionPortail {
    pub sanction: Uuid,
    pub type_sanction: String,
    pub nature: domaine::enums::NatureSanction,
    pub motif: String,
    pub date_decision: Date,
    pub date_debut: Option<Date>,
    pub date_fin: Option<Date>,
    pub etat: domaine::discipline::EtatSanction,
    /// Le recours envoyé sur elle, s'il y en a un : `envoyee`, `prise_en_charge`, `refusee`.
    pub recours: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DisciplinePortail {
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
    pub sanctions: Vec<SanctionPortail>,
}

/// Les sanctions visibles sur le portail, non annulées (D120).
pub async fn discipline(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
) -> Result<DisciplinePortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, DISCIPLINE).await?;
    let ids = chaine(&mut cx, &a).await?;
    let le = OffsetDateTime::now_utc().date();
    let sanctions = sqlx::query!(
        r#"SELECT s.id, t.libelle, t.nature, s.motif, s.date_decision, s.date_debut, s.date_fin,
                  (SELECT coalesce(r.statut, 'envoyee') FROM demande_portail d
                     LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id
                                                AND r.deleted_at IS NULL
                    WHERE d.sanction_id = s.id AND d.deleted_at IS NULL AND d.retiree_le IS NULL
                    ORDER BY d.envoyee_le DESC LIMIT 1) AS recours
             FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
            WHERE s.inscription_id = ANY($1) AND s.visible_famille AND s.statut = 'prononcee'
              AND s.deleted_at IS NULL AND NOT discipline_archivee(s.annee_scolaire_id)
            ORDER BY s.date_decision DESC, s.id DESC"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(SanctionPortail {
            sanction: r.id,
            type_sanction: r.libelle,
            nature: r.nature.parse()?,
            motif: r.motif,
            date_decision: r.date_decision,
            date_debut: r.date_debut,
            date_fin: r.date_fin,
            etat: domaine::discipline::etat_sanction(
                domaine::enums::StatutSanction::Prononcee,
                r.date_decision,
                r.date_debut.zip(r.date_fin),
                le,
            ),
            recours: r.recours,
        })
    })
    .collect::<Result<_, Erreur>>()?;
    Ok(DisciplinePortail {
        lien: a.lien,
        a_jour_au: a.a_jour_au,
        sanctions,
    })
}

// --- Finances ------------------------------------------------------------------------------------

/// Un reçu, réduit à la part de cet élève (un reçu peut payer pour une fratrie).
#[derive(Debug, Clone, serde::Serialize)]
pub struct RecuPortail {
    pub numero: String,
    pub date: Date,
    pub mode: String,
    pub statut: StatutPaiement,
    pub montant_eleve: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FinancesPortail {
    pub lien: Lien,
    pub a_jour_au: Option<OffsetDateTime>,
    pub compte: Compte,
    pub recus: Vec<RecuPortail>,
}

pub async fn finances(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    le: Date,
) -> Result<FinancesPortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, FINANCES).await?;
    let compte = compte_de(
        &mut cx,
        a.ecole,
        InscriptionId(a.inscription),
        a.eleve,
        a.annee,
        a.fin_annee,
        le,
    )
    .await?;
    let recus = sqlx::query!(
        r#"SELECT p.numero_recu, p.date_paiement, m.libelle AS mode, p.statut,
                  sum(l.montant)::int8 AS "montant!"
             FROM paiement p
             JOIN paiement_ligne l ON l.paiement_id = p.id AND l.deleted_at IS NULL
             JOIN frais_du f ON f.id = l.frais_du_id
             JOIN mode_paiement m ON m.id = p.mode_paiement_id
            WHERE f.eleve_id = $1 AND f.ecole_id = $2 AND f.annee_scolaire_id = $3
              AND p.deleted_at IS NULL
            GROUP BY p.id, m.libelle
            ORDER BY p.date_paiement DESC, p.numero_recu DESC"#,
        a.eleve,
        a.ecole.0,
        a.annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(RecuPortail {
            numero: r.numero_recu,
            date: r.date_paiement,
            mode: r.mode,
            statut: r.statut.parse()?,
            montant_eleve: r.montant,
        })
    })
    .collect::<Result<_, Erreur>>()?;
    Ok(FinancesPortail {
        lien: a.lien,
        a_jour_au: a.a_jour_au,
        compte,
        recus,
    })
}

// --- Emploi du temps (M9b) ------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct JourPortail {
    pub date: Date,
    /// La classe n'a pas cours (jour de repos, férié, vacances…) : le libellé.
    pub sans_cours: Option<String>,
    pub seances: Vec<crate::emploi_du_temps::jour::SeanceDuJour>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SemainePortail {
    pub du: Date,
    pub au: Date,
    pub a_jour_au: Option<OffsetDateTime>,
    pub jours: Vec<JourPortail>,
}

/// Une journée de la classe : jour sans cours, ou ses séances et leurs changements.
async fn jour_de_classe(
    cx: &mut PgConnection,
    annee: Uuid,
    classe: Option<Uuid>,
    date: Date,
) -> Result<JourPortail, Erreur> {
    let Some(c) = classe else {
        return Ok(JourPortail {
            date,
            sans_cours: None,
            seances: Vec::new(),
        });
    };
    let sans_cours = sqlx::query_scalar!(
        r#"SELECT CASE WHEN pas_de_cours($1, $2, 'apres_midi') IS NOT NULL
                       THEN pas_de_cours($1, $2, 'matin') END AS libelle"#,
        c,
        date
    )
    .fetch_one(&mut *cx)
    .await?;
    let filtre = crate::emploi_du_temps::jour::Filtre {
        classe: Some(c),
        enseignant: None,
        salle: None,
    };
    Ok(JourPortail {
        date,
        sans_cours,
        seances: crate::emploi_du_temps::jour::jour_de(cx, annee, date, &filtre).await?,
    })
}

/// Le jour `le` de la classe, ou rien si aucun cours n'est prévu autour (pas d'emploi du temps) :
/// un parent ne lit pas « pas de cours » d'une école qui n'a pas publié le sien.
pub(crate) async fn journee(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    le: Date,
) -> Result<Option<JourPortail>, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, EMPLOI_DU_TEMPS).await?;
    let classe = sqlx::query_scalar!(
        "SELECT classe_id FROM inscription WHERE id = $1",
        a.inscription
    )
    .fetch_one(&mut *cx)
    .await?;
    let jour = jour_de_classe(&mut cx, a.annee, classe, le).await?;
    if jour.sans_cours.is_some() || !jour.seances.is_empty() {
        return Ok(Some(jour));
    }
    // Une séance par semaine suffit : elle tombe à trois jours au plus, avant ou après.
    for n in (-3..=3).filter(|n| *n != 0) {
        let autre = le + time::Duration::days(n);
        if !jour_de_classe(&mut cx, a.annee, classe, autre)
            .await?
            .seances
            .is_empty()
        {
            return Ok(Some(jour));
        }
    }
    Ok(None)
}

/// La semaine (du lundi au dimanche) qui contient cette date, pour la classe de l'élève : les
/// séances annulées, remplacées ou déplacées y sont marquées (D105).
pub async fn emploi_du_temps(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: InscriptionId,
    le: Date,
) -> Result<SemainePortail, Erreur> {
    let mut cx = pool.acquire().await?;
    let a = acces(&mut cx, utilisateur, inscription, EMPLOI_DU_TEMPS).await?;
    let classe = sqlx::query_scalar!(
        "SELECT classe_id FROM inscription WHERE id = $1",
        a.inscription
    )
    .fetch_one(&mut *cx)
    .await?;
    let du = le - time::Duration::days(i64::from(le.weekday().number_days_from_monday()));
    let au = du + time::Duration::days(6);
    let mut jours = Vec::with_capacity(7);
    for n in 0..7 {
        let date = du + time::Duration::days(n);
        jours.push(jour_de_classe(&mut cx, a.annee, classe, date).await?);
    }
    Ok(SemainePortail {
        du,
        au,
        a_jour_au: a.a_jour_au,
        jours,
    })
}
