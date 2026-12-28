//! Le personnel, une personne à la fois (B35, D-094) : sa fiche d'enseignant, son compte et ses
//! rôles changent **ensemble**, dans une transaction. Les garde-fous restent ceux de
//! `domaine::droits` (D81, D145) ; tout changement de droits passe par `affectations`, tracé.

use std::collections::BTreeSet;

use domaine::connexion::Identifiant;
use domaine::droits::{Cible, peut_affecter};
use domaine::enums::Sexe;
use domaine::id::{EnseignantId, UtilisateurId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::affectations::{CibleAffectation, affecter_dans, retirer_dans};
use super::comptes::{NouveauCompte, inserer_compte, preparer_ouverture};
use super::droits::{self, Droits};
use crate::contexte::Contexte;
use crate::etablissement::structure::{DemandeEnseignant, inserer_enseignant, verifier_enseignant};
use crate::rejouer;
use crate::{Erreur, securite};

pub const ENSEIGNANT: &str = "enseignant";
const FICHES: &str = "enseignant.gerer";
const COMPTES: &str = "utilisateur.affecter";

fn role_enseignant() -> CibleAffectation {
    CibleAffectation::Role(ENSEIGNANT.into())
}

/// Une personne à ajouter : ce qu'elle fait, et si elle se connecte.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandePersonne {
    pub nom: String,
    pub prenom: String,
    pub sexe: Option<Sexe>,
    pub telephone: Option<String>,
    pub matricule: Option<String>,
    pub roles: Vec<CibleAffectation>,
    /// Elle se connecte à l'application.
    pub compte: bool,
    /// Avec quoi ; vide : son téléphone.
    pub identifiant: Option<String>,
    /// Quelqu'un porte déjà ce nom, et c'est une autre personne.
    #[serde(default)]
    pub meme_nom: bool,
    /// Ce numéro a déjà un compte, et c'est la même personne.
    #[serde(default)]
    pub meme_compte: bool,
}

/// Ce qu'il faut remettre à la personne ; la base n'en garde que l'empreinte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRemis {
    pub nom: String,
    pub prenom: String,
    pub identifiant: String,
    pub code: String,
}

/// Ce que l'ajout a fait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ajout {
    pub code: Option<CodeRemis>,
    /// Le compte existait : la personne garde son mot de passe.
    pub compte_connu: bool,
}

fn renseigne(v: Option<&String>) -> Option<&str> {
    v.map(|v| v.trim()).filter(|v| !v.is_empty())
}

/// Les rôles et fonctions actifs de quelqu'un ici.
pub(crate) async fn tenus(
    cx: &mut PgConnection,
    ctx: &Contexte,
    compte: Uuid,
) -> Result<BTreeSet<CibleAffectation>, Erreur> {
    use domaine::droits::Tenu;
    let s = droits::situation(cx, ctx.ecole_id, UtilisateurId(compte)).await?;
    Ok(s.affectations
        .into_iter()
        .map(|t| match t {
            Tenu::Role(r) => CibleAffectation::Role(r),
            Tenu::Fonction(f) => CibleAffectation::Fonction(f),
        })
        .collect())
}

fn exiger_role(
    d: &Droits,
    ctx: &Contexte,
    compte: Option<Uuid>,
    cible: &CibleAffectation,
) -> Result<(), Erreur> {
    let soi = compte == Some(ctx.utilisateur_id.0);
    let vise: Cible<'_> = cible.pour_le_domaine();
    Ok(peut_affecter(&d.catalogue, &d.situation, soi, vise)?)
}

/// Prendre la main sur un compte (son code, son identifiant) donne ses droits : il faut pouvoir
/// donner chacun de ses rôles. Sinon l'administrateur entrerait à la place du directeur (D81).
async fn exiger_compte(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &Droits,
    compte: Uuid,
) -> Result<(), Erreur> {
    d.exiger(COMPTES)?;
    if compte == ctx.utilisateur_id.0 {
        return Ok(());
    }
    let roles = tenus(cx, ctx, compte).await?;
    if roles.is_empty() {
        return Err(Erreur::Introuvable { entite: "personne" });
    }
    roles
        .iter()
        .try_for_each(|r| exiger_role(d, ctx, Some(compte), r))
}

