//! Réunir deux fiches du même enfant (D92, D94, D95, D-020 ; D-112). Une personne l'a décidé ;
//! tout passe, ou rien.
//!
//! Ce qui suit l'enfant passe sur la fiche gardée : ses années, ce qu'il a payé, ses sanctions,
//! ses dossiers reçus, ses relevés. Quand il était inscrit deux fois la même année, une seule
//! ligne reste ; l'autre est mise de côté avec ses notes et ses absences, qui ne comptent plus.
//! Rien n'est détruit : la trace dit tout ce qui a bougé, pour que l'administrateur de la
//! plateforme puisse revenir en arrière (D93).
//!
//! Verrous : les deux fiches (ordre des identifiants), la paire, les classes, les inscriptions,
//! les frais (ordre de la caisse).

use std::collections::{BTreeMap, BTreeSet};

use domaine::doublons::{
    Choix, EtatCivilFiche, Fiche, comparer, etat_civil_fusionne, fiche_a_garder, paire_ordonnee,
    peut_fusionner_sur_place,
};
use domaine::enums::{Sexe, StatutDoublon};
use domaine::id::{DoublonId, EleveId, FusionId};
use domaine::scolarite::{Avertissement, verifier_naissance};
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::annulation::effacer_frais;
use super::doublons::{PERMISSION, exiger_a_examiner, statut_verrouille};
use super::{facultatif, recalculer_suffixes, verrouiller_classe};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;
use crate::finances::eleves::creer_frais_obligatoires;
use crate::rejouer;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeFusion {
    pub doublon: DoublonId,
    /// Ce que la personne a retenu, champ par champ ; le reste vient des fiches (D94).
    pub choix: Choix,
}

/// Deux fiches que la personne a sous les yeux, proposées par la recherche ou choisies à la main.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeReunion {
    pub eleves: [EleveId; 2],
    #[serde(default)]
    pub choix: Choix,
    /// L'écran montrait que quelqu'un les avait dites différentes : la personne revient dessus.
    #[serde(default)]
    pub malgre_ecart: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Fusion {
    pub fusion: FusionId,
    pub eleve_garde: EleveId,
    pub eleve_fusionne: EleveId,
    /// Inscriptions passées sur la fiche gardée.
    pub inscriptions_rattachees: u64,
    /// Inscriptions en double la même année, mises de côté.
    pub inscriptions_ecartees: u64,
    pub bilan: Bilan,
    pub avertissements: Vec<Avertissement>,
}

/// Ce que la réunion a changé, pour le dire avant et après.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Bilan {
    /// Une ligne par année où l'enfant était inscrit deux fois.
    pub annees_en_double: Vec<AnneeEnDouble>,
    pub frais_en_double: Vec<FraisEnDouble>,
    /// Revenu, il avait été inscrit comme un nouveau : ses frais d'inscription, non payés, ont
    /// laissé la place à ceux de réinscription (D-098).
    pub reinscription: bool,
    pub matricule: Option<String>,
    pub matricule_ecarte: Option<String>,
    /// Les contacts repris de la ligne mise de côté.
    pub tuteurs_repris: Vec<String>,
    /// Les deux fiches avaient un compte d'élève : celui de la fiche fusionnée est détaché (D95).
    pub compte_detache: bool,
    /// Le même examen national était saisi sur les deux fiches.
    pub releves_en_double: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeEnDouble {
    pub annee: String,
    pub gardee: Place,
    pub ecartee: Place,
    /// Mises de côté avec la ligne.
    pub notes: i64,
    pub absences: i64,
    pub bulletins: i64,
    pub dispenses: i64,
    /// Sanctions passées sur la ligne gardée.
    pub sanctions: i64,
}

/// La place d'une ligne : « CM2 A », ou le niveau si l'élève n'a pas de classe.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Place {
    pub classe: Option<String>,
    pub niveau: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisEnDouble {
    pub annee: String,
    pub libelle: String,
    /// Celui qui reste est celui qui a été payé.
    pub paye: bool,
    /// Les deux n'avaient pas le même montant.
    pub autre_montant: bool,
}

struct FicheLue {
    fiche: Fiche,
    etat: EtatCivilFiche,
    creee_le: OffsetDateTime,
    utilisateur: Option<Uuid>,
}

/// D92, D94, D95 : réunit deux fiches de l'école proposées par la recherche.
pub async fn fusionner_eleves(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeFusion,
) -> Result<Fusion, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PERMISSION)?;
        let p = sqlx::query!(
            "SELECT eleve_a_id, eleve_b_id FROM doublon_potentiel
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.doublon.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "doublon" })?;
        let f = reunir(
            &mut tx,
            ctx,
            (p.eleve_a_id, p.eleve_b_id),
            Some(d.doublon),
            &d.choix,
            false,
        )
        .await?;
        tx.commit().await?;
        Ok(f)
    })
    .await
}

/// Réunit les deux fiches que la personne a choisies. Une paire connue est tranchée avec elles ;
/// des fiches que la recherche ne propose pas (« Bah » et « Ba ») se réunissent aussi (D-112).
pub async fn reunir_fiches(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReunion,
) -> Result<Fusion, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let f = reunir_dans(&mut tx, ctx, d).await?;
        tx.commit().await?;
        Ok(f)
    })
    .await
}

/// Ce que donnerait [`reunir_fiches`], sans rien écrire : tout est fait, puis défait. L'écran dit
/// donc exactement ce qui va se passer, refus compris.
pub async fn essayer_reunion(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeReunion,
) -> Result<Fusion, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let f = reunir_dans(&mut tx, ctx, d).await?;
        // Ce que la base ne vérifie qu'à la fin se vérifie ici aussi.
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *tx)
            .await?;
        tx.rollback().await?;
        Ok(f)
    })
    .await
}

