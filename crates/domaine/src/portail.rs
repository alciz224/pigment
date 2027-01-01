//! Comptes des portails : forme du code de liaison et règles du rattachement (D77, D84 ;
//! D-034 ; SERVICES.md « Sous-étape P1 »). La signature elle-même est dans `coeur::securite`.

use std::net::{IpAddr, Ipv6Addr};

use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use crate::connexion::{ALPHABET_CODE_ACTIVATION, normaliser_code_activation};
use crate::enums::{StatutReponse, TypeDemande};
use crate::scolarite::RefusScolarite;
use crate::texte::cle_de_comparaison;

/// Préfixe et version du QR de liaison.
pub const PREFIXE_QR: &str = "PGL1";
/// Durée d'un code de liaison **[HYPOTHÈSE]**.
pub const DUREE_CODE_LIAISON: Duration = Duration::days(7);
/// Délai laissé à l'école pour se synchroniser après le rattachement : son horloge ne fait
/// pas foi au cloud **[HYPOTHÈSE]**.
pub const TOLERANCE_SYNCHRO: Duration = Duration::days(14);
/// Durée d'un code envoyé par SMS ou e-mail **[HYPOTHÈSE]**.
pub const DUREE_CODE_VERIFICATION: Duration = Duration::minutes(30);
/// Essais permis sur un même code **[HYPOTHÈSE]**.
pub const ESSAIS_PERMIS: i32 = 5;
/// Codes envoyés au plus par heure vers une même destination **[HYPOTHÈSE]**.
pub const CODES_PAR_HEURE: i64 = 5;
/// Longueur du code court de liaison (même alphabet que le code d'activation).
pub const LONGUEUR_CODE_COURT: usize = 8;
/// Longueur d'un code de vérification (chiffres).
pub const LONGUEUR_CODE_VERIFICATION: usize = 6;
/// **[HYPOTHÈSE]** Une session de portail dure 30 jours, comme celle d'un appareil (D-026) :
/// un parent ne se reconnecte pas chaque semaine sur un téléphone partagé de la famille.
pub const DUREE_SESSION_PORTAIL: Duration = Duration::days(30);
/// **[HYPOTHÈSE]** Une session que la personne n'a pas demandé de garder (poste partagé) se ferme
/// après 30 minutes sans rien faire, et au plus tard après 12 heures (D-114, point 3).
pub const DUREE_SESSION_DE_PASSAGE: Duration = Duration::hours(12);
pub const REPOS_SESSION_DE_PASSAGE: Duration = Duration::minutes(30);
/// **[AMÉLIORATION]** 5 mots de passe faux en 15 minutes ferment la porte de cet identifiant
/// jusqu'à la fin de la fenêtre (essai de mots de passe au hasard).
pub const ECHECS_PERMIS: i64 = 5;
pub const FENETRE_ECHECS: Duration = Duration::minutes(15);
/// **[HYPOTHÈSE]** Depuis un même réseau, tous comptes confondus (D-118). Large exprès : chez un
/// opérateur mobile, des milliers de familles sortent par la même adresse.
pub const CODES_PAR_HEURE_RESEAU: i64 = 60;
pub const ECHECS_PERMIS_RESEAU: i64 = 100;

/// D'où vient une demande sans session : une adresse Internet. En IPv6, un abonné en a des
/// milliards, toutes avec les mêmes 64 premiers bits : elles comptent pour une.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reseau(String);

