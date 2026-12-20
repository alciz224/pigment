//! Tranche T2, sous-étape E2 : clôture, bulletins figés, appréciations, distinctions,
//! réouverture classe par classe.

mod commun;

use coeur::evaluation::bulletins::{
    BulletinVue, DemandeDistinction, accorder_distinction, apprecier_bulletin, apprecier_matiere,
    bulletin, bulletins, reouvertures, retirer_distinction,
};
use coeur::evaluation::creer_evaluation;
use coeur::evaluation::notes::saisir_notes;
use coeur::evaluation::periodes::{
    cloturer_periode, fermer_reouverture, preparer_cloture, rouvrir_periode,
};
use coeur::scolarite::eleves::quitter;
use commun::notes::*;
use commun::{compter, executer, membre, refus};
use domaine::enums::{StatutBulletin, StatutInscription, StatutNote, TypeDistinction};
use domaine::id::{BulletinId, ClasseId, EvaluationId, InscriptionId};
use sqlx::PgPool;
use time::macros::date;

/// Les notes du calcul fait à la main en E1 : Bah 11 (maths 10, français 13), Camara 10,67
/// (maths 16, français absent), Diallo sans note.
async fn noter_le_trimestre(pool: &PgPool, m: &Monde) -> [EvaluationId; 4] {
    let ctx = &m.ctx;
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let m1 = evaluation(pool, ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    let m2 = evaluation(pool, ctx, m.maths, "DEVOIR", date!(2026 - 11 - 15)).await;
    let m3 = evaluation(pool, ctx, m.maths, "COMPO", date!(2026 - 12 - 10)).await;
    let f1 = evaluation(pool, ctx, m.francais, "DEVOIR", date!(2026 - 11 - 20)).await;
    noter(pool, ctx, m1, &[notee(a, "14"), notee(b, "16")]).await;
    noter(pool, ctx, m2, &[notee(a, "10")]).await;
    noter(pool, ctx, m3, &[notee(a, "9")]).await;
    noter(
        pool,
        ctx,
        f1,
        &[notee(a, "13"), statut(b, StatutNote::Absent)],
    )
    .await;
    [m1, m2, m3, f1]
}

fn de(liste: &[BulletinVue], nom: &str) -> BulletinVue {
    liste
        .iter()
        .find(|b| b.nom == nom)
        .unwrap_or_else(|| panic!("bulletin de {nom}"))
        .clone()
}

async fn valides(pool: &PgPool, m: &Monde, classe: ClasseId) -> Vec<BulletinVue> {
    bulletins(pool, &m.ctx, classe, m.t1)
        .await
        .expect("bulletins")
}

/// Le bulletin valide de l'élève pour le premier trimestre, avec sa version.
async fn bulletin_valide(pool: &PgPool, i: InscriptionId) -> (BulletinId, i64) {
    let (id, v): (uuid::Uuid, i64) = sqlx::query_as(
        "SELECT id, version FROM bulletin WHERE inscription_id = $1 AND statut = 'valide'",
    )
    .bind(i.0)
    .fetch_one(pool)
    .await
    .expect("bulletin valide");
    (id.into(), v)
}

// --- Clôture ------------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn cloture_et_bulletins_figes(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    // Parti avant la fin du trimestre, arrivé après : pas de bulletin du premier trimestre.
    let parti = eleve(&pool, ctx, m.annee, "Keita", m.cm2a).await;
    quitter(
        &pool,
        ctx,
        parti,
        StatutInscription::Abandon,
        Some(date!(2026 - 11 - 01)),
    )
    .await
    .expect("départ");
    let arrive = eleve(&pool, ctx, m.annee, "Sow", m.cm2a).await;
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET date_entree = '2027-01-06' WHERE id = '{}'",
            arrive.0
        ),
    )
    .await;
    let [m1, ..] = noter_le_trimestre(&pool, &m).await;

    // Avant : 6 notes manquent en maths (Keita 1, Camara 2, Diallo 3), 1 en français (Diallo).
    let avant = preparer_cloture(&pool, ctx, m.t1).await.expect("préparer");
    assert_eq!(avant.bulletins, 3);
    let manques: Vec<(&str, i64)> = avant
        .notes_non_saisies
        .iter()
        .map(|n| (n.matiere.as_str(), n.nombre))
        .collect();
    assert_eq!(manques, [("Français", 1), ("Mathématiques", 6)]);
    assert_eq!(
        code(cloturer_periode(&pool, ctx, m.t1, false).await),
        "NOTES_NON_SAISIES"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM bulletin").await, 0);
    let prof = &m.prof;
    assert_eq!(
        code(cloturer_periode(&pool, prof, m.t1, true).await),
        "INTERDIT"
    );

    let bilan = cloturer_periode(&pool, ctx, m.t1, true)
        .await
        .expect("clôture");
    assert_eq!(bilan.bulletins, 3);
    assert_eq!(bilan.notes_non_saisies.len(), 2);
    assert_eq!(
        code(cloturer_periode(&pool, ctx, m.t1, true).await),
        "PERIODE_CLOTUREE"
    );

    let liste = valides(&pool, &m, m.cm2a).await;
    assert_eq!(
        liste.iter().map(|b| b.nom.as_str()).collect::<Vec<_>>(),
        ["Bah", "Camara", "Diallo"]
    );
    let bah = de(&liste, "Bah");
    assert_eq!(bah.statut, StatutBulletin::Valide);
    assert_eq!(bah.base_notation, c(2000));
    assert_eq!((bah.moyenne_generale, bah.rang), (Some(c(1100)), Some(1)));
    assert_eq!(bah.effectif_classe, 2);
    assert_eq!(
        (bah.moyenne_classe, bah.moyenne_max, bah.moyenne_min),
        (Some(c(1083)), Some(c(1100)), Some(c(1067)))
    );
    assert_eq!(bah.mention.as_deref(), Some("Passable"));
    assert!(bah.appreciation_proposee.is_some());
    assert_eq!(bah.appreciation, None, "proposée, jamais écrite d'office");
    assert!(bah.afficher_rang);
    let lignes: Vec<_> = bah
        .lignes
        .iter()
        .map(|l| {
            (
                l.matiere.as_str(),
                l.coefficient,
                l.moyenne,
                l.rang,
                l.moyenne_classe,
                l.enseignant.as_deref(),
                l.compte_dans_moyenne,
            )
        })
        .collect();
    assert_eq!(
        lignes,
        [
            (
                "Français",
                Some(c(200)),
                Some(c(1300)),
                Some(1),
                Some(c(650)),
                Some("Fanta Touré"),
                true
            ),
            (
                "Mathématiques",
                Some(c(400)),
                Some(c(1000)),
                Some(2),
                Some(c(1300)),
                Some("Fanta Sylla"),
                true
            ),
        ]
    );
    let camara = de(&liste, "Camara");
    assert_eq!(
        (camara.moyenne_generale, camara.rang),
        (Some(c(1067)), Some(2))
    );
    let diallo = de(&liste, "Diallo");
    assert_eq!(
        (diallo.moyenne_generale, diallo.rang, diallo.mention.clone()),
        (None, None, None)
    );
    assert!(
        diallo
            .lignes
            .iter()
            .all(|l| l.moyenne.is_none() && !l.compte_dans_moyenne)
    );
    assert!(valides(&pool, &m, m.cm2b).await.is_empty());

    // Figé : le nom de l'enseignant et le coefficient changent, pas le bulletin.
    executer(
        &pool,
        "UPDATE enseignant SET nom = 'Soumah' WHERE nom = 'Sylla'",
    )
    .await;
    executer(
        &pool,
        "UPDATE programme SET coefficient = 5 WHERE coefficient = 4",
    )
    .await;
    let encore = de(&valides(&pool, &m, m.cm2a).await, "Bah");
    assert_eq!(encore.lignes[1].enseignant.as_deref(), Some("Fanta Sylla"));
    assert_eq!(encore.lignes[1].coefficient, Some(c(400)));
    assert_eq!(encore.moyenne_generale, Some(c(1100)));

    // Période fermée : plus de note, plus d'évaluation, pas de « déclôture ».
    assert_eq!(
        code(saisir_notes(&pool, ctx, m1, &[notee(m.eleves[2], "12")]).await),
        "PERIODE_CLOTUREE"
    );
    assert_eq!(
        code(
            creer_evaluation(
                &pool,
                ctx,
                &demande(m.maths, "DEVOIR", "D", date!(2026 - 12 - 01), "20")
            )
            .await
        ),
        "PERIODE_CLOTUREE"
    );
    for (sql, attendu) in [
        (format!("UPDATE calendrier_periode SET cloturee = false WHERE id = '{}'", m.t1.0), "PERIODE_CLOTUREE"),
        (format!("UPDATE calendrier_periode SET date_fin = '2026-12-21' WHERE id = '{}'", m.t1.0), "PERIODE_CLOTUREE"),
        (format!("UPDATE bulletin SET moyenne_generale = 20 WHERE id = '{}'", bah.id.0), "BULLETIN_FIGE"),
        (format!("UPDATE bulletin SET deleted_at = now() WHERE id = '{}'", bah.id.0), "BULLETIN_FIGE"),
        (format!("UPDATE bulletin_ligne SET moyenne = 20 WHERE id = '{}'", bah.lignes[0].id.0), "BULLETIN_FIGE"),
        // Un bulletin ne naît que d'une période fermée.
        (
            format!(
                "INSERT INTO bulletin (id, ecole_id, annee_scolaire_id, inscription_id, classe_id, cycle_id,
                                       calendrier_id, calendrier_periode_id, base_notation, effectif_classe)
                 SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, inscription_id, classe_id, cycle_id,
                        calendrier_id, '{}', 20, 0 FROM bulletin WHERE id = '{}'",
                m.t2.0, bah.id.0
            ),
            "PERIODE_NON_CLOTUREE",
        ),
    ] {
        assert_eq!(refus(&pool, &sql).await.code(), attendu, "{sql}");
    }
    // Auteur et appareil.
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM bulletin b JOIN bulletin_ligne l ON l.bulletin_id = b.id
                  WHERE b.modifie_par = '{0}' AND l.modifie_par = '{0}' AND b.appareil_id = '{1}'",
                ctx.utilisateur_id.0, ctx.appareil_id.0
            )
        )
        .await,
        6
    );
}

