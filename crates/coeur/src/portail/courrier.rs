//! Le courrier d'une famille sur le portail (D-116) : les messages que l'école lui écrit
//! (D129, D132) et les demandes qu'elle envoie (D78), tous enfants et toutes écoles ensemble.
//! Mêmes pages que le dossier ([`PagePortail`]), écrites ici en phrases (D-008).

use std::collections::BTreeMap;

use domaine::enums::{StatutAbsence, StatutAnnee, StatutReponse, StatutSanction, TypeDemande};
use domaine::id::{DemandePortailId, DestinataireMessageId, InscriptionId, UtilisateurId};
use domaine::portail::{EtatDemande, etat_demande};
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::accueil::{self, FaitDuCourrier, FaitPortail, classe_de, compte, fraicheur, nom_de};
use super::dossier::{ChoixPage, Geste, Groupe, LignePage, PagePortail, Porte, du_au};
use super::ecrire;
use super::lecture::{self, InscriptionVisible, Lien};
use crate::Erreur;
use crate::messages::boites::{self, MessageRecu};
use crate::vues::edt::majuscule;
use crate::vues::{jour, quand, telephone_affiche};

/// **[HYPOTHÈSE]** Ce qui est déjà lu, ou déjà répondu, se montre par trente.
const PAR_TRENTE: usize = 30;
/// **[HYPOTHÈSE]** Une réponse de l'école reste à l'accueil une semaine.
const REPONSE_FRAICHE: Duration = Duration::days(7);

/// Une page du courrier : `messages`, `message`, `demandes`, `demande`. `choix` : ce qu'une
/// porte ou la suite de la liste a donné.
pub async fn page(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    page: &str,
    choix: Option<&str>,
    maintenant: OffsetDateTime,
) -> Result<PagePortail, Erreur> {
    let visibles = lecture::enfants(pool, utilisateur).await?;
    match page {
        "messages" => messages(pool, utilisateur, &visibles, choix, maintenant).await,
        "message" => message(pool, utilisateur, &visibles, cible(choix)?, maintenant).await,
        "demandes" => demandes(pool, utilisateur, &visibles, choix, maintenant).await,
        "demande" => demande(pool, utilisateur, &visibles, cible(choix)?, maintenant).await,
        _ => Err(Erreur::Introuvable { entite: "page" }),
    }
}

fn cible(choix: Option<&str>) -> Result<Uuid, Erreur> {
    choix
        .and_then(|c| Uuid::try_parse(c).ok())
        .ok_or(Erreur::Introuvable { entite: "page" })
}

/// D77 : de quand datent les nouvelles, école par école s'il y en a plusieurs.
fn dater(p: &mut PagePortail, visibles: &[InscriptionVisible], maintenant: OffsetDateTime) {
    let ecoles: BTreeMap<&str, Option<OffsetDateTime>> = visibles
        .iter()
        .map(|i| (i.ecole.as_str(), i.a_jour_au))
        .collect();
    p.fraicheur = ecoles
        .iter()
        .map(|(ecole, t)| match ecoles.len() {
            1 => fraicheur(*t, maintenant),
            _ => format!("{ecole}. {}", fraicheur(*t, maintenant)),
        })
        .collect::<Vec<_>>()
        .join("\n");
    p.ancien = ecoles
        .values()
        .any(|t| accueil::silencieuse(*t, maintenant));
}

fn plusieurs_ecoles(visibles: &[InscriptionVisible]) -> bool {
    visibles.iter().any(|i| i.ecole != visibles[0].ecole)
}

/// Combien en montrer : trente, ou ce que « Voir les plus anciens » a demandé.
fn combien(choix: Option<&str>) -> usize {
    choix
        .and_then(|c| c.parse().ok())
        .unwrap_or(PAR_TRENTE)
        .clamp(PAR_TRENTE, 10_000)
}

fn suite(montres: usize, en_tout: usize) -> Option<ChoixPage> {
    (en_tout > montres).then(|| ChoixPage {
        code: (montres + PAR_TRENTE).to_string(),
        libelle: "Voir les plus anciens".into(),
        actif: false,
    })
}

