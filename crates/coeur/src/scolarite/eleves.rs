//! Fiche de l'élève, inscription, départ (D17, D19, D20, D22, D25, D85, D86, D96).

use domaine::doublons::Fiche;
use domaine::enums::{Sexe, StatutInscription};
use domaine::id::{AnneeScolaireId, EleveId, InscriptionId};
use domaine::scolarite::{
    Avertissement, Depart, matricule, peut_partir, prefixe_matricule, verifier_entree,
    verifier_naissance,
};
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::doublons::avertir_si_doublon;
use super::{
    facultatif, inscription_et_classe_verrouillees, recalculer_suffixes, verrouiller_classe,
};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, exiger_cycle_propose, niveau, serie};
use crate::contexte::Contexte;
use crate::rejouer;

/// L'état civil d'un élève (D20). Les noms du père et de la mère sont de l'état civil, pas des
/// contacts : les contacts sont les tuteurs.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct EtatCivil {
    pub nom: String,
    pub prenom: String,
    pub sexe: Sexe,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    pub nom_pere: Option<String>,
    pub nom_mere: Option<String>,
}

/// L'état civil vérifié, prêt à écrire.
pub(crate) struct EtatCivilVerifie {
    pub(crate) nom: Texte,
    pub(crate) prenom: Texte,
    pub(crate) nom_recherche: String,
    pub(crate) lieu_naissance: Option<String>,
    pub(crate) nom_pere: Option<String>,
    pub(crate) nom_mere: Option<String>,
    avertissement: Option<Avertissement>,
}

pub(crate) fn verifier(e: &EtatCivil) -> Result<EtatCivilVerifie, Erreur> {
    let nom = Texte::nouveau("nom", &e.nom)?;
    let prenom = Texte::nouveau("prénom", &e.prenom)?;
    let avertissement = verifier_naissance(e.date_naissance, OffsetDateTime::now_utc().date())?;
    Ok(EtatCivilVerifie {
        nom_recherche: cle_de_comparaison(&format!("{} {}", nom.as_str(), prenom.as_str())),
        nom,
        prenom,
        lieu_naissance: facultatif(e.lieu_naissance.as_deref()),
        nom_pere: facultatif(e.nom_pere.as_deref()),
        nom_mere: facultatif(e.nom_mere.as_deref()),
        avertissement,
    })
}

/// L'élève est connu de l'école : il y a au moins une inscription, toute année (D19). La fiche
/// est verrouillée en partage : une fusion en cours se termine d'abord, puis la fiche fusionnée
/// est refusée.
pub(crate) async fn exiger_eleve_de_l_ecole(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleve: EleveId,
) -> Result<(), Erreur> {
    let inconnu = || {
        Erreur::metier(
            "ELEVE_INCONNU",
            "Cet élève n'a jamais été inscrit dans l'école : le saisir comme nouvel élève.",
        )
    };
    // La fiche seule d'abord : relue après une fusion attendue, elle dit qu'elle est fusionnée
    // (ses inscriptions sont parties avec la fiche gardée).
    let fusionnee = sqlx::query_scalar!(
        "SELECT fusionnee_dans_id FROM eleve WHERE id = $1 AND deleted_at IS NULL FOR SHARE",
        eleve.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(inconnu)?;
    if fusionnee.is_some() {
        return Err(Erreur::metier(
            "ELEVE_FUSIONNE",
            "Cette fiche a été fusionnée dans une autre : inscrire l'élève sous la fiche gardée.",
        ));
    }
    let connu = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM inscription
                           WHERE eleve_id = $1 AND ecole_id = $2 AND deleted_at IS NULL) AS "existe!""#,
        eleve.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !connu {
        return Err(inconnu());
    }
    Ok(())
}

// --- Inscrire -------------------------------------------------------------------------

