//! D-115 : le détail d'un élève sur le portail. Chaque page est écrite par le moteur ; ici, on lit
//! ce qu'une famille y lira, et ce qu'elle n'y lira jamais.

mod commun;

use coeur::Erreur;
use coeur::acces::affectations::ajuster_permission;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, Quand, faire_l_appel};
use coeur::assiduite::dispenses::{DemandeDispense, accorder_dispense};
use coeur::assiduite::{DemandeJourSansCours, declarer_jour_sans_cours};
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::evaluation::bulletins::{apprecier_bulletin, bulletins as bulletins_de};
use coeur::evaluation::creer_evaluation;
use coeur::evaluation::periodes::{fermer_reouverture, rouvrir_periode};
use coeur::finances::impayes::{DemandePolitique, poser_politique};
use coeur::portail::dossier::{DossierEleve, LignePage, PagePortail, dossier, page};
use coeur::portail::lecture;
use coeur::portail::rattachement::FicheCompte;
use coeur::scolarite::changement::changer_de_classe;
use coeur::vues::bulletins::feuille;
use commun::executer;
use commun::notes::{
    code, demande, evaluation, notee, noter, ouvrir_la_caisse, preparer, statut, une_annee_notee,
};
use commun::portail::{appel, compte, manque, mere, payer, recu, reinscrit};
use domaine::enums::{
    Consequence, DemiJournee, Justificatif, MotifJourSansCours, StatutNote, TypeAbsence,
};
use domaine::id::{BulletinId, EleveId, InscriptionId, UtilisateurId};
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::{date, datetime};
use uuid::Uuid;

/// Un lundi de cours (l'emploi du temps d'essai n'a que des lundis).
const LUNDI: OffsetDateTime = datetime!(2026-11-02 18:00 UTC);

/// L'école accepte l'explication d'une absence.
const JUSTIFIER: &str = "UPDATE absence SET statut = 'justifiee', justificatif = 'autre', decidee_par = modifie_par, decidee_le = now(),
                motif_absence_id = (SELECT id FROM motif_absence WHERE code = 'MALADIE')";

async fn lire(
    pool: &PgPool,
    u: UtilisateurId,
    i: InscriptionId,
    nom: &str,
    choix: Option<&str>,
    quand: OffsetDateTime,
) -> PagePortail {
    page(pool, u, i, nom, choix, quand).await.expect("page")
}

fn ordinaire(t: &str) -> String {
    t.replace('\u{a0}', " ")
}

/// « titre | détail | mot | valeur sous-valeur | état | ton », ce qui est vide en « - ».
fn dire(l: &LignePage) -> String {
    let o = |x: &Option<String>| x.clone().unwrap_or_else(|| "-".into());
    let valeur = match (&l.valeur, &l.sous_valeur) {
        (Some(v), Some(s)) => format!("{v} {s}"),
        (v, _) => o(v),
    };
    ordinaire(&format!(
        "{} | {} | {} | {valeur} | {} | {}",
        l.titre,
        o(&l.detail),
        o(&l.mot),
        o(&l.etat),
        l.ton
    ))
}

fn groupe(p: &PagePortail, n: usize) -> (String, Vec<String>) {
    let g = &p.groupes[n];
    (g.titre.clone(), g.lignes.iter().map(dire).collect())
}

fn chiffres(p: &PagePortail) -> Vec<String> {
    p.chiffres
        .iter()
        .map(|c| {
            ordinaire(&format!(
                "{} : {} ({}) {}",
                c.titre,
                c.valeur,
                c.detail.as_deref().unwrap_or("-"),
                c.ton
            ))
        })
        .collect()
}