// --- Appréciations ------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn appreciations(pool: PgPool) {
    let m = preparer(&pool).await;
    noter_le_trimestre(&pool, &m).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let bah = de(&valides(&pool, &m, m.cm2a).await, "Bah");
    let (fr, maths) = (&bah.lignes[0], &bah.lignes[1]);

    // L'enseignant de maths : sa matière, pas le français, pas l'appréciation générale.
    let v = apprecier_matiere(&pool, &m.prof, maths.id, maths.version, "  Bon   travail  ")
        .await
        .expect("maths");
    assert_eq!(v, 2);
    assert_eq!(
        code(apprecier_matiere(&pool, &m.prof, fr.id, fr.version, "Non").await),
        "INTERDIT"
    );
    assert_eq!(
        code(apprecier_bulletin(&pool, &m.prof, bah.id, bah.version, "Non").await),
        "INTERDIT"
    );
    assert_eq!(
        code(apprecier_matiere(&pool, &m.prof, maths.id, maths.version, "Encore").await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Titulaire de la classe : l'appréciation générale.
    executer(
        &pool,
        &format!(
            "UPDATE classe SET titulaire_id = '{}' WHERE id = '{}'",
            m.fiche_prof.0, m.cm2a.0
        ),
    )
    .await;
    let vb = apprecier_bulletin(&pool, &m.prof, bah.id, bah.version, "Élève sérieux.")
        .await
        .expect("générale");
    // Le censeur : tout ; texte vide = effacé.
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    apprecier_matiere(&pool, &censeur, fr.id, fr.version, "Très bien")
        .await
        .expect("français");
    let lu = bulletin(&pool, &m.prof, bah.id).await.expect("lecture");
    assert_eq!(lu.appreciation.as_deref(), Some("Élève sérieux."));
    assert_eq!(lu.lignes[0].appreciation.as_deref(), Some("Très bien"));
    assert_eq!(lu.lignes[1].appreciation.as_deref(), Some("Bon travail"));
    apprecier_bulletin(&pool, &censeur, bah.id, vb, "   ")
        .await
        .expect("effacer");
    assert_eq!(
        bulletin(&pool, &censeur, bah.id)
            .await
            .expect("lecture")
            .appreciation,
        None
    );
    // Lecture : la comptable non ; l'enseignant pas hors de ses classes.
    let comptable = membre(&pool, &m.ctx, "622000222", "comptable").await;
    assert_eq!(
        code(bulletins(&pool, &comptable, m.cm2a, m.t1).await),
        "INTERDIT"
    );
    assert_eq!(
        code(bulletins(&pool, &m.prof, m.cm2b, m.t1).await),
        "INTERDIT"
    );
    // Année clôturée : plus d'appréciation (la base le garantit).
    executer(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{}'",
            m.annee.0
        ),
    )
    .await;
    executer(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'cloturee', cloturee_le = now(), cloturee_par = '{}' WHERE id = '{}'",
            m.ctx.utilisateur_id.0, m.annee.0
        ),
    )
    .await;
    assert_eq!(
        code(apprecier_matiere(&pool, &censeur, fr.id, 2, "Plus tard").await),
        "ANNEE_CLOTUREE"
    );
    assert_eq!(
        refus(
            &pool,
            &format!(
                "UPDATE bulletin SET appreciation = 'x' WHERE id = '{}'",
                bah.id.0
            )
        )
        .await
        .code(),
        "ANNEE_CLOTUREE"
    );
}

