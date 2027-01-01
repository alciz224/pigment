//! Comptes des portails, **au cloud** (D77, D84 ; D-034 ; SERVICES.md « Sous-étape P1 »).
//!
//! La personne crée elle-même son compte ; il n'existe qu'une fois son téléphone ou son
//! e-mail vérifié. Ces services ne prennent pas de `Contexte` d'école : la personne
//! n'appartient à aucune école. Le code à envoyer est rendu à l'appelant, qui le remet au
//! fournisseur (SMS, e-mail ; P5).

use domaine::connexion::{
    ALPHABET_CODE_NEUF, EtatDuCompte, Identifiant, normaliser_code_activation, verifier_connexion,
    verifier_mot_de_passe,
};
use domaine::id::{DemandeCodeId, UtilisateurId};
use domaine::portail::{
    CODES_PAR_HEURE, CODES_PAR_HEURE_RESEAU, DUREE_CODE_LIAISON, DUREE_CODE_VERIFICATION,
    ESSAIS_PERMIS, LONGUEUR_CODE_COURT, LONGUEUR_CODE_VERIFICATION, Reseau, ecrire_qr, message_qr,
};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::acces::comptes::NouveauCompte;
use crate::{Erreur, rejouer, securite};

/// Par où part un code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanalCode {
    Sms,
    Email,
}

impl CanalCode {
    fn as_str(self) -> &'static str {
        match self {
            CanalCode::Sms => "sms",
            CanalCode::Email => "email",
        }
    }
}

/// Un code à envoyer à la personne. Le cloud n'en garde que l'empreinte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeEmis {
    pub demande: DemandeCodeId,
    pub canal: CanalCode,
    pub destination: String,
    pub code: String,
}

/// Une demande de compte, telle que la personne la remplit.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeInscription {
    pub nom: String,
    pub prenom: String,
    /// Téléphone ou e-mail : il sera vérifié.
    pub identifiant: String,
    pub mot_de_passe: String,
}

fn canal_de(identifiant: &Identifiant) -> Result<CanalCode, Erreur> {
    match identifiant {
        Identifiant::Telephone(_) => Ok(CanalCode::Sms),
        Identifiant::Email(_) => Ok(CanalCode::Email),
        Identifiant::Libre(_) => Err(Erreur::validation(
            "CONTACT_REQUIS",
            "Se servir d'un numéro de téléphone ou d'une adresse e-mail : un code y sera envoyé pour le vérifier.",
        )),
    }
}

fn code_verification() -> Result<String, Erreur> {
    securite::code_au_hasard(b"0123456789", LONGUEUR_CODE_VERIFICATION)
}

/// Pas plus de `CODES_PAR_HEURE` codes vers une même destination. Verrou par destination :
/// deux demandes simultanées comptent l'une après l'autre.
async fn limiter(cx: &mut PgConnection, destination: &str) -> Result<(), Erreur> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('code:' || $1::text, 0))",
        destination
    )
    .execute(&mut *cx)
    .await?;
    let n = sqlx::query_scalar!(
        "SELECT count(*) AS \"n!\" FROM code_verification
          WHERE destination = $1 AND created_at > now() - interval '1 hour'",
        destination
    )
    .fetch_one(&mut *cx)
    .await?;
    if n >= CODES_PAR_HEURE {
        return Err(trop_de_codes());
    }
    Ok(())
}

fn trop_de_codes() -> Erreur {
    Erreur::metier(
        "TROP_DE_CODES",
        "Trop de codes demandés : réessayer dans une heure, ou passer au secrétariat de l'école.",
    )
}

