//! « Bulletins » (B28, D-087) : lire, apprécier et imprimer les bulletins d'une classe. Tout est
//! figé à la clôture (D43) ; seules les appréciations et la distinction changent encore.

use std::collections::{BTreeMap, BTreeSet};

use domaine::enums::{StatutBulletin, TypeDistinction};
use domaine::id::{
    BulletinId, BulletinLigneId, CalendrierPeriodeId, ClasseId, DistinctionId, EcoleId, EleveId,
    InscriptionId,
};
use domaine::texte::cle_de_comparaison;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::conduite::{ClasseChoix, PeriodeChoix};
use super::moyennes::{moyenne_fr, pluriel, rang_fr};
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::annee::annee_ouverte;
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::evaluation::bulletins::{
    BulletinVue, DemandeDistinction, accorder_distinction, charger, ecrire_generale,
    ecrire_matiere, exiger_lecture, lit_tous_les_bulletins, retirer_distinction,
};
use crate::evaluation::lecture::classes_aux_moyennes;
use crate::finances::impayes::bulletins_retenus;
use crate::rejouer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeBulletins {
    #[default]
    Tous,
    /// Il manque l'appréciation que la personne écrit.
    AApprecier,
    Distingues,
    /// Remise bloquée par un impayé (D68).
    Retenus,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeBulletins {
    pub classe: Option<ClasseId>,
    pub periode: Option<CalendrierPeriodeId>,
    pub groupe: Option<GroupeBulletins>,
    pub texte: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteBulletins {
    pub groupe: GroupeBulletins,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: &'static str,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDeBulletin {
    pub bulletin: BulletinId,
    pub nom_affiche: String,
    /// Toujours visible à l'école (D-085 point 4) ; imprimé selon le réglage (D44).
    pub rang: Option<String>,
    pub moyenne: Option<String>,
    pub mention: Option<String>,
    pub ton: &'static str,
    pub appreciation: Option<String>,
    /// « Appréciation à écrire », « À écrire : Mathématiques ».
    pub a_faire: Option<String>,
    pub distinction: Option<&'static str>,
    pub retenu: bool,
}

/// Où aller quand il n'y a pas de bulletin à montrer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Suite {
    pub ecran: &'static str,
    pub bouton: &'static str,
}

/// Remplir les appréciations vides avec la phrase de la mention : un geste, après confirmation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Propositions {
    pub titre: String,
    /// « Bien (4) : Bon trimestre… ».
    pub phrases: Vec<String>,
    pub bouton: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EcranBulletins {
    pub titre: &'static str,
    pub resume: String,
    pub classes: Vec<ClasseChoix>,
    pub classe: Option<ClasseId>,
    pub periodes: Vec<PeriodeChoix>,
    pub periode: Option<CalendrierPeriodeId>,
    pub cartes: Vec<CarteBulletins>,
    pub propositions: Option<Propositions>,
    /// « Imprimer les 3 bulletins » : ceux qui sont montrés.
    pub imprimer: Option<String>,
    pub lignes: Vec<LigneDeBulletin>,
    pub compte: String,
    pub vide: Option<String>,
    pub suite: Option<Suite>,
    pub filtre: bool,
    pub bloque: Option<&'static str>,
    pub fait: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereDeFeuille {
    pub ligne: BulletinLigneId,
    pub version: i64,
    pub matiere: String,
    pub coefficient: Option<String>,
    pub moyenne: Option<String>,
    /// « Hors de la moyenne », « Non classée ».
    pub note: Option<&'static str>,
    pub rang: Option<String>,
    pub moyenne_classe: Option<String>,
    pub enseignant: Option<String>,
    pub appreciation: Option<String>,
    pub modifiable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChoixDistinction {
    pub code: TypeDistinction,
    pub libelle: &'static str,
}

/// Un bulletin tel qu'il s'imprime, et ce que la personne peut y écrire.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Feuille {
    pub bulletin: BulletinId,
    pub version: i64,
    pub eleve: EleveId,
    pub ecole: String,
    /// « Bulletin du 1er trimestre ».
    pub titre: String,
    pub annee: String,
    pub classe: String,
    pub niveau: String,
    pub nom_affiche: String,
    pub matricule: Option<String>,
    /// Vrai : au moins une matière porte un rang à imprimer.
    pub avec_rang: bool,
    pub matieres: Vec<MatiereDeFeuille>,
    pub moyenne: Option<String>,
    pub bareme: String,
    /// Vide si l'école n'imprime pas le rang (D44).
    pub rang: Option<String>,
    pub reperes: Option<String>,
    pub mention: Option<String>,
    pub distinction: Option<&'static str>,
    pub conduite: Option<String>,
    /// D56 : vide si l'école ne les imprime pas.
    pub assiduite: Vec<String>,
    /// D120 : vide si l'école ne les imprime pas.
    pub sanctions: Vec<String>,
    pub appreciation: Option<String>,
    pub fait_le: String,
    /// D68 : ce qui bloque la remise, dit à l'école, jamais imprimé.
    pub retenu: Option<String>,
    /// Imprimé sur la feuille d'un bulletin retenu.
    pub archives: Option<&'static str>,
    pub peut_apprecier: bool,
    /// Phrase de la mention, quand elle peut encore être reprise.
    pub proposition: Option<String>,
    /// « La mention a changé : cette phrase était celle d'une autre mention. »
    pub a_revoir: Option<&'static str>,
    pub peut_distinguer: bool,
    pub distinctions: Vec<ChoixDistinction>,
    pub distinction_choisie: Option<TypeDistinction>,
    pub distinction_motif: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct AppreciationGenerale {
    pub version: i64,
    pub texte: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct AppreciationMatiere {
    pub ligne: BulletinLigneId,
    pub version: i64,
    pub texte: String,
}

/// Ce que la personne a changé sur une feuille, et rien d'autre.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct EnvoiAppreciations {
    pub bulletin: BulletinId,
    pub generale: Option<AppreciationGenerale>,
    #[serde(default)]
    pub matieres: Vec<AppreciationMatiere>,
}

fn libelle_distinction(d: TypeDistinction) -> &'static str {
    match d {
        TypeDistinction::Encouragements => "Encouragements",
        TypeDistinction::Felicitations => "Félicitations",
        TypeDistinction::TableauHonneur => "Tableau d'honneur",
    }
}

const ARCHIVES: &str = "Exemplaire pour les archives de l'école, à ne pas remettre.";

struct Info {
    eleve: Uuid,
    nom_recherche: String,
    fille: bool,
}

/// Les bulletins valides d'une classe et tout ce qui les entoure, lus une seule fois.
struct Classe {
    bulletins: Vec<BulletinVue>,
    infos: BTreeMap<Uuid, Info>,
    /// Impayé des élèves dont la remise est bloquée aujourd'hui.
    retenus: BTreeMap<Uuid, i64>,
    /// Les phrases proposées, toutes mentions confondues.
    phrases: BTreeSet<String>,
    /// Les lignes de bulletin dont la personne enseigne la matière.
    siennes: BTreeSet<Uuid>,
    toutes: bool,
    /// Elle écrit l'appréciation générale : toute l'école, ou titulaire de cette classe.
    generale: bool,
    distingue: bool,
    voit_l_impaye: bool,
}

/// Les bulletins valides de la classe, leurs matières dans l'ordre de la feuille, et les élèves.
async fn bulletins_et_eleves(
    cx: &mut PgConnection,
    ecole: EcoleId,
    classe: Uuid,
    periode: Uuid,
) -> Result<(Vec<BulletinVue>, BTreeMap<Uuid, Info>), Erreur> {
    let mut bulletins = charger(cx, ecole, None, Some((classe, periode))).await?;
    for b in &mut bulletins {
        b.lignes
            .sort_by_key(|l| (l.conduite, cle_de_comparaison(&l.matiere)));
    }
    let ids: Vec<Uuid> = bulletins.iter().map(|b| b.inscription.0).collect();
    let infos = sqlx::query!(
        "SELECT i.id, e.id AS eleve, e.nom_recherche, e.sexe
           FROM inscription i JOIN eleve e ON e.id = i.eleve_id WHERE i.id = ANY($1)",
        &ids
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.id,
            Info {
                eleve: r.eleve,
                nom_recherche: r.nom_recherche,
                fille: r.sexe == "F",
            },
        )
    })
    .collect();
    Ok((bulletins, infos))
}

