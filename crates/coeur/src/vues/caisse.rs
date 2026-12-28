//! « Encaisser » (B4, D-062) : ce que l'écran de caisse montre, tout prêt — l'élève trouvé, ce
//! qu'il doit, la répartition d'un montant, le reçu. Les règles restent celles des finances
//! (D63, D66, D143, D161) : ces lectures les reprennent sans en ajouter.

use domaine::enums::StatutFrais;
use domaine::finances::{EtatEcheance, Ligne};
use domaine::id::{AnneeScolaireId, FraisId, InscriptionId, PaiementId, TuteurId};
use sqlx::PgPool;
use time::Date;

use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::finances::{caisse, compte};

async fn exiger_caisse(pool: &PgPool, ctx: &Contexte) -> Result<(), Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx)
        .await?
        .exiger("paiement.encaisser")?;
    Ok(())
}

// --- Chercher ---------------------------------------------------------------------------------

/// Un élève trouvé à la caisse.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveACaisse {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    /// « CM2 A · 2026-2027 ».
    pub detail: String,
    pub matricule: Option<String>,
}

/// La case de recherche de la caisse : la recherche des élèves de l'école (D-058), réservée ici
/// à qui encaisse ; chaque élève avec son inscription de l'année de travail, sinon la dernière ;
/// l'encaissement mène à ce qu'il doit pour une autre année (D143, D-089).
pub async fn chercher(
    pool: &PgPool,
    ctx: &Contexte,
    texte: &str,
) -> Result<Vec<EleveACaisse>, Erreur> {
    exiger_caisse(pool, ctx).await?;
    let trouves = crate::scolarite::lecture::rechercher_eleves(pool, ctx, texte).await?;
    Ok(trouves
        .into_iter()
        .map(|e| EleveACaisse {
            inscription: e.inscription,
            nom_affiche: nom_affiche(&e.nom, &e.prenom, None),
            detail: match e.classe {
                Some(c) => format!("{c} · {}", e.derniere_annee),
                None => e.derniere_annee,
            },
            matricule: e.matricule,
        })
        .collect())
}

// --- Préparer l'encaissement -----------------------------------------------------------------

/// Un frais du compte, tel que la caisse le montre.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisACaisse {
    /// À rendre dans `frais` pour ne régler que celui-ci (jamais montré).
    pub frais: FraisId,
    pub libelle: String,
    /// Après réductions.
    pub du: String,
    pub verse: String,
    pub reste: String,
    /// « Réglé », « En retard », « À payer ».
    pub etat: &'static str,
    pub en_retard: bool,
    pub regle: bool,
    /// Coché : la répartition peut le régler (tous les frais à régler, sans choix).
    pub choisi: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EleveEncaisse {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    pub classe: Option<String>,
    pub frais: Vec<FraisACaisse>,
    /// « Reste à payer : 150 000 GNF », ou « Tout est réglé. ».
    pub reste: String,
    pub reste_gnf: i64,
    /// « dont 50 000 GNF en retard ».
    pub retard: Option<String>,
    /// Ce qu'il doit pour d'autres années, à régler par un autre reçu (D66) ; seulement quand
    /// le reçu ne porte qu'un élève.
    pub autres_annees: Vec<AutreAnnee>,
}

