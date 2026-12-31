//! « Comptes des parents » (B52, D-113) : qui, dans les familles, peut suivre un élève en ligne.
//! La personne crée son compte elle-même ; l'école le relie à sa fiche après l'avoir vue
//! (D77, D84). En secours, l'école ouvre le compte et remet un code. Un parent ne voit que les
//! enfants que l'école lui a ouverts (D75). Tout le texte vient d'ici ; l'écran n'affiche rien
//! de technique.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{FormeRattachement, LienTutelle, StatutRattachement};
use domaine::id::{
    AnneeScolaireId, ClasseId, EcoleId, EleveId, InscriptionId, TuteurId, UtilisateurId,
};
use domaine::portail::{CompteDeFamille, peut_remettre_un_code};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::classes::Renvoi;
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::personnel::code_lisible;
use super::suivi_envois::Pastille;
use super::{lien_texte, nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::acces::personnel::CodeRemis;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::dessin::{Dessin, dessiner};
use crate::portail::rattachement::{self as r, DemandeRattachement, FicheCompte};
use crate::scolarite::tuteurs::regler_acces_portail;

const GERER: &str = "compte_portail.gerer";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cote {
    #[default]
    Parents,
    Eleves,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeCompte {
    #[default]
    Tous,
    AvecCompte,
    SansCompte,
    /// Le cloud n'a pas encore répondu.
    EnAttente,
    /// Le cloud a refusé le code.
    ARecommencer,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueComptes {
    pub cote: Option<Cote>,
    pub groupe: Option<GroupeCompte>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    /// Les parents d'un seul élève, ou lui-même (ouvert depuis sa fiche).
    pub inscription: Option<InscriptionId>,
    pub page: Option<usize>,
    /// La fiche ouverte dans la fenêtre.
    pub fiche: Option<FicheCompte>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OngletCompte {
    pub onglet: Cote,
    pub libelle: &'static str,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteCompte {
    pub groupe: GroupeCompte,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Un enfant du parent, cette année.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EnfantDuCompte {
    pub inscription: InscriptionId,
    pub tuteur: TuteurId,
    pub nom_affiche: String,
    /// « CM2 A · mère, contact principal ».
    pub detail: String,
    /// L'école lui a ouvert le portail pour cet enfant (D75).
    pub visible: bool,
}

/// Le compte d'une personne de l'école, qui peut être ce parent.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PersonnelConnu {
    pub compte: UtilisateurId,
    /// « DIALLO Oumou · Enseignant · 622 00 02 11 ».
    pub nom: String,
    /// Pourquoi on y pense : « Même numéro de téléphone. »
    pub pourquoi: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneCompte {
    pub fiche: FicheCompte,
    pub nom_affiche: String,
    /// « 622 00 02 11 » pour un parent, « CM2 A · 2026-0042 » pour un élève.
    pub detail: String,
    /// « BAH Mariama (CM2 A), BAH Ibrahima (6ème B) ».
    pub enfants_texte: Option<String>,
    pub enfants: Vec<EnfantDuCompte>,
    pub etat: Pastille,
    /// Ce qu'il faut savoir du compte, une phrase par ligne.
    pub savoir: Vec<String>,
    /// Un défaut à corriger : le compte est là, mais ne montre rien.
    pub attention: Option<String>,
    /// Relier un compte, ou en ouvrir un.
    pub relier: bool,
    pub personnel: Vec<PersonnelConnu>,
    pub nouveau_code: bool,
    /// Le bouton qui défait : « Détacher ce compte », « Annuler la demande ».
    pub detacher: Option<Detacher>,
    /// Le refus du cloud peut quitter la liste.
    pub classer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Detacher {
    pub bouton: &'static str,
    /// Ce qui va se passer, avant de confirmer.
    pub question: String,
}

/// Le code à remettre, montré une seule fois, et de quoi l'imprimer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RemiseCompte {
    pub nom_affiche: String,
    pub identifiant: String,
    pub code: String,
    pub phrase: String,
    pub papier: PapierCompte,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PapierCompte {
    pub ecole: String,
    pub titre: &'static str,
    /// « Pour suivre : BAH Mariama (CM2 A) ».
    pub pour: Option<String>,
    /// Où aller ; rien tant que l'école n'est pas reliée au cloud (D-114, point 6).
    pub portail: Option<AdressePortail>,
    pub etapes: Vec<String>,
    pub garde: &'static str,
    pub remis: String,
}

/// Le portail, sur le papier : à taper, ou à scanner.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AdressePortail {
    /// « familles.exemple.gn », comme on la tape.
    pub adresse: String,
    /// L'adresse et le nom de connexion, jamais le code : la feuille perdue ne suffit pas à
    /// entrer d'un geste, et rien de secret ne reste dans l'historique du téléphone.
    pub dessin: Option<Dessin>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranComptes {
    pub titre: &'static str,
    /// « 2026-2027 · 12 parents sur 48 ont un compte ».
    pub resume: String,
    pub hors_ligne: Option<Renvoi>,
    pub onglets: Vec<OngletCompte>,
    pub cartes: Vec<CarteCompte>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneCompte>,
    /// Peut ouvrir ou fermer le portail à un parent pour un enfant.
    pub peut_ouvrir: bool,
    pub ouverte: Option<LigneCompte>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub remise: Option<RemiseCompte>,
    pub bloque: Option<&'static str>,
}

fn accorder(n: usize, un: &str, plusieurs: &str) -> String {
    let n = i64::try_from(n).unwrap_or(i64::MAX);
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

/// Où en est la fiche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Etat {
    Sans,
    Attend,
    Refuse,
    Rattache,
}

impl Etat {
    fn dans(self, g: GroupeCompte) -> bool {
        match g {
            GroupeCompte::Tous => true,
            GroupeCompte::AvecCompte => self == Etat::Rattache,
            // Une demande refusée laisse la fiche sans compte.
            GroupeCompte::SansCompte => matches!(self, Etat::Sans | Etat::Refuse),
            GroupeCompte::EnAttente => self == Etat::Attend,
            GroupeCompte::ARecommencer => self == Etat::Refuse,
        }
    }
}

/// Le dernier rattachement d'une fiche.
struct Demande {
    id: Uuid,
    forme: FormeRattachement,
    statut: StatutRattachement,
    motif: Option<String>,
    fait_le: OffsetDateTime,
}

/// Une personne qui peut avoir un compte : un parent d'un élève présent, ou l'élève.
struct Personne {
    fiche: FicheCompte,
    nom: String,
    prenom: String,
    suffixe: Option<i16>,
    telephone: Option<String>,
    detail: String,
    compte: Option<Uuid>,
    enfants: Vec<Enfant>,
    recherche: String,
    /// Le matricule, le téléphone : retrouvés tels quels.
    numeros: Vec<String>,
}

struct Enfant {
    inscription: Uuid,
    nom: String,
    classe_id: Option<Uuid>,
    classe: String,
    lien: LienTutelle,
    principal: bool,
    visible: bool,
}

fn uuid(f: FicheCompte) -> Uuid {
    match f {
        FicheCompte::Tuteur(t) => t.0,
        FicheCompte::Eleve(e) => e.0,
    }
}

/// Les parents des élèves présents cette année, par nom.
async fn parents(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: AnneeScolaireId,
) -> Result<Vec<Personne>, Erreur> {
    let mut v: Vec<Personne> = Vec::new();
    for l in sqlx::query!(
        r#"SELECT t.id, t.nom, t.prenom, t.telephone, t.utilisateur_id, t.nom_recherche,
                  u.lien, u.contact_principal, u.acces_portail,
                  i.id AS inscription, i.suffixe_homonyme, i.classe_id, c.nom AS "classe?",
                  e.nom AS e_nom, e.prenom AS e_prenom, e.nom_recherche AS e_recherche
             FROM tutelle u
             JOIN tuteur t ON t.id = u.tuteur_id AND t.deleted_at IS NULL
             JOIN inscription i ON i.id = u.inscription_id AND i.statut = 'inscrit'
                               AND i.deleted_at IS NULL
             JOIN eleve e ON e.id = i.eleve_id AND e.deleted_at IS NULL
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE u.ecole_id = $1 AND u.annee_scolaire_id = $2 AND u.deleted_at IS NULL
            ORDER BY t.nom_recherche, t.id, e.nom_recherche, i.id"#,
        ecole.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let enfant = Enfant {
            inscription: l.inscription,
            nom: nom_affiche(&l.e_nom, &l.e_prenom, l.suffixe_homonyme),
            classe_id: l.classe_id,
            classe: l.classe.unwrap_or_else(|| "sans classe".into()),
            lien: l.lien.parse()?,
            principal: l.contact_principal,
            visible: l.acces_portail,
        };
        let e_recherche = l.e_recherche;
        if let Some(p) = v.last_mut().filter(|p| uuid(p.fiche) == l.id) {
            p.recherche.push_str(" / ");
            p.recherche.push_str(&e_recherche);
            p.enfants.push(enfant);
            continue;
        }
        v.push(Personne {
            fiche: FicheCompte::Tuteur(TuteurId(l.id)),
            suffixe: None,
            detail: l
                .telephone
                .as_deref()
                .map_or_else(|| "Pas de téléphone".into(), telephone_affiche),
            numeros: l.telephone.iter().map(|t| chiffres(t)).collect(),
            telephone: l.telephone,
            compte: l.utilisateur_id,
            recherche: format!("{} / {e_recherche}", l.nom_recherche.unwrap_or_default()),
            nom: l.nom,
            prenom: l.prenom,
            enfants: vec![enfant],
        });
    }
    Ok(v)
}

/// Les élèves présents cette année, par nom.
async fn eleves(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: AnneeScolaireId,
) -> Result<Vec<(Personne, Uuid, Option<Uuid>)>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT e.id, e.nom, e.prenom, e.utilisateur_id, e.nom_recherche,
                  i.id AS inscription, i.suffixe_homonyme, i.classe_id, c.nom AS "classe?",
                  m.matricule AS "matricule?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id AND e.deleted_at IS NULL
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
                                        AND m.deleted_at IS NULL
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY e.nom_recherche, i.id"#,
        ecole.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let detail: Vec<String> = [
            Some(l.classe.unwrap_or_else(|| "Sans classe".into())),
            l.matricule.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        (
            Personne {
                fiche: FicheCompte::Eleve(EleveId(l.id)),
                nom: l.nom,
                prenom: l.prenom,
                suffixe: l.suffixe_homonyme,
                telephone: None,
                detail: detail.join(" · "),
                compte: l.utilisateur_id,
                enfants: Vec::new(),
                recherche: l.nom_recherche,
                numeros: l.matricule.iter().map(|m| m.to_lowercase()).collect(),
            },
            l.inscription,
            l.classe_id,
        )
    })
    .collect())
}

/// « +224 622 00 02 11 » et « 622000211 » se cherchent pareil.
fn chiffres(t: &str) -> String {
    let c: String = t.chars().filter(char::is_ascii_digit).collect();
    c.strip_prefix("224").map(str::to_owned).unwrap_or(c)
}

/// Le dernier rattachement de chaque fiche de l'école : c'est lui qui dit où elle en est.
async fn demandes(
    cx: &mut PgConnection,
    ecole: EcoleId,
) -> Result<BTreeMap<Uuid, Demande>, Erreur> {
    sqlx::query!(
        r#"SELECT DISTINCT ON (coalesce(tuteur_id, eleve_id))
                  coalesce(tuteur_id, eleve_id) AS "fiche!", id, forme, statut, motif_rejet, created_at
             FROM rattachement_compte
            WHERE ecole_id = $1 AND deleted_at IS NULL
            ORDER BY coalesce(tuteur_id, eleve_id), created_at DESC, id DESC"#,
        ecole.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        Ok((
            l.fiche,
            Demande {
                id: l.id,
                forme: l.forme.parse()?,
                statut: l.statut.parse()?,
                motif: l.motif_rejet,
                fait_le: l.created_at,
            },
        ))
    })
    .collect()
}

fn etat(p: &Personne, demandes: &BTreeMap<Uuid, Demande>) -> Etat {
    if p.compte.is_some() {
        return Etat::Rattache;
    }
    match demandes.get(&uuid(p.fiche)).map(|d| d.statut) {
        Some(StatutRattachement::EnAttente) => Etat::Attend,
        Some(StatutRattachement::Rejete) => Etat::Refuse,
        _ => Etat::Sans,
    }
}

/// Combien de demandes refusées par le cloud attendent qu'on recommence ou qu'on classe : les
/// mêmes que la carte « À recommencer » des deux rubriques (« Aujourd'hui »).
pub(crate) async fn a_recommencer(
    cx: &mut PgConnection,
    ecole: EcoleId,
    annee: AnneeScolaireId,
) -> Result<i64, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!"
             FROM (SELECT DISTINCT ON (coalesce(tuteur_id, eleve_id)) tuteur_id, eleve_id, statut
                     FROM rattachement_compte
                    WHERE ecole_id = $1 AND deleted_at IS NULL
                    ORDER BY coalesce(tuteur_id, eleve_id), created_at DESC, id DESC) d
            WHERE d.statut = 'rejete'
              AND (EXISTS (SELECT 1 FROM tutelle u
                             JOIN tuteur t ON t.id = u.tuteur_id AND t.utilisateur_id IS NULL
                                          AND t.deleted_at IS NULL
                             JOIN inscription i ON i.id = u.inscription_id AND i.statut = 'inscrit'
                                               AND i.deleted_at IS NULL
                            WHERE u.tuteur_id = d.tuteur_id AND u.annee_scolaire_id = $2
                              AND u.deleted_at IS NULL)
                OR EXISTS (SELECT 1 FROM inscription i
                             JOIN eleve e ON e.id = i.eleve_id AND e.utilisateur_id IS NULL
                                         AND e.deleted_at IS NULL
                            WHERE i.eleve_id = d.eleve_id AND i.ecole_id = $1
                              AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
                              AND i.deleted_at IS NULL))"#,
        ecole.0,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?)
}

