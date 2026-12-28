//! « Droits particuliers » (B36, D-095) : ce que chaque rôle peut faire dans l'école, en mots de
//! tous les jours, ce que l'école a changé au réglage habituel, et les fonctions qu'elle a
//! créées. Les règles sont dans `acces::particuliers`.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{ModeAcces, PorteeRole};
use domaine::jours::jour_en_lettres;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::classes::{Renvoi, enumerer, pluriel};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::affectations::CibleAffectation;
use crate::acces::droits::{self, Droits};
use crate::acces::fonctions::desactiver_fonction;
use crate::acces::particuliers::{self, Bilan, a_un_sens, detenus, habituels, peut_regler};
use crate::contexte::Contexte;

/// Voir l'histoire des droits (D81).
const HISTORIQUE: &str = "droits.historique_consulter";
const DIRECTEUR: &str = "directeur";
/// Les derniers changements montrés.
const CHANGEMENTS: usize = 10;

/// Chaque droit dans les mots de l'école : (code, groupe, phrase courte).
const DROITS: &[(&str, &str, &str)] = &[
    (
        "eleve.gerer",
        ELEVES,
        "Inscrire les élèves et tenir leurs fiches",
    ),
    (
        "repartition.gerer",
        ELEVES,
        "Répartir les élèves dans les classes",
    ),
    (
        "transfert.gerer",
        ELEVES,
        "Noter les départs et les arrivées (transferts)",
    ),
    (
        "eleve.fusionner_local",
        ELEVES,
        "Réunir deux fiches du même élève",
    ),
    (
        "compte_portail.gerer",
        ELEVES,
        "Relier les comptes des parents et des élèves",
    ),
    (
        "demande_portail.traiter",
        ELEVES,
        "Répondre aux demandes des parents",
    ),
    (
        "absence.saisir",
        APPEL,
        "Faire l'appel de toutes les classes",
    ),
    (
        "absence.saisir_siennes",
        APPEL,
        "Faire l'appel de ses classes",
    ),
    (
        "absence.justifier",
        APPEL,
        "Accepter ou refuser un justificatif",
    ),
    (
        "absence.justifier_hors_delai",
        APPEL,
        "Accepter un justificatif après le délai",
    ),
    ("dispense.gerer", APPEL, "Tenir les dispenses"),
    (
        "absence_enseignant.gerer",
        APPEL,
        "Noter les absences des enseignants",
    ),
    (
        "evaluation.gerer_toutes",
        NOTES,
        "Saisir les notes de toutes les classes",
    ),
    (
        "evaluation.gerer_siennes",
        NOTES,
        "Saisir les notes de ses classes",
    ),
    (
        "bulletin.apprecier_toutes",
        NOTES,
        "Écrire toutes les appréciations",
    ),
    (
        "bulletin.apprecier_siennes",
        NOTES,
        "Écrire les appréciations de ses classes",
    ),
    (
        "distinction.accorder",
        NOTES,
        "Accorder félicitations et tableaux d'honneur",
    ),
    ("periode.cloturer", NOTES, "Clôturer une période"),
    ("reouverture.ouvrir", NOTES, "Rouvrir une période clôturée"),
    ("reouverture.fermer", NOTES, "Refermer une période rouverte"),
    (
        "decision.gerer",
        NOTES,
        "Décider des passages en fin d'année",
    ),
    ("examen_blanc.gerer", NOTES, "Organiser les examens blancs"),
    (
        "examen_blanc.noter_siennes",
        NOTES,
        "Noter les épreuves blanches qu'il corrige",
    ),
    (
        "examen_national.saisir",
        NOTES,
        "Saisir les résultats des examens nationaux",
    ),
    (
        "paiement.encaisser",
        ARGENT,
        "Encaisser et remettre un reçu",
    ),
    ("paiement.annuler", ARGENT, "Annuler un paiement"),
    ("frais.gerer", ARGENT, "Régler les frais d'un élève"),
    ("reduction.accorder", ARGENT, "Accorder une réduction"),
    (
        "impaye.consulter",
        ARGENT,
        "Voir les comptes et les impayés",
    ),
    (
        "impaye.deroger",
        ARGENT,
        "Faire une exception pour un impayé",
    ),
    ("caisse.arreter", ARGENT, "Arrêter sa caisse"),
    ("caisse.valider", ARGENT, "Valider les caisses des autres"),
    (
        "finance.parametrer",
        ARGENT,
        "Fixer les frais, les tarifs et les échéances",
    ),
    ("incident.signaler", CONDUITE, "Signaler un incident"),
    (
        "discipline.consulter",
        CONDUITE,
        "Voir les incidents et les sanctions de l'école",
    ),
    (
        "discipline.consulter_siennes",
        CONDUITE,
        "Voir les sanctions de ses classes",
    ),
    (
        "discipline.archives_consulter",
        CONDUITE,
        "Voir la conduite des années passées",
    ),
    (
        "sanction.prononcer_mineure",
        CONDUITE,
        "Donner une sanction légère à tout élève",
    ),
    (
        "sanction.prononcer_mineure_siennes",
        CONDUITE,
        "Donner une sanction légère dans ses classes",
    ),
    (
        "sanction.prononcer_majeure",
        CONDUITE,
        "Donner un blâme ou une exclusion temporaire",
    ),
    (
        "sanction.prononcer_exclusion_definitive",
        CONDUITE,
        "Exclure définitivement",
    ),
    ("sanction.annuler", CONDUITE, "Annuler une sanction"),
    (
        "conseil_discipline.gerer",
        CONDUITE,
        "Tenir un conseil de discipline",
    ),
    (
        "note_conduite.saisir",
        CONDUITE,
        "Saisir les notes de conduite",
    ),
    (
        "note_conduite.saisir_siennes",
        CONDUITE,
        "Noter la conduite de la classe dont il est titulaire",
    ),
    (
        "emploi_du_temps.gerer",
        TEMPS,
        "Construire l'emploi du temps",
    ),
    (
        "emploi_du_temps.consulter",
        TEMPS,
        "Voir tous les emplois du temps",
    ),
    (
        "emploi_du_temps.consulter_siennes",
        TEMPS,
        "Voir son emploi du temps",
    ),
    (
        "seance.modifier",
        TEMPS,
        "Annuler, déplacer ou faire remplacer un cours",
    ),
    (
        "disponibilite.gerer",
        TEMPS,
        "Noter les indisponibilités des enseignants",
    ),
    (
        "disponibilite.declarer_siennes",
        TEMPS,
        "Déclarer ses indisponibilités",
    ),
    (
        "jour_sans_cours.gerer",
        TEMPS,
        "Déclarer les jours sans cours",
    ),
    (
        "message.envoyer",
        MESSAGES,
        "Écrire à tous les parents et au personnel",
    ),
    (
        "message.envoyer_siennes",
        MESSAGES,
        "Écrire aux parents de ses classes",
    ),
    (
        "communication.consulter",
        MESSAGES,
        "Suivre les messages envoyés",
    ),
    (
        "communication.parametrer",
        MESSAGES,
        "Régler les messages automatiques",
    ),
    ("annee.gerer", ECOLE, "Ouvrir et clôturer l'année scolaire"),
    (
        "calendrier.gerer",
        ECOLE,
        "Fixer les périodes et la notation",
    ),
    (
        "programme.gerer",
        ECOLE,
        "Fixer les matières et les coefficients",
    ),
    ("classe.gerer", ECOLE, "Tenir les classes et les salles"),
    (
        "ecole.situer",
        ECOLE,
        "Changer le nom et le lieu de l'école",
    ),
    (
        "discipline.parametrer",
        ECOLE,
        "Fixer les règles de conduite",
    ),
    (
        "enseignant.gerer",
        ACCES,
        "Tenir les fiches des enseignants",
    ),
    (
        "utilisateur.affecter",
        ACCES,
        "Donner les comptes et les rôles",
    ),
    (
        "permission.configurer",
        ACCES,
        "Régler les droits particuliers",
    ),
    (
        "droits.historique_consulter",
        ACCES,
        "Voir l'histoire des droits",
    ),
    (
        "appareil.gerer",
        ACCES,
        "Tenir les postes et les téléphones",
    ),
    (
        "conflit.consulter",
        ACCES,
        "Voir les désaccords avec le cloud",
    ),
    (
        "conflit.resoudre",
        ACCES,
        "Trancher les désaccords avec le cloud",
    ),
    ("portail.notes_consulter", PORTAIL, "Voir les notes"),
    ("portail.bulletins_consulter", PORTAIL, "Voir les bulletins"),
    (
        "portail.absences_consulter",
        PORTAIL,
        "Voir les absences et les retards",
    ),
    (
        "portail.emploi_du_temps_consulter",
        PORTAIL,
        "Voir l'emploi du temps",
    ),
    (
        "portail.discipline_consulter",
        PORTAIL,
        "Voir les sanctions",
    ),
    (
        "portail.examens_consulter",
        PORTAIL,
        "Voir les résultats des examens",
    ),
    (
        "portail.finances_consulter",
        PORTAIL,
        "Voir les frais et les paiements",
    ),
    (
        "portail.messages_consulter",
        PORTAIL,
        "Lire les messages de l'école",
    ),
    (
        "portail.demande_envoyer",
        PORTAIL,
        "Envoyer une demande à l'école",
    ),
];
const ELEVES: &str = "Élèves";
const APPEL: &str = "Appel";
const NOTES: &str = "Notes";
const ARGENT: &str = "Argent";
const CONDUITE: &str = "Conduite";
const TEMPS: &str = "Emploi du temps";
const MESSAGES: &str = "Messages";
const ECOLE: &str = "École";
const ACCES: &str = "Personnel et accès";
const PORTAIL: &str = "Sur le portail";
const AUTRES: &str = "Autres";
const GROUPES: [&str; 11] = [
    ELEVES, APPEL, NOTES, ARGENT, CONDUITE, TEMPS, MESSAGES, ECOLE, ACCES, PORTAIL, AUTRES,
];

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VueDroits {
    /// Le rôle ou la fonction ouverte ; vide : la liste.
    #[serde(default)]
    pub cible: Option<CibleAffectation>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteRole {
    /// Pour l'ouvrir (jamais montré).
    pub cible: CibleAffectation,
    pub libelle: String,
    pub detail: String,
    /// « 2 personnes » ; vide pour les parents et les élèves.
    pub personnes: Option<String>,
    /// « Réglage habituel », « 2 changements ».
    pub etat: String,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DroitVu {
    /// Pour l'envoyer (jamais montré).
    pub code: String,
    pub libelle: String,
    pub accorde: bool,
    /// Le réglage du pays ; vide pour une fonction.
    pub habituel: Option<bool>,
    /// Fixé par le pays : montré, jamais réglable.
    pub fixe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeDroits {
    pub titre: &'static str,
    pub droits: Vec<DroitVu>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FicheRole {
    pub cible: CibleAffectation,
    pub libelle: String,
    pub detail: String,
    pub fonction: bool,
    pub groupes: Vec<GroupeDroits>,
    /// Les droits réglables tels que lus : renvoyés pour ne rien écraser.
    pub avant: Vec<String>,
    /// Pourquoi on ne peut pas changer.
    pub bloque: Option<&'static str>,
    /// L'école s'est écartée du réglage habituel.
    pub ecart: bool,
    /// Ce qui arrive si l'on retire cette fonction.
    pub retirer: Option<String>,
}

/// Un rôle dont une fonction peut copier les droits.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Modele {
    pub role: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Changement {
    pub quand: String,
    pub qui: String,
    pub quoi: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranDroits {
    pub titre: &'static str,
    pub resume: String,
    pub roles: Vec<CarteRole>,
    pub fonctions: Vec<CarteRole>,
    pub modeles: Vec<Modele>,
    pub fiche: Option<FicheRole>,
    /// Vide si la personne ne peut pas voir l'histoire des droits.
    pub changements: Option<Vec<Changement>>,
    pub fait: Option<String>,
    pub ensuite: Option<Renvoi>,
}

fn detail_role(code: &str) -> &'static str {
    match code {
        "parent" => "Ce que les parents voient sur le portail",
        "eleve" => "Ce que les élèves voient sur le portail",
        c => super::personnel::detail_role(c),
    }
}

struct Noms {
    /// (libellé, droits) par rôle ou fonction active.
    cibles: BTreeMap<CibleAffectation, String>,
    permissions: BTreeMap<String, String>,
}

async fn noms(cx: &mut PgConnection, ctx: &Contexte) -> Result<Noms, Erreur> {
    let cibles = sqlx::query!(
        r#"SELECT code AS "code!", libelle AS "libelle!", false AS "fonction!" FROM role
            WHERE actif AND deleted_at IS NULL
            UNION ALL
           SELECT code, libelle, true FROM fonction
            WHERE ecole_id = $1 AND actif AND deleted_at IS NULL"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let cible = if l.fonction {
            CibleAffectation::Fonction(l.code)
        } else {
            CibleAffectation::Role(l.code)
        };
        (cible, l.libelle)
    })
    .collect();
    let permissions = sqlx::query!("SELECT code, libelle FROM permission WHERE deleted_at IS NULL")
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|p| {
            let court = DROITS.iter().find(|(c, ..)| *c == p.code);
            let libelle = court.map_or(p.libelle, |(_, _, l)| (*l).to_owned());
            (p.code, libelle)
        })
        .collect();
    Ok(Noms {
        cibles,
        permissions,
    })
}

/// Combien de personnes tiennent chaque rôle ou fonction aujourd'hui.
async fn tenants(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<BTreeMap<CibleAffectation, i64>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT r.code AS "role?", f.code AS "fonction?",
                  count(DISTINCT a.utilisateur_id) AS "nombre!"
             FROM affectation a
             JOIN utilisateur u ON u.id = a.utilisateur_id AND u.actif AND u.deleted_at IS NULL
             LEFT JOIN role r ON r.id = a.role_id
             LEFT JOIN fonction f ON f.id = a.fonction_id AND f.actif AND f.deleted_at IS NULL
            WHERE a.ecole_id = $1 AND a.actif AND a.deleted_at IS NULL
              AND a.date_debut <= current_date AND (a.date_fin IS NULL OR a.date_fin > current_date)
            GROUP BY r.code, f.code"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .filter_map(|l| {
        let cible = match (l.role, l.fonction) {
            (Some(r), _) => CibleAffectation::Role(r),
            (None, Some(f)) => CibleAffectation::Fonction(f),
            (None, None) => return None,
        };
        Some((cible, l.nombre))
    })
    .collect())
}

