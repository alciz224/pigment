//! Les messages de l'école (section 17 ; D125 à D132, D168, D170 ; D-038).
//!
//! **Le message vit sur la plateforme** (D132) : il est toujours déposé dans la boîte de
//! réception, qui ne coûte rien. SMS, WhatsApp et e-mail ne font que prévenir ou recopier le
//! texte ; leur échec n'est pas la perte du message.

use std::collections::BTreeMap;

use time::{Duration, OffsetDateTime, Time};

use crate::enums::{Canal, CanalExterne, FormeExterne, ModeCanal, PublicMessage};
use crate::scolarite::RefusScolarite;

/// Longueur maximale d'un texte (message ou modèle).
pub const LONGUEUR_MESSAGE: usize = 2000;

/// Les champs qu'un texte peut demander : `{prenom_eleve}` est remplacé à l'envoi.
pub const CHAMPS_CONNUS: &[&str] = &[
    "prenom_eleve",
    "nom_eleve",
    "classe",
    "ecole",
    "date",
    "heure",
    "montant",
    "numero_recu",
    "periode",
    "moyenne",
    "demi_journee",
    "motif",
    "solde",
    "echeance",
];

/// Les champs qui désignent **un** enfant ou **son** argent : jamais dans un message que
/// plusieurs familles liront (section 17, confidentialité).
pub const CHAMPS_INDIVIDUELS: &[&str] = &[
    "prenom_eleve",
    "nom_eleve",
    "moyenne",
    "montant",
    "numero_recu",
    "demi_journee",
    "motif",
    "solde",
    "echeance",
];

/// Le texte qui part dehors quand on n'envoie que l'avis.
pub const AVIS_PAR_DEFAUT: &str = "Nouveau message de l'école. Consultez votre portail.";

/// D131 : pas d'envoi externe entre 20 h et 7 h. L'heure de Guinée est l'heure UTC, sans
/// heure d'été : les heures se comparent directement.
pub const DEBUT_SILENCE: Time = time::macros::time!(20:00);
pub const FIN_SILENCE: Time = time::macros::time!(07:00);

fn refus(code: &'static str, message: impl Into<String>) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.into(),
        saisie: true,
    }
}

impl PublicMessage {
    /// Plusieurs familles liront le même texte.
    pub fn collectif(self) -> bool {
        matches!(
            self,
            PublicMessage::Classe
                | PublicMessage::Niveau
                | PublicMessage::Cycle
                | PublicMessage::Ecole
        )
    }

    pub fn vers_des_familles(self) -> bool {
        !matches!(self, PublicMessage::Enseignants | PublicMessage::Personnel)
    }

    /// **[AMÉLIORATION]** Les champs qu'un message manuel sait remplir pour ce public :
    /// un champ qu'on ne peut pas remplir est refusé plutôt que laissé en trou.
    pub fn champs_remplissables(self) -> &'static [&'static str] {
        match self {
            PublicMessage::TuteursEleve => {
                &["prenom_eleve", "nom_eleve", "classe", "ecole", "date"]
            }
            PublicMessage::Classe => &["classe", "ecole", "date"],
            _ => &["ecole", "date"],
        }
    }
}

impl Canal {
    /// Un e-mail ou un message du portail sans objet ne se retrouve pas dans une liste.
    pub fn exige_un_objet(self) -> bool {
        matches!(self, Canal::Portail | Canal::Email)
    }
}

/// Les champs qu'un texte demande, dans l'ordre, sans doublon.
pub fn champs(contenu: &str) -> Vec<String> {
    let mut vus: Vec<String> = Vec::new();
    let mut reste = contenu;
    while let Some(debut) = reste.find('{') {
        let apres = &reste[debut + 1..];
        match apres.find('}') {
            Some(fin) => {
                let nom = &apres[..fin];
                if !nom.is_empty()
                    && nom.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                    && !vus.iter().any(|v| v == nom)
                {
                    vus.push(nom.to_owned());
                }
                reste = &apres[fin + 1..];
            }
            None => break,
        }
    }
    vus
}

