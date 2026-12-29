//! Clôture d'une période, bulletins figés, réouverture classe par classe (D43, D44, D45,
//! D46 ; SERVICES.md « Sous-étape E2 »).
//!
//! Ordre des verrous : l'année en partage, puis la période **pour modification** (`FOR NO KEY
//! UPDATE`), puis la réouverture, puis les bulletins. Les saisies (notes, évaluations,
//! distinctions) prennent la période en partage : une clôture ou une réouverture les attend,
//! et elles voient ensuite le nouvel état.

use std::collections::{BTreeMap, BTreeSet};

use domaine::id::{CalendrierPeriodeId, ClasseId, InscriptionId, ReouvertureId};
use domaine::valeurs::Texte;
use sqlx::PgConnection;
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::lecture::resultats_de_la_classe;
use super::reouverture_en_cours;
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

/// Une période du calendrier d'un cycle.
pub(crate) struct PeriodeLue {
    pub id: Uuid,
    pub annee: Uuid,
    pub calendrier: Uuid,
    pub cycle: Uuid,
    pub fin: Date,
}

/// La période, sans verrou (l'année se verrouille d'abord).
pub(crate) async fn lire_periode(
    cx: &mut PgConnection,
    ctx: &Contexte,
    periode: Uuid,
) -> Result<PeriodeLue, Erreur> {
    let p = sqlx::query!(
        "SELECT cp.annee_scolaire_id, cp.calendrier_id, k.cycle_id, cp.date_fin
           FROM calendrier_periode cp JOIN calendrier k ON k.id = cp.calendrier_id
          WHERE cp.id = $1 AND cp.ecole_id = $2 AND cp.deleted_at IS NULL",
        periode,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "periode" })?;
    Ok(PeriodeLue {
        id: periode,
        annee: p.annee_scolaire_id,
        calendrier: p.calendrier_id,
        cycle: p.cycle_id,
        fin: p.date_fin,
    })
}

/// Verrouille la période pour en changer l'état ; renvoie `cloturee`.
async fn verrouiller_periode(cx: &mut PgConnection, periode: Uuid) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT cloturee FROM calendrier_periode WHERE id = $1 FOR NO KEY UPDATE",
        periode
    )
    .fetch_one(&mut *cx)
    .await?)
}

// --- Notes non saisies --------------------------------------------------------------------

/// Des notes « non saisie » d'une matière dans une classe.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NotesManquantes {
    pub classe: ClasseId,
    pub classe_nom: String,
    pub matiere: String,
    pub nombre: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BilanCloture {
    /// Bulletins faits (à faire, pour `preparer_cloture`).
    pub bulletins: i64,
    pub notes_non_saisies: Vec<NotesManquantes>,
}

/// Les évaluations de la période sans note pour un élève de la classe inscrit à leur date, et
/// qui aura un bulletin : présent à la fin de la période, ou passé dans une autre classe. On ne
/// réclame rien pour un élève parti de l'école avant (E-127).
pub(crate) async fn notes_manquantes(
    cx: &mut PgConnection,
    periode: Uuid,
) -> Result<Vec<NotesManquantes>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT c.id, c.nom, m.libelle, count(*) AS "nombre!"
             FROM evaluation e
             JOIN classe c ON c.id = e.classe_id
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id
             JOIN matiere m ON m.id = p.matiere_id
             JOIN inscription i ON i.classe_id = e.classe_id AND i.deleted_at IS NULL
                               AND e.date >= i.date_entree
                               AND (i.date_sortie IS NULL OR e.date <= i.date_sortie)
             JOIN calendrier_periode cp ON cp.id = e.calendrier_periode_id
                               AND (i.date_sortie IS NULL OR i.date_sortie >= cp.date_fin
                                    OR EXISTS (SELECT 1 FROM inscription s
                                                WHERE s.inscription_origine_id = i.id
                                                  AND s.deleted_at IS NULL))
            WHERE e.calendrier_periode_id = $1 AND e.deleted_at IS NULL
              -- Un examen blanc publié n'attend plus de note (D-105).
              AND NOT EXISTS (SELECT 1 FROM epreuve_examen_blanc b
                               JOIN session_examen_blanc x ON x.id = b.session_id
                              WHERE b.id = e.epreuve_examen_blanc_id AND x.statut = 'publiee')
              AND NOT EXISTS (SELECT 1 FROM note n WHERE n.evaluation_id = e.id
                                AND n.inscription_id = i.id AND n.deleted_at IS NULL)
            GROUP BY c.id, c.nom, m.libelle, m.code
            ORDER BY c.nom, m.code"#,
        periode
    )
    .map(|r| NotesManquantes {
        classe: r.id.into(),
        classe_nom: r.nom,
        matiere: r.libelle,
        nombre: r.nombre,
    })
    .fetch_all(&mut *cx)
    .await?)
}

