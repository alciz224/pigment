//! B45, D-105 : l'écran « Examens blancs », et ce que la suite de M11a a corrigé : la note qui suit
//! l'élève, le correcteur désigné qui ouvre sa feuille, le lancement défait, la session modifiée.

mod commun;

use coeur::accueil::aujourdhui;
use coeur::annee::classes::attribuer;
use coeur::contexte::Contexte;
use coeur::evaluation::notes::saisir_notes;
use coeur::evaluation::periodes::{cloturer_periode, fermer_reouverture, rouvrir_periode};
use coeur::evaluation::{DemandePonderation, ponderer};
use coeur::examens::blancs::{
    DemandeEpreuve, DemandeSession, ajouter_epreuve, ajouter_programme, annuler_lancement,
    creer_session, creer_session_prete, lancer_session, modifier_epreuve, modifier_session,
    publier_session, resultats, retirer_epreuve, rouvrir_session,
};
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::scolarite::changement::changer_de_classe;
use coeur::vues;
use coeur::vues::cloture::{DemandeCloture, ecran_cloture};
use coeur::vues::examens_blancs::{
    self as xb, EpreuveVisee, Etape, Onglet, VueExamens, ecran_examens, liste_a_afficher,
};
use coeur::vues::moyennes::{DemandeMoyennes, ecran_moyennes};
use commun::notes::{Monde, code, eleve, enseignant, notee, noter, preparer, statut};
use commun::{compter, executer, membre};
use domaine::enums::{StatutNote, StatutSessionExamen};
use domaine::id::{
    ClasseId, EnseignantId, EpreuveExamenBlancId, EvaluationId, ProgrammeId, SessionExamenBlancId,
    TuteurId,
};
use sqlx::PgPool;
use time::Date;
use time::macros::{date, time};
use uuid::Uuid;

const LUNDI: Date = date!(2026 - 11 - 02);

fn demande(m: &Monde, libelle: &str, du: Date, au: Date) -> DemandeSession {
    DemandeSession {
        annee: m.annee,
        libelle: libelle.into(),
        niveau: "CM2".into(),
        serie: None,
        date_debut: du,
        date_fin: au,
        compte_dans_moyennes: false,
    }
}

fn epreuve(matiere: &str, jour: Date, correcteur: Option<EnseignantId>) -> DemandeEpreuve {
    DemandeEpreuve {
        matiere: matiere.into(),
        coefficient: None,
        date: jour,
        heure_debut: None,
        heure_fin: None,
        note_sur: None,
        correcteur,
    }
}

async fn version(pool: &PgPool, s: SessionExamenBlancId) -> i64 {
    sqlx::query_scalar("SELECT version FROM session_examen_blanc WHERE id = $1")
        .bind(s.0)
        .fetch_one(pool)
        .await
        .expect("version")
}

async fn feuille(
    pool: &PgPool,
    s: SessionExamenBlancId,
    matiere: &str,
    c: ClasseId,
) -> EvaluationId {
    EvaluationId(
        sqlx::query_scalar(
            "SELECT v.id FROM evaluation v
               JOIN epreuve_examen_blanc e ON e.id = v.epreuve_examen_blanc_id
               JOIN matiere m ON m.id = e.matiere_id
              WHERE e.session_id = $1 AND m.code = $2 AND v.classe_id = $3 AND v.deleted_at IS NULL",
        )
        .bind(s.0)
        .bind(matiere)
        .bind(c.0)
        .fetch_one(pool)
        .await
        .expect("feuille"),
    )
}

async fn dates_des_epreuves(pool: &PgPool, s: SessionExamenBlancId) -> Vec<(String, Date)> {
    sqlx::query_as(
        "SELECT m.code, e.date FROM epreuve_examen_blanc e JOIN matiere m ON m.id = e.matiere_id
          WHERE e.session_id = $1 AND e.deleted_at IS NULL ORDER BY e.date, m.code",
    )
    .bind(s.0)
    .fetch_all(pool)
    .await
    .expect("dates")
}

/// Le CM2 B reçoit ses deux enseignants.
async fn completer_cm2b(pool: &PgPool, m: &Monde) {
    for code in ["MATH", "FR"] {
        let programme: Uuid = sqlx::query_scalar(
            "SELECT g.id FROM programme g JOIN matiere x ON x.id = g.matiere_id WHERE x.code = $1",
        )
        .bind(code)
        .fetch_one(pool)
        .await
        .expect("programme");
        attribuer(pool, &m.ctx, m.cm2b, ProgrammeId(programme), m.fiche_prof)
            .await
            .expect("attribuer");
    }
}

/// Une session de maths, lancée.
async fn maths_lancees(
    pool: &PgPool,
    m: &Monde,
    correcteur: Option<EnseignantId>,
) -> SessionExamenBlancId {
    completer_cm2b(pool, m).await;
    let s = creer_session(pool, &m.ctx, &demande(m, "Blanc", LUNDI, LUNDI))
        .await
        .expect("session");
    ajouter_epreuve(pool, &m.ctx, s, &epreuve("MATH", LUNDI, correcteur))
        .await
        .expect("maths");
    lancer_session(pool, &m.ctx, s, version(pool, s).await)
        .await
        .expect("lancer");
    s
}

fn vue(s: SessionExamenBlancId) -> VueExamens {
    VueExamens {
        session: Some(s),
        ..VueExamens::default()
    }
}

