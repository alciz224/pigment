//! Appliquer un paquet reçu (section 11 de la référence, D37, D38, D39 ; D-024).
//!
//! **Recevoir = recopier** (D-024, point 4) : la transaction passe en mode « réplique » ; les
//! déclencheurs métier, ceux des colonnes communes et du journal, et les clés étrangères ne
//! jouent pas. La ligne est écrite telle que l'émetteur, seul écrivain, l'a (même version,
//! mêmes dates). Restent les contraintes de la ligne elle-même (CHECK, unicités, exclusions).
//!
//! Le paquet entier passe dans une seule transaction, avec l'avancée de `etat_synchro` : un
//! lot à moitié appliqué n'existe pas, et un lot renvoyé ne change rien.

use std::collections::BTreeSet;

use domaine::synchro::{Issue, decider};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::catalogue::{Catalogue, circule};
use domaine::id::EcoleId;

use crate::{Ligne, Paquet, Partenaire, Sens};

/// Une ligne qui n'est pas passée.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Refus {
    pub table: String,
    pub id: Uuid,
    pub motif: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Rapport {
    pub creees: u32,
    pub remplacees: u32,
    pub ignorees: u32,
    /// Écrites par-dessus une copie divergente, l'ancienne gardée dans `conflit_sync`.
    pub tracees: u32,
    /// Bloquées par une unicité, puis passées quand un lot suivant a levé l'obstacle.
    pub levees: u32,
    pub refus: Vec<Refus>,
    /// Rattachements de comptes traités après la réception (P1, D-034) : au cloud, réponses
    /// écrites ; à l'école, réponses appliquées.
    #[serde(default)]
    pub rattachements: u32,
}

impl Rapport {
    pub(crate) fn cumuler(&mut self, r: Rapport) {
        self.creees += r.creees;
        self.remplacees += r.remplacees;
        self.ignorees += r.ignorees;
        self.tracees += r.tracees;
        self.levees += r.levees;
        self.refus.extend(r.refus);
        self.rattachements += r.rattachements;
    }
}

/// Le dernier numéro du journal de `partenaire` déjà appliqué ici (zéro au début).
pub async fn dernier_recu(pool: &PgPool, partenaire: Partenaire) -> Result<i64, coeur::Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT dernier_recu FROM etat_synchro WHERE partenaire_id = $1 AND deleted_at IS NULL",
        partenaire.id()
    )
    .fetch_optional(pool)
    .await?
    .unwrap_or(0))
}

/// Note ce que `partenaire` dit avoir reçu d'ici (sa réponse, ou l'accusé d'un fichier).
/// Ne recule jamais.
pub async fn noter_accuse(
    pool: &PgPool,
    partenaire: Partenaire,
    accuse: i64,
) -> Result<(), coeur::Erreur> {
    sqlx::query!(
        "INSERT INTO etat_synchro (id, partenaire_id, dernier_accuse, accuse_le)
         VALUES ($1, $2, $3, now())
         ON CONFLICT (partenaire_id) WHERE deleted_at IS NULL
         DO UPDATE SET dernier_accuse = greatest(etat_synchro.dernier_accuse, EXCLUDED.dernier_accuse),
                       accuse_le = now(), updated_at = now()",
        Uuid::now_v7(),
        partenaire.id(),
        accuse
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Ce que `partenaire` a confirmé avoir reçu d'ici (zéro au début).
pub async fn dernier_accuse(pool: &PgPool, partenaire: Partenaire) -> Result<i64, coeur::Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT dernier_accuse FROM etat_synchro WHERE partenaire_id = $1 AND deleted_at IS NULL",
        partenaire.id()
    )
    .fetch_optional(pool)
    .await?
    .unwrap_or(0))
}

/// Ce qu'une ligne reçue doit respecter : le sens où sa table circule, et l'école à qui elle
/// doit être (D39). Les conflits sont tracés au nom du partenaire.
#[derive(Debug, Clone, Copy)]
struct Regle<'a> {
    partenaire: Partenaire,
    sens: Sens,
    proprietaire: Option<EcoleId>,
    /// Ce que le paquet rattache à l'école qui l'envoie (voir `Annonces`).
    annonces: Option<&'a Annonces>,
}

impl Regle<'_> {
    fn de(partenaire: Partenaire) -> Regle<'static> {
        Regle {
            partenaire,
            sens: partenaire.sens(),
            proprietaire: match partenaire {
                Partenaire::Ecole(e) => Some(e),
                Partenaire::Cloud => None,
            },
            annonces: None,
        }
    }
}

/// Les élèves et les comptes qu'un paquet d'école rattache à elle-même (une inscription, une
/// affectation chez elle) : un élève transféré, inscrit puis corrigé dans le même lot, passe
/// avant son inscription (les parents d'abord).
#[derive(Debug, Default)]
struct Annonces {
    eleves: BTreeSet<Uuid>,
    comptes: BTreeSet<Uuid>,
    /// Les exeats reçus chez elle dans ce paquet (`transfert_recu.transfert_id`) et les
    /// inscriptions d'origine des admissions reçues (`admission_recue.inscription_origine_id`) :
    /// ce par quoi un élève d'une autre école est légitimement arrivé chez elle.
    transferts: Vec<Uuid>,
    origines: Vec<Uuid>,
}