/// Les personnes qui n'auraient plus rien à faire dans l'application sans cette fonction.
async fn sans_autre_role(
    cx: &mut PgConnection,
    ctx: &Contexte,
    fonction: &str,
) -> Result<Vec<String>, Erreur> {
    Ok(sqlx::query!(
        r#"WITH tenu AS (
               SELECT a.utilisateur_id, a.role_id, f.code
                 FROM affectation a
                 LEFT JOIN fonction f ON f.id = a.fonction_id
                WHERE a.ecole_id = $1 AND a.actif AND a.deleted_at IS NULL
                  AND a.date_debut <= current_date
                  AND (a.date_fin IS NULL OR a.date_fin > current_date)
                  AND (a.role_id IS NOT NULL OR (f.actif AND f.deleted_at IS NULL))
           )
           SELECT u.nom, u.prenom FROM utilisateur u
            WHERE u.actif AND u.deleted_at IS NULL
              AND EXISTS (SELECT 1 FROM tenu t WHERE t.utilisateur_id = u.id AND t.code = $2)
              AND NOT EXISTS (SELECT 1 FROM tenu t WHERE t.utilisateur_id = u.id
                                 AND (t.role_id IS NOT NULL OR t.code <> $2))
            ORDER BY u.nom, u.prenom"#,
        ctx.ecole_id.0,
        fonction
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|u| nom_affiche(&u.nom, &u.prenom, None))
    .collect())
}

