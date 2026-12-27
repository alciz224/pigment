//! « Dispenses » (B25, D-084) : dispenser un élève d'une matière pour une période, la prolonger
//! ou l'écourter, et passer en « dispensé » les notes qu'elle couvre (D54). `dispense.gerer`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use domaine::enums::{Justificatif, StatutInscription};
use domaine::id::{ClasseId, DispenseId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::absences_suivi::libelle_justificatif;
use super::construire::pluriel;
use super::edt::majuscule;
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::assiduite::dispenses::{
    DemandeDispense, ModificationDispense, accorder_dispense, modifier_dispense, noter_dispense,
    notes_a_dispenser, retirer_dispense,
};
use crate::contexte::Contexte;

const GERER: &str = "dispense.gerer";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeDispense {
    EnCours,
    ANoter,
    AVenir,
    Terminees,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeDispenses {
    /// Vide : celles en cours, sinon le premier groupe qui n'est pas vide.
    pub groupe: Option<GroupeDispense>,
    pub texte: Option<String>,
    pub classe: Option<ClasseId>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteDispense {
    pub groupe: GroupeDispense,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDispense {
    /// Désignation et version (jamais montrées).
    pub dispense: DispenseId,
    pub version: i64,
    pub nom: String,
    pub classe: String,
    pub matiere: String,
    /// « Du 02/11/2026 au 20/11/2026 ».
    pub quand: String,
    /// « encore 12 jours », « dans 3 jours ».
    pub reste: Option<String>,
    pub date_debut: Date,
    pub date_fin: Date,
    pub motif: String,
    pub justificatif: String,
    pub justificatif_code: Justificatif,
    pub etat: &'static str,
    pub ton: &'static str,
    /// « 2 notes à passer en « dispensé » : Devoir 1 (02/11/2026), … ».
    pub a_noter: Option<String>,
    /// « 1 note « dispensé » » : tant qu'il y en a, la dispense ne se retire pas.
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranDispenses {
    pub titre: &'static str,
    pub resume: String,
    pub cartes: Vec<CarteDispense>,
    pub classes: Vec<ClasseFiltre>,
    pub justificatifs: Vec<Choix>,
    /// Peut changer les notes de toute l'école (`evaluation.gerer_toutes`).
    pub peut_noter: bool,
    pub lignes: Vec<LigneDispense>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<&'static str>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub a_savoir: Option<String>,
    pub bloque: Option<&'static str>,
}

/// Une fin proposée : « Fin du 1er trimestre », « Fin de l'année ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FinProposee {
    pub libelle: String,
    pub date: Date,
}

/// Un élève trouvé, avec ce que le formulaire peut proposer pour lui.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveADispenser {
    pub inscription: InscriptionId,
    pub libelle: String,
    /// Les matières au programme de sa classe.
    pub matieres: Vec<Choix>,
    pub debut: Date,
    pub premier_jour: Date,
    pub dernier_jour: Date,
    pub fins: Vec<FinProposee>,
    /// Sans classe, il n'y a encore aucune matière à dispenser.
    pub empeche: Option<&'static str>,
}

struct Rang {
    ligne: LigneDispense,
    groupe: GroupeDispense,
    classe: Option<Uuid>,
    cle: String,
    matricule: Option<String>,
}

fn du_au(debut: Date, fin: Date) -> String {
    if debut == fin {
        format!("Le {}", date_fr(debut))
    } else {
        format!("Du {} au {}", date_fr(debut), date_fr(fin))
    }
}

/// Les notes « dispensé » qui s'appuient sur chaque dispense.
async fn notes_appuyees(
    cx: &mut PgConnection,
    dispenses: &[Uuid],
) -> Result<HashMap<Uuid, i64>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT d.id, count(*) AS "n!"
             FROM dispense d
             JOIN inscription o ON o.id = d.inscription_id
             JOIN inscription i ON i.eleve_id = o.eleve_id AND i.ecole_id = o.ecole_id
                  AND i.annee_scolaire_id = o.annee_scolaire_id
                  AND d.inscription_id IN (SELECT inscriptions_de_la_chaine(i.id))
             JOIN note n ON n.inscription_id = i.id AND n.statut = 'dispense' AND n.deleted_at IS NULL
             JOIN evaluation e ON e.id = n.evaluation_id AND e.deleted_at IS NULL
                  AND e.date BETWEEN d.date_debut AND d.date_fin
             JOIN attribution a ON a.id = e.attribution_id
             JOIN programme p ON p.id = a.programme_id AND p.matiere_id = d.matiere_id
            WHERE d.id = ANY($1)
            GROUP BY d.id"#,
        dispenses
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, r.n))
    .collect())
}

