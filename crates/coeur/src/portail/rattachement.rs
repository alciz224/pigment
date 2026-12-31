//! Rattachement des comptes aux fiches de l'école (D77, D84 ; D-034 ; SERVICES.md
//! « Sous-étape P1 »).
//!
//! À l'école : `rattacher_compte`, `detacher_compte`, `creer_compte_portail_secours`,
//! `rattachements`, puis `appliquer_confirmations` après chaque réception du cloud. Au
//! cloud : `traiter_rattachements` après chaque réception d'une école.
//!
//! Ordre des verrous, partout : la fiche (tuteur ou élève), puis le rattachement.

use domaine::enums::{CibleRattachement, FormeRattachement, StatutRattachement};
use domaine::id::{EcoleId, EleveId, RattachementId, TuteurId, UtilisateurId};
use domaine::portail::{
    CompteDeFamille, TOLERANCE_SYNCHRO, encore_valable, est_qr, identifiant_de_secours,
    lire_code_court, lire_qr, peut_remettre_un_code, prefixe_de_secours, verifier_rattachement,
};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::acces::comptes::{CompteCree, NouveauCompte, inserer_compte, preparer_ouverture};
use crate::acces::droits;
use crate::acces::personnel::CodeRemis;
use crate::contexte::{self, Contexte};
use crate::{Erreur, rejouer, securite};

/// La fiche de l'école qui reçoit un compte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "cible", content = "id", rename_all = "snake_case")]
pub enum FicheCompte {
    Tuteur(TuteurId),
    Eleve(EleveId),
}

