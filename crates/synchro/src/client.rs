//! Le serveur d'école parle au cloud (D-025, point 3) : monter ses données, descendre les
//! référentiels, et le jour venu se restaurer. Sans session de personne : la clé de liaison
//! suffit (T15).
//!
//! Une coupure en plein envoi ne perd rien : chaque lot est appliqué entier ou pas du tout,
//! et l'envoi suivant repart de ce que le cloud dit avoir reçu.

use std::time::Duration;

use coeur::Erreur;
use coeur::contexte;
use domaine::id::{AppareilId, EcoleId};
use reqwest::{RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use sqlx::PgPool;

use crate::http::{CorpsErreur, DemandeJeton, Etat, Fenetre, LIMITE_PAR_DEFAUT};
use crate::liaison::{self, Jeton};
use crate::reception::recopier_restauration;
use crate::restauration::{self, PageRestauration};
use crate::{
    Bilan, Depot, Paquet, Partenaire, Refus, Sens, appliquer, dernier_recu, noter_accuse,
    preparer_paquet,
};

/// Les codes que le cloud peut renvoyer et que l'école sait reconnaître.
const CODES_DU_CLOUD: &[&str] = &[
    "CLE_INCONNUE",
    "CLE_REVOQUEE",
    "JETON_INVALIDE",
    "AUTRE_ECOLE",
    "LIAISON_DEJA_ACTIVE",
    "LOT_DISCONTINU",
    "PAQUET_D_UN_AUTRE",
    "FICHIER_ALTERE",
    "FICHIER_INCONNU",
    "FORMAT_INCONNU",
    "CURSEUR_INVALIDE",
    "ECOLE_PAS_ENCORE_SYNCHRONISEE",
    "EXEAT_INCONNU",
    "TRANSFERT_ANNULE",
    "TRANSFERT_DEJA_RECU",
    "TRANSFERT_MEME_ECOLE",
];

/// Le bilan d'une restauration.
#[derive(Debug, Clone)]
pub struct Restauration {
    pub ecole: EcoleId,
    pub appareil: AppareilId,
    pub pages: u32,
    pub lignes: u32,
    pub refus: Vec<Refus>,
}

#[derive(Debug, Clone)]
pub struct ClientCloud {
    adresse: String,
    cle: String,
    http: reqwest::Client,
}

impl ClientCloud {
    pub fn nouveau(adresse: &str, cle: &str) -> Result<ClientCloud, Erreur> {
        // Le fournisseur cryptographique de TLS : `ring`, déjà là pour SQLx (D-025, point 3).
        // Rustls le marque déprécié (pas d'échange post-quantique) au profit d'aws-lc-rs, qui
        // demande un compilateur C et CMake sur chaque serveur d'école.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(Erreur::technique)?;
        Ok(ClientCloud {
            adresse: adresse.trim().trim_end_matches('/').to_owned(),
            cle: cle.trim().to_owned(),
            http,
        })
    }

    /// Le client de la liaison enregistrée dans ce serveur d'école.
    pub async fn de_la_liaison(pool: &PgPool) -> Result<ClientCloud, Erreur> {
        let (adresse, cle) = liaison::liaison_locale(pool).await?;
        ClientCloud::nouveau(&adresse, &cle)
    }

    fn url(&self, chemin: &str) -> String {
        format!("{}{chemin}", self.adresse)
    }

    async fn appel<T: DeserializeOwned>(&self, requete: RequestBuilder) -> Result<T, Erreur> {
        let reponse = requete.send().await.map_err(Erreur::technique)?;
        let statut = reponse.status();
        if statut.is_success() {
            return reponse.json().await.map_err(Erreur::technique);
        }
        let corps: Option<CorpsErreur> = reponse.json().await.ok();
        Err(match corps {
            Some(c) if statut != StatusCode::INTERNAL_SERVER_ERROR => {
                match CODES_DU_CLOUD.iter().find(|k| **k == c.code) {
                    Some(code) => Erreur::metier(code, c.message),
                    None => Erreur::metier("REFUS_DU_CLOUD", c.message),
                }
            }
            _ => Erreur::technique(std::io::Error::other(format!(
                "le cloud a répondu {statut}"
            ))),
        })
    }

    async fn jeton(&self) -> Result<String, Erreur> {
        let j: Jeton = self
            .appel(self.http.post(self.url("/sync/jeton")).json(&DemandeJeton {
                cle: self.cle.clone(),
            }))
            .await?;
        Ok(j.jeton)
    }

    /// Le dossier d'un exeat d'une autre école, par son code et le nom de l'élève (TR2a).
    pub async fn dossier_de_transfert(
        &self,
        code: &str,
        nom: &str,
    ) -> Result<coeur::scolarite::transferts::DossierTransfert, Erreur> {
        let jeton = self.jeton().await?;
        self.appel(
            self.http
                .post(self.url("/sync/dossier_transfert"))
                .bearer_auth(&jeton)
                .json(&crate::http::DemandeDossier {
                    code: code.to_owned(),
                    nom: nom.to_owned(),
                }),
        )
        .await
    }

    /// Où en est le cloud pour `ecole`. La clé d'une autre école est refusée : son état n'est
    /// pas le nôtre, et rien ne doit partir (le cloud refuserait aussi le dépôt).
    async fn etat(&self, jeton: &str, ecole: EcoleId) -> Result<Etat, Erreur> {
        let etat: Etat = self
            .appel(self.http.get(self.url("/sync/etat")).bearer_auth(jeton))
            .await?;
        if etat.ecole.is_some_and(|e| e != ecole.0) {
            return Err(Erreur::metier(
                "AUTRE_ECOLE",
                "Cette clé appartient à une autre école : rien n'est envoyé.",
            ));
        }
        Ok(etat)
    }

    /// Le cloud répond, connaît la clé, et elle n'est pas à une autre école. N'écrit rien ici.
    pub async fn verifier(&self, ecole: EcoleId) -> Result<(), Erreur> {
        let jeton = self.jeton().await?;
        self.etat(&jeton, ecole).await.map(|_| ())
    }

    /// Envoie au cloud tout ce qu'il n'a pas encore, par lots.
    pub async fn monter(&self, pool: &PgPool, limite: i64) -> Result<Bilan, Erreur> {
        let (ecole, _) = contexte::installation(&mut *pool.acquire().await?).await?;
        let jeton = self.jeton().await?;
        let mut depuis = self.etat(&jeton, ecole).await?.dernier_recu;
        let mut bilan = Bilan::default();
        loop {
            let paquet = preparer_paquet(pool, ecole.0, Sens::Montant, depuis, limite).await?;
            if paquet.vide() {
                return Ok(bilan);
            }
            let depot: Depot = self
                .appel(
                    self.http
                        .post(self.url("/sync/versement"))
                        .bearer_auth(&jeton)
                        .json(&paquet),
                )
                .await?;
            noter_accuse(pool, Partenaire::Cloud, depot.dernier_recu).await?;
            depuis = depot.dernier_recu;
            bilan.lots += 1;
            bilan.rapport.cumuler(depot.rapport);
        }
    }

    /// Reçoit du cloud les référentiels qui ont changé, par lots.
    pub async fn descendre(&self, pool: &PgPool, limite: i64) -> Result<Bilan, Erreur> {
        let jeton = self.jeton().await?;
        let mut bilan = Bilan::default();
        loop {
            let depuis = dernier_recu(pool, Partenaire::Cloud).await?;
            let paquet: Paquet = self
                .appel(
                    self.http
                        .get(self.url("/sync/modifications"))
                        .bearer_auth(&jeton)
                        .query(&Fenetre {
                            depuis,
                            limite: Some(limite),
                        }),
                )
                .await?;
            if paquet.vide() {
                return Ok(bilan);
            }
            bilan.lots += 1;
            bilan
                .rapport
                .cumuler(appliquer(pool, Partenaire::Cloud, &paquet).await?);
        }
    }

    /// Monter, puis descendre.
    pub async fn synchroniser(&self, pool: &PgPool) -> Result<(Bilan, Bilan), Erreur> {
        // Les messages automatiques naissent avant chaque montée (D-039) ; une passe en échec
        // n'empêche pas de synchroniser.
        if let Err(e) =
            coeur::messages::automatiques::passe_des_messages(pool, time::OffsetDateTime::now_utc())
                .await
        {
            tracing::warn!(erreur = %e, "passe des messages automatiques");
        }
        if let Err(e) = coeur::messages::envois::clore_les_messages(pool).await {
            tracing::warn!(erreur = %e, "clôture des messages");
        }
        let montee = self.monter(pool, LIMITE_PAR_DEFAUT).await?;
        let descente = self.descendre(pool, LIMITE_PAR_DEFAUT).await?;
        Ok((montee, descente))
    }

    /// Restaure, sur une machine neuve (base migrée, aucune école installée), l'école de la
    /// clé : ses lignes, puis l'installation, puis les référentiels. Une restauration coupée se
    /// relance : les lignes déjà là sont reconnues et ignorées.
    pub async fn restaurer(&self, pool: &PgPool, limite: i64) -> Result<Restauration, Erreur> {
        restauration::verifier_vierge(pool).await?;
        coeur::referentiels::charger_si_vide(&mut *pool.acquire().await?).await?;
        let jeton = self.jeton().await?;
        let mut curseur: Option<restauration::Curseur> = None;
        let mut pages = 0;
        let mut lignes = 0;
        let mut refus = Vec::new();
        let (ecole, dernier_recu_cloud) = loop {
            let mut requete = self
                .http
                .get(self.url("/sync/restauration"))
                .bearer_auth(&jeton)
                .query(&[("limite", limite.to_string())]);
            if let Some(c) = &curseur {
                requete =
                    requete.query(&[("table", c.table.clone()), ("apres", c.apres.to_string())]);
            }
            let page: PageRestauration = self.appel(requete).await?;
            let Some(ecole) = page.ecole else {
                return Err(Erreur::metier(
                    "RIEN_A_RESTAURER",
                    "Cette clé n'a encore rien déposé au cloud : il n'y a rien à restaurer.",
                ));
            };
            let ecole = EcoleId(ecole);
            let mut tx = pool.begin().await?;
            let r = recopier_restauration(&mut tx, ecole, &page.lignes).await?;
            tx.commit().await?;
            pages += 1;
            lignes += r.creees + r.remplacees + r.ignorees + r.tracees;
            refus.extend(r.refus);
            curseur = page.suite;
            if curseur.is_none() {
                break (ecole, page.dernier_recu);
            }
        };
        let mut tx = pool.begin().await?;
        let appareil =
            restauration::installer_restauree(&mut tx, ecole, dernier_recu_cloud).await?;
        liaison::enregistrer_liaison(&mut tx, &self.adresse, &self.cle, None).await?;
        tx.commit().await?;
        // Rien de restauré ne repart : le cloud l'a déjà.
        noter_accuse(pool, Partenaire::Cloud, dernier_recu_cloud).await?;
        self.descendre(pool, LIMITE_PAR_DEFAUT).await?;
        Ok(Restauration {
            ecole,
            appareil,
            pages,
            lignes,
            refus,
        })
    }
}
