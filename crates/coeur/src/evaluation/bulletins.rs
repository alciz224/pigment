//! Après la clôture : appréciations, distinctions, lecture des bulletins et des réouvertures
//! (D43, D160 ; SERVICES.md « Sous-étape E2 »).

use std::collections::BTreeMap;

use domaine::annee::Centiemes;
use domaine::enums::{StatutBulletin, TypeDistinction};
use domaine::id::{
    BulletinId, BulletinLigneId, CalendrierPeriodeId, ClasseId, DistinctionId, EcoleId,
    InscriptionId, ReouvertureId,
};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::periodes::lire_periode;
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::scolarite::facultatif;

fn bulletin_annule() -> Erreur {
    Erreur::metier(
        "BULLETIN_ANNULE",
        "Ce bulletin est annulé : un nouveau sera fait à la fermeture de la réouverture.",
    )
}

/// `bulletin.apprecier_toutes`, ou `bulletin.apprecier_siennes` si `sienne` le dit.
async fn exiger_appreciation(
    cx: &mut PgConnection,
    ctx: &Contexte,
    sienne: impl AsyncFnOnce(&mut PgConnection) -> Result<bool, Erreur>,
) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger("bulletin.apprecier_toutes").is_ok() {
        return Ok(());
    }
    d.exiger("bulletin.apprecier_siennes")?;
    if !sienne(cx).await? {
        return Err(Erreur::interdit("bulletin.apprecier_toutes"));
    }
    Ok(())
}

async fn titulaire(cx: &mut PgConnection, ctx: &Contexte, classe: Uuid) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM classe c JOIN enseignant n ON n.id = c.titulaire_id
                           WHERE c.id = $1 AND n.utilisateur_id = $2 AND n.deleted_at IS NULL)
                  AS "oui!""#,
        classe,
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// L'appréciation générale (le titulaire de la classe). Texte vide : effacée. Renvoie la
/// nouvelle version.
pub async fn apprecier_bulletin(
    pool: &PgPool,
    ctx: &Contexte,
    bulletin: BulletinId,
    version: i64,
    texte: &str,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let v = ecrire_generale(&mut tx, ctx, bulletin, version, texte).await?;
        tx.commit().await?;
        Ok(v)
    })
    .await
}

/// L'appréciation générale, dans la transaction de l'appelant (écran « Bulletins »).
pub(crate) async fn ecrire_generale(
    tx: &mut PgConnection,
    ctx: &Contexte,
    bulletin: BulletinId,
    version: i64,
    texte: &str,
) -> Result<i64, Erreur> {
    let texte = facultatif(Some(texte));
    let b = sqlx::query!(
        "SELECT annee_scolaire_id, classe_id, statut FROM bulletin
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        bulletin.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "bulletin" })?;
    exiger_appreciation(tx, ctx, async |cx| titulaire(cx, ctx, b.classe_id).await).await?;
    annee_ouverte(tx, ctx, b.annee_scolaire_id).await?;
    if b.statut == StatutBulletin::Annule.as_str() {
        return Err(bulletin_annule());
    }
    let v = sqlx::query_scalar!(
        "UPDATE bulletin SET appreciation = $3, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND version = $2 RETURNING version",
        bulletin.0,
        version,
        texte.as_deref(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Erreur::modifiee_entre_temps)?;
    Ok(v)
}

/// L'appréciation d'une matière (l'enseignant actuel de la matière dans la classe).
pub async fn apprecier_matiere(
    pool: &PgPool,
    ctx: &Contexte,
    ligne: BulletinLigneId,
    version: i64,
    texte: &str,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let v = ecrire_matiere(&mut tx, ctx, ligne, version, texte).await?;
        tx.commit().await?;
        Ok(v)
    })
    .await
}