impl FicheCompte {
    fn cible(self) -> CibleRattachement {
        match self {
            FicheCompte::Tuteur(_) => CibleRattachement::Tuteur,
            FicheCompte::Eleve(_) => CibleRattachement::Eleve,
        }
    }
    fn tuteur(self) -> Option<Uuid> {
        match self {
            FicheCompte::Tuteur(t) => Some(t.0),
            FicheCompte::Eleve(_) => None,
        }
    }
    fn eleve(self) -> Option<Uuid> {
        match self {
            FicheCompte::Eleve(e) => Some(e.0),
            FicheCompte::Tuteur(_) => None,
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeRattachement {
    pub fiche: FicheCompte,
    /// Le QR scanné, ou le code court recopié.
    pub code: String,
    /// D84 : la pièce d'identité ou la présence du tuteur a été vue en personne.
    pub identite_verifiee: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Rattachement {
    pub id: RattachementId,
    pub statut: StatutRattachement,
}

/// Verrouille la fiche ; rend le compte qu'elle a déjà, s'il y en a un.
async fn fiche_verrouillee(
    cx: &mut PgConnection,
    ecole: EcoleId,
    fiche: FicheCompte,
) -> Result<Option<Uuid>, Erreur> {
    let ligne = match fiche {
        FicheCompte::Tuteur(t) => sqlx::query!(
            "SELECT utilisateur_id FROM tuteur
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            t.0,
            ecole.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .map(|r| r.utilisateur_id),
        // Un élève est connu de l'école s'il y a une inscription (toutes années).
        FicheCompte::Eleve(e) => sqlx::query!(
            "SELECT e.utilisateur_id FROM eleve e
              WHERE e.id = $1 AND e.deleted_at IS NULL
                AND EXISTS (SELECT 1 FROM inscription i
                             WHERE i.eleve_id = e.id AND i.ecole_id = $2 AND i.deleted_at IS NULL)
                FOR UPDATE OF e",
            e.0,
            ecole.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .map(|r| r.utilisateur_id),
    };
    ligne.ok_or(Erreur::Introuvable {
        entite: match fiche {
            FicheCompte::Tuteur(_) => "tuteur",
            FicheCompte::Eleve(_) => "élève",
        },
    })
}

/// Le rattachement vivant (en attente ou confirmé) de la fiche, verrouillé.
async fn rattachement_vivant(
    cx: &mut PgConnection,
    ecole: EcoleId,
    fiche: FicheCompte,
) -> Result<Option<(Uuid, String)>, Erreur> {
    Ok(sqlx::query!(
        "SELECT id, statut FROM rattachement_compte
          WHERE ecole_id = $1 AND (tuteur_id = $2 OR eleve_id = $3)
            AND statut IN ('en_attente', 'confirme') AND deleted_at IS NULL
            FOR UPDATE",
        ecole.0,
        fiche.tuteur(),
        fiche.eleve()
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|r| (r.id, r.statut)))
}

/// La fiche est libre : ni compte, ni rattachement en attente.
async fn fiche_libre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    fiche: FicheCompte,
) -> Result<(), Erreur> {
    if fiche_verrouillee(cx, ctx.ecole_id, fiche).await?.is_some() {
        return Err(Erreur::metier(
            "COMPTE_DEJA_RATTACHE",
            "Cette fiche a déjà un compte : le détacher d'abord pour en rattacher un autre.",
        ));
    }
    if rattachement_vivant(cx, ctx.ecole_id, fiche)
        .await?
        .is_some()
    {
        return Err(Erreur::metier(
            "RATTACHEMENT_EN_ATTENTE",
            "Un rattachement attend déjà la réponse du cloud pour cette fiche.",
        ));
    }
    Ok(())
}

/// Le compte est-il déjà lié à une autre fiche (D74 : un compte par fiche tuteur d'une
/// école ; un compte élève pour une seule fiche) ?
async fn deja_lie(
    cx: &mut PgConnection,
    ecole: EcoleId,
    fiche: FicheCompte,
    compte: Uuid,
) -> Result<bool, Erreur> {
    Ok(match fiche {
        FicheCompte::Tuteur(t) => {
            sqlx::query_scalar!(
                "SELECT EXISTS (SELECT 1 FROM tuteur WHERE ecole_id = $1 AND utilisateur_id = $2
                                AND id <> $3 AND deleted_at IS NULL) AS \"lie!\"",
                ecole.0,
                compte,
                t.0
            )
            .fetch_one(&mut *cx)
            .await?
        }
        FicheCompte::Eleve(e) => {
            sqlx::query_scalar!(
                "SELECT EXISTS (SELECT 1 FROM eleve WHERE utilisateur_id = $1 AND id <> $2
                                AND deleted_at IS NULL) AS \"lie!\"",
                compte,
                e.0
            )
            .fetch_one(&mut *cx)
            .await?
        }
    })
}

fn deja_lie_ailleurs() -> Erreur {
    Erreur::metier(
        "COMPTE_DEJA_LIE",
        "Ce compte est déjà rattaché à une autre fiche de l'école.",
    )
}

/// Donne le compte à la fiche.
async fn lier_fiche(
    cx: &mut PgConnection,
    fiche: FicheCompte,
    compte: Uuid,
    auteur: Uuid,
    appareil: Uuid,
) -> Result<(), Erreur> {
    match fiche {
        FicheCompte::Tuteur(t) => sqlx::query!(
            "UPDATE tuteur SET utilisateur_id = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
            t.0,
            compte,
            auteur,
            appareil
        )
        .execute(&mut *cx)
        .await?,
        FicheCompte::Eleve(e) => sqlx::query!(
            "UPDATE eleve SET utilisateur_id = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
            e.0,
            compte,
            auteur,
            appareil
        )
        .execute(&mut *cx)
        .await?,
    };
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn inserer_rattachement(
    cx: &mut PgConnection,
    ctx: &Contexte,
    fiche: FicheCompte,
    compte: Option<Uuid>,
    forme: FormeRattachement,
    code: Option<&str>,
    statut: StatutRattachement,
) -> Result<RattachementId, Erreur> {
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO rattachement_compte (id, ecole_id, cible, tuteur_id, eleve_id, utilisateur_id,
                                          forme, code, statut, identite_verifiee_par, traite_le,
                                          modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                 CASE WHEN $9 = 'en_attente' THEN NULL ELSE now() END, $10, $11)",
        id,
        ctx.ecole_id.0,
        fiche.cible().as_str(),
        fiche.tuteur(),
        fiche.eleve(),
        compte,
        forme.as_str(),
        code,
        statut.as_str(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(RattachementId(id))
}

/// D84 : rattache le compte présenté (QR ou code court) à la fiche, l'identité vue en
/// personne. Un QR d'un compte déjà connu de l'école est confirmé tout de suite ; sinon le
/// rattachement attend la réponse du cloud.
pub async fn rattacher_compte(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeRattachement,
) -> Result<Rattachement, Erreur> {
    // La forme d'abord, hors transaction.
    let qr = if est_qr(&d.code) {
        Some(lire_qr(&d.code)?)
    } else {
        None
    };
    let code = match &qr {
        Some(_) => d.code.trim().to_owned(),
        None => lire_code_court(&d.code)?,
    };
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        verifier_rattachement(
            d.identite_verifiee,
            qr.as_ref().and_then(|q| q.expire_le()),
            OffsetDateTime::now_utc(),
        )?;
        fiche_libre(&mut tx, ctx, d.fiche).await?;
        let Some(qr) = &qr else {
            let id = inserer_rattachement(
                &mut tx,
                ctx,
                d.fiche,
                None,
                FormeRattachement::Saisi,
                Some(&code),
                StatutRattachement::EnAttente,
            )
            .await?;
            tx.commit().await?;
            return Ok(Rattachement {
                id,
                statut: StatutRattachement::EnAttente,
            });
        };
        // La clé publique reçue avec les référentiels ; sans elle, le cloud vérifiera.
        let cle = sqlx::query_scalar!(
            "SELECT cle_publique FROM cle_plateforme WHERE actif AND deleted_at IS NULL"
        )
        .fetch_optional(&mut *tx)
        .await?;
        let mut statut = StatutRattachement::EnAttente;
        if let Some(cle) = cle {
            if !securite::signature_valide(&cle, &qr.message, &qr.signature) {
                return Err(Erreur::validation(
                    "CODE_LIAISON_INVALIDE",
                    "Ce code de liaison n'est pas reconnu. Demander à la personne d'afficher à nouveau son code dans son compte.",
                ));
            }
            let connu = sqlx::query_scalar!(
                "SELECT actif FROM utilisateur WHERE id = $1 AND deleted_at IS NULL",
                qr.utilisateur
            )
            .fetch_optional(&mut *tx)
            .await?;
            if connu == Some(true) {
                if deja_lie(&mut tx, ctx.ecole_id, d.fiche, qr.utilisateur).await? {
                    return Err(deja_lie_ailleurs());
                }
                lier_fiche(
                    &mut tx,
                    d.fiche,
                    qr.utilisateur,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0,
                )
                .await?;
                statut = StatutRattachement::Confirme;
            }
        }
        let id = inserer_rattachement(
            &mut tx,
            ctx,
            d.fiche,
            Some(qr.utilisateur),
            FormeRattachement::Qr,
            Some(&code),
            statut,
        )
        .await?;
        tx.commit().await?;
        Ok(Rattachement { id, statut })
    })
    .await
}

/// La fiche perd son compte ; son rattachement (confirmé ou en attente) est clos.
pub async fn detacher_compte(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: FicheCompte,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        let compte = fiche_verrouillee(&mut tx, ctx.ecole_id, fiche).await?;
        let vivant = rattachement_vivant(&mut tx, ctx.ecole_id, fiche).await?;
        if compte.is_none() && vivant.is_none() {
            return Err(aucun_compte());
        }
        if compte.is_some() {
            let table = match fiche {
                FicheCompte::Tuteur(_) => "tuteur",
                FicheCompte::Eleve(_) => "eleve",
            };
            // Le nom de table est constant (deux valeurs).
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET utilisateur_id = NULL, modifie_par = $2, appareil_id = $3 WHERE id = $1"
            )))
            .bind(fiche.tuteur().or(fiche.eleve()))
            .bind(ctx.utilisateur_id.0)
            .bind(ctx.appareil_id.0)
            .execute(&mut *tx)
            .await?;
        }
        if let Some((id, _)) = vivant {
            sqlx::query!(
                "UPDATE rattachement_compte
                    SET statut = 'detache', traite_le = coalesce(traite_le, now()),
                        modifie_par = $2, appareil_id = $3
                  WHERE id = $1",
                id,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// D84, en secours : la personne n'a ni Internet ni téléphone. L'école crée le compte, le
/// rattache d'office, et remet le code d'activation en main propre.
pub async fn creer_compte_portail_secours(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: FicheCompte,
    nom: &str,
    prenom: &str,
    identifiant: &str,
) -> Result<CompteCree, Erreur> {
    let compte = NouveauCompte::verifier(nom, prenom, identifiant)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        fiche_libre(&mut tx, ctx, fiche).await?;
        // Les droits vus : on peut payer le coût d'Argon2.
        let ouverture = preparer_ouverture(None)?;
        let utilisateur = inserer_compte(
            &mut tx,
            &compte,
            &ouverture,
            Some(ctx.utilisateur_id),
            Some(ctx.appareil_id.0),
        )
        .await?;
        lier_fiche(
            &mut tx,
            fiche,
            utilisateur.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
        )
        .await?;
        inserer_rattachement(
            &mut tx,
            ctx,
            fiche,
            Some(utilisateur.0),
            FormeRattachement::Secours,
            None,
            StatutRattachement::Confirme,
        )
        .await?;
        tx.commit().await?;
        Ok(CompteCree {
            utilisateur_id: utilisateur,
            code_activation: ouverture.code_activation.clone(),
        })
    })
    .await
}

// --- Au secrétariat (B52, D-113) ---------------------------------------------------------------

/// Ce que l'école sait du compte ; vide s'il n'existe pas (ou plus).
pub(crate) async fn compte_de_famille(
    cx: &mut PgConnection,
    ecole: EcoleId,
    compte: Uuid,
) -> Result<Option<CompteDeFamille>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT u.actif, u.telephone_verifie OR u.email_verifie AS "verifie!",
                  EXISTS (SELECT 1 FROM affectation a
                           WHERE a.utilisateur_id = u.id AND a.ecole_id = $2 AND a.actif
                             AND a.deleted_at IS NULL) AS "personnel!",
                  EXISTS (SELECT 1 FROM rattachement_compte r
                           WHERE r.utilisateur_id = u.id AND r.ecole_id = $2
                             AND r.forme = 'secours' AND r.deleted_at IS NULL) AS "ouvert_ici!"
             FROM utilisateur u WHERE u.id = $1 AND u.deleted_at IS NULL"#,
        compte,
        ecole.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(|r| CompteDeFamille {
        actif: r.actif,
        verifie: r.verifie,
        personnel: r.personnel,
        ouvert_ici: r.ouvert_ici,
    }))
}