/// Les dispenses de l'année, prêtes à montrer.
pub async fn ecran_dispenses(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDispenses,
    le: Date,
) -> Result<EcranDispenses, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    droits.exiger(GERER)?;
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let brut = d.texte.as_deref().map(str::trim).unwrap_or("").to_owned();
    let mut e = EcranDispenses {
        titre: "Dispenses",
        resume: String::new(),
        cartes: Vec::new(),
        classes: Vec::new(),
        justificatifs: [
            Justificatif::CertificatMedical,
            Justificatif::MotTuteur,
            Justificatif::Convocation,
            Justificatif::Autre,
        ]
        .into_iter()
        .map(|j| Choix {
            code: j.as_str().into(),
            libelle: majuscule(libelle_justificatif(j)),
        })
        .collect(),
        peut_noter: droits.exiger("evaluation.gerer_toutes").is_ok(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: cle.is_some() || d.classe.is_some(),
        fait: None,
        a_savoir: None,
        bloque: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    // L'élève est montré dans sa classe d'aujourd'hui, même si la dispense date d'une autre.
    let rangs = sqlx::query!(
        r#"SELECT d.id, d.version, d.date_debut, d.date_fin, d.motif, d.justificatif,
                  t.libelle AS matiere, l.nom, l.prenom, l.nom_recherche,
                  i.suffixe_homonyme, i.statut, i.classe_id, c.nom AS "classe?",
                  m.matricule AS "matricule?"
             FROM dispense d
             JOIN matiere t ON t.id = d.matiere_id
             JOIN inscription o ON o.id = d.inscription_id
             JOIN eleve l ON l.id = o.eleve_id
             JOIN LATERAL (SELECT x.* FROM inscription x
                            WHERE x.eleve_id = o.eleve_id AND x.ecole_id = o.ecole_id
                              AND x.annee_scolaire_id = o.annee_scolaire_id AND x.deleted_at IS NULL
                            ORDER BY x.statut = 'inscrit' DESC, x.date_sortie DESC, x.id DESC
                            LIMIT 1) i ON true
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = o.ecole_id AND m.eleve_id = o.eleve_id
            WHERE d.ecole_id = $1 AND d.annee_scolaire_id = $2 AND d.deleted_at IS NULL"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = rangs.iter().map(|r| r.id).collect();
    let mut a_noter: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for n in notes_a_dispenser(&mut cx, &ids).await? {
        a_noter.entry(n.dispense.0).or_default().push(format!(
            "{} ({})",
            n.libelle,
            date_fr(n.date)
        ));
    }
    let appuyees = notes_appuyees(&mut cx, &ids).await?;
    let presentes: BTreeSet<Uuid> = rangs.iter().filter_map(|r| r.classe_id).collect();
    e.classes = sqlx::query!(
        "SELECT c.id, c.nom FROM classe c
           JOIN cycle y ON y.id = c.cycle_id JOIN niveau n ON n.id = c.niveau_id
          WHERE c.id = ANY($1) ORDER BY y.ordre, n.ordre, c.nom",
        &presentes.into_iter().collect::<Vec<_>>()
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseFiltre {
        classe: ClasseId(c.id),
        libelle: c.nom,
    })
    .collect();
    drop(cx);

    let mut tous = Vec::with_capacity(rangs.len());
    for r in rangs {
        let parti = r.statut != StatutInscription::Inscrit.as_str();
        let (groupe, etat, ton, reste) = if parti {
            (GroupeDispense::Terminees, "Élève parti", "neutre", None)
        } else if r.date_fin < le {
            (GroupeDispense::Terminees, "Terminée", "neutre", None)
        } else if r.date_debut > le {
            let n = (r.date_debut - le).whole_days() as usize;
            let quand = format!("dans {}", pluriel(n, "jour", "jours"));
            (GroupeDispense::AVenir, "À venir", "attention", Some(quand))
        } else {
            let reste = match (r.date_fin - le).whole_days() as usize {
                0 => "dernier jour aujourd'hui".into(),
                n => format!("encore {}", pluriel(n, "jour", "jours")),
            };
            (GroupeDispense::EnCours, "En cours", "bon", Some(reste))
        };
        let justificatif: Justificatif = r.justificatif.parse()?;
        tous.push(Rang {
            ligne: LigneDispense {
                dispense: DispenseId(r.id),
                version: r.version,
                nom: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
                classe: r.classe.unwrap_or_else(|| "sans classe".into()),
                matiere: r.matiere,
                quand: du_au(r.date_debut, r.date_fin),
                reste,
                date_debut: r.date_debut,
                date_fin: r.date_fin,
                motif: r.motif,
                justificatif: libelle_justificatif(justificatif).into(),
                justificatif_code: justificatif,
                etat,
                ton,
                a_noter: a_noter.get(&r.id).map(|l| {
                    let mut noms = l.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                    if l.len() > 3 {
                        noms.push_str(&format!(" et {}", pluriel(l.len() - 3, "autre", "autres")));
                    }
                    format!(
                        "{} à passer en « dispensé » : {noms}",
                        pluriel(l.len(), "note", "notes")
                    )
                }),
                notes: appuyees
                    .get(&r.id)
                    .map(|n| format!("{} « dispensé »", pluriel(*n as usize, "note", "notes"))),
            },
            groupe,
            classe: r.classe_id,
            cle: r.nom_recherche,
            matricule: r.matricule,
        });
    }
    let en_ce_moment = tous
        .iter()
        .filter(|r| r.groupe == GroupeDispense::EnCours)
        .count();
    e.resume = match en_ce_moment {
        0 => "Aucune dispense en cours".into(),
        n => pluriel(n, "dispense en cours", "dispenses en cours"),
    };
    tous.retain(|r| {
        d.classe.is_none_or(|c| r.classe == Some(c.0))
            && cle.as_ref().is_none_or(|c| {
                r.cle.contains(c.as_str())
                    || r.matricule
                        .as_deref()
                        .is_some_and(|m| m.eq_ignore_ascii_case(&brut))
            })
    });

    let dans = |r: &Rang, g: GroupeDispense| match g {
        GroupeDispense::ANoter => r.ligne.a_noter.is_some(),
        _ => r.groupe == g,
    };
    let cartes = [
        (
            GroupeDispense::EnCours,
            "En cours",
            "valables aujourd'hui",
            "neutre",
        ),
        (
            GroupeDispense::ANoter,
            "Notes à revoir",
            "à passer en « dispensé »",
            "attention",
        ),
        (
            GroupeDispense::AVenir,
            "À venir",
            "déjà accordées",
            "neutre",
        ),
        (
            GroupeDispense::Terminees,
            "Terminées",
            "depuis la rentrée",
            "neutre",
        ),
    ]
    .map(|(g, titre, detail, ton)| {
        let n = tous.iter().filter(|r| dans(r, g)).count();
        (g, titre, detail, ton, n)
    });
    let groupe = d.groupe.unwrap_or_else(|| {
        cartes
            .iter()
            .find(|c| c.4 > 0)
            .map_or(GroupeDispense::EnCours, |c| c.0)
    });
    e.cartes = cartes
        .into_iter()
        .map(|(g, titre, detail, ton, n)| CarteDispense {
            groupe: g,
            titre,
            nombre: nombre(n as i64),
            detail,
            ton: if g == GroupeDispense::ANoter && n == 0 {
                "bon"
            } else {
                ton
            },
            actif: g == groupe,
        })
        .collect();
    let mut choisies: Vec<Rang> = tous.into_iter().filter(|r| dans(r, groupe)).collect();
    // Celles qui finissent (ou commencent) bientôt d'abord ; les terminées, les dernières d'abord.
    choisies.sort_by(|a, b| {
        let (x, y) = (&a.ligne, &b.ligne);
        match groupe {
            GroupeDispense::AVenir => x.date_debut.cmp(&y.date_debut),
            GroupeDispense::Terminees => y.date_fin.cmp(&x.date_fin),
            _ => x.date_fin.cmp(&y.date_fin),
        }
        .then_with(|| a.cle.cmp(&b.cle))
        .then_with(|| x.dispense.0.cmp(&y.dispense.0))
    });
    let n = choisies.len();
    e.pages = n.div_ceil(PAR_PAGE).max(1);
    e.page = d.page.unwrap_or(1).clamp(1, e.pages);
    let debut = (e.page - 1) * PAR_PAGE;
    e.lignes = choisies
        .into_iter()
        .skip(debut)
        .take(PAR_PAGE)
        .map(|r| r.ligne)
        .collect();
    if n > 0 {
        e.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + e.lignes.len(),
            pluriel(n, "dispense", "dispenses")
        );
    }
    e.vide = (n == 0).then_some(match groupe {
        _ if e.filtre => "Aucune dispense ne correspond à ces filtres.",
        GroupeDispense::EnCours => "Aucun élève n'est dispensé en ce moment.",
        GroupeDispense::ANoter => "Aucune note à revoir.",
        GroupeDispense::AVenir => "Aucune dispense à venir.",
        GroupeDispense::Terminees => "Aucune dispense terminée.",
    });
    Ok(e)
}

/// Les élèves inscrits (nom sans accents ou matricule), huit au plus, avec leurs matières.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
    le: Date,
) -> Result<Vec<EleveADispenser>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger(GERER)?;
    let cle = cle_de_comparaison(texte);
    if cle.is_empty() {
        return Ok(Vec::new());
    }
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(Vec::new());
    };
    let trouves = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, i.classe_id, c.nom AS "classe?",
                  y.date_fin AS fin,
                  (SELECT min(x.date_entree) FROM inscription x
                    WHERE x.eleve_id = i.eleve_id AND x.ecole_id = i.ecole_id
                      AND x.annee_scolaire_id = i.annee_scolaire_id
                      AND x.deleted_at IS NULL) AS "entree!"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND (e.nom_recherche LIKE '%' || $3 || '%' OR lower(m.matricule) = lower($4))
            ORDER BY e.nom_recherche, i.id
            LIMIT 8"#,
        ctx.ecole_id.0,
        annee.0,
        cle,
        texte.trim()
    )
    .fetch_all(&mut *cx)
    .await?;
    let classes: Vec<Uuid> = trouves.iter().filter_map(|t| t.classe_id).collect();
    let mut matieres: HashMap<Uuid, Vec<Choix>> = HashMap::new();
    for r in sqlx::query!(
        "SELECT DISTINCT c.id, m.code, m.libelle
           FROM classe c
           JOIN programme p ON p.annee_scolaire_id = c.annee_scolaire_id
                AND p.niveau_id = c.niveau_id
                AND (p.serie_id IS NULL OR p.serie_id = c.serie_id) AND p.deleted_at IS NULL
           JOIN matiere m ON m.id = p.matiere_id
          WHERE c.id = ANY($1) ORDER BY m.libelle",
        &classes
    )
    .fetch_all(&mut *cx)
    .await?
    {
        matieres.entry(r.id).or_default().push(Choix {
            code: r.code,
            libelle: r.libelle,
        });
    }
    let mut periodes: HashMap<Uuid, Vec<FinProposee>> = HashMap::new();
    for r in sqlx::query!(
        "SELECT c.id, p.date_fin, o.libelle
           FROM classe c
           JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id
                AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
           JOIN calendrier_periode p ON p.calendrier_id = k.id AND p.deleted_at IS NULL
           JOIN periode o ON o.id = p.periode_id
          WHERE c.id = ANY($1) AND p.date_fin >= $2 ORDER BY p.date_fin",
        &classes,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    {
        periodes.entry(r.id).or_default().push(FinProposee {
            libelle: format!("Fin : {}", r.libelle),
            date: r.date_fin,
        });
    }
    Ok(trouves
        .into_iter()
        .map(|t| {
            let siennes = t
                .classe_id
                .and_then(|c| matieres.get(&c).cloned())
                .unwrap_or_default();
            // La fin de la période en cours, puis celle de l'année.
            let mut fins: Vec<FinProposee> = t
                .classe_id
                .and_then(|c| periodes.get(&c))
                .and_then(|l| l.iter().find(|f| f.date < t.fin))
                .cloned()
                .into_iter()
                .collect();
            fins.push(FinProposee {
                libelle: "Fin de l'année".into(),
                date: t.fin,
            });
            EleveADispenser {
                inscription: InscriptionId(t.id),
                libelle: format!(
                    "{} · {}",
                    nom_affiche(&t.nom, &t.prenom, t.suffixe_homonyme),
                    t.classe.unwrap_or_else(|| "sans classe".into())
                ),
                debut: le.min(t.fin).max(t.entree),
                premier_jour: t.entree,
                dernier_jour: t.fin,
                fins,
                empeche: if t.classe_id.is_none() {
                    Some("Cet élève n'a pas encore de classe : le placer d'abord dans une classe.")
                } else if siennes.is_empty() {
                    Some("Sa classe n'a pas encore de programme : le poser d'abord dans Réglages.")
                } else {
                    None
                },
                matieres: siennes,
            }
        })
        .collect())
}