impl Annonces {
    fn du_paquet(paquet: &Paquet, ecole: EcoleId) -> Annonces {
        let mut a = Annonces::default();
        let ecole = ecole.0.to_string();
        for l in &paquet.lignes {
            let chez_elle = l.colonnes.get("ecole_id").and_then(|v| v.as_str()) == Some(&ecole);
            let cle = |c: &str| {
                l.colonnes
                    .get(c)
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.parse::<Uuid>().ok())
            };
            match l.table.as_str() {
                "inscription" if chez_elle => a.eleves.extend(cle("eleve_id")),
                "affectation" if chez_elle => a.comptes.extend(cle("utilisateur_id")),
                "transfert_recu" if chez_elle => a.transferts.extend(cle("transfert_id")),
                "admission_recue" if chez_elle => a.origines.extend(cle("inscription_origine_id")),
                _ => {}
            }
        }
        a
    }
}

/// F3 (relecture de sécurité, D-054) : une fiche globale déjà connue ici — un élève, un
/// compte — n'est réécrite par une école que si elle est à elle : l'élève y a une inscription,
/// le compte une affectation (ici ou dans le même paquet). Sinon une école pourrait renommer
/// l'élève d'une autre, ou changer le mot de passe du compte d'un parent créé au cloud.
///
/// Relance de F3 (D-055) : l'inscription ou l'affectation ne suffit pas, car l'école peut la
/// fabriquer et la glisser dans son paquet. L'élève doit aussi lui être connu
/// (`eleve_connu`) ; une affectation ne se crée que vers un compte connu (`compte_connu`).
async fn a_l_ecole(
    tx: &mut PgConnection,
    regle: Regle<'_>,
    table: &str,
    id: Uuid,
) -> Result<bool, coeur::Erreur> {
    let Partenaire::Ecole(ecole) = regle.partenaire else {
        return Ok(true);
    };
    let annonce = |a: &Annonces| match table {
        "eleve" => a.eleves.contains(&id),
        "utilisateur" => a.comptes.contains(&id),
        _ => false,
    };
    let annoncee = regle.annonces.is_some_and(annonce);
    Ok(match table {
        "eleve" => {
            let inscrit = annoncee
                || sqlx::query_scalar!(
                    // Une fiche réunie à une autre n'a plus d'inscription (D-112) : elle reste à
                    // l'école qui l'a fait naître, tant qu'aucune autre n'y a inscrit l'élève.
                    r#"SELECT (EXISTS (SELECT 1 FROM inscription
                                        WHERE eleve_id = $1 AND ecole_id = $2)
                           OR (EXISTS (SELECT 1 FROM origine_fiche
                                        WHERE table_nom = 'eleve' AND ligne_id = $1
                                          AND ecole_id = $2 AND deleted_at IS NULL)
                               AND NOT EXISTS (SELECT 1 FROM inscription
                                                WHERE eleve_id = $1 AND ecole_id <> $2))) AS "a!""#,
                    id,
                    ecole.0
                )
                .fetch_one(&mut *tx)
                .await?;
            inscrit && eleve_connu(tx, regle, ecole, id).await?
        }
        "utilisateur" => {
            let affecte = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM affectation
                               WHERE utilisateur_id = $1 AND ecole_id = $2) AS "a!""#,
                id,
                ecole.0
            )
            .fetch_one(&mut *tx)
            .await?;
            affecte
                || (annoncee && compte_connu(tx, ecole, id).await?)
                || ouvert_par(tx, ecole, id).await?
        }
        _ => true,
    })
}

/// Un compte de famille que cette école a ouvert (D84) : aucune affectation ne le lui rattache.
/// Elle y remet les codes, sauf s'il est devenu celui d'une personne qui travaille ailleurs :
/// une école n'ouvre pas l'application d'une autre.
async fn ouvert_par(
    tx: &mut PgConnection,
    ecole: EcoleId,
    compte: Uuid,
) -> Result<bool, coeur::Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT (EXISTS (SELECT 1 FROM origine_fiche
                            WHERE table_nom = 'utilisateur' AND ligne_id = $1 AND ecole_id = $2
                              AND deleted_at IS NULL)
               AND NOT EXISTS (SELECT 1 FROM affectation
                                WHERE utilisateur_id = $1 AND ecole_id <> $2
                                  AND deleted_at IS NULL)) AS "a!""#,
        compte,
        ecole.0
    )
    .fetch_one(&mut *tx)
    .await?)
}