async fn reunir_dans(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &DemandeReunion,
) -> Result<Fusion, Erreur> {
    droits::de(cx, ctx).await?.exiger(PERMISSION)?;
    let [a, b] = d.eleves;
    let (a, b) = paire_ordonnee(a.0, b.0);
    let paire = sqlx::query!(
        "SELECT id, statut FROM doublon_potentiel
          WHERE eleve_a_id = $1 AND eleve_b_id = $2 AND ecole_id = $3 AND deleted_at IS NULL",
        a,
        b,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?;
    let paire = paire.map(|p| DoublonId(p.id));
    reunir(cx, ctx, (a, b), paire, &d.choix, d.malgre_ecart).await
}

async fn reunir(
    tx: &mut PgConnection,
    ctx: &Contexte,
    (a, b): (Uuid, Uuid),
    paire: Option<DoublonId>,
    choix: &Choix,
    malgre_ecart: bool,
) -> Result<Fusion, Erreur> {
    let choix = choix_verifie(choix)?;
    let (a, b) = fiches_verrouillees(tx, ctx, a, b).await?;
    if let Some(p) = paire {
        let statut = statut_verrouille(tx, ctx, p).await?;
        if !(malgre_ecart && statut == StatutDoublon::Ecarte) {
            exiger_a_examiner(statut)?;
        }
    }
    let ailleurs = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM inscription
                           WHERE eleve_id IN ($1, $2) AND ecole_id <> $3
                             AND deleted_at IS NULL) AS "existe!""#,
        a.fiche.eleve,
        b.fiche.eleve,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *tx)
    .await?;
    // La recherche ne propose pas ces deux fiches : c'est la personne qui les a choisies.
    let a_la_main = comparer(&a.fiche, &b.fiche).is_none();
    peut_fusionner_sur_place(&a.fiche, &b.fiche, ailleurs, a_la_main && paire.is_none())?;
    let (garde, autre) =
        if fiche_a_garder(&a.fiche, a.creee_le, &b.fiche, b.creee_le) == a.fiche.eleve {
            (a, b)
        } else {
            (b, a)
        };
    let (g, f) = (garde.fiche.eleve, autre.fiche.eleve);

    // Les classes des inscriptions des deux fiches, années ouvertes : leurs homonymes changent
    // (noms, départ de la ligne mise de côté).
    let classes = sqlx::query_scalar!(
        r#"SELECT DISTINCT i.classe_id AS "classe_id!" FROM inscription i
             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
            WHERE i.eleve_id IN ($1, $2) AND i.ecole_id = $3 AND i.classe_id IS NOT NULL
              AND i.deleted_at IS NULL AND s.statut <> 'cloturee'
            ORDER BY 1"#,
        g,
        f,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *tx)
    .await?;
    for c in &classes {
        verrouiller_classe(tx, *c).await?;
    }
    sqlx::query_scalar!(
        "SELECT id FROM inscription
          WHERE eleve_id IN ($1, $2) AND ecole_id = $3 AND deleted_at IS NULL
          ORDER BY id FOR UPDATE",
        g,
        f,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query_scalar!(
        "SELECT id FROM frais_du
          WHERE eleve_id IN ($1, $2) AND ecole_id = $3 AND deleted_at IS NULL
          ORDER BY id FOR UPDATE",
        g,
        f,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *tx)
    .await?;

    // La base accepte, pour cette transaction seulement, ce qu'une fusion déplace ou met de
    // côté, années clôturées comprises ; les clés qui vont par deux se vérifient à la fin.
    sqlx::query_scalar!("SELECT set_config('pigment.fusion', 'on', true)")
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(AssertSqlSafe(format!(
        "SET CONSTRAINTS {CLES_LIEES} DEFERRED"
    )))
    .execute(&mut *tx)
    .await?;

    let mut bilan = Bilan::default();
    let mut trace = Trace::default();
    let nouveaux = frais_d_inscription(tx, ctx, g, f).await?;
    let doubles = lignes_en_double(tx, ctx, g, f).await?;
    regler_les_frais(tx, ctx, (g, f), &doubles, &mut bilan, &mut trace).await?;
    for d in &doubles {
        mettre_de_cote(tx, ctx, d, &mut bilan, &mut trace).await?;
    }

    // Toutes les lignes de la fiche fusionnée, mises de côté comprises, en une instruction :
    // l'inscription d'origine (clé composite avec l'élève) bouge avec celle qui la cite.
    let rattachees = sqlx::query_scalar!(
        "UPDATE inscription SET eleve_id = $2, modifie_par = $3, appareil_id = $4
          WHERE eleve_id = $1 AND ecole_id = $5 RETURNING id",
        f,
        g,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *tx)
    .await?;
    regler_les_releves(tx, ctx, (g, f), &mut bilan, &mut trace).await?;
    regler_les_derogations(tx, ctx, (g, f), &mut trace).await?;
    // Les frais et les dérogations d'une inscription ont l'élève dans leur clé.
    for table in ["frais_du", "derogation_impaye", "releve_examen_national"] {
        deplacer(tx, ctx, table, "eleve_id", &[f], g).await?;
    }
    sqlx::query(AssertSqlSafe(format!(
        "SET CONSTRAINTS {CLES_LIEES} IMMEDIATE"
    )))
    .execute(&mut *tx)
    .await?;

    regler_le_matricule(tx, ctx, (g, f), &mut bilan, &mut trace).await?;
    let compte = regler_le_compte(tx, ctx, &garde, &autre, &mut bilan, &mut trace).await?;

    sqlx::query!(
        "UPDATE eleve SET fusionnee_dans_id = $2, utilisateur_id = NULL,
                modifie_par = $3, appareil_id = $4
          WHERE id = $1",
        f,
        g,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    // [ADAPTATION] Les fiches déjà fusionnées dans la fiche qui disparaît pointent désormais vers
    // la fiche gardée : jamais de chaîne de fusions.
    trace.fiches_redirigees = sqlx::query_scalar!(
        "UPDATE eleve SET fusionnee_dans_id = $2, modifie_par = $3, appareil_id = $4
          WHERE fusionnee_dans_id = $1 RETURNING id",
        f,
        g,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_all(&mut *tx)
    .await?;
    let etat = etat_civil_fusionne(&garde.etat, &autre.etat, &choix);
    let avertissement = verifier_naissance(etat.date_naissance, OffsetDateTime::now_utc().date())?;
    sqlx::query!(
        "UPDATE eleve
            SET nom = $2, prenom = $3, nom_recherche = $4, sexe = $5, date_naissance = $6,
                lieu_naissance = $7, nom_pere = $8, nom_mere = $9, utilisateur_id = $10,
                modifie_par = $11, appareil_id = $12
          WHERE id = $1",
        g,
        etat.nom,
        etat.prenom,
        cle_de_comparaison(&format!("{} {}", etat.nom, etat.prenom)),
        etat.sexe.as_str(),
        etat.date_naissance,
        etat.lieu_naissance,
        etat.nom_pere,
        etat.nom_mere,
        compte,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *tx)
    .await?;
    bilan.reinscription = remplacer_par_reinscription(tx, ctx, &nouveaux, &mut trace).await?;
    for c in &classes {
        recalculer_suffixes(tx, ctx, *c).await?;
    }

    let ecartees = trace.inscriptions_ecartees.len() as u64;
    trace.inscriptions = rattachees;
    trace.avant = Some([garde.etat, autre.etat]);
    let fusion = ecrire_trace(tx, ctx, (g, f), paire, &choix, &trace).await?;
    Ok(Fusion {
        fusion,
        eleve_garde: EleveId(g),
        eleve_fusionne: EleveId(f),
        inscriptions_rattachees: trace.inscriptions.len() as u64,
        inscriptions_ecartees: ecartees,
        bilan,
        avertissements: avertissement.into_iter().collect(),
    })
}

/// Les clés étrangères dont les deux côtés bougent dans la même fusion.
const CLES_LIEES: &str = "frais_du_inscription_fk, derogation_impaye_inscription_fk, \
                          note_recue_transfert_fk, absence_recue_transfert_fk";

/// Ce que la fusion a bougé, pour que l'administrateur de la plateforme puisse la défaire (D93).
#[derive(Default, serde::Serialize)]
struct Trace {
    /// Passées de la fiche fusionnée à la fiche gardée.
    inscriptions: Vec<Uuid>,
    inscriptions_ecartees: Vec<Uuid>,
    /// Supprimés avec la ligne mise de côté, ou parce qu'ils étaient en double : « table : lignes ».
    mis_de_cote: BTreeMap<&'static str, Vec<Uuid>>,
    /// Passés de la ligne mise de côté à la ligne gardée.
    deplaces: Vec<Deplacement>,
    tutelles_recopiees: Vec<Uuid>,
    matricules_ecole: Vec<String>,
    compte: Option<Uuid>,
    rattachements_detaches: Vec<Uuid>,
    derogations_retirees: Vec<Uuid>,
    fiches_redirigees: Vec<Uuid>,
    /// L'état civil des deux fiches juste avant : la gardée, puis la fusionnée.
    avant: Option<[EtatCivilFiche; 2]>,
}

#[derive(serde::Serialize)]
struct Deplacement {
    table: &'static str,
    ligne: Uuid,
    de: Uuid,
}

async fn ecrire_trace(
    cx: &mut PgConnection,
    ctx: &Contexte,
    (g, f): (Uuid, Uuid),
    paire: Option<DoublonId>,
    choix: &Choix,
    trace: &Trace,
) -> Result<FusionId, Erreur> {
    let fusion = FusionId::nouveau();
    sqlx::query!(
        "INSERT INTO fusion_eleve (id, eleve_garde_id, eleve_fusionne_id, doublon_potentiel_id,
                                   portee, ecole_id, valeurs_choisies, elements_rattaches,
                                   realisee_par, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, 'ecole', $5, $6, $7, $8, $8, $9)",
        fusion.0,
        g,
        f,
        paire.map(|p| p.0),
        ctx.ecole_id.0,
        serde_json::json!(choix),
        serde_json::json!(trace),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    if let Some(p) = paire {
        sqlx::query!(
            "UPDATE doublon_potentiel SET statut = 'fusionne', examine_par = $2, examine_le = now(),
                    modifie_par = $2, appareil_id = $3
              WHERE id = $1",
            p.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *cx)
        .await?;
    }
    Ok(fusion)
}

/// Les noms de tables sont des constantes de ce module. Rend les lignes touchées.
async fn supprimer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    table: &'static str,
    colonne: &'static str,
    valeurs: &[Uuid],
) -> Result<Vec<Uuid>, Erreur> {
    Ok(sqlx::query_scalar(AssertSqlSafe(format!(
        "UPDATE {table} SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE {colonne} = ANY($1) AND deleted_at IS NULL RETURNING id"
    )))
    .bind(valeurs)
    .bind(ctx.utilisateur_id.0)
    .bind(ctx.appareil_id.0)
    .fetch_all(&mut *cx)
    .await?)
}

/// Comme [`supprimer`] : passe des lignes, supprimées comprises, d'un parent à un autre.
async fn deplacer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    table: &'static str,
    colonne: &'static str,
    de: &[Uuid],
    vers: Uuid,
) -> Result<(), Erreur> {
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE {table} SET {colonne} = $2, modifie_par = $3, appareil_id = $4
          WHERE {colonne} = ANY($1) AND ecole_id = $5"
    )))
    .bind(de)
    .bind(vers)
    .bind(ctx.utilisateur_id.0)
    .bind(ctx.appareil_id.0)
    .bind(ctx.ecole_id.0)
    .execute(&mut *cx)
    .await?;
    Ok(())
}