/// « Aïssatou BAH », avec l'école s'il y en a plusieurs, puis quand.
fn qui_et_quand(qui: Vec<String>, quand: &str, separe: &str) -> String {
    if qui.is_empty() || separe == "\n" {
        [qui.join(" · "), majuscule(quand)]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(separe)
    } else {
        format!("{}{separe}{quand}", qui.join(" · "))
    }
}

/// Les premiers mots d'un texte, sur une ligne, sans couper un mot.
fn debut(texte: &str, longueur: usize) -> String {
    let mut t = String::new();
    for mot in texte.split_whitespace() {
        if t.chars().count() + 1 + mot.chars().count() > longueur {
            if t.is_empty() {
                t = mot.chars().take(longueur).collect();
            }
            t.push('…');
            break;
        }
        if !t.is_empty() {
            // « ? » ne part pas seul à la ligne suivante.
            let seul = matches!(mot, "?" | "!" | ":" | ";" | "»");
            t.push(if seul { '\u{a0}' } else { ' ' });
        }
        t.push_str(mot);
    }
    t
}

// --- À l'accueil ----------------------------------------------------------------------------------

/// Les deux lignes de l'accueil. Rien pour un élève : ses parents reçoivent et écrivent (D131).
pub(super) async fn resume(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    maintenant: OffsetDateTime,
) -> Result<Vec<FaitDuCourrier>, Erreur> {
    let permis = |p: &str| {
        visibles
            .iter()
            .any(|i| i.lien == Lien::Parent && i.lectures.iter().any(|l| l == p))
    };
    let mut v = Vec::with_capacity(2);
    if permis(lecture::MESSAGES) {
        let b = boites::boite_portail(pool, utilisateur).await?;
        let nouveau = b.messages.iter().find(|m| !m.lu);
        v.push(FaitDuCourrier {
            fait: FaitPortail {
                genre: "messages",
                titre: "Messages de l'école",
                texte: match (b.non_lus, b.messages.len()) {
                    (0, 0) => "Aucun message".to_owned(),
                    (0, _) => "Rien de nouveau".to_owned(),
                    (n, _) => compte(n, "nouveau message", "nouveaux messages"),
                },
                detail: nouveau
                    .map(|m| format!("{} · {}", titre_message(m), quand(m.ecrit_le, maintenant))),
                ton: if nouveau.is_some() { "info" } else { "neutre" },
            },
            ouvre: Porte::courrier("messages", String::new()),
        });
    }
    if permis(lecture::DEMANDER) {
        let lues = lire(pool, utilisateur, visibles, None).await?;
        let fait = |titre, texte, detail, ton| FaitPortail {
            genre: "demandes",
            titre,
            texte,
            detail,
            ton,
        };
        let en_attente = lues.iter().filter(|d| d.attend()).count();
        let reponse = lues
            .iter()
            .filter(|d| d.repondue())
            .filter_map(|d| d.traitee_le.map(|t| (t, d)))
            .max_by_key(|(t, d)| (*t, d.id))
            .filter(|(t, _)| maintenant - *t <= REPONSE_FRAICHE);
        let attente = compte(en_attente, "demande en attente", "demandes en attente");
        if lues.is_empty() {
            if visibles.iter().any(ecrire::peut_ecrire) {
                v.push(FaitDuCourrier {
                    fait: fait(
                        "Mes demandes",
                        "Écrire à l'école".to_owned(),
                        Some("Une absence, une question, un numéro".to_owned()),
                        "neutre",
                    ),
                    ouvre: Porte::ecrire(None, "", String::new()),
                });
            }
        } else {
            v.push(FaitDuCourrier {
                fait: match reponse {
                    Some((t, d)) => fait(
                        "Mes demandes",
                        "L'école a répondu".to_owned(),
                        Some(format!(
                            "{} · {}{}",
                            titre(d.genre),
                            quand(t, maintenant),
                            if en_attente > 0 {
                                format!("\n{}", majuscule(&attente))
                            } else {
                                String::new()
                            }
                        )),
                        "bon",
                    ),
                    None if en_attente > 0 => fait("Mes demandes", attente, None, "info"),
                    None => fait(
                        "Mes demandes",
                        "Aucune demande en attente".to_owned(),
                        None,
                        "neutre",
                    ),
                },
                ouvre: Porte::courrier("demandes", String::new()),
            });
        }
    }
    Ok(v)
}