async fn eleves_a_la_fin(cx: &mut PgConnection, p: &PeriodeLue) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM inscription i JOIN classe c ON c.id = i.classe_id
            WHERE c.annee_scolaire_id = $1 AND c.cycle_id = $2 AND c.deleted_at IS NULL
              AND i.deleted_at IS NULL AND i.date_entree <= $3
              AND (i.date_sortie IS NULL OR i.date_sortie >= $3)"#,
        p.annee,
        p.cycle,
        p.fin
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Ce que la clôture ferait : bulletins à faire, notes non saisies. N'écrit rien.
pub async fn preparer_cloture(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
) -> Result<BilanCloture, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("periode.cloturer")?;
    let p = lire_periode(&mut cx, ctx, periode.0).await?;
    Ok(BilanCloture {
        bulletins: eleves_a_la_fin(&mut cx, &p).await?,
        notes_non_saisies: notes_manquantes(&mut cx, p.id).await?,
    })
}

// --- Génération des bulletins ---------------------------------------------------------------

/// Fait les bulletins de la classe pour la période : un par élève présent dans la classe le
/// dernier jour de la période qui n'a pas encore de bulletin valide. Valeurs copiées (D43) ;
/// rangs et moyennes de classe sur toute la classe (D44). Les appréciations du dernier
/// bulletin annulé de l'élève sont reprises **[HYPOTHÈSE]**.
async fn generer_bulletins(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
    p: &PeriodeLue,
) -> Result<i64, Erreur> {
    let r = resultats_de_la_classe(
        cx,
        ctx,
        ClasseId(classe),
        CalendrierPeriodeId(p.id),
        Some(p.fin),
    )
    .await?;
    let ids: Vec<Uuid> = r.eleves.iter().map(|e| e.inscription.0).collect();
    let deja: BTreeSet<Uuid> = sqlx::query_scalar!(
        "SELECT inscription_id FROM bulletin
          WHERE inscription_id = ANY($1) AND calendrier_periode_id = $2
            AND statut = 'valide' AND deleted_at IS NULL",
        &ids,
        p.id
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect();
    let eleves: Vec<_> = r
        .eleves
        .iter()
        .filter(|e| !deja.contains(&e.inscription.0))
        .collect();
    if eleves.is_empty() {
        return Ok(0);
    }
    let a_faire: Vec<Uuid> = eleves.iter().map(|e| e.inscription.0).collect();

    let enseignants: BTreeMap<Uuid, String> = sqlx::query!(
        r#"SELECT a.programme_id, n.prenom || ' ' || n.nom AS "nom!"
             FROM attribution a JOIN enseignant n ON n.id = a.enseignant_id
            WHERE a.classe_id = $1 AND a.deleted_at IS NULL"#,
        classe
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|a| (a.programme_id, a.nom))
    .collect();
    let distinctions: BTreeMap<Uuid, String> = sqlx::query!(
        "SELECT inscription_id, type FROM distinction
          WHERE inscription_id = ANY($1) AND calendrier_periode_id = $2 AND deleted_at IS NULL",
        &a_faire,
        p.id
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|d| (d.inscription_id, d.r#type))
    .collect();
    // Le dernier bulletin annulé de chaque élève, pour reprendre ses appréciations.
    let anciens = sqlx::query!(
        "SELECT DISTINCT ON (inscription_id) id, inscription_id, appreciation FROM bulletin
          WHERE inscription_id = ANY($1) AND calendrier_periode_id = $2 AND statut = 'annule'
          ORDER BY inscription_id, date_generation DESC, id DESC",
        &a_faire,
        p.id
    )
    .fetch_all(&mut *cx)
    .await?;
    let ancien_de: BTreeMap<Uuid, (Uuid, Option<String>)> = anciens
        .into_iter()
        .map(|b| (b.inscription_id, (b.id, b.appreciation)))
        .collect();
    let anciens_ids: Vec<Uuid> = ancien_de.values().map(|v| v.0).collect();
    let anciennes_lignes: BTreeMap<(Uuid, Uuid), String> = sqlx::query!(
        r#"SELECT bulletin_id, matiere_id AS "matiere_id!", appreciation AS "appreciation!"
             FROM bulletin_ligne
            WHERE bulletin_id = ANY($1) AND appreciation IS NOT NULL AND matiere_id IS NOT NULL
              AND deleted_at IS NULL"#,
        &anciens_ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| ((l.bulletin_id, l.matiere_id), l.appreciation))
    .collect();

    // Bulletins.
    let mut b_id = Vec::new();
    let mut b_inscription = Vec::new();
    let mut b_moyenne: Vec<Option<i64>> = Vec::new();
    let mut b_rang: Vec<Option<i32>> = Vec::new();
    let mut b_mention: Vec<Option<Uuid>> = Vec::new();
    let mut b_distinction: Vec<Option<String>> = Vec::new();
    let mut b_appreciation: Vec<Option<String>> = Vec::new();
    let mut b_conduite: Vec<Option<i64>> = Vec::new();
    // D118 : la ligne « Conduite » quand elle compte dans la moyenne.
    let mut c_id = Vec::new();
    let mut c_bulletin = Vec::new();
    let mut c_moyenne = Vec::new();
    let mut c_rang: Vec<Option<i32>> = Vec::new();
    // Lignes.
    let mut l_id = Vec::new();
    let mut l_bulletin = Vec::new();
    let mut l_matiere = Vec::new();
    let mut l_programme = Vec::new();
    let mut l_libelle = Vec::new();
    let mut l_coefficient = Vec::new();
    let mut l_moyenne: Vec<Option<i64>> = Vec::new();
    let mut l_rang: Vec<Option<i32>> = Vec::new();
    let mut l_moyenne_classe: Vec<Option<i64>> = Vec::new();
    let mut l_enseignant: Vec<Option<String>> = Vec::new();
    let mut l_appreciation: Vec<Option<String>> = Vec::new();
    for e in &eleves {
        let id = Uuid::now_v7();
        let ancien = ancien_de.get(&e.inscription.0);
        b_id.push(id);
        b_inscription.push(e.inscription.0);
        b_moyenne.push(e.moyenne_generale.map(|m| m.en_centiemes()));
        b_rang.push(e.rang.map(|r| r as i32));
        b_mention.push(e.mention_id);
        b_distinction.push(distinctions.get(&e.inscription.0).cloned());
        b_appreciation.push(ancien.and_then(|a| a.1.clone()));
        b_conduite.push(e.note_conduite.map(|v| v.en_centiemes()));
        if let (Some(conduite), Some(v)) = (&r.conduite, e.note_conduite)
            && conduite.coefficient.is_some()
        {
            c_id.push(Uuid::now_v7());
            c_bulletin.push(id);
            c_moyenne.push(v.en_centiemes());
            c_rang.push(e.rang_conduite.map(|r| r as i32));
        }
        for m in &e.matieres {
            l_id.push(Uuid::now_v7());
            l_bulletin.push(id);
            l_matiere.push(m.matiere);
            l_programme.push(m.programme);
            l_libelle.push(m.matiere_libelle.clone());
            l_coefficient.push(m.coefficient.en_centiemes());
            l_moyenne.push(m.moyenne.map(|v| v.en_centiemes()));
            l_rang.push(m.rang.map(|r| r as i32));
            l_moyenne_classe.push(
                r.moyennes_matieres
                    .get(&m.programme)
                    .copied()
                    .flatten()
                    .map(|v| v.en_centiemes()),
            );
            l_enseignant.push(enseignants.get(&m.programme).cloned());
            l_appreciation
                .push(ancien.and_then(|a| anciennes_lignes.get(&(a.0, m.matiere)).cloned()));
        }
    }
    let cent = |v: Option<domaine::annee::Centiemes>| v.map(|c| c.en_centiemes());
    sqlx::query!(
        "INSERT INTO bulletin (id, ecole_id, annee_scolaire_id, inscription_id, classe_id, cycle_id,
                               calendrier_id, calendrier_periode_id, base_notation, moyenne_generale,
                               rang, effectif_classe, moyenne_classe, moyenne_max, moyenne_min,
                               mention_id, distinction, appreciation, absences_justifiees,
                               absences_non_justifiees, retards, departs_anticipes,
                               note_conduite, jours_exclusion, sanctions,
                               modifie_par, appareil_id)
         SELECT u.id, $1, $2, u.inscription, $3, $4, $5, $6, $7::int8 / 100.0, u.moyenne / 100.0,
                u.rang, $8, $9::int8 / 100.0, $10::int8 / 100.0, $11::int8 / 100.0,
                u.mention, u.distinction, u.appreciation, k.absences_justifiees,
                k.absences_non_justifiees, k.retards, k.departs_anticipes,
                u.conduite / 100.0,
                -- D122 : jours d'exclusion temporaire de la période, comptés à part.
                jours_exclusion(u.inscription, $3, cp.date_debut, cp.date_fin),
                -- D120 : les sanctions visibles de la période, si l'école les affiche.
                CASE WHEN y.afficher_sanctions_bulletin THEN coalesce((
                    SELECT jsonb_agg(jsonb_build_object(
                               'type_sanction', t.libelle, 'nature', t.nature,
                               'date_decision', s.date_decision, 'date_debut', s.date_debut,
                               'date_fin', s.date_fin)
                             ORDER BY s.date_decision, s.id)
                      FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
                     WHERE s.inscription_id IN (SELECT inscriptions_de_la_chaine(u.inscription))
                       AND s.visible_famille AND s.statut = 'prononcee' AND s.deleted_at IS NULL
                       AND s.date_decision BETWEEN cp.date_debut AND cp.date_fin), '[]'::jsonb)
                END,
                $12, $13
           FROM UNNEST($14::uuid[], $15::uuid[], $16::int8[], $17::int4[], $18::uuid[], $19::text[],
                       $20::text[], $21::int8[])
                AS u(id, inscription, moyenne, rang, mention, distinction, appreciation, conduite)
           -- D56 : les compteurs de la période, figés avec le reste.
           JOIN calendrier_periode cp ON cp.id = $6
           JOIN annee_scolaire y ON y.id = $2
           CROSS JOIN LATERAL compteurs_absences(u.inscription, cp.date_debut, cp.date_fin) k",
        ctx.ecole_id.0,
        p.annee,
        classe,
        p.cycle,
        p.calendrier,
        p.id,
        r.base_notation.en_centiemes(),
        r.effectif_classe as i32,
        cent(r.moyenne_classe),
        cent(r.moyenne_max),
        cent(r.moyenne_min),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        &b_id,
        &b_inscription,
        &b_moyenne as &[Option<i64>],
        &b_rang as &[Option<i32>],
        &b_mention as &[Option<Uuid>],
        &b_distinction as &[Option<String>],
        &b_appreciation as &[Option<String>],
        &b_conduite as &[Option<i64>],
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query!(
        "INSERT INTO bulletin_ligne (id, ecole_id, annee_scolaire_id, bulletin_id, matiere_id,
                                     programme_id, libelle, coefficient, moyenne, compte_dans_moyenne,
                                     rang_matiere, moyenne_classe_matiere, enseignant_nom,
                                     appreciation, modifie_par, appareil_id)
         SELECT u.id, $1, $2, u.bulletin, u.matiere, u.programme, u.libelle, u.coefficient / 100.0,
                u.moyenne / 100.0, u.moyenne IS NOT NULL, u.rang, u.moyenne_classe / 100.0,
                u.enseignant, u.appreciation, $3, $4
           FROM UNNEST($5::uuid[], $6::uuid[], $7::uuid[], $8::uuid[], $9::text[], $10::int8[],
                       $11::int8[], $12::int4[], $13::int8[], $14::text[], $15::text[])
                AS u(id, bulletin, matiere, programme, libelle, coefficient, moyenne, rang,
                     moyenne_classe, enseignant, appreciation)",
        ctx.ecole_id.0,
        p.annee,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        &l_id,
        &l_bulletin,
        &l_matiere,
        &l_programme,
        &l_libelle,
        &l_coefficient,
        &l_moyenne as &[Option<i64>],
        &l_rang as &[Option<i32>],
        &l_moyenne_classe as &[Option<i64>],
        &l_enseignant as &[Option<String>],
        &l_appreciation as &[Option<String>],
    )
    .execute(&mut *cx)
    .await?;
    if let Some(conduite) = &r.conduite
        && let Some(coefficient) = conduite.coefficient
        && !c_id.is_empty()
    {
        sqlx::query!(
            "INSERT INTO bulletin_ligne (id, ecole_id, annee_scolaire_id, bulletin_id, matiere_id,
                                         libelle, coefficient, moyenne, compte_dans_moyenne,
                                         rang_matiere, moyenne_classe_matiere, conduite,
                                         modifie_par, appareil_id)
             SELECT u.id, $1, $2, u.bulletin, NULL, 'Conduite', $3::int8 / 100.0,
                    u.moyenne / 100.0, true, u.rang, $4::int8 / 100.0, true, $5, $6
               FROM UNNEST($7::uuid[], $8::uuid[], $9::int8[], $10::int4[])
                    AS u(id, bulletin, moyenne, rang)",
            ctx.ecole_id.0,
            p.annee,
            coefficient.en_centiemes(),
            conduite.moyenne_classe.map(|v| v.en_centiemes()),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
            &c_id,
            &c_bulletin,
            &c_moyenne,
            &c_rang as &[Option<i32>],
        )
        .execute(&mut *cx)
        .await?;
    }
    Ok(b_id.len() as i64)
}

// --- Clôture ------------------------------------------------------------------------------

/// Clôture la période pour tout le cycle et fait les bulletins de chaque classe (D43). Des
/// notes non saisies demandent `confirmer` (référence : « confirmer pour clôturer malgré
/// tout ») ; elles sont rendues dans le bilan.
pub async fn cloturer_periode(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    confirmer: bool,
) -> Result<BilanCloture, Erreur> {
    let acceptees = if confirmer { i64::MAX } else { 0 };
    cloturer_en_acceptant(pool, ctx, periode, acceptees).await
}

/// La même clôture, en acceptant au plus `acceptees` notes manquantes : celles que la personne a
/// vues. S'il en manque davantage depuis (une évaluation vient d'être créée), rien n'est fait.
pub(crate) async fn cloturer_en_acceptant(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    acceptees: i64,
) -> Result<BilanCloture, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        crate::base::operation_de_masse(&mut tx).await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("periode.cloturer")?;
        let p = lire_periode(&mut tx, ctx, periode.0).await?;
        annee_ouverte(&mut tx, ctx, p.annee).await?;
        if verrouiller_periode(&mut tx, p.id).await? {
            return Err(Erreur::metier(
                "PERIODE_CLOTUREE",
                "Cette période est déjà clôturée.",
            ));
        }
        let manquantes = notes_manquantes(&mut tx, p.id).await?;
        let total: i64 = manquantes.iter().map(|m| m.nombre).sum();
        if total > acceptees {
            return Err(Erreur::metier(
                "NOTES_NON_SAISIES",
                if total == 1 {
                    "1 note n'est pas saisie : confirmer pour clôturer malgré tout.".to_owned()
                } else {
                    format!(
                        "{total} notes ne sont pas saisies : confirmer pour clôturer malgré tout."
                    )
                },
            ));
        }
        sqlx::query!(
            "UPDATE calendrier_periode SET cloturee = true, modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            p.id,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let classes = sqlx::query_scalar!(
            "SELECT id FROM classe
              WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND cycle_id = $3 AND deleted_at IS NULL
              ORDER BY id",
            ctx.ecole_id.0,
            p.annee,
            p.cycle
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut bulletins = 0;
        for c in classes {
            bulletins += generer_bulletins(&mut tx, ctx, c, &p).await?;
        }
        tx.commit().await?;
        Ok(BilanCloture {
            bulletins,
            notes_non_saisies: manquantes,
        })
    })
    .await
}

