//! Scolarité : élèves, matricules, inscriptions, départs, tuteurs et tutelles, répartition
//! (SERVICES.md, tranche T1 scolarité ; référence section 8, `server/core/eleves.py`).
//!
//! Une école ne voit un élève qu'à travers ses propres inscriptions (D19) : chaque service
//! et chaque lecture part d'une inscription de l'école du contexte.
//!
//! Ordre des verrous, partout : la classe d'abord (homonymes), puis l'inscription, puis
//! l'année en partage. Le recalcul des homonymes écrit les inscriptions des autres élèves de
//! la classe : verrouiller l'inscription avant la classe ferait attendre deux départs en croix.

pub(crate) mod annulation;
pub mod changement;
pub mod doublons;
pub mod eleves;
pub mod fusion;
pub mod guichet;
pub mod import;
pub mod lecture;
pub mod reinscription;
pub mod repartition;
pub mod transferts;
pub mod tuteurs;

use std::borrow::Cow;

use domaine::enums::StatutInscription;
use domaine::id::InscriptionId;
use domaine::scolarite::{EleveDeClasse, RefusScolarite, attribuer_les_suffixes};
use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::contexte::Contexte;

impl From<RefusScolarite> for Erreur {
    fn from(r: RefusScolarite) -> Self {
        let message = Cow::Owned(r.message);
        if r.saisie {
            Erreur::Validation {
                code: r.code,
                message,
            }
        } else {
            Erreur::Metier {
                code: r.code,
                message,
            }
        }
    }
}

/// Une inscription de l'école, lue ligne verrouillée pour modification.
#[derive(Debug, Clone)]
pub(crate) struct InscriptionLue {
    pub annee_scolaire_id: Uuid,
    pub classe_id: Option<Uuid>,
    pub statut: StatutInscription,
    pub date_entree: Date,
}

pub(crate) async fn inscription_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<InscriptionLue, Erreur> {
    let i = sqlx::query!(
        "SELECT annee_scolaire_id, classe_id, statut, date_entree
           FROM inscription
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    Ok(InscriptionLue {
        annee_scolaire_id: i.annee_scolaire_id,
        classe_id: i.classe_id,
        statut: i.statut.parse()?,
        date_entree: i.date_entree,
    })
}

/// La classe actuelle d'une inscription de l'école, sans verrou : sert à verrouiller la
/// classe **avant** l'inscription ; la classe relue sous verrou dit si elle
/// a bougé entre-temps.
pub(crate) async fn classe_actuelle(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Option<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT classe_id FROM inscription WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .flatten())
}

/// L'inscription et sa classe, verrouillées dans l'ordre classe puis inscription.
pub(crate) async fn inscription_et_classe_verrouillees(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<InscriptionLue, Erreur> {
    let classe = classe_actuelle(cx, ctx, inscription).await?;
    if let Some(c) = classe {
        verrouiller_classe(cx, c).await?;
    }
    let i = inscription_verrouillee(cx, ctx, inscription).await?;
    // Déplacé entre la lecture et le verrou : l'inscription, verrouillée, ne bougera plus ; on
    // verrouille aussi sa nouvelle classe. Hors de l'ordre habituel : un interblocage éventuel
    // est rejoué par `rejouer`.
    if let Some(c) = i.classe_id
        && Some(c) != classe
    {
        verrouiller_classe(cx, c).await?;
    }
    Ok(i)
}

/// Verrouille la classe : les numéros d'homonymes se calculent sur une liste qui ne bouge pas.
pub(crate) async fn verrouiller_classe(cx: &mut PgConnection, classe: Uuid) -> Result<(), Erreur> {
    sqlx::query_scalar!("SELECT id FROM classe WHERE id = $1 FOR UPDATE", classe)
        .fetch_one(&mut *cx)
        .await?;
    Ok(())
}

/// D87, D88 : renumérote les homonymes d'une classe (déjà verrouillée), dans l'ordre de
/// répartition. Seules les inscriptions en cours comptent ; seules les lignes qui changent
/// sont écrites.
pub(crate) async fn recalculer_suffixes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
) -> Result<(), Erreur> {
    let eleves: Vec<EleveDeClasse> = sqlx::query!(
        "SELECT i.id, e.nom, e.prenom
           FROM inscription i JOIN eleve e ON e.id = i.eleve_id
          WHERE i.classe_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit' AND i.deleted_at IS NULL
          ORDER BY i.reparti_le, i.id",
        classe,
        ctx.ecole_id.0
    )
    .map(|r| EleveDeClasse {
        inscription: r.id,
        nom: r.nom,
        prenom: r.prenom,
    })
    .fetch_all(&mut *cx)
    .await?;
    let (ids, suffixes): (Vec<Uuid>, Vec<Option<i16>>) =
        attribuer_les_suffixes(&eleves).into_iter().unzip();
    sqlx::query!(
        "UPDATE inscription i SET suffixe_homonyme = n.suffixe, modifie_par = $3, appareil_id = $4
           FROM unnest($1::uuid[], $2::int2[]) AS n (id, suffixe)
          WHERE i.id = n.id AND i.suffixe_homonyme IS DISTINCT FROM n.suffixe",
        &ids,
        &suffixes as &[Option<i16>],
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Le texte facultatif saisi : espaces retirés, vide = absent.
pub(crate) fn facultatif(texte: Option<&str>) -> Option<String> {
    texte
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())
}