// --- Deux lignes la même année --------------------------------------------------------

struct LigneEnDouble {
    gardee: Uuid,
    ecartee: Uuid,
    /// La ligne mise de côté et celles d'avant un changement de classe (D33).
    chaine: Vec<Uuid>,
    ouverte: bool,
    annee: String,
    place_gardee: Place,
    place_ecartee: Place,
}

/// Les années où l'enfant est inscrit deux fois. Reste la ligne qui a servi : celle de l'examen
/// national, sinon celle qui a le plus de notes, sinon celle qui a une classe, sinon la plus
/// ancienne **[ADAPTATION de D-020 : les notes d'abord, D-112]**.
async fn lignes_en_double(
    cx: &mut PgConnection,
    ctx: &Contexte,
    g: Uuid,
    f: Uuid,
) -> Result<Vec<LigneEnDouble>, Erreur> {
    let lignes = sqlx::query!(
        r#"SELECT i.id, i.annee_scolaire_id, i.created_at, c.nom AS "classe?", n.libelle AS niveau,
                  y.libelle AS annee, s.statut <> 'cloturee' AS "ouverte!",
                  ARRAY(SELECT inscriptions_de_la_chaine(i.id)) AS "chaine!",
                  (SELECT count(*) FROM note x
                    WHERE x.inscription_id IN (SELECT inscriptions_de_la_chaine(i.id))
                      AND x.deleted_at IS NULL AND x.statut = 'notee') AS "notes!",
                  EXISTS (SELECT 1 FROM releve_examen_national r
                           WHERE r.inscription_id = i.id AND r.deleted_at IS NULL) AS "examen!"
             FROM inscription i
             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
             JOIN annee y ON y.id = s.annee_id
             JOIN niveau n ON n.id = i.niveau_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.eleve_id IN ($1, $2) AND i.ecole_id = $3 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY s.date_debut, i.id"#,
        g,
        f,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut doubles = Vec::new();
    for lignes in lignes.chunk_by(|x, y| x.annee_scolaire_id == y.annee_scolaire_id) {
        let mut lignes: Vec<_> = lignes.iter().collect();
        lignes.sort_by_key(|l| (!l.examen, -l.notes, l.classe.is_none(), l.created_at, l.id));
        let place = |l: &Option<String>, n: &str| Place {
            classe: l.clone(),
            niveau: n.to_owned(),
        };
        let gardee = lignes[0];
        for e in &lignes[1..] {
            doubles.push(LigneEnDouble {
                gardee: gardee.id,
                ecartee: e.id,
                chaine: e.chaine.clone(),
                ouverte: e.ouverte,
                annee: e.annee.clone(),
                place_gardee: place(&gardee.classe, &gardee.niveau),
                place_ecartee: place(&e.classe, &e.niveau),
            });
        }
    }
    Ok(doubles)
}

/// Ce qui est à l'enfant passe sur la ligne gardée ; ce qui est à la ligne part avec elle.
async fn mettre_de_cote(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &LigneEnDouble,
    bilan: &mut Bilan,
    trace: &mut Trace,
) -> Result<(), Erreur> {
    // Le même incident sur les deux lignes : une seule fois suffit.
    let deja = sqlx::query_scalar!(
        "SELECT x.id FROM implication x
          WHERE x.inscription_id = ANY($1) AND x.deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM implication y WHERE y.incident_id = x.incident_id
                          AND y.inscription_id = $2 AND y.deleted_at IS NULL)",
        &d.chaine,
        d.gardee
    )
    .fetch_all(&mut *cx)
    .await?;
    if !deja.is_empty() {
        let deja = supprimer(cx, ctx, "implication", "id", &deja).await?;
        trace
            .mis_de_cote
            .entry("implication")
            .or_default()
            .extend(deja);
    }
    // Un seul dossier par inscription : deux écoles en ont remis un pour le même enfant.
    let deux_dossiers = sqlx::query_scalar!(
        r#"SELECT (EXISTS (SELECT 1 FROM transfert_recu WHERE inscription_id = $1 AND deleted_at IS NULL)
                   AND EXISTS (SELECT 1 FROM transfert_recu
                                WHERE inscription_id = ANY($2) AND deleted_at IS NULL))
               OR (EXISTS (SELECT 1 FROM admission_recue WHERE inscription_id = $1 AND deleted_at IS NULL)
                   AND EXISTS (SELECT 1 FROM admission_recue
                                WHERE inscription_id = ANY($2) AND deleted_at IS NULL)) AS "deux!""#,
        d.gardee,
        &d.chaine
    )
    .fetch_one(&mut *cx)
    .await?;
    if deux_dossiers {
        return Err(Erreur::metier(
            "DEUX_DOSSIERS_RECUS",
            format!(
                "Chaque fiche a son dossier reçu d'une autre école en {}. Retirer celui qui est en trop dans « Recevoir un élève transféré », puis revenir ici.",
                d.annee
            ),
        ));
    }
    // L'ordre compte : une sanction cite un incident et un conseil du même élève.
    let mut sanctions = 0;
    for table in [
        "implication",
        "conseil_discipline",
        "sanction",
        "transfert_recu",
        "note_recue",
        "absence_recue",
        "admission_recue",
        "releve_examen_national",
        "derogation_impaye",
        "frais_du",
    ] {
        let lignes: Vec<(Uuid, Uuid)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT id, inscription_id FROM {table}
              WHERE inscription_id = ANY($1) AND deleted_at IS NULL ORDER BY id"
        )))
        .bind(&d.chaine)
        .fetch_all(&mut *cx)
        .await?;
        if lignes.is_empty() {
            continue;
        }
        if table == "sanction" {
            sanctions = lignes.len() as i64;
        }
        deplacer(cx, ctx, table, "inscription_id", &d.chaine, d.gardee).await?;
        trace
            .deplaces
            .extend(
                lignes
                    .into_iter()
                    .map(|(ligne, de)| Deplacement { table, ligne, de }),
            );
    }
    if d.ouverte {
        // La ligne gardée existait sans ce dossier : le retirer ne doit plus la défaire (D-110).
        for table in ["transfert_recu", "admission_recue"] {
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE {table} SET rejoint = true, modifie_par = $2, appareil_id = $3
                  WHERE inscription_id = $1 AND deleted_at IS NULL AND NOT rejoint"
            )))
            .bind(d.gardee)
            .bind(ctx.utilisateur_id.0)
            .bind(ctx.appareil_id.0)
            .execute(&mut *cx)
            .await?;
        }
        let (copies, noms) = recopier_tutelles(cx, ctx, d.ecartee, d.gardee).await?;
        trace.tutelles_recopiees.extend(copies);
        bilan.tuteurs_repris.extend(noms);
    }
    // Les notes d'abord : une dispense ne part pas tant qu'une note s'appuie sur elle.
    let mut combien = BTreeMap::new();
    for table in [
        "note",
        "dispense",
        "absence",
        "bulletin",
        "distinction",
        "note_conduite",
        "decision_fin_annee",
        "resultat_examen_blanc",
        "tutelle",
    ] {
        let lignes = supprimer(cx, ctx, table, "inscription_id", &d.chaine).await?;
        combien.insert(table, lignes.len() as i64);
        if !lignes.is_empty() {
            trace.mis_de_cote.entry(table).or_default().extend(lignes);
        }
    }
    let ecartees = supprimer(cx, ctx, "inscription", "id", &d.chaine).await?;
    trace.inscriptions_ecartees.extend(ecartees);
    bilan.annees_en_double.push(AnneeEnDouble {
        annee: d.annee.clone(),
        gardee: d.place_gardee.clone(),
        ecartee: d.place_ecartee.clone(),
        notes: combien["note"],
        absences: combien["absence"],
        bulletins: combien["bulletin"],
        dispenses: combien["dispense"],
        sanctions,
    });
    Ok(())
}