/// L'écran. `compte_portail.gerer`.
pub async fn ecran_comptes(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
) -> Result<EcranComptes, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(GERER)?;
    let relie = sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM liaison_cloud) AS "x!""#)
        .fetch_one(&mut *cx)
        .await?;
    let cote = vue.cote.unwrap_or_default();
    let groupe = vue.groupe.unwrap_or_default();
    let texte = vue
        .texte
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let mut e = EcranComptes {
        titre: "Comptes des parents",
        resume: String::new(),
        hors_ligne: (!relie).then(|| Renvoi {
            phrase: "L'école n'est pas reliée au cloud : les familles ne peuvent pas encore se connecter."
                .into(),
            ecran: "reglages.synchro",
            bouton: "Relier l'école",
        }),
        onglets: Vec::new(),
        cartes: Vec::new(),
        classes: Vec::new(),
        lignes: Vec::new(),
        peut_ouvrir: d.exiger("eleve.gerer").is_ok(),
        ouverte: None,
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: groupe != GroupeCompte::Tous
            || vue.classe.is_some()
            || vue.inscription.is_some()
            || texte.is_some(),
        fait: None,
        remise: None,
        bloque: None,
    };
    let Some((annee, libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque =
            Some("Ouvrir l'année scolaire d'abord : les comptes suivent les élèves de l'année.");
        return Ok(e);
    };
    e.classes = sqlx::query!(
        r#"SELECT c.id, c.nom
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: c.nom,
    })
    .collect();
    let faites = demandes(&mut cx, ctx.ecole_id).await?;
    let les_parents = parents(&mut cx, ctx.ecole_id, annee).await?;
    let les_eleves = eleves(&mut cx, ctx.ecole_id, annee).await?;
    let avec_p = les_parents.iter().filter(|p| p.compte.is_some()).count();
    let avec_e = les_eleves
        .iter()
        .filter(|(p, _, _)| p.compte.is_some())
        .count();
    let onglet = |o, libelle, avec: usize, tous: usize| OngletCompte {
        onglet: o,
        libelle,
        detail: format!(
            "{} sur {}",
            accorder(avec, "compte", "comptes"),
            nombre(i64::try_from(tous).unwrap_or(0))
        ),
        ton: "neutre",
        actif: o == cote,
    };
    e.onglets = vec![
        onglet(Cote::Parents, "Parents", avec_p, les_parents.len()),
        onglet(Cote::Eleves, "Élèves", avec_e, les_eleves.len()),
    ];
    let (qui, un) = match cote {
        Cote::Parents => ("parents", "parent"),
        Cote::Eleves => ("élèves", "élève"),
    };
    let mots: Vec<String> = texte
        .map(cle_de_comparaison)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let numero = texte.map(chiffres).filter(|c| c.len() >= 6);
    let matricule = texte.map(str::to_lowercase);
    let retenu = |p: &Personne| {
        mots.is_empty()
            || mots.iter().all(|m| p.recherche.contains(m.as_str()))
            || numero.as_deref().is_some_and(|c| {
                p.telephone
                    .as_deref()
                    .is_some_and(|t| chiffres(t).contains(c))
            })
            || matricule
                .as_deref()
                .is_some_and(|m| p.numeros.iter().any(|n| n == m))
    };
    let mut lues: Vec<Personne> = match cote {
        Cote::Parents => les_parents
            .into_iter()
            .filter(|p| {
                vue.classe
                    .is_none_or(|c| p.enfants.iter().any(|x| x.classe_id == Some(c.0)))
                    && vue
                        .inscription
                        .is_none_or(|i| p.enfants.iter().any(|x| x.inscription == i.0))
            })
            .collect(),
        Cote::Eleves => les_eleves
            .into_iter()
            .filter(|(_, i, c)| {
                vue.classe.is_none_or(|x| *c == Some(x.0))
                    && vue.inscription.is_none_or(|x| x.0 == *i)
            })
            .map(|(p, _, _)| p)
            .collect(),
    };
    lues.retain(retenu);
    let combien = |g: GroupeCompte| lues.iter().filter(|p| etat(p, &faites).dans(g)).count();
    let carte = |g, titre, detail: String, ton| {
        let n = combien(g);
        CarteCompte {
            groupe: g,
            titre,
            nombre: nombre(i64::try_from(n).unwrap_or(0)),
            detail,
            ton: if n == 0 { "neutre" } else { ton },
            actif: g == groupe,
        }
    };
    e.cartes = vec![
        carte(
            GroupeCompte::Tous,
            match cote {
                Cote::Parents => "Parents",
                Cote::Eleves => "Élèves",
            },
            match cote {
                Cote::Parents => "des élèves de l'année".into(),
                Cote::Eleves => "de l'année".into(),
            },
            "neutre",
        ),
        carte(
            GroupeCompte::AvecCompte,
            "Avec un compte",
            "relié à sa fiche".into(),
            "bon",
        ),
        carte(
            GroupeCompte::SansCompte,
            "Sans compte",
            "à relier ou à ouvrir".into(),
            "neutre",
        ),
        carte(
            GroupeCompte::EnAttente,
            "En attente",
            if relie {
                "de la synchronisation".into()
            } else {
                "l'école n'est pas reliée".into()
            },
            "info",
        ),
        carte(
            GroupeCompte::ARecommencer,
            "À recommencer",
            "code refusé".into(),
            "alerte",
        ),
    ];
    let (avec, tous) = match cote {
        Cote::Parents => (avec_p, e.onglets[0].detail.clone()),
        Cote::Eleves => (avec_e, e.onglets[1].detail.clone()),
    };
    let total = tous.rsplit(' ').next().unwrap_or_default().to_owned();
    e.resume = format!(
        "{libelle} · {}",
        match avec {
            0 => format!("aucun {un} n'a encore de compte"),
            1 => format!("1 {un} sur {total} a un compte"),
            _ => format!(
                "{} {qui} sur {total} ont un compte",
                nombre(i64::try_from(avec).unwrap_or(0))
            ),
        }
    );
    let detail = Detail {
        ecole: ctx.ecole_id,
        relie,
        partis: partis_au_cloud(&mut cx).await?,
        personnel: personnel(&mut cx, ctx.ecole_id).await?,
    };
    if let Some(f) = vue.fiche {
        // Lue à part : la fiche ouverte a pu quitter la carte ou la page qui la montrait.
        let toutes = match f {
            FicheCompte::Tuteur(_) => parents(&mut cx, ctx.ecole_id, annee).await?,
            FicheCompte::Eleve(_) => eleves(&mut cx, ctx.ecole_id, annee)
                .await?
                .into_iter()
                .map(|(p, _, _)| p)
                .collect(),
        };
        if let Some(p) = toutes.into_iter().find(|p| p.fiche == f) {
            e.ouverte = Some(ligne(&mut cx, p, &faites, &detail).await?);
        }
    }
    lues.retain(|p| etat(p, &faites).dans(groupe));
    if lues.is_empty() {
        let cherche = vue.classe.is_some() || vue.inscription.is_some() || texte.is_some();
        e.vide = Some(match (groupe, cote) {
            _ if cherche => "Personne ne correspond.",
            (GroupeCompte::Tous, Cote::Parents) => "Aucun parent noté pour les élèves de l'année.",
            (GroupeCompte::Tous, Cote::Eleves) => "Aucun élève inscrit cette année.",
            (GroupeCompte::AvecCompte, _) => "Aucun compte pour l'instant.",
            (GroupeCompte::SansCompte, _) => "Tout le monde a un compte.",
            (GroupeCompte::EnAttente, _) => "Aucune demande n'attend.",
            (GroupeCompte::ARecommencer, _) => "Aucun code refusé.",
        });
        return Ok(e);
    }
    let n = lues.len();
    e.pages = n.div_ceil(PAR_PAGE);
    e.page = vue.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = accorder(n, un, qui);
    for p in lues
        .into_iter()
        .skip((e.page - 1) * PAR_PAGE)
        .take(PAR_PAGE)
    {
        e.lignes.push(ligne(&mut cx, p, &faites, &detail).await?);
    }
    Ok(e)
}