// --- Distinctions -------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn distinctions(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    noter_le_trimestre(&pool, &m).await;
    let accorder = |i: InscriptionId, t: TypeDistinction| DemandeDistinction {
        inscription: i,
        periode: m.t1,
        distinction: t,
        motif: Some("Conseil de classe".into()),
    };
    // Avant la clôture : elle sera copiée sur le bulletin.
    let d = accorder_distinction(
        &pool,
        ctx,
        &accorder(m.eleves[0], TypeDistinction::Felicitations),
    )
    .await
    .expect("accorder");
    assert_eq!(
        code(
            accorder_distinction(
                &pool,
                &m.prof,
                &accorder(m.eleves[1], TypeDistinction::Encouragements)
            )
            .await
        ),
        "INTERDIT"
    );
    let i = m.eleves[2];
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = NULL, reparti_le = NULL WHERE id = '{}'",
            i.0
        ),
    )
    .await;
    assert_eq!(
        code(accorder_distinction(&pool, ctx, &accorder(i, TypeDistinction::Encouragements)).await),
        "DISTINCTION_HORS_CLASSE"
    );
    assert_eq!(
        refus(
            &pool,
            &format!(
                "INSERT INTO distinction (id, ecole_id, annee_scolaire_id, inscription_id, calendrier_id,
                                          calendrier_periode_id, type, accordee_par)
                 SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, '{}', calendrier_id,
                        calendrier_periode_id, 'encouragements', accordee_par FROM distinction",
                i.0
            )
        )
        .await
        .code(),
        "DISTINCTION_HORS_CLASSE"
    );
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = '{}', reparti_le = now() WHERE id = '{}'",
            m.cm2a.0, i.0
        ),
    )
    .await;

    cloturer_periode(&pool, ctx, m.t1, true)
        .await
        .expect("clôture");
    let lire = async |nom: &str| de(&valides(&pool, &m, m.cm2a).await, nom).distinction;
    assert_eq!(lire("Bah").await, Some(TypeDistinction::Felicitations));
    assert_eq!(lire("Camara").await, None);
    // Après : la même distinction change de type, la copie suit ; retirée, elle disparaît.
    let d2 = accorder_distinction(
        &pool,
        ctx,
        &accorder(m.eleves[0], TypeDistinction::TableauHonneur),
    )
    .await
    .expect("changer");
    assert_eq!(d2, d);
    assert_eq!(lire("Bah").await, Some(TypeDistinction::TableauHonneur));
    accorder_distinction(
        &pool,
        ctx,
        &accorder(m.eleves[1], TypeDistinction::Encouragements),
    )
    .await
    .expect("Camara");
    assert_eq!(lire("Camara").await, Some(TypeDistinction::Encouragements));
    retirer_distinction(&pool, ctx, d).await.expect("retirer");
    assert_eq!(lire("Bah").await, None);
    assert_eq!(
        code(retirer_distinction(&pool, ctx, d).await),
        "INTROUVABLE"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM distinction WHERE deleted_at IS NULL"
        )
        .await,
        1
    );
}