/// Les tuteurs de l'inscription mise de côté que la gardée n'a pas ; le contact principal
/// seulement si la gardée n'en a pas. La même personne saisie deux fois n'est pas reprise : même
/// téléphone et même nom, ou deux fois le père, deux fois la mère (« Ba » et « Bah »). Rend les tutelles écrites et les noms.
async fn recopier_tutelles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    ecartee: Uuid,
    gardee: Uuid,
) -> Result<(Vec<Uuid>, Vec<String>), Erreur> {
    let a_un_contact = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM tutelle WHERE inscription_id = $1 AND contact_principal
                            AND deleted_at IS NULL) AS "existe!""#,
        gardee
    )
    .fetch_one(&mut *cx)
    .await?;
    let manquantes = sqlx::query!(
        "SELECT t.id, u.prenom, u.nom FROM tutelle t JOIN tuteur u ON u.id = t.tuteur_id
          WHERE t.inscription_id = $1 AND t.deleted_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM tutelle g JOIN tuteur v ON v.id = g.tuteur_id
                             WHERE g.inscription_id = $2 AND g.deleted_at IS NULL
                               AND (v.id = u.id
                                    OR (v.telephone = u.telephone
                                        AND (v.nom_recherche = u.nom_recherche
                                             OR (g.lien = t.lien AND t.lien IN ('pere', 'mere'))))))
          ORDER BY t.contact_principal DESC, t.id",
        ecartee,
        gardee
    )
    .fetch_all(&mut *cx)
    .await?;
    let anciennes: Vec<Uuid> = manquantes.iter().map(|m| m.id).collect();
    let nouvelles: Vec<Uuid> = manquantes.iter().map(|_| Uuid::now_v7()).collect();
    sqlx::query!(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien,
                              contact_principal, acces_portail, modifie_par, appareil_id)
         SELECT n.id, t.ecole_id, t.annee_scolaire_id, $3, t.tuteur_id, t.lien,
                t.contact_principal AND NOT $4, t.acces_portail, $5, $6
           FROM unnest($1::uuid[], $2::uuid[]) AS n (ancienne, id)
           JOIN tutelle t ON t.id = n.ancienne",
        &anciennes,
        &nouvelles,
        gardee,
        a_un_contact,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    let noms = manquantes
        .into_iter()
        .map(|m| format!("{} {}", m.prenom, m.nom))
        .collect();
    Ok((nouvelles, noms))
}

