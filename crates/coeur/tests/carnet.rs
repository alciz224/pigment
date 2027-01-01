//! D-119 : le carnet du téléphone dit exactement ce que dit « Faire l'appel » au bureau, pour
//! chaque classe, chaque jour et chaque moment ; et les défauts trouvés en le préparant
//! (remplaçant qui ne voyait pas la classe, mode journée, téléphone en avance).

mod commun;

use coeur::Famille;
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::justification::{DemandeDepart, signaler_depart};
use coeur::assiduite::{
    DemandeJourSansCours, ReglagesAssiduite, declarer_jour_sans_cours, regler_assiduite,
};
use coeur::contexte::Contexte;
use coeur::discipline::adopter_types_proposes;
use coeur::discipline::sanctions::{DemandeSanction, Information, prononcer_sanction};
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::scolarite::changement::changer_de_classe;
use coeur::vues::carnet::{Carnet, FeuilleDuCarnet, JourDuCarnet, MomentDuCarnet, carnet};
use coeur::vues::{Etat, classes_a_appeler, feuille_d_appel};
use commun::edt::publiee;
use commun::notes::{Monde, code, eleve, enseignant, evaluation, notee, noter, preparer};
use commun::{compter, membre};
use domaine::enums::{
    DemiJournee, DemiJourneeFermee, ModeAppel, MomentAppel, MotifJourSansCours, MoyenInformation,
    TypeAbsence,
};
use domaine::id::{ClasseId, InscriptionId};
use sqlx::PgPool;
use time::macros::{date, datetime, time};
use time::{Date, Duration, OffsetDateTime};

const LUNDI: Date = date!(2026 - 11 - 02);

fn a(jour: Date, h: u8, m: u8) -> Quand {
    Quand::Appareil {
        fait_le: jour
            .with_hms(h, m, 0)
            .expect("heure")
            .assume_offset(time::UtcOffset::UTC),
        ecart_secondes: Some(1),
    }
}

fn manque(i: InscriptionId, genre: TypeAbsence) -> LigneAppel {
    LigneAppel {
        inscription: i,
        genre,
        minutes_retard: (genre == TypeAbsence::Retard).then_some(10),
        heure_depart: None,
        commentaire: (genre == TypeAbsence::Absence).then(|| "Vue au marché".into()),
    }
}

fn appel(
    classe: ClasseId,
    d: DemiJournee,
    moment: Option<MomentAppel>,
    l: Vec<LigneAppel>,
) -> DemandeAppel {
    DemandeAppel {
        classe,
        demi_journee: d,
        attribution: None,
        moment,
        manquants: l,
    }
}

async fn regler(pool: &PgPool, m: &Monde, mode: ModeAppel) {
    let v = compter(
        pool,
        &format!(
            "SELECT version FROM annee_scolaire WHERE id = '{}'",
            m.annee.0
        ),
    )
    .await;
    regler_assiduite(
        pool,
        &m.ctx,
        m.annee,
        v,
        &ReglagesAssiduite {
            mode_appel: mode,
            delai_justification_jours: 5,
            seuil_alerte_absences: None,
            afficher_absences_bulletin: false,
            transmettre_absences_transfert: true,
        },
    )
    .await
    .expect("réglage");
}

fn du_jour(c: &Carnet, jour: Date) -> &JourDuCarnet {
    c.jours.iter().find(|j| j.date == jour).expect("jour")
}

fn feuilles(j: &JourDuCarnet) -> Vec<&FeuilleDuCarnet> {
    j.groupes.iter().flat_map(|g| &g.feuilles).collect()
}

fn nom_de(c: &Carnet, f: &FeuilleDuCarnet) -> String {
    let n = c.classes.iter().find(|k| k.classe == f.classe);
    n.expect("classe").nom.clone()
}