/// Ce qui est commun à toutes les lignes.
struct Detail {
    ecole: EcoleId,
    relie: bool,
    /// Les comptes et rattachements dont le cloud n'a pas encore la dernière écriture.
    partis: BTreeSet<Uuid>,
    personnel: Vec<UnDuPersonnel>,
}

/// Ce que le cloud n'a pas encore reçu, parmi les comptes et les rattachements.
async fn partis_au_cloud(cx: &mut PgConnection) -> Result<BTreeSet<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT DISTINCT ligne_id FROM journal_modification
          WHERE table_nom IN ('utilisateur', 'rattachement_compte')
            AND (seq IS NULL
                 OR seq > coalesce((SELECT dernier_accuse FROM etat_synchro
                                     WHERE partenaire_id = $1 AND deleted_at IS NULL), 0))",
        Uuid::nil()
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect())
}

struct UnDuPersonnel {
    compte: Uuid,
    nom: String,
    cle: String,
    telephones: Vec<String>,
    fonction: String,
}

/// Les comptes actifs du personnel : un parent qui travaille ici garde le sien (D35).
async fn personnel(cx: &mut PgConnection, ecole: EcoleId) -> Result<Vec<UnDuPersonnel>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT u.id, u.nom, u.prenom, u.telephone, u.identifiant::text AS "identifiant!",
                  (SELECT x.telephone FROM enseignant x
                    WHERE x.utilisateur_id = u.id AND x.ecole_id = $1 AND x.deleted_at IS NULL
                    LIMIT 1) AS fiche,
                  (SELECT string_agg(DISTINCT coalesce(f.libelle, ro.libelle), ', ')
                     FROM affectation a
                     LEFT JOIN role ro ON ro.id = a.role_id
                     LEFT JOIN fonction f ON f.id = a.fonction_id
                    WHERE a.utilisateur_id = u.id AND a.ecole_id = $1 AND a.actif
                      AND a.deleted_at IS NULL) AS fonction
             FROM utilisateur u
            WHERE u.actif AND u.deleted_at IS NULL
              AND EXISTS (SELECT 1 FROM affectation a
                           WHERE a.utilisateur_id = u.id AND a.ecole_id = $1 AND a.actif
                             AND a.deleted_at IS NULL)
              -- Ce compte sert déjà à un autre parent de l'école.
              AND NOT EXISTS (SELECT 1 FROM tuteur t
                               WHERE t.utilisateur_id = u.id AND t.ecole_id = $1
                                 AND t.deleted_at IS NULL)
            ORDER BY u.nom, u.prenom, u.id"#,
        ecole.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| UnDuPersonnel {
        compte: l.id,
        cle: mots_du_nom(&format!("{} {}", l.nom, l.prenom)),
        nom: nom_affiche(&l.nom, &l.prenom, None),
        telephones: [l.telephone, l.fiche, Some(l.identifiant)]
            .into_iter()
            .flatten()
            .filter(|t| t.starts_with("+224"))
            .collect(),
        fonction: l.fonction.unwrap_or_default(),
    })
    .collect())
}