/// Le compte de secours que l'école avait ouvert pour cette fiche et qu'elle a détaché depuis,
/// s'il est encore à elle et ne sert à personne d'autre ici : on le reprend.
async fn compte_a_reprendre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    fiche: FicheCompte,
) -> Result<Option<Uuid>, Erreur> {
    let Some(u) = sqlx::query_scalar!(
        r#"SELECT r.utilisateur_id AS "id!"
             FROM rattachement_compte r
            WHERE r.ecole_id = $1 AND (r.tuteur_id = $2 OR r.eleve_id = $3)
              AND r.forme = 'secours' AND r.statut = 'detache' AND r.deleted_at IS NULL
              AND NOT EXISTS (SELECT 1 FROM tuteur t
                               WHERE t.utilisateur_id = r.utilisateur_id AND t.ecole_id = $1
                                 AND t.deleted_at IS NULL)
              AND NOT EXISTS (SELECT 1 FROM eleve e
                               WHERE e.utilisateur_id = r.utilisateur_id AND e.deleted_at IS NULL)
            ORDER BY r.created_at DESC, r.id DESC LIMIT 1"#,
        ctx.ecole_id.0,
        fiche.tuteur(),
        fiche.eleve()
    )
    .fetch_optional(&mut *cx)
    .await?
    else {
        return Ok(None);
    };
    Ok(compte_de_famille(cx, ctx.ecole_id, u)
        .await?
        .filter(|c| peut_remettre_un_code(*c).is_ok())
        .map(|_| u))
}

