//! « Demandes des parents » (B43, D-102) : ce que les familles envoient depuis leur portail
//! (D78), la plus ancienne d'abord, et ce que la personne peut en faire ici. Accepter applique
//! le changement avec les permissions de qui répond (D-036) ; un recours se tranche par qui
//! peut annuler une sanction (D117). L'écran ne propose que ce qui peut aboutir, et dit
//! pourquoi quand il ne propose rien.

use domaine::discipline::ANNULER;
use domaine::enums::{
    DemiJournee, LienTutelle, StatutAbsence, StatutAnnee, StatutInscription, StatutReponse,
    StatutSanction, TypeAbsence, TypeDemande,
};
use domaine::id::{AnneeScolaireId, ClasseId, DemandePortailId, EleveId, InscriptionId};
use domaine::portail::{EtatDemande, etat_demande, hors_delai};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::absences_suivi::{Choix as ChoixMotif, demi, texte_decision};
use super::classes::Renvoi;
use super::ecrire_parents::heure_fr;
use super::impayes::{AnneeChoix, annees};
use super::incidents::jour_fr;
use super::liste::{ClasseFiltre, PAR_PAGE};
use super::suivi_envois::{Choix, Pastille};
use super::{lien_texte, nom_affiche, telephone_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::assiduite::lecture::motifs_absence;
use crate::contexte::Contexte;
use crate::portail::demandes::{Decision, TRAITER, prendre_en_charge, traiter_demande};

/// À partir de combien de jours une demande attend trop **[HYPOTHÈSE]**.
const JOURS_D_ATTENTE: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeDemande {
    #[default]
    ATraiter,
    /// Sans réponse depuis trois jours ou plus.
    EnRetard,
    Terminees,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct VueDemandes {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    pub groupe: Option<GroupeDemande>,
    pub type_demande: Option<TypeDemande>,
    pub classe: Option<ClasseId>,
    pub texte: Option<String>,
    /// Les demandes d'un seul élève (ouvert depuis ses absences).
    pub inscription: Option<InscriptionId>,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteDemande {
    pub groupe: GroupeDemande,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Le geste qui répond « oui », tel qu'il s'appelle pour cette demande.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Accepter {
    /// « Justifier l'absence », « Changer le numéro », « Répondre que c'est fait ».
    pub bouton: &'static str,
    /// Ce qui va se passer, avant de confirmer.
    pub aide: String,
    /// Il faut choisir le motif de l'absence ; celui du parent est déjà choisi.
    pub choisir_motif: bool,
    pub motif: Option<String>,
    /// Une réponse déjà écrite, à garder ou à changer.
    pub reponse: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDemande {
    pub demande: DemandePortailId,
    pub type_demande: TypeDemande,
    /// « Justifier une absence », « Changer de numéro ».
    pub titre: &'static str,
    pub nom_affiche: String,
    /// « CM2 A », « Sans classe », avec l'année si ce n'est pas celle de travail.
    pub classe: String,
    pub eleve: EleveId,
    /// « BAH Mariama (mère) · 622 00 02 11 ».
    pub parent: String,
    /// « Absence du lundi 02/11/2026, matin », « 622 00 02 11 devient 628 11 22 33 ».
    pub sujet: Option<String>,
    /// Ce que le parent a écrit.
    pub contenu: Option<String>,
    /// « Motif proposé : Maladie ».
    pub motif: Option<String>,
    pub recue: String,
    pub etat: Pastille,
    /// « Attend depuis 4 jours ».
    pub attente: Option<Pastille>,
    /// Ce qu'il faut savoir avant de répondre, une phrase par ligne.
    pub a_savoir: Vec<String>,
    /// « Mamadou Bah, le 29/12/2026 à 10 h 12 : « … » ».
    pub reponse: Option<String>,
    pub prendre: bool,
    pub accepter: Option<Accepter>,
    pub refuser: bool,
    /// Un message : on y répond, ou on le classe.
    pub repondre: bool,
    pub pourquoi_pas: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranDemandes {
    pub titre: &'static str,
    /// « 2026-2027 · 4 demandes à traiter · reçues jusqu'au 29/12/2026 à 9 h 50 ».
    pub resume: String,
    pub annees: Vec<AnneeChoix>,
    pub annee: Option<AnneeScolaireId>,
    pub hors_ligne: Option<Renvoi>,
    pub cartes: Vec<CarteDemande>,
    pub types: Vec<Choix<TypeDemande>>,
    pub classes: Vec<ClasseFiltre>,
    pub motifs: Vec<ChoixMotif>,
    pub lignes: Vec<LigneDemande>,
    pub compte: String,
    pub page: usize,
    pub pages: usize,
    pub vide: Option<String>,
    pub filtre: bool,
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

fn accorder(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn titre(t: TypeDemande) -> &'static str {
    match t {
        TypeDemande::JustificationAbsence => "Justifier une absence",
        TypeDemande::ModificationContact => "Changer de numéro",
        TypeDemande::RecoursSanction => "Contester une sanction",
        TypeDemande::Message => "Message",
    }
}

/// Ce que la personne peut faire.
struct Pouvoirs {
    justifier: bool,
    hors_delai: bool,
    fiche: bool,
    annuler: bool,
}

/// Une demande lue en base, avec ce qu'elle vise aujourd'hui.
struct Lue {
    id: Uuid,
    genre: TypeDemande,
    etat: EtatDemande,
    contenu: String,
    envoyee_le: OffsetDateTime,
    telephone_propose: Option<String>,
    annee: Uuid,
    libelle_annee: String,
    close: bool,
    delai: i16,
    eleve: Uuid,
    nom: String,
    prenom: String,
    suffixe: Option<i16>,
    statut_inscription: Option<String>,
    nom_classe: Option<String>,
    niveau: Option<String>,
    t_nom: String,
    t_prenom: String,
    t_telephone: Option<String>,
    lien: Option<String>,
    portail: bool,
    motif_code: Option<String>,
    motif: Option<String>,
    absence_date: Option<Date>,
    absence_demi: Option<String>,
    absence_type: Option<String>,
    absence_statut: Option<String>,
    /// La période de l'absence est clôturée : la base refuse qu'on la justifie (D51).
    periode_close: bool,
    sanction: Option<String>,
    sanction_statut: Option<String>,
    sanction_debut: Option<Date>,
    sanction_fin: Option<Date>,
    sanction_decision: Option<Date>,
    sanction_motif: Option<String>,
    par: Option<String>,
    reponse: Option<String>,
    traitee_le: Option<OffsetDateTime>,
}

/// L'écran. `demande_portail.traiter`.
pub async fn ecran_demandes(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueDemandes,
    maintenant: OffsetDateTime,
) -> Result<EcranDemandes, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(TRAITER)?;
    let pouvoirs = Pouvoirs {
        justifier: d.exiger("absence.justifier").is_ok(),
        hors_delai: d.exiger("absence.justifier_hors_delai").is_ok(),
        fiche: d.exiger("eleve.gerer").is_ok(),
        annuler: d.exiger(ANNULER).is_ok(),
    };
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?.map(|a| a.0);
    let liste = annees(&mut cx, ctx, travail).await?;
    let choisie = vue
        .annee
        .filter(|a| liste.iter().any(|(x, _, _)| x == a))
        .or(travail)
        .or(liste.first().map(|(x, _, _)| *x));
    let texte = vue
        .texte
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let groupe = vue.groupe.unwrap_or_default();
    // Le dernier échange avec le cloud : ce qui est arrivé, et jusqu'à quand.
    let liaison = sqlx::query!(
        r#"SELECT p.reussie_le AS "reussie_le?"
             FROM liaison_cloud l LEFT JOIN passe_synchro p ON p.id = l.id"#
    )
    .fetch_optional(&mut *cx)
    .await?;
    let mut e = EcranDemandes {
        titre: "Demandes des parents",
        resume: String::new(),
        annees: liste
            .iter()
            .map(|(a, l, _)| AnneeChoix {
                annee: *a,
                libelle: l.clone(),
                choisie: Some(*a) == choisie,
            })
            .collect(),
        annee: choisie,
        hors_ligne: liaison.is_none().then(|| Renvoi {
            phrase: "L'école n'est pas reliée au cloud : aucune nouvelle demande ne peut arriver."
                .into(),
            ecran: "reglages.synchro",
            bouton: "Relier l'école",
        }),
        cartes: Vec::new(),
        types: [
            TypeDemande::JustificationAbsence,
            TypeDemande::ModificationContact,
            TypeDemande::RecoursSanction,
            TypeDemande::Message,
        ]
        .into_iter()
        .map(|t| Choix {
            valeur: t,
            libelle: match t {
                TypeDemande::JustificationAbsence => "Absences à justifier",
                TypeDemande::ModificationContact => "Numéros à changer",
                TypeDemande::RecoursSanction => "Sanctions contestées",
                TypeDemande::Message => "Messages",
            },
        })
        .collect(),
        classes: Vec::new(),
        motifs: Vec::new(),
        lignes: Vec::new(),
        compte: String::new(),
        page: 1,
        pages: 1,
        vide: None,
        filtre: groupe != GroupeDemande::ATraiter
            || vue.type_demande.is_some()
            || vue.classe.is_some()
            || vue.inscription.is_some()
            || texte.is_some(),
        fait: None,
        bloque: None,
    };
    let Some(annee) = choisie else {
        e.bloque = Some("Ouvrir l'année scolaire d'abord.".into());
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
    e.motifs = motifs_absence(pool)
        .await?
        .into_iter()
        .map(|m| ChoixMotif {
            code: m.code,
            libelle: m.libelle,
        })
        .collect();
    e.motifs
        .sort_by_key(|m| (m.code == "AUTRE", cle_de_comparaison(&m.libelle)));

    let eleve = match vue.inscription {
        None => None,
        Some(i) => sqlx::query_scalar!(
            "SELECT eleve_id FROM inscription WHERE id = $1 AND ecole_id = $2",
            i.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .or(Some(Uuid::nil())),
    };
    let mots: Vec<String> = texte
        .map(cle_de_comparaison)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut lues = reperer(&mut cx, ctx, annee, choisie == travail).await?;
    lues.retain(|l| {
        vue.type_demande.is_none_or(|t| t == l.genre)
            && vue.classe.is_none_or(|c| Some(c.0) == l.classe)
            && eleve.is_none_or(|x| x == l.eleve)
            && (mots.is_empty()
                || texte
                    .zip(l.matricule.as_deref())
                    .is_some_and(|(t, m)| m.eq_ignore_ascii_case(t))
                || trouve(&mots, &l.nom_recherche)
                || l.t_recherche.as_deref().is_some_and(|t| trouve(&mots, t))
                || trouve(&mots, &cle_de_comparaison(&l.contenu)))
    });
    let combien =
        |g| i64::try_from(lues.iter().filter(|l| l.dans(g, maintenant)).count()).unwrap_or(0);
    let (ouvertes, retard, terminees) = (
        combien(GroupeDemande::ATraiter),
        combien(GroupeDemande::EnRetard),
        combien(GroupeDemande::Terminees),
    );
    let nouvelles = i64::try_from(
        lues.iter()
            .filter(|l| l.etat == EtatDemande::Envoyee)
            .count(),
    )
    .unwrap_or(0);
    let carte = |g, titre, n: i64, detail: String, ton| CarteDemande {
        groupe: g,
        titre,
        nombre: nombre(n),
        detail,
        ton: if n == 0 { "neutre" } else { ton },
        actif: g == groupe,
    };
    e.cartes = vec![
        carte(
            GroupeDemande::ATraiter,
            "À traiter",
            ouvertes,
            if ouvertes == 0 {
                "tout a sa réponse".into()
            } else if nouvelles == 0 {
                "quelqu'un s'en occupe".into()
            } else {
                accorder(nouvelles, "pas encore vue", "pas encore vues")
            },
            "attention",
        ),
        carte(
            GroupeDemande::EnRetard,
            "En retard",
            retard,
            format!("depuis {JOURS_D_ATTENTE} jours ou plus"),
            "alerte",
        ),
        carte(
            GroupeDemande::Terminees,
            "Terminées",
            terminees,
            "répondues ou retirées".into(),
            "neutre",
        ),
    ];
    let libelle_annee = liste
        .iter()
        .find(|(a, _, _)| *a == annee)
        .map_or("", |(_, l, _)| l.as_str());
    e.resume = format!(
        "{libelle_annee} · {}{}",
        if ouvertes == 0 {
            "rien à traiter".into()
        } else {
            format!("{} à traiter", accorder(ouvertes, "demande", "demandes"))
        },
        liaison
            .and_then(|l| l.reussie_le)
            .map(|t| format!(" · reçues jusqu'au {}", heure_fr(t)))
            .unwrap_or_default()
    );
    lues.retain(|l| l.dans(groupe, maintenant));
    if lues.is_empty() {
        let cherche = vue.type_demande.is_some()
            || vue.classe.is_some()
            || vue.inscription.is_some()
            || texte.is_some();
        e.vide = Some(
            match groupe {
                _ if cherche => "Aucune demande ne correspond.",
                GroupeDemande::ATraiter => "Aucune demande n'attend de réponse.",
                GroupeDemande::EnRetard => "Aucune demande n'attend depuis longtemps.",
                GroupeDemande::Terminees => "Aucune demande terminée pour l'instant.",
            }
            .into(),
        );
        return Ok(e);
    }
    // À traiter : la plus ancienne d'abord (D-036) ; terminées : la dernière d'abord.
    if groupe == GroupeDemande::Terminees {
        lues.sort_by_key(|l| (std::cmp::Reverse(l.finie_le), l.id));
    }
    let n = lues.len();
    e.pages = n.div_ceil(PAR_PAGE);
    e.page = vue.page.unwrap_or(1).clamp(1, e.pages);
    e.compte = accorder(i64::try_from(n).unwrap_or(0), "demande", "demandes");
    let ids: Vec<Uuid> = lues
        .iter()
        .skip((e.page - 1) * PAR_PAGE)
        .take(PAR_PAGE)
        .map(|l| l.id)
        .collect();
    e.lignes = lire(&mut cx, ctx, &ids)
        .await?
        .into_iter()
        .map(|l| ligne(l, &pouvoirs, travail, maintenant))
        .collect::<Result<_, _>>()?;
    Ok(e)
}

fn trouve(mots: &[String], ou: &str) -> bool {
    mots.iter().all(|m| ou.contains(m.as_str()))
}

/// Ce qu'il faut pour compter, chercher et trier : toutes les demandes, sans leur détail.
struct Reperee {
    id: Uuid,
    genre: TypeDemande,
    etat: EtatDemande,
    contenu: String,
    envoyee_le: OffsetDateTime,
    finie_le: OffsetDateTime,
    eleve: Uuid,
    nom_recherche: String,
    matricule: Option<String>,
    classe: Option<Uuid>,
    t_recherche: Option<String>,
}

impl Reperee {
    fn dans(&self, g: GroupeDemande, maintenant: OffsetDateTime) -> bool {
        match g {
            GroupeDemande::ATraiter => ouverte(self.etat),
            GroupeDemande::EnRetard => {
                ouverte(self.etat) && jours(self.envoyee_le, maintenant) >= JOURS_D_ATTENTE
            }
            GroupeDemande::Terminees => !ouverte(self.etat),
        }
    }
}

fn ouverte(e: EtatDemande) -> bool {
    matches!(e, EtatDemande::Envoyee | EtatDemande::PriseEnCharge)
}

fn jours(depuis: OffsetDateTime, maintenant: OffsetDateTime) -> i64 {
    (maintenant.date() - depuis.date()).whole_days().max(0)
}

/// Les demandes de l'année choisie ; depuis l'année de travail, celles qui attendent dans une
/// autre année encore ouverte s'y ajoutent : elles n'ont pas d'autre endroit où se voir.
async fn reperer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    et_les_ouvertes: bool,
) -> Result<Vec<Reperee>, Erreur> {
    sqlx::query!(
        r#"SELECT d.id, d.type AS genre, d.contenu, d.envoyee_le, d.retiree_le, i.eleve_id,
                  e.nom_recherche AS "nom_recherche!", mat.matricule AS "matricule?",
                  k.classe_id AS "classe?", u.nom_recherche AS t_recherche,
                  r.statut AS "reponse_statut?", r.traitee_le AS "traitee_le?"
             FROM demande_portail d
             JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
             JOIN inscription i ON i.id = d.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             JOIN tuteur u ON u.id = d.tuteur_id
             LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id AND r.deleted_at IS NULL
             LEFT JOIN LATERAL (SELECT z.classe_id
                                  FROM inscription z
                                 WHERE z.eleve_id = i.eleve_id AND z.ecole_id = d.ecole_id
                                   AND z.annee_scolaire_id = d.annee_scolaire_id
                                   AND z.deleted_at IS NULL
                                 ORDER BY (z.statut = 'inscrit') DESC, z.date_entree DESC, z.id DESC
                                 LIMIT 1) k ON true
             LEFT JOIN matricule_ecole mat ON mat.ecole_id = d.ecole_id AND mat.eleve_id = i.eleve_id
            WHERE d.ecole_id = $1 AND d.deleted_at IS NULL
              AND (d.annee_scolaire_id = $2
                   OR ($3 AND y.statut <> 'cloturee' AND d.retiree_le IS NULL
                       AND coalesce(r.statut, 'prise_en_charge') = 'prise_en_charge'))
            ORDER BY d.envoyee_le, d.id"#,
        ctx.ecole_id.0,
        annee.0,
        et_les_ouvertes
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let reponse: Option<StatutReponse> =
            l.reponse_statut.as_deref().map(str::parse).transpose()?;
        let etat = etat_demande(reponse, l.retiree_le.is_some());
        Ok(Reperee {
            id: l.id,
            genre: l.genre.parse()?,
            etat,
            contenu: l.contenu,
            envoyee_le: l.envoyee_le,
            finie_le: match etat {
                EtatDemande::Retiree => l.retiree_le,
                _ => l.traitee_le,
            }
            .unwrap_or(l.envoyee_le),
            eleve: l.eleve_id,
            nom_recherche: l.nom_recherche,
            matricule: l.matricule,
            classe: l.classe,
            t_recherche: l.t_recherche,
        })
    })
    .collect()
}

/// Le détail des demandes d'une page, dans l'ordre donné, avec ce qu'elles visent aujourd'hui.
async fn lire(cx: &mut PgConnection, ctx: &Contexte, ids: &[Uuid]) -> Result<Vec<Lue>, Erreur> {
    sqlx::query!(
        r#"SELECT d.id, d.type AS genre, d.contenu, d.envoyee_le, d.retiree_le, d.telephone_propose,
                  d.annee_scolaire_id, an.libelle AS libelle_annee, y.statut AS annee_statut,
                  y.delai_justification_jours AS delai,
                  i.eleve_id, e.nom, e.prenom,
                  k.suffixe_homonyme AS "suffixe?",
                  k.statut AS "statut_inscription?", c.nom AS "nom_classe?",
                  ni.libelle AS "niveau?",
                  u.nom AS t_nom, u.prenom AS t_prenom,
                  u.telephone AS t_telephone, tu.lien AS "lien?",
                  coalesce(tu.acces_portail AND u.utilisateur_id = d.auteur_id, false) AS "portail!",
                  m.code AS "motif_code?", m.libelle AS "motif?",
                  coalesce(x.date, o.date) AS "absence_date?",
                  coalesce(x.demi_journee, o.demi_journee) AS "absence_demi?",
                  coalesce(x.type, o.type) AS "absence_type?", x.statut AS "absence_statut?",
                  -- Lu sans verrou : `outil_periode_fermee` en pose, elle sert aux écritures.
                  EXISTS (SELECT 1 FROM calendrier_periode cp
                           WHERE cp.id = periode_de_la_classe(x.classe_id, x.date) AND cp.cloturee
                             AND NOT EXISTS (SELECT 1 FROM reouverture_periode ro
                                              WHERE ro.calendrier_periode_id = cp.id
                                                AND ro.classe_id = x.classe_id
                                                AND ro.fermee_le IS NULL
                                                AND ro.deleted_at IS NULL)) AS "periode_close!",
                  ts.libelle AS "sanction?", s.statut AS "sanction_statut?",
                  s.date_debut AS "sanction_debut?", s.date_fin AS "sanction_fin?",
                  s.date_decision AS "sanction_decision?", s.motif AS "sanction_motif?",
                  r.statut AS "reponse_statut?", r.reponse AS "reponse?", r.traitee_le AS "traitee_le?",
                  p.prenom || ' ' || p.nom AS "par?"
             FROM demande_portail d
             JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
             JOIN annee an ON an.id = y.annee_id
             JOIN inscription i ON i.id = d.inscription_id
             JOIN eleve e ON e.id = i.eleve_id
             JOIN tuteur u ON u.id = d.tuteur_id
             LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id AND r.deleted_at IS NULL
             LEFT JOIN utilisateur p ON p.id = r.traitee_par
             -- L'élève a pu changer de classe depuis : sa place d'aujourd'hui.
             LEFT JOIN LATERAL (SELECT z.id, z.classe_id, z.niveau_id, z.statut, z.suffixe_homonyme
                                  FROM inscription z
                                 WHERE z.eleve_id = i.eleve_id AND z.ecole_id = d.ecole_id
                                   AND z.annee_scolaire_id = d.annee_scolaire_id
                                   AND z.deleted_at IS NULL
                                 ORDER BY (z.statut = 'inscrit') DESC, z.date_entree DESC, z.id DESC
                                 LIMIT 1) k ON true
             LEFT JOIN classe c ON c.id = k.classe_id
             LEFT JOIN niveau ni ON ni.id = k.niveau_id
             LEFT JOIN tutelle tu ON tu.inscription_id = k.id AND tu.tuteur_id = d.tuteur_id
                                 AND tu.deleted_at IS NULL
             LEFT JOIN motif_absence m ON m.id = d.motif_absence_id
             LEFT JOIN absence o ON o.id = d.absence_id
             LEFT JOIN absence x ON x.id = CASE WHEN d.absence_id IS NOT NULL
                                                THEN absence_visee(d.id) END
             LEFT JOIN sanction s ON s.id = d.sanction_id
             LEFT JOIN type_sanction ts ON ts.id = s.type_sanction_id
            WHERE d.ecole_id = $1 AND d.deleted_at IS NULL
              AND d.id = ANY($2)
            ORDER BY array_position($2, d.id)"#,
        ctx.ecole_id.0,
        ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| {
        let reponse: Option<StatutReponse> =
            l.reponse_statut.as_deref().map(str::parse).transpose()?;
        Ok(Lue {
            id: l.id,
            genre: l.genre.parse()?,
            etat: etat_demande(reponse, l.retiree_le.is_some()),
            contenu: l.contenu.trim().to_owned(),
            envoyee_le: l.envoyee_le,
            telephone_propose: l.telephone_propose,
            annee: l.annee_scolaire_id,
            libelle_annee: l.libelle_annee,
            close: l.annee_statut == StatutAnnee::Cloturee.as_str(),
            delai: l.delai,
            eleve: l.eleve_id,
            nom: l.nom,
            prenom: l.prenom,
            suffixe: l.suffixe,
            statut_inscription: l.statut_inscription,
            nom_classe: l.nom_classe,
            niveau: l.niveau,
            t_nom: l.t_nom,
            t_prenom: l.t_prenom,
            t_telephone: l.t_telephone,
            lien: l.lien,
            portail: l.portail,
            motif_code: l.motif_code,
            motif: l.motif,
            absence_date: l.absence_date,
            absence_demi: l.absence_demi,
            absence_type: l.absence_type,
            absence_statut: l.absence_statut,
            periode_close: l.periode_close,
            sanction: l.sanction,
            sanction_statut: l.sanction_statut,
            sanction_debut: l.sanction_debut,
            sanction_fin: l.sanction_fin,
            sanction_decision: l.sanction_decision,
            sanction_motif: l.sanction_motif,
            par: l.par,
            reponse: l.reponse,
            traitee_le: l.traitee_le,
        })
    })
    .collect()
}

/// Ce dont parle la demande, en une phrase.
fn sujet(l: &Lue) -> Result<Option<String>, Erreur> {
    Ok(match l.genre {
        TypeDemande::JustificationAbsence => match (l.absence_date, &l.absence_type) {
            (Some(date), Some(t)) => {
                let quoi = match t.parse::<TypeAbsence>()? {
                    TypeAbsence::Absence => "Absence",
                    TypeAbsence::Retard => "Retard",
                    TypeAbsence::DepartAnticipe => "Départ avant la fin",
                };
                let moment = l
                    .absence_demi
                    .as_deref()
                    .map(str::parse::<DemiJournee>)
                    .transpose()?
                    .map(|x| format!(", {}", demi(x)))
                    .unwrap_or_default();
                Some(format!("{quoi} du {}{moment}", jour_fr(date)))
            }
            _ => None,
        },
        TypeDemande::ModificationContact => l
            .telephone_propose
            .as_deref()
            .map(|n| format!("Nouveau numéro : {}", insecable(&telephone_affiche(n)))),
        TypeDemande::RecoursSanction => l.sanction.as_deref().map(|s| {
            let mut t = s.to_owned();
            match (l.sanction_debut, l.sanction_fin, l.sanction_decision) {
                (Some(d), Some(f), _) if d == f => t.push_str(&format!(" du {}", date_fr(d))),
                (Some(d), Some(f), _) => {
                    t.push_str(&format!(" du {} au {}", date_fr(d), date_fr(f)));
                }
                (_, _, Some(d)) => t.push_str(&format!(" du {}", date_fr(d))),
                _ => {}
            }
            if let Some(m) = &l.sanction_motif {
                t.push_str(&format!(" : {}", m.trim()));
            }
            t
        }),
        TypeDemande::Message => None,
    })
}

fn insecable(t: &str) -> String {
    t.replace(' ', "\u{a0}")
}

/// Ce que la personne peut faire de cette demande, ou pourquoi elle ne peut pas.
struct Gestes {
    accepter: Option<Accepter>,
    refuser: bool,
    repondre: bool,
    pourquoi_pas: Option<String>,
    a_savoir: Vec<String>,
}

fn gestes(l: &Lue, p: &Pouvoirs) -> Result<Gestes, Erreur> {
    let mut g = Gestes {
        accepter: None,
        refuser: false,
        repondre: false,
        pourquoi_pas: None,
        a_savoir: Vec::new(),
    };
    let deja = |phrase: &str| Accepter {
        bouton: "Répondre que c'est fait",
        aide: "Rien d'autre ne change : la famille lira votre réponse.".into(),
        choisir_motif: false,
        motif: None,
        reponse: Some(phrase.to_owned()),
    };
    match l.genre {
        TypeDemande::Message => g.repondre = true,
        TypeDemande::JustificationAbsence => {
            let statut: Option<StatutAbsence> =
                l.absence_statut.as_deref().map(str::parse).transpose()?;
            let tard = l
                .absence_date
                .is_some_and(|a| hors_delai(a, l.envoyee_le.date(), l.delai));
            match statut {
                None => {
                    g.a_savoir
                        .push("L'appel a été corrigé : plus d'absence ce jour-là.".into());
                    g.accepter = Some(deja(
                        "L'appel a été corrigé : votre enfant n'est plus noté absent ce jour-là.",
                    ));
                    return Ok(g);
                }
                Some(StatutAbsence::Justifiee) => {
                    g.a_savoir.push("Cette absence est déjà justifiée.".into());
                    g.accepter = Some(deja("Cette absence est justifiée."));
                    return Ok(g);
                }
                Some(StatutAbsence::Refusee) => g
                    .a_savoir
                    .push("L'école a déjà refusé un justificatif pour cette absence.".into()),
                Some(_) => {}
            }
            if tard && let Some(a) = l.absence_date {
                g.a_savoir.push(format!(
                    "Envoyée {} jours après, le délai de l'école est de {} jours.",
                    (l.envoyee_le.date() - a).whole_days(),
                    l.delai
                ));
            }
            if !p.justifier {
                g.pourquoi_pas = Some(
                    "Justifier une absence revient à la direction ou à la surveillance.".into(),
                );
            } else if tard && !p.hors_delai {
                g.pourquoi_pas = Some("Hors délai : la direction peut encore l'accepter.".into());
            } else if l.periode_close {
                g.pourquoi_pas = Some(
                    "La période de cette absence est clôturée : la rouvrir pour la justifier."
                        .into(),
                );
                g.refuser = true;
            } else {
                g.accepter = Some(Accepter {
                    bouton: "Justifier l'absence",
                    aide: "Toute l'absence de ce jour-là sera justifiée.".into(),
                    choisir_motif: true,
                    motif: l.motif_code.clone(),
                    reponse: None,
                });
                g.refuser = true;
            }
        }
        TypeDemande::ModificationContact => {
            if l.t_telephone == l.telephone_propose {
                g.a_savoir.push("Ce numéro est déjà sur sa fiche.".into());
                g.accepter = Some(deja("Votre numéro est à jour."));
            } else if p.fiche {
                g.accepter = Some(Accepter {
                    bouton: "Changer le numéro",
                    aide: match &l.t_telephone {
                        Some(t) => format!(
                            "Le numéro de {} passera de {} à {}.",
                            nom_affiche(&l.t_nom, &l.t_prenom, None),
                            insecable(&telephone_affiche(t)),
                            insecable(&telephone_affiche(
                                l.telephone_propose.as_deref().unwrap_or("")
                            ))
                        ),
                        None => format!(
                            "Ce numéro sera noté sur la fiche de {}.",
                            nom_affiche(&l.t_nom, &l.t_prenom, None)
                        ),
                    },
                    choisir_motif: false,
                    motif: None,
                    reponse: None,
                });
                g.refuser = true;
            } else {
                g.pourquoi_pas =
                    Some("Changer un numéro revient au secrétariat ou à la direction.".into());
            }
        }
        TypeDemande::RecoursSanction => {
            let annulee = l.sanction_statut.as_deref() == Some(StatutSanction::Annulee.as_str());
            if annulee {
                g.a_savoir.push("Cette sanction est déjà annulée.".into());
            }
            if !p.annuler {
                g.pourquoi_pas = Some("Une sanction contestée se tranche par la direction.".into());
            } else if annulee {
                g.accepter = Some(deja("Cette sanction est annulée."));
            } else {
                g.accepter = Some(Accepter {
                    bouton: "Accepter",
                    aide: "La sanction sera annulée.".into(),
                    choisir_motif: false,
                    motif: None,
                    reponse: None,
                });
                g.refuser = true;
            }
        }
    }
    Ok(g)
}

fn ligne(
    l: Lue,
    p: &Pouvoirs,
    travail: Option<AnneeScolaireId>,
    maintenant: OffsetDateTime,
) -> Result<LigneDemande, Erreur> {
    let ouverte = ouverte(l.etat);
    let mut g = if ouverte && !l.close {
        gestes(&l, p)?
    } else {
        Gestes {
            accepter: None,
            refuser: false,
            repondre: false,
            pourquoi_pas: (ouverte && l.close)
                .then(|| "L'année est close : on n'y répond plus ici.".to_owned()),
            a_savoir: Vec::new(),
        }
    };
    if ouverte {
        if l.statut_inscription.as_deref() != Some(StatutInscription::Inscrit.as_str()) {
            g.a_savoir.push("Cet élève a quitté l'école.".into());
        }
        if !l.portail {
            g.a_savoir.push(match &l.t_telephone {
                Some(t) => format!(
                    "Ce tuteur n'a plus accès au portail : l'appeler au {}.",
                    insecable(&telephone_affiche(t))
                ),
                None => "Ce tuteur n'a plus accès au portail : il ne lira pas la réponse.".into(),
            });
        }
    }
    let jours = jours(l.envoyee_le, maintenant);
    let par = l.par.clone().unwrap_or_else(|| "L'école".into());
    let etat = match (l.etat, l.genre) {
        (EtatDemande::Envoyee, _) => ("Nouvelle".to_owned(), "neutre"),
        (EtatDemande::PriseEnCharge, _) => (format!("{par} s'en occupe"), "neutre"),
        (EtatDemande::Retiree, _) => ("Retirée par le parent".into(), "neutre"),
        (_, TypeDemande::Message) if l.reponse.is_none() => ("Lu".into(), "bon"),
        (_, TypeDemande::Message) => ("Répondu".into(), "bon"),
        (EtatDemande::Acceptee, _) => ("Acceptée".into(), "bon"),
        (EtatDemande::Refusee, _) => ("Refusée".into(), "alerte"),
    };
    let reponse = matches!(l.etat, EtatDemande::Acceptee | EtatDemande::Refusee).then(|| {
        let quand = l
            .traitee_le
            .map(|t| format!(", le {}", heure_fr(t)))
            .unwrap_or_default();
        match &l.reponse {
            Some(r) => format!("{par}{quand} : « {} »", r.trim()),
            None => format!("{par}{quand}"),
        }
    });
    let mut parent = nom_affiche(&l.t_nom, &l.t_prenom, None);
    if let Some(lien) = &l.lien {
        let lien = lien.parse::<LienTutelle>()?;
        if lien != LienTutelle::Autre {
            parent.push_str(&format!(" ({})", lien_texte(lien)));
        }
    }
    if let Some(t) = &l.t_telephone {
        parent.push_str(&format!(" · {}", insecable(&telephone_affiche(t))));
    }
    let mut classe = l
        .nom_classe
        .clone()
        .or_else(|| l.niveau.as_ref().map(|n| format!("{n}, sans classe")))
        .unwrap_or_else(|| "Sans classe".into());
    if Some(AnneeScolaireId(l.annee)) != travail {
        classe.push_str(&format!(" · {}", l.libelle_annee));
    }
    Ok(LigneDemande {
        demande: DemandePortailId(l.id),
        type_demande: l.genre,
        titre: titre(l.genre),
        nom_affiche: nom_affiche(&l.nom, &l.prenom, l.suffixe),
        classe,
        eleve: EleveId(l.eleve),
        parent,
        sujet: sujet(&l)?,
        contenu: (!l.contenu.is_empty()).then(|| l.contenu.clone()),
        motif: l.motif.as_ref().map(|m| format!("Motif proposé : {m}")),
        recue: format!("Envoyée le {}", heure_fr(l.envoyee_le)),
        etat: Pastille {
            texte: etat.0,
            ton: etat.1,
        },
        attente: (ouverte && !l.close && jours > 0).then(|| Pastille {
            texte: format!("Attend depuis {}", accorder(jours, "jour", "jours")),
            ton: if jours >= JOURS_D_ATTENTE {
                "alerte"
            } else {
                "attention"
            },
        }),
        a_savoir: g.a_savoir,
        reponse,
        prendre: l.etat == EtatDemande::Envoyee && !l.close,
        accepter: g.accepter,
        refuser: g.refuser,
        repondre: g.repondre,
        pourquoi_pas: g.pourquoi_pas,
    })
}

/// « Je m'en occupe » : la famille voit que l'école l'a lue (D-036). Puis relit l'écran.
pub async fn prendre(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueDemandes,
    demande: DemandePortailId,
    maintenant: OffsetDateTime,
) -> Result<EcranDemandes, Erreur> {
    prendre_en_charge(pool, ctx, demande).await?;
    let mut e = ecran_demandes(pool, ctx, vue, maintenant).await?;
    e.fait = Some("C'est noté : la famille verra que l'école s'en occupe.".into());
    Ok(e)
}

/// Ce que la personne répond.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Reponse {
    pub accepter: bool,
    /// Le motif d'absence retenu (code national).
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub reponse: Option<String>,
}

/// Accepte (et applique), refuse ou répond, puis relit l'écran.
pub async fn repondre(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueDemandes,
    demande: DemandePortailId,
    r: Reponse,
    maintenant: OffsetDateTime,
) -> Result<EcranDemandes, Erreur> {
    // Le type d'une demande ne change jamais.
    let genre: TypeDemande = sqlx::query_scalar!(
        "SELECT type FROM demande_portail
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        demande.0,
        ctx.ecole_id.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable { entite: "demande" })?
    .parse()?;
    let ecrite = r.reponse.as_deref().is_some_and(|t| !t.trim().is_empty());
    let t = traiter_demande(
        pool,
        ctx,
        demande,
        &Decision {
            accepter: r.accepter,
            reponse: r.reponse,
            appliquer: r.accepter && genre != TypeDemande::Message,
            motif: r.motif,
        },
    )
    .await?;
    let fait = match (genre, &t.justification) {
        (TypeDemande::Message, _) if ecrite => "Réponse envoyée.".into(),
        (TypeDemande::Message, _) => "Message classé : la famille verra qu'il a été lu.".into(),
        _ if !r.accepter => "Demande refusée : la famille lira pourquoi.".into(),
        _ if t.deja_fait || t.sans_objet => "Réponse envoyée.".into(),
        (TypeDemande::JustificationAbsence, Some(b)) => texte_decision(StatutAbsence::Justifiee, b),
        (TypeDemande::JustificationAbsence, None) => "Absence justifiée.".into(),
        (TypeDemande::ModificationContact, _) => "Numéro changé sur la fiche.".into(),
        (TypeDemande::RecoursSanction, _) => "Recours accepté : la sanction est annulée.".into(),
    };
    let mut e = ecran_demandes(pool, ctx, vue, maintenant).await?;
    e.fait = Some(fait);
    Ok(e)
}