/// Les mots d'un nom, sans leur ordre : « Oumou Diallo » et « DIALLO Oumou » se valent.
fn mots_du_nom(nom: &str) -> String {
    let cle = cle_de_comparaison(nom);
    let mut mots: Vec<&str> = cle.split_whitespace().collect();
    mots.sort_unstable();
    mots.join(" ")
}

/// Qui, dans le personnel, peut être ce parent : le même numéro ; ou le même nom quand l'un des
/// deux n'a pas de numéro. Deux numéros différents : deux personnes (les homonymes sont nombreux).
fn meme_personne(p: &Personne, du_personnel: &[UnDuPersonnel]) -> Vec<PersonnelConnu> {
    if !matches!(p.fiche, FicheCompte::Tuteur(_)) {
        return Vec::new();
    }
    let cle = mots_du_nom(&format!("{} {}", p.nom, p.prenom));
    du_personnel
        .iter()
        .filter_map(|u| {
            let pourquoi = match &p.telephone {
                Some(t) if u.telephones.contains(t) => "Même numéro de téléphone.",
                _ if u.cle == cle && (p.telephone.is_none() || u.telephones.is_empty()) => {
                    "Même nom. Vérifier que c'est bien la même personne."
                }
                _ => return None,
            };
            let mut nom = vec![u.nom.clone(), u.fonction.clone()];
            nom.extend(u.telephones.first().map(|t| telephone_affiche(t)));
            nom.retain(|x| !x.is_empty());
            Some(PersonnelConnu {
                compte: UtilisateurId(u.compte),
                nom: nom.join(" · "),
                pourquoi,
            })
        })
        .collect()
}