/// Ce qu'une copie de compte venue d'une école change à celui du cloud.
enum CompteRecu {
    /// Rien : la copie est en retard sur ce que la personne a fait en ligne.
    Rien,
    /// Un nom ou un identifiant corrigé ; ce qui ouvre le compte reste celui d'ici.
    SansSesSecrets(serde_json::Value),
    /// Un code remis à l'école : il passe devant ce qui était gardé ici.
    NouveauCode,
    Ordinaire,
}

/// T19 de la référence (B52, D-113) : un compte a deux mains. L'école y remet les codes ; la
/// personne choisit son mot de passe au cloud, et l'école n'en sait rien. Une copie qui porte
/// encore un code déjà servi ne rend pas ce code valable et n'efface pas le mot de passe ; un code
/// neuf, lui, l'emporte toujours. Un contact vérifié : le compte est à la personne seule.
async fn compte_recu(
    tx: &mut PgConnection,
    id: Uuid,
    recue: &serde_json::Map<String, serde_json::Value>,
    locale: &serde_json::Value,
) -> Result<CompteRecu, coeur::Erreur> {
    const SECRETS: [&str; 2] = ["mot_de_passe_hash", "code_activation_hash"];
    let vrai = |c: &str| locale.get(c).and_then(|v| v.as_bool()) == Some(true);
    if vrai("telephone_verifie") || vrai("email_verifie") {
        return Ok(CompteRecu::Rien);
    }
    let Some(code) = recue.get("code_activation_hash").and_then(|v| v.as_str()) else {
        return Ok(CompteRecu::Ordinaire);
    };
    if locale.get("code_activation_hash").and_then(|v| v.as_str()) == Some(code) {
        return Ok(CompteRecu::Ordinaire);
    }
    if !coeur::portail::comptes::code_perime(tx, id, code).await? {
        return Ok(CompteRecu::NouveauCode);
    }
    let tenue = |k: &str| {
        SECRETS.contains(&k)
            || matches!(
                k,
                "version" | "modifie_par" | "appareil_id" | "created_at" | "updated_at"
            )
    };
    if recue
        .iter()
        .filter(|(k, _)| !tenue(k))
        .all(|(k, v)| locale.get(k).is_none_or(|lv| lv == v))
    {
        return Ok(CompteRecu::Rien);
    }
    let mut garde = recue.clone();
    for s in SECRETS {
        if let Some(v) = locale.get(s) {
            garde.insert(s.to_owned(), v.clone());
        }
    }
    Ok(CompteRecu::SansSesSecrets(garde.into()))
}

/// La fiche d'un élève est commune, son compte aussi (D35). L'école d'accueil d'un transfert ne
/// connaît pas le compte que l'ancienne y a rattaché : sa copie vide ne le retire pas. Seule une
/// école qui l'avait rattaché le détache. Rend la copie complétée, s'il y a lieu.
async fn avec_son_compte(
    tx: &mut PgConnection,
    ecole: EcoleId,
    eleve: Uuid,
    recue: &serde_json::Map<String, serde_json::Value>,
    locale: &serde_json::Value,
) -> Result<Option<serde_json::Value>, coeur::Erreur> {
    let compte = |v: Option<&serde_json::Value>| {
        v.and_then(|v| v.as_str())
            .and_then(|v| v.parse::<Uuid>().ok())
    };
    let Some(ici) = compte(locale.get("utilisateur_id")) else {
        return Ok(None);
    };
    if compte(recue.get("utilisateur_id")).is_some()
        || sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM rattachement_compte
                               WHERE eleve_id = $1 AND ecole_id = $2
                                 AND utilisateur_id = $3) AS "a!""#,
            eleve,
            ecole.0,
            ici
        )
        .fetch_one(&mut *tx)
        .await?
    {
        return Ok(None);
    }
    let mut complete = recue.clone();
    complete.insert("utilisateur_id".to_owned(), ici.to_string().into());
    Ok(Some(complete.into()))
}

/// Un élève inscrit aujourd'hui dans une autre école que celle-ci.
async fn inscrit_ailleurs(
    tx: &mut PgConnection,
    ecole: EcoleId,
    eleve: Uuid,
) -> Result<bool, coeur::Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM inscription
                           WHERE eleve_id = $1 AND ecole_id <> $2 AND deleted_at IS NULL) AS "a!""#,
        eleve,
        ecole.0
    )
    .fetch_one(&mut *tx)
    .await?)
}