// --- Les messages de l'école ----------------------------------------------------------------------

fn titre_message(m: &MessageRecu) -> String {
    match m.objet.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
        Some(o) => o.to_owned(),
        None => debut(&m.contenu, 60),
    }
}

/// L'élève dont parle un message, écrit comme partout sur le portail.
fn a_propos<'a>(
    m: &MessageRecu,
    visibles: &'a [InscriptionVisible],
) -> (Option<&'a InscriptionVisible>, Option<String>) {
    let i = m
        .inscription
        .and_then(|i| visibles.iter().find(|v| v.inscription == i));
    (i, i.map(nom_de).or_else(|| m.eleve.clone()))
}

fn ligne_message(
    m: &MessageRecu,
    visibles: &[InscriptionVisible],
    ecoles: bool,
    maintenant: OffsetDateTime,
) -> LignePage {
    let mut qui = Vec::new();
    qui.extend(a_propos(m, visibles).1);
    if ecoles {
        qui.push(m.ecole.clone());
    }
    let detail = qui_et_quand(
        qui,
        &quand(m.ecrit_le, maintenant),
        if ecoles { "\n" } else { " · " },
    );
    let titre = titre_message(m);
    let mot = m.objet.is_some().then(|| debut(&m.contenu, 90));
    LignePage {
        mot: mot.filter(|x| *x != titre),
        titre,
        detail: Some(detail),
        ouvre: Some(Porte::courrier("message", m.id.0.to_string())),
        ..Default::default()
    }
}

/// Ce qui n'est pas lu d'abord, en entier : un message manqué ne se perd pas sous les autres.
async fn messages(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    choix: Option<&str>,
    maintenant: OffsetDateTime,
) -> Result<PagePortail, Erreur> {
    let boite = boites::boite_portail(pool, utilisateur).await?.messages;
    let ecoles = boite.iter().any(|m| m.ecole != boite[0].ecole) || plusieurs_ecoles(visibles);
    let mut p = PagePortail {
        titre: "Messages de l'école".into(),
        ..Default::default()
    };
    dater(&mut p, visibles, maintenant);
    if boite.is_empty() {
        p.vide = Some(
            if !visibles.is_empty() && visibles.iter().all(|i| i.lien == Lien::Eleve) {
                "L'école écrit à tes parents, sur leur compte.".into()
            } else if visibles.is_empty() {
                accueil::sans_eleve(pool, utilisateur).await?
            } else if visibles.iter().any(|i| {
                i.lien == Lien::Parent && i.lectures.iter().any(|l| l == lecture::MESSAGES)
            }) {
                "Aucun message pour le moment. Ceux que l'école vous écrira arriveront ici.".into()
            } else {
                "L'école n'écrit pas aux familles par le portail. Voir le secrétariat.".into()
            },
        );
        return Ok(p);
    }
    let (lus, a_lire): (Vec<&MessageRecu>, Vec<&MessageRecu>) = boite.iter().partition(|m| m.lu);
    let montres = combien(choix);
    let groupe = |titre: &str, v: &[&MessageRecu]| Groupe {
        titre: titre.into(),
        lignes: v
            .iter()
            .map(|m| ligne_message(m, visibles, ecoles, maintenant))
            .collect(),
        ..Default::default()
    };
    if !a_lire.is_empty() {
        p.groupes.push(groupe("À lire", &a_lire));
    }
    if !lus.is_empty() {
        p.groupes
            .push(groupe("Déjà lus", &lus[..lus.len().min(montres)]));
        p.suite = suite(montres, lus.len());
    }
    Ok(p)
}

