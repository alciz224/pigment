//! Ce que reçoit un appareil : **selon le rôle** de la personne connectée (D-026, point 3,
//! choix du porteur du projet).
//!
//! Le tirage lit le journal de l'école comme un paquet montant (même instantané, parents
//! d'abord), puis ne garde que les lignes du périmètre de la personne. Le périmètre a une
//! empreinte : quand elle change (nouvelle classe, élève arrivé, rôle changé), l'appareil
//! recommence depuis zéro, pour que rien ne manque et que rien ne reste de ce qui n'est plus
//! à lui **[HYPOTHÈSE]**. Les empreintes de mot de passe ne partent jamais.

use std::collections::BTreeSet;

use coeur::Erreur;
use coeur::contexte::Contexte;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Ligne, Paquet, Sens, preparer_paquet};

/// Colonnes qui ne quittent jamais le serveur.
const SECRETS: &[&str] = &["mot_de_passe_hash", "code_activation_hash"];

/// Ce que la personne peut recevoir.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Perimetre {
    /// Direction et secrétariat : toute la scolarité, tuteurs compris.
    pub scolarite: bool,
    /// Direction pédagogique : toutes les évaluations, notes, bulletins et décisions.
    pub resultats: bool,
    /// Gestion du personnel : comptes, affectations, droits de tous.
    pub personnel: bool,
    /// Surveillance et direction : l'appel et les absences de toutes les classes, avec leurs
    /// élèves (`absence.saisir`, `absence.justifier`).
    pub assiduite: bool,
    /// `absence_enseignant.gerer` : toutes les absences des enseignants (D55).
    pub absences_enseignants: bool,
    /// Une permission financière, quelle qu'elle soit (D71).
    pub finances: bool,
    /// `discipline.consulter` : incidents, élèves impliqués, conseils et sanctions (T7).
    pub discipline: bool,
    /// D121 : `discipline.archives_consulter` ; sans elle, rien des années archivées.
    pub archives: bool,
    /// Les années dont la discipline est archivée (une année suivante est clôturée).
    pub annees_archivees: BTreeSet<Uuid>,
    /// `note_conduite.saisir`.
    pub conduite: bool,
    /// Sa propre fiche d'enseignant : ses absences seulement (D-028 point 6).
    pub enseignant: Option<Uuid>,
    pub utilisateur: Uuid,
    /// Enseignant : ses attributions, et les inscriptions et élèves de ses classes.
    pub attributions: BTreeSet<Uuid>,
    /// Ses classes (par une attribution ou comme titulaire) : leurs appels et absences.
    pub classes: BTreeSet<Uuid>,
    pub inscriptions: BTreeSet<Uuid>,
    /// Les inscriptions d'avant un changement de classe de ces mêmes élèves : leurs dispenses
    /// les suivent (D-028), l'enseignant de la nouvelle classe en a besoin (E-122).
    pub anciennes: BTreeSet<Uuid>,
    pub eleves: BTreeSet<Uuid>,
    /// Les évaluations de ses attributions (pas dans l'empreinte : une évaluation nouvelle
    /// arrive par le journal avec ses notes, sans tout recommencer).
    #[serde(skip)]
    pub evaluations: BTreeSet<Uuid>,
}

/// Comment une table se filtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filtre {
    /// Référentiels et structure de l'école : pour tous.
    Tous,
    /// Les comptes : tous pour le personnel, sinon le sien.
    Compte,
    /// Les affectations : toutes pour le personnel, sinon les siennes.
    Affectation,
    /// Droits et leur historique : le personnel seulement.
    Personnel,
    /// Élève (colonne qui le désigne).
    Eleve(&'static str),
    Inscription,
    /// Tuteurs, tutelles, doublons, fusions : la scolarité seulement.
    Scolarite,
    Evaluation,
    Note,
    /// Bulletins, distinctions, décisions : les résultats seulement.
    Resultats,
    /// Appels et absences : par classe.
    Assiduite,
    Dispense,
    AbsenceEnseignant,
    /// Paramétrage, frais, paiements : qui a une permission financière (D-032 point 7).
    Finances,
    /// Incidents : qui consulte la discipline, et chacun ceux qu'il a signalés (T7).
    Incident,
    /// Sanctions : qui consulte la discipline, et l'enseignant celles de ses élèves (T7).
    Sanction,
    /// Implications et conseils : qui consulte la discipline seulement.
    Discipline,
    /// Notes de conduite : direction pédagogique, qui saisit la conduite, et l'enseignant
    /// pour les élèves de ses classes (T7 D2).
    Conduite,
}

