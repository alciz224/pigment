//! Proposition de répartition dans les classes (D96, D97 ; référence
//! `server/core/repartition.py`, `proposer_une_repartition` ; options du porteur du projet, D-019).
//!
//! Règle de base : **aucune classe ne dépasse sa part égale** (élèves déjà placés et à placer,
//! divisés par le nombre de classes, arrondi au-dessus) : les effectifs finissent égaux à un
//! près. Dans cette limite, les critères, dans l'ordre de priorité choisi par la direction,
//! choisissent la classe ; à égalité, la moins remplie, puis l'ordre des classes. Les élèves sont
//! pris par ordre alphabétique : sans critère, ils sont distribués « un par ci, un par là ».
//! L'alphabétique ne sert donc qu'en dernier. Une proposition n'écrit rien.
//!
//! [ADAPTATION] La référence prend toujours la classe la moins remplie d'abord : avec plusieurs
//! critères, ceux qui regroupent (âge, ancienne classe, fratrie) n'auraient presque jamais d'effet.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use crate::ErreurValeur;
use crate::enums::Sexe;
use crate::texte::cle_de_comparaison;

/// Un critère de répartition, après « les classes les moins remplies » et avant l'alphabétique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Critere {
    /// Autant de filles que de garçons dans chaque classe.
    FillesGarcons,
    /// Les redoublants répartis entre les classes.
    Redoublants,
    /// Les années de naissance mélangées.
    AgeMelanger,
    /// Les élèves nés la même année ensemble.
    AgeRegrouper,
    /// Les élèves d'une même classe de l'an passé répartis entre les classes.
    AncienneClasseMelanger,
    /// Les élèves d'une même classe de l'an passé gardés ensemble.
    AncienneClasseGarder,
    /// Frères et sœurs (un tuteur en commun) dans des classes différentes.
    FratrieSeparer,
    /// Frères et sœurs dans la même classe.
    FratrieRegrouper,
    /// Forts et faibles répartis entre les classes (niveau scolaire de l'an passé).
    NiveauMelanger,
    /// Classes de niveau : les élèves du même groupe de niveau ensemble.
    NiveauRegrouper,
}

impl Critere {
    pub const TOUS: &'static [Critere] = &[
        Critere::FillesGarcons,
        Critere::Redoublants,
        Critere::AgeMelanger,
        Critere::AgeRegrouper,
        Critere::AncienneClasseMelanger,
        Critere::AncienneClasseGarder,
        Critere::FratrieSeparer,
        Critere::FratrieRegrouper,
        Critere::NiveauMelanger,
        Critere::NiveauRegrouper,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Critere::FillesGarcons => "filles_garcons",
            Critere::Redoublants => "redoublants",
            Critere::AgeMelanger => "age_melanger",
            Critere::AgeRegrouper => "age_regrouper",
            Critere::AncienneClasseMelanger => "ancienne_classe_melanger",
            Critere::AncienneClasseGarder => "ancienne_classe_garder",
            Critere::FratrieSeparer => "fratrie_separer",
            Critere::FratrieRegrouper => "fratrie_regrouper",
            Critere::NiveauMelanger => "niveau_melanger",
            Critere::NiveauRegrouper => "niveau_regrouper",
        }
    }
}

impl std::str::FromStr for Critere {
    type Err = ErreurValeur;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Critere::TOUS
            .iter()
            .copied()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| ErreurValeur::NonAutorisee {
                champ: "critère de répartition",
                valeur: s.to_owned(),
            })
    }
}

/// Un choix imposé par la direction, appliqué avant tout critère.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub enum Contrainte {
    /// Cet élève (inscription) dans cette classe.
    Imposer { inscription: Uuid, classe: Uuid },
    /// Ces deux élèves dans la même classe.
    Ensemble(Uuid, Uuid),
    /// Ces deux élèves jamais dans la même classe.
    Separer(Uuid, Uuid),
}

