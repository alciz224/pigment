//! « Arrêtés à valider » (B10, D-068) : les arrêtés de caisse remis, leur écart et son
//! commentaire, à valider un par un (D69, D150 ; `caisse.valider`). Un arrêté validé est figé ;
//! si la caisse a changé depuis qu'il a été remis, il est signalé à refaire avant d'essayer
//! (sinon la validation le refuse : `ARRETE_A_REFAIRE`).

use domaine::id::ArreteId;
use sqlx::PgPool;

use super::ma_caisse::message_arrete;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::nom_du_jour;
use crate::finances::caisse::{Totaux, recus_a_arreter, valider_arrete};

/// Un arrêté de caisse, tout prêt.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArreteAValider {
    pub arrete: ArreteId,
    pub version: i64,
    /// « Mamadou Bah ».
    pub caissier: String,
    /// « jeudi 10/12/2026 ».
    pub jour: String,
    /// « 150 000 GNF ».
    pub attendues: String,
    pub comptees: String,
    /// « 200 000 GNF en Orange Money et autres modes », ou rien.
    pub autres: Option<String>,
    /// « 3 reçus », « 3 reçus, dont 1 d'un jour précédent ».
    pub recus: String,
    /// « Manque de 5 000 GNF. », « La caisse tombe juste. ».
    pub ecart: String,
    /// `bon` (juste), `attention` (écart).
    pub ton: &'static str,
    pub commentaire: Option<String>,
    /// La caisse a changé depuis : à refaire par le caissier avant d'être validé.
    pub a_refaire: Option<String>,
    pub valide: bool,
    /// « Validé le 25/12/2026 par Fatou Camara ».
    pub validation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteArretes {
    pub titre: String,
    pub valeur: String,
    pub detail: String,
    pub ton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArretesAValider {
    pub titre: String,
    /// « 2 arrêtés attendent votre validation. »
    pub resume: String,
    pub cartes: Vec<CarteArretes>,
    pub a_valider: Vec<ArreteAValider>,
    /// Les derniers validés (dix au plus), pour mémoire.
    pub valides: Vec<ArreteAValider>,
    pub vide: Option<String>,
    /// Après une validation : « Arrêté de Mamadou Bah du 10/12/2026 validé. »
    pub fait: Option<String>,
    pub bloque: Option<String>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

/// Les arrêtés de l'année de travail. `caisse.valider`.
pub async fn arretes_a_valider(pool: &PgPool, ctx: &Contexte) -> Result<ArretesAValider, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("caisse.valider")?;
    let titre = "Arrêtés à valider".to_owned();
    let Some((annee, libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(ArretesAValider {
            titre,
            resume: String::new(),
            cartes: Vec::new(),
            a_valider: Vec::new(),
            valides: Vec::new(),
            vide: None,
            fait: None,
            bloque: Some("Ouvrir l'année scolaire d'abord.".into()),
        });
    };
    let lignes = sqlx::query!(
        r#"SELECT a.id, a.version, a.utilisateur_id, u.prenom || ' ' || u.nom AS "caissier!",
                  a.jour, a.especes_recues, a.especes_rendues, a.autres_modes, a.paiements,
                  a.retardataires, a.especes_comptees, a.ecart, a.commentaire, a.statut,
                  a.valide_le, v.prenom || ' ' || v.nom AS "validateur?"
             FROM arrete_caisse a
             JOIN utilisateur u ON u.id = a.utilisateur_id
             LEFT JOIN utilisateur v ON v.id = a.valide_par
            WHERE a.ecole_id = $1 AND a.annee_scolaire_id = $2 AND a.deleted_at IS NULL
              AND (a.statut = 'brouillon' OR a.id IN (
                   SELECT b.id FROM arrete_caisse b
                    WHERE b.ecole_id = $1 AND b.annee_scolaire_id = $2 AND b.statut = 'valide'
                      AND b.deleted_at IS NULL
                    ORDER BY b.valide_le DESC LIMIT 10))
            ORDER BY a.statut, a.jour, u.nom, u.prenom"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut a_valider = Vec::new();
    let mut valides = Vec::new();
    for r in lignes {
        let valide = r.statut == "valide";
        let figes = Totaux {
            especes_recues: r.especes_recues,
            especes_rendues: r.especes_rendues,
            autres_modes: r.autres_modes,
            paiements: r.paiements,
            retardataires: r.retardataires,
        };
        let a_refaire = if valide {
            None
        } else {
            let maintenant = recus_a_arreter(&mut cx, ctx, r.utilisateur_id, r.jour, None).await?;
            (maintenant != figes).then(|| {
                format!(
                    "La caisse a changé depuis cet arrêté : {} doit recompter et le refaire avant qu'il soit validé.",
                    r.caissier
                )
            })
        };
        let mut recus = pluriel(i64::from(r.paiements), "reçu", "reçus");
        if r.retardataires > 0 {
            recus.push_str(&format!(
                ", dont {} d'un jour précédent",
                nombre(i64::from(r.retardataires))
            ));
        }
        let ligne = ArreteAValider {
            arrete: ArreteId(r.id),
            version: r.version,
            jour: format!(
                "{} {}",
                nom_du_jour(r.jour.weekday().number_from_monday() as i16),
                date_fr(r.jour)
            ),
            attendues: gnf(figes.especes_attendues()),
            comptees: gnf(r.especes_comptees),
            autres: (r.autres_modes > 0)
                .then(|| format!("{} par d'autres modes", gnf(r.autres_modes))),
            recus,
            ecart: message_arrete(r.ecart, 0),
            ton: if r.ecart == 0 { "bon" } else { "attention" },
            commentaire: r.commentaire,
            a_refaire,
            valide,
            validation: r.valide_le.map(|le| match &r.validateur {
                Some(v) => format!("Validé le {} par {v}", date_fr(le.date())),
                None => format!("Validé le {}", date_fr(le.date())),
            }),
            caissier: r.caissier,
        };
        if valide {
            valides.push(ligne);
        } else {
            a_valider.push(ligne);
        }
    }
    // Les plus récents d'abord.
    valides.reverse();
    let n = a_valider.len() as i64;
    let ecarts = a_valider.iter().filter(|a| a.ton == "attention").count() as i64;
    let refaire = a_valider.iter().filter(|a| a.a_refaire.is_some()).count() as i64;
    let especes: i64 = sqlx::query_scalar!(
        r#"SELECT coalesce(sum(especes_comptees), 0)::int8 AS "n!" FROM arrete_caisse
            WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'brouillon'
              AND deleted_at IS NULL"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(ArretesAValider {
        titre: format!("Arrêtés à valider · {libelle}"),
        resume: match n {
            0 => "Aucun arrêté n'attend votre validation.".into(),
            1 => "1 arrêté attend votre validation.".into(),
            n => format!("{} arrêtés attendent votre validation.", nombre(n)),
        },
        cartes: vec![
            CarteArretes {
                titre: "À valider".into(),
                valeur: nombre(n),
                detail: match n {
                    0 => "tout est validé".into(),
                    1 => "arrêté remis".into(),
                    _ => "arrêtés remis".into(),
                },
                ton: if n == 0 { "bon" } else { "neutre" },
            },
            CarteArretes {
                titre: "Avec un écart".into(),
                valeur: nombre(ecarts),
                detail: if ecarts == 0 {
                    "les caisses tombent juste".into()
                } else {
                    "lire le commentaire".into()
                },
                ton: if ecarts == 0 { "bon" } else { "attention" },
            },
            CarteArretes {
                titre: "À refaire".into(),
                valeur: nombre(refaire),
                detail: if refaire == 0 {
                    "aucun".into()
                } else {
                    "la caisse a changé depuis".into()
                },
                ton: if refaire == 0 { "neutre" } else { "attention" },
            },
            CarteArretes {
                titre: "Espèces remises".into(),
                valeur: gnf(especes),
                detail: "comptées par les caissiers".into(),
                ton: "neutre",
            },
        ],
        vide: a_valider
            .is_empty()
            .then(|| "Aucun arrêté remis pour l'instant : ils apparaîtront ici le soir.".into()),
        a_valider,
        valides,
        fait: None,
        bloque: None,
    })
}

/// Valide un arrêté, puis relit la liste. `caisse.valider`.
pub async fn valider(
    pool: &PgPool,
    ctx: &Contexte,
    arrete: ArreteId,
    version: i64,
) -> Result<ArretesAValider, Erreur> {
    let avant = arretes_a_valider(pool, ctx).await?;
    valider_arrete(pool, ctx, arrete, version).await?;
    let mut v = arretes_a_valider(pool, ctx).await?;
    v.fait = avant
        .a_valider
        .iter()
        .find(|a| a.arrete == arrete)
        .map(|a| format!("Arrêté de {} du {} validé.", a.caissier, a.jour));
    Ok(v)
}
