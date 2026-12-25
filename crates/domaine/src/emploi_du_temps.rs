//! Génération automatique d'une semaine type (M9c ; section 14 de la référence, D106 ; D-051).
//!
//! Règle pure, sans base : on donne les besoins (les heures du programme de chaque
//! attribution, moins ce que les séances verrouillées couvrent déjà), les créneaux de cours de
//! chaque classe et ce qui est déjà pris ; on reçoit des placements sans conflit et ce qui
//! n'a pas pu être placé.
//!
//! Méthode **[HYPOTHÈSE]** : gloutonne, par tours. À chaque tour, chaque besoin non comblé
//! reçoit au plus un créneau, dans l'ordre : enseignants les plus chargés d'abord, puis les
//! besoins les plus longs. Deux passes : les enseignants de plusieurs classes (EPS, anglais…),
//! difficiles à placer, puis ceux d'une seule classe (les maîtres), qui prennent le reste (D-080). Parmi les créneaux libres (classe, enseignant et salle non
//! partageable libres ; enseignant disponible) d'une durée qui ne dépasse pas le reste, on
//! prend celui du jour où la matière a le moins de séances, puis où la classe a le moins de
//! cours, puis le plus tôt. Le résultat est le même à entrée égale.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

/// Un créneau de cours, en minutes depuis minuit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreneauLibre {
    pub id: Uuid,
    pub jour: i16,
    pub debut: i32,
    pub fin: i32,
}