fn liste(champs: &[String]) -> String {
    champs
        .iter()
        .map(|c| format!("{{{c}}}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn verifier_texte(contenu: &str) -> Result<String, RefusScolarite> {
    let texte = contenu.trim();
    if texte.is_empty() {
        return Err(refus("CONTENU_VIDE", "Écrire le texte du message."));
    }
    if texte.chars().count() > LONGUEUR_MESSAGE {
        return Err(refus(
            "CONTENU_TROP_LONG",
            format!("Le texte dépasse {LONGUEUR_MESSAGE} caractères."),
        ));
    }
    let inconnus: Vec<String> = champs(texte)
        .into_iter()
        .filter(|c| !CHAMPS_CONNUS.contains(&c.as_str()))
        .collect();
    if !inconnus.is_empty() {
        return Err(refus(
            "CHAMP_INCONNU",
            format!(
                "Ces champs ne seraient pas remplacés et partiraient tels quels : {}.",
                liste(&inconnus)
            ),
        ));
    }
    Ok(texte.to_owned())
}

/// Longueur maximale d'un objet : il se lit dans une liste.
pub const LONGUEUR_OBJET: usize = 120;

/// L'objet porte des champs comme le texte : un champ inconnu y resterait affiché tel quel.
fn verifier_objet(objet: Option<&str>) -> Result<Option<String>, RefusScolarite> {
    let Some(objet) = objet.map(str::trim).filter(|o| !o.is_empty()) else {
        return Ok(None);
    };
    if objet.chars().count() > LONGUEUR_OBJET {
        return Err(refus(
            "OBJET_TROP_LONG",
            format!("Le titre dépasse {LONGUEUR_OBJET} caractères."),
        ));
    }
    verifier_texte(objet).map(Some)
}

/// Un modèle : un texte, un objet pour la boîte de réception et l'e-mail, des champs connus.
pub fn verifier_modele(
    canal: Canal,
    objet: Option<&str>,
    contenu: &str,
) -> Result<(Option<String>, String), RefusScolarite> {
    let texte = verifier_texte(contenu)?;
    let objet = verifier_objet(objet)?;
    if canal.exige_un_objet() && objet.is_none() {
        return Err(refus(
            "OBJET_REQUIS",
            "Un message du portail ou un e-mail porte un objet : sans lui, il ne se retrouve pas.",
        ));
    }
    Ok((objet, texte))
}

/// Un message écrit à la main. La règle qui compte le plus : **un message collectif ne
/// contient aucune donnée individuelle** (le message est déjà lu quand on voit l'erreur).
pub fn verifier_message(
    public: PublicMessage,
    objet: Option<&str>,
    contenu: &str,
) -> Result<(Option<String>, String), RefusScolarite> {
    let texte = verifier_texte(contenu)?;
    let objet = verifier_objet(objet)?;
    let demandes = champs(&format!("{} {texte}", objet.as_deref().unwrap_or_default()));
    if public.collectif() || !public.vers_des_familles() {
        let fautifs: Vec<String> = demandes
            .iter()
            .filter(|c| CHAMPS_INDIVIDUELS.contains(&c.as_str()))
            .cloned()
            .collect();
        if !fautifs.is_empty() {
            return Err(refus(
                "MESSAGE_COLLECTIF_INDIVIDUEL",
                format!(
                    "Ce message part à plusieurs personnes et ne peut rien contenir qui concerne un seul élève : {}. Écrire un message par élève, ou retirer ces champs.",
                    liste(&fautifs)
                ),
            ));
        }
    }
    let trous: Vec<String> = demandes
        .into_iter()
        .filter(|c| !public.champs_remplissables().contains(&c.as_str()))
        .collect();
    if !trous.is_empty() {
        return Err(refus(
            "CHAMP_NON_REMPLI",
            format!(
                "Un message écrit à la main ne sait pas remplir {} : écrire la valeur elle-même.",
                liste(&trous)
            ),
        ));
    }
    Ok((objet, texte))
}

/// Remplace les champs ; un champ sans valeur devient vide, et les espaces doublés se
/// referment (« Absence de le 12/11 » se comprend encore ; « {prenom_eleve} » fait croire
/// à une panne).
pub fn remplir(contenu: &str, valeurs: &BTreeMap<&str, String>) -> String {
    let mut sortie = String::with_capacity(contenu.len());
    let mut reste = contenu;
    while let Some(debut) = reste.find('{') {
        sortie.push_str(&reste[..debut]);
        let apres = &reste[debut + 1..];
        match apres.find('}') {
            Some(fin) if CHAMPS_CONNUS.contains(&&apres[..fin]) => {
                if let Some(v) = valeurs.get(&apres[..fin]) {
                    sortie.push_str(v);
                }
                reste = &apres[fin + 1..];
            }
            _ => {
                sortie.push('{');
                reste = apres;
            }
        }
    }
    sortie.push_str(reste);
    let mut propre = String::with_capacity(sortie.len());
    for c in sortie.chars() {
        if c == ' ' && propre.ends_with(' ') {
            continue;
        }
        propre.push(c);
    }
    propre.trim().to_owned()
}

// --- SMS --------------------------------------------------------------------------------------

const GSM7: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";
const GSM7_EXTENSION: &str = "^{}\\[~]|€\u{c}";

/// Le texte s'écrit-il avec l'alphabet des SMS simples (GSM 03.38) ? Sinon un SMS ne porte
/// que 70 caractères.
pub fn tient_en_gsm7(texte: &str) -> bool {
    texte
        .chars()
        .all(|c| GSM7.contains(c) || GSM7_EXTENSION.contains(c))
}

/// Combien de SMS ce texte coûte (160 / 153 caractères en alphabet simple, 70 / 67 sinon).
pub fn nombre_de_sms(texte: &str) -> u32 {
    let (longueur, seul, morceau) = if tient_en_gsm7(texte) {
        let n: usize = texte
            .chars()
            .map(|c| if GSM7_EXTENSION.contains(c) { 2 } else { 1 })
            .sum();
        (n, 160, 153)
    } else {
        (texte.encode_utf16().count(), 70, 67)
    };
    if longueur == 0 {
        0
    } else if longueur <= seul {
        1
    } else {
        u32::try_from(longueur.div_ceil(morceau)).unwrap_or(u32::MAX)
    }
}

/// Le texte sans les accents que l'alphabet des SMS n'a pas (« ê » → « e ») : souvent deux
/// ou trois fois moins de SMS à payer.
pub fn sans_accents(texte: &str) -> String {
    texte
        .chars()
        .map(|c| {
            if GSM7.contains(c) || GSM7_EXTENSION.contains(c) {
                return c.to_string();
            }
            match c {
                'á' | 'â' | 'ã' => "a".into(),
                'ê' | 'ë' => "e".into(),
                'í' | 'î' | 'ï' => "i".into(),
                'ó' | 'ô' | 'õ' => "o".into(),
                'ú' | 'û' => "u".into(),
                'ç' => "c".into(),
                'ÿ' | 'ý' => "y".into(),
                'À' | 'Á' | 'Â' | 'Ã' => "A".into(),
                'È' | 'Ê' | 'Ë' => "E".into(),
                'Î' | 'Ï' | 'Í' => "I".into(),
                'Ô' | 'Ó' => "O".into(),
                'Ù' | 'Û' | 'Ú' => "U".into(),
                'œ' => "oe".into(),
                'Œ' => "OE".into(),
                '’' | '‘' => "'".into(),
                '«' | '»' | '“' | '”' => "\"".into(),
                '–' | '—' => "-".into(),
                '…' => "...".into(),
                // « reçu n° 12 » : ce seul signe doublait le prix de tous les reçus.
                '°' | 'º' => "o".into(),
                '\u{a0}' | '\u{202f}' => " ".into(),
                autre => autre.to_string(),
            }
        })
        .collect()
}

/// Le SMS tel qu'il part : sans les accents que l'alphabet des SMS n'a pas, quand ils coûtent
/// plus cher (« Aïssatou » → « Aissatou »). **[AMÉLIORATION]** Un seul prénom accentué doublait
/// le prix, et la famille ne recevait que l'avis.
pub fn ecrire_le_sms(texte: &str) -> String {
    let simple = sans_accents(texte);
    if nombre_de_sms(&simple) < nombre_de_sms(texte) {
        simple
    } else {
        texte.to_owned()
    }
}

/// `copie` si le texte tient dans un SMS, `avis` sinon (section 17).
pub fn forme_conseillee(contenu: &str) -> FormeExterne {
    if nombre_de_sms(&ecrire_le_sms(contenu)) <= 1 {
        FormeExterne::Copie
    } else {
        FormeExterne::Avis
    }
}

/// Ce qui part réellement dehors : l'avis, ou le texte s'il tient dans un SMS.
pub fn texte_externe(contenu: &str, forme: FormeExterne, canal: CanalExterne) -> String {
    match forme {
        FormeExterne::Avis => AVIS_PAR_DEFAUT.to_owned(),
        FormeExterne::Copie if canal == CanalExterne::Sms => {
            let sms = ecrire_le_sms(contenu);
            if nombre_de_sms(&sms) > 1 {
                AVIS_PAR_DEFAUT.to_owned()
            } else {
                sms
            }
        }
        FormeExterne::Copie => contenu.to_owned(),
    }
}

/// Le texte que l'école a écrit pour ce canal part tel quel (D168) ; sinon, la forme décide.
pub fn texte_du_canal(
    propre: Option<&str>,
    contenu: &str,
    forme: FormeExterne,
    canal: CanalExterne,
) -> String {
    match propre.filter(|p| *p != contenu) {
        Some(p) if canal == CanalExterne::Sms => ecrire_le_sms(p),
        Some(p) => p.to_owned(),
        None => texte_externe(contenu, forme, canal),
    }
}

/// Le nom d'expéditeur proposé pour les SMS d'une école : son nom, réduit à 11 signes.
pub fn expediteur_propose(ecole: &str) -> String {
    let mut nom = String::new();
    for mot in crate::texte::cle_de_comparaison(ecole)
        .replace("groupe scolaire", "gs")
        .replace("complexe scolaire", "cs")
        .to_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|m| !m.is_empty())
    {
        let espace = usize::from(!nom.is_empty());
        if nom.len() + espace + mot.len() > 11 {
            if nom.is_empty() {
                nom = mot.chars().take(11).collect();
            }
            break;
        }
        if espace == 1 {
            nom.push(' ');
        }
        nom.push_str(mot);
    }
    nom
}

/// La plage de l'école où rien ne part dehors (D131 : 20 h – 7 h par défaut, réglable). La
/// boîte de réception, elle, est servie tout de suite : elle ne réveille personne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Silence {
    pub debut: Time,
    pub fin: Time,
}