// --- L'argent -------------------------------------------------------------------------

struct FraisLu {
    id: Uuid,
    eleve: Uuid,
    inscription: Uuid,
    annee: Uuid,
    type_frais: Uuid,
    montant: i64,
    cree_le: OffsetDateTime,
    libelle: String,
    annee_libelle: String,
    recus: Vec<String>,
    reduit: bool,
}

/// Un seul frais de chaque type par élève et par an (D61) : celui qui est payé reste, sinon
/// celui qui a une réduction, sinon celui de la ligne gardée. Payés tous les deux : un reçu ne
/// bouge jamais (D66), c'est à la caisse d'annuler l'un et de l'encaisser sur l'autre fiche.
async fn regler_les_frais(
    cx: &mut PgConnection,
    ctx: &Contexte,
    (g, f): (Uuid, Uuid),
    doubles: &[LigneEnDouble],
    bilan: &mut Bilan,
    trace: &mut Trace,
) -> Result<(), Erreur> {
    let frais = sqlx::query!(
        r#"SELECT d.id, d.eleve_id, d.inscription_id, d.annee_scolaire_id, d.type_frais_id,
                  d.montant_initial, d.created_at, t.libelle, y.libelle AS annee,
                  ARRAY(SELECT p.numero_recu FROM paiement_ligne l
                          JOIN paiement p ON p.id = l.paiement_id AND p.statut = 'valide'
                         WHERE l.frais_du_id = d.id AND l.deleted_at IS NULL
                         ORDER BY p.numero_recu) AS "recus!",
                  EXISTS (SELECT 1 FROM reduction r WHERE r.frais_du_id = d.id
                            AND r.statut = 'active' AND r.deleted_at IS NULL) AS "reduit!"
             FROM frais_du d
             JOIN type_frais t ON t.id = d.type_frais_id
             JOIN annee_scolaire s ON s.id = d.annee_scolaire_id
             JOIN annee y ON y.id = s.annee_id
            WHERE d.eleve_id IN ($1, $2) AND d.ecole_id = $3 AND d.statut = 'actif'
              AND d.deleted_at IS NULL
            ORDER BY s.date_debut, t.libelle, d.id"#,
        g,
        f,
        ctx.ecole_id.0
    )
    .map(|r| FraisLu {
        id: r.id,
        eleve: r.eleve_id,
        inscription: r.inscription_id,
        annee: r.annee_scolaire_id,
        type_frais: r.type_frais_id,
        montant: r.montant_initial,
        cree_le: r.created_at,
        libelle: r.libelle,
        annee_libelle: r.annee,
        recus: r.recus,
        reduit: r.reduit,
    })
    .fetch_all(&mut *cx)
    .await?;
    let ecartees: BTreeSet<Uuid> = doubles.iter().flat_map(|d| d.chaine.clone()).collect();
    let mut a_retirer = Vec::new();
    for (rang, x) in frais.iter().enumerate() {
        let Some(y) = frais[rang + 1..]
            .iter()
            .find(|y| (y.annee, y.type_frais) == (x.annee, x.type_frais))
        else {
            continue;
        };
        if !x.recus.is_empty() && !y.recus.is_empty() {
            return Err(payes_deux_fois(cx, ctx, if x.eleve == f { x } else { y }).await?);
        }
        let ordre = |d: &FraisLu| {
            let paye = !d.recus.is_empty();
            (
                !paye,
                !d.reduit,
                ecartees.contains(&d.inscription),
                d.cree_le,
                d.id,
            )
        };
        let (reste, part) = if ordre(x) <= ordre(y) { (x, y) } else { (y, x) };
        a_retirer.push(part.id);
        bilan.frais_en_double.push(FraisEnDouble {
            annee: x.annee_libelle.clone(),
            libelle: x.libelle.clone(),
            paye: !reste.recus.is_empty(),
            autre_montant: x.montant != y.montant,
        });
    }
    if !a_retirer.is_empty() {
        effacer_frais(cx, ctx, &a_retirer).await?;
        trace.mis_de_cote.insert("frais_du", a_retirer);
    }
    Ok(())
}

