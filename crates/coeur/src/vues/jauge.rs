//! Une jauge : une part remplie et sa phrase (D-104). L'écran la dessine, il ne calcule pas.

use crate::accueil::nombre;

use super::classes::pluriel;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Jauge {
    /// De 0 à 100 ; une jauge ne déborde jamais, c'est le ton qui dit le dépassement.
    pub part: u8,
    /// « 8 places libres sur 40 », « 60 % payés ».
    pub libelle: String,
    pub ton: &'static str,
}

/// La part de `valeur` dans `total`, de 0 à 100. Pleine seulement si c'est vrai, vide seulement
/// si c'est vrai : 1 GNF versé se voit, 1 GNF qui manque aussi.
pub(crate) fn part(valeur: i64, total: i64) -> u8 {
    if valeur <= 0 || total <= 0 {
        return 0;
    }
    if valeur >= total {
        return 100;
    }
    let p = i128::from(valeur) * 100 / i128::from(total);
    p.clamp(1, 99) as u8
}

/// Les élèves d'une classe et les places de sa salle. Au-delà : signalé, jamais refusé (D97).
pub(crate) fn places(eleves: i64, capacite: Option<i16>) -> Option<Jauge> {
    let c = i64::from(capacite?);
    Some(Jauge {
        part: part(eleves, c),
        libelle: match c - eleves {
            0 => "Toutes les places sont prises".to_owned(),
            n if n > 0 => format!(
                "{} sur {}",
                pluriel(n, "place libre", "places libres"),
                nombre(c)
            ),
            n => format!("{} de plus que de places", pluriel(-n, "élève", "élèves")),
        },
        ton: if eleves > c { "attention" } else { "neutre" },
    })
}

/// Ce qui est versé d'un montant dû. Rien à payer : pas de jauge.
pub(crate) fn paye(verse: i64, du: i64) -> Option<Jauge> {
    (du > 0).then(|| {
        let p = part(verse, du);
        Jauge {
            part: p,
            libelle: match p {
                0 => "Rien de versé".to_owned(),
                100 => "Tout est payé".to_owned(),
                p => format!("{}\u{a0}% payés", nombre(i64::from(p))),
            },
            ton: if p == 100 { "bon" } else { "neutre" },
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_part_ne_ment_pas_aux_bords() {
        assert_eq!(part(0, 600_000), 0);
        assert_eq!(part(1, 600_000), 1);
        assert_eq!(part(300_000, 600_000), 50);
        assert_eq!(part(599_999, 600_000), 99);
        assert_eq!(part(600_000, 600_000), 100);
        assert_eq!(part(700_000, 600_000), 100);
        assert_eq!(part(5, 0), 0);
        assert_eq!(part(-5, 10), 0);
        assert_eq!(part(i64::MAX - 1, i64::MAX), 99);
    }

    #[test]
    fn places_et_paye() {
        let j = |n, c| places(n, Some(c)).expect("une jauge");
        assert_eq!(places(3, None), None);
        assert_eq!(j(0, 40).libelle, "40 places libres sur 40");
        assert_eq!(j(39, 40).libelle, "1 place libre sur 40");
        assert_eq!(j(40, 40).libelle, "Toutes les places sont prises");
        assert_eq!(j(41, 40).libelle, "1 élève de plus que de places");
        assert_eq!((j(40, 40).part, j(40, 40).ton), (100, "neutre"));
        assert_eq!((j(41, 40).part, j(41, 40).ton), (100, "attention"));
        assert_eq!(paye(0, 0), None);
        let p = |verse| paye(verse, 10).expect("une jauge");
        assert_eq!(p(0).libelle, "Rien de versé");
        assert_eq!(p(4).libelle, "40\u{a0}% payés");
        assert_eq!(p(10).ton, "bon");
    }
}
