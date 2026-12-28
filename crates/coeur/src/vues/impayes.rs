//! « Impayés » (B11, D-069) : les élèves en retard de paiement d'une année, ce qui s'applique
//! à chacun (D68), ses dérogations, et de quoi agir : encaisser, écrire au tuteur, déroger.
//! Les années passées montrent les arriérés (D143, D-033). Le moteur rédige tout.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{CanalExterne, Consequence, PublicMessage};
use domaine::finances::EtatEcheance;
use domaine::id::{AnneeScolaireId, ClasseId, DerogationId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::liste::{ClasseFiltre, PAR_PAGE};
use super::{nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::finances::impayes::{
    DemandeDerogation, accorder_derogation, retirer_derogation, situation,
};
use crate::messages::ecriture::{MessageEcrit, NouveauMessage, ecrire_message};

/// Le groupe choisi par une carte de filtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeImpaye {
    #[default]
    Tous,
    Poursuivis,
    Bulletin,
    Reinscription,
    Derogation,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeImpayes {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    pub groupe: Option<GroupeImpaye>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    pub page: Option<usize>,
}

/// Une année du choix : « 2026-2027 », « 2025-2026 · arriérés ».
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeChoix {
    pub annee: AnneeScolaireId,
    pub libelle: String,
    pub choisie: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteImpaye {
    pub groupe: GroupeImpaye,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Une conséquence qui s'applique, en pastille.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Pastille {
    pub texte: &'static str,
    pub ton: &'static str,
}

/// Une dérogation active.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DerogationLigne {
    pub derogation: DerogationId,
    pub version: i64,
    /// « Bulletin remis malgré l'impayé, jusqu'au 31/01/2027 (Mamadou Bah) : promesse du père ».
    pub texte: String,
}

/// Une conséquence à laquelle on peut déroger pour cet élève.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixDerogation {
    pub consequence: Consequence,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneImpaye {
    /// Pour encaisser et ouvrir la fiche (jamais montrés).
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    pub matricule: Option<String>,
    /// « CM2 A », « Sans classe ».
    pub classe: String,
    /// « BAH Mariama · 622 00 00 00 ».
    pub contact: Option<String>,
    /// « 200 000 GNF en retard ».
    pub impaye: String,
    /// « reste 600 000 GNF sur l'année ».
    pub restant: String,
    /// « depuis le 31/10/2026 · 55 jours ».
    pub depuis: Option<String>,
    pub consequences: Vec<Pastille>,
    pub derogations: Vec<DerogationLigne>,
    pub a_deroger: Vec<ChoixDerogation>,
    /// L'inscription à qui écrire (celle de l'année de travail pour un arriéré), et le texte
    /// proposé ; vide si l'on ne peut pas écrire.
    pub ecrire_a: Option<InscriptionId>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranImpayes {
    pub titre: String,
    /// « 3 élèves en retard · 600 000 GNF ».
    pub resume: String,
    pub annees: Vec<AnneeChoix>,
    pub annee: Option<AnneeScolaireId>,
    /// Sans règle d'impayé : rien n'est bloqué (D-032, point 1).
    pub sans_regle: Option<String>,
    /// Une année passée : les arriérés se paient toujours (D-033).
    pub arrieres: Option<String>,
    pub cartes: Vec<CarteImpaye>,
    pub classes: Vec<ClasseFiltre>,
    pub lignes: Vec<LigneImpaye>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub peut_encaisser: bool,
    pub peut_deroger: bool,
    pub peut_ecrire: bool,
    /// Après une action : « Message déposé pour 1 tuteur. »
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

pub fn pastille(c: Consequence) -> Pastille {
    match c {
        Consequence::Alerte => Pastille {
            texte: "Alerte",
            ton: "attention",
        },
        Consequence::BloquerDelivranceBulletin => Pastille {
            texte: "Bulletin retenu",
            ton: "alerte",
        },
        Consequence::BloquerReinscription => Pastille {
            texte: "Réinscription bloquée",
            ton: "alerte",
        },
        Consequence::SignalerExclusion => Pastille {
            texte: "Exclusion à examiner",
            ton: "alerte",
        },
    }
}

/// Ce que permet une dérogation à la conséquence.
pub fn libelle_derogation(c: Consequence) -> &'static str {
    match c {
        Consequence::Alerte => "Ne plus signaler l'élève",
        Consequence::BloquerDelivranceBulletin => "Remettre le bulletin malgré l'impayé",
        Consequence::BloquerReinscription => "Permettre la réinscription",
        Consequence::SignalerExclusion => "Ne pas signaler pour exclusion",
    }
}

fn texte_derogation(c: Consequence) -> &'static str {
    match c {
        Consequence::Alerte => "Plus d'alerte",
        Consequence::BloquerDelivranceBulletin => "Bulletin remis malgré l'impayé",
        Consequence::BloquerReinscription => "Réinscription permise",
        Consequence::SignalerExclusion => "Pas de signalement pour exclusion",
    }
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

pub(super) async fn annees(
    cx: &mut PgConnection,
    ctx: &Contexte,
    travail: Option<AnneeScolaireId>,
) -> Result<Vec<(AnneeScolaireId, String, bool)>, Erreur> {
    // L'année de travail et les années commencées avant elle (les arriérés).
    Ok(sqlx::query!(
        r#"SELECT s.id, a.libelle, s.date_debut
             FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
            WHERE s.ecole_id = $1 AND s.deleted_at IS NULL
              AND (s.id = $2 OR s.date_debut < coalesce(
                     (SELECT t.date_debut FROM annee_scolaire t WHERE t.id = $2), 'infinity'::date))
            ORDER BY s.date_debut DESC"#,
        ctx.ecole_id.0,
        travail.map(|a| a.0)
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        (
            AnneeScolaireId(r.id),
            r.libelle,
            Some(AnneeScolaireId(r.id)) == travail,
        )
    })
    .collect())
}

/// L'écran des impayés. `impaye.consulter`.
pub async fn ecran_impayes(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeImpayes,
    le: Date,
) -> Result<EcranImpayes, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    droits.exiger("impaye.consulter")?;
    let p = droits.permissions();
    let peut_encaisser = p.contains("paiement.encaisser");
    let peut_deroger = p.contains("impaye.deroger");
    let peut_ecrire = p.contains("message.envoyer");
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?;
    let liste = annees(&mut cx, ctx, travail.as_ref().map(|t| t.0)).await?;
    let choisie = d
        .annee
        .filter(|a| liste.iter().any(|(x, _, _)| x == a))
        .or(travail.as_ref().map(|t| t.0))
        .or(liste.first().map(|(x, _, _)| *x));
    let groupe = d.groupe.unwrap_or_default();
    let filtre = groupe != GroupeImpaye::Tous
        || d.classe.is_some()
        || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty());
    let mut ecran = EcranImpayes {
        titre: "Impayés".into(),
        resume: String::new(),
        annees: liste
            .iter()
            .map(|(a, l, de_travail)| AnneeChoix {
                annee: *a,
                libelle: if *de_travail {
                    l.clone()
                } else {
                    format!("{l} · arriérés")
                },
                choisie: Some(*a) == choisie,
            })
            .collect(),
        annee: choisie,
        sans_regle: None,
        arrieres: None,
        cartes: Vec::new(),
        classes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre,
        peut_encaisser,
        peut_deroger,
        peut_ecrire,
        fait: None,
        bloque: None,
    };
    let Some(annee) = choisie else {
        ecran.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(ecran);
    };
    let (libelle, de_travail) = liste
        .iter()
        .find(|(a, _, _)| *a == annee)
        .map(|(_, l, t)| (l.clone(), *t))
        .unwrap_or_default();
    ecran.titre = format!("Impayés · {libelle}");
    if !de_travail {
        ecran.arrieres = Some(format!(
            "Année {libelle} terminée : ce qui reste dû se paie toujours (arriérés). Selon les règles de cette année-là, une dette peut bloquer la réinscription."
        ));
    }
    let regles: Vec<Consequence> = sqlx::query_scalar!(
        "SELECT DISTINCT consequence FROM politique_impaye
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND actif AND deleted_at IS NULL
          ORDER BY consequence",
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?
    .iter()
    .map(|c| c.parse())
    .collect::<Result<_, _>>()?;
    if regles.is_empty() {
        ecran.sans_regle = Some(
            "Aucune règle d'impayé pour cette année : rien n'est bloqué, les retards sont seulement montrés. Les règles se fixent dans Réglages, Frais et tarifs.".into(),
        );
    }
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

    // Le même tri que la liste des impayés (D-054), puis le compte exact des candidats.
    let candidats = sqlx::query!(
        r#"SELECT DISTINCT i.id AS "id!", i.eleve_id AS "eleve!", e.nom AS "nom!",
                  e.prenom AS "prenom!", i.suffixe_homonyme, e.nom_recherche AS "nom_recherche!",
                  m.matricule AS "matricule?", i.classe_id AS "classe_id?", c.nom AS "classe?",
                  t.nom AS "t_nom?", t.prenom AS "t_prenom?", t.telephone AS "t_telephone?"
             FROM frais_du f
             JOIN annee_scolaire y ON y.id = f.annee_scolaire_id
             JOIN inscription i ON i.eleve_id = f.eleve_id
              AND i.annee_scolaire_id = f.annee_scolaire_id AND i.ecole_id = f.ecole_id
              AND i.deleted_at IS NULL AND i.statut = 'inscrit'
             JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN matricule_ecole m ON m.ecole_id = i.ecole_id AND m.eleve_id = i.eleve_id
             LEFT JOIN LATERAL (SELECT x.nom, x.prenom, x.telephone
                                  FROM tutelle u JOIN tuteur x ON x.id = u.tuteur_id
                                 WHERE u.inscription_id = i.id AND u.contact_principal
                                   AND u.deleted_at IS NULL AND x.deleted_at IS NULL
                                 LIMIT 1) t ON true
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
                      WHERE l.frais_du_id = f.id AND p.statut = 'valide' AND l.deleted_at IS NULL)
            ORDER BY 6"#,
        ctx.ecole_id.0,
        annee.0,
        le
    )
    .fetch_all(&mut *cx)
    .await?;
    // Dérogations actives de l'année, par élève.
    let mut derogs: BTreeMap<Uuid, Vec<(Consequence, DerogationLigne)>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"SELECT d.id, d.version, d.eleve_id, d.consequence, d.motif, d.date_fin,
                  u.prenom || ' ' || u.nom AS "par!"
             FROM derogation_impaye d JOIN utilisateur u ON u.id = d.accordee_par
            WHERE d.ecole_id = $1 AND d.annee_scolaire_id = $2 AND d.statut = 'active'
              AND d.deleted_at IS NULL AND (d.date_fin IS NULL OR d.date_fin >= $3)
            ORDER BY d.created_at"#,
        ctx.ecole_id.0,
        annee.0,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let c: Consequence = r.consequence.parse()?;
        let jusqu = r
            .date_fin
            .map(|f| format!(", jusqu'au {}", date_fr(f)))
            .unwrap_or_default();
        derogs.entry(r.eleve_id).or_default().push((
            c,
            DerogationLigne {
                derogation: DerogationId(r.id),
                version: r.version,
                texte: format!("{}{jusqu} ({}) : {}", texte_derogation(c), r.par, r.motif),
            },
        ));
    }
    // Pour un arriéré : l'inscription de l'élève dans l'année de travail, s'il y en a une.
    let mut actuelles: BTreeMap<Uuid, Uuid> = BTreeMap::new();
    if let (false, Some((t, _, _))) = (de_travail, travail.as_ref()) {
        for r in sqlx::query!(
            "SELECT id, eleve_id FROM inscription
              WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'inscrit'
                AND deleted_at IS NULL",
            ctx.ecole_id.0,
            t.0
        )
        .fetch_all(&mut *cx)
        .await?
        {
            actuelles.insert(r.eleve_id, r.id);
        }
    }

    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    let brut = d.texte.as_deref().map(str::trim).unwrap_or("");
    let (mut tous, mut poursuivis, mut bulletin, mut reinscription, mut avec_derog) =
        (0i64, 0i64, 0i64, 0i64, 0i64);
    let mut total = 0i64;
    let mut choisies = Vec::new();
    let mut vus = BTreeSet::new();
    for c in candidats {
        if !vus.insert(c.id) {
            continue;
        }
        if d.classe.is_some_and(|k| c.classe_id != Some(k.0)) {
            continue;
        }
        if let Some(cle) = &cle {
            let par_matricule = c
                .matricule
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case(brut));
            if !c.nom_recherche.contains(cle.as_str()) && !par_matricule {
                continue;
            }
        }
        let s = situation(&mut cx, ctx.ecole_id, c.id, c.eleve, annee.0, le).await?;
        if s.compte.impaye <= 0 {
            continue;
        }
        let d_eleve = derogs.remove(&c.eleve).unwrap_or_default();
        let a_c = |x: Consequence| s.consequences.contains(&x);
        tous += 1;
        total += s.compte.impaye;
        if !s.consequences.is_empty() {
            poursuivis += 1;
        }
        if a_c(Consequence::BloquerDelivranceBulletin) {
            bulletin += 1;
        }
        if a_c(Consequence::BloquerReinscription) {
            reinscription += 1;
        }
        if !d_eleve.is_empty() {
            avec_derog += 1;
        }
        let garde = match groupe {
            GroupeImpaye::Tous => true,
            GroupeImpaye::Poursuivis => !s.consequences.is_empty(),
            GroupeImpaye::Bulletin => a_c(Consequence::BloquerDelivranceBulletin),
            GroupeImpaye::Reinscription => a_c(Consequence::BloquerReinscription),
            GroupeImpaye::Derogation => !d_eleve.is_empty(),
        };
        if !garde {
            continue;
        }
        // La plus ancienne échéance passée qui n'est pas réglée.
        let plus_ancienne = s
            .compte
            .frais
            .iter()
            .filter(|f| f.statut == domaine::enums::StatutFrais::Actif)
            .flat_map(|f| f.echeances.iter())
            .filter(|e| {
                matches!(e.etat, EtatEcheance::EnRetard) || (e.date_limite < le && e.reste() > 0)
            })
            .map(|e| e.date_limite)
            .min();
        let depuis = plus_ancienne.map(|p| {
            let jours = (le - p).whole_days();
            format!(
                "depuis le {} · {}",
                date_fr(p),
                pluriel(jours, "jour", "jours")
            )
        });
        let nom = nom_affiche(&c.nom, &c.prenom, c.suffixe_homonyme);
        let contact = c.t_nom.as_deref().map(|n| {
            let mut x = nom_affiche(n, c.t_prenom.as_deref().unwrap_or(""), None);
            if let Some(t) = c.t_telephone.as_deref() {
                x.push_str(&format!(" · {}", telephone_affiche(t)));
            }
            x
        });
        let ecrire_a = if de_travail {
            Some(InscriptionId(c.id))
        } else {
            actuelles.get(&c.eleve).copied().map(InscriptionId)
        }
        .filter(|_| peut_ecrire);
        let message = ecrire_a.map(|_| {
            let quand = plus_ancienne
                .map(|p| format!(" (échéance du {})", date_fr(p)))
                .unwrap_or_default();
            if de_travail {
                format!(
                    "Bonjour. Le compte de {nom} présente un retard de paiement de {}{quand}. Merci de passer au bureau de l'école pour le régler. La direction.",
                    gnf(s.compte.impaye)
                )
            } else {
                format!(
                    "Bonjour. Il reste {} à régler pour l'année {libelle} de {nom}. Merci de passer au bureau de l'école. La direction.",
                    gnf(s.compte.impaye)
                )
            }
        });
        let derogees: Vec<Consequence> = d_eleve.iter().map(|(x, _)| *x).collect();
        choisies.push((
            s.compte.impaye,
            LigneImpaye {
                inscription: InscriptionId(c.id),
                eleve: EleveId(c.eleve),
                nom_affiche: nom,
                matricule: c.matricule,
                classe: c.classe.unwrap_or_else(|| "Sans classe".into()),
                contact,
                impaye: format!("{} en retard", gnf(s.compte.impaye)),
                restant: if de_travail {
                    format!("reste {} sur l'année", gnf(s.compte.restant))
                } else {
                    format!("reste dû de {libelle}")
                },
                depuis,
                consequences: s.consequences.iter().map(|x| pastille(*x)).collect(),
                a_deroger: if peut_deroger {
                    regles
                        .iter()
                        .filter(|x| !derogees.contains(x))
                        .map(|x| ChoixDerogation {
                            consequence: *x,
                            libelle: libelle_derogation(*x),
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                derogations: d_eleve.into_iter().map(|(_, l)| l).collect(),
                ecrire_a,
                message,
            },
        ));
    }
    // Le plus gros retard d'abord, comme la liste des impayés.
    choisies.sort_by_key(|l: &(i64, LigneImpaye)| std::cmp::Reverse(l.0));
    let choisies: Vec<LigneImpaye> = choisies.into_iter().map(|(_, l)| l).collect();

    let carte = |g, titre, n: i64, detail: String, ton| CarteImpaye {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    ecran.cartes = vec![
        carte(
            GroupeImpaye::Tous,
            "En retard",
            tous,
            if tous == 0 {
                "personne".into()
            } else {
                gnf(total)
            },
            if tous == 0 { "bon" } else { "attention" },
        ),
        carte(
            GroupeImpaye::Poursuivis,
            "Sous une règle",
            poursuivis,
            if regles.is_empty() {
                "aucune règle".into()
            } else {
                "conséquence active".into()
            },
            if poursuivis == 0 {
                "neutre"
            } else {
                "attention"
            },
        ),
        carte(
            GroupeImpaye::Bulletin,
            "Bulletin retenu",
            bulletin,
            "après paiement".into(),
            if bulletin == 0 { "neutre" } else { "alerte" },
        ),
        carte(
            GroupeImpaye::Reinscription,
            "Réinscription bloquée",
            reinscription,
            "jusqu'au règlement".into(),
            if reinscription == 0 {
                "neutre"
            } else {
                "alerte"
            },
        ),
        carte(
            GroupeImpaye::Derogation,
            "Avec dérogation",
            avec_derog,
            "par la direction".into(),
            "neutre",
        ),
    ];
    ecran.resume = if tous == 0 {
        "Aucun élève en retard de paiement.".into()
    } else {
        format!(
            "{} en retard · {}",
            pluriel(tous, "élève", "élèves"),
            gnf(total)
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
            pluriel(n as i64, "élève", "élèves")
        );
    }
    ecran.vide = (n == 0).then(|| {
        if filtre {
            "Aucun élève ne correspond à ces filtres.".into()
        } else {
            "Aucun élève en retard de paiement : tout le monde est à jour.".into()
        }
    });
    Ok(ecran)
}

/// Accorde une dérogation, puis relit l'écran. `impaye.deroger`.
pub async fn deroger(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeImpayes,
    demande: &DemandeDerogation,
    le: Date,
) -> Result<EcranImpayes, Erreur> {
    accorder_derogation(pool, ctx, demande).await?;
    let mut e = ecran_impayes(pool, ctx, &vue, le).await?;
    e.fait = Some(format!(
        "Dérogation accordée : {}.",
        libelle_derogation(demande.consequence).to_lowercase()
    ));
    Ok(e)
}

/// Retire une dérogation, puis relit l'écran. `impaye.deroger`.
pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeImpayes,
    derogation: DerogationId,
    version: i64,
    le: Date,
) -> Result<EcranImpayes, Erreur> {
    retirer_derogation(pool, ctx, derogation, version).await?;
    let mut e = ecran_impayes(pool, ctx, &vue, le).await?;
    e.fait = Some("Dérogation retirée : la règle s'applique de nouveau.".into());
    Ok(e)
}

/// Écrit aux tuteurs de l'élève (boîte de réception, et les canaux allumés de l'école), puis
/// relit l'écran. `message.envoyer`.
pub async fn ecrire(
    pool: &PgPool,
    ctx: &Contexte,
    vue: DemandeImpayes,
    inscription: InscriptionId,
    contenu: &str,
    le: Date,
) -> Result<EcranImpayes, Erreur> {
    let fait = ecrire_aux_tuteurs(pool, ctx, inscription, "Paiement en retard", contenu).await?;
    let mut e = ecran_impayes(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

/// Dépose un message pour les tuteurs d'un élève (boîte de réception, et les canaux allumés de
/// l'école) et rédige ce qui a été fait : « Message déposé pour 1 tuteur. » `message.envoyer`.
pub(crate) async fn ecrire_aux_tuteurs(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
    objet: &str,
    contenu: &str,
) -> Result<String, Erreur> {
    let mut cx = pool.acquire().await?;
    let annee: Uuid = sqlx::query_scalar!(
        "SELECT annee_scolaire_id FROM inscription
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| Erreur::validation("INSCRIPTION_INCONNUE", "Cette inscription n'existe pas."))?;
    let canaux: Vec<CanalExterne> = crate::messages::reglages::canaux_allumes(&mut cx, ctx).await?;
    drop(cx);
    let m: MessageEcrit = ecrire_message(
        pool,
        ctx,
        &NouveauMessage {
            annee: AnneeScolaireId(annee),
            public: PublicMessage::TuteursEleve,
            inscription: Some(inscription),
            classe: None,
            niveau: None,
            cycle: None,
            objet: Some(objet.into()),
            contenu: contenu.to_owned(),
            canaux_externes: canaux,
            forme_externe: None,
            contact_principal_seulement: false,
        },
    )
    .await?;
    let mut fait = format!(
        "Message déposé pour {}",
        pluriel(m.destinataires as i64, "tuteur", "tuteurs")
    );
    if m.joints_dehors > 0 {
        fait.push_str(&format!(
            ", dont {} aussi par SMS ou WhatsApp",
            nombre(m.joints_dehors as i64)
        ));
    }
    if m.sans_compte > 0 {
        fait.push_str(&format!(
            " ; {} sans compte au portail le lira une fois son compte rattaché",
            nombre(m.sans_compte as i64)
        ));
    }
    fait.push('.');
    Ok(fait)
}