async fn payes_deux_fois(
    cx: &mut PgConnection,
    ctx: &Contexte,
    frais: &FraisLu,
) -> Result<Erreur, Erreur> {
    let fiche = sqlx::query_scalar!(
        "SELECT matricule FROM matricule_ecole
          WHERE ecole_id = $1 AND eleve_id = $2 AND deleted_at IS NULL",
        ctx.ecole_id.0,
        frais.eleve
    )
    .fetch_optional(&mut *cx)
    .await?
    .unwrap_or_default();
    let (le, l) = if frais.recus.len() == 1 {
        ("le reçu", "l'encaisser")
    } else {
        ("les reçus", "les encaisser")
    };
    Ok(Erreur::metier(
        "FRAIS_PAYES_DEUX_FOIS",
        format!(
            "« {} » de {} est payé sur les deux fiches. À la caisse, annuler {le} {} (fiche {fiche}) et {l} de nouveau sur l'autre fiche, puis revenir ici.",
            frais.libelle,
            frais.annee_libelle,
            frais.recus.join(", "),
        ),
    ))
}

/// Les frais d'inscription demandés comme à un nouveau, ni payés ni réduits, des années ouvertes.
async fn frais_d_inscription(
    cx: &mut PgConnection,
    ctx: &Contexte,
    g: Uuid,
    f: Uuid,
) -> Result<Vec<Uuid>, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT d.id FROM frais_du d
           JOIN type_frais t ON t.id = d.type_frais_id
           JOIN annee_scolaire s ON s.id = d.annee_scolaire_id
          WHERE d.eleve_id IN ($1, $2) AND d.ecole_id = $3 AND d.statut = 'actif'
            AND d.deleted_at IS NULL AND s.statut <> 'cloturee' AND t.categorie = 'inscription'
            AND frais_demande_a(t.id, t.categorie, d.ecole_id, d.eleve_id, d.annee_scolaire_id)
            AND NOT EXISTS (SELECT 1 FROM paiement_ligne l
                              JOIN paiement p ON p.id = l.paiement_id AND p.statut = 'valide'
                             WHERE l.frais_du_id = d.id AND l.deleted_at IS NULL)
            AND NOT EXISTS (SELECT 1 FROM reduction r WHERE r.frais_du_id = d.id
                               AND r.statut = 'active' AND r.deleted_at IS NULL)
          ORDER BY d.id",
        g,
        f,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// L'enfant était déjà dans l'école : la réinscription à la place de l'inscription, jamais les
