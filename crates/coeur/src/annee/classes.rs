//! Classes et attributions (D14, D15, D16, D177 ; référence `creer_classe`,
//! `renommer_classe`, `attribuer`).

use std::collections::HashMap;

use domaine::annee::Centiemes;
use domaine::annee::{LigneDeProgramme, programme_de_la_classe};
use domaine::id::{AnneeScolaireId, AttributionId, ClasseId, EnseignantId, ProgrammeId, SalleId};
use domaine::niveau::{nom_de_terminale, treizieme_ailleurs};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::calendrier::calendrier_du_cycle;
use super::{annee_ouverte, exiger_cycle_propose, niveau, serie};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::rejouer;
use crate::transaction::controler_version;

/// La salle est une salle de l'école.
async fn exiger_salle(
    cx: &mut PgConnection,
    ctx: &Contexte,
    salle: Option<SalleId>,
) -> Result<(), Erreur> {
    let Some(salle) = salle else { return Ok(()) };
    let existe = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM salle WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL) AS "existe!""#,
        salle.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !existe {
        return Err(Erreur::metier(
            "SALLE_INCONNUE",
            "Cette salle n'est pas une salle de l'école.",
        ));
    }
    Ok(())
}

/// L'enseignant est de l'école et en activité. Sa fiche est verrouillée en partage : un
/// retrait simultané attend la fin de l'opération, puis s'applique.
async fn exiger_enseignant_actif(
    cx: &mut PgConnection,
    ctx: &Contexte,
    enseignant: EnseignantId,
    role: &str,
) -> Result<(), Erreur> {
    let actif = sqlx::query_scalar!(
        "SELECT actif FROM enseignant WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
        enseignant.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    match actif {
        Some(true) => Ok(()),
        Some(false) => Err(Erreur::metier(
            "ENSEIGNANT_INACTIF",
            format!("Ce {role} n'est plus en activité dans l'école."),
        )),
        None => Err(Erreur::metier(
            "ENSEIGNANT_INCONNU",
            format!("Ce {role} n'enseigne pas dans cette école."),
        )),
    }
}

// --- Classes --------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeClasse {
    /// Code du niveau, ex. « 8E ».
    pub niveau: String,
    /// Obligatoire si le niveau a des séries, vide sinon (D16).
    pub serie: Option<String>,
    /// Nom en toutes lettres, unique dans l'année (D177) : voir `lecture::nom_propose`.
    pub nom: String,
    pub salle: Option<SalleId>,
    pub titulaire: Option<EnseignantId>,
}

/// La 13ème année est toujours la Terminale (D-108) : une classe d'un autre niveau ne peut pas
/// porter ce nom, et une Terminale nommée « 13ème SM A » s'écrit « Tle SM A ».
fn nom_de_la_classe(nom: &Texte, niveau: &str) -> Result<Texte, Erreur> {
    if treizieme_ailleurs(nom.as_str(), niveau) {
        return Err(Erreur::validation(
            "TREIZIEME_HORS_TERMINALE",
            format!(
                "« {} » : la 13ème année est la Terminale. Choisir ce niveau, ou un autre nom.",
                nom.as_str()
            ),
        ));
    }
    Ok(Texte::nouveau(
        "nom de la classe",
        &nom_ecrit(nom.as_str(), niveau),
    )?)
}

/// Le nom d'une classe tel que l'école le verra partout.
pub(crate) fn nom_ecrit(nom: &str, niveau: &str) -> String {
    if niveau == "TERMINALE" {
        nom_de_terminale(nom)
    } else {
        nom.to_owned()
    }
}

pub async fn creer_classe(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeClasse,
) -> Result<ClasseId, Erreur> {
    Ok(creer_classes(pool, ctx, annee, std::slice::from_ref(d)).await?[0])
}

