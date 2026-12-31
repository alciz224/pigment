//! « Écrire à l'école » (D-116) : la seule chose qu'une famille écrit (D78). Le moteur dit ce
//! qu'on peut demander pour chaque enfant, puis donne le formulaire tout fait ; l'écran le montre
//! et renvoie ce qui est rempli. Le service [`super::demandes::envoyer_demande`] revérifie tout.

use std::collections::BTreeMap;

use domaine::enums::{StatutAbsence, StatutAnnee, TypeAbsence, TypeDemande};
use domaine::id::{AbsenceId, DemandePortailId, InscriptionId, UtilisateurId};
use domaine::portail::{LONGUEUR_DEMANDE, hors_delai};
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::accueil::{self, classe_de, compte, nom_de, rang};
use super::courrier::{self, numero, sanction_datee};
use super::demandes::Objet;
use super::dossier::{Geste, LignePage, Porte};
use super::lecture::{self, AbsencePortail, InscriptionVisible, Lien, SanctionPortail};
use crate::Erreur;
use crate::assiduite::lecture::motifs_absence;
use crate::vues::edt::majuscule;
use crate::vues::jour;

/// Le parent peut écrire au sujet de cet élève : l'école le permet (D79) et l'année n'est pas
/// close (D-036, point 6).
pub(super) fn peut_ecrire(i: &InscriptionVisible) -> bool {
    i.lien == Lien::Parent
        && i.statut_annee != StatutAnnee::Cloturee
        && i.lectures.iter().any(|l| l == lecture::DEMANDER)
}

fn bouton(principal: bool, inscription: Option<InscriptionId>) -> Geste {
    Geste {
        genre: "demandes",
        libelle: "Écrire à l'école",
        principal,
        ouvre: Porte::ecrire(inscription, "", String::new()),
    }
}

/// « Écrire à l'école », pour cet élève.
pub(super) fn geste(i: &InscriptionVisible, principal: bool) -> Option<Geste> {
    peut_ecrire(i).then(|| bouton(principal, Some(i.inscription)))
}

/// « Écrire à l'école », sans dire encore pour quel enfant.
pub(super) fn geste_famille(visibles: &[InscriptionVisible], principal: bool) -> Option<Geste> {
    visibles
        .iter()
        .any(peut_ecrire)
        .then(|| bouton(principal, None))
}

/// Pourquoi la personne n'écrit à personne ; rien si elle le peut.
pub(super) async fn empeche(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
) -> Result<Option<String>, Erreur> {
    Ok(if visibles.iter().any(peut_ecrire) {
        None
    } else if visibles.is_empty() {
        Some(accueil::sans_eleve(pool, utilisateur).await?)
    } else if visibles.iter().all(|i| i.lien == Lien::Eleve) {
        Some("Tes parents écrivent à l'école, depuis leur compte.".into())
    } else if visibles
        .iter()
        .any(|i| i.lien == Lien::Parent && i.lectures.iter().any(|l| l == lecture::DEMANDER))
    {
        Some("L'année scolaire est terminée : écrire à l'école reviendra avec la prochaine.".into())
    } else {
        Some("L'école ne reçoit pas de demandes par le portail. Voir le secrétariat.".into())
    })
}

// --- L'écran --------------------------------------------------------------------------------------

/// Ce qu'on choisit d'abord (l'enfant, puis ce qu'on veut dire), ou le formulaire.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct EcranEcrire {
    /// L'icône.
    pub genre: &'static str,
    pub titre: String,
    /// « Aïssatou BAH », puis « CM2 A · 2026-2027 » et l'école ; vides tant qu'on ne sait pas.
    pub eleve: String,
    pub classe: String,
    pub phrase: Option<String>,
    pub choix: Vec<ChoixEcrire>,
    pub formulaire: Option<Formulaire>,
    /// Rien à écrire ici, et pourquoi.
    pub vide: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixEcrire {
    /// L'icône.
    pub genre: &'static str,
    #[serde(flatten)]
    pub ligne: LignePage,
}