/// Qui inscrire : un nouvel élève, ou un élève que l'école connaît déjà.
#[derive(Debug, Clone, serde::Deserialize)]
pub enum EleveAInscrire {
    Nouveau(EtatCivil),
    Connu(EleveId),
    /// Reçu d'une autre école par son dossier de transfert : la fiche est déjà là, l'école
    /// ne la connaît pas encore (D26). Jamais lu d'une demande.
    #[serde(skip)]
    Recu(EleveId),
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeInscription {
    pub annee: AnneeScolaireId,
    pub eleve: EleveAInscrire,
    /// Code du niveau du référentiel, ex. « 7A ».
    pub niveau: String,
    /// Code de la série, obligatoire si le niveau en a (D16).
    pub serie: Option<String>,
    /// Début de l'année si absente.
    pub date_entree: Option<Date>,
    pub redoublant: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Inscrit {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub matricule: String,
    /// Tutelles reprises de la dernière inscription de l'élève dans l'école (D25).
    pub tutelles_reconduites: u64,
    /// Frais obligatoires créés avec l'inscription (tarifs connus, D63).
    pub frais_crees: u64,
    pub avertissements: Vec<Avertissement>,
}

/// Inscrit un élève pour l'année, sans classe : elle vient à la répartition (D96). Garde le
/// matricule de l'élève dans l'école, ou lui en donne un (D85, D86).
pub async fn inscrire(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeInscription,
) -> Result<Inscrit, Erreur> {
    let nouveau = match &d.eleve {
        EleveAInscrire::Nouveau(e) => Some(verifier(e)?),
        EleveAInscrire::Connu(_) | EleveAInscrire::Recu(_) => None,
    };
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let r = inscrire_dans(&mut tx, ctx, d, nouveau.as_ref()).await?;
        tx.commit().await?;
        Ok(r)
    })
    .await
}

/// [`inscrire`] dans une transaction ouverte, droits déjà vérifiés (import, D-027).
pub(crate) async fn inscrire_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeInscription,
    nouveau: Option<&EtatCivilVerifie>,
) -> Result<Inscrit, Erreur> {
    let annee = annee_ouverte(&mut *tx, ctx, d.annee.0).await?;
    let reference = sqlx::query!(
        "SELECT s.annee_id, a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.id = $1",
        d.annee.0
    )
    .fetch_one(&mut *tx)
    .await?;
    let niv = niveau(&mut *tx, &d.niveau).await?;
    exiger_cycle_propose(&mut *tx, ctx, niv.cycle_id).await?;
    let serie_id = serie(&mut *tx, niv.id, d.serie.as_deref(), true).await?;
    let entree = d.date_entree.unwrap_or(annee.debut);
    verifier_entree(entree, annee.debut, annee.fin)?;

    let mut avertissements = Vec::new();
    let eleve = match (&d.eleve, &nouveau) {
        (EleveAInscrire::Nouveau(e), Some(v)) => {
            let id = EleveId::nouveau();
            sqlx::query!(
                "INSERT INTO eleve (id, nom, prenom, nom_recherche, sexe, date_naissance,
                                    lieu_naissance, nom_pere, nom_mere, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                id.0,
                v.nom.as_str(),
                v.prenom.as_str(),
                v.nom_recherche,
                e.sexe.as_str(),
                e.date_naissance,
                v.lieu_naissance,
                v.nom_pere,
                v.nom_mere,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            avertissements.extend(v.avertissement.clone());
            let fiche = Fiche {
                eleve: id.0,
                nom: v.nom.as_str().to_owned(),
                prenom: v.prenom.as_str().to_owned(),
                date_naissance: e.date_naissance,
                lieu_naissance: v.lieu_naissance.clone(),
                nom_pere: v.nom_pere.clone(),
                nom_mere: v.nom_mere.clone(),
                ..Fiche::default()
            };
            avertissements
                .extend(avertir_si_doublon(&mut *tx, ctx, &fiche, &v.nom_recherche).await?);
            id
        }
        (EleveAInscrire::Connu(id) | EleveAInscrire::Recu(id), _) => {
            if matches!(d.eleve, EleveAInscrire::Connu(_)) {
                exiger_eleve_de_l_ecole(&mut *tx, ctx, *id).await?;
            }
            let deja = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM inscription
                                   WHERE ecole_id = $1 AND eleve_id = $2 AND annee_id = $3
                                     AND statut = 'inscrit' AND deleted_at IS NULL) AS "existe!""#,
                ctx.ecole_id.0,
                id.0,
                reference.annee_id
            )
            .fetch_one(&mut *tx)
            .await?;
            if deja {
                return Err(Erreur::metier(
                    "ELEVE_DEJA_INSCRIT",
                    "Cet élève est déjà inscrit cette année dans l'école.",
                ));
            }
            // D143 : la dette d'une année précédente, si l'école la fait bloquer.
            if let Some(m) =
                crate::finances::impayes::reinscription_bloquee(&mut *tx, ctx, id.0, d.annee.0)
                    .await?
            {
                return Err(Erreur::metier("REINSCRIPTION_BLOQUEE", m));
            }
            let sans_date = sqlx::query_scalar!(
                r#"SELECT date_naissance IS NULL AS "vide!" FROM eleve WHERE id = $1"#,
                id.0
            )
            .fetch_one(&mut *tx)
            .await?;
            if sans_date {
                avertissements.extend(verifier_naissance(None, annee.debut)?);
            }
            *id
        }
        (EleveAInscrire::Nouveau(_), None) => unreachable!("état civil vérifié plus haut"),
    };

    let matricule = matricule_de(&mut *tx, ctx, eleve, &reference.code).await?;
    let precedente = sqlx::query_scalar!(
        "SELECT id FROM inscription
          WHERE ecole_id = $1 AND eleve_id = $2 AND deleted_at IS NULL
          ORDER BY date_entree DESC, created_at DESC LIMIT 1",
        ctx.ecole_id.0,
        eleve.0
    )
    .fetch_optional(&mut *tx)
    .await?;

    let id = InscriptionId::nouveau();
    sqlx::query!(
        "INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id,
                                  niveau_id, serie_id, date_entree, redoublant,
                                  modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        id.0,
        ctx.ecole_id.0,
        d.annee.0,
        reference.annee_id,
        eleve.0,
        niv.cycle_id,
        niv.id,
        serie_id,
        entree,
        d.redoublant,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;

    let tutelles_reconduites = match precedente {
        None => 0,
        Some(p) => reconduire_tutelles(&mut *tx, ctx, p, id, d.annee).await?,
    };
    // Les frais obligatoires naissent avec l'inscription (D63, D-032 point 3).
    let frais_crees =
        crate::finances::eleves::creer_frais_obligatoires(&mut *tx, ctx, id.0).await?;
    Ok(Inscrit {
        frais_crees,
        inscription: id,
        eleve,
        matricule,
        tutelles_reconduites,
        avertissements,
    })
}

