//! Lectures de la discipline (D120, D121). `discipline.consulter` : tout ;
//! `discipline.consulter_siennes` : les incidents qu'on a signalés et les sanctions des
//! élèves de ses classes. Les autres élèves impliqués ne sont jamais nommés à une famille.

use domaine::discipline::{
    ARCHIVES, CONDUITE, CONDUITE_SIENNES, CONSEIL, CONSULTER, CONSULTER_SIENNES, EtatSanction,
    MAJEURE, MINEURE, MINEURE_SIENNES, Niveau, PARAMETRER, SIGNALER, etat_sanction,
};
use domaine::enums::{
    CategorieFaute, GraviteFaute, MoyenInformation, NatureSanction, RoleImplication, StatutIncident,
};
use domaine::id::{AnneeScolaireId, ConseilDisciplineId, IncidentId, InscriptionId, SanctionId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

/// Qui a un rôle en discipline (signaler, sanctionner, consulter, paramétrer) lit les types.
pub(crate) async fn exiger_un_droit(cx: &mut PgConnection, ctx: &Contexte) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    let un = [
        SIGNALER,
        MINEURE,
        MINEURE_SIENNES,
        MAJEURE,
        CONSULTER,
        CONSULTER_SIENNES,
        PARAMETRER,
        CONSEIL,
        ARCHIVES,
        CONDUITE,
        CONDUITE_SIENNES,
    ]
    .iter()
    .any(|p| d.exiger(p).is_ok());
    if un {
        Ok(())
    } else {
        Err(Erreur::interdit(CONSULTER))
    }
}

