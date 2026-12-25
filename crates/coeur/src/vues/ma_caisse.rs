//! « Ma caisse » (B9, D-067) : les reçus du jour de la personne connectée, ce que la caisse
//! doit contenir, l'annulation motivée, l'arrêté du soir. Les règles restent celles des
//! finances (D66 : un reçu n'est jamais modifié, l'annulation est motivée ; D69, D150 : un
//! arrêté par personne et par jour, écart commenté, validé par `caisse.valider` ; D-032).

use domaine::enums::StatutArrete;
use domaine::id::PaiementId;
use sqlx::PgPool;
use time::Date;

use super::{heure, nom_affiche};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::emploi_du_temps::nom_du_jour;
use crate::finances::caisse;

/// Un reçu de la caisse du jour.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RecuDuJour {
    pub paiement: PaiementId,
    pub version: i64,
    /// « E01-SRV-2026-0004 ».
    pub numero: String,
    /// « 10:32 », ou « 23/12/2026 » pour un reçu d'un jour précédent pas encore arrêté.
    pub quand: String,
    pub payeur: String,
    /// « BAH Aïssatou, BAH Ibrahima ».
    pub eleves: String,
    pub montant: String,
    pub mode: String,
    /// « Annulé : erreur de montant ».
    pub annule: Option<String>,
    pub peut_annuler: bool,
}

/// Une carte du haut de l'écran.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteCaisse {
    pub titre: String,
    pub valeur: String,
    pub detail: String,
    /// `neutre`, `bon`, `attention`.
    pub ton: &'static str,
}