/// D-061 point 6, D31, D32, D40 : le type et la période toujours dits, chaque note sur son
/// barème, ce qui compte et ce qui ne compte pas.
#[sqlx::test(migrations = false)]
async fn les_notes_d_une_periode(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    let p = lire(&pool, elle, bah, "note", None, LUNDI).await;
    assert_eq!(p.titre, "Notes");
    assert_eq!(p.eleve, "Aïssatou BAH");
    assert_eq!(p.classe, "CM2 A · 2026-2027");
    assert_eq!(p.vide.as_deref(), Some("Pas encore de note cette année."));
    assert!(p.groupes.is_empty() && p.choix.is_empty() && p.ancien);

    let d = |a, t: &str, libelle: &str, jour, sur: &str| demande(a, t, libelle, jour, sur);
    let mut poses = Vec::new();
    for x in [
        d(m.maths, "DEVOIR", "Contrôle", date!(2026 - 10 - 15), "20"),
        d(m.francais, "DEVOIR", "devoir", date!(2026 - 10 - 20), "10"),
        d(m.francais, "COMPO", "Dictée", date!(2026 - 10 - 21), "20"),
        d(m.maths, "COMPO", "Composition", date!(2026 - 10 - 22), "20"),
        d(m.maths, "DEVOIR", "Fractions", date!(2026 - 10 - 23), "20"),
        d(m.maths, "DEVOIR", "Vide", date!(2026 - 10 - 24), "20"),
    ] {
        poses.push(
            creer_evaluation(&pool, &m.ctx, &x)
                .await
                .expect("évaluation"),
        );
    }
    let mut exercice = d(
        m.maths,
        "DEVOIR",
        "Pour s'exercer",
        date!(2026 - 10 - 26),
        "20",
    );
    exercice.compte_dans_moyenne = false;
    let exercice = creer_evaluation(&pool, &m.ctx, &exercice)
        .await
        .expect("exercice");
    noter(&pool, &m.ctx, poses[0], &[notee(bah, "14,5")]).await;
    noter(&pool, &m.ctx, poses[1], &[notee(bah, "4")]).await;
    noter(&pool, &m.ctx, poses[2], &[statut(bah, StatutNote::Absent)]).await;
    // Malade le 22, dispensé le 23 : l'école l'a écrit, les notes le suivent.
    appel(
        &pool,
        &m,
        datetime!(2026-10-22 08:00 UTC),
        DemiJournee::Matin,
        vec![manque(bah, TypeAbsence::Absence, None)],
    )
    .await;
    executer(&pool, JUSTIFIER).await;
    accorder_dispense(
        &pool,
        &m.ctx,
        &DemandeDispense {
            inscription: bah,
            matiere: "MATH".into(),
            date_debut: date!(2026 - 10 - 23),
            date_fin: date!(2026 - 10 - 23),
            motif: "Bras cassé".into(),
            justificatif: Justificatif::CertificatMedical,
        },
    )
    .await
    .expect("dispense");
    for (e, s) in [
        (poses[3], StatutNote::AbsentJustifie),
        (poses[4], StatutNote::Dispense),
    ] {
        noter(&pool, &m.ctx, e, &[statut(bah, s)]).await;
    }
    noter(&pool, &m.ctx, exercice, &[notee(bah, "10")]).await;
    // La note d'une autre élève n'est jamais là (D79).
    noter(&pool, &m.ctx, poses[5], &[notee(m.eleves[1], "19")]).await;

    let p = lire(&pool, elle, bah, "note", None, LUNDI).await;
    assert_eq!(
        p.phrase.as_deref(),
        Some("La moyenne paraît sur le bulletin, à la fin de la période.")
    );
    assert!(p.choix.is_empty(), "une seule période : rien à choisir");
    assert_eq!(p.groupes[0].detail.as_deref(), Some("6 notes"));
    let (titre, lignes) = groupe(&p, 0);
    assert_eq!(titre, "1er trimestre");
    assert_eq!(
        lignes,
        [
            "Mathématiques | Devoir · Pour s'exercer · lundi 26/10/2026 | Ne compte pas dans la moyenne. | 10 sur 20 | - | bon",
            "Mathématiques | Devoir · Fractions · vendredi 23/10/2026 | Ne compte pas dans la moyenne. | - | Dispensée | neutre",
            "Mathématiques | Composition · jeudi 22/10/2026 | Absence justifiée : ne compte pas dans la moyenne. | - | Absente | neutre",
            "Français | Composition · Dictée · mercredi 21/10/2026 | Compte pour 0 tant que l'absence n'est pas justifiée. | - | Absente | attention",
            "Français | Devoir · mardi 20/10/2026 | - | 4 sur 10 | - | attention",
            "Mathématiques | Devoir · Contrôle · jeudi 15/10/2026 | - | 14,5 sur 20 | - | bon",
        ]
    );

    // Au deuxième trimestre, la dernière période s'ouvre ; l'autre se choisit.
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2027 - 01 - 12)).await;
    noter(&pool, &m.ctx, e, &[notee(bah, "9,75")]).await;
    let p = lire(
        &pool,
        elle,
        bah,
        "note",
        None,
        datetime!(2027-01-15 18:00 UTC),
    )
    .await;
    let ouverts: Vec<(&str, bool)> = p
        .choix
        .iter()
        .map(|c| (c.libelle.as_str(), c.actif))
        .collect();
    assert_eq!(ouverts, [("1er trimestre", false), ("2e trimestre", true)]);
    assert_eq!(p.groupes[0].lignes.len(), 1);
    let premier = p.choix[0].code.clone();
    let p = lire(&pool, elle, bah, "note", Some(&premier), LUNDI).await;
    assert_eq!((p.choix[0].actif, p.groupes[0].lignes.len()), (true, 6));
    // Un choix inconnu ne casse rien : la dernière période.
    let p = lire(&pool, elle, bah, "note", Some("n'importe"), LUNDI).await;
    assert!(p.choix[1].actif);
    // La dispense se lit avec les absences, sans son motif de santé (D-095 : il reste à l'école).
    let p = lire(&pool, elle, bah, "absences", None, LUNDI).await;
    assert_eq!(
        groupe(&p, 1),
        (
            "Dispenses".into(),
            vec!["Mathématiques | Le vendredi 23/10/2026 | - | - | - | neutre".into()]
        )
    );
    assert!(!format!("{p:?}").contains("Bras"));
}