/// D-118 : chaque demande compte, pour le compte nommé et pour le réseau d'où elle vient, **avant**
/// de regarder si le compte existe : la réponse est la même dans les deux cas (D79). Sa propre
/// transaction : une demande refusée plus loin a compté quand même. Verrous toujours dans le même
/// ordre : dix demandes en même temps comptent l'une après l'autre.
async fn compter_la_demande(
    pool: &PgPool,
    but: &str,
    identifiant: &str,
    reseau: Option<&Reseau>,
) -> Result<(), Erreur> {
    let reseau = reseau.map(Reseau::as_str);
    let mut tx = pool.begin().await?;
    // « compte » et « reseau » : un nom de connexion peut ressembler à une adresse, et deux demandes
    // croisées s'attendraient l'une l'autre.
    let cles = [
        Some(format!("compte:{identifiant}")),
        reseau.map(|r| format!("reseau:{r}")),
    ];
    for cle in cles.iter().flatten() {
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended('demande_de_code:' || $1::text, 0))",
            cle
        )
        .execute(&mut *tx)
        .await?;
    }
    let n = sqlx::query!(
        "SELECT (SELECT count(*) FROM demande_de_code
                  WHERE identifiant = $1 AND but = $2 AND deleted_at IS NULL
                    AND le > now() - interval '1 hour') AS \"du_compte!\",
                (SELECT count(*) FROM demande_de_code
                  WHERE reseau = $3 AND le > now() - interval '1 hour') AS \"du_reseau!\"",
        identifiant,
        but,
        reseau
    )
    .fetch_one(&mut *tx)
    .await?;
    if n.du_compte >= CODES_PAR_HEURE || n.du_reseau >= CODES_PAR_HEURE_RESEAU {
        return Err(trop_de_codes());
    }
    sqlx::query!(
        "INSERT INTO demande_de_code (id, but, identifiant, reseau) VALUES ($1, $2, $3, $4)",
        Uuid::now_v7(),
        but,
        identifiant,
        reseau
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn identifiant_libre(cx: &mut PgConnection, identifiant: &str) -> Result<(), Erreur> {
    let pris = sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM utilisateur WHERE identifiant = $1 AND deleted_at IS NULL) AS \"pris!\"",
        identifiant
    )
    .fetch_one(&mut *cx)
    .await?;
    if pris {
        return Err(Erreur::metier(
            "IDENTIFIANT_DEJA_UTILISE",
            "Un compte existe déjà avec cet identifiant : se connecter, ou demander un nouveau mot de passe.",
        ));
    }
    Ok(())
}

/// Ce qu'on dit d'un code envoyé (D-114). `ou` : le canal et la destination **masquée** ; sans
/// elle (mot de passe oublié), la phrase ne dit pas si le compte existe (D79).
pub fn phrase_du_code(ou: Option<(CanalCode, &str)>) -> String {
    let minutes = DUREE_CODE_VERIFICATION.whole_minutes();
    match ou {
        Some((canal, destination)) => format!(
            "Un code à {LONGUEUR_CODE_VERIFICATION} chiffres est parti par {} au {destination}. Il marche {minutes} minutes.",
            match canal {
                CanalCode::Sms => "SMS",
                CanalCode::Email => "e-mail",
            }
        )
        .replace("par e-mail au", "par e-mail à"),
        None => format!(
            "Si ce compte a un téléphone ou un e-mail vérifié, un code à {LONGUEUR_CODE_VERIFICATION} chiffres vient d'y partir. Il marche {minutes} minutes."
        ),
    }
}

/// D84 : la demande d'un compte. Le compte n'existera qu'avec le bon code.
pub async fn demander_compte(
    pool: &PgPool,
    reseau: Option<&Reseau>,
    d: &DemandeInscription,
) -> Result<CodeEmis, Erreur> {
    let compte = NouveauCompte::verifier(&d.nom, &d.prenom, &d.identifiant)?;
    let canal = canal_de(&compte.identifiant)?;
    verifier_mot_de_passe(&d.mot_de_passe)?;
    compter_la_demande(pool, "creation", compte.identifiant.as_str(), reseau).await?;
    // Argon2 est lent exprès : hors de la transaction.
    let mot_de_passe_hash = securite::hacher(&d.mot_de_passe)?;
    let code = code_verification()?;
    let code_hash = securite::hacher(&code)?;
    let destination = compte.identifiant.as_str().to_owned();
    let donnees = serde_json::json!({
        "nom": compte.nom.as_str(),
        "prenom": compte.prenom.as_str(),
        "identifiant": destination,
        "mot_de_passe_hash": mot_de_passe_hash,
    });
    rejouer!(async {
        let mut tx = pool.begin().await?;
        limiter(&mut tx, &destination).await?;
        identifiant_libre(&mut tx, &destination).await?;
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO code_verification (id, but, canal, destination, code_hash, donnees, expire_le)
             VALUES ($1, 'creation', $2, $3, $4, $5, now() + $6::bigint * interval '1 second')",
            id,
            canal.as_str(),
            destination,
            code_hash,
            donnees,
            DUREE_CODE_VERIFICATION.whole_seconds()
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(CodeEmis {
            demande: DemandeCodeId(id),
            canal,
            destination: destination.clone(),
            code: code.clone(),
        })
    })
    .await
}