fn quelques(noms: &[String]) -> String {
    match noms.len() {
        0..=4 => enumerer(noms),
        n => format!("{} et {} autres", noms[..3].join(", "), n - 3),
    }
}

fn est_regle(d: &Droits, p: &str) -> bool {
    d.catalogue
        .permissions
        .get(p)
        .is_some_and(|p| !p.verrouillee)
}

/// Combien de droits l'école a changés par rapport au réglage du pays.
fn ecarts(d: &Droits, cible: &CibleAffectation) -> usize {
    let Some(h) = habituels(&d.catalogue, cible) else {
        return 0;
    };
    detenus(d, cible)
        .symmetric_difference(&h)
        .filter(|p| est_regle(d, p))
        .count()
}

fn fiche(d: &Droits, n: &Noms, cible: &CibleAffectation, retirer: Option<String>) -> FicheRole {
    let tient = detenus(d, cible);
    let h = habituels(&d.catalogue, cible);
    let mut par: BTreeMap<usize, Vec<(usize, DroitVu)>> = BTreeMap::new();
    for p in d.catalogue.permissions.values() {
        let accorde = tient.contains(&p.code);
        let habituel = h.as_ref().map(|h| h.contains(&p.code));
        // Montrer ce qui est tenu, ce qui l'est d'habitude, et ce qui servirait.
        let utile = !p.verrouillee && a_un_sens(cible, &p.code);
        // Le directeur tient aussi « ses classes » et le portail : du bruit, pour lui.
        if matches!(cible, CibleAffectation::Role(r) if r == DIRECTEUR) && !utile && !p.verrouillee
        {
            continue;
        }
        if p.portee != PorteeRole::Ecole || !(accorde || habituel == Some(true) || utile) {
            continue;
        }
        let rang = DROITS.iter().position(|(c, ..)| *c == p.code);
        let titre = rang.map_or(AUTRES, |i| DROITS[i].1);
        let groupe = GROUPES.iter().position(|g| *g == titre).unwrap_or(0);
        par.entry(groupe).or_default().push((
            rang.unwrap_or(usize::MAX),
            DroitVu {
                libelle: n.permissions.get(&p.code).cloned().unwrap_or_default(),
                code: p.code.clone(),
                accorde,
                habituel,
                fixe: p.verrouillee,
            },
        ));
    }
    let groupes = par
        .into_iter()
        .map(|(g, mut droits)| {
            droits.sort_by_key(|(rang, _)| *rang);
            GroupeDroits {
                titre: GROUPES[g],
                droits: droits.into_iter().map(|(_, d)| d).collect(),
            }
        })
        .collect();
    let bloque = match (cible, peut_regler(d, cible)) {
        (CibleAffectation::Role(r), _) if r == DIRECTEUR => {
            Some("Le directeur peut tout faire dans l'école : son rôle ne se règle pas.")
        }
        (_, Ok(())) => None,
        (CibleAffectation::Role(_), _) => {
            Some("C'est votre rôle : un autre responsable en règle les droits.")
        }
        (CibleAffectation::Fonction(_), _) => {
            Some("C'est votre fonction : un autre responsable en règle les droits.")
        }
    };
    let (detail, fonction) = match cible {
        CibleAffectation::Role(r) => (detail_role(r), false),
        CibleAffectation::Fonction(_) => ("Fonction créée par l'école", true),
    };
    FicheRole {
        libelle: n.cibles.get(cible).cloned().unwrap_or_default(),
        detail: detail.into(),
        fonction,
        groupes,
        avant: tient.into_iter().filter(|p| est_regle(d, p)).collect(),
        ecart: ecarts(d, cible) > 0,
        retirer: retirer.filter(|_| bloque.is_none()),
        bloque,
        cible: cible.clone(),
    }
}