// --- Réouverture --------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn reouverture_d_une_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let [m1, _, m3, f1] = noter_le_trimestre(&pool, &m).await;
    let sow = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    let programme: uuid::Uuid =
        sqlx::query_scalar("SELECT programme_id FROM attribution WHERE id = $1")
            .bind(m.maths.0)
            .fetch_one(&pool)
            .await
            .expect("programme");
    let maths_b =
        coeur::annee::classes::attribuer(&pool, ctx, m.cm2b, programme.into(), m.fiche_prof)
            .await
            .expect("maths de CM2 B");
    let eb = evaluation(&pool, ctx, maths_b, "DEVOIR", date!(2026 - 11 - 05)).await;
    cloturer_periode(&pool, ctx, m.t1, true)
        .await
        .expect("clôture");
    let diallo = m.eleves[2];
    assert_eq!(
        code(saisir_notes(&pool, &m.prof, m1, &[notee(diallo, "18")]).await),
        "PERIODE_CLOTUREE"
    );
    // Appréciation posée avant : elle sera reprise.
    let (b_bah, v_bah) = bulletin_valide(&pool, m.eleves[0]).await;
    apprecier_bulletin(&pool, ctx, b_bah, v_bah, "Doit progresser en maths.")
        .await
        .expect("appréciation");

    // Réservée au directeur ; période clôturée ; classe du cycle.
    let censeur = membre(&pool, ctx, "622000333", "censeur").await;
    assert_eq!(
        code(rouvrir_periode(&pool, &censeur, m.t1, m.cm2a, "Erreur").await),
        "INTERDIT"
    );
    assert_eq!(
        code(rouvrir_periode(&pool, ctx, m.t2, m.cm2a, "Erreur").await),
        "PERIODE_NON_CLOTUREE"
    );
    assert_eq!(
        code(rouvrir_periode(&pool, ctx, m.t1, m.cm2a, "  ").await),
        "CHAMP_OBLIGATOIRE"
    );
    let r = rouvrir_periode(&pool, ctx, m.t1, m.cm2a, "Notes de Diallo oubliées")
        .await
        .expect("rouvrir");
    assert_eq!(r.bulletins_annules, 3);
    assert_eq!(
        code(rouvrir_periode(&pool, ctx, m.t1, m.cm2a, "Encore").await),
        "REOUVERTURE_EN_COURS"
    );
    assert!(valides(&pool, &m, m.cm2a).await.is_empty());
    assert_eq!(
        valides(&pool, &m, m.cm2b).await.len(),
        1,
        "l'autre classe ne bouge pas"
    );
    assert_eq!(
        code(apprecier_bulletin(&pool, ctx, b_bah, v_bah + 1, "Trop tard").await),
        "BULLETIN_ANNULE"
    );

    // Pendant : la classe rouverte saisit ; l'autre classe, non.
    noter(&pool, &m.prof, m1, &[notee(diallo, "18")]).await;
    noter(&pool, &m.prof, m3, &[notee(diallo, "20")]).await;
    noter(&pool, ctx, f1, &[notee(diallo, "15")]).await;
    assert_eq!(
        code(saisir_notes(&pool, &m.prof, eb, &[notee(sow, "12")]).await),
        "PERIODE_CLOTUREE",
        "CM2 B n'est pas rouverte"
    );
    let vues = reouvertures(&pool, ctx, m.t1).await.expect("réouvertures");
    assert_eq!((vues.len(), vues[0].fermee_le), (1, None));
    assert_eq!(vues[0].classe_nom, "CM2 A");

    // Fermeture : nouveaux bulletins ; Diallo : maths (18 + 2 × 20) / 3 = 19,33… ;
    // français 15 ; générale (4 × 19,33… + 2 × 15) / 6 = 17,888… → 17,89, premier, très bien.
    assert_eq!(
        fermer_reouverture(&pool, &censeur, r.id)
            .await
            .expect("fermer"),
        3
    );
    assert_eq!(
        code(fermer_reouverture(&pool, ctx, r.id).await),
        "REOUVERTURE_FERMEE"
    );
    let liste = valides(&pool, &m, m.cm2a).await;
    let d = de(&liste, "Diallo");
    assert_eq!(
        (d.moyenne_generale, d.rang, d.mention.as_deref()),
        (Some(c(1789)), Some(1), Some("Très bien"))
    );
    assert_eq!(d.lignes[1].moyenne, Some(c(1933)));
    let bah = de(&liste, "Bah");
    assert_eq!((bah.rang, bah.effectif_classe), (Some(2), 3));
    assert_eq!(
        bah.appreciation.as_deref(),
        Some("Doit progresser en maths."),
        "reprise"
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM bulletin WHERE statut = 'annule'"
        )
        .await,
        3
    );
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM bulletin WHERE statut = 'valide' AND classe_id = '{}'",
                m.cm2b.0
            )
        )
        .await,
        1
    );
    // Après : fermée de nouveau.
    assert_eq!(
        code(saisir_notes(&pool, &m.prof, m1, &[notee(m.eleves[1], "12")]).await),
        "PERIODE_CLOTUREE"
    );
    // La base : réouverture sans annuler, réouverture fermée, bulletin annulé.
    for (sql, attendu) in [
        (
            format!(
                "INSERT INTO reouverture_periode (id, ecole_id, annee_scolaire_id, cycle_id, calendrier_id,
                                                  calendrier_periode_id, classe_id, motif, ouverte_par)
                 SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, cycle_id, calendrier_id,
                        calendrier_periode_id, classe_id, 'x', ouverte_par
                   FROM reouverture_periode WHERE id = '{}'",
                r.id.0
            ),
            "INTEGRITE",
        ),
        (format!("UPDATE reouverture_periode SET fermee_le = NULL, fermee_par = NULL WHERE id = '{}'", r.id.0), "REOUVERTURE_FERMEE"),
        (format!("UPDATE bulletin SET appreciation = 'x' WHERE id = '{}'", b_bah.0), "BULLETIN_ANNULE"),
        (format!("UPDATE bulletin SET statut = 'valide' WHERE id = '{}'", b_bah.0), "BULLETIN_ANNULE"),
    ] {
        assert_eq!(refus(&pool, &sql).await.code(), attendu, "{sql}");
    }
}