/// D43, D44, D56, D68 : la liste, la feuille comme sur le papier, la classe rouverte, l'impayé.
#[sqlx::test(migrations = false)]
async fn les_bulletins(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    ouvrir_la_caisse(&pool, &m).await;
    let elle = mere(&pool, &m).await;
    let politique = DemandePolitique {
        annee: m.annee,
        consequence: Consequence::BloquerDelivranceBulletin,
        type_frais: Some("SCOLARITE".into()),
        jours_apres_echeance: 0,
        montant_minimum: None,
    };
    poser_politique(&pool, &m.ctx, &politique)
        .await
        .expect("politique");
    // En retard, mais aucun bulletin n'est fait : rien n'est retenu, on n'inquiète personne.
    let p = lire(&pool, elle, bah, "bulletins", None, LUNDI).await;
    assert_eq!(p.phrase, None);
    assert!(
        p.vide
            .as_deref()
            .is_some_and(|v| v.starts_with("Pas encore de bulletin.")),
        "{:?}",
        p.vide
    );

    // Une absence, imprimée sur le bulletin.
    appel(
        &pool,
        &m,
        datetime!(2026-11-09 08:00 UTC),
        DemiJournee::Matin,
        vec![manque(bah, TypeAbsence::Absence, None)],
    )
    .await;
    une_annee_notee(&pool, &m, false).await;
    let le = datetime!(2026-12-28 09:00 UTC);
    let p = lire(&pool, elle, bah, "bulletins", None, le).await;
    assert_eq!(
        p.phrase.map(|t| ordinaire(&t)).as_deref(),
        Some(
            "Le bulletin sera remis quand les frais en retard seront réglés : 200 000 GNF. Vous pouvez en parler à la direction."
        )
    );
    assert!(p.groupes.is_empty() && p.vide.is_none());
    let retenu = |d: DossierEleve| {
        d.rubriques
            .into_iter()
            .find(|f| f.genre == "bulletins")
            .map(|f| (f.titre, f.texte))
            .expect("rubrique")
    };
    let d = dossier(&pool, elle, bah, le).await.expect("dossier");
    assert_eq!(retenu(d), ("Bulletins", "Pas encore remis".into()));
    // Qui ne lit pas les frais ne lit pas le montant ; l'élève non plus, en « tu ».
    ajuster_permission(&pool, &m.ctx, "parent", lecture::FINANCES, false)
        .await
        .expect("ajuster");
    let p = lire(&pool, elle, bah, "bulletins", None, le).await;
    assert_eq!(
        p.phrase.as_deref(),
        Some("L'école n'a pas encore remis ce bulletin. Vous pouvez en parler à la direction.")
    );
    ajuster_permission(&pool, &m.ctx, "parent", lecture::FINANCES, true)
        .await
        .expect("ajuster");
    let e: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    let lui = compte(&pool, &m, FicheCompte::Eleve(EleveId(e)), "Alpha", "Bah").await;
    let p = lire(&pool, lui, bah, "bulletins", None, le).await;
    assert_eq!(
        p.phrase.as_deref(),
        Some(
            "L'école n'a pas encore remis ton bulletin. Tes parents peuvent en parler à la direction."
        )
    );
    let faits = bulletins_de(&pool, &m.ctx, m.cm2a, m.t1)
        .await
        .expect("bulletins");
    let celui = |i: InscriptionId| {
        faits
            .iter()
            .find(|b| b.inscription == i)
            .expect("bulletin")
            .id
    };
    let (sien, autre) = (celui(bah), celui(camara));
    // Retenu, il ne s'ouvre pas non plus par son code.
    let cherche =
        async |b: BulletinId| lire(&pool, elle, bah, "bulletin", Some(&b.0.to_string()), le).await;
    assert!(cherche(sien).await.vide.is_some());

    payer(&pool, &m, bah, 200_000).await;
    let v = faits
        .iter()
        .find(|b| b.id == sien)
        .expect("bulletin")
        .version;
    apprecier_bulletin(&pool, &m.ctx, sien, v, "Un bon trimestre.")
        .await
        .expect("apprécier");
    let p = lire(&pool, elle, bah, "bulletins", None, le).await;
    assert_eq!(p.phrase, None);
    let (titre, lignes) = groupe(&p, 0);
    assert_eq!(titre, "1 bulletin");
    assert_eq!(
        lignes,
        ["1er trimestre | Assez bien | - | 12,00 sur 20 | - | bon"]
    );
    let porte = p.groupes[0].lignes[0].ouvre.clone().expect("porte");
    assert_eq!(
        (porte.page, porte.choix.clone()),
        ("bulletin", sien.0.to_string())
    );

    let p = lire(&pool, elle, bah, "bulletin", Some(&porte.choix), le).await;
    assert_eq!(p.titre, "Bulletin · 1er trimestre");
    assert_eq!(
        chiffres(&p),
        [
            "Moyenne : 12,00 (sur 20) bon",
            "Rang : 1re sur 2 (-) neutre",
            "Mention : Assez bien (-) neutre",
            "Moyenne de la classe : 10,00 (de 8,00 à 12,00) neutre",
        ]
    );
    let (titre, lignes) = groupe(&p, 0);
    assert_eq!(titre, "Matières");
    assert_eq!(
        lignes,
        [
            "Français | Coefficient 2 | - | - | Non classée | neutre",
            "Mathématiques | Coefficient 4 · Classe 10,00 · 1re | - | 12,00 | - | bon",
        ]
    );
    assert_eq!(
        (p.groupes[1].titre.as_str(), p.groupes[1].texte.as_deref()),
        ("Appréciation générale", Some("Un bon trimestre."))
    );
    assert_eq!(
        groupe(&p, 2),
        (
            "Vie à l'école".into(),
            vec!["Assiduité | 1 demi-journée d'absence non justifiée | - | - | - | neutre".into()]
        )
    );
    // La même feuille que celle de l'école, mot pour mot.
    let papier = feuille(&pool, &m.ctx, sien, le.date())
        .await
        .expect("feuille");
    assert_eq!(papier.titre, p.titre);
    assert_eq!(papier.rang.as_deref(), Some(p.chiffres[1].valeur.as_str()));
    assert!(
        p.remarque
            .as_deref()
            .is_some_and(|r| r.starts_with(&papier.fait_le))
    );
    // Celui d'une autre élève, ou un code inventé : rien (D79).
    let p = cherche(autre).await;
    assert_eq!(p.titre, "Bulletin");
    assert!(p.vide.is_some() && p.groupes.is_empty() && p.chiffres.is_empty());

    // Ce que l'école n'imprime pas ne se lit pas davantage, même dans la lecture brute.
    executer(&pool, "UPDATE calendrier SET afficher_rang = false").await;
    executer(
        &pool,
        "UPDATE annee_scolaire SET afficher_absences_bulletin = false",
    )
    .await;
    let p = cherche(sien).await;
    assert_eq!(
        p.chiffres.iter().map(|c| c.titre).collect::<Vec<_>>(),
        ["Moyenne", "Mention", "Moyenne de la classe"]
    );
    assert_eq!(
        p.groupes.len(),
        2,
        "ni rang, ni assiduité : {:?}",
        p.groupes
    );
    let brut = lecture::bulletins(&pool, elle, bah, le.date())
        .await
        .expect("brut");
    let b = &brut.bulletins[0];
    assert_eq!(b.rang, None);
    assert!(b.lignes.iter().all(|l| l.rang.is_none()));
    assert_eq!(b.appreciation_proposee, None);
    assert_eq!((b.absences_non_justifiees, b.jours_exclusion), (0, 0));

    // La classe est rouverte : la famille sait que le bulletin reviendra.
    let r = rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Une note oubliée")
        .await
        .expect("rouvrir");
    let p = lire(&pool, elle, bah, "bulletins", None, le).await;
    assert_eq!(
        p.phrase.as_deref(),
        Some("L'école corrige le bulletin du 1er trimestre : il reviendra ici.")
    );
    assert!(p.groupes.is_empty() && p.vide.is_none());
    assert!(cherche(sien).await.vide.is_some());
    let d = dossier(&pool, elle, bah, le).await.expect("dossier");
    assert_eq!(
        retenu(d),
        ("Bulletins", "1er trimestre : en correction".into())
    );
    fermer_reouverture(&pool, &m.ctx, r.id)
        .await
        .expect("fermer");
    let p = lire(&pool, elle, bah, "bulletins", None, le).await;
    assert_eq!((p.phrase, p.groupes.len()), (None, 1));
}