/// Un élève que cette école connaît : elle a fait naître sa fiche, ou il n'est inscrit
/// dans aucune autre école, ou il lui est arrivé par un exeat ou une admission (déjà reçus
/// ou dans ce paquet) dont l'origine est bien une inscription de cet élève.
async fn eleve_connu(
    tx: &mut PgConnection,
    regle: Regle<'_>,
    ecole: EcoleId,
    eleve: Uuid,
) -> Result<bool, coeur::Erreur> {
    let (transferts, origines) = regle.annonces.map_or((&[][..], &[][..]), |a| {
        (a.transferts.as_slice(), a.origines.as_slice())
    });
    Ok(sqlx::query_scalar!(
        r#"SELECT (
              EXISTS (SELECT 1 FROM origine_fiche
                       WHERE table_nom = 'eleve' AND ligne_id = $1 AND ecole_id = $2
                         AND deleted_at IS NULL)
           OR NOT EXISTS (SELECT 1 FROM inscription WHERE eleve_id = $1 AND ecole_id <> $2)
           OR EXISTS (SELECT 1 FROM transfert t JOIN inscription i ON i.id = t.inscription_id
                       WHERE i.eleve_id = $1
                         AND (t.id = ANY($3)
                              OR t.id IN (SELECT transfert_id FROM transfert_recu
                                           WHERE ecole_id = $2 AND deleted_at IS NULL)))
           OR EXISTS (SELECT 1 FROM inscription i
                       WHERE i.eleve_id = $1 AND i.ecole_id <> $2
                         AND (i.id = ANY($4)
                              OR i.id IN (SELECT inscription_origine_id FROM admission_recue
                                           WHERE ecole_id = $2 AND deleted_at IS NULL)))
           ) AS "connu!""#,
        eleve,
        ecole.0,
        transferts,
        origines
    )
    .fetch_one(&mut *tx)
    .await?)
}

/// Un compte que cette école connaît, vers qui elle peut créer une affectation : il y est
/// déjà affecté, il y est rattaché comme parent (confirmé), elle a fait naître sa fiche,
/// ou il n'existe pas ici.
async fn compte_connu(
    tx: &mut PgConnection,
    ecole: EcoleId,
    compte: Uuid,
) -> Result<bool, coeur::Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT (
              NOT EXISTS (SELECT 1 FROM utilisateur WHERE id = $1)
           OR EXISTS (SELECT 1 FROM affectation WHERE utilisateur_id = $1 AND ecole_id = $2)
           OR EXISTS (SELECT 1 FROM confirmation_rattachement
                       WHERE utilisateur_id = $1 AND ecole_id = $2 AND resultat = 'confirme'
                         AND deleted_at IS NULL)
           OR EXISTS (SELECT 1 FROM origine_fiche
                       WHERE table_nom = 'utilisateur' AND ligne_id = $1 AND ecole_id = $2
                         AND deleted_at IS NULL)
           ) AS "connu!""#,
        compte,
        ecole.0
    )
    .fetch_one(&mut *tx)
    .await?)
}

/// Recopie, dans une base vierge, les lignes d'une école rendues par le cloud (Y2,
/// restauration) : les tables qui montent, et seulement les lignes de cette école.
pub(crate) async fn recopier_restauration(
    cx: &mut PgConnection,
    ecole: EcoleId,
    lignes: &[Ligne],
) -> Result<Rapport, coeur::Erreur> {
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *cx)
        .await?;
    let catalogue = Catalogue::lire(cx).await?;
    let regle = Regle {
        partenaire: Partenaire::Cloud,
        sens: Sens::Montant,
        proprietaire: Some(ecole),
        annonces: None,
    };
    let mut rapport = Rapport::default();
    for l in lignes {
        match recopier(cx, &catalogue, regle, l).await? {
            Sort::Creee => rapport.creees += 1,
            Sort::Remplacee => rapport.remplacees += 1,
            Sort::Tracee => rapport.tracees += 1,
            Sort::Ignoree => rapport.ignorees += 1,
            Sort::Refusee { motif, message, .. } => rapport.refus.push(Refus {
                table: l.table.clone(),
                id: l.id,
                motif: motif.to_owned(),
                message,
            }),
        }
    }
    sqlx::query("SET LOCAL session_replication_role = origin")
        .execute(&mut *cx)
        .await?;
    Ok(rapport)
}

/// Ce qu'il advient d'une ligne.
enum Sort {
    Creee,
    Remplacee,
    Tracee,
    Ignoree,
    /// Refus, avec le motif et le statut du conflit tracé.
    Refusee {
        motif: &'static str,
        statut: &'static str,
        message: String,
    },
}