async fn ligne(
    cx: &mut PgConnection,
    p: Personne,
    demandes: &BTreeMap<Uuid, Demande>,
    d: &Detail,
) -> Result<LigneCompte, Erreur> {
    let etat = etat(&p, demandes);
    let demande = demandes.get(&uuid(p.fiche));
    let parent = matches!(p.fiche, FicheCompte::Tuteur(_));
    let tuteur = match p.fiche {
        FicheCompte::Tuteur(t) => t,
        FicheCompte::Eleve(e) => TuteurId(e.0),
    };
    let visibles = p.enfants.iter().filter(|x| x.visible).count();
    let mut l = LigneCompte {
        fiche: p.fiche,
        nom_affiche: nom_affiche(&p.nom, &p.prenom, p.suffixe),
        detail: p.detail.clone(),
        enfants_texte: parent.then(|| {
            p.enfants
                .iter()
                .map(|x| format!("{} ({})", x.nom, x.classe))
                .collect::<Vec<_>>()
                .join(", ")
        }),
        enfants: p
            .enfants
            .iter()
            .map(|x| EnfantDuCompte {
                inscription: InscriptionId(x.inscription),
                tuteur,
                nom_affiche: x.nom.clone(),
                detail: format!(
                    "{} · {}{}",
                    x.classe,
                    match x.lien {
                        LienTutelle::Autre => "autre lien",
                        l => lien_texte(l),
                    },
                    if x.principal {
                        ", contact principal"
                    } else {
                        ""
                    }
                ),
                visible: x.visible,
            })
            .collect(),
        etat: Pastille {
            texte: match etat {
                Etat::Sans => "Sans compte",
                Etat::Attend => "En attente",
                Etat::Refuse => "À recommencer",
                Etat::Rattache => "Compte relié",
            }
            .into(),
            ton: match etat {
                Etat::Sans => "neutre",
                Etat::Attend => "info",
                Etat::Refuse => "alerte",
                Etat::Rattache => "bon",
            },
        },
        savoir: Vec::new(),
        attention: None,
        relier: matches!(etat, Etat::Sans | Etat::Refuse),
        personnel: Vec::new(),
        nouveau_code: false,
        detacher: None,
        classer: etat == Etat::Refuse,
    };
    match (etat, demande) {
        (Etat::Attend, Some(x)) => {
            l.savoir.push(format!(
                "Demandé le {}. {}",
                date_fr(x.fait_le.date()),
                if d.relie {
                    "La réponse arrive avec la prochaine synchronisation."
                } else {
                    "La réponse arrivera quand l'école sera reliée au cloud."
                }
            ));
            l.detacher = Some(Detacher {
                bouton: "Annuler la demande",
                question: "La demande est oubliée. La personne devra montrer un nouveau code."
                    .into(),
            });
        }
        (Etat::Refuse, Some(x)) => {
            l.savoir.push(format!(
                "Demandé le {}. {}",
                date_fr(x.fait_le.date()),
                x.motif.as_deref().unwrap_or("Refusé par le cloud.")
            ));
        }
        (Etat::Rattache, x) => {
            if let Some(u) = p.compte {
                compte_relie(cx, &mut l, &p, u, x, d).await?;
            }
            if parent && visibles == 0 {
                l.attention = Some("Son compte ne lui montre encore aucun enfant.".into());
            }
        }
        _ => {}
    }
    if l.relier {
        l.personnel = meme_personne(&p, &d.personnel);
    }
    Ok(l)
}