/// D50, D52 : jour par jour, une demi-journée une seule fois, ce qui reste à expliquer d'abord.
#[sqlx::test(migrations = false)]
async fn les_absences_jour_par_jour(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    let p = lire(&pool, elle, bah, "absences", None, LUNDI).await;
    assert_eq!(p.vide.as_deref(), Some("Aucune absence, aucun retard."));
    assert!(p.chiffres.is_empty() && p.phrase.is_none());

    let jours = [
        (2, DemiJournee::Matin, TypeAbsence::Absence, None),
        (3, DemiJournee::ApresMidi, TypeAbsence::Absence, None),
        (4, DemiJournee::Matin, TypeAbsence::Retard, Some(10)),
    ];
    for (j, demi, genre, minutes) in jours {
        let quand = datetime!(2026-11-01 08:00 UTC)
            + time::Duration::days(j - 1)
            + time::Duration::hours(if demi == DemiJournee::Matin { 0 } else { 7 });
        appel(&pool, &m, quand, demi, vec![manque(bah, genre, minutes)]).await;
    }
    executer(&pool, &format!("{JUSTIFIER} WHERE date = '2026-11-02'")).await;
    let le = datetime!(2026-11-05 18:00 UTC);
    let p = lire(&pool, elle, bah, "absences", None, le).await;
    assert_eq!(
        chiffres(&p),
        [
            "Absences : 2 (demi-journées) neutre",
            "À expliquer : 1 (-) attention",
            "Retards : 1 (-) neutre",
        ]
    );
    let maladie: String =
        sqlx::query_scalar("SELECT libelle FROM motif_absence WHERE code = 'MALADIE'")
            .fetch_one(&pool)
            .await
            .expect("motif");
    let (titre, lignes) = groupe(&p, 0);
    assert_eq!(titre, "Jour par jour");
    assert_eq!(
        lignes,
        [
            "Mercredi 04/11/2026 | Retard de 10 minutes le matin | - | - | - | neutre".to_owned(),
            "Mardi 03/11/2026 | Absence l'après-midi | - | - | À expliquer | attention".into(),
            format!("Lundi 02/11/2026 | Absence le matin · {maladie} | - | - | Justifiée | bon"),
        ]
    );
    // Toucher la ligne à expliquer ouvre le formulaire (D-116) ; un retard ou une absence déjà
    // justifiée n'ouvrent rien.
    assert_eq!(
        p.phrase.as_deref(),
        Some("Pour expliquer une absence à l'école, toucher sa ligne.")
    );
    let portes: Vec<_> = p.groupes[0]
        .lignes
        .iter()
        .map(|l| l.ouvre.as_ref().map(|o| (o.ecran, o.page)))
        .collect();
    assert_eq!(
        portes,
        [None, Some(("ecrire", "justification_absence")), None]
    );

    // L'élève lit la même chose, en « tu ».
    let e: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    let lui = compte(&pool, &m, FicheCompte::Eleve(EleveId(e)), "Alpha", "Bah").await;
    let sienne = lire(&pool, lui, bah, "absences", None, le).await;
    assert_eq!(
        sienne.phrase.as_deref(),
        Some("Tes parents expliquent une absence auprès de l'école.")
    );
    assert_eq!(groupe(&sienne, 0), groupe(&p, 0));
    assert!(sienne.groupes[0].lignes.iter().all(|l| l.ouvre.is_none()));
    // L'école ne reçoit pas de demandes par le portail : la phrase envoie au secrétariat.
    ajuster_permission(&pool, &m.ctx, "parent", lecture::DEMANDER, false)
        .await
        .expect("ajuster");
    let sans = lire(&pool, elle, bah, "absences", None, le).await;
    assert!(
        sans.phrase
            .as_deref()
            .is_some_and(|t| t.contains("secrétariat"))
    );
    assert!(sans.groupes[0].lignes.iter().all(|l| l.ouvre.is_none()));
    ajuster_permission(&pool, &m.ctx, "parent", lecture::DEMANDER, true)
        .await
        .expect("ajuster");

    // Deux cours manqués le même matin, l'un justifié : une seule ligne, à expliquer.
    executer(&pool, "DELETE FROM absence").await;
    executer(&pool, "DELETE FROM appel").await;
    executer(&pool, "UPDATE annee_scolaire SET mode_appel = 'cours'").await;
    for (a, h) in [(m.maths, 8), (m.francais, 9)] {
        faire_l_appel(
            &pool,
            &m.ctx,
            Quand::Appareil {
                fait_le: datetime!(2026-11-02 00:00 UTC) + time::Duration::hours(h),
                ecart_secondes: None,
            },
            &DemandeAppel {
                classe: m.cm2a,
                demi_journee: DemiJournee::Matin,
                attribution: Some(a),
                moment: None,
                manquants: vec![manque(bah, TypeAbsence::Absence, None)],
            },
        )
        .await
        .expect("appel");
    }
    executer(
        &pool,
        &format!("{JUSTIFIER} WHERE id = (SELECT id FROM absence ORDER BY id LIMIT 1)"),
    )
    .await;
    let p = lire(&pool, elle, bah, "absences", None, le).await;
    assert_eq!(p.chiffres[0].valeur, "1");
    assert_eq!(p.chiffres[0].detail.as_deref(), Some("demi-journée"));
    assert_eq!(
        groupe(&p, 0).1,
        ["Lundi 02/11/2026 | Absence le matin | - | - | À expliquer | attention"]
    );
}