/// Quelqu'un en activité porte déjà ce nom ? Signalé, pas refusé (deux postes, double clic).
async fn exiger_nom_libre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nom: &str,
    prenom: &str,
) -> Result<(), Erreur> {
    let cle = cle_de_comparaison(&format!("{nom} {prenom}"));
    let presents = sqlx::query!(
        r#"SELECT nom AS "nom!", prenom AS "prenom!" FROM enseignant
            WHERE ecole_id = $1 AND actif AND deleted_at IS NULL
            UNION
           SELECT u.nom, u.prenom FROM affectation a JOIN utilisateur u ON u.id = a.utilisateur_id
            WHERE a.ecole_id = $1 AND a.actif AND a.deleted_at IS NULL AND u.deleted_at IS NULL"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    match presents
        .iter()
        .find(|p| cle_de_comparaison(&format!("{} {}", p.nom, p.prenom)) == cle)
    {
        None => Ok(()),
        Some(p) => Err(Erreur::metier(
            "PERSONNE_MEME_NOM",
            format!(
                "{} {} est déjà dans la liste. Une autre personne du même nom : confirmer.",
                p.nom.to_uppercase(),
                p.prenom
            ),
        )),
    }
}

/// Le compte à utiliser : celui que ce numéro ouvre déjà (une seule personne, un seul compte,
/// D35), ou un compte neuf avec son code.
async fn compte_pour(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nom: &str,
    prenom: &str,
    identifiant: Option<&str>,
    meme_compte: bool,
) -> Result<(Uuid, Option<CodeRemis>), Erreur> {
    let Some(identifiant) = identifiant else {
        return Err(Erreur::validation(
            "IDENTIFIANT_MANQUANT",
            "Donner son téléphone, ou un nom de connexion.",
        ));
    };
    let nouveau = NouveauCompte::verifier(nom, prenom, identifiant)?;
    let connu = sqlx::query!(
        "SELECT id, nom, prenom, actif FROM utilisateur
          WHERE (identifiant = $1 OR telephone = $2 OR email = $3) AND deleted_at IS NULL
          ORDER BY identifiant = $1 DESC LIMIT 1 FOR UPDATE",
        nouveau.identifiant.as_str(),
        nouveau.identifiant.telephone().map(|t| t.as_str()),
        nouveau.identifiant.email().map(|e| e.as_str())
    )
    .fetch_optional(&mut *cx)
    .await?;
    if let Some(u) = connu {
        let qui = format!("{} {}", u.nom.to_uppercase(), u.prenom);
        if !u.actif {
            return Err(Erreur::metier(
                "COMPTE_DESACTIVE",
                format!("Le compte de {qui} a été désactivé par la plateforme."),
            ));
        }
        if !meme_compte {
            return Err(Erreur::metier(
                "COMPTE_DEJA_CONNU",
                format!(
                    "Ce numéro ouvre déjà le compte de {qui}. Si c'est la même personne, confirmer : elle garde son mot de passe."
                ),
            ));
        }
        return Ok((u.id, None));
    }
    // Les droits sont vérifiés : on peut payer le coût d'Argon2.
    let ouverture = preparer_ouverture(None)?;
    let id = inserer_compte(
        cx,
        &nouveau,
        &ouverture,
        Some(ctx.utilisateur_id),
        Some(ctx.appareil_id.0),
    )
    .await?;
    let code = ouverture.code_activation.map(|code| CodeRemis {
        nom: nouveau.nom.as_str().to_owned(),
        prenom: nouveau.prenom.as_str().to_owned(),
        identifiant: nouveau.identifiant.as_str().to_owned(),
        code,
    });
    Ok((id.0, code))
}

/// La fiche d'enseignant du compte : la sienne si elle existe (partie ou non), sinon celle d'un
/// enseignant sans compte du même nom, sinon une neuve.
async fn donner_fiche(
    cx: &mut PgConnection,
    ctx: &Contexte,
    compte: Uuid,
    d: &DemandeEnseignant,
) -> Result<(), Erreur> {
    let fiches = sqlx::query!(
        "SELECT id, nom, prenom, utilisateur_id FROM enseignant
          WHERE ecole_id = $1 AND deleted_at IS NULL
            AND (utilisateur_id = $2 OR (utilisateur_id IS NULL AND actif))
          ORDER BY id FOR UPDATE",
        ctx.ecole_id.0,
        compte
    )
    .fetch_all(&mut *cx)
    .await?;
    let cle = cle_de_comparaison(&format!("{} {}", d.nom, d.prenom));
    let meme: Vec<Uuid> = fiches
        .iter()
        .filter(|f| cle_de_comparaison(&format!("{} {}", f.nom, f.prenom)) == cle)
        .map(|f| f.id)
        .collect();
    let sienne = fiches
        .iter()
        .find(|f| f.utilisateur_id == Some(compte))
        .map(|f| f.id)
        .or(match meme[..] {
            [seule] => Some(seule),
            _ => None,
        });
    match sienne {
        Some(id) => {
            sqlx::query!(
                "UPDATE enseignant SET utilisateur_id = $2, actif = true, modifie_par = $3, appareil_id = $4
                  WHERE id = $1 AND (utilisateur_id IS DISTINCT FROM $2 OR NOT actif)",
                id,
                compte,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *cx)
            .await?;
        }
        None => {
            let e = verifier_enseignant(d)?;
            inserer_enseignant(cx, ctx, d.sexe, Some(compte), &e).await?;
        }
    }
    Ok(())
}

/// Ajoute une personne : un enseignant sans compte n'a qu'une fiche ; les autres rôles se
/// tiennent dans l'application, donc avec un compte.
pub async fn ajouter(pool: &PgPool, ctx: &Contexte, p: &DemandePersonne) -> Result<Ajout, Erreur> {
    let fiche = DemandeEnseignant {
        nom: p.nom.clone(),
        prenom: p.prenom.clone(),
        matricule: p.matricule.clone(),
        sexe: p.sexe,
        telephone: p.telephone.clone(),
        compte: None,
    };
    let e = verifier_enseignant(&fiche)?;
    let roles: BTreeSet<&CibleAffectation> = p.roles.iter().collect();
    let enseigne = roles.contains(&role_enseignant());
    if roles.is_empty() {
        return Err(Erreur::validation(
            "ROLE_MANQUANT",
            "Dire ce que fait cette personne dans l'école.",
        ));
    }
    if !p.compte && roles.len() > usize::from(enseigne) {
        return Err(Erreur::metier(
            "COMPTE_NECESSAIRE",
            "Seul un enseignant peut être noté sans compte : les autres travaillent dans l'application.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        if enseigne {
            d.exiger(FICHES)?;
        }
        if p.compte {
            roles
                .iter()
                .try_for_each(|r| exiger_role(&d, ctx, None, r))?;
        }
        if !p.meme_nom && !p.meme_compte {
            exiger_nom_libre(&mut tx, ctx, &p.nom, &p.prenom).await?;
        }
        if !p.compte {
            inserer_enseignant(&mut tx, ctx, p.sexe, None, &e).await?;
            tx.commit().await?;
            return Ok(Ajout {
                code: None,
                compte_connu: false,
            });
        }
        let identifiant = renseigne(p.identifiant.as_ref()).or(renseigne(p.telephone.as_ref()));
        let (compte, code) =
            compte_pour(&mut tx, ctx, &p.nom, &p.prenom, identifiant, p.meme_compte).await?;
        if code.is_none() && !tenus(&mut tx, ctx, compte).await?.is_empty() {
            return Err(Erreur::metier(
                "PERSONNE_DEJA_LA",
                "Cette personne travaille déjà ici : changer ce qu'elle fait sur sa ligne.",
            ));
        }
        for r in &roles {
            exiger_role(&d, ctx, Some(compte), r)?;
            affecter_dans(&mut tx, ctx, compte, r).await?;
        }
        if enseigne {
            donner_fiche(&mut tx, ctx, compte, &fiche).await?;
        }
        tx.commit().await?;
        Ok(Ajout {
            compte_connu: code.is_none(),
            code,
        })
    })
    .await
}

/// Ouvre l'application à un enseignant qui n'avait pas de compte. Sa fiche ne change pas : il
/// suffit de pouvoir donner le rôle **[HYPOTHÈSE]** (l'administrateur tient les comptes, D80).
pub async fn ouvrir_compte(
    pool: &PgPool,
    ctx: &Contexte,
    fiche: EnseignantId,
    identifiant: &str,
    meme_compte: bool,
) -> Result<Ajout, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        let role = role_enseignant();
        exiger_role(&d, ctx, None, &role)?;
        let f = sqlx::query!(
            "SELECT nom, prenom, utilisateur_id, actif FROM enseignant
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            fiche.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "enseignant",
        })?;
        if !f.actif || f.utilisateur_id.is_some() {
            return Err(Erreur::modifiee_entre_temps());
        }
        let identifiant = Some(identifiant.trim()).filter(|i| !i.is_empty());
        let (compte, code) =
            compte_pour(&mut tx, ctx, &f.nom, &f.prenom, identifiant, meme_compte).await?;
        exiger_role(&d, ctx, Some(compte), &role)?;
        affecter_dans(&mut tx, ctx, compte, &role).await?;
        sqlx::query!(
            "UPDATE enseignant SET utilisateur_id = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1",
            fiche.0,
            compte,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Ajout {
            compte_connu: code.is_none(),
            code,
        })
    })
    .await
}