/// Plusieurs classes d'un coup : toutes, ou aucune.
pub async fn creer_classes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    demandes: &[DemandeClasse],
) -> Result<Vec<ClasseId>, Erreur> {
    if demandes.is_empty() {
        return Err(Erreur::validation(
            "AUCUNE_CLASSE",
            "Donner au moins une classe à créer.",
        ));
    }
    let noms = demandes
        .iter()
        .map(|d| Texte::nouveau("nom de la classe", &d.nom))
        .collect::<Result<Vec<_>, _>>()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        annee_ouverte(&mut tx, ctx, annee.0).await?;
        let mut ids = Vec::with_capacity(demandes.len());
        for (d, nom) in demandes.iter().zip(&noms) {
            let n = niveau(&mut tx, &d.niveau).await?;
            let nom = nom_de_la_classe(nom, &d.niveau)?;
            exiger_cycle_propose(&mut tx, ctx, n.cycle_id).await?;
            if !calendrier_du_cycle(&mut tx, annee.0, n.cycle_id).await? {
                return Err(Erreur::metier(
                    "CALENDRIER_MANQUANT",
                    "Le découpage de l'année manque pour ce cycle : sans périodes, il n'y aurait ni notes ni bulletins pour cette classe.",
                ));
            }
            let serie = serie(&mut tx, n.id, d.serie.as_deref(), true).await?;
            exiger_salle(&mut tx, ctx, d.salle).await?;
            if let Some(t) = d.titulaire {
                exiger_enseignant_actif(&mut tx, ctx, t, "titulaire").await?;
            }
            let id = ClasseId::nouveau();
            sqlx::query!(
                "INSERT INTO classe (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, serie_id, nom,
                                     salle_id, titulaire_id, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                id.0,
                ctx.ecole_id.0,
                annee.0,
                n.cycle_id,
                n.id,
                serie,
                nom.as_str(),
                d.salle.map(|s| s.0),
                d.titulaire.map(|t| t.0),
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            ids.push(id);
        }
        tx.commit().await?;
        Ok(ids)
    })
    .await
}