/// Les derniers changements de droits, un par geste (D81).
async fn changements(
    cx: &mut PgConnection,
    ctx: &Contexte,
    n: &Noms,
) -> Result<Vec<Changement>, Erreur> {
    let lignes = sqlx::query!(
        r#"WITH gestes AS (
               SELECT date, auteur_id FROM historique_droit
                WHERE ecole_id = $1 AND deleted_at IS NULL
                GROUP BY date, auteur_id ORDER BY date DESC, auteur_id LIMIT $2
           )
           SELECT h.date, h.auteur_id, a.nom, a.prenom, h.table_nom, h.action,
                  h.avant->>'libelle' AS "ancien_nom?", l.v->>'libelle' AS "nouveau_nom?",
                  coalesce((l.v->>'actif')::boolean, true) AS "actif!",
                  coalesce((l.v->>'accordee')::boolean, true) AS "accordee!",
                  r.libelle AS "role?", f.libelle AS "fonction?", p.code AS "permission?",
                  EXISTS (SELECT 1 FROM role_permission rp WHERE rp.role_id = r.id
                             AND rp.permission_id = p.id AND rp.deleted_at IS NULL) AS "habituel!",
                  v.nom AS "nom_vise?", v.prenom AS "prenom_vise?"
             FROM gestes g
             JOIN historique_droit h ON h.date = g.date AND h.auteur_id = g.auteur_id
                                    AND h.ecole_id = $1
             JOIN utilisateur a ON a.id = h.auteur_id
             CROSS JOIN LATERAL (SELECT coalesce(h.apres, h.avant) AS v) l
             LEFT JOIN role r ON r.id = (l.v->>'role_id')::uuid
             LEFT JOIN fonction f ON f.id = coalesce((l.v->>'fonction_id')::uuid,
                                         CASE WHEN h.table_nom = 'fonction' THEN h.ligne_id END)
             LEFT JOIN permission p ON p.id = (l.v->>'permission_id')::uuid
             LEFT JOIN utilisateur v ON v.id = (l.v->>'utilisateur_id')::uuid
            ORDER BY h.date DESC, h.auteur_id, h.id"#,
        ctx.ecole_id.0,
        CHANGEMENTS as i64
    )
    .fetch_all(&mut *cx)
    .await?;

    #[derive(Default)]
    struct Geste {
        quand: String,
        qui: String,
        phrases: Vec<String>,
        creees: BTreeSet<String>,
        /// (rôle, fonction ou personne) → ajouts, retraits.
        droits: BTreeMap<String, (Vec<String>, Vec<String>)>,
    }
    let mut gestes: Vec<((time::OffsetDateTime, Uuid), Geste)> = Vec::new();
    for l in lignes {
        let cle = (l.date, l.auteur_id);
        if gestes.last().is_none_or(|(c, _)| *c != cle) {
            gestes.push((
                cle,
                Geste {
                    quand: jour_en_lettres(l.date.date()),
                    qui: nom_affiche(&l.nom, &l.prenom, None),
                    ..Default::default()
                },
            ));
        }
        let Some((_, g)) = gestes.last_mut() else {
            continue;
        };
        let cible = l.role.or(l.fonction).unwrap_or_default();
        let quoi = l.permission.and_then(|p| n.permissions.get(&p).cloned());
        let (de, ajoute, quoi) = match (l.table_nom.as_str(), l.action.as_str()) {
            ("fonction", "creation") => {
                let nom = l.nouveau_nom.unwrap_or_default();
                g.phrases.push(format!("Fonction « {nom} » créée"));
                g.creees.insert(cible);
                continue;
            }
            ("fonction", _) => {
                let (ancien, nom) = (
                    l.ancien_nom.unwrap_or_default(),
                    l.nouveau_nom.unwrap_or_default(),
                );
                g.phrases.push(if l.actif {
                    format!("« {ancien} » s'appelle maintenant « {nom} »")
                } else {
                    format!("Fonction « {nom} » retirée")
                });
                continue;
            }
            ("affectation", _) => {
                let qui = nom_affiche(
                    &l.nom_vise.unwrap_or_default(),
                    &l.prenom_vise.unwrap_or_default(),
                    None,
                );
                (qui, l.actif, Some(cible))
            }
            ("ajustement_permission", "suppression") => (cible, l.habituel, quoi),
            ("ajustement_permission", _) => (cible, l.accordee, quoi),
            (_, action) => (cible, action != "suppression", quoi),
        };
        let d = g.droits.entry(de).or_default();
        if ajoute { &mut d.0 } else { &mut d.1 }.extend(quoi);
    }
    let dire = |verbe: &str, l: &[String]| match l.len() {
        0 => None,
        1..=3 => Some(format!(
            "{verbe} {}",
            enumerer(&l.iter().map(|x| format!("« {x} »")).collect::<Vec<_>>())
        )),
        n => Some(format!("{verbe} {n} droits")),
    };
    Ok(gestes
        .into_iter()
        .map(|(_, mut g)| {
            for (de, (plus, moins)) in g.droits {
                // Les droits d'une fonction qui vient de naître vont avec elle.
                if g.creees.contains(&de) {
                    continue;
                }
                let quoi: Vec<String> = [dire("ajouté", &plus), dire("retiré", &moins)]
                    .into_iter()
                    .flatten()
                    .collect();
                g.phrases.push(format!("{de} : {}", quoi.join(" ; ")));
            }
            Changement {
                quand: g.quand,
                qui: g.qui,
                quoi: g.phrases,
            }
        })
        .collect())
}