/// Ce qu'il faut savoir d'un élève pour le répartir (ou d'un élève déjà dans une classe).
#[derive(Debug, Clone)]
pub struct EleveARepartir {
    pub inscription: Uuid,
    pub nom: String,
    pub prenom: String,
    pub sexe: Sexe,
    pub annee_naissance: Option<i32>,
    pub redoublant: bool,
    /// Classe de l'année précédente dans l'école.
    pub ancienne_classe: Option<Uuid>,
    /// Tuteurs de l'élève cette année : un tuteur en commun = frères et sœurs.
    pub tuteurs: Vec<Uuid>,
    /// Groupe de niveau (0 faible, 1 moyen, 2 fort) d'après la dernière décision de fin
    /// d'année dans l'école (`evaluation::groupe_de_niveau`) ; vide : le critère ne joue pas.
    pub niveau_scolaire: Option<u8>,
}

/// Une classe ouverte à la proposition, avec les élèves qui y sont déjà.
#[derive(Debug, Clone)]
pub struct ClasseDisponible {
    pub id: Uuid,
    pub presents: Vec<EleveARepartir>,
}

/// Pourquoi un élève n'a pas de place dans la proposition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Raison {
    /// Toutes les classes possibles ont atteint l'effectif maximum.
    PlusDePlace,
    /// Toutes les classes qui ont de la place contiennent un élève dont il doit être séparé.
    SeparationImpossible,
    /// Deux choix imposés se contredisent (classes différentes pour des élèves « ensemble »,
    /// ou une classe qui n'est pas dans la proposition).
    ChoixContradictoires,
}