impl Silence {
    pub const DEFAUT: Silence = Silence {
        debut: DEBUT_SILENCE,
        fin: FIN_SILENCE,
    };

    pub fn verifier(self) -> Result<Silence, RefusScolarite> {
        if self.debut == self.fin {
            return Err(refus(
                "SILENCE_INVALIDE",
                "La plage de silence commence et finit à deux heures différentes.",
            ));
        }
        Ok(self)
    }

    /// La plage passe minuit (20 h – 7 h) ou non (12 h – 14 h).
    pub fn contient(self, heure: Time) -> bool {
        if self.debut > self.fin {
            heure >= self.debut || heure < self.fin
        } else {
            heure >= self.debut && heure < self.fin
        }
    }

    /// Quand un message écrit dans la plage pourra partir, ou `None` s'il peut partir.
    pub fn prochaine_ouverture(self, maintenant: OffsetDateTime) -> Option<OffsetDateTime> {
        let heure = maintenant.time();
        if !self.contient(heure) {
            return None;
        }
        let jour = if heure >= self.fin {
            maintenant.date() + Duration::days(1)
        } else {
            maintenant.date()
        };
        Some(jour.with_time(self.fin).assume_offset(maintenant.offset()))
    }
}

/// Avec la plage par défaut.
pub fn prochaine_ouverture(maintenant: OffsetDateTime) -> Option<OffsetDateTime> {
    Silence::DEFAUT.prochaine_ouverture(maintenant)
}