/// L'appréciation d'une matière, dans la transaction de l'appelant (écran « Bulletins »).
pub(crate) async fn ecrire_matiere(
    tx: &mut PgConnection,
    ctx: &Contexte,
    ligne: BulletinLigneId,
    version: i64,
    texte: &str,
) -> Result<i64, Erreur> {
    let texte = facultatif(Some(texte));
    let l = sqlx::query!(
        "SELECT l.matiere_id, b.annee_scolaire_id, b.classe_id, b.statut
               FROM bulletin_ligne l JOIN bulletin b ON b.id = l.bulletin_id
              WHERE l.id = $1 AND l.ecole_id = $2 AND l.deleted_at IS NULL
                FOR UPDATE OF l FOR SHARE OF b",
        ligne.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "ligne du bulletin",
    })?;
    exiger_appreciation(tx, ctx, async |cx| {
            Ok(sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM attribution a JOIN enseignant n ON n.id = a.enseignant_id
                                     JOIN programme p ON p.id = a.programme_id
                                   WHERE a.classe_id = $1 AND p.matiere_id = $2
                                     AND a.deleted_at IS NULL AND n.utilisateur_id = $3)
                          AS "oui!""#,
                l.classe_id,
                l.matiere_id,
                ctx.utilisateur_id.0
            )
            .fetch_one(&mut *cx)
            .await?)
        })
        .await?;
    annee_ouverte(tx, ctx, l.annee_scolaire_id).await?;
    if l.statut == StatutBulletin::Annule.as_str() {
        return Err(bulletin_annule());
    }
    let v = sqlx::query_scalar!(
        "UPDATE bulletin_ligne SET appreciation = $3, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND version = $2 RETURNING version",
        ligne.0,
        version,
        texte.as_deref(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Erreur::modifiee_entre_temps)?;
    Ok(v)
}

// --- Distinctions (D160) -----------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeDistinction {
    pub inscription: InscriptionId,
    pub periode: CalendrierPeriodeId,
    pub distinction: TypeDistinction,
    pub motif: Option<String>,
}