/// Le matricule de l'élève dans l'école, ou un nouveau, pris au compteur de l'année d'entrée.
/// L'incrément verrouille la ligne du compteur : deux inscriptions simultanées ont deux numéros.
async fn matricule_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    eleve: EleveId,
    code_annee: &str,
) -> Result<String, Erreur> {
    let existant = sqlx::query_scalar!(
        "SELECT matricule FROM matricule_ecole WHERE ecole_id = $1 AND eleve_id = $2",
        ctx.ecole_id.0,
        eleve.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    if let Some(m) = existant {
        return Ok(m);
    }
    let prefixe = prefixe_matricule(code_annee);
    let numero = sqlx::query_scalar!(
        "INSERT INTO compteur_matricule (ecole_id, annee_code, dernier_numero) VALUES ($1, $2, 1)
         ON CONFLICT (ecole_id, annee_code)
           DO UPDATE SET dernier_numero = compteur_matricule.dernier_numero + 1
         RETURNING dernier_numero",
        ctx.ecole_id.0,
        prefixe
    )
    .fetch_one(&mut *cx)
    .await?;
    let m = matricule(prefixe, numero);
    sqlx::query!(
        "INSERT INTO matricule_ecole (id, ecole_id, eleve_id, matricule, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6)",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        eleve.0,
        m,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(m)
}

/// D25 : les tuteurs de l'inscription précédente répondent encore de l'élève. Recopie les
/// tutelles (lien, contact principal, accès au portail) des tuteurs encore actifs.
pub(crate) async fn reconduire_tutelles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    origine: Uuid,
    nouvelle: InscriptionId,
    annee: AnneeScolaireId,
) -> Result<u64, Erreur> {
    let anciennes = sqlx::query_scalar!(
        "SELECT t.id FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
          WHERE t.inscription_id = $1 AND t.deleted_at IS NULL AND u.deleted_at IS NULL
          ORDER BY t.id",
        origine
    )
    .fetch_all(&mut *cx)
    .await?;
    let nouveaux: Vec<Uuid> = anciennes.iter().map(|_| Uuid::now_v7()).collect();
    let n = sqlx::query!(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien,
                              contact_principal, acces_portail, modifie_par, appareil_id)
         SELECT n.id, t.ecole_id, $3, $4, t.tuteur_id, t.lien, t.contact_principal,
                t.acces_portail, $5, $6
           FROM unnest($1::uuid[], $2::uuid[]) AS n (ancienne, id)
           JOIN tutelle t ON t.id = n.ancienne",
        &anciennes,
        &nouveaux,
        annee.0,
        nouvelle.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?
    .rows_affected();
    Ok(n)
}

// --- Modifier la fiche ----------------------------------------------------------------

/// Corrige l'état civil d'un élève connu de l'école. Renvoie la nouvelle version et
/// l'avertissement éventuel (date de naissance manquante).
pub async fn modifier_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    eleve: EleveId,
    version: i64,
    e: &EtatCivil,
) -> Result<(i64, Option<Avertissement>), Erreur> {
    let v = verifier(e)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        exiger_eleve_de_l_ecole(&mut tx, ctx, eleve).await?;
        let nouvelle = sqlx::query_scalar!(
            "UPDATE eleve
                SET nom = $3, prenom = $4, nom_recherche = $5, sexe = $6, date_naissance = $7,
                    lieu_naissance = $8, nom_pere = $9, nom_mere = $10,
                    modifie_par = $11, appareil_id = $12
              WHERE id = $1 AND version = $2 AND deleted_at IS NULL RETURNING version",
            eleve.0,
            version,
            v.nom.as_str(),
            v.prenom.as_str(),
            v.nom_recherche,
            e.sexe.as_str(),
            e.date_naissance,
            v.lieu_naissance,
            v.nom_pere,
            v.nom_mere,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        // Le nom a pu changer : les homonymes des classes de l'élève aussi.
        let classes = sqlx::query_scalar!(
            r#"SELECT DISTINCT classe_id AS "classe_id!" FROM inscription
                WHERE eleve_id = $1 AND ecole_id = $2 AND statut = 'inscrit'
                  AND classe_id IS NOT NULL AND deleted_at IS NULL
                  AND annee_scolaire_id IN (SELECT id FROM annee_scolaire
                                             WHERE ecole_id = $2 AND statut <> 'cloturee')
                ORDER BY 1"#,
            eleve.0,
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?;
        for c in classes {
            verrouiller_classe(&mut tx, c).await?;
            recalculer_suffixes(&mut tx, ctx, c).await?;
        }
        tx.commit().await?;
        Ok((nouvelle, v.avertissement.clone()))
    })
    .await
}

