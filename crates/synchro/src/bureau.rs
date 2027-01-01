//! Les routes du bureau au serveur d'école (D-041) : une frontière mince sur les services du
//! cœur. Aucune règle ni aucun SQL ici : chaque route lit son corps, reconnaît la session et
//! appelle **un** service, qui vérifie lui-même les permissions.
//!
//! - Le poste du bureau est un appareil inscrit (`type_appareil: poste`) ; la personne se
//!   connecte par `POST /appareil/session`, puis appelle les routes avec son jeton
//!   (`Authorization: Bearer …`) et l'heure du poste (`X-Heure-Appareil`, RFC 3339).
//! - **[ADAPTATION]** Toutes les routes sont des `POST /bureau/<module>/<service>` avec un
//!   corps JSON, lectures comprises : une seule forme pour toutes, les types JSON sont ceux
//!   des services (dates, listes, énumérations), rien à encoder dans l'adresse.
//! - **[AMÉLIORATION]** Un champ inconnu dans le corps, à toute profondeur, est refusé
//!   (`CORPS_INVALIDE`) : une faute de frappe dans l'application ne passe pas en silence pour
//!   un champ vide (crate `serde_ignored`, D-041).

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use coeur::contexte::Contexte;
use coeur::discipline as di;
use coeur::emploi_du_temps as edt;
use coeur::examens::blancs as ex;
use coeur::examens::nationaux as en;
use coeur::vues::comptes_parents as cp;
use coeur::vues::demandes_parents as dp;
use coeur::vues::examens_blancs as xb;
use coeur::vues::examens_nationaux as xn;
use coeur::vues::frais_tarifs as ft;
use coeur::vues::ma_boite as mb;
use coeur::vues::messages_automatiques as ma;
use coeur::vues::regles_conduite as rc;
use coeur::vues::rentree::QuelleAnnee;
use coeur::vues::suivi_envois as se;
use coeur::{Erreur, acces as ac, annee as an, assiduite as asd, etablissement as et};
use coeur::{evaluation as ev, finances as fi, messages as me, portail as po, scolarite as sc};
use domaine::enums::{DemiJournee, MomentAppel, StatutAbsence, StatutIncident, StatutInscription};
use domaine::finances::Echeance;
use domaine::id::*;
use sqlx::PgPool;
use time::{Date, OffsetDateTime};

use crate::extraction::Corps;
use crate::http::{ErreurHttp, session_de};

pub(crate) fn lire_corps<T: serde::de::DeserializeOwned>(corps: &Bytes) -> Result<T, ErreurHttp> {
    let texte: &[u8] = if corps.iter().all(u8::is_ascii_whitespace) {
        b"{}"
    } else {
        corps
    };
    let invalide = |detail: String| {
        ErreurHttp(Erreur::validation(
            "CORPS_INVALIDE",
            format!(
                "Le corps de la demande ne convient pas : {}.",
                crate::extraction::en_francais(&detail)
            ),
        ))
    };
    // Tout champ inconnu, à n'importe quelle profondeur, est noté puis refusé.
    let mut inconnus = Vec::new();
    let mut lecteur = serde_json::Deserializer::from_slice(texte);
    let valeur: T = serde_ignored::deserialize(&mut lecteur, |chemin| {
        inconnus.push(chemin.to_string());
    })
    .map_err(|e| invalide(e.to_string()))?;
    lecteur.end().map_err(|e| invalide(e.to_string()))?;
    if !inconnus.is_empty() {
        let noms: Vec<String> = inconnus.iter().map(|c| format!("« {c} »")).collect();
        return Err(invalide(format!("champ inconnu : {}", noms.join(", "))));
    }
    Ok(valeur)
}

async fn contexte(pool: &PgPool, en_tetes: &HeaderMap) -> Result<Contexte, ErreurHttp> {
    Ok(session_de(pool, en_tetes).await?.0)
}

fn aujourd_hui(le: Option<Date>) -> Date {
    le.unwrap_or_else(|| OffsetDateTime::now_utc().date())
}

/// Une route : son chemin, le nom du gestionnaire, les champs du corps, l'appel.
macro_rules! bureau {
    ($( $chemin:literal => $nom:ident { $($champ:ident : $ty:ty),* $(,)? } |$p:ident, $c:ident, $d:ident| $appel:expr ;)*) => {
        $(
            async fn $nom(
                State($p): State<PgPool>,
                en_tetes: HeaderMap,
                Corps(corps): Corps,
            ) -> Result<Response, ErreurHttp> {
                #[derive(serde::Deserialize)]
                struct Corps { $($champ: $ty),* }
                // La session d'abord : sans elle, on n'apprend rien de la route.
                let $c = contexte(&$p, &en_tetes).await?;
                let $d: Corps = lire_corps(&corps)?;
                let _ = &$d;
                match $appel.await {
                    Ok(r) => Ok(Json(r).into_response()),
                    Err(e) => Ok(refus_du_service(e.into())),
                }
            }
        )*

        /// Les routes du bureau.
        pub fn routeur_bureau(pool: PgPool) -> Router {
            Router::new()
                .route("/bureau/compte/activer", post(activer_compte))
                .merge(crate::installation::routes())
                $( .route($chemin, post($nom)) )*
                .with_state(pool)
        }

        /// Les chemins servis, pour la documentation et les tests.
        pub const CHEMINS: &[&str] = &[
            "/bureau/compte/activer", "/bureau/installation", "/bureau/installation/creer",
            "/bureau/installation/relier", "/bureau/installation/nouveau_code", $($chemin),*
        ];
    };
}