// --- Réouverture --------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct Reouverture {
    pub id: ReouvertureId,
    pub bulletins_annules: i64,
}

/// Rouvre la période pour une classe (D43, D46) : ses bulletins valides, et ceux des élèves
/// partis de cette classe vers une autre classe de l'école, sont annulés (gardés) ; notes et
/// évaluations de la classe sont de nouveau permises.
pub async fn rouvrir_periode(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    classe: ClasseId,
    motif: &str,
) -> Result<Reouverture, Erreur> {
    let motif = Texte::nouveau("motif", motif)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("reouverture.ouvrir")?;
        let p = lire_periode(&mut tx, ctx, periode.0).await?;
        annee_ouverte(&mut tx, ctx, p.annee).await?;
        if !verrouiller_periode(&mut tx, p.id).await? {
            return Err(Erreur::metier(
                "PERIODE_NON_CLOTUREE",
                "Cette période n'est pas clôturée : ses notes se corrigent directement.",
            ));
        }
        let c = sqlx::query!(
            "SELECT annee_scolaire_id, cycle_id FROM classe
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        if c.annee_scolaire_id != p.annee || c.cycle_id != p.cycle {
            return Err(Erreur::metier(
                "CLASSE_AUTRE_CYCLE",
                "Cette classe n'est pas du cycle et de l'année de cette période.",
            ));
        }
        if reouverture_en_cours(&mut tx, p.id, classe.0).await? {
            return Err(Erreur::metier(
                "REOUVERTURE_EN_COURS",
                "Cette période est déjà rouverte pour cette classe.",
            ));
        }
        // D46 (2) : les inscriptions nées d'une inscription de la classe (changement de classe)
        // ont un bulletin qui compte les notes de la classe rouverte.
        let annules = sqlx::query_scalar!(
            r#"WITH RECURSIVE suite (id) AS (
                   SELECT id FROM inscription WHERE classe_id = $2 AND ecole_id = $3
                   UNION
                   SELECT i.id FROM inscription i JOIN suite s ON i.inscription_origine_id = s.id
               )
               UPDATE bulletin SET statut = 'annule', modifie_par = $4, appareil_id = $5
                WHERE calendrier_periode_id = $1 AND statut = 'valide' AND deleted_at IS NULL
                  AND (classe_id = $2 OR inscription_id IN (SELECT id FROM suite))
               RETURNING id"#,
            p.id,
            classe.0,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_all(&mut *tx)
        .await?
        .len() as i64;
        let id = ReouvertureId::nouveau();
        sqlx::query!(
            "INSERT INTO reouverture_periode (id, ecole_id, annee_scolaire_id, cycle_id, calendrier_id,
                                              calendrier_periode_id, classe_id, motif, ouverte_par,
                                              modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10)",
            id.0,
            ctx.ecole_id.0,
            p.annee,
            p.cycle,
            p.calendrier,
            p.id,
            classe.0,
            motif.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Reouverture {
            id,
            bulletins_annules: annules,
        })
    })
    .await
}