/// Ce que l'école sait d'un compte relié, et ce qu'elle peut y faire.
async fn compte_relie(
    cx: &mut PgConnection,
    l: &mut LigneCompte,
    p: &Personne,
    compte: Uuid,
    demande: Option<&Demande>,
    d: &Detail,
) -> Result<(), Erreur> {
    let u = sqlx::query!(
        r#"SELECT nom, prenom, identifiant::text AS "identifiant!" FROM utilisateur WHERE id = $1"#,
        compte
    )
    .fetch_one(&mut *cx)
    .await?;
    let c = r::compte_de_famille(cx, d.ecole, compte).await?;
    let situation = c.unwrap_or(CompteDeFamille {
        actif: false,
        verifie: false,
        personnel: false,
        ouvert_ici: false,
    });
    l.savoir.push(format!(
        "Se connecte avec : {}",
        telephone_affiche(&u.identifiant)
    ));
    l.nouveau_code = peut_remettre_un_code(situation).is_ok();
    if !situation.actif {
        l.etat = Pastille {
            texte: "Compte fermé".into(),
            ton: "alerte",
        };
    }
    let au_nom = nom_affiche(&u.nom, &u.prenom, None);
    if mots_du_nom(&format!("{} {}", u.nom, u.prenom))
        != mots_du_nom(&format!("{} {}", p.nom, p.prenom))
    {
        l.savoir.push(format!("Ce compte est au nom de {au_nom}."));
    }
    let en_route = d.partis.contains(&compte) || demande.is_some_and(|x| d.partis.contains(&x.id));
    l.savoir.push(
        if situation.personnel {
            "C'est aussi son compte pour travailler à l'école : son mot de passe se règle dans l'écran Personnel."
                .into()
        } else if situation.verifie {
            "La personne l'a créé elle-même : avec « Mot de passe oublié », elle en choisit un nouveau."
                .into()
        } else if let Some(x) = demande.filter(|x| x.forme == FormeRattachement::Secours) {
            format!(
                "Ouvert par l'école le {}. L'école ne voit pas si la famille l'a activé.",
                date_fr(x.fait_le.date())
            )
        } else {
            "Ouvert par une école.".into()
        },
    );
    if en_route {
        l.savoir.push(
            if d.relie {
                "Il marchera en ligne après la prochaine synchronisation."
            } else {
                "Il marchera en ligne quand l'école sera reliée au cloud."
            }
            .into(),
        );
    }
    l.detacher = Some(Detacher {
        bouton: "Détacher ce compte",
        question: match p.fiche {
            FicheCompte::Tuteur(_) => format!(
                "{} ne verra plus {} dans cette école. Son compte reste à la personne.",
                l.nom_affiche,
                if p.enfants.len() > 1 {
                    "ses enfants"
                } else {
                    "son enfant"
                }
            ),
            FicheCompte::Eleve(_) => format!(
                "{} ne verra plus ses notes en ligne. Son compte reste à la personne.",
                l.nom_affiche
            ),
        },
    });
    Ok(())
}

