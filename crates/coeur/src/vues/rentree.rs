//! « Préparer l'année » (D-057, D-107) : les réglages d'une année, dans l'ordre, cochés d'après ce
//! qui existe. L'assistant ne fait rien lui-même et ne bloque rien : chaque étape ouvre l'écran qui
//! la fait. Il suit l'année qu'on prépare ; l'année en cours continue pendant ce temps (D90).

use std::collections::BTreeSet;

use domaine::enums::StatutAnnee;
use domaine::id::AnneeScolaireId;
use sqlx::PgConnection;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::annee::reste_avant_cloture;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::erreur::Erreur;

use super::annee::prochaine;
use super::classes::pluriel;
use super::examens_nationaux::SAISON;
use super::jauge::{Jauge, part};

/// Qui ouvre l'assistant (le catalogue des écrans dit la même chose).
pub const PREPARER: [&str; 4] = [
    "annee.gerer",
    "classe.gerer",
    "finance.parametrer",
    "eleve.gerer",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatEtape {
    Faite,
    AFaire,
    /// Une autre étape vient avant ; `detail` dit laquelle.
    Attend,
}

/// Une étape de la préparation, dans l'ordre où elle se fait.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Etape {
    pub code: &'static str,
    pub titre: String,
    pub etat: EtatEtape,
    /// L'école peut s'en passer.
    pub facultative: bool,
    /// Ce qui est déjà là, ou ce qui manque, en une phrase.
    pub detail: String,
    /// La personne peut la faire, et rien ne la retient.
    pub ouvrable: bool,
    /// À faire, mais pas avec ce compte.
    pub autre_compte: bool,
    /// L'écran où la faire, son année et sa rubrique.
    pub ecran: &'static str,
    pub annee: Option<AnneeScolaireId>,
    pub rubrique: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Chapitre {
    pub code: &'static str,
    pub titre: &'static str,
    /// « 2 sur 3 ».
    pub resume: String,
    pub fait: bool,
    pub etapes: Vec<Etape>,
}

/// Une année qu'on peut préparer ; sans identifiant : elle reste à ouvrir.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeAPreparer {
    pub annee: Option<AnneeScolaireId>,
    pub libelle: String,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranRentree {
    pub titre: &'static str,
    /// « 2027-2028 · rentrée le 04/10/2027, dans 71 jours ».
    pub resume: String,
    pub annees: Vec<AnneeAPreparer>,
    pub avancement: Jauge,
    /// L'étape du bouton « Continuer ».
    pub suivante: Option<&'static str>,
    /// Ce qu'il reste, quand l'essentiel est fait ou que la suite ne dépend pas de la personne.
    pub phrase: Option<String>,
    pub pret: bool,
    pub chapitres: Vec<Chapitre>,
    #[serde(skip)]
    pub(crate) restantes: i64,
    #[serde(skip)]
    pub(crate) pressant: bool,
}

impl EcranRentree {
    pub fn etapes(&self) -> impl Iterator<Item = &Etape> {
        self.chapitres.iter().flat_map(|c| &c.etapes)
    }

    /// Le titre de l'étape du bouton « Continuer ».
    pub(crate) fn titre_suivante(&self) -> Option<&str> {
        let code = self.suivante?;
        self.etapes()
            .find(|e| e.code == code)
            .map(|e| e.titre.as_str())
    }
}

struct Ouverte {
    id: Uuid,
    code: String,
    statut: StatutAnnee,
    debut: Date,
    fin: Date,
}

/// L'année qui s'ouvre ensuite ; une école neuve en a deux au choix.
enum AOuvrir {
    Une(String),
    AuChoix,
}

/// L'année qu'on veut voir.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuelleAnnee {
    /// Celle qui se prépare.
    #[default]
    CelleQuiVient,
    /// La suivante, pas encore ouverte ; ouverte entre-temps, elle-même.
    AOuvrir,
    Celle(AnneeScolaireId),
}

