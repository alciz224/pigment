//! « Clôturer la période » (B27, D-086) : ce qui manque encore, classe par classe, puis la
//! clôture, qui fait tous les bulletins (D43) ; ensuite, rouvrir une classe pour corriger et
//! terminer sa réouverture (D46).

use std::collections::BTreeMap;

use domaine::id::{CalendrierPeriodeId, ClasseId, ReouvertureId};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::conduite::PeriodeChoix;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::evaluation::bulletins::reouvertures;
use crate::evaluation::periodes::{
    cloturer_en_acceptant, fermer_reouverture, notes_manquantes, rouvrir_periode,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupeCloture {
    #[default]
    Toutes,
    ACompleter,
    Pretes,
    Rouvertes,
    SansBulletin,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DemandeCloture {
    pub periode: Option<CalendrierPeriodeId>,
    pub groupe: Option<GroupeCloture>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CarteCloture {
    pub groupe: GroupeCloture,
    pub titre: &'static str,
    pub nombre: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

/// Le bouton « Clôturer » et ce qu'il faut savoir avant de le presser.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ACloturer {
    pub a_savoir: Vec<String>,
    pub bouton: String,
    /// À renvoyer tel quel : ce que la personne a vu et accepte.
    pub manquantes_vues: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReouvertureEnCours {
    pub reouverture: ReouvertureId,
    /// « Rouverte le 05/01/2027 par Mamadou Camara : note oubliée ».
    pub phrase: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseCloture {
    pub classe: ClasseId,
    pub libelle: String,
    /// « 42 bulletins à faire », « 42 bulletins ».
    pub etat: String,
    pub ton: &'static str,
    /// Ce qui demande attention, une phrase par ligne.
    pub manques: Vec<String>,
    /// Pour information : matières jamais évaluées, réouvertures passées.
    pub infos: Vec<String>,
    pub en_cours: Option<ReouvertureEnCours>,
    pub peut_rouvrir: bool,
    pub peut_terminer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranCloture {
    pub titre: &'static str,
    pub resume: String,
    pub periodes: Vec<PeriodeChoix>,
    pub periode: Option<CalendrierPeriodeId>,
    pub cloturee: bool,
    pub nature: String,
    pub a_cloturer: Option<ACloturer>,
    /// Ce que fait « Rouvrir », pour qui le peut.
    pub rouvrir_a_savoir: Vec<&'static str>,
    pub cartes: Vec<CarteCloture>,
    pub classes: Vec<ClasseCloture>,
    pub vide: Option<String>,
    pub filtre: bool,
    pub bloque: Option<&'static str>,
    pub fait: Option<String>,
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

/// « Dictée, Lecture et 3 autres » : une ligne reste une ligne.
fn liste(noms: &[String]) -> String {
    if noms.len() <= 4 {
        return noms.join(", ");
    }
    format!("{} et {} autres", noms[..3].join(", "), noms.len() - 3)
}

struct Classe {
    id: Uuid,
    nom: String,
    /// Élèves présents le dernier jour de la période (D-022 point 2).
    attendus: i64,
    bulletins: i64,
    evaluee: bool,
    sans_evaluation: Vec<String>,
}

pub async fn ecran_cloture(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeCloture,
    le: Date,
) -> Result<EcranCloture, Erreur> {
    let mut cx = pool.acquire().await?;
    let droits = droits::de(&mut cx, ctx).await?;
    let a = |p: &str| droits.exiger(p).is_ok();
    let (peut_cloturer, peut_rouvrir, peut_terminer) = (
        a("periode.cloturer"),
        a("reouverture.ouvrir"),
        a("reouverture.fermer"),
    );
    if !peut_rouvrir && !peut_terminer {
        droits.exiger("periode.cloturer")?;
    }
    let groupe = d.groupe.unwrap_or_default();
    let mut e = EcranCloture {
        titre: "Clôturer la période",
        resume: String::new(),
        periodes: Vec::new(),
        periode: None,
        cloturee: false,
        nature: String::new(),
        a_cloturer: None,
        rouvrir_a_savoir: Vec::new(),
        cartes: Vec::new(),
        classes: Vec::new(),
        vide: None,
        filtre: groupe != GroupeCloture::Toutes,
        bloque: None,
        fait: None,
    };
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        e.bloque = Some("L'année scolaire n'est pas encore ouverte.");
        return Ok(e);
    };
    let periodes = sqlx::query!(
        r#"SELECT cp.id, ph.libelle, y.libelle AS cycle, y.id AS cycle_id, cp.date_debut,
                  cp.date_fin, cp.cloturee
             FROM calendrier_periode cp
             JOIN calendrier k ON k.id = cp.calendrier_id AND k.deleted_at IS NULL
             JOIN cycle y ON y.id = k.cycle_id
             JOIN periode ph ON ph.id = cp.periode_id
            WHERE cp.ecole_id = $1 AND cp.annee_scolaire_id = $2 AND cp.deleted_at IS NULL
            ORDER BY cp.date_debut, y.ordre"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    // La période demandée ; sinon la première commencée et pas clôturée ; sinon la dernière
    // clôturée ; sinon la première.
    let Some(p) = d
        .periode
        .and_then(|v| periodes.iter().find(|p| p.id == v.0))
        .or_else(|| periodes.iter().find(|p| !p.cloturee && p.date_debut <= le))
        .or_else(|| periodes.iter().rev().find(|p| p.cloturee))
        .or(periodes.first())
    else {
        e.bloque = Some("Le calendrier de l'année n'a pas encore de période.");
        return Ok(e);
    };
    let plusieurs_cycles = periodes.iter().any(|x| x.cycle_id != p.cycle_id);
    let nom = |libelle: &str, cycle: &str| {
        if plusieurs_cycles {
            format!("{cycle} · {libelle}")
        } else {
            libelle.to_owned()
        }
    };
    e.periodes = periodes
        .iter()
        .map(|r| PeriodeChoix {
            periode: CalendrierPeriodeId(r.id),
            libelle: format!(
                "{} · du {} au {}{}",
                nom(&r.libelle, &r.cycle),
                date_fr(r.date_debut),
                date_fr(r.date_fin),
                if r.cloturee {
                    " · clôturée"
                } else if (r.date_debut..=r.date_fin).contains(&le) {
                    " · en cours"
                } else if r.date_fin < le {
                    " · à clôturer"
                } else {
                    ""
                }
            ),
        })
        .collect();
    let periode = CalendrierPeriodeId(p.id);
    e.periode = Some(periode);
    e.cloturee = p.cloturee;

    let classes: Vec<Classe> = sqlx::query!(
        r#"SELECT c.id, c.nom,
                  (SELECT count(*) FROM inscription i
                    WHERE i.classe_id = c.id AND i.deleted_at IS NULL AND i.date_entree <= $4
                      AND (i.date_sortie IS NULL OR i.date_sortie >= $4)) AS "attendus!",
                  (SELECT count(*) FROM bulletin b
                    WHERE b.classe_id = c.id AND b.calendrier_periode_id = $3
                      AND b.statut = 'valide' AND b.deleted_at IS NULL) AS "bulletins!",
                  EXISTS (SELECT 1 FROM evaluation e
                           WHERE e.classe_id = c.id AND e.calendrier_periode_id = $3
                             AND e.compte_dans_moyenne AND e.deleted_at IS NULL) AS "evaluee!",
                  ARRAY(SELECT m.libelle FROM attribution t
                          JOIN programme g ON g.id = t.programme_id
                          JOIN matiere m ON m.id = g.matiere_id
                         WHERE t.classe_id = c.id AND t.deleted_at IS NULL
                           AND NOT EXISTS (SELECT 1 FROM evaluation e
                                            WHERE e.attribution_id = t.id AND e.deleted_at IS NULL
                                              AND e.compte_dans_moyenne
                                              AND e.calendrier_periode_id = $3)
                         ORDER BY m.libelle) AS "sans_evaluation!: Vec<String>"
             FROM classe c JOIN niveau v ON v.id = c.niveau_id
            WHERE c.annee_scolaire_id = $1 AND c.cycle_id = $2 AND c.ecole_id = $5
              AND c.deleted_at IS NULL
            ORDER BY v.ordre, c.nom, c.id"#,
        annee.0,
        p.cycle_id,
        p.id,
        p.date_fin,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Classe {
        id: r.id,
        nom: r.nom,
        attendus: r.attendus,
        bulletins: r.bulletins,
        evaluee: r.evaluee,
        sans_evaluation: r.sans_evaluation,
    })
    .collect();
    let mut manquantes: BTreeMap<Uuid, (i64, Vec<String>)> = BTreeMap::new();
    for m in notes_manquantes(&mut cx, p.id).await? {
        let v = manquantes.entry(m.classe.0).or_default();
        v.0 += m.nombre;
        v.1.push(format!("{} ({})", m.matiere, m.nombre));
    }
    drop(cx);
    let ouvertures = reouvertures(pool, ctx, periode).await?;
    let mut rouvertes: BTreeMap<Uuid, ReouvertureEnCours> = BTreeMap::new();
    let mut passees: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for r in ouvertures {
        let phrase = |fin: &str| {
            format!(
                "Rouverte le {} par {}{fin} : {}",
                date_fr(r.ouverte_le.date()),
                r.ouverte_par,
                r.motif
            )
        };
        match r.fermee_le {
            None => {
                rouvertes.insert(
                    r.classe.0,
                    ReouvertureEnCours {
                        reouverture: r.id,
                        phrase: phrase(""),
                    },
                );
            }
            Some(f) => passees
                .entry(r.classe.0)
                .or_default()
                .push(phrase(&format!(", terminée le {}", date_fr(f.date())))),
        }
    }

    // Ce qui compte : les classes qui ont des élèves à la fin, ou déjà des bulletins.
    let suivies: Vec<&Classe> = classes
        .iter()
        .filter(|c| {
            c.attendus > 0
                || c.bulletins > 0
                || rouvertes.contains_key(&c.id)
                || manquantes.contains_key(&c.id)
        })
        .collect();
    let notes_de = |c: &Classe| manquantes.get(&c.id).map_or(0, |m| m.0);
    let a_completer = |c: &Classe| notes_de(c) > 0 || !c.evaluee;
    let sans_bulletin = |c: &Classe| !rouvertes.contains_key(&c.id) && c.bulletins < c.attendus;
    let dans = |c: &Classe, g: GroupeCloture| match g {
        GroupeCloture::Toutes => true,
        GroupeCloture::ACompleter => !p.cloturee && a_completer(c),
        GroupeCloture::Pretes => !p.cloturee && !a_completer(c),
        GroupeCloture::Rouvertes => rouvertes.contains_key(&c.id),
        GroupeCloture::SansBulletin => p.cloturee && sans_bulletin(c),
    };
    let combien = |g| suivies.iter().filter(|c| dans(c, g)).count() as i64;
    let carte = |g, titre, detail: String, ton| CarteCloture {
        groupe: g,
        titre,
        nombre: nombre(combien(g)),
        detail,
        ton,
        actif: groupe == g,
    };
    let bulletins: i64 = suivies.iter().map(|c| c.bulletins).sum();
    let attendus: i64 = suivies.iter().map(|c| c.attendus).sum();
    // Toutes les notes manquantes du cycle : c'est ce nombre que la clôture vérifie.
    let total: i64 = manquantes.values().map(|m| m.0).sum();
    let pas_commencee = !p.cloturee && p.date_debut > le;
    e.cartes = if p.cloturee {
        let mut v = vec![carte(
            GroupeCloture::Toutes,
            "Classes",
            pluriel(bulletins, "bulletin", "bulletins"),
            "neutre",
        )];
        let n = combien(GroupeCloture::Rouvertes);
        v.push(carte(
            GroupeCloture::Rouvertes,
            "Rouvertes",
            "à corriger, puis terminer".into(),
            if n > 0 { "attention" } else { "bon" },
        ));
        if combien(GroupeCloture::SansBulletin) > 0 || groupe == GroupeCloture::SansBulletin {
            v.push(carte(
                GroupeCloture::SansBulletin,
                "Bulletins en attente",
                "un élève au moins".into(),
                "attention",
            ));
        }
        v
    } else {
        let n = combien(GroupeCloture::ACompleter);
        vec![
            carte(
                GroupeCloture::Toutes,
                "Classes",
                pluriel(attendus, "bulletin à faire", "bulletins à faire"),
                "neutre",
            ),
            carte(
                GroupeCloture::ACompleter,
                "À compléter",
                pluriel(total, "note manque", "notes manquent"),
                if n > 0 { "attention" } else { "bon" },
            ),
            carte(
                GroupeCloture::Pretes,
                "Prêtes",
                "toutes les notes saisies".into(),
                "bon",
            ),
        ]
    };
    let nom_periode = nom(&p.libelle, &p.cycle);
    e.resume = if p.cloturee {
        format!(
            "{nom_periode} · {}",
            pluriel(bulletins, "bulletin fait", "bulletins faits")
        )
    } else {
        format!(
            "{nom_periode} · {}",
            match total {
                0 => "toutes les notes attendues sont saisies".into(),
                n => pluriel(n, "note manque encore", "notes manquent encore"),
            }
        )
    };
    e.nature = if p.cloturee {
        "Période clôturée : les bulletins ne changent plus. Pour corriger, on rouvre une classe."
            .into()
    } else if pas_commencee {
        format!("Cette période commence le {}.", date_fr(p.date_debut))
    } else if p.date_fin >= le {
        format!(
            "Période en cours jusqu'au {}. Elle peut se clôturer un peu avant, pour le conseil de classe.",
            date_fr(p.date_fin)
        )
    } else {
        "La période est finie : la clôture fait les bulletins de toutes les classes.".into()
    };
    if peut_cloturer && !p.cloturee && !pas_commencee && attendus > 0 {
        let mut a_savoir = vec![format!(
            "{} pour {}.",
            pluriel(attendus, "bulletin sera fait", "bulletins seront faits"),
            pluriel(
                suivies.iter().filter(|c| c.attendus > 0).count() as i64,
                "classe",
                "classes"
            )
        )];
        if total > 0 {
            a_savoir.push(format!(
                "{} dans aucune moyenne.",
                pluriel(
                    total,
                    "note manque : elle ne comptera",
                    "notes manquent : elles ne compteront"
                )
            ));
        }
        let vides: Vec<String> = suivies
            .iter()
            .filter(|c| !c.evaluee && c.attendus > 0)
            .map(|c| c.nom.clone())
            .collect();
        if !vides.is_empty() {
            a_savoir.push(format!(
                "Sans aucune évaluation, donc sans moyenne : {}.",
                liste(&vides)
            ));
        }
        let partielles: Vec<String> = suivies
            .iter()
            .filter(|c| c.evaluee && c.attendus > 0 && !c.sans_evaluation.is_empty())
            .map(|c| c.nom.clone())
            .collect();
        if !partielles.is_empty() {
            a_savoir.push(format!(
                "Des matières sans évaluation ne compteront pas dans la moyenne : {}.",
                liste(&partielles)
            ));
        }
        if p.date_fin > le {
            a_savoir.push(format!(
                "La période finit le {} : les absences et les sanctions d'ici là ne seront pas sur les bulletins.",
                date_fr(p.date_fin)
            ));
        }
        a_savoir.push(
            "Ensuite, les notes et les absences de cette période ne se corrigent qu'en rouvrant une classe, ce que seul le directeur peut faire."
                .into(),
        );
        a_savoir.push(
            "Les parents verront les bulletins sur leur portail, sauf si un impayé les retient."
                .into(),
        );
        e.a_cloturer = Some(ACloturer {
            a_savoir,
            bouton: match total {
                0 => "Clôturer et faire les bulletins".into(),
                1 => "Clôturer malgré 1 note manquante".into(),
                n => format!("Clôturer malgré {} notes manquantes", nombre(n)),
            },
            manquantes_vues: total,
        });
    }
    if peut_rouvrir && p.cloturee {
        e.rouvrir_a_savoir = vec![
            "Les bulletins de la classe sont annulés (gardés dans l'historique) ; les parents ne les voient plus.",
            "Les élèves passés de cette classe à une autre sont compris. Les autres classes ne bougent pas.",
            "Une fois les notes corrigées, « Terminer » refait les bulletins ; les appréciations sont reprises.",
        ];
    }
    let reouverture_ailleurs = !rouvertes.is_empty();
    e.classes = suivies
        .iter()
        .filter(|c| dans(c, groupe))
        .map(|c| {
            let en_cours = rouvertes.get(&c.id).cloned();
            let ouverte = !p.cloturee || en_cours.is_some();
            let mut manques = Vec::new();
            let mut infos = Vec::new();
            if ouverte {
                if let Some((n, matieres)) = manquantes.get(&c.id) {
                    manques.push(format!(
                        "{} : {}",
                        pluriel(*n, "note manque", "notes manquent"),
                        liste(matieres)
                    ));
                }
                if !c.evaluee {
                    manques.push("Aucune évaluation cette période".into());
                } else if !c.sans_evaluation.is_empty() {
                    infos.push(format!("Sans évaluation : {}", liste(&c.sans_evaluation)));
                }
            }
            if p.cloturee && sans_bulletin(c) {
                manques.push(format!(
                    "{} : {}",
                    pluriel(
                        c.attendus - c.bulletins,
                        "élève sans bulletin",
                        "élèves sans bulletin"
                    ),
                    if reouverture_ailleurs {
                        "refait à la fin de la réouverture de son ancienne classe, ou en rouvrant celle-ci"
                    } else {
                        "rouvrir la classe, puis terminer, pour le faire"
                    }
                ));
            }
            infos.extend(passees.get(&c.id).cloned().unwrap_or_default());
            ClasseCloture {
                classe: ClasseId(c.id),
                libelle: c.nom.clone(),
                etat: if en_cours.is_some() {
                    pluriel(c.attendus, "bulletin à refaire", "bulletins à refaire")
                } else if p.cloturee {
                    pluriel(c.bulletins, "bulletin", "bulletins")
                } else {
                    pluriel(c.attendus, "bulletin à faire", "bulletins à faire")
                },
                ton: if en_cours.is_some() || !manques.is_empty() {
                    "attention"
                } else {
                    "bon"
                },
                manques,
                infos,
                peut_rouvrir: peut_rouvrir && p.cloturee && en_cours.is_none(),
                peut_terminer: peut_terminer && en_cours.is_some(),
                en_cours,
            }
        })
        .collect();
    if e.classes.is_empty() {
        e.vide = Some(
            match groupe {
                _ if suivies.is_empty() => "Aucune classe n'a d'élève à cette période.",
                GroupeCloture::ACompleter => "Rien à compléter : toutes les classes sont prêtes.",
                GroupeCloture::Pretes => "Aucune classe n'est encore prête.",
                GroupeCloture::Rouvertes => "Aucune classe rouverte.",
                GroupeCloture::SansBulletin => "Tous les élèves ont leur bulletin.",
                GroupeCloture::Toutes => "Aucune classe n'a d'élève à cette période.",
            }
            .into(),
        );
    }
    Ok(e)
}

async fn revoir(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    le: Date,
    fait: String,
) -> Result<EcranCloture, Erreur> {
    let d = DemandeCloture {
        periode: Some(periode),
        groupe: None,
    };
    let mut e = ecran_cloture(pool, ctx, &d, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

/// Clôture en acceptant les notes manquantes que la personne a vues, pas davantage.
pub async fn cloturer(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    manquantes_vues: i64,
    le: Date,
) -> Result<EcranCloture, Erreur> {
    let debut = sqlx::query_scalar!(
        "SELECT date_debut FROM calendrier_periode
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        periode.0,
        ctx.ecole_id.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable { entite: "periode" })?;
    if debut > le {
        return Err(Erreur::metier(
            "PERIODE_PAS_COMMENCEE",
            format!("Cette période commence le {}.", date_fr(debut)),
        ));
    }
    let b = cloturer_en_acceptant(pool, ctx, periode, manquantes_vues.max(0)).await?;
    let fait = format!(
        "Période clôturée : {}.",
        pluriel(b.bulletins, "bulletin fait", "bulletins faits")
    );
    revoir(pool, ctx, periode, le, fait).await
}

/// Rouvre la période pour une classe (D43 : le directeur, avec un motif).
pub async fn rouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    classe: ClasseId,
    motif: &str,
    le: Date,
) -> Result<EcranCloture, Erreur> {
    let r = rouvrir_periode(pool, ctx, periode, classe, motif).await?;
    let fait = format!(
        "Classe rouverte : {}. Corriger les notes, puis terminer.",
        pluriel(r.bulletins_annules, "bulletin annulé", "bulletins annulés")
    );
    revoir(pool, ctx, periode, le, fait).await
}

/// Termine la réouverture : les bulletins sont refaits (D46).
pub async fn terminer(
    pool: &PgPool,
    ctx: &Contexte,
    periode: CalendrierPeriodeId,
    reouverture: ReouvertureId,
    le: Date,
) -> Result<EcranCloture, Erreur> {
    let f = fermer_reouverture(pool, ctx, reouverture).await?;
    let mut fait = format!(
        "Réouverture terminée : {}.",
        pluriel(f.bulletins, "bulletin refait", "bulletins refaits")
    );
    let n = f.decisions_a_revoir.len() as i64;
    if n > 0 {
        fait.push_str(&format!(
            " {} : la moyenne a pu changer.",
            pluriel(
                n,
                "décision de fin d'année à revoir",
                "décisions de fin d'année à revoir"
            )
        ));
    }
    if f.examens_blancs_refaits > 0 {
        fait.push_str(&format!(
            " {} avec les nouvelles notes.",
            pluriel(
                i64::from(f.examens_blancs_refaits),
                "examen blanc refait",
                "examens blancs refaits"
            )
        ));
    }
    revoir(pool, ctx, periode, le, fait).await
}