/// Un code de vérification lu et verrouillé.
struct CodeLu {
    utilisateur_id: Option<Uuid>,
    destination: String,
    canal: String,
    donnees: Option<serde_json::Value>,
}

/// Vérifie le code d'une demande : un essai faux est compté (et gardé) avant le refus.
async fn verifier_code(
    pool: &PgPool,
    demande: DemandeCodeId,
    but: &str,
    code: &str,
) -> Result<(sqlx::Transaction<'static, sqlx::Postgres>, CodeLu), Erreur> {
    let mut tx = pool.begin().await?;
    let Some(r) = sqlx::query!(
        "SELECT utilisateur_id, destination, canal, donnees, code_hash, essais,
                utilise_le IS NOT NULL AS \"utilise!\", expire_le < now() AS \"expire!\"
           FROM code_verification
          WHERE id = $1 AND but = $2 AND deleted_at IS NULL
            FOR UPDATE",
        demande.0,
        but
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Err(Erreur::Introuvable { entite: "demande" });
    };
    if r.utilise || r.expire {
        return Err(Erreur::metier(
            "CODE_EXPIRE",
            "Ce code n'est plus valable : en demander un nouveau.",
        ));
    }
    if r.essais >= ESSAIS_PERMIS {
        return Err(Erreur::metier(
            "TROP_D_ESSAIS",
            "Trop d'essais avec ce code : en demander un nouveau.",
        ));
    }
    let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if !securite::verifier(&r.code_hash, &code) {
        sqlx::query!(
            "UPDATE code_verification SET essais = essais + 1 WHERE id = $1",
            demande.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Err(Erreur::metier("CODE_INCORRECT", "Code incorrect."));
    }
    sqlx::query!(
        "UPDATE code_verification SET utilise_le = now() WHERE id = $1",
        demande.0
    )
    .execute(&mut *tx)
    .await?;
    Ok((
        tx,
        CodeLu {
            utilisateur_id: r.utilisateur_id,
            destination: r.destination,
            canal: r.canal,
            donnees: r.donnees,
        },
    ))
}

/// D84 : le bon code crée le compte, son contact vérifié.
pub async fn confirmer_compte(
    pool: &PgPool,
    demande: DemandeCodeId,
    code: &str,
) -> Result<UtilisateurId, Erreur> {
    rejouer!(async {
        let (mut tx, lu) = verifier_code(pool, demande, "creation", code).await?;
        let d = lu.donnees.unwrap_or_default();
        let texte = |cle: &str| {
            d.get(cle)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned()
        };
        identifiant_libre(&mut tx, &lu.destination).await?;
        let id = Uuid::now_v7();
        let sms = lu.canal == CanalCode::Sms.as_str();
        sqlx::query!(
            "INSERT INTO utilisateur (id, nom, prenom, identifiant, telephone, telephone_verifie,
                                      email, email_verifie, mot_de_passe_hash, modifie_par)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $1)",
            id,
            texte("nom"),
            texte("prenom"),
            lu.destination,
            sms.then_some(lu.destination.as_str()),
            sms,
            (!sms).then_some(lu.destination.as_str()),
            !sms,
            texte("mot_de_passe_hash")
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(UtilisateurId(id))
    })
    .await
}

