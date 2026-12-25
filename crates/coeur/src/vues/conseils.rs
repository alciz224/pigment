//! « Conseils de discipline » (B17, D-075) : noter un conseil tenu (tuteur convoqué au moins
//! la veille, élève entendu, membres, avis motivé, sanction proposée : D117, D124, D-042
//! point 5) et suivre la suite : le conseil propose, une personne habilitée prononce, depuis
//! l'écran « Sanctions ». Le moteur rédige tout.

use domaine::discipline::{CONSEIL, CONSULTER, DEFINITIVE, MAJEURE, MINEURE, Niveau};
use domaine::enums::NatureSanction;
use domaine::id::{ClasseId, ConseilDisciplineId, EleveId, IncidentId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use super::incidents::jour_fr;
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::discipline::sanctions::{DemandeConseil, tenir_conseil};
use crate::discipline::types_de_sanction;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeConseil {
    #[default]
    APrononcer,
    Suivis,
    Tous,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeConseils {
    pub groupe: Option<GroupeConseil>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteConseil {
    pub groupe: GroupeConseil,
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
pub struct LigneConseil {
    pub conseil: ConseilDisciplineId,
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub classe: String,
    /// « Conseil du jeudi 05/11/2026 · suite à : Bagarre ».
    pub titre: String,
    pub membres: String,
    /// « Tuteur convoqué le 03/11/2026 · présent ».
    pub tuteur: String,
    pub tuteur_present: bool,
    /// « Élève entendu » ou « Élève non entendu ».
    pub eleve_entendu: String,
    pub entendu: bool,
    pub avis: String,
    /// « Sanction proposée : Exclusion définitive » ; « Aucune sanction proposée ».
    pub proposition: String,
    /// « Prononcée : Exclusion définitive, à partir du … » ; « Pas encore prononcée. »
    pub suite: String,
    pub ton: &'static str,
    /// La personne peut prononcer la sanction proposée : ouvrir « Sanctions » avec l'élève.
    pub peut_prononcer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranConseils {
    pub titre: String,
    pub resume: String,
    pub cartes: Vec<CarteConseil>,
    pub classes: Vec<ClasseFiltre>,
    /// Les sanctions que le conseil peut proposer.
    pub types: Vec<Choix>,
    pub peut_tenir: bool,
    pub aujourd_hui: Date,
    pub veille: Date,
    pub lignes: Vec<LigneConseil>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveTrouve {
    pub inscription: InscriptionId,
    pub libelle: String,
    /// Les incidents de l'année où l'élève est auteur.
    pub incidents: Vec<Choix>,
}

/// Ce que l'écran envoie pour noter un conseil tenu.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeTenir {
    pub inscription: InscriptionId,
    #[serde(default)]
    pub incident: Option<IncidentId>,
    pub date: Date,
    pub membres: String,
    /// Le jour où le tuteur a été convoqué (au moins la veille du conseil).
    pub tuteur_convoque_le: Date,
    pub tuteur_present: bool,
    pub eleve_entendu: bool,
    pub avis: String,
    #[serde(default)]
    pub sanction_proposee: Option<String>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

struct Droits {
    tenir: bool,
    mineure: bool,
    majeure: bool,
    definitive: bool,
}

async fn droits_de(pool: &PgPool, ctx: &Contexte) -> Result<Droits, Erreur> {
    let mut cx = pool.acquire().await?;
    let p = droits::de(&mut cx, ctx).await?.permissions();
    if !p.contains(CONSEIL) && !p.contains(CONSULTER) {
        return Err(Erreur::interdit(CONSEIL));
    }
    Ok(Droits {
        tenir: p.contains(CONSEIL),
        mineure: p.contains(MINEURE),
        majeure: p.contains(MAJEURE),
        definitive: p.contains(DEFINITIVE),
    })
}

/// L'écran des conseils de discipline.
pub async fn ecran_conseils(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeConseils,
    le: Date,
) -> Result<EcranConseils, Erreur> {
    let dr = droits_de(pool, ctx).await?;
    let groupe = d.groupe.unwrap_or_default();
    let filtre = groupe != GroupeConseil::APrononcer
        || d.classe.is_some()
        || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty());
    let mut ecran = EcranConseils {
        titre: "Conseils de discipline".into(),
        resume: String::new(),
        cartes: Vec::new(),
        classes: Vec::new(),
        types: Vec::new(),
        peut_tenir: dr.tenir,
        aujourd_hui: le,
        veille: le - Duration::days(1),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre,
        fait: None,
        bloque: None,
    };
    let mut cx = pool.acquire().await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        ecran.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(ecran);
    };
    // La sanction la plus lourde d'abord : un conseil précède surtout l'exclusion définitive.
    let mut types = types_de_sanction(pool, ctx).await?;
    types.retain(|t| t.actif);
    types.sort_by_key(|t| (std::cmp::Reverse(t.niveau), cle_de_comparaison(&t.libelle)));
    ecran.types = types
        .iter()
        .map(|t| Choix {
            code: t.code.clone(),
            libelle: t.libelle.clone(),
        })
        .collect();
    ecran.classes = sqlx::query!(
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

    let lignes = sqlx::query!(
        r#"SELECT k.id, k.inscription_id, k.date, k.membres, k.tuteur_convoque_le,
                  k.tuteur_present, k.eleve_entendu, k.avis,
                  i.eleve_id, i.classe_id AS "classe_id?", i.suffixe_homonyme,
                  e.nom, e.prenom, e.nom_recherche, c.nom AS "classe?",
                  f.libelle AS "faute?", t.libelle AS "propose?", t.nature AS "nature?",
                  s.libelle AS "prononcee?", s.date_debut, s.statut AS "statut?"
             FROM conseil_discipline k
             JOIN inscription i ON i.id = k.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN incident n ON n.id = k.incident_id
             LEFT JOIN type_faute f ON f.id = n.type_faute_id
             LEFT JOIN type_sanction t ON t.id = k.type_sanction_propose_id
             LEFT JOIN LATERAL (
                 SELECT ts.libelle, x.date_debut, x.statut
                   FROM sanction x JOIN type_sanction ts ON ts.id = x.type_sanction_id
                  WHERE x.conseil_discipline_id = k.id AND x.deleted_at IS NULL
                  ORDER BY (x.statut = 'prononcee') DESC, x.date_decision DESC, x.id DESC
                  LIMIT 1) s ON true
            WHERE k.ecole_id = $1 AND k.annee_scolaire_id = $2 AND k.deleted_at IS NULL
            ORDER BY k.date DESC, k.id DESC"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;

    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let (mut a_prononcer, mut suivis, mut total) = (0i64, 0i64, 0i64);
    let mut choisies = Vec::new();
    for r in lignes {
        if let Some(k) = d.classe
            && r.classe_id != Some(k.0)
        {
            continue;
        }
        if let Some(cle) = &cle
            && !r.nom_recherche.contains(cle.as_str())
        {
            continue;
        }
        let prononcee = r.statut.as_deref() == Some("prononcee");
        let attend = r.propose.is_some() && !prononcee;
        total += 1;
        if attend {
            a_prononcer += 1;
        } else {
            suivis += 1;
        }
        let garde = match groupe {
            GroupeConseil::APrononcer => attend,
            GroupeConseil::Suivis => !attend,
            GroupeConseil::Tous => true,
        };
        if !garde {
            continue;
        }
        let mut titre = format!("Conseil du {}", jour_fr(r.date));
        if let Some(f) = &r.faute {
            titre.push_str(&format!(" · suite à : {f}"));
        }
        let niveau = r
            .nature
            .as_deref()
            .map(str::parse::<NatureSanction>)
            .transpose()?
            .map(NatureSanction::niveau);
        let peut = match niveau {
            Some(Niveau::Mineure) => dr.mineure,
            Some(Niveau::Majeure) => dr.majeure,
            Some(Niveau::Definitive) => dr.definitive,
            None => false,
        };
        let (suite, ton) = match (&r.prononcee, prononcee) {
            (Some(s), true) => (
                match r.date_debut {
                    Some(j) => format!("Prononcée : {s}, à partir du {}.", date_fr(j)),
                    None => format!("Prononcée : {s}."),
                },
                "bon",
            ),
            (Some(s), false) => (
                format!("{s} prononcée puis annulée."),
                if r.propose.is_some() {
                    "attention"
                } else {
                    "neutre"
                },
            ),
            (None, _) if r.propose.is_some() => ("Pas encore prononcée.".into(), "attention"),
            (None, _) => ("Le conseil n'a proposé aucune sanction.".into(), "neutre"),
        };
        let convoque = r.tuteur_convoque_le.to_offset(time::UtcOffset::UTC).date();
        choisies.push(LigneConseil {
            conseil: ConseilDisciplineId(r.id),
            inscription: InscriptionId(r.inscription_id),
            eleve: EleveId(r.eleve_id),
            nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            classe: r.classe.clone().unwrap_or_else(|| "Sans classe".into()),
            titre,
            membres: r.membres.clone(),
            tuteur: format!(
                "Tuteur convoqué le {} · {}",
                date_fr(convoque),
                if r.tuteur_present {
                    "présent"
                } else {
                    "absent"
                }
            ),
            tuteur_present: r.tuteur_present,
            eleve_entendu: if r.eleve_entendu {
                "Élève entendu".into()
            } else {
                "Élève non entendu".into()
            },
            entendu: r.eleve_entendu,
            avis: r.avis.clone(),
            proposition: match &r.propose {
                Some(t) => format!("Sanction proposée : {t}"),
                None => "Aucune sanction proposée".into(),
            },
            suite,
            ton,
            peut_prononcer: attend && peut,
        });
    }
    let carte = |g, titre, n: i64, detail, ton| CarteConseil {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    ecran.cartes = vec![
        carte(
            GroupeConseil::APrononcer,
            "Sanction à prononcer",
            a_prononcer,
            "proposée, pas encore prononcée",
            if a_prononcer == 0 { "bon" } else { "attention" },
        ),
        carte(
            GroupeConseil::Suivis,
            "Suivis",
            suivis,
            "prononcée ou rien proposé",
            "neutre",
        ),
        carte(GroupeConseil::Tous, "Tous", total, "cette année", "neutre"),
    ];
    ecran.resume = if a_prononcer == 0 {
        format!(
            "Rien en attente · {} cette année",
            pluriel(total, "conseil", "conseils")
        )
    } else {
        format!(
            "{} · {} cette année",
            pluriel(
                a_prononcer,
                "sanction proposée à prononcer",
                "sanctions proposées à prononcer"
            ),
            pluriel(total, "conseil", "conseils")
        )
    };
    let n = choisies.len();
    ecran.pages = n.div_ceil(PAR_PAGE).max(1);
    ecran.page = d.page.unwrap_or(1).clamp(1, ecran.pages);
    let debut = (ecran.page - 1) * PAR_PAGE;
    ecran.lignes = choisies.into_iter().skip(debut).take(PAR_PAGE).collect();
    if n > 0 {
        ecran.compte = format!(
            "{} à {} sur {}",
            debut + 1,
            debut + ecran.lignes.len(),
            pluriel(n as i64, "conseil", "conseils")
        );
    } else {
        ecran.vide = Some(match groupe {
            _ if d.classe.is_some() || cle.is_some() => {
                "Aucun conseil ne correspond à ces filtres.".into()
            }
            GroupeConseil::APrononcer => "Aucune sanction proposée en attente.".into(),
            GroupeConseil::Suivis => "Aucun conseil suivi pour l'instant.".into(),
            GroupeConseil::Tous => "Aucun conseil de discipline cette année.".into(),
        });
    }
    Ok(ecran)
}

/// Les élèves inscrits (nom ou matricule), huit au plus, avec leurs incidents de l'année où
/// ils sont auteurs.
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveTrouve>, Erreur> {
    droits_de(pool, ctx).await?;
    let cle = cle_de_comparaison(texte);
    let brut = texte.trim();
    if cle.len() < 2 && brut.is_empty() {
        return Ok(Vec::new());
    }
    let mut cx = pool.acquire().await?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(Vec::new());
    };
    let lignes = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, c.nom AS "classe?"
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND (e.nom_recherche LIKE '%' || $3 || '%' OR upper(m.matricule) = upper($4))
            ORDER BY e.nom_recherche, i.id
            LIMIT 8"#,
        ctx.ecole_id.0,
        annee.0,
        cle,
        brut
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = lignes.iter().map(|l| l.id).collect();
    let incidents = sqlx::query!(
        r#"SELECT m.inscription_id, i.id, i.date, f.libelle
             FROM implication m JOIN incident i ON i.id = m.incident_id
             JOIN type_faute f ON f.id = i.type_faute_id
            WHERE m.inscription_id = ANY($1) AND m.role = 'auteur' AND m.deleted_at IS NULL
              AND i.deleted_at IS NULL
            ORDER BY i.date DESC, i.id"#,
        &ids
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|r| EleveTrouve {
            inscription: InscriptionId(r.id),
            libelle: format!(
                "{} · {}",
                nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
                r.classe.unwrap_or_else(|| "sans classe".into())
            ),
            incidents: incidents
                .iter()
                .filter(|i| i.inscription_id == r.id)
                .map(|i| Choix {
                    code: i.id.to_string(),
                    libelle: format!("{} du {}", i.libelle, date_fr(i.date)),
                })
                .collect(),
        })
        .collect())
}

/// Note un conseil tenu, puis relit l'écran (groupe « à prononcer » s'il propose une sanction).
pub async fn tenir(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeTenir,
    le: Date,
) -> Result<EcranConseils, Erreur> {
    tenir_conseil(
        pool,
        ctx,
        &DemandeConseil {
            inscription: d.inscription,
            incident: d.incident,
            date: d.date,
            membres: d.membres.clone(),
            // Le jour de la convocation, à midi (heure de Conakry, UTC).
            tuteur_convoque_le: d.tuteur_convoque_le.midnight().assume_utc() + Duration::hours(12),
            tuteur_present: d.tuteur_present,
            eleve_entendu: d.eleve_entendu,
            avis: d.avis.clone(),
            sanction_proposee: d
                .sanction_proposee
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_owned),
        },
    )
    .await?;
    let groupe = if d
        .sanction_proposee
        .as_deref()
        .is_some_and(|c| !c.trim().is_empty())
    {
        GroupeConseil::APrononcer
    } else {
        GroupeConseil::Tous
    };
    let mut e = ecran_conseils(
        pool,
        ctx,
        &DemandeConseils {
            groupe: Some(groupe),
            ..Default::default()
        },
        le,
    )
    .await?;
    e.fait = Some(if groupe == GroupeConseil::APrononcer {
        "Conseil noté. La sanction proposée se prononce maintenant, depuis « Sanctions ».".into()
    } else {
        "Conseil noté.".into()
    });
    Ok(e)
}
