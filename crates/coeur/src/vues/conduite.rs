//! « Notes de conduite » (B18, D-076) : la feuille de conduite d'une classe pour une période
//! (D118, D-043 points 1 à 3). Facultative : l'école l'active ou non. Le moteur rappelle les
//! incidents et les sanctions de la période pour aider, **jamais** pour calculer la note.

use std::collections::BTreeMap;

use domaine::discipline::{CONDUITE, CONDUITE_SIENNES, PARAMETRER};
use domaine::id::{CalendrierPeriodeId, ClasseId, EleveId, InscriptionId};
use domaine::texte::cle_de_comparaison;
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::discipline::conduite::{
    LigneConduite, feuille_de_conduite, reglages_discipline, regler_discipline, saisir_conduite,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeConduite {
    #[default]
    Tous,
    ANoter,
    Notes,
    AvecIncidents,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeConduite {
    pub classe: Option<ClasseId>,
    pub periode: Option<CalendrierPeriodeId>,
    pub groupe: Option<GroupeConduite>,
    pub texte: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseChoix {
    pub classe: ClasseId,
    pub libelle: String,
    /// Son cycle et son niveau, pour s'y retrouver : « Primaire · CM2 ».
    pub groupe: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PeriodeChoix {
    pub periode: CalendrierPeriodeId,
    /// « Trimestre 1 · du 01/10/2026 au 20/12/2026 · en cours ».
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteConduite {
    pub groupe: GroupeConduite,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneConduiteVue {
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom_affiche: String,
    /// « 15,5 » ; vide : pas encore notée.
    pub valeur: String,
    pub appreciation: String,
    pub version: Option<i64>,
    /// « 2 incidents · 1 sanction cette période » ; vide : rien. Une aide, jamais un calcul.
    pub rappel: Option<String>,
    pub ton_rappel: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RefusLigne {
    pub nom_affiche: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranConduite {
    pub titre: String,
    pub resume: String,
    /// La note n'est pas activée cette année : la phrase, et qui peut l'activer.
    pub inactive: Option<String>,
    pub peut_activer: bool,
    /// « Affichée sur le bulletin, hors de la moyenne » ; « Comptée dans la moyenne,
    /// coefficient 1 ».
    pub regle: String,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    pub periodes: Vec<PeriodeChoix>,
    pub periode: Option<CalendrierPeriodeId>,
    /// « sur 20 ».
    pub bareme: String,
    /// « 20 », à côté de chaque case.
    pub note_sur: String,
    pub aide: String,
    /// La période est clôturée pour la classe : lecture seule, avec la phrase.
    pub fermee: Option<String>,
    pub cartes: Vec<CarteConduite>,
    pub lignes: Vec<LigneConduiteVue>,
    pub compte: String,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub refus: Vec<RefusLigne>,
    pub bloque: Option<String>,
}

/// Ce que l'écran envoie : la classe, la période et les lignes changées.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct EnvoiConduite {
    pub classe: ClasseId,
    pub periode: CalendrierPeriodeId,
    pub lignes: Vec<LigneConduite>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn vide(titre: &str) -> EcranConduite {
    EcranConduite {
        titre: titre.into(),
        resume: String::new(),
        inactive: None,
        peut_activer: false,
        regle: String::new(),
        classes: Vec::new(),
        classe: None,
        periodes: Vec::new(),
        periode: None,
        bareme: String::new(),
        note_sur: String::new(),
        aide: String::new(),
        fermee: None,
        cartes: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        vide: None,
        filtre: false,
        fait: None,
        refus: Vec::new(),
        bloque: None,
    }
}

/// L'écran des notes de conduite.
pub async fn ecran_conduite(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeConduite,
    le: Date,
) -> Result<EcranConduite, Erreur> {
    let mut cx = pool.acquire().await?;
    let p = droits::de(&mut cx, ctx).await?.permissions();
    let tout = p.contains(CONDUITE);
    if !tout && !p.contains(CONDUITE_SIENNES) {
        return Err(Erreur::interdit(CONDUITE));
    }
    let mut e = vide("Notes de conduite");
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
        return Ok(e);
    };
    let regles = reglages_discipline(pool, ctx, annee).await?.regles;
    e.regle = if regles.note_conduite_compte_moyenne {
        format!(
            "Comptée dans la moyenne, coefficient {}",
            regles.coefficient_conduite.as_deref().unwrap_or("1")
        )
    } else {
        "Affichée sur le bulletin, hors de la moyenne".into()
    };
    if !regles.note_conduite_active {
        e.peut_activer = p.contains(PARAMETRER);
        e.inactive = Some(if e.peut_activer {
            "L'école n'utilise pas de note de conduite cette année. L'activer : elle sera \
             affichée sur le bulletin, hors de la moyenne (modifiable dans les réglages)."
                .into()
        } else {
            "L'école n'utilise pas de note de conduite cette année.".into()
        });
        return Ok(e);
    }

    // Les classes où la personne saisit : toutes, ou celles dont elle est titulaire (D118).
    e.classes = sqlx::query!(
        r#"SELECT c.id, c.nom, cy.libelle || ' · ' || n.libelle AS "groupe!"
             FROM classe c
             JOIN cycle cy ON cy.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
             LEFT JOIN enseignant t ON t.id = c.titulaire_id AND t.deleted_at IS NULL
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
              AND ($3 OR t.utilisateur_id = $4)
            ORDER BY cy.ordre, n.ordre, c.nom"#,
        ctx.ecole_id.0,
        annee.0,
        tout,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| ClasseChoix {
        classe: ClasseId(c.id),
        libelle: c.nom,
        groupe: c.groupe,
    })
    .collect();
    let Some(classe) = d
        .classe
        .filter(|k| e.classes.iter().any(|c| c.classe == *k))
        .or_else(|| e.classes.first().map(|c| c.classe))
    else {
        e.vide = Some(if tout {
            "Aucune classe cette année.".into()
        } else {
            "Vous n'êtes titulaire d'aucune classe : la conduite se saisit par le titulaire.".into()
        });
        return Ok(e);
    };
    e.classe = Some(classe);

    // Les périodes du calendrier du cycle de la classe ; celle en cours par défaut.
    let periodes = sqlx::query!(
        r#"SELECT cp.id, ph.libelle, cp.date_debut, cp.date_fin,
                  outil_periode_fermee(cp.id, c.id) AS "fermee!"
             FROM classe c
             JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id
                              AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
             JOIN calendrier_periode cp ON cp.calendrier_id = k.id AND cp.deleted_at IS NULL
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE c.id = $1
            ORDER BY cp.date_debut"#,
        classe.0
    )
    .fetch_all(&mut *cx)
    .await?;
    if periodes.is_empty() {
        e.vide = Some("Le calendrier de cette classe n'a pas encore de période.".into());
        return Ok(e);
    }
    e.periodes = periodes
        .iter()
        .map(|r| {
            let mut libelle = format!(
                "{} · du {} au {}",
                r.libelle,
                date_fr(r.date_debut),
                date_fr(r.date_fin)
            );
            if (r.date_debut..=r.date_fin).contains(&le) {
                libelle.push_str(" · en cours");
            } else if r.fermee {
                libelle.push_str(" · clôturée");
            }
            PeriodeChoix {
                periode: CalendrierPeriodeId(r.id),
                libelle,
            }
        })
        .collect();
    let choisie = d
        .periode
        .and_then(|p| periodes.iter().find(|r| r.id == p.0))
        .or_else(|| {
            periodes
                .iter()
                .find(|r| (r.date_debut..=r.date_fin).contains(&le))
        })
        .or_else(|| {
            periodes
                .iter()
                .rev()
                .find(|r| r.date_debut <= le && !r.fermee)
        })
        .or_else(|| periodes.iter().find(|r| !r.fermee))
        .unwrap_or(&periodes[0]);
    let periode = CalendrierPeriodeId(choisie.id);
    e.periode = Some(periode);

    let feuille = feuille_de_conduite(pool, ctx, classe, periode).await?;
    e.bareme = format!("sur {}", feuille.base_notation);
    e.note_sur = feuille.base_notation.to_string();
    e.aide = format!(
        "De 0 à {}. Sans note, l'élève n'est pas pénalisé. Les incidents et sanctions de la \
         période sont rappelés pour aider : la note reste votre choix.",
        feuille.base_notation
    );
    if feuille.periode_fermee {
        e.fermee = Some(
            "Cette période est clôturée pour la classe : la conduite se lit, elle ne se change plus."
                .into(),
        );
    }
    // Les sanctions non annulées décidées dans la période (une aide, comme les incidents).
    let ids: Vec<Uuid> = feuille.eleves.iter().map(|l| l.inscription.0).collect();
    let infos: BTreeMap<Uuid, (Uuid, i64, String)> = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, e.nom_recherche,
                  (SELECT count(*) FROM sanction s
                    WHERE s.inscription_id = i.id AND s.statut <> 'annulee'
                      AND s.deleted_at IS NULL
                      AND s.date_decision BETWEEN $2 AND $3) AS "sanctions!"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
            WHERE i.id = ANY($1)"#,
        &ids,
        choisie.date_debut,
        choisie.date_fin
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.id, (r.eleve_id, r.sanctions, r.nom_recherche)))
    .collect();

    let groupe = d.groupe.unwrap_or_default();
    let cle = d
        .texte
        .as_deref()
        .map(cle_de_comparaison)
        .filter(|c| !c.is_empty());
    e.filtre = groupe != GroupeConduite::Tous || cle.is_some();
    let (mut a_noter, mut notes, mut avec) = (0i64, 0i64, 0i64);
    let total = feuille.eleves.len() as i64;
    for l in feuille.eleves {
        let (eleve, sanctions, recherche) =
            infos
                .get(&l.inscription.0)
                .cloned()
                .unwrap_or((Uuid::nil(), 0, String::new()));
        let notee = l.valeur.is_some();
        let signale = l.incidents_periode > 0 || sanctions > 0;
        if notee {
            notes += 1;
        } else {
            a_noter += 1;
        }
        if signale {
            avec += 1;
        }
        let garde = match groupe {
            GroupeConduite::Tous => true,
            GroupeConduite::ANoter => !notee,
            GroupeConduite::Notes => notee,
            GroupeConduite::AvecIncidents => signale,
        };
        if !garde
            || cle
                .as_ref()
                .is_some_and(|c| !recherche.contains(c.as_str()))
        {
            continue;
        }
        let mut morceaux = Vec::new();
        if l.incidents_periode > 0 {
            morceaux.push(pluriel(l.incidents_periode, "incident", "incidents"));
        }
        if sanctions > 0 {
            morceaux.push(pluriel(sanctions, "sanction", "sanctions"));
        }
        e.lignes.push(LigneConduiteVue {
            inscription: l.inscription,
            eleve: EleveId(eleve),
            nom_affiche: nom_affiche(&l.nom, &l.prenom, l.suffixe_homonyme),
            valeur: l.valeur.map(|v| v.to_string()).unwrap_or_default(),
            appreciation: l.appreciation.unwrap_or_default(),
            version: l.version,
            rappel: (!morceaux.is_empty())
                .then(|| format!("{} cette période", morceaux.join(" · "))),
            ton_rappel: if sanctions > 0 { "alerte" } else { "attention" },
        });
    }
    let carte = |g, titre, n: i64, detail, ton| CarteConduite {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton,
        actif: groupe == g,
    };
    e.cartes = vec![
        carte(
            GroupeConduite::Tous,
            "Élèves",
            total,
            "dans la classe",
            "neutre",
        ),
        carte(
            GroupeConduite::ANoter,
            "À noter",
            a_noter,
            "sans note",
            if a_noter == 0 { "bon" } else { "attention" },
        ),
        carte(GroupeConduite::Notes, "Notés", notes, "note saisie", "bon"),
        carte(
            GroupeConduite::AvecIncidents,
            "Incidents",
            avec,
            "ou sanctions",
            "neutre",
        ),
    ];
    let libelle_periode = choisie.libelle.clone();
    e.resume = if total == 0 {
        format!("{libelle_periode} · aucun élève dans la classe")
    } else if a_noter == 0 {
        format!("{libelle_periode} · tous les élèves sont notés")
    } else {
        format!(
            "{libelle_periode} · {} sur {total}",
            pluriel(a_noter, "élève à noter", "élèves à noter")
        )
    };
    let n = e.lignes.len() as i64;
    if n > 0 {
        e.compte = pluriel(n, "élève", "élèves");
    } else {
        e.vide = Some(match groupe {
            _ if total == 0 => "Aucun élève dans cette classe.".into(),
            _ if cle.is_some() => "Aucun élève ne correspond à cette recherche.".into(),
            GroupeConduite::ANoter => "Tous les élèves sont notés.".into(),
            GroupeConduite::Notes => "Aucune note saisie pour cette période.".into(),
            GroupeConduite::AvecIncidents => "Aucun incident ni sanction cette période.".into(),
            GroupeConduite::Tous => "Aucun élève dans cette classe.".into(),
        });
    }
    Ok(e)
}

/// Enregistre les lignes changées ; une ligne refusée n'empêche pas les autres (D-043).
pub async fn enregistrer(
    pool: &PgPool,
    ctx: &Contexte,
    envoi: &EnvoiConduite,
    le: Date,
) -> Result<EcranConduite, Erreur> {
    let bilan = saisir_conduite(pool, ctx, envoi.classe, envoi.periode, &envoi.lignes).await?;
    let mut e = ecran_conduite(
        pool,
        ctx,
        &DemandeConduite {
            classe: Some(envoi.classe),
            periode: Some(envoi.periode),
            ..Default::default()
        },
        le,
    )
    .await?;
    let noms: BTreeMap<InscriptionId, String> = e
        .lignes
        .iter()
        .map(|l| (l.inscription, l.nom_affiche.clone()))
        .collect();
    let faites = bilan.enregistrees.len() as i64;
    e.fait = (faites > 0).then(|| {
        format!(
            "{} pour {}.",
            if faites > 1 {
                "Notes de conduite enregistrées"
            } else {
                "Note de conduite enregistrée"
            },
            pluriel(faites, "élève", "élèves")
        )
    });
    e.refus = bilan
        .refus
        .into_iter()
        .map(|r| RefusLigne {
            nom_affiche: noms
                .get(&r.inscription)
                .cloned()
                .unwrap_or_else(|| "Un élève".into()),
            message: r.message,
        })
        .collect();
    Ok(e)
}

/// Active la note de conduite de l'année, affichée hors de la moyenne (`discipline.parametrer`).
pub async fn activer(pool: &PgPool, ctx: &Contexte, le: Date) -> Result<EcranConduite, Erreur> {
    let annee = {
        let mut cx = pool.acquire().await?;
        annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .ok_or(Erreur::Introuvable {
                entite: "année scolaire",
            })?
            .0
    };
    let vues = reglages_discipline(pool, ctx, annee).await?;
    let mut r = vues.regles;
    r.note_conduite_active = true;
    regler_discipline(pool, ctx, annee, vues.version, &r).await?;
    let mut e = ecran_conduite(pool, ctx, &DemandeConduite::default(), le).await?;
    e.fait = Some(format!(
        "Note de conduite activée : {}.",
        e.regle.to_lowercase()
    ));
    Ok(e)
}