/// Remplace ce qui ouvre le compte par un code neuf ; l'ancien mot de passe ne vaut plus rien.
async fn poser_un_code(
    cx: &mut PgConnection,
    ctx: &Contexte,
    compte: Uuid,
) -> Result<CodeRemis, Erreur> {
    let code = securite::code_activation()?;
    let u = sqlx::query!(
        r#"UPDATE utilisateur SET mot_de_passe_hash = NULL, code_activation_hash = $2,
                  modifie_par = $3, appareil_id = $4
            WHERE id = $1 RETURNING nom, prenom, identifiant::text AS "identifiant!""#,
        compte,
        securite::hacher(&code)?,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(CodeRemis {
        nom: u.nom,
        prenom: u.prenom,
        identifiant: u.identifiant,
        code,
    })
}

/// Le premier identifiant libre pour cette fiche : le code de l'école, puis le téléphone du
/// parent ou le matricule de l'élève (à défaut, son nom), puis un numéro s'il est déjà pris (le
/// téléphone d'un ménage sert souvent à deux). Verrouillé jusqu'à la fin de la transaction.
async fn identifiant_libre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    suffixe: &str,
) -> Result<String, Erreur> {
    let e = sqlx::query!(
        "SELECT code_officiel, nom FROM ecole WHERE id = $1",
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let prefixe = prefixe_de_secours(e.code_officiel.as_deref(), &e.nom, ctx.ecole_id.0);
    let base = identifiant_de_secours(&prefixe, suffixe);
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('identifiant:' || $1::text, 0))",
        base
    )
    .execute(&mut *cx)
    .await?;
    let mut propose = base.clone();
    let mut n = 1;
    while sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM utilisateur
                           WHERE identifiant = $1::text::citext AND deleted_at IS NULL) AS "pris!""#,
        propose
    )
    .fetch_one(&mut *cx)
    .await?
    {
        n += 1;
        propose = format!("{base}-{n}");
    }
    Ok(propose)
}