async fn lire_la_classe(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classe: Uuid,
    periode: Uuid,
    le: Date,
) -> Result<Classe, Erreur> {
    let permissions = droits::de(cx, ctx).await?.permissions();
    let a = |p: &str| permissions.contains(p);
    let c = sqlx::query!(
        r#"SELECT c.annee_scolaire_id,
                  EXISTS (SELECT 1 FROM enseignant n
                           WHERE n.id = c.titulaire_id AND n.utilisateur_id = $3
                             AND n.deleted_at IS NULL) AS "titulaire!"
             FROM classe c WHERE c.id = $1 AND c.ecole_id = $2"#,
        classe,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "classe" })?;
    let (bulletins, infos) = bulletins_et_eleves(cx, ctx.ecole_id, classe, periode).await?;
    let paires: Vec<(Uuid, Uuid)> = infos.iter().map(|(i, x)| (*i, x.eleve)).collect();
    let retenus =
        bulletins_retenus(&mut *cx, ctx.ecole_id, c.annee_scolaire_id, &paires, le).await?;
    let phrases = sqlx::query_scalar!(
        r#"SELECT DISTINCT appreciation_proposee AS "phrase!" FROM mention
            WHERE appreciation_proposee IS NOT NULL"#
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect();
    let siennes = sqlx::query_scalar!(
        "SELECT l.id FROM bulletin_ligne l
           JOIN bulletin b ON b.id = l.bulletin_id
           JOIN attribution a ON a.classe_id = b.classe_id AND a.deleted_at IS NULL
           JOIN programme p ON p.id = a.programme_id AND p.matiere_id = l.matiere_id
           JOIN enseignant n ON n.id = a.enseignant_id
          WHERE b.classe_id = $1 AND b.calendrier_periode_id = $2 AND b.statut = 'valide'
            AND n.utilisateur_id = $3",
        classe,
        periode,
        ctx.utilisateur_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .collect();
    let toutes = a("bulletin.apprecier_toutes");
    Ok(Classe {
        bulletins,
        infos,
        retenus,
        phrases,
        siennes,
        toutes,
        generale: toutes || (a("bulletin.apprecier_siennes") && c.titulaire),
        distingue: a("distinction.accorder"),
        // Les mêmes personnes que la remise du bulletin (D68) ; un enseignant ne lit pas la dette.
        voit_l_impaye: toutes || a("impaye.consulter") || a("periode.cloturer"),
    })
}

impl Classe {
    /// Vrai : la phrase écrite est celle d'une autre mention (reprise après une réouverture).
    fn phrase_d_une_autre(&self, b: &BulletinVue) -> bool {
        b.appreciation.as_ref().is_some_and(|x| {
            self.phrases.contains(x) && b.appreciation_proposee.as_ref() != Some(x)
        })
    }

    /// Ce que la personne a encore à écrire. Le titulaire et la direction : l'appréciation
    /// générale ; un autre enseignant : sa matière **[HYPOTHÈSE]**. Rien n'est obligatoire.
    fn a_faire(&self, b: &BulletinVue) -> Option<String> {
        if self.generale {
            return if b.appreciation.is_none() {
                Some("Appréciation à écrire".into())
            } else if self.phrase_d_une_autre(b) {
                Some("Appréciation à revoir : la mention a changé".into())
            } else {
                None
            };
        }
        let vides: Vec<&str> = b
            .lignes
            .iter()
            .filter(|l| self.siennes.contains(&l.id.0) && l.appreciation.is_none())
            .map(|l| l.matiere.as_str())
            .collect();
        (!vides.is_empty()).then(|| format!("À écrire : {}", vides.join(", ")))
    }

    fn dans(&self, b: &BulletinVue, g: GroupeBulletins) -> bool {
        match g {
            GroupeBulletins::Tous => true,
            GroupeBulletins::AApprecier => self.a_faire(b).is_some(),
            GroupeBulletins::Distingues => b.distinction.is_some(),
            GroupeBulletins::Retenus => self.retenus.contains_key(&b.inscription.0),
        }
    }

    /// Les bulletins montrés : ce sont aussi ceux qu'on imprime.
    fn choisis(&self, d: &DemandeBulletins) -> Vec<&BulletinVue> {
        let groupe = d.groupe.unwrap_or_default();
        let brut = d.texte.as_deref().map(str::trim).unwrap_or("");
        let cle = cle_de_comparaison(brut);
        self.bulletins
            .iter()
            .filter(|b| {
                self.dans(b, groupe)
                    && (cle.is_empty()
                        || self
                            .infos
                            .get(&b.inscription.0)
                            .is_some_and(|i| i.nom_recherche.contains(cle.as_str()))
                        || b.matricule
                            .as_deref()
                            .is_some_and(|m| m.eq_ignore_ascii_case(brut)))
            })
            .collect()
    }

    fn fille(&self, b: &BulletinVue) -> bool {
        self.infos.get(&b.inscription.0).is_some_and(|i| i.fille)
    }

    fn rang(&self, b: &BulletinVue) -> Option<String> {
        let r = b.rang?;
        let partage = self.bulletins.iter().filter(|x| x.rang == Some(r)).count() > 1;
        Some(rang_fr(r as u32, partage, self.fille(b)))
    }
}

fn filtre(d: &DemandeBulletins) -> bool {
    d.groupe.unwrap_or_default() != GroupeBulletins::Tous
        || d.texte.as_deref().is_some_and(|t| !t.trim().is_empty())
}

/// L'écran : les bulletins d'une classe pour une période.
pub async fn ecran_bulletins(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeBulletins,
    le: Date,
) -> Result<EcranBulletins, Erreur> {
    let mut cx = pool.acquire().await?;
    let toutes = lit_tous_les_bulletins(&mut cx, ctx).await?;
    let permissions = droits::de(&mut cx, ctx).await?.permissions();
    let mut e = EcranBulletins {
        titre: "Bulletins",
        resume: String::new(),
        classes: Vec::new(),
        classe: None,
        periodes: Vec::new(),
        periode: None,
        cartes: Vec::new(),
        propositions: None,
        imprimer: None,
        lignes: Vec::new(),
        compte: String::new(),
        vide: None,
        suite: None,
        filtre: filtre(d),
        bloque: None,
        fait: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    let classes = classes_aux_moyennes(&mut cx, ctx, annee.0, toutes).await?;
    // La classe demandée ; sinon celle dont on est titulaire ; sinon la première.
    let Some(classe) = d
        .classe
        .and_then(|k| classes.iter().find(|c| c.id == k))
        .or_else(|| classes.iter().find(|c| c.titulaire))
        .or(classes.first())
    else {
        e.bloque = Some(if toutes {
            "Aucune classe cette année."
        } else {
            "Vous n'enseignez dans aucune classe cette année."
        });
        return Ok(e);
    };
    e.classe = Some(classe.id);
    e.classes = classes
        .iter()
        .map(|c| ClasseChoix {
            classe: c.id,
            libelle: c.nom.clone(),
            groupe: c.groupe.clone(),
        })
        .collect();

    let periodes = sqlx::query!(
        r#"SELECT cp.id, ph.libelle, cp.date_debut, cp.date_fin, cp.cloturee,
                  (SELECT max(r.ouverte_le) FROM reouverture_periode r
                    WHERE r.calendrier_periode_id = cp.id AND r.classe_id = c.id
                      AND r.fermee_le IS NULL AND r.deleted_at IS NULL) AS rouverte_le
             FROM classe c
             JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id
                              AND k.cycle_id = c.cycle_id AND k.deleted_at IS NULL
             JOIN calendrier_periode cp ON cp.calendrier_id = k.id AND cp.deleted_at IS NULL
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE c.id = $1
            ORDER BY cp.date_debut"#,
        classe.id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    // La période demandée ; sinon la dernière clôturée ; sinon la dernière commencée.
    let Some(choisie) = d
        .periode
        .and_then(|p| periodes.iter().find(|r| r.id == p.0))
        .or_else(|| periodes.iter().rev().find(|r| r.cloturee))
        .or_else(|| periodes.iter().rev().find(|r| r.date_debut <= le))
        .or(periodes.first())
    else {
        e.vide = Some("Le calendrier de cette classe n'a pas encore de période.".into());
        return Ok(e);
    };
    e.periodes = periodes
        .iter()
        .map(|r| PeriodeChoix {
            periode: CalendrierPeriodeId(r.id),
            libelle: format!(
                "{} · du {} au {}{}",
                r.libelle,
                date_fr(r.date_debut),
                date_fr(r.date_fin),
                match (r.cloturee, r.rouverte_le) {
                    (true, Some(_)) => " · rouverte",
                    (true, None) => " · clôturée",
                    _ if (r.date_debut..=r.date_fin).contains(&le) => " · en cours",
                    _ => "",
                }
            ),
        })
        .collect();
    e.periode = Some(CalendrierPeriodeId(choisie.id));
    let debut = format!("{} · {}", classe.nom, choisie.libelle);
    let peut_terminer =
        permissions.contains("reouverture.fermer") || permissions.contains("periode.cloturer");
    if !choisie.cloturee || choisie.rouverte_le.is_some() {
        e.resume = debut;
        e.vide = Some(match choisie.rouverte_le {
            Some(t) => format!(
                "Classe rouverte le {} pour une correction. Ses bulletins reviendront quand la \
                 réouverture sera terminée.",
                date_fr(t.date())
            ),
            None => "Les bulletins se font à la clôture de la période.".into(),
        });
        e.suite = Some(if peut_terminer {
            Suite {
                ecran: "notes.cloturer",
                bouton: "Clôturer la période",
            }
        } else {
            Suite {
                ecran: "notes.moyennes",
                bouton: "Voir les moyennes",
            }
        });
        return Ok(e);
    }

    let c = lire_la_classe(&mut cx, ctx, classe.id.0, choisie.id, le).await?;
    drop(cx);
    if c.bulletins.is_empty() {
        e.resume = debut;
        e.vide = Some("Aucun bulletin pour cette classe à cette période.".into());
        return Ok(e);
    }
    e.resume = format!(
        "{debut} · {}",
        pluriel(c.bulletins.len(), "bulletin", "bulletins")
    );
    let groupe = d.groupe.unwrap_or_default();
    let combien = |g| c.bulletins.iter().filter(|b| c.dans(b, g)).count();
    let carte = |g, titre, detail, ton| CarteBulletins {
        groupe: g,
        titre,
        nombre: nombre(combien(g) as i64),
        detail,
        ton,
        actif: groupe == g,
    };
    e.cartes = vec![carte(
        GroupeBulletins::Tous,
        "Bulletins",
        "toute la classe",
        "neutre",
    )];
    if c.generale || !c.siennes.is_empty() {
        let reste = combien(GroupeBulletins::AApprecier);
        e.cartes.push(carte(
            GroupeBulletins::AApprecier,
            "À apprécier",
            if reste == 0 {
                "tout est écrit"
            } else if c.generale {
                "appréciation générale"
            } else {
                "dans votre matière"
            },
            if reste == 0 { "bon" } else { "attention" },
        ));
    }
    e.cartes.push(carte(
        GroupeBulletins::Distingues,
        "Distinctions",
        "accordées cette période",
        "neutre",
    ));
    // Sans règle d'impayé, rien n'est retenu : pas de carte pour rien (D-032).
    if !c.retenus.is_empty() || groupe == GroupeBulletins::Retenus {
        e.cartes.push(carte(
            GroupeBulletins::Retenus,
            "À ne pas remettre",
            "remise bloquée",
            "attention",
        ));
    }

    if c.generale {
        let mut par_phrase: Vec<(&str, &str, usize)> = Vec::new();
        for b in c.bulletins.iter().filter(|b| b.appreciation.is_none()) {
            let (Some(m), Some(p)) = (&b.mention, &b.appreciation_proposee) else {
                continue;
            };
            match par_phrase.iter_mut().find(|x| x.0 == m) {
                Some(x) => x.2 += 1,
                None => par_phrase.push((m, p, 1)),
            }
        }
        let n: usize = par_phrase.iter().map(|x| x.2).sum();
        if n > 0 {
            e.propositions = Some(Propositions {
                titre: if n > 1 {
                    format!("{n} appréciations vides reçoivent la phrase de leur mention")
                } else {
                    "L'appréciation vide reçoit la phrase de sa mention".into()
                },
                phrases: par_phrase
                    .iter()
                    .map(|(m, p, n)| format!("{m} ({n}) : « {p} »"))
                    .collect(),
                bouton: if n > 1 {
                    format!("Remplir les {n} appréciations")
                } else {
                    "Remplir l'appréciation".into()
                },
            });
        }
    }

    let choisis = c.choisis(d);
    e.imprimer = match choisis.len() {
        0 => None,
        1 => Some("Imprimer le bulletin".into()),
        n => Some(format!("Imprimer les {n} bulletins")),
    };
    e.lignes = choisis
        .iter()
        .map(|b| LigneDeBulletin {
            bulletin: b.id,
            nom_affiche: nom_affiche(&b.nom, &b.prenom, b.suffixe_homonyme),
            rang: c.rang(b),
            moyenne: b.moyenne_generale.map(moyenne_fr),
            mention: b.mention.clone(),
            ton: match b.moyenne_generale {
                Some(m) if m.en_centiemes() * 2 >= b.base_notation.en_centiemes() => "bon",
                _ => "neutre",
            },
            appreciation: b.appreciation.clone(),
            a_faire: c.a_faire(b),
            distinction: b.distinction.map(libelle_distinction),
            retenu: c.retenus.contains_key(&b.inscription.0),
        })
        .collect();
    e.compte = if e.filtre {
        format!(
            "{} sur {}",
            pluriel(e.lignes.len(), "bulletin", "bulletins"),
            c.bulletins.len()
        )
    } else {
        pluriel(e.lignes.len(), "bulletin", "bulletins")
    };
    if e.lignes.is_empty() {
        e.vide = Some("Aucun bulletin ne correspond.".into());
    }
    Ok(e)
}

/// Les feuilles prêtes à montrer : la classe a été lue une fois, on écrit celles qu'on veut.
async fn feuilles_de(
    cx: &mut PgConnection,
    ecole: EcoleId,
    c: &Classe,
    choisis: &[&BulletinVue],
    classe: Uuid,
    periode: Uuid,
) -> Result<Vec<Feuille>, Erreur> {
    let entete = sqlx::query!(
        r#"SELECT o.nom AS ecole, a.libelle AS annee, s.statut <> 'cloturee' AS "ouverte!",
                  c.nom AS classe, y.libelle || ' · ' || n.libelle AS "niveau!",
                  ph.libelle AS periode
             FROM classe c
             JOIN ecole o ON o.id = c.ecole_id
             JOIN annee_scolaire s ON s.id = c.annee_scolaire_id
             JOIN annee a ON a.id = s.annee_id
             JOIN cycle y ON y.id = c.cycle_id
             JOIN niveau n ON n.id = c.niveau_id
             JOIN calendrier_periode cp ON cp.id = $2
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE c.id = $1 AND c.ecole_id = $3"#,
        classe,
        periode,
        ecole.0
    )
    .fetch_one(&mut *cx)
    .await?;
    let inscriptions: Vec<Uuid> = choisis.iter().map(|b| b.inscription.0).collect();
    let motifs: BTreeMap<Uuid, Option<String>> = if c.distingue {
        sqlx::query!(
            "SELECT inscription_id, motif FROM distinction
              WHERE inscription_id = ANY($1) AND calendrier_periode_id = $2
                AND deleted_at IS NULL",
            &inscriptions,
            periode
        )
        .fetch_all(&mut *cx)
        .await?
        .into_iter()
        .map(|r| (r.inscription_id, r.motif))
        .collect()
    } else {
        BTreeMap::new()
    };
    let mut partages: BTreeMap<(&str, i32), usize> = BTreeMap::new();
    for l in c.bulletins.iter().flat_map(|b| &b.lignes) {
        if let Some(r) = l.rang {
            *partages.entry((&l.matiere, r)).or_default() += 1;
        }
    }
    Ok(choisis
        .iter()
        .map(|b| {
            let fille = c.fille(b);
            let matieres: Vec<MatiereDeFeuille> = b
                .lignes
                .iter()
                .map(|l| MatiereDeFeuille {
                    ligne: l.id,
                    version: l.version,
                    matiere: l.matiere.clone(),
                    coefficient: l.coefficient.map(|x| x.to_string()),
                    moyenne: l.moyenne.map(moyenne_fr),
                    note: match (l.moyenne, l.compte_dans_moyenne) {
                        (None, _) => Some("Non classée"),
                        (Some(_), false) => Some("Hors de la moyenne"),
                        _ => None,
                    },
                    rang: l.rang.filter(|_| b.afficher_rang).map(|r| {
                        let n = partages.get(&(l.matiere.as_str(), r)).copied();
                        rang_fr(r as u32, n.unwrap_or(1) > 1, fille)
                    }),
                    moyenne_classe: l.moyenne_classe.map(moyenne_fr),
                    enseignant: l.enseignant.clone(),
                    appreciation: l.appreciation.clone(),
                    modifiable: entete.ouverte && (c.toutes || c.siennes.contains(&l.id.0)),
                })
                .collect();
            let peut_apprecier = entete.ouverte && c.generale;
            let retenu = c.retenus.get(&b.inscription.0);
            Feuille {
                bulletin: b.id,
                version: b.version,
                eleve: EleveId(
                    c.infos
                        .get(&b.inscription.0)
                        .map_or(Uuid::nil(), |i| i.eleve),
                ),
                ecole: entete.ecole.clone(),
                titre: format!("Bulletin · {}", entete.periode),
                annee: format!("Année scolaire {}", entete.annee),
                classe: entete.classe.clone(),
                niveau: entete.niveau.clone(),
                nom_affiche: nom_affiche(&b.nom, &b.prenom, b.suffixe_homonyme),
                matricule: b.matricule.clone(),
                avec_rang: b.afficher_rang && b.lignes.iter().any(|l| l.rang.is_some()),
                matieres,
                moyenne: b.moyenne_generale.map(moyenne_fr),
                bareme: format!("sur {}", b.base_notation),
                rang: c
                    .rang(b)
                    .filter(|_| b.afficher_rang)
                    .map(|r| format!("{r} sur {}", b.effectif_classe)),
                reperes: b.moyenne_classe.zip(b.moyenne_max).zip(b.moyenne_min).map(
                    |((m, h), x)| {
                        format!(
                            "Moyenne de la classe {} · la plus haute {} · la plus basse {}",
                            moyenne_fr(m),
                            moyenne_fr(h),
                            moyenne_fr(x)
                        )
                    },
                ),
                mention: b.mention.clone(),
                distinction: b.distinction.map(libelle_distinction),
                // Comptée dans la moyenne, la conduite a déjà sa ligne (D118).
                conduite: b
                    .note_conduite
                    .filter(|_| !b.lignes.iter().any(|l| l.conduite))
                    .map(|n| format!("{} sur {}", moyenne_fr(n), b.base_notation)),
                assiduite: if b.afficher_absences {
                    assiduite(b)
                } else {
                    Vec::new()
                },
                sanctions: sanctions(b),
                appreciation: b.appreciation.clone(),
                fait_le: format!("Fait le {}", date_fr(b.date_generation.date())),
                retenu: retenu.map(|n| {
                    if c.voit_l_impaye {
                        format!(
                            "Remise bloquée : {} en retard. L'école peut imprimer un exemplaire \
                             pour ses archives ; une dérogation se donne dans « Impayés ».",
                            gnf(*n)
                        )
                    } else {
                        "Remise bloquée : voir la direction avant de le donner.".into()
                    }
                }),
                archives: retenu.map(|_| ARCHIVES),
                peut_apprecier,
                proposition: b
                    .appreciation_proposee
                    .clone()
                    .filter(|p| peut_apprecier && b.appreciation.as_ref() != Some(p)),
                a_revoir: (peut_apprecier && c.phrase_d_une_autre(b)).then_some(
                    "La mention a changé depuis : cette phrase était celle d'une autre mention.",
                ),
                peut_distinguer: entete.ouverte && c.distingue,
                distinctions: TypeDistinction::TOUTES
                    .iter()
                    .map(|t| ChoixDistinction {
                        code: *t,
                        libelle: libelle_distinction(*t),
                    })
                    .collect(),
                distinction_choisie: b.distinction,
                distinction_motif: motifs.get(&b.inscription.0).cloned().flatten(),
            }
        })
        .collect())
}

/// Le bulletin que lit une famille sur le portail (D-115) : la feuille imprimée, mot pour mot,
/// sans rien de ce que seule l'école voit. L'appelant a vérifié le droit de lire ce bulletin.
pub(crate) async fn feuille_de_famille(
    cx: &mut PgConnection,
    ecole: EcoleId,
    b: &BulletinVue,
) -> Result<Option<Feuille>, Erreur> {
    let (bulletins, infos) = bulletins_et_eleves(cx, ecole, b.classe.0, b.periode.0).await?;
    let c = Classe {
        bulletins,
        infos,
        retenus: BTreeMap::new(),
        phrases: BTreeSet::new(),
        siennes: BTreeSet::new(),
        toutes: false,
        generale: false,
        distingue: false,
        voit_l_impaye: false,
    };
    let choisis: Vec<&BulletinVue> = c.bulletins.iter().filter(|x| x.id == b.id).collect();
    Ok(
        feuilles_de(cx, ecole, &c, &choisis, b.classe.0, b.periode.0)
            .await?
            .pop(),
    )
}

/// D56 : les compteurs figés, en demi-journées. Rien à dire se dit aussi.
fn assiduite(b: &BulletinVue) -> Vec<String> {
    let mut v = Vec::new();
    let mut dire = |n: i32, un: &str, plusieurs: &str| {
        if n > 0 {
            v.push(pluriel(n as usize, un, plusieurs));
        }
    };
    dire(
        b.absences_justifiees,
        "demi-journée d'absence justifiée",
        "demi-journées d'absence justifiées",
    );
    dire(
        b.absences_non_justifiees,
        "demi-journée d'absence non justifiée",
        "demi-journées d'absence non justifiées",
    );
    dire(b.retards, "retard", "retards");
    dire(b.departs_anticipes, "départ anticipé", "départs anticipés");
    if v.is_empty() {
        v.push("Aucune absence, aucun retard".into());
    }
    v
}

/// D120 et D122 : les sanctions, et les jours d'exclusion comptés à part, seulement si l'école
/// les met sur le bulletin **[HYPOTHÈSE pour les jours : ils diraient la sanction]**.
fn sanctions(b: &BulletinVue) -> Vec<String> {
    let Some(s) = &b.sanctions else {
        return Vec::new();
    };
    let mut v: Vec<String> = s
        .iter()
        .map(|x| format!("{} du {}", x.type_sanction, date_fr(x.date_decision)))
        .collect();
    if b.jours_exclusion > 0 {
        v.push(pluriel(
            b.jours_exclusion as usize,
            "jour d'exclusion",
            "jours d'exclusion",
        ));
    }
    v
}

/// Les feuilles des bulletins montrés (même filtre que l'écran), pour l'impression. La remise
/// bloquée est relue à ce moment-là (D68).
pub async fn feuilles(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeBulletins,
    le: Date,
) -> Result<Vec<Feuille>, Erreur> {
    let (Some(classe), Some(periode)) = (d.classe, d.periode) else {
        return Err(Erreur::validation(
            "CLASSE_ET_PERIODE",
            "Choisir la classe et la période.",
        ));
    };
    let mut cx = pool.acquire().await?;
    exiger_lecture(&mut cx, ctx, classe.0).await?;
    let c = lire_la_classe(&mut cx, ctx, classe.0, periode.0, le).await?;
    let choisis = c.choisis(d);
    if choisis.is_empty() {
        return Ok(Vec::new());
    }
    feuilles_de(&mut cx, ctx.ecole_id, &c, &choisis, classe.0, periode.0).await
}

struct Vise {
    annee: Uuid,
    classe: Uuid,
    periode: Uuid,
    inscription: Uuid,
}

/// Le bulletin visé, encore valide : annulé, on dit pourquoi il a disparu.
async fn vise(cx: &mut PgConnection, ctx: &Contexte, bulletin: BulletinId) -> Result<Vise, Erreur> {
    let b = sqlx::query!(
        "SELECT annee_scolaire_id, classe_id, calendrier_periode_id, inscription_id, statut
           FROM bulletin WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        bulletin.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "bulletin" })?;
    exiger_lecture(cx, ctx, b.classe_id).await?;
    if b.statut == StatutBulletin::Annule.as_str() {
        return Err(Erreur::metier(
            "BULLETIN_ANNULE",
            "Ce bulletin vient d'être annulé : la classe a été rouverte. Revenir à la liste.",
        ));
    }
    Ok(Vise {
        annee: b.annee_scolaire_id,
        classe: b.classe_id,
        periode: b.calendrier_periode_id,
        inscription: b.inscription_id,
    })
}

/// Un bulletin, tel qu'il s'imprime.
pub async fn feuille(
    pool: &PgPool,
    ctx: &Contexte,
    bulletin: BulletinId,
    le: Date,
) -> Result<Feuille, Erreur> {
    let mut cx = pool.acquire().await?;
    let v = vise(&mut cx, ctx, bulletin).await?;
    let c = lire_la_classe(&mut cx, ctx, v.classe, v.periode, le).await?;
    let choisis: Vec<&BulletinVue> = c.bulletins.iter().filter(|b| b.id == bulletin).collect();
    feuilles_de(&mut cx, ctx.ecole_id, &c, &choisis, v.classe, v.periode)
        .await?
        .pop()
        .ok_or(Erreur::Introuvable { entite: "bulletin" })
}

/// Enregistre d'un coup ce qui a changé sur la feuille : tout, ou rien.
pub async fn apprecier(
    pool: &PgPool,
    ctx: &Contexte,
    envoi: &EnvoiAppreciations,
    le: Date,
) -> Result<Feuille, Erreur> {
    let mut matieres = envoi.matieres.clone();
    matieres.sort_by_key(|m| m.ligne.0);
    let ids: Vec<Uuid> = matieres.iter().map(|m| m.ligne.0).collect();
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let ailleurs = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM bulletin_ligne
                               WHERE id = ANY($1) AND bulletin_id <> $2) AS "oui!""#,
            &ids,
            envoi.bulletin.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if ailleurs {
            return Err(Erreur::validation(
                "LIGNE_D_UN_AUTRE_BULLETIN",
                "Cette matière est celle d'un autre bulletin.",
            ));
        }
        if let Some(g) = &envoi.generale {
            ecrire_generale(&mut tx, ctx, envoi.bulletin, g.version, &g.texte).await?;
        }
        for m in &matieres {
            ecrire_matiere(&mut tx, ctx, m.ligne, m.version, &m.texte).await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await?;
    feuille(pool, ctx, envoi.bulletin, le).await
}

/// Remplit les appréciations générales vides de la classe avec la phrase de la mention
/// **[AMÉLIORATION]**. Demandé par la personne, jamais fait d'office ; rien n'est remplacé.
pub async fn reprendre_les_phrases(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeBulletins,
    le: Date,
) -> Result<EcranBulletins, Erreur> {
    let (Some(classe), Some(periode)) = (d.classe, d.periode) else {
        return Err(Erreur::validation(
            "CLASSE_ET_PERIODE",
            "Choisir la classe et la période.",
        ));
    };
    let faits = rejouer!(async {
        let mut tx = pool.begin().await?;
        exiger_lecture(&mut tx, ctx, classe.0).await?;
        let c = lire_la_classe(&mut tx, ctx, classe.0, periode.0, le).await?;
        if !c.generale {
            return Err(Erreur::interdit("bulletin.apprecier_toutes"));
        }
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM classe WHERE id = $1 AND ecole_id = $2",
            classe.0,
            ctx.ecole_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let n = sqlx::query!(
            "UPDATE bulletin b SET appreciation = x.appreciation_proposee, modifie_par = $4,
                                   appareil_id = $5
               FROM mention x
              WHERE x.id = b.mention_id AND x.appreciation_proposee IS NOT NULL
                AND b.classe_id = $1 AND b.calendrier_periode_id = $2 AND b.ecole_id = $3
                AND b.statut = 'valide' AND b.appreciation IS NULL AND b.deleted_at IS NULL",
            classe.0,
            periode.0,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(n as usize)
    })
    .await?;
    let mut e = ecran_bulletins(pool, ctx, d, le).await?;
    e.fait = Some(match faits {
        0 => "Aucune appréciation vide : rien n'a changé.".into(),
        1 => "1 appréciation remplie. Elle reste modifiable.".into(),
        n => format!("{n} appréciations remplies. Elles restent modifiables."),
    });
    Ok(e)
}

/// Accorde, change ou retire (`None`) la distinction de l'élève pour la période (D160).
pub async fn distinguer(
    pool: &PgPool,
    ctx: &Contexte,
    bulletin: BulletinId,
    distinction: Option<TypeDistinction>,
    motif: Option<&str>,
    le: Date,
) -> Result<Feuille, Erreur> {
    let mut cx = pool.acquire().await?;
    let v = vise(&mut cx, ctx, bulletin).await?;
    let (inscription, periode) = (InscriptionId(v.inscription), CalendrierPeriodeId(v.periode));
    match distinction {
        Some(distinction) => {
            drop(cx);
            let d = DemandeDistinction {
                inscription,
                periode,
                distinction,
                motif: motif.map(str::to_owned),
            };
            accorder_distinction(pool, ctx, &d).await?;
        }
        None => {
            droits::de(&mut cx, ctx)
                .await?
                .exiger("distinction.accorder")?;
            annee_ouverte(&mut cx, ctx, v.annee).await?;
            let id = sqlx::query_scalar!(
                "SELECT id FROM distinction
                  WHERE inscription_id = $1 AND calendrier_periode_id = $2
                    AND deleted_at IS NULL",
                v.inscription,
                v.periode
            )
            .fetch_optional(&mut *cx)
            .await?;
            drop(cx);
            // Déjà retirée par quelqu'un d'autre : c'est ce que l'on voulait.
            if let Some(id) = id {
                retirer_distinction(pool, ctx, DistinctionId(id)).await?;
            }
        }
    }
    feuille(pool, ctx, bulletin, le).await
}