/// D61, D62, D66 : ce qui reste à payer par date, ce que l'année coûte, les reçus.
#[sqlx::test(migrations = false)]
async fn les_frais_et_les_recus(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    let p = lire(&pool, elle, bah, "frais", None, LUNDI).await;
    assert_eq!(p.vide.as_deref(), Some("Aucun frais pour cette année."));

    ouvrir_la_caisse(&pool, &m).await;
    commun::notes::ajouter_un_frais(&pool, &m, "TENUE", "Tenue", 80_000).await;
    payer_la_scolarite(&pool, &m, bah, 50_000).await;
    let p = lire(&pool, elle, bah, "frais", None, LUNDI).await;
    assert_eq!(
        chiffres(&p),
        [
            "En retard : 150 000 GNF (-) attention",
            "Reste à payer : 630 000 GNF (-) neutre",
            "Déjà payé : 50 000 GNF (-) neutre",
        ]
    );
    assert_eq!(
        groupe(&p, 0),
        (
            "À payer".into(),
            [
                "Scolarité · Octobre | Attendu depuis le samedi 31/10/2026 | - | 150 000 GNF | - | attention",
                "Scolarité · Janvier | Avant le dimanche 31/01/2027 | - | 200 000 GNF | - | neutre",
                "Scolarité · Avril | Avant le vendredi 30/04/2027 | - | 200 000 GNF | - | neutre",
                "Tenue | Avant le mercredi 30/06/2027 | - | 80 000 GNF | - | neutre",
            ]
            .map(str::to_owned)
            .to_vec()
        )
    );
    let (titre, lignes) = groupe(&p, 1);
    assert_eq!(titre, "Frais de l'année");
    assert_eq!(lignes.len(), 2);
    let (titre, lignes) = groupe(&p, 2);
    assert_eq!((titre.as_str(), lignes.len()), ("Reçus", 1));
    assert!(
        lignes[0].starts_with("Reçu ")
            && lignes[0].ends_with(" | Lundi 02/11/2026 · Espèces | - | 50 000 GNF | - | neutre"),
        "{}",
        lignes[0]
    );
    // Une tranche réglée ne se demande plus : octobre s'en va, et le retard avec.
    payer_la_scolarite(&pool, &m, bah, 150_000).await;
    let p = lire(&pool, elle, bah, "frais", None, LUNDI).await;
    assert_eq!(
        chiffres(&p),
        [
            "Reste à payer : 480 000 GNF (-) neutre",
            "Déjà payé : 200 000 GNF (-) neutre",
        ]
    );
    let (titre, lignes) = groupe(&p, 0);
    assert_eq!((titre.as_str(), lignes.len()), ("À payer", 3));
    assert!(
        lignes[0].starts_with("Scolarité · Janvier"),
        "{}",
        lignes[0]
    );
    // Un reçu annulé reste, et se dit annulé (D66).
    executer(
        &pool,
        "UPDATE paiement SET statut = 'annule', annule_par = modifie_par, annule_le = now(), motif_annulation = 'Erreur'",
    )
    .await;
    let p = lire(&pool, elle, bah, "frais", None, LUNDI).await;
    let recu = &p.groupes[2].lignes[0];
    assert_eq!((recu.etat.as_deref(), recu.barree), (Some("Annulé"), true));
}

