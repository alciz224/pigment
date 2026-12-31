//! D-114 : l'accueil du portail des familles. Une carte par élève suivi, ses faits en phrases,
//! et rien que ce que l'école permet. Lu ici sur la base de l'école (comme `portail.rs`) ; le
//! chemin par le cloud est dans `synchro/tests/portail_http.rs`.

mod commun;

use coeur::acces::affectations::ajuster_permission;
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::portail::accueil::{AccueilPortail, EleveSuivi, accueil};
use coeur::portail::lecture;
use coeur::portail::rattachement::{FicheCompte, creer_compte_portail_secours};
use coeur::scolarite::eleves::quitter;
use coeur::scolarite::tuteurs::regler_acces_portail;
use commun::notes::{Monde, evaluation, notee, noter, ouvrir_la_caisse, preparer, statut};
use commun::{executer, id};
use domaine::enums::{DemiJournee, StatutInscription, StatutNote, TypeAbsence};
use domaine::finances::Ligne;
use domaine::id::{EleveId, FraisId, InscriptionId, TuteurId, UtilisateurId};
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::{date, datetime};
use uuid::Uuid;

/// Un lundi de cours (l'emploi du temps d'essai n'a que des lundis).
const LUNDI: OffsetDateTime = datetime!(2026-11-02 18:00 UTC);

async fn lire(pool: &PgPool, u: UtilisateurId, quand: OffsetDateTime) -> AccueilPortail {
    accueil(pool, u, quand).await.expect("accueil")
}

/// « genre · texte · détail · ton » de chaque fait.
fn faits(e: &EleveSuivi) -> Vec<String> {
    e.faits
        .iter()
        .map(|f| {
            format!(
                "{} · {} · {} · {}",
                f.genre,
                f.texte.replace('\u{a0}', " "),
                f.detail.as_deref().unwrap_or("-").replace('\u{a0}', " "),
                f.ton
            )
        })
        .collect()
}

async fn tuteur(pool: &PgPool, i: InscriptionId) -> TuteurId {
    TuteurId(
        sqlx::query_scalar("SELECT tuteur_id FROM tutelle WHERE inscription_id = $1 LIMIT 1")
            .bind(i.0)
            .fetch_one(pool)
            .await
            .expect("tuteur"),
    )
}

async fn compte(
    pool: &PgPool,
    m: &Monde,
    fiche: FicheCompte,
    prenom: &str,
    nom: &str,
) -> UtilisateurId {
    creer_compte_portail_secours(pool, &m.ctx, fiche, nom, prenom, &format!("{prenom}-{nom}"))
        .await
        .expect("compte")
        .utilisateur_id
}

async fn mere(pool: &PgPool, m: &Monde) -> UtilisateurId {
    compte(
        pool,
        m,
        FicheCompte::Tuteur(tuteur(pool, m.eleves[0]).await),
        "Mariama",
        "Bah",
    )
    .await
}

/// Ce que l'école a envoyé au cloud, et quand.
async fn recu(pool: &PgPool, m: &Monde, le: OffsetDateTime) {
    sqlx::query(
        "INSERT INTO etat_synchro (id, partenaire_id, recu_le) VALUES ($1, $2, $3)
         ON CONFLICT (partenaire_id) WHERE deleted_at IS NULL DO UPDATE SET recu_le = $3",
    )
    .bind(id())
    .bind(m.ctx.ecole_id.0)
    .bind(le)
    .execute(pool)
    .await
    .expect("synchro");
}

async fn appel(pool: &PgPool, m: &Monde, le: OffsetDateTime, d: DemiJournee, l: Vec<LigneAppel>) {
    faire_l_appel(
        pool,
        &m.ctx,
        Quand::Appareil {
            fait_le: le,
            ecart_secondes: None,
        },
        &DemandeAppel {
            classe: m.cm2a,
            demi_journee: d,
            attribution: None,
            moment: None,
            manquants: l,
        },
    )
    .await
    .expect("appel");
}

fn manque(i: InscriptionId, genre: TypeAbsence, minutes: Option<i16>) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre,
        minutes_retard: minutes,
        heure_depart: None,
        commentaire: None,
    }
}