/// Change ce que fait une personne. `avant` : les rôles lus à l'écran ; s'ils ont changé
/// entre-temps, rien n'est écrit. Le rôle d'enseignant et sa fiche vont ensemble (référence § 6).
pub async fn changer_roles(
    pool: &PgPool,
    ctx: &Contexte,
    compte: UtilisateurId,
    avant: &[CibleAffectation],
    ajouter: &[CibleAffectation],
    retirer: &[CibleAffectation],
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        d.exiger(COMPTES)?;
        let u = sqlx::query!(
            r#"SELECT nom, prenom, telephone,
                      EXISTS (SELECT 1 FROM affectation a WHERE a.utilisateur_id = u.id
                                 AND a.ecole_id = $2 AND a.deleted_at IS NULL) AS "ici!"
                 FROM utilisateur u WHERE id = $1 AND deleted_at IS NULL"#,
            compte.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .filter(|u| u.ici)
        .ok_or(Erreur::Introuvable { entite: "personne" })?;
        let actuels = tenus(&mut tx, ctx, compte.0).await?;
        if actuels != avant.iter().cloned().collect() {
            return Err(Erreur::modifiee_entre_temps());
        }
        let mut apres = actuels.clone();
        retirer.iter().for_each(|r| {
            apres.remove(r);
        });
        apres.extend(ajouter.iter().cloned());
        if apres.is_empty() {
            return Err(Erreur::metier(
                "ROLE_MANQUANT",
                "Garder au moins un rôle, ou noter son départ.",
            ));
        }
        for r in actuels.difference(&apres) {
            exiger_role(&d, ctx, Some(compte.0), r)?;
            if *r == role_enseignant() {
                d.exiger(FICHES)?;
                desactiver_fiche(&mut tx, ctx, compte.0).await?;
            }
            retirer_dans(&mut tx, ctx, compte.0, r).await?;
        }
        for r in apres.difference(&actuels) {
            exiger_role(&d, ctx, Some(compte.0), r)?;
            affecter_dans(&mut tx, ctx, compte.0, r).await?;
            if *r == role_enseignant() {
                d.exiger(FICHES)?;
                let fiche = DemandeEnseignant {
                    nom: u.nom.clone(),
                    prenom: u.prenom.clone(),
                    matricule: None,
                    sexe: None,
                    telephone: u.telephone.clone(),
                    compte: None,
                };
                donner_fiche(&mut tx, ctx, compte.0, &fiche).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

async fn desactiver_fiche(
    cx: &mut PgConnection,
    ctx: &Contexte,
    compte: Uuid,
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE enseignant SET actif = false, modifie_par = $3, appareil_id = $4
          WHERE utilisateur_id = $1 AND ecole_id = $2 AND actif AND deleted_at IS NULL",
        compte,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Ses sessions ouvertes sur les postes et les téléphones de l'école se ferment.
async fn fermer_sessions(cx: &mut PgConnection, compte: Uuid) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE session_appareil SET fermee_le = now()
          WHERE utilisateur_id = $1 AND fermee_le IS NULL",
        compte
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// De qui l'on parle : une fiche, un compte, ou les deux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Personne {
    pub compte: Option<UtilisateurId>,
    pub enseignant: Option<EnseignantId>,
}

/// La fiche de la personne, verrouillée ; refuse un compte et une fiche qui ne vont plus
/// ensemble (liés ou déliés entre-temps).
async fn fiche_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    qui: Personne,
) -> Result<Option<Uuid>, Erreur> {
    if qui.compte.is_none() && qui.enseignant.is_none() {
        return Err(Erreur::Introuvable { entite: "personne" });
    }
    let fiche = sqlx::query!(
        "SELECT id, utilisateur_id FROM enseignant
          WHERE ecole_id = $1 AND deleted_at IS NULL AND (id = $2 OR utilisateur_id = $3)
          ORDER BY id FOR UPDATE",
        ctx.ecole_id.0,
        qui.enseignant.map(|e| e.0),
        qui.compte.map(|c| c.0)
    )
    .fetch_all(&mut *cx)
    .await?;
    match &fiche[..] {
        [] if qui.enseignant.is_none() => Ok(None),
        [f] if Some(f.id) == qui.enseignant.map(|e| e.0)
            && f.utilisateur_id == qui.compte.map(|c| c.0) =>
        {
            Ok(Some(f.id))
        }
        _ => Err(Erreur::modifiee_entre_temps()),
    }
}

/// La personne quitte l'école : plus de rôle, fiche désactivée, sessions fermées. Rien n'est
/// effacé ; ses cours restent à son nom jusqu'à ce qu'on les confie (D-080).
pub async fn partir(pool: &PgPool, ctx: &Contexte, qui: Personne) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        let fiche = fiche_de(&mut tx, ctx, qui).await?;
        let roles = match qui.compte {
            Some(c) => tenus(&mut tx, ctx, c.0).await?,
            None => BTreeSet::new(),
        };
        if let Some(f) = fiche {
            d.exiger(FICHES)?;
            let n = sqlx::query!(
                "UPDATE enseignant SET actif = false, modifie_par = $2, appareil_id = $3
                  WHERE id = $1 AND actif",
                f,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            if n.rows_affected() == 0 && roles.is_empty() {
                return Err(Erreur::modifiee_entre_temps());
            }
        } else if roles.is_empty() {
            return Err(Erreur::modifiee_entre_temps());
        }
        if let Some(c) = qui.compte {
            for r in &roles {
                exiger_role(&d, ctx, Some(c.0), r)?;
                retirer_dans(&mut tx, ctx, c.0, r).await?;
            }
            fermer_sessions(&mut tx, c.0).await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Un enseignant revient : même fiche, même compte s'il en avait un.
pub async fn revenir(pool: &PgPool, ctx: &Contexte, qui: Personne) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        d.exiger(FICHES)?;
        let fiche = fiche_de(&mut tx, ctx, qui)
            .await?
            .ok_or(Erreur::Introuvable {
                entite: "enseignant",
            })?;
        if let Some(c) = qui.compte {
            let role = role_enseignant();
            exiger_role(&d, ctx, Some(c.0), &role)?;
            affecter_dans(&mut tx, ctx, c.0, &role).await?;
        }
        sqlx::query!(
            "UPDATE enseignant SET actif = true, modifie_par = $2, appareil_id = $3
              WHERE id = $1 AND NOT actif",
            fiche,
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

/// Mot de passe oublié, ou code perdu : un nouveau code, remis en main propre (D84). L'ancien
/// mot de passe ne marche plus. Une personne au contact vérifié le change seule, au portail.
pub async fn nouveau_code(
    pool: &PgPool,
    ctx: &Contexte,
    compte: UtilisateurId,
) -> Result<CodeRemis, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        exiger_compte(&mut tx, ctx, &d, compte.0).await?;
        if compte == ctx.utilisateur_id {
            return Err(Erreur::metier(
                "CODE_POUR_SOI",
                "Un autre responsable remet le code : personne ne le fait pour soi.",
            ));
        }
        let u = sqlx::query!(
            r#"SELECT nom, prenom, identifiant::text AS "identifiant!",
                      telephone_verifie OR email_verifie AS "verifie!"
                 FROM utilisateur WHERE id = $1 AND deleted_at IS NULL FOR UPDATE"#,
            compte.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if u.verifie {
            return Err(contact_verifie());
        }
        let code = securite::code_activation()?;
        sqlx::query!(
            "UPDATE utilisateur SET mot_de_passe_hash = NULL, code_activation_hash = $2,
                    modifie_par = $3, appareil_id = $4 WHERE id = $1",
            compte.0,
            securite::hacher(&code)?,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        fermer_sessions(&mut tx, compte.0).await?;
        tx.commit().await?;
        Ok(CodeRemis {
            nom: u.nom,
            prenom: u.prenom,
            identifiant: u.identifiant,
            code,
        })
    })
    .await
}

fn contact_verifie() -> Erreur {
    Erreur::metier(
        "COMPTE_VERIFIE",
        "Cette personne a créé son compte elle-même : elle le change elle-même, avec « Mot de passe oublié » sur le portail.",
    )
}

/// Ce que l'on corrige : la fiche si l'on tient les fiches, le compte si l'on tient les comptes.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeCorriger {
    pub nom: String,
    pub prenom: String,
    pub sexe: Option<Sexe>,
    pub telephone: Option<String>,
    pub matricule: Option<String>,
    /// Avec quoi elle se connecte.
    pub identifiant: Option<String>,
    pub version_fiche: Option<i64>,
    pub version_compte: Option<i64>,
}

/// Corrige le nom, le téléphone, l'identifiant. Un compte au contact vérifié appartient à la
/// personne : seule sa fiche change.
pub async fn corriger(
    pool: &PgPool,
    ctx: &Contexte,
    qui: Personne,
    c: &DemandeCorriger,
) -> Result<(), Erreur> {
    let e = verifier_enseignant(&DemandeEnseignant {
        nom: c.nom.clone(),
        prenom: c.prenom.clone(),
        matricule: c.matricule.clone(),
        sexe: c.sexe,
        telephone: c.telephone.clone(),
        compte: None,
    })?;
    let identifiant = renseigne(c.identifiant.as_ref())
        .map(Identifiant::nouveau)
        .transpose()?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let d = droits::de(&mut tx, ctx).await?;
        let permissions = d.permissions();
        let fiche = fiche_de(&mut tx, ctx, qui).await?;
        let mut ecrit = false;
        if let Some(f) = fiche.filter(|_| permissions.contains(FICHES)) {
            let n = sqlx::query!(
                "UPDATE enseignant SET nom = $3, prenom = $4, sexe = $5, telephone = $6, matricule = $7,
                        modifie_par = $8, appareil_id = $9
                  WHERE id = $1 AND version = $2",
                f,
                c.version_fiche.unwrap_or(0),
                e.nom.as_str(),
                e.prenom.as_str(),
                c.sexe.map(Sexe::as_str),
                e.telephone.as_ref().map(|t| t.as_str()),
                e.matricule.as_ref().map(|m| m.as_str()),
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
            if n.rows_affected() == 0 {
                return Err(Erreur::modifiee_entre_temps());
            }
            ecrit = true;
        }
        if let Some(u) = qui.compte.filter(|_| permissions.contains(COMPTES)) {
            let a = sqlx::query!(
                r#"SELECT version, nom, prenom, identifiant::text AS "identifiant!",
                          telephone_verifie OR email_verifie AS "verifie!"
                     FROM utilisateur WHERE id = $1 AND deleted_at IS NULL FOR UPDATE"#,
                u.0
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Erreur::Introuvable { entite: "personne" })?;
            let vise = identifiant.as_ref().map_or(a.identifiant.as_str(), |i| i.as_str());
            let change =
                a.nom != e.nom.as_str() || a.prenom != e.prenom.as_str() || a.identifiant != vise;
            if a.verifie && (a.identifiant != vise || (change && !ecrit)) {
                return Err(contact_verifie());
            }
            if change && !a.verifie {
                exiger_compte(&mut tx, ctx, &d, u.0).await?;
                if Some(a.version) != c.version_compte {
                    return Err(Erreur::modifiee_entre_temps());
                }
                let i = Identifiant::nouveau(vise)?;
                let pris = sqlx::query_scalar!(
                    r#"SELECT EXISTS (SELECT 1 FROM utilisateur
                                       WHERE (identifiant = $2 OR telephone = $3 OR email = $4)
                                         AND id <> $1 AND deleted_at IS NULL) AS "pris!""#,
                    u.0,
                    i.as_str(),
                    i.telephone().map(|t| t.as_str()),
                    i.email().map(|e| e.as_str())
                )
                .fetch_one(&mut *tx)
                .await?;
                if pris {
                    return Err(Erreur::metier(
                        "IDENTIFIANT_DEJA_UTILISE",
                        "Quelqu'un d'autre se connecte déjà avec cela.",
                    ));
                }
                sqlx::query!(
                    "UPDATE utilisateur SET nom = $2, prenom = $3, identifiant = $4, telephone = $5,
                            email = $6, modifie_par = $7, appareil_id = $8 WHERE id = $1",
                    u.0,
                    e.nom.as_str(),
                    e.prenom.as_str(),
                    i.as_str(),
                    i.telephone().map(|t| t.as_str()),
                    i.email().map(|e| e.as_str()),
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
            }
            ecrit = true;
        }
        if !ecrit {
            return Err(Erreur::interdit(if fiche.is_some() {
                FICHES
            } else {
                COMPTES
            }));
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}