/// Un message en entier. D129 : on n'y répond pas ; la phrase dit où écrire, et le bouton y mène.
async fn message(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    id: Uuid,
    maintenant: OffsetDateTime,
) -> Result<PagePortail, Erreur> {
    let m = boites::message_portail(pool, utilisateur, DestinataireMessageId(id)).await?;
    // À propos d'un élève : son formulaire directement ; sinon, celui de la famille.
    let (sujet, eleve) = a_propos(&m, visibles);
    let geste = match sujet {
        Some(i) => ecrire::geste(i, false),
        None => ecrire::geste_famille(visibles, false),
    };
    Ok(PagePortail {
        titre: match m.objet.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
            Some(o) => o.to_owned(),
            None => "Message de l'école".to_owned(),
        },
        eleve: eleve.unwrap_or_default(),
        classe: format!(
            "{}\n{}",
            m.ecole,
            majuscule(&quand(m.ecrit_le, maintenant))
        ),
        groupes: vec![Groupe {
            texte: Some(m.contenu.trim().to_owned()),
            ..Default::default()
        }],
        remarque: Some(
            if geste.is_some() {
                "On ne répond pas à ce message. Pour dire quelque chose à l'école :"
            } else {
                "On ne répond pas à ce message. Pour dire quelque chose à l'école, voir le secrétariat."
            }
            .into(),
        ),
        gestes: geste.into_iter().collect(),
        a_lire: !m.lu,
        fraicheur: fraicheur(m.a_jour_au, maintenant),
        ancien: accueil::silencieuse(m.a_jour_au, maintenant),
        ..Default::default()
    })
}

// --- Les demandes envoyées ------------------------------------------------------------------------

/// Une demande de la personne, avec ce qu'elle vise aujourd'hui.
pub(super) struct Lue {
    id: Uuid,
    inscription: InscriptionId,
    genre: TypeDemande,
    etat: EtatDemande,
    contenu: String,
    envoyee_le: OffsetDateTime,
    traitee_le: Option<OffsetDateTime>,
    reponse: Option<String>,
    motif: Option<String>,
    telephone: Option<String>,
    /// Le numéro proposé est celui que l'école a maintenant.
    telephone_en_place: bool,
    absence_date: Option<Date>,
    /// Lu pour une seule demande : l'absence d'aujourd'hui (rien si l'appel a été corrigé).
    absence_statut: Option<StatutAbsence>,
    sanction: Option<String>,
    sanction_annulee: bool,
    /// L'année est finie : plus personne n'y répond ni ne la retire.
    close: bool,
}

impl Lue {
    fn ouverte(&self) -> bool {
        matches!(self.etat, EtatDemande::Envoyee | EtatDemande::PriseEnCharge)
    }

    /// L'école peut encore répondre.
    pub(super) fn attend(&self) -> bool {
        self.ouverte() && !self.close
    }

    fn repondue(&self) -> bool {
        matches!(self.etat, EtatDemande::Acceptee | EtatDemande::Refusee)
    }

    /// De quoi la reconnaître : son sujet, sinon ses premiers mots.
    pub(super) fn en_bref(&self) -> String {
        self.sujet().unwrap_or_else(|| debut(&self.contenu, 60))
    }

    /// Ce dont parle la demande, en une ligne.
    pub(super) fn sujet(&self) -> Option<String> {
        match self.genre {
            TypeDemande::JustificationAbsence => {
                self.absence_date.map(|d| format!("Absence du {}", jour(d)))
            }
            TypeDemande::ModificationContact => self
                .telephone
                .as_deref()
                .map(|t| format!("Nouveau numéro : {}", numero(t))),
            TypeDemande::RecoursSanction => self.sanction.clone(),
            TypeDemande::Message => None,
        }
    }
}

/// « 622 00 02 11 », qui ne se coupe pas en bout de ligne.
pub(super) fn numero(t: &str) -> String {
    telephone_affiche(t).replace(' ', "\u{a0}")
}

fn titre(t: TypeDemande) -> &'static str {
    match t {
        TypeDemande::JustificationAbsence => "Absence expliquée",
        TypeDemande::ModificationContact => "Changement de numéro",
        TypeDemande::RecoursSanction => "Sanction contestée",
        TypeDemande::Message => "Message à l'école",
    }
}

/// Un message n'est ni accepté ni refusé : on y répond, ou on l'a lu (D-102).
fn etat(d: &Lue) -> (&'static str, &'static str) {
    match (d.etat, d.genre) {
        (EtatDemande::Envoyee | EtatDemande::PriseEnCharge, _) if d.close => {
            ("Sans réponse", "neutre")
        }
        (EtatDemande::Envoyee, _) => ("Envoyée", "info"),
        (EtatDemande::PriseEnCharge, _) => ("À l'étude", "info"),
        (EtatDemande::Retiree, _) => ("Retirée", "neutre"),
        (_, TypeDemande::Message) if d.reponse.is_none() => ("Lu", "bon"),
        (_, TypeDemande::Message) => ("Répondu", "bon"),
        (EtatDemande::Acceptee, _) => ("Acceptée", "bon"),
        (EtatDemande::Refusee, _) => ("Refusée", "attention"),
    }
}