/// Le filtre de chaque table qui peut partir vers un appareil ; une table absente ne part
/// pas (un oubli ne fuit pas : le test `chaque_table_a_son_filtre` le signale).
fn filtre(table: &str) -> Option<Filtre> {
    use Filtre::*;
    Some(match table {
        "region" | "prefecture" | "commune" | "localite" | "cycle" | "niveau" | "serie"
        | "niveau_serie" | "matiere" | "annee" | "type_periode" | "periode" | "role"
        | "permission" | "role_permission" | "type_evaluation" | "mention" | "examen_national"
        | "motif_absence" | "mode_paiement" | "cle_plateforme" => Tous,
        "ecole"
        | "appareil"
        | "ecole_cycle"
        | "salle"
        | "enseignant"
        | "fonction"
        | "fonction_permission"
        | "annee_scolaire"
        | "calendrier"
        | "calendrier_periode"
        | "programme"
        | "classe"
        | "attribution"
        | "ponderation"
        | "reouverture_periode"
        | "jour_sans_cours"
        | "changement_mode_appel"
        | "configuration_canal"
        | "modele_message"
        | "regle_notification"
        | "regle_notification_modele"
        | "reglage_messages"
        | "type_faute"
        | "type_sanction" => Tous,
        "incident" => Incident,
        "sanction" => Sanction,
        "implication" | "conseil_discipline" | "seuil_alerte_discipline" => Discipline,
        "note_conduite" => Conduite,
        "utilisateur" => Compte,
        "affectation" => Affectation,
        "ajustement_permission" | "historique_droit" => Personnel,
        "eleve" => Eleve("id"),
        "matricule_ecole" => Eleve("eleve_id"),
        "inscription" => Inscription,
        "tuteur"
        | "tutelle"
        | "doublon_potentiel"
        | "fusion_eleve"
        | "rattachement_compte"
        | "confirmation_rattachement"
        | "demande_portail"
        | "reponse_demande"
        | "message"
        | "destinataire_message"
        | "lecture_message"
        | "envoi_message" => Scolarite,
        "mouvement_credit" => Personnel,
        "evaluation" => Evaluation,
        "note" => Note,
        "note_recue" => Resultats,
        "transfert" | "transfert_recu" | "accuse_transfert" | "controle_transfert"
        | "admission_recue" => Scolarite,
        "absence_recue" => Assiduite,
        "bulletin"
        | "bulletin_ligne"
        | "distinction"
        | "decision_fin_annee"
        | "resultat_examen_blanc"
        | "releve_examen_national"
        | "note_examen_national" => Resultats,
        "grille_horaire"
        | "grille_cible"
        | "creneau"
        | "version_emploi_du_temps"
        | "seance"
        | "indisponibilite_enseignant"
        | "avis_enseignant"
        | "modification_seance" => Tous,
        // Le calendrier des épreuves : chacun le voit, comme l'année et ses classes.
        "session_examen_blanc" | "epreuve_examen_blanc" => Tous,
        "appel" | "absence" => Assiduite,
        "dispense" => Dispense,
        "absence_enseignant" => AbsenceEnseignant,
        "ecole_mode_paiement"
        | "type_frais"
        | "tarif"
        | "echeance_tarif"
        | "frais_du"
        | "echeance_eleve"
        | "type_reduction"
        | "reduction"
        | "arrete_caisse"
        | "paiement"
        | "paiement_ligne"
        | "politique_impaye"
        | "derogation_impaye" => Finances,
        _ => return None,
    })
}

fn uuid_de(l: &Ligne, colonne: &str) -> Option<Uuid> {
    l.colonnes.get(colonne)?.as_str()?.parse().ok()
}