/// D84, en secours : l'école ouvre le compte de la personne de la fiche, l'identité vue en
/// personne, et le moteur lui donne un identifiant. Un compte de secours détaché de cette fiche
/// se reprend avec un code neuf au lieu d'en ouvrir un second **[AMÉLIORATION]**.
pub async fn ouvrir_compte(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: FicheCompte,
    identite_verifiee: bool,
) -> Result<CodeRemis, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        verifier_rattachement(identite_verifiee, None, OffsetDateTime::now_utc())?;
        fiche_libre(&mut tx, ctx, fiche).await?;
        let (compte, remis) = match compte_a_reprendre(&mut tx, ctx, fiche).await? {
            Some(u) => (u, poser_un_code(&mut tx, ctx, u).await?),
            None => {
                let (nom, prenom, numero) = match fiche {
                    FicheCompte::Tuteur(t) => sqlx::query!(
                        "SELECT nom, prenom, telephone FROM tuteur WHERE id = $1",
                        t.0
                    )
                    .fetch_one(&mut *tx)
                    .await
                    .map(|r| {
                        let t = r.telephone;
                        (
                            r.nom,
                            r.prenom,
                            t.map(|t| t.trim_start_matches("+224").to_owned()),
                        )
                    })?,
                    FicheCompte::Eleve(e) => sqlx::query!(
                        r#"SELECT e.nom, e.prenom, m.matricule AS "matricule?"
                             FROM eleve e
                             LEFT JOIN matricule_ecole m ON m.eleve_id = e.id AND m.ecole_id = $2
                                                        AND m.deleted_at IS NULL
                            WHERE e.id = $1"#,
                        e.0,
                        ctx.ecole_id.0
                    )
                    .fetch_one(&mut *tx)
                    .await
                    .map(|r| (r.nom, r.prenom, r.matricule))?,
                };
                let suffixe = numero
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| format!("{prenom} {nom}"));
                let identifiant = identifiant_libre(&mut tx, ctx, &suffixe).await?;
                let neuf = NouveauCompte::verifier(&nom, &prenom, &identifiant)?;
                let ouverture = preparer_ouverture(None)?;
                let u = inserer_compte(
                    &mut tx,
                    &neuf,
                    &ouverture,
                    Some(ctx.utilisateur_id),
                    Some(ctx.appareil_id.0),
                )
                .await?;
                let code = ouverture.code_activation.unwrap_or_default();
                (
                    u.0,
                    CodeRemis {
                        nom,
                        prenom,
                        identifiant,
                        code,
                    },
                )
            }
        };
        lier_fiche(
            &mut tx,
            fiche,
            compte,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
        )
        .await?;
        inserer_rattachement(
            &mut tx,
            ctx,
            fiche,
            Some(compte),
            FormeRattachement::Secours,
            None,
            StatutRattachement::Confirme,
        )
        .await?;
        tx.commit().await?;
        Ok(remis)
    })
    .await
}

/// La famille a perdu son mot de passe, ou le papier : un code neuf, remis en main propre après
/// avoir vu la personne. Seulement pour un compte ouvert par cette école (`peut_remettre_un_code`).
/// Au cloud, ce code passe devant ce qui y était gardé (T19 de la référence).
pub async fn remettre_un_code(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: FicheCompte,
    identite_verifiee: bool,
) -> Result<CodeRemis, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        verifier_rattachement(identite_verifiee, None, OffsetDateTime::now_utc())?;
        let compte = fiche_verrouillee(&mut tx, ctx.ecole_id, fiche)
            .await?
            .ok_or_else(aucun_compte)?;
        // Le compte verrouillé : une affectation posée au même moment se lit avant ou après.
        sqlx::query_scalar!(
            "SELECT id FROM utilisateur WHERE id = $1 FOR UPDATE",
            compte
        )
        .fetch_optional(&mut *tx)
        .await?;
        let situation = compte_de_famille(&mut tx, ctx.ecole_id, compte)
            .await?
            .ok_or_else(aucun_compte)?;
        peut_remettre_un_code(situation)?;
        let remis = poser_un_code(&mut tx, ctx, compte).await?;
        tx.commit().await?;
        Ok(remis)
    })
    .await
}

fn aucun_compte() -> Erreur {
    Erreur::metier(
        "AUCUN_COMPTE_RATTACHE",
        "Cette fiche n'a pas de compte rattaché.",
    )
}