/// Les demandes que la personne a envoyées, la plus récente d'abord : seulement pour les
/// inscriptions qu'elle voit encore, dans les écoles qui le permettent (D75, D79).
pub(super) async fn lire(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    une: Option<DemandePortailId>,
) -> Result<Vec<Lue>, Erreur> {
    let siennes: Vec<Uuid> = visibles
        .iter()
        .filter(|i| i.lien == Lien::Parent && i.lectures.iter().any(|l| l == lecture::DEMANDER))
        .map(|i| i.inscription.0)
        .collect();
    sqlx::query!(
        r#"SELECT d.id, d.inscription_id, d.type AS genre, d.contenu, d.envoyee_le, d.retiree_le,
                  d.telephone_propose, y.statut AS annee_statut,
                  u.telephone IS NOT DISTINCT FROM d.telephone_propose AS "en_place!",
                  m.libelle AS "motif?", o.date AS "absence_date?", x.statut AS "absence_statut?",
                  ts.libelle AS "sanction?", s.statut AS "sanction_statut?",
                  s.date_debut AS "sanction_debut?", s.date_fin AS "sanction_fin?",
                  s.date_decision AS "sanction_decision?",
                  r.statut AS "reponse_statut?", r.reponse AS "reponse?",
                  r.traitee_le AS "traitee_le?"
             FROM demande_portail d
             JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
             JOIN tuteur u ON u.id = d.tuteur_id
             LEFT JOIN reponse_demande r ON r.demande_portail_id = d.id AND r.deleted_at IS NULL
             LEFT JOIN motif_absence m ON m.id = d.motif_absence_id
             LEFT JOIN absence o ON o.id = d.absence_id
             -- L'appel a pu être corrigé depuis : l'absence d'aujourd'hui, pour une seule demande.
             LEFT JOIN absence x ON x.id = CASE WHEN $3::uuid IS NOT NULL AND d.absence_id IS NOT NULL
                                                THEN absence_visee(d.id) END
             LEFT JOIN sanction s ON s.id = d.sanction_id
             LEFT JOIN type_sanction ts ON ts.id = s.type_sanction_id
            WHERE d.auteur_id = $1 AND d.deleted_at IS NULL AND d.inscription_id = ANY($2)
              AND ($3::uuid IS NULL OR d.id = $3)
            ORDER BY d.envoyee_le DESC, d.id DESC"#,
        utilisateur.0,
        &siennes,
        une.map(|d| d.0)
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|l| {
        let reponse: Option<StatutReponse> =
            l.reponse_statut.as_deref().map(str::parse).transpose()?;
        Ok(Lue {
            id: l.id,
            inscription: InscriptionId(l.inscription_id),
            genre: l.genre.parse()?,
            etat: etat_demande(reponse, l.retiree_le.is_some()),
            contenu: l.contenu.trim().to_owned(),
            envoyee_le: l.envoyee_le,
            traitee_le: l.traitee_le,
            reponse: l
                .reponse
                .map(|r| r.trim().to_owned())
                .filter(|r| !r.is_empty()),
            motif: l.motif,
            telephone: l.telephone_propose,
            telephone_en_place: l.en_place,
            absence_date: l.absence_date,
            absence_statut: l.absence_statut.as_deref().map(str::parse).transpose()?,
            sanction: l.sanction.map(|s| {
                sanction_datee(
                    &s,
                    l.sanction_debut.zip(l.sanction_fin),
                    l.sanction_decision,
                )
            }),
            sanction_annulee: l.sanction_statut.as_deref()
                == Some(StatutSanction::Annulee.as_str()),
            close: l.annee_statut == StatutAnnee::Cloturee.as_str(),
        })
    })
    .collect()
}