/// « Notes à saisir » sur « Aujourd'hui » : combien.
async fn a_saisir(pool: &PgPool, ctx: &Contexte) -> i64 {
    aujourdhui(pool, ctx, date!(2026 - 11 - 20))
        .await
        .expect("aujourd'hui")
        .cartes
        .iter()
        .find(|c| c.code == "notes")
        .map_or(0, |c| c.nombre)
}

/// E-186 : un élève composé en CM2 A puis passé en CM2 B garde sa note, sa moyenne et son rang ;
/// et chacun ne compte qu'une fois.
#[sqlx::test(migrations = false)]
async fn la_note_suit_l_eleve_qui_change_de_classe(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let s = maths_lancees(&pool, &m, None).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let a = feuille(&pool, s, "MATH", m.cm2a).await;
    noter(&pool, ctx, a, &[notee(bah, "16"), notee(camara, "9")]).await;
    let c = changer_de_classe(&pool, ctx, bah, m.cm2b, date!(2026 - 11 - 09))
        .await
        .expect("changer de classe");
    assert_ne!(c.inscription, bah);
    publier_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("publier");
    let r = resultats(&pool, ctx, s, false).await.expect("résultats");
    let dit: Vec<_> = r
        .iter()
        .map(|r| {
            (
                r.nom.as_str(),
                r.classe.as_str(),
                r.moyenne.map(|m| m.to_string()),
                r.rang,
            )
        })
        .collect();
    assert_eq!(
        dit,
        [
            ("Bah", "CM2 B", Some("16".into()), Some(1)),
            ("Camara", "CM2 A", Some("9".into()), Some(2)),
            ("Diallo", "CM2 A", None, None),
        ]
    );
}

/// E-190 : la période rouverte puis refermée sans rien changer ne refait pas un examen publié,
/// même si un élève est parti depuis ; il garde son résultat.
#[sqlx::test(migrations = false)]
async fn un_depart_ne_refait_pas_le_classement(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let s = maths_lancees(&pool, &m, None).await;
    let a = feuille(&pool, s, "MATH", m.cm2a).await;
    noter(
        &pool,
        ctx,
        a,
        &[
            notee(m.eleves[0], "16"),
            notee(m.eleves[1], "9"),
            notee(m.eleves[2], "4"),
        ],
    )
    .await;
    publier_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("publier");
    cloturer_periode(&pool, ctx, m.t1, true)
        .await
        .expect("clôturer");
    executer(
        &pool,
        &format!(
            "UPDATE inscription SET statut = 'abandon', date_sortie = '2027-01-15' WHERE id = '{}'",
            m.eleves[0].0
        ),
    )
    .await;
    let o = rouvrir_periode(&pool, ctx, m.t1, m.cm2a, "Vérification")
        .await
        .expect("rouvrir");
    assert_eq!(
        fermer_reouverture(&pool, ctx, o.id)
            .await
            .expect("fermer")
            .examens_blancs_refaits,
        0
    );
    let r = resultats(&pool, ctx, s, true).await.expect("résultats");
    assert_eq!(r.len(), 3);
    assert_eq!((r[0].nom.as_str(), r[0].rang), ("Bah", Some(1)));
}