async fn payer_la_scolarite(
    pool: &PgPool,
    m: &commun::notes::Monde,
    i: InscriptionId,
    montant: i64,
) {
    // `payer` prend le seul frais de l'élève : ici il y en a deux, on vise la scolarité.
    let frais: Uuid = sqlx::query_scalar(
        "SELECT id FROM frais_du WHERE inscription_id = $1 ORDER BY montant_initial DESC LIMIT 1",
    )
    .bind(i.0)
    .fetch_one(pool)
    .await
    .expect("frais");
    commun::portail::payer_le_frais(pool, m, frais, montant).await;
}

/// D-050 point 7 : la semaine de la classe, ses changements sans leur motif, ses jours fermés.
#[sqlx::test(migrations = false)]
async fn la_semaine_de_la_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    let p = lire(&pool, elle, bah, "cours", None, LUNDI).await;
    assert_eq!(
        p.vide.as_deref(),
        Some("Aucun cours prévu cette semaine-là.")
    );
    let e = commun::edt::publiee(&pool, &m).await;
    modifier_seance(
        &pool,
        &m.ctx,
        &DemandeModification {
            seance: e.francais_a,
            date: date!(2026 - 11 - 02),
            changement: Changement::Annulation,
            motif: "Fanta Touré est hospitalisée".into(),
            absence: None,
        },
    )
    .await
    .expect("annuler");
    declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            date_debut: date!(2026 - 11 - 04),
            date_fin: date!(2026 - 11 - 04),
            demi_journee: None,
            cycle: None,
            motif: MotifJourSansCours::Ferie,
            libelle: "Fête de l'école".into(),
        },
    )
    .await
    .expect("jour férié");
    let p = lire(&pool, elle, bah, "cours", None, LUNDI).await;
    let choix: Vec<(&str, bool)> = p
        .choix
        .iter()
        .map(|c| (c.libelle.as_str(), c.actif))
        .collect();
    assert_eq!(
        choix,
        [
            ("Semaine passée", false),
            ("Cette semaine", true),
            ("Semaine prochaine", false)
        ]
    );
    let jours: Vec<(&str, Option<&str>, usize)> = p
        .groupes
        .iter()
        .map(|g| (g.titre.as_str(), g.detail.as_deref(), g.lignes.len()))
        .collect();
    assert_eq!(jours[0], ("Aujourd'hui, lundi 02/11/2026", None, 2));
    assert_eq!(jours[1], ("Mardi 03/11/2026", Some("Pas de cours"), 0));
    assert_eq!(
        jours[2],
        (
            "Mercredi 04/11/2026",
            Some("Pas de cours : Fête de l'école"),
            0
        )
    );
    assert!(
        jours.iter().all(|(t, ..)| !t.starts_with("Dimanche")),
        "le repos de la semaine ne se dit pas : {jours:?}"
    );
    let lundi = &p.groupes[0].lignes;
    assert_eq!(lundi[0].heures, Some(("08:00".into(), "09:00".into())));
    assert_eq!(
        dire(&lundi[0]),
        "Mathématiques | Sylla Fanta | - | - | - | neutre"
    );
    assert_eq!(
        dire(&lundi[1]),
        "Français | Touré Fanta | - | - | Annulée | attention"
    );
    assert!(lundi[1].barree && !lundi[0].barree);
    // Le motif est écrit pour l'école : il n'est nulle part, page ou lecture brute.
    let brut = lecture::emploi_du_temps(&pool, elle, bah, date!(2026 - 11 - 02))
        .await
        .expect("brut");
    assert!(!format!("{p:?}{brut:?}").contains("hospitalisée"));

    // La semaine choisie ; un autre jour inventé ne donne rien d'autre que cette semaine.
    let suivante = p.choix[2].code.clone();
    let p = lire(&pool, elle, bah, "cours", Some(&suivante), LUNDI).await;
    assert_eq!(p.groupes[0].titre, "Lundi 09/11/2026");
    assert_eq!(p.groupes[0].lignes.len(), 2);
    let p = lire(&pool, elle, bah, "cours", Some("2027-03-01"), LUNDI).await;
    assert!(p.choix[1].actif);
    // Le dimanche, on prépare la semaine qui vient.
    let p = lire(
        &pool,
        elle,
        bah,
        "cours",
        None,
        datetime!(2026-11-08 18:00 UTC),
    )
    .await;
    assert!(p.choix[2].actif);
    assert_eq!(p.groupes[0].titre, "Lundi 09/11/2026");
}