/// « Avertissement écrit du vendredi 04/12/2026 », « Retenue, le lundi 07/12/2026 ».
pub(super) fn sanction_datee(
    libelle: &str,
    dates: Option<(Date, Date)>,
    decision: Option<Date>,
) -> String {
    match (dates, decision) {
        (Some((du, au)), _) => {
            let d = du_au(du, au);
            let mut c = d.chars();
            let d: String = c
                .next()
                .into_iter()
                .flat_map(char::to_lowercase)
                .chain(c)
                .collect();
            format!("{libelle}, {d}")
        }
        (None, Some(d)) => format!("{libelle} du {}", jour(d)),
        (None, None) => libelle.to_owned(),
    }
}

async fn demandes(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    choix: Option<&str>,
    maintenant: OffsetDateTime,
) -> Result<PagePortail, Erreur> {
    let lues = lire(pool, utilisateur, visibles, None).await?;
    let mut p = PagePortail {
        titre: "Mes demandes".into(),
        gestes: ecrire::geste_famille(visibles, true).into_iter().collect(),
        ..Default::default()
    };
    dater(&mut p, visibles, maintenant);
    if lues.is_empty() {
        p.vide = Some(match ecrire::empeche(pool, utilisateur, visibles).await? {
            Some(raison) => raison,
            None => "Aucune demande envoyée.".into(),
        });
        return Ok(p);
    }
    let ecoles = plusieurs_ecoles(visibles);
    let ligne = |d: &Lue| {
        let i = visibles.iter().find(|i| i.inscription == d.inscription);
        let (etat, ton) = etat(d);
        let mut qui = Vec::new();
        qui.extend(i.map(nom_de));
        if ecoles {
            qui.extend(i.map(|i| i.ecole.clone()));
        }
        // À côté de son état, la ligne est étroite : quand elle est partie, dessous.
        let detail = qui_et_quand(qui, &quand(d.envoyee_le, maintenant), "\n");
        LignePage {
            titre: titre(d.genre).into(),
            detail: Some(detail),
            mot: Some(d.en_bref()),
            etat: Some(etat.into()),
            ton,
            ouvre: Some(Porte::courrier("demande", d.id.to_string())),
            ..Default::default()
        }
    };
    let (attendent, finies): (Vec<&Lue>, Vec<&Lue>) = lues.iter().partition(|d| d.attend());
    let montres = combien(choix);
    if !attendent.is_empty() {
        p.groupes.push(Groupe {
            titre: "En attente de l'école".into(),
            lignes: attendent.into_iter().map(ligne).collect(),
            ..Default::default()
        });
    }
    if !finies.is_empty() {
        p.suite = suite(montres, finies.len());
        p.groupes.push(Groupe {
            titre: "Terminées".into(),
            lignes: finies.into_iter().take(montres).map(ligne).collect(),
            ..Default::default()
        });
    }
    Ok(p)
}

/// Où en est la demande. D78 : accepter ne change rien tout seul ; on dit donc ce qui est vrai
/// aujourd'hui (« l'absence est justifiée »), pas ce que « acceptée » laisse croire.
fn situation(d: &Lue, a_jour_au: Option<OffsetDateTime>) -> String {
    match (d.etat, d.genre) {
        (EtatDemande::Envoyee | EtatDemande::PriseEnCharge, _) if d.close => {
            "L'année s'est terminée sans réponse. Voir le secrétariat de l'école."
        }
        (EtatDemande::Envoyee, _) if a_jour_au.is_some_and(|t| t > d.envoyee_le) => {
            "L'école s'est connectée depuis votre envoi. Sa réponse s'affichera ici."
        }
        (EtatDemande::Envoyee, _) => {
            "L'école recevra votre demande quand elle se connectera à Internet. Sa réponse s'affichera ici."
        }
        (EtatDemande::PriseEnCharge, _) => "L'école l'a lue et s'en occupe.",
        (EtatDemande::Retiree, _) => "Vous l'avez retirée : l'école n'y répondra pas.",
        (_, TypeDemande::Message) if d.reponse.is_none() => "L'école a lu votre message.",
        (_, TypeDemande::Message) => "L'école a répondu.",
        (EtatDemande::Refusee, _) => "Refusée. L'école dit pourquoi.",
        (EtatDemande::Acceptee, TypeDemande::JustificationAbsence) => match d.absence_statut {
            Some(StatutAbsence::Justifiee) => "Acceptée : l'absence est justifiée.",
            Some(_) => "Acceptée. L'école n'a pas encore noté l'absence comme justifiée.",
            None => "Acceptée : l'appel a été corrigé, il n'y a plus d'absence ce jour-là.",
        },
        (EtatDemande::Acceptee, TypeDemande::ModificationContact) if d.telephone_en_place => {
            "Acceptée : l'école a votre nouveau numéro."
        }
        (EtatDemande::Acceptee, TypeDemande::RecoursSanction) if d.sanction_annulee => {
            "Acceptée : la sanction est annulée."
        }
        (EtatDemande::Acceptee, _) => "Acceptée.",
    }
    .to_owned()
}