/// Recopie la distinction (ou son absence) sur le bulletin valide de l'élève, s'il existe.
async fn recopier(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: Uuid,
    periode: Uuid,
    distinction: Option<&str>,
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE bulletin SET distinction = $3, modifie_par = $4, appareil_id = $5
          WHERE inscription_id = $1 AND calendrier_periode_id = $2 AND statut = 'valide'
            AND deleted_at IS NULL AND distinction IS DISTINCT FROM $3",
        inscription,
        periode,
        distinction,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Accorde (ou change) la distinction d'un élève pour une période. Jamais automatique.
pub async fn accorder_distinction(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDistinction,
) -> Result<DistinctionId, Erreur> {
    let motif = facultatif(d.motif.as_deref());
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("distinction.accorder")?;
        let p = lire_periode(&mut tx, ctx, d.periode.0).await?;
        annee_ouverte(&mut tx, ctx, p.annee).await?;
        sqlx::query_scalar!(
            "SELECT id FROM calendrier_periode WHERE id = $1 FOR SHARE",
            p.id
        )
        .fetch_one(&mut *tx)
        .await?;
        let i = sqlx::query!(
            r#"SELECT c.cycle_id AS "cycle?" FROM inscription i
                 LEFT JOIN classe c ON c.id = i.classe_id
                WHERE i.id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id = $3
                  AND i.deleted_at IS NULL FOR SHARE OF i"#,
            d.inscription.0,
            ctx.ecole_id.0,
            p.annee
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
        if i.cycle != Some(p.cycle) {
            return Err(Erreur::metier(
                "DISTINCTION_HORS_CLASSE",
                "L'élève doit être dans une classe du cycle de cette période.",
            ));
        }
        let existante = sqlx::query_scalar!(
            "SELECT id FROM distinction
              WHERE inscription_id = $1 AND calendrier_periode_id = $2 AND deleted_at IS NULL
              FOR UPDATE",
            d.inscription.0,
            p.id
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = match existante {
            Some(id) => {
                sqlx::query!(
                    "UPDATE distinction SET type = $2, motif = $3, accordee_par = $4,
                                            modifie_par = $4, appareil_id = $5
                      WHERE id = $1",
                    id,
                    d.distinction.as_str(),
                    motif.as_deref(),
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                id
            }
            None => {
                let id = Uuid::now_v7();
                sqlx::query!(
                    "INSERT INTO distinction (id, ecole_id, annee_scolaire_id, inscription_id,
                                              calendrier_id, calendrier_periode_id, type, motif,
                                              accordee_par, modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10)",
                    id,
                    ctx.ecole_id.0,
                    p.annee,
                    d.inscription.0,
                    p.calendrier,
                    p.id,
                    d.distinction.as_str(),
                    motif.as_deref(),
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                id
            }
        };
        recopier(
            &mut tx,
            ctx,
            d.inscription.0,
            p.id,
            Some(d.distinction.as_str()),
        )
        .await?;
        tx.commit().await?;
        Ok(DistinctionId(id))
    })
    .await
}

pub async fn retirer_distinction(
    pool: &PgPool,
    ctx: &Contexte,
    distinction: DistinctionId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("distinction.accorder")?;
        let d = sqlx::query!(
            "SELECT inscription_id, calendrier_periode_id FROM distinction
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            distinction.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "distinction",
        })?;
        let p = lire_periode(&mut tx, ctx, d.calendrier_periode_id).await?;
        annee_ouverte(&mut tx, ctx, p.annee).await?;
        sqlx::query_scalar!(
            "SELECT id FROM calendrier_periode WHERE id = $1 FOR SHARE",
            p.id
        )
        .fetch_one(&mut *tx)
        .await?;
        let retiree = sqlx::query!(
            "UPDATE distinction SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE id = $1 AND deleted_at IS NULL",
            distinction.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if retiree == 0 {
            return Err(Erreur::Introuvable {
                entite: "distinction",
            });
        }
        recopier(&mut tx, ctx, d.inscription_id, p.id, None).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Lectures -----------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct LigneBulletin {
    pub id: BulletinLigneId,
    pub version: i64,
    pub matiere: String,
    pub coefficient: Option<Centiemes>,
    /// Vide : non classée.
    pub moyenne: Option<Centiemes>,
    pub compte_dans_moyenne: bool,
    pub rang: Option<i32>,
    pub moyenne_classe: Option<Centiemes>,
    pub enseignant: Option<String>,
    pub appreciation: Option<String>,
    /// D118 : la ligne « Conduite » (sans matière), quand elle compte dans la moyenne.
    pub conduite: bool,
}

/// D120 : une sanction recopiée sur le bulletin, si l'école les affiche.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SanctionDuBulletin {
    pub type_sanction: String,
    pub nature: domaine::enums::NatureSanction,
    pub date_decision: time::Date,
    pub date_debut: Option<time::Date>,
    pub date_fin: Option<time::Date>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BulletinVue {
    pub id: BulletinId,
    pub version: i64,
    pub statut: StatutBulletin,
    pub inscription: InscriptionId,
    pub classe: ClasseId,
    pub periode: CalendrierPeriodeId,
    pub matricule: Option<String>,
    pub nom: String,
    pub prenom: String,
    pub suffixe_homonyme: Option<i16>,
    pub base_notation: Centiemes,
    pub moyenne_generale: Option<Centiemes>,
    /// Toujours figé ; à imprimer selon `afficher_rang` (D44).
    pub rang: Option<i32>,
    pub afficher_rang: bool,
    pub effectif_classe: i32,
    pub moyenne_classe: Option<Centiemes>,
    pub moyenne_max: Option<Centiemes>,
    pub moyenne_min: Option<Centiemes>,
    pub mention: Option<String>,
    /// Proposée d'après la mention, jamais écrite d'office.
    pub appreciation_proposee: Option<String>,
    pub distinction: Option<TypeDistinction>,
    pub appreciation: Option<String>,
    pub date_generation: OffsetDateTime,
    /// D56 : toujours figés ; à imprimer selon `afficher_absences`.
    pub absences_justifiees: i32,
    pub absences_non_justifiees: i32,
    pub retards: i32,
    pub departs_anticipes: i32,
    pub afficher_absences: bool,
    /// D118 : figée ; vide si la conduite n'est pas active ou pas saisie.
    pub note_conduite: Option<Centiemes>,
    /// D122 : jours d'exclusion temporaire de la période, comptés à part des absences.
    pub jours_exclusion: i32,
    /// D120 : vide si l'école n'affiche pas les sanctions sur le bulletin.
    pub sanctions: Option<Vec<SanctionDuBulletin>>,
    pub lignes: Vec<LigneBulletin>,
}

/// Qui lit tous les bulletins : la direction et le censeur (D-022 point 5), et qui accorde les
/// distinctions (D-087). `Ok(false)` : seulement ceux des classes où l'on enseigne ou dont on
/// est titulaire (`bulletin.apprecier_siennes`).
pub(crate) async fn lit_tous_les_bulletins(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<bool, Erreur> {
    let d = droits::de(cx, ctx).await?;
    if [
        "bulletin.apprecier_toutes",
        "periode.cloturer",
        "distinction.accorder",
    ]
    .iter()
    .any(|p| d.exiger(p).is_ok())
    {
        return Ok(true);
    }
    d.exiger("bulletin.apprecier_siennes")?;
    Ok(false)
}

pub(crate) async fn exiger_lecture(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
) -> Result<(), Erreur> {
    if lit_tous_les_bulletins(cx, ctx).await? {
        return Ok(());
    }
    let la_sienne = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM enseignant n
                           WHERE n.utilisateur_id = $2 AND n.deleted_at IS NULL
                             AND (EXISTS (SELECT 1 FROM classe c WHERE c.id = $1 AND c.titulaire_id = n.id)
                                  OR EXISTS (SELECT 1 FROM attribution a WHERE a.classe_id = $1
                                               AND a.enseignant_id = n.id AND a.deleted_at IS NULL)))
                  AS "oui!""#,
        classe,
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !la_sienne {
        return Err(Erreur::interdit("bulletin.apprecier_toutes"));
    }
    Ok(())
}

/// Les bulletins choisis : un seul (`id`), ou les bulletins valides d'une classe.
pub(crate) async fn charger(
    cx: &mut PgConnection,
    ecole: EcoleId,
    id: Option<Uuid>,
    classe: Option<(Uuid, Uuid)>,
) -> Result<Vec<BulletinVue>, Erreur> {
    let (classe, periode) = classe.unzip();
    let lignes_b = sqlx::query!(
        r#"SELECT b.id, b.version, b.statut, b.inscription_id, b.classe_id, b.calendrier_periode_id,
                  m.matricule AS "matricule?", e.nom, e.prenom, i.suffixe_homonyme,
                  (b.base_notation * 100)::int8 AS "base!",
                  (b.moyenne_generale * 100)::int8 AS "moyenne?", b.rang, k.afficher_rang,
                  b.effectif_classe, (b.moyenne_classe * 100)::int8 AS "moyenne_classe?",
                  (b.moyenne_max * 100)::int8 AS "moyenne_max?",
                  (b.moyenne_min * 100)::int8 AS "moyenne_min?",
                  x.libelle AS "mention?", x.appreciation_proposee AS "proposee?",
                  b.distinction, b.appreciation, b.date_generation, b.absences_justifiees,
                  b.absences_non_justifiees, b.retards, b.departs_anticipes,
                  y.afficher_absences_bulletin, (b.note_conduite * 100)::int8 AS "note_conduite?",
                  b.jours_exclusion, b.sanctions
             FROM bulletin b
             JOIN annee_scolaire y ON y.id = b.annee_scolaire_id
             JOIN inscription i ON i.id = b.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             JOIN calendrier k ON k.id = b.calendrier_id
             LEFT JOIN matricule_ecole m ON m.eleve_id = e.id AND m.ecole_id = b.ecole_id
                                        AND m.deleted_at IS NULL
             LEFT JOIN mention x ON x.id = b.mention_id
            WHERE b.ecole_id = $1 AND b.deleted_at IS NULL
              AND ($2::uuid IS NULL OR b.id = $2)
              AND ($3::uuid IS NULL OR (b.classe_id = $3 AND b.calendrier_periode_id = $4
                                        AND b.statut = 'valide'))
            ORDER BY e.nom_recherche, i.suffixe_homonyme NULLS FIRST, b.id"#,
        ecole.0,
        id,
        classe,
        periode
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = lignes_b.iter().map(|b| b.id).collect();
    let mut lignes: BTreeMap<Uuid, Vec<LigneBulletin>> = BTreeMap::new();
    for l in sqlx::query!(
        r#"SELECT l.id, l.version, l.bulletin_id, l.libelle,
                  (l.coefficient * 100)::int8 AS "coefficient?", (l.moyenne * 100)::int8 AS "moyenne?",
                  l.compte_dans_moyenne, l.rang_matiere,
                  (l.moyenne_classe_matiere * 100)::int8 AS "moyenne_classe?",
                  l.enseignant_nom, l.appreciation, l.conduite
             FROM bulletin_ligne l LEFT JOIN matiere m ON m.id = l.matiere_id
            WHERE l.bulletin_id = ANY($1) AND l.deleted_at IS NULL
            ORDER BY l.bulletin_id, l.conduite, m.code"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    {
        lignes.entry(l.bulletin_id).or_default().push(LigneBulletin {
            id: l.id.into(),
            version: l.version,
            matiere: l.libelle,
            coefficient: l.coefficient.map(Centiemes::depuis_centiemes),
            moyenne: l.moyenne.map(Centiemes::depuis_centiemes),
            compte_dans_moyenne: l.compte_dans_moyenne,
            rang: l.rang_matiere,
            moyenne_classe: l.moyenne_classe.map(Centiemes::depuis_centiemes),
            enseignant: l.enseignant_nom,
            appreciation: l.appreciation,
            conduite: l.conduite,
        });
    }
    lignes_b
        .into_iter()
        .map(|b| {
            Ok(BulletinVue {
                id: b.id.into(),
                version: b.version,
                statut: b.statut.parse()?,
                inscription: b.inscription_id.into(),
                classe: b.classe_id.into(),
                periode: b.calendrier_periode_id.into(),
                matricule: b.matricule,
                nom: b.nom,
                prenom: b.prenom,
                suffixe_homonyme: b.suffixe_homonyme,
                base_notation: Centiemes::depuis_centiemes(b.base),
                moyenne_generale: b.moyenne.map(Centiemes::depuis_centiemes),
                rang: b.rang,
                afficher_rang: b.afficher_rang,
                effectif_classe: b.effectif_classe,
                moyenne_classe: b.moyenne_classe.map(Centiemes::depuis_centiemes),
                moyenne_max: b.moyenne_max.map(Centiemes::depuis_centiemes),
                moyenne_min: b.moyenne_min.map(Centiemes::depuis_centiemes),
                mention: b.mention,
                appreciation_proposee: b.proposee,
                distinction: b.distinction.as_deref().map(str::parse).transpose()?,
                appreciation: b.appreciation,
                date_generation: b.date_generation,
                absences_justifiees: b.absences_justifiees,
                absences_non_justifiees: b.absences_non_justifiees,
                retards: b.retards,
                departs_anticipes: b.departs_anticipes,
                afficher_absences: b.afficher_absences_bulletin,
                note_conduite: b.note_conduite.map(Centiemes::depuis_centiemes),
                jours_exclusion: b.jours_exclusion,
                sanctions: b
                    .sanctions
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(Erreur::technique)?,
                lignes: lignes.remove(&b.id).unwrap_or_default(),
            })
        })
        .collect()
}

/// Les bulletins valides d'une classe pour une période, par ordre alphabétique.
pub async fn bulletins(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    periode: CalendrierPeriodeId,
) -> Result<Vec<BulletinVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    exiger_lecture(&mut cx, ctx, classe.0).await?;
    charger(&mut cx, ctx.ecole_id, None, Some((classe.0, periode.0))).await
}

/// Un bulletin, valide ou annulé.
pub async fn bulletin(
    pool: &PgPool,
    ctx: &Contexte,
    id: BulletinId,
) -> Result<BulletinVue, Erreur> {
    let mut cx = pool.acquire().await?;
    let b = charger(&mut cx, ctx.ecole_id, Some(id.0), None)
        .await?
        .pop()
        .ok_or(Erreur::Introuvable { entite: "bulletin" })?;
    exiger_lecture(&mut cx, ctx, b.classe.0).await?;
    Ok(b)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ReouvertureVue {
    pub id: ReouvertureId,
    pub classe: ClasseId,
    pub classe_nom: String,
    pub motif: String,
    pub ouverte_par: String,
    pub ouverte_le: OffsetDateTime,
    pub fermee_le: Option<OffsetDateTime>,
}

/// Les réouvertures de la période, en cours d'abord. **[HYPOTHÈSE]** `periode.cloturer`,
/// `reouverture.ouvrir` ou `reouverture.fermer`.
pub async fn reouvertures(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
) -> Result<Vec<ReouvertureVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("reouverture.ouvrir").is_err() && d.exiger("reouverture.fermer").is_err() {
        d.exiger("periode.cloturer")?;
    }
    Ok(sqlx::query!(
        r#"SELECT r.id, r.classe_id, c.nom, r.motif, u.prenom || ' ' || u.nom AS "par!",
                  r.ouverte_le, r.fermee_le
             FROM reouverture_periode r
             JOIN classe c ON c.id = r.classe_id
             JOIN utilisateur u ON u.id = r.ouverte_par
            WHERE r.calendrier_periode_id = $1 AND r.ecole_id = $2 AND r.deleted_at IS NULL
            ORDER BY r.fermee_le IS NOT NULL, r.ouverte_le DESC"#,
        periode.0,
        ctx.ecole_id.0
    )
    .map(|r| ReouvertureVue {
        id: r.id.into(),
        classe: r.classe_id.into(),
        classe_nom: r.nom,
        motif: r.motif,
        ouverte_par: r.par,
        ouverte_le: r.ouverte_le,
        fermee_le: r.fermee_le,
    })
    .fetch_all(&mut *cx)
    .await?)
}