// --- Les gestes de l'écran ----------------------------------------------------------------------

async fn relire(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    fiche: FicheCompte,
    fait: impl FnOnce(&LigneCompte) -> String,
) -> Result<EcranComptes, Erreur> {
    let vue = VueComptes {
        fiche: Some(fiche),
        ..vue.clone()
    };
    let mut e = ecran_comptes(pool, ctx, &vue).await?;
    e.fait = e.ouverte.as_ref().map(fait);
    Ok(e)
}

/// Relie le compte dont la personne montre le code.
pub async fn rattacher(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    demande: &DemandeRattachement,
) -> Result<EcranComptes, Erreur> {
    let fait = r::rattacher_compte(pool, ctx, demande).await?;
    relire(pool, ctx, vue, demande.fiche, |l| {
        if fait.statut == StatutRattachement::Confirme {
            format!("Compte relié pour {}.", l.nom_affiche)
        } else {
            format!("Demande gardée pour {} : le cloud répondra.", l.nom_affiche)
        }
    })
    .await
}

/// Le compte qu'un parent a déjà comme membre du personnel.
pub async fn relier_le_personnel(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    tuteur: TuteurId,
    compte: UtilisateurId,
    identite_verifiee: bool,
) -> Result<EcranComptes, Erreur> {
    r::rattacher_le_personnel(pool, ctx, tuteur, compte, identite_verifiee).await?;
    relire(pool, ctx, vue, FicheCompte::Tuteur(tuteur), |l| {
        format!("{} utilise son compte de l'école.", l.nom_affiche)
    })
    .await
}

/// Ouvre un compte en secours ; le code ne se montre qu'ici.
pub async fn ouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    fiche: FicheCompte,
    identite_verifiee: bool,
    maintenant: OffsetDateTime,
) -> Result<EcranComptes, Erreur> {
    let code = r::ouvrir_compte(pool, ctx, fiche, identite_verifiee).await?;
    let mut e = relire(pool, ctx, vue, fiche, |l| {
        format!("Compte ouvert pour {}.", l.nom_affiche)
    })
    .await?;
    e.remise = remise(pool, ctx, &e, code, maintenant).await?;
    Ok(e)
}

/// Un nouveau code : l'ancien mot de passe ne marche plus.
pub async fn nouveau_code(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    fiche: FicheCompte,
    identite_verifiee: bool,
    maintenant: OffsetDateTime,
) -> Result<EcranComptes, Erreur> {
    let code = r::remettre_un_code(pool, ctx, fiche, identite_verifiee).await?;
    let mut e = relire(pool, ctx, vue, fiche, |l| {
        format!(
            "Nouveau code pour {} : l'ancien mot de passe ne marchera plus.",
            l.nom_affiche
        )
    })
    .await?;
    e.remise = remise(pool, ctx, &e, code, maintenant).await?;
    Ok(e)
}