// --- Quitter l'école ------------------------------------------------------------------

/// D22 : l'élève part (transfert vers une autre école, abandon, exclusion), à une date de
/// l'année. Rien ne s'efface : la classe et ce qui y a été noté restent. Renvoie la nouvelle
/// version de l'inscription.
///
/// Sans version attendue : la renumérotation des homonymes change la version des autres
/// élèves de la classe, et un second départ serait refusé à tort. L'état suffit : seule une
/// inscription en cours part (`INSCRIPTION_CLOSE` sinon).
pub async fn quitter(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    motif: StatutInscription,
    date_sortie: Option<Date>,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let nouvelle = quitter_dans(&mut tx, ctx, inscription, motif, date_sortie).await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// L'élève a arrêté l'école, avec le motif si on le connaît **[AMÉLIORATION]** (D-109).
pub async fn noter_arret(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    date_sortie: Option<Date>,
    motif: Option<&str>,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let (nouvelle, _) = partir_dans(
            &mut tx,
            ctx,
            inscription,
            StatutInscription::Abandon,
            date_sortie,
            motif,
            None,
        )
        .await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// « A arrêté l'école » noté par erreur, ou élève revenu : il retrouve son inscription, donc sa
/// classe, ses notes et ses frais **[ADAPTATION]** de D22, qui le réinscrivait (D-109). Un exeat
/// s'annule par `annuler_transfert`, une exclusion par sa sanction. `eleve.gerer`.
pub async fn annuler_arret(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    version: i64,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
        let i = inscription_et_classe_verrouillees(&mut tx, ctx, inscription).await?;
        annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        match i.statut {
            StatutInscription::Abandon => {}
            StatutInscription::Inscrit => {
                return Err(Erreur::metier(
                    "ELEVE_DEJA_INSCRIT",
                    "Cet élève est déjà inscrit cette année dans l'école.",
                ));
            }
            StatutInscription::Transfere => {
                return Err(Erreur::metier(
                    "EXEAT_EMIS",
                    "Cet élève a un exeat : c'est l'exeat qu'il faut annuler.",
                ));
            }
            StatutInscription::Exclu => {
                return Err(Erreur::metier(
                    "ELEVE_EXCLU",
                    "Cet élève est exclu : c'est la sanction qu'il faut annuler.",
                ));
            }
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE inscription SET statut = 'inscrit', date_sortie = NULL, motif_sortie = NULL,
                                    modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND version = $2 RETURNING version",
            inscription.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        if let Some(c) = i.classe_id {
            recalculer_suffixes(&mut tx, ctx, c).await?;
        }
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Le départ, dans la transaction de l'appelant, droits déjà vérifiés (exclusion
/// définitive prononcée en discipline, T7).
pub(crate) async fn quitter_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
    motif: StatutInscription,
    date_sortie: Option<Date>,
) -> Result<i64, Erreur> {
    partir_dans(tx, ctx, inscription, motif, date_sortie, None, None)
        .await
        .map(|(v, _)| v)
}

/// Le départ ; un transfert vers une autre école emporte son exeat (D26, D-044 point 1),
/// avec son motif et l'école d'accueil si on les connaît. Le motif d'un arrêt reste sur
/// l'inscription.
pub(crate) async fn partir_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
    motif: StatutInscription,
    date_sortie: Option<Date>,
    pourquoi: Option<&str>,
    destination: Option<&str>,
) -> Result<(i64, Option<super::transferts::Exeat>), Erreur> {
    let i = inscription_et_classe_verrouillees(&mut *tx, ctx, inscription).await?;
    let annee = annee_ouverte(&mut *tx, ctx, i.annee_scolaire_id).await?;
    let sortie = peut_partir(Depart {
        actuel: i.statut,
        nouveau: motif,
        date_sortie,
        date_entree: i.date_entree,
        debut_annee: annee.debut,
        fin_annee: annee.fin,
    })?;
    let nouvelle = sqlx::query_scalar!(
        "UPDATE inscription SET statut = $2, date_sortie = $3, modifie_par = $4, appareil_id = $5,
                                motif_sortie = $6
          WHERE id = $1 RETURNING version",
        inscription.0,
        motif.as_str(),
        sortie,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        pourquoi
            .map(str::trim)
            .filter(|t| !t.is_empty() && motif == StatutInscription::Abandon)
    )
    .fetch_one(&mut *tx)
    .await?;
    if let Some(c) = i.classe_id {
        recalculer_suffixes(&mut *tx, ctx, c).await?;
    }
    let exeat = if motif == StatutInscription::Transfere {
        Some(
            super::transferts::creer_exeat(
                &mut *tx,
                ctx,
                inscription,
                i.annee_scolaire_id,
                sortie,
                pourquoi,
                destination,
            )
            .await?,
        )
    } else {
        None
    };
    Ok((nouvelle, exeat))
}

/// Une exclusion définitive annulée : l'élève revient (T7, **[HYPOTHÈSE]**).
pub(crate) async fn revenir_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    inscription: Uuid,
) -> Result<(), Erreur> {
    let classe = sqlx::query_scalar!(
        "UPDATE inscription SET statut = 'inscrit', date_sortie = NULL, modifie_par = $3,
                                appareil_id = $4
          WHERE id = $1 AND ecole_id = $2 AND statut = 'exclu' RETURNING classe_id",
        inscription,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    if let Some(c) = classe {
        recalculer_suffixes(&mut *tx, ctx, c).await?;
    }
    Ok(())
}