// --- Concurrence --------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn deux_clotures_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    noter_le_trimestre(&pool, &m).await;
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    let (a, b) = tokio::join!(
        cloturer_periode(&pool, &m.ctx, m.t1, true),
        cloturer_periode(&pool, &censeur, m.t1, true)
    );
    let codes: Vec<String> = [&a, &b]
        .iter()
        .filter_map(|r| r.as_ref().err().map(|e| e.code().to_owned()))
        .collect();
    assert_eq!(codes, ["PERIODE_CLOTUREE"]);
    assert_eq!(compter(&pool, "SELECT count(*) FROM bulletin").await, 3);
}

/// Une note saisie pendant la clôture : soit elle passe et compte au bulletin, soit elle est
/// refusée. Jamais une note entrée après le bulletin qui ne s'y trouve pas.
#[sqlx::test(migrations = false)]
async fn note_pendant_la_cloture(pool: PgPool) {
    let m = preparer(&pool).await;
    let diallo = m.eleves[2];
    for (tour, periode, jour) in [
        (0u64, m.t1, date!(2026 - 11 - 05)),
        (1, m.t2, date!(2027 - 02 - 05)),
    ] {
        let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", jour).await;
        let ligne = [notee(diallo, "18")];
        let (n, k) = tokio::join!(saisir_notes(&pool, &m.prof, e, &ligne), async {
            tokio::time::sleep(std::time::Duration::from_millis(tour * 4)).await;
            cloturer_periode(&pool, &m.ctx, periode, true).await
        });
        k.expect("clôture");
        let passee = match n {
            Ok(b) => !b.enregistrees.is_empty(),
            Err(e) => {
                assert_eq!(e.code(), "PERIODE_CLOTUREE");
                false
            }
        };
        let moyenne = bulletins(&pool, &m.ctx, m.cm2a, periode)
            .await
            .expect("bulletins")
            .into_iter()
            .find(|b| b.inscription == diallo)
            .expect("Diallo")
            .lignes[1]
            .moyenne;
        assert_eq!(moyenne.is_some(), passee, "tour {tour}");
    }
}