/// Le formulaire tout fait. L'écran renvoie `inscription`, `objet` et `cle` tels quels, avec le
/// motif choisi, le numéro et le texte écrits.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Formulaire {
    pub cle: Uuid,
    pub inscription: InscriptionId,
    /// Rien : il s'agit de retirer une demande.
    pub objet: Option<Objet>,
    pub retrait: Option<DemandePortailId>,
    /// « Absence du lundi 02/11/2026 ».
    pub sujet: Option<String>,
    pub motifs: Vec<Motif>,
    pub telephone: bool,
    pub texte: Option<ChampTexte>,
    pub bouton: &'static str,
    /// Sous le bouton : ce qui se passe après.
    pub apres: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Motif {
    pub code: String,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChampTexte {
    pub etiquette: &'static str,
    pub aide: Option<&'static str>,
    pub obligatoire: bool,
    pub longueur: usize,
}

fn champ(etiquette: &'static str, aide: Option<&'static str>, obligatoire: bool) -> ChampTexte {
    ChampTexte {
        etiquette,
        aide,
        obligatoire,
        longueur: LONGUEUR_DEMANDE,
    }
}

const APRES: &str = "Une fois envoyé, cela ne se modifie plus. Vous pourrez le retirer tant que l'école n'a pas répondu.";

/// `objet` : ce qu'on veut dire (`message`, `justification_absence`, `modification_contact`,
/// `recours_sanction`, `retrait`) ; `cible` : l'absence, la sanction ou la demande.
pub async fn ecran(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    inscription: Option<InscriptionId>,
    objet: Option<&str>,
    cible: Option<&str>,
    maintenant: OffsetDateTime,
) -> Result<EcranEcrire, Erreur> {
    let visibles = lecture::enfants(pool, utilisateur).await?;
    let le = maintenant.date();
    let e = EcranEcrire {
        genre: "ecrire",
        titre: "Écrire à l'école".into(),
        ..Default::default()
    };
    let i = match inscription {
        Some(i) => visibles
            .iter()
            .find(|x| x.inscription == i)
            .ok_or_else(|| {
                Erreur::metier(
                    "DOSSIER_FERME",
                    "Ce dossier n'est pas ouvert sur votre compte. Voir le secrétariat de l'école.",
                )
            })?,
        None => match &a_qui(&visibles, le)[..] {
            [] => {
                return Ok(EcranEcrire {
                    vide: empeche(pool, utilisateur, &visibles).await?,
                    ..e
                });
            }
            [seul] => seul,
            plusieurs => {
                return Ok(EcranEcrire {
                    phrase: Some("À propos de quel enfant\u{a0}?".into()),
                    choix: plusieurs
                        .iter()
                        .map(|i| ChoixEcrire {
                            genre: "eleve",
                            ligne: LignePage {
                                titre: nom_de(i),
                                detail: Some(format!("{}\n{}", classe_de(i), i.ecole)),
                                ouvre: Some(Porte::ecrire(Some(i.inscription), "", String::new())),
                                ..Default::default()
                            },
                        })
                        .collect(),
                    ..e
                });
            }
        },
    };
    let e = EcranEcrire {
        eleve: nom_de(i),
        classe: format!("{}\n{}", classe_de(i), i.ecole),
        ..e
    };
    if !peut_ecrire(i) {
        return Ok(EcranEcrire {
            vide: empeche(pool, utilisateur, std::slice::from_ref(i)).await?,
            ..e
        });
    }
    let cible = cible.and_then(|c| Uuid::try_parse(c).ok());
    let objet = objet.filter(|o| !o.is_empty());
    if objet == Some("retrait") {
        return retirer(pool, utilisateur, &visibles, i, cible, e).await;
    }
    let genre: Option<TypeDemande> = match objet {
        None => None,
        Some(o) => Some(
            o.parse()
                .map_err(|_| Erreur::Introuvable { entite: "demande" })?,
        ),
    };
    match genre {
        None => que_dire(pool, utilisateur, i, le, e).await,
        Some(TypeDemande::JustificationAbsence) => {
            expliquer(pool, utilisateur, i, cible, le, e).await
        }
        Some(TypeDemande::RecoursSanction) => contester(pool, utilisateur, i, cible, le, e).await,
        Some(TypeDemande::ModificationContact) => changer_de_numero(pool, utilisateur, i, e).await,
        Some(TypeDemande::Message) => Ok(EcranEcrire {
            formulaire: Some(Formulaire {
                texte: Some(champ("Votre message", None, true)),
                ..formulaire(i, Objet::Message)
            }),
            ..e
        }),
    }
}

/// Un élève par école : l'inscription qui parle le mieux de lui (comme à l'accueil).
fn a_qui(visibles: &[InscriptionVisible], le: Date) -> Vec<&InscriptionVisible> {
    let mut par: BTreeMap<(Uuid, &str), &InscriptionVisible> = BTreeMap::new();
    for i in visibles.iter().filter(|i| peut_ecrire(i)) {
        par.entry((i.eleve.0, i.ecole.as_str()))
            .and_modify(|x| {
                if rang(i, le) < rang(x, le) {
                    *x = i;
                }
            })
            .or_insert(i);
    }
    let mut v: Vec<_> = par.into_values().collect();
    v.sort_by_cached_key(|i| {
        (
            rang(i, le),
            i.prenom.to_lowercase(),
            i.nom.to_lowercase(),
            i.inscription.0,
        )
    });
    v
}

fn formulaire(i: &InscriptionVisible, objet: Objet) -> Formulaire {
    Formulaire {
        cle: Uuid::now_v7(),
        inscription: i.inscription,
        objet: Some(objet),
        retrait: None,
        sujet: None,
        motifs: Vec::new(),
        telephone: false,
        texte: None,
        bouton: "Envoyer",
        apres: Some(APRES),
    }
}

async fn que_dire(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
    le: Date,
    e: EcranEcrire,
) -> Result<EcranEcrire, Erreur> {
    let choix = |genre, titre: &str, detail: String, objet: TypeDemande| ChoixEcrire {
        genre,
        ligne: LignePage {
            titre: titre.into(),
            detail: Some(detail),
            ouvre: Some(Porte::ecrire(
                Some(i.inscription),
                objet.as_str(),
                String::new(),
            )),
            ..Default::default()
        },
    };
    let mut v = vec![choix(
        "ecrire",
        "Un message",
        "Une question, une information à donner".into(),
        TypeDemande::Message,
    )];
    let absences = a_expliquer(pool, utilisateur, i).await?.len();
    if absences > 0 {
        v.push(choix(
            "absences",
            "Expliquer une absence",
            compte(absences, "journée à expliquer", "journées à expliquer"),
            TypeDemande::JustificationAbsence,
        ));
    }
    let connu = telephone_connu(pool, utilisateur, i.inscription).await?;
    v.push(choix(
        "telephone",
        "Changer mon numéro",
        match connu {
            Some(t) => format!("L'école a le {}", numero(&t)),
            None => "L'école n'a pas votre numéro".into(),
        },
        TypeDemande::ModificationContact,
    ));
    let sanctions = a_contester(pool, utilisateur, i, le).await?.len();
    if sanctions > 0 {
        v.push(choix(
            "discipline",
            "Contester une sanction",
            compte(sanctions, "sanction", "sanctions"),
            TypeDemande::RecoursSanction,
        ));
    }
    Ok(EcranEcrire {
        phrase: Some("De quoi s'agit-il\u{a0}?".into()),
        choix: v,
        ..e
    })
}

// --- Expliquer une absence ------------------------------------------------------------------------

/// Les journées à expliquer, la plus récente d'abord : une explication vaut pour toute la
/// journée (D58). Rien si l'école ne montre pas les absences.
pub(super) async fn a_expliquer(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
) -> Result<Vec<AbsencePortail>, Erreur> {
    if !peut_ecrire(i) || !i.lectures.iter().any(|l| l == lecture::ABSENCES) {
        return Ok(Vec::new());
    }
    let mut v = lecture::assiduite(pool, utilisateur, i.inscription)
        .await?
        .absences;
    v.retain(|a| {
        a.type_absence == TypeAbsence::Absence
            && matches!(
                a.suivi(),
                StatutAbsence::NonJustifiee | StatutAbsence::Refusee
            )
    });
    v.dedup_by_key(|a| a.date);
    Ok(v)
}

async fn expliquer(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
    cible: Option<Uuid>,
    le: Date,
    e: EcranEcrire,
) -> Result<EcranEcrire, Erreur> {
    let e = EcranEcrire {
        genre: "absences",
        titre: "Expliquer une absence".into(),
        ..e
    };
    let lues = a_expliquer(pool, utilisateur, i).await?;
    let a = match cible {
        // La page montre chaque demi-journée ; le formulaire parle de la journée.
        Some(id) => {
            let jour_vise = lecture::assiduite(pool, utilisateur, i.inscription)
                .await
                .ok()
                .and_then(|l| {
                    l.absences
                        .iter()
                        .find(|a| a.absence.0 == id)
                        .map(|a| a.date)
                });
            lues.iter().find(|a| Some(a.date) == jour_vise)
        }
        None if lues.len() == 1 => lues.first(),
        None => None,
    };
    let Some(a) = a else {
        if cible.is_some() || lues.is_empty() {
            return Ok(EcranEcrire {
                vide: Some(if cible.is_some() {
                    "Cette absence n'est plus à expliquer.".into()
                } else {
                    "Aucune absence à expliquer.".into()
                }),
                ..e
            });
        }
        return Ok(EcranEcrire {
            phrase: Some("Quelle absence\u{a0}?".into()),
            choix: lues
                .iter()
                .map(|a| ChoixEcrire {
                    genre: "absences",
                    ligne: LignePage {
                        titre: majuscule(&jour(a.date)),
                        detail: (a.suivi() == StatutAbsence::Refusee)
                            .then(|| "Une explication a été refusée".into()),
                        ouvre: Some(Porte::ecrire(
                            Some(i.inscription),
                            TypeDemande::JustificationAbsence.as_str(),
                            a.absence.0.to_string(),
                        )),
                        ..Default::default()
                    },
                })
                .collect(),
            ..e
        });
    };
    let delai = sqlx::query_scalar!(
        "SELECT y.delai_justification_jours
           FROM inscription i JOIN annee_scolaire y ON y.id = i.annee_scolaire_id
          WHERE i.id = $1",
        i.inscription.0
    )
    .fetch_one(pool)
    .await?;
    let mut motifs: Vec<Motif> = motifs_absence(pool)
        .await?
        .into_iter()
        .map(|m| Motif {
            code: m.code,
            libelle: m.libelle,
        })
        .collect();
    motifs.sort_by_key(|m| {
        (
            m.code == "AUTRE",
            m.code != "MALADIE",
            domaine::texte::cle_de_comparaison(&m.libelle),
        )
    });
    Ok(EcranEcrire {
        // D51 : tard n'est pas interdit ; on le dit avant, pour ne pas surprendre après.
        phrase: hors_delai(a.date, le, delai).then(|| {
            format!(
                "L'école demande une explication {}. Celle-ci arrive plus tard : elle décidera.",
                if delai < 1 {
                    "le jour même".to_owned()
                } else {
                    format!(
                        "dans les {}",
                        compte(usize::try_from(delai).unwrap_or(0), "jour", "jours")
                    )
                }
            )
        }),
        formulaire: Some(Formulaire {
            sujet: Some(format!("Absence du {}", jour(a.date))),
            motifs,
            texte: Some(champ(
                "Quelques mots",
                Some("Facultatif si une raison est choisie."),
                false,
            )),
            ..formulaire(
                i,
                Objet::JustificationAbsence {
                    absence: AbsenceId(a.absence.0),
                    motif: None,
                },
            )
        }),
        ..e
    })
}

// --- Contester une sanction (D117, D120) ----------------------------------------------------------

/// Les sanctions que la famille voit et que personne n'a encore contestées.
async fn a_contester(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
    le: Date,
) -> Result<Vec<SanctionPortail>, Erreur> {
    if !peut_ecrire(i) || !i.lectures.iter().any(|l| l == lecture::DISCIPLINE) {
        return Ok(Vec::new());
    }
    let mut v = lecture::discipline(pool, utilisateur, i.inscription, le)
        .await?
        .sanctions;
    v.retain(|s| s.recours.is_none());
    Ok(v)
}

async fn contester(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
    cible: Option<Uuid>,
    le: Date,
    e: EcranEcrire,
) -> Result<EcranEcrire, Erreur> {
    let e = EcranEcrire {
        genre: "discipline",
        titre: "Contester une sanction".into(),
        ..e
    };
    let lues = a_contester(pool, utilisateur, i, le).await?;
    let nom = |s: &SanctionPortail| {
        sanction_datee(
            &s.type_sanction,
            s.date_debut.zip(s.date_fin),
            Some(s.date_decision),
        )
    };
    let s = match cible {
        Some(id) => lues.iter().find(|s| s.sanction == id),
        None if lues.len() == 1 => lues.first(),
        None => None,
    };
    let Some(s) = s else {
        if cible.is_some() || lues.is_empty() {
            return Ok(EcranEcrire {
                vide: Some(if cible.is_some() {
                    "Cette sanction ne se conteste plus.".into()
                } else {
                    "Aucune sanction à contester.".into()
                }),
                ..e
            });
        }
        return Ok(EcranEcrire {
            phrase: Some("Quelle sanction\u{a0}?".into()),
            choix: lues
                .iter()
                .map(|s| ChoixEcrire {
                    genre: "discipline",
                    ligne: LignePage {
                        titre: nom(s),
                        detail: Some(s.motif.clone()),
                        ouvre: Some(Porte::ecrire(
                            Some(i.inscription),
                            TypeDemande::RecoursSanction.as_str(),
                            s.sanction.to_string(),
                        )),
                        ..Default::default()
                    },
                })
                .collect(),
            ..e
        });
    };
    Ok(EcranEcrire {
        phrase: Some(
            "La direction lira et vous répondra. Une sanction se conteste une seule fois.".into(),
        ),
        formulaire: Some(Formulaire {
            sujet: Some(nom(s)),
            texte: Some(champ(
                "Pourquoi n'êtes-vous pas d'accord\u{a0}?",
                None,
                true,
            )),
            ..formulaire(
                i,
                Objet::RecoursSanction {
                    sanction: s.sanction,
                },
            )
        }),
        ..e
    })
}

// --- Changer de numéro ----------------------------------------------------------------------------

async fn telephone_connu(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: InscriptionId,
) -> Result<Option<String>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT u.telephone FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
          WHERE t.inscription_id = $1 AND t.acces_portail AND t.deleted_at IS NULL
            AND u.utilisateur_id = $2 AND u.deleted_at IS NULL
          ORDER BY t.contact_principal DESC, t.id LIMIT 1",
        i.0,
        utilisateur.0
    )
    .fetch_optional(pool)
    .await?
    .flatten())
}