/// Retire une classe ouverte par erreur (D-091) : avec ses attributions et ses horaires
/// particuliers, tant qu'elle n'a ni élève, ni évaluation, ni appel, ni séance, ni message.
pub async fn retirer_classe(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let lue = sqlx::query_scalar!(
            "SELECT version FROM classe WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        if lue != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        // La classe d'abord : c'est elle qui dit si elle a servi.
        for requete in [
            "UPDATE classe SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
            "UPDATE attribution SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE classe_id = $1 AND deleted_at IS NULL",
            "UPDATE grille_cible SET deleted_at = now(), modifie_par = $2, appareil_id = $3
              WHERE classe_id = $1 AND deleted_at IS NULL",
        ] {
            sqlx::query(requete)
                .bind(classe.0)
                .bind(ctx.utilisateur_id.0)
                .bind(ctx.appareil_id.0)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ModificationClasse {
    pub nom: String,
    pub salle: Option<SalleId>,
    pub titulaire: Option<EnseignantId>,
}

/// Renommer (« 7e A » → « 7ème Année A »), changer de salle ou de titulaire sans recréer la
/// classe : ses élèves, notes et bulletins la suivent. Renvoie la nouvelle version.
pub async fn modifier_classe(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    version: i64,
    m: &ModificationClasse,
) -> Result<i64, Erreur> {
    let nom = Texte::nouveau("nom de la classe", &m.nom)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let mut nom = nom.clone();
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        exiger_salle(&mut tx, ctx, m.salle).await?;
        let avant = sqlx::query!(
            "SELECT c.titulaire_id, c.maitre_unique, c.nom, n.code AS niveau
               FROM classe c JOIN niveau n ON n.id = c.niveau_id
              WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL FOR UPDATE OF c",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let change = avant
            .as_ref()
            .is_none_or(|a| a.titulaire_id != m.titulaire.map(|t| t.0));
        if let Some(a) = avant.as_ref().filter(|a| a.nom != nom.as_str()) {
            nom = nom_de_la_classe(&nom, &a.niveau)?;
        }
        // Un titulaire parti n'empêche pas de renommer la classe ou de changer sa salle.
        if let Some(t) = m.titulaire.filter(|_| change) {
            exiger_enseignant_actif(&mut tx, ctx, t, "titulaire").await?;
        }
        // Changer le maître, c'est aussi changer qui enseigne : une autre opération.
        if change && avant.is_some_and(|a| a.maitre_unique) {
            return Err(Erreur::metier(
                "CLASSE_CONFIEE",
                "Cette classe est confiée à un maître : la confier à un autre pour le changer.",
            ));
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE classe SET nom = $4, salle_id = $5, titulaire_id = $6, modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version",
            classe.0,
            ctx.ecole_id.0,
            version,
            nom.as_str(),
            m.salle.map(|s| s.0),
            m.titulaire.map(|t| t.0),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(
            &mut tx,
            "classe",
            "classe",
            classe.0,
            ctx.ecole_id,
            u64::from(nouvelle.is_some()),
        )
        .await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}

// --- Attributions ---------------------------------------------------------------------

struct Cours {
    annee: Uuid,
    niveau: Uuid,
    classe: Uuid,
    ligne: Uuid,
}

/// Écrit l'attribution. Remplacement : la ligne existante change d'enseignant ; deux
/// attributions simultanées de la même matière n'en créent qu'une. Les séances des versions en
/// préparation suivent le nouvel enseignant (la publiée est figée).
async fn ecrire_attribution(
    tx: &mut PgConnection,
    ctx: &Contexte,
    c: &Cours,
    enseignant: EnseignantId,
) -> Result<Uuid, Erreur> {
    let id: Uuid = sqlx::query_scalar!(
        "INSERT INTO attribution (id, ecole_id, annee_scolaire_id, niveau_id, classe_id, programme_id,
                                  enseignant_id, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (classe_id, programme_id) WHERE deleted_at IS NULL DO UPDATE
            SET enseignant_id = EXCLUDED.enseignant_id, modifie_par = EXCLUDED.modifie_par,
                appareil_id = EXCLUDED.appareil_id
         RETURNING id",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        c.annee,
        c.niveau,
        c.classe,
        c.ligne,
        enseignant.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE seance s SET enseignant_id = $2, modifie_par = $3, appareil_id = $4
           FROM version_emploi_du_temps v
          WHERE v.id = s.version_id AND v.statut IN ('brouillon', 'en_consultation')
            AND s.attribution_id = $1 AND s.deleted_at IS NULL AND s.enseignant_id <> $2",
        id,
        enseignant.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    Ok(id)
}

/// Confie une matière de la classe à un enseignant, ou le remplace (une seule attribution par
/// matière et par classe, D15) : l'historique reste, chaque évaluation gardant son auteur.
pub async fn attribuer(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    ligne: ProgrammeId,
    enseignant: EnseignantId,
) -> Result<AttributionId, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let c = sqlx::query!(
            "SELECT annee_scolaire_id, niveau_id, serie_id FROM classe
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        annee_ouverte(&mut tx, ctx, c.annee_scolaire_id).await?;
        // La ligne est verrouillée en partage : un retrait simultané du programme attend.
        let p = sqlx::query!(
            "SELECT annee_scolaire_id, niveau_id, serie_id FROM programme
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
            ligne.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "ligne de programme",
        })?;
        if p.annee_scolaire_id != c.annee_scolaire_id {
            return Err(Erreur::metier(
                "PROGRAMME_AUTRE_ANNEE",
                "Ce programme n'est pas celui de l'année de la classe.",
            ));
        }
        if p.niveau_id != c.niveau_id {
            return Err(Erreur::metier(
                "PROGRAMME_AUTRE_NIVEAU",
                "Ce programme n'est pas celui du niveau de la classe.",
            ));
        }
        if p.serie_id.is_some() && p.serie_id != c.serie_id {
            return Err(Erreur::metier(
                "PROGRAMME_AUTRE_SERIE",
                "Cette ligne de programme est celle d'une autre série.",
            ));
        }
        // La ligne de la série l'emporte (D154), même posée depuis l'affichage.
        let precise = sqlx::query_scalar!(
            "SELECT s.id FROM programme s JOIN programme g ON g.id = $1
              WHERE s.annee_scolaire_id = g.annee_scolaire_id AND s.niveau_id = g.niveau_id
                AND s.matiere_id = g.matiere_id AND s.serie_id = $2 AND s.deleted_at IS NULL
                FOR SHARE OF s",
            ligne.0,
            c.serie_id
        )
        .fetch_optional(&mut *tx)
        .await?;
        exiger_enseignant_actif(&mut tx, ctx, enseignant, "enseignant").await?;
        let id = ecrire_attribution(
            &mut tx,
            ctx,
            &Cours {
                annee: c.annee_scolaire_id,
                niveau: c.niveau_id,
                classe: classe.0,
                ligne: precise.unwrap_or(ligne.0),
            },
            enseignant,
        )
        .await?;
        tx.commit().await?;
        Ok(AttributionId(id))
    })
    .await
}

/// La matière n'a plus d'enseignant dans la classe (suppression logique, jamais physique).
pub async fn retirer_attribution(
    pool: &PgPool,
    ctx: &Contexte,
    attribution: AttributionId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let n = sqlx::query!(
            "UPDATE attribution SET deleted_at = now(), modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL",
            attribution.0,
            ctx.ecole_id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        controler_version(
            &mut tx,
            "attribution",
            "attribution",
            attribution.0,
            ctx.ecole_id,
            n,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

// --- Classe confiée à un maître (D-080) -------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeConfier {
    pub classe: ClasseId,
    pub version: i64,
    pub maitre: EnseignantId,
    /// Il enseigne déjà dans une autre classe, et c'est voulu.
    #[serde(default)]
    pub malgre_autre_classe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseConfiee {
    pub version: i64,
    /// Matières que le maître enseigne maintenant dans la classe.
    pub confiees: usize,
    /// Matières laissées à d'autres enseignants (EPS, anglais…).
    pub gardees: usize,
    /// La semaine publiée montre encore l'ancien enseignant : elle est figée.
    pub semaine_a_refaire: bool,
}

/// La semaine publiée montre-t-elle un autre enseignant que l'attribution d'aujourd'hui ?
pub(crate) async fn semaine_depassee(
    cx: &mut PgConnection,
    classe: ClasseId,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM seance s
                           JOIN version_emploi_du_temps v ON v.id = s.version_id
                                AND v.statut = 'publiee' AND v.deleted_at IS NULL
                           JOIN attribution a ON a.id = s.attribution_id AND a.deleted_at IS NULL
                          WHERE s.classe_id = $1 AND s.deleted_at IS NULL
                            AND s.enseignant_id <> a.enseignant_id) AS "oui!""#,
        classe.0
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// Confie la classe à un maître : il en devient le titulaire et y enseigne toutes les matières
/// qui n'ont personne, ou que le maître précédent enseignait. Les matières données à un autre
/// enseignant (le spécialiste d'EPS ou d'anglais) lui restent. Refait, complète : une matière
/// ajoutée au programme va au maître. Un maître n'a d'habitude qu'une classe : déjà pris
/// ailleurs, il faut le confirmer (`MAITRE_AUTRE_CLASSE`).
pub async fn confier_classe(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeConfier,
) -> Result<ClasseConfiee, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        // Le maître d'abord, seul : deux classes confiées en même temps au même maître
        // passent l'une après l'autre, et la seconde voit la première.
        sqlx::query!(
            "SELECT id FROM enseignant WHERE id = $1 AND ecole_id = $2 FOR UPDATE",
            d.maitre.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        exiger_enseignant_actif(&mut tx, ctx, d.maitre, "maître").await?;
        let c = sqlx::query!(
            "SELECT annee_scolaire_id, niveau_id, serie_id, nom, titulaire_id, maitre_unique
               FROM classe WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            d.classe.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "classe" })?;
        annee_ouverte(&mut tx, ctx, c.annee_scolaire_id).await?;
        if !d.malgre_autre_classe {
            let ailleurs = sqlx::query_scalar!(
                "SELECT k.nom FROM classe k
                  WHERE k.annee_scolaire_id = $1 AND k.id <> $2 AND k.deleted_at IS NULL
                    AND ((k.maitre_unique AND k.titulaire_id = $3)
                         OR EXISTS (SELECT 1 FROM attribution a WHERE a.classe_id = k.id
                                       AND a.enseignant_id = $3 AND a.deleted_at IS NULL))
                  ORDER BY k.nom",
                c.annee_scolaire_id,
                d.classe.0,
                d.maitre.0
            )
            .fetch_all(&mut *tx)
            .await?;
            if !ailleurs.is_empty() {
                return Err(Erreur::metier(
                    "MAITRE_AUTRE_CLASSE",
                    format!(
                        "Cet enseignant a déjà des cours en {} : confirmer pour lui confier aussi {}.",
                        ailleurs.join(", "),
                        c.nom
                    ),
                ));
            }
        }
        let version = sqlx::query_scalar!(
            "UPDATE classe SET titulaire_id = $4, maitre_unique = true, modifie_par = $5, appareil_id = $6
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version",
            d.classe.0,
            ctx.ecole_id.0,
            d.version,
            d.maitre.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(version) = version else {
            return Err(Erreur::modifiee_entre_temps());
        };
        // Le programme de la classe : la ligne de sa série l'emporte (D154).
        let lignes = sqlx::query!(
            "SELECT id, matiere_id, serie_id FROM programme
              WHERE annee_scolaire_id = $1 AND niveau_id = $2 AND deleted_at IS NULL
              ORDER BY id FOR SHARE",
            c.annee_scolaire_id,
            c.niveau_id
        )
        .fetch_all(&mut *tx)
        .await?;
        let lignes: Vec<LigneDeProgramme> = lignes
            .into_iter()
            .map(|l| LigneDeProgramme {
                programme_id: l.id,
                matiere_id: l.matiere_id,
                serie_id: l.serie_id,
                coefficient: Centiemes::depuis_centiemes(0),
            })
            .collect();
        let attribues: HashMap<Uuid, Uuid> = sqlx::query!(
            // La matière d'un enseignant parti est sans personne : elle va au maître (E-140).
            "SELECT a.programme_id, a.enseignant_id FROM attribution a
               JOIN enseignant e ON e.id = a.enseignant_id AND e.actif
              WHERE a.classe_id = $1 AND a.deleted_at IS NULL",
            d.classe.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|a| (a.programme_id, a.enseignant_id))
        .collect();
        let ancien = c.titulaire_id.filter(|_| c.maitre_unique);
        let (mut confiees, mut gardees) = (0, 0);
        for l in programme_de_la_classe(&lignes, c.serie_id) {
            let actuel = attribues.get(&l.programme_id).copied();
            if actuel.is_some_and(|e| e != d.maitre.0 && Some(e) != ancien) {
                gardees += 1;
                continue;
            }
            confiees += 1;
            if actuel != Some(d.maitre.0) {
                ecrire_attribution(
                    &mut tx,
                    ctx,
                    &Cours {
                        annee: c.annee_scolaire_id,
                        niveau: c.niveau_id,
                        classe: d.classe.0,
                        ligne: l.programme_id,
                    },
                    d.maitre,
                )
                .await?;
            }
        }
        let semaine_a_refaire = semaine_depassee(&mut tx, d.classe).await?;
        tx.commit().await?;
        Ok(ClasseConfiee {
            version,
            confiees,
            gardees,
            semaine_a_refaire,
        })
    })
    .await
}

/// La classe revient à « un enseignant par matière ». Son titulaire et ses attributions
/// restent : on les change une à une.
pub async fn organiser_par_matiere(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("classe.gerer")?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE classe SET maitre_unique = false, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL RETURNING version",
            classe.0,
            ctx.ecole_id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        controler_version(
            &mut tx,
            "classe",
            "classe",
            classe.0,
            ctx.ecole_id,
            u64::from(nouvelle.is_some()),
        )
        .await?;
        tx.commit().await?;
        Ok(nouvelle.unwrap_or(version))
    })
    .await
}