async fn payer(pool: &PgPool, m: &Monde, i: InscriptionId, montant: i64) {
    let frais: Uuid = sqlx::query_scalar("SELECT id FROM frais_du WHERE inscription_id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("frais");
    encaisser(
        pool,
        &m.ctx,
        &DemandePaiement {
            annee: m.annee,
            date: Some(date!(2026 - 11 - 02)),
            montant,
            mode: "ESPECES".into(),
            reference: None,
            payeur: "Mariama Bah".into(),
            tuteur: None,
            lignes: vec![Ligne {
                frais: FraisId(frais),
                montant,
            }],
        },
    )
    .await
    .expect("paiement");
}

/// La place du même élève l'année suivante, encore sans classe.
async fn reinscrit(pool: &PgPool, i: InscriptionId, annee: Uuid) -> InscriptionId {
    let nouvelle = id();
    sqlx::query(
        "INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id, date_entree)
         SELECT $1, i.ecole_id, y.id, y.annee_id, i.eleve_id, i.cycle_id, i.niveau_id, y.date_debut
           FROM inscription i, annee_scolaire y WHERE i.id = $2 AND y.id = $3",
    )
    .bind(nouvelle)
    .bind(i.0)
    .bind(annee)
    .execute(pool)
    .await
    .expect("réinscription");
    sqlx::query(
        "INSERT INTO tutelle (id, ecole_id, annee_scolaire_id, inscription_id, tuteur_id, lien, contact_principal, acces_portail)
         SELECT $1, t.ecole_id, $3, $2, t.tuteur_id, t.lien, t.contact_principal, true
           FROM tutelle t WHERE t.inscription_id = $4",
    )
    .bind(id())
    .bind(nouvelle)
    .bind(annee)
    .bind(i.0)
    .execute(pool)
    .await
    .expect("tutelle");
    InscriptionId(nouvelle)
}

/// Une journée ordinaire : cours, note, absence, frais en retard ; puis chaque fait change avec
/// ce que l'école écrit.
#[sqlx::test(migrations = false)]
async fn les_faits_d_un_enfant(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;

    // Rien encore : ni emploi du temps, ni note, ni frais ; l'école n'a rien envoyé.
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(a.bonjour, "Bonjour Mariama");
    assert_eq!(a.personne, "Mariama BAH");
    assert_eq!(a.phrase, "Vous suivez 1 enfant.");
    assert_eq!(
        a.relier.as_ref().map(|r| r.titre),
        Some("Relier un autre enfant")
    );
    let [e] = a.eleves.as_slice() else {
        panic!("un élève : {a:?}")
    };
    assert_eq!(e.inscription, bah);
    assert!(e.nom_affiche.ends_with(" BAH"), "{}", e.nom_affiche);
    assert_eq!(e.classe, "CM2 A · 2026-2027");
    assert_eq!(e.ecole, "Groupe scolaire Kaloum");
    assert_eq!(e.situation, None);
    assert_eq!(
        (e.fraicheur.as_str(), e.ancien),
        ("L'école n'a encore rien envoyé.", true)
    );
    assert_eq!(faits(e), ["absences · Aucune absence · - · bon"]);

    ouvrir_la_caisse(&pool, &m).await;
    commun::edt::publiee(&pool, &m).await;
    let d = evaluation(&pool, &m.ctx, m.maths, "DEVOIR", date!(2026 - 10 - 15)).await;
    noter(&pool, &m.ctx, d, &[notee(bah, "14,5")]).await;
    appel(
        &pool,
        &m,
        datetime!(2026-11-02 08:00 UTC),
        DemiJournee::Matin,
        vec![manque(bah, TypeAbsence::Absence, None)],
    )
    .await;
    recu(&pool, &m, datetime!(2026-11-02 17:40 UTC)).await;

    let a = lire(&pool, elle, LUNDI).await;
    let e = &a.eleves[0];
    assert_eq!(
        faits(e),
        [
            "cours · Cours de 08:00 à 10:00 · - · neutre",
            "note · Mathématiques : 14,5 sur 20 · Contrôle, jeudi 15/10/2026 · neutre",
            "absences · 1 absence à expliquer · - · attention",
            "frais · 200 000 GNF en retard · Reste à payer : 600 000 GNF · attention",
        ]
    );
    assert_eq!(
        (e.fraicheur.as_str(), e.ancien),
        ("À jour : aujourd'hui à 17:40.", false)
    );

    // Octobre payé : la prochaine échéance, puis plus rien à payer.
    payer(&pool, &m, bah, 250_000).await;
    let f = |a: &AccueilPortail| faits(&a.eleves[0]).pop().expect("frais");
    assert_eq!(
        f(&lire(&pool, elle, LUNDI).await),
        "frais · 150 000 GNF avant le dimanche 31/01/2027 · Reste à payer : 350 000 GNF · neutre"
    );
    payer(&pool, &m, bah, 150_000).await;
    payer(&pool, &m, bah, 200_000).await;
    assert_eq!(
        f(&lire(&pool, elle, LUNDI).await),
        "frais · Tout est réglé · - · bon"
    );

    // Un mardi sans cours, un dimanche, et une école muette depuis neuf jours.
    let mardi = lire(&pool, elle, datetime!(2026-11-03 09:00 UTC)).await;
    assert_eq!(
        faits(&mardi.eleves[0])[0],
        "cours · Pas de cours · - · neutre"
    );
    assert_eq!(mardi.eleves[0].fraicheur, "À jour : hier à 17:40.");
    let dimanche = lire(&pool, elle, datetime!(2026-11-08 09:00 UTC)).await;
    let c = &faits(&dimanche.eleves[0])[0];
    assert!(
        c.starts_with("cours · Pas de cours · ") && c.ends_with(" · neutre"),
        "{c}"
    );
    assert_ne!(c, "cours · Pas de cours · - · neutre", "la raison est dite");
    let tard = lire(&pool, elle, datetime!(2026-11-11 18:00 UTC)).await;
    assert_eq!(
        (tard.eleves[0].fraicheur.as_str(), tard.eleves[0].ancien),
        ("L'école n'a rien envoyé depuis le lundi 02/11/2026.", true)
    );

    // Deux absences, l'une justifiée ; un retard ; une note où il était absent.
    appel(
        &pool,
        &m,
        datetime!(2026-11-03 08:00 UTC),
        DemiJournee::Matin,
        vec![manque(bah, TypeAbsence::Absence, None)],
    )
    .await;
    appel(
        &pool,
        &m,
        datetime!(2026-11-04 08:00 UTC),
        DemiJournee::Matin,
        vec![manque(bah, TypeAbsence::Retard, Some(10))],
    )
    .await;
    executer(
        &pool,
        "UPDATE absence SET statut = 'justifiee', justificatif = 'autre', decidee_par = modifie_par, decidee_le = now(),
                motif_absence_id = (SELECT id FROM motif_absence ORDER BY code LIMIT 1) WHERE date = '2026-11-02'",
    )
    .await;
    let d = evaluation(&pool, &m.ctx, m.francais, "DEVOIR", date!(2026 - 11 - 04)).await;
    noter(&pool, &m.ctx, d, &[statut(bah, StatutNote::Absent)]).await;
    let a = lire(&pool, elle, LUNDI).await;
    let v = faits(&a.eleves[0]);
    assert!(v[1].starts_with("note · Français : absence · "), "{}", v[1]);
    assert_eq!(
        v[2],
        "absences · 1 absence à expliquer · 2 en tout cette année · 1 retard · attention"
    );
    executer(&pool, "UPDATE absence SET statut = 'en_attente', motif_absence_id = (SELECT id FROM motif_absence ORDER BY code LIMIT 1)
          WHERE statut = 'non_justifiee' AND type = 'absence'").await;
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(
        faits(&a.eleves[0])[2],
        "absences · 2 absences · 1 explication en attente de l'école · 1 retard · neutre"
    );
}

/// Un appel par cours fait plusieurs lignes le même matin : une seule absence pour la famille.
#[sqlx::test(migrations = false)]
async fn une_matinee_manquee_compte_une_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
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
    assert_eq!(
        commun::compter(&pool, "SELECT count(*) FROM absence").await,
        2
    );
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(
        faits(&a.eleves[0]),
        ["absences · 1 absence à expliquer · - · attention"]
    );
}

/// Un compte sans enfant : pas relié, ou relié à une fiche dont l'école ne montre rien.
#[sqlx::test(migrations = false)]
async fn un_compte_sans_enfant(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let seule = commun::utilisateur(&pool).await;
    let a = lire(&pool, UtilisateurId(seule), LUNDI).await;
    assert!(a.eleves.is_empty());
    assert_eq!(a.phrase, "Votre compte n'est pas encore relié à une école.");
    let r = a.relier.expect("comment relier");
    assert_eq!(
        (r.titre, r.etapes.len()),
        ("Relier mon compte à l'école", 3)
    );

    let elle = mere(&pool, &m).await;
    regler_acces_portail(&pool, &m.ctx, bah, tuteur(&pool, bah).await, false)
        .await
        .expect("accès");
    let a = lire(&pool, elle, LUNDI).await;
    assert!(a.eleves.is_empty());
    assert!(
        a.phrase.starts_with("Votre compte est relié à ")
            && a.phrase.ends_with("Voir le secrétariat."),
        "{}",
        a.phrase
    );
}

/// L'élève lit le sien, en « tu », sans l'argent ; ce que l'école retire ne se montre plus.
#[sqlx::test(migrations = false)]
async fn l_eleve_et_ce_que_regle_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    ouvrir_la_caisse(&pool, &m).await;
    let e: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(bah.0)
        .fetch_one(&pool)
        .await
        .expect("élève");
    let lui = compte(&pool, &m, FicheCompte::Eleve(EleveId(e)), "Alpha", "Bah").await;
    let a = lire(&pool, lui, LUNDI).await;
    assert_eq!(a.phrase, "Voici ton année à l'école.");
    assert_eq!(a.relier, None);
    assert_eq!(faits(&a.eleves[0]), ["absences · Aucune absence · - · bon"]);

    let elle = mere(&pool, &m).await;
    assert_eq!(lire(&pool, elle, LUNDI).await.eleves[0].faits.len(), 2);
    for p in [lecture::FINANCES, lecture::ABSENCES] {
        ajuster_permission(&pool, &m.ctx, "parent", p, false)
            .await
            .expect("ajuster");
    }
    assert!(lire(&pool, elle, LUNDI).await.eleves[0].faits.is_empty());
}