/// Une décision de fin d'année prise avant la réouverture.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DecisionARevoir {
    pub inscription: InscriptionId,
    pub classe: ClasseId,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Fermeture {
    pub bulletins: i64,
    pub decisions_a_revoir: Vec<DecisionARevoir>,
    /// Sessions d'examen blanc publiées dont les résultats ont changé, refaites (D110).
    pub examens_blancs_refaits: u32,
}

/// Ferme la réouverture et refait les bulletins annulés : la classe rouverte et, pour un
/// élève venu de cette classe, sa classe actuelle (rangs recalculés dans chaque classe ; les
/// autres classes ne bougent pas, D44). Renvoie le nombre de bulletins faits et les décisions de
/// fin d'année à revoir dans ces classes (moyenne et rang annuels ont pu changer ; rien n'est
/// changé d'office).
pub async fn fermer_reouverture(
    pool: &PgPool,
    ctx: &Contexte,
    reouverture: ReouvertureId,
) -> Result<Fermeture, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("reouverture.fermer")?;
        let r = sqlx::query!(
            "SELECT calendrier_periode_id, classe_id FROM reouverture_periode
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            reouverture.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "reouverture",
        })?;
        let p = lire_periode(&mut tx, ctx, r.calendrier_periode_id).await?;
        annee_ouverte(&mut tx, ctx, p.annee).await?;
        verrouiller_periode(&mut tx, p.id).await?;
        let fermee = sqlx::query_scalar!(
            r#"SELECT fermee_le IS NOT NULL AS "fermee!" FROM reouverture_periode
                WHERE id = $1 FOR UPDATE"#,
            reouverture.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if fermee {
            return Err(Erreur::metier(
                "REOUVERTURE_FERMEE",
                "Cette réouverture est déjà fermée.",
            ));
        }
        sqlx::query!(
            "UPDATE reouverture_periode SET fermee_par = $2, fermee_le = now(), modifie_par = $2,
                                            appareil_id = $3
              WHERE id = $1",
            reouverture.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        // Les classes où un élève a perdu son bulletin, sauf celles encore rouvertes.
        let classes = sqlx::query_scalar!(
            r#"SELECT DISTINCT i.classe_id AS "classe!" FROM bulletin b
                 JOIN inscription i ON i.id = b.inscription_id
                WHERE b.calendrier_periode_id = $1 AND b.statut = 'annule'
                  AND i.classe_id IS NOT NULL AND i.deleted_at IS NULL
                  AND NOT EXISTS (SELECT 1 FROM bulletin v WHERE v.inscription_id = b.inscription_id
                                    AND v.calendrier_periode_id = $1 AND v.statut = 'valide'
                                    AND v.deleted_at IS NULL)
                  AND NOT EXISTS (SELECT 1 FROM reouverture_periode o
                                   WHERE o.calendrier_periode_id = $1 AND o.classe_id = i.classe_id
                                     AND o.fermee_le IS NULL AND o.deleted_at IS NULL)
               UNION SELECT $2::uuid
               ORDER BY 1"#,
            p.id,
            r.classe_id
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut bulletins = 0;
        let mut refaites = Vec::new();
        for c in classes {
            let du_cycle = sqlx::query_scalar!(
                r#"SELECT cycle_id = $2 AND annee_scolaire_id = $3 AS "oui!" FROM classe WHERE id = $1"#,
                c,
                p.cycle,
                p.annee
            )
            .fetch_one(&mut *tx)
            .await?;
            if du_cycle {
                bulletins += generer_bulletins(&mut tx, ctx, c, &p).await?;
                refaites.push(c);
            }
        }
        let decisions_a_revoir = sqlx::query!(
            r#"SELECT d.inscription_id, i.classe_id AS "classe!" FROM decision_fin_annee d
                 JOIN inscription i ON i.id = d.inscription_id
                 JOIN eleve el ON el.id = i.eleve_id
                WHERE i.classe_id = ANY($1) AND d.deleted_at IS NULL
                ORDER BY i.classe_id, el.nom_recherche, el.prenom, i.id"#,
            &refaites
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|d| DecisionARevoir {
            inscription: d.inscription_id.into(),
            classe: d.classe.into(),
        })
        .collect();
        let examens_blancs_refaits =
            crate::examens::blancs::refaire_apres_reouverture(&mut tx, ctx, p.id).await?;
        tx.commit().await?;
        Ok(Fermeture {
            bulletins,
            decisions_a_revoir,
            examens_blancs_refaits,
        })
    })
    .await
}