/// Un arriéré, ou les frais de l'année où il est déjà réinscrit (D-089).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AutreAnnee {
    /// Pour ouvrir ce compte (jamais montré).
    pub inscription: InscriptionId,
    /// « Pour 2026-2027, il reste 200 000 GNF à payer. »
    pub phrase: String,
    /// « Voir 2026-2027 ».
    pub bouton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModeCaisse {
    pub code: String,
    pub libelle: String,
    pub reference_obligatoire: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneRepartie {
    pub eleve: String,
    pub libelle: String,
    pub montant: String,
}

/// Ce que l'écran renvoie tel quel à `finances/encaisser`, avec le mode, la référence et le
/// payeur choisis.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EnvoiPaiement {
    pub annee: AnneeScolaireId,
    pub montant: i64,
    pub lignes: Vec<Ligne<FraisId>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Encaissement {
    /// « CAMARA Aïssatou · CM2 A », « 2 élèves sur le même reçu ».
    pub titre: String,
    pub eleves: Vec<EleveEncaisse>,
    /// « Reste à payer : 150 000 GNF » pour tous les élèves du reçu.
    pub reste_total: String,
    pub reste_total_gnf: i64,
    /// Ce qui reste sur les frais cochés : « Tout régler : 50 000 GNF » remplit le montant.
    pub reste_choisi: String,
    pub reste_choisi_gnf: i64,
    /// Espèces en premier (le mode proposé).
    pub modes: Vec<ModeCaisse>,
    /// Le contact principal de la fiche (sinon un tuteur), prérempli.
    pub payeur_propose: String,
    pub tuteur: Option<TuteurId>,
    /// La répartition du montant demandé (les échéances les plus anciennes d'abord).
    pub repartition: Vec<LigneRepartie>,
    /// « Il ne reste que 150 000 GNF à payer. » : pas d'avance (D161).
    pub depassement: Option<String>,
    /// Présent quand le montant peut s'encaisser.
    pub envoi: Option<EnvoiPaiement>,
    /// « Encaisser 250 000 GNF » : le bouton, quand le montant peut s'encaisser.
    pub bouton: Option<String>,
}

/// L'écran « Encaisser » d'un ou plusieurs élèves (un frère, une sœur sur le même reçu, D66) :
/// leur compte, les modes, le payeur, et la répartition du montant s'il est donné.
pub async fn encaissement(
    pool: &PgPool,
    ctx: &Contexte,
    inscriptions: &[InscriptionId],
    montant: Option<i64>,
    choisis: Option<&[FraisId]>,
    le: Date,
) -> Result<Encaissement, Erreur> {
    exiger_caisse(pool, ctx).await?;
    if inscriptions.is_empty() {
        return Err(Erreur::validation(
            "AUCUN_ELEVE",
            "Chercher d'abord l'élève qui paie.",
        ));
    }
    let mut cx = pool.acquire().await?;
    let travail = annee_de_travail(&mut cx, ctx.ecole_id).await?;
    // Le frère ajouté est trouvé dans l'année de travail ; le reçu peut porter sur une autre :
    // on prend son inscription de l'année du premier élève.
    let demandes: Vec<uuid::Uuid> = inscriptions.iter().map(|i| i.0).collect();
    let mut inscriptions: Vec<InscriptionId> = Vec::new();
    for r in sqlx::query!(
        r#"SELECT coalesce((SELECT x.id FROM inscription x
                              JOIN inscription p ON p.id = $1[1]
                             WHERE x.eleve_id = i.eleve_id AND x.ecole_id = $2
                               AND x.annee_scolaire_id = p.annee_scolaire_id
                               AND p.annee_scolaire_id <> i.annee_scolaire_id
                               AND x.deleted_at IS NULL
                             ORDER BY (x.statut = 'inscrit') DESC, x.date_entree DESC LIMIT 1),
                           d.id) AS "id!"
             FROM unnest($1::uuid[]) WITH ORDINALITY AS d (id, rang)
             LEFT JOIN inscription i ON i.id = d.id AND i.ecole_id = $2
            ORDER BY d.rang"#,
        &demandes,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if !inscriptions.contains(&InscriptionId(r.id)) {
            inscriptions.push(InscriptionId(r.id));
        }
    }
    let inscriptions = inscriptions.as_slice();
    let ids: Vec<uuid::Uuid> = inscriptions.iter().map(|i| i.0).collect();
    let infos = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, i.annee_scolaire_id, e.nom, e.prenom, i.suffixe_homonyme,
                  c.nom AS "classe?", a.libelle AS annee
             FROM inscription i
             JOIN eleve e ON e.id = i.eleve_id
             JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
             JOIN annee a ON a.id = s.annee_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.id = ANY($1) AND i.ecole_id = $2 AND i.deleted_at IS NULL"#,
        &ids,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let annee = match infos.first() {
        Some(r) if infos.len() == inscriptions.len() => r.annee_scolaire_id,
        _ => {
            return Err(Erreur::validation(
                "INSCRIPTION_INCONNUE",
                "Cette inscription n'existe pas.",
            ));
        }
    };
    if infos.iter().any(|r| r.annee_scolaire_id != annee) {
        return Err(Erreur::validation(
            "RECU_UNE_ANNEE",
            "Un reçu ne règle qu'une année scolaire : encaisser les arriérés à part.",
        ));
    }
    let mut eleves = Vec::new();
    let mut libelles: Vec<(FraisId, String)> = Vec::new();
    let mut restes_choisis: Vec<i64> = Vec::new();
    for i in inscriptions {
        let r = infos.iter().find(|r| r.id == i.0).expect("lue plus haut");
        let c = compte::compte(pool, ctx, *i, le).await?;
        libelles.extend(c.frais.iter().map(|f| (f.id, f.libelle.clone())));
        restes_choisis.extend(
            c.frais
                .iter()
                .filter(|f| f.statut == StatutFrais::Actif && f.restant > 0)
                .filter(|f| choisis.is_none_or(|ch| ch.contains(&f.id)))
                .map(|f| f.restant),
        );
        let frais = c
            .frais
            .iter()
            .filter(|f| f.statut == StatutFrais::Actif)
            .map(|f| {
                let en_retard =
                    f.impaye > 0 || f.echeances.iter().any(|e| e.etat == EtatEcheance::EnRetard);
                FraisACaisse {
                    frais: f.id,
                    choisi: f.restant > 0 && choisis.is_none_or(|c| c.contains(&f.id)),
                    libelle: f.libelle.clone(),
                    du: gnf(f.montant_initial - f.total_reductions),
                    verse: gnf(f.verse),
                    reste: gnf(f.restant),
                    etat: if f.restant <= 0 {
                        "Réglé"
                    } else if en_retard {
                        "En retard"
                    } else {
                        "À payer"
                    },
                    en_retard: f.restant > 0 && en_retard,
                    regle: f.restant <= 0,
                }
            })
            .collect();
        // L'année se dit quand ce n'est pas celle où l'on travaille.
        let classe = match (&r.classe, travail.as_ref().is_some_and(|t| t.0.0 == annee)) {
            (c, true) => c.clone(),
            (Some(c), false) => Some(format!("{c} · {}", r.annee)),
            (None, false) => Some(r.annee.clone()),
        };
        let mut autres_annees = Vec::new();
        if inscriptions.len() == 1 {
            for a in sqlx::query!(
                "SELECT i.id, a.libelle FROM inscription i
                   JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                   JOIN annee a ON a.id = s.annee_id
                  WHERE i.eleve_id = $1 AND i.ecole_id = $2 AND i.annee_scolaire_id <> $3
                    AND i.deleted_at IS NULL
                    AND EXISTS (SELECT 1 FROM frais_du f WHERE f.inscription_id = i.id
                                   AND f.statut = 'actif' AND f.deleted_at IS NULL)
                  ORDER BY s.date_debut, i.date_entree",
                r.eleve_id,
                ctx.ecole_id.0,
                annee
            )
            .fetch_all(&mut *cx)
            .await?
            {
                let reste = compte::compte(pool, ctx, InscriptionId(a.id), le)
                    .await?
                    .restant;
                if reste > 0 {
                    autres_annees.push(AutreAnnee {
                        inscription: InscriptionId(a.id),
                        phrase: format!("Pour {}, il reste {} à payer.", a.libelle, gnf(reste)),
                        bouton: format!("Voir {}", a.libelle),
                    });
                }
            }
        }
        eleves.push(EleveEncaisse {
            autres_annees,
            inscription: *i,
            nom_affiche: nom_affiche(&r.nom, &r.prenom, r.suffixe_homonyme),
            classe,
            frais,
            reste: reste_phrase(c.restant),
            reste_gnf: c.restant,
            retard: (c.impaye > 0).then(|| format!("dont {} en retard", gnf(c.impaye))),
        });
    }
    let reste_total_gnf: i64 = eleves.iter().map(|e| e.reste_gnf).sum();
    let reste_choisi_gnf: i64 = restes_choisis.iter().sum();
    let titre = match eleves.as_slice() {
        [e] => match &e.classe {
            Some(c) => format!("{} · {c}", e.nom_affiche),
            None => e.nom_affiche.clone(),
        },
        v => format!("{} élèves sur le même reçu", v.len()),
    };
    let mut modes: Vec<ModeCaisse> = crate::finances::lecture::modes_acceptes(pool, ctx)
        .await?
        .into_iter()
        .map(|m| ModeCaisse {
            code: m.code,
            libelle: m.libelle,
            reference_obligatoire: m.reference_obligatoire,
        })
        .collect();
    if let Some(i) = modes.iter().position(|m| m.code == "ESPECES") {
        let especes = modes.remove(i);
        modes.insert(0, especes);
    }
    let payeur = sqlx::query!(
        r#"SELECT t.id, t.prenom || ' ' || upper(t.nom) AS "nom!"
             FROM tutelle tu JOIN tuteur t ON t.id = tu.tuteur_id
            WHERE tu.inscription_id = $1 AND tu.deleted_at IS NULL AND t.deleted_at IS NULL
            ORDER BY tu.contact_principal DESC, t.nom, t.prenom, t.id
            LIMIT 1"#,
        inscriptions[0].0
    )
    .fetch_optional(&mut *cx)
    .await?;
    let (mut repartition, mut depassement, mut envoi) = (Vec::new(), None, None);
    if let Some(m) = montant.filter(|m| *m > 0) {
        let r = caisse::repartition_parmi(pool, ctx, inscriptions, m, choisis).await?;
        repartition = r
            .lignes
            .iter()
            .map(|l| LigneRepartie {
                eleve: eleves
                    .iter()
                    .find(|e| e.inscription == l.inscription)
                    .map_or_else(String::new, |e| e.nom_affiche.clone()),
                libelle: libelles
                    .iter()
                    .find(|x| x.0 == l.frais)
                    .map_or_else(|| l.type_frais.clone(), |x| x.1.clone()),
                montant: gnf(l.montant),
            })
            .collect();
        if r.reste_a_placer > 0 {
            depassement = Some(if reste_total_gnf == 0 {
                "Tout est déjà réglé : rien à encaisser.".to_owned()
            } else if reste_choisi_gnf == 0 {
                "Cocher au moins un frais à régler.".to_owned()
            } else if choisis.is_some() && reste_choisi_gnf < reste_total_gnf {
                format!(
                    "Il ne reste que {} à payer sur les frais cochés.",
                    gnf(reste_choisi_gnf)
                )
            } else {
                format!("Il ne reste que {} à payer.", gnf(reste_choisi_gnf))
            });
        } else if !r.lignes.is_empty() {
            envoi = Some(EnvoiPaiement {
                annee: AnneeScolaireId(annee),
                montant: m,
                lignes: r
                    .lignes
                    .iter()
                    .map(|l| Ligne {
                        frais: l.frais,
                        montant: l.montant,
                    })
                    .collect(),
            });
        }
    }
    Ok(Encaissement {
        titre,
        eleves,
        reste_total: reste_phrase(reste_total_gnf),
        reste_total_gnf,
        reste_choisi: format!("Tout régler : {}", gnf(reste_choisi_gnf)),
        reste_choisi_gnf,
        modes,
        payeur_propose: payeur.as_ref().map_or_else(String::new, |p| p.nom.clone()),
        tuteur: payeur.map(|p| TuteurId(p.id)),
        repartition,
        depassement,
        bouton: envoi
            .as_ref()
            .map(|e| format!("Encaisser {}", gnf(e.montant))),
        envoi,
    })
}