/// Deux enfants : par prénom ; l'un parti ne garde que ses frais ; un inscrit sans classe.
#[sqlx::test(migrations = false)]
async fn deux_enfants_dont_un_parti(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    ouvrir_la_caisse(&pool, &m).await;
    let elle = mere(&pool, &m).await;
    let t = tuteur(&pool, bah).await;
    // La même mère pour les deux.
    executer(
        &pool,
        &format!(
            "UPDATE tutelle SET tuteur_id = '{}' WHERE inscription_id = '{}'",
            t.0, camara.0
        ),
    )
    .await;
    for (i, prenom) in [(bah, "Zeinab"), (camara, "aïcha")] {
        executer(&pool, &format!("UPDATE eleve SET prenom = '{prenom}' WHERE id = (SELECT eleve_id FROM inscription WHERE id = '{}')", i.0)).await;
    }
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(a.phrase, "Vous suivez 2 enfants.");
    let noms: Vec<&str> = a.eleves.iter().map(|e| e.nom_affiche.as_str()).collect();
    assert_eq!(noms, ["aïcha CAMARA", "Zeinab BAH"]);

    executer(
        &pool,
        &format!(
            "UPDATE inscription SET classe_id = NULL, reparti_le = NULL, suffixe_homonyme = NULL WHERE id = '{}'",
            bah.0
        ),
    )
    .await;
    quitter(
        &pool,
        &m.ctx,
        camara,
        StatutInscription::Abandon,
        Some(date!(2026 - 11 - 01)),
    )
    .await
    .expect("départ");
    let a = lire(&pool, elle, LUNDI).await;
    // L'enfant qui est à l'école passe devant.
    assert_eq!(a.eleves[0].nom_affiche, "Zeinab BAH");
    assert_eq!(a.eleves[0].classe, "CM2, pas encore de classe · 2026-2027");
    let parti = &a.eleves[1];
    assert_eq!(
        parti.situation.as_deref(),
        Some("N'est plus dans cette école.")
    );
    assert_eq!(parti.faits.len(), 1);
    assert_eq!(parti.faits[0].genre, "frais");
}