/// Où en est l'arrêté du jour.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ArreteDuJour {
    /// `a_faire`, `remis`, `valide`.
    pub etat: &'static str,
    /// « Compter les espèces de la caisse : 450 000 GNF attendus. »
    pub consigne: String,
    /// « Manque de 5 000 GNF. » une fois l'arrêté remis.
    pub message: Option<String>,
    /// `bon` si la caisse tombe juste, `attention` s'il y a un écart, `neutre` avant l'arrêté.
    pub ton: &'static str,
    pub especes_comptees: Option<i64>,
    pub commentaire: Option<String>,
    /// Faux une fois validé : il ne se modifie plus (D69).
    pub modifiable: bool,
    /// Vrai si la caisse a changé depuis l'arrêté remis.
    pub a_refaire: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MaCaisse {
    /// « Ma caisse · mardi 24/12/2026 ».
    pub titre: String,
    /// « 3 reçus · 650 000 GNF encaissés ».
    pub resume: String,
    pub cartes: Vec<CarteCaisse>,
    pub recus: Vec<RecuDuJour>,
    pub vide: Option<String>,
    /// Absent sans `caisse.arreter`.
    pub arrete: Option<ArreteDuJour>,
    pub bloque: Option<String>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

/// Le message de l'arrêté, les montants écrits comme partout ailleurs (« 5 000 GNF »).
pub(crate) fn message_arrete(ecart: i64, retardataires: i64) -> String {
    let mut m = match ecart.cmp(&0) {
        std::cmp::Ordering::Equal => "La caisse tombe juste.".to_owned(),
        std::cmp::Ordering::Greater => {
            format!(
                "Excédent de {} : un encaissement a-t-il été oublié ?",
                gnf(ecart)
            )
        }
        std::cmp::Ordering::Less => format!("Manque de {}.", gnf(-ecart)),
    };
    if retardataires > 0 {
        m.push_str(&format!(
            " {} d'un jour précédent {} dans cet arrêté.",
            pluriel(retardataires, "encaissement", "encaissements"),
            if retardataires > 1 {
                "entrent"
            } else {
                "entre"
            }
        ));
    }
    m
}

/// Sa caisse du jour. `paiement.encaisser` ou `caisse.arreter` ; l'arrêté avec
/// `caisse.arreter`.
pub async fn ma_caisse(pool: &PgPool, ctx: &Contexte, jour: Date) -> Result<MaCaisse, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let peut_arreter = d.exiger("caisse.arreter").is_ok();
    let encaisse = d.exiger("paiement.encaisser").is_ok();
    let annule_tout = d.exiger("paiement.annuler").is_ok();
    if !peut_arreter && !encaisse {
        d.exiger("paiement.encaisser")?;
    }
    let titre = format!(
        "Ma caisse · {} {}",
        nom_du_jour(jour.weekday().number_from_monday() as i16),
        date_fr(jour)
    );
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(MaCaisse {
            titre,
            resume: String::new(),
            cartes: Vec::new(),
            recus: Vec::new(),
            vide: None,
            arrete: None,
            bloque: Some("Ouvrir l'année scolaire avant d'encaisser.".into()),
        });
    };
    // Ses reçus du jour, et ceux d'un jour précédent qu'aucun arrêté n'a encore comptés.
    let lignes = sqlx::query!(
        r#"SELECT p.id, p.version, p.numero_recu, p.date_paiement, p.created_at, p.montant,
                  p.payeur_nom, p.reference, p.statut, p.motif_annulation, p.arrete_caisse_id,
                  m.libelle AS mode, m.code = 'ESPECES' AS "especes!",
                  coalesce((SELECT array_agg(DISTINCT e.nom || ' ' || e.prenom)
                              FROM paiement_ligne l JOIN frais_du f ON f.id = l.frais_du_id
                              JOIN eleve e ON e.id = f.eleve_id
                             WHERE l.paiement_id = p.id), '{}') AS "eleves!"
             FROM paiement p JOIN mode_paiement m ON m.id = p.mode_paiement_id
            WHERE p.ecole_id = $1 AND p.encaisse_par = $2
              AND (p.date_paiement = $3
                   OR (p.date_paiement < $3 AND p.statut = 'valide' AND p.arrete_caisse_id IS NULL))
            ORDER BY p.date_paiement DESC, p.created_at DESC"#,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0,
        jour
    )
    .fetch_all(&mut *cx)
    .await?;
    drop(cx);
    let noms_eleves = |v: &[String]| {
        v.iter()
            .map(|n| match n.split_once(' ') {
                Some((nom, prenom)) => nom_affiche(nom, prenom, None),
                None => n.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut valides = 0i64;
    let mut annules = 0i64;
    let mut total = 0i64;
    let mut especes = 0i64;
    let mut autres = 0i64;
    let mut modes: Vec<String> = Vec::new();
    let recus: Vec<RecuDuJour> = lignes
        .into_iter()
        .map(|r| {
            let valide = r.statut == "valide";
            if valide {
                valides += 1;
                total += r.montant;
                if r.especes {
                    especes += r.montant;
                } else {
                    autres += r.montant;
                    if !modes.contains(&r.mode) {
                        modes.push(r.mode.clone());
                    }
                }
            } else {
                annules += 1;
            }
            RecuDuJour {
                paiement: PaiementId(r.id),
                version: r.version,
                numero: r.numero_recu,
                quand: if r.date_paiement == jour {
                    heure(r.created_at)
                } else {
                    date_fr(r.date_paiement)
                },
                payeur: r.payeur_nom,
                eleves: noms_eleves(&r.eleves),
                montant: gnf(r.montant),
                mode: match r.reference {
                    Some(x) => format!("{} · réf. {x}", r.mode),
                    None => r.mode,
                },
                annule: (!valide)
                    .then(|| format!("Annulé : {}", r.motif_annulation.unwrap_or_default())),
                peut_annuler: valide && (annule_tout || (encaisse && r.arrete_caisse_id.is_none())),
            }
        })
        .collect();

    // Ce que la caisse doit contenir : les totaux du moteur des arrêtés (rendus compris).
    let jour_caisse = if peut_arreter {
        Some(caisse::caisse_du_jour(pool, ctx, annee, jour).await?)
    } else {
        None
    };
    let (attendues, rendues, retard) = match &jour_caisse {
        Some(c) => (
            c.especes_attendues,
            c.totaux.especes_rendues,
            i64::from(c.totaux.retardataires),
        ),
        None => (especes, 0, 0),
    };
    let mut cartes = vec![
        CarteCaisse {
            titre: "Espèces attendues".into(),
            valeur: gnf(attendues),
            detail: if rendues > 0 {
                format!("dont {} rendus", gnf(rendues))
            } else {
                "dans la caisse".into()
            },
            ton: "neutre",
        },
        CarteCaisse {
            titre: "Autres modes".into(),
            valeur: gnf(autres),
            detail: if modes.is_empty() {
                "aucun aujourd'hui".into()
            } else {
                modes.join(", ")
            },
            ton: "neutre",
        },
        CarteCaisse {
            titre: "Reçus".into(),
            valeur: nombre(valides),
            detail: match (annules, retard) {
                (0, 0) => "aujourd'hui".into(),
                (a, 0) => format!("et {}", pluriel(a, "annulé", "annulés")),
                (0, r) => format!("dont {} d'un jour précédent", nombre(r)),
                (a, r) => format!(
                    "dont {} d'un jour précédent, et {}",
                    nombre(r),
                    pluriel(a, "annulé", "annulés")
                ),
            },
            ton: if annules > 0 { "attention" } else { "neutre" },
        },
    ];
    let arrete = jour_caisse.map(|c| match c.arrete {
        // Un encaissement ou une annulation depuis l'arrêté remis : il est à refaire (sinon la
        // validation le refuse, `ARRETE_A_REFAIRE`).
        Some(a) if a.statut != StatutArrete::Valide && a.totaux != c.totaux => ArreteDuJour {
            etat: "remis",
            consigne: format!(
                "La caisse a changé depuis cet arrêté (un encaissement ou une annulation) : recompter, puis le refaire. {} attendus.",
                gnf(attendues)
            ),
            message: Some(message_arrete(a.ecart, i64::from(a.totaux.retardataires))),
            ton: "attention",
            especes_comptees: Some(a.especes_comptees),
            commentaire: a.commentaire,
            modifiable: true,
            a_refaire: true,
        },
        None => ArreteDuJour {
            etat: "a_faire",
            consigne: format!(
                "Compter les espèces de la caisse : {} attendus.",
                gnf(attendues)
            ),
            message: None,
            ton: "neutre",
            especes_comptees: None,
            commentaire: None,
            modifiable: true,
            a_refaire: false,
        },
        Some(a) => {
            let valide = a.statut == StatutArrete::Valide;
            ArreteDuJour {
                etat: if valide { "valide" } else { "remis" },
                consigne: if valide {
                    "Arrêté validé : il ne se modifie plus. Ce qui s'encaisse encore entre dans l'arrêté suivant.".into()
                } else {
                    "Arrêté remis : il attend d'être validé. Le refaire si la caisse a changé.".into()
                },
                message: Some(message_arrete(a.ecart, i64::from(a.totaux.retardataires))),
                ton: if a.ecart == 0 { "bon" } else { "attention" },
                especes_comptees: Some(a.especes_comptees),
                commentaire: a.commentaire,
                modifiable: !valide,
                a_refaire: false,
            }
        }
    });
    if let Some(a) = &arrete {
        cartes.push(CarteCaisse {
            titre: "Arrêté du soir".into(),
            valeur: match a.etat {
                "a_faire" => "À faire",
                "remis" => "Remis",
                _ => "Validé",
            }
            .into(),
            detail: match a.etat {
                "a_faire" => "compter la caisse",
                "remis" if a.a_refaire => "à refaire : la caisse a changé",
                "remis" => "en attente de validation",
                _ => "la journée est close",
            }
            .into(),
            ton: if a.etat == "valide" {
                "bon"
            } else {
                "attention"
            },
        });
    }
    Ok(MaCaisse {
        titre,
        resume: if recus.is_empty() {
            "Aucun encaissement aujourd'hui.".into()
        } else if valides == 0 {
            format!(
                "Aucun encaissement valide : {}.",
                pluriel(annules, "reçu annulé", "reçus annulés")
            )
        } else {
            format!(
                "{} · {} encaissés",
                pluriel(valides, "reçu", "reçus"),
                gnf(total)
            )
        },
        cartes,
        vide: recus
            .is_empty()
            .then(|| "Aucun reçu aujourd'hui : les encaissements apparaîtront ici.".into()),
        recus,
        arrete,
        bloque: None,
    })
}

/// Arrête sa caisse du jour (ou corrige son arrêté remis), puis la relit. `caisse.arreter`.
pub async fn arreter(
    pool: &PgPool,
    ctx: &Contexte,
    jour: Date,
    especes_comptees: i64,
    commentaire: Option<&str>,
) -> Result<MaCaisse, Erreur> {
    let annee = {
        let mut cx = pool.acquire().await?;
        annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .ok_or_else(|| {
                Erreur::metier(
                    "ANNEE_A_OUVRIR",
                    "Ouvrir l'année scolaire avant d'encaisser.",
                )
            })?
            .0
    };
    caisse::arreter_caisse(pool, ctx, annee, jour, especes_comptees, commentaire).await?;
    ma_caisse(pool, ctx, jour).await
}

/// Annule un de ses reçus, motif obligatoire (D66), puis relit la caisse. Les droits sont ceux
/// d'`annuler_paiement` : le sien pas encore arrêté avec `paiement.encaisser`, sinon
/// `paiement.annuler`.
pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    jour: Date,
    paiement: PaiementId,
    version: i64,
    motif: &str,
) -> Result<MaCaisse, Erreur> {
    caisse::annuler_paiement(pool, ctx, paiement, version, motif).await?;
    ma_caisse(pool, ctx, jour).await
}