/// Une demande en entier : ce qui a été écrit, où elle en est, la réponse. Qui a répondu reste
/// à l'école (règle 189).
async fn demande(
    pool: &PgPool,
    utilisateur: UtilisateurId,
    visibles: &[InscriptionVisible],
    id: Uuid,
    maintenant: OffsetDateTime,
) -> Result<PagePortail, Erreur> {
    let introuvable = || Erreur::Introuvable { entite: "demande" };
    let d = lire(pool, utilisateur, visibles, Some(DemandePortailId(id)))
        .await?
        .pop()
        .ok_or_else(introuvable)?;
    let i = visibles
        .iter()
        .find(|i| i.inscription == d.inscription)
        .ok_or_else(introuvable)?;
    let mut lignes = Vec::new();
    if let Some(s) = d.sujet() {
        lignes.push(LignePage {
            titre: s,
            detail: d.motif.as_ref().map(|m| format!("Raison : {m}")),
            ..Default::default()
        });
    }
    // De quoi l'on parle, puis ce que la personne en a écrit.
    let texte = (!d.contenu.is_empty()).then(|| d.contenu.clone());
    let mut groupes = vec![Groupe {
        titre: "Ce que vous avez envoyé".into(),
        detail: Some(majuscule(&quand(d.envoyee_le, maintenant))),
        texte: texte.clone().filter(|_| lignes.is_empty()),
        lignes,
    }];
    if texte.is_some() && groupes[0].texte.is_none() {
        groupes.push(Groupe {
            texte,
            ..Default::default()
        });
    }
    if d.repondue()
        && let Some(r) = &d.reponse
    {
        groupes.push(Groupe {
            titre: "Réponse de l'école".into(),
            detail: d.traitee_le.map(|t| majuscule(&quand(t, maintenant))),
            texte: Some(r.clone()),
            lignes: Vec::new(),
        });
    }
    let mut gestes = Vec::new();
    if d.attend() {
        gestes.push(Geste {
            genre: "retrait",
            libelle: "Retirer cette demande",
            principal: false,
            ouvre: Porte::ecrire(Some(d.inscription), "retrait", d.id.to_string()),
        });
    }
    // Refusée, l'absence attend toujours une explication : une autre peut partir.
    if d.etat == EtatDemande::Refusee
        && d.genre == TypeDemande::JustificationAbsence
        && let Some(a) = ecrire::a_expliquer(pool, utilisateur, i)
            .await?
            .into_iter()
            .find(|a| Some(a.date) == d.absence_date)
    {
        gestes.push(Geste {
            genre: "absences",
            libelle: "Expliquer autrement",
            principal: false,
            ouvre: Porte::ecrire(
                Some(d.inscription),
                TypeDemande::JustificationAbsence.as_str(),
                a.absence.0.to_string(),
            ),
        });
    }
    Ok(PagePortail {
        titre: titre(d.genre).into(),
        eleve: nom_de(i),
        classe: format!("{}\n{}", classe_de(i), i.ecole),
        phrase: Some(situation(&d, i.a_jour_au)),
        groupes,
        gestes,
        fraicheur: accueil::fraicheur_de(i, maintenant),
        ancien: accueil::ancien(i, maintenant),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::debut;

    #[test]
    fn les_premiers_mots() {
        assert_eq!(debut("Bonjour  à\ntous", 40), "Bonjour à tous");
        assert_eq!(debut("Réunion samedi à neuf heures", 15), "Réunion samedi…");
        assert_eq!(debut("Quand ? Lundi", 40), "Quand\u{a0}? Lundi");
        assert_eq!(debut("Anticonstitutionnellement", 6), "Antico…");
        assert_eq!(debut("  ", 6), "");
    }
}