fn reste_phrase(reste: i64) -> String {
    if reste > 0 {
        format!("Reste à payer : {}", gnf(reste))
    } else {
        "Tout est réglé.".to_owned()
    }
}

// --- Le reçu ----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneDeRecu {
    /// « CAMARA Aïssatou · CM2 A ».
    pub eleve: String,
    pub libelle: String,
    pub montant: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RecuAEcran {
    pub ecole: String,
    /// « Reçu n° E01-P01-2026-0001 ».
    pub numero: String,
    pub date: String,
    pub montant: String,
    /// « Cent mille francs guinéens ».
    pub en_lettres: String,
    /// « Espèces », « Orange Money · réf. 123 ».
    pub mode: String,
    pub payeur: String,
    pub encaisse_par: String,
    pub lignes: Vec<LigneDeRecu>,
    /// Le papier porte « DUPLICATA » (D66).
    pub duplicata: bool,
    /// « Annulé : erreur de montant ».
    pub annule: Option<String>,
}

/// Le reçu à l'écran ; avec `imprimer`, l'impression est comptée (la deuxième est un
/// duplicata, D66).
pub async fn recu(
    pool: &PgPool,
    ctx: &Contexte,
    paiement: PaiementId,
    imprimer: bool,
) -> Result<RecuAEcran, Erreur> {
    let r = if imprimer {
        caisse::imprimer_recu(pool, ctx, paiement).await?
    } else {
        caisse::recu(pool, ctx, paiement).await?
    };
    Ok(RecuAEcran {
        ecole: r.ecole,
        numero: format!("Reçu n° {}", r.numero),
        date: date_fr(r.date),
        montant: gnf(r.montant),
        en_lettres: r.montant_en_lettres,
        mode: match r.reference {
            Some(x) => format!("{} · réf. {x}", r.mode),
            None => r.mode,
        },
        payeur: r.payeur,
        encaisse_par: r.encaisse_par,
        lignes: r
            .lignes
            .into_iter()
            .map(|l| LigneDeRecu {
                eleve: match l.classe {
                    Some(c) => format!("{} · {c}", nom_affiche(&l.nom, &l.prenom, None)),
                    None => nom_affiche(&l.nom, &l.prenom, None),
                },
                libelle: l.type_frais,
                montant: gnf(l.montant),
            })
            .collect(),
        duplicata: r.duplicata,
        annule: r
            .motif_annulation
            .filter(|_| r.statut == domaine::enums::StatutPaiement::Annule)
            .map(|m| format!("Annulé : {m}")),
    })
}
