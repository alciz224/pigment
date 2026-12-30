//! Repérer deux fiches qui désignent le même enfant, et dire si l'école peut les réunir
//! elle-même (D91 à D95bis ; référence `server/core/doublons.py`).
//!
//! Deux dangers opposés : ne pas fusionner laisse un enfant avec deux dossiers ; fusionner deux
//! enfants différents mélange leurs notes. D'où la règle : le logiciel **propose**, une personne
//! décide. Et le nom seul ne prouve rien : les homonymes sont courants (D87).

use std::collections::BTreeMap;

use time::Date;
use uuid::Uuid;

use crate::enums::{NiveauDoublon, Sexe};
use crate::scolarite::RefusScolarite;
use crate::texte::cle_de_comparaison;

/// Ce qu'il faut d'une fiche pour la comparer à une autre.
#[derive(Debug, Clone, Default)]
pub struct Fiche {
    pub eleve: Uuid,
    pub nom: String,
    pub prenom: String,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    pub nom_pere: Option<String>,
    pub nom_mere: Option<String>,
    /// Attribué par le cloud seul ; tant qu'il est là, l'école ne fusionne pas (D92).
    pub matricule_national: Option<String>,
    /// Une autre école a cette fiche sous le même identifiant : elle est arrivée avec un dossier,
    /// ou repartie avec un exeat (D-112).
    pub connue_ailleurs: bool,
    pub fusionnee: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ressemblance {
    pub niveau: NiveauDoublon,
    /// Les éléments qui concordent, dans un ordre fixe.
    pub criteres: Vec<&'static str>,
}

fn concordent(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (a, b) = (cle_de_comparaison(a), cle_de_comparaison(b));
            !a.is_empty() && a == b
        }
        _ => false,
    }
}

/// Les éléments qui concordent, dans un ordre fixe ; rien si ce sont deux enfants : deux dates de
/// naissance différentes tranchent (D95bis).
fn concordances(a: &Fiche, b: &Fiche) -> Option<Vec<&'static str>> {
    if a.eleve == b.eleve || a.fusionnee || b.fusionnee {
        return None;
    }
    let mut criteres = Vec::new();
    for (champ, x, y) in [("nom", &a.nom, &b.nom), ("prenom", &a.prenom, &b.prenom)] {
        if cle_de_comparaison(x) == cle_de_comparaison(y) {
            criteres.push(champ);
        }
    }
    match (a.date_naissance, b.date_naissance) {
        (Some(x), Some(y)) if x != y => return None,
        (Some(_), Some(_)) => criteres.push("date_naissance"),
        _ => {}
    }
    for (champ, x, y) in [
        ("lieu_naissance", &a.lieu_naissance, &b.lieu_naissance),
        ("nom_pere", &a.nom_pere, &b.nom_pere),
        ("nom_mere", &a.nom_mere, &b.nom_mere),
    ] {
        if concordent(x.as_deref(), y.as_deref()) {
            criteres.push(champ);
        }
    }
    Some(criteres)
}

/// D94, D95bis : ce que deux fiches ont en commun, ou rien si elles ne se ressemblent pas.
pub fn comparer(a: &Fiche, b: &Fiche) -> Option<Ressemblance> {
    let criteres = concordances(a, b)?;
    let a_ = |c: &str| criteres.iter().any(|x| *x == c);
    if !a_("nom") || !a_("prenom") {
        return None;
    }
    let meme_naissance = a_("date_naissance");
    let renfort = ["lieu_naissance", "nom_pere", "nom_mere"]
        .iter()
        .any(|c| a_(c));
    let niveau = match (meme_naissance, renfort) {
        // Le nom seul : deux homonymes, très probablement. On se tait.
        (false, false) => return None,
        (true, true) => NiveauDoublon::QuasiCertain,
        _ => NiveauDoublon::Possible,
    };
    Some(Ressemblance { niveau, criteres })
}