/// D75, D79, D63, D-033 : les rubriques que l'école ouvre, les autres années, les portes fermées.
#[sqlx::test(migrations = false)]
async fn le_dossier_et_les_autres_annees(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    ouvrir_la_caisse(&pool, &m).await;
    commun::edt::publiee(&pool, &m).await;
    recu(&pool, &m, datetime!(2026-11-02 17:40 UTC)).await;
    let rubriques = |d: &DossierEleve| {
        d.rubriques
            .iter()
            .map(|f| ordinaire(&format!("{} · {} · {}", f.genre, f.titre, f.texte)))
            .collect::<Vec<_>>()
    };
    let d = dossier(&pool, elle, bah, LUNDI).await.expect("dossier");
    assert_eq!(d.nom_affiche, "Aïssatou BAH");
    assert_eq!(d.classe, "CM2 A · 2026-2027");
    assert_eq!(d.fraicheur, "À jour : aujourd'hui à 17:40.");
    assert!(d.annees.is_empty() && !d.ancien);
    assert_eq!(
        rubriques(&d),
        [
            "cours · Emploi du temps, aujourd'hui · Cours de 08:00 à 10:00",
            "note · Notes · Pas encore de note",
            "bulletins · Bulletins · Pas encore de bulletin",
            "absences · Absences et retards · Aucune absence",
            "frais · Frais de l'école · 200 000 GNF en retard",
        ]
    );
    // Chaque rubrique ouvre sa page.
    for f in &d.rubriques {
        lire(&pool, elle, bah, f.genre, None, LUNDI).await;
    }

    // Noté puis changé de classe : deux inscriptions, une seule année (D63).
    let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &m.ctx, e, &[notee(bah, "14,5")]).await;
    let ailleurs = changer_de_classe(&pool, &m.ctx, bah, m.cm2b, date!(2026 - 11 - 02))
        .await
        .expect("changer")
        .inscription;
    assert_ne!(ailleurs, bah);
    let d = dossier(&pool, elle, ailleurs, LUNDI)
        .await
        .expect("dossier");
    assert_eq!(d.classe, "CM2 B · 2026-2027");
    assert!(
        d.annees.is_empty(),
        "la même année ne se dit pas deux fois : {:?}",
        d.annees
    );
    let p = lire(&pool, elle, ailleurs, "note", None, LUNDI).await;
    assert_eq!(p.groupes[0].lignes.len(), 1, "les notes d'avant suivent");

    // L'année suivante : l'ancienne reste ouverte, avec ce qui reste à payer (D-033).
    let suivante = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante")
    .id;
    let nouvelle = reinscrit(&pool, ailleurs, suivante.0).await;
    let plus_tard = datetime!(2027-10-05 09:00 UTC);
    let d = dossier(&pool, elle, nouvelle, plus_tard)
        .await
        .expect("dossier");
    assert_eq!(d.classe, "CM2, pas encore de classe · 2027-2028");
    let annees: Vec<String> = d
        .annees
        .iter()
        .map(|a| {
            ordinaire(&format!(
                "{} · {}",
                a.titre,
                a.detail.as_deref().unwrap_or("-").replace('\u{a0}', " ")
            ))
        })
        .collect();
    assert_eq!(annees, ["CM2 B · 2026-2027 · Reste à payer : 600 000 GNF"]);
    assert_eq!(d.annees[0].inscription, ailleurs);
    // La page des frais de la nouvelle année le rappelle, à part ; l'ancienne ne se compte pas deux fois.
    let p = lire(&pool, elle, nouvelle, "frais", None, plus_tard).await;
    assert_eq!(p.vide.as_deref(), Some("Aucun frais pour cette année."));
    assert_eq!(
        groupe(&p, 0),
        (
            "Reste des années passées".into(),
            vec![format!(
                "CM2 B · 2026-2027 | {} | - | 600 000 GNF | - | attention",
                d.annees[0].ecole
            )]
        )
    );
    let p = lire(&pool, elle, ailleurs, "frais", None, plus_tard).await;
    assert!(
        p.groupes
            .iter()
            .all(|g| g.titre != "Reste des années passées")
    );
    // Avant la fin de l'année, ce qui reste n'est pas une dette : ses dates ne sont pas passées.
    let d = dossier(&pool, elle, nouvelle, datetime!(2027-05-05 09:00 UTC))
        .await
        .expect("dossier");
    assert_eq!(d.annees[0].detail, None);
    let p = lire(&pool, elle, nouvelle, "cours", None, plus_tard).await;
    assert_eq!(p.vide.as_deref(), Some("L'élève n'a pas encore de classe."));

    // L'année finie ne promet plus rien : ni note, ni bulletin à venir, ni classe.
    commun::cloturer_d_office(&pool, m.annee.0).await;
    let d = dossier(&pool, elle, ailleurs, plus_tard)
        .await
        .expect("dossier");
    assert_eq!(
        d.situation.as_deref(),
        Some("L'année 2026-2027 est terminée.")
    );
    assert!(
        rubriques(&d).contains(&"bulletins · Bulletins · Aucun bulletin".to_owned()),
        "{:?}",
        rubriques(&d)
    );
    assert!(d.rubriques.iter().all(|f| f.genre != "cours"));
    let p = lire(&pool, elle, ailleurs, "bulletins", None, plus_tard).await;
    assert_eq!(p.vide.as_deref(), Some("Aucun bulletin pour cette année."));

    // Une rubrique retirée par l'école ; une page inconnue ; l'enfant d'une autre.
    ajuster_permission(&pool, &m.ctx, "parent", lecture::NOTES, false)
        .await
        .expect("ajuster");
    ajuster_permission(&pool, &m.ctx, "parent", lecture::FINANCES, false)
        .await
        .expect("ajuster");
    let d = dossier(&pool, elle, nouvelle, plus_tard)
        .await
        .expect("dossier");
    assert!(
        d.rubriques
            .iter()
            .all(|f| f.genre != "note" && f.genre != "frais")
    );
    assert_eq!(
        d.annees[0].detail, None,
        "le montant suit le droit de lire les frais"
    );
    let refus = async |i, nom: &str| -> Result<PagePortail, Erreur> {
        page(&pool, elle, i, nom, None, LUNDI).await
    };
    assert_eq!(code(refus(ailleurs, "note").await), "RUBRIQUE_FERMEE");
    assert_eq!(code(refus(ailleurs, "secrets").await), "INTROUVABLE");
    assert_eq!(code(refus(m.eleves[1], "absences").await), "DOSSIER_FERME");
    assert_eq!(
        code(refus(InscriptionId(commun::id()), "absences").await),
        "DOSSIER_FERME"
    );
    assert_eq!(
        code(dossier(&pool, elle, m.eleves[1], LUNDI).await),
        "DOSSIER_FERME"
    );
}