/// L'écran du groupe où la dispense se trouve maintenant : ce qu'on vient de faire se voit.
async fn montrer(
    pool: &PgPool,
    ctx: &Contexte,
    dispense: DispenseId,
    fait: String,
    le: Date,
) -> Result<EcranDispenses, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = sqlx::query!(
        "SELECT d.date_debut, d.date_fin, l.nom, l.prenom FROM dispense d
           JOIN inscription i ON i.id = d.inscription_id JOIN eleve l ON l.id = i.eleve_id
          WHERE d.id = $1 AND d.ecole_id = $2",
        dispense.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let notes = notes_a_dispenser(&mut cx, &[dispense.0]).await?.len();
    drop(cx);
    let vue = DemandeDispenses {
        groupe: Some(if notes > 0 {
            GroupeDispense::ANoter
        } else if d.date_debut > le {
            GroupeDispense::AVenir
        } else if d.date_fin < le {
            GroupeDispense::Terminees
        } else {
            GroupeDispense::EnCours
        }),
        ..Default::default()
    };
    let mut e = ecran_dispenses(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    if notes > 0 {
        e.a_savoir = Some(format!(
            "{} à passer en « dispensé » pour {} {} : une note « absent » compte zéro.",
            pluriel(notes, "note reste", "notes restent"),
            d.nom,
            d.prenom
        ));
    }
    Ok(e)
}

pub async fn accorder(
    pool: &PgPool,
    ctx: &Contexte,
    demande: &DemandeDispense,
    le: Date,
) -> Result<EcranDispenses, Erreur> {
    let id = accorder_dispense(pool, ctx, demande).await?;
    montrer(pool, ctx, id, "Dispense accordée.".into(), le).await
}

pub async fn modifier(
    pool: &PgPool,
    ctx: &Contexte,
    dispense: DispenseId,
    version: i64,
    demande: &ModificationDispense,
    le: Date,
) -> Result<EcranDispenses, Erreur> {
    modifier_dispense(pool, ctx, dispense, version, demande).await?;
    montrer(pool, ctx, dispense, "Dispense modifiée.".into(), le).await
}

pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeDispenses,
    dispense: DispenseId,
    version: i64,
    le: Date,
) -> Result<EcranDispenses, Erreur> {
    retirer_dispense(pool, ctx, dispense, version).await?;
    let mut e = ecran_dispenses(pool, ctx, vue, le).await?;
    e.fait = Some("Dispense retirée.".into());
    Ok(e)
}

/// Passe en « dispensé » les notes proposées, puis relit l'écran.
pub async fn noter(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &DemandeDispenses,
    dispense: DispenseId,
    le: Date,
) -> Result<EcranDispenses, Erreur> {
    let (n, raison) = noter_dispense(pool, ctx, dispense).await?;
    let mut e = ecran_dispenses(pool, ctx, vue, le).await?;
    e.fait = Some(match n {
        0 => "Aucune note n'a changé.".into(),
        n => format!(
            "{} en « dispensé » : hors de la moyenne.",
            pluriel(n, "note passée", "notes passées")
        ),
    });
    e.a_savoir = raison;
    Ok(e)
}