// --- Destinataires ----------------------------------------------------------------------------

/// Où joindre un tuteur, et ce qu'il accepte.
#[derive(Debug, Clone, Default)]
pub struct Joignable {
    pub telephone: Option<String>,
    pub whatsapp: Option<String>,
    pub email: Option<String>,
    pub canal_prefere: Option<CanalExterne>,
    pub consentement_whatsapp: bool,
    pub refuse_messages_automatiques: bool,
}

impl Joignable {
    /// L'adresse d'un canal ; WhatsApp retombe sur le téléphone.
    pub fn adresse(&self, canal: CanalExterne) -> Option<&str> {
        let a = match canal {
            CanalExterne::Sms => self.telephone.as_deref(),
            CanalExterne::Whatsapp => self.whatsapp.as_deref().or(self.telephone.as_deref()),
            CanalExterne::Email => self.email.as_deref(),
        };
        a.map(str::trim).filter(|a| !a.is_empty())
    }

    /// Les canaux externes à essayer pour cette personne, dans l'ordre : le préféré d'abord ;
    /// jamais WhatsApp sans consentement, ni un canal sans adresse ; aucun pour un message
    /// automatique si elle les a refusés (un message de la direction lui parvient quand même).
    pub fn canaux(&self, demandes: &[CanalExterne], automatique: bool) -> Vec<CanalExterne> {
        if automatique && self.refuse_messages_automatiques {
            return Vec::new();
        }
        let mut retenus: Vec<CanalExterne> = Vec::new();
        for &c in demandes {
            if retenus.contains(&c)
                || (c == CanalExterne::Whatsapp && !self.consentement_whatsapp)
                || self.adresse(c).is_none()
            {
                continue;
            }
            retenus.push(c);
        }
        if let Some(p) = self.canal_prefere
            && let Some(i) = retenus.iter().position(|&c| c == p)
        {
            let c = retenus.remove(i);
            retenus.insert(0, c);
        }
        retenus
    }
}

/// **[AMÉLIORATION]** Un canal préféré doit pouvoir servir : un e-mail préféré sans
/// adresse, ou WhatsApp sans accord, laisserait croire qu'on prévient la famille.
pub fn verifier_preference(j: &Joignable) -> Result<(), RefusScolarite> {
    match j.canal_prefere {
        Some(c) if j.adresse(c).is_none() => Err(refus(
            "PREFERENCE_SANS_ADRESSE",
            "Le canal préféré n'a pas d'adresse : la renseigner, ou choisir un autre canal.",
        )),
        Some(CanalExterne::Whatsapp) if !j.consentement_whatsapp => Err(refus(
            "WHATSAPP_SANS_ACCORD",
            "WhatsApp demande l'accord du tuteur : le noter avant d'en faire son canal préféré.",
        )),
        _ => Ok(()),
    }
}