/// Une paire toujours écrite dans le même ordre (même ordre que PostgreSQL sur `uuid`).
pub fn paire_ordonnee(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Toutes les paires qui se ressemblent. Seules les fiches de même nom et même prénom sont
/// comparées entre elles. Une paire écartée ne revient que si l'état civil a changé et qu'un
/// élément **de plus** concorde ; `ecartees` dit ce qui concordait quand elle l'a été (D-112).
pub fn chercher_les_doublons(
    fiches: &[Fiche],
    ecartees: &BTreeMap<(Uuid, Uuid), Vec<String>>,
) -> Vec<(Uuid, Uuid, Ressemblance)> {
    let mut groupes: BTreeMap<(String, String), Vec<&Fiche>> = BTreeMap::new();
    for f in fiches.iter().filter(|f| !f.fusionnee) {
        groupes
            .entry((cle_de_comparaison(&f.nom), cle_de_comparaison(&f.prenom)))
            .or_default()
            .push(f);
    }
    let mut trouvees = Vec::new();
    for groupe in groupes.values() {
        for (rang, a) in groupe.iter().enumerate() {
            for b in &groupe[rang + 1..] {
                let paire = paire_ordonnee(a.eleve, b.eleve);
                let Some(r) = comparer(a, b) else { continue };
                let deja_vue = ecartees
                    .get(&paire)
                    .is_some_and(|vus| r.criteres.iter().all(|c| vus.iter().any(|v| v == c)));
                if !deja_vue {
                    trouvees.push((paire.0, paire.1, r));
                }
            }
        }
    }
    trouvees
}

fn refus(code: &'static str, message: &str) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.to_owned(),
        saisie: false,
    }
}

/// D92 : l'école réunit elle-même deux fiches qu'elle seule connaît. Si une autre école en
/// connaît une, c'est celle-là qui reste ([`fiche_a_garder`]) ; si les deux sont connues ailleurs,
/// l'une disparaîtrait sous les yeux d'une autre école (D-112). `a_la_main` : la personne a
/// choisi les deux fiches elle-même (« Bah » et « Ba ») ; il faut alors qu'un élément concorde.
pub fn peut_fusionner_sur_place(
    a: &Fiche,
    b: &Fiche,
    inscrit_ailleurs: bool,
    a_la_main: bool,
) -> Result<(), RefusScolarite> {
    if a.eleve == b.eleve {
        return Err(refus("MEME_FICHE", "C'est deux fois la même fiche."));
    }
    if a.fusionnee || b.fusionnee {
        return Err(refus(
            "ELEVE_FUSIONNE",
            "Une de ces fiches a déjà été fusionnée dans une autre.",
        ));
    }
    if a.matricule_national.is_some() || b.matricule_national.is_some() {
        return Err(refus(
            "MATRICULE_NATIONAL_PRESENT",
            "Une de ces fiches porte un matricule national : la fusion revient à l'administrateur de la plateforme.",
        ));
    }
    if inscrit_ailleurs {
        return Err(refus(
            "INSCRIT_AILLEURS",
            "Un de ces élèves est inscrit dans une autre école : le doublon sera traité à la synchronisation.",
        ));
    }
    if a.connue_ailleurs && b.connue_ailleurs {
        return Err(refus(
            "INSCRIT_AILLEURS",
            "Une autre école connaît aussi chacune de ces deux fiches (dossier reçu ou exeat remis) : seul l'administrateur de la plateforme peut les réunir.",
        ));
    }
    if let (Some(x), Some(y)) = (a.date_naissance, b.date_naissance)
        && x != y
    {
        return Err(refus(
            "FICHES_DIFFERENTES",
            "Leurs dates de naissance sont différentes : ce sont deux enfants. Si l'une des deux est fausse, il faut d'abord la corriger.",
        ));
    }
    let assez = if a_la_main {
        // Le lieu ne dit rien à lui seul : toute l'école est née à Conakry.
        concordances(a, b).is_some_and(|c| c.iter().any(|x| *x != "lieu_naissance"))
    } else {
        comparer(a, b).is_some()
    };
    if !assez {
        return Err(refus(
            "FICHES_DIFFERENTES",
            "Ces deux fiches ne se ressemblent pas assez pour être le même enfant : vérifier le nom, le prénom et la date de naissance.",
        ));
    }
    Ok(())
}