impl Raison {
    pub fn code(self) -> &'static str {
        match self {
            Raison::PlusDePlace => "PLUS_DE_PLACE",
            Raison::SeparationImpossible => "SEPARATION_IMPOSSIBLE",
            Raison::ChoixContradictoires => "CHOIX_CONTRADICTOIRES",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proposition {
    /// (inscription, classe), dans l'ordre où les élèves ont été placés.
    pub affectations: Vec<(Uuid, Uuid)>,
    pub non_places: Vec<(Uuid, Raison)>,
}

/// Le coût, pour un critère, de mettre cet élève avec ceux de la classe : plus petit = mieux.
fn cout(critere: Critere, e: &EleveARepartir, classe: &[&EleveARepartir]) -> i64 {
    let compter = |f: &dyn Fn(&EleveARepartir) -> bool| {
        i64::try_from(classe.iter().filter(|a| f(a)).count()).unwrap_or(i64::MAX)
    };
    let meme_annee =
        |a: &EleveARepartir| e.annee_naissance.is_some() && a.annee_naissance == e.annee_naissance;
    let meme_classe =
        |a: &EleveARepartir| e.ancienne_classe.is_some() && a.ancienne_classe == e.ancienne_classe;
    let fratrie = |a: &EleveARepartir| a.tuteurs.iter().any(|t| e.tuteurs.contains(t));
    let meme_niveau =
        |a: &EleveARepartir| e.niveau_scolaire.is_some() && a.niveau_scolaire == e.niveau_scolaire;
    match critere {
        Critere::FillesGarcons => compter(&|a| a.sexe == e.sexe),
        Critere::Redoublants if e.redoublant => compter(&|a| a.redoublant),
        Critere::Redoublants => 0,
        Critere::AgeMelanger => compter(&meme_annee),
        Critere::AgeRegrouper => -compter(&meme_annee),
        Critere::AncienneClasseMelanger => compter(&meme_classe),
        Critere::AncienneClasseGarder => -compter(&meme_classe),
        Critere::FratrieSeparer => compter(&fratrie),
        Critere::FratrieRegrouper => -compter(&fratrie),
        Critere::NiveauMelanger => compter(&meme_niveau),
        Critere::NiveauRegrouper => -compter(&meme_niveau),
    }
}

/// Groupes « ensemble » : chaque élève pointe vers le représentant de son groupe.
fn racine(parents: &mut BTreeMap<Uuid, Uuid>, x: Uuid) -> Uuid {
    let p = parents.get(&x).copied().unwrap_or(x);
    if p == x {
        return x;
    }
    let r = racine(parents, p);
    parents.insert(x, r);
    r
}

/// Propose une classe à chaque élève (voir le module). `effectif_max` : limite facultative,
/// la même pour chaque classe. Les classes sont départagées en dernier par leur ordre reçu.
pub fn proposer(
    eleves: &[EleveARepartir],
    classes: &[ClasseDisponible],
    criteres: &[Critere],
    contraintes: &[Contrainte],
    effectif_max: Option<usize>,
) -> Proposition {
    let mut proposition = Proposition::default();
    if classes.is_empty() {
        proposition.non_places = eleves
            .iter()
            .map(|e| (e.inscription, Raison::PlusDePlace))
            .collect();
        return proposition;
    }
    let connus: BTreeSet<Uuid> = eleves.iter().map(|e| e.inscription).collect();

    // Groupes « ensemble » (seulement entre élèves à répartir).
    let mut parents: BTreeMap<Uuid, Uuid> = BTreeMap::new();
    for c in contraintes {
        if let Contrainte::Ensemble(a, b) = *c
            && connus.contains(&a)
            && connus.contains(&b)
        {
            let (ra, rb) = (racine(&mut parents, a), racine(&mut parents, b));
            if ra != rb {
                parents.insert(ra.max(rb), ra.min(rb));
            }
        }
    }
    let separer: BTreeSet<(Uuid, Uuid)> = contraintes
        .iter()
        .filter_map(|c| match *c {
            Contrainte::Separer(a, b) => Some((a.min(b), a.max(b))),
            _ => None,
        })
        .collect();
    let index_classe: BTreeMap<Uuid, usize> =
        classes.iter().enumerate().map(|(i, c)| (c.id, i)).collect();

    // Les élèves, par ordre alphabétique ; regroupés par groupe « ensemble ».
    let mut ordonnes: Vec<&EleveARepartir> = eleves.iter().collect();
    ordonnes.sort_by_key(|e| {
        (
            cle_de_comparaison(&e.nom),
            cle_de_comparaison(&e.prenom),
            e.inscription,
        )
    });
    let mut groupes: Vec<(Uuid, Vec<&EleveARepartir>)> = Vec::new();
    for e in ordonnes {
        let r = racine(&mut parents, e.inscription);
        match groupes.iter_mut().find(|(g, _)| *g == r) {
            Some((_, membres)) => membres.push(e),
            None => groupes.push((r, vec![e])),
        }
    }

    // Classe imposée de chaque groupe ; deux classes différentes = contradiction.
    let mut imposees: BTreeMap<Uuid, Result<usize, ()>> = BTreeMap::new();
    for c in contraintes {
        if let Contrainte::Imposer {
            inscription,
            classe,
        } = *c
            && connus.contains(&inscription)
        {
            let r = racine(&mut parents, inscription);
            let voulue = index_classe.get(&classe).copied().ok_or(());
            let entree = imposees.entry(r).or_insert(voulue);
            if *entree != voulue {
                *entree = Err(());
            }
        }
    }
    // Les groupes imposés d'abord, puis les autres, chacun dans l'ordre alphabétique.
    groupes.sort_by_key(|(r, _)| !imposees.contains_key(r));

    let mut contenu: Vec<Vec<&EleveARepartir>> = classes
        .iter()
        .map(|c| c.presents.iter().collect())
        .collect();
    let total = contenu.iter().map(Vec::len).sum::<usize>() + eleves.len();
    let part_egale = total.div_ceil(classes.len());
    // Combien de classes peuvent atteindre la part égale : les autres s'arrêtent juste avant,
    // sinon on finirait à 13, 13, 13 et 11.
    let pleines_permises = total.saturating_sub(classes.len() * part_egale.saturating_sub(1));
    for (r, membres) in groupes {
        let refuser = |proposition: &mut Proposition, raison| {
            proposition
                .non_places
                .extend(membres.iter().map(|m| (m.inscription, raison)));
        };
        let a_de_la_place =
            |i: usize| effectif_max.is_none_or(|m| contenu[i].len() + membres.len() <= m);
        let interdite = |i: usize| {
            contenu[i].iter().any(|a| {
                membres.iter().any(|m| {
                    separer.contains(&(
                        a.inscription.min(m.inscription),
                        a.inscription.max(m.inscription),
                    ))
                })
            }) || membres.iter().enumerate().any(|(k, m)| {
                membres[k + 1..].iter().any(|n| {
                    separer.contains(&(
                        m.inscription.min(n.inscription),
                        m.inscription.max(n.inscription),
                    ))
                })
            })
        };
        let possibles: Vec<usize> = match imposees.get(&r) {
            Some(Err(())) => {
                refuser(&mut proposition, Raison::ChoixContradictoires);
                continue;
            }
            Some(Ok(i)) => vec![*i],
            None => (0..classes.len()).collect(),
        };
        let avec_place: Vec<usize> = possibles
            .iter()
            .copied()
            .filter(|&i| a_de_la_place(i))
            .collect();
        let permises: Vec<usize> = avec_place
            .iter()
            .copied()
            .filter(|&i| !interdite(i))
            .collect();
        // Dans la part égale si possible (un groupe « ensemble » peut la dépasser).
        let pleines = contenu.iter().filter(|c| c.len() >= part_egale).count();
        let dans_la_part: Vec<usize> = permises
            .iter()
            .copied()
            .filter(|&i| {
                let apres = contenu[i].len() + membres.len();
                apres < part_egale || (apres == part_egale && pleines < pleines_permises)
            })
            .collect();
        let candidates = if dans_la_part.is_empty() {
            &permises
        } else {
            &dans_la_part
        };
        let Some(choisie) = candidates.iter().copied().min_by_key(|&i| {
            let couts: Vec<i64> = criteres
                .iter()
                .map(|&c| membres.iter().map(|m| cout(c, m, &contenu[i])).sum())
                .collect();
            (couts, contenu[i].len(), i)
        }) else {
            let raison = if avec_place.is_empty() {
                Raison::PlusDePlace
            } else {
                Raison::SeparationImpossible
            };
            refuser(&mut proposition, raison);
            continue;
        };
        for m in &membres {
            proposition
                .affectations
                .push((m.inscription, classes[choisie].id));
        }
        contenu[choisie].extend(membres);
    }
    proposition
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn eleve(n: u128, nom: &str, sexe: Sexe) -> EleveARepartir {
        EleveARepartir {
            inscription: id(n),
            nom: nom.into(),
            prenom: "X".into(),
            sexe,
            annee_naissance: None,
            redoublant: false,
            ancienne_classe: None,
            tuteurs: Vec::new(),
            niveau_scolaire: None,
        }
    }

    fn classes(n: u128) -> Vec<ClasseDisponible> {
        (1..=n)
            .map(|k| ClasseDisponible {
                id: id(1000 + k),
                presents: Vec::new(),
            })
            .collect()
    }

    /// La classe (1, 2, 3…) proposée à chaque élève, dans l'ordre des élèves donnés.
    fn classe_de(p: &Proposition, eleves: &[EleveARepartir]) -> Vec<u128> {
        eleves
            .iter()
            .map(|e| {
                p.affectations
                    .iter()
                    .find(|(i, _)| *i == e.inscription)
                    .map_or(0, |(_, c)| c.as_u128() - 1000)
            })
            .collect()
    }

    use Sexe::{Feminin as F, Masculin as M};

    #[test]
    fn alphabetique_un_par_ci_un_par_la() {
        // Donnés dans le désordre ; distribués comme des cartes, par ordre alphabétique.
        let e = [
            eleve(4, "Diallo", M),
            eleve(1, "Bah", M),
            eleve(5, "Sow", M),
            eleve(2, "Barry", M),
            eleve(3, "Camara", M),
        ];
        let p = proposer(&e, &classes(3), &[], &[], None);
        // Bah 1, Barry 2, Camara 3, Diallo 1, Sow 2.
        assert_eq!(classe_de(&p, &e), [1, 1, 2, 2, 3]);
        assert!(p.non_places.is_empty());
    }

    #[test]
    fn filles_et_garcons_equilibres() {
        // Par ordre alphabétique : F F F M M M. Sans critère, la classe 1 aurait F, F, M.
        let e = [
            eleve(1, "A", F),
            eleve(2, "B", F),
            eleve(3, "C", F),
            eleve(4, "D", M),
            eleve(5, "E", M),
            eleve(6, "F", M),
        ];
        let sans = proposer(&e, &classes(2), &[], &[], None);
        assert_eq!(classe_de(&sans, &e), [1, 2, 1, 2, 1, 2]);
        let avec = proposer(&e, &classes(2), &[Critere::FillesGarcons], &[], None);
        let c = classe_de(&avec, &e);
        for classe in [1, 2] {
            let filles = (0..3).filter(|&k| c[k] == classe).count();
            let garcons = (3..6).filter(|&k| c[k] == classe).count();
            assert!(filles.abs_diff(garcons) <= 1, "{c:?}");
        }
    }

    #[test]
    fn redoublants_repartis_et_priorite_respectee() {
        let mut e: Vec<EleveARepartir> = ["A", "B", "C", "D"]
            .iter()
            .zip(1..)
            .map(|(n, k)| eleve(k, n, F))
            .collect();
        e[0].redoublant = true;
        e[2].redoublant = true;
        // Sans critère, A et C (redoublants) iraient ensemble en classe 1.
        assert_eq!(
            classe_de(&proposer(&e, &classes(2), &[], &[], None), &e),
            [1, 2, 1, 2]
        );
        let p = proposer(&e, &classes(2), &[Critere::Redoublants], &[], None);
        assert_ne!(classe_de(&p, &e)[0], classe_de(&p, &e)[2]);
        // Deux critères contraires : le premier l'emporte.
        let mut g = e.clone();
        g[2].annee_naissance = Some(2015);
        g[0].annee_naissance = Some(2015);
        let regrouper_d_abord = proposer(
            &g,
            &classes(2),
            &[Critere::AgeRegrouper, Critere::Redoublants],
            &[],
            None,
        );
        let c = classe_de(&regrouper_d_abord, &g);
        assert_eq!(c[0], c[2]);
        let redoublants_d_abord = proposer(
            &g,
            &classes(2),
            &[Critere::Redoublants, Critere::AgeRegrouper],
            &[],
            None,
        );
        let c = classe_de(&redoublants_d_abord, &g);
        assert_ne!(c[0], c[2]);
    }

    #[test]
    fn age_ancienne_classe_et_fratrie() {
        let mut e: Vec<EleveARepartir> = ["A", "B", "C", "D"]
            .iter()
            .zip(1..)
            .map(|(n, k)| eleve(k, n, F))
            .collect();
        // Sans critère : A 1, B 2, C 1, D 2.
        for (k, annee) in [2015, 2015, 2016, 2016].into_iter().enumerate() {
            e[k].annee_naissance = Some(annee);
        }
        let c = classe_de(
            &proposer(&e, &classes(2), &[Critere::AgeRegrouper], &[], None),
            &e,
        );
        assert_eq!(c, [1, 1, 2, 2]);
        for (k, annee) in [2015, 2016, 2015, 2016].into_iter().enumerate() {
            e[k].annee_naissance = Some(annee);
        }
        let c = classe_de(
            &proposer(&e, &classes(2), &[Critere::AgeMelanger], &[], None),
            &e,
        );
        assert_ne!(c[0], c[2]);

        let mut f = e.clone();
        for x in &mut f {
            x.annee_naissance = None;
        }
        f[0].ancienne_classe = Some(id(77));
        f[2].ancienne_classe = Some(id(77));
        let c = classe_de(
            &proposer(
                &f,
                &classes(2),
                &[Critere::AncienneClasseMelanger],
                &[],
                None,
            ),
            &f,
        );
        assert_ne!(c[0], c[2]);
        f[2].ancienne_classe = None;
        f[1].ancienne_classe = Some(id(77));
        let c = classe_de(
            &proposer(&f, &classes(2), &[Critere::AncienneClasseGarder], &[], None),
            &f,
        );
        assert_eq!(c, [1, 1, 2, 2]);

        let mut s = e.clone();
        for x in &mut s {
            x.annee_naissance = None;
        }
        s[0].tuteurs = vec![id(500)];
        s[2].tuteurs = vec![id(500)];
        let c = classe_de(
            &proposer(&s, &classes(2), &[Critere::FratrieSeparer], &[], None),
            &s,
        );
        assert_ne!(c[0], c[2]);
        s[1].tuteurs = vec![id(500)];
        s[2].tuteurs = vec![];
        let c = classe_de(
            &proposer(&s, &classes(2), &[Critere::FratrieRegrouper], &[], None),
            &s,
        );
        assert_eq!(c, [1, 1, 2, 2]);
    }

    #[test]
    fn choix_imposes() {
        let e: Vec<EleveARepartir> = ["A", "B", "C", "D"]
            .iter()
            .zip(1..)
            .map(|(n, k)| eleve(k, n, M))
            .collect();
        let cl = classes(2);
        let imposer = Contrainte::Imposer {
            inscription: id(4),
            classe: id(1001),
        };
        let p = proposer(
            &e,
            &cl,
            &[],
            &[imposer, Contrainte::Ensemble(id(1), id(2))],
            None,
        );
        let c = classe_de(&p, &e);
        assert_eq!(c[3], 1);
        assert_eq!(c[0], c[1]);
        // A et B ensemble ne tiennent plus dans la part égale de la classe 1 (D y est) : classe 2.
        assert_eq!(c[0], 2);

        let p = proposer(&e, &cl, &[], &[Contrainte::Separer(id(1), id(3))], None);
        let c = classe_de(&p, &e);
        assert_ne!(c[0], c[2]);

        let contradiction = [
            Contrainte::Ensemble(id(1), id(2)),
            Contrainte::Imposer {
                inscription: id(1),
                classe: id(1001),
            },
            Contrainte::Imposer {
                inscription: id(2),
                classe: id(1002),
            },
        ];
        let p = proposer(&e, &cl, &[], &contradiction, None);
        assert_eq!(
            p.non_places,
            [
                (id(1), Raison::ChoixContradictoires),
                (id(2), Raison::ChoixContradictoires)
            ]
        );
        let ailleurs = Contrainte::Imposer {
            inscription: id(3),
            classe: id(9),
        };
        let p = proposer(&e, &cl, &[], &[ailleurs], None);
        assert_eq!(p.non_places, [(id(3), Raison::ChoixContradictoires)]);
        // Ensemble mais aussi séparés : impossible.
        let p = proposer(
            &e,
            &cl,
            &[],
            &[
                Contrainte::Ensemble(id(1), id(2)),
                Contrainte::Separer(id(2), id(1)),
            ],
            None,
        );
        assert_eq!(p.non_places.len(), 2);
        assert_eq!(p.non_places[0].1, Raison::SeparationImpossible);
    }

    #[test]
    fn effectif_maximum_et_eleves_deja_places() {
        let e: Vec<EleveARepartir> = ["A", "B", "C", "D", "E"]
            .iter()
            .zip(1..)
            .map(|(n, k)| eleve(k, n, M))
            .collect();
        let p = proposer(&e, &classes(2), &[], &[], Some(2));
        assert_eq!(p.affectations.len(), 4);
        assert_eq!(p.non_places, [(id(5), Raison::PlusDePlace)]);

        // Classe 1 déjà à 2 élèves (deux filles) : les nouveaux vont d'abord en classe 2.
        let mut cl = classes(2);
        cl[0].presents = vec![eleve(90, "Y", F), eleve(91, "Z", F)];
        let g = [eleve(1, "A", F), eleve(2, "B", F), eleve(3, "C", M)];
        let p = proposer(&g, &cl, &[Critere::FillesGarcons], &[], None);
        // Part égale 3. A et B vont en 2 (moins de filles) ; C, garçon : égalité, effectifs 2-2 → 1.
        assert_eq!(classe_de(&p, &g), [2, 2, 1]);

        // Tout le monde séparé de Y, seule classe libre = 1 : impossible.
        let p = proposer(
            &[eleve(1, "A", M)],
            &cl[..1],
            &[],
            &[Contrainte::Separer(id(1), id(90))],
            None,
        );
        assert_eq!(p.non_places, [(id(1), Raison::SeparationImpossible)]);
        assert_eq!(proposer(&g, &[], &[], &[], None).non_places.len(), 3);
    }

    #[test]
    fn effectifs_egaux_a_un_pres_quels_que_soient_les_criteres() {
        // Pseudo-hasard fixe : 47 élèves aux attributs variés, 4 classes dont une déjà entamée.
        let mut graine: u64 = 7;
        let mut tirer = |n: u64| {
            graine = graine
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (graine >> 33) % n
        };
        let e: Vec<EleveARepartir> = (0..47u128)
            .map(|k| EleveARepartir {
                inscription: id(k + 1),
                nom: format!("N{}", tirer(20)),
                prenom: format!("P{}", tirer(20)),
                sexe: if tirer(2) == 0 { F } else { M },
                annee_naissance: (tirer(4) > 0)
                    .then(|| 2013 + i32::try_from(tirer(3)).unwrap_or(0)),
                redoublant: tirer(5) == 0,
                ancienne_classe: (tirer(3) > 0).then(|| id(800 + u128::from(tirer(3)))),
                tuteurs: vec![id(600 + u128::from(tirer(30)))],
                niveau_scolaire: (tirer(4) > 0).then(|| u8::try_from(tirer(3)).unwrap_or(0)),
            })
            .collect();
        for n in 2..=6 {
            let mut cl = classes(n);
            cl[1].presents = vec![eleve(900, "Y", F), eleve(901, "Z", M), eleve(902, "W", F)];
            verifier_tailles(&e, &cl);
        }
    }

    fn verifier_tailles(e: &[EleveARepartir], cl: &[ClasseDisponible]) {
        let jeux: [&[Critere]; 3] = [
            &[],
            &[
                Critere::FillesGarcons,
                Critere::Redoublants,
                Critere::AgeMelanger,
            ],
            &[
                Critere::AgeRegrouper,
                Critere::AncienneClasseGarder,
                Critere::FratrieRegrouper,
            ],
        ];
        for criteres in jeux {
            let p = proposer(e, cl, criteres, &[], None);
            assert!(p.non_places.is_empty());
            let mut tailles = vec![0usize; cl.len()];
            tailles[1] = 3;
            for (_, c) in &p.affectations {
                tailles[usize::try_from(c.as_u128() - 1001).unwrap_or(0)] += 1;
            }
            let (min, max) = (tailles.iter().min(), tailles.iter().max());
            assert!(
                max.zip(min).is_some_and(|(a, b)| a - b <= 1),
                "{criteres:?} : {tailles:?}"
            );
        }
    }

    #[test]
    fn critere_texte() {
        for c in Critere::TOUS {
            assert_eq!(c.as_str().parse::<Critere>().expect("relu"), *c);
        }
        assert!("hasard".parse::<Critere>().is_err());
    }

    #[test]
    fn niveau_scolaire() {
        // Deux forts, deux faibles, un sans décision ; deux classes.
        let mut e: Vec<_> = (1..=5)
            .map(|n| eleve(n, &format!("E{n}"), Sexe::Feminin))
            .collect();
        for (k, g) in [(0, 2), (1, 2), (2, 0), (3, 0)] {
            e[k].niveau_scolaire = Some(g);
        }
        let p = proposer(&e, &classes(2), &[Critere::NiveauMelanger], &[], None);
        let c = classe_de(&p, &e);
        assert_ne!(c[0], c[1]);
        assert_ne!(c[2], c[3]);
        let p = proposer(&e, &classes(2), &[Critere::NiveauRegrouper], &[], None);
        let c = classe_de(&p, &e);
        assert_eq!(c[0], c[1]);
        assert_eq!(c[2], c[3]);
        assert_ne!(c[0], c[2]);
        assert_eq!(
            "niveau_regrouper".parse::<Critere>().ok(),
            Some(Critere::NiveauRegrouper)
        );
    }
}