/// L'assistant de l'année demandée, sinon de celle qui se prépare.
pub async fn rentree(
    pool: &PgPool,
    ctx: &Contexte,
    annee: QuelleAnnee,
    le: Date,
) -> Result<EcranRentree, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let permissions = d.permissions();
    if !PREPARER.iter().any(|p| permissions.contains(*p)) {
        d.exiger(PREPARER[0])?;
    }
    lire(&mut cx, ctx, &permissions, annee, le).await
}

pub(crate) async fn lire(
    cx: &mut PgConnection,
    ctx: &Contexte,
    permissions: &BTreeSet<String>,
    voulue: QuelleAnnee,
    le: Date,
) -> Result<EcranRentree, Erreur> {
    let mut ouvertes = Vec::new();
    let voulue_id = match voulue {
        QuelleAnnee::Celle(a) => Some(a.0),
        _ => None,
    };
    let mut connue = voulue_id.is_none();
    for r in sqlx::query!(
        "SELECT s.id, a.code, s.statut, s.date_debut, s.date_fin
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        connue |= voulue_id == Some(r.id);
        let statut: StatutAnnee = r.statut.parse()?;
        if statut != StatutAnnee::Cloturee {
            ouvertes.push(Ouverte {
                id: r.id,
                code: r.code,
                statut,
                debut: r.date_debut,
                fin: r.date_fin,
            });
        }
    }
    if !connue {
        return Err(Erreur::Introuvable {
            entite: "année scolaire",
        });
    }
    // La suivante se prépare quand la dernière année ouverte s'achève (D90) **[HYPOTHÈSE]** :
    // deux mois avant sa fin.
    let s_acheve = ouvertes.last().is_none_or(|a| le > a.fin - SAISON);
    let a_ouvrir = if s_acheve {
        prochaine(cx, ctx, le).await?.map(|o| match &o.choix[..] {
            [une] => AOuvrir::Une(une.annee.clone()),
            _ => AOuvrir::AuChoix,
        })
    } else {
        None
    };
    // Celle qui n'a pas encore démarré d'abord (sauf si ses cours sont finis), sinon celle à
    // ouvrir, sinon la dernière. Une année clôturée ne se prépare plus : on revient à celle-là.
    let position = |f: &dyn Fn(&Ouverte) -> bool| ouvertes.iter().position(f);
    let choisie = match (voulue, &a_ouvrir) {
        (QuelleAnnee::AOuvrir, Some(_)) => None,
        // Elle vient d'être ouverte.
        (QuelleAnnee::AOuvrir, None) => ouvertes.len().checked_sub(1),
        _ => position(&|a| Some(a.id) == voulue_id)
            .or_else(|| position(&|a| a.statut == StatutAnnee::Preparation && le <= a.fin))
            .or_else(|| match a_ouvrir {
                Some(_) => None,
                None => ouvertes.len().checked_sub(1),
            }),
    };
    let annee = choisie.map(|i| &ouvertes[i]);
    let id = annee.map(|a| a.id);
    // Une année d'avant, encore ouverte : elle reste l'année de travail.
    let avant_ouverte = ouvertes
        .iter()
        .rfind(|a| annee.is_none_or(|x| a.debut < x.debut));
    let travail = annee_de_travail(cx, ctx.ecole_id).await?.map(|t| t.0.0);
    let au_travail = id.is_some() && id == travail;

    let r = compter(cx, ctx, id, annee.map(|a| a.debut)).await?;
    let premiere = sqlx::query_scalar!(
        r#"SELECT NOT EXISTS (SELECT 1 FROM annee_scolaire
                               WHERE ecole_id = $1 AND deleted_at IS NULL AND date_fin < $2) AS "x!""#,
        ctx.ecole_id.0,
        annee.map_or(le, |a| a.debut)
    )
    .fetch_one(&mut *cx)
    .await?;
    let demarree = annee.is_some_and(|a| a.statut == StatutAnnee::EnCours);
    let ici = id.map(AnneeScolaireId);
    let compte = |n: i64, un: &str, plusieurs: &str| match n {
        0 => "Rien pour l'instant.".to_owned(),
        n => format!("{}.", pluriel(n, un, plusieurs)),
    };
    // Ce qui retient une étape de l'année : elle n'est pas ouverte, ou l'ancienne court encore.
    let pas_ouverte = id.is_none().then(|| match &a_ouvrir {
        Some(AOuvrir::Une(a)) => format!("Après l'ouverture de {a}."),
        _ => "Après l'ouverture de l'année.".to_owned(),
    });
    let pas_au_travail = pas_ouverte.clone().or_else(|| {
        (!au_travail).then(|| match avant_ouverte {
            Some(a) => format!("Après la clôture de {}.", a.code),
            None => "Quand cette année sera l'année de travail.".to_owned(),
        })
    });
    let apres = |manque: bool, quoi: &str| manque.then(|| format!("Après {quoi}."));

    let etape = |code, titre: String, fait: bool, attend: Option<String>, detail: String| {
        let etat = match (&attend, fait) {
            (_, true) => EtatEtape::Faite,
            (Some(_), _) => EtatEtape::Attend,
            _ => EtatEtape::AFaire,
        };
        let (ecran, droits, rubrique) = ou(code);
        let permis = droits.iter().all(|p| permissions.contains(*p));
        Etape {
            code,
            titre,
            etat,
            facultative: matches!(
                code,
                "jours" | "emploi_du_temps" | "frais" | "modes" | "appareils"
            ),
            detail: match (etat, attend) {
                (EtatEtape::Attend, Some(a)) => a,
                _ => detail,
            },
            ouvrable: permis && etat != EtatEtape::Attend,
            autre_compte: !permis && etat == EtatEtape::AFaire,
            ecran,
            annee: ici,
            // Un geste (ouvrir, clôturer, démarrer) ne se propose qu'à faire : fait, on regarde.
            rubrique: rubrique.filter(|_| ecran != ANNEES || etat == EtatEtape::AFaire),
        }
    };

    let ecole = vec![
        etape(
            "ecole",
            "Situer l'école".into(),
            r.situee,
            None,
            if r.situee {
                "La région, la préfecture et la commune sont connues.".into()
            } else {
                "Dire où se trouve l'école.".into()
            },
        ),
        etape(
            "cycles",
            "Choisir les cycles".into(),
            r.cycles > 0,
            None,
            compte(r.cycles, "cycle", "cycles"),
        ),
    ];
    let les_periodes = vec![
        etape(
            "annee",
            match (&a_ouvrir, id) {
                (Some(AOuvrir::Une(a)), None) => format!("Ouvrir {a}"),
                _ => "Ouvrir l'année".into(),
            },
            id.is_some(),
            None,
            match annee {
                Some(a) => format!("Du {} au {}.", date_fr(a.debut), date_fr(a.fin)),
                None if ouvertes.is_empty() => "Aucune année ouverte.".into(),
                None => "Le programme et les frais sont repris ; l'année en cours continue.".into(),
            },
        ),
        etape(
            "periodes",
            "Poser les périodes".into(),
            r.cycles > 0 && r.cycles_muets == 0 && id.is_some(),
            pas_ouverte
                .clone()
                .or_else(|| apres(r.cycles == 0, "les cycles")),
            if r.cycles_muets > 0 && r.periodes > 0 {
                format!(
                    "{} sans périodes.",
                    pluriel(r.cycles_muets, "cycle encore", "cycles encore")
                )
            } else {
                compte(r.periodes, "période", "périodes")
            },
        ),
        etape(
            "jours",
            "Dire les jours sans cours".into(),
            r.jours > 0,
            pas_ouverte.clone(),
            if r.jours > 0 {
                compte(r.jours, "fermeture prévue", "fermetures prévues")
            } else {
                "Fêtes et vacances proposées.".into()
            },
        ),
    ];
    let classes = vec![
        etape(
            "classes",
            "Créer les classes".into(),
            r.classes > 0,
            pas_ouverte
                .clone()
                .or_else(|| apres(r.periodes == 0, "les périodes")),
            compte(r.classes, "classe", "classes"),
        ),
        etape(
            "programme",
            "Poser le programme".into(),
            r.programme > 0 && r.niveaux_muets == 0,
            pas_ouverte
                .clone()
                .or_else(|| apres(r.cycles == 0, "les cycles")),
            if r.programme > 0 && r.niveaux_muets > 0 {
                format!(
                    "{} sans matières.",
                    pluriel(r.niveaux_muets, "niveau encore", "niveaux encore")
                )
            } else {
                compte(r.programme, "matière au programme", "matières au programme")
            },
        ),
    ];
    let enseignants = vec![
        etape(
            "enseignants",
            "Enregistrer les enseignants".into(),
            r.enseignants > 0,
            None,
            compte(r.enseignants, "enseignant", "enseignants"),
        ),
        etape(
            "attributions",
            "Dire qui enseigne quoi".into(),
            r.classes > 0 && r.classes_sans_enseignant == 0,
            pas_au_travail
                .clone()
                .or_else(|| apres(r.classes == 0, "les classes"))
                .or_else(|| apres(r.programme == 0, "le programme"))
                .or_else(|| apres(r.enseignants == 0, "les enseignants")),
            match (r.classes_sans_enseignant, r.matieres_sans_enseignant) {
                (0, 0) => "Chaque classe a ses enseignants.".into(),
                // Une matière qui manque ne retient pas la rentrée : elle est dite (D-080).
                (0, m) => format!(
                    "{} sans enseignant.",
                    pluriel(m, "matière encore", "matières encore")
                ),
                (c, _) => format!(
                    "{} sans enseignant.",
                    pluriel(c, "classe encore", "classes encore")
                ),
            },
        ),
        etape(
            "emploi_du_temps",
            "Faire l'emploi du temps".into(),
            r.publiees > 0,
            pas_au_travail
                .clone()
                .or_else(|| apres(r.attributions == 0, "le choix des enseignants")),
            if r.publiees > 0 {
                "L'emploi du temps est publié.".into()
            } else if r.semaines > 0 {
                "Commencé, pas encore publié.".into()
            } else {
                "Rien pour l'instant.".into()
            },
        ),
    ];
    let argent = vec![
        etape(
            "frais",
            "Fixer les frais".into(),
            r.tarifs > 0,
            pas_ouverte.clone(),
            compte(r.tarifs, "tarif", "tarifs"),
        ),
        etape(
            "modes",
            "Choisir les modes de paiement".into(),
            r.modes > 0,
            apres(id.is_none() || r.tarifs == 0, "les frais"),
            compte(r.modes, "mode accepté", "modes acceptés"),
        ),
    ];

    // Un mois après la rentrée, ceux qui ne sont pas revenus sont partis (D-044, D-089).
    let attendus = annee.is_some_and(|a| le <= a.debut.saturating_add(REVENIR));
    let a_reinscrire = if attendus { r.a_reinscrire } else { 0 };
    let sans_decision = if attendus { r.sans_decision } else { 0 };
    // Tant que l'ancienne année court, seules les réinscriptions sont ouvertes : elles attendent
    // les décisions. Ensuite, un élève qui attend l'examen national ne retient plus rien.
    let decisions = !au_travail && a_reinscrire == 0 && sans_decision > 0;
    let mut faits: Vec<String> = Vec::new();
    if r.inscrits > 0 {
        faits.push(pluriel(r.inscrits, "élève inscrit", "élèves inscrits"));
    }
    if a_reinscrire > 0 {
        faits.push(format!(
            "{} à réinscrire",
            pluriel(a_reinscrire, "élève", "élèves")
        ));
    }
    if sans_decision > 0 {
        faits.push(pluriel(
            sans_decision,
            "attend encore sa décision",
            "attendent encore leur décision",
        ));
    }
    let faits = match faits.is_empty() {
        true => "Rien pour l'instant.".to_owned(),
        false => format!("{}.", faits.join(", ")),
    };
    let mut eleves = etape(
        "eleves",
        "Inscrire les élèves".into(),
        r.inscrits > 0 && a_reinscrire == 0 && !decisions,
        pas_ouverte
            .clone()
            .or_else(|| {
                decisions.then(|| match r.inscrits {
                    0 => "Après les décisions de fin d'année.".to_owned(),
                    _ => faits.clone(),
                })
            })
            .or_else(|| {
                pas_au_travail
                    .clone()
                    .filter(|_| r.inscrits == 0 && a_reinscrire == 0)
            }),
        faits,
    );
    // Ceux de l'an dernier se réinscrivent d'un geste ; une école qui commence a déjà ses élèves
    // dans des listes ; ensuite, les nouveaux s'inscrivent au guichet.
    if a_reinscrire > 0 || (!au_travail && id.is_some()) {
        eleves.titre = "Réinscrire les élèves".into();
        eleves.ecran = "eleves.reinscrire";
    } else if premiere {
        eleves.ecran = "eleves.importer";
    }
    let eleves = vec![
        eleves,
        etape(
            "repartition",
            "Placer les élèves dans les classes".into(),
            r.inscrits > 0 && r.sans_classe == 0,
            pas_au_travail
                .clone()
                .or_else(|| apres(r.inscrits == 0, "les inscriptions"))
                .or_else(|| apres(r.classes == 0, "les classes")),
            if r.sans_classe == 0 {
                "Chaque élève a sa classe.".into()
            } else {
                format!(
                    "{} sans classe.",
                    pluriel(r.sans_classe, "élève encore", "élèves encore")
                )
            },
        ),
    ];

    let mut depart = vec![etape(
        "appareils",
        "Relier les postes et les téléphones".into(),
        r.appareils > 0,
        None,
        compte(r.appareils, "appareil", "appareils"),
    )];
    if let Some(a) = avant_ouverte.filter(|a| a.debut <= le) {
        let detail = if a.statut == StatutAnnee::Preparation {
            "Elle n'a jamais été démarrée : la démarrer d'abord.".to_owned()
        } else {
            let reste = reste_avant_cloture(cx, a.id.into()).await?;
            match (
                reste.periodes + reste.reouvertures,
                reste.sans_classe,
                reste.sans_decision,
            ) {
                (0, 0, 0) => "Tout est prêt pour la clôturer.".into(),
                (0, 0, d) => format!(
                    "{} de décision de fin d'année.",
                    pluriel(d, "élève n'a pas encore", "élèves n'ont pas encore")
                ),
                (0, c, _) => format!(
                    "{} de classe.",
                    pluriel(c, "élève n'a pas", "élèves n'ont pas")
                ),
                (p, ..) => format!(
                    "{}.",
                    pluriel(p, "période à clôturer", "périodes à clôturer")
                ),
            }
        };
        let mut e = etape(
            "cloture",
            format!("Clôturer {}", a.code),
            false,
            (le <= a.fin).then(|| format!("Quand ses cours seront finis, le {}.", date_fr(a.fin))),
            detail,
        );
        e.annee = Some(a.id.into());
        depart.push(e);
    }
    depart.push(etape(
        "demarrer",
        annee.map_or_else(
            || "Démarrer l'année".into(),
            |a| format!("Démarrer {}", a.code),
        ),
        demarree,
        pas_ouverte.or_else(|| avant_ouverte.map(|a| format!("Après la clôture de {}.", a.code))),
        if demarree {
            "L'année est en cours.".into()
        } else {
            "Quand tout est prêt : elle devient l'année en cours.".into()
        },
    ));

    let chapitres: Vec<Chapitre> = [
        ("ecole", "L'école", ecole),
        ("annee", "L'année", les_periodes),
        ("classes", "Les classes", classes),
        ("enseignants", "Les enseignants", enseignants),
        ("argent", "Les frais", argent),
        ("eleves", "Les élèves", eleves),
        ("depart", "La rentrée", depart),
    ]
    .into_iter()
    .map(|(code, titre, etapes)| {
        let faites = etapes.iter().filter(|e| e.etat == EtatEtape::Faite).count();
        Chapitre {
            code,
            titre,
            resume: format!("{faites} sur {}", etapes.len()),
            fait: faites == etapes.len(),
            etapes,
        }
    })
    .collect();

    let toutes: Vec<&Etape> = chapitres.iter().flat_map(|c| &c.etapes).collect();
    let total = toutes.len() as i64;
    let faites = toutes.iter().filter(|e| e.etat == EtatEtape::Faite).count() as i64;
    let a_faire = |facultative: bool| {
        toutes.iter().filter(move |e| {
            e.etat == EtatEtape::AFaire && e.ouvrable && e.facultative == facultative
        })
    };
    let suivante = a_faire(false).next().or_else(|| a_faire(true).next());
    let suivante = suivante.map(|e| e.code);
    let essentiel_fait = toutes
        .iter()
        .all(|e| e.facultative || e.etat == EtatEtape::Faite);
    // Une fois l'année démarrée, ce qui est facultatif n'est plus réclamé : la carte d'« Aujourd'hui »
    // tombe à zéro.
    let restantes = a_faire(false).count() + if demarree { 0 } else { a_faire(true).count() };
    let ailleurs = toutes.iter().any(|e| e.autre_compte);
    let phrase = if faites == total {
        Some("Tout est prêt.".to_owned())
    } else if essentiel_fait {
        Some("L'essentiel est fait. Le reste est facultatif.".to_owned())
    } else if suivante.is_none() {
        Some(if ailleurs {
            "La suite se fait avec un autre compte.".to_owned()
        } else {
            "Rien à faire pour l'instant : la suite attend.".to_owned()
        })
    } else {
        None
    };
    let resume = match annee {
        // On peut démarrer avant la rentrée.
        Some(a) if a.debut > le => format!(
            "{} · {}rentrée le {}, dans {}",
            a.code,
            if demarree { "démarrée, " } else { "" },
            date_fr(a.debut),
            pluriel((a.debut - le).whole_days(), "jour", "jours")
        ),
        Some(a) if demarree => format!("{} · en cours depuis le {}", a.code, date_fr(a.debut)),
        Some(a) => format!("{} · la rentrée du {} est passée", a.code, date_fr(a.debut)),
        None => match &a_ouvrir {
            Some(AOuvrir::Une(a)) => format!("{a} · à ouvrir"),
            _ => "Aucune année ouverte".to_owned(),
        },
    };
    let mut annees: Vec<AnneeAPreparer> = ouvertes
        .iter()
        .enumerate()
        .map(|(i, a)| AnneeAPreparer {
            annee: Some(a.id.into()),
            libelle: a.code.clone(),
            actif: choisie == Some(i),
        })
        .collect();
    if let Some(a) = a_ouvrir {
        annees.push(AnneeAPreparer {
            annee: None,
            libelle: match a {
                AOuvrir::Une(a) => a,
                AOuvrir::AuChoix => "Nouvelle année".to_owned(),
            },
            actif: choisie.is_none(),
        });
    }
    if annees.len() < 2 {
        annees.clear();
    }
    Ok(EcranRentree {
        titre: "Préparer l'année",
        resume,
        annees,
        avancement: Jauge {
            part: part(faites, total),
            libelle: format!(
                "{} sur {total}",
                pluriel(faites, "étape faite", "étapes faites")
            ),
            ton: if faites == total { "bon" } else { "neutre" },
        },
        suivante,
        phrase,
        pret: essentiel_fait,
        // Rien ne presse tant que l'année d'avant court, ni quand celle-ci a démarré.
        pressant: !demarree && avant_ouverte.is_none_or(|a| le > a.fin),
        restantes: restantes as i64,
        chapitres,
    })
}