/// Une appréciation écrite pendant qu'on rouvre la classe : soit elle passe avant et elle est
/// reprise sur le nouveau bulletin, soit le bulletin est déjà annulé.
#[sqlx::test(migrations = false)]
async fn appreciation_pendant_une_reouverture(pool: PgPool) {
    let m = preparer(&pool).await;
    noter_le_trimestre(&pool, &m).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let censeur = membre(&pool, &m.ctx, "622000333", "censeur").await;
    let bah = m.eleves[0];
    let mut attendue: Option<String> = None;
    for tour in 0..8u64 {
        let (b, v) = bulletin_valide(&pool, bah).await;
        let texte = format!("Appréciation {tour}");
        // Tours pairs : l'appréciation part d'abord ; impairs : la réouverture.
        let (attente_a, attente_r) = if tour % 2 == 0 {
            (0, tour * 2)
        } else {
            (tour * 3, 0)
        };
        let (a, r) = tokio::join!(
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_a)).await;
                apprecier_bulletin(&pool, &censeur, b, v, &texte).await
            },
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_r)).await;
                rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Vérification").await
            }
        );
        let r = r.expect("rouvrir");
        match a {
            Ok(_) => attendue = Some(texte),
            Err(e) => {
                assert_eq!(e.code(), "BULLETIN_ANNULE", "tour {tour}");
            }
        }
        fermer_reouverture(&pool, &censeur, r.id)
            .await
            .expect("fermer");
        let (b2, _) = bulletin_valide(&pool, bah).await;
        assert_eq!(
            bulletin(&pool, &m.ctx, b2)
                .await
                .expect("lecture")
                .appreciation,
            attendue,
            "tour {tour}"
        );
    }
}