#[derive(Default)]
struct Suite {
    fait: Option<String>,
    ensuite: Option<Renvoi>,
}

pub async fn ecran_droits(
    pool: &PgPool,
    ctx: &Contexte,
    v: &VueDroits,
) -> Result<EcranDroits, Erreur> {
    relire(pool, ctx, v.cible.as_ref(), Suite::default()).await
}

async fn relire(
    pool: &PgPool,
    ctx: &Contexte,
    ouverte: Option<&CibleAffectation>,
    suite: Suite,
) -> Result<EcranDroits, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(particuliers::CONFIGURER)?;
    let n = noms(&mut cx, ctx).await?;
    let tenants = tenants(&mut cx, ctx).await?;

    // Dans l'ordre du quotidien, puis ce que le pays ajouterait.
    let ordre = [
        DIRECTEUR,
        "censeur",
        "secretaire",
        "surveillant",
        "comptable",
        "enseignant",
        "administrateur",
        "parent",
        "eleve",
    ];
    let mut codes: Vec<&str> = d
        .catalogue
        .roles
        .values()
        .filter(|r| r.portee == PorteeRole::Ecole)
        .map(|r| r.code.as_str())
        .collect();
    codes.sort_by_key(|c| ordre.iter().position(|o| o == c).unwrap_or(ordre.len()));
    let compte = |c: &CibleAffectation| {
        Some(match tenants.get(c).copied().unwrap_or(0) {
            0 => "Personne pour l'instant".to_owned(),
            n => pluriel(n, "personne", "personnes"),
        })
    };
    let roles: Vec<CarteRole> = codes
        .iter()
        .map(|code| {
            let cible = CibleAffectation::Role((*code).into());
            let change = ecarts(&d, &cible);
            let affecte = d.catalogue.roles[*code].mode_acces == ModeAcces::Affectation;
            CarteRole {
                libelle: n.cibles.get(&cible).cloned().unwrap_or_default(),
                detail: detail_role(code).into(),
                personnes: if affecte { compte(&cible) } else { None },
                etat: if change > 0 {
                    pluriel(change as i64, "changement", "changements")
                } else {
                    "Réglage habituel".into()
                },
                ton: if change > 0 { "info" } else { "neutre" },
                cible,
            }
        })
        .collect();
    let mut fonctions: Vec<CarteRole> = d
        .situation
        .fonctions
        .keys()
        .map(|code| {
            let cible = CibleAffectation::Fonction(code.clone());
            let droits = detenus(&d, &cible).len();
            CarteRole {
                libelle: n.cibles.get(&cible).cloned().unwrap_or_default(),
                detail: "Fonction créée par l'école".into(),
                personnes: compte(&cible),
                etat: match droits {
                    0 => "Aucun droit".into(),
                    n => pluriel(n as i64, "droit", "droits"),
                },
                ton: if droits == 0 { "attention" } else { "neutre" },
                cible,
            }
        })
        .collect();
    fonctions.sort_by_cached_key(|f| domaine::texte::cle_de_comparaison(&f.libelle));

    let vue = match ouverte {
        Some(c) if n.cibles.contains_key(c) => {
            let retirer = match c {
                CibleAffectation::Fonction(f) => {
                    let seuls = sans_autre_role(&mut cx, ctx, f).await?;
                    Some(if seuls.is_empty() {
                        "Elle ne se donnera plus. Ce qui a été fait reste.".to_owned()
                    } else {
                        format!(
                            "Sans autre rôle, {} n'{} plus dans l'application : pensez à en redonner un.",
                            quelques(&seuls),
                            if seuls.len() > 1 {
                                "entreront"
                            } else {
                                "entrera"
                            }
                        )
                    })
                }
                CibleAffectation::Role(_) => None,
            };
            Some(fiche(&d, &n, c, retirer))
        }
        Some(CibleAffectation::Role(_)) => return Err(Erreur::Introuvable { entite: "rôle" }),
        Some(CibleAffectation::Fonction(_)) => {
            return Err(Erreur::Introuvable { entite: "fonction" });
        }
        None => None,
    };
    let changements = if ouverte.is_none() && d.permissions().contains(HISTORIQUE) {
        Some(changements(&mut cx, ctx, &n).await?)
    } else {
        None
    };
    let regles = roles.iter().filter(|r| r.ton == "info").count() as i64;
    Ok(EcranDroits {
        titre: "Droits particuliers",
        resume: match (regles, fonctions.len() as i64) {
            (0, 0) => "Réglage habituel pour tous".into(),
            (r, f) => [
                (r > 0).then(|| pluriel(r, "rôle changé", "rôles changés")),
                (f > 0).then(|| pluriel(f, "fonction de l'école", "fonctions de l'école")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        },
        modeles: codes
            .iter()
            .filter(|c| !["parent", "eleve", "enseignant"].contains(c))
            .map(|c| Modele {
                role: (*c).into(),
                libelle: n
                    .cibles
                    .get(&CibleAffectation::Role((*c).into()))
                    .cloned()
                    .unwrap_or_default(),
            })
            .collect(),
        roles,
        fonctions,
        fiche: vue,
        changements,
        fait: suite.fait,
        ensuite: suite.ensuite,
    })
}

fn dire(cible: &CibleAffectation, b: Bilan) -> Suite {
    let quoi: Vec<String> = [
        (b.ajoutes, "droit ajouté", "droits ajoutés"),
        (b.retires, "droit retiré", "droits retirés"),
    ]
    .into_iter()
    .filter(|(n, ..)| *n > 0)
    .map(|(n, un, plusieurs)| pluriel(n as i64, un, plusieurs))
    .collect();
    let portail = matches!(cible, CibleAffectation::Role(r) if r == "parent" || r == "eleve");
    Suite {
        fait: Some(if quoi.is_empty() {
            "Rien n'a changé.".into()
        } else if portail {
            format!(
                "{}. Le portail suivra à la prochaine synchronisation.",
                quoi.join(", ")
            )
        } else {
            format!(
                "{}. C'est pris en compte tout de suite ; les menus changent à la prochaine connexion.",
                quoi.join(", ")
            )
        }),
        ensuite: None,
    }
}

pub async fn regler(
    pool: &PgPool,
    ctx: &Contexte,
    cible: &CibleAffectation,
    avant: &[String],
    voulus: &[String],
) -> Result<EcranDroits, Erreur> {
    let b = particuliers::regler(pool, ctx, cible, avant, voulus).await?;
    relire(pool, ctx, None, dire(cible, b)).await
}

pub async fn remettre_habituel(
    pool: &PgPool,
    ctx: &Contexte,
    role: &str,
    avant: &[String],
) -> Result<EcranDroits, Erreur> {
    let b = particuliers::remettre_habituel(pool, ctx, role, avant).await?;
    relire(
        pool,
        ctx,
        None,
        dire(&CibleAffectation::Role(role.into()), b),
    )
    .await
}

/// Crée la fonction, puis l'ouvre pour régler ses droits.
pub async fn creer(
    pool: &PgPool,
    ctx: &Contexte,
    libelle: &str,
    modele: Option<&str>,
) -> Result<EcranDroits, Erreur> {
    let code = particuliers::creer(pool, ctx, libelle, modele).await?;
    let suite = Suite {
        fait: Some("La fonction est créée.".into()),
        ensuite: Some(Renvoi {
            phrase: "Cochez ce qu'elle permet, puis donnez-la à quelqu'un.".into(),
            ecran: "reglages.personnel",
            bouton: "Aller au personnel",
        }),
    };
    relire(pool, ctx, Some(&CibleAffectation::Fonction(code)), suite).await
}

pub async fn renommer(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
    avant: &str,
    libelle: &str,
) -> Result<EcranDroits, Erreur> {
    particuliers::renommer(pool, ctx, code, avant, libelle).await?;
    let suite = Suite {
        fait: Some("Le nom est changé.".into()),
        ensuite: None,
    };
    relire(
        pool,
        ctx,
        Some(&CibleAffectation::Fonction(code.into())),
        suite,
    )
    .await
}

pub async fn retirer(pool: &PgPool, ctx: &Contexte, code: &str) -> Result<EcranDroits, Erreur> {
    let seuls = sans_autre_role(&mut *pool.acquire().await?, ctx, code).await?;
    desactiver_fonction(pool, ctx, code).await?;
    let suite = Suite {
        fait: Some("La fonction est retirée.".into()),
        ensuite: (!seuls.is_empty()).then(|| Renvoi {
            phrase: format!(
                "{} {} plus de rôle (carte « Partis »).",
                quelques(&seuls),
                if seuls.len() > 1 { "n'ont" } else { "n'a" }
            ),
            ecran: "reglages.personnel",
            bouton: "Redonner un rôle",
        }),
    };
    relire(pool, ctx, None, suite).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un droit sans phrase s'afficherait avec le libellé technique du pays.
    #[test]
    fn chaque_droit_de_l_ecole_a_sa_phrase() {
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../../../../referentiels/permissions.json"))
                .expect("référentiel");
        let mut ecole: Vec<&str> = json["permissions"]
            .as_array()
            .expect("liste")
            .iter()
            .filter(|p| p["portee"] == "ecole")
            .map(|p| p["code"].as_str().expect("code"))
            .collect();
        let mut dits: Vec<&str> = DROITS.iter().map(|(c, ..)| *c).collect();
        ecole.sort_unstable();
        dits.sort_unstable();
        assert_eq!(ecole, dits);
        let phrases: BTreeSet<&str> = DROITS.iter().map(|(_, _, l)| *l).collect();
        assert_eq!(phrases.len(), DROITS.len(), "deux droits, la même phrase");
    }
}