/// Mot de passe oublié : un code vers un contact **vérifié** (le premier, ou celui choisi).
/// Un identifiant inconnu, ou sans contact vérifié, ne rend rien, sans erreur : la réponse ne
/// dit pas si le compte existe.
pub async fn demander_code_mot_de_passe(
    pool: &PgPool,
    reseau: Option<&Reseau>,
    identifiant: &str,
    canal: Option<CanalCode>,
) -> Result<Option<CodeEmis>, Erreur> {
    let Ok(identifiant) = Identifiant::nouveau(identifiant) else {
        return Ok(None);
    };
    compter_la_demande(pool, "mot_de_passe", identifiant.as_str(), reseau).await?;
    let code = code_verification()?;
    let code_hash = securite::hacher(&code)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let Some(u) = sqlx::query!(
            "SELECT id, telephone, telephone_verifie, email, email_verifie FROM utilisateur
              WHERE identifiant = $1 AND actif AND deleted_at IS NULL",
            identifiant.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?
        else {
            return Ok(None);
        };
        let sms = u.telephone.filter(|_| u.telephone_verifie);
        let email = u.email.filter(|_| u.email_verifie);
        let choix = match canal {
            Some(CanalCode::Sms) => sms.map(|t| (CanalCode::Sms, t)),
            Some(CanalCode::Email) => email.map(|e| (CanalCode::Email, e)),
            None => sms
                .map(|t| (CanalCode::Sms, t))
                .or(email.map(|e| (CanalCode::Email, e))),
        };
        let Some((canal, destination)) = choix else {
            return Ok(None);
        };
        // Ce contact a déjà reçu ses codes par un autre compte : rien ne part, et rien ne le dit.
        match limiter(&mut tx, &destination).await {
            Err(e) if e.code() == "TROP_DE_CODES" => return Ok(None),
            autre => autre?,
        }
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO code_verification (id, but, utilisateur_id, canal, destination, code_hash, expire_le)
             VALUES ($1, 'mot_de_passe', $2, $3, $4, $5, now() + $6::bigint * interval '1 second')",
            id,
            u.id,
            canal.as_str(),
            destination,
            code_hash,
            DUREE_CODE_VERIFICATION.whole_seconds()
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(CodeEmis {
            demande: DemandeCodeId(id),
            canal,
            destination,
            code: code.clone(),
        }))
    })
    .await
}