impl CreneauLibre {
    pub fn duree(&self) -> i32 {
        self.fin - self.debut
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ressource {
    Classe(Uuid),
    Enseignant(Uuid),
    /// Une salle non partageable.
    Salle(Uuid),
}

/// Un moment déjà pris : séance verrouillée, indisponibilité d'un enseignant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occupation {
    pub ressource: Ressource,
    pub jour: i16,
    pub debut: i32,
    pub fin: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Besoin {
    pub attribution: Uuid,
    pub classe: Uuid,
    pub enseignant: Uuid,
    /// La salle habituelle de la classe, si elle n'est pas partageable.
    pub salle: Option<Uuid>,
    /// Ce qui reste à placer, en minutes.
    pub minutes: i32,
    /// Les créneaux de cours de la grille de la classe.
    pub creneaux: Vec<CreneauLibre>,
    /// Les séances déjà posées (verrouillées) de cette attribution, par jour (1 à 7).
    pub deja_par_jour: [u8; 8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub attribution: Uuid,
    pub creneau: Uuid,
    pub jour: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manque {
    pub attribution: Uuid,
    pub minutes: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub placements: Vec<Placement>,
    pub manques: Vec<Manque>,
}

fn libre(
    prises: &HashMap<Ressource, Vec<(i16, i32, i32)>>,
    r: Ressource,
    c: &CreneauLibre,
) -> bool {
    prises.get(&r).is_none_or(|v| {
        v.iter()
            .all(|&(j, d, f)| j != c.jour || f <= c.debut || c.fin <= d)
    })
}

/// Place ce qui peut l'être.
pub fn generer(mut besoins: Vec<Besoin>, occupations: &[Occupation]) -> Plan {
    let mut prises: HashMap<Ressource, Vec<(i16, i32, i32)>> = HashMap::new();
    let mut cours_par_jour: HashMap<(Uuid, i16), u32> = HashMap::new();
    for o in occupations {
        prises
            .entry(o.ressource)
            .or_default()
            .push((o.jour, o.debut, o.fin));
        if let Ressource::Classe(c) = o.ressource {
            *cours_par_jour.entry((c, o.jour)).or_default() += 1;
        }
    }
    let mut charge: HashMap<Uuid, i32> = HashMap::new();
    let mut classes: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for b in &besoins {
        classes.entry(b.enseignant).or_default().insert(b.classe);
        *charge.entry(b.enseignant).or_default() += b.minutes.max(0);
    }
    besoins.sort_by(|a, b| {
        charge[&b.enseignant]
            .cmp(&charge[&a.enseignant])
            .then(a.enseignant.cmp(&b.enseignant))
            .then(b.minutes.cmp(&a.minutes))
            .then(a.attribution.cmp(&b.attribution))
    });
    for b in &mut besoins {
        b.creneaux.sort_by_key(|c| (c.jour, c.debut, c.fin, c.id));
    }
    let mut plan = Plan::default();
    let mut plusieurs = true;
    loop {
        let mut avance = false;
        for b in besoins
            .iter_mut()
            .filter(|b| b.minutes > 0 && (classes[&b.enseignant].len() > 1) == plusieurs)
        {
            let choix = b
                .creneaux
                .iter()
                .filter(|c| c.duree() > 0 && c.duree() <= b.minutes)
                .filter(|c| {
                    libre(&prises, Ressource::Classe(b.classe), c)
                        && libre(&prises, Ressource::Enseignant(b.enseignant), c)
                        && b.salle
                            .is_none_or(|s| libre(&prises, Ressource::Salle(s), c))
                })
                .min_by_key(|c| {
                    (
                        b.deja_par_jour[c.jour.clamp(0, 7) as usize],
                        cours_par_jour
                            .get(&(b.classe, c.jour))
                            .copied()
                            .unwrap_or(0),
                        c.jour,
                        c.debut,
                    )
                })
                .copied();
            let Some(c) = choix else { continue };
            let mut prendre = |r| prises.entry(r).or_default().push((c.jour, c.debut, c.fin));
            prendre(Ressource::Classe(b.classe));
            prendre(Ressource::Enseignant(b.enseignant));
            if let Some(s) = b.salle {
                prendre(Ressource::Salle(s));
            }
            *cours_par_jour.entry((b.classe, c.jour)).or_default() += 1;
            b.deja_par_jour[c.jour.clamp(0, 7) as usize] += 1;
            b.minutes -= c.duree();
            plan.placements.push(Placement {
                attribution: b.attribution,
                creneau: c.id,
                jour: c.jour,
            });
            avance = true;
        }
        if !avance {
            if !plusieurs {
                break;
            }
            plusieurs = false;
        }
    }
    plan.manques = besoins
        .iter()
        .filter(|b| b.minutes > 0)
        .map(|b| Manque {
            attribution: b.attribution,
            minutes: b.minutes,
        })
        .collect();
    plan.manques.sort_by_key(|m| m.attribution);
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// Deux créneaux d'une heure (8 h, 9 h) du lundi au mercredi.
    fn grille() -> Vec<CreneauLibre> {
        let mut v = Vec::new();
        for jour in 1..=3 {
            for (i, debut) in [480, 540].into_iter().enumerate() {
                v.push(CreneauLibre {
                    id: u(100 + jour as u128 * 10 + i as u128),
                    jour,
                    debut,
                    fin: debut + 60,
                });
            }
        }
        v
    }

    fn besoin(attribution: u128, classe: u128, enseignant: u128, heures: i32) -> Besoin {
        Besoin {
            attribution: u(attribution),
            classe: u(classe),
            enseignant: u(enseignant),
            salle: None,
            minutes: heures * 60,
            creneaux: grille(),
            deja_par_jour: [0; 8],
        }
    }

    fn sans_conflit(plan: &Plan, besoins: &[Besoin], occupations: &[Occupation]) {
        let mut vus: Vec<(Ressource, i16, Uuid)> = Vec::new();
        for p in &plan.placements {
            let b = besoins
                .iter()
                .find(|b| b.attribution == p.attribution)
                .expect("besoin");
            for r in [
                Ressource::Classe(b.classe),
                Ressource::Enseignant(b.enseignant),
            ] {
                assert!(!vus.contains(&(r, p.jour, p.creneau)), "{r:?} deux fois");
                vus.push((r, p.jour, p.creneau));
                let c = b
                    .creneaux
                    .iter()
                    .find(|c| c.id == p.creneau)
                    .expect("créneau");
                assert!(occupations.iter().all(|o| o.ressource != r
                    || o.jour != c.jour
                    || o.fin <= c.debut
                    || c.fin <= o.debut));
            }
        }
    }

    #[test]
    fn tout_se_place_et_s_etale_sur_la_semaine() {
        let besoins = vec![besoin(1, 10, 20, 3), besoin(2, 10, 21, 2)];
        let plan = generer(besoins.clone(), &[]);
        assert!(plan.manques.is_empty());
        assert_eq!(plan.placements.len(), 5);
        sans_conflit(&plan, &besoins, &[]);
        // Les trois heures de la première matière tombent sur trois jours différents.
        let mut jours: Vec<i16> = plan
            .placements
            .iter()
            .filter(|p| p.attribution == u(1))
            .map(|p| p.jour)
            .collect();
        jours.sort();
        assert_eq!(jours, [1, 2, 3]);
        // Même entrée, même résultat.
        assert_eq!(generer(besoins, &[]), plan);
    }

    #[test]
    fn un_enseignant_n_est_pas_a_deux_endroits() {
        // Le même enseignant dans deux classes : 6 créneaux à se partager, 8 heures voulues.
        let besoins = vec![besoin(1, 10, 20, 4), besoin(2, 11, 20, 4)];
        let plan = generer(besoins.clone(), &[]);
        sans_conflit(&plan, &besoins, &[]);
        assert_eq!(plan.placements.len(), 6);
        assert_eq!(plan.manques.iter().map(|m| m.minutes).sum::<i32>(), 120);
    }

    /// Deux classes, chacune un maître (cinq matières) et la même prof d'EPS, dans six créneaux :
    /// si les maîtres se placent d'abord, il ne reste aux deux classes que le même créneau.
    #[test]
    fn les_specialistes_passent_avant_les_maitres() {
        let mut b = vec![besoin(90, 1, 30, 1), besoin(91, 2, 30, 1)];
        for i in 0..5 {
            b.push(besoin(10 + i, 1, 10, 1));
            b.push(besoin(20 + i, 2, 20, 1));
        }
        let plan = generer(b.clone(), &[]);
        assert_eq!(plan.placements.len(), 12, "{:?}", plan.manques);
        sans_conflit(&plan, &b, &[]);
    }

    #[test]
    fn indisponibilites_salles_et_durees() {
        // L'enseignant est pris le lundi ; la salle de la classe 11 est prise le mardi à 8 h.
        let occupations = [
            Occupation {
                ressource: Ressource::Enseignant(u(20)),
                jour: 1,
                debut: 0,
                fin: 1440,
            },
            Occupation {
                ressource: Ressource::Salle(u(50)),
                jour: 2,
                debut: 480,
                fin: 540,
            },
        ];
        let mut a = besoin(1, 10, 20, 6);
        a.minutes = 6 * 60;
        let mut b = besoin(2, 11, 21, 6);
        b.salle = Some(u(50));
        // Une demi-heure ne tient pas dans un créneau d'une heure : elle reste à placer.
        let mut c = besoin(3, 12, 22, 0);
        c.minutes = 30;
        let besoins = vec![a, b, c];
        let plan = generer(besoins.clone(), &occupations);
        sans_conflit(&plan, &besoins, &occupations);
        let compte = |a: u128| {
            plan.placements
                .iter()
                .filter(|p| p.attribution == u(a))
                .count()
        };
        assert_eq!((compte(1), compte(2), compte(3)), (4, 5, 0));
        assert_eq!(
            plan.manques,
            [
                Manque {
                    attribution: u(1),
                    minutes: 120
                },
                Manque {
                    attribution: u(2),
                    minutes: 60
                },
                Manque {
                    attribution: u(3),
                    minutes: 30
                },
            ]
        );
    }
}