pub async fn detacher(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    fiche: FicheCompte,
) -> Result<EcranComptes, Erreur> {
    r::detacher_compte(pool, ctx, fiche).await?;
    relire(pool, ctx, vue, fiche, |l| {
        format!("{} n'a plus de compte dans l'école.", l.nom_affiche)
    })
    .await
}

pub async fn classer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    fiche: FicheCompte,
) -> Result<EcranComptes, Erreur> {
    r::classer_refus(pool, ctx, fiche).await?;
    relire(pool, ctx, vue, fiche, |l| {
        format!("Demande classée pour {}.", l.nom_affiche)
    })
    .await
}

/// Ouvre ou ferme le portail à un parent pour un enfant (D75 ; `eleve.gerer`).
pub async fn montrer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueComptes,
    inscription: InscriptionId,
    tuteur: TuteurId,
    visible: bool,
) -> Result<EcranComptes, Erreur> {
    droits::de(&mut *pool.acquire().await?, ctx)
        .await?
        .exiger(GERER)?;
    regler_acces_portail(pool, ctx, inscription, tuteur, visible).await?;
    let mut e = relire(pool, ctx, vue, FicheCompte::Tuteur(tuteur), |l| {
        let enfant = l
            .enfants
            .iter()
            .find(|x| x.inscription == inscription)
            .map_or("cet enfant", |x| x.nom_affiche.as_str());
        if visible {
            format!("{} peut suivre {enfant} en ligne.", l.nom_affiche)
        } else {
            format!("{} ne peut plus suivre {enfant} en ligne.", l.nom_affiche)
        }
    })
    .await?;
    e.remise = None;
    Ok(e)
}

async fn remise(
    pool: &PgPool,
    ctx: &Contexte,
    e: &EcranComptes,
    c: CodeRemis,
    maintenant: OffsetDateTime,
) -> Result<Option<RemiseCompte>, Erreur> {
    let Some(l) = &e.ouverte else {
        return Ok(None);
    };
    let x = sqlx::query!(
        r#"SELECT o.nom AS ecole, u.prenom || ' ' || u.nom AS "par!"
             FROM ecole o, utilisateur u WHERE o.id = $1 AND u.id = $2"#,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_one(pool)
    .await?;
    let cloud = sqlx::query_scalar!("SELECT adresse FROM liaison_cloud")
        .fetch_optional(pool)
        .await?;
    let portail = cloud.map(|a| {
        let a = a.trim_end_matches('/');
        AdressePortail {
            adresse: a.split_once("://").map_or(a, |(_, reste)| reste).to_owned(),
            // Après le « # », le nom ne part pas sur le réseau : seule la page le lit.
            dessin: dessiner(&format!("{a}/#nom={}", c.identifiant)),
        }
    });
    let parent = matches!(l.fiche, FicheCompte::Tuteur(_));
    let vus: Vec<String> = l
        .enfants
        .iter()
        .filter(|x| x.visible)
        .map(|x| {
            let classe = x.detail.split(" · ").next().unwrap_or_default();
            format!("{} ({classe})", x.nom_affiche)
        })
        .collect();
    // La famille ne connaît ni le cloud ni la synchronisation : son papier le dit avec ses mots.
    let (quand, pour_la_famille) = if e.hors_ligne.is_some() {
        (
            "Le compte marchera quand l'école sera reliée au cloud.",
            "Le portail n'est pas encore ouvert : l'école préviendra.",
        )
    } else {
        (
            "Le compte marchera après la prochaine synchronisation.",
            "Si le code ne marche pas encore, réessayer le lendemain.",
        )
    };
    Ok(Some(RemiseCompte {
        nom_affiche: l.nom_affiche.clone(),
        identifiant: c.identifiant,
        code: code_lisible(&c.code),
        phrase: format!(
            "À remettre en main propre. Ce code ne sera plus montré : s'il est perdu, en remettre un nouveau. {quand}"
        ),
        papier: PapierCompte {
            ecole: x.ecole,
            titre: if parent {
                "Votre compte de parent"
            } else {
                "Ton compte d'élève"
            },
            pour: (!vus.is_empty()).then(|| format!("Pour suivre : {}", vus.join(", "))),
            etapes: vec![
                match &portail {
                    Some(p) => format!(
                        "Scanner le dessin avec le téléphone, ou écrire l'adresse {} dans son navigateur Internet.",
                        p.adresse
                    ),
                    None if parent => "Ouvrir le portail des parents.".to_owned(),
                    None => "Ouvrir le portail des élèves.".to_owned(),
                },
                "Choisir « J'ai un code », puis écrire le nom de connexion et le code ci-dessus."
                    .to_owned(),
                format!(
                    "Choisir un mot de passe, et le garder pour {}.",
                    if parent { "vous" } else { "toi" }
                ),
            ],
            portail,
            garde: "Ce code ne sert qu'une fois. En cas d'oubli, le secrétariat en remet un autre.",
            remis: format!(
                "Remis le {} par {}. {pour_la_famille}",
                date_fr(maintenant.date()),
                x.par
            ),
        },
    }))
}