impl Perimetre {
    /// Le périmètre de la personne du contexte, recalculé à chaque tirage.
    pub async fn de(pool: &PgPool, ctx: &Contexte) -> Result<Perimetre, Erreur> {
        let mut tx = pool.begin().await?;
        let permissions = coeur::acces::droits::de(&mut tx, ctx).await?.permissions();
        let a = |p: &str| permissions.contains(p);
        let mut p = Perimetre {
            scolarite: a("eleve.gerer") || a("repartition.gerer") || a("transfert.gerer"),
            resultats: a("evaluation.gerer_toutes"),
            personnel: a("utilisateur.affecter"),
            utilisateur: ctx.utilisateur_id.0,
            ..Perimetre::default()
        };
        p.assiduite = a("absence.saisir") || a("absence.justifier");
        p.finances = [
            "finance.parametrer",
            "frais.gerer",
            "reduction.accorder",
            "paiement.encaisser",
            "paiement.annuler",
            "impaye.consulter",
            "impaye.deroger",
            "caisse.arreter",
            "caisse.valider",
        ]
        .iter()
        .any(|x| a(x));
        p.absences_enseignants = a("absence_enseignant.gerer");
        p.discipline = a(domaine::discipline::CONSULTER);
        p.archives = a(domaine::discipline::ARCHIVES);
        p.conduite = a(domaine::discipline::CONDUITE);
        p.annees_archivees = sqlx::query_scalar!(
            "SELECT id FROM annee_scolaire
              WHERE ecole_id = $1 AND deleted_at IS NULL AND discipline_archivee(id)",
            ctx.ecole_id.0
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        p.enseignant = sqlx::query_scalar!(
            "SELECT id FROM enseignant
              WHERE ecole_id = $1 AND utilisateur_id = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            ctx.utilisateur_id.0
        )
        .fetch_optional(&mut *tx)
        .await?;
        if a("evaluation.gerer_siennes") || a("absence.saisir_siennes") {
            let attributions: Vec<Uuid> = sqlx::query_scalar!(
                "SELECT a.id FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                  WHERE a.ecole_id = $1 AND e.utilisateur_id = $2
                    AND a.deleted_at IS NULL AND e.deleted_at IS NULL",
                ctx.ecole_id.0,
                ctx.utilisateur_id.0
            )
            .fetch_all(&mut *tx)
            .await?;
            if !p.resultats {
                p.evaluations = sqlx::query_scalar!(
                    "SELECT id FROM evaluation WHERE ecole_id = $1 AND attribution_id = ANY($2)",
                    ctx.ecole_id.0,
                    &attributions
                )
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .collect();
                p.attributions = attributions.into_iter().collect();
            }
            // Ses classes : par une attribution ou comme titulaire.
            p.classes = sqlx::query_scalar!(
                r#"SELECT a.classe_id AS "id!" FROM attribution a
                     JOIN enseignant e ON e.id = a.enseignant_id
                    WHERE a.ecole_id = $1 AND e.utilisateur_id = $2
                      AND a.deleted_at IS NULL AND e.deleted_at IS NULL
                   UNION
                   SELECT c.id FROM classe c JOIN enseignant e ON e.id = c.titulaire_id
                    WHERE c.ecole_id = $1 AND e.utilisateur_id = $2
                      AND c.deleted_at IS NULL AND e.deleted_at IS NULL"#,
                ctx.ecole_id.0,
                ctx.utilisateur_id.0
            )
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
            if !p.scolarite && !p.resultats && !p.assiduite {
                let classes: Vec<Uuid> = p.classes.iter().copied().collect();
                for r in sqlx::query!(
                    "SELECT id, eleve_id FROM inscription
                      WHERE ecole_id = $1 AND deleted_at IS NULL AND classe_id = ANY($2)",
                    ctx.ecole_id.0,
                    &classes
                )
                .fetch_all(&mut *tx)
                .await?
                {
                    p.inscriptions.insert(r.id);
                    p.eleves.insert(r.eleve_id);
                }
                let siennes: Vec<Uuid> = p.inscriptions.iter().copied().collect();
                p.anciennes = sqlx::query_scalar!(
                    r#"SELECT DISTINCT x AS "id!" FROM unnest($1::uuid[]) AS i (id)
                        CROSS JOIN LATERAL inscriptions_de_la_chaine(i.id) AS x
                        WHERE x <> ALL ($1)"#,
                    &siennes
                )
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .collect();
            }
        }
        tx.commit().await?;
        Ok(p)
    }

    /// L'empreinte du périmètre : elle change quand ce que la personne peut voir change.
    pub fn empreinte(&self) -> String {
        let texte = serde_json::to_string(self).expect("un périmètre se sérialise");
        hex::encode(Sha256::digest(texte.as_bytes()))
    }

    /// D121 : la discipline d'une année archivée ne part qu'avec la permission des archives.
    fn lisible(&self, l: &Ligne) -> bool {
        self.archives
            || !uuid_de(l, "annee_scolaire_id").is_some_and(|a| self.annees_archivees.contains(&a))
    }

    /// La ligne est-elle à la personne ?
    pub fn garde(&self, l: &Ligne) -> bool {
        let Some(f) = filtre(&l.table) else {
            return false;
        };
        let dans = |colonne: &str, ensemble: &BTreeSet<Uuid>| {
            uuid_de(l, colonne).is_some_and(|id| ensemble.contains(&id))
        };
        match f {
            Filtre::Tous => true,
            Filtre::Compte => self.personnel || l.id == self.utilisateur,
            Filtre::Affectation => {
                self.personnel || uuid_de(l, "utilisateur_id") == Some(self.utilisateur)
            }
            Filtre::Personnel => self.personnel,
            Filtre::Eleve(c) => {
                self.scolarite || self.resultats || self.assiduite || dans(c, &self.eleves)
            }
            Filtre::Inscription => {
                self.scolarite
                    || self.resultats
                    || self.assiduite
                    || self.inscriptions.contains(&l.id)
                    || self.anciennes.contains(&l.id)
            }
            Filtre::Scolarite => self.scolarite,
            Filtre::Evaluation => self.resultats || dans("attribution_id", &self.attributions),
            Filtre::Note => self.resultats || dans("evaluation_id", &self.evaluations),
            Filtre::Resultats => self.resultats,
            Filtre::Assiduite => {
                self.scolarite || self.assiduite || dans("classe_id", &self.classes)
            }
            // Les dispenses suivent les élèves que la personne voit : l'enseignant en a
            // besoin pour noter « dispensé ».
            Filtre::Dispense => {
                self.scolarite
                    || self.resultats
                    || self.assiduite
                    || dans("inscription_id", &self.inscriptions)
                    || dans("inscription_id", &self.anciennes)
            }
            Filtre::AbsenceEnseignant => {
                self.absences_enseignants
                    || self
                        .enseignant
                        .is_some_and(|e| uuid_de(l, "enseignant_id") == Some(e))
            }
            Filtre::Finances => self.finances,
            Filtre::Incident => {
                self.lisible(l)
                    && (self.discipline || uuid_de(l, "signale_par") == Some(self.utilisateur))
            }
            Filtre::Sanction => {
                self.lisible(l) && (self.discipline || dans("inscription_id", &self.inscriptions))
            }
            Filtre::Discipline => self.lisible(l) && self.discipline,
            Filtre::Conduite => {
                self.resultats || self.conduite || dans("inscription_id", &self.inscriptions)
            }
        }
    }
}

/// Retire d'une ligne les colonnes secrètes, et celles qui ne sont pas pour cette personne :
/// pourquoi un élève a quitté l'école reste au secrétariat, comme le motif d'un exeat (D-109).
fn sans_secrets(mut l: Ligne, p: &Perimetre) -> Ligne {
    if let Value::Object(colonnes) = &mut l.colonnes {
        for s in SECRETS {
            colonnes.remove(*s);
        }
        if l.table == "inscription" && !p.scolarite {
            colonnes.remove("motif_sortie");
        }
    }
    l
}

/// Un lot pour l'appareil.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Tirage {
    pub paquet: Paquet,
    /// L'empreinte du périmètre, à rendre au tirage suivant.
    pub perimetre: String,
    /// Le périmètre a changé (ou l'appareil n'en avait pas) : effacer ce que l'appareil
    /// garde de l'école et recevoir à partir de zéro (le paquet part de 0).
    pub reinitialiser: bool,
}