/// La fiche qui survit : celle qui a le matricule national, sinon celle qu'une autre école
/// connaît (D-112), sinon la plus ancienne (celle que citent les documents déjà imprimés).
/// `creee_le` : tout ordre chronologique.
pub fn fiche_a_garder<T: Ord>(a: &Fiche, creee_a: T, b: &Fiche, creee_b: T) -> Uuid {
    let rang = |f: &Fiche| (f.matricule_national.is_none(), !f.connue_ailleurs);
    if (rang(a), creee_a, a.eleve) <= (rang(b), creee_b, b.eleve) {
        a.eleve
    } else {
        b.eleve
    }
}

/// L'état civil d'une fiche.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EtatCivilFiche {
    pub nom: String,
    pub prenom: String,
    pub sexe: Sexe,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    pub nom_pere: Option<String>,
    pub nom_mere: Option<String>,
}

/// Ce que la personne qui valide la fusion a choisi, champ par champ (D94).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Choix {
    pub nom: Option<String>,
    pub prenom: Option<String>,
    pub sexe: Option<Sexe>,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    pub nom_pere: Option<String>,
    pub nom_mere: Option<String>,
}

/// Le choix l'emporte ; sinon la valeur de la fiche gardée ; sinon celle de l'autre (un trou
/// rempli vaut mieux qu'un trou).
pub fn etat_civil_fusionne(
    garde: &EtatCivilFiche,
    autre: &EtatCivilFiche,
    choix: &Choix,
) -> EtatCivilFiche {
    fn texte(c: &Option<String>, g: &Option<String>, a: &Option<String>) -> Option<String> {
        c.clone().or_else(|| g.clone()).or_else(|| a.clone())
    }
    EtatCivilFiche {
        nom: choix.nom.clone().unwrap_or_else(|| garde.nom.clone()),
        prenom: choix.prenom.clone().unwrap_or_else(|| garde.prenom.clone()),
        sexe: choix.sexe.unwrap_or(garde.sexe),
        date_naissance: choix
            .date_naissance
            .or(garde.date_naissance)
            .or(autre.date_naissance),
        lieu_naissance: texte(
            &choix.lieu_naissance,
            &garde.lieu_naissance,
            &autre.lieu_naissance,
        ),
        nom_pere: texte(&choix.nom_pere, &garde.nom_pere, &autre.nom_pere),
        nom_mere: texte(&choix.nom_mere, &garde.nom_mere, &autre.nom_mere),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn fiche(n: u128, nom: &str, prenom: &str) -> Fiche {
        Fiche {
            eleve: Uuid::from_u128(n),
            nom: nom.into(),
            prenom: prenom.into(),
            ..Fiche::default()
        }
    }

    #[test]
    fn le_nom_seul_ne_propose_rien() {
        assert_eq!(
            comparer(&fiche(1, "Bah", "Mamadou"), &fiche(2, "BAH", "mamadou")),
            None
        );
    }

    #[test]
    fn meme_nom_et_meme_naissance_possible_puis_quasi_certain() {
        let mut a = fiche(1, "Bah", "Mamadou");
        let mut b = fiche(2, "Bah", "Mâmadou");
        a.date_naissance = Some(date!(2015 - 03 - 02));
        b.date_naissance = Some(date!(2015 - 03 - 02));
        let r = comparer(&a, &b).expect("ressemblance");
        assert_eq!(r.niveau, NiveauDoublon::Possible);
        assert_eq!(r.criteres, ["nom", "prenom", "date_naissance"]);
        a.nom_pere = Some("Alpha  BAH".into());
        b.nom_pere = Some("alpha bah".into());
        let r = comparer(&a, &b).expect("ressemblance");
        assert_eq!(r.niveau, NiveauDoublon::QuasiCertain);
        assert_eq!(r.criteres, ["nom", "prenom", "date_naissance", "nom_pere"]);
    }

    #[test]
    fn deux_dates_differentes_tranchent() {
        let mut a = fiche(1, "Bah", "Mamadou");
        let mut b = fiche(2, "Bah", "Mamadou");
        a.date_naissance = Some(date!(2015 - 03 - 02));
        b.date_naissance = Some(date!(2015 - 03 - 03));
        a.nom_mere = Some("Fanta".into());
        b.nom_mere = Some("Fanta".into());
        assert_eq!(comparer(&a, &b), None);
    }

    #[test]
    fn sans_date_mais_meme_pere_reste_possible() {
        let mut a = fiche(1, "Bah", "Mamadou");
        let mut b = fiche(2, "Bah", "Mamadou");
        a.date_naissance = Some(date!(2015 - 03 - 02));
        a.nom_pere = Some("Alpha".into());
        b.nom_pere = Some("Alpha".into());
        assert_eq!(
            comparer(&a, &b).map(|r| r.niveau),
            Some(NiveauDoublon::Possible)
        );
        // Un champ vide ne concorde avec rien.
        a.nom_pere = Some(" ".into());
        b.nom_pere = Some("".into());
        assert_eq!(comparer(&a, &b), None);
    }

    #[test]
    fn paire_et_recherche() {
        let (x, y) = (Uuid::from_u128(9), Uuid::from_u128(3));
        assert_eq!(paire_ordonnee(x, y), (y, x));
        assert_eq!(paire_ordonnee(y, x), (y, x));
        let mut fiches = vec![
            fiche(9, "Bah", "Mamadou"),
            fiche(3, "Bah", "Mamadou"),
            fiche(5, "Sow", "Awa"),
        ];
        for f in &mut fiches {
            f.date_naissance = Some(date!(2015 - 03 - 02));
        }
        let trouvees = chercher_les_doublons(&fiches, &BTreeMap::new());
        assert_eq!(trouvees.len(), 1);
        assert_eq!((trouvees[0].0, trouvees[0].1), (y, x));
        // Écartée : elle ne revient que si un élément de plus concorde.
        let vus =
            |c: &[&str]| BTreeMap::from([((y, x), c.iter().map(|c| (*c).to_owned()).collect())]);
        let ecartee = vus(&["nom", "prenom", "date_naissance"]);
        assert!(chercher_les_doublons(&fiches, &ecartee).is_empty());
        for f in &mut fiches {
            f.nom_pere = Some("Alpha".into());
        }
        assert_eq!(chercher_les_doublons(&fiches, &ecartee).len(), 1);
        for f in &mut fiches {
            (f.date_naissance, f.nom_pere) = (None, None);
            f.nom_mere = Some("Fanta".into());
        }
        // Un élément de moins : rien de nouveau.
        let ecartee = vus(&["nom", "prenom", "date_naissance", "nom_mere"]);
        assert!(chercher_les_doublons(&fiches, &ecartee).is_empty());
        fiches[0].fusionnee = true;
        assert!(chercher_les_doublons(&fiches, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn fusion_sur_place() {
        let mut a = fiche(1, "Bah", "Mamadou");
        let mut b = fiche(2, "Bah", "Mamadou");
        a.date_naissance = Some(date!(2015 - 03 - 02));
        b.date_naissance = a.date_naissance;
        assert!(peut_fusionner_sur_place(&a, &b, false, false).is_ok());
        let code = |a: &Fiche, b: &Fiche, ailleurs| {
            peut_fusionner_sur_place(a, b, ailleurs, false)
                .expect_err("refus")
                .code
        };
        assert_eq!(code(&a, &a, false), "MEME_FICHE");
        assert_eq!(code(&a, &b, true), "INSCRIT_AILLEURS");
        let mut n = b.clone();
        n.matricule_national = Some("GN-1".into());
        assert_eq!(code(&a, &n, false), "MATRICULE_NATIONAL_PRESENT");
        let mut f = b.clone();
        f.fusionnee = true;
        assert_eq!(code(&a, &f, false), "ELEVE_FUSIONNE");
        let mut d = b.clone();
        d.date_naissance = Some(date!(2016 - 01 - 01));
        assert_eq!(code(&a, &d, false), "FICHES_DIFFERENTES");
        // Une autre école connaît l'une : on garde celle-là. Les deux : pas ici.
        a.connue_ailleurs = true;
        assert!(peut_fusionner_sur_place(&a, &b, false, false).is_ok());
        b.connue_ailleurs = true;
        assert_eq!(code(&a, &b, false), "INSCRIT_AILLEURS");
    }

    #[test]
    fn deux_fiches_choisies_a_la_main() {
        let mut a = fiche(1, "Bah", "Mamadou");
        let mut b = fiche(2, "Ba", "Mamadou");
        assert!(peut_fusionner_sur_place(&a, &b, false, false).is_err());
        assert!(
            peut_fusionner_sur_place(&a, &b, false, true).is_ok(),
            "Bah et Ba"
        );
        // Deux dates différentes tranchent toujours ; il faut un élément en commun.
        a.date_naissance = Some(date!(2015 - 03 - 02));
        b.date_naissance = Some(date!(2015 - 03 - 12));
        assert!(peut_fusionner_sur_place(&a, &b, false, true).is_err());
        let mut c = fiche(3, "Camara", "Aïssatou");
        a.lieu_naissance = Some("Conakry".into());
        c.lieu_naissance = Some("Conakry".into());
        assert!(
            peut_fusionner_sur_place(&a, &c, false, true).is_err(),
            "le lieu seul"
        );
    }

    #[test]
    fn fiche_gardee() {
        let a = fiche(1, "Bah", "Mamadou");
        let mut b = fiche(2, "Bah", "Mamadou");
        assert_eq!(fiche_a_garder(&a, 20, &b, 10), b.eleve, "la plus ancienne");
        assert_eq!(fiche_a_garder(&a, 10, &b, 20), a.eleve);
        b.connue_ailleurs = true;
        assert_eq!(
            fiche_a_garder(&a, 10, &b, 20),
            b.eleve,
            "connue d'une autre école"
        );
        let mut a = a;
        a.matricule_national = Some("GN-1".into());
        assert_eq!(
            fiche_a_garder(&a, 20, &b, 10),
            a.eleve,
            "le matricule national d'abord"
        );
    }

    #[test]
    fn etat_civil() {
        let garde = EtatCivilFiche {
            nom: "Bah".into(),
            prenom: "Mamadou".into(),
            sexe: Sexe::Masculin,
            date_naissance: None,
            lieu_naissance: Some("Labé".into()),
            nom_pere: None,
            nom_mere: Some("Fanta".into()),
        };
        let autre = EtatCivilFiche {
            nom: "BAH".into(),
            prenom: "Mamadou Saliou".into(),
            sexe: Sexe::Masculin,
            date_naissance: Some(date!(2015 - 03 - 02)),
            lieu_naissance: Some("Conakry".into()),
            nom_pere: Some("Alpha".into()),
            nom_mere: Some("Fatou".into()),
        };
        let choix = Choix {
            prenom: Some("Mamadou Saliou".into()),
            lieu_naissance: Some("Conakry".into()),
            ..Choix::default()
        };
        let r = etat_civil_fusionne(&garde, &autre, &choix);
        assert_eq!(r.nom, "Bah");
        assert_eq!(r.prenom, "Mamadou Saliou");
        assert_eq!(r.date_naissance, Some(date!(2015 - 03 - 02)), "trou rempli");
        assert_eq!(r.lieu_naissance.as_deref(), Some("Conakry"), "choix");
        assert_eq!(r.nom_pere.as_deref(), Some("Alpha"), "trou rempli");
        assert_eq!(r.nom_mere.as_deref(), Some("Fanta"), "la gardée l'emporte");
    }
}