/// Recopie le paquet de `partenaire`. Refuse le paquet entier s'il ne vient pas de lui, n'est
/// pas dans son sens, ou laisse un trou après ce qui a déjà été reçu.
pub async fn appliquer(
    pool: &PgPool,
    partenaire: Partenaire,
    paquet: &Paquet,
) -> Result<Rapport, coeur::Erreur> {
    if paquet.emetteur != partenaire.id() || paquet.sens != partenaire.sens() {
        return Err(coeur::Erreur::metier(
            "PAQUET_D_UN_AUTRE",
            "Ce paquet ne vient pas de ce partenaire, ou pas dans ce sens.",
        ));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await?;
    // L'état du partenaire, verrouillé : deux réceptions du même partenaire passent l'une
    // après l'autre.
    sqlx::query!(
        "INSERT INTO etat_synchro (id, partenaire_id) VALUES ($1, $2)
         ON CONFLICT (partenaire_id) WHERE deleted_at IS NULL DO NOTHING",
        Uuid::now_v7(),
        partenaire.id()
    )
    .execute(&mut *tx)
    .await?;
    let deja = sqlx::query_scalar!(
        "SELECT dernier_recu FROM etat_synchro WHERE partenaire_id = $1 AND deleted_at IS NULL
           FOR UPDATE",
        partenaire.id()
    )
    .fetch_one(&mut *tx)
    .await?;
    if paquet.depuis > deja {
        return Err(coeur::Erreur::metier(
            "LOT_DISCONTINU",
            format!(
                "Ce lot commence après le numéro {} alors que la réception en est au numéro {deja} : il manque un lot.",
                paquet.depuis
            ),
        ));
    }
    let catalogue = Catalogue::lire(&mut tx).await?;
    let annonces = match partenaire {
        Partenaire::Ecole(e) => Annonces::du_paquet(paquet, e),
        Partenaire::Cloud => Annonces::default(),
    };
    let mut regle = Regle::de(partenaire);
    regle.annonces = Some(&annonces);
    if partenaire == Partenaire::Cloud {
        // À l'école : une ligne d'école écrite au cloud doit être la sienne (D-034).
        regle.proprietaire = ecole_installee(&mut tx).await?;
    }
    let mut rapport = Rapport::default();

    // Les unicités bloquées par un lot précédent : réessayées d'abord, puis à la fin du lot
    // (l'obstacle a pu partir dans ce lot-ci).
    let mut deja_vues = BTreeSet::new();
    for l in &paquet.lignes {
        if !deja_vues.insert((l.table.as_str(), l.id)) {
            continue;
        }
        let sort = recopier(&mut tx, &catalogue, regle, l).await?;
        if !matches!(sort, Sort::Refusee { .. }) {
            // Une copie plus récente est passée : l'ancienne, bloquée par une unicité ou en
            // retard sur une table sensible, ne doit plus être rejouée ni tranchée (D-052).
            sqlx::query!(
                "UPDATE conflit_sync SET statut = 'levee', resolu_le = now(), updated_at = now(),
                        message = 'Dépassé : une copie plus récente de la ligne est passée.'
                  WHERE partenaire_id = $1 AND table_nom = $2 AND ligne_id = $3
                    AND motif IN ('unicite', 'version') AND statut = 'en_attente'",
                partenaire.id(),
                l.table,
                l.id
            )
            .execute(&mut *tx)
            .await?;
        }
        match sort {
            Sort::Creee => rapport.creees += 1,
            Sort::Remplacee => rapport.remplacees += 1,
            Sort::Tracee => rapport.tracees += 1,
            Sort::Ignoree => rapport.ignorees += 1,
            Sort::Refusee {
                motif,
                statut,
                message,
            } => {
                tracer(&mut tx, regle, l, motif, statut, &message).await?;
                rapport.refus.push(Refus {
                    table: l.table.clone(),
                    id: l.id,
                    motif: motif.to_owned(),
                    message,
                });
            }
        }
    }
    rapport.levees = reessayer_les_unicites(&mut tx, &catalogue, regle).await?;
    // Un refus levé dans ce même lot ne compte plus comme refus.
    if rapport.levees > 0 {
        let levees: BTreeSet<(String, Uuid)> = sqlx::query!(
            "SELECT table_nom, ligne_id FROM conflit_sync
              WHERE partenaire_id = $1 AND statut = 'levee' AND resolu_le = now()",
            partenaire.id()
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| (r.table_nom, r.ligne_id))
        .collect();
        rapport
            .refus
            .retain(|r| !levees.contains(&(r.table.clone(), r.id)));
    }

    sqlx::query!(
        "UPDATE etat_synchro SET dernier_recu = greatest(dernier_recu, $2), recu_le = now(),
                                 updated_at = now()
          WHERE partenaire_id = $1 AND deleted_at IS NULL",
        partenaire.id(),
        paquet.jusqu_a
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    // Hors de la transaction de réception (mode réplique) : ces écritures-là sont
    // journalisées, et partiront au partenaire.
    rapport.rattachements = match partenaire {
        Partenaire::Ecole(e) => {
            coeur::portail::rattachement::traiter_rattachements(pool, e).await?
        }
        Partenaire::Cloud => coeur::portail::rattachement::appliquer_confirmations(pool).await?,
    };
    Ok(rapport)
}

/// L'école de cette installation, s'il y en a une (une base sans installation n'en a pas).
async fn ecole_installee(cx: &mut PgConnection) -> Result<Option<EcoleId>, coeur::Erreur> {
    let existe: bool = sqlx::query_scalar("SELECT to_regclass('installation') IS NOT NULL")
        .fetch_one(&mut *cx)
        .await?;
    if !existe {
        return Ok(None);
    }
    let ecole: Option<Uuid> = sqlx::query_scalar("SELECT ecole_id FROM installation")
        .fetch_optional(&mut *cx)
        .await?;
    Ok(ecole.map(EcoleId))
}

/// Les unicités en attente de ce partenaire, réessayées dans l'ordre où elles sont arrivées.
async fn reessayer_les_unicites(
    tx: &mut PgConnection,
    catalogue: &Catalogue,
    regle: Regle<'_>,
) -> Result<u32, coeur::Erreur> {
    // Jusqu'à ce qu'un tour ne lève plus rien : une ligne levée peut libérer la suivante.
    let mut levees = 0;
    loop {
        let tour = un_tour(tx, catalogue, regle).await?;
        if tour == 0 {
            return Ok(levees);
        }
        levees += tour;
    }
}

async fn un_tour(
    tx: &mut PgConnection,
    catalogue: &Catalogue,
    regle: Regle<'_>,
) -> Result<u32, coeur::Erreur> {
    let attente = sqlx::query!(
        "SELECT id, table_nom, ligne_id, version_envoyee, donnees_envoyees FROM conflit_sync
          WHERE partenaire_id = $1 AND motif = 'unicite' AND statut = 'en_attente'
          ORDER BY created_at, id",
        regle.partenaire.id()
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut levees = 0;
    for c in attente {
        let l = Ligne {
            table: c.table_nom,
            id: c.ligne_id,
            version: c.version_envoyee.unwrap_or(1),
            colonnes: c.donnees_envoyees,
        };
        let passe = !matches!(
            recopier(tx, catalogue, regle, &l).await?,
            Sort::Refusee { .. }
        );
        if passe {
            sqlx::query!(
                "UPDATE conflit_sync SET statut = 'levee', resolu_le = now(), updated_at = now(),
                        message = 'Levé seul : l''obstacle est parti avec un lot suivant.'
                  WHERE id = $1",
                c.id
            )
            .execute(&mut *tx)
            .await?;
            levees += 1;
        }
    }
    Ok(levees)
}

/// Décide et écrit une ligne, dans un point de reprise : une ligne refusée par la base
/// n'emporte pas le lot.
async fn recopier(
    tx: &mut PgConnection,
    catalogue: &Catalogue,
    regle: Regle<'_>,
    l: &Ligne,
) -> Result<Sort, coeur::Erreur> {
    let refus = |motif, statut, message: &str| Sort::Refusee {
        motif,
        statut,
        message: message.to_owned(),
    };
    // Le nom de table vient de dehors : il doit être déclaré et circuler dans ce sens.
    if !circule(&l.table, regle.sens) {
        return Ok(refus(
            "sens",
            "refusee",
            "Cette table ne circule pas dans ce sens (D39).",
        ));
    }
    let Some(colonnes) = catalogue.colonnes.get(&l.table) else {
        return Ok(refus("sens", "refusee", "Table inconnue ici."));
    };
    let Some(objet) = l.colonnes.as_object() else {
        return Ok(refus("invalide", "refusee", "Ligne illisible."));
    };
    let id_recu = objet
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(|v| v.parse::<Uuid>().ok());
    let version_recue = objet.get("version").and_then(|v| v.as_i64());
    if id_recu != Some(l.id) || version_recue != Some(l.version) {
        return Ok(refus(
            "invalide",
            "refusee",
            "Identifiant ou version incohérents.",
        ));
    }
    // D39 : une école n'écrit que ses propres lignes.
    if let Some(ecole) = regle.proprietaire {
        let ecole = ecole.0.to_string();
        let a_lui = if l.table == "ecole" {
            l.id.to_string() == ecole
        } else {
            match objet.get("ecole_id") {
                Some(v) => v.as_str() == Some(ecole.as_str()),
                // Une table globale (élève, utilisateur) : connue de plusieurs écoles.
                None => true,
            }
        };
        if !a_lui {
            return Ok(refus(
                "sens",
                "refusee",
                "Cette ligne appartient à une autre école.",
            ));
        }
    }

    let table = &l.table;
    let existante: Option<(i64, serde_json::Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.version, to_jsonb(t) FROM \"{table}\" t WHERE t.id = $1 FOR UPDATE"
    )))
    .bind(l.id)
    .fetch_optional(&mut *tx)
    .await?;
    // D-055 : une affectation ne se crée (ou ne change de compte) que vers un compte que
    // l'école connaît.
    if let Partenaire::Ecole(ecole) = regle.partenaire
        && table == "affectation"
    {
        let compte = |o: &serde_json::Value| {
            o.get("utilisateur_id")
                .and_then(|v| v.as_str())
                .and_then(|v| v.parse::<Uuid>().ok())
        };
        let recu = compte(&l.colonnes);
        let avant = existante.as_ref().and_then(|(_, o)| compte(o));
        if let Some(u) = recu
            && avant != Some(u)
            && !compte_connu(tx, ecole, u).await?
        {
            return Ok(refus(
                "sens",
                "refusee",
                "Ce compte n'est pas connu de cette école : elle ne peut pas l'affecter.",
            ));
        }
    }
    let compte = match (regle.partenaire, &existante) {
        (Partenaire::Ecole(_), Some((_, locale))) if table == "utilisateur" => {
            compte_recu(tx, l.id, objet, locale).await?
        }
        _ => CompteRecu::Ordinaire,
    };
    let fiche = match (regle.partenaire, &existante) {
        (Partenaire::Ecole(ecole), Some((_, locale))) if table == "eleve" => {
            avec_son_compte(tx, ecole, l.id, objet, locale).await?
        }
        _ => None,
    };
    let donnees = match (&compte, &fiche) {
        (CompteRecu::Rien, _) => return Ok(Sort::Ignoree),
        (CompteRecu::SansSesSecrets(v), _) | (_, Some(v)) => v,
        (CompteRecu::NouveauCode | CompteRecu::Ordinaire, None) => &l.colonnes,
    };
    // Même contenu : mêmes valeurs sur les colonnes connues des deux côtés, dates de tenue
    // mises à part (deux chargements d'un même référentiel ne sont pas deux versions).
    // Une fiche d'élève reprise par l'école d'accueil d'un transfert (D-044, D-046) : même
    // identité, autre auteur ; ce n'est pas une version.
    let reprise = |k: &str| table == "eleve" && matches!(k, "modifie_par" | "appareil_id");
    let meme_contenu = existante.as_ref().is_some_and(|(_, locale)| {
        donnees
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| !matches!(k.as_str(), "created_at" | "updated_at") && !reprise(k))
            .all(|(k, v)| locale.get(k).is_none_or(|lv| lv == v))
    });
    let mut issue = decider(
        table,
        l.version,
        existante.as_ref().map(|(v, _)| *v),
        meme_contenu,
    );
    if issue == Issue::RemplacerAvecTrace && !matches!(compte, CompteRecu::Ordinaire) {
        // Le numéro de version d'ici compte aussi ce que la personne a fait en ligne : la copie de
        // l'école n'est pas en retard, et la trace garderait un mot de passe pour rien.
        issue = Issue::Remplacer;
    }
    if issue == Issue::Ignorer {
        return Ok(Sort::Ignoree);
    }
    // Après le « même contenu » : une fiche reprise telle quelle (transfert) ne compte pas.
    if existante.is_some()
        && matches!(table.as_str(), "eleve" | "utilisateur")
        && !a_l_ecole(tx, regle, table, l.id).await?
    {
        return Ok(refus(
            "sens",
            "refusee",
            "Cette fiche est connue d'autres écoles : seule une école où elle est inscrite (ou affectée) la modifie.",
        ));
    }
    // D-112 : réunir une fiche à une autre la ferme pour tout le monde. L'école ne sait pas
    // toujours que l'élève est entre-temps inscrit ailleurs ; le cloud, si.
    let reunie = |o: &serde_json::Value| {
        o.get("fusionnee_dans_id")
            .and_then(|v| v.as_str().map(str::to_owned))
    };
    if let Partenaire::Ecole(ecole) = regle.partenaire
        && table == "eleve"
        && let Some((_, locale)) = &existante
        && reunie(&l.colonnes).is_some()
        && reunie(&l.colonnes) != reunie(locale)
        && inscrit_ailleurs(tx, ecole, l.id).await?
    {
        return Ok(refus(
            "sens",
            "refusee",
            "Cet élève est aussi inscrit dans une autre école : sa fiche ne se réunit pas à une autre.",
        ));
    }
    if issue == Issue::Refuser {
        return Ok(refus(
            "version",
            "en_attente",
            &format!(
                "Table sensible : la version reçue ({}) ne dépasse pas celle d'ici ({}) ; à trancher par un directeur ou un censeur (D38).",
                l.version,
                existante.as_ref().map_or(0, |(v, _)| *v)
            ),
        ));
    }

    // T12 : seules les colonnes connues des deux côtés s'écrivent ; une colonne absente garde
    // sa valeur (ou son défaut).
    let mut ecrites: Vec<&str> = colonnes
        .iter()
        .map(String::as_str)
        .filter(|c| objet.contains_key(*c))
        .collect();
    let liste = |cs: &[&str]| {
        cs.iter()
            .map(|c| format!("\"{c}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let sql = if existante.is_none() {
        let cs = liste(&ecrites);
        format!(
            "INSERT INTO \"{table}\" ({cs}) SELECT {cs} FROM jsonb_populate_record(NULL::\"{table}\", $1)"
        )
    } else {
        ecrites.retain(|c| *c != "id");
        let cs = liste(&ecrites);
        format!(
            "UPDATE \"{table}\" SET ({cs}) = (SELECT {cs} FROM jsonb_populate_record(NULL::\"{table}\", $1)) WHERE id = $2"
        )
    };
    sqlx::query("SAVEPOINT ligne").execute(&mut *tx).await?;
    if matches!(compte, CompteRecu::NouveauCode) {
        // L'ancien code ne revient plus, même dans un vieux fichier ; les téléphones restés
        // connectés se ferment, comme après un mot de passe changé.
        coeur::portail::comptes::perimer_le_code(tx, l.id).await?;
        coeur::portail::comptes::fermer_les_sessions(tx, l.id).await?;
    }
    let ecrit = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(donnees)
        .bind(l.id)
        .execute(&mut *tx)
        .await;
    match ecrit {
        Ok(_) => {
            sqlx::query("RELEASE SAVEPOINT ligne")
                .execute(&mut *tx)
                .await?;
        }
        Err(e) => {
            let code = e
                .as_database_error()
                .and_then(|d| d.code().map(|c| c.into_owned()));
            let Some(code) = code else {
                return Err(e.into());
            };
            sqlx::query("ROLLBACK TO SAVEPOINT ligne")
                .execute(&mut *tx)
                .await?;
            let detail = e
                .as_database_error()
                .map(|d| d.message().to_owned())
                .unwrap_or_default();
            return Ok(match code.as_str() {
                // Une autre ligne tient la place ; un lot suivant peut la libérer.
                "23505" | "23P01" => refus(
                    "unicite",
                    "en_attente",
                    &format!("Unicité : {detail}. Réessayée à chaque lot."),
                ),
                c if c.starts_with("22") || c.starts_with("23") => refus(
                    "invalide",
                    "refusee",
                    &format!("Valeur refusée : {detail}."),
                ),
                _ => return Err(e.into()),
            });
        }
    }
    if issue == Issue::RemplacerAvecTrace {
        // Garder l'ancienne valeur pour contrôle (la reçue a gagné).
        let (v, ancienne) = existante.unwrap_or((0, serde_json::Value::Null));
        sqlx::query!(
            "INSERT INTO conflit_sync (id, partenaire_id, table_nom, ligne_id, motif, version_envoyee,
                                       version_locale, donnees_envoyees, donnees_locales, statut, message)
             VALUES ($1, $2, $3, $4, 'version', $5, $6, $7, $8, 'garde_recue',
                     'La copie reçue est en retard ou diverge : elle a été appliquée, l''ancienne valeur est gardée.')",
            Uuid::now_v7(),
            regle.partenaire.id(),
            table,
            l.id,
            l.version,
            v,
            l.colonnes,
            ancienne
        )
        .execute(&mut *tx)
        .await?;
        return Ok(Sort::Tracee);
    }
    if issue == Issue::Creer
        && let Partenaire::Ecole(ecole) = regle.partenaire
        && matches!(table.as_str(), "eleve" | "utilisateur")
    {
        // D-055 : le cloud note qui a fait naître la fiche.
        sqlx::query!(
            "INSERT INTO origine_fiche (id, table_nom, ligne_id, ecole_id) VALUES ($1, $2, $3, $4)
             ON CONFLICT (table_nom, ligne_id) WHERE deleted_at IS NULL DO NOTHING",
            Uuid::now_v7(),
            table,
            l.id,
            ecole.0
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(match issue {
        Issue::Creer => Sort::Creee,
        _ => Sort::Remplacee,
    })
}

/// Garde la trace d'un refus, avec de quoi le trancher. Un refus déjà tracé pour la même ligne,
/// le même motif et le même statut, non tranché, est mis à jour au lieu d'être dédoublé (un lot
/// renvoyé ne crée pas de conflit de plus).
async fn tracer(
    tx: &mut PgConnection,
    regle: Regle<'_>,
    l: &Ligne,
    motif: &str,
    statut: &str,
    message: &str,
) -> Result<(), coeur::Erreur> {
    let table = &l.table;
    let partenaire = regle.partenaire;
    let locale: Option<(i64, serde_json::Value)> = if circule(table, regle.sens) {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT t.version, to_jsonb(t) FROM \"{table}\" t WHERE t.id = $1"
        )))
        .bind(l.id)
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    };
    let (version_locale, donnees_locales) = locale.unzip();
    let maj = sqlx::query!(
        "UPDATE conflit_sync SET donnees_envoyees = $4, version_envoyee = $5, version_locale = $6,
                donnees_locales = $7, message = $8, updated_at = now()
          WHERE partenaire_id = $1 AND table_nom = $2 AND ligne_id = $3 AND motif = $9
            AND statut = $10 AND resolu_le IS NULL AND deleted_at IS NULL",
        partenaire.id(),
        table,
        l.id,
        l.colonnes,
        l.version,
        version_locale,
        donnees_locales,
        message,
        motif,
        statut
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if maj == 0 {
        sqlx::query!(
            "INSERT INTO conflit_sync (id, partenaire_id, table_nom, ligne_id, motif, version_envoyee,
                                       version_locale, donnees_envoyees, donnees_locales, statut, message)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            Uuid::now_v7(),
            partenaire.id(),
            table,
            l.id,
            motif,
            l.version,
            version_locale,
            l.colonnes,
            donnees_locales,
            statut,
            message
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