/// Le bon code permet de choisir un nouveau mot de passe ; il ne resert pas.
pub async fn changer_mot_de_passe_par_code(
    pool: &PgPool,
    demande: DemandeCodeId,
    code: &str,
    nouveau: &str,
) -> Result<(), Erreur> {
    verifier_mot_de_passe(nouveau)?;
    let empreinte = securite::hacher(nouveau)?;
    rejouer!(async {
        let (mut tx, lu) = verifier_code(pool, demande, "mot_de_passe", code).await?;
        let id = lu
            .utilisateur_id
            .ok_or(Erreur::Introuvable { entite: "compte" })?;
        // T19 : la copie de l'école porte encore ce code ; il ne resservira pas.
        perimer_le_code(&mut tx, id).await?;
        sqlx::query!(
            "UPDATE utilisateur SET mot_de_passe_hash = $2, code_activation_hash = NULL,
                    modifie_par = $1, appareil_id = NULL
              WHERE id = $1",
            id,
            empreinte
        )
        .execute(&mut *tx)
        .await?;
        // **[AMÉLIORATION]** Un mot de passe changé ferme les sessions ouvertes partout.
        super::session::fermer_toutes(&mut tx, id).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Connexion à un portail (parent, élève, ou personnel à distance). L'accès aux données
/// vient ensuite des rattachements et des affectations (P2).
pub async fn se_connecter_portail(
    pool: &PgPool,
    identifiant: &str,
    mot_de_passe: &str,
) -> Result<UtilisateurId, Erreur> {
    let ligne = match Identifiant::nouveau(identifiant) {
        Err(_) => None,
        Ok(i) => sqlx::query!(
            "SELECT id, actif, mot_de_passe_hash FROM utilisateur
              WHERE identifiant = $1 AND deleted_at IS NULL",
            i.as_str()
        )
        .fetch_optional(pool)
        .await?
        .map(|r| (r.id, r.actif, r.mot_de_passe_hash)),
    };
    let (id, etat) = match ligne {
        None => {
            securite::verifier_factice(mot_de_passe);
            (None, EtatDuCompte::default())
        }
        Some((id, actif, empreinte)) => {
            let correct = match &empreinte {
                Some(e) => securite::verifier(e, mot_de_passe),
                None => {
                    securite::verifier_factice(mot_de_passe);
                    false
                }
            };
            (
                Some(id),
                EtatDuCompte {
                    existe: true,
                    actif,
                    mot_de_passe_defini: empreinte.is_some(),
                    mot_de_passe_correct: correct,
                    a_un_acces: true,
                },
            )
        }
    };
    match (verifier_connexion(etat), id) {
        (Ok(()), Some(id)) => Ok(UtilisateurId(id)),
        (Err(refus), _) => Err(Erreur::metier(refus.code(), refus.message())),
        (Ok(()), None) => unreachable!("un compte accepté existe"),
    }
}

/// D84 : un compte créé en secours par une école s'active au cloud, avec le code remis en
/// main propre.
pub async fn activer_compte_portail(
    pool: &PgPool,
    identifiant: &str,
    code: &str,
    mot_de_passe: &str,
) -> Result<UtilisateurId, Erreur> {
    verifier_mot_de_passe(mot_de_passe)?;
    let empreinte = securite::hacher(mot_de_passe)?;
    let aucun = || {
        Erreur::metier(
            "AUCUN_COMPTE_A_ACTIVER",
            "Aucun compte à activer avec cet identifiant.",
        )
    };
    let identifiant = Identifiant::nouveau(identifiant).map_err(|_| aucun())?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let ligne = sqlx::query!(
            "SELECT id, code_activation_hash FROM utilisateur
              WHERE identifiant = $1 AND deleted_at IS NULL FOR UPDATE",
            identifiant.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(r) = ligne else {
            return Err(aucun());
        };
        let Some(code_hash) = r.code_activation_hash else {
            return Err(aucun());
        };
        if !securite::verifier(&code_hash, &normaliser_code_activation(code)) {
            return Err(Erreur::metier(
                "CODE_ACTIVATION_INCORRECT",
                "Code d'activation incorrect.",
            ));
        }
        // T19 : la copie de l'école porte encore ce code ; il ne resservira pas.
        perimer_le_code(&mut tx, r.id).await?;
        sqlx::query!(
            "UPDATE utilisateur SET mot_de_passe_hash = $2, code_activation_hash = NULL,
                    modifie_par = $1, appareil_id = NULL
              WHERE id = $1",
            r.id,
            empreinte
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(UtilisateurId(r.id))
    })
    .await
}

// --- Au cloud, ce que l'école sait d'un compte (T19 de la référence ; B52, D-113) ---------------

/// Le code d'activation que porte le compte ne vaut plus : il a servi, ou un autre le remplace.
/// La copie de l'école, elle, le porte encore.
pub async fn perimer_le_code(cx: &mut PgConnection, compte: Uuid) -> Result<(), Erreur> {
    sqlx::query!(
        "INSERT INTO code_activation_perime (id, utilisateur_id, empreinte)
         SELECT $2, id, code_activation_hash FROM utilisateur
          WHERE id = $1 AND code_activation_hash IS NOT NULL
         ON CONFLICT (utilisateur_id, empreinte) WHERE deleted_at IS NULL DO NOTHING",
        compte,
        Uuid::now_v7()
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Ce code a-t-il déjà servi, ou été remplacé ?
pub async fn code_perime(
    cx: &mut PgConnection,
    compte: Uuid,
    empreinte: &str,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM code_activation_perime
                           WHERE utilisateur_id = $1 AND empreinte = $2
                             AND deleted_at IS NULL) AS "perime!""#,
        compte,
        empreinte
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// L'école vient de remettre un nouveau code : les téléphones restés connectés se ferment.
pub async fn fermer_les_sessions(cx: &mut PgConnection, compte: Uuid) -> Result<(), Erreur> {
    super::session::fermer_toutes(cx, compte).await?;
    Ok(())
}

/// Le code qu'une personne présente à l'école pour qu'on y rattache son compte.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CodeLiaison {
    /// À montrer en QR code : signé, vérifiable par l'école sans Internet.
    pub qr: String,
    /// À dicter ou recopier (« K7Q2-M9XD ») : vérifié par le cloud à la synchronisation.
    pub court: String,
    pub expire_le: OffsetDateTime,
    /// « Valable jusqu'au jeudi 07/01/2027. Un nouveau code remplace celui-ci. »
    pub phrase: String,
}

/// La graine de signature de la plateforme ; créée au premier besoin, avec sa clé publique
/// (référentiel national, qui descend vers les écoles).
pub(crate) async fn graine_de_la_plateforme(cx: &mut PgConnection) -> Result<String, Erreur> {
    if let Some(g) = sqlx::query_scalar!("SELECT graine FROM cle_privee_plateforme")
        .fetch_optional(&mut *cx)
        .await?
    {
        return Ok(g);
    }
    let (graine, publique) = securite::nouvelle_cle()?;
    let posee = sqlx::query_scalar!(
        "INSERT INTO cle_privee_plateforme (id, graine, cle_publique) VALUES ($1, $2, $3)
         ON CONFLICT (unique_ligne) DO NOTHING RETURNING cle_publique",
        Uuid::now_v7(),
        graine,
        publique
    )
    .fetch_optional(&mut *cx)
    .await?;
    if let Some(publique) = posee {
        sqlx::query!(
            "INSERT INTO cle_plateforme (id, cle_publique) VALUES ($1, $2)",
            Uuid::now_v7(),
            publique
        )
        .execute(&mut *cx)
        .await?;
    }
    Ok(
        sqlx::query_scalar!("SELECT graine FROM cle_privee_plateforme")
            .fetch_one(&mut *cx)
            .await?,
    )
}

/// D84 : un code de liaison neuf (QR et code court) ; il remplace le précédent.
pub async fn code_de_liaison(
    pool: &PgPool,
    utilisateur: UtilisateurId,
) -> Result<CodeLiaison, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let actif = sqlx::query_scalar!(
            "SELECT actif FROM utilisateur WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
            utilisateur.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        match actif {
            None => return Err(Erreur::Introuvable { entite: "compte" }),
            Some(false) => {
                return Err(Erreur::metier(
                    "COMPTE_DESACTIVE",
                    "Ce compte a été désactivé.",
                ));
            }
            Some(true) => {}
        }
        let graine = graine_de_la_plateforme(&mut tx).await?;
        let expire_le = (OffsetDateTime::now_utc() + DUREE_CODE_LIAISON)
            .replace_nanosecond(0)
            .unwrap_or_else(|_| OffsetDateTime::now_utc() + DUREE_CODE_LIAISON);
        let expire = expire_le.unix_timestamp();
        let signature = securite::signer(&graine, &message_qr(utilisateur.0, expire))?;
        let court = securite::code_au_hasard(ALPHABET_CODE_NEUF, LONGUEUR_CODE_COURT)?;
        sqlx::query!(
            "UPDATE code_liaison SET deleted_at = now()
              WHERE utilisateur_id = $1 AND deleted_at IS NULL",
            utilisateur.0
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "INSERT INTO code_liaison (id, utilisateur_id, empreinte, expire_le, modifie_par)
             VALUES ($1, $2, $3, $4, $2)",
            Uuid::now_v7(),
            utilisateur.0,
            securite::empreinte(&court),
            expire_le
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(CodeLiaison {
            qr: ecrire_qr(utilisateur.0, expire, &signature),
            court: format!("{}-{}", &court[..4], &court[4..]),
            expire_le,
            phrase: format!(
                "Valable jusqu'au {}. Un nouveau code remplace celui-ci.",
                crate::vues::jour(expire_le.date())
            ),
        })
    })
    .await
}