/// Les modifications de l'école après `depuis` qui sont à la personne, au plus `limite`
/// entrées du journal. L'appareil recommence tant que le paquet n'est pas vide
/// (`jusqu_a == depuis`) : un lot filtré peut être vide sans être le dernier.
pub async fn tirer(
    pool: &PgPool,
    ctx: &Contexte,
    depuis: i64,
    perimetre_connu: Option<&str>,
    limite: i64,
) -> Result<Tirage, Erreur> {
    let perimetre = Perimetre::de(pool, ctx).await?;
    let empreinte = perimetre.empreinte();
    let reinitialiser = perimetre_connu != Some(empreinte.as_str());
    let depuis = if reinitialiser { 0 } else { depuis.max(0) };
    let mut paquet = preparer_paquet(pool, ctx.ecole_id.0, Sens::Appareil, depuis, limite).await?;
    paquet.lignes = paquet
        .lignes
        .into_iter()
        .filter(|l| perimetre.garde(l))
        .map(|l| sans_secrets(l, &perimetre))
        .collect();
    Ok(Tirage {
        paquet,
        perimetre: empreinte,
        reinitialiser,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::circule;
    use coeur::portee::TABLES;

    #[test]
    fn chaque_table_a_son_filtre() {
        for t in TABLES {
            assert_eq!(
                circule(t.nom, Sens::Appareil),
                filtre(t.nom).is_some(),
                "table {} : filtre d'appareil à déclarer (ou table qui ne devrait pas partir)",
                t.nom
            );
        }
    }

    /// D121 : la discipline d'une année archivée ne part qu'avec la permission des archives ;
    /// celle d'une année vivante part comme avant.
    #[test]
    fn la_discipline_archivee_reste_au_serveur() {
        let (vieille, courante) = (Uuid::now_v7(), Uuid::now_v7());
        let ligne = |table: &str, annee: Uuid| Ligne {
            table: table.into(),
            id: Uuid::now_v7(),
            version: 1,
            colonnes: serde_json::json!({ "annee_scolaire_id": annee }),
        };
        let mut p = Perimetre {
            discipline: true,
            annees_archivees: [vieille].into_iter().collect(),
            ..Perimetre::default()
        };
        for t in ["incident", "sanction", "implication", "conseil_discipline"] {
            assert!(!p.garde(&ligne(t, vieille)), "{t}");
            assert!(p.garde(&ligne(t, courante)), "{t}");
        }
        p.archives = true;
        assert!(p.garde(&ligne("sanction", vieille)));
    }
}