const ANNEES: &str = "reglages.annee";

/// Le temps laissé aux familles après la rentrée (D-044, D-089).
pub(crate) const REVENIR: Duration = Duration::days(30);

/// L'écran d'une étape, les droits qu'il faut pour la faire (tous), et la rubrique à ouvrir.
fn ou(code: &str) -> (&'static str, &'static [&'static str], Option<&'static str>) {
    match code {
        "ecole" | "cycles" => ("reglages.ecole", &["ecole.situer"], None),
        "annee" => (ANNEES, &["annee.gerer"], Some("ouvrir")),
        "periodes" => (ANNEES, &["calendrier.gerer"], None),
        "jours" => ("reglages.jours", &["jour_sans_cours.gerer"], None),
        "classes" => ("reglages.classes", &["classe.gerer"], Some("classes")),
        "programme" => ("reglages.classes", &["programme.gerer"], Some("programme")),
        "enseignants" => ("reglages.personnel", &["enseignant.gerer"], None),
        "attributions" => (
            "edt.construire",
            &["emploi_du_temps.gerer", "classe.gerer"],
            Some("enseignants"),
        ),
        "emploi_du_temps" => ("edt.construire", &["emploi_du_temps.gerer"], None),
        "frais" => ("reglages.frais", &["finance.parametrer"], Some("frais")),
        "modes" => ("reglages.frais", &["finance.parametrer"], Some("modes")),
        "eleves" => ("eleves.inscrire", &["eleve.gerer"], None),
        "repartition" => ("eleves.classes", &["repartition.gerer"], None),
        "appareils" => ("reglages.appareils", &["appareil.gerer"], None),
        // Clôturer, démarrer.
        _ => (ANNEES, &["annee.gerer"], Some("passage")),
    }
}

struct Comptes {
    situee: bool,
    cycles: i64,
    cycles_muets: i64,
    periodes: i64,
    jours: i64,
    classes: i64,
    programme: i64,
    niveaux_muets: i64,
    enseignants: i64,
    attributions: i64,
    classes_sans_enseignant: i64,
    matieres_sans_enseignant: i64,
    semaines: i64,
    publiees: i64,
    tarifs: i64,
    modes: i64,
    inscrits: i64,
    sans_classe: i64,
    appareils: i64,
    a_reinscrire: i64,
    sans_decision: i64,
}

/// Ce qui existe déjà. Sans année ouverte, ce qui dépend d'elle vaut zéro.
async fn compter(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Option<Uuid>,
    debut: Option<Date>,
) -> Result<Comptes, Erreur> {
    let avant: Option<Uuid> = match debut {
        Some(d) => {
            sqlx::query_scalar!(
                "SELECT id FROM annee_scolaire WHERE ecole_id = $1 AND date_fin < $2 AND deleted_at IS NULL
                  ORDER BY date_fin DESC LIMIT 1",
                ctx.ecole_id.0,
                d
            )
            .fetch_optional(&mut *cx)
            .await?
        }
        None => None,
    };
    let (a_reinscrire, sans_decision) = match (annee, avant) {
        (Some(a), Some(avant)) => restent_a_reinscrire(cx, ctx, avant, a).await?,
        _ => (0, 0),
    };
    let r = sqlx::query!(
        r#"WITH offerts AS (
               SELECT cycle_id FROM ecole_cycle WHERE ecole_id = $1 AND deleted_at IS NULL
           ), les_classes AS (
               SELECT id, niveau_id, serie_id FROM classe
                WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL
           ), prog AS (
               SELECT id, niveau_id, serie_id, matiere_id FROM programme
                WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL
           ), attribuees AS (
               SELECT t.classe_id, t.programme_id FROM attribution t
                 JOIN les_classes c ON c.id = t.classe_id
                 JOIN enseignant e ON e.id = t.enseignant_id AND e.actif
                WHERE t.deleted_at IS NULL
           ), a_enseigner AS (
               -- La ligne de la série l'emporte (D154), comme dans « Classes et programme ».
               SELECT DISTINCT ON (c.id, p.matiere_id) c.id AS classe_id, p.id AS programme_id
                 FROM les_classes c
                 JOIN prog p ON p.niveau_id = c.niveau_id
                            AND (p.serie_id IS NULL OR p.serie_id = c.serie_id)
                ORDER BY c.id, p.matiere_id, p.serie_id NULLS LAST
           ), eleves AS (
               SELECT count(*) AS n, count(*) FILTER (WHERE classe_id IS NULL) AS sans
                 FROM inscription
                WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'inscrit'
                  AND deleted_at IS NULL
           )
           SELECT
             (SELECT localite_id IS NOT NULL FROM ecole WHERE id = $1) AS "situee!",
             (SELECT count(*) FROM offerts) AS "cycles!",
             (SELECT count(*) FROM offerts o
               WHERE NOT EXISTS (SELECT 1 FROM calendrier k
                                   JOIN calendrier_periode p ON p.calendrier_id = k.id
                                                            AND p.deleted_at IS NULL
                                  WHERE k.annee_scolaire_id = $2 AND k.cycle_id = o.cycle_id
                                    AND k.deleted_at IS NULL)) AS "cycles_muets!",
             (SELECT count(*) FROM calendrier_periode
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "periodes!",
             (SELECT count(*) FROM jour_sans_cours
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "jours!",
             (SELECT count(*) FROM les_classes) AS "classes!",
             (SELECT count(*) FROM prog) AS "programme!",
             (SELECT count(DISTINCT c.niveau_id) FROM les_classes c
               WHERE NOT EXISTS (SELECT 1 FROM prog p WHERE p.niveau_id = c.niveau_id
                                    AND (p.serie_id IS NULL OR p.serie_id = c.serie_id))) AS "niveaux_muets!",
             (SELECT count(*) FROM enseignant
               WHERE ecole_id = $1 AND actif AND deleted_at IS NULL) AS "enseignants!",
             (SELECT count(*) FROM attribuees) AS "attributions!",
             (SELECT count(*) FROM les_classes c
               WHERE NOT EXISTS (SELECT 1 FROM attribuees t WHERE t.classe_id = c.id)) AS "classes_sans_enseignant!",
             (SELECT count(*) FROM a_enseigner x
               WHERE NOT EXISTS (SELECT 1 FROM attribuees t WHERE t.classe_id = x.classe_id
                                    AND t.programme_id = x.programme_id)) AS "matieres_sans_enseignant!",
             (SELECT count(*) FROM version_emploi_du_temps
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "semaines!",
             (SELECT count(*) FROM version_emploi_du_temps
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'publiee'
                 AND deleted_at IS NULL) AS "publiees!",
             (SELECT count(*) FROM tarif
               WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL) AS "tarifs!",
             (SELECT count(*) FROM ecole_mode_paiement
               WHERE ecole_id = $1 AND deleted_at IS NULL) AS "modes!",
             (SELECT n FROM eleves) AS "inscrits!",
             (SELECT sans FROM eleves) AS "sans_classe!",
             (SELECT count(*) FROM appareil
               WHERE ecole_id = $1 AND type IN ('poste', 'mobile') AND actif
                 AND deleted_at IS NULL) AS "appareils!""#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(Comptes {
        situee: r.situee,
        cycles: r.cycles,
        cycles_muets: r.cycles_muets,
        periodes: r.periodes,
        jours: r.jours,
        classes: r.classes,
        programme: r.programme,
        niveaux_muets: r.niveaux_muets,
        enseignants: r.enseignants,
        attributions: r.attributions,
        classes_sans_enseignant: r.classes_sans_enseignant,
        matieres_sans_enseignant: r.matieres_sans_enseignant,
        semaines: r.semaines,
        publiees: r.publiees,
        tarifs: r.tarifs,
        modes: r.modes,
        inscrits: r.inscrits,
        sans_classe: r.sans_classe,
        appareils: r.appareils,
        a_reinscrire,
        sans_decision,
    })
}

/// Les élèves de `avant` pas encore dans `annee` : ceux qu'on peut réinscrire, puis ceux dont la
/// décision (ou l'examen national) manque encore. Un cycle que l'école n'a pas : l'élève s'en va.
pub(crate) async fn restent_a_reinscrire(
    cx: &mut PgConnection,
    ctx: &Contexte,
    avant: Uuid,
    annee: Uuid,
) -> Result<(i64, i64), Erreur> {
    let r = sqlx::query!(
        r#"SELECT count(*) FILTER (WHERE d.decision IN ('admis', 'redouble') AND ec.cycle_id IS NOT NULL) AS "pretes!",
                  count(*) FILTER (WHERE d.id IS NULL OR d.decision = 'en_attente_examen') AS "attendent!"
             FROM inscription i
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN niveau v ON v.id = d.niveau_suivant_id
             LEFT JOIN ecole_cycle ec ON ec.ecole_id = i.ecole_id AND ec.cycle_id = v.cycle_id
                                     AND ec.deleted_at IS NULL
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
              AND NOT EXISTS (SELECT 1 FROM inscription x
                               WHERE x.eleve_id = i.eleve_id AND x.annee_scolaire_id = $3
                                 AND x.deleted_at IS NULL)"#,
        ctx.ecole_id.0,
        avant,
        annee
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok((r.pretes, r.attendent))
}