impl Reseau {
    pub fn de(adresse: IpAddr) -> Reseau {
        Reseau(match adresse.to_canonical() {
            IpAddr::V4(a) => a.to_string(),
            IpAddr::V6(a) => {
                let [b0, b1, b2, b3, ..] = a.segments();
                format!("{}/64", Ipv6Addr::new(b0, b1, b2, b3, 0, 0, 0, 0))
            }
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn refus(code: &'static str, message: &str) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.to_owned(),
        saisie: true,
    }
}

fn invalide() -> RefusScolarite {
    refus(
        "CODE_LIAISON_INVALIDE",
        "Ce code de liaison n'est pas reconnu. Demander à la personne d'afficher à nouveau son code dans son compte.",
    )
}

/// Ce qui est signé dans un QR : le compte et la fin de validité (secondes Unix).
pub fn message_qr(utilisateur: Uuid, expire: i64) -> String {
    format!("{PREFIXE_QR}.{}.{expire}", utilisateur.simple())
}

/// Le QR complet, signature (64 octets) comprise.
pub fn ecrire_qr(utilisateur: Uuid, expire: i64, signature: &[u8]) -> String {
    let mut s = message_qr(utilisateur, expire);
    s.push('.');
    for o in signature {
        s.push_str(&format!("{o:02x}"));
    }
    s
}

/// Un QR lu, pas encore vérifié.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrLu {
    pub utilisateur: Uuid,
    pub expire: i64,
    /// Le texte signé.
    pub message: String,
    pub signature: Vec<u8>,
}

impl QrLu {
    pub fn expire_le(&self) -> Option<OffsetDateTime> {
        OffsetDateTime::from_unix_timestamp(self.expire).ok()
    }
}

/// Vrai si le texte a la forme d'un QR (sinon : un code court).
pub fn est_qr(texte: &str) -> bool {
    texte.trim().starts_with(&format!("{PREFIXE_QR}."))
}

/// Lit un QR ; refuse ce qui n'en a pas la forme.
pub fn lire_qr(texte: &str) -> Result<QrLu, RefusScolarite> {
    let parties: Vec<&str> = texte.trim().split('.').collect();
    let [prefixe, compte, expire, signature] = parties[..] else {
        return Err(invalide());
    };
    if prefixe != PREFIXE_QR
        || compte.len() != 32
        || signature.len() != 128
        || !texte.trim().is_ascii()
    {
        return Err(invalide());
    }
    let utilisateur = Uuid::try_parse(compte).map_err(|_| invalide())?;
    let expire: i64 = expire.parse().map_err(|_| invalide())?;
    let signature = (0..64)
        .map(|i| u8::from_str_radix(&signature[2 * i..2 * i + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| invalide())?;
    let qr = QrLu {
        utilisateur,
        expire,
        message: message_qr(utilisateur, expire),
        signature,
    };
    // Une seule écriture possible d'un même QR (pas de majuscules, pas de zéros en tête).
    if qr.message != texte.trim()[..qr.message.len().min(texte.trim().len())] {
        return Err(invalide());
    }
    Ok(qr)
}

/// Le code court saisi, ramené à sa forme (espaces et tirets retirés, majuscules).
pub fn lire_code_court(texte: &str) -> Result<String, RefusScolarite> {
    let code: String = normaliser_code_activation(texte)
        .chars()
        .filter(|c| *c != '-')
        .collect();
    if code.len() == LONGUEUR_CODE_COURT
        && code.bytes().all(|o| ALPHABET_CODE_ACTIVATION.contains(&o))
    {
        Ok(code)
    } else {
        Err(invalide())
    }
}

// --- Comptes ouverts par l'école (D84 ; B52, D-113) --------------------------------------------

/// Ce qui se dicte au téléphone : sans accents, en minuscules, lettres et chiffres seulement.
fn simplifier(texte: &str) -> String {
    cle_de_comparaison(texte)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Les mots que toutes les écoles ont dans leur nom.
const MOTS_COMMUNS: [&str; 16] = [
    "groupe",
    "scolaire",
    "gs",
    "complexe",
    "cs",
    "ecole",
    "college",
    "lycee",
    "institut",
    "institution",
    "etablissement",
    "prive",
    "privee",
    "primaire",
    "les",
    "la",
];

/// Ce qui passe devant l'identifiant d'un compte ouvert par l'école : son code officiel, sinon
/// le mot qui la distingue et quatre chiffres à elle. Deux écoles hors ligne qui ouvrent chacune
/// un compte ne le sauraient qu'à la synchronisation : le cloud refuserait le second, et la
/// famille aurait déjà son papier en main.
pub fn prefixe_de_secours(code_officiel: Option<&str>, nom: &str, ecole: Uuid) -> String {
    let code = simplifier(code_officiel.unwrap_or(""));
    if !code.is_empty() {
        return code;
    }
    let mots: Vec<String> = nom
        .split(|c: char| !c.is_alphanumeric())
        .map(simplifier)
        .filter(|m| m.len() > 1)
        .collect();
    let mot = mots
        .iter()
        .find(|m| !MOTS_COMMUNS.contains(&m.as_str()))
        .or(mots.first())
        .map_or("ecole", String::as_str);
    let court: String = mot.chars().take(8).collect();
    format!("{court}{:04}", ecole.as_u128() % 10_000)
}

/// L'identifiant d'un compte ouvert par l'école : « gskipe-622000211 » pour un parent (son
/// téléphone), « gskipe-2026-0042 » pour un élève (son matricule). Il est recopié à la main et
/// tapé sur un téléphone : ni accent, ni majuscule, ni espace.
pub fn identifiant_de_secours(prefixe: &str, suffixe: &str) -> String {
    std::iter::once(prefixe.to_owned())
        .chain(
            suffixe
                .split(|c: char| !c.is_alphanumeric())
                .map(simplifier)
                .filter(|m| !m.is_empty()),
        )
        .collect::<Vec<_>>()
        .join("-")
}

/// Ce que l'école sait du compte d'une famille, pour décider d'y remettre un code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompteDeFamille {
    pub actif: bool,
    /// Un téléphone ou une adresse vérifiés : la personne a créé ce compte elle-même.
    pub verifie: bool,
    /// Il ouvre aussi l'application de l'école : son code se remet dans « Personnel ».
    pub personnel: bool,
    /// Cette école l'a ouvert (D84).
    pub ouvert_ici: bool,
}

/// L'école remet-elle un nouveau code d'activation ? Seulement pour un compte qu'elle a ouvert
/// et que personne d'autre ne peut récupérer. Sinon une école prendrait la main sur un compte
/// qui ouvre aussi les bulletins d'une autre, et un secrétariat sur celui de sa direction.
pub fn peut_remettre_un_code(c: CompteDeFamille) -> Result<(), RefusScolarite> {
    let non = |code, message: &str| {
        Err(RefusScolarite {
            code,
            message: message.to_owned(),
            saisie: false,
        })
    };
    if !c.actif {
        return non(
            "COMPTE_DESACTIVE",
            "Ce compte a été fermé par la plateforme.",
        );
    }
    if c.verifie {
        return non(
            "COMPTE_VERIFIE",
            "La personne a créé ce compte elle-même : avec « Mot de passe oublié », elle choisit un nouveau mot de passe sur le portail.",
        );
    }
    if c.personnel {
        return non(
            "COMPTE_DU_PERSONNEL",
            "Cette personne travaille à l'école : son code se remet dans « Personnel ».",
        );
    }
    if !c.ouvert_ici {
        return non(
            "COMPTE_OUVERT_AILLEURS",
            "Une autre école a ouvert ce compte : elle seule y remet un code. Sinon, le détacher et en ouvrir un nouveau.",
        );
    }
    Ok(())
}

/// Un code encore valable à `maintenant`, avec une tolérance (au cloud : le délai de
/// synchronisation ; à l'école : aucune).
pub fn encore_valable(
    expire_le: OffsetDateTime,
    maintenant: OffsetDateTime,
    tolerance: Duration,
) -> bool {
    maintenant <= expire_le + tolerance
}

/// À l'école : l'identité a été vue en personne (D84), le code n'est pas périmé.
pub fn verifier_rattachement(
    identite_verifiee: bool,
    expire_le: Option<OffsetDateTime>,
    maintenant: OffsetDateTime,
) -> Result<(), RefusScolarite> {
    if !identite_verifiee {
        return Err(RefusScolarite {
            code: "IDENTITE_A_VERIFIER",
            message: "Vérifier l'identité de la personne (pièce d'identité, présence du tuteur) avant de rattacher son compte."
                .to_owned(),
            saisie: false,
        });
    }
    if let Some(e) = expire_le
        && !encore_valable(e, maintenant, Duration::ZERO)
    {
        return Err(refus(
            "CODE_LIAISON_EXPIRE",
            "Ce code de liaison a expiré. La personne en affiche un nouveau dans son compte.",
        ));
    }
    Ok(())
}

// --- P3 : demandes du portail (D78) --------------------------------------------------------------

/// **[HYPOTHÈSE]** Au plus 10 demandes par compte en 24 heures : assez pour une famille,
/// trop peu pour inonder le secrétariat.
pub const DEMANDES_PAR_JOUR: i64 = 10;
pub const LONGUEUR_DEMANDE: usize = 2000;

/// Ce que le parent voit de sa demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatDemande {
    Envoyee,
    PriseEnCharge,
    Acceptee,
    Refusee,
    Retiree,
}

/// La réponse définitive l'emporte sur un retrait arrivé en même temps (l'école a traité
/// hors ligne pendant que le parent retirait) ; sinon le retrait, puis la prise en charge.
pub fn etat_demande(reponse: Option<StatutReponse>, retiree: bool) -> EtatDemande {
    match (reponse, retiree) {
        (Some(StatutReponse::Acceptee), _) => EtatDemande::Acceptee,
        (Some(StatutReponse::Refusee), _) => EtatDemande::Refusee,
        (_, true) => EtatDemande::Retiree,
        (Some(StatutReponse::PriseEnCharge), false) => EtatDemande::PriseEnCharge,
        (None, false) => EtatDemande::Envoyee,
    }
}

/// Le texte d'une demande : espaces retirés, longueur bornée, requis pour un message.
pub fn verifier_contenu(genre: TypeDemande, contenu: &str) -> Result<String, RefusScolarite> {
    let texte = contenu.trim();
    if texte.chars().count() > LONGUEUR_DEMANDE {
        return Err(RefusScolarite {
            code: "CONTENU_TROP_LONG",
            message: format!("Le texte dépasse {LONGUEUR_DEMANDE} caractères."),
            saisie: true,
        });
    }
    if genre == TypeDemande::Message && texte.is_empty() {
        return Err(RefusScolarite {
            code: "MESSAGE_VIDE",
            message: "Écrire le message à envoyer à l'école.".to_owned(),
            saisie: true,
        });
    }
    // D117 : un recours dit pourquoi la sanction est contestée.
    if genre == TypeDemande::RecoursSanction && texte.is_empty() {
        return Err(RefusScolarite {
            code: "MOTIF_RECOURS_REQUIS",
            message: "Dire pourquoi la sanction est contestée.".to_owned(),
            saisie: true,
        });
    }
    Ok(texte.to_owned())
}

/// **[HYPOTHÈSE]** Une explication dit au moins une raison ou quelques mots : vide, l'école ne
/// pourrait rien décider et la famille attendrait pour rien.
pub fn verifier_explication(motif: Option<&str>, contenu: &str) -> Result<(), RefusScolarite> {
    if motif.is_some_and(|m| !m.trim().is_empty()) || !contenu.trim().is_empty() {
        return Ok(());
    }
    Err(refus(
        "EXPLICATION_VIDE",
        "Choisir une raison, ou écrire quelques mots.",
    ))
}

/// **[AMÉLIORATION]** Une justification envoyée après le délai de l'école est signalée au
/// secrétariat (elle n'est pas refusée : l'école décide, D51).
pub fn hors_delai(absence: Date, envoyee: Date, delai_jours: i16) -> bool {
    (envoyee - absence).whole_days() > i64::from(delai_jours)
}

/// Le parent retire sa demande tant que l'école ne l'a ni acceptée ni refusée.
pub fn verifier_retrait(etat: EtatDemande) -> Result<(), RefusScolarite> {
    match etat {
        EtatDemande::Envoyee | EtatDemande::PriseEnCharge => Ok(()),
        EtatDemande::Retiree => Err(refus("DEMANDE_RETIREE", "Cette demande est déjà retirée.")),
        EtatDemande::Acceptee | EtatDemande::Refusee => Err(refus(
            "DEMANDE_DEJA_TRAITEE",
            "L'école a déjà répondu à cette demande : elle ne se retire plus.",
        )),
    }
}

/// Ce que l'école décide. `appliquer` (**[AMÉLIORATION]**) fait le changement dans la même
/// action, avec les permissions de qui traite : justifier l'absence, changer le téléphone.
pub fn verifier_decision(
    genre: TypeDemande,
    etat: EtatDemande,
    accepter: bool,
    reponse: Option<&str>,
    appliquer: bool,
) -> Result<(), RefusScolarite> {
    match etat {
        EtatDemande::Retiree => {
            return Err(refus(
                "DEMANDE_RETIREE",
                "Le parent a retiré cette demande : il n'y a plus rien à traiter.",
            ));
        }
        EtatDemande::Acceptee | EtatDemande::Refusee => {
            return Err(refus(
                "DEMANDE_DEJA_TRAITEE",
                "Cette demande a déjà été acceptée ou refusée : sa réponse ne change plus.",
            ));
        }
        EtatDemande::Envoyee | EtatDemande::PriseEnCharge => {}
    }
    if !accepter && reponse.is_none_or(|r| r.trim().is_empty()) {
        return Err(RefusScolarite {
            code: "REPONSE_REQUISE",
            message: "Dire au parent pourquoi la demande est refusée.".to_owned(),
            saisie: true,
        });
    }
    if appliquer
        && (!accepter
            || !matches!(
                genre,
                TypeDemande::JustificationAbsence
                    | TypeDemande::ModificationContact
                    | TypeDemande::RecoursSanction
            ))
    {
        return Err(refus(
            "APPLICATION_IMPOSSIBLE",
            "Seuls une justification, un changement de téléphone ou un recours accepté s'appliquent.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn compte() -> Uuid {
        Uuid::parse_str("0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b").expect("uuid")
    }

    #[test]
    fn un_reseau_est_une_adresse_ou_les_64_premiers_bits() {
        let r = |a: &str| Reseau::de(a.parse().expect("adresse")).0;
        assert_eq!(r("41.77.1.1"), "41.77.1.1");
        assert_eq!(r("::ffff:41.77.1.1"), "41.77.1.1", "IPv4 écrite en IPv6");
        assert_eq!(r("2c0f:f248:1:2::1"), "2c0f:f248:1:2::/64");
        assert_eq!(r("2c0f:f248:1:2:ffff::9"), r("2c0f:f248:1:2::1"));
        assert_ne!(r("2c0f:f248:1:3::1"), r("2c0f:f248:1:2::1"));
    }

    #[test]
    fn un_qr_se_relit_tel_qu_il_a_ete_ecrit() {
        let sig: Vec<u8> = (0..64).collect();
        let qr = ecrire_qr(compte(), 1_800_000_000, &sig);
        assert!(est_qr(&qr));
        let lu = lire_qr(&qr).expect("lisible");
        assert_eq!(lu.utilisateur, compte());
        assert_eq!(lu.expire, 1_800_000_000);
        assert_eq!(lu.signature, sig);
        assert_eq!(lu.message, message_qr(compte(), 1_800_000_000));
        assert_eq!(lire_qr(&format!("  {qr} ")).expect("espaces"), lu);
    }

    #[test]
    fn un_qr_mal_forme_est_refuse() {
        let sig: Vec<u8> = (0..64).collect();
        let qr = ecrire_qr(compte(), 1_800_000_000, &sig);
        for faux in [
            "PGL1.abc",
            &qr.replacen("PGL1", "PGL2", 1),
            &qr[..qr.len() - 2],
            &qr.replacen(".1800000000.", ".18000x0000.", 1),
            &qr.replacen(".1800000000.", ".01800000000.", 1),
            &qr.to_uppercase(),
            &qr.replacen("a", "é", 1),
        ] {
            assert_eq!(
                lire_qr(faux).expect_err(faux).code,
                "CODE_LIAISON_INVALIDE",
                "{faux}"
            );
        }
    }

    #[test]
    fn le_code_court_se_saisit_librement() {
        assert_eq!(lire_code_court("k7q2-m9xd").expect("code"), "K7Q2M9XD");
        assert_eq!(lire_code_court(" K7Q2 M9XD ").expect("code"), "K7Q2M9XD");
        assert!(lire_code_court("K7Q2M9X").is_err());
        assert!(lire_code_court("K7Q2M9X!").is_err());
        assert!(!est_qr("K7Q2M9XD"));
    }

    #[test]
    fn l_identifiant_d_un_compte_ouvert_par_l_ecole() {
        let ecole = Uuid::from_u128(7_004_821);
        assert_eq!(
            prefixe_de_secours(Some(" GS-Kipé "), "Peu importe", ecole),
            "gskipe"
        );
        // Sans code officiel : le mot qui distingue l'école, et quatre chiffres à elle.
        assert_eq!(
            prefixe_de_secours(None, "Groupe scolaire Kaloum", ecole),
            "kaloum4821"
        );
        assert_eq!(
            prefixe_de_secours(Some("  "), "École privée N'Diaye", ecole),
            "diaye4821"
        );
        assert_eq!(prefixe_de_secours(None, "Lycée", ecole), "lycee4821");
        assert_eq!(prefixe_de_secours(None, "—", ecole), "ecole4821");
        assert_ne!(
            prefixe_de_secours(None, "Groupe scolaire Kaloum", ecole),
            prefixe_de_secours(None, "Groupe scolaire Kaloum", Uuid::from_u128(7_004_822))
        );
        assert_eq!(
            identifiant_de_secours("gskipe", "622000211"),
            "gskipe-622000211"
        );
        assert_eq!(
            identifiant_de_secours("gskipe", "2026 / 0042"),
            "gskipe-2026-0042"
        );
        assert_eq!(
            identifiant_de_secours("gskipe", "Aïssatou  Diallo"),
            "gskipe-aissatou-diallo"
        );
        assert_eq!(identifiant_de_secours("gskipe", " - "), "gskipe");
    }

    #[test]
    fn a_qui_l_ecole_remet_un_nouveau_code() {
        let ouvert = CompteDeFamille {
            actif: true,
            verifie: false,
            personnel: false,
            ouvert_ici: true,
        };
        assert!(peut_remettre_un_code(ouvert).is_ok());
        for (c, code) in [
            (
                CompteDeFamille {
                    actif: false,
                    ..ouvert
                },
                "COMPTE_DESACTIVE",
            ),
            (
                CompteDeFamille {
                    verifie: true,
                    ..ouvert
                },
                "COMPTE_VERIFIE",
            ),
            (
                CompteDeFamille {
                    personnel: true,
                    ..ouvert
                },
                "COMPTE_DU_PERSONNEL",
            ),
            (
                CompteDeFamille {
                    ouvert_ici: false,
                    ..ouvert
                },
                "COMPTE_OUVERT_AILLEURS",
            ),
        ] {
            let r = peut_remettre_un_code(c).expect_err(code);
            assert_eq!(r.code, code);
            assert!(!r.saisie);
        }
    }

    #[test]
    fn rattachement_identite_et_expiration() {
        let maintenant = datetime!(2026-12-21 10:00 UTC);
        assert_eq!(
            verifier_rattachement(false, None, maintenant)
                .expect_err("identité")
                .code,
            "IDENTITE_A_VERIFIER"
        );
        assert!(verifier_rattachement(true, Some(maintenant), maintenant).is_ok());
        assert_eq!(
            verifier_rattachement(true, Some(maintenant - Duration::seconds(1)), maintenant)
                .expect_err("expiré")
                .code,
            "CODE_LIAISON_EXPIRE"
        );
        // Au cloud, la tolérance couvre une école restée hors ligne.
        assert!(encore_valable(
            maintenant - Duration::days(13),
            maintenant,
            TOLERANCE_SYNCHRO
        ));
        assert!(!encore_valable(
            maintenant - Duration::days(15),
            maintenant,
            TOLERANCE_SYNCHRO
        ));
    }

    #[test]
    fn demandes_du_portail() {
        use crate::enums::{StatutReponse as R, TypeDemande as T};
        assert_eq!(etat_demande(None, false), EtatDemande::Envoyee);
        assert_eq!(
            etat_demande(Some(R::PriseEnCharge), false),
            EtatDemande::PriseEnCharge
        );
        assert_eq!(
            etat_demande(Some(R::PriseEnCharge), true),
            EtatDemande::Retiree
        );
        assert_eq!(etat_demande(Some(R::Acceptee), true), EtatDemande::Acceptee);
        assert_eq!(etat_demande(Some(R::Refusee), false), EtatDemande::Refusee);

        assert_eq!(
            verifier_contenu(T::Message, "  Bonjour  ").expect("texte"),
            "Bonjour"
        );
        assert_eq!(
            verifier_contenu(T::Message, "  ").expect_err("refus").code,
            "MESSAGE_VIDE"
        );
        assert_eq!(
            verifier_contenu(T::JustificationAbsence, "").expect("vide permis"),
            ""
        );
        let long = "é".repeat(LONGUEUR_DEMANDE + 1);
        assert_eq!(
            verifier_contenu(T::Message, &long).expect_err("refus").code,
            "CONTENU_TROP_LONG"
        );
        verifier_contenu(T::Message, &"é".repeat(LONGUEUR_DEMANDE)).expect("à la limite");

        let lundi = time::macros::date!(2026 - 11 - 02);
        assert!(!hors_delai(lundi, time::macros::date!(2026 - 11 - 05), 3));
        assert!(hors_delai(lundi, time::macros::date!(2026 - 11 - 06), 3));

        assert!(verifier_retrait(EtatDemande::PriseEnCharge).is_ok());
        assert_eq!(
            verifier_retrait(EtatDemande::Acceptee)
                .expect_err("refus")
                .code,
            "DEMANDE_DEJA_TRAITEE"
        );
        assert_eq!(
            verifier_retrait(EtatDemande::Retiree)
                .expect_err("refus")
                .code,
            "DEMANDE_RETIREE"
        );

        let e = EtatDemande::Envoyee;
        assert!(verifier_decision(T::Message, e, true, None, false).is_ok());
        assert_eq!(
            verifier_decision(T::Message, e, false, Some(" "), false)
                .expect_err("refus")
                .code,
            "REPONSE_REQUISE"
        );
        assert!(verifier_decision(T::Message, e, false, Some("Non"), false).is_ok());
        assert_eq!(
            verifier_decision(T::Message, e, true, None, true)
                .expect_err("refus")
                .code,
            "APPLICATION_IMPOSSIBLE"
        );
        assert_eq!(
            verifier_decision(T::JustificationAbsence, e, false, Some("Non"), true)
                .expect_err("refus")
                .code,
            "APPLICATION_IMPOSSIBLE"
        );
        assert!(verifier_decision(T::ModificationContact, e, true, None, true).is_ok());
        assert_eq!(
            verifier_decision(T::Message, EtatDemande::Retiree, true, None, false)
                .expect_err("refus")
                .code,
            "DEMANDE_RETIREE"
        );
        assert_eq!(
            verifier_decision(T::Message, EtatDemande::Refusee, true, None, false)
                .expect_err("refus")
                .code,
            "DEMANDE_DEJA_TRAITEE"
        );
    }
}