/// E-187, E-188 : le correcteur désigné, qui n'enseigne pas dans la classe, trouve sa feuille, la
/// lit et la remplit ; l'enseignant de la classe la lit sans la changer ; un autre n'y voit rien.
/// Publié, l'examen n'attend plus de note nulle part.
#[sqlx::test(migrations = false)]
async fn le_correcteur_ouvre_sa_feuille(pool: PgPool) {
    let m = preparer(&pool).await;
    let barry = membre(&pool, &m.ctx, "622000777", "enseignant").await;
    let fiche = enseignant(&pool, &m.ctx, "Barry", Some(barry.utilisateur_id)).await;
    let autre = membre(&pool, &m.ctx, "622000778", "enseignant").await;
    enseignant(&pool, &m.ctx, "Condé", Some(autre.utilisateur_id)).await;
    let s = maths_lancees(&pool, &m, Some(fiche)).await;
    let a = feuille(&pool, s, "MATH", m.cm2a).await;
    let jour = date!(2026 - 11 - 20);

    let cours = vues::cours_a_noter(&pool, &barry, jour)
        .await
        .expect("cours");
    assert!(cours.lignes.is_empty());
    assert_eq!(
        cours
            .examens
            .iter()
            .map(|f| (f.titre.as_str(), f.detail.as_str(), f.compte.as_str()))
            .collect::<Vec<_>>(),
        [(
            "CM2 A · Mathématiques",
            "Blanc · 02/11/2026",
            "0 note sur 3"
        )],
        "le CM2 B n'a pas d'élève : rien à corriger"
    );
    let suivi = ecran_examens(&pool, &m.ctx, &vue(s), jour)
        .await
        .expect("écran")
        .ouverte
        .expect("ouverte")
        .suivi;
    assert_eq!(
        suivi[0]
            .feuilles
            .iter()
            .map(|f| (f.classe.as_str(), f.compte.as_str(), f.complete))
            .collect::<Vec<_>>(),
        [("CM2 A", "0 sur 3", false), ("CM2 B", "aucun élève", false)]
    );
    assert_eq!(cours.resume, "1 feuille d'examen blanc attend vos notes.");
    assert_eq!(a_saisir(&pool, &barry).await, 1);
    let f = vues::feuille_de_notes(&pool, &barry, a)
        .await
        .expect("feuille");
    assert!(f.ouverte, "{f:?}");
    noter(
        &pool,
        &barry,
        a,
        &[notee(m.eleves[0], "12"), notee(m.eleves[1], "8")],
    )
    .await;

    // L'enseignant de la classe : il lit, il ne corrige pas, on ne lui réclame rien.
    let f = vues::feuille_de_notes(&pool, &m.prof, a)
        .await
        .expect("feuille");
    assert!(!f.ouverte);
    assert_eq!(
        f.fermee.as_deref(),
        Some("Fanta Barry corrige cette épreuve. La feuille se lit seulement.")
    );
    assert_eq!(f.lignes[0].valeur.as_deref(), Some("12"));
    let e = saisir_notes(&pool, &m.prof, a, &[notee(m.eleves[2], "20")])
        .await
        .expect_err("pas son épreuve");
    assert_eq!(e.code(), "INTERDIT");
    assert_eq!(a_saisir(&pool, &m.prof).await, 0);
    let siens = vues::cours_a_noter(&pool, &m.prof, jour)
        .await
        .expect("cours");
    assert!(
        siens.lignes.iter().all(|l| l.notes_a_saisir == 0),
        "{siens:?}"
    );
    // La direction, elle, voit qu'il manque une note.
    let tous = vues::cours_a_noter(&pool, &m.ctx, jour)
        .await
        .expect("cours");
    assert_eq!(tous.lignes.iter().map(|l| l.notes_a_saisir).sum::<i64>(), 1);
    // Un enseignant qui n'a rien à y voir.
    assert_eq!(
        code(vues::feuille_de_notes(&pool, &autre, a).await),
        "INTERDIT"
    );

    // Publié avec une note en moins : plus rien à réclamer, et la feuille le dit.
    publier_session(&pool, &m.ctx, s, version(&pool, s).await)
        .await
        .expect("publier");
    assert_eq!(a_saisir(&pool, &barry).await, 0);
    assert!(
        vues::cours_a_noter(&pool, &barry, jour)
            .await
            .expect("cours")
            .examens
            .is_empty()
    );
    let tous = vues::cours_a_noter(&pool, &m.ctx, jour)
        .await
        .expect("cours");
    assert_eq!(tous.lignes.iter().map(|l| l.notes_a_saisir).sum::<i64>(), 0);
    // Dans la liste du cours, elle se lit seulement ; sans élève, elle le dit.
    for (c, compte) in [(m.cm2a, "2 notes sur 3"), (m.cm2b, "aucun élève")] {
        let cours = tous
            .lignes
            .iter()
            .find(|l| l.classe == c && l.matiere == "Mathématiques")
            .expect("cours");
        let n = vues::notes_du_cours(&pool, &m.ctx, cours.attribution, jour)
            .await
            .expect("cours");
        let e = &n.evaluations[0];
        assert_eq!(
            (e.compte.as_str(), e.ouverte, e.fermee),
            (compte, false, Some("résultats publiés"))
        );
    }
    let f = vues::feuille_de_notes(&pool, &barry, a)
        .await
        .expect("feuille");
    assert!(!f.ouverte);
    assert!(f.fermee.expect("raison").starts_with("Résultats publiés"));
}