/// Ce que le téléphone montre : la liste de la classe, sans les absents de ce jour-là du
/// registre, chacun présent sauf s'il est exclu ou signalé.
type Vue = (
    String,
    Etat,
    Option<i16>,
    Option<String>,
    Option<String>,
    Option<LigneAppel>,
    bool,
);
fn lignes(c: &Carnet, f: &FeuilleDuCarnet, m: &MomentDuCarnet) -> Vec<Vue> {
    let classe = c.classes.iter().find(|k| k.classe == f.classe);
    classe
        .expect("classe")
        .eleves
        .iter()
        .filter(|e| !f.pas_inscrits.contains(&e.inscription))
        .map(|e| {
            let n = e.nom.clone();
            if f.exclus.contains(&e.inscription) {
                return (n, Etat::Exclu, None, None, None, None, false);
            }
            match m.signales.iter().find(|s| s.inscription == e.inscription) {
                None => (n, Etat::Present, None, None, None, None, false),
                Some(s) => (
                    n,
                    s.etat,
                    s.minutes_retard,
                    s.commentaire.clone(),
                    s.detail.clone(),
                    s.a_renvoyer.clone(),
                    s.justifiee,
                ),
            }
        })
        .collect()
}

/// Le carnet, comparé à « Faire l'appel » du bureau : même liste de classes chaque jour, et la
/// même feuille à chaque moment. Rend le nombre de feuilles comparées.
async fn comparer(pool: &PgPool, ctx: &Contexte, le: Date) -> usize {
    let c = carnet(pool, ctx, le).await.expect("carnet");
    assert_eq!(c.rien, None);
    assert_eq!(c.jours.len(), 15);
    let mut n = 0;
    for j in &c.jours {
        let liste = classes_a_appeler(pool, ctx, j.date).await.expect("liste");
        let f = feuilles(j);
        if let Some(rien) = &j.rien {
            assert!(f.is_empty(), "{j:?}");
            for l in &liste.lignes {
                let v = feuille_d_appel(pool, ctx, l.classe, j.date, None, None, l.attribution)
                    .await
                    .expect("feuille");
                assert!(!v.ouvert, "{rien} : {v:?}");
                assert_eq!(&v.resume, rien);
            }
            continue;
        }
        let mut du_carnet: Vec<_> = f
            .iter()
            .map(|f| {
                (
                    nom_de(&c, f),
                    f.matiere.clone(),
                    f.moments[0]
                        .cle
                        .split('|')
                        .nth(4)
                        .map(str::to_owned)
                        .filter(|a| !a.is_empty()),
                )
            })
            .collect();
        let mut du_bureau: Vec<_> = liste
            .lignes
            .iter()
            .map(|l| {
                (
                    l.classe_nom.clone(),
                    l.matiere.clone(),
                    l.attribution.map(|a| a.0.to_string()),
                )
            })
            .collect();
        du_carnet.sort();
        du_bureau.sort();
        assert_eq!(du_carnet, du_bureau, "{}", j.titre);
        for f in f {
            for m in &f.moments {
                let attribution = m.cle.split('|').nth(4).and_then(|a| a.parse().ok());
                let v = feuille_d_appel(
                    pool,
                    ctx,
                    f.classe,
                    j.date,
                    Some(m.moment.demi_journee),
                    m.moment.moment,
                    attribution.map(domaine::id::AttributionId),
                )
                .await
                .expect("feuille");
                let ou = format!("{} {} {}", j.titre, v.classe, m.moment.nom);
                assert!(v.moments.contains(&m.moment), "{ou} : {:?}", m.moment);
                assert_eq!(v.envoi, m.envoi, "{ou}");
                assert_eq!(v.choix, f.choix, "{ou}");
                let bureau: Vec<Vue> = v
                    .lignes
                    .iter()
                    .map(|l| {
                        let exclu = l.etat == Etat::Exclu;
                        (
                            l.nom_affiche.clone(),
                            l.etat,
                            l.minutes_retard.filter(|_| !exclu),
                            l.commentaire.clone().filter(|_| !exclu),
                            l.detail.clone(),
                            l.a_renvoyer.clone(),
                            l.justifiee && !exclu,
                        )
                    })
                    .collect();
                assert_eq!(lignes(&c, f, m), bureau, "{ou}");
                n += 1;
            }
        }
    }
    n
}