/// L'année suivante se prépare : la carte reste celle de l'année en cours, et le dit ; l'année
/// finie, elle le dit aussi.
#[sqlx::test(migrations = false)]
async fn deux_annees_pour_un_enfant(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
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
    let nouvelle = reinscrit(&pool, bah, suivante.0).await;
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(a.eleves.len(), 1, "un enfant, une carte");
    assert_eq!(a.eleves[0].inscription, bah);
    assert_eq!(
        a.eleves[0].situation.as_deref(),
        Some("Pour 2027-2028 : CM2.")
    );
    // Les dates comptent, pas seulement le bouton « Démarrer l'année », que l'école peut oublier :
    // avant octobre, rien n'a commencé ; en octobre suivant, la nouvelle année prend la place.
    let avant = lire(&pool, elle, datetime!(2026-09-15 09:00 UTC)).await;
    assert_eq!(avant.eleves[0].inscription, bah);
    assert_eq!(
        avant.eleves[0].situation.as_deref(),
        Some("L'année 2026-2027 n'a pas commencé.")
    );
    assert!(avant.eleves[0].faits.is_empty());
    let apres = lire(&pool, elle, datetime!(2027-10-05 09:00 UTC)).await;
    assert_eq!(apres.eleves[0].inscription, nouvelle);
    assert_eq!(apres.eleves[0].situation, None);

    commun::cloturer_d_office(&pool, m.annee.0).await;
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(a.eleves[0].inscription, bah);
    assert_eq!(
        a.eleves[0].situation.as_deref(),
        Some("L'année 2026-2027 est terminée.")
    );
    assert!(a.eleves[0].faits.is_empty());

    executer(
        &pool,
        &format!(
            "UPDATE annee_scolaire SET statut = 'en_cours' WHERE id = '{}'",
            suivante.0
        ),
    )
    .await;
    let a = lire(&pool, elle, LUNDI).await;
    assert_eq!(a.eleves[0].inscription, nouvelle);
    assert_eq!(a.eleves[0].situation, None);
}