/// deux (D-098).
async fn remplacer_par_reinscription(
    cx: &mut PgConnection,
    ctx: &Contexte,
    nouveaux: &[Uuid],
    trace: &mut Trace,
) -> Result<bool, Erreur> {
    let a_remplacer = sqlx::query!(
        "SELECT d.id, d.inscription_id FROM frais_du d
           JOIN type_frais t ON t.id = d.type_frais_id
           JOIN inscription i ON i.id = d.inscription_id
          WHERE d.id = ANY($1) AND d.deleted_at IS NULL AND i.statut = 'inscrit'
            AND NOT frais_demande_a(t.id, t.categorie, d.ecole_id, d.eleve_id, d.annee_scolaire_id)
          ORDER BY d.id",
        nouveaux
    )
    .fetch_all(&mut *cx)
    .await?;
    if a_remplacer.is_empty() {
        return Ok(false);
    }
    let ids: Vec<Uuid> = a_remplacer.iter().map(|r| r.id).collect();
    effacer_frais(cx, ctx, &ids).await?;
    trace.mis_de_cote.entry("frais_du").or_default().extend(ids);
    let inscriptions: BTreeSet<Uuid> = a_remplacer.iter().map(|r| r.inscription_id).collect();
    for i in inscriptions {
        creer_frais_obligatoires(cx, ctx, i).await?;
    }
    Ok(true)
}

/// La même dérogation (D68) des deux côtés : une seule reste en vigueur.
async fn regler_les_derogations(
    cx: &mut PgConnection,
    ctx: &Contexte,
    (g, f): (Uuid, Uuid),
    trace: &mut Trace,
) -> Result<(), Erreur> {
    trace.derogations_retirees = sqlx::query_scalar!(
        "UPDATE derogation_impaye x
            SET statut = 'retiree', retiree_par = $3, retiree_le = now(),
                modifie_par = $3, appareil_id = $4
          WHERE x.eleve_id = $1 AND x.ecole_id = $5 AND x.statut = 'active' AND x.deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM derogation_impaye y
                         WHERE y.eleve_id = $2 AND y.ecole_id = x.ecole_id AND y.statut = 'active'
                           AND y.deleted_at IS NULL AND y.annee_scolaire_id = x.annee_scolaire_id
                           AND y.consequence = x.consequence)
        RETURNING x.id",
        f,
        g,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    Ok(())
}

// --- Relevés, matricule, compte -------------------------------------------------------

/// Le même examen national saisi sur les deux fiches : le relevé de la fiche gardée reste.
async fn regler_les_releves(
    cx: &mut PgConnection,
    ctx: &Contexte,
    (g, f): (Uuid, Uuid),
    bilan: &mut Bilan,
    trace: &mut Trace,
) -> Result<(), Erreur> {
    let doubles = sqlx::query!(
        "SELECT x.id, n.libelle FROM releve_examen_national x
           JOIN examen_national n ON n.id = x.examen_national_id
          WHERE x.eleve_id = $1 AND x.ecole_id = $3 AND x.deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM releve_examen_national y
                         WHERE y.eleve_id = $2 AND y.examen_national_id = x.examen_national_id
                           AND y.deleted_at IS NULL)",
        f,
        g,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    if doubles.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = doubles.iter().map(|d| d.id).collect();
    let notes = supprimer(cx, ctx, "note_examen_national", "releve_id", &ids).await?;
    trace.mis_de_cote.insert("note_examen_national", notes);
    let releves = supprimer(cx, ctx, "releve_examen_national", "id", &ids).await?;
    trace.mis_de_cote.insert("releve_examen_national", releves);
    bilan.releves_en_double = doubles.into_iter().map(|d| d.libelle).collect();
    Ok(())
}

/// D95 : le matricule de la fiche gardée reste ; sans matricule, elle prend celui de l'autre.
async fn regler_le_matricule(
    cx: &mut PgConnection,
    ctx: &Contexte,
    (g, f): (Uuid, Uuid),
    bilan: &mut Bilan,
    trace: &mut Trace,
) -> Result<(), Erreur> {
    let matricules = sqlx::query!(
        "SELECT id, eleve_id, matricule FROM matricule_ecole
          WHERE ecole_id = $1 AND eleve_id IN ($2, $3) AND deleted_at IS NULL FOR UPDATE",
        ctx.ecole_id.0,
        g,
        f
    )
    .fetch_all(&mut *cx)
    .await?;
    let de = |eleve: Uuid| matricules.iter().find(|m| m.eleve_id == eleve);
    match (de(g), de(f)) {
        (Some(reste), Some(part)) => {
            supprimer(cx, ctx, "matricule_ecole", "id", &[part.id]).await?;
            trace.matricules_ecole.push(part.matricule.clone());
            bilan.matricule = Some(reste.matricule.clone());
            bilan.matricule_ecarte = Some(part.matricule.clone());
        }
        (None, Some(repris)) => {
            deplacer(cx, ctx, "matricule_ecole", "eleve_id", &[f], g).await?;
            bilan.matricule = Some(repris.matricule.clone());
        }
        (reste, None) => bilan.matricule = reste.map(|m| m.matricule.clone()),
    }
    Ok(())
}