/// D121 : la discipline d'une année est archivée dès qu'une année suivante est clôturée ;
/// elle n'est plus lue qu'avec `discipline.archives_consulter`.
async fn archivee(cx: &mut PgConnection, annee: AnneeScolaireId) -> Result<bool, Erreur> {
    Ok(
        sqlx::query_scalar!(r#"SELECT discipline_archivee($1) AS "oui!""#, annee.0)
            .fetch_one(&mut *cx)
            .await?,
    )
}

/// `true` : tout ; `false` : seulement ce qui est à soi.
async fn portee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<bool, Erreur> {
    let archives = archivee(cx, annee).await?;
    let d = droits::de(cx, ctx).await?;
    if archives {
        d.exiger(ARCHIVES)?;
        return Ok(true);
    }
    if d.exiger(CONSULTER).is_ok() {
        return Ok(true);
    }
    d.exiger(CONSULTER_SIENNES)
        .map_err(|_| Erreur::interdit(CONSULTER))?;
    Ok(false)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImpliqueVue {
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub role: RoleImplication,
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct IncidentVue {
    pub id: IncidentId,
    pub version: i64,
    pub date: Date,
    pub heure: Option<Time>,
    pub lieu: Option<String>,
    pub type_faute: String,
    pub categorie: CategorieFaute,
    pub gravite: GraviteFaute,
    pub description: String,
    pub statut: StatutIncident,
    pub signale_par: String,
    pub impliques: Vec<ImpliqueVue>,
}

/// Le registre des incidents de l'année, du plus récent au plus ancien.
pub async fn incidents(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<IncidentVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let tout = portee(&mut cx, ctx, annee).await?;
    let lignes = sqlx::query!(
        r#"SELECT i.id, i.version, i.date, i.heure, i.lieu, f.libelle, f.categorie, f.gravite,
                  i.description, i.statut, u.prenom || ' ' || u.nom AS "signale_par!"
             FROM incident i JOIN type_faute f ON f.id = i.type_faute_id
             JOIN utilisateur u ON u.id = i.signale_par
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.deleted_at IS NULL
              AND ($3 OR i.signale_par = $4)
            ORDER BY i.date DESC, i.heure DESC NULLS LAST, i.id DESC"#,
        ctx.ecole_id.0,
        annee.0,
        tout,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = lignes.iter().map(|l| l.id).collect();
    let impliques = sqlx::query!(
        r#"SELECT m.incident_id, m.inscription_id, e.nom, e.prenom, c.nom AS "classe?", m.role,
                  m.commentaire
             FROM implication m JOIN inscription i ON i.id = m.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE m.incident_id = ANY($1) AND m.deleted_at IS NULL
            ORDER BY m.role, e.nom, e.prenom, m.id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|l| {
            Ok(IncidentVue {
                id: IncidentId(l.id),
                version: l.version,
                date: l.date,
                heure: l.heure,
                lieu: l.lieu,
                type_faute: l.libelle,
                categorie: l.categorie.parse()?,
                gravite: l.gravite.parse()?,
                description: l.description,
                statut: l.statut.parse()?,
                signale_par: l.signale_par,
                impliques: impliques
                    .iter()
                    .filter(|m| m.incident_id == l.id)
                    .map(|m| {
                        Ok(ImpliqueVue {
                            inscription: InscriptionId(m.inscription_id),
                            nom: m.nom.clone(),
                            prenom: m.prenom.clone(),
                            classe: m.classe.clone(),
                            role: m.role.parse()?,
                            commentaire: m.commentaire.clone(),
                        })
                    })
                    .collect::<Result<_, Erreur>>()?,
            })
        })
        .collect()
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SanctionVue {
    pub id: SanctionId,
    pub version: i64,
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub type_sanction: String,
    pub nature: NatureSanction,
    pub niveau: Niveau,
    pub motif: String,
    /// Ce que la famille en voit, fixé quand on l'a prononcée (D120, D-099).
    pub visible: bool,
    pub date_decision: Date,
    pub date_debut: Option<Date>,
    pub date_fin: Option<Date>,
    pub etat: EtatSanction,
    pub decidee_par: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub tuteur_informe_le: Option<OffsetDateTime>,
    pub moyen_information: Option<MoyenInformation>,
    /// **[AMÉLIORATION]** Sanction majeure à venir dont le tuteur n'est pas encore informé.
    pub tuteur_a_informer: bool,
    pub incident: Option<IncidentId>,
    pub conseil: Option<ConseilDisciplineId>,
    pub motif_annulation: Option<String>,
}

/// Les sanctions de l'année, ou d'un élève (toute sa chaîne d'inscriptions de l'année).
pub async fn sanctions(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    inscription: Option<InscriptionId>,
) -> Result<Vec<SanctionVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let tout = portee(&mut cx, ctx, annee).await?;
    let aujourd_hui = OffsetDateTime::now_utc().date();
    sqlx::query!(
        r#"SELECT s.id, s.version, s.inscription_id, e.nom, e.prenom, c.nom AS "classe?",
                  t.libelle, t.nature, s.motif, s.visible_famille, s.date_decision, s.date_debut, s.date_fin,
                  s.statut, u.prenom || ' ' || u.nom AS "decidee_par!", s.tuteur_informe_le,
                  s.moyen_information, s.incident_id, s.conseil_discipline_id,
                  s.motif_annulation
             FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
             JOIN inscription i ON i.id = s.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             JOIN utilisateur u ON u.id = s.decidee_par
            WHERE s.ecole_id = $1 AND s.annee_scolaire_id = $2 AND s.deleted_at IS NULL
              AND ($3::uuid IS NULL OR s.inscription_id IN (SELECT inscriptions_de_la_chaine($3)))
              AND ($4 OR EXISTS (SELECT 1 FROM attribution a JOIN enseignant n ON n.id = a.enseignant_id
                                  WHERE a.classe_id = i.classe_id AND n.utilisateur_id = $5
                                    AND a.deleted_at IS NULL AND n.deleted_at IS NULL))
            ORDER BY s.date_decision DESC, s.id DESC"#,
        ctx.ecole_id.0,
        annee.0,
        inscription.map(|i| i.0),
        tout,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let nature: NatureSanction = l.nature.parse()?;
        let dates = l.date_debut.zip(l.date_fin);
        let etat = etat_sanction(l.statut.parse()?, l.date_decision, dates, aujourd_hui);
        Ok(SanctionVue {
            id: SanctionId(l.id),
            version: l.version,
            inscription: InscriptionId(l.inscription_id),
            nom: l.nom,
            prenom: l.prenom,
            classe: l.classe,
            type_sanction: l.libelle,
            nature,
            niveau: nature.niveau(),
            motif: l.motif,
            visible: l.visible_famille,
            date_decision: l.date_decision,
            date_debut: l.date_debut,
            date_fin: l.date_fin,
            etat,
            decidee_par: l.decidee_par,
            tuteur_informe_le: l.tuteur_informe_le,
            moyen_information: l.moyen_information.as_deref().map(str::parse).transpose()?,
            tuteur_a_informer: nature.niveau() >= Niveau::Majeure
                && l.tuteur_informe_le.is_none()
                && etat == EtatSanction::AVenir,
            incident: l.incident_id.map(IncidentId),
            conseil: l.conseil_discipline_id.map(ConseilDisciplineId),
            motif_annulation: l.motif_annulation,
        })
    })
    .collect()
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ConseilVue {
    pub id: ConseilDisciplineId,
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub date: Date,
    pub membres: String,
    #[serde(with = "time::serde::rfc3339")]
    pub tuteur_convoque_le: OffsetDateTime,
    pub tuteur_present: bool,
    pub eleve_entendu: bool,
    pub avis: String,
    pub sanction_proposee: Option<String>,
}

/// Les conseils de discipline de l'année (`discipline.consulter` ou `conseil_discipline.gerer`).
pub async fn conseils(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<ConseilVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let archives = archivee(&mut cx, annee).await?;
    let d = droits::de(&mut cx, ctx).await?;
    if archives {
        d.exiger(ARCHIVES)?;
    } else if d.exiger(CONSEIL).is_err() {
        d.exiger(CONSULTER)?;
    }
    Ok(sqlx::query!(
        r#"SELECT c.id, c.inscription_id, e.nom, e.prenom, c.date, c.membres,
                  c.tuteur_convoque_le, c.tuteur_present, c.eleve_entendu, c.avis,
                  t.libelle AS "propose?"
             FROM conseil_discipline c JOIN inscription i ON i.id = c.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN type_sanction t ON t.id = c.type_sanction_propose_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY c.date DESC, c.id DESC"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| ConseilVue {
        id: ConseilDisciplineId(l.id),
        inscription: InscriptionId(l.inscription_id),
        nom: l.nom,
        prenom: l.prenom,
        date: l.date,
        membres: l.membres,
        tuteur_convoque_le: l.tuteur_convoque_le,
        tuteur_present: l.tuteur_present,
        eleve_entendu: l.eleve_entendu,
        avis: l.avis,
        sanction_proposee: l.propose,
    })
    .collect())
}