/// **[AMÉLIORATION]** D35, une personne a un seul compte : un parent qui travaille à l'école garde
/// le sien. L'école connaît déjà ce compte : ni code de liaison, ni réponse du cloud à attendre.
pub async fn rattacher_le_personnel(
    pool: &PgPool,
    ctx: &Contexte,
    tuteur: TuteurId,
    compte: UtilisateurId,
    identite_verifiee: bool,
) -> Result<(), Erreur> {
    let fiche = FicheCompte::Tuteur(tuteur);
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        verifier_rattachement(identite_verifiee, None, OffsetDateTime::now_utc())?;
        fiche_libre(&mut tx, ctx, fiche).await?;
        if !compte_de_famille(&mut tx, ctx.ecole_id, compte.0)
            .await?
            .is_some_and(|c| c.actif && c.personnel)
        {
            return Err(Erreur::metier(
                "PAS_DU_PERSONNEL",
                "Ce compte n'est pas celui d'une personne qui travaille à l'école.",
            ));
        }
        if deja_lie(&mut tx, ctx.ecole_id, fiche, compte.0).await? {
            return Err(deja_lie_ailleurs());
        }
        lier_fiche(
            &mut tx,
            fiche,
            compte.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
        )
        .await?;
        inserer_rattachement(
            &mut tx,
            ctx,
            fiche,
            Some(compte.0),
            FormeRattachement::Personnel,
            None,
            StatutRattachement::Confirme,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// La demande refusée par le cloud ne sera pas recommencée : elle quitte les listes (gardée en
/// base). La fiche redevient « sans compte ».
pub async fn classer_refus(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: FicheCompte,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("compte_portail.gerer")?;
        fiche_verrouillee(&mut tx, ctx.ecole_id, fiche).await?;
        let n = sqlx::query!(
            "UPDATE rattachement_compte SET deleted_at = now(), modifie_par = $4, appareil_id = $5
              WHERE ecole_id = $1 AND (tuteur_id = $2 OR eleve_id = $3) AND statut = 'rejete'
                AND deleted_at IS NULL",
            ctx.ecole_id.0,
            fiche.tuteur(),
            fiche.eleve(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::metier(
                "RIEN_A_CLASSER",
                "Aucune demande refusée pour cette fiche.",
            ));
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Un rattachement, vu du bureau.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RattachementVue {
    pub id: RattachementId,
    pub fiche: FicheCompte,
    pub nom: String,
    pub prenom: String,
    pub forme: FormeRattachement,
    pub statut: StatutRattachement,
    pub motif_rejet: Option<String>,
    pub fait_le: OffsetDateTime,
    pub traite_le: Option<OffsetDateTime>,
}

/// Les rattachements de l'école, du plus récent au plus ancien (détachés exclus).
pub async fn rattachements(pool: &PgPool, ctx: &Contexte) -> Result<Vec<RattachementVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx)
        .await?
        .exiger("compte_portail.gerer")?;
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT r.id, r.tuteur_id, r.eleve_id, r.forme, r.statut, r.motif_rejet,
                r.created_at, r.traite_le,
                coalesce(t.nom, e.nom) AS \"nom!\", coalesce(t.prenom, e.prenom) AS \"prenom!\"
           FROM rattachement_compte r
           LEFT JOIN tuteur t ON t.id = r.tuteur_id
           LEFT JOIN eleve e ON e.id = r.eleve_id
          WHERE r.ecole_id = $1 AND r.statut <> 'detache' AND r.deleted_at IS NULL
          ORDER BY r.created_at DESC, r.id DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let fiche = match (r.tuteur_id, r.eleve_id) {
            (Some(t), _) => FicheCompte::Tuteur(TuteurId(t)),
            (None, Some(e)) => FicheCompte::Eleve(EleveId(e)),
            (None, None) => continue,
        };
        v.push(RattachementVue {
            id: RattachementId(r.id),
            fiche,
            nom: r.nom,
            prenom: r.prenom,
            forme: r.forme.parse()?,
            statut: r.statut.parse()?,
            motif_rejet: r.motif_rejet,
            fait_le: r.created_at,
            traite_le: r.traite_le,
        });
    }
    Ok(v)
}

// --- À l'école, après une réception du cloud --------------------------------------------

/// Applique les réponses du cloud aux rattachements en attente : la fiche reçoit son compte,
/// ou le rattachement est rejeté avec le motif. Rend le nombre de rattachements traités.
/// Une confirmation dont le compte n'est pas encore arrivé attend la réception suivante.
pub async fn appliquer_confirmations(pool: &PgPool) -> Result<u32, Erreur> {
    let (ecole, appareil) = match contexte::installation(&mut *pool.acquire().await?).await {
        Ok(i) => i,
        // Une base sans école installée (restauration en cours, essais) : rien à appliquer.
        Err(e) if e.code() == "NON_INSTALLE" => return Ok(0),
        Err(e) => return Err(e),
    };
    let candidats = sqlx::query!(
        "SELECT c.rattachement_compte_id AS id, r.tuteur_id, r.eleve_id
           FROM confirmation_rattachement c
           JOIN rattachement_compte r ON r.id = c.rattachement_compte_id AND r.ecole_id = c.ecole_id
          WHERE c.ecole_id = $1 AND r.statut = 'en_attente'
            AND c.deleted_at IS NULL AND r.deleted_at IS NULL
          ORDER BY r.created_at, r.id",
        ecole.0
    )
    .fetch_all(pool)
    .await?;
    let mut traites = 0;
    for c in candidats {
        let fiche = match (c.tuteur_id, c.eleve_id) {
            (Some(t), _) => FicheCompte::Tuteur(TuteurId(t)),
            (None, Some(e)) => FicheCompte::Eleve(EleveId(e)),
            (None, None) => continue,
        };
        let fait: bool =
            rejouer!(async { appliquer_une(pool, ecole, appareil.0, c.id, fiche).await }).await?;
        if fait {
            traites += 1;
        }
    }
    Ok(traites)
}

async fn appliquer_une(
    pool: &PgPool,
    ecole: EcoleId,
    appareil: Uuid,
    rattachement: Uuid,
    fiche: FicheCompte,
) -> Result<bool, Erreur> {
    let mut tx = pool.begin().await?;
    // La fiche d'abord (même ordre que rattacher et détacher), puis le rattachement, relu.
    let compte_actuel = match fiche_verrouillee(&mut tx, ecole, fiche).await {
        Ok(c) => c,
        Err(Erreur::Introuvable { .. }) => None,
        Err(e) => return Err(e),
    };
    let Some(r) = sqlx::query!(
        "SELECT r.identite_verifiee_par, c.resultat, c.utilisateur_id, c.motif
           FROM rattachement_compte r
           JOIN confirmation_rattachement c ON c.rattachement_compte_id = r.id
                                           AND c.ecole_id = r.ecole_id AND c.deleted_at IS NULL
          WHERE r.id = $1 AND r.ecole_id = $2 AND r.statut = 'en_attente'
            FOR UPDATE OF r",
        rattachement,
        ecole.0
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let auteur = r.identite_verifiee_par;
    let rejeter = async |tx: &mut PgConnection, motif: &str| -> Result<(), Erreur> {
        sqlx::query!(
            "UPDATE rattachement_compte
                SET statut = 'rejete', motif_rejet = $2, traite_le = now(),
                    modifie_par = $3, appareil_id = $4
              WHERE id = $1",
            rattachement,
            motif,
            auteur,
            appareil
        )
        .execute(&mut *tx)
        .await?;
        Ok(())
    };
    match (r.resultat.as_str(), r.utilisateur_id) {
        ("confirme", Some(compte)) => {
            let present = sqlx::query_scalar!(
                "SELECT EXISTS (SELECT 1 FROM utilisateur WHERE id = $1) AS \"present!\"",
                compte
            )
            .fetch_one(&mut *tx)
            .await?;
            if !present {
                // Le compte arrivera avec un lot suivant.
                return Ok(false);
            }
            if compte_actuel.is_some_and(|c| c != compte) {
                rejeter(&mut tx, "La fiche a reçu un autre compte entre-temps.").await?;
            } else if deja_lie(&mut tx, ecole, fiche, compte).await? {
                rejeter(
                    &mut tx,
                    "Ce compte est déjà rattaché à une autre fiche de l'école.",
                )
                .await?;
            } else {
                if compte_actuel.is_none() {
                    lier_fiche(&mut tx, fiche, compte, auteur, appareil).await?;
                }
                sqlx::query!(
                    "UPDATE rattachement_compte
                        SET statut = 'confirme', utilisateur_id = $2, traite_le = now(),
                            modifie_par = $3, appareil_id = $4
                      WHERE id = $1",
                    rattachement,
                    compte,
                    auteur,
                    appareil
                )
                .execute(&mut *tx)
                .await?;
            }
        }
        _ => {
            let motif = r.motif.unwrap_or_else(|| "Refusé par le cloud.".to_owned());
            rejeter(&mut tx, &motif).await?;
        }
    }
    tx.commit().await?;
    Ok(true)
}

// --- Au cloud, après une réception d'une école ------------------------------------------

/// Répond aux rattachements en attente de l'école : vérifie le code (signature du QR, ou
/// code court retrouvé par son empreinte, une seule fois), le compte, et écrit une
/// `confirmation_rattachement`, qui descendra vers cette école seulement. Rend le nombre
/// de réponses écrites.
pub async fn traiter_rattachements(pool: &PgPool, ecole: EcoleId) -> Result<u32, Erreur> {
    let attente = sqlx::query_scalar!(
        "SELECT r.id FROM rattachement_compte r
          WHERE r.ecole_id = $1 AND r.statut = 'en_attente' AND r.deleted_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM confirmation_rattachement c
                             WHERE c.rattachement_compte_id = r.id AND c.deleted_at IS NULL)
          ORDER BY r.created_at, r.id",
        ecole.0
    )
    .fetch_all(pool)
    .await?;
    let mut ecrites = 0;
    for id in attente {
        if rejouer!(async { repondre(pool, ecole, id).await }).await? {
            ecrites += 1;
        }
    }
    Ok(ecrites)
}

async fn repondre(pool: &PgPool, ecole: EcoleId, rattachement: Uuid) -> Result<bool, Erreur> {
    let mut tx = pool.begin().await?;
    // Une réponse par rattachement, même si deux réceptions de l'école se croisent.
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('rattachement:' || $1::text, 0))",
        rattachement.to_string()
    )
    .execute(&mut *tx)
    .await?;
    let Some(r) = sqlx::query!(
        "SELECT r.forme, r.code, r.utilisateur_id, r.tuteur_id, r.eleve_id
           FROM rattachement_compte r
          WHERE r.id = $1 AND r.ecole_id = $2 AND r.statut = 'en_attente'
            AND NOT EXISTS (SELECT 1 FROM confirmation_rattachement c
                             WHERE c.rattachement_compte_id = r.id AND c.deleted_at IS NULL)",
        rattachement,
        ecole.0
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let fiche = match (r.tuteur_id, r.eleve_id) {
        (Some(t), _) => FicheCompte::Tuteur(TuteurId(t)),
        (None, Some(e)) => FicheCompte::Eleve(EleveId(e)),
        (None, None) => return Ok(false),
    };
    let maintenant = OffsetDateTime::now_utc();
    let compte: Result<Uuid, &str> = match r.forme.as_str() {
        "qr" => {
            let cle = sqlx::query_scalar!(
                "SELECT cle_publique FROM cle_plateforme WHERE actif AND deleted_at IS NULL"
            )
            .fetch_optional(&mut *tx)
            .await?;
            match (r.code.as_deref().map(lire_qr), cle) {
                (Some(Ok(qr)), Some(cle))
                    if securite::signature_valide(&cle, &qr.message, &qr.signature)
                        && Some(qr.utilisateur) == r.utilisateur_id =>
                {
                    if qr
                        .expire_le()
                        .is_some_and(|e| encore_valable(e, maintenant, TOLERANCE_SYNCHRO))
                    {
                        Ok(qr.utilisateur)
                    } else {
                        Err("Code de liaison expiré : la personne en affiche un nouveau.")
                    }
                }
                _ => Err("Code de liaison non reconnu."),
            }
        }
        _ => {
            let empreinte = r
                .code
                .as_deref()
                .and_then(|c| lire_code_court(c).ok())
                .map(|c| securite::empreinte(&c));
            let trouve = match empreinte {
                None => None,
                Some(e) => {
                    sqlx::query_scalar!(
                        "UPDATE code_liaison SET utilise_le = now()
                      WHERE empreinte = $1 AND deleted_at IS NULL AND utilise_le IS NULL
                        AND expire_le + $2::bigint * interval '1 second' >= now()
                    RETURNING utilisateur_id",
                        e,
                        TOLERANCE_SYNCHRO.whole_seconds()
                    )
                    .fetch_optional(&mut *tx)
                    .await?
                }
            };
            trouve.ok_or("Code de liaison inconnu, déjà utilisé ou expiré.")
        }
    };
    let compte = match compte {
        Ok(u) => {
            let actif = sqlx::query_scalar!(
                "SELECT actif FROM utilisateur WHERE id = $1 AND deleted_at IS NULL",
                u
            )
            .fetch_optional(&mut *tx)
            .await?;
            if actif != Some(true) {
                Err("Compte inconnu ou fermé.")
            } else if deja_lie(&mut tx, ecole, fiche, u).await? {
                Err("Ce compte est déjà rattaché à une autre fiche de l'école.")
            } else {
                Ok(u)
            }
        }
        Err(m) => Err(m),
    };
    let (resultat, utilisateur, motif) = match compte {
        Ok(u) => ("confirme", Some(u), None),
        Err(m) => ("rejete", None, Some(m)),
    };
    sqlx::query!(
        "INSERT INTO confirmation_rattachement (id, ecole_id, rattachement_compte_id,
                                                utilisateur_id, resultat, motif)
         VALUES ($1, $2, $3, $4, $5, $6)",
        Uuid::now_v7(),
        ecole.0,
        rattachement,
        utilisateur,
        resultat,
        motif
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}