async fn changer_de_numero(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    i: &InscriptionVisible,
    e: EcranEcrire,
) -> Result<EcranEcrire, Erreur> {
    let connu = telephone_connu(pool, utilisateur, i.inscription).await?;
    Ok(EcranEcrire {
        genre: "telephone",
        titre: "Changer mon numéro".into(),
        phrase: Some(
            "Le numéro où l'école vous appelle. Pour entrer dans le portail, rien ne change."
                .into(),
        ),
        formulaire: Some(Formulaire {
            sujet: Some(match connu {
                Some(t) => format!("L'école a le {}", numero(&t)),
                None => "L'école n'a pas votre numéro".into(),
            }),
            telephone: true,
            texte: Some(champ("Quelques mots", Some("Facultatif."), false)),
            ..formulaire(
                i,
                Objet::ModificationContact {
                    telephone: String::new(),
                },
            )
        }),
        ..e
    })
}

// --- Retirer une demande --------------------------------------------------------------------------

async fn retirer(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    i: &InscriptionVisible,
    cible: Option<Uuid>,
    e: EcranEcrire,
) -> Result<EcranEcrire, Erreur> {
    let demande = DemandePortailId(cible.ok_or(Erreur::Introuvable { entite: "demande" })?);
    let d = courrier::lire(pool, utilisateur, visibles, Some(demande))
        .await?
        .pop()
        .ok_or(Erreur::Introuvable { entite: "demande" })?;
    let e = EcranEcrire {
        genre: "retrait",
        titre: "Retirer cette demande\u{a0}?".into(),
        ..e
    };
    if !d.attend() {
        return Ok(EcranEcrire {
            vide: Some("Cette demande ne se retire plus : la relire dans « Mes demandes ».".into()),
            ..e
        });
    }
    Ok(EcranEcrire {
        phrase: Some("L'école n'y répondra pas. Vous pourrez en envoyer une autre.".into()),
        formulaire: Some(Formulaire {
            objet: None,
            retrait: Some(demande),
            sujet: Some(d.en_bref()),
            bouton: "Retirer",
            apres: None,
            ..formulaire(i, Objet::Message)
        }),
        ..e
    })
}