/// Le refus d'un service, la session étant bonne. Un 401 dirait au bureau « session finie » et
/// déconnecterait la personne : la clé de l'école refusée par le cloud, par exemple, est un
/// refus comme un autre (E-146).
fn refus_du_service(e: ErreurHttp) -> Response {
    let mut r = e.into_response();
    if r.status() == StatusCode::UNAUTHORIZED {
        *r.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    r
}

/// Première connexion d'un compte créé par l'école : le code d'activation devient un mot de
/// passe. Sans session (la personne n'en a pas encore).
async fn activer_compte(
    State(pool): State<PgPool>,
    Corps(corps): Corps,
) -> Result<Response, ErreurHttp> {
    #[derive(serde::Deserialize)]
    struct Corps {
        identifiant: String,
        code: String,
        mot_de_passe: String,
    }
    let d: Corps = lire_corps(&corps)?;
    let id = ac::comptes::activer_compte(&pool, &d.identifiant, &d.code, &d.mot_de_passe).await?;
    Ok(Json(id).into_response())
}

async fn rien<T>(v: T) -> Result<T, Erreur> {
    Ok(v)
}

bureau! {
    // --- Accès --------------------------------------------------------------------------
    "/bureau/moi" => moi {} |p, c, d| ac::lecture::moi(&p, &c);
    // Phase 9 (D-056) : les espaces et les écrans que la personne voit.
    "/bureau/ecrans" => menu_ecrans {} |p, c, d| crate::ecrans::menu_de(&p, &c);
    // P9b (D-057) : les cartes du jour et l'assistant de rentrée.
    "/bureau/aujourdhui" => aujourdhui { le: Option<Date> }
        |p, c, d| coeur::accueil::aujourdhui(&p, &c, aujourd_hui(d.le));
    "/bureau/rentree" => rentree { annee: Option<QuelleAnnee>, le: Option<Date> }
        |p, c, d| coeur::vues::rentree::rentree(&p, &c, d.annee.unwrap_or_default(), aujourd_hui(d.le));
    // P9c (D-058) : les lectures d'écran.
    "/bureau/feuille_d_appel" => feuille_d_appel {
        classe: ClasseId, date: Option<Date>, demi_journee: Option<DemiJournee>,
        moment: Option<MomentAppel>, attribution: Option<AttributionId>,
    } |p, c, d| coeur::vues::feuille_d_appel(
        &p, &c, d.classe, aujourd_hui(d.date), d.demi_journee, d.moment, d.attribution,
    );
    "/bureau/mes_cours" => mes_cours { le: Option<Date> }
        |p, c, d| coeur::vues::mes_cours(&p, &c, aujourd_hui(d.le));
    // B2 (D-060) : l'entrée de « Faire l'appel ».
    "/bureau/classes_a_appeler" => classes_a_appeler { le: Option<Date> }
        |p, c, d| coeur::vues::classes_a_appeler(&p, &c, aujourd_hui(d.le));
    // B3 (D-061) : « Saisir des notes ».
    "/bureau/cours_a_noter" => cours_a_noter { le: Option<Date> }
        |p, c, d| coeur::vues::cours_a_noter(&p, &c, aujourd_hui(d.le));
    "/bureau/notes_du_cours" => notes_du_cours { attribution: AttributionId, le: Option<Date> }
        |p, c, d| coeur::vues::notes_du_cours(&p, &c, d.attribution, aujourd_hui(d.le));
    "/bureau/feuille_de_notes" => feuille_de_notes_ecran { evaluation: EvaluationId }
        |p, c, d| coeur::vues::feuille_de_notes(&p, &c, d.evaluation);
    // B4 (D-062) : « Encaisser ».
    "/bureau/caisse/chercher" => caisse_chercher { texte: String }
        |p, c, d| coeur::vues::caisse::chercher(&p, &c, &d.texte);
    "/bureau/caisse/encaissement" => caisse_encaissement {
        inscriptions: Vec<InscriptionId>, montant: Option<i64>, frais: Option<Vec<FraisId>>,
        le: Option<Date>,
    } |p, c, d| coeur::vues::caisse::encaissement(
        &p, &c, &d.inscriptions, d.montant, d.frais.as_deref(), aujourd_hui(d.le),
    );
    "/bureau/caisse/recu" => caisse_recu { paiement: PaiementId, imprimer: Option<bool> }
        |p, c, d| coeur::vues::caisse::recu(&p, &c, d.paiement, d.imprimer.unwrap_or(false));
    // B12 (D-070) : « Frais d'un élève ».
    "/bureau/frais_eleve" => frais_eleve { inscription: Option<InscriptionId>, le: Option<Date> }
        |p, c, d| coeur::vues::frais_eleve::frais_eleve(&p, &c, d.inscription, aujourd_hui(d.le));
    "/bureau/frais_eleve/chercher" => frais_eleve_chercher { texte: String }
        |p, c, d| coeur::vues::frais_eleve::chercher(&p, &c, &d.texte);
    "/bureau/frais_eleve/ajouter" => frais_eleve_ajouter {
        inscription: InscriptionId, type_frais: String, montant: Option<i64>, le: Option<Date>,
    } |p, c, d| coeur::vues::frais_eleve::ajouter(
        &p, &c, d.inscription, &d.type_frais, d.montant, aujourd_hui(d.le),
    );
    "/bureau/frais_eleve/annuler" => frais_eleve_annuler {
        inscription: InscriptionId, frais: FraisId, version: i64, motif: String, le: Option<Date>,
    } |p, c, d| coeur::vues::frais_eleve::annuler(
        &p, &c, d.inscription, d.frais, d.version, &d.motif, aujourd_hui(d.le),
    );
    "/bureau/frais_eleve/echeancier" => frais_eleve_echeancier {
        inscription: InscriptionId, frais: FraisId, version: i64, echeances: Vec<Echeance>,
        le: Option<Date>,
    } |p, c, d| coeur::vues::frais_eleve::echeancier(
        &p, &c, d.inscription, d.frais, d.version, &d.echeances, aujourd_hui(d.le),
    );
    "/bureau/frais_eleve/reduire" => frais_eleve_reduire {
        inscription: InscriptionId, frais: FraisId, version: i64, type_reduction: String,
        valeur: Option<i64>, motif: String, le: Option<Date>,
    } |p, c, d| coeur::vues::frais_eleve::reduire(
        &p, &c, d.inscription,
        &fi::eleves::DemandeReduction {
            frais: d.frais, version: d.version, type_reduction: d.type_reduction,
            valeur: d.valeur, motif: d.motif,
        },
        aujourd_hui(d.le),
    );
    "/bureau/frais_eleve/retirer_reduction" => frais_eleve_retirer_reduction {
        inscription: InscriptionId, reduction: ReductionId, version: i64, motif: String,
        le: Option<Date>,
    } |p, c, d| coeur::vues::frais_eleve::retirer_reduction(
        &p, &c, d.inscription, d.reduction, d.version, &d.motif, aujourd_hui(d.le),
    );
    "/bureau/frais_eleve/rattraper" => frais_eleve_rattraper {
        inscription: Option<InscriptionId>, le: Option<Date>,
    } |p, c, d| coeur::vues::frais_eleve::rattraper(&p, &c, d.inscription, aujourd_hui(d.le));
    // B11 (D-069) : « Impayés ».
    "/bureau/impayes" => impayes_ecran {
        annee: Option<AnneeScolaireId>, groupe: Option<coeur::vues::impayes::GroupeImpaye>,
        classe: Option<ClasseId>, texte: Option<String>, page: Option<usize>, le: Option<Date>,
    } |p, c, d| coeur::vues::impayes::ecran_impayes(
        &p, &c,
        &coeur::vues::impayes::DemandeImpayes {
            annee: d.annee, groupe: d.groupe, classe: d.classe, texte: d.texte, page: d.page,
        },
        aujourd_hui(d.le),
    );
    "/bureau/impayes/deroger" => impayes_deroger {
        vue: Option<coeur::vues::impayes::DemandeImpayes>, inscription: InscriptionId,
        consequence: domaine::enums::Consequence, motif: String, date_fin: Option<Date>,
        le: Option<Date>,
    } |p, c, d| coeur::vues::impayes::deroger(
        &p, &c, d.vue.unwrap_or_default(),
        &fi::impayes::DemandeDerogation {
            inscription: d.inscription, consequence: d.consequence, motif: d.motif,
            date_fin: d.date_fin,
        },
        aujourd_hui(d.le),
    );
    "/bureau/impayes/retirer" => impayes_retirer {
        vue: Option<coeur::vues::impayes::DemandeImpayes>, derogation: DerogationId,
        version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::impayes::retirer(
        &p, &c, d.vue.unwrap_or_default(), d.derogation, d.version, aujourd_hui(d.le),
    );
    "/bureau/impayes/ecrire" => impayes_ecrire {
        vue: Option<coeur::vues::impayes::DemandeImpayes>, inscription: InscriptionId,
        contenu: String, le: Option<Date>,
    } |p, c, d| coeur::vues::impayes::ecrire(
        &p, &c, d.vue.unwrap_or_default(), d.inscription, &d.contenu, aujourd_hui(d.le),
    );
    // B14 (D-072) : « Écrire aux parents ».
    "/bureau/ecrire_parents" => ecrire_parents {}
        |p, c, _d| coeur::vues::ecrire_parents::ecran_ecrire(&p, &c);
    "/bureau/ecrire_parents/chercher" => ecrire_parents_chercher { texte: String }
        |p, c, d| coeur::vues::ecrire_parents::chercher(&p, &c, &d.texte);
    "/bureau/ecrire_parents/apercu" => ecrire_parents_apercu {
        message: coeur::vues::ecrire_parents::DemandeMessage,
    } |p, c, d| coeur::vues::ecrire_parents::apercu(&p, &c, &d.message);
    "/bureau/ecrire_parents/envoyer" => ecrire_parents_envoyer {
        message: coeur::vues::ecrire_parents::DemandeMessage,
    } |p, c, d| coeur::vues::ecrire_parents::envoyer(&p, &c, &d.message);
    "/bureau/ecrire_parents/annuler" => ecrire_parents_annuler { message: MessageId, version: i64 }
        |p, c, d| coeur::vues::ecrire_parents::annuler(&p, &c, d.message, d.version);
    // B21 (D-079) : « Construire l'emploi du temps », étape 1.
    "/bureau/construire" => construire_ecran {
        vue: Option<coeur::vues::construire::DemandeConstruire>, le: Option<Date>,
    } |p, c, d| coeur::vues::construire::ecran_construire(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/construire/agir" => construire_agir {
        vue: Option<coeur::vues::construire::DemandeConstruire>, action: coeur::vues::construire::ActionConstruire, le: Option<Date>,
    } |p, c, d| coeur::vues::construire::agir(&p, &c, &d.vue.unwrap_or_default(), &d.action, aujourd_hui(d.le));
    // B24 (D-083) : « Absences des enseignants ».
    "/bureau/departs" => departs_ecran {
        vue: Option<coeur::vues::departs::DemandeDeparts>, le: Option<Date>,
    } |p, c, d| coeur::vues::departs::ecran_departs(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/departs/chercher" => departs_chercher { texte: String }
        |p, c, d| coeur::vues::departs::chercher(&p, &c, &d.texte);
    "/bureau/departs/preparer" => departs_preparer { inscription: InscriptionId, le: Option<Date> }
        |p, c, d| coeur::vues::departs::preparer(&p, &c, d.inscription, aujourd_hui(d.le));
    "/bureau/departs/partir" => departs_partir {
        vue: Option<coeur::vues::departs::DemandeDeparts>, demande: coeur::vues::departs::DemandePartir, le: Option<Date>,
    } |p, c, d| coeur::vues::departs::partir(&p, &c, &d.vue.unwrap_or_default(), &d.demande, aujourd_hui(d.le));
    "/bureau/departs/voir" => departs_voir { inscription: InscriptionId, transfert: Option<TransfertId> }
        |p, c, d| coeur::vues::departs::voir(&p, &c, d.inscription, d.transfert);
    "/bureau/departs/annuler" => departs_annuler {
        vue: Option<coeur::vues::departs::DemandeDeparts>, demande: coeur::vues::departs::DemandeAnnulerDepart, le: Option<Date>,
    } |p, c, d| coeur::vues::departs::annuler(&p, &c, &d.vue.unwrap_or_default(), &d.demande, aujourd_hui(d.le));
    "/bureau/departs/exeat" => departs_exeat { transfert: TransfertId, le: Option<Date> }
        |p, c, d| coeur::vues::departs::papier(&p, &c, d.transfert, aujourd_hui(d.le));
    "/bureau/departs/dossier" => departs_dossier { dossier: coeur::vues::departs::DossierVoulu }
        |p, c, d| coeur::vues::departs::dossier(&p, &c, &d.dossier);
    // B50 (D-110) : « Recevoir un élève transféré ».
    "/bureau/doublons" => doublons_ecran {
        vue: Option<coeur::vues::doublons::DemandeDoublons>,
    } |p, c, d| coeur::vues::doublons::ecran_doublons(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/doublons/comparer" => doublons_comparer { eleves: [EleveId; 2] }
        |p, c, d| coeur::vues::doublons::comparer_fiches(&p, &c, d.eleves);
    "/bureau/doublons/reunir" => doublons_reunir {
        vue: Option<coeur::vues::doublons::DemandeDoublons>,
        demande: sc::fusion::DemandeReunion,
    } |p, c, d| coeur::vues::doublons::reunir(&p, &c, &d.vue.unwrap_or_default(), &d.demande);
    "/bureau/doublons/separer" => doublons_separer {
        vue: Option<coeur::vues::doublons::DemandeDoublons>, eleves: [EleveId; 2],
    } |p, c, d| coeur::vues::doublons::separer(&p, &c, &d.vue.unwrap_or_default(), d.eleves);
    "/bureau/arrivees" => arrivees_ecran {
        vue: Option<coeur::vues::arrivees::DemandeArrivees>,
    } |p, c, d| coeur::vues::arrivees::ecran_arrivees(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/arrivees/preparer" => arrivees_preparer {
        dossier: String, annee: Option<AnneeScolaireId>, le: Option<Date>,
    } |p, c, d| coeur::vues::arrivees::preparer(&p, &c, &d.dossier, d.annee, aujourd_hui(d.le));
    "/bureau/arrivees/par_code" => arrivees_par_code { code: String, nom: String, le: Option<Date> }
        |p, c, d| crate::transferts::preparer_par_code(&p, &c, &d.code, &d.nom, aujourd_hui(d.le));
    "/bureau/arrivees/recevoir" => arrivees_recevoir {
        vue: Option<coeur::vues::arrivees::DemandeArrivees>,
        demande: coeur::vues::arrivees::DemandeRecevoir,
    } |p, c, d| coeur::vues::arrivees::recevoir(&p, &c, &d.vue.unwrap_or_default(), &d.demande);
    "/bureau/arrivees/voir" => arrivees_voir { reception: sc::transferts::Reception }
        |p, c, d| coeur::vues::arrivees::voir(&p, &c, d.reception);
    "/bureau/arrivees/retirer" => arrivees_retirer {
        vue: Option<coeur::vues::arrivees::DemandeArrivees>, reception: sc::transferts::Reception,
    } |p, c, d| coeur::vues::arrivees::retirer(&p, &c, &d.vue.unwrap_or_default(), d.reception);
    "/bureau/arrivees/vu" => arrivees_vu {
        vue: Option<coeur::vues::arrivees::DemandeArrivees>, exeat: TransfertRecuId, vu: bool,
    } |p, c, d| coeur::vues::arrivees::noter_vu(&p, &c, &d.vue.unwrap_or_default(), d.exeat, d.vu);
    "/bureau/arrivees/reprendre" => arrivees_reprendre {
        vue: Option<coeur::vues::arrivees::DemandeArrivees>, exeat: TransfertRecuId,
    } |p, c, d| crate::transferts::reprendre_dossier(&p, &c, &d.vue.unwrap_or_default(), d.exeat);
    "/bureau/dispenses" => dispenses_ecran {
        vue: Option<coeur::vues::dispenses::DemandeDispenses>, le: Option<Date>,
    } |p, c, d| coeur::vues::dispenses::ecran_dispenses(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/dispenses/chercher" => dispenses_chercher { texte: String, le: Option<Date> }
        |p, c, d| coeur::vues::dispenses::chercher(&p, &c, &d.texte, aujourd_hui(d.le));
    "/bureau/dispenses/accorder" => dispenses_accorder {
        demande: asd::dispenses::DemandeDispense, le: Option<Date>,
    } |p, c, d| coeur::vues::dispenses::accorder(&p, &c, &d.demande, aujourd_hui(d.le));
    "/bureau/dispenses/modifier" => dispenses_modifier {
        dispense: DispenseId, version: i64, demande: asd::dispenses::ModificationDispense, le: Option<Date>,
    } |p, c, d| coeur::vues::dispenses::modifier(&p, &c, d.dispense, d.version, &d.demande, aujourd_hui(d.le));
    "/bureau/dispenses/retirer" => dispenses_retirer {
        vue: Option<coeur::vues::dispenses::DemandeDispenses>, dispense: DispenseId, version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::dispenses::retirer(&p, &c, &d.vue.unwrap_or_default(), d.dispense, d.version, aujourd_hui(d.le));
    "/bureau/dispenses/noter" => dispenses_noter {
        vue: Option<coeur::vues::dispenses::DemandeDispenses>, dispense: DispenseId, le: Option<Date>,
    } |p, c, d| coeur::vues::dispenses::noter(&p, &c, &d.vue.unwrap_or_default(), d.dispense, aujourd_hui(d.le));
    "/bureau/absences_enseignants" => absences_enseignants_ecran {
        vue: Option<coeur::vues::absences_enseignants::DemandeAbsences>, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_enseignants::ecran_absences(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/absences_enseignants/signaler" => absences_enseignants_signaler {
        vue: Option<coeur::vues::absences_enseignants::DemandeAbsences>, demande: coeur::vues::absences_enseignants::Signaler, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_enseignants::signaler(&p, &c, &d.vue.unwrap_or_default(), &d.demande, aujourd_hui(d.le));
    "/bureau/absences_enseignants/trancher" => absences_enseignants_trancher {
        vue: Option<coeur::vues::absences_enseignants::DemandeAbsences>, demande: coeur::vues::absences_enseignants::Trancher, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_enseignants::trancher(&p, &c, &d.vue.unwrap_or_default(), &d.demande, aujourd_hui(d.le));
    "/bureau/absences_enseignants/retirer" => absences_enseignants_retirer {
        vue: Option<coeur::vues::absences_enseignants::DemandeAbsences>, absences: Vec<coeur::assiduite::enseignants::AbsenceVersion>, des: Option<Date>, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_enseignants::retirer(&p, &c, &d.vue.unwrap_or_default(), &d.absences, d.des, aujourd_hui(d.le));
    // B23 (D-082) : « Indisponibilités ».
    "/bureau/indisponibilites" => indisponibilites_ecran {
        vue: Option<coeur::vues::indisponibilites::DemandeIndisponibilites>, le: Option<Date>,
    } |p, c, d| coeur::vues::indisponibilites::ecran_indisponibilites(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/indisponibilites/declarer" => indisponibilites_declarer {
        vue: Option<coeur::vues::indisponibilites::DemandeIndisponibilites>, demande: coeur::vues::indisponibilites::Declarer, le: Option<Date>,
    } |p, c, d| coeur::vues::indisponibilites::declarer(&p, &c, &d.vue.unwrap_or_default(), &d.demande, aujourd_hui(d.le));
    "/bureau/indisponibilites/retirer" => indisponibilites_retirer {
        vue: Option<coeur::vues::indisponibilites::DemandeIndisponibilites>, id: IndisponibiliteId, le: Option<Date>,
    } |p, c, d| coeur::vues::indisponibilites::retirer(&p, &c, &d.vue.unwrap_or_default(), d.id, aujourd_hui(d.le));
    // B20 (D-078) : « Changements du jour ».
    "/bureau/changements" => changements_ecran {
        vue: Option<coeur::vues::changements::DemandeChangements>, le: Option<Date>,
    } |p, c, d| coeur::vues::changements::ecran_changements(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/changements/options" => changements_options { seance: SeanceId, date: Date }
        |p, c, d| coeur::vues::changements::options(&p, &c, d.seance, d.date);
    "/bureau/changements/changer" => changements_changer {
        vue: Option<coeur::vues::changements::DemandeChangements>, demande: coeur::vues::changements::DemandeChanger, le: Option<Date>,
    } |p, c, d| coeur::vues::changements::changer(&p, &c, &d.vue.unwrap_or_default(), &d.demande, aujourd_hui(d.le));
    "/bureau/changements/retirer" => changements_retirer {
        vue: Option<coeur::vues::changements::DemandeChangements>, modification: ModificationSeanceId, le: Option<Date>,
    } |p, c, d| coeur::vues::changements::retirer(&p, &c, &d.vue.unwrap_or_default(), d.modification, aujourd_hui(d.le));
    // B19 (D-077) : « Voir l'emploi du temps ».
    "/bureau/edt" => edt_ecran { vue: Option<coeur::vues::edt::DemandeEdt>, le: Option<Date> }
        |p, c, d| coeur::vues::edt::ecran_edt(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    // B18 (D-076) : « Notes de conduite ».
    "/bureau/conduite" => conduite_ecran {
        vue: Option<coeur::vues::conduite::DemandeConduite>, le: Option<Date>,
    } |p, c, d| coeur::vues::conduite::ecran_conduite(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    // B27 (D-086) : « Clôturer la période ».
    "/bureau/cloture" => cloture_ecran {
        vue: Option<coeur::vues::cloture::DemandeCloture>, le: Option<Date>,
    } |p, c, d| coeur::vues::cloture::ecran_cloture(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/cloture/cloturer" => cloture_cloturer {
        periode: CalendrierPeriodeId, manquantes_vues: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::cloture::cloturer(&p, &c, d.periode, d.manquantes_vues, aujourd_hui(d.le));
    "/bureau/cloture/rouvrir" => cloture_rouvrir {
        periode: CalendrierPeriodeId, classe: ClasseId, motif: String, le: Option<Date>,
    } |p, c, d| coeur::vues::cloture::rouvrir(&p, &c, d.periode, d.classe, &d.motif, aujourd_hui(d.le));
    "/bureau/cloture/terminer" => cloture_terminer {
        periode: CalendrierPeriodeId, reouverture: ReouvertureId, le: Option<Date>,
    } |p, c, d| coeur::vues::cloture::terminer(&p, &c, d.periode, d.reouverture, aujourd_hui(d.le));
    // B28 (D-087) : « Bulletins ».
    "/bureau/bulletins" => bulletins_ecran {
        vue: Option<coeur::vues::bulletins::DemandeBulletins>, le: Option<Date>,
    } |p, c, d| coeur::vues::bulletins::ecran_bulletins(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    // B31 (D-090) : « Années scolaires ».
    "/bureau/annees" => annees_ecran { annee: Option<AnneeScolaireId>, le: Option<Date> }
        |p, c, d| coeur::vues::annee::ecran_annees(&p, &c, d.annee, aujourd_hui(d.le));
    "/bureau/annees/ouvrir" => annees_ouvrir { demande: an::DemandeAnnee, le: Option<Date> }
        |p, c, d| coeur::vues::annee::ouvrir(&p, &c, &d.demande, aujourd_hui(d.le));
    "/bureau/annees/annuler" => annees_annuler {
        annee: AnneeScolaireId, version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::annuler(&p, &c, d.annee, d.version, aujourd_hui(d.le));
    "/bureau/annees/dates" => annees_dates {
        annee: AnneeScolaireId, version: i64, parametres: an::ParametresAnnee, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::regler_dates(&p, &c, d.annee, d.version, &d.parametres, aujourd_hui(d.le));
    "/bureau/annees/appel" => annees_appel {
        annee: AnneeScolaireId, version: i64, reglages: asd::ReglagesAssiduite, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::regler_appel(&p, &c, d.annee, d.version, &d.reglages, aujourd_hui(d.le));
    "/bureau/annees/demarrer" => annees_demarrer {
        annee: AnneeScolaireId, version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::demarrer(&p, &c, d.annee, d.version, aujourd_hui(d.le));
    "/bureau/annees/cloturer" => annees_cloturer {
        annee: AnneeScolaireId, version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::cloturer(&p, &c, d.annee, d.version, aujourd_hui(d.le));
    "/bureau/annees/calendrier" => annees_calendrier {
        annee: AnneeScolaireId, reglage: an::calendrier::ReglageCalendrier, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::regler_cycle(&p, &c, d.annee, &d.reglage, aujourd_hui(d.le));
    "/bureau/annees/retirer_calendrier" => annees_retirer_calendrier {
        annee: AnneeScolaireId, calendrier: CalendrierId, version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::annee::retirer_cycle(&p, &c, d.annee, d.calendrier, d.version, aujourd_hui(d.le));
    // B32 (D-091) : « Classes et programme ».
    "/bureau/jours" => jours_ecran { annee: Option<AnneeScolaireId>, le: Option<Date> }
        |p, c, d| coeur::vues::jours::ecran_jours(&p, &c, d.annee, aujourd_hui(d.le));
    "/bureau/jours/declarer" => jours_declarer {
        annee: AnneeScolaireId, demande: asd::DemandeJourSansCours, le: Option<Date>,
    } |p, c, d| coeur::vues::jours::declarer(&p, &c, d.annee, &d.demande, aujourd_hui(d.le));
    "/bureau/jours/ajouter" => jours_ajouter {
        annee: AnneeScolaireId, demandes: Vec<asd::DemandeJourSansCours>, le: Option<Date>,
    } |p, c, d| coeur::vues::jours::ajouter(&p, &c, d.annee, &d.demandes, aujourd_hui(d.le));
    "/bureau/jours/modifier" => jours_modifier {
        annee: AnneeScolaireId, jour: JourSansCoursId, version: i64,
        demande: asd::DemandeJourSansCours, le: Option<Date>,
    } |p, c, d| coeur::vues::jours::modifier(&p, &c, d.annee, d.jour, d.version, &d.demande, aujourd_hui(d.le));
    "/bureau/jours/retirer" => jours_retirer {
        annee: AnneeScolaireId, jour: JourSansCoursId, version: i64, le: Option<Date>,
    } |p, c, d| coeur::vues::jours::retirer(&p, &c, d.annee, d.jour, d.version, aujourd_hui(d.le));
    // B34 (D-093) : « L'école ».
    "/bureau/ecole" => ecole_ecran {}
        |p, c, _d| coeur::vues::ecole::ecran_ecole(&p, &c);
    "/bureau/ecole/corriger" => ecole_corriger { demande: et::structure::DemandeEcole, version: i64 }
        |p, c, d| coeur::vues::ecole::corriger(&p, &c, &d.demande, d.version);
    "/bureau/ecole/situer" => ecole_situer { localite: Option<String>, version: i64 }
        |p, c, d| coeur::vues::ecole::situer(&p, &c, d.localite.as_deref(), d.version);
    "/bureau/ecole/ajouter_cycle" => ecole_ajouter_cycle { cycle: String }
        |p, c, d| coeur::vues::ecole::ajouter_cycle(&p, &c, &d.cycle);
    "/bureau/ecole/retirer_cycle" => ecole_retirer_cycle { cycle: String }
        |p, c, d| coeur::vues::ecole::retirer_cycle(&p, &c, &d.cycle);
    "/bureau/ecole/ajouter_salles" => ecole_ajouter_salles { demandes: Vec<et::structure::DemandeSalle> }
        |p, c, d| coeur::vues::ecole::ajouter_salles(&p, &c, &d.demandes);
    "/bureau/ecole/modifier_salle" => ecole_modifier_salle {
        salle: SalleId, version: i64, demande: et::structure::DemandeSalle,
    } |p, c, d| coeur::vues::ecole::changer_salle(&p, &c, d.salle, d.version, &d.demande);
    "/bureau/ecole/retirer_salle" => ecole_retirer_salle { salle: SalleId, version: i64 }
        |p, c, d| coeur::vues::ecole::retirer_salle(&p, &c, d.salle, d.version);
    // B35 (D-094) : « Personnel ».
    "/bureau/personnel" => personnel_ecran { vue: Option<coeur::vues::personnel::Filtres> }
        |p, c, d| coeur::vues::personnel::ecran_personnel(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/personnel/ajouter" => personnel_ajouter {
        vue: coeur::vues::personnel::Filtres, personne: ac::personnel::DemandePersonne,
    } |p, c, d| coeur::vues::personnel::ajouter(&p, &c, &d.vue, &d.personne);
    "/bureau/personnel/corriger" => personnel_corriger {
        vue: coeur::vues::personnel::Filtres, qui: ac::personnel::Personne,
        demande: ac::personnel::DemandeCorriger,
    } |p, c, d| coeur::vues::personnel::corriger(&p, &c, &d.vue, d.qui, &d.demande);
    "/bureau/personnel/roles" => personnel_roles {
        vue: coeur::vues::personnel::Filtres, compte: UtilisateurId,
        avant: Vec<ac::CibleAffectation>, ajouter: Vec<ac::CibleAffectation>,
        retirer: Vec<ac::CibleAffectation>,
    } |p, c, d| coeur::vues::personnel::changer_roles(
        &p, &c, &d.vue, d.compte, &d.avant, &d.ajouter, &d.retirer,
    );
    "/bureau/personnel/ouvrir_compte" => personnel_ouvrir_compte {
        vue: coeur::vues::personnel::Filtres, enseignant: EnseignantId, identifiant: String,
        meme_compte: bool,
    } |p, c, d| coeur::vues::personnel::ouvrir_compte(
        &p, &c, &d.vue, d.enseignant, &d.identifiant, d.meme_compte,
    );
    "/bureau/personnel/code" => personnel_code {
        vue: coeur::vues::personnel::Filtres, compte: UtilisateurId,
    } |p, c, d| coeur::vues::personnel::nouveau_code(&p, &c, &d.vue, d.compte);
    "/bureau/personnel/partir" => personnel_partir {
        vue: coeur::vues::personnel::Filtres, qui: ac::personnel::Personne,
    } |p, c, d| coeur::vues::personnel::partir(&p, &c, &d.vue, d.qui);
    "/bureau/personnel/revenir" => personnel_revenir {
        vue: coeur::vues::personnel::Filtres, qui: ac::personnel::Personne,
    } |p, c, d| coeur::vues::personnel::revenir(&p, &c, &d.vue, d.qui);
    // B36 (D-095) : « Droits particuliers ».
    "/bureau/droits" => droits_ecran { vue: Option<coeur::vues::droits_particuliers::VueDroits> }
        |p, c, d| coeur::vues::droits_particuliers::ecran_droits(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/droits/regler" => droits_regler {
        cible: ac::CibleAffectation, avant: Vec<String>, voulus: Vec<String>,
    } |p, c, d| coeur::vues::droits_particuliers::regler(&p, &c, &d.cible, &d.avant, &d.voulus);
    "/bureau/droits/habituel" => droits_habituel { role: String, avant: Vec<String> }
        |p, c, d| coeur::vues::droits_particuliers::remettre_habituel(&p, &c, &d.role, &d.avant);
    "/bureau/droits/creer" => droits_creer { nom: String, modele: Option<String> }
        |p, c, d| coeur::vues::droits_particuliers::creer(&p, &c, &d.nom, d.modele.as_deref());
    "/bureau/droits/renommer" => droits_renommer { fonction: String, avant: String, nom: String }
        |p, c, d| coeur::vues::droits_particuliers::renommer(&p, &c, &d.fonction, &d.avant, &d.nom);
    "/bureau/droits/retirer" => droits_retirer { fonction: String }
        |p, c, d| coeur::vues::droits_particuliers::retirer(&p, &c, &d.fonction);
    "/bureau/classes" => classes_ecran { vue: Option<coeur::vues::classes::VueClasses> }
        |p, c, d| coeur::vues::classes::ecran_classes(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/classes/ouvrir" => classes_ouvrir {
        annee: AnneeScolaireId, demande: coeur::vues::classes::DemandeOuvrir,
    } |p, c, d| coeur::vues::classes::creer(&p, &c, d.annee, &d.demande);
    "/bureau/classes/reprendre" => classes_reprendre { annee: AnneeScolaireId }
        |p, c, d| coeur::vues::classes::reprendre(&p, &c, d.annee);
    "/bureau/classes/modifier" => classes_modifier {
        annee: AnneeScolaireId, classe: ClasseId, version: i64, modification: an::classes::ModificationClasse,
    } |p, c, d| coeur::vues::classes::modifier(&p, &c, d.annee, d.classe, d.version, &d.modification);
    "/bureau/classes/retirer" => classes_retirer {
        annee: AnneeScolaireId, classe: ClasseId, version: i64,
    } |p, c, d| coeur::vues::classes::retirer(&p, &c, d.annee, d.classe, d.version);
    "/bureau/classes/programme" => classes_programme {
        annee: AnneeScolaireId, feuille: an::programme::FeuilleProgramme,
    } |p, c, d| coeur::vues::classes::enregistrer(&p, &c, d.annee, &d.feuille);
    // B39 (D-098) : « Frais et tarifs ».
    "/bureau/tarifs" => tarifs_ecran { vue: Option<ft::VueFrais> }
        |p, c, d| ft::ecran_frais(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/tarifs/frais" => tarifs_frais {
        annee: Option<AnneeScolaireId>, frais: Option<TypeFraisId>, version: Option<i64>,
        fiche: fi::reglages::FicheFrais,
    } |p, c, d| ft::enregistrer(&p, &c, d.annee, d.frais.zip(d.version), &d.fiche);
    "/bureau/tarifs/activer" => tarifs_activer {
        annee: Option<AnneeScolaireId>, frais: TypeFraisId, version: i64, actif: bool,
    } |p, c, d| ft::activer(&p, &c, d.annee, d.frais, d.version, d.actif);
    "/bureau/tarifs/dates" => tarifs_dates {
        annee: AnneeScolaireId, pour: fi::reglages::Pour, montant: i64, partir: fi::reglages::Partir,
    } |p, c, d| fi::reglages::proposer_dates(&p, &c, d.annee, &d.pour, d.montant, &d.partir);
    "/bureau/tarifs/poser" => tarifs_poser {
        annee: AnneeScolaireId, frais: TypeFraisId, pour: Vec<fi::reglages::Pour>,
        montant: fi::reglages::Montant,
    } |p, c, d| ft::poser(&p, &c, d.annee, d.frais, &d.pour, &d.montant);
    "/bureau/tarifs/changer" => tarifs_changer {
        annee: AnneeScolaireId, tarif: TarifId, version: i64, montant: fi::reglages::Montant,
    } |p, c, d| ft::changer(&p, &c, d.annee, d.tarif, d.version, &d.montant);
    "/bureau/tarifs/retirer" => tarifs_retirer {
        annee: AnneeScolaireId, tarif: TarifId, version: i64,
    } |p, c, d| ft::retirer_montant(&p, &c, d.annee, d.tarif, d.version);
    "/bureau/tarifs/rattraper" => tarifs_rattraper { annee: AnneeScolaireId }
        |p, c, d| ft::rattraper(&p, &c, d.annee);
    "/bureau/tarifs/reduction" => tarifs_reduction {
        annee: Option<AnneeScolaireId>, reduction: Option<TypeReductionId>, version: Option<i64>,
        fiche: fi::reglages::FicheReduction,
    } |p, c, d| ft::reduction(&p, &c, d.annee, d.reduction.zip(d.version), &d.fiche);
    "/bureau/tarifs/retirer_reduction" => tarifs_retirer_reduction {
        annee: Option<AnneeScolaireId>, reduction: TypeReductionId, version: i64,
    } |p, c, d| ft::retirer_reduction(&p, &c, d.annee, d.reduction, d.version);
    "/bureau/tarifs/modes" => tarifs_modes { annee: Option<AnneeScolaireId>, codes: Vec<String> }
        |p, c, d| ft::modes(&p, &c, d.annee, &d.codes);
    "/bureau/tarifs/regle" => tarifs_regle {
        annee: AnneeScolaireId, consequence: domaine::enums::Consequence, frais: Option<TypeFraisId>,
        fiche: fi::reglages::FicheRegle,
    } |p, c, d| ft::regle(&p, &c, d.annee, d.consequence, d.frais, &d.fiche);
    "/bureau/tarifs/changer_regle" => tarifs_changer_regle {
        annee: AnneeScolaireId, regle: PolitiqueId, version: i64, fiche: fi::reglages::FicheRegle,
    } |p, c, d| ft::changer_regle(&p, &c, d.annee, d.regle, d.version, &d.fiche);
    "/bureau/tarifs/retirer_regle" => tarifs_retirer_regle {
        annee: AnneeScolaireId, regle: PolitiqueId, version: i64,
    } |p, c, d| ft::retirer_regle(&p, &c, d.annee, d.regle, d.version);
    // --- Règles de conduite (B40) ---------------------------------------------------------
    "/bureau/regles_conduite" => regles_ecran { vue: Option<rc::VueRegles>, le: Option<Date> }
        |p, c, d| rc::ecran_regles(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/regles_conduite/faute" => regles_faute {
        annee: Option<AnneeScolaireId>, faute: Option<TypeFauteId>, version: Option<i64>,
        fiche: di::reglages::FicheFaute, le: Option<Date>,
    } |p, c, d| rc::enregistrer_faute(&p, &c, d.annee, d.faute.zip(d.version), &d.fiche, aujourd_hui(d.le));
    "/bureau/regles_conduite/activer_faute" => regles_activer_faute {
        annee: Option<AnneeScolaireId>, faute: TypeFauteId, version: i64, actif: bool, le: Option<Date>,
    } |p, c, d| rc::activer_faute(&p, &c, d.annee, d.faute, d.version, d.actif, aujourd_hui(d.le));
    "/bureau/regles_conduite/sanction" => regles_sanction {
        annee: Option<AnneeScolaireId>, sanction: Option<TypeSanctionId>, version: Option<i64>,
        fiche: di::reglages::FicheSanction, le: Option<Date>,
    } |p, c, d| rc::enregistrer_sanction(&p, &c, d.annee, d.sanction.zip(d.version), &d.fiche, aujourd_hui(d.le));
    "/bureau/regles_conduite/activer_sanction" => regles_activer_sanction {
        annee: Option<AnneeScolaireId>, sanction: TypeSanctionId, version: i64, actif: bool, le: Option<Date>,
    } |p, c, d| rc::activer_sanction(&p, &c, d.annee, d.sanction, d.version, d.actif, aujourd_hui(d.le));
    "/bureau/regles_conduite/prendre" => regles_prendre {
        annee: Option<AnneeScolaireId>, onglet: rc::Onglet, le: Option<Date>,
    } |p, c, d| rc::prendre(&p, &c, d.annee, d.onglet, aujourd_hui(d.le));
    "/bureau/regles_conduite/alerte" => regles_alerte {
        annee: AnneeScolaireId, cible: rc::Cible, nombre: i64,
        portee: domaine::enums::PorteeSeuil, le: Option<Date>,
    } |p, c, d| rc::ajouter_alerte(&p, &c, d.annee, &d.cible, d.nombre, d.portee, aujourd_hui(d.le));
    "/bureau/regles_conduite/changer_alerte" => regles_changer_alerte {
        annee: AnneeScolaireId, alerte: uuid::Uuid, version: i64, nombre: i64,
        portee: domaine::enums::PorteeSeuil, le: Option<Date>,
    } |p, c, d| rc::changer_alerte(&p, &c, d.annee, d.alerte, d.version, d.nombre, d.portee, aujourd_hui(d.le));
    "/bureau/regles_conduite/retirer_alerte" => regles_retirer_alerte {
        annee: AnneeScolaireId, alerte: uuid::Uuid, version: i64, le: Option<Date>,
    } |p, c, d| rc::retirer_alerte(&p, &c, d.annee, d.alerte, d.version, aujourd_hui(d.le));
    "/bureau/regles_conduite/note" => regles_note {
        annee: AnneeScolaireId, version: i64, fiche: rc::FicheNote, le: Option<Date>,
    } |p, c, d| rc::regler_note(&p, &c, d.annee, d.version, &d.fiche, aujourd_hui(d.le));
    "/bureau/messages_automatiques" => messages_auto { vue: Option<ma::VueMessages> }
        |p, c, d| ma::ecran_messages(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/messages_automatiques/commencer" => messages_auto_commencer { annee: AnneeScolaireId }
        |p, c, d| ma::commencer(&p, &c, d.annee);
    "/bureau/messages_automatiques/activer" => messages_auto_activer {
        annee: AnneeScolaireId, evenement: domaine::enums::Evenement, version: Option<i64>, actif: bool,
    } |p, c, d| ma::activer(&p, &c, d.annee, d.evenement, d.version, d.actif);
    "/bureau/messages_automatiques/regler" => messages_auto_regler {
        annee: AnneeScolaireId, evenement: domaine::enums::Evenement, version: Option<i64>,
        saisie: ma::SaisieAnnonce,
    } |p, c, d| ma::regler(&p, &c, d.annee, d.evenement, d.version, &d.saisie);
    "/bureau/messages_automatiques/apercu" => messages_auto_apercu {
        evenement: domaine::enums::Evenement, saisie: ma::SaisieAnnonce, le: Option<Date>,
    } |p, c, d| ma::apercu(&p, &c, d.evenement, &d.saisie, aujourd_hui(d.le));
    "/bureau/messages_automatiques/canal" => messages_auto_canal {
        annee: Option<AnneeScolaireId>, canal: domaine::enums::CanalExterne, version: Option<i64>,
        nom: Option<String>, actif: bool,
    } |p, c, d| ma::regler_canal(&p, &c, d.annee, d.canal, d.version, d.nom.as_deref(), d.actif);
    "/bureau/messages_automatiques/heures" => messages_auto_heures {
        annee: Option<AnneeScolaireId>, version: Option<i64>, debut: String, fin: String,
    } |p, c, d| ma::regler_heures(&p, &c, d.annee, d.version, &d.debut, &d.fin);
    "/bureau/messages_automatiques/texte" => messages_auto_texte {
        annee: Option<AnneeScolaireId>, texte: Option<ModeleMessageId>, version: Option<i64>,
        saisie: ma::SaisieTexte,
    } |p, c, d| ma::enregistrer_texte(&p, &c, d.annee, d.texte.zip(d.version), &d.saisie);
    "/bureau/messages_automatiques/activer_texte" => messages_auto_activer_texte {
        annee: Option<AnneeScolaireId>, texte: ModeleMessageId, version: i64, actif: bool,
    } |p, c, d| ma::activer_texte(&p, &c, d.annee, d.texte, d.version, d.actif);
    "/bureau/suivi_envois" => suivi_envois_ecran { vue: Option<se::VueSuivi> }
        |p, c, d| se::ecran_suivi(&p, &c, &d.vue.unwrap_or_default(), OffsetDateTime::now_utc());
    "/bureau/suivi_envois/detail" => suivi_envois_detail { message: MessageId, combien: Option<i64> }
        |p, c, d| se::detail_envoi(&p, &c, d.message, d.combien, OffsetDateTime::now_utc());
    "/bureau/suivi_envois/annuler" => suivi_envois_annuler {
        message: MessageId, version: i64, vue: Option<se::VueSuivi>,
    } |p, c, d| se::annuler_du_suivi(
        &p, &c, d.message, d.version, &d.vue.unwrap_or_default(), OffsetDateTime::now_utc());
    "/bureau/demandes" => demandes_ecran { vue: Option<dp::VueDemandes> }
        |p, c, d| dp::ecran_demandes(&p, &c, &d.vue.unwrap_or_default(), OffsetDateTime::now_utc());
    "/bureau/demandes/prendre" => demandes_prendre {
        demande: DemandePortailId, vue: Option<dp::VueDemandes>,
    } |p, c, d| dp::prendre(&p, &c, &d.vue.unwrap_or_default(), d.demande, OffsetDateTime::now_utc());
    "/bureau/demandes/repondre" => demandes_repondre {
        demande: DemandePortailId, reponse: dp::Reponse, vue: Option<dp::VueDemandes>,
    } |p, c, d| dp::repondre(
        &p, &c, &d.vue.unwrap_or_default(), d.demande, d.reponse, OffsetDateTime::now_utc());
    // Comptes des parents (B52, D-113)
    "/bureau/comptes_parents" => comptes_parents_ecran { vue: Option<cp::VueComptes> }
        |p, c, d| cp::ecran_comptes(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/comptes_parents/relier" => comptes_parents_relier {
        demande: po::rattachement::DemandeRattachement, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::rattacher(&p, &c, &d.vue.unwrap_or_default(), &d.demande);
    "/bureau/comptes_parents/personnel" => comptes_parents_personnel {
        tuteur: TuteurId, compte: UtilisateurId, identite_verifiee: bool, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::relier_le_personnel(
        &p, &c, &d.vue.unwrap_or_default(), d.tuteur, d.compte, d.identite_verifiee);
    "/bureau/comptes_parents/ouvrir" => comptes_parents_ouvrir {
        fiche: po::rattachement::FicheCompte, identite_verifiee: bool, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::ouvrir(
        &p, &c, &d.vue.unwrap_or_default(), d.fiche, d.identite_verifiee, OffsetDateTime::now_utc());
    "/bureau/comptes_parents/nouveau_code" => comptes_parents_nouveau_code {
        fiche: po::rattachement::FicheCompte, identite_verifiee: bool, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::nouveau_code(
        &p, &c, &d.vue.unwrap_or_default(), d.fiche, d.identite_verifiee, OffsetDateTime::now_utc());
    "/bureau/comptes_parents/detacher" => comptes_parents_detacher {
        fiche: po::rattachement::FicheCompte, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::detacher(&p, &c, &d.vue.unwrap_or_default(), d.fiche);
    "/bureau/comptes_parents/classer" => comptes_parents_classer {
        fiche: po::rattachement::FicheCompte, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::classer(&p, &c, &d.vue.unwrap_or_default(), d.fiche);
    "/bureau/comptes_parents/montrer" => comptes_parents_montrer {
        inscription: InscriptionId, tuteur: TuteurId, visible: bool, vue: Option<cp::VueComptes>,
    } |p, c, d| cp::montrer(
        &p, &c, &d.vue.unwrap_or_default(), d.inscription, d.tuteur, d.visible);
    "/bureau/ma_boite" => ma_boite_ecran { vue: Option<mb::VueBoite> }
        |p, c, d| mb::ecran_boite(&p, &c, &d.vue.unwrap_or_default(), OffsetDateTime::now_utc());
    "/bureau/ma_boite/ouvrir" => ma_boite_ouvrir { message: MessageId, vue: Option<mb::VueBoite> }
        |p, c, d| mb::ouvrir(&p, &c, &d.vue.unwrap_or_default(), d.message, OffsetDateTime::now_utc());
    "/bureau/examens_blancs" => examens_blancs_ecran { vue: Option<xb::VueExamens>, le: Option<Date> }
        |p, c, d| xb::ecran_examens(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/examens_blancs/creer" => examens_blancs_creer {
        vue: Option<xb::VueExamens>, demande: ex::DemandeSession, programme: bool, le: Option<Date>,
    } |p, c, d| xb::creer(
        &p, &c, &d.vue.unwrap_or_default(), &d.demande, d.programme, aujourd_hui(d.le));
    "/bureau/examens_blancs/modifier" => examens_blancs_modifier {
        vue: Option<xb::VueExamens>, session: SessionExamenBlancId, version: i64,
        demande: ex::DemandeSession, le: Option<Date>,
    } |p, c, d| xb::modifier(
        &p, &c, &d.vue.unwrap_or_default(), d.session, d.version, &d.demande, aujourd_hui(d.le));
    "/bureau/examens_blancs/retirer" => examens_blancs_retirer {
        vue: Option<xb::VueExamens>, session: SessionExamenBlancId, version: i64, le: Option<Date>,
    } |p, c, d| xb::retirer(
        &p, &c, &d.vue.unwrap_or_default(), d.session, d.version, aujourd_hui(d.le));
    "/bureau/examens_blancs/epreuve" => examens_blancs_epreuve {
        vue: Option<xb::VueExamens>, session: SessionExamenBlancId,
        modifie: Option<xb::EpreuveVisee>, demande: ex::DemandeEpreuve, le: Option<Date>,
    } |p, c, d| xb::enregistrer_epreuve(
        &p, &c, &d.vue.unwrap_or_default(), d.session, d.modifie, &d.demande, aujourd_hui(d.le));
    "/bureau/examens_blancs/completer" => examens_blancs_completer {
        vue: Option<xb::VueExamens>, session: SessionExamenBlancId, le: Option<Date>,
    } |p, c, d| xb::completer(&p, &c, &d.vue.unwrap_or_default(), d.session, aujourd_hui(d.le));
    "/bureau/examens_blancs/retirer_epreuve" => examens_blancs_retirer_epreuve {
        vue: Option<xb::VueExamens>, session: SessionExamenBlancId, epreuve: EpreuveExamenBlancId,
        le: Option<Date>,
    } |p, c, d| xb::retirer_epreuve(
        &p, &c, &d.vue.unwrap_or_default(), d.session, d.epreuve, aujourd_hui(d.le));
    "/bureau/examens_blancs/avancer" => examens_blancs_avancer {
        vue: Option<xb::VueExamens>, session: SessionExamenBlancId, version: i64, etape: xb::Etape,
        le: Option<Date>,
    } |p, c, d| xb::avancer(
        &p, &c, &d.vue.unwrap_or_default(), d.session, d.version, d.etape, aujourd_hui(d.le));
    "/bureau/examens_blancs/liste" => examens_blancs_liste {
        session: SessionExamenBlancId, classe: Option<ClasseId>,
    } |p, c, d| xb::liste_a_afficher(&p, &c, d.session, d.classe);
    "/bureau/examens_nationaux" => examens_nationaux_ecran {
        vue: Option<xn::VueNationaux>, le: Option<Date>,
    } |p, c, d| xn::ecran(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/examens_nationaux/apercu" => examens_nationaux_apercu {
        geste: xn::GesteCoches, le: Option<Date>,
    } |p, c, d| xn::apercu(&p, &c, &d.geste, aujourd_hui(d.le));
    "/bureau/examens_nationaux/confirmer" => examens_nationaux_confirmer {
        vue: Option<xn::VueNationaux>, geste: xn::GesteCoches, date: Date, serie: Option<String>,
        le: Option<Date>,
    } |p, c, d| xn::confirmer(
        &p, &c, &d.vue.unwrap_or_default(), &d.geste, d.date, d.serie, aujourd_hui(d.le));
    "/bureau/examens_nationaux/releve" => examens_nationaux_releve {
        inscription: InscriptionId, le: Option<Date>,
    } |p, c, d| xn::fiche(&p, &c, d.inscription, aujourd_hui(d.le));
    "/bureau/examens_nationaux/enregistrer" => examens_nationaux_enregistrer {
        vue: Option<xn::VueNationaux>, envoi: xn::EnvoiReleve, le: Option<Date>,
    } |p, c, d| xn::enregistrer(
        &p, &c, &d.vue.unwrap_or_default(), d.envoi, aujourd_hui(d.le));
    "/bureau/examens_nationaux/defaire" => examens_nationaux_defaire {
        vue: Option<xn::VueNationaux>, inscription: InscriptionId, le: Option<Date>,
    } |p, c, d| xn::defaire(
        &p, &c, &d.vue.unwrap_or_default(), d.inscription, aujourd_hui(d.le));
    "/bureau/examens_nationaux/liste" => examens_nationaux_liste {
        annee: AnneeScolaireId, examen: String, classe: Option<ClasseId>, le: Option<Date>,
    } |p, c, d| xn::liste_des_admis(&p, &c, d.annee, &d.examen, d.classe, aujourd_hui(d.le));
    "/bureau/fin_annee" => fin_annee_ecran { vue: Option<coeur::vues::fin_annee::VueDecisions> }
        |p, c, d| coeur::vues::fin_annee::ecran_fin_annee(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/fin_annee/confirmer" => fin_annee_confirmer {
        classe: ClasseId, vues: Vec<coeur::vues::fin_annee::PropositionVue>, le: Option<Date>,
    } |p, c, d| coeur::vues::fin_annee::confirmer(&p, &c, d.classe, &d.vues, aujourd_hui(d.le));
    "/bureau/fin_annee/choisir" => fin_annee_choisir {
        vue: coeur::vues::fin_annee::VueDecisions, classe: ClasseId,
        envoi: ev::decisions::LigneDecision, le: Option<Date>,
    } |p, c, d| coeur::vues::fin_annee::choisir(&p, &c, &d.vue, d.classe, d.envoi, aujourd_hui(d.le));
    "/bureau/bulletins/feuille" => bulletins_feuille { bulletin: BulletinId, le: Option<Date> }
        |p, c, d| coeur::vues::bulletins::feuille(&p, &c, d.bulletin, aujourd_hui(d.le));
    "/bureau/bulletins/feuilles" => bulletins_feuilles {
        vue: coeur::vues::bulletins::DemandeBulletins, le: Option<Date>,
    } |p, c, d| coeur::vues::bulletins::feuilles(&p, &c, &d.vue, aujourd_hui(d.le));
    "/bureau/bulletins/apprecier" => bulletins_apprecier {
        envoi: coeur::vues::bulletins::EnvoiAppreciations, le: Option<Date>,
    } |p, c, d| coeur::vues::bulletins::apprecier(&p, &c, &d.envoi, aujourd_hui(d.le));
    "/bureau/bulletins/phrases" => bulletins_phrases {
        vue: coeur::vues::bulletins::DemandeBulletins, le: Option<Date>,
    } |p, c, d| coeur::vues::bulletins::reprendre_les_phrases(&p, &c, &d.vue, aujourd_hui(d.le));
    "/bureau/bulletins/distinguer" => bulletins_distinguer {
        bulletin: BulletinId, distinction: Option<domaine::enums::TypeDistinction>, motif: Option<String>,
        le: Option<Date>,
    } |p, c, d| coeur::vues::bulletins::distinguer(&p, &c, d.bulletin, d.distinction, d.motif.as_deref(), aujourd_hui(d.le));
    // B26 (D-085) : « Moyennes de la classe ».
    "/bureau/moyennes" => moyennes_ecran {
        vue: Option<coeur::vues::moyennes::DemandeMoyennes>, le: Option<Date>,
    } |p, c, d| coeur::vues::moyennes::ecran_moyennes(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/conduite/enregistrer" => conduite_enregistrer {
        envoi: coeur::vues::conduite::EnvoiConduite, le: Option<Date>,
    } |p, c, d| coeur::vues::conduite::enregistrer(&p, &c, &d.envoi, aujourd_hui(d.le));
    "/bureau/conduite/activer" => conduite_activer { le: Option<Date> }
        |p, c, d| coeur::vues::conduite::activer(&p, &c, aujourd_hui(d.le));
    // B17 (D-075) : « Conseils de discipline ».
    "/bureau/conseils" => conseils_ecran {
        vue: Option<coeur::vues::conseils::DemandeConseils>, le: Option<Date>,
    } |p, c, d| coeur::vues::conseils::ecran_conseils(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/conseils/chercher" => conseils_chercher { texte: String }
        |p, c, d| coeur::vues::conseils::chercher(&p, &c, &d.texte);
    "/bureau/conseils/tenir" => conseils_tenir { demande: coeur::vues::conseils::DemandeTenir, le: Option<Date> }
        |p, c, d| coeur::vues::conseils::tenir(&p, &c, &d.demande, aujourd_hui(d.le));
    // B16 (D-074) : « Sanctions ».
    "/bureau/sanctions" => sanctions_ecran { vue: Option<coeur::vues::sanctions::DemandeSanctions>, le: Option<Date> }
        |p, c, d| coeur::vues::sanctions::ecran_sanctions(&p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le));
    "/bureau/sanctions/eleve" => sanctions_eleve { inscription: InscriptionId }
        |p, c, d| coeur::vues::sanctions::pour_eleve(&p, &c, d.inscription);
    "/bureau/sanctions/chercher" => sanctions_chercher { texte: String }
        |p, c, d| coeur::vues::sanctions::chercher(&p, &c, &d.texte);
    "/bureau/sanctions/prononcer" => sanctions_prononcer {
        demande: coeur::vues::sanctions::DemandePrononcer, le: Option<Date>,
    } |p, c, d| coeur::vues::sanctions::prononcer(&p, &c, &d.demande, aujourd_hui(d.le));
    "/bureau/sanctions/informer" => sanctions_informer {
        vue: Option<coeur::vues::sanctions::DemandeSanctions>, sanction: SanctionId, version: i64, information: coeur::vues::sanctions::InformationJour,
        le: Option<Date>,
    } |p, c, d| coeur::vues::sanctions::informer(
        &p, &c, d.vue.unwrap_or_default(), d.sanction, d.version, &d.information,
        aujourd_hui(d.le),
    );
    "/bureau/sanctions/annuler" => sanctions_annuler {
        vue: Option<coeur::vues::sanctions::DemandeSanctions>, sanction: SanctionId, version: i64, motif: String, le: Option<Date>,
    } |p, c, d| coeur::vues::sanctions::annuler(
        &p, &c, d.vue.unwrap_or_default(), d.sanction, d.version, &d.motif, aujourd_hui(d.le),
    );
    "/bureau/sanctions/trancher" => sanctions_trancher {
        vue: Option<coeur::vues::sanctions::DemandeSanctions>, demande: DemandePortailId, accepter: bool, reponse: Option<String>,
        le: Option<Date>,
    } |p, c, d| coeur::vues::sanctions::trancher(
        &p, &c, d.vue.unwrap_or_default(), d.demande, d.accepter, d.reponse, aujourd_hui(d.le),
    );
    "/bureau/sanctions/adopter" => sanctions_adopter { le: Option<Date> }
        |p, c, d| coeur::vues::sanctions::adopter(&p, &c, aujourd_hui(d.le));
    // B15 (D-073) : « Incidents ».
    "/bureau/incidents" => incidents_ecran { vue: Option<coeur::vues::incidents::DemandeIncidents>, le: Option<Date> }
        |p, c, d| coeur::vues::incidents::ecran_incidents(
            &p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le),
        );
    "/bureau/incidents/chercher" => incidents_chercher { texte: String }
        |p, c, d| coeur::vues::incidents::chercher(&p, &c, &d.texte);
    "/bureau/incidents/signaler" => incidents_signaler {
        demande: coeur::vues::incidents::DemandeSignalement, le: Option<Date>,
    } |p, c, d| coeur::vues::incidents::signaler(&p, &c, &d.demande, aujourd_hui(d.le));
    "/bureau/incidents/ajouter" => incidents_ajouter {
        vue: Option<coeur::vues::incidents::DemandeIncidents>, incident: IncidentId, implique: di::incidents::Impliquer, le: Option<Date>,
    } |p, c, d| coeur::vues::incidents::ajouter(
        &p, &c, d.vue.unwrap_or_default(), d.incident, &d.implique, aujourd_hui(d.le),
    );
    "/bureau/incidents/retirer" => incidents_retirer {
        vue: Option<coeur::vues::incidents::DemandeIncidents>, incident: IncidentId, inscription: InscriptionId, le: Option<Date>,
    } |p, c, d| coeur::vues::incidents::retirer(
        &p, &c, d.vue.unwrap_or_default(), d.incident, d.inscription, aujourd_hui(d.le),
    );
    "/bureau/incidents/classer" => incidents_classer {
        vue: Option<coeur::vues::incidents::DemandeIncidents>, incident: IncidentId, version: i64, statut: StatutIncident, le: Option<Date>,
    } |p, c, d| coeur::vues::incidents::classer(
        &p, &c, d.vue.unwrap_or_default(), d.incident, d.version, d.statut, aujourd_hui(d.le),
    );
    "/bureau/incidents/ecrire" => incidents_ecrire {
        vue: Option<coeur::vues::incidents::DemandeIncidents>, inscription: InscriptionId, contenu: String, le: Option<Date>,
    } |p, c, d| coeur::vues::incidents::ecrire(
        &p, &c, d.vue.unwrap_or_default(), d.inscription, &d.contenu, aujourd_hui(d.le),
    );
    "/bureau/incidents/adopter" => incidents_adopter { le: Option<Date> }
        |p, c, d| coeur::vues::incidents::adopter(&p, &c, aujourd_hui(d.le));
    // B13 (D-071) : « Absences à suivre ».
    "/bureau/absences_suivi" => absences_suivi {
        vue: Option<coeur::vues::absences_suivi::DemandeSuivi>, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_suivi::ecran_suivi(
        &p, &c, &d.vue.unwrap_or_default(), aujourd_hui(d.le),
    );
    "/bureau/absences_suivi/decider" => absences_suivi_decider {
        vue: Option<coeur::vues::absences_suivi::DemandeSuivi>, absence: AbsenceId, version: i64,
        demande: coeur::assiduite::justification::DemandeJustification, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_suivi::decider(
        &p, &c, d.vue.unwrap_or_default(), d.absence, d.version, &d.demande, aujourd_hui(d.le),
    );
    "/bureau/absences_suivi/ecrire" => absences_suivi_ecrire {
        vue: Option<coeur::vues::absences_suivi::DemandeSuivi>, inscription: InscriptionId,
        contenu: String, le: Option<Date>,
    } |p, c, d| coeur::vues::absences_suivi::ecrire(
        &p, &c, d.vue.unwrap_or_default(), d.inscription, &d.contenu, aujourd_hui(d.le),
    );
    // B10 (D-068) : « Arrêtés à valider ».
    "/bureau/arretes" => arretes_a_valider {}
        |p, c, _d| coeur::vues::arretes::arretes_a_valider(&p, &c);
    "/bureau/arretes/valider" => arretes_valider { arrete: ArreteId, version: i64 }
        |p, c, d| coeur::vues::arretes::valider(&p, &c, d.arrete, d.version);
    // B9 (D-067) : « Ma caisse ».
    "/bureau/ma_caisse" => ma_caisse { jour: Option<Date> }
        |p, c, d| coeur::vues::ma_caisse::ma_caisse(&p, &c, aujourd_hui(d.jour));
    "/bureau/ma_caisse/arreter" => ma_caisse_arreter {
        jour: Option<Date>, especes_comptees: i64, commentaire: Option<String>,
    } |p, c, d| coeur::vues::ma_caisse::arreter(
        &p, &c, aujourd_hui(d.jour), d.especes_comptees, d.commentaire.as_deref(),
    );
    "/bureau/ma_caisse/annuler" => ma_caisse_annuler {
        jour: Option<Date>, paiement: PaiementId, version: i64, motif: String,
    } |p, c, d| coeur::vues::ma_caisse::annuler(
        &p, &c, aujourd_hui(d.jour), d.paiement, d.version, &d.motif,
    );
    "/bureau/inscription/formulaire" => formulaire_inscription { le: Option<Date> }
        |p, c, d| coeur::scolarite::guichet::formulaire(&p, &c, aujourd_hui(d.le));
    "/bureau/inscription/semblables" => eleves_semblables { nom: String, prenom: String }
        |p, c, d| coeur::scolarite::guichet::semblables(&p, &c, &d.nom, &d.prenom);
    "/bureau/inscription/inscrire" => inscrire_au_guichet {
        demande: coeur::scolarite::guichet::DemandeGuichet,
    } |p, c, d| coeur::scolarite::guichet::inscrire_au_guichet(&p, &c, &d.demande);
    "/bureau/repartir/tableau" => tableau_repartition {}
        |p, c, _d| coeur::vues::repartir::tableau(&p, &c);
    "/bureau/repartir/apercu" => apercu_repartition {
        demande: coeur::vues::repartir::DemandeApercu, le: Option<Date>,
    } |p, c, d| coeur::vues::repartir::apercu(&p, &c, &d.demande, aujourd_hui(d.le));
    "/bureau/repartir/confirmer" => confirmer_repartition {
        affectations: Vec<(InscriptionId, ClasseId)>,
    } |p, c, d| coeur::vues::repartir::confirmer(&p, &c, &d.affectations);
    "/bureau/liste_eleves" => liste_eleves {
        texte: Option<String>, groupe: Option<coeur::vues::liste::Groupe>,
        classe: Option<ClasseId>, page: Option<usize>, le: Option<Date>,
    } |p, c, d| coeur::vues::liste::liste_eleves(
        &p, &c,
        &coeur::vues::liste::Filtres { texte: d.texte, groupe: d.groupe, classe: d.classe, page: d.page },
        aujourd_hui(d.le),
    );
    "/bureau/trouver_eleves" => trouver_eleves { texte: String }
        |p, c, d| coeur::vues::trouver_eleves(&p, &c, &d.texte);
    "/bureau/fiche_eleve" => fiche_eleve { eleve: EleveId, le: Option<Date> }
        |p, c, d| coeur::vues::fiche_eleve(&p, &c, d.eleve, aujourd_hui(d.le));
    "/bureau/acces/personnel" => personnel {} |p, c, d| ac::lecture::personnel(&p, &c);
    "/bureau/acces/appareils" => appareils {} |p, c, d| ac::lecture::appareils(&p, &c);
    "/bureau/etablissement/retirer_cycle" => retirer_cycle { code: String }
        |p, c, d| et::structure::retirer_cycle(&p, &c, &d.code);
    "/bureau/annee/supprimer_calendrier" => supprimer_calendrier {
        id: CalendrierId, version: i64,
    } |p, c, d| an::calendrier::supprimer_calendrier(&p, &c, d.id, d.version);
    // B38 (D-097) : « Postes et téléphones ».
    "/bureau/appareils" => appareils_ecran {} |p, c, _d| crate::postes::ecran(&p, &c);
    "/bureau/appareils/inscrire" => appareils_inscrire { genre: crate::postes::Genre, nom: String }
        |p, c, d| crate::postes::inscrire(&p, &c, d.genre, &d.nom);
    "/bureau/appareils/code" => appareils_code { appareil: String }
        |p, c, d| crate::postes::nouveau_code(&p, &c, &d.appareil);
    "/bureau/appareils/renommer" => appareils_renommer { appareil: String, avant: String, nom: String }
        |p, c, d| crate::postes::renommer(&p, &c, &d.appareil, &d.avant, &d.nom);
    "/bureau/appareils/retirer" => appareils_retirer { appareil: String }
        |p, c, d| crate::postes::retirer(&p, &c, &d.appareil);
    "/bureau/appareils/trancher" => appareils_trancher {
        saisie: uuid::Uuid, choix: crate::geste::Choix, vu: String,
    } |p, c, d| crate::postes::trancher(&p, &c, d.saisie, d.choix, &d.vu);
    // B37 (D-096) : « Synchronisation ».
    "/bureau/synchro" => synchro_ecran {} |p, c, _d| crate::passe::ecran(&p, &c);
    "/bureau/synchro/lancer" => synchro_lancer {} |p, c, _d| crate::passe::lancer(&p, &c);
    "/bureau/synchro/relier" => synchro_relier { adresse: String, cle: String }
        |p, c, d| crate::passe::relier(&p, &c, &d.adresse, &d.cle);
    "/bureau/synchro/trancher" => synchro_trancher {
        conflit: uuid::Uuid, choix: crate::conflits::ChoixSync,
    } |p, c, d| crate::passe::trancher(&p, &c, d.conflit, d.choix);
    "/bureau/synchro/conflits" => conflits_sync {} |p, c, d| crate::conflits::conflits_de_l_ecole(&p, &c);
    "/bureau/synchro/trancher_conflit" => trancher_conflit_sync {
        id: uuid::Uuid, choix: crate::conflits::ChoixSync,
    } |p, c, d| crate::conflits::trancher_a_l_ecole(&p, &c, d.id, d.choix);
    "/bureau/acces/affecter" => affecter {
        utilisateur: UtilisateurId, cible: ac::affectations::CibleAffectation,
    } |p, c, d| ac::affectations::affecter(&p, &c, d.utilisateur, &d.cible);
    "/bureau/acces/retirer_affectation" => retirer_affectation {
        utilisateur: UtilisateurId, cible: ac::affectations::CibleAffectation,
    } |p, c, d| ac::affectations::retirer_affectation(&p, &c, d.utilisateur, &d.cible);
    "/bureau/acces/ajuster_permission" => ajuster_permission {
        role: String, permission: String, accordee: bool,
    } |p, c, d| ac::affectations::ajuster_permission(&p, &c, &d.role, &d.permission, d.accordee);
    "/bureau/acces/annuler_ajustement" => annuler_ajustement {
        role: String, permission: String,
    } |p, c, d| ac::affectations::annuler_ajustement(&p, &c, &d.role, &d.permission);
    "/bureau/acces/creer_compte" => creer_compte { demande: ac::comptes::DemandeCompte }
        |p, c, d| ac::comptes::creer_compte_secours(&p, &c, &d.demande);
    "/bureau/acces/creer_fonction" => creer_fonction { demande: ac::fonctions::DemandeFonction }
        |p, c, d| ac::fonctions::creer_fonction(&p, &c, &d.demande);
    "/bureau/acces/definir_permissions_fonction" => definir_permissions_fonction {
        code: String, permissions: Vec<String>,
    } |p, c, d| ac::fonctions::definir_permissions_fonction(&p, &c, &d.code, &d.permissions);
    "/bureau/acces/desactiver_fonction" => desactiver_fonction { code: String }
        |p, c, d| ac::fonctions::desactiver_fonction(&p, &c, &d.code);
    "/bureau/acces/inscrire_appareil" => inscrire_appareil {
        demande: ac::appareils::DemandeAppareil,
    } |p, c, d| crate::appareil::inscrire_appareil(&p, &c, &d.demande);
    "/bureau/acces/nouvelle_cle_appareil" => nouvelle_cle_appareil { code: String }
        |p, c, d| crate::appareil::nouvelle_cle_appareil(&p, &c, &d.code);
    "/bureau/acces/revoquer_appareil" => revoquer_appareil { code: String }
        |p, c, d| ac::appareils::revoquer_appareil(&p, &c, &d.code);

    // --- Discipline (T7 D1) ------------------------------------------------------------
    "/bureau/discipline/types_de_faute" => types_de_faute {}
        |p, c, d| di::types_de_faute(&p, &c);
    "/bureau/discipline/types_de_sanction" => types_de_sanction {}
        |p, c, d| di::types_de_sanction(&p, &c);
    "/bureau/discipline/declarer_type_faute" => declarer_type_faute { demande: di::DemandeTypeFaute }
        |p, c, d| di::declarer_type_faute(&p, &c, &d.demande);
    "/bureau/discipline/declarer_type_sanction" => declarer_type_sanction {
        demande: di::DemandeTypeSanction,
    } |p, c, d| di::declarer_type_sanction(&p, &c, &d.demande);
    "/bureau/discipline/retirer_type" => retirer_type_discipline { sanction: bool, code: String }
        |p, c, d| di::retirer_type(&p, &c, d.sanction, &d.code);
    "/bureau/discipline/adopter_types_proposes" => adopter_types_proposes {}
        |p, c, d| di::adopter_types_proposes(&p, &c);
    "/bureau/discipline/signaler_incident" => signaler_incident {
        demande: di::incidents::DemandeIncident,
    } |p, c, d| di::incidents::signaler_incident(&p, &c, &d.demande);
    "/bureau/discipline/impliquer" => impliquer {
        incident: IncidentId, implique: di::incidents::Impliquer,
    } |p, c, d| di::incidents::impliquer(&p, &c, d.incident, &d.implique);
    "/bureau/discipline/retirer_implication" => retirer_implication {
        incident: IncidentId, inscription: InscriptionId,
    } |p, c, d| di::incidents::retirer_implication(&p, &c, d.incident, d.inscription);
    "/bureau/discipline/classer_incident" => classer_incident {
        incident: IncidentId, version: i64, statut: StatutIncident,
    } |p, c, d| di::incidents::classer_incident(&p, &c, d.incident, d.version, d.statut);
    "/bureau/discipline/tenir_conseil" => tenir_conseil { demande: di::sanctions::DemandeConseil }
        |p, c, d| di::sanctions::tenir_conseil(&p, &c, &d.demande);
    "/bureau/discipline/prononcer_sanction" => prononcer_sanction {
        demande: di::sanctions::DemandeSanction,
    } |p, c, d| di::sanctions::prononcer_sanction(&p, &c, &d.demande);
    "/bureau/discipline/informer_tuteur" => informer_tuteur {
        sanction: SanctionId, version: i64, information: di::sanctions::Information,
    } |p, c, d| di::sanctions::informer_tuteur(&p, &c, d.sanction, d.version, &d.information);
    "/bureau/discipline/annuler_sanction" => annuler_sanction {
        sanction: SanctionId, version: i64, motif: String,
    } |p, c, d| di::sanctions::annuler_sanction(&p, &c, d.sanction, d.version, &d.motif);
    "/bureau/discipline/incidents" => incidents { annee: AnneeScolaireId }
        |p, c, d| di::lecture::incidents(&p, &c, d.annee);
    "/bureau/discipline/sanctions" => sanctions {
        annee: AnneeScolaireId, inscription: Option<InscriptionId>,
    } |p, c, d| di::lecture::sanctions(&p, &c, d.annee, d.inscription);
    "/bureau/discipline/conseils" => conseils { annee: AnneeScolaireId }
        |p, c, d| di::lecture::conseils(&p, &c, d.annee);
    "/bureau/discipline/reglages" => reglages_discipline { annee: AnneeScolaireId }
        |p, c, d| di::conduite::reglages_discipline(&p, &c, d.annee);
    "/bureau/discipline/regler" => regler_discipline {
        annee: AnneeScolaireId, version: i64, regles: di::conduite::ReglesDiscipline,
    } |p, c, d| di::conduite::regler_discipline(&p, &c, d.annee, d.version, &d.regles);
    "/bureau/discipline/feuille_de_conduite" => feuille_de_conduite {
        classe: ClasseId, periode: CalendrierPeriodeId,
    } |p, c, d| di::conduite::feuille_de_conduite(&p, &c, d.classe, d.periode);
    "/bureau/discipline/saisir_conduite" => saisir_conduite {
        classe: ClasseId, periode: CalendrierPeriodeId, lignes: Vec<di::conduite::LigneConduite>,
    } |p, c, d| di::conduite::saisir_conduite(&p, &c, d.classe, d.periode, &d.lignes);
    "/bureau/discipline/seuils" => seuils_discipline { annee: AnneeScolaireId }
        |p, c, d| di::seuils::seuils(&p, &c, d.annee);
    "/bureau/discipline/poser_seuil" => poser_seuil { demande: di::seuils::DemandeSeuil }
        |p, c, d| di::seuils::poser_seuil(&p, &c, &d.demande);
    "/bureau/discipline/retirer_seuil" => retirer_seuil { seuil: uuid::Uuid, version: i64 }
        |p, c, d| di::seuils::retirer_seuil(&p, &c, d.seuil, d.version);
    "/bureau/discipline/alertes" => alertes_discipline {
        annee: AnneeScolaireId, le: Option<Date>,
    } |p, c, d| di::seuils::alertes_discipline(&p, &c, d.annee, d.le);

    // --- Établissement ------------------------------------------------------------------
    "/bureau/etablissement/salles" => salles {} |p, c, d| et::lecture::salles(&p, &c);
    "/bureau/etablissement/enseignants" => enseignants {} |p, c, d| et::lecture::enseignants(&p, &c);
    "/bureau/etablissement/situer_ecole" => situer_ecole { localite: Option<String>, version: i64 }
        |p, c, d| et::structure::situer_ecole(&p, &c, d.localite.as_deref(), d.version);
    "/bureau/etablissement/ajouter_cycles" => ajouter_cycles { codes: Vec<String> }
        |p, c, d| et::structure::ajouter_cycles(&p, &c, &d.codes);
    "/bureau/etablissement/creer_salle" => creer_salle { demande: et::structure::DemandeSalle }
        |p, c, d| et::structure::creer_salle(&p, &c, &d.demande);
    "/bureau/etablissement/modifier_salle" => modifier_salle {
        salle: SalleId, version: i64, demande: et::structure::DemandeSalle,
    } |p, c, d| et::structure::modifier_salle(&p, &c, d.salle, d.version, &d.demande);
    "/bureau/etablissement/creer_enseignant" => creer_enseignant {
        demande: et::structure::DemandeEnseignant,
    } |p, c, d| et::structure::creer_enseignant(&p, &c, &d.demande);
    "/bureau/etablissement/modifier_enseignant" => modifier_enseignant {
        enseignant: EnseignantId, version: i64, demande: et::structure::DemandeEnseignant,
    } |p, c, d| et::structure::modifier_enseignant(&p, &c, d.enseignant, d.version, &d.demande);
    "/bureau/etablissement/retirer_enseignant" => retirer_enseignant {
        enseignant: EnseignantId, version: i64,
    } |p, c, d| et::structure::retirer_enseignant(&p, &c, d.enseignant, d.version);

    // --- Année, calendrier, classes, programme -------------------------------------------
    "/bureau/annee/annees" => annees {} |p, c, d| an::lecture::annees(&p, &c);
    "/bureau/annee/calendriers" => calendriers { annee: AnneeScolaireId }
        |p, c, d| an::lecture::calendriers(&p, &c, d.annee);
    "/bureau/annee/programme" => programme { annee: AnneeScolaireId }
        |p, c, d| an::lecture::programme(&p, &c, d.annee);
    "/bureau/annee/classes" => classes { annee: AnneeScolaireId }
        |p, c, d| an::lecture::classes(&p, &c, d.annee);
    "/bureau/annee/nom_propose" => nom_propose {
        niveau: String, serie: Option<String>, section: String,
    } |p, c, d| an::lecture::nom_propose(&p, &c, &d.niveau, d.serie.as_deref(), &d.section);
    "/bureau/annee/programme_de_la_classe" => programme_de_la_classe { classe: ClasseId }
        |p, c, d| an::lecture::programme_de_la_classe_vue(&p, &c, d.classe);
    "/bureau/annee/ouvrir_annee" => ouvrir_annee { demande: an::DemandeAnnee }
        |p, c, d| an::ouvrir_annee(&p, &c, &d.demande);
    "/bureau/annee/parametrer_annee" => parametrer_annee {
        annee: AnneeScolaireId, version: i64, parametres: an::ParametresAnnee,
    } |p, c, d| an::parametrer_annee(&p, &c, d.annee, d.version, &d.parametres);
    "/bureau/annee/demarrer_annee" => demarrer_annee { annee: AnneeScolaireId, version: i64 }
        |p, c, d| an::demarrer_annee(&p, &c, d.annee, d.version);
    "/bureau/annee/cloturer_annee" => cloturer_annee { annee: AnneeScolaireId, version: i64 }
        |p, c, d| an::cloturer_annee(&p, &c, d.annee, d.version);
    "/bureau/annee/ouvrir_calendrier" => ouvrir_calendrier {
        annee: AnneeScolaireId, demande: an::calendrier::DemandeCalendrier,
    } |p, c, d| an::calendrier::ouvrir_calendrier(&p, &c, d.annee, &d.demande);
    "/bureau/annee/poser_periode" => poser_periode {
        calendrier: CalendrierId, demande: an::calendrier::DemandePeriode,
    } |p, c, d| an::calendrier::poser_periode(&p, &c, d.calendrier, &d.demande);
    "/bureau/annee/creer_classe" => creer_classe {
        annee: AnneeScolaireId, demande: an::classes::DemandeClasse,
    } |p, c, d| an::classes::creer_classe(&p, &c, d.annee, &d.demande);
    "/bureau/annee/modifier_classe" => modifier_classe {
        classe: ClasseId, version: i64, modification: an::classes::ModificationClasse,
    } |p, c, d| an::classes::modifier_classe(&p, &c, d.classe, d.version, &d.modification);
    "/bureau/annee/attribuer" => attribuer {
        classe: ClasseId, ligne: ProgrammeId, enseignant: EnseignantId,
    } |p, c, d| an::classes::attribuer(&p, &c, d.classe, d.ligne, d.enseignant);
    "/bureau/annee/confier_classe" => confier_classe { demande: an::classes::DemandeConfier }
        |p, c, d| an::classes::confier_classe(&p, &c, &d.demande);
    "/bureau/annee/organiser_par_matiere" => organiser_par_matiere {
        classe: ClasseId, version: i64,
    } |p, c, d| an::classes::organiser_par_matiere(&p, &c, d.classe, d.version);
    "/bureau/annee/retirer_attribution" => retirer_attribution {
        attribution: AttributionId, version: i64,
    } |p, c, d| an::classes::retirer_attribution(&p, &c, d.attribution, d.version);
    "/bureau/annee/poser_programme" => poser_programme {
        annee: AnneeScolaireId, demande: an::programme::DemandeProgramme,
    } |p, c, d| an::programme::poser_programme(&p, &c, d.annee, &d.demande);
    "/bureau/annee/modifier_programme" => modifier_programme {
        ligne: ProgrammeId, version: i64, modification: an::programme::ModificationProgramme,
    } |p, c, d| an::programme::modifier_programme(&p, &c, d.ligne, d.version, &d.modification);
    "/bureau/annee/retirer_programme" => retirer_programme { ligne: ProgrammeId, version: i64 }
        |p, c, d| an::programme::retirer_programme(&p, &c, d.ligne, d.version);

    // --- Assiduité ----------------------------------------------------------------------
    "/bureau/assiduite/faire_l_appel" => faire_l_appel {
        rattrapage: Option<Date>, demande: asd::appel::DemandeAppel,
    } |p, c, d| asd::appel::faire_l_appel(
        &p,
        &c,
        d.rattrapage.map_or(asd::appel::Quand::Maintenant, asd::appel::Quand::Rattrapage),
        &d.demande,
    );
    "/bureau/assiduite/accorder_dispense" => accorder_dispense {
        demande: asd::dispenses::DemandeDispense,
    } |p, c, d| asd::dispenses::accorder_dispense(&p, &c, &d.demande);
    "/bureau/assiduite/retirer_dispense" => retirer_dispense { dispense: DispenseId, version: i64 }
        |p, c, d| asd::dispenses::retirer_dispense(&p, &c, d.dispense, d.version);
    "/bureau/assiduite/dispenses" => dispenses { inscription: InscriptionId }
        |p, c, d| asd::dispenses::dispenses_de(&p, &c, d.inscription);
    "/bureau/assiduite/signaler_absence_enseignant" => signaler_absence_enseignant {
        enseignant: EnseignantId, demande: asd::enseignants::DemandeAbsenceEnseignant,
    } |p, c, d| asd::enseignants::signaler_absence_enseignant(&p, &c, d.enseignant, &d.demande);
    "/bureau/assiduite/trancher_absence_enseignant" => trancher_absence_enseignant {
        absence: AbsenceEnseignantId, version: i64, statut: StatutAbsence,
        motif: Option<String>, note: Option<String>,
    } |p, c, d| asd::enseignants::trancher_absence_enseignant(
        &p, &c, d.absence, d.version, d.statut, d.motif.as_deref(), d.note.clone(),
    );
    "/bureau/assiduite/absences_des_enseignants" => absences_des_enseignants {
        annee: AnneeScolaireId, enseignant: Option<EnseignantId>,
    } |p, c, d| asd::enseignants::absences_des_enseignants(&p, &c, d.annee, d.enseignant);
    "/bureau/assiduite/justifier" => justifier {
        absence: AbsenceId, version: i64, demande: asd::justification::DemandeJustification,
    } |p, c, d| asd::justification::justifier(&p, &c, d.absence, d.version, &d.demande);
    "/bureau/assiduite/signaler_depart" => signaler_depart {
        demande: asd::justification::DemandeDepart,
    } |p, c, d| asd::justification::signaler_depart(
        &p, &c, asd::appel::Quand::Maintenant, &d.demande,
    );
    "/bureau/assiduite/appel_du_jour" => appel_du_jour { classe: ClasseId, date: Option<Date> }
        |p, c, d| asd::lecture::appel_du_jour(&p, &c, d.classe, aujourd_hui(d.date));
    "/bureau/assiduite/classes_sans_appel" => classes_sans_appel {
        annee: AnneeScolaireId, date: Option<Date>,
    } |p, c, d| asd::lecture::classes_sans_appel(&p, &c, d.annee, aujourd_hui(d.date));
    "/bureau/assiduite/compteurs_eleve" => compteurs_eleve {
        inscription: InscriptionId, du: Date, au: Date,
    } |p, c, d| asd::lecture::compteurs_eleve(&p, &c, d.inscription, d.du, d.au);
    "/bureau/assiduite/eleves_au_dessus_du_seuil" => eleves_au_dessus_du_seuil {
        annee: AnneeScolaireId, du: Date, au: Date,
    } |p, c, d| asd::lecture::eleves_au_dessus_du_seuil(&p, &c, d.annee, d.du, d.au);
    "/bureau/assiduite/motifs_absence" => motifs_absence {} |p, c, d| async {
        let _ = &c;
        asd::lecture::motifs_absence(&p).await
    };
    "/bureau/assiduite/regler_assiduite" => regler_assiduite {
        annee: AnneeScolaireId, version: i64, reglages: asd::ReglagesAssiduite,
    } |p, c, d| asd::regler_assiduite(&p, &c, d.annee, d.version, &d.reglages);
    "/bureau/assiduite/declarer_jour_sans_cours" => declarer_jour_sans_cours {
        annee: AnneeScolaireId, demande: asd::DemandeJourSansCours,
    } |p, c, d| asd::declarer_jour_sans_cours(&p, &c, d.annee, &d.demande);
    "/bureau/assiduite/modifier_jour_sans_cours" => modifier_jour_sans_cours {
        jour: JourSansCoursId, version: i64, demande: asd::DemandeJourSansCours,
    } |p, c, d| asd::modifier_jour_sans_cours(&p, &c, d.jour, d.version, &d.demande);
    "/bureau/assiduite/retirer_jour_sans_cours" => retirer_jour_sans_cours {
        jour: JourSansCoursId, version: i64,
    } |p, c, d| asd::retirer_jour_sans_cours(&p, &c, d.jour, d.version);

    // --- Évaluation ---------------------------------------------------------------------
    "/bureau/evaluation/evaluations" => evaluations {
        classe: ClasseId, periode: Option<CalendrierPeriodeId>,
    } |p, c, d| ev::lecture::evaluations(&p, &c, d.classe, d.periode);
    "/bureau/evaluation/feuille_de_notes" => feuille_de_notes { evaluation: EvaluationId }
        |p, c, d| ev::lecture::feuille_de_notes(&p, &c, d.evaluation);
    "/bureau/evaluation/moyennes_provisoires" => moyennes_provisoires {
        classe: ClasseId, periode: CalendrierPeriodeId,
    } |p, c, d| ev::lecture::moyennes_provisoires(&p, &c, d.classe, d.periode);
    "/bureau/evaluation/ponderer" => ponderer { demande: ev::DemandePonderation }
        |p, c, d| ev::ponderer(&p, &c, &d.demande);
    "/bureau/evaluation/retirer_ponderation" => retirer_ponderation { ponderation: PonderationId }
        |p, c, d| ev::retirer_ponderation(&p, &c, d.ponderation);
    "/bureau/evaluation/creer_evaluation" => creer_evaluation { demande: ev::DemandeEvaluation }
        |p, c, d| ev::creer_evaluation(&p, &c, &d.demande);
    "/bureau/evaluation/modifier_evaluation" => modifier_evaluation {
        evaluation: EvaluationId, version: i64, modification: ev::ModificationEvaluation,
    } |p, c, d| ev::modifier_evaluation(&p, &c, d.evaluation, d.version, &d.modification);
    "/bureau/evaluation/supprimer_evaluation" => supprimer_evaluation {
        evaluation: EvaluationId, version: i64,
    } |p, c, d| ev::supprimer_evaluation(&p, &c, d.evaluation, d.version);
    "/bureau/evaluation/saisir_notes" => saisir_notes {
        evaluation: EvaluationId, lignes: Vec<ev::notes::LigneNote>,
    } |p, c, d| ev::notes::saisir_notes(&p, &c, d.evaluation, &d.lignes);
    "/bureau/evaluation/preparer_cloture" => preparer_cloture { periode: CalendrierPeriodeId }
        |p, c, d| ev::periodes::preparer_cloture(&p, &c, d.periode);
    "/bureau/evaluation/cloturer_periode" => cloturer_periode {
        periode: CalendrierPeriodeId, confirmer: bool,
    } |p, c, d| ev::periodes::cloturer_periode(&p, &c, d.periode, d.confirmer);
    "/bureau/evaluation/rouvrir_periode" => rouvrir_periode {
        periode: CalendrierPeriodeId, classe: ClasseId, motif: String,
    } |p, c, d| ev::periodes::rouvrir_periode(&p, &c, d.periode, d.classe, &d.motif);
    "/bureau/evaluation/fermer_reouverture" => fermer_reouverture { reouverture: ReouvertureId }
        |p, c, d| ev::periodes::fermer_reouverture(&p, &c, d.reouverture);
    "/bureau/evaluation/bulletins" => bulletins { classe: ClasseId, periode: CalendrierPeriodeId }
        |p, c, d| ev::bulletins::bulletins(&p, &c, d.classe, d.periode);
    "/bureau/evaluation/bulletin" => bulletin { bulletin: BulletinId }
        |p, c, d| ev::bulletins::bulletin(&p, &c, d.bulletin);
    "/bureau/evaluation/reouvertures" => reouvertures { periode: CalendrierPeriodeId }
        |p, c, d| ev::bulletins::reouvertures(&p, &c, d.periode);
    "/bureau/evaluation/apprecier_bulletin" => apprecier_bulletin {
        bulletin: BulletinId, version: i64, texte: String,
    } |p, c, d| ev::bulletins::apprecier_bulletin(&p, &c, d.bulletin, d.version, &d.texte);
    "/bureau/evaluation/apprecier_matiere" => apprecier_matiere {
        ligne: BulletinLigneId, version: i64, texte: String,
    } |p, c, d| ev::bulletins::apprecier_matiere(&p, &c, d.ligne, d.version, &d.texte);
    "/bureau/evaluation/accorder_distinction" => accorder_distinction {
        demande: ev::bulletins::DemandeDistinction,
    } |p, c, d| ev::bulletins::accorder_distinction(&p, &c, &d.demande);
    "/bureau/evaluation/retirer_distinction" => retirer_distinction { distinction: DistinctionId }
        |p, c, d| ev::bulletins::retirer_distinction(&p, &c, d.distinction);
    "/bureau/evaluation/preparer_decisions" => preparer_decisions { classe: ClasseId }
        |p, c, d| ev::decisions::preparer_decisions(&p, &c, d.classe);
    "/bureau/evaluation/decider" => decider { demande: ev::decisions::DemandeDecisions }
        |p, c, d| ev::decisions::decider(&p, &c, &d.demande);

    // --- Finances -----------------------------------------------------------------------
    "/bureau/finances/modes_acceptes" => modes_acceptes {} |p, c, d| fi::lecture::modes_acceptes(&p, &c);
    "/bureau/finances/types_de_frais" => types_de_frais {} |p, c, d| fi::lecture::types_de_frais(&p, &c);
    "/bureau/finances/tarifs" => tarifs { annee: AnneeScolaireId }
        |p, c, d| fi::lecture::tarifs(&p, &c, d.annee);
    "/bureau/finances/accepter_modes" => accepter_modes { codes: Vec<String> }
        |p, c, d| fi::accepter_modes(&p, &c, &d.codes);
    "/bureau/finances/declarer_type_frais" => declarer_type_frais { demande: fi::DemandeTypeFrais }
        |p, c, d| fi::declarer_type_frais(&p, &c, &d.demande);
    "/bureau/finances/retirer_type_frais" => retirer_type_frais { code: String }
        |p, c, d| fi::retirer_type_frais(&p, &c, &d.code);
    "/bureau/finances/poser_tarif" => poser_tarif { demande: fi::DemandeTarif }
        |p, c, d| fi::poser_tarif(&p, &c, &d.demande);
    "/bureau/finances/retirer_tarif" => retirer_tarif { tarif: TarifId, version: i64 }
        |p, c, d| fi::retirer_tarif(&p, &c, d.tarif, d.version);
    "/bureau/finances/proposer_echeancier" => proposer_echeancier { tarif: TarifId, modele: domaine::finances::Modele }
        |p, c, d| fi::proposer_echeancier(&p, &c, d.tarif, &d.modele);
    "/bureau/finances/poser_echeancier" => poser_echeancier {
        tarif: TarifId, version: i64, echeances: Vec<Echeance>,
    } |p, c, d| fi::poser_echeancier(&p, &c, d.tarif, d.version, &d.echeances);
    "/bureau/finances/compte" => compte { inscription: InscriptionId, le: Option<Date> }
        |p, c, d| fi::compte::compte(&p, &c, d.inscription, aujourd_hui(d.le));
    "/bureau/finances/frais_manquants" => frais_manquants { annee: AnneeScolaireId }
        |p, c, d| fi::compte::frais_manquants(&p, &c, d.annee);
    "/bureau/finances/fratries" => fratries { annee: AnneeScolaireId }
        |p, c, d| fi::compte::fratries(&p, &c, d.annee);
    "/bureau/finances/types_de_reduction" => types_de_reduction {}
        |p, c, d| fi::compte::types_de_reduction(&p, &c);
    "/bureau/finances/rattraper_frais" => rattraper_frais { annee: AnneeScolaireId }
        |p, c, d| fi::eleves::rattraper_frais(&p, &c, d.annee);
    "/bureau/finances/souscrire" => souscrire { demande: fi::eleves::DemandeSouscription }
        |p, c, d| fi::eleves::souscrire(&p, &c, &d.demande);
    "/bureau/finances/annuler_frais" => annuler_frais { frais: FraisId, version: i64, motif: String }
        |p, c, d| fi::eleves::annuler_frais(&p, &c, d.frais, d.version, &d.motif);
    "/bureau/finances/poser_echeancier_eleve" => poser_echeancier_eleve {
        frais: FraisId, version: i64, echeances: Vec<Echeance>,
    } |p, c, d| fi::eleves::poser_echeancier_eleve(&p, &c, d.frais, d.version, &d.echeances);
    "/bureau/finances/declarer_type_reduction" => declarer_type_reduction {
        demande: fi::eleves::DemandeTypeReduction,
    } |p, c, d| fi::eleves::declarer_type_reduction(&p, &c, &d.demande);
    "/bureau/finances/retirer_type_reduction" => retirer_type_reduction { code: String }
        |p, c, d| fi::eleves::retirer_type_reduction(&p, &c, &d.code);
    "/bureau/finances/accorder_reduction" => accorder_reduction {
        demande: fi::eleves::DemandeReduction,
    } |p, c, d| fi::eleves::accorder_reduction(&p, &c, &d.demande);
    "/bureau/finances/annuler_reduction" => annuler_reduction {
        reduction: ReductionId, version: i64, motif: String,
    } |p, c, d| fi::eleves::annuler_reduction(&p, &c, d.reduction, d.version, &d.motif);
    "/bureau/finances/encaisser" => encaisser { demande: fi::caisse::DemandePaiement }
        |p, c, d| fi::caisse::encaisser(&p, &c, &d.demande);
    "/bureau/finances/repartition_proposee" => repartition_proposee {
        inscriptions: Vec<InscriptionId>, montant: i64,
    } |p, c, d| fi::caisse::repartition_proposee(&p, &c, &d.inscriptions, d.montant);
    "/bureau/finances/annuler_paiement" => annuler_paiement {
        paiement: PaiementId, version: i64, motif: String,
    } |p, c, d| fi::caisse::annuler_paiement(&p, &c, d.paiement, d.version, &d.motif);
    "/bureau/finances/recu" => recu { paiement: PaiementId }
        |p, c, d| fi::caisse::recu(&p, &c, d.paiement);
    "/bureau/finances/imprimer_recu" => imprimer_recu { paiement: PaiementId }
        |p, c, d| fi::caisse::imprimer_recu(&p, &c, d.paiement);
    "/bureau/finances/paiements" => paiements { annee: AnneeScolaireId, du: Date, au: Date }
        |p, c, d| fi::caisse::paiements(&p, &c, d.annee, d.du, d.au);
    "/bureau/finances/caisse_du_jour" => caisse_du_jour { annee: AnneeScolaireId, jour: Option<Date> }
        |p, c, d| fi::caisse::caisse_du_jour(&p, &c, d.annee, aujourd_hui(d.jour));
    "/bureau/finances/arreter_caisse" => arreter_caisse {
        annee: AnneeScolaireId, jour: Date, especes_comptees: i64, commentaire: Option<String>,
    } |p, c, d| fi::caisse::arreter_caisse(
        &p, &c, d.annee, d.jour, d.especes_comptees, d.commentaire.as_deref(),
    );
    "/bureau/finances/valider_arrete" => valider_arrete { arrete: ArreteId, version: i64 }
        |p, c, d| fi::caisse::valider_arrete(&p, &c, d.arrete, d.version);
    "/bureau/finances/arretes" => arretes { annee: AnneeScolaireId }
        |p, c, d| fi::caisse::arretes(&p, &c, d.annee);
    "/bureau/finances/poser_politique" => poser_politique { demande: fi::impayes::DemandePolitique }
        |p, c, d| fi::impayes::poser_politique(&p, &c, &d.demande);
    "/bureau/finances/retirer_politique" => retirer_politique { politique: PolitiqueId, version: i64 }
        |p, c, d| fi::impayes::retirer_politique(&p, &c, d.politique, d.version);
    "/bureau/finances/politiques" => politiques { annee: AnneeScolaireId }
        |p, c, d| fi::impayes::politiques(&p, &c, d.annee);
    "/bureau/finances/accorder_derogation" => accorder_derogation {
        demande: fi::impayes::DemandeDerogation,
    } |p, c, d| fi::impayes::accorder_derogation(&p, &c, &d.demande);
    "/bureau/finances/retirer_derogation" => retirer_derogation {
        derogation: DerogationId, version: i64,
    } |p, c, d| fi::impayes::retirer_derogation(&p, &c, d.derogation, d.version);
    "/bureau/finances/derogations" => derogations { inscription: InscriptionId }
        |p, c, d| fi::impayes::derogations(&p, &c, d.inscription);
    "/bureau/finances/impayes" => impayes { annee: AnneeScolaireId, le: Option<Date> }
        |p, c, d| fi::impayes::impayes(&p, &c, d.annee, aujourd_hui(d.le));
    "/bureau/finances/delivrance_autorisee" => delivrance_autorisee {
        inscription: InscriptionId, le: Option<Date>,
    } |p, c, d| fi::impayes::delivrance_autorisee(&p, &c, d.inscription, aujourd_hui(d.le));

    // --- Messages -----------------------------------------------------------------------
    "/bureau/messages/boite" => boite {} |p, c, d| me::boites::boite_personnel(&p, &c);
    "/bureau/messages/lire" => lire_message { destinataire: DestinataireMessageId }
        |p, c, d| me::boites::lire_message_personnel(&p, &c, d.destinataire);
    "/bureau/messages/ecrire" => ecrire_message { message: me::ecriture::NouveauMessage }
        |p, c, d| me::ecriture::ecrire_message(&p, &c, &d.message);
    "/bureau/messages/apercu" => apercu_message { message: me::ecriture::NouveauMessage }
        |p, c, d| me::ecriture::apercu_message(&p, &c, &d.message);
    "/bureau/messages/annuler" => annuler_message { message: MessageId, version: i64 }
        |p, c, d| me::ecriture::annuler_message(&p, &c, d.message, d.version);
    "/bureau/messages/ecrits" => messages_ecrits { annee: AnneeScolaireId }
        |p, c, d| me::ecriture::messages_ecrits(&p, &c, d.annee);
    "/bureau/messages/suivi_envois" => suivi_envois { message: MessageId }
        |p, c, d| me::envois::suivi_envois(&p, &c, d.message);
    "/bureau/messages/credits" => credits {} |p, c, d| me::envois::credits(&p, &c);
    "/bureau/messages/canaux" => canaux {} |p, c, d| me::reglages::canaux(&p, &c);
    "/bureau/messages/regler_canal" => regler_canal { reglage: me::reglages::ReglageCanal }
        |p, c, d| me::reglages::regler_canal(&p, &c, &d.reglage);
    "/bureau/messages/silence" => silence {} |p, c, d| me::reglages::silence(&p, &c);
    "/bureau/messages/regler_silence" => regler_silence { silence: domaine::messages::Silence }
        |p, c, d| me::reglages::regler_silence(&p, &c, d.silence);
    "/bureau/messages/modeles" => modeles {} |p, c, d| me::reglages::modeles(&p, &c);
    "/bureau/messages/creer_modele" => creer_modele { fiche: me::reglages::FicheModele }
        |p, c, d| me::reglages::creer_modele(&p, &c, &d.fiche);
    "/bureau/messages/modifier_modele" => modifier_modele {
        modele: ModeleMessageId, version: i64, fiche: me::reglages::FicheModele,
    } |p, c, d| me::reglages::modifier_modele(&p, &c, d.modele, d.version, &d.fiche);
    "/bureau/messages/modifier_coordonnees" => modifier_coordonnees {
        tuteur: TuteurId, version: i64, coordonnees: me::reglages::Coordonnees,
    } |p, c, d| me::reglages::modifier_coordonnees(&p, &c, d.tuteur, d.version, &d.coordonnees);
    "/bureau/messages/propositions" => propositions {} |p, c, d| {
        let _ = (&p, &c);
        rien(me::regles::propositions())
    };
    "/bureau/messages/regles" => regles { annee: AnneeScolaireId }
        |p, c, d| me::regles::regles(&p, &c, d.annee);
    "/bureau/messages/regler_notification" => regler_notification {
        reglage: me::regles::ReglageNotification,
    } |p, c, d| me::regles::regler_notification(&p, &c, &d.reglage);
    "/bureau/messages/reconduire_regles" => reconduire_regles {
        de: AnneeScolaireId, vers: AnneeScolaireId,
    } |p, c, d| me::regles::reconduire_regles(&p, &c, d.de, d.vers);

    // --- Portail : demandes et comptes des familles -------------------------------------
    "/bureau/portail/demandes_recues" => demandes_recues { toutes: Option<bool> }
        |p, c, d| po::demandes::demandes_recues(&p, &c, d.toutes.unwrap_or(false));
    "/bureau/portail/prendre_en_charge" => prendre_en_charge { demande: DemandePortailId }
        |p, c, d| po::demandes::prendre_en_charge(&p, &c, d.demande);
    "/bureau/portail/traiter_demande" => traiter_demande {
        demande: DemandePortailId, decision: po::demandes::Decision,
    } |p, c, d| po::demandes::traiter_demande(&p, &c, d.demande, &d.decision);
    "/bureau/portail/rattachements" => rattachements {}
        |p, c, d| po::rattachement::rattachements(&p, &c);
    "/bureau/portail/rattacher_compte" => rattacher_compte {
        demande: po::rattachement::DemandeRattachement,
    } |p, c, d| po::rattachement::rattacher_compte(&p, &c, &d.demande);
    "/bureau/portail/detacher_compte" => detacher_compte { fiche: po::rattachement::FicheCompte }
        |p, c, d| po::rattachement::detacher_compte(&p, &c, d.fiche);
    "/bureau/portail/creer_compte" => creer_compte_portail {
        fiche: po::rattachement::FicheCompte, nom: String, prenom: String, identifiant: String,
    } |p, c, d| po::rattachement::creer_compte_portail_secours(
        &p, &c, d.fiche, &d.nom, &d.prenom, &d.identifiant,
    );

    // --- Scolarité ----------------------------------------------------------------------
    "/bureau/scolarite/inscriptions" => inscriptions {
        annee: AnneeScolaireId, classe: Option<ClasseId>, non_reparties: Option<bool>,
    } |p, c, d| sc::lecture::inscriptions(&p, &c, d.annee, match (d.classe, d.non_reparties) {
        (Some(k), _) => sc::lecture::Filtre::Classe(k),
        (None, Some(true)) => sc::lecture::Filtre::NonReparties,
        _ => sc::lecture::Filtre::Toutes,
    });
    "/bureau/scolarite/rechercher_eleves" => rechercher_eleves { texte: String }
        |p, c, d| sc::lecture::rechercher_eleves(&p, &c, &d.texte);
    "/bureau/scolarite/tuteurs" => tuteurs { texte: String }
        |p, c, d| sc::lecture::tuteurs(&p, &c, &d.texte);
    "/bureau/scolarite/tutelles" => tutelles { inscription: InscriptionId }
        |p, c, d| sc::lecture::tutelles(&p, &c, d.inscription);
    "/bureau/scolarite/inscrire" => inscrire { demande: sc::eleves::DemandeInscription }
        |p, c, d| sc::eleves::inscrire(&p, &c, &d.demande);
    "/bureau/scolarite/modifier_eleve" => modifier_eleve {
        eleve: EleveId, version: i64, etat_civil: sc::eleves::EtatCivil,
    } |p, c, d| sc::eleves::modifier_eleve(&p, &c, d.eleve, d.version, &d.etat_civil);
    "/bureau/scolarite/quitter" => quitter {
        inscription: InscriptionId, motif: StatutInscription, date_sortie: Option<Date>,
    } |p, c, d| sc::eleves::quitter(&p, &c, d.inscription, d.motif, d.date_sortie);
    // Transferts entre écoles (T7 TR1, D-044)
    "/bureau/scolarite/emettre_transfert" => emettre_transfert {
        demande: sc::transferts::DemandeExeat,
    } |p, c, d| sc::transferts::emettre_transfert(&p, &c, &d.demande);
    "/bureau/scolarite/annuler_transfert" => annuler_transfert {
        transfert: TransfertId, version: i64, motif: String,
    } |p, c, d| sc::transferts::annuler_transfert(&p, &c, d.transfert, d.version, &d.motif);
    "/bureau/scolarite/transferts" => transferts { annee: AnneeScolaireId }
        |p, c, d| sc::transferts::transferts(&p, &c, d.annee);
    "/bureau/scolarite/dossier_de_transfert" => dossier_de_transfert { transfert: TransfertId }
        |p, c, d| sc::transferts::dossier_de_transfert(&p, &c, d.transfert);
    "/bureau/scolarite/recevoir_transfert" => recevoir_transfert {
        demande: sc::transferts::DemandeReception,
    } |p, c, d| sc::transferts::recevoir_transfert(&p, &c, &d.demande);
    "/bureau/scolarite/transfert_recu" => transfert_recu { inscription: InscriptionId }
        |p, c, d| sc::transferts::recu_de(&p, &c, d.inscription);
    "/bureau/scolarite/recevoir_par_code" => recevoir_par_code {
        demande: crate::transferts::DemandeParCode,
    } |p, c, d| crate::transferts::recevoir_par_code(&p, &c, &d.demande);
    "/bureau/scolarite/dossier_de_fin_d_annee" => dossier_de_fin_d_annee {
        inscription: InscriptionId,
    } |p, c, d| sc::transferts::dossier_de_fin_d_annee(&p, &c, d.inscription);
    "/bureau/scolarite/recevoir_fin_d_annee" => recevoir_fin_d_annee {
        demande: sc::transferts::DemandeAdmission,
    } |p, c, d| sc::transferts::recevoir_fin_d_annee(&p, &c, &d.demande);
    "/bureau/scolarite/partis_sans_exeat" => partis_sans_exeat {
        annee: AnneeScolaireId, au: time::Date,
    } |p, c, d| sc::transferts::partis_sans_exeat(&p, &c, d.annee, d.au);
    "/bureau/examens/creer_session" => creer_session_examen {
        demande: ex::DemandeSession,
    } |p, c, d| ex::creer_session(&p, &c, &d.demande);
    "/bureau/examens/retirer_session" => retirer_session_examen {
        session: SessionExamenBlancId, version: i64,
    } |p, c, d| ex::retirer_session(&p, &c, d.session, d.version);
    "/bureau/examens/ajouter_epreuve" => ajouter_epreuve {
        session: SessionExamenBlancId, demande: ex::DemandeEpreuve,
    } |p, c, d| ex::ajouter_epreuve(&p, &c, d.session, &d.demande);
    "/bureau/examens/retirer_epreuve" => retirer_epreuve { epreuve: EpreuveExamenBlancId }
        |p, c, d| ex::retirer_epreuve(&p, &c, d.epreuve);
    "/bureau/examens/lancer_session" => lancer_session_examen {
        session: SessionExamenBlancId, version: i64,
    } |p, c, d| ex::lancer_session(&p, &c, d.session, d.version);
    "/bureau/examens/annuler_lancement" => annuler_lancement_examen {
        session: SessionExamenBlancId, version: i64,
    } |p, c, d| ex::annuler_lancement(&p, &c, d.session, d.version);
    "/bureau/examens/publier_session" => publier_session_examen {
        session: SessionExamenBlancId, version: i64,
    } |p, c, d| ex::publier_session(&p, &c, d.session, d.version);
    "/bureau/examens/rouvrir_session" => rouvrir_session_examen {
        session: SessionExamenBlancId, version: i64,
    } |p, c, d| ex::rouvrir_session(&p, &c, d.session, d.version);
    "/bureau/examens/sessions" => sessions_examen { annee: AnneeScolaireId }
        |p, c, d| ex::sessions(&p, &c, d.annee);
    "/bureau/examens/resultats" => resultats_examen {
        session: SessionExamenBlancId, historique: bool,
    } |p, c, d| ex::resultats(&p, &c, d.session, d.historique);
    "/bureau/examens/enregistrer_releves" => enregistrer_releves { demande: en::DemandeReleves }
        |p, c, d| en::enregistrer_releves(&p, &c, &d.demande);
    "/bureau/examens/corriger_releve" => corriger_releve {
        releve: ReleveExamenNationalId, version: i64, contenu: en::ContenuReleve,
    } |p, c, d| en::corriger_releve(&p, &c, d.releve, d.version, &d.contenu);
    "/bureau/examens/retirer_releve" => retirer_releve {
        releve: ReleveExamenNationalId, version: i64,
    } |p, c, d| en::retirer_releve(&p, &c, d.releve, d.version);
    "/bureau/examens/candidats" => candidats_examen { annee: AnneeScolaireId }
        |p, c, d| en::candidats(&p, &c, d.annee);
    "/bureau/examens/releves" => releves_examen { inscription: InscriptionId }
        |p, c, d| en::releves(&p, &c, d.inscription);
    "/bureau/emploi_du_temps/creer_grille" => creer_grille { demande: edt::DemandeGrille }
        |p, c, d| edt::creer_grille(&p, &c, &d.demande);
    "/bureau/emploi_du_temps/changer_cibles" => changer_cibles {
        grille: GrilleHoraireId, cibles: Vec<edt::CibleGrille>,
    } |p, c, d| edt::changer_cibles(&p, &c, d.grille, &d.cibles);
    "/bureau/emploi_du_temps/retirer_grille" => retirer_grille { grille: GrilleHoraireId }
        |p, c, d| edt::retirer_grille(&p, &c, d.grille);
    "/bureau/emploi_du_temps/ajouter_creneaux" => ajouter_creneaux {
        grille: GrilleHoraireId, creneaux: Vec<edt::DemandeCreneau>,
    } |p, c, d| edt::ajouter_creneaux(&p, &c, d.grille, &d.creneaux);
    "/bureau/emploi_du_temps/retirer_creneau" => retirer_creneau { creneau: CreneauId }
        |p, c, d| edt::retirer_creneau(&p, &c, d.creneau);
    "/bureau/emploi_du_temps/reconduire_grilles" => reconduire_grilles { annee: AnneeScolaireId }
        |p, c, d| edt::reconduire_grilles(&p, &c, d.annee);
    "/bureau/emploi_du_temps/grilles" => grilles_horaires { annee: AnneeScolaireId }
        |p, c, d| edt::lecture::grilles(&p, &c, d.annee);
    "/bureau/emploi_du_temps/creer_version" => creer_version_edt { demande: edt::DemandeVersion }
        |p, c, d| edt::creer_version(&p, &c, &d.demande);
    "/bureau/emploi_du_temps/modifier_version" => modifier_version_edt {
        id: VersionEmploiDuTempsId, version: i64, libelle: String, date_debut: Date,
    } |p, c, d| edt::modifier_version(&p, &c, d.id, d.version, &d.libelle, d.date_debut);
    "/bureau/emploi_du_temps/consulter_enseignants" => consulter_enseignants {
        id: VersionEmploiDuTempsId, version: i64, en_consultation: bool,
    } |p, c, d| edt::consulter_enseignants(&p, &c, d.id, d.version, d.en_consultation);
    "/bureau/emploi_du_temps/publier_version" => publier_version_edt {
        id: VersionEmploiDuTempsId, version: i64,
    } |p, c, d| edt::publier_version(&p, &c, d.id, d.version);
    "/bureau/emploi_du_temps/retirer_version" => retirer_version_edt {
        id: VersionEmploiDuTempsId, version: i64,
    } |p, c, d| edt::retirer_version(&p, &c, d.id, d.version);
    "/bureau/emploi_du_temps/versions" => versions_edt { annee: AnneeScolaireId }
        |p, c, d| edt::lecture::versions(&p, &c, d.annee);
    "/bureau/emploi_du_temps/version_a_la_date" => version_edt_a_la_date {
        annee: AnneeScolaireId, date: Date,
    } |p, c, d| edt::lecture::version_a_la_date(&p, &c, d.annee, d.date);
    "/bureau/emploi_du_temps/semaine" => semaine_edt {
        version: VersionEmploiDuTempsId, vue: edt::lecture::Vue,
    } |p, c, d| edt::lecture::semaine(&p, &c, d.version, d.vue);
    "/bureau/emploi_du_temps/conflits" => conflits_edt { version: VersionEmploiDuTempsId }
        |p, c, d| edt::seances::conflits(&p, &c, d.version);
    "/bureau/emploi_du_temps/placer_seance" => placer_seance {
        version: VersionEmploiDuTempsId, attribution: AttributionId, place: edt::seances::Place,
    } |p, c, d| edt::seances::placer_seance(&p, &c, d.version, d.attribution, &d.place);
    "/bureau/emploi_du_temps/deplacer_seance" => deplacer_seance {
        seance: SeanceId, place: edt::seances::Place,
    } |p, c, d| edt::seances::deplacer_seance(&p, &c, d.seance, &d.place);
    "/bureau/emploi_du_temps/retirer_seance" => retirer_seance { seance: SeanceId }
        |p, c, d| edt::seances::retirer_seance(&p, &c, d.seance);
    "/bureau/emploi_du_temps/verrouiller_seance" => verrouiller_seance {
        seance: SeanceId, verrouillee: bool,
    } |p, c, d| edt::seances::verrouiller_seance(&p, &c, d.seance, d.verrouillee);
    "/bureau/emploi_du_temps/declarer_indisponibilite" => declarer_indisponibilite {
        demande: edt::enseignants::DemandeIndisponibilite,
    } |p, c, d| edt::enseignants::declarer_indisponibilite(&p, &c, &d.demande);
    "/bureau/emploi_du_temps/retirer_indisponibilite" => retirer_indisponibilite {
        id: IndisponibiliteId,
    } |p, c, d| edt::enseignants::retirer_indisponibilite(&p, &c, d.id);
    "/bureau/emploi_du_temps/indisponibilites" => indisponibilites { annee: AnneeScolaireId }
        |p, c, d| edt::enseignants::indisponibilites(&p, &c, d.annee);
    "/bureau/emploi_du_temps/donner_avis" => donner_avis_edt {
        version: VersionEmploiDuTempsId, texte: String,
    } |p, c, d| edt::enseignants::donner_avis(&p, &c, d.version, &d.texte);
    "/bureau/emploi_du_temps/traiter_avis" => traiter_avis_edt {
        avis: AvisEnseignantId, retenu: bool, reponse: Option<String>,
    } |p, c, d| edt::enseignants::traiter_avis(&p, &c, d.avis, d.retenu, d.reponse.as_deref());
    "/bureau/emploi_du_temps/avis" => avis_edt { version: VersionEmploiDuTempsId }
        |p, c, d| edt::enseignants::avis(&p, &c, d.version);
    "/bureau/emploi_du_temps/generer" => generer_edt {
        id: VersionEmploiDuTempsId, version: i64,
    } |p, c, d| edt::generation::generer_version(&p, &c, d.id, d.version);
    "/bureau/emploi_du_temps/modifier_seance" => modifier_seance {
        demande: edt::jour::DemandeModification,
    } |p, c, d| edt::jour::modifier_seance(&p, &c, &d.demande);
    "/bureau/emploi_du_temps/retirer_modification" => retirer_modification_seance {
        id: ModificationSeanceId,
    } |p, c, d| edt::jour::retirer_modification(&p, &c, d.id);
    "/bureau/emploi_du_temps/jour" => emploi_du_temps_du_jour {
        annee: AnneeScolaireId, date: Date, vue: edt::lecture::Vue,
    } |p, c, d| edt::jour::emploi_du_temps_du_jour(&p, &c, d.annee, d.date, d.vue);
    "/bureau/emploi_du_temps/a_decider" => seances_a_decider {
        annee: AnneeScolaireId, date: Date,
    } |p, c, d| edt::jour::a_decider(&p, &c, d.annee, d.date);
    "/bureau/emploi_du_temps/seances_faites" => seances_faites {
        annee: AnneeScolaireId, du: Date, au: Date,
    } |p, c, d| edt::jour::seances_faites(&p, &c, d.annee, d.du, d.au);
    "/bureau/scolarite/changer_de_classe" => changer_de_classe {
        inscription: InscriptionId, classe: ClasseId, date: Option<Date>,
    } |p, c, d| sc::changement::changer_de_classe(
        &p, &c, d.inscription, d.classe, aujourd_hui(d.date),
    );
    "/bureau/scolarite/rechercher_doublons" => rechercher_doublons {}
        |p, c, d| sc::doublons::rechercher_doublons(&p, &c);
    "/bureau/scolarite/ecarter_doublon" => ecarter_doublon { doublon: DoublonId }
        |p, c, d| sc::doublons::ecarter_doublon(&p, &c, d.doublon);
    "/bureau/scolarite/fusionner_eleves" => fusionner_eleves { demande: sc::doublons::DemandeFusion }
        |p, c, d| sc::doublons::fusionner_eleves(&p, &c, &d.demande);
    "/bureau/scolarite/controler_import" => controler_import { demande: sc::import::DemandeImport }
        |p, c, d| sc::import::controler_import(&p, &c, &d.demande);
    "/bureau/scolarite/importer_eleves" => importer_eleves {
        demande: sc::import::DemandeImport, date_entree: Option<Date>,
    } |p, c, d| sc::import::importer_eleves(&p, &c, &d.demande, d.date_entree);
    "/bureau/importer_eleves" => importer_ecran { toutes: Option<bool> }
        |p, c, d| coeur::vues::importer::ecran_import(&p, &c, d.toutes.unwrap_or(false));
    "/bureau/importer_eleves/controler" => importer_controler {
        demande: sc::import::DemandeImport, vue: Option<coeur::vues::importer::VueImport>,
        le: Option<Date>,
    } |p, c, d| coeur::vues::importer::controler(
        &p, &c, &d.demande, &d.vue.unwrap_or_default(), aujourd_hui(d.le)
    );
    "/bureau/importer_eleves/enregistrer" => importer_enregistrer {
        demande: sc::import::DemandeImport, arrivee: Option<Date>,
    } |p, c, d| coeur::vues::importer::enregistrer(&p, &c, &d.demande, d.arrivee);
    "/bureau/importer_eleves/apercu_annulation" => importer_apercu_annulation {
        import: ImportListeId,
    } |p, c, d| coeur::vues::importer::apercu_annulation(&p, &c, d.import);
    "/bureau/importer_eleves/annuler" => importer_annuler {
        import: ImportListeId, toutes: Option<bool>,
    } |p, c, d| coeur::vues::importer::annuler(&p, &c, d.import, d.toutes.unwrap_or(false));
    "/bureau/reinscrire" => reinscrire_ecran { vue: Option<coeur::vues::reinscrire::VueReinscription> }
        |p, c, d| coeur::vues::reinscrire::ecran_reinscription(&p, &c, &d.vue.unwrap_or_default());
    "/bureau/reinscrire/apercu" => reinscrire_apercu {
        annee: AnneeScolaireId, choix: Vec<sc::reinscription::ChoixReinscription>, le: Option<Date>,
    } |p, c, d| coeur::vues::reinscrire::apercu(&p, &c, d.annee, &d.choix, aujourd_hui(d.le));
    "/bureau/reinscrire/confirmer" => reinscrire_confirmer {
        vue: coeur::vues::reinscrire::VueReinscription, annee: AnneeScolaireId,
        choix: Vec<sc::reinscription::ChoixReinscription>, arrivee: Option<Date>,
    } |p, c, d| coeur::vues::reinscrire::confirmer(&p, &c, &d.vue, d.annee, &d.choix, d.arrivee);
    "/bureau/reinscrire/annuler" => reinscrire_annuler {
        vue: coeur::vues::reinscrire::VueReinscription, annee: AnneeScolaireId,
        inscription: InscriptionId,
    } |p, c, d| coeur::vues::reinscrire::annuler(&p, &c, &d.vue, d.annee, d.inscription);
    "/bureau/scolarite/proposer_reinscriptions" => proposer_reinscriptions { annee: AnneeScolaireId }
        |p, c, d| sc::reinscription::proposer_reinscriptions(&p, &c, d.annee);
    "/bureau/scolarite/reinscrire" => reinscrire {
        annee: AnneeScolaireId, precedentes: Vec<InscriptionId>,
    } |p, c, d| sc::reinscription::reinscrire(&p, &c, d.annee, &d.precedentes);
    "/bureau/scolarite/placer" => placer { inscription: InscriptionId, classe: ClasseId }
        |p, c, d| sc::repartition::placer(&p, &c, d.inscription, d.classe);
    "/bureau/scolarite/placer_plusieurs" => placer_plusieurs {
        placements: Vec<(InscriptionId, ClasseId)>,
    } |p, c, d| sc::repartition::placer_plusieurs(&p, &c, &d.placements);
    "/bureau/scolarite/retirer_de_la_classe" => retirer_de_la_classe { inscription: InscriptionId }
        |p, c, d| sc::repartition::retirer_de_la_classe(&p, &c, d.inscription);
    "/bureau/scolarite/proposer_repartition" => proposer_repartition {
        demande: sc::repartition::DemandeProposition,
    } |p, c, d| sc::repartition::proposer_repartition(&p, &c, &d.demande);
    "/bureau/scolarite/effectifs" => effectifs { annee: AnneeScolaireId }
        |p, c, d| sc::repartition::effectifs(&p, &c, d.annee);
    "/bureau/scolarite/creer_tuteur" => creer_tuteur { fiche: sc::tuteurs::FicheTuteur }
        |p, c, d| sc::tuteurs::creer_tuteur(&p, &c, &d.fiche);
    "/bureau/scolarite/modifier_tuteur" => modifier_tuteur {
        tuteur: TuteurId, version: i64, fiche: sc::tuteurs::FicheTuteur,
    } |p, c, d| sc::tuteurs::modifier_tuteur(&p, &c, d.tuteur, d.version, &d.fiche);
    "/bureau/eleves/contact" => ajouter_contact {
        inscription: InscriptionId, tuteur: sc::guichet::TuteurSaisi,
    } |p, c, d| sc::guichet::ajouter_contact(&p, &c, d.inscription, &d.tuteur);
    "/bureau/scolarite/rattacher_tuteur" => rattacher_tuteur { demande: sc::tuteurs::DemandeTutelle }
        |p, c, d| sc::tuteurs::rattacher_tuteur(&p, &c, &d.demande);
    "/bureau/scolarite/designer_contact_principal" => designer_contact_principal {
        inscription: InscriptionId, tuteur: TuteurId,
    } |p, c, d| sc::tuteurs::designer_contact_principal(&p, &c, d.inscription, d.tuteur);
    "/bureau/scolarite/regler_acces_portail" => regler_acces_portail {
        inscription: InscriptionId, tuteur: TuteurId, acces: bool,
    } |p, c, d| sc::tuteurs::regler_acces_portail(&p, &c, d.inscription, d.tuteur, d.acces);
    "/bureau/scolarite/detacher_tuteur" => detacher_tuteur {
        inscription: InscriptionId, tuteur: TuteurId,
    } |p, c, d| sc::tuteurs::detacher_tuteur(&p, &c, d.inscription, d.tuteur);
}