/// Le nom d'expéditeur d'un canal : obligatoire pour un SMS envoyé par la plateforme ; un SMS
/// porte au plus 11 lettres ou chiffres.
pub fn verifier_expediteur(
    canal: CanalExterne,
    mode: ModeCanal,
    nom: Option<&str>,
) -> Result<Option<String>, RefusScolarite> {
    let nom = nom.map(str::trim).filter(|n| !n.is_empty());
    if canal == CanalExterne::Sms {
        match nom {
            None if mode == ModeCanal::Plateforme => {
                return Err(refus(
                    "EXPEDITEUR_REQUIS",
                    "Donner le nom qui s'affichera à la réception : un SMS venu d'un numéro inconnu ne se lit pas.",
                ));
            }
            Some(n)
                if n.chars().count() > 11
                    || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ') =>
            {
                return Err(refus(
                    "EXPEDITEUR_SMS_INVALIDE",
                    "Le nom d'expéditeur d'un SMS tient en 11 lettres ou chiffres, sans accent (ex. « GS KALOUM »).",
                ));
            }
            _ => {}
        }
    }
    Ok(nom.map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn champs_et_remplissage() {
        assert_eq!(
            champs("Bonjour {prenom_eleve}, le {date} {prenom_eleve} {X} {"),
            vec!["prenom_eleve", "date"]
        );
        let mut v = BTreeMap::new();
        v.insert("prenom_eleve", "Mariama".to_owned());
        assert_eq!(
            remplir("Absence de {prenom_eleve} le {date} ici", &v),
            "Absence de Mariama le ici"
        );
        assert_eq!(remplir("{a} reste {", &v), "{a} reste {");
    }

    #[test]
    fn modeles_et_messages() {
        assert!(verifier_modele(Canal::Sms, None, "Bonjour").is_ok());
        assert_eq!(
            verifier_modele(Canal::Portail, Some("  "), "Bonjour").map_err(|e| e.code),
            Err("OBJET_REQUIS")
        );
        assert_eq!(
            verifier_modele(Canal::Sms, None, "Bonjour {prenom}").map_err(|e| e.code),
            Err("CHAMP_INCONNU")
        );
        assert_eq!(
            verifier_message(PublicMessage::Classe, None, "Moyenne {moyenne}").map_err(|e| e.code),
            Err("MESSAGE_COLLECTIF_INDIVIDUEL")
        );
        assert_eq!(
            verifier_message(PublicMessage::Personnel, None, "Bonjour {prenom_eleve}")
                .map_err(|e| e.code),
            Err("MESSAGE_COLLECTIF_INDIVIDUEL")
        );
        assert_eq!(
            verifier_message(PublicMessage::TuteursEleve, None, "Reste {solde}")
                .map_err(|e| e.code),
            Err("CHAMP_NON_REMPLI")
        );
        assert!(
            verifier_message(PublicMessage::Classe, None, "La {classe} sort le {date}").is_ok()
        );
        assert!(
            verifier_message(PublicMessage::TuteursEleve, None, "Bonjour, {prenom_eleve}").is_ok()
        );
        assert_eq!(
            verifier_message(PublicMessage::Ecole, None, "   ").map_err(|e| e.code),
            Err("CONTENU_VIDE")
        );
    }

    #[test]
    fn sms() {
        assert_eq!(nombre_de_sms(""), 0);
        assert_eq!(nombre_de_sms(&"a".repeat(160)), 1);
        assert_eq!(nombre_de_sms(&"a".repeat(161)), 2);
        assert_eq!(
            nombre_de_sms(&"[".repeat(80)),
            1,
            "extension : 2 caractères chacun"
        );
        assert_eq!(nombre_de_sms(&"[".repeat(81)), 2);
        assert!(
            tient_en_gsm7("Été à l'école"),
            "É, é et à sont dans l'alphabet"
        );
        assert!(!tient_en_gsm7("Fête"));
        let texte = format!("Fête de fin d'année : {}", "a".repeat(60));
        assert_eq!(nombre_de_sms(&texte), 2);
        assert_eq!(sans_accents("Fête «œuvre»"), "Fete \"oeuvre\"");
        assert_eq!(nombre_de_sms(&sans_accents(&texte)), 1);
        assert_eq!(forme_conseillee("Court"), FormeExterne::Copie);
        assert_eq!(forme_conseillee(&"a".repeat(200)), FormeExterne::Avis);
        assert_eq!(
            texte_externe(&"a".repeat(200), FormeExterne::Copie, CanalExterne::Sms),
            AVIS_PAR_DEFAUT
        );
        assert_eq!(
            texte_externe("Court", FormeExterne::Copie, CanalExterne::Email),
            "Court"
        );
    }

    #[test]
    fn un_prenom_accentue_ne_double_pas_le_sms() {
        let texte = format!("Absence de Aïssatou. {}", "a".repeat(100));
        assert_eq!(nombre_de_sms(&texte), 2);
        assert_eq!(forme_conseillee(&texte), FormeExterne::Copie);
        assert_eq!(
            texte_externe(&texte, FormeExterne::Copie, CanalExterne::Sms),
            texte.replace('ï', "i")
        );
        assert_eq!(
            texte_externe("Fête", FormeExterne::Copie, CanalExterne::Sms),
            "Fête",
            "les accents restent quand ils ne coûtent rien"
        );
        assert_eq!(
            texte_externe(&texte, FormeExterne::Copie, CanalExterne::Email),
            texte
        );
    }

    #[test]
    fn le_texte_de_l_ecole_part_tel_quel() {
        let long = "a".repeat(200);
        let sms = |p| texte_du_canal(p, &long, FormeExterne::Avis, CanalExterne::Sms);
        assert_eq!(sms(Some("Court")), "Court");
        assert_eq!(sms(Some(&long)), AVIS_PAR_DEFAUT, "le même texte : l'avis");
        assert_eq!(sms(None), AVIS_PAR_DEFAUT);
        let trois = "b".repeat(400);
        assert_eq!(sms(Some(&trois)), trois);
    }

    #[test]
    fn expediteur_d_apres_le_nom_de_l_ecole() {
        for (ecole, attendu) in [
            ("Groupe scolaire Kaloum", "GS KALOUM"),
            ("Lycée Donka de Conakry", "LYCEE DONKA"),
            ("GS Élite", "GS ELITE"),
            ("Internationale", "INTERNATION"),
            ("—", ""),
        ] {
            assert_eq!(expediteur_propose(ecole), attendu);
        }
    }

    #[test]
    fn l_objet_est_verifie_comme_le_texte() {
        assert_eq!(
            verifier_modele(Canal::Portail, Some("Bonjour {prenom}"), "Texte").map_err(|e| e.code),
            Err("CHAMP_INCONNU")
        );
        assert_eq!(
            verifier_modele(Canal::Portail, Some(&"a".repeat(121)), "Texte").map_err(|e| e.code),
            Err("OBJET_TROP_LONG")
        );
        assert_eq!(
            verifier_message(PublicMessage::Classe, Some("Pour {prenom_eleve}"), "Texte")
                .map_err(|e| e.code),
            Err("MESSAGE_COLLECTIF_INDIVIDUEL")
        );
    }

    #[test]
    fn silence_de_nuit() {
        assert_eq!(prochaine_ouverture(datetime!(2027-01-10 12:00 UTC)), None);
        assert_eq!(prochaine_ouverture(datetime!(2027-01-10 07:00 UTC)), None);
        assert_eq!(
            prochaine_ouverture(datetime!(2027-01-10 20:00 UTC)),
            Some(datetime!(2027-01-11 07:00 UTC))
        );
        assert_eq!(
            prochaine_ouverture(datetime!(2027-01-10 05:59 UTC)),
            Some(datetime!(2027-01-10 07:00 UTC))
        );
    }

    #[test]
    fn canaux_d_un_tuteur() {
        let mut j = Joignable {
            telephone: Some("+224622000001".into()),
            email: Some("a@b.gn".into()),
            canal_prefere: Some(CanalExterne::Email),
            ..Joignable::default()
        };
        let tous = [
            CanalExterne::Whatsapp,
            CanalExterne::Sms,
            CanalExterne::Email,
        ];
        assert_eq!(
            j.canaux(&tous, false),
            vec![CanalExterne::Email, CanalExterne::Sms]
        );
        j.consentement_whatsapp = true;
        assert_eq!(j.adresse(CanalExterne::Whatsapp), Some("+224622000001"));
        assert_eq!(
            j.canaux(&tous, false),
            vec![
                CanalExterne::Email,
                CanalExterne::Whatsapp,
                CanalExterne::Sms
            ]
        );
        j.refuse_messages_automatiques = true;
        assert!(j.canaux(&tous, true).is_empty());
        assert_eq!(
            j.canaux(&tous, false).len(),
            3,
            "un message de la direction passe"
        );
        j.email = None;
        assert_eq!(
            verifier_preference(&j).map_err(|e| e.code),
            Err("PREFERENCE_SANS_ADRESSE")
        );
        j.canal_prefere = Some(CanalExterne::Whatsapp);
        j.consentement_whatsapp = false;
        assert_eq!(
            verifier_preference(&j).map_err(|e| e.code),
            Err("WHATSAPP_SANS_ACCORD")
        );
    }

    #[test]
    fn expediteur() {
        use CanalExterne::*;
        assert_eq!(
            verifier_expediteur(Sms, ModeCanal::Plateforme, None).map_err(|e| e.code),
            Err("EXPEDITEUR_REQUIS")
        );
        assert!(verifier_expediteur(Sms, ModeCanal::CompteEcole, None).is_ok());
        assert_eq!(
            verifier_expediteur(Sms, ModeCanal::Plateforme, Some("GS Kaloum Élite"))
                .map_err(|e| e.code),
            Err("EXPEDITEUR_SMS_INVALIDE")
        );
        assert_eq!(
            verifier_expediteur(Sms, ModeCanal::Plateforme, Some(" GS KALOUM ")),
            Ok(Some("GS KALOUM".into()))
        );
        assert!(
            verifier_expediteur(Email, ModeCanal::Plateforme, Some("Groupe scolaire Kaloum"))
                .is_ok()
        );
    }
}

// --- Messages automatiques (P4b, D-039) -------------------------------------------------------

use crate::enums::Evenement;

/// D169 : une échéance « approche » dans les 7 jours qui la précèdent.
pub const DELAI_ECHEANCE_PROCHE: i64 = 7;

const DE_L_ELEVE: [&str; 4] = ["prenom_eleve", "nom_eleve", "classe", "ecole"];

impl Evenement {
    /// **[HYPOTHÈSE]** Au-delà, un SMS pas encore parti (crédit épuisé, panne) n'informe plus :
    /// il est abandonné. Une absence d'il y a deux semaines ne se paie pas.
    pub fn validite_proposee(self) -> i16 {
        match self {
            Evenement::Absence
            | Evenement::Retard
            | Evenement::DepartAnticipe
            | Evenement::SeanceModifiee => 48,
            _ => 7 * 24,
        }
    }

    /// Les champs que cet événement remplit (D170) : un modèle n'en demande pas d'autre.
    pub fn champs(self) -> Vec<&'static str> {
        let propres: &[&str] = match self {
            // Une absence n'a pas d'heure : le champ laisserait un trou.
            Evenement::Absence => &["date", "demi_journee", "motif"],
            Evenement::Retard | Evenement::DepartAnticipe => {
                &["date", "demi_journee", "heure", "motif"]
            }
            Evenement::SeuilAbsences => &["date", "periode", "motif"],
            Evenement::RecuPaiement => &["date", "montant", "numero_recu", "solde"],
            Evenement::EcheanceProche | Evenement::Impaye => {
                &["date", "echeance", "montant", "solde", "motif"]
            }
            Evenement::BulletinDisponible => &["date", "periode", "moyenne"],
            Evenement::DemandeTraitee => &["date", "motif"],
            Evenement::Sanction => &["date", "motif"],
            Evenement::SeanceModifiee => &["date", "heure", "motif"],
            _ => &["date"],
        };
        DE_L_ELEVE.iter().chain(propres).copied().collect()
    }

    /// D170 : l'objet et le texte de départ, que l'école reprend ou remplace ; écrits sans
    /// accord de genre (le logiciel ne sait pas s'il parle d'une fille ou d'un garçon).
    pub fn texte_propose(self) -> (&'static str, &'static str) {
        match self {
            Evenement::Absence => (
                "Absence",
                "Absence de {prenom_eleve} le {date}, {demi_journee}. Pour la justifier, écrivez à l'école depuis votre portail.",
            ),
            Evenement::Retard => (
                "Retard",
                "Retard de {prenom_eleve} le {date}, {demi_journee}.",
            ),
            Evenement::DepartAnticipe => (
                "Départ avant la fin des cours",
                "Départ de {prenom_eleve} avant la fin des cours, le {date}.",
            ),
            Evenement::SeuilAbsences => (
                "Absences répétées",
                "Absences de {prenom_eleve} : {motif}. Merci de prendre contact avec l'école.",
            ),
            Evenement::RecuPaiement => (
                "Reçu de paiement",
                "Paiement reçu pour {prenom_eleve} : {montant}, reçu n° {numero_recu} du {date}. Reste à payer : {solde}.",
            ),
            Evenement::EcheanceProche => (
                "Échéance à venir",
                "Rappel : {montant} sont à régler avant le {echeance} pour {prenom_eleve} ({motif}).",
            ),
            Evenement::Impaye => (
                "Retard de paiement",
                "Un paiement est en retard pour {prenom_eleve} : {montant} étaient attendus le {echeance} ({motif}). Merci de passer à la comptabilité.",
            ),
            Evenement::BulletinDisponible => (
                "Bulletin disponible",
                "Le bulletin de {prenom_eleve} est disponible sur votre portail ({periode}).",
            ),
            Evenement::DemandeTraitee => (
                "Réponse à votre demande",
                "L'école a répondu à votre demande pour {prenom_eleve}. {motif}",
            ),
            Evenement::ResultatExamenBlanc => (
                "Résultat d'examen blanc",
                "Les résultats de l'examen blanc de {prenom_eleve} sont disponibles.",
            ),
            Evenement::SeanceModifiee => (
                "Cours déplacé ou annulé",
                "Le cours du {date} à {heure} de la classe de {prenom_eleve} ({classe}) change : {motif}.",
            ),
            Evenement::Sanction => (
                "Sanction",
                "Une sanction ({motif}) a été prononcée pour {prenom_eleve} le {date}. Le détail est sur votre portail ; merci de prendre contact avec l'école.",
            ),
        }
    }
}