/// D95 : un seul compte d'élève, celui de la fiche gardée ; sinon celui de l'autre, avec le code
/// qui l'a rattaché. Rend le compte à garder.
async fn regler_le_compte(
    cx: &mut PgConnection,
    ctx: &Contexte,
    garde: &FicheLue,
    autre: &FicheLue,
    bilan: &mut Bilan,
    trace: &mut Trace,
) -> Result<Option<Uuid>, Erreur> {
    let (g, f) = (garde.fiche.eleve, autre.fiche.eleve);
    let vivants = sqlx::query!(
        "SELECT id, eleve_id AS \"eleve_id!\" FROM rattachement_compte
          WHERE ecole_id = $1 AND eleve_id IN ($2, $3) AND statut IN ('en_attente', 'confirme')
            AND deleted_at IS NULL ORDER BY id FOR UPDATE",
        ctx.ecole_id.0,
        g,
        f
    )
    .fetch_all(&mut *cx)
    .await?;
    let attente = |eleve: Uuid| vivants.iter().any(|v| v.eleve_id == eleve);
    // Celui de la fiche gardée ; à défaut un compte confirmé, puis un code en attente.
    let celui_de = match (garde.utilisateur, autre.utilisateur) {
        (Some(_), _) => g,
        (None, Some(_)) => f,
        (None, None) if attente(g) => g,
        (None, None) => f,
    };
    let detaches: Vec<Uuid> = vivants
        .iter()
        .filter(|v| v.eleve_id != celui_de)
        .map(|v| v.id)
        .collect();
    sqlx::query!(
        "UPDATE rattachement_compte
            SET statut = 'detache', traite_le = coalesce(traite_le, now()),
                modifie_par = $2, appareil_id = $3
          WHERE id = ANY($1)",
        &detaches,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    trace.rattachements_detaches = detaches;
    if celui_de == f {
        sqlx::query!(
            "UPDATE rattachement_compte SET eleve_id = $2, modifie_par = $3, appareil_id = $4
              WHERE eleve_id = $1 AND ecole_id = $5 AND statut IN ('en_attente', 'confirme')
                AND deleted_at IS NULL",
            f,
            g,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0,
            ctx.ecole_id.0
        )
        .execute(&mut *cx)
        .await?;
    }
    if let (Some(_), Some(c)) = (garde.utilisateur, autre.utilisateur) {
        trace.compte = Some(c);
        bilan.compte_detache = true;
    }
    Ok(garde.utilisateur.or(autre.utilisateur))
}

// --- Les fiches -----------------------------------------------------------------------

/// Les choix de la personne, nettoyés comme une saisie.
fn choix_verifie(c: &Choix) -> Result<Choix, Erreur> {
    let texte = |champ: &'static str, v: &Option<String>| {
        v.as_deref()
            .map(|n| Texte::nouveau(champ, n).map(|t| t.as_str().to_owned()))
            .transpose()
    };
    Ok(Choix {
        nom: texte("nom", &c.nom)?,
        prenom: texte("prénom", &c.prenom)?,
        sexe: c.sexe,
        date_naissance: c.date_naissance,
        lieu_naissance: facultatif(c.lieu_naissance.as_deref()),
        nom_pere: facultatif(c.nom_pere.as_deref()),
        nom_mere: facultatif(c.nom_mere.as_deref()),
    })
}

/// Les deux fiches, connues de l'école, verrouillées dans l'ordre des identifiants : une
/// inscription simultanée de l'un des deux élèves attend la fusion.
async fn fiches_verrouillees(
    cx: &mut PgConnection,
    ctx: &Contexte,
    a: Uuid,
    b: Uuid,
) -> Result<(FicheLue, FicheLue), Erreur> {
    if a == b {
        return Err(Erreur::metier(
            "MEME_FICHE",
            "C'est deux fois la même fiche.",
        ));
    }
    sqlx::query_scalar!(
        "SELECT id FROM eleve WHERE id IN ($1, $2) AND deleted_at IS NULL ORDER BY id FOR UPDATE",
        a,
        b
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut lues = sqlx::query!(
        r#"SELECT e.id, e.nom, e.prenom, e.sexe, e.date_naissance, e.lieu_naissance, e.nom_pere,
                  e.nom_mere, e.matricule_national, e.fusionnee_dans_id, e.utilisateur_id,
                  e.created_at, eleve_connu_ailleurs(e.id, $3) AS "connue_ailleurs!"
             FROM eleve e
            WHERE e.id IN ($1, $2) AND e.deleted_at IS NULL
              AND (e.fusionnee_dans_id IS NOT NULL
                   OR EXISTS (SELECT 1 FROM inscription i WHERE i.eleve_id = e.id
                                AND i.ecole_id = $3 AND i.deleted_at IS NULL))
            ORDER BY e.id"#,
        a,
        b,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        let sexe: Sexe = r.sexe.parse()?;
        Ok(FicheLue {
            fiche: Fiche {
                eleve: r.id,
                nom: r.nom.clone(),
                prenom: r.prenom.clone(),
                date_naissance: r.date_naissance,
                lieu_naissance: r.lieu_naissance.clone(),
                nom_pere: r.nom_pere.clone(),
                nom_mere: r.nom_mere.clone(),
                matricule_national: r.matricule_national,
                connue_ailleurs: r.connue_ailleurs,
                fusionnee: r.fusionnee_dans_id.is_some(),
            },
            etat: EtatCivilFiche {
                nom: r.nom,
                prenom: r.prenom,
                sexe,
                date_naissance: r.date_naissance,
                lieu_naissance: r.lieu_naissance,
                nom_pere: r.nom_pere,
                nom_mere: r.nom_mere,
            },
            creee_le: r.created_at,
            utilisateur: r.utilisateur_id,
        })
    })
    .collect::<Result<Vec<_>, Erreur>>()?
    .into_iter();
    match (lues.next(), lues.next()) {
        (Some(a), Some(b)) => Ok((a, b)),
        _ => Err(Erreur::Introuvable { entite: "élève" }),
    }
}