/// Deux réouvertures de la même classe en même temps : une seule passe.
#[sqlx::test(migrations = false)]
async fn deux_reouvertures_simultanees(pool: PgPool) {
    let m = preparer(&pool).await;
    noter_le_trimestre(&pool, &m).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    for tour in 0..3 {
        let (a, b) = tokio::join!(
            rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Premier"),
            rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Second")
        );
        let (ok, refuse): (Vec<_>, Vec<_>) = [a, b].into_iter().partition(Result::is_ok);
        assert_eq!((ok.len(), refuse.len()), (1, 1), "tour {tour}");
        assert_eq!(
            refuse[0].as_ref().expect_err("refus").code(),
            "REOUVERTURE_EN_COURS"
        );
        let r = ok.into_iter().next().expect("une").expect("passée");
        assert_eq!(r.bulletins_annules, 3, "tour {tour}");
        fermer_reouverture(&pool, &m.ctx, r.id)
            .await
            .expect("fermer");
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM bulletin WHERE statut = 'valide'"
        )
        .await,
        3
    );
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM bulletin WHERE statut = 'annule'"
        )
        .await,
        9
    );
}

/// Une note saisie pendant la fermeture d'une réouverture, répété : le nouveau bulletin
/// compte exactement les notes enregistrées (même calcul que les moyennes provisoires).
#[sqlx::test(migrations = false)]
async fn note_pendant_la_fermeture(pool: PgPool) {
    let m = preparer(&pool).await;
    noter_le_trimestre(&pool, &m).await;
    cloturer_periode(&pool, &m.ctx, m.t1, true)
        .await
        .expect("clôture");
    let diallo = m.eleves[2];
    for tour in 0..10u64 {
        let r = rouvrir_periode(&pool, &m.ctx, m.t1, m.cm2a, "Saisie tardive")
            .await
            .expect("rouvrir");
        let e = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 11 - 05)).await;
        let ligne = [notee(diallo, &(2 + tour * 2).to_string())];
        let (attente_n, attente_f) = if tour % 2 == 0 { (0, tour) } else { (tour, 0) };
        let (n, f) = tokio::join!(
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_n)).await;
                saisir_notes(&pool, &m.prof, e, &ligne).await
            },
            async {
                tokio::time::sleep(std::time::Duration::from_millis(attente_f)).await;
                fermer_reouverture(&pool, &m.ctx, r.id).await
            }
        );
        f.expect("fermer");
        if let Err(e) = n {
            assert_eq!(e.code(), "PERIODE_CLOTUREE", "tour {tour}");
        }
        let figee = bulletins(&pool, &m.ctx, m.cm2a, m.t1)
            .await
            .expect("bulletins")
            .into_iter()
            .find(|b| b.inscription == diallo)
            .expect("Diallo")
            .moyenne_generale;
        let calculee =
            coeur::evaluation::lecture::moyennes_provisoires(&pool, &m.ctx, m.cm2a, m.t1)
                .await
                .expect("moyennes")
                .eleves
                .into_iter()
                .find(|x| x.inscription == diallo)
                .expect("Diallo")
                .moyenne_generale;
        assert_eq!(figee, calculee, "tour {tour}");
    }
}