/// **[AMÉLIORATION]** Un modèle d'événement ne demande que des champs que l'événement
/// remplit : un champ vide à l'envoi laisserait un trou dans la phrase.
pub fn verifier_champs_evenement(
    evenement: Evenement,
    contenu: &str,
) -> Result<(), RefusScolarite> {
    let permis = evenement.champs();
    let trous: Vec<String> = champs(contenu)
        .into_iter()
        .filter(|c| !permis.contains(&c.as_str()))
        .collect();
    if trous.is_empty() {
        Ok(())
    } else {
        Err(refus(
            "CHAMP_NON_REMPLI",
            format!(
                "Cet événement ne sait pas remplir {} : le retirer du texte.",
                liste(&trous)
            ),
        ))
    }
}

/// « 150 000 GNF ».
pub fn ecrire_le_montant(montant: i64) -> String {
    let chiffres = montant.unsigned_abs().to_string();
    let mut groupes: Vec<&str> = Vec::new();
    let mut fin = chiffres.len();
    while fin > 3 {
        groupes.push(&chiffres[fin - 3..fin]);
        fin -= 3;
    }
    groupes.push(&chiffres[..fin]);
    groupes.reverse();
    let signe = if montant < 0 { "-" } else { "" };
    format!("{signe}{} GNF", groupes.join(" "))
}

