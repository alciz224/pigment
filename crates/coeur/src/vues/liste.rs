//! « Élèves » : la liste des élèves de l'année de travail, toute prête pour l'écran (B6, D-064).
//! Cartes de filtre (inscrits, filles, garçons, sans classe, en retard de paiement, partis),
//! filtre par classe, recherche, une page de lignes. Rien n'est calculé par l'écran.

use std::collections::BTreeSet;

use domaine::enums::{Sexe, StatutInscription};
use domaine::id::{ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::{nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;

/// Lignes par page.
pub const PAR_PAGE: usize = 25;

/// Le groupe choisi par une carte de filtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Groupe {
    #[default]
    Inscrits,
    Filles,
    Garcons,
    SansClasse,
    EnRetard,
    Partis,
}

/// Les filtres de la liste ; tous facultatifs.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Filtres {
    pub texte: Option<String>,
    pub groupe: Option<Groupe>,
    pub classe: Option<ClasseId>,
    /// À partir de 1.
    pub page: Option<usize>,
}

/// Une carte de filtre : un nombre, un titre, un clic filtre la liste.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteFiltre {
    pub groupe: Groupe,
    pub titre: &'static str,
    pub nombre: String,
    /// « 52 % des inscrits », « à placer ».
    pub detail: Option<String>,
    /// « bon », « attention », « alerte », « neutre ».
    pub ton: &'static str,
    pub actif: bool,
}

/// Une classe du filtre : « CM2 A · 32 ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseFiltre {
    pub classe: ClasseId,
    pub libelle: String,
}

/// L'état d'une ligne, en pastille.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EtatLigne {
    pub texte: String,
    pub ton: &'static str,
}

/// Un élève de la liste.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneEleve {
    /// Pour ouvrir sa fiche (jamais montrés).
    pub eleve: EleveId,
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub matricule: Option<String>,
    /// « F », « G ».
    pub sexe: &'static str,
    /// « 11 ans ».
    pub age: Option<String>,
    pub classe: Option<String>,
    /// « BAH Mariama · 622 00 00 00 ».
    pub contact: Option<String>,
    pub etat: Option<EtatLigne>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ListeEleves {
    /// « Élèves · 2026-2027 ».
    pub titre: String,
    /// « 3 élèves inscrits ».
    pub resume: String,
    pub cartes: Vec<CarteFiltre>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneEleve>,
    /// « 1 à 25 sur 120 élèves ».
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    /// Le message quand aucune ligne ne correspond.
    pub vide: Option<String>,
    /// Vrai si un filtre est posé : l'écran montre « Effacer les filtres ».
    pub filtre: bool,
}

pub(crate) fn age(n: Date, le: Date) -> i32 {
    let mut a = le.year() - n.year();
    if (le.month() as u8, le.day()) < (n.month() as u8, n.day()) {
        a -= 1;
    }
    a
}