/// Le carnet et le bureau disent la même chose, en demi-journées puis par cours puis en
/// journée, avec des absences, un retard, un départ, une exclusion, un jour fermé, un élève
/// arrivé, un élève changé de classe et un remplacement.
#[sqlx::test(migrations = false)]
async fn le_carnet_dit_ce_que_dit_le_bureau(pool: PgPool) {
    let m = preparer(&pool).await;
    adopter_types_proposes(&pool, &m.ctx).await.expect("types");
    let p = publiee(&pool, &m).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    let sow = eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    // Camara a une note : son changement de classe ouvre une seconde inscription.
    let e = evaluation(&pool, &m.prof, m.maths, "DEVOIR", date!(2026 - 10 - 20)).await;
    noter(&pool, &m.ctx, e, &[notee(camara, "12")]).await;
    let c = changer_de_classe(&pool, &m.ctx, camara, m.cm2b, date!(2026 - 11 - 11))
        .await
        .expect("changer");
    assert!(c.nouvelle_inscription);
    sqlx::query("UPDATE inscription SET date_entree = '2026-11-05' WHERE id = $1")
        .bind(sow.0)
        .execute(&pool)
        .await
        .expect("arrivée");
    declarer_jour_sans_cours(
        &pool,
        &m.ctx,
        m.annee,
        &DemandeJourSansCours {
            date_debut: date!(2026 - 11 - 04),
            date_fin: date!(2026 - 11 - 04),
            demi_journee: Some(DemiJourneeFermee::ApresMidi),
            cycle: None,
            motif: MotifJourSansCours::EmpechementNaturel,
            libelle: "Forte pluie".into(),
        },
    )
    .await
    .expect("jour fermé");
    prononcer_sanction(
        &pool,
        &m.ctx,
        &DemandeSanction {
            inscription: diallo,
            type_sanction: "EXCL_3J".into(),
            incident: None,
            motif: "Comportement en classe".into(),
            date_decision: Some(LUNDI),
            date_debut: Some(date!(2026 - 11 - 05)),
            date_fin: Some(date!(2026 - 11 - 06)),
            tuteur_informe: Some(Information {
                le: datetime!(2026-11-02 16:00 UTC),
                moyen: MoyenInformation::Convocation,
            }),
            conseil: None,
        },
    )
    .await
    .expect("exclusion");
    // Lundi matin : une absente, un retard ; l'après-midi, un départ signalé.
    faire_l_appel(
        &pool,
        &m.prof,
        a(LUNDI, 8, 5),
        &appel(
            m.cm2a,
            DemiJournee::Matin,
            None,
            vec![
                manque(bah, TypeAbsence::Absence),
                manque(camara, TypeAbsence::Retard),
            ],
        ),
    )
    .await
    .expect("appel");
    signaler_depart(
        &pool,
        &m.prof,
        a(LUNDI, 14, 30),
        &DemandeDepart {
            inscription: diallo,
            heure_depart: time!(14:30),
            attribution: None,
            motif: None,
            justificatif: None,
            commentaire: Some("Fièvre".into()),
        },
    )
    .await
    .expect("départ");
    // Le lundi 9, Touré remplace Sylla en CM2 B : sa seule raison d'y voir la classe.
    let toure = membre(&pool, &m.ctx, "622000666", "enseignant").await;
    sqlx::query("UPDATE enseignant SET utilisateur_id = $1 WHERE nom = 'Touré'")
        .bind(toure.utilisateur_id.0)
        .execute(&pool)
        .await
        .expect("compte de Touré");
    let fiche_toure: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM enseignant WHERE nom = 'Touré'")
            .fetch_one(&pool)
            .await
            .expect("Touré");
    modifier_seance(
        &pool,
        &m.ctx,
        &DemandeModification {
            seance: p.maths_b,
            date: date!(2026 - 11 - 09),
            changement: Changement::Remplacement {
                enseignant: domaine::id::EnseignantId(fiche_toure),
                activite: None,
            },
            motif: "Formation".into(),
            absence: None,
        },
    )
    .await
    .expect("remplacement");
    let surveillant = membre(&pool, &m.ctx, "622000777", "surveillant").await;

    for ctx in [&m.ctx, &m.prof, &toure, &surveillant] {
        let n = comparer(&pool, ctx, LUNDI).await;
        assert!(n >= 20, "{n} feuilles");
    }
    // Touré ne voit CM2 B que le jour où il remplace.
    let c = carnet(&pool, &toure, LUNDI).await.expect("carnet");
    let noms = |jour| {
        feuilles(du_jour(&c, jour))
            .into_iter()
            .map(|f| (nom_de(&c, f), f.heures.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        noms(LUNDI),
        [("CM2 A".into(), Some("09:00 à 10:00".into()))]
    );
    assert_eq!(
        noms(date!(2026 - 11 - 09)),
        [
            ("CM2 A".into(), Some("09:00 à 10:00".into())),
            ("CM2 B".into(), Some("10:15 à 11:15".into()))
        ]
    );
    assert_eq!(noms(date!(2026 - 11 - 10)), [("CM2 A".into(), None)]);

    // Par cours dès le mardi 3, puis en journée : le même jour change de forme.
    regler(&pool, &m, ModeAppel::Cours).await;
    for ctx in [&m.ctx, &m.prof, &toure] {
        assert!(comparer(&pool, ctx, LUNDI).await >= 20);
    }
    let c = carnet(&pool, &toure, LUNDI).await.expect("carnet");
    let j = du_jour(&c, date!(2026 - 11 - 09));
    assert_eq!(
        feuilles(j)
            .iter()
            .map(|f| (nom_de(&c, f), f.matiere.clone().expect("matière")))
            .collect::<Vec<_>>(),
        [
            ("CM2 A".to_owned(), "Français".to_owned()),
            ("CM2 B".to_owned(), "Mathématiques".to_owned())
        ]
    );
    regler(&pool, &m, ModeAppel::Journee).await;
    let mardi = date!(2026 - 11 - 03);
    for (moment, h, l) in [
        (
            MomentAppel::Debut,
            8,
            vec![
                manque(bah, TypeAbsence::Absence),
                manque(camara, TypeAbsence::Absence),
            ],
        ),
        (
            MomentAppel::Fin,
            16,
            vec![
                manque(bah, TypeAbsence::Absence),
                manque(diallo, TypeAbsence::Absence),
            ],
        ),
    ] {
        faire_l_appel(
            &pool,
            &m.prof,
            a(mardi, h, 0),
            &appel(m.cm2a, DemiJournee::Journee, Some(moment), l),
        )
        .await
        .expect("appel");
        for ctx in [&m.ctx, &m.prof, &toure] {
            assert!(comparer(&pool, ctx, LUNDI).await >= 20);
        }
    }
}

/// D-050, point 5 : le remplaçant fait l'appel ce jour-là ; il doit donc voir la classe dans sa
/// liste, ouvrir la feuille, et seulement ce jour-là.
#[sqlx::test(migrations = false)]
async fn le_remplacant_voit_la_classe_qu_il_appelle(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    eleve(&pool, &m.ctx, m.annee, "Sow", m.cm2b).await;
    let compte = membre(&pool, &m.ctx, "622000666", "enseignant").await;
    let fiche = enseignant(&pool, &m.ctx, "Kaba", Some(compte.utilisateur_id)).await;
    let liste = async |jour| {
        classes_a_appeler(&pool, &compte, jour)
            .await
            .expect("liste")
            .lignes
            .into_iter()
            .map(|l| l.classe_nom)
            .collect::<Vec<_>>()
    };
    let feuille =
        async |jour| feuille_d_appel(&pool, &compte, m.cm2b, jour, None, None, None).await;
    assert!(liste(LUNDI).await.is_empty());
    assert_eq!(
        feuille(LUNDI).await.expect_err("refus").famille(),
        Famille::Interdit
    );
    modifier_seance(
        &pool,
        &m.ctx,
        &DemandeModification {
            seance: p.maths_b,
            date: LUNDI,
            changement: Changement::Remplacement {
                enseignant: fiche,
                activite: None,
            },
            motif: "Formation".into(),
            absence: None,
        },
    )
    .await
    .expect("remplacement");
    assert_eq!(liste(LUNDI).await, ["CM2 B"]);
    let f = feuille(LUNDI).await.expect("feuille");
    assert!(f.ouvert, "{f:?}");
    faire_l_appel(
        &pool,
        &compte,
        a(LUNDI, 10, 20),
        &appel(m.cm2b, DemiJournee::Matin, None, vec![]),
    )
    .await
    .expect("appel du remplaçant");
    // Le lundi d'après, plus rien.
    let apres = LUNDI + Duration::days(7);
    assert!(liste(apres).await.is_empty());
    assert_eq!(
        feuille(apres).await.expect_err("refus").famille(),
        Famille::Interdit
    );
}

/// Mode journée (D-030) : présent ou absent, rien d'autre ; au second appel, l'élève arrivé en
/// retard est présent, celui qui est parti est absent, et chacun revient à l'identique.
#[sqlx::test(migrations = false)]
async fn en_mode_journee_la_feuille_suit_le_moment(pool: PgPool) {
    let m = preparer(&pool).await;
    let [bah, camara, diallo] = [m.eleves[0], m.eleves[1], m.eleves[2]];
    regler(&pool, &m, ModeAppel::Journee).await;
    let feuille = async |moment| {
        feuille_d_appel(
            &pool,
            &m.prof,
            m.cm2a,
            LUNDI,
            Some(DemiJournee::Journee),
            moment,
            None,
        )
        .await
        .expect("feuille")
    };
    let f = feuille(None).await;
    assert_eq!(f.choix, [Etat::Present, Etat::Absent]);
    assert_eq!(f.moment, Some(MomentAppel::Debut));
    assert_eq!(
        f.moments
            .iter()
            .map(|m| (m.nom, m.facultatif))
            .collect::<Vec<_>>(),
        [("Premier appel", false), ("Fin de journée", true)]
    );
    let faire = async |moment, h, qui: &[InscriptionId]| {
        faire_l_appel(
            &pool,
            &m.prof,
            a(LUNDI, h, 0),
            &appel(
                m.cm2a,
                DemiJournee::Journee,
                Some(moment),
                qui.iter()
                    .map(|i| manque(*i, TypeAbsence::Absence))
                    .collect(),
            ),
        )
        .await
        .expect("appel")
    };
    // Le matin Bah et Camara manquent ; le soir, Bah et Diallo.
    faire(MomentAppel::Debut, 8, &[bah, camara]).await;
    let f = feuille(None).await;
    assert_eq!(f.moment, Some(MomentAppel::Fin), "le suivant à faire");
    faire(MomentAppel::Fin, 16, &[bah, diallo]).await;
    let etats = async |moment| {
        feuille(Some(moment))
            .await
            .lignes
            .into_iter()
            .map(|l| (l.etat, l.detail))
            .collect::<Vec<_>>()
    };
    let arrive = Some("Arrivé après le premier appel".to_owned());
    let parti = Some("Parti avant la fin".to_owned());
    assert_eq!(
        etats(MomentAppel::Debut).await,
        [
            (Etat::Absent, None),
            (Etat::Absent, arrive.clone()),
            (Etat::Present, parti.clone())
        ]
    );
    assert_eq!(
        etats(MomentAppel::Fin).await,
        [
            (Etat::Absent, None),
            (Etat::Present, arrive),
            (Etat::Absent, parti)
        ]
    );
    // Renvoyée telle quelle, la feuille ne change rien.
    let avant: String = sqlx::query_scalar(
        "SELECT string_agg(type, ',' ORDER BY id) FROM absence WHERE deleted_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("absences");
    for (moment, h) in [(MomentAppel::Debut, 17), (MomentAppel::Fin, 18)] {
        let absents: Vec<InscriptionId> = feuille(Some(moment))
            .await
            .lignes
            .iter()
            .filter(|l| l.etat == Etat::Absent)
            .map(|l| l.inscription)
            .collect();
        faire(moment, h, &absents).await;
    }
    let apres: String = sqlx::query_scalar(
        "SELECT string_agg(type, ',' ORDER BY id) FROM absence WHERE deleted_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("absences");
    assert_eq!(avant, apres);
}

/// D-028, point 4 : jamais un jour futur, même quand c'est l'horloge du téléphone qui le dit.
#[sqlx::test(migrations = false)]
async fn un_telephone_en_avance_ne_date_pas_de_demain(pool: PgPool) {
    let m = preparer(&pool).await;
    let demain = OffsetDateTime::now_utc() + Duration::days(1);
    let r = faire_l_appel(
        &pool,
        &m.prof,
        Quand::Appareil {
            fait_le: demain,
            ecart_secondes: Some(86_400),
        },
        &appel(m.cm2a, DemiJournee::Matin, None, vec![]),
    )
    .await;
    assert_eq!(code(r), "DATE_FUTURE");
    assert_eq!(compter(&pool, "SELECT count(*) FROM appel").await, 0);
}

/// Ce que le carnet dit quand il n'y a rien : pas le droit, avant la rentrée, après la fin,
/// un jour fermé, aucune classe confiée.
#[sqlx::test(migrations = false)]
async fn le_carnet_dit_pourquoi_il_est_vide(pool: PgPool) {
    let m = preparer(&pool).await;
    let comptable = membre(&pool, &m.ctx, "622000888", "comptable").await;
    let c = carnet(&pool, &comptable, LUNDI).await.expect("carnet");
    assert!(c.rien.as_deref().is_some_and(|r| r.contains("direction")));
    assert!(c.classes.is_empty() && c.jours.is_empty());

    let c = carnet(&pool, &m.prof, LUNDI).await.expect("carnet");
    assert_eq!(c.personne, format!("{} Camara", "622000555"));
    assert_eq!(c.classes.len(), 1, "sa classe seulement");
    assert_eq!(du_jour(&c, LUNDI).titre, "lundi 2 novembre 2026");
    let dimanche = du_jour(&c, date!(2026 - 11 - 08));
    assert!(
        dimanche
            .rien
            .as_deref()
            .is_some_and(|r| r.starts_with("Pas d'appel : ")),
        "{dimanche:?}"
    );
    assert!(dimanche.groupes.is_empty());

    // Un nouvel enseignant sans classe.
    let neuf = membre(&pool, &m.ctx, "622000999", "enseignant").await;
    let c = carnet(&pool, &neuf, LUNDI).await.expect("carnet");
    assert!(
        du_jour(&c, LUNDI)
            .rien
            .as_deref()
            .is_some_and(|r| r.contains("direction les attribue"))
    );

    // Autour de l'année : 1er octobre 2026 au 30 juin 2027.
    let c = carnet(&pool, &m.prof, date!(2026 - 09 - 25))
        .await
        .expect("carnet");
    assert_eq!(
        du_jour(&c, date!(2026 - 09 - 30)).rien.as_deref(),
        Some("L'année scolaire commence le jeudi 1er octobre 2026.")
    );
    assert!(du_jour(&c, date!(2026 - 10 - 01)).rien.is_none());
    let c = carnet(&pool, &m.prof, date!(2027 - 06 - 25))
        .await
        .expect("carnet");
    assert_eq!(
        du_jour(&c, date!(2027 - 07 - 01)).rien.as_deref(),
        Some("L'année scolaire est finie.")
    );

    // Rien de ce qui ne sert pas à l'appel : ni tuteur, ni téléphone, ni naissance.
    let json =
        serde_json::to_string(&carnet(&pool, &m.ctx, LUNDI).await.expect("carnet")).expect("json");
    assert!(json.contains("BAH Aïssatou"));
    for mot in [
        "Mariama",
        "622000111",
        "2015",
        "tuteur",
        "telephone",
        "ecole_id",
    ] {
        assert!(!json.contains(mot), "{mot}");
    }
}