/// Un lancement par erreur se défait tant qu'aucune note n'est saisie ; relancé, il redonne des
/// feuilles neuves.
#[sqlx::test(migrations = false)]
async fn defaire_un_lancement(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let s = maths_lancees(&pool, &m, None).await;
    let vivantes = "SELECT count(*) FROM evaluation WHERE deleted_at IS NULL";
    assert_eq!(compter(&pool, vivantes).await, 2);
    let v = version(&pool, s).await;
    assert_eq!(
        code(annuler_lancement(&pool, &m.prof, s, v).await),
        "INTERDIT"
    );
    assert_eq!(
        code(annuler_lancement(&pool, ctx, s, v - 1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let ancienne = feuille(&pool, s, "MATH", m.cm2a).await;
    annuler_lancement(&pool, ctx, s, v).await.expect("défaire");
    assert_eq!(compter(&pool, vivantes).await, 0);
    assert_eq!(
        code(saisir_notes(&pool, ctx, ancienne, &[notee(m.eleves[0], "10")]).await),
        "INTROUVABLE"
    );
    assert_eq!(
        code(annuler_lancement(&pool, ctx, s, version(&pool, s).await).await),
        "SESSION_EN_PREPARATION"
    );
    lancer_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("relancer");
    let a = feuille(&pool, s, "MATH", m.cm2a).await;
    assert_ne!(a, ancienne);
    noter(&pool, ctx, a, &[notee(m.eleves[0], "10")]).await;
    let v = version(&pool, s).await;
    assert_eq!(
        code(annuler_lancement(&pool, ctx, s, v).await),
        "SESSION_NOTEE"
    );
    assert_eq!(compter(&pool, vivantes).await, 2);
    assert_eq!(version(&pool, s).await, v);
    // La note effacée, on peut de nouveau.
    let mut vide = statut(m.eleves[0], StatutNote::NonSaisie);
    vide.version = Some(
        sqlx::query_scalar("SELECT version FROM note WHERE deleted_at IS NULL")
            .fetch_one(&pool)
            .await
            .expect("version"),
    );
    noter(&pool, ctx, a, &[vide]).await;
    annuler_lancement(&pool, ctx, s, v).await.expect("défaire");
    // À la main, la feuille d'une session lancée reste hors d'atteinte.
    lancer_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("relancer");
    let e = commun::refus(
        &pool,
        "UPDATE evaluation SET deleted_at = now() WHERE deleted_at IS NULL",
    )
    .await;
    assert_eq!(e.code(), "EVALUATION_D_EXAMEN_BLANC");
}

/// Une note tapée pendant qu'on défait le lancement : l'une passe, l'autre est refusée ; jamais
/// une note sur une session en préparation.
#[sqlx::test(migrations = false)]
async fn defaire_pendant_qu_on_note(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let s = maths_lancees(&pool, &m, None).await;
    for tour in 0..8 {
        let a = feuille(&pool, s, "MATH", m.cm2a).await;
        let v = version(&pool, s).await;
        let (defaite, ligne) = (
            annuler_lancement(&pool, ctx, s, v),
            [notee(m.eleves[tour % 3], "11")],
        );
        let (d, n) = tokio::join!(defaite, saisir_notes(&pool, ctx, a, &ligne));
        let notes = compter(&pool, "SELECT count(*) FROM note WHERE deleted_at IS NULL").await;
        match d {
            Ok(_) => {
                assert!(n.is_err(), "{n:?}");
                assert_eq!(notes, 0);
                lancer_session(&pool, ctx, s, version(&pool, s).await)
                    .await
                    .expect("relancer");
            }
            Err(e) => {
                assert_eq!(e.code(), "SESSION_NOTEE");
                assert_eq!(notes, 1);
                let mut l = statut(m.eleves[tour % 3], StatutNote::NonSaisie);
                l.version = Some(n.expect("saisie").enregistrees[0].version.expect("version"));
                noter(&pool, ctx, a, &[l]).await;
            }
        }
    }
}

/// Tant qu'elle se prépare, la session se modifie : repoussée d'une semaine, ses épreuves suivent ;
/// raccourcie, elles vont au jour le plus proche ; son niveau reste si elle a des épreuves.
#[sqlx::test(migrations = false)]
async fn modifier_une_session_en_preparation(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    executer(
        &pool,
        "INSERT INTO classe (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, nom)
         SELECT gen_random_uuid(), c.ecole_id, c.annee_scolaire_id, c.cycle_id, n.id, 'CM1 A'
           FROM classe c, niveau n WHERE c.nom = 'CM2 A' AND n.code = 'CM1'",
    )
    .await;
    let (jeudi, vendredi) = (date!(2026 - 11 - 05), date!(2026 - 11 - 06));
    let s = creer_session(&pool, ctx, &demande(&m, "Blanc", LUNDI, vendredi))
        .await
        .expect("session");
    ajouter_epreuve(&pool, ctx, s, &epreuve("MATH", LUNDI, None))
        .await
        .expect("maths");
    ajouter_epreuve(&pool, ctx, s, &epreuve("FR", jeudi, None))
        .await
        .expect("français");
    let v = version(&pool, s).await;
    assert_eq!(
        code(modifier_session(&pool, &m.prof, s, v, &demande(&m, "Blanc", LUNDI, vendredi)).await),
        "INTERDIT"
    );
    // Une semaine plus tard, même durée : tout suit.
    let r = modifier_session(
        &pool,
        ctx,
        s,
        v,
        &demande(
            &m,
            "Blanc n°1",
            date!(2026 - 11 - 09),
            date!(2026 - 11 - 13),
        ),
    )
    .await
    .expect("repousser");
    assert_eq!(r.deplacees, 2);
    assert_eq!(
        dates_des_epreuves(&pool, s).await,
        [
            ("MATH".to_owned(), date!(2026 - 11 - 09)),
            ("FR".to_owned(), date!(2026 - 11 - 12)),
        ]
    );
    assert_eq!(
        code(modifier_session(&pool, ctx, s, v, &demande(&m, "Blanc", LUNDI, vendredi)).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    // Un jour de plus à la fin : rien ne bouge. Raccourcie : ce qui dépasse se rapproche.
    let r = modifier_session(
        &pool,
        ctx,
        s,
        r.version,
        &demande(
            &m,
            "Blanc n°1",
            date!(2026 - 11 - 09),
            date!(2026 - 11 - 14),
        ),
    )
    .await
    .expect("allonger");
    assert_eq!(r.deplacees, 0);
    let r = modifier_session(
        &pool,
        ctx,
        s,
        r.version,
        &demande(
            &m,
            "Blanc n°1",
            date!(2026 - 11 - 09),
            date!(2026 - 11 - 10),
        ),
    )
    .await
    .expect("raccourcir");
    assert_eq!(r.deplacees, 1);
    assert_eq!(
        dates_des_epreuves(&pool, s).await[1].1,
        date!(2026 - 11 - 10)
    );
    // Au trimestre suivant : la période suit les dates.
    let r = modifier_session(
        &pool,
        ctx,
        s,
        r.version,
        &demande(
            &m,
            "Blanc n°1",
            date!(2027 - 01 - 11),
            date!(2027 - 01 - 12),
        ),
    )
    .await
    .expect("changer de période");
    assert_eq!(r.deplacees, 2);
    let periode: Uuid =
        sqlx::query_scalar("SELECT calendrier_periode_id FROM session_examen_blanc")
            .fetch_one(&pool)
            .await
            .expect("période");
    assert_eq!(periode, m.t2.0);
    // Le niveau : pas avec des épreuves, oui sans.
    let cm1 = DemandeSession {
        niveau: "CM1".into(),
        ..demande(
            &m,
            "Blanc n°1",
            date!(2027 - 01 - 11),
            date!(2027 - 01 - 12),
        )
    };
    assert_eq!(
        code(modifier_session(&pool, ctx, s, r.version, &cm1).await),
        "SESSION_AVEC_EPREUVES"
    );
    for id in sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM epreuve_examen_blanc WHERE deleted_at IS NULL",
    )
    .fetch_all(&pool)
    .await
    .expect("épreuves")
    {
        retirer_epreuve(&pool, ctx, EpreuveExamenBlancId(id))
            .await
            .expect("retirer");
    }
    modifier_session(&pool, ctx, s, r.version, &cm1)
        .await
        .expect("changer de niveau");
    // Lancée, elle ne se modifie plus.
    let s = maths_lancees(&pool, &m, None).await;
    assert_eq!(
        code(
            modifier_session(
                &pool,
                ctx,
                s,
                version(&pool, s).await,
                &demande(&m, "Autre", LUNDI, LUNDI)
            )
            .await
        ),
        "SESSION_LANCEE"
    );
}

/// Toutes les matières d'un coup : coefficient du programme, jours ouverts seulement ; puis chaque
/// épreuve se retouche.
#[sqlx::test(migrations = false)]
async fn proposer_et_retoucher_les_epreuves(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    // Dimanche : repos ; lundi : férié ; mardi : posé pour l'examen, donc ouvert ; mercredi.
    executer(
        &pool,
        "INSERT INTO jour_sans_cours (id, ecole_id, annee_scolaire_id, date_debut, date_fin, motif, libelle)
         SELECT gen_random_uuid(), ecole_id, id, d, d, m, l FROM annee_scolaire,
                (VALUES ('2026-11-09'::date, 'ferie', 'Fête'), ('2026-11-10'::date, 'examen', 'CM2 blanc')) x (d, m, l)",
    )
    .await;
    let (dimanche, mercredi) = (date!(2026 - 11 - 08), date!(2026 - 11 - 11));
    let (s, n) = creer_session_prete(&pool, ctx, &demande(&m, "Blanc", dimanche, mercredi), true)
        .await
        .expect("session prête");
    assert_eq!(n, 2);
    assert_eq!(
        dates_des_epreuves(&pool, s).await,
        [
            ("MATH".to_owned(), date!(2026 - 11 - 10)),
            ("FR".to_owned(), mercredi),
        ]
    );
    assert_eq!(
        ajouter_programme(&pool, ctx, s)
            .await
            .expect("rien de plus"),
        0
    );
    let (id, v): (Uuid, i64) = sqlx::query_as(
        "SELECT e.id, e.version FROM epreuve_examen_blanc e JOIN matiere m ON m.id = e.matiere_id
          WHERE m.code = 'MATH'",
    )
    .fetch_one(&pool)
    .await
    .expect("maths");
    let id = EpreuveExamenBlancId(id);
    let retouche = DemandeEpreuve {
        coefficient: Some("5".into()),
        note_sur: Some(" ".into()),
        heure_debut: Some(time!(8:00)),
        heure_fin: Some(time!(10:00)),
        ..epreuve("MATH", dimanche, Some(m.fiche_prof))
    };
    modifier_epreuve(&pool, ctx, id, v, &retouche)
        .await
        .expect("retoucher");
    assert_eq!(
        code(modifier_epreuve(&pool, ctx, id, v, &retouche).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    for (attendu, d) in [
        ("EPREUVE_HORS_SESSION", epreuve("MATH", LUNDI, None)),
        ("EPREUVE_EXISTANTE", epreuve("FR", dimanche, None)),
        ("EPREUVE_HORS_PROGRAMME", epreuve("PHYS", dimanche, None)),
    ] {
        assert_eq!(
            code(modifier_epreuve(&pool, ctx, id, v + 1, &d).await),
            attendu
        );
    }
    assert_eq!(
        code(modifier_epreuve(&pool, &m.prof, id, v + 1, &retouche).await),
        "INTERDIT"
    );
    // L'écran : le jour fermé se signale, deux épreuves en même temps aussi ; rien n'est refusé.
    let fr: (Uuid, i64) = sqlx::query_as(
        "SELECT e.id, e.version FROM epreuve_examen_blanc e JOIN matiere m ON m.id = e.matiere_id
          WHERE m.code = 'FR'",
    )
    .fetch_one(&pool)
    .await
    .expect("français");
    let e = xb::enregistrer_epreuve(
        &pool,
        ctx,
        &VueExamens::default(),
        s,
        Some(EpreuveVisee {
            epreuve: EpreuveExamenBlancId(fr.0),
            version: fr.1,
        }),
        &DemandeEpreuve {
            heure_debut: Some(time!(9:00)),
            heure_fin: Some(time!(11:00)),
            ..epreuve("FR", dimanche, None)
        },
        LUNDI,
    )
    .await
    .expect("français le dimanche");
    let o = e.ouverte.expect("ouverte");
    assert_eq!(o.jours.len(), 1);
    assert_eq!(o.jours[0].jour, "Dimanche 08/11/2026");
    assert_eq!(o.jours[0].ferme.as_deref(), Some("Jour de repos"));
    let dites: Vec<_> = o.jours[0]
        .epreuves
        .iter()
        .map(|e| {
            (
                e.matiere.as_str(),
                e.heures.as_str(),
                e.detail.as_str(),
                e.par.as_str(),
                e.signal.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        dites,
        [
            (
                "Mathématiques",
                "08:00 à 10:00",
                "Coefficient 5 · sur 20",
                "Corrigée par Fanta Sylla",
                Some("En même temps que Français")
            ),
            (
                "Français",
                "09:00 à 11:00",
                "Coefficient 2 · sur 20",
                "Corrigée par l'enseignant de chaque classe",
                Some("En même temps que Mathématiques")
            ),
        ]
    );
}

/// L'écran de bout en bout : créer, ce qui empêche de lancer, lancer, noter, publier, corriger.
#[sqlx::test(migrations = false)]
async fn l_ecran_mene_l_examen_jusqu_au_bout(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let le = date!(2026 - 11 - 03);
    let e = ecran_examens(&pool, ctx, &VueExamens::default(), LUNDI)
        .await
        .expect("écran");
    assert!(e.peut_gerer && e.groupes.is_empty() && e.vide.is_some());
    assert_eq!(e.resume, "2026-2027");
    let p = &e.pour_qui[0];
    assert_eq!(
        (
            p.groupe.as_str(),
            p.niveau.as_str(),
            p.libelle.as_str(),
            p.classes.as_str(),
            p.nom_propose.as_str(),
            p.peut_compter
        ),
        (
            "Primaire",
            "CM2",
            "CM2 · classe du CEE",
            "2 classes",
            "CEE blanc n°1",
            false
        )
    );
    assert!(p.pourquoi.as_deref().expect("raison").contains("poids"));
    assert_eq!(
        p.dates,
        "Dans une seule période : 1er trimestre, du 01/10/2026 au 20/12/2026 ; 2e trimestre, du 05/01/2027 au 31/03/2027."
    );

    let e = xb::creer(
        &pool,
        ctx,
        &VueExamens::default(),
        &demande(&m, "CEE blanc n°1", LUNDI, le),
        true,
        LUNDI,
    )
    .await
    .expect("créer");
    assert_eq!(
        e.fait.as_deref(),
        Some(
            "« CEE blanc n°1 » est créé avec 2 épreuves : vérifier les jours et les heures, puis lancer."
        )
    );
    assert_eq!(e.pour_qui[0].nom_propose, "CEE blanc n°2");
    let o = e.ouverte.expect("ouverte");
    let s = o.carte.session;
    // Le CM2 B n'a pas d'enseignant : l'écran le dit, le service le refuse de même.
    assert!(o.lancer.is_none() && o.completer.is_none() && o.onglets.is_empty());
    assert_eq!(o.empechements.len(), 1);
    assert_eq!(
        o.empechements[0].details,
        ["Français en CM2 B", "Mathématiques en CM2 B"]
    );
    assert_eq!(o.empechements[0].ecran, "edt.construire");
    let refus = xb::avancer(
        &pool,
        ctx,
        &vue(s),
        s,
        o.carte.version,
        Etape::Lancer,
        LUNDI,
    )
    .await
    .expect_err("manques");
    assert_eq!(refus.code(), "ATTRIBUTIONS_MANQUANTES");
    completer_cm2b(&pool, &m).await;
    let sow = eleve(&pool, ctx, m.annee, "Sow", m.cm2b).await;
    let o = ecran_examens(&pool, ctx, &vue(s), LUNDI)
        .await
        .expect("écran")
        .ouverte
        .expect("ouverte");
    assert!(
        o.lancer
            .expect("lancer")
            .detail
            .expect("détail")
            .starts_with("4 feuilles de notes s'ouvrent pour 2 classes.")
    );

    let e = xb::avancer(&pool, ctx, &vue(s), s, o.carte.version, Etape::Lancer, le)
        .await
        .expect("lancer");
    assert_eq!(e.resume, "2026-2027 · 1 examen à noter");
    let o = e.ouverte.expect("ouverte");
    assert_eq!(o.onglet, Onglet::Notes);
    assert_eq!(o.carte.etat, "Notes à saisir");
    assert!(o.revenir.is_some() && o.publier.is_none() && o.fiche.is_none());
    assert_eq!(o.suivi.len(), 2);
    assert_eq!(o.suivi[0].quand, "Lundi 02/11/2026");
    assert_eq!(o.suivi[0].jauge.libelle, "0 note sur 4");
    assert!(o.suivi[0].feuilles.iter().all(|f| f.ouvrable && !f.a_noter));
    let (bah, camara, diallo) = (m.eleves[0], m.eleves[1], m.eleves[2]);
    let mb = feuille(&pool, s, "MATH", m.cm2b).await;
    let ma = feuille(&pool, s, "MATH", m.cm2a).await;
    let fa = feuille(&pool, s, "FR", m.cm2a).await;
    noter(
        &pool,
        ctx,
        ma,
        &[notee(bah, "14"), notee(camara, "14"), notee(diallo, "5")],
    )
    .await;
    noter(&pool, ctx, mb, &[notee(sow, "18")]).await;
    let o = ecran_examens(&pool, ctx, &vue(s), LUNDI)
        .await
        .expect("écran")
        .ouverte
        .expect("ouverte");
    assert!(o.revenir.is_none());
    let publier = o.publier.expect("publier");
    assert_eq!(publier.bouton, "Publier quand même");
    assert_eq!(
        publier.attention.as_deref(),
        Some(
            "1 épreuve n'a pas encore eu lieu. 4 notes manquent encore : une épreuve sans note ne compte pas dans la moyenne de l'élève."
        )
    );
    assert!(!publier.detail.expect("familles").contains("message"));

    // Publié : rang partagé, classes, recherche, liste à afficher.
    let e = xb::avancer(&pool, ctx, &vue(s), s, o.carte.version, Etape::Publier, le)
        .await
        .expect("publier");
    assert_eq!(e.fait.as_deref(), Some("Résultats publiés pour 4 élèves."));
    let o = e.ouverte.expect("ouverte");
    assert_eq!(o.onglet, Onglet::Resultats);
    let r = o.resultats.expect("résultats");
    assert_eq!((r.moyenne.as_str(), r.bareme.as_str()), ("12,75", "sur 20"));
    assert!(r.peut_imprimer);
    assert_eq!(r.reussite.libelle, "3 élèves sur 4 ont la moyenne");
    assert_eq!(
        r.par_classe
            .iter()
            .map(|c| (
                c.classe.as_str(),
                c.moyenne.as_str(),
                c.jauge.libelle.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            ("CM2 A", "11,00", "2 élèves sur 3 ont la moyenne"),
            ("CM2 B", "18,00", "1 élève sur 1 a la moyenne"),
        ]
    );
    let dit = |l: &[xb::LigneResultat]| -> Vec<(String, Option<String>, &'static str)> {
        l.iter()
            .map(|l| (l.nom_affiche.clone(), l.rang.clone(), l.ton))
            .collect()
    };
    assert_eq!(
        dit(&r.lignes),
        [
            ("SOW Aïssatou".into(), Some("1re".into()), "bon"),
            ("BAH Aïssatou".into(), Some("2e ex æquo".into()), "bon"),
            ("CAMARA Aïssatou".into(), Some("2e ex æquo".into()), "bon"),
            ("DIALLO Aïssatou".into(), Some("4e".into()), "attention"),
        ]
    );
    let filtre = VueExamens {
        classe: Some(m.cm2a),
        texte: Some("aissatou cam".into()),
        page: Some(9),
        ..vue(s)
    };
    let r = ecran_examens(&pool, ctx, &filtre, le)
        .await
        .expect("filtrer")
        .ouverte
        .expect("ouverte")
        .resultats
        .expect("résultats");
    assert_eq!(
        (r.lignes.len(), r.page, r.compte.as_str()),
        (1, 1, "1 élève")
    );
    // Le rang reste celui de toute la session, et le bilan aussi.
    assert_eq!(r.lignes[0].rang.as_deref(), Some("2e ex æquo"));
    assert_eq!(r.moyenne, "12,75");
    let l = liste_a_afficher(&pool, ctx, s, Some(m.cm2b))
        .await
        .expect("liste");
    assert_eq!(l.lignes.len(), 1);
    assert!(l.sous_titre.contains("CM2 B"), "{}", l.sous_titre);
    assert_eq!(
        code(liste_a_afficher(&pool, &m.prof, s, None).await),
        "INTERDIT"
    );
    let vus = ecran_examens(&pool, &m.prof, &vue(s), le)
        .await
        .expect("prof")
        .ouverte
        .expect("ouverte")
        .resultats
        .expect("les résultats se lisent");
    assert!(vus.lignes.len() == 4 && !vus.peut_imprimer);

    // Corriger : d'ici tant que la période est ouverte ; clôturée, par la période.
    assert!(o.rouvrir.is_some() && o.corriger.is_none());
    let o = xb::avancer(&pool, ctx, &vue(s), s, o.carte.version, Etape::Rouvrir, le)
        .await
        .expect("rouvrir")
        .ouverte
        .expect("ouverte");
    assert_eq!(o.carte.statut, StatutSessionExamen::EnCours);
    assert_eq!(
        code(liste_a_afficher(&pool, ctx, s, None).await),
        "SESSION_PAS_PUBLIEE"
    );
    noter(&pool, ctx, fa, &[notee(diallo, "20")]).await;
    xb::avancer(&pool, ctx, &vue(s), s, o.carte.version, Etape::Publier, le)
        .await
        .expect("republier");
    cloturer_periode(&pool, ctx, m.t1, true)
        .await
        .expect("clôturer");
    let o = ecran_examens(&pool, ctx, &vue(s), date!(2027 - 01 - 10))
        .await
        .expect("écran")
        .ouverte
        .expect("ouverte");
    assert!(o.rouvrir.is_none());
    assert_eq!(o.corriger.expect("par la période").ecran, "notes.cloturer");
}

/// Chacun ce qu'il doit voir : l'enseignant suit et ouvre ses feuilles, sans organiser ; un
/// surveillant n'entre pas. Un poids donné, la session peut compter.
#[sqlx::test(migrations = false)]
async fn droits_de_l_ecran(pool: PgPool) {
    let m = preparer(&pool).await;
    let s = maths_lancees(&pool, &m, None).await;
    eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let surveillant = membre(&pool, &m.ctx, "622000779", "surveillant").await;
    assert_eq!(
        code(ecran_examens(&pool, &surveillant, &VueExamens::default(), LUNDI).await),
        "INTERDIT"
    );
    let e = ecran_examens(&pool, &m.prof, &vue(s), LUNDI)
        .await
        .expect("prof");
    assert!(!e.peut_gerer && e.pour_qui.is_empty() && e.creation_impossible.is_none());
    let o = e.ouverte.expect("ouverte");
    assert!(
        o.publier.is_none() && o.revenir.is_none() && o.lancer.is_none() && o.retirer.is_none()
    );
    // Sylla enseigne les maths dans les deux classes.
    assert!(o.suivi[0].feuilles.iter().all(|f| f.ouvrable && f.a_noter));
    let autre = membre(&pool, &m.ctx, "622000780", "enseignant").await;
    let o = ecran_examens(&pool, &autre, &vue(s), LUNDI)
        .await
        .expect("autre")
        .ouverte
        .expect("ouverte");
    assert!(
        o.suivi[0]
            .feuilles
            .iter()
            .all(|f| !f.ouvrable && !f.a_noter)
    );
    assert_eq!(
        code(
            xb::creer(
                &pool,
                &m.prof,
                &VueExamens::default(),
                &demande(&m, "X", LUNDI, LUNDI),
                true,
                LUNDI
            )
            .await
        ),
        "INTERDIT"
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM session_examen_blanc").await,
        1
    );
    ponderer(
        &pool,
        &m.ctx,
        &DemandePonderation {
            annee: m.annee,
            cycle: "PRIMAIRE".into(),
            type_evaluation: "EXAMEN_BLANC".into(),
            poids: "1".into(),
        },
    )
    .await
    .expect("pondérer");
    let e = ecran_examens(&pool, &m.ctx, &VueExamens::default(), LUNDI)
        .await
        .expect("écran");
    assert!(e.pour_qui[0].peut_compter && e.pour_qui[0].pourquoi.is_none());
}

/// Au portail, la note d'une épreuve attend la publication ; rouvert, elle se cache de nouveau.
#[sqlx::test(migrations = false)]
async fn la_famille_attend_la_publication(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let bah = m.eleves[0];
    let tuteur: Uuid =
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1")
            .bind(bah.0)
            .fetch_one(&pool)
            .await
            .expect("tutelle");
    let mere = creer_compte_portail_secours(
        &pool,
        ctx,
        FicheCompte::Tuteur(TuteurId(tuteur)),
        "Bah",
        "Mariama",
        "622000301",
    )
    .await
    .expect("compte")
    .utilisateur_id;
    let s = maths_lancees(&pool, &m, None).await;
    let a = feuille(&pool, s, "MATH", m.cm2a).await;
    noter(&pool, ctx, a, &[notee(bah, "16")]).await;
    let vues = || async {
        lecture::notes(&pool, mere, bah)
            .await
            .expect("portail")
            .notes
            .len()
    };
    assert_eq!(vues().await, 0);
    let p = publier_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("publier");
    assert_eq!(vues().await, 1);
    rouvrir_session(&pool, ctx, s, p.version)
        .await
        .expect("rouvrir");
    assert_eq!(vues().await, 0);
}

/// Publié, l'examen ne réclame plus de note, ni aux moyennes ni à la clôture ; et une matière qui
/// n'a que lui, sans qu'il compte, reste sans évaluation pour la moyenne.
#[sqlx::test(migrations = false)]
async fn publie_il_ne_reclame_plus_rien(pool: PgPool) {
    let m = preparer(&pool).await;
    let ctx = &m.ctx;
    let le = date!(2026 - 12 - 27);
    let s = maths_lancees(&pool, &m, None).await;
    let a = feuille(&pool, s, "MATH", m.cm2a).await;
    noter(&pool, ctx, a, &[notee(m.eleves[0], "16")]).await;
    let voir = || async {
        let d = DemandeMoyennes {
            classe: Some(m.cm2a),
            ..Default::default()
        };
        let e = ecran_moyennes(&pool, ctx, &d, le).await.expect("moyennes");
        let maths = e
            .matieres
            .iter()
            .find(|x| x.libelle == "Mathématiques")
            .expect("maths")
            .etat
            .clone();
        let a_completer = e.cartes[3].nombre.clone();
        let c = ecran_cloture(&pool, ctx, &DemandeCloture::default(), le)
            .await
            .expect("clôture");
        (maths, a_completer, c.classes[0].manques.clone())
    };
    let (maths, a_completer, manques) = voir().await;
    assert_eq!(
        (maths.as_deref(), a_completer.as_str()),
        (Some("2 notes manquent : Examen blanc du 02/11/2026"), "2")
    );
    assert_eq!(
        manques,
        [
            "2 notes manquent : Mathématiques (2)",
            "Aucune évaluation cette période"
        ]
    );
    publier_session(&pool, ctx, s, version(&pool, s).await)
        .await
        .expect("publier");
    let (maths, a_completer, manques) = voir().await;
    assert_eq!(
        (maths.as_deref(), a_completer.as_str()),
        (
            Some("Aucune évaluation ne compte encore dans la moyenne"),
            "0"
        )
    );
    assert_eq!(manques, ["Aucune évaluation cette période"]);
    let r = coeur::evaluation::lecture::moyennes_provisoires(&pool, ctx, m.cm2a, m.t1)
        .await
        .expect("provisoires");
    assert!(r.eleves.iter().all(|e| e.notes_non_saisies == 0));
}