/// La liste des élèves de l'année de travail, ouverte à qui peut chercher un élève. La carte
/// « En retard de paiement » n'apparaît qu'à qui voit l'argent ; les cartes comptent dans la
/// classe et la recherche choisies.
pub async fn liste_eleves(
    pool: &PgPool,
    ctx: &Contexte,
    f: &Filtres,
    le: Date,
) -> Result<ListeEleves, Erreur> {
    let mut cx = pool.acquire().await?;
    crate::scolarite::lecture::exiger_chercheur(&mut cx, ctx).await?;
    let p = droits::de(&mut cx, ctx).await?.permissions();
    let argent = [
        "impaye.consulter",
        "paiement.encaisser",
        "frais.gerer",
        "finance.parametrer",
    ]
    .iter()
    .any(|x| p.contains(*x));
    let groupe = f.groupe.unwrap_or_default();
    let filtre = groupe != Groupe::Inscrits
        || f.classe.is_some()
        || f.texte.as_deref().is_some_and(|t| !t.trim().is_empty());
    let Some((annee, libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(ListeEleves {
            titre: "Élèves".into(),
            resume: "Aucune année scolaire ouverte.".into(),
            cartes: Vec::new(),
            classes: Vec::new(),
            lignes: Vec::new(),
            compte: String::new(),
            page: 1,
            pages: 1,
            vide: Some("Ouvrir l'année scolaire pour inscrire des élèves.".into()),
            filtre: false,
        });
    };
    let rangs = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, e.nom, e.prenom, i.suffixe_homonyme, e.sexe, e.date_naissance,
                  e.nom_recherche, m.matricule AS "matricule?", i.classe_id AS "classe_id?",
                  c.nom AS "classe?", i.statut, i.date_sortie, i.redoublant,
                  t.nom AS "t_nom?", t.prenom AS "t_prenom?", t.telephone AS "t_telephone?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN LATERAL (SELECT x.nom, x.prenom, x.telephone
                                  FROM tutelle u JOIN tuteur x ON x.id = u.tuteur_id
                                 WHERE u.inscription_id = i.id AND u.contact_principal
                                   AND u.deleted_at IS NULL AND x.deleted_at IS NULL
                                 LIMIT 1) t ON true
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.deleted_at IS NULL
              AND e.deleted_at IS NULL
            ORDER BY e.nom_recherche, i.date_entree, i.id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let classes = sqlx::query!(
        r#"SELECT c.id, c.nom,
                  (SELECT count(*) FROM inscription i
                    WHERE i.classe_id = c.id AND i.statut = 'inscrit'
                      AND i.deleted_at IS NULL) AS "n!"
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
        libelle: format!("{} · {}", c.nom, nombre(c.n)),
    })
    .collect::<Vec<_>>();

    // En retard de paiement : le même tri que les impayés (D-054), puis le compte exact des
    // seuls candidats.
    let mut en_retard: BTreeSet<Uuid> = BTreeSet::new();
    if argent {
        let candidats = sqlx::query!(
            r#"SELECT DISTINCT i.id AS "id!", i.eleve_id AS "eleve!", y.date_fin AS "fin!"
                 FROM frais_du f
                 JOIN annee_scolaire y ON y.id = f.annee_scolaire_id
                 JOIN inscription i ON i.eleve_id = f.eleve_id
                  AND i.annee_scolaire_id = f.annee_scolaire_id AND i.ecole_id = f.ecole_id
                  AND i.deleted_at IS NULL AND i.statut = 'inscrit'
                WHERE f.ecole_id = $1 AND f.annee_scolaire_id = $2 AND f.statut = 'actif'
                  AND f.deleted_at IS NULL
                  AND CASE WHEN EXISTS (SELECT 1 FROM echeance_eleve x
                                         WHERE x.frais_du_id = f.id AND x.deleted_at IS NULL)
                           THEN (SELECT coalesce(sum(x.montant), 0) FROM echeance_eleve x
                                  WHERE x.frais_du_id = f.id AND x.deleted_at IS NULL
                                    AND x.date_limite < $3)
                           WHEN y.date_fin < $3 THEN f.montant_initial
                           ELSE 0 END
                      > (SELECT coalesce(sum(l.montant), 0) FROM paiement_ligne l
                           JOIN paiement p ON p.id = l.paiement_id
                          WHERE l.frais_du_id = f.id AND p.statut = 'valide'
                            AND l.deleted_at IS NULL)"#,
            ctx.ecole_id.0,
            annee.0,
            le
        )
        .fetch_all(&mut *cx)
        .await?;
        // Droits déjà vérifiés : le compte exact, sur la même connexion.
        for c in candidats {
            let compte = crate::finances::compte::compte_de(
                &mut cx,
                ctx.ecole_id,
                InscriptionId(c.id),
                c.eleve,
                annee.0,
                c.fin,
                le,
            )
            .await?;
            if compte.impaye > 0 {
                en_retard.insert(c.id);
            }
        }
    }

    let cle = f
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let brut = f.texte.as_deref().map(str::trim).unwrap_or("");
    let mut choisies = Vec::new();
    let (mut inscrits, mut filles, mut garcons, mut sans_classe, mut retard, mut partis) =
        (0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
    for r in &rangs {
        if f.classe.is_some_and(|c| r.classe_id != Some(c.0)) {
            continue;
        }
        if let Some(cle) = &cle {
            let par_matricule = r
                .matricule
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case(brut));
            if !r.nom_recherche.contains(cle.as_str()) && !par_matricule {
                continue;
            }
        }
        let statut: StatutInscription = r.statut.parse()?;
        let sexe: Sexe = r.sexe.parse()?;
        let inscrit = statut == StatutInscription::Inscrit;
        let est_retard = en_retard.contains(&r.id);
        if inscrit {
            inscrits += 1;
            match sexe {
                Sexe::Feminin => filles += 1,
                Sexe::Masculin => garcons += 1,
            }
            if r.classe_id.is_none() {
                sans_classe += 1;
            }
            if est_retard {
                retard += 1;
            }
        } else {
            partis += 1;
        }
        let garde = match groupe {
            Groupe::Inscrits => inscrit,
            Groupe::Filles => inscrit && sexe == Sexe::Feminin,
            Groupe::Garcons => inscrit && sexe == Sexe::Masculin,
            Groupe::SansClasse => inscrit && r.classe_id.is_none(),
            Groupe::EnRetard => est_retard,
            Groupe::Partis => !inscrit,
        };
        if !garde {
            continue;
        }
        let feminin = sexe == Sexe::Feminin;
        let e = if feminin { "e" } else { "" };
        let quand = r
            .date_sortie
            .map(|d| format!(" le {}", date_fr(d)))
            .unwrap_or_default();
        let etat = match statut {
            StatutInscription::Transfere => Some((format!("Transféré{e}{quand}"), "neutre")),
            StatutInscription::Abandon => Some((format!("A quitté l'école{quand}"), "neutre")),
            StatutInscription::Exclu => Some((format!("Exclu{e}{quand}"), "alerte")),
            StatutInscription::Inscrit if r.classe_id.is_none() => {
                Some(("Sans classe".to_owned(), "attention"))
            }
            StatutInscription::Inscrit if est_retard => {
                Some(("Paiement en retard".to_owned(), "attention"))
            }
            StatutInscription::Inscrit if r.redoublant => Some(("Redouble".to_owned(), "neutre")),
            StatutInscription::Inscrit => None,
        }
        .map(|(texte, ton)| EtatLigne { texte, ton });
        let contact = r.t_nom.as_deref().map(|n| {
            let mut c = nom_affiche(n, r.t_prenom.as_deref().unwrap_or(""), None);
            if let Some(t) = r.t_telephone.as_deref() {
                c.push_str(&format!(" · {}", telephone_affiche(t)));
            }
            c
        });
        choisies.push(LigneEleve {
            eleve: EleveId(r.eleve_id),
            inscription: InscriptionId(r.id),
            nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            matricule: r.matricule.clone(),
            sexe: if feminin { "F" } else { "G" },
            age: r.date_naissance.map(|n| format!("{} ans", age(n, le))),
            classe: r.classe.clone(),
            contact,
            etat,
        });
    }

    let part = |n: i64| {
        (inscrits > 0).then(|| format!("{} % des inscrits", (n * 100 + inscrits / 2) / inscrits))
    };
    let carte = |g: Groupe, titre, n: i64, detail, ton| CarteFiltre {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    let mut cartes = vec![
        carte(
            Groupe::Inscrits,
            "Inscrits",
            inscrits,
            Some("cette année".into()),
            "neutre",
        ),
        carte(Groupe::Filles, "Filles", filles, part(filles), "neutre"),
        carte(Groupe::Garcons, "Garçons", garcons, part(garcons), "neutre"),
        carte(
            Groupe::SansClasse,
            "Sans classe",
            sans_classe,
            Some(
                if sans_classe > 0 {
                    "à placer"
                } else {
                    "tous placés"
                }
                .into(),
            ),
            if sans_classe > 0 { "attention" } else { "bon" },
        ),
    ];
    if argent {
        cartes.push(carte(
            Groupe::EnRetard,
            "En retard",
            retard,
            part(retard),
            if retard > 0 { "attention" } else { "bon" },
        ));
    }
    cartes.push(carte(
        Groupe::Partis,
        "Partis",
        partis,
        Some("transferts, départs".into()),
        "neutre",
    ));

    let total = choisies.len();
    let pages = total.div_ceil(PAR_PAGE).max(1);
    let page = f.page.unwrap_or(1).clamp(1, pages);
    let debut = (page - 1) * PAR_PAGE;
    let lignes: Vec<LigneEleve> = choisies.into_iter().skip(debut).take(PAR_PAGE).collect();
    let compte = if total == 0 {
        String::new()
    } else {
        format!(
            "{} à {} sur {} {}",
            debut + 1,
            debut + lignes.len(),
            nombre(total as i64),
            if total > 1 { "élèves" } else { "élève" }
        )
    };
    let vide = (total == 0).then(|| {
        if filtre {
            "Aucun élève ne correspond à ces filtres.".to_owned()
        } else {
            "Aucun élève inscrit cette année.".to_owned()
        }
    });
    Ok(ListeEleves {
        titre: format!("Élèves · {libelle}"),
        resume: format!(
            "{} {}",
            nombre(inscrits),
            if inscrits > 1 {
                "élèves inscrits"
            } else {
                "élève inscrit"
            }
        ),
        cartes,
        classes,
        lignes,
        compte,
        page,
        pages,
        vide,
        filtre,
    })
}