/// « 12/11/2026 ».
pub fn ecrire_la_date(d: time::Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

pub fn ecrire_la_demi_journee(code: &str) -> &'static str {
    match code {
        "matin" => "le matin",
        "apres_midi" => "l'après-midi",
        _ => "la journée",
    }
}

/// Le résumé du jour : une ligne par fait.
pub fn texte_du_resume(lignes: &[String]) -> String {
    match lignes {
        [seule] => seule.clone(),
        _ => lignes
            .iter()
            .map(|l| format!("- {l}"))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[cfg(test)]
mod tests_automatiques {
    use super::*;

    #[test]
    fn textes_proposes_et_champs() {
        for e in Evenement::TOUTES {
            let (objet, texte) = e.texte_propose();
            assert!(!objet.is_empty());
            verifier_modele(Canal::Portail, Some(objet), texte).expect("texte proposé valide");
            verifier_champs_evenement(*e, texte).expect("champs remplis par l'événement");
        }
        assert_eq!(
            verifier_champs_evenement(Evenement::Absence, "Reste {solde}").map_err(|e| e.code),
            Err("CHAMP_NON_REMPLI")
        );
    }

    #[test]
    fn ecritures() {
        assert_eq!(ecrire_le_montant(150_000), "150 000 GNF");
        assert_eq!(ecrire_le_montant(1_250_500), "1 250 500 GNF");
        assert_eq!(ecrire_le_montant(500), "500 GNF");
        assert_eq!(
            ecrire_la_date(time::macros::date!(2026 - 11 - 02)),
            "02/11/2026"
        );
        assert_eq!(ecrire_la_demi_journee("apres_midi"), "l'après-midi");
        assert_eq!(texte_du_resume(&["a".into()]), "a");
        assert_eq!(texte_du_resume(&["a".into(), "b".into()]), "- a\n- b");
    }
}

// --- Envois dehors (P5, D-040) ----------------------------------------------------------------

use crate::enums::StatutEnvoi;

/// **[AMÉLIORATION]** Une panne passagère du fournisseur (réseau, surcharge) se réessaie ;
/// au troisième refus, l'envoi échoue et le canal suivant s'ouvre.
pub const TENTATIVES_PERMISES: i16 = 3;

/// **[HYPOTHÈSE]** En dessous, la direction est prévenue que le crédit baisse.
pub const CREDIT_BAS: i64 = 100;

/// Le canal à ouvrir maintenant pour un destinataire : un seul à la fois, le suivant après
/// l'échec du précédent ; rien si un envoi est en route, parti ou abandonné.
pub fn prochain_canal(
    ordre: &[CanalExterne],
    etats: &[(CanalExterne, StatutEnvoi)],
) -> Option<CanalExterne> {
    for &c in ordre {
        match etats.iter().find(|(e, _)| *e == c).map(|(_, s)| *s) {
            None => return Some(c),
            Some(StatutEnvoi::Echec) => continue,
            Some(_) => return None,
        }
    }
    None
}

/// Le sort d'un destinataire est scellé : un envoi est parti ou abandonné, ou tous les canaux
/// qu'on pouvait essayer ont échoué.
pub fn plus_rien_a_attendre(ordre: &[CanalExterne], etats: &[(CanalExterne, StatutEnvoi)]) -> bool {
    if etats
        .iter()
        .any(|(_, s)| s.parti() || *s == StatutEnvoi::Abandonne)
    {
        return true;
    }
    if etats.iter().any(|(_, s)| *s == StatutEnvoi::EnAttente) {
        return false;
    }
    prochain_canal(ordre, etats).is_none()
}

/// L'adresse d'un envoi : la copie figée par l'école vaut pour le premier canal, si elle en a
/// la forme ; un canal de repli prend l'adresse d'aujourd'hui (un e-mail ne part pas vers un
/// numéro).
pub fn adresse_d_envoi(
    canal: CanalExterne,
    premier: Option<CanalExterne>,
    figee: Option<&str>,
    actuelle: Option<&str>,
) -> Option<String> {
    let figee = figee.map(str::trim).filter(|a| !a.is_empty());
    if Some(canal) == premier
        && let Some(f) = figee
        && f.contains('@') == (canal == CanalExterne::Email)
    {
        return Some(f.to_owned());
    }
    actuelle
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
}

/// Ce qu'un envoi coûte : le nombre de SMS, une unité ailleurs.
pub fn unites_d_envoi(canal: CanalExterne, texte: &str) -> i32 {
    match canal {
        CanalExterne::Sms => i32::try_from(nombre_de_sms(texte)).unwrap_or(i32::MAX),
        _ => 1,
    }
}

#[cfg(test)]
mod tests_envois {
    use super::*;
    use CanalExterne::{Email, Sms, Whatsapp};
    use StatutEnvoi::*;
    use time::macros::{datetime, time};

    #[test]
    fn silence() {
        let s = Silence::DEFAUT;
        assert!(s.contient(time!(22:00)) && s.contient(time!(06:59)) && !s.contient(time!(07:00)));
        assert_eq!(
            s.prochaine_ouverture(datetime!(2026-12-22 22:00 UTC)),
            Some(datetime!(2026-12-23 07:00 UTC))
        );
        assert_eq!(
            s.prochaine_ouverture(datetime!(2026-12-23 05:00 UTC)),
            Some(datetime!(2026-12-23 07:00 UTC))
        );
        assert_eq!(s.prochaine_ouverture(datetime!(2026-12-23 12:00 UTC)), None);
        let midi = Silence {
            debut: time!(12:00),
            fin: time!(14:00),
        };
        assert!(midi.contient(time!(13:00)) && !midi.contient(time!(22:00)));
        assert_eq!(
            midi.prochaine_ouverture(datetime!(2026-12-23 13:00 UTC)),
            Some(datetime!(2026-12-23 14:00 UTC))
        );
        assert!(
            Silence {
                debut: time!(08:00),
                fin: time!(08:00)
            }
            .verifier()
            .is_err()
        );
    }

    #[test]
    fn repli_et_sort() {
        let ordre = [Whatsapp, Sms];
        assert_eq!(prochain_canal(&ordre, &[]), Some(Whatsapp));
        assert_eq!(prochain_canal(&ordre, &[(Whatsapp, EnAttente)]), None);
        assert_eq!(prochain_canal(&ordre, &[(Whatsapp, Echec)]), Some(Sms));
        assert_eq!(prochain_canal(&ordre, &[(Whatsapp, Abandonne)]), None);
        assert_eq!(
            prochain_canal(&ordre, &[(Whatsapp, Echec), (Sms, Echec)]),
            None
        );
        assert!(!plus_rien_a_attendre(&ordre, &[]));
        assert!(!plus_rien_a_attendre(&ordre, &[(Whatsapp, Echec)]));
        assert!(plus_rien_a_attendre(
            &ordre,
            &[(Whatsapp, Echec), (Sms, Echec)]
        ));
        assert!(plus_rien_a_attendre(
            &ordre,
            &[(Whatsapp, Echec), (Sms, Delivre)]
        ));
        assert!(plus_rien_a_attendre(&[], &[]));
        assert_eq!(
            adresse_d_envoi(Sms, Some(Sms), Some("+224622"), Some("+224699")).as_deref(),
            Some("+224622")
        );
        assert_eq!(
            adresse_d_envoi(Email, Some(Sms), Some("+224622"), Some("a@b.gn")).as_deref(),
            Some("a@b.gn")
        );
        assert_eq!(
            adresse_d_envoi(Email, Some(Email), Some("+224622"), None),
            None
        );
        assert_eq!(unites_d_envoi(Email, &"x".repeat(500)), 1);
        assert_eq!(unites_d_envoi(Sms, &"x".repeat(200)), 2);
    }
}
